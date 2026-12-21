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

    pub fn has_hot_cues(&self, path: &Path) -> bool {
        self.tracks
            .get(&key(path))
            .or_else(|| self.tracks.get(path.to_string_lossy().as_ref()))
            .is_some_and(|saved| saved.iter().any(|c| c.number < opendj_engine::MEMORY_CUE))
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
    session: Vec<ControlHandle>,
    audio: Vec<std::sync::Weak<opendj_engine::Audio>>,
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
            session: (0..decks)
                .map(|d| reg.free(&deck_group(d), "session_hotcues"))
                .collect(),
            audio: vec![Default::default(); decks],
            memory: (0..decks).map(|d| memory::Memory::new(reg, d)).collect(),
            watch: (0..decks).map(|_| Watch::default()).collect(),
        }
    }

    /// Loading and ejecting change the pads before the loader retires the
    /// old UI snapshot. Never interpret that reset as the DJ deleting cues.
    pub fn follow(
        &mut self,
        store: &mut CueStore,
        d: usize,
        track: Option<&opendj_engine::Track>,
        engine: &opendj_engine::AudioEngine,
    ) {
        let audio = track.and_then(|t| t.audio.as_ref());
        if let Some(audio) = audio {
            if self.audio[d].as_ptr() != std::sync::Arc::as_ptr(audio) {
                self.audio[d] = std::sync::Arc::downgrade(audio);
                self.watch[d] = Watch::default();
            }
        }
        let current = || audio.is_some_and(|a| engine.cues_match(d, a));
        let track = track.filter(|_| current());
        self.observe(
            store,
            d,
            track.and_then(crate::path_of),
            track.map(|t| t.info.hotcues.as_slice()).unwrap_or_default(),
            current,
        );
    }

    #[cfg(test)]
    fn keep(&mut self, store: &mut CueStore, d: usize, path: Option<&Path>, imported: &[Hotcue]) {
        self.observe(store, d, path, imported, || true);
    }

    /// Looks at deck `d`, which has the track at `path` (none: no track,
    /// or not from a file), and saves its cues when they changed.
    fn observe(
        &mut self,
        store: &mut CueStore,
        d: usize,
        path: Option<&Path>,
        imported: &[Hotcue],
        current: impl Fn() -> bool,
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
                // The baseline is the list installed at load, even if another
                // deck has since changed the local copy.
                saved: imported
                    .iter()
                    .filter(|c| c.number < self.pads[d].len())
                    .cloned()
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
        let session = &self.session[d];
        let version = session.version();
        let mask = session.get() as usize;
        // Pair with the engine’s release fences. Pad controls themselves
        // use relaxed atomics, including on ARM.
        std::sync::atomic::fence(std::sync::atomic::Ordering::Acquire);
        let now = cues_now(pads, &w.saved, mask);
        // An audio buffer installed or removed a set during this snapshot.
        std::sync::atomic::fence(std::sync::atomic::Ordering::Acquire);
        if version != session.version() || !current() {
            return;
        }
        let changed = now != w.saved;
        if !changed && !events.contains(&true) {
            return;
        }
        // A second deck can edit memory cues on the same track. Read the
        // latest list only on an edit or CALL, keeping those changes intact.
        let mut cues = store.saved(path).unwrap_or_else(|| imported.to_vec());
        if changed {
            // Only merge pads changed here. The same track can be on two
            // decks and a manual edit on either one must survive the other.
            for n in 0..pads.len() {
                let before = w.saved.iter().find(|c| c.number == n);
                let after = now.iter().find(|c| c.number == n);
                if before != after {
                    cues.retain(|c| c.number != n);
                    cues.extend(after.cloned());
                }
            }
            w.saved = now;
        }
        if self.memory[d].apply(events, &mut cues) || changed {
            store.set(path, &cues);
        }
    }
}

