//! Compare only public volume metadata and the authorized folder's read
//! access. The file provider can hide a volume or transiently fail a probe.
use std::collections::BTreeMap;

/// Public device identifiers are for connection notices only. They cannot
/// authorize a path or reliably be matched to a Files provider's folder.
pub type Volumes = BTreeMap<String, String>;

/// Keep the UUID with its scoped bookmark in the same atomic write. Previous
/// versions stored just the bookmark, which we upgrade on successful restore.
const HEADER: &[u8] = b"FR-OS volume 1\0";

pub fn bookmark(bytes: &[u8], volume: Option<&str>) -> Vec<u8> {
    match volume {
        Some(id) => [HEADER, id.as_bytes(), &[0], bytes].concat(),
        None => bytes.to_vec(),
    }
}

pub fn unpack(bytes: &[u8]) -> Option<(Option<&str>, &[u8])> {
    let Some(data) = bytes.strip_prefix(HEADER) else {
        return Some((None, bytes));
    };
    let end = data.iter().position(|&b| b == 0)?;
    let volume = std::str::from_utf8(&data[..end]).ok()?;
    let payload = &data[end + 1..];
    (!volume.is_empty() && !payload.is_empty()).then_some((Some(volume), payload))
}

pub fn matches_volume(expected: Option<&str>, observed: Option<&str>) -> bool {
    expected.is_none() || expected == observed
}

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
}

impl Watch {
    /// Startup could not open the saved bookmark. If the next read succeeds,
    /// a rescan is still needed even without two consecutive failures.
    pub fn awaiting_restore() -> Self {
        Self {
            offline: true,
            ..Self::default()
        }
    }

    pub fn detected(&self) -> String {
        self.volumes
            .values()
            .cloned()
            .collect::<Vec<_>>()
            .join("  ·  ")
    }

    pub fn reset(&mut self) {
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
                if self.offline {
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
        Some([("A".into(), "MUSIC".into())].into())
    }

    #[test]
    fn bookmark_migration_keeps_binary_data_and_rejects_changed_volume() {
        let bytes = b"book\0opaque\xff";
        assert_eq!(unpack(bytes), Some((None, bytes.as_slice())));
        let saved = bookmark(bytes, Some("ABC"));
        let (original, data) = unpack(&saved).unwrap();
        assert_eq!(data, bytes);
        assert!(matches_volume(original, Some("ABC")));
        assert!(!matches_volume(original, Some("XYZ")));
        assert!(!matches_volume(original, None));
        assert!(matches_volume(None, Some("ABC")));
        assert_eq!(unpack(HEADER), None);
    }

    #[test]
    fn identical_labels_do_not_merge_device_notices() {
        let mut w = Watch::default();
        let mut drives = connected().unwrap();
        w.update(Some(drives.clone()), None);
        drives.insert("B".into(), "MUSIC".into());
        assert_eq!(
            w.update(Some(drives), None),
            Some(Change::Attached("MUSIC".into()))
        );
        assert_eq!(w.detected(), "MUSIC  ·  MUSIC");
        assert_eq!(
            w.update(connected(), None),
            Some(Change::Removed("MUSIC".into()))
        );
        assert_eq!(w.detected(), "MUSIC");
    }

    #[test]
    fn a_saved_offline_slot_never_prompts_for_files_at_launch() {
        let mut w = Watch::awaiting_restore();
        for _ in 0..5 {
            assert_eq!(w.update(None, Some(false)), None);
        }
        assert_eq!(w.update(None, Some(true)), Some(Change::Recovered));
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
