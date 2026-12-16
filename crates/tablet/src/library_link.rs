//! A manually paired LAN library. The one plaintext request carries no code.
//! After matching the displayed fingerprint, trust only that library's CA.
use super::online_file;
use opendj_engine::decode::{Decoder, EXTENSIONS};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};
use std::time::Duration;
use ureq::tls::{Certificate, RootCerts, TlsConfig};

type Result<T> = std::result::Result<T, &'static str>;
const MAX_BYTES: u64 = 512 * 1024 * 1024;
const MAX_LIST: u64 = 8 * 1024 * 1024;
const MAX_CA: u64 = 8192;
const ADDRESS: &str = "Enter the PC’s private IPv4 address without a port.";
const CODE: &str = "Enter the 16 hexadecimal characters displayed by Library Link.";
const NETWORK: &str = "Cannot reach Library Link. Check the PC, Wi-Fi and local network access.";
const INVALID: &str = "Invalid Library Link response. Refresh the library.";
const STORAGE: &str = "Cannot save this song. Check the folder and free space.";
const CANCEL: &str = "Library transfer cancelled.";
const CHECKSUM: &str = "File size or checksum mismatch. Refresh the library.";
const AUDIO: &str = "Unsupported audio or too long. Limit is 12 min at 48 kHz or 6 min at 96 kHz.";

pub struct Client {
    agent: ureq::Agent,
    ip: Ipv4Addr,
    bearer: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Song {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub source: String,
    pub ext: String,
    pub bytes: u64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Listing {
    version: u8,
    tracks: Vec<Song>,
}

impl Song {
    fn valid(&self) -> bool {
        let clean = |s: &str| s.chars().count() <= 256 && !s.chars().any(char::is_control);
        self.id.len() == 64
            && self
                .id
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            && clean(&self.title)
            && !self.title.trim().is_empty()
            && clean(&self.artist)
            && matches!(self.source.as_str(), "tidal" | "soundcloud" | "local")
            && EXTENSIONS.contains(&self.ext.as_str())
            && (1..=MAX_BYTES).contains(&self.bytes)
    }

    fn destination(&self, folder: &Path) -> Result<PathBuf> {
        // Check existing parents before creating a missing leaf. Only the
        // protected system aliases used by Apple's sandbox may be traversed.
        if folder
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
        {
            return Err(STORAGE);
        }
        for dir in folder.ancestors() {
            if dir.as_os_str().is_empty() {
                continue;
            }
            #[cfg(target_vendor = "apple")]
            if dir == Path::new("/var") || dir == Path::new("/tmp") {
                continue;
            }
            match dir.symlink_metadata() {
                Ok(m) if m.is_dir() => (),
                Err(e) if e.kind() == io::ErrorKind::NotFound => (),
                // App sandbox ancestors outside the container may be opaque.
                #[cfg(target_os = "ios")]
                Err(e) if dir != folder && e.kind() == io::ErrorKind::PermissionDenied => (),
                _ => return Err(STORAGE),
            }
        }
        fs::create_dir_all(folder).map_err(|_| STORAGE)?;
        if !folder.symlink_metadata().is_ok_and(|m| m.is_dir()) {
            return Err(STORAGE);
        }
        // A changed title must not create a second copy of the same audio.
        let suffix = format!(" [{}].{}", self.id, self.ext);
        for entry in fs::read_dir(folder).map_err(|_| STORAGE)? {
            let entry = entry.map_err(|_| STORAGE)?;
            if entry.file_name().to_string_lossy().ends_with(&suffix) {
                if !entry.file_type().is_ok_and(|ty| ty.is_file()) {
                    return Err(STORAGE);
                }
                return Ok(entry.path());
            }
        }
        let title: String = self
            .title
            .chars()
            .filter(|c| c.is_alphanumeric() || " -_()".contains(*c))
            .take(42)
            .collect();
        let title = if title.trim().is_empty() {
            "Track"
        } else {
            title.trim()
        };
        Ok(folder.join(format!("{title}{suffix}")))
    }
}

fn listing(data: &[u8]) -> Result<Vec<Song>> {
    if data.len() as u64 > MAX_LIST {
        return Err(INVALID);
    }
    let mut response: Listing = serde_json::from_slice(data).map_err(|_| INVALID)?;
    if response.version != 1
        || response.tracks.len() > 5000
        || !response.tracks.iter().all(Song::valid)
    {
        return Err(INVALID);
    }
    let mut seen = HashSet::new();
    response.tracks.retain(|song| seen.insert(song.id.clone()));
    Ok(response.tracks)
}

fn pair(address: &str, code: &str) -> Result<(Ipv4Addr, String)> {
    let ip = address.trim().parse::<Ipv4Addr>().map_err(|_| ADDRESS)?;
    if !ip.is_private() {
        return Err(ADDRESS);
    }
    if code.len() > 64 {
        return Err(CODE);
    }
    let code = code.replace([' ', '-'], "").to_ascii_lowercase();
    if code.len() != 16 || !code.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(CODE);
    }
    Ok((ip, code))
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn agent(ca: Option<&[u8]>) -> ureq::Agent {
    let mut builder = ureq::Agent::config_builder()
        .proxy(None)
        .max_redirects(0)
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(6)))
        .timeout_per_read(Some(Duration::from_secs(12)))
        .timeout_global(Some(Duration::from_secs(if ca.is_some() {
            300
        } else {
            12
        })));
    if let Some(ca) = ca {
        let tls = TlsConfig::builder();
        #[cfg(target_os = "ios")]
        let tls = tls.provider(ureq::tls::TlsProvider::NativeTls);
        let roots = RootCerts::Specific(std::sync::Arc::new(vec![
            Certificate::from_der(ca).to_owned()
        ]));
        builder = builder
            .https_only(true)
            .tls_config(tls.root_certs(roots).build());
    }
    builder.build().into()
}

