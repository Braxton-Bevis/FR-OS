//! DJ USB never gets a block device. It can publish only to a previously
//! granted directory or the app's Documents folder. No work on the audio thread.
mod files;
use super::{
    cues::CueStore, folder, library::portable, path_of, settings, with_cues, AppWindow, Prep,
    State, Track,
};
use opendj_engine::{
    track::{Hotcue, MEMORY_CUE},
    BeatGrid, GridMarker,
};
use serde_json::json;
use slint::{ComponentHandle, Timer, TimerMode};
use std::{
    cell::RefCell,
    collections::HashSet,
    path::{Path, PathBuf},
    rc::Rc,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    time::Duration,
};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
type Notify<'a> = &'a dyn Fn(f32, String);

pub fn apply(track: &mut Track, item: portable::manifest::Item) {
    if track.duration <= 0. {
        track.duration = item
            .duration
            .filter(|s| *s > 0. && *s < 86400.)
            .unwrap_or(0.);
    }
    if !item.key.trim().is_empty() && item.key.len() < 1024 {
        track.info.key_detected = Some(false);
    }
    for (field, value) in [
        (&mut track.title, item.title),
        (&mut track.artist, item.artist),
        (&mut track.genre, item.genre),
        (&mut track.key, item.key),
    ] {
        if !value.trim().is_empty() && value.len() < 1024 {
            *field = value;
        }
    }
    if let Some(bpm) = item.bpm.filter(|n| (20.0..=400.).contains(n)) {
        let first = item.downbeat.filter(|s| *s >= 0. && *s < track.duration);
        let markers = if item.grid.is_empty() {
            item.beatgrid.into_iter().map(|p| [p.time, p.bpm]).collect()
        } else {
            item.grid
        };
        let markers: Vec<_> = markers
            .into_iter()
            .take(4096)
            .filter(|[t, b]| *t >= -60. && *t < track.duration && (20.0..=400.).contains(b))
            .map(|[seconds, bpm]| GridMarker { seconds, bpm })
            .collect();
        if !markers.is_empty() {
            track.set_grid(BeatGrid::new(markers));
            track.info.fixed_grid = true;
        } else if let Some(first) = first {
            track.set_grid(BeatGrid::constant(bpm, first));
            track.info.fixed_grid = true;
        } else if track.grid.is_empty() {
            track.bpm = bpm;
        }
    }
    let mut memory = MEMORY_CUE;
    for c in item.cues.into_iter().take(64) {
        let Some(seconds) = c.time.filter(|s| *s >= 0. && *s < track.duration) else {
            continue;
        };
        let number = if c.kind == "memory" {
            memory += 1;
            memory - 1
        } else if let [letter @ b'A'..=b'H'] = c.slot.as_bytes() {
            (letter - b'A') as usize
        } else {
            continue;
        };
        if track.info.hotcues.iter().any(|h| h.number == number) {
            continue;
        }
        track.info.hotcues.push(Hotcue {
            number,
            seconds,
            name: c.name.chars().take(100).collect(),
            end: c.end.filter(|s| *s > seconds && *s <= track.duration),
            color: u32::from_str_radix(c.color.trim_start_matches('#'), 16)
                .ok()
                .filter(|v| *v <= 0xffffff),
        });
    }
}

