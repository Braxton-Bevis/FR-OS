//! Hot cues, memory cues and saved loops kept between launches. The tablet has no
//! library database, so they go in one small JSON file in the app's config
//! folder, by the track's path; the beat grids are kept with the analysis
//! (see `opendj_engine::cache`).
//!
//! The decks are watched as on the desktop (`Browser::keep`): once a track
//! has loaded and its cues are set, any cue set, moved or cleared is saved.

#[cfg(any(test, target_os = "ios"))]
#[path = "cue_keys.rs"]
mod cue_keys;
#[path = "memory.rs"]
mod memory;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use opendj_control::{ControlHandle, ControlRegistry};
use opendj_engine::{deck_group, Hotcue};
use serde::{Deserialize, Serialize};

/// How long after a load the engine has surely set the track's cues.
const SETTLE: Duration = Duration::from_millis(500);

/// One saved cue, as in the file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct SavedCue {
    /// From 0: hot cue 1 is number 0.
    number: usize,
    seconds: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    end: Option<f64>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    color: Option<u32>,
}

impl From<&Hotcue> for SavedCue {
    fn from(c: &Hotcue) -> Self {
        Self {
            number: c.number,
            seconds: c.seconds,
            end: c.end,
            name: c.name.clone(),
            color: c.color,
        }
    }
}

impl From<&SavedCue> for Hotcue {
    fn from(c: &SavedCue) -> Self {
        Hotcue {
            number: c.number,
            seconds: c.seconds,
            end: c.end,
            name: c.name.clone(),
            color: c.color,
        }
    }
}

/// Every track's cues, by path.
#[derive(Default)]
pub struct CueStore {
    file: Option<PathBuf>,
    tracks: BTreeMap<String, Vec<SavedCue>>,
}

impl CueStore {
    /// The store in the app's config folder (none where there isn't one:
    /// cues then last until the app quits).
    pub fn open() -> Self {
        let file = opendj_engine::paths::config_base().map(|d| {
            d.join(opendj_engine::paths::app_folder_name())
                .join("tablet-cues.json")
        });
        match file {
            Some(f) => Self::at(f),
            None => Self::default(),
        }
    }

    pub fn at(file: PathBuf) -> Self {
        let tracks = std::fs::read(&file)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        #[cfg(target_os = "ios")]
        let tracks = {
            let mut tracks = tracks;
            cue_keys::migrate(&mut tracks);
            tracks
        };
        Self {
            file: Some(file),
            tracks,
        }
    }

    /// An empty list means the last cue was deleted locally. None means
    /// the track can still inherit the cues in a Mac library backup.
    pub fn saved(&self, path: &Path) -> Option<Vec<Hotcue>> {
        self.tracks
            .get(&key(path))
            .or_else(|| self.tracks.get(path.to_string_lossy().as_ref()))
            .map(|cues| cues.iter().map(Hotcue::from).collect())
    }

    /// Keeps `cues` for the track at `path`, and writes the file.
    pub fn set(&mut self, path: &Path, cues: &[Hotcue]) {
        let k = key(path);
        self.tracks
            .insert(k, cues.iter().map(SavedCue::from).collect());
        let Some(file) = &self.file else {
            return;
        };
        let write = || -> std::io::Result<()> {
            if let Some(dir) = file.parent() {
                std::fs::create_dir_all(dir)?;
            }
            // Written aside and moved over, so a crash can't leave half a file.
            let tmp = file.with_extension("json.tmp");
            std::fs::write(&tmp, serde_json::to_vec_pretty(&self.tracks)?)?;
            std::fs::rename(&tmp, file)
        };
        if let Err(e) = write() {
            eprintln!("can't save the cues: {e}");
        }
    }
}

