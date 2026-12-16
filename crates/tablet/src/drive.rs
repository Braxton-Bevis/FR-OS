//! Compare only public volume metadata and the authorized folder's read
//! access. The file provider can hide a volume or transiently fail a probe.
use std::collections::BTreeMap;
use std::path::PathBuf;

pub type Volumes = BTreeMap<PathBuf, String>;

/// Prefer the actual volume label for removable media. iCloud and local
/// folders should retain their own names instead of the system data volume.
pub fn label(external: bool, volume: Option<String>, folder: Option<String>) -> Option<String> {
    volume
        .filter(|name| external && !name.trim().is_empty())
        .or_else(|| folder.filter(|name| !name.trim().is_empty()))
}

#[derive(Debug, PartialEq)]
pub enum Change {
    Attached(String),
    Removed(String),
    Unavailable,
    Recovered,
}

#[derive(Default)]
pub struct Watch {
    volumes: Volumes,
    misses: u8,
    offline: bool,
    awaiting_restore: bool,
}

impl Watch {
    /// Startup could not open the saved bookmark. If the next read succeeds,
    /// a rescan is still needed even without two consecutive failures.
    pub fn awaiting_restore() -> Self {
        Self {
            awaiting_restore: true,
            ..Self::default()
        }
    }

    pub fn reset(&mut self) {
        self.awaiting_restore = false;
        self.misses = 0;
        self.offline = false;
    }

    pub fn update(&mut self, snapshot: Option<Volumes>, readable: Option<bool>) -> Option<Change> {
        let mut changed = None;
        // A nil result is not evidence that every drive was ejected.
        if let Some(next) = snapshot {
            if let Some((_, name)) = next
                .iter()
                .find(|(path, _)| !self.volumes.contains_key(*path))
            {
                changed = Some(Change::Attached(name.clone()));
            } else if let Some((_, name)) = self
                .volumes
                .iter()
                .find(|(path, _)| !next.contains_key(*path))
            {
                changed = Some(Change::Removed(name.clone()));
            }
            self.volumes = next;
        }
        match readable {
            Some(false) => {
                self.misses = self.misses.saturating_add(1);
                if self.misses >= 2 && !self.offline {
                    self.offline = true;
                    return Some(Change::Unavailable);
                }
                // Prefer one source alert over a second generic eject notice.
                if matches!(changed, Some(Change::Removed(_))) {
                    return None;
                }
            }
            Some(true) => {
                self.misses = 0;
                if self.offline || self.awaiting_restore {
                    self.reset();
                    return Some(Change::Recovered);
                }
            }
            None => self.reset(),
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn connected() -> Option<Volumes> {
        Some([(PathBuf::from("/test"), "MUSIC".into())].into())
    }

    #[test]
    fn names_distinguish_the_usb_volume_from_a_folder() {
        let usb = Some("MY DJ USB".into());
        let music = Some("Contents".into());
        assert_eq!(label(true, usb.clone(), music.clone()), usb);
        assert_eq!(label(false, Some("Data".into()), music.clone()), music);
        assert_eq!(label(true, Some("  ".into()), music.clone()), music);
        assert_eq!(label(true, None, None), None);
    }

    #[test]
    fn insert_and_remove_only_once() {
        let mut w = Watch::default();
        assert_eq!(
            w.update(connected(), None),
            Some(Change::Attached("MUSIC".into()))
        );
        assert_eq!(w.update(None, None), None);
        assert_eq!(w.update(connected(), None), None);
        assert_eq!(
            w.update(Some(Volumes::new()), None),
            Some(Change::Removed("MUSIC".into()))
        );
        assert_eq!(w.update(Some(Volumes::new()), None), None);
    }

    #[test]
    fn saved_folder_works_even_if_volumes_are_hidden() {
        let mut w = Watch::default();
        assert_eq!(w.update(None, Some(false)), None);
        assert_eq!(w.update(None, Some(true)), None);
        assert_eq!(w.update(None, Some(false)), None);
        assert_eq!(w.update(None, Some(false)), Some(Change::Unavailable));
        assert_eq!(w.update(None, Some(false)), None);
        assert_eq!(w.update(connected(), Some(true)), Some(Change::Recovered));
        assert_eq!(w.update(connected(), Some(true)), None);
    }

    #[test]
    fn reconnected_between_startup_and_first_probe() {
        let mut w = Watch::awaiting_restore();
        assert_eq!(w.update(None, Some(true)), Some(Change::Recovered));
        assert_eq!(w.update(None, Some(true)), None);
    }

    #[test]
    fn new_selection_supersedes_missing_source() {
        let mut w = Watch::default();
        w.update(None, Some(false));
        w.update(None, Some(false));
        w.reset();
        assert_eq!(w.update(None, Some(true)), None);
    }
}