type Response = ureq::http::Response<ureq::Body>;
fn get(agent: &ureq::Agent, url: String, bearer: Option<&str>) -> Result<Response> {
    let mut req = agent.get(url).header("Accept-Encoding", "identity");
    if let Some(token) = bearer {
        req = req.header("Authorization", token);
    }
    let response = req.call().map_err(|_| NETWORK)?;
    match response.status().as_u16() {
        200 => (),
        401 | 403 => return Err("Library Link denied access. Check the pairing code."),
        404 => return Err("Library item unavailable. Refresh the library."),
        _ => return Err(INVALID),
    }
    if response
        .headers()
        .get("content-encoding")
        .is_some_and(|v| v != "identity")
    {
        return Err(INVALID);
    }
    Ok(response)
}

fn small(mut response: Response, max: u64) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    response
        .body_mut()
        .as_reader()
        .take(max + 1)
        .read_to_end(&mut data)
        .map_err(|_| NETWORK)?;
    if data.is_empty() || data.len() as u64 > max {
        return Err(INVALID);
    }
    Ok(data)
}

fn pinned(ip: Ipv4Addr, code: &str, ca: &[u8]) -> Result<Client> {
    if hex(&Sha256::digest(ca)[..4]) != code[..8] {
        return Err("Library certificate does not match. Check the PC and pairing code.");
    }
    Ok(Client {
        agent: agent(Some(ca)),
        ip,
        bearer: format!("Bearer {}", &code[8..]),
    })
}

impl Client {
    pub fn connect(address: &str, code: &str) -> Result<Self> {
        let (ip, code) = pair(address, code)?;
        let ca = small(
            get(&agent(None), format!("http://{ip}:18742/v1/ca.der"), None)?,
            MAX_CA,
        )?;
        pinned(ip, &code, &ca)
    }

    fn request(&self, path: &str) -> Result<Response> {
        get(
            &self.agent,
            format!("https://{}:18743/v1/{path}", self.ip),
            Some(&self.bearer),
        )
    }

    pub fn list(&self) -> Result<Vec<Song>> {
        listing(&small(self.request("library")?, MAX_LIST)?)
    }

