//! Downloads the stem separation models the first time a deck needs them,
//! checked against the engine's SHA-256 pins. Both players default to
//! Spleeter. Only explicit HQ uses HTDemucs and the iOS vocal model.

use std::io::{Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU8, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use opendj_engine::separation::{
    self, HTDEMUCS, HTDEMUCS_COREML, MEL_ROFORMER, SPLEETER, SPLEETER_COREML,
};
use sha2::{Digest, Sha256};

/// Where the models are published (the desktop's `MODELS_URL`).
const MODELS_URL: &str = "https://github.com/openwave-studio/opendj/releases/download/stem-models";
const MEL_URL: &str = "https://huggingface.co/mlx-community/mel-roformer-kim-vocal-2-mlx/resolve/64cbfcb004e39430e5f584552c05949440ec39ce/model.safetensors";

fn model_url(name: &str) -> String {
    match name {
        MEL_ROFORMER => MEL_URL.into(),
        _ => format!("{MODELS_URL}/{name}"),
    }
}

// Never probe the filesystem from the frame loop or a controller callback.
pub(crate) const ON_DEMAND: bool = cfg!(any(target_os = "ios", windows));
static FAST_INSTALLED: AtomicBool = AtomicBool::new(false);
const HQ_FILES: [&str; 2] = [MEL_ROFORMER, HTDEMUCS];
const WINDOWS_HQ: u8 = 1 << 1;
const IOS_HQ: u8 = WINDOWS_HQ | 1;

fn required_models() -> u8 {
    if cfg!(windows) {
        WINDOWS_HQ
    } else if cfg!(target_os = "ios") {
        IOS_HQ
    } else {
        0
    }
}
static HQ_INSTALLED: AtomicU8 = AtomicU8::new(0);

fn installed(name: &str) {
    if matches!(name, SPLEETER | SPLEETER_COREML) {
        FAST_INSTALLED.store(true, Ordering::Relaxed);
    }
    if let Some(index) = HQ_FILES.iter().position(|&n| n == name) {
        HQ_INSTALLED.fetch_or(1 << index, Ordering::Relaxed);
    }
}

pub fn fast_needs_download() -> bool {
    ON_DEMAND && !FAST_INSTALLED.load(Ordering::Relaxed)
}

pub fn hq_needs_download() -> bool {
    let required = required_models();
    HQ_INSTALLED.load(Ordering::Relaxed) & required != required
}

// The engine serializes downloads. Never report HQ progress as fast progress.
static FAST_DOWNLOAD: AtomicI32 = AtomicI32::new(-1);
static HQ_DOWNLOAD: Mutex<Option<(u8, Phase)>> = Mutex::new(None);

pub fn fast_download() -> i32 {
    FAST_DOWNLOAD.load(Ordering::Relaxed)
}

#[derive(Clone, Copy)]
enum Phase {
    Connecting,
    Receiving(i32),
    Verifying,
}

fn display(part: u8, phase: Phase) -> (String, f32) {
    match phase {
        Phase::Connecting => ("Connect…".into(), -1.),
        Phase::Verifying => ("Verify…".into(), 1.),
        Phase::Receiving(pct) => {
            let prefix = if part == 0 {
                "↓".to_string()
            } else {
                format!("↓{part}/2 ")
            };
            let text = if pct == 0 {
                "<1%".into()
            } else {
                format!("{pct}%")
            };
            (format!("{prefix}{text}"), pct as f32 / 100.)
        }
    }
}

pub fn hq_download() -> Option<(String, f32)> {
    let (part, phase) = (*HQ_DOWNLOAD.lock().unwrap())?;
    Some(display(part, phase))
}

struct DownloadProgress<'a>(&'a str);

impl DownloadProgress<'_> {
    fn set(&self, phase: Option<Phase>) {
        match self.0 {
            SPLEETER | SPLEETER_COREML => FAST_DOWNLOAD.store(
                match phase {
                    None => -1,
                    Some(Phase::Connecting) => 0,
                    Some(Phase::Receiving(pct)) => pct,
                    Some(Phase::Verifying) => 99,
                },
                Ordering::Relaxed,
            ),
            MEL_ROFORMER | HTDEMUCS | HTDEMUCS_COREML => {
                let part = match self.0 {
                    MEL_ROFORMER => 1,
                    HTDEMUCS if cfg!(target_os = "ios") => 2,
                    _ => 0,
                };
                *HQ_DOWNLOAD.lock().unwrap() = phase.map(|p| (part, p));
            }
            _ => {}
        }
    }
}
impl Drop for DownloadProgress<'_> {
    fn drop(&mut self) {
        self.set(None);
    }
}

/// Lets the engine download a model when it first needs one.
pub fn install() {
    if ON_DEMAND {
        for name in [SPLEETER, SPLEETER_COREML] {
            if (name == SPLEETER || cfg!(target_vendor = "apple"))
                && separation::model(name).is_some()
            {
                installed(name);
            }
        }
    }
    for (index, name) in HQ_FILES.iter().enumerate() {
        if required_models() & (1 << index) != 0 && separation::model(name).is_some() {
            installed(name);
        }
    }
    separation::set_fetch(Box::new(|name, hash, to| {
        let progress = DownloadProgress(name);
        progress.set(Some(Phase::Connecting));
        download(&model_url(name), to, &progress)?;
        progress.set(Some(Phase::Verifying));
        check(to, hash)?;
        installed(name);
        Ok(())
    }));
}

