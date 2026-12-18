//! Chromatic one-shots. User-selected audio is decoded off the mixer thread,
//! converted to mono and stored in Application Support outside DJ music.
//! Only poll() can install a sound, so a delayed read can't steal the keyboard.
#[cfg(target_os = "ios")]
mod ios;

use opendj_engine::{paths, producer::Producer};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, Sender, TryRecvError},
};

const EXT: &str = "frsound";
const MAX_FRAMES: usize = 10 * 192_000;
const FORMAT: &[u8; 4] = b"FRK1";
const UNAVAILABLE: &str = "Can't read this sound";
const INVALID: &str = "Invalid keyboard sound";

struct Clip {
    rate: u32,
    data: Box<[f32]>,
}

enum Reply {
    Files(Vec<String>),
    Load(usize, Clip),
    #[cfg(any(windows, test, target_os = "ios"))]
    Add(String, Clip),
    Removed(usize),
    #[cfg(any(windows, test, target_os = "ios"))]
    Cancelled,
}
type ReplyTx = Sender<Result<Reply, String>>;

pub enum Change {
    List,
    Loaded(usize),
    Removed(usize),
}

#[derive(Default)]
pub struct Bank {
    names: Vec<String>,
    pending: Option<Receiver<Result<Reply, String>>>,
    activate: bool,
}

fn folder() -> Result<PathBuf, String> {
    let path = paths::config_base()
        .ok_or("No sound storage")?
        .join(paths::app_folder_name())
        .join("Keyboard");
    fs::create_dir_all(&path).map_err(|_| "Can't open sound library")?;
    Ok(path)
}

fn files(path: &Path) -> Result<Vec<String>, String> {
    let mut names = Vec::new();
    for entry in fs::read_dir(path)
        .map_err(|_| "Can't open sound library")?
        .flatten()
    {
        let file = entry.path();
        if file.extension().is_some_and(|s| s == EXT)
            && entry.file_type().is_ok_and(|t| t.is_file())
        {
            if let Some(stem) = file.file_stem().and_then(|s| s.to_str()) {
                names.push(stem.to_string());
            }
        }
    }
    names.sort_by_cached_key(|s| s.to_lowercase());
    Ok(names)
}

fn dispatch(tx: ReplyTx, job: impl FnOnce() -> Result<Reply, String> + Send + 'static) {
    // A failed spawn drops tx; poll() reports it as an interrupted job.
    let _ = std::thread::Builder::new()
        .name("Keyboard sound".into())
        .spawn(move || {
            let _ = tx.send(job());
        });
}

impl Bank {
    fn begin(&mut self) -> ReplyTx {
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        self.activate = true;
        tx
    }

    pub fn busy(&self) -> bool {
        self.pending.is_some()
    }

    /// Let an already requested file operation finish, without changing
    /// the playable instrument if another patch was chosen in the meantime.
    pub fn cancel(&mut self) {
        self.activate = false;
    }

    pub fn names(&self) -> Vec<String> {
        self.names.clone()
    }

    pub fn open(&mut self) {
        if !self.busy() {
            dispatch(self.begin(), || files(&folder()?).map(Reply::Files));
        }
    }

    pub fn import(&mut self) {
        if !self.busy() {
            let tx = self.begin();
            #[cfg(target_os = "ios")]
            ios::pick(tx);
            #[cfg(windows)]
            dispatch(tx, || {
                let Some(path) = rfd::FileDialog::new()
                    .set_title("Choose a keyboard sound · audio up to 10 seconds")
                    .add_filter("Audio", opendj_engine::decode::EXTENSIONS)
                    .pick_file()
                else {
                    return Ok(Reply::Cancelled);
                };
                let (name, clip) = convert::read(&path, || Err("Use an audio file".into()))?;
                let name = convert::save(&folder()?, &name, &clip)?;
                Ok(Reply::Add(name, clip))
            });
            #[cfg(not(any(windows, target_os = "ios")))]
            let _ = tx.send(Err("Import on iPhone, iPad or Windows".into()));
        }
    }

    pub fn select(&mut self, index: usize) {
        if self.busy() {
            return;
        }
        if let Some(name) = self.names.get(index).cloned() {
            dispatch(self.begin(), move || {
                let clip = read_sound(&folder()?.join(format!("{name}.{EXT}")))?;
                Ok(Reply::Load(index, clip))
            });
        }
    }