fn key(path: &Path) -> String {
    // iPadOS may change the UUID in a bundle or data-container path
    // during an update. Preserve the full relative path within each root.
    #[cfg(target_os = "ios")]
    {
        if let Ok(exe) = std::env::current_exe() {
            if let Some(k) = cue_keys::scoped(path, &exe.with_file_name("Practice"), "practice") {
                return k;
            }
        }
        if let Some(k) = cue_keys::scoped(path, &crate::local_music_folder(), "documents") {
            return k;
        }
    }
    path.to_string_lossy().into_owned()
}

/// One deck's hot cue controls: enabled, position and end, cue by cue.
type Pads = Vec<(ControlHandle, ControlHandle, ControlHandle)>;

/// What one deck had when last looked at.
#[derive(Default)]
struct Watch {
    /// The track's path and when it loaded.
    track: Option<(PathBuf, Instant)>,
    saved: Vec<Hotcue>,
}

/// Saves the cues the DJ sets on the decks.
pub struct CueKeeper {
    pads: Vec<Pads>,
    memory: Vec<memory::Memory>,
    watch: Vec<Watch>,
}

impl CueKeeper {
    pub fn new(reg: &ControlRegistry, decks: usize) -> Self {
        let pads = (0..decks)
            .map(|d| {
                let g = deck_group(d);
                (1..=opendj_engine::NUM_HOTCUES)
                    .filter_map(|n| {
                        Some((
                            reg.get(&g, &format!("hotcue_{n}_enabled"))?,
                            reg.get(&g, &format!("hotcue_{n}_position"))?,
                            reg.get(&g, &format!("hotcue_{n}_endposition"))?,
                        ))
                    })
                    .collect()
            })
            .collect();
        Self {
            pads,
            memory: (0..decks).map(|d| memory::Memory::new(reg, d)).collect(),
            watch: (0..decks).map(|_| Watch::default()).collect(),
        }
    }

    /// Looks at deck `d`, which has the track at `path` (none: no track,
    /// or not from a file), and saves its cues when they changed.
    pub fn keep(
        &mut self,
        store: &mut CueStore,
        d: usize,
        path: Option<&Path>,
        imported: &[Hotcue],
    ) {
        // Consume events even during a load so they cannot spill into the next track.
        let events = self.memory[d].presses();
        let Some(path) = path else {
            self.watch[d] = Watch::default();
            return;
        };
        let w = &mut self.watch[d];
        if w.track.as_ref().map(|(p, _)| p.as_path()) != Some(path) {
            *w = Watch {
                track: Some((path.to_path_buf(), Instant::now())),
                saved: store
                    .saved(path)
                    .unwrap_or_else(|| imported.to_vec())
                    .into_iter()
                    .filter(|c| c.number < self.pads[d].len())
                    .collect(),
            };
        }
        // The engine sets the new track's cues as it loads; wait for that.
        if !w
            .track
            .as_ref()
            .is_some_and(|(_, at)| at.elapsed() > SETTLE)
        {
            return;
        }
        let pads = &self.pads[d];
        let now = cues_now(pads, &w.saved);
        let changed = now != w.saved;
        if !changed && !events.contains(&true) {
            return;
        }
        // A second deck can edit memory cues on the same track. Read the
        // latest list only on an edit or CALL, keeping those changes intact.
        let mut cues = store.saved(path).unwrap_or_else(|| imported.to_vec());
        if changed {
            cues.retain(|c| c.number >= pads.len());
            cues.extend_from_slice(&now);
            w.saved = now;
        }
        if self.memory[d].apply(events, &mut cues) || changed {
            store.set(path, &cues);
        }
    }
}

