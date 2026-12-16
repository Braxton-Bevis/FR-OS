//! Downloads the stem separation models the first time a deck needs them,
//! from the same place the desktop app gets them, checked against the
//! hashes the engine knows them by. Fast separation uses Spleeter on
//! demand, with HTDemucs available separately for high quality.

use std::io::{Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicI32, Ordering};
use std::time::Duration;

use sha2::{Digest, Sha256};

/// Where the models are published (the desktop's `MODELS_URL`).
const MODELS_URL: &str = "https://github.com/openwave-studio/opendj/releases/download/stem-models";

// The engine serializes model downloads. Only report the initial model,
// so an unrelated HQ request cannot look like the pending fast model.
static FAST_DOWNLOAD: AtomicI32 = AtomicI32::new(-1);

pub fn fast_download() -> i32 {
    FAST_DOWNLOAD.load(Ordering::Relaxed)
}

struct DownloadProgress(bool);
impl Drop for DownloadProgress {
    fn drop(&mut self) {
        if self.0 {
            FAST_DOWNLOAD.store(-1, Ordering::Relaxed);
        }
    }
}

/// Lets the engine download a model when it first needs one.
pub fn install() {
    opendj_engine::separation::set_fetch(Box::new(|name, hash, to| {
        use opendj_engine::separation::{SPLEETER, SPLEETER_COREML};
        let progress = DownloadProgress(matches!(name, SPLEETER | SPLEETER_COREML));
        if progress.0 {
            FAST_DOWNLOAD.store(0, Ordering::Relaxed);
        }
        download(&format!("{MODELS_URL}/{name}"), to, progress.0)?;
        check(to, hash)
    }));
}

fn download(url: &str, to: &Path, fast: bool) -> Result<(), String> {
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
        if fast && total > 0 {
            FAST_DOWNLOAD.store(
                ((received * 100 / total).min(100)) as i32,
                Ordering::Relaxed,
            );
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
