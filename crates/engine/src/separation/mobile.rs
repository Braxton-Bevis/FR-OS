//! Capture preferences once per loaded track. A switch in Settings must not
//! change a running job, its retry, or the key of the cache it writes.
use std::sync::atomic::{AtomicU8, Ordering};

static CONFIG: AtomicU8 = AtomicU8::new(0);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StemOptions {
    pub studio: bool,
    pub whole_track: bool,
    pub cpu: bool,
}

impl StemOptions {
    pub fn install(self) {
        CONFIG.store(self.bits(), Ordering::Relaxed);
    }
    pub fn current() -> Self {
        Self::decode(CONFIG.load(Ordering::Relaxed))
    }
    fn bits(self) -> u8 {
        self.studio as u8 | ((self.cpu as u8) << 1) | ((self.whole_track as u8) << 2)
    }
    fn decode(bits: u8) -> Self {
        Self {
            studio: bits & 1 != 0,
            cpu: bits & 2 != 0,
            whole_track: bits & 4 != 0,
        }
    }
    // Readiness changes publication only. Keep a usable cache across that switch.
    pub(crate) fn marker(self) -> &'static [u8] {
        match (self.studio, self.cpu) {
            (false, false) => b"hq",
            (true, false) => b"studio",
            (false, true) => b"hq-cpu",
            (true, true) => b"studio-cpu",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn settings_roundtrip_and_only_signal_changes_require_new_audio() {
        for bits in 0..8 {
            let prefs = StemOptions::decode(bits);
            assert_eq!(prefs.bits(), bits);
            assert_eq!(prefs.marker(), StemOptions::decode(bits ^ 4).marker());
            assert_ne!(prefs.marker(), StemOptions::decode(bits ^ 1).marker());
            assert_ne!(prefs.marker(), StemOptions::decode(bits ^ 2).marker());
        }
    }
}
