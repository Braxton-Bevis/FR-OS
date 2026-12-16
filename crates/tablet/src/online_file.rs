//! Validation for a user-supplied direct audio file. Never pass a provider
//! page, private credentials or a URL to the deck, the library or diagnostics.
use std::io::Read;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

pub const MAX_BYTES: usize = 64 * 1024 * 1024;
pub const MAX_FRAMES: usize = 48_000 * 12 * 60;
pub const SIZE: &str = "Choose a file up to 64 MiB and 12 minutes at 48 kHz.";
const LINK: &str = "Use a direct HTTPS audio file on a public host.";
const BLOCKED: &str = "Use the service tab to open that link. Decks accept your own files.";
const SERVICES: &[&str] = &[
    "tidal.com",
    "tidal.net",
    "tidalhifi.com",
    "tidal-cdn.com",
    "tidal.link",
    "soundcloud.com",
    "sndcdn.com",
    "soundcloud.app.goo.gl",
    "soundcloud.cloud",
    "apple.com",
    "mzstatic.com",
    "spotify.com",
    "scdn.co",
    "spotifycdn.com",
    "youtube.com",
    "youtu.be",
    "googlevideo.com",
    "deezer.com",
    "dzcdn.net",
    "beatport.com",
    "beatsource.com",
];

pub struct File {
    pub url: String,
    pub extension: String,
    pub title: String,
}

pub fn parse(input: &str, formats: &[&str]) -> Result<File, &'static str> {
    let url = input.trim();
    if url.len() > 4096 || !url.bytes().all(|b| b.is_ascii_graphic()) || url.contains(['#', '\\']) {
        return Err(LINK);
    }
    let rest = url.strip_prefix("https://").ok_or(LINK)?;
    let (authority, path) = rest.split_once('/').ok_or(LINK)?;
    let host = authority
        .strip_suffix(":443")
        .unwrap_or(authority)
        .to_ascii_lowercase();
    if host.len() > 253
        || !host.contains('.')
        || host.split('.').any(|part| {
            part.is_empty()
                || part.len() > 63
                || part.starts_with('-')
                || part.ends_with('-')
                || !part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
    {
        return Err(LINK);
    }
    let tld = host.rsplit('.').next().unwrap_or_default();
    if tld.len() < 2
        || !tld.bytes().all(|b| b.is_ascii_alphabetic())
        || matches!(
            tld,
            "localhost" | "local" | "internal" | "home" | "lan" | "arpa" | "onion"
        )
    {
        return Err(LINK);
    }
    if SERVICES
        .iter()
        .any(|s| host == *s || host.strip_suffix(s).is_some_and(|p| p.ends_with('.')))
    {
        return Err(BLOCKED);
    }
    let path = path.split('?').next().unwrap_or_default();
    let (name, ext) = path
        .rsplit('/')
        .next()
        .and_then(|p| p.rsplit_once('.'))
        .ok_or(LINK)?;
    let extension = ext.to_ascii_lowercase();
    if name.is_empty() || !formats.contains(&extension.as_str()) {
        return Err("Choose an audio file with an extension like .mp3 or .wav.");
    }
    let title = name.replace("%20", " ").chars().take(80).collect();
    Ok(File {
        url: url.to_owned(),
        extension,
        title,
    })
}

pub fn allowed(rate: u32, frames: usize) -> bool {
    (8_000..=96_000).contains(&rate) && frames <= MAX_FRAMES && frames <= rate as usize * 720
}

pub fn read_audio(
    mut reader: impl Read,
    expected: Option<usize>,
    stop: &AtomicBool,
    bytes: &AtomicUsize,
) -> Result<Vec<u8>, &'static str> {
    if expected.is_some_and(|size| size > MAX_BYTES) {
        return Err(SIZE);
    }
    let mut out = Vec::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        if stop.load(Ordering::Relaxed) {
            return Err("Cancelled.");
        }
        let n = reader
            .read(&mut buf)
            .map_err(|_| "Transfer failed. Try the link again.")?;
        if n == 0 {
            break;
        }
        if n > MAX_BYTES - out.len() {
            return Err(SIZE);
        }
        out.extend_from_slice(&buf[..n]);
        bytes.store(out.len(), Ordering::Relaxed);
    }
    if out.is_empty() || expected.is_some_and(|n| n != out.len()) {
        return Err("The download was incomplete.");
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn strips_query_from_title() {
        let f = parse(
            " https://example.org:443/a/Club%20Mix.MP3?key=123 ",
            &["mp3"],
        )
        .unwrap();
        assert_eq!(f.title, "Club Mix");
        assert_eq!(f.extension, "mp3");
        assert!(f.url.ends_with("?key=123"));
    }
    #[test]
    fn rejects_service_links_local_addresses_and_unrelated_formats() {
        for url in [
            "https://listen.tidal.com/file.mp3",
            "https://a.TIDALHIFI.com/x.mp3",
            "https://soundcloud.com/test.mp3",
            "https://a.sndcdn.com/audio.mp3",
            "https://user:pwd@example.org/x.mp3",
            "https://example.org:8080/x.mp3",
            "http://example.org/test.mp3",
            "https://127.0.0.1/a.mp3",
            "https://[::1]/a.mp3",
            "https://desk.local/a.mp3",
            "https://x.home.arpa/a.mp3",
            "https://example.org/index.m3u8?filename=x.mp3",
            "https://example.org/a.mp3#bad",
            "https://example.org/a\nx.mp3",
            "https://example.org/a.html",
        ] {
            assert!(parse(url, &["mp3"]).is_err(), "{url}");
        }
    }
    #[test]
    fn checks_duration_and_memory_independently() {
        assert!(allowed(48000, MAX_FRAMES));
        assert!(!allowed(44100, 44100 * 720 + 1));
        assert!(!allowed(96000, MAX_FRAMES + 1));
        assert!(!allowed(0, 100));
    }
    #[test]
    fn checks_body_and_cancellation() {
        let stop = AtomicBool::new(false);
        let bytes = AtomicUsize::new(0);
        let read = |n| read_audio(&b"abc"[..], n, &stop, &bytes);
        assert_eq!(read(None).unwrap(), b"abc");
        assert_eq!(bytes.load(Ordering::Relaxed), 3);
        assert!(read(Some(4)).is_err());
        assert!(read(Some(MAX_BYTES + 1)).is_err());
        stop.store(true, Ordering::Relaxed);
        assert!(read(None).is_err());
    }
}
