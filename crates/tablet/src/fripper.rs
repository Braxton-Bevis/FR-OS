//! FRipper pairing uses one explicit Files grant. Only submit the public
//! URL a DJ chose. Never follow a file path, command or URL supplied by a PC.
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

const MAX_FILE: u64 = 512 * 1024 * 1024;
const LIMIT: usize = 64;
type Result<T> = std::result::Result<T, &'static str>;
const OFFLINE: &str = "Shared folder unavailable. Check Files or reconnect the PC.";
const PENDING: &str = "Waiting for the audio file to sync…";
const INVALID: &str = "Invalid PC reply. Check the companion on your PC.";
const LOCAL: &str = "Couldn’t save on iPad. Check available storage.";
pub const BAD_AUDIO: &str =
    "Unsupported or long audio. Limit is 12 min at 48 kHz, 6 min at 96 kHz.";
const FAILED: &str = "File check failed. Refresh after the PC finishes syncing.";

pub fn digest(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

fn hex(digest: &[u8]) -> String {
    use std::fmt::Write;
    let mut result = String::with_capacity(64);
    for b in digest {
        write!(result, "{b:02x}").unwrap();
    }
    result
}

fn safe_dir(path: &Path, create: bool) -> io::Result<()> {
    if create {
        match fs::create_dir(path) {
            Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(e),
            _ => (),
        }
    }
    if !path.symlink_metadata()?.is_dir() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(())
}

fn file_size(path: &Path) -> io::Result<u64> {
    let m = path.symlink_metadata()?;
    if !m.is_file() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(m.len())
}

fn small(path: &Path, max: u64) -> io::Result<Value> {
    if file_size(path)? > max {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut data = Vec::new();
    File::open(path)?.take(max + 1).read_to_end(&mut data)?;
    if data.len() as u64 > max {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(serde_json::from_slice(&data)?)
}

struct Temporary(PathBuf);
impl Temporary {
    fn create(next_to: &Path, suffix: &str) -> io::Result<(Self, File)> {
        static SERIAL: AtomicUsize = AtomicUsize::new(0);
        let n = SERIAL.fetch_add(1, Ordering::Relaxed);
        let path = next_to.with_file_name(format!(
            ".fr-os-{}-{n}-{}.part{suffix}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)?;
        Ok((Self(path), file))
    }
}
impl Drop for Temporary {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn put(path: &Path, data: &[u8]) -> io::Result<()> {
    let (tmp, mut file) = Temporary::create(path, "")?;
    file.write_all(data)?;
    file.sync_all()?;
    drop(file);
    fs::rename(&tmp.0, path)
}

pub struct Queue {
    pub root: PathBuf,
    local: PathBuf,
    history: PathBuf,
    pub urls: Vec<String>,
}

#[derive(Debug, PartialEq)]
pub enum State {
    Waiting(&'static str),
    Ready(PathBuf),
}

impl Queue {
    pub fn open(root: PathBuf, music: &Path, config: &Path) -> Result<Self> {
        // Remember what *this iPad* requested. Never import unrelated
        // status messages just because they appeared in a shared directory.
        let history = config.join(format!(
            "fripper-{}.json",
            digest(root.as_os_str().as_encoded_bytes())
        ));
        let urls = match small(&history, 128 * 1024) {
            Ok(value) => value
                .as_array()
                .ok_or(LOCAL)?
                .iter()
                .filter_map(Value::as_str)
                .filter(|s| super::online_pages::track_url(s).as_deref() == Some(*s))
                .take(LIMIT)
                .map(str::to_owned)
                .collect(),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
            _ => return Err("The local FRipper request list is unreadable."),
        };
        Ok(Self {
            root,
            local: music.join("FRipper"),
            history,
            urls,
        })
    }

    pub fn submit(&mut self, url: &str) -> Result<()> {
        if super::online_pages::track_url(url).as_deref() != Some(url) {
            return Err("Choose a public track URL.");
        }
        let id = digest(url.as_bytes());
        let requests = self.root.join("Requests");
        safe_dir(&self.root, false).map_err(|_| OFFLINE)?;
        safe_dir(&requests, true).map_err(|_| OFFLINE)?;
        let path = requests.join(format!("{id}.json"));
        let body = json!({"version":1, "id":id, "url":url});
        if cloud(&path) {
            return Err("Request is syncing. Refresh to retry.");
        }
        match small(&path, 4096) {
            Ok(existing) if existing == body => (),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                put(&path, body.to_string().as_bytes())
                    .map_err(|_| "Can’t write the request. Choose a writable shared folder.")?;
            }
            _ => return Err("Request already exists but doesn’t match. Check the shared folder."),
        }
        let mut next = self.urls.clone();
        next.retain(|s| s != url);
        next.insert(0, url.to_owned());
        next.truncate(LIMIT);
        fs::create_dir_all(self.history.parent().ok_or(LOCAL)?).map_err(|_| LOCAL)?;
        put(
            &self.history,
            &serde_json::to_vec(&next).map_err(|_| LOCAL)?,
        )
        .map_err(|_| LOCAL)?;
        self.urls = next;
        Ok(())
    }

    pub fn check(
        &self,
        url: &str,
        playable: impl FnOnce(&Path) -> bool,
        mut progress: impl FnMut(u64, u64) -> bool,
    ) -> Result<State> {
        let id = digest(url.as_bytes());
        safe_dir(&self.root, false).map_err(|_| OFFLINE)?;
        let status = self.root.join("Status");
        match safe_dir(&status, false) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                return Ok(State::Waiting("Queued · waiting for the PC"))
            }
            Err(_) => return Err(OFFLINE),
            _ => (),
        }
        let path = status.join(format!("{id}.json"));
        if cloud(&path) {
            return Ok(State::Waiting("Syncing PC status…"));
        }
        let msg = match small(&path, 16384) {
            Ok(s) => s,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                return Ok(State::Waiting("Queued · waiting for the PC"))
            }
            Err(_) => return Err(INVALID),
        };
        if msg["version"] != 1 || msg["id"].as_str() != Some(&id) {
            return Err(INVALID);
        }
        match msg["state"].as_str() {
            Some("queued") => {
                return Ok(State::Waiting(
                    "Queued · choose an authorized file on the PC",
                ))
            }
            Some("copying") => return Ok(State::Waiting("PC is preparing the audio…")),
            Some("error") => {
                return Err("PC couldn’t prepare this track. Check the FRipper companion.")
            }
            Some("ready") => (),
            _ => return Err(INVALID),
        }
        let ext = msg["ext"]
            .as_str()
            .filter(|s| opendj_engine::decode::EXTENSIONS.contains(s))
            .ok_or(INVALID)?;
        let size = msg["bytes"]
            .as_u64()
            .filter(|n| (1..=MAX_FILE).contains(n))
            .ok_or("Missing or oversized file. Limit is 512 MiB.")?;
        let sha = msg["sha256"]
            .as_str()
            .filter(|h| {
                h.len() == 64
                    && h.bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            })
            .ok_or(INVALID)?;
        let title: String = msg["title"]
            .as_str()
            .unwrap_or("")
            .chars()
            .filter(|c| c.is_alphanumeric() || " -_()".contains(*c))
            .take(42)
            .collect();
        let title = if title.trim().is_empty() {
            "Track"
        } else {
            title.trim()
        };
        let dest = self
            .local
            .join(format!("{title} [{}-{}].{ext}", &id[..10], &sha[..10]));
        safe_dir(&self.local, true).map_err(|_| LOCAL)?;
        let existing = match file_size(&dest) {
            Ok(n) if n == size => true,
            Err(e) if e.kind() == io::ErrorKind::NotFound => false,
            _ => return Err("A different local file has this name. Check Files."),
        };
        let src = if existing {
            dest.clone()
        } else {
            let audio = self.root.join("Audio");
            match safe_dir(&audio, false) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => {
                    return Ok(State::Waiting(PENDING))
                }
                Err(_) => return Err(OFFLINE),
                Ok(()) => (),
            }
            let path = audio.join(format!("{id}.{ext}"));
            if cloud(&path) || file_size(&path).ok() != Some(size) {
                return Ok(State::Waiting(PENDING));
            }
            path
        };
        let mut input = File::open(src).map_err(|_| PENDING)?;
        let mut to = if existing {
            None
        } else {
            Some(Temporary::create(&dest, &format!(".{ext}")).map_err(|_| LOCAL)?)
        };
        let mut hash = Sha256::new();
        let mut bytes = 0;
        let mut chunk = vec![0u8; 128 * 1024];
        loop {
            if !progress(bytes, size) {
                return Err("Transfer stopped.");
            }
            let n = input.read(&mut chunk).map_err(|_| PENDING)?;
            if n == 0 {
                break;
            }
            bytes += n as u64;
            if bytes > size {
                return Err(FAILED);
            }
            hash.update(&chunk[..n]);
            if let Some((_, f)) = &mut to {
                f.write_all(&chunk[..n]).map_err(|_| LOCAL)?;
            }
        }
        if bytes != size || hex(&hash.finalize()) != sha {
            return Err(FAILED);
        }
        // Keep an invalid recording out of the music library even when
        // the bytes match the reply. Preserve the extension for probing.
        let staged = to.as_ref().map_or(&dest, |(tmp, _)| &tmp.0);
        if !playable(staged) {
            return Err(BAD_AUDIO);
        }
        if let Some((tmp, f)) = to {
            f.sync_all().map_err(|_| LOCAL)?;
            drop(f);
            if !progress(size, size) {
                return Err("Transfer stopped.");
            }
            // APFS publishes a complete file exclusively. Never clobber a
            // user's existing file if it appeared during the transfer.
            fs::hard_link(&tmp.0, &dest).map_err(|_| LOCAL)?;
        }
        Ok(State::Ready(dest))
    }
}

fn cloud(path: &Path) -> bool {
    if opendj_engine::scan::is_cloud_only(path)
        || path
            .with_file_name(format!(
                ".{}.icloud",
                path.file_name().unwrap_or_default().to_string_lossy()
            ))
            .is_file()
    {
        super::folder::download(path);
        true
    } else {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const SC: &str = "https://soundcloud.com/skyline/night-train";
    const TIDAL: &str = "https://tidal.com/track/12345";
    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            static N: AtomicUsize = AtomicUsize::new(0);
            let root = std::env::temp_dir().join(format!(
                "frp-test-{}-{}",
                std::process::id(),
                N.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&root).unwrap();
            for d in [
                "exchange",
                "music",
                "config",
                "exchange/Audio",
                "exchange/Status",
            ] {
                fs::create_dir(root.join(d)).unwrap();
            }
            Self(root)
        }
        fn open(&self) -> Queue {
            Queue::open(
                self.0.join("exchange"),
                &self.0.join("music"),
                &self.0.join("config"),
            )
            .unwrap()
        }
        fn post(&self, url: &str, bytes: &[u8]) -> PathBuf {
            let id = digest(url.as_bytes());
            let info = json!({"id":id,"version":1,"title":"../a/b\\c","state":"ready","ext":"wav","bytes":bytes.len(),"sha256":digest(bytes)});
            let status = self.0.join("exchange/Status").join(format!("{id}.json"));
            fs::write(&status, info.to_string()).unwrap();
            fs::write(
                self.0.join("exchange/Audio").join(format!("{id}.wav")),
                bytes,
            )
            .unwrap();
            status
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn track_links_survive_restart_and_deduplicate() {
        let fx = Fixture::new();
        let mut q = fx.open();
        for link in [SC, TIDAL, SC] {
            q.submit(link).unwrap();
        }
        assert_eq!(fx.open().urls, [SC, TIDAL]);
        assert_eq!(fs::read_dir(q.root.join("Requests")).unwrap().count(), 2);
        assert!(q
            .submit("https://soundcloud.com/artist/track/s-secret")
            .is_err());
        assert!(q.submit("https://tidal.com/playlist/abc").is_err());
        assert!(matches!(
            q.check(SC, |_| true, |_, _| true),
            Ok(State::Waiting(_))
        ));
    }
    #[test]
    fn local_publish_is_exclusive_and_abort_removes_partial_audio() {
        let fx = Fixture::new();
        let mut q = fx.open();
        q.submit(SC).unwrap();
        let bytes = vec![4u8; 280_000];
        fx.post(SC, &bytes);
        assert!(q.check(SC, |_| true, |n, _| n < 1000).is_err());
        assert_eq!(fs::read_dir(&q.local).unwrap().count(), 0);
        let State::Ready(path) = q.check(SC, |_| true, |_, _| true).unwrap() else {
            panic!()
        };
        assert_eq!(path.parent(), Some(q.local.as_path()));
        assert_eq!(fs::read(&path).unwrap(), bytes);
        assert_eq!(
            q.check(SC, |_| true, |_, _| true).unwrap(),
            State::Ready(path.clone())
        );
        fs::write(&path, vec![9u8; bytes.len()]).unwrap();
        assert_eq!(q.check(SC, |_| true, |_, _| true), Err(FAILED));
        assert_eq!(fs::read(&path).unwrap()[0], 9);
    }
    #[test]
    fn invalid_audio_is_never_published() {
        let fx = Fixture::new();
        let mut q = fx.open();
        q.submit(SC).unwrap();
        fx.post(SC, b"not music");
        assert_eq!(
            q.check(
                SC,
                |p| {
                    assert_eq!(p.extension().unwrap(), "wav");
                    assert_eq!(fs::read(p).unwrap(), b"not music");
                    false
                },
                |_, _| true
            ),
            Err(BAD_AUDIO)
        );
        assert_eq!(fs::read_dir(&q.local).unwrap().count(), 0);
    }
    #[test]
    fn invalid_replies_never_import() {
        let fx = Fixture::new();
        let mut q = fx.open();
        q.submit(TIDAL).unwrap();
        let path = fx.post(TIDAL, b"simple");
        let msg = small(&path, 4096).unwrap();
        for (key, value) in [
            ("id", json!("other")),
            ("version", json!(2)),
            ("sha256", json!("1".repeat(64))),
            ("ext", json!("../mp3")),
            ("bytes", json!(MAX_FILE + 1)),
        ] {
            let mut wrong = msg.clone();
            wrong[key] = value;
            fs::write(&path, wrong.to_string()).unwrap();
            assert!(q.check(TIDAL, |_| true, |_, _| true).is_err());
        }
        assert_eq!(fs::read_dir(&q.local).unwrap().count(), 0);
    }
    #[cfg(unix)]
    #[test]
    fn refuses_symlinks_outside_the_grant() {
        let fx = Fixture::new();
        let mut q = fx.open();
        std::os::unix::fs::symlink(&q.local, q.root.join("Requests")).unwrap();
        assert!(q.submit(SC).is_err());
    }
}