fn download(url: &str, to: &Path, progress: &DownloadProgress) -> Result<(), String> {
    let builder = ureq::Agent::config_builder();
    #[cfg(target_os = "ios")]
    let builder = builder.tls_config(
        ureq::tls::TlsConfig::builder()
            .provider(ureq::tls::TlsProvider::NativeTls)
            .root_certs(ureq::tls::RootCerts::PlatformVerifier)
            .build(),
    );
    let agent: ureq::Agent = builder
        // The large weights may take minutes on a slow link. A stalled
        // socket should still return a retry prompt within seconds.
        .timeout_resolve(Some(Duration::from_secs(15)))
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .timeout_per_read(Some(Duration::from_secs(45)))
        .timeout_global(Some(Duration::from_secs(15 * 60)))
        .user_agent(format!("openDJ-tablet/{}", env!("CARGO_PKG_VERSION")))
        .build()
        .into();
    let mut response = agent.get(url).call().map_err(|e| e.to_string())?;
    // Redirected CDN responses can omit Content-Length. A pinned model
    // still has a known byte count, and SHA-256 remains the final check.
    let total = response
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<u64>().ok())
        .filter(|&n| n > 0)
        .or_else(|| separation::model_size(progress.0));
    let mut reader = response.body_mut().with_config().limit(1 << 30).reader();
    let mut out = std::fs::File::create(to).map_err(|e| e.to_string())?;
    let mut buf = [0u8; 65536];
    let mut received = 0u64;
    let mut previous = -1;
    loop {
        let n = reader.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        out.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        received += n as u64;
        if let Some(total) = total {
            let pct = (received * 100 / total).min(99) as i32;
            if pct != previous {
                progress.set(Some(Phase::Receiving(pct)));
                previous = pct;
            }
        }
    }
    out.flush().map_err(|e| e.to_string())?;
    if separation::model_size(progress.0).is_some_and(|size| size != received) {
        return Err("incomplete model download".into());
    }
    Ok(())
}

/// The file's SHA-256 must be `want` (hex). The stem models are all pinned
/// by SHA-256.
fn check(file: &Path, want: &str) -> Result<(), String> {
    let got = sha256(file)?;
    if got.eq_ignore_ascii_case(want) {
        Ok(())
    } else {
        Err("the download is damaged (checksum mismatch)".into())
    }
}

fn sha256(file: &Path) -> Result<String, String> {
    let mut f = std::fs::File::open(file).map_err(|e| e.to_string())?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = f.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transfer_has_distinct_phases_and_clears_on_error() {
        let fail = || -> Result<(), ()> {
            let transfer = DownloadProgress(MEL_ROFORMER);
            transfer.set(Some(Phase::Connecting));
            assert_eq!(hq_download(), Some(("Connect…".into(), -1.)));
            transfer.set(Some(Phase::Receiving(0)));
            assert_eq!(hq_download(), Some(("↓1/2 <1%".into(), 0.)));
            transfer.set(Some(Phase::Receiving(55)));
            assert_eq!(hq_download(), Some(("↓1/2 55%".into(), 0.55)));
            assert_eq!(fast_download(), -1);
            transfer.set(Some(Phase::Verifying));
            assert_eq!(hq_download(), Some(("Verify…".into(), 1.)));
            Err(())
        };
        assert!(fail().is_err());
        assert_eq!(hq_download(), None);
        assert_eq!(display(2, Phase::Receiving(77)).0, "↓2/2 77%");
    }

    #[test]
    fn fast_downloads_have_exact_lengths_even_without_response_headers() {
        assert_eq!(separation::model_size(SPLEETER), Some(78_607_352));
        assert_eq!(separation::model_size(SPLEETER_COREML), Some(72_631_683));
    }

    #[test]
    fn only_vocal_model_uses_the_pinned_hugging_face_revision() {
        assert_eq!(model_url(MEL_ROFORMER), MEL_URL);
        for name in [HTDEMUCS, SPLEETER, SPLEETER_COREML] {
            assert_eq!(model_url(name), format!("{MODELS_URL}/{name}"));
        }
    }

    #[test]
    fn checks_the_hash() {
        let file = std::env::temp_dir().join(format!("opendj-tablet-model-{}", std::process::id()));
        std::fs::write(&file, b"abc").unwrap();
        let abc = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert!(check(&file, abc).is_ok());
        assert!(check(&file, &abc.to_uppercase()).is_ok());
        assert!(check(&file, "00").is_err());
        let _ = std::fs::remove_file(file);
    }
}

#[cfg(all(test, windows))]
#[test]
fn windows_hq_only_requires_htdemucs() {
    assert_eq!(
        required_models(),
        1 << HQ_FILES.iter().position(|name| *name == HTDEMUCS).unwrap()
    );
    assert_eq!(separation::model_size(HTDEMUCS), Some(84_030_696));
}