    /// Remove only the app's converted copy. Existing notes and loops
    /// can still use their current sound until the next sample is loaded.
    pub fn remove(&mut self, index: usize) {
        if self.busy() {
            return;
        }
        if let Some(name) = self.names.get(index).cloned() {
            dispatch(self.begin(), move || {
                fs::remove_file(folder()?.join(format!("{name}.{EXT}")))
                    .map_err(|_| "Can't remove sound")?;
                Ok(Reply::Removed(index))
            });
        }
    }

    pub fn poll(&mut self, p: &Producer) -> Option<Result<Change, String>> {
        self.receive(p.enabled(), |clip| p.sample(0, clip.data, clip.rate as f32))
    }

    fn receive(
        &mut self,
        enabled: bool,
        install: impl FnOnce(Clip) -> bool,
    ) -> Option<Result<Change, String>> {
        let rx = self.pending.as_ref()?;
        #[cfg(target_os = "ios")]
        ios::check_picker();
        let msg = match rx.try_recv() {
            Ok(value) => value,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Err("Sound load interrupted".into()),
        };
        self.pending = None;
        let (index, clip) = match msg {
            Ok(Reply::Load(index, clip)) => (index, clip),
            #[cfg(any(windows, test, target_os = "ios"))]
            Ok(Reply::Add(name, clip)) => {
                let key = name.to_lowercase();
                let i = self.names.partition_point(|s| s.to_lowercase() < key);
                self.names.insert(i, name);
                (i, clip)
            }
            Ok(Reply::Files(names)) => {
                self.names = names;
                return Some(Ok(Change::List));
            }
            Ok(Reply::Removed(i)) => {
                self.names.remove(i);
                return Some(Ok(Change::Removed(i)));
            }
            #[cfg(any(windows, test, target_os = "ios"))]
            Ok(Reply::Cancelled) => return Some(Ok(Change::List)),
            Err(e) => return Some(Err(e)),
        };
        Some(if !self.activate || !enabled {
            Ok(Change::List)
        } else if install(clip) {
            Ok(Change::Loaded(index))
        } else {
            Err("Sampler busy · retry".into())
        })
    }
}