/// The cues set on a deck's pads; a cue keeps its saved name and colour
/// while it stays where it was.
fn cues_now(pads: &Pads, saved: &[Hotcue]) -> Vec<Hotcue> {
    pads.iter()
        .enumerate()
        .filter(|(_, (enabled, _, _))| enabled.get_bool())
        .map(|(n, (_, pos, end))| {
            let seconds = pos.get();
            let kept = saved
                .iter()
                .find(|c| c.number == n && (c.seconds - seconds).abs() < 1e-6);
            Hotcue {
                number: n,
                seconds,
                end: Some(end.get()).filter(|&e| e > seconds),
                name: kept.map(|c| c.name.clone()).unwrap_or_default(),
                color: kept.and_then(|c| c.color),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cues_last_between_launches() {
        let dir = std::env::temp_dir().join(format!("opendj-tablet-cues-{}", std::process::id()));
        let file = dir.join("tablet-cues.json");
        let track = Path::new("/music/a.mp3");
        let cues = vec![
            Hotcue {
                number: 0,
                seconds: 12.5,
                ..Default::default()
            },
            Hotcue {
                number: 9,
                seconds: 30.0,
                end: Some(34.0),
                name: "Loop".into(),
                color: Some(0xff0000),
            },
        ];
        CueStore::at(file.clone()).set(track, &cues);
        let again = CueStore::at(file.clone());
        assert_eq!(again.saved(track), Some(cues));
        assert!(again.saved(Path::new("/music/b.mp3")).is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_decks_cues_are_saved_once_settled() {
        let reg = ControlRegistry::new();
        let g = deck_group(0);
        for n in 1..=opendj_engine::NUM_HOTCUES {
            for k in ["enabled", "position", "endposition"] {
                reg.free(&g, &format!("hotcue_{n}_{k}"));
            }
        }
        let mut keeper = CueKeeper::new(&reg, 1);
        let mut store = CueStore::default();
        let track = Path::new("/music/a.mp3");
        keeper.keep(&mut store, 0, Some(track), &[]);
        reg.get(&g, "hotcue_3_position").unwrap().set(8.0);
        reg.get(&g, "hotcue_3_enabled").unwrap().set(1.0);
        // Not before the load has settled.
        keeper.keep(&mut store, 0, Some(track), &[]);
        assert!(store.saved(track).is_none());
        keeper.watch[0].track.as_mut().unwrap().1 -= SETTLE * 2;
        keeper.keep(&mut store, 0, Some(track), &[]);
        let saved = store.saved(track).unwrap();
        assert_eq!(saved.len(), 1);
        assert_eq!(
            (saved[0].number, saved[0].seconds, saved[0].end),
            (2, 8.0, None)
        );
    }

    #[test]
    fn deleting_the_last_imported_memory_cue_survives_reload() {
        let reg = ControlRegistry::new();
        let g = deck_group(0);
        let mut keeper = CueKeeper::new(&reg, 1);
        let mut store = CueStore::default();
        let path = Path::new("/music/song.wav");
        let imported = [Hotcue {
            number: opendj_engine::MEMORY_CUE,
            seconds: 15.0,
            ..Default::default()
        }];
        reg.free(&g, "duration").set(60.0);
        keeper.keep(&mut store, 0, Some(path), &imported);
        keeper.watch[0].track.as_mut().unwrap().1 -= SETTLE * 2;
        let call = reg.free(&g, "memory_next");
        call.set(1.0);
        call.set(0.0);
        keeper.keep(&mut store, 0, Some(path), &imported);
        assert_eq!(reg.free(&g, "cue_point").get(), 15.0);
        assert_eq!(reg.free(&g, "playposition").get(), 0.25);
        assert!(store.saved(path).is_none());
        reg.free(&g, "memory_delete").set(1.0);
        keeper.keep(&mut store, 0, Some(path), &imported);
        assert_eq!(store.saved(path), Some(vec![]));
        keeper.keep(&mut store, 0, None, &[]);
        keeper.keep(&mut store, 0, Some(path), &imported);
        keeper.watch[0].track.as_mut().unwrap().1 -= SETTLE * 2;
        reg.free(&g, "playposition").set(0.0);
        call.set(1.0);
        keeper.keep(&mut store, 0, Some(path), &imported);
        assert_eq!(reg.free(&g, "playposition").get(), 0.0);
    }
}
