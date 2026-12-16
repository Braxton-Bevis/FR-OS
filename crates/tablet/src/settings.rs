//! The tablet keeps Automix, audio routing, deck and mixer preferences
//! in its original `tablet-automix.json` config file.

use std::path::PathBuf;

use serde_json::{json, Value};

fn file() -> Option<PathBuf> {
    opendj_engine::paths::config_base().map(|d| d.join("tablet-automix.json"))
}

pub(super) fn load() -> Value {
    file()
        .and_then(|f| std::fs::read_to_string(f).ok())
        .and_then(|t| serde_json::from_str(&t).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}))
}

pub(super) fn save(change: impl FnOnce(&mut Value)) {
    let Some(file) = file() else {
        return;
    };
    let mut v = load();
    change(&mut v);
    let write = || -> std::io::Result<()> {
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir)?;
        }
        // Leave the previous settings intact if the app closes mid-write
        // or the device runs out of storage.
        let tmp = file.with_extension("json.tmp");
        std::fs::write(&tmp, v.to_string())?;
        std::fs::rename(&tmp, &file)
    };
    if let Err(e) = write() {
        eprintln!("can't save tablet settings: {e}");
    }
}

/// The mix length, an index into Automix's lengths: Phrases at first.
pub fn automix_length() -> usize {
    load()["length"]
        .as_u64()
        .map_or(crate::automix::PHRASES, |i| i as usize)
}

pub fn set_automix_length(i: usize) {
    save(|v| v["length"] = json!(i));
}

/// The mix style, an index into Automix's styles: Smooth at first.
pub fn automix_style() -> usize {
    load()["style"].as_u64().unwrap_or(0) as usize
}

pub fn set_automix_style(i: usize) {
    save(|v| v["style"] = json!(i));
}

pub fn automix_repeat() -> bool {
    load()["repeat"].as_bool().unwrap_or(false)
}

pub fn set_automix_repeat(on: bool) {
    save(|v| v["repeat"] = json!(on));
}

/// Where the sound goes, picked in the AUDIO menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Audio {
    /// The master's channel pair: 0 for 1-2, 1 for 3-4.
    pub master: u16,
    /// The headphones' pair, or none.
    pub phones: Option<u16>,
    /// Frames per callback, an index into [`BUFFERS`].
    pub buffer: usize,
}

/// The buffer sizes offered, in frames: lower is less delay, higher fewer
/// dropouts.
pub const BUFFERS: [u32; 3] = [128, 256, 512];

impl Default for Audio {
    /// Master on 1-2 and, on a four-channel controller, phones on 3-4.
    fn default() -> Self {
        Self {
            master: 0,
            phones: Some(1),
            // More headroom during the first four concurrent analyses.
            buffer: if cfg!(target_os = "ios") { 2 } else { 1 },
        }
    }
}

impl Audio {
    /// As picked, kept within the device's `channels`: on a two-channel
    /// output only the master plays, on 1-2.
    pub fn fitted(self, channels: u16) -> Self {
        let pairs = (channels / 2).max(1);
        let master = self.master.min(pairs - 1);
        let phones = self.phones.filter(|&p| p < pairs && p != master);
        Self {
            master,
            phones,
            buffer: self.buffer.min(BUFFERS.len() - 1),
        }
    }
}

fn pair_name(pair: u16) -> String {
    format!("{}-{}", pair * 2 + 1, pair * 2 + 2)
}

impl Audio {
    /// A buffer change on a stereo route must not erase the saved USB
    /// channel pairs. Likewise preserve unavailable pairs on smaller hubs.
    pub fn picked(self, channels: u16, choice: Self) -> Self {
        let shown = self.fitted(channels);
        if (shown.master, shown.phones) == (choice.master, choice.phones) {
            Self {
                buffer: choice.buffer,
                ..self
            }
        } else {
            choice.fitted(channels)
        }
    }

    /// Master and cue routing shown with the current device.
    pub fn text(&self) -> String {
        match self.phones {
            Some(p) => format!(
                "Master {} · Phones {}",
                pair_name(self.master),
                pair_name(p)
            ),
            None => format!("Master {} · no phones", pair_name(self.master)),
        }
    }
}

pub fn audio() -> Audio {
    let v = load();
    let d = Audio::default();
    Audio {
        master: v["audio_master"].as_u64().map_or(d.master, |p| p as u16),
        phones: match v["audio_phones"].as_i64() {
            Some(p) if p >= 0 => Some(p as u16),
            Some(_) => None,
            None => d.phones,
        },
        buffer: v["audio_buffer"].as_u64().map_or(d.buffer, |b| b as usize),
    }
}

pub fn set_audio(a: Audio) {
    save(|v| {
        v["audio_master"] = json!(a.master);
        v["audio_phones"] = json!(a.phones.map_or(-1, i64::from));
        v["audio_buffer"] = json!(a.buffer);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_channels_have_only_the_master() {
        let a = Audio::default().fitted(2);
        assert_eq!((a.master, a.phones), (0, None));
        let a = Audio {
            master: 1,
            phones: Some(0),
            buffer: 9,
        }
        .fitted(2);
        assert_eq!((a.master, a.phones, a.buffer), (0, None, 2));
    }

    #[test]
    fn stereo_buffer_changes_keep_the_usb_cue_pair() {
        let usb = Audio {
            master: 1,
            phones: Some(0),
            buffer: 2,
        };
        let speakers = Audio {
            master: 0,
            phones: None,
            buffer: 0,
        };
        let saved = usb.picked(2, speakers);
        assert_eq!(saved.fitted(2), speakers);
        assert_eq!(saved.fitted(4), Audio { buffer: 0, ..usb });
        assert_eq!(saved.picked(4, speakers), speakers);
    }

    #[test]
    fn four_channels_split_master_and_phones() {
        let a = Audio::default().fitted(4);
        assert_eq!((a.master, a.phones), (0, Some(1)));
        assert_eq!(a.text(), "Master 1-2 · Phones 3-4");
        let a = Audio {
            master: 1,
            phones: Some(1),
            buffer: 0,
        }
        .fitted(4);
        assert_eq!((a.master, a.phones), (1, None));
    }
}