fn read_sound(path: &Path) -> Result<Clip, String> {
    let meta = fs::symlink_metadata(path).map_err(|_| UNAVAILABLE)?;
    if !meta.is_file() || meta.len() > (8 + MAX_FRAMES * 4) as u64 {
        return Err(INVALID.into());
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    fs::File::open(path)
        .and_then(|file| {
            file.take((MAX_FRAMES * 4 + 9) as u64)
                .read_to_end(&mut bytes)
        })
        .map_err(|_| UNAVAILABLE)?;
    if bytes.len() < 12 || bytes.len() % 4 != 0 || &bytes[..4] != FORMAT {
        return Err(INVALID.into());
    }
    let rate = u32::from_le_bytes(bytes[4..8].try_into().unwrap());
    let frames = (bytes.len() - 8) / 4;
    if !(8_000..=192_000).contains(&rate)
        || !(rate as usize / 500..=rate as usize * 10).contains(&frames)
    {
        return Err(INVALID.into());
    }
    let mut data = Vec::with_capacity(frames);
    for b in bytes[8..].chunks_exact(4) {
        let x = f32::from_le_bytes(b.try_into().unwrap());
        if !x.is_finite() || x.abs() > 1. {
            return Err(INVALID.into());
        }
        data.push(x);
    }
    Ok(Clip {
        rate,
        data: data.into_boxed_slice(),
    })
}

#[cfg(any(windows, test, target_os = "ios"))]
mod convert {
    use super::*;
    use opendj_engine::decode::Decoder;
    use std::io::Write;
    use tempfile::NamedTempFile;

    const LIMIT: &str = "Use audio up to 10 seconds";

    pub(super) fn read(
        path: &Path,
        render: impl FnOnce() -> Result<Clip, String>,
    ) -> Result<(String, Clip), String> {
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Sample");
        const AUDIO_LIMIT: u64 = 16 * 1024 * 1024;
        const BANK_LIMIT: u64 = 64 * 1024 * 1024;
        let meta = fs::symlink_metadata(path).map_err(|_| UNAVAILABLE)?;
        if !meta.is_file() {
            return Err(UNAVAILABLE.into());
        }
        let mut file = fs::File::open(path).map_err(|_| UNAVAILABLE)?;
        let len = file.metadata().map_err(|_| UNAVAILABLE)?.len();
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        if ext.eq_ignore_ascii_case("sf2") || ext.eq_ignore_ascii_case("dls") {
            if len > BANK_LIMIT {
                return Err("Use a bank up to 64 MB".into());
            }
            let mut header = [0; 12];
            let expected = if ext.eq_ignore_ascii_case("sf2") {
                b"sfbk"
            } else {
                b"DLS "
            };
            if file.read_exact(&mut header).is_err()
                || &header[..4] != b"RIFF"
                || &header[8..] != expected
                || u32::from_le_bytes(header[4..8].try_into().unwrap()) as u64 + 8 != len
                || len <= 12
            {
                return Err("Invalid sound bank".into());
            }
            let name = format!("{} · P0", stem.chars().take(39).collect::<String>());
            return Ok((name, render()?));
        }
        if len > AUDIO_LIMIT {
            return Err("Use audio up to 16 MB".into());
        }
        let mut bytes = Vec::with_capacity(len as usize);
        file.take(AUDIO_LIMIT + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| UNAVAILABLE)?;
        if bytes.len() as u64 != len || bytes.is_empty() {
            return Err(UNAVAILABLE.into());
        }
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("sample");
        Ok((stem.to_string(), decode(name, bytes)?))
    }

    fn decode(name: &str, bytes: Vec<u8>) -> Result<Clip, String> {
        let decoder = Decoder::open_memory_bounded(name, bytes, MAX_FRAMES)
            .map_err(|_| "Use a short WAV, AIFF, FLAC or MP3")?;
        let mut data = Vec::new();
        let mut err = "Can't decode sound";
        let (rate, _) = decoder
            .stream(|rate, stereo| {
                if !(8_000..=192_000).contains(&rate) {
                    err = "Unsupported sample rate";
                    return false;
                }
                if data.len() + stereo.len() / 2 > rate as usize * 10 {
                    err = LIMIT;
                    return false;
                }
                data.extend(stereo.chunks_exact(2).map(|p| p[0] * 0.5 + p[1] * 0.5));
                true
            })
            .map_err(|_| err)?;
        prepare(rate, data)
    }

    pub(super) fn prepare(rate: u32, mut data: Vec<f32>) -> Result<Clip, String> {
        if !(8_000..=192_000).contains(&rate) || data.len() > 10 * rate as usize {
            return Err(LIMIT.into());
        }
        if data.len() < rate as usize / 500 || !data.iter().all(|x| x.is_finite()) {
            return Err(INVALID.into());
        }
        let peak = data.iter().fold(0.0f32, |a, x| a.max(x.abs()));
        if peak < 1e-5 {
            return Err("Silent sample · check file".into());
        }
        // Preserve quiet dynamics, cap hot sources, avoid abrupt edges.
        let gain = (0.88 / peak).min(2.);
        let count = data.len() - 1;
        for (i, value) in data.iter_mut().enumerate() {
            let attack = (i as f32 * 2_000. / rate as f32).min(1.);
            let tail = ((count - i) as f32 * 250. / rate as f32).min(1.);
            *value *= gain * attack * tail;
        }
        Ok(Clip {
            rate,
            data: data.into_boxed_slice(),
        })
    }

    pub(super) fn save(dir: &Path, name: &str, clip: &Clip) -> Result<String, String> {
        let err = "Can't save sound · check space";
        let name: String = name
            .chars()
            .filter(|c| {
                !c.is_control()
                    && !matches!(c, '/' | '\\' | ':' | '<' | '>' | '"' | '|' | '?' | '*')
            })
            .take(48)
            .collect();
        let name = name.trim_matches(|c: char| c.is_whitespace() || c == '.');
        let name = if name.is_empty() { "Sample" } else { name };
        let mut file = NamedTempFile::new_in(dir).map_err(|_| err)?;
        {
            let mut dst = std::io::BufWriter::new(file.as_file_mut());
            dst.write_all(FORMAT).map_err(|_| err)?;
            dst.write_all(&clip.rate.to_le_bytes()).map_err(|_| err)?;
            for x in &clip.data {
                dst.write_all(&x.to_le_bytes()).map_err(|_| err)?;
            }
            dst.flush().map_err(|_| err)?;
        }
        for n in 1..=999 {
            let title = if n == 1 {
                name.to_string()
            } else {
                format!("{name} ({n})")
            };
            match file.persist_noclobber(dir.join(format!("{title}.{EXT}"))) {
                Ok(_) => return Ok(title),
                Err(e) if e.error.kind() == std::io::ErrorKind::AlreadyExists => file = e.file,
                Err(_) => return Err(err.into()),
            }
        }
        Err("Too many sounds with this name".into())
    }
}

#[cfg(test)]
mod tests;