struct Set {
    songs: Vec<Arc<Track>>,
    root: PathBuf,
    title: String,
    format: i32,
    target: i32,
    portable: bool,
    m3u: bool,
    bxv: bool,
    action: i32,
}
impl Set {
    fn get(w: &AppWindow, s: &State, cues: &CueStore, action: i32) -> Self {
        let u = w.global::<Prep>();
        let songs: Vec<_> = match u.get_scope() {
            1 => s.queue.tracks.iter().collect(),
            2 => s.picked(w.get_selected()).into_iter().collect(),
            3 => s.tracks.iter().collect(),
            _ => s
                .listing
                .shown
                .iter()
                .filter_map(|i| s.tracks.get(*i))
                .collect(),
        };
        let mut seen = HashSet::new();
        let songs = songs
            .into_iter()
            .filter(|t| path_of(t).is_some_and(|p| seen.insert(p)))
            .map(|t| with_cues(t, cues))
            .collect();
        let title = u
            .get_title()
            .trim()
            .chars()
            .filter(|c| !c.is_control())
            .take(64)
            .collect::<String>();
        Self {
            songs,
            root: s.folder.clone(),
            title: if title.is_empty() {
                "FR-OS Set".into()
            } else {
                title
            },
            format: u.get_format(),
            target: u.get_target(),
            portable: u.get_portable(),
            m3u: u.get_m3u(),
            bxv: u.get_bxv(),
            action,
        }
    }
}
fn summary(w: &AppWindow, s: &State) {
    let u = w.global::<Prep>();
    let count = match u.get_scope() {
        1 => s.queue.tracks.len(),
        2 => usize::from(s.picked(w.get_selected()).is_some()),
        3 => s.tracks.len(),
        _ => s.listing.shown.len(),
    };
    let source = folder::source_name(&s.folder);
    let dest = match u.get_target() {
        1 | 2 => format!("USB {}", u.get_target()),
        3 => "Files ZIP".to_string(),
        _ => "Files".to_string(),
    };
    u.set_destination(format!("→ {dest}").into());
    u.set_source(
        format!(
            "{source}   /   {} tracks   /   {} playlists",
            s.tracks.len(),
            s.lists.as_ref().map_or(0, |l| l.playlist_count())
        )
        .into(),
    );
    let scope = match u.get_scope() {
        1 => "Tag List".into(),
        2 => s
            .picked(w.get_selected())
            .map_or("Select a track in Browse".into(), |t| t.title.clone()),
        3 => "All Music".into(),
        _ => s.listing.name(),
    };
    u.set_selection(format!("{scope}   ·   {count} tracks   →   {dest}").into());
    if u.get_busy() {
        return;
    }
    u.set_armed(false);
    u.set_progress(0.);
    u.set_status("Choose a set and destination. Tap an option to cycle.".into());
    u.set_report(match u.get_page(){
        1=>"For XDJ-XZ and older booths, use FAT32 with a single MBR partition. XDJ-XZ firmware 1.23+ also supports exFAT. Avoid APFS.\n\nOn USB-C devices, back up first. Files → Browse → hold the drive → Erase removes all data. Choose MS-DOS (FAT) for FAT, or use FRipper on Mac to specify MBR. Then select the top folder in SOURCE.".into(),
        2=>"Local BPM, grid, key, phrases and waveform analysis. Unchanged tracks reuse the engine cache. BXV House adds suggested cues to the export only when a section is detected. Existing cues take priority.\n\nOn copy analyzes each Library Link transfer. Auto export creates a separate set in Files → FR-OS → DJ USB Exports with your Export & Sync options. It never writes to a drive.".into(),
        3=>"Name the exported playlist above. Browse uses your current playlist, folder or search in its visible order. Use TAG LIST to assemble a custom set. Selected exports the highlighted song. Each file is exported once.".into(),
        4=>format!("{} · {}\n\n{}",
          ["Legacy + OneLibrary","Legacy · XDJ-XZ / RX3 / CDJ-3000","OneLibrary · AZ / OPUS-QUAD / 3000X","Engine DJ","Audio only · no player database"][u.get_format() as usize],
          if u.get_bxv(){"BXV House"}else{"Standard"},
          if matches!(u.get_target(),1|2){"Select the destination with SOURCE first. A blank root receives the library directly. A used drive gets a separate folder. No existing library is merged or pruned."}else{"Find the finished folder or ZIP in Files → FR-OS → DJ USB Exports. Copy the contents to the root of an empty drive."}).into(),
        5=>"Checks the active source’s root databases independently. Compares track and analysis references against files found by the scanner. This cannot certify player or firmware compatibility.".into(),
        6=>"Back up the active USB folder to Files, including music and databases. Restore uses the last completed backup on this device. Assign an empty USB destination in SOURCE before restoring. Existing files are never overwritten.".into(),
        _=>"1   Choose music in BROWSE or build a TAG LIST.\n2   Analyze tracks locally, then name your set in Playlists.\n3   Select Dual Pioneer for XDJ-XZ and newer players. Preview the write, confirm and verify on the player before a show.".into(),
    });
}

enum Event {
    Tick(f32, String),
    Done(String),
    Preview(files::Plan),
    Failed(String),
}

