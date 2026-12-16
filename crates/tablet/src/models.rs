//! Downloads the stem separation models the first time a deck needs them,
//! checked against the engine's SHA-256 pins. Fast separation uses
//! Spleeter. The optional iOS HQ pass uses Mel-RoFormer and HTDemucs.

use std::io::{Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicI32, AtomicU8, Ordering};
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
const HQ_FILES: [&str; 2] = [MEL_ROFORMER, HTDEMUCS];
static HQ_INSTALLED: AtomicU8 = AtomicU8::new(0);

fn installed(name: &str) {
    if let Some(index) = HQ_FILES.iter().position(|&n| n == name) {
        HQ_INSTALLED.fetch_or(1 << index, Ordering::Relaxed);
    }
}

pub fn hq_needs_download() -> bool {
    cfg!(target_os = "ios") && HQ_INSTALLED.load(Ordering::Relaxed) != 3
}

// The engine serializes downloads. Never report HQ progress as fast progress.
static FAST_DOWNLOAD: AtomicI32 = AtomicI32::new(-1);
static HQ_DOWNLOAD: AtomicI32 = AtomicI32::new(-1);

pub fn fast_download() -> i32 {
    FAST_DOWNLOAD.load(Ordering::Relaxed)
}

pub fn hq_download() -> Option<i32> {
    let pct = HQ_DOWNLOAD.load(Ordering::Relaxed);
    (pct >= 0).then_some(pct)
}

struct DownloadProgress(Option<&'static AtomicI32>);
impl DownloadProgress {
    fn set(&self, pct: i32) {
        if let Some(value) = self.0 {
            value.store(pct, Ordering::Relaxed);
        }
    }
}
impl Drop for DownloadProgress {
    fn drop(&mut self) {
        self.set(-1);
    }
}

/// Lets the engine download a model when it first needs one.
pub fn install() {
    if cfg!(target_os = "ios") {
        for name in HQ_FILES {
            if separation::model(name).is_some() {
                installed(name);
            }
        }
    }
    separation::set_fetch(Box::new(|name, hash, to| {
        let progress = DownloadProgress(match name {
            SPLEETER | SPLEETER_COREML => Some(&FAST_DOWNLOAD),
            MEL_ROFORMER | HTDEMUCS | HTDEMUCS_COREML => Some(&HQ_DOWNLOAD),
            _ => None,
        });
        progress.set(0);
        download(&model_url(name), to, &progress)?;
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
        .timeout_global(Some(Duration::from_secs(15 * 60)))
        .user_agent(format!("openDJ-tablet/{}", env!("CARGO_PKG_VERSION")))
        .build()
        .into();
    let mut response = agent.get(url).call().map_err(|e| e.to_string())?;
    let total = response
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);
    let mut reader = response.body_mut().with_config().limit(1 << 30).reader();
    let mut out = std::fs::File::create(to).map_err(|e| e.to_string())?;
    let mut buf = [0u8; 65536];
    let mut received = 0u64;
    loop {
        let n = reader.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        out.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        received += n as u64;
        if total > 0 {
            progress.set(((received * 100 / total).min(99)) as i32);
        }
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