/// The cues set on a deck's pads; a cue keeps its saved name and colour
/// while it stays where it was.
fn cues_now(pads: &Pads, saved: &[Hotcue], session: usize) -> Vec<Hotcue> {
    pads.iter()
        .enumerate()
        .filter(|(n, (enabled, _, _))| enabled.get_bool() && session & (1 << n) == 0)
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

    #[test]
    fn session_pads_never_enter_saved_or_exported_lists() {
        let reg = ControlRegistry::new();
        let g = deck_group(0);
        for n in 1..=opendj_engine::NUM_HOTCUES {
            for k in ["enabled", "position", "endposition"] {
                reg.free(&g, &format!("hotcue_{n}_{k}"));
            }
        }
        let mut keeper = CueKeeper::new(&reg, 1);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.wav");
        let file = dir.path().join("cues.json");
        let mut store = CueStore::at(file.clone());
        let memory = [Hotcue {
            number: opendj_engine::MEMORY_CUE,
            seconds: 2.,
            ..Default::default()
        }];
        keeper.keep(&mut store, 0, Some(&path), &memory);
        keeper.watch[0].track.as_mut().unwrap().1 -= SETTLE * 2;
        reg.free(&g, "session_hotcues").set(1.);
        reg.free(&g, "hotcue_1_position").set(8.);
        reg.free(&g, "hotcue_1_enabled").set(1.);
        keeper.keep(&mut store, 0, Some(&path), &memory);
        assert!(!file.exists());
        assert!(!store.has_hot_cues(&path));
        reg.free(&g, "hotcue_16_position").set(12.);
        reg.free(&g, "hotcue_16_enabled").set(1.);
        keeper.keep(&mut store, 0, Some(&path), &memory);
        let saved = CueStore::at(file.clone()).saved(&path).unwrap();
        assert_eq!(saved.len(), 2);
        assert_eq!(saved[0], memory[0]);
        assert_eq!(saved[1].number, 15);
        assert!(store.has_hot_cues(&path));
        store.set(&path, &[]);
        let mut song = (*opendj_engine::sample_library()[0]).clone();
        song.source = opendj_engine::Source::File(path.clone());
        song.info.hotcues = saved;
        let loaded = crate::with_cues(&std::sync::Arc::new(song), &store);
        assert!(loaded.info.hotcues.is_empty());
        assert_eq!(
            loaded.info.cue_source,
            opendj_engine::track::CueSource::Protected
        );
    }

    #[test]
    fn simultaneous_loads_keep_other_decks_manual_pads_and_reject_stale_resets() {
        let reg = ControlRegistry::new();
        for d in 0..2 {
            for n in 1..=opendj_engine::NUM_HOTCUES {
                for k in ["enabled", "position", "endposition"] {
                    reg.free(&deck_group(d), &format!("hotcue_{n}_{k}"));
                }
            }
        }
        let mut keeper = CueKeeper::new(&reg, 2);
        let mut store = CueStore::default();
        let path = Path::new("/music/double.wav");
        for d in 0..2 {
            keeper.keep(&mut store, d, Some(path), &[]);
            keeper.watch[d].track.as_mut().unwrap().1 -= SETTLE * 2;
        }
        let first = deck_group(0);
        reg.free(&first, "session_hotcues").set(1.);
        reg.free(&first, "hotcue_1_enabled").set_bool(true);
        reg.free(&deck_group(1), "hotcue_16_enabled").set_bool(true);
        keeper.keep(&mut store, 1, Some(path), &[]);
        reg.free(&first, "hotcue_3_enabled").set_bool(true);
        keeper.keep(&mut store, 0, Some(path), &[]);
        let saved = store.saved(path).unwrap();
        assert_eq!(saved.len(), 2);
        assert!(saved.iter().any(|c| c.number == 15));
        assert!(saved.iter().any(|c| c.number == 2));
        reg.free(&first, "hotcue_3_enabled").set_bool(false);
        keeper.observe(&mut store, 0, Some(path), &[], || false);
        assert_eq!(store.saved(path).unwrap(), saved);
    }
}