pub fn setup(w: &AppWindow, s: Rc<RefCell<State>>, store: Rc<RefCell<CueStore>>) -> Timer {
    let u = w.global::<Prep>();
    #[cfg(all(target_os = "ios", target_abi = "sim"))]
    if std::env::var_os("FROS_USB_SMOKE").is_some() {
        u.set_shown(true);
        u.set_source("FR-OS  /  DJ USB".into());
        u.set_selection("Été 120   ·   1 track".into());
        u.set_page(4);
        u.set_status("Checking both libraries…".into());
        u.set_destination("→ Files".into());
        std::thread::spawn(|| {
            let result = files::smoke().unwrap_or_else(|e| format!("FAIL {e}"));
            let _ = std::fs::write(crate::local_music_folder().join("usb-smoke.txt"), result);
        });
    }
    let saved = settings::load();
    u.set_auto_export(saved["prep_auto_export"].as_bool().unwrap_or(false));
    u.set_auto(saved["prep_auto"].as_bool().unwrap_or(false));
    u.set_bxv(saved["prep_bxv"].as_bool().unwrap_or(false));
    u.set_portable(saved["prep_portable"].as_bool().unwrap_or(true));
    u.set_m3u(saved["prep_m3u"].as_bool().unwrap_or(true));
    u.set_format(saved["prep_format"].as_i64().unwrap_or(0).clamp(0, 4) as i32);
    let weak = w.as_weak();
    let state = s.clone();
    u.on_refresh(move || {
        if let Some(w) = weak.upgrade() {
            summary(&w, &state.borrow());
            let u = w.global::<Prep>();
            settings::save(|v| {
                v["prep_auto"] = json!(u.get_auto());
                v["prep_auto_export"] = json!(u.get_auto_export());
                v["prep_bxv"] = json!(u.get_bxv());
                v["prep_portable"] = json!(u.get_portable());
                v["prep_m3u"] = json!(u.get_m3u());
                v["prep_format"] = json!(u.get_format());
            });
        }
    });
    let weak = w.as_weak();
    let state = s.clone();
    u.on_open(move || {
        if let Some(w) = weak.upgrade() {
            let ui = w.global::<Prep>();
            let previous = (ui.get_progress() == 1. && !ui.get_busy())
                .then(|| (ui.get_report(), ui.get_selection()));
            summary(&w, &state.borrow());
            if let Some((report, selection)) = previous {
                if selection == ui.get_selection() {
                    ui.set_report(report);
                    ui.set_progress(1.);
                    ui.set_status("Previous job complete".into());
                }
            }
            ui.set_shown(true);
        }
    });
    let approval = Rc::new(RefCell::new(None));
    let armed = approval.clone();
    let (tx, rx) = mpsc::channel();
    let cancel = Arc::new(AtomicBool::new(false));
    let stop = cancel.clone();
    u.on_stop(move || stop.store(true, Ordering::Release));
    let weak = w.as_weak();
    u.on_start(move |action| {
        let Some(w) = weak.upgrade() else { return };
        let u = w.global::<Prep>();
        if u.get_busy() {
            return;
        }
        let set = Set::get(&w, &s.borrow(), &store.borrow(), action);
        let confirmed = armed.borrow_mut().take().filter(|_| u.get_armed());
        u.set_armed(false);
        u.set_busy(true);
        u.set_progress(0.);
        u.set_status("Preparing…".into());
        let tx = tx.clone();
        let cancel = cancel.clone();
        cancel.store(false, Ordering::Release);
        std::thread::spawn(move || {
            opendj_engine::background::lower_priority();
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                files::run(set, confirmed, &cancel, &|f, m| {
                    let _ = tx.send(Event::Tick(f, m));
                })
            }));
            let _ = tx.send(match result {
                Ok(Ok(event)) => event,
                Ok(Err(err)) => Event::Failed(err.to_string()),
                Err(_) => Event::Failed("The job stopped before completion.".into()),
            });
        });
    });
    let weak = w.as_weak();
    let timer = Timer::default();
    timer.start(TimerMode::Repeated, Duration::from_millis(180), move || {
        let Some(w) = weak.upgrade() else {
            return;
        };
        let u = w.global::<Prep>();
        for e in rx.try_iter() {
            if let Event::Tick(f, m) = e {
                u.set_progress(f.clamp(0., 1.));
                u.set_status(m.into());
                continue;
            }
            u.set_busy(false);
            match e {
                Event::Done(m) => {
                    u.set_report(m.into());
                    u.set_progress(1.);
                    u.set_status("Complete · See results above".into());
                }
                Event::Preview(plan) => {
                    u.set_report(plan.message.clone().into());
                    u.set_armed(true);
                    u.set_status("Review this destination before writing.".into());
                    *approval.borrow_mut() = Some(plan);
                }
                Event::Failed(msg) => {
                    u.set_status("Stopped · Check the details above.".into());
                    u.set_report(msg.into());
                    u.set_progress(0.);
                }
                _ => {}
            }
        }
    });
    timer
}

/// A transfer can produce a new local snapshot only. The remote never
/// supplies a destination or triggers physical media changes.
pub(super) fn after_copy(
    track: Arc<Track>,
    saved: &serde_json::Value,
    notify: Notify,
) -> Result<()> {
    let set = Set {
        songs: vec![track],
        root: super::local_music_folder(),
        title: "Library Link".into(),
        format: saved["prep_format"].as_i64().unwrap_or(0).clamp(0, 4) as i32,
        target: 0,
        portable: saved["prep_portable"].as_bool().unwrap_or(true),
        m3u: saved["prep_m3u"].as_bool().unwrap_or(true),
        bxv: saved["prep_bxv"].as_bool().unwrap_or(false),
        action: 4,
    };
    let stop = AtomicBool::new(false);
    let plan = files::plan(&set)?;
    files::run(set, Some(plan), &stop, notify)?;
    Ok(())
}