    pub fn fetch(
        &self,
        song: &Song,
        folder: &Path,
        mut progress: impl FnMut(u64, u64) -> bool,
    ) -> Result<PathBuf> {
        if !song.valid() {
            return Err(INVALID);
        }
        if !progress(0, song.bytes) {
            return Err(CANCEL);
        }
        let path = song.destination(folder)?;
        match path.symlink_metadata() {
            Ok(m) if m.is_file() && m.len() == song.bytes => {
                let file = File::open(&path).map_err(|_| STORAGE)?;
                verify(file, io::sink(), song, &mut progress)?;
                validate(&path, song, &mut progress)?;
                return Ok(path);
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => (),
            _ => return Err(STORAGE),
        }
        let mut response = self.request(&format!("audio/{}.{}", song.id, song.ext))?;
        let headers = response.headers();
        if headers.get_all("content-length").iter().count() != 1
            || headers
                .get("content-length")
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.parse::<u64>().ok())
                != Some(song.bytes)
            || headers.contains_key("transfer-encoding")
        {
            return Err(CHECKSUM);
        }
        publish(response.body_mut().as_reader(), song, &path, &mut progress)?;
        Ok(path)
    }
}

fn verify(
    mut source: impl Read,
    mut dest: impl Write,
    song: &Song,
    progress: &mut impl FnMut(u64, u64) -> bool,
) -> Result<()> {
    let mut hash = Sha256::new();
    let mut buf = vec![0; 128 * 1024];
    let mut n = 0u64;
    loop {
        if !progress(n, song.bytes) {
            return Err(CANCEL);
        }
        let got = source.read(&mut buf).map_err(|_| NETWORK)?;
        if got == 0 {
            break;
        }
        n += got as u64;
        if n > song.bytes {
            return Err(CHECKSUM);
        }
        hash.update(&buf[..got]);
        dest.write_all(&buf[..got]).map_err(|_| STORAGE)?;
    }
    if n != song.bytes || hex(&hash.finalize()) != song.id {
        return Err(CHECKSUM);
    }
    Ok(())
}

fn validate(path: &Path, song: &Song, progress: &mut impl FnMut(u64, u64) -> bool) -> Result<()> {
    let mut live = true;
    let mut last = std::time::Instant::now();
    let result = Decoder::validate_file(path, online_file::MAX_FRAMES, |rate, frames| {
        if last.elapsed() >= Duration::from_millis(150) {
            live = progress(song.bytes, song.bytes);
            last = std::time::Instant::now();
        }
        live && online_file::allowed(rate, frames)
    });
    if !live || !progress(song.bytes, song.bytes) {
        return Err(CANCEL);
    }
    result.map_err(|_| AUDIO)
}

struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}
fn publish(
    source: impl Read,
    song: &Song,
    dest: &Path,
    progress: &mut impl FnMut(u64, u64) -> bool,
) -> Result<()> {
    let n = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let tmp = dest.with_file_name(format!(
        ".link-{}-{n}.part.{}",
        std::process::id(),
        song.ext
    ));
    let mut file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&tmp)
        .map_err(|_| STORAGE)?;
    let tmp = Temp(tmp);
    verify(source, &mut file, song, progress)?;
    file.sync_all().map_err(|_| STORAGE)?;
    drop(file);
    validate(&tmp.0, song, progress)?;
    // Publish only complete, decoded audio. A racing file is never replaced.
    fs::hard_link(&tmp.0, dest).map_err(|_| STORAGE)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn private_ip_and_manual_pairing_only() {
        let (ip, code) = pair("192.168.1.25", "BA78-16bf 9AC0-deF1").unwrap();
        assert_eq!(code, "ba7816bf9ac0def1");
        for ip in [
            "127.0.0.1",
            "8.8.8.8",
            "192.168.0.1:80",
            "http://10.1.1.1",
            "172.32.0.1",
            "pc.local",
            "169.254.1.2",
        ] {
            assert_eq!(pair(ip, &code), Err(ADDRESS));
        }
        for bad in ["", "127462", "0123456789abcdeg", "a123456789abcdef22"] {
            assert_eq!(pair("10.2.3.4", bad), Err(CODE));
        }
        assert!(pinned(ip, &code, b"wrong cert").is_err());
        let client = pinned(ip, &code, b"abc").unwrap();
        assert_eq!(client.bearer, "Bearer 9ac0def1");
        let boot = agent(None);
        for config in [boot.config(), client.agent.config()] {
            assert_eq!(config.max_redirects(), 0);
            assert!(config.proxy().is_none());
        }
        let config = client.agent.config();
        assert!(config.https_only());
        assert!(!config.tls_config().disable_verification());
        assert!(
            matches!(config.tls_config().root_certs(),RootCerts::Specific(roots) if roots.len()==1 && roots[0].der()==b"abc")
        );
    }

    #[test]
    fn validate_and_deduplicate_library() {
        let song = json!({"title":"Example","artist":"","source":"local","id":"a".repeat(64),"ext":"wav","bytes":1});
        let data = json!({"version":1,"tracks":[song,song]}).to_string();
        assert_eq!(listing(data.as_bytes()).unwrap().len(), 1);
        for (k, v) in [
            ("id", json!("A".repeat(64))),
            ("bytes", json!(0)),
            ("bytes", json!(MAX_BYTES + 1)),
            ("source", json!("remote")),
            ("ext", json!("../../wav")),
            ("title", json!("t".repeat(257))),
        ] {
            let mut s = song.clone();
            s[k] = v;
            assert!(listing(json!({"version":1,"tracks":[s]}).to_string().as_bytes()).is_err());
        }
        assert!(listing(
            json!({"version":1,"tracks":vec![song;5001]})
                .to_string()
                .as_bytes()
        )
        .is_err());
    }

    fn song(data: &[u8]) -> Song {
        Song {
            id: hex(&Sha256::digest(data)),
            bytes: data.len() as u64,
            title: "../Test title".into(),
            artist: String::new(),
            ext: "wav".into(),
            source: "local".into(),
        }
    }

    #[test]
    fn verify_before_publication_and_reuse() {
        let folder = std::env::temp_dir().join(format!("library-link-{}", std::process::id()));
        fs::create_dir(&folder).unwrap();
        let mut wav=b"RIFF\x24\x02\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0\x77\x01\0\x02\0\x10\0data\0\x02\0\0".to_vec();
        wav.resize(44 + 512, 0);
        let mut track = song(&wav);
        let path = track.destination(&folder).unwrap();
        assert_eq!(path.parent(), Some(folder.as_path()));
        let mut yes = |_, _| true;
        assert_eq!(
            publish(&wav[..], &track, &path, &mut |_, _| false),
            Err(CANCEL)
        );
        assert_eq!(publish(&wav[..256], &track, &path, &mut yes), Err(CHECKSUM));
        let bad = vec![1; wav.len()];
        assert_eq!(publish(&bad[..], &track, &path, &mut yes), Err(CHECKSUM));
        assert_eq!(publish(&bad[..], &song(&bad), &path, &mut yes), Err(AUDIO));
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 0);
        publish(&wav[..], &track, &path, &mut yes).unwrap();
        assert_eq!(publish(&wav[..], &track, &path, &mut yes), Err(STORAGE));
        track.title = "Changed".into();
        assert_eq!(track.destination(&folder).unwrap(), path);
        assert_eq!(fs::read(&path).unwrap(), wav);
        #[cfg(unix)]
        {
            fs::remove_file(&path).unwrap();
            std::os::unix::fs::symlink(&folder, &path).unwrap();
            assert_eq!(track.destination(&folder), Err(STORAGE));
            assert_eq!(track.destination(&path), Err(STORAGE));
            assert_eq!(track.destination(&path.join("nested")), Err(STORAGE));
            assert!(!folder.join("nested").exists());
        }
        fs::remove_dir_all(folder).unwrap();
    }
}
