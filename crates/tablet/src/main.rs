//! Standalone FR-AZ tablet players on the openDJ engine.
//!
//! Four persistent decks with two independent layer selectors (the header with the
//! phrase counter, hot cue pads in two banks, beat loops, beat jumps and
//! loop rolls, the loop unit, the tempo fader with key lock and SYNC), the
//! track browser, a crossfader and waveforms. Hot cues persist between
//! launches. Other views include panels for
//! the mixer, the effects, stems and the desktop's Automix. Bundled MIDI
//! mappings include the NS6II, DDJ-FLX10, DDJ-FLX4 and Xone:K2 (see
//! `controllers.txt`), whose browse knobs and LOAD buttons pick and load
//! tracks. The desktop app's other parts (plugin hosting, add-on programs,
//! stems with Python and the library database) are left out. Desktop builds
//! can also address the FLX10 jog display over USB HID.
//!
//! It runs on the desktop too (`cargo run -p opendj-tablet`), to try
//! changes without an iPad. See `crates/tablet/README.md` for the iPad
//! build.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

// The desktop's beat and phrase counter, shared as it is.
#[allow(dead_code)]
#[path = "../../app/src/beat_counter.rs"]
mod beat_counter;
// The desktop's Automix, shared as it is: it mixes decks A and B through
// the crossfader, from the tablet's own list (see `Queue`).
#[allow(dead_code)]
#[path = "../../app/src/automix.rs"]
mod automix;
#[allow(dead_code)]
#[path = "../../app/src/automix_phrases.rs"]
mod automix_phrases;
mod cues;
mod dj_usb;
mod feedback;
mod folder;
mod library;
mod library_link;
mod link_ui;
mod models;
mod navigation;
#[cfg(test)]
mod numark_ns6ii;
mod online;
mod online_file;
mod online_pages;
mod preferences;
#[cfg(all(target_os = "ios", target_env = "sim"))]
mod preview;
mod producer_bank;
mod producer_midi;
mod producer_sample;
mod producer_ui;
mod session;
mod settings;
mod shared;
mod smart_pads;
mod stem_bank;
mod stem_settings;
mod stem_wave;
mod thumbnails;
mod usb_cues;
mod usb_wave;
mod wave;
#[cfg(windows)]
mod windows_assets;

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use opendj_control::{ControlHandle, ControlRegistry};
use opendj_engine::{deck_group, AudioEngine, AudioSetup, Role, Route, Track};
use slint::{ComponentHandle, Image, Model, ModelRc, SharedString, VecModel};

slint::include_modules!();

// Ableton Link and the time-stretcher bring C++ code; iOS links its C++
// library only when asked.
#[cfg(target_os = "ios")]
#[link(name = "c++")]
unsafe extern "C" {}

const DECKS: usize = 4;

// Shared with the FLX10 mapping. Switching changes the view only.
#[derive(Clone)]
struct Layers([ControlHandle; 2]);
impl Layers {
    fn new(reg: &ControlRegistry) -> Self {
        Self(["deck3", "deck4"].map(|key| reg.free("[Controller]", key)))
    }
    fn select(&self, d: usize) {
        if d < DECKS {
            self.0[d % 2].set_bool(d >= 2);
        }
    }
    fn visible(&self) -> [usize; 2] {
        std::array::from_fn(|s| s + 2 * usize::from(self.0[s].get_bool()))
    }
}
/// Zoom is measured in four-beat bars of source audio. The waveform grid
/// uses the track BPM, not the speed-adjusted BPM of the transport.
fn wave_span(index: i32, bpm: f64) -> f64 {
    let bars = [1., 2., 4., 8., 16.][index.clamp(0, 4) as usize];
    let tempo = if bpm.is_finite() && bpm > 0.0 {
        bpm
    } else {
        120.
    };
    bars * 240. / tempo
}
/// How long an alert stays in the status line.
const ALERT_TIME: Duration = Duration::from_secs(6);

/// Start locally. The source worker restores any saved Files grant
/// without blocking launch on an absent drive or an offline provider.
fn music_folder() -> PathBuf {
    if let Some(dir) = std::env::var_os("OPENDJ_MUSIC").filter(|d| !d.is_empty()) {
        return PathBuf::from(dir);
    }
    local_music_folder()
}

fn local_music_folder() -> PathBuf {
    let home = opendj_engine::paths::home_dir().unwrap_or_default();
    if cfg!(target_os = "ios") {
        home.join("Documents")
    } else {
        opendj_engine::scan::default_music_dir().unwrap_or(home)
    }
}

/// `m:ss`.
fn clock(seconds: f64) -> String {
    let s = seconds.max(0.0).round() as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

fn detailed_clock(seconds: f64) -> String {
    let ms = (seconds.max(0.) * 1000.).floor() as u64;
    format!("{:02}:{:02}.{:03}", ms / 60000, ms / 1000 % 60, ms % 1000)
}

/// The folder's name, for the track list's heading.
fn folder_name(folder: &std::path::Path) -> String {
    folder
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .filter(|n| n != "Documents" || !cfg!(target_os = "ios"))
        .unwrap_or_else(|| "On this device".into())
}

use navigation::{controller_column, Browser, Target};

/// Takes the presses or steps a controller has left on `c`.
fn take(c: &ControlHandle) -> f64 {
    // If another encoder step arrived in the meantime, leave the updated
    // total alone and consume it on the next frame.
    let v = c.get();
    if v != 0.0 && c.set_if_unchanged(v, 0.0).is_some() {
        v
    } else {
        0.0
    }
}

/// The controller files the app uses, one per line (see `controllers.txt`).
#[cfg(any(not(windows), test))]
const CONTROLLER_FILES: &str = include_str!("../controllers.txt");

#[cfg(any(not(windows), test))]
fn controller_files() -> impl Iterator<Item = &'static str> {
    let hid = if cfg!(target_os = "ios") {
        ""
    } else {
        include_str!("../desktop-controllers.txt")
    };
    CONTROLLER_FILES
        .lines()
        .chain(hid.lines())
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
}

/// A folder with only the supported controllers' files, copied from the
/// mappings folder (bundled beside the app on iPadOS, the repository's
/// `res/controllers` on the desktop), so no other mapping is picked.
#[cfg(not(windows))]
fn controllers_dir() -> Option<PathBuf> {
    let from = opendj_controllers::default_mappings_dir()?;
    let to = opendj_engine::paths::cache_base()?
        .join(opendj_engine::paths::app_folder_name())
        .join("tablet-controllers");
    let _ = std::fs::remove_dir_all(&to);
    std::fs::create_dir_all(&to).ok()?;
    for file in controller_files() {
        if let Some(dir) = to.join(file).parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Err(e) = std::fs::copy(from.join(file), to.join(file)) {
            eprintln!("controller file {file}: {e}");
        }
    }
    Some(to)
}

/// The CONTROLLER menu's rows: each MIDI device seen and what runs it.
fn controller_rows(controllers: Option<&opendj_controllers::Controllers>) -> Vec<ControllerRow> {
    let Some(c) = controllers else {
        return Vec::new();
    };
    c.ports()
        .into_iter()
        .map(|p| {
            let (status, ok) = match (&p.running, &p.problem, &p.mapping_file) {
                (Some(m), _, _) => (format!("Running {m}"), true),
                (None, Some(problem), _) => (problem.clone(), false),
                (None, None, Some(file)) => (format!("{file} didn't start"), false),
                (None, None, None) if p.keys => ("A keyboard: no mapping".to_string(), false),
                (None, None, None) if cfg!(windows) => ("No matching mapping".to_string(), false),
                (None, None, None) => ("Not supported on iOS yet".to_string(), false),
            };
            ControllerRow {
                name: p.name.into(),
                status: status.into(),
                ok,
            }
        })
        .collect()
}

/// The outputs for a device with `channels` channels, as picked in the
/// AUDIO menu: the master on its pair and the headphones on theirs (on a
/// controller's own four-channel sound card, 1-2 and 3-4 at first).
fn audio_setup(channels: u16) -> AudioSetup {
    let audio = settings::audio().fitted(channels);
    let mut setup = AudioSetup::default();
    setup.routes[0].pair = audio.master;
    if let Some(pair) = audio.phones {
        setup.routes.push(Route {
            role: Role::Headphones,
            device: String::new(),
            pair,
        });
    }
    setup.buffer_frames = Some(settings::BUFFERS[audio.buffer]);
    session::set_buffer(settings::BUFFERS[audio.buffer]);
    setup
}

/// Show the actual output, even when an override request was rejected.
fn show_audio(w: &AppWindow, output: &session::Output, engine: &AudioEngine) {
    let audio = settings::audio().fitted(output.channels);
    let name = if output.name.is_empty() {
        "No output"
    } else {
        output.name.as_str()
    };
    w.set_outputs(name.into());
    w.set_phones(audio.phones.is_some());
    w.set_audio_device(name.into());
    w.set_audio_channels(output.channels as i32);
    w.set_audio_master(audio.master as i32);
    w.set_audio_phones(audio.phones.map_or(-1, i32::from));
    w.set_audio_buffer(audio.buffer as i32);
    w.set_audio_status(format!("{}\n{}", audio.text(), audio_status(engine)).into());
    w.set_speaker_override(output.speaker_override);
    w.set_speaker_notice(output.speaker_notice().into());
}

/// A USB controller and the iPad can both report two output channels.
/// Check the port identity and rate as well when deciding to reopen audio.
fn update_audio(engine: &AudioEngine, current: &RefCell<session::Output>, force: bool) {
    let next = session::output();
    if force || *current.borrow() != next {
        engine.producer().set_route(0);
        engine.set_outputs(&audio_setup(next.channels));
        current.replace(next);
    }
}

/// What the engine says about its output: the device, rate and buffer it
/// plays through, or why there is no sound; and any route's own trouble.
fn audio_status(engine: &AudioEngine) -> String {
    let mut lines = vec![engine.status()];
    for (route, note) in ["Master", "Headphones"].iter().zip(engine.route_status()) {
        if !note.is_empty() && note != lines[0] {
            lines.push(format!("{route}: {note}"));
        }
    }
    lines.retain(|l| !l.is_empty());
    lines.join("\n")
}

/// Up to two letters for a cover tile: the artist's initials, else the
/// title's.
fn initials(track: &Track) -> String {
    let from = if track.artist.trim().is_empty() {
        &track.title
    } else {
        &track.artist
    };
    from.split_whitespace()
        .filter_map(|w| w.chars().find(|c| c.is_alphanumeric()))
        .flat_map(char::to_uppercase)
        .take(2)
        .collect()
}

/// The controls one deck is played with.
struct DeckControls {
    guard: opendj_engine::loader::LoadGuard,
    play: ControlHandle,
    cue: ControlHandle,
    cue_lit: ControlHandle,
    position: ControlHandle,
    bpm: ControlHandle,
    rate: ControlHandle,
    rate_range: ControlHandle,
    rate_dir: ControlHandle,
    loop_size: ControlHandle,
    looping: ControlHandle,
    loop_pending: ControlHandle,
    loop_start: ControlHandle,
    loop_end: ControlHandle,
    hotcues: [(ControlHandle, ControlHandle); 16],
    hotcue_page: ControlHandle,
    session_hotcues: ControlHandle,
    /// A controller's LOAD button for this deck.
    load: ControlHandle,
}

impl DeckControls {
    fn new(reg: &ControlRegistry, deck: usize) -> Self {
        let g = deck_group(deck);
        let get = |item: &str| {
            reg.get(&g, item)
                .unwrap_or_else(|| panic!("the engine has no {g},{item}"))
        };
        reg.free("[Controls]", "AllowLoadWithFaderDown");
        Self {
            guard: opendj_engine::loader::LoadGuard::for_deck(reg, deck).unwrap(),
            play: get("play"),
            cue: get("cue_default"),
            cue_lit: get("cue_indicator"),
            position: get("playposition"),
            bpm: get("bpm"),
            rate: get("rate"),
            rate_range: get("rateRange"),
            rate_dir: get("rate_dir"),
            loop_size: get("beatloop_size"),
            looping: get("loop_enabled"),
            loop_pending: get("loop_in_pending"),
            loop_start: get("loop_start_position"),
            loop_end: get("loop_end_position"),
            hotcue_page: reg.free(&g, "hotcue_page"),
            session_hotcues: get("session_hotcues"),
            hotcues: std::array::from_fn(|i| {
                let n = i + 1;
                (
                    get(&format!("hotcue_{n}_enabled")),
                    get(&format!("hotcue_{n}_position")),
                )
            }),
            load: reg.free(&g, "LoadSelectedTrack"),
        }
    }
}

impl DeckControls {
    /// The tempo against the track's own, "+1.2%".
    fn tempo_text(&self) -> String {
        let dir = if self.rate_dir.get() < 0.0 { -1.0 } else { 1.0 };
        let percent = self.rate.get() * self.rate_range.get() * dir * 100.0;
        if percent.abs() < 0.005 {
            "0.00%".into()
        } else {
            format!("{percent:+.2}%")
        }
    }

    fn bars(&self, track: &Track, now: f64) -> String {
        if track.bpm <= 0. {
            return "--.-".into();
        }
        let next = self
            .hotcues
            .iter()
            .filter(|(on, _)| on.get_bool())
            .map(|(_, at)| at.get())
            .filter(|&at| at > now + 0.005)
            .min_by(f64::total_cmp);
        let beat = track.beat_at(now);
        // Count down to the next stored hot cue, otherwise count forward.
        let ticks = next
            .map_or(beat.floor() + 1., |at| (track.beat_at(at) - beat).ceil())
            .max(1.) as u64;
        format!("{:02}.{}", (ticks - 1) / 4 + 1, (ticks - 1) % 4 + 1)
    }

    /// What the loop unit shows: the beat loop size, or while a loop made
    /// with IN and OUT plays, its own length.
    fn loop_text(&self, track: &Track) -> String {
        let size = self.loop_size.get();
        let beats = self
            .looping
            .get_bool()
            .then(|| track.beat_at(self.loop_end.get()) - track.beat_at(self.loop_start.get()))
            .filter(|beats| (beats - size).abs() > 0.01)
            .unwrap_or(size);
        loop_label(beats)
    }
}

/// "4", "1/2", "3.5": a loop length in beats.
fn loop_label(beats: f64) -> String {
    if beats == 0.75 {
        "3/4".into()
    } else if beats >= 1.0 {
        format!("{}", (beats * 100.0).round() / 100.0)
    } else if beats > 0.0 {
        format!("1/{}", (1.0 / beats).round())
    } else {
        String::new()
    }
}

/// The header's beat and phrase counter for `track` at `seconds`.
fn beat_count(
    track: &Track,
    seconds: f64,
    playing: bool,
    phrases: &[(f64, opendj_waveform::PhraseKind)],
) -> BeatCount {
    let Some(c) = beat_counter::count(track, seconds, phrases) else {
        return BeatCount::default();
    };
    let color = |k| slint::Color::from_argb_encoded(0xff00_0000 | beat_counter::kind_color(k));
    BeatCount {
        shown: true,
        playing,
        beat: c.beat as i32,
        bar: c.bar_in_group as i32,
        last_bar: c.bars_left == 1,
        label: c.label().into(),
        countdown: c.countdown().into(),
        next_text: c.next_text().into(),
        next_color: c
            .next
            .map_or(slint::Color::from_rgb_u8(0x9e, 0x9e, 0xa3), color),
        kind_name: c.kind.map_or("BEAT", beat_counter::kind_name).into(),
        has_kind: c.kind.is_some(),
        kind_color: c.kind.map_or(slint::Color::default(), color),
        ..Default::default()
    }
}

/// Controls the desktop's parts find by name (see `Controls` in
/// crates/app/ui/controls.slint).
#[derive(Default)]
struct Resolved {
    handles: Vec<ControlHandle>,
    by_name: HashMap<(String, String), i32>,
}

/// Binds the `Controls` global to the engine's controls, as the desktop
/// app does. Returns a number that moves whenever any control the window
/// reads changes, to bump `Controls.tick` with.
fn bind_controls(window: &AppWindow, registry: Arc<ControlRegistry>) -> impl Fn() -> u64 {
    let handles: Rc<RefCell<Resolved>> = Default::default();
    let controls = window.global::<Controls>();
    let get = {
        let handles = handles.clone();
        move |i: i32| -> Option<ControlHandle> {
            usize::try_from(i)
                .ok()
                .and_then(|i| handles.borrow().handles.get(i).cloned())
        }
    };
    {
        let handles = handles.clone();
        controls.on_resolve(move |group, key| {
            let k = (group.to_string(), key.to_string());
            let mut h = handles.borrow_mut();
            if let Some(i) = h.by_name.get(&k) {
                return *i;
            }
            let Some(handle) = registry.get(&k.0, &k.1) else {
                eprintln!("the window refers to unknown control {},{}", k.0, k.1);
                return -1;
            };
            let i = h.handles.len() as i32;
            h.handles.push(handle);
            h.by_name.insert(k, i);
            i
        });
    }
    let g = get.clone();
    controls.on_parameter(move |i, _| g(i).map_or(0.0, |c| c.get_parameter() as f32));
    let g = get.clone();
    controls.on_value(move |i, _| g(i).map_or(0.0, |c| c.get() as f32));
    // Where a controller's fader is while it waits to pick the control up.
    let g = get.clone();
    controls.on_hardware(move |i, _| {
        g(i).and_then(|c| {
            let hw = opendj_controllers::pickup::hardware_position(c.key())?;
            ((hw - c.get_parameter()).abs() > opendj_controllers::pickup::THRESHOLD)
                .then_some(hw as f32)
        })
        .unwrap_or(-1.0)
    });
    let g = get.clone();
    controls.on_set_parameter(move |i, p| {
        if let Some(c) = g(i) {
            c.set_parameter(p as f64)
        }
    });
    let g = get.clone();
    controls.on_set_value(move |i, v| {
        if let Some(c) = g(i) {
            c.set(v as f64)
        }
    });
    let g = get.clone();
    controls.on_toggle(move |i| {
        if let Some(c) = g(i) {
            c.toggle()
        }
    });
    controls.on_reset(move |i| {
        if let Some(c) = get(i) {
            c.reset()
        }
    });
    move || {
        let h = handles.borrow();
        // Each version only goes up, so their sum moves when any one does;
        // a newly resolved control adds to it too.
        h.handles.iter().map(|c| c.version() as u64).sum::<u64>()
            + h.handles.len() as u64
            + opendj_controllers::pickup::version()
    }
}

/// A track's phrases, earliest first, as the beat counter takes them.
type Phrases = Vec<(f64, opendj_waveform::PhraseKind)>;

/// The built-in effects, for the FX panel and the Pad FX pads: their
/// names by `loaded_effect`, each one's second knob named, and the picker's
/// list in the desktop's order (by kind, then A to Z).
fn show_effects(window: &AppWindow) {
    use opendj_engine::{parameter_names, AVAILABLE_EFFECTS, EFFECT_MENU_ORDER};
    let list = window.global::<EffectList>();
    let names: Vec<SharedString> = AVAILABLE_EFFECTS.iter().map(|&n| n.into()).collect();
    list.set_names(ModelRc::new(VecModel::from(names)));
    list.set_builtin_count(AVAILABLE_EFFECTS.len() as i32);
    let mut values: Vec<i32> = list.get_slider_params().iter().collect();
    values.resize(AVAILABLE_EFFECTS.len(), -1);
    values[38] = 1; // Sweep uses meta for colour, its separate knob for effect level.
    list.set_slider_params(ModelRc::new(VecModel::from(values)));
    let params = list.get_slider_params();
    let labels: Vec<SharedString> = (0..AVAILABLE_EFFECTS.len())
        .map(|i| {
            let p = params.row_data(i).unwrap_or(-1);
            usize::try_from(p)
                .ok()
                .and_then(|p| parameter_names((i + 1) as f64).get(p).copied())
                .unwrap_or("")
                .into()
        })
        .collect();
    list.set_slider_labels(ModelRc::new(VecModel::from(labels)));
    let choices: Vec<FxChoice> = EFFECT_MENU_ORDER
        .iter()
        .filter_map(|&n| {
            Some(FxChoice {
                name: (*AVAILABLE_EFFECTS.get(n.checked_sub(1)?)?).into(),
                number: n as i32,
            })
        })
        .collect();
    window.set_effects(ModelRc::new(VecModel::from(choices)));
}

/// The two granted sources and the iPad each have one browser. Moving
/// the listing preserves its tree, filter, sort direction and folded nodes.
/// Transport, Automix, scan generations and deck artwork stay global.
#[derive(Default)]
struct SavedBrowser {
    root: PathBuf,
    generation: u64,
    listing: library::Listing,
    tracks: Vec<Arc<Track>>,
    analysis: HashMap<PathBuf, PathBuf>,
    cloud: HashSet<PathBuf>,
    lists: Option<library::Lists>,
    from_mac: HashSet<PathBuf>,
    mac_note: String,
    selected: i32,
    folders: bool,
}

const LOCAL_SOURCE: usize = 2;

fn source_label(path: &std::path::Path) -> SharedString {
    if let Some(slot) = folder::slot_for(path) {
        format!("USB {}", slot + 1).into()
    } else if path == local_music_folder() {
        "Local".into()
    } else {
        folder::source_name(path).into()
    }
}

/// What the screen shows that isn't in a control.
struct State {
    active_source: usize,
    source_generation: u64,
    saved: [Option<SavedBrowser>; 3],
    tracks: Vec<Arc<Track>>,
    /// The tree's open folder and the tracks listed from it.
    listing: library::Listing,
    /// The tracks on the decks when the list was last shown, by path, to
    /// mark their rows.
    on_decks: Vec<Option<PathBuf>>,
    /// Both a change of selected stems and a resize invalidate this thumbnail.
    overviews: [(std::sync::Weak<opendj_engine::Waveform>, (u32, u32), Image); DECKS],
    /// Each deck's cover, and the track (by address) it is for.
    covers: [(usize, Option<Image>); DECKS],
    status: Option<(String, Instant)>,
    /// Only the latest request can publish a scan, even on a quick reconnect.
    scan_id: u64,
    /// The folder the tracks are in.
    folder: PathBuf,
    /// Granted audio paths mapped to their exported Pioneer ANLZ previews.
    analysis: HashMap<PathBuf, PathBuf>,
    /// Tracks still in iCloud Drive, being downloaded.
    cloud: HashSet<PathBuf>,
    /// The Mac's crates and playlists, from its library's backup.
    lists: Option<library::Lists>,
    /// The tracks whose details come from the Mac's library, which a
    /// finished iCloud download mustn't read again from the file's tags.
    from_mac: HashSet<PathBuf>,
    /// Where the library came from, for the status line.
    mac_note: String,
    /// Each deck's phrases for the counter, and the track (by address) and
    /// how much of its waveform they were found from.
    phrases: [(usize, usize, Phrases); DECKS],
    /// The Automix list.
    queue: Queue,
}

/// The tracks Automix plays next. Each gets its own id when it is added,
/// so the same track can be on the list twice, and a rescan, which numbers
/// the folder's tracks again, doesn't mix them up.
#[derive(Default)]
struct Queue {
    tracks: Vec<Arc<Track>>,
    next_id: usize,
    /// Bumped on every change, to list it again.
    version: u64,
}

impl Queue {
    /// Ids well clear of the folder's (its file numbers).
    const FIRST_ID: usize = 1 << 40;

    fn add(&mut self, track: &Track) {
        let mut t = track.clone();
        t.id = Self::FIRST_ID + self.next_id;
        self.next_id += 1;
        self.tracks.push(Arc::new(t));
        self.version += 1;
    }

    fn remove_at(&mut self, index: usize) {
        if index < self.tracks.len() {
            self.tracks.remove(index);
            self.version += 1;
        }
    }

    /// Takes out rows `first` to `last`.
    fn remove_rows(&mut self, first: usize, last: usize) {
        if first < self.tracks.len() {
            self.tracks.drain(first..=last.min(self.tracks.len() - 1));
            self.version += 1;
        }
    }
}

/// Automix's view of the tablet: the list, and the engine to load with
/// (with the hot cues saved for the track, as LOAD does).
struct AutomixHost<'a> {
    queue: &'a mut Queue,
    engine: &'a AudioEngine,
    cues: &'a cues::CueStore,
}

impl automix::Host for AutomixHost<'_> {
    fn track_at(&self, index: usize) -> Option<Arc<Track>> {
        self.queue.tracks.get(index).cloned()
    }

    fn queued(&self) -> usize {
        self.queue.tracks.len()
    }

    fn remove(&mut self, id: usize) {
        if let Some(i) = self.queue.tracks.iter().position(|t| t.id == id) {
            self.queue.remove_at(i);
        }
    }

    fn requeue(&mut self, id: usize) {
        if let Some(i) = self.queue.tracks.iter().position(|t| t.id == id) {
            let t = self.queue.tracks.remove(i);
            self.queue.tracks.push(t);
            self.queue.version += 1;
        }
    }

    fn load(&mut self, deck: usize, track: Arc<Track>) {
        self.engine.load_track(deck, with_cues(&track, self.cues));
    }
}

/// The track with the hot cues saved for it, if there are any.
fn with_cues(track: &Arc<Track>, store: &cues::CueStore) -> Arc<Track> {
    let saved = path_of(track).and_then(|p| store.saved(p));
    match saved {
        Some(hotcues) => {
            let mut t = (**track).clone();
            // Even an explicitly empty local list may hide original USB pads.
            if t.info.hotcues.iter().any(|c| !c.is_memory()) {
                t.info.cue_source = opendj_engine::track::CueSource::Protected;
            }
            t.info.hotcues = hotcues;
            Arc::new(t)
        }
        None => track.clone(),
    }
}

/// Keep URLs, temporary file paths and backend diagnostics out of the dialog.
fn hq_problem(reason: &str) -> &'static str {
    let reason = reason.to_ascii_lowercase();
    if reason.contains("memory") || reason.contains("allocation") {
        "HQ needs more memory. Unload other decks and retry."
    } else if reason.contains("no space")
        || reason.contains("disk full")
        || reason.contains("os error 28")
    {
        "HQ needs more storage. Free some space and retry."
    } else if reason.contains("checksum") || reason.contains("incomplete model download") {
        "HQ model download was incomplete. Check Wi-Fi and retry."
    } else if reason.contains("download")
        && (reason.contains("timeout") || reason.contains("timed out"))
    {
        "HQ download timed out. Check your connection and retry."
    } else if reason.contains("download") {
        "HQ download failed. Check your connection and retry."
    } else if reason.contains("vocal") || reason.contains("roformer") {
        "HQ vocals failed. Reload the track and retry."
    } else if reason.contains("backing") || reason.contains("htdemucs") || reason.contains("metal")
    {
        "HQ processing failed. Try CPU in Stems settings, then reload."
    } else if reason.contains("cache") {
        "HQ could not save stems. Check storage and retry."
    } else if reason.contains("complete track") {
        "Wait for the track to finish loading, then retry."
    } else {
        "HQ processing failed. Reload the track if it happens again."
    }
}

/// The engine publishes a zero before it has a first estimate. Show the
/// phase until there's actual progress, including on a cold model start.
fn hq_progress(value: Option<f32>) -> (String, f32) {
    match value {
        Some(n) if n.is_finite() && n > 0. => {
            let label = if n < 0.005 { "<1%" } else { "" };
            (label.into(), n.min(1.))
        }
        _ => ("Start…".into(), -1.),
    }
}

/// The stems part of a deck's info, as the desktop fills it: the stems
/// playing, whether high-quality ones are being made, and how far along.
fn stem_info(track: &Track, seconds: f64) -> DeckInfo {
    use opendj_engine::stems::{self, Quality, Separation};
    let fast_only = track.audio.as_ref().is_some_and(|a| a.fast_stems_only());
    let stems = track.audio.as_ref().and_then(|a| a.stems());
    let hq =
        stems.is_some_and(|s| s.playing_quality() == Quality::High && s.current().decoded() > 0);
    let complete = hq && stems.is_some_and(|s| s.current().is_complete());
    let ahead = stems.filter(|_| hq && !complete).and_then(|s| {
        s.current()
            .ready_seconds((seconds * f64::from(s.sample_rate)) as usize)
    });
    let path = path_of(track);
    // Another deck can run HQ for the same path. That job has no bearing
    // on this deck's Spleeter bank, even if the earlier HQ attempt failed.
    let separation = path
        .filter(|_| !fast_only && !complete)
        .and_then(stems::separation);
    // Done describes a previous job, not necessarily this playback. Its
    // cache could have been evicted since the last time we played the file.
    let busy = matches!(separation, Some(Separation::Waiting | Separation::Running));
    let (status, progress) = match separation {
        Some(Separation::Waiting) => ("Queued".into(), -1.),
        Some(Separation::Running) => models::hq_download().unwrap_or_else(|| {
            hq_progress(
                stems::separating()
                    .filter(|(p, _)| Some(p.as_path()) == path)
                    .map(|(_, done)| done),
            )
        }),
        Some(Separation::Failed(e)) => (hq_problem(&e).into(), -1.),
        _ if models::ON_DEMAND && hq && !complete => ("Partial".into(), -1.),
        _ => (String::new(), -1.),
    };
    DeckInfo {
        loaded: true,
        stem_names: ModelRc::new(VecModel::from(stems.map_or(Vec::new(), |s| {
            s.info
                .iter()
                .map(|i| SharedString::from(i.name.as_str()))
                .collect()
        }))),
        stem_colors: ModelRc::new(VecModel::from(stems.map_or(Vec::new(), |s| {
            s.info
                .iter()
                .map(|i| slint::Color::from_argb_encoded(0xff00_0000 | i.color))
                .collect()
        }))),
        stem_status: status.into(),
        stem_hq: hq,
        stem_ahead: ahead.map_or(-1, |n| n as i32),
        stem_preparing: busy && !complete,
        stem_progress: progress,
        // The selected engine stays fixed until the next load.
        can_prepare_hq: track.audio.is_some()
            && !fast_only
            && path.is_some()
            && !complete
            && !busy
            && if models::ON_DEMAND {
                !path.is_some_and(stems::is_ni_stem)
            } else {
                stems.is_some_and(|s| s.decoded() > 0)
            },
        ..Default::default()
    }
}

fn path_of(track: &Track) -> Option<&std::path::Path> {
    match &track.source {
        opendj_engine::Source::File(p) => Some(p),
        _ => None,
    }
}

impl State {
    fn switch_source(
        &mut self,
        root: PathBuf,
        selected: i32,
        folders: bool,
    ) -> Option<(i32, bool)> {
        use std::mem::{replace, take};
        let slot = folder::slot_for(&root).unwrap_or(LOCAL_SOURCE);
        let old = replace(&mut self.active_source, slot);
        self.saved[old] = Some(SavedBrowser {
            root: replace(&mut self.folder, root),
            generation: replace(&mut self.source_generation, folder::generation(slot)),
            listing: take(&mut self.listing),
            tracks: take(&mut self.tracks),
            analysis: take(&mut self.analysis),
            cloud: take(&mut self.cloud),
            lists: self.lists.take(),
            from_mac: take(&mut self.from_mac),
            mac_note: take(&mut self.mac_note),
            selected,
            folders,
        });
        self.status = None;
        let cached = self.saved[slot]
            .take()
            .filter(|s| s.root == self.folder && s.generation == self.source_generation)?;
        self.listing = cached.listing;
        self.tracks = cached.tracks;
        self.analysis = cached.analysis;
        self.cloud = cached.cloud;
        self.lists = cached.lists;
        self.from_mac = cached.from_mac;
        self.mac_note = cached.mac_note;
        Some((cached.selected, cached.folders))
    }

    /// The track on list row `row`.
    fn picked(&self, row: i32) -> Option<&Arc<Track>> {
        let i = *self.listing.shown.get(usize::try_from(row).ok()?)?;
        self.tracks.get(i)
    }
}

/// Lists the open folder's tracks, and the tree beside them.
fn show_library(w: &AppWindow, s: &State) {
    w.set_searching(!s.listing.query.is_empty());
    w.set_sort_column(s.listing.sort_column.unwrap_or(-1));
    w.set_ascending(!s.listing.descending);
    w.set_folders(s.listing.tree());
    w.set_current_folder(s.listing.current);
    w.set_shared(s.lists.as_ref().is_some_and(|l| !l.lists.is_empty()));
    w.set_rows(s.listing.rows(&s.tracks, &s.cloud, &s.on_decks));
    w.set_folder(s.listing.name().into());
    w.set_duration(s.listing.duration(&s.tracks));
    let n = s.listing.shown.len() as i32;
    let at = w.get_selected();
    let at = if n == 0 { -1 } else { at.clamp(0, n - 1) };
    w.set_selected(at);
    w.global::<LibraryEdit>().invoke_pick_rows(at, at, false);
}

/// What the status line says about the iCloud downloads, else where the
/// library came from.
fn status_text(n: usize, note: &str) -> SharedString {
    match n {
        0 => note.into(),
        1 => "1 track is downloading from iCloud".into(),
        n => format!("{n} tracks are downloading from iCloud").into(),
    }
}

/// The Mac's lists with their tracks as indices into the iPad's `tracks`
/// (sorted since `files` was read): a list keeps only the tracks here.
fn mac_lists(
    mac: &shared::Shared,
    files: &[PathBuf],
    found: &HashMap<usize, usize>,
    tracks: &[Arc<Track>],
) -> library::Lists {
    let at: HashMap<&std::path::Path, usize> = tracks
        .iter()
        .enumerate()
        .filter_map(|(i, t)| Some((path_of(t)?, i)))
        .collect();
    // Each Mac track's place among the iPad's tracks.
    let place: HashMap<usize, usize> = found
        .iter()
        .filter_map(|(&file, &t)| Some((t, *at.get(files[file].as_path())?)))
        .collect();
    let here =
        |of: &[usize]| -> Vec<usize> { of.iter().filter_map(|t| place.get(t).copied()).collect() };
    let mut lists = HashMap::new();
    for p in &mac.lists {
        let of = match p.kind {
            opendj_library::PlaylistKind::Smart => here(&mac.smart(p)),
            _ => mac.members.get(&p.id).map_or(Vec::new(), |m| here(m)),
        };
        lists.insert(p.id, of);
    }
    library::Lists::from_mac(mac.lists.clone(), lists)
}

/// Reads the folder's tracks off the UI thread, then lists them. Tracks
/// still in iCloud are listed by name and asked for.
fn scan(
    window: slint::Weak<AppWindow>,
    state: Rc<RefCell<State>>,
    startup: Option<(Rc<AudioEngine>, Rc<RefCell<cues::CueStore>>)>,
) {
    let (folder, scan_id, source_index, generation) = {
        let mut s = state.borrow_mut();
        s.scan_id = s.scan_id.wrapping_add(1);
        (
            s.folder.clone(),
            s.scan_id,
            s.active_source,
            s.source_generation,
        )
    };
    let usb = source_index < LOCAL_SOURCE;
    let loose = usb
        && window.upgrade().is_some_and(|w| {
            let ui = w.global::<SourceUi>();
            if source_index == 0 {
                ui.get_mp3_one()
            } else {
                ui.get_mp3_two()
            }
        });
    let show_empty = usb
        && window.upgrade().is_some_and(|w| {
            let ui = w.global::<SourceUi>();
            if source_index == 0 {
                ui.get_empty_one()
            } else {
                ui.get_empty_two()
            }
        });
    if usb && folder::granted(source_index).as_ref() != Some(&folder) {
        if let Some(w) = window.upgrade() {
            w.global::<SourceUi>().set_scanning_slot(-1);
            w.set_status("Drive offline. Reconnect it or choose another source.".into());
        }
        return;
    }
    if let Some(w) = window.upgrade() {
        w.global::<SourceUi>()
            .set_scanning_slot(if usb { source_index as i32 } else { -1 });
        w.set_status(if usb {
            "".into()
        } else {
            "Reading your tracks…".into()
        });
        if state.borrow().tracks.is_empty() {
            w.set_folder(if usb {
                source_label(&folder)
            } else {
                folder_name(&folder).into()
            });
        }
        w.set_source_name(source_label(&folder));
    }
    let (tx, rx) = std::sync::mpsc::channel();
    let requested = folder.clone();
    std::thread::spawn(move || {
        let mut dirs = Vec::new();
        let (mut files, mut cloud, playlists) =
            folder::scan_files(&folder, show_empty.then_some(&mut dirs));
        // Only an explicitly built Simulator fixture bundle may supply tracks.
        // A production install always opens the user's own library.
        let documents = local_music_folder();
        let demo = cfg!(all(target_os = "ios", target_env = "sim"))
            && folder == documents
            && files.is_empty()
            && std::env::current_exe()
                .is_ok_and(|exe| exe.with_file_name("Practice").join("tracks.json").is_file());
        let mut practice: HashMap<String, (f64, String)> = HashMap::new();
        if demo {
            if let Ok(exe) = std::env::current_exe() {
                let bundle = exe.with_file_name("Practice");
                files = folder::audio_files(&bundle).0;
                practice = std::fs::read(bundle.join("tracks.json"))
                    .ok()
                    .and_then(|bytes| serde_json::from_slice(&bytes).ok())
                    .unwrap_or_default();
            }
        }
        // The Mac's library, from the newest backup in the music folder
        // or the app's own folder.
        let mac = if usb {
            Ok(None)
        } else {
            shared::Shared::load(&[&folder, &documents])
        };
        let found = match &mac {
            Ok(Some(m)) => m.matches(&files),
            _ => HashMap::new(),
        };
        let mut source = if demo {
            library::portable::Sources::default()
        } else if usb {
            library::portable::usb(&folder, &files, &playlists)
        } else {
            library::portable::read(&folder, &files, &playlists)
        };
        if usb && !show_empty {
            library::portable::hide_empty(&mut source.rekordbox);
        }
        if usb && loose {
            source.note.push_str(" · MP3s included");
        }
        let mut tracks: Vec<Arc<Track>> = files
            .iter()
            .enumerate()
            .filter_map(|(i, p)| {
                if usb && !library::portable::usb_visible(&source, i, p, loose) {
                    return None;
                }
                if let Some((bpm, key)) = p
                    .file_name()
                    .and_then(|n| n.to_str())
                    .and_then(|n| practice.get(n))
                {
                    // These renders start exactly on beat one. Do not ask an
                    // online model to refine a grid we already know.
                    if let Err(err) =
                        opendj_engine::cache::seed_bundled(p, &p.with_extension("analysis"))
                    {
                        eprintln!("practice waveform cache: {err}");
                    }
                    let mut t = opendj_engine::scan::read_track(i, p);
                    t.title = t
                        .title
                        .split_once(" - ")
                        .map(|(_, title)| title.to_string())
                        .unwrap_or(t.title);
                    t.artist = "FR-AZ".to_string();
                    t.bpm = *bpm;
                    t.key.clone_from(key);
                    t.first_beat = 0.;
                    t.info.fixed_grid = true;
                    t.info.grid_locked = true;
                    t.info.key_detected = Some(false);
                    return Some(Arc::new(t));
                }
                Some(Arc::new(match (&mac, found.get(&i)) {
                    (Ok(Some(m)), Some(&t)) => shared::on_ipad(&m.tracks[t], i, p),
                    _ => {
                        let mut t = opendj_engine::scan::read_track(i, p);
                        if let Some(tags) = source.tags.remove(&i) {
                            // Follow this export even if the browser later switches drives.
                            use opendj_engine::track::CueSource;
                            t.info.cue_source = if tags.has_hot_cues {
                                CueSource::Protected
                            } else {
                                source
                                    .analysis
                                    .get(p)
                                    .cloned()
                                    .map_or(CueSource::Unverified, CueSource::Analysis)
                            };
                            if !tags.title.is_empty() {
                                t.title = tags.title;
                            }
                            if !tags.artist.is_empty() {
                                t.artist = tags.artist;
                            }
                            if !tags.album.is_empty() {
                                t.album = tags.album;
                            }
                            if !tags.genre.is_empty() {
                                t.genre = tags.genre;
                            }
                            if tags.bpm > 0. && tags.bpm <= 1000. {
                                t.bpm = tags.bpm;
                            }
                            if !tags.key.is_empty() {
                                t.key = tags.key;
                                t.info.key_detected = Some(false);
                            }
                        }
                        if let Some(extras) = source.portable.remove(&i) {
                            dj_usb::apply(&mut t, extras);
                        }
                        t
                    }
                }))
            })
            .collect();
        if usb && !cloud.is_empty() {
            let visible: HashSet<_> = tracks.iter().filter_map(|t| path_of(t)).collect();
            cloud.retain(|path| visible.contains(path.as_path()));
        }
        if demo {
            // Use the numbered original file names for the starting deck order.
            tracks.sort_by(|a, b| path_of(a).cmp(&path_of(b)));
        } else {
            tracks.sort_by_cached_key(|t| {
                (
                    library::portable::sort_key(&t.artist),
                    library::portable::sort_key(&t.title),
                )
            });
        }
        let from_mac: HashSet<PathBuf> = found.keys().map(|&i| files[i].clone()).collect();
        let (mut lists, mut note) = match mac {
            Ok(Some(m)) => {
                let lists = mac_lists(&m, &files, &found, &tracks);
                let note = format!(
                    "Library from your Mac ({}): {} of {} tracks here",
                    m.from,
                    found.len(),
                    m.tracks.len()
                );
                (Some(lists), note)
            }
            Ok(None) => (None, String::new()),
            Err(e) => (None, e),
        };
        let analysis = std::mem::take(&mut source.analysis);
        library::add_playlists(&mut lists, &mut note, source, &tracks);
        // Resolve playlist file numbers before namespacing engine IDs.
        // Grids on different drives must never share an undo history.
        if source_index < LOCAL_SOURCE {
            for t in &mut tracks {
                Arc::make_mut(t).id |= (source_index + 1) << 32;
            }
        }
        let cloud: HashSet<PathBuf> = cloud.into_iter().collect();
        let _ = tx.send((
            tracks,
            cloud.clone(),
            lists,
            from_mac,
            note,
            demo,
            analysis,
            dirs,
        ));
        for path in &cloud {
            folder::download(path);
        }
    });
    // Polled rather than sent across: the tracks stay on this thread.
    let timer = Rc::new(slint::Timer::default());
    let keep = timer.clone();
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(100),
        move || {
            if state.borrow().scan_id != scan_id {
                keep.stop();
                return;
            }
            if source_index < LOCAL_SOURCE
                && (folder::generation(source_index) != generation
                    || folder::granted(source_index).as_ref() != Some(&requested))
            {
                keep.stop();
                if let Some(w) = window.upgrade() {
                    w.global::<SourceUi>().set_scanning_slot(-1);
                    w.set_status("Drive changed. Waiting for a connected source.".into());
                }
                return;
            }
            let (tracks, cloud, lists, from_mac, note, demo, analysis, dirs) = match rx.try_recv() {
                Ok(result) => result,
                Err(std::sync::mpsc::TryRecvError::Empty) => return,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    keep.stop();
                    if let Some(w) = window.upgrade() {
                        w.global::<SourceUi>().set_scanning_slot(-1);
                        w.set_status(
                            "Couldn't finish reading this source. Check Files and tap RESCAN."
                                .into(),
                        );
                    }
                    return;
                }
            };
            keep.stop();
            let Some(w) = window.upgrade() else {
                return;
            };
            let mut s = state.borrow_mut();
            w.global::<SourceUi>().set_scanning_slot(-1);
            if s.folder != requested {
                return;
            }
            if demo && !tracks.is_empty() {
                if let Some((engine, store)) = &startup {
                    for (deck, track) in tracks.iter().take(DECKS).enumerate() {
                        engine.load_track(deck, with_cues(track, &store.borrow()));
                    }
                }
            }
            w.set_status(if tracks.is_empty() {
                if usb && !loose {
                    "No matching rekordbox tracks. Choose the USB root or turn on Load MP3s.".into()
                } else if usb {
                    "No matching rekordbox tracks or MP3s found in this folder.".into()
                } else if folder::CAN_PICK {
                    "Tap SOURCE and select your USB drive or music folder in Files".into()
                } else {
                    "No tracks yet: copy music into the folder, then Rescan".into()
                }
            } else if demo {
                "Practice tracks   ·   Tap ▶ to play or SOURCE to choose music".into()
            } else {
                status_text(cloud.len(), &note)
            });
            let ui = w.global::<SourceUi>();
            let playlists = lists.as_ref().map_or(0, library::Lists::playlist_count);
            if source_index == 0 {
                ui.set_usb1_tracks(tracks.len() as i32);
                ui.set_usb1_playlists(playlists);
            } else if source_index == 1 {
                ui.set_usb2_tracks(tracks.len() as i32);
                ui.set_usb2_playlists(playlists);
            }
            let selected = s.listing.selection(w.get_selected(), &s.tracks);
            // Discard thumbnails that may have been requested against a
            // cached version of this library while the rescan was running.
            s.scan_id = s.scan_id.wrapping_add(1);
            s.analysis = analysis;
            s.tracks = tracks;
            s.cloud = cloud;
            s.lists = lists;
            s.from_mac = from_mac;
            s.mac_note = note;
            let s = &mut *s;
            if show_empty {
                s.listing
                    .refresh_with_folders(&s.folder, &s.tracks, s.lists.as_ref(), dirs);
            } else {
                s.listing.refresh(&s.folder, &s.tracks, s.lists.as_ref());
            }
            let row = selected.and_then(|mark| s.listing.find_selection(&mark, &s.tracks));
            w.set_selected(row.unwrap_or(0));
            show_library(&w, s);
            if let Some(row) = row {
                w.invoke_show_row(row);
            }
        },
    );
}

/// Re-reads the iCloud tracks that have downloaded since the last look,
/// in place, so the list doesn't jump.
fn arrived(w: &AppWindow, s: &mut State) {
    if s.cloud.is_empty() {
        return;
    }
    let here: Vec<PathBuf> = s
        .cloud
        .iter()
        .filter(|p| folder::is_here(p))
        .cloned()
        .collect();
    if here.is_empty() {
        return;
    }
    for t in s.tracks.iter_mut() {
        let from_mac = path_of(t).is_some_and(|p| s.from_mac.contains(p));
        if !from_mac && path_of(t).is_some_and(|p| here.iter().any(|h| h == p)) {
            let path = path_of(t).map(|p| p.to_path_buf()).unwrap_or_default();
            let mut fresh = opendj_engine::scan::read_track(t.id, &path);
            fresh.info.cue_source = t.info.cue_source.clone();
            fresh.info.hotcues.clone_from(&t.info.hotcues);
            *t = Arc::new(fresh);
        }
    }
    for p in &here {
        s.cloud.remove(p);
    }
    // In place: the rows keep their order, so the list doesn't jump.
    w.set_rows(s.listing.rows(&s.tracks, &s.cloud, &s.on_decks));
    if s.status.is_none() {
        w.set_status(status_text(s.cloud.len(), &s.mac_note));
    }
}

/// Starts the engine on a thread of its own with room to build it: the
/// engine is a few hundred KB, built by value, and an unoptimised build
/// overflows iPadOS's 1 MB main-thread stack (EXC_BAD_ACCESS in
/// `Engine::new`). The desktop's main thread has 8 MB.
fn start_engine(registry: Arc<ControlRegistry>, setup: AudioSetup) -> AudioEngine {
    std::thread::Builder::new()
        .name("engine-start".into())
        .stack_size(64 * 1024 * 1024)
        .spawn(move || AudioEngine::start(registry, &setup))
        .expect("can't start a thread for the engine")
        .join()
        .unwrap_or_else(|e| std::panic::resume_unwind(e))
}

/// On iPadOS: no status bar over the top bar (the AUDIO and CONTROLLER
/// pills sit where the clock would), and a touch at the top or bottom edge
/// goes to the app first rather than to Control Center or the Home swipe.
#[cfg(target_os = "ios")]
fn full_screen() -> Result<(), slint::PlatformError> {
    use slint::winit_030::winit::platform::ios::{
        ScreenEdge, ValidOrientations, WindowAttributesExtIOS,
    };
    slint::BackendSelector::new()
        .with_winit_window_attributes_hook(|a| {
            a.with_valid_orientations(ValidOrientations::Landscape)
                .with_prefers_status_bar_hidden(true)
                .with_prefers_home_indicator_hidden(true)
                .with_preferred_screen_edges_deferring_system_gestures(
                    ScreenEdge::TOP | ScreenEdge::BOTTOM,
                )
        })
        .select()
}

#[cfg(not(target_os = "ios"))]
fn full_screen() -> Result<(), slint::PlatformError> {
    Ok(())
}

fn main() -> Result<(), slint::PlatformError> {
    session::start();
    if std::env::var_os("FROS_TABLET_OFFLINE").is_none() {
        models::install();
    } else {
        opendj_engine::separation::set_on_load(false);
    }
    // Loading a track never starts stem separation by default. Use a stem control to request separation.
    if models::ON_DEMAND {
        opendj_engine::separation::set_on_load(false);
    }
    // Processing starts on a stem request. Merely loading a track should
    // not queue a whole-song job on every deck.
    opendj_engine::separation::set_hq_auto(false);
    let output = Rc::new(RefCell::new(session::output()));
    let registry = ControlRegistry::new();
    let setup = audio_setup(output.borrow().channels);
    let engine = Rc::new(start_engine(registry.clone(), setup));

    // On the standalone players SYNC returns to the grid after a manual
    // jog or scratch. The shared engine keeps the desktop policy by default.
    registry
        .get("[Master]", "sync_relock")
        .unwrap()
        .set_bool(true);
    // The standalone Beat FX strip starts idle on the master bus.
    // Ping Pong is the Echo DSP with full stereo cross-feedback.
    for (unit, control, value) in [
        ("[EffectRack1_EffectUnit5]", "route", 6.),
        ("[EffectRack1_EffectUnit5_Effect1]", "parameter3", 1.),
        ("[EffectRack1_EffectUnit5_Effect1]", "beats", 1.),
    ] {
        if let Some(handle) = registry.get(unit, control) {
            handle.set(value);
        }
    }
    preferences::restore(&registry);
    let mut master_tempo = preferences::MasterTempo::new(&registry);
    let mut deck_effects = preferences::DeckEffects::new(&registry);
    // The browser's controls, before any controller mapping looks for them.
    let decks: [DeckControls; DECKS] = std::array::from_fn(|d| DeckControls::new(&registry, d));
    let decks = Rc::new(decks);
    let browse = [
        (registry.free("[Library]", "MoveVertical"), 1.0),
        (registry.free("[Library]", "ScrollVertical"), 1.0),
        (registry.free("[Library]", "MoveDown"), 1.0),
        (registry.free("[Library]", "MoveUp"), -1.0),
        (registry.free("[Playlist]", "SelectTrackKnob"), 1.0),
        (registry.free("[Playlist]", "SelectNextTrack"), 1.0),
        (registry.free("[Playlist]", "SelectPrevTrack"), -1.0),
    ];
    let focus = registry.free("[Library]", "focused_widget");
    focus.set(3.);
    let mut back = automix::Press::new(registry.free("[Library]", "MoveFocusBackward"));
    let mut next = automix::Press::new(registry.free("[Library]", "MoveFocusForward"));
    let mut enter = automix::Press::new(registry.free("[Library]", "GoToItem"));
    let sort = registry.free("[Library]", "sort_column_toggle");
    let mut enqueue = automix::Press::new(registry.free("[Library]", "AutoDjAddBottom"));
    let layout = registry.free("[Skin]", "layout");
    let maximize = registry.toggle("[Master]", "maximize_library");
    let mut maximized = false;
    let mut related = automix::Press::new(registry.free("[Library]", "RelatedTracks"));
    let mut palette = automix::Press::new(registry.free("[Library]", "PlaylistPalette"));
    registry.create(
        "[DDJFLX10Screens]",
        "page",
        1.,
        1.,
        5.,
        opendj_control::Behavior::Free,
    );
    let pad_tabs: [_; DECKS] = std::array::from_fn(|d| registry.free(&deck_group(d), "pad_tab"));
    let mut stem_bank = stem_bank::Bank::new(&registry);
    let mut loads: [_; DECKS] = std::array::from_fn(|d| automix::Press::new(decks[d].load.clone()));
    let mut zoom_in = automix::Press::new(registry.free("[Channel1]", "waveform_zoom_up"));
    let mut zoom_out = automix::Press::new(registry.free("[Channel1]", "waveform_zoom_down"));
    let layers = Layers::new(&registry);

    let midi_enabled = std::env::var_os("FROS_TABLET_NO_MIDI").is_none();
    #[cfg(not(windows))]
    let mappings = midi_enabled.then(controllers_dir).flatten();
    // Own the private per-process directory until the controller worker
    // has stopped. Reload can reopen its scripts at any point in a set.
    #[cfg(windows)]
    let resources = windows_assets::prepare(midi_enabled);
    #[cfg(windows)]
    let mappings = resources.as_ref().map(|dir| dir.path().to_path_buf());
    #[cfg(not(target_os = "ios"))]
    if mappings.is_some() {
        // These closures are called on demand by the HID mapping. Hold
        // the engine read lock only long enough to clone the current Arc.
        let loaded = engine.loaded_tracks();
        opendj_controllers::waves::set_source(Some(Arc::new(move |d, rate| {
            let track = loaded.read().ok().and_then(|t| t.get(d).cloned().flatten());
            track
                .and_then(|t| {
                    let w = &t.waveform;
                    w.levels.first().map(|level| {
                        opendj_controllers::waves::resample(level, w.bins_per_second, rate)
                    })
                })
                .unwrap_or_default()
        })));
        let loaded = engine.loaded_tracks();
        opendj_controllers::waves::set_cover_source(Some(Arc::new(move |d, size| {
            let track = loaded.read().ok().and_then(|t| t.get(d).cloned().flatten());
            track
                .and_then(|t| t.cover.clone())
                .map(|c| opendj_controllers::waves::square_cover(&c.rgba, c.width, c.height, size))
                .unwrap_or_default()
        })));
    }
    let controllers = Rc::new(match mappings {
        Some(dir) => Some(opendj_controllers::Controllers::start(
            registry.clone(),
            dir,
            Default::default(),
            Default::default(),
        )),
        None => {
            eprintln!("tablet controller discovery is off");
            None
        }
    });

    full_screen()?;
    let window = AppWindow::new()?;
    if models::ON_DEMAND {
        stem_settings::bind(&window);
    }
    window.set_hq_needs_download(models::hq_needs_download());
    window.set_show_set_timer(
        settings::load()["show_set_timer"]
            .as_bool()
            .unwrap_or(false),
    );
    let display = settings::load();
    window.set_head_position(display["head_position"].as_u64().unwrap_or(1).min(2) as i32);
    window.set_compact_four(display["compact_four"].as_bool().unwrap_or(true));
    window.set_zoom_index(display["initial_zoom"].as_u64().unwrap_or(2).min(4) as i32);
    window.on_display_changed(|head, compact, zoom| {
        settings::save(|v| {
            v["head_position"] = head.into();
            v["compact_four"] = compact.into();
            v["initial_zoom"] = zoom.into();
        })
    });
    window.on_save_set_timer(|on| settings::save(|v| v["show_set_timer"] = serde_json::json!(on)));
    online::setup(&window, engine.clone(), decks.clone());
    // Desktop test rigs start with unloaded tracks and need the browser.
    #[cfg(not(target_os = "ios"))]
    window.set_panel(0);
    producer_ui::bind(
        &window,
        engine.clone(),
        controllers.clone(),
        output.clone(),
        &registry,
    );
    // Set this window's theme only. Keep lighter blue for small text on black.
    let theme = window.global::<Theme>();
    let blue = slint::Color::from_rgb_u8(0x11, 0x6d, 0xd9);
    let light = slint::Color::from_rgb_u8(0x6c, 0xb9, 0xff);
    theme.set_accent(blue);
    theme.set_selection(blue);
    theme.set_lilac(blue);
    theme.set_lilac_text(light);
    theme.set_key(light);
    theme.set_automix(light);
    theme.set_loop(slint::Color::from_rgb_u8(0xff, 0xd3, 0x21));
    theme.set_on_selection(slint::Color::from_rgb_u8(255, 255, 255));
    theme.set_on_selection_dim(slint::Color::from_argb_u8(0xb0, 255, 255, 255));
    {
        let layers = layers.clone();
        window.on_select_layer(move |d| layers.select(d as usize));
    }
    {
        let reg = registry.clone();
        window.on_set_load_faded(move |value| preferences::set_load_faded(&reg, value));
    }
    {
        let reg = registry.clone();
        window.on_set_crossfader_enabled(move |value| {
            preferences::set_crossfader_enabled(&reg, value)
        });
    }
    {
        let reg = registry.clone();
        window.on_set_crossfader_reverse(move |value| {
            preferences::set_crossfader_reverse(&reg, value)
        });
    }
    {
        let reg = registry.clone();
        window.on_set_crossfader_curve(move |value| preferences::set_crossfader_curve(&reg, value));
    }
    {
        let reg = registry.clone();
        window.on_set_tempo_inverted(move |value| preferences::set_tempo_inverted(&reg, value));
    }
    {
        let reg = registry.clone();
        window.on_set_tempo_range(move |value| preferences::set_tempo_range(&reg, value));
    }
    library::setup(&window);
    let controls_version = bind_controls(&window, registry.clone());
    show_effects(&window);
    let mut last_version = u64::MAX;
    let mut last_rows: Vec<ControllerRow> = Vec::new();
    {
        let controllers = controllers.clone();
        window.on_reload_controllers(move || {
            if let Some(c) = (*controllers).as_ref() {
                c.reload_mappings();
            }
        });
    }
    window.set_can_pick_folder(folder::CAN_PICK);
    window.set_can_pick_speaker(cfg!(target_os = "ios"));
    show_audio(&window, &output.borrow(), &engine);
    {
        let (engine, output, weak) = (engine.clone(), output.clone(), window.as_weak());
        window.on_speaker_pick(move |on| {
            let error = session::request_speaker(on).err().unwrap_or_default();
            update_audio(&engine, &output, true);
            if let Some(w) = weak.upgrade() {
                w.set_speaker_error(error.into());
                show_audio(&w, &output.borrow(), &engine);
            }
        });
    }
    {
        let (engine, output, weak) = (engine.clone(), output.clone(), window.as_weak());
        window.on_audio_pick(move |master, phones, buffer| {
            let choice = settings::Audio {
                master: master.max(0) as u16,
                phones: u16::try_from(phones).ok(),
                buffer: buffer.max(0) as usize,
            };
            let saved = settings::audio();
            let picked = saved.picked(output.borrow().channels, choice);
            if saved != picked {
                settings::set_audio(picked);
                update_audio(&engine, &output, true);
            }
            if let Some(w) = weak.upgrade() {
                show_audio(&w, &output.borrow(), &engine);
            }
        });
    }

    {
        let engine = engine.clone();
        window.on_open_privacy(move || {
            if let Err(reason) = online_pages::privacy() {
                engine.alert(reason);
            }
        });
    }
    let folder = music_folder();
    let active_source = folder::slot_for(&folder).unwrap_or(LOCAL_SOURCE);
    let state = Rc::new(RefCell::new(State {
        active_source,
        source_generation: folder::generation(active_source),
        saved: Default::default(),
        tracks: Vec::new(),
        listing: library::Listing::default(),
        on_decks: Vec::new(),
        overviews: Default::default(),
        covers: Default::default(),
        status: None,
        folder,
        scan_id: 0,
        cloud: HashSet::new(),
        analysis: HashMap::new(),
        lists: None,
        from_mac: HashSet::new(),
        mac_note: String::new(),
        phrases: Default::default(),
        queue: Queue::default(),
    }));
    let cue_store = Rc::new(RefCell::new(cues::CueStore::open()));
    // The waveforms' look, as the desktop's Wave panel.
    let look = Rc::new(Cell::new(wave::Look::saved()));
    {
        let (style, palette) = look.get().picks();
        window.set_wave_style(style);
        window.set_wave_palette(palette);
        let (look, state, window_weak) = (look.clone(), state.clone(), window.as_weak());
        window.on_wave_look(move |style, palette| {
            let picked = wave::Look::from_picks(style, palette);
            look.set(picked);
            picked.save();
            // The overviews are drawn again in it.
            state.borrow_mut().overviews = Default::default();
            if let Some(w) = window_weak.upgrade() {
                let (style, palette) = picked.picks();
                w.set_wave_style(style);
                w.set_wave_palette(palette);
            }
        });
    }
    let mut cue_keeper = cues::CueKeeper::new(&registry, DECKS);
    let smart_banks: Rc<RefCell<[smart_pads::Bank; DECKS]>> = Default::default();
    {
        let banks = smart_banks.clone();
        window.on_smart_cues(move |d| {
            if let Some(bank) = banks.borrow_mut().get_mut(d as usize) {
                bank.tap();
            }
        });
    }

    // Return to Waveform only when the asynchronous replacement succeeds.
    // An inaccessible file or a newly raised fader leaves the browser open.
    let returning = Rc::new(RefCell::new(None));
    let load = {
        let returning = returning.clone();
        let loaded = engine.loaded_tracks();
        let (engine, state, window) = (engine.clone(), state.clone(), window.as_weak());
        let cue_store = cue_store.clone();
        let decks = decks.clone();
        move |deck: usize| {
            let s = state.borrow();
            let Some(w) = window.upgrade() else {
                return;
            };
            let Some(track) = s.picked(w.get_selected()) else {
                return;
            };
            if let Some(path) = path_of(track).filter(|p| s.cloud.contains(*p)) {
                folder::download(path);
                w.set_status("That track is still downloading from iCloud".into());
                return;
            }
            // With the hot cues saved for it.
            let track = with_cues(track, &cue_store.borrow());
            if deck >= DECKS {
                return;
            }
            if !decks[deck].guard.allows() {
                engine.alert(decks[deck].guard.blocked_message().into());
                return;
            }
            let previous = loaded
                .read()
                .ok()
                .and_then(|t| t[deck].as_ref()?.audio.as_ref().map(Arc::downgrade));
            if engine.load_track(deck, track.clone()) && w.get_panel() == 0 {
                *returning.borrow_mut() = Some((deck, track, previous, s.folder.clone()));
            }
        }
    };

    // Copying PC audio only makes it available. A separate, explicit
    // LOAD goes through the same deck protection and saved cues as Files.
    let _usb_prep = dj_usb::setup(&window, state.clone(), cue_store.clone());
    let _library_link = {
        let weak = window.as_weak();
        let engine = engine.clone();
        let decks = decks.clone();
        let layers = layers.clone();
        let cue_store = cue_store.clone();
        let loaded = engine.loaded_tracks();
        let returning = returning.clone();
        let state = state.clone();
        link_ui::setup(&window, move |d, track| {
            let Some(w) = weak.upgrade() else {
                return false;
            };
            if d >= DECKS || !decks[d].guard.allows() || opendj_engine::loader::asked(d).is_some() {
                return false;
            }
            let previous = loaded
                .read()
                .ok()
                .and_then(|t| t[d].as_ref()?.audio.as_ref().map(Arc::downgrade));
            let track = with_cues(&track, &cue_store.borrow());
            if !engine.load_track(d, track.clone()) {
                return false;
            }
            if w.get_panel() == 0 {
                *returning.borrow_mut() = Some((d, track, previous, state.borrow().folder.clone()));
            } else {
                layers.select(d);
                w.set_panel(3);
            }
            true
        })
    };

    {
        let decks = decks.clone();
        window.on_play(move |d| {
            let c = &decks[d as usize].play;
            c.set(if c.get_bool() { 0.0 } else { 1.0 });
        });
    }
    {
        let decks = decks.clone();
        window.on_cue(move |d, down| decks[d as usize].cue.set_bool(down));
    }
    {
        let decks = decks.clone();
        window.on_seek(move |d, at| {
            // The engine handles a live seek, including leaving a loop if
            // the new position falls outside it. Never toggle the transport.
            if let Some(deck) = decks.get(d as usize).filter(|_| at.is_finite()) {
                deck.position.set(f64::from(at.clamp(0., 1.)));
            }
        });
    }
    window.global::<FilesUi>().set_recursive(true);
    {
        let (state, weak) = (state.clone(), window.as_weak());
        window.global::<FilesUi>().on_set_recursive(move |on| {
            let Some(w) = weak.upgrade() else {
                return;
            };
            let mut s = state.borrow_mut();
            let s = &mut *s;
            s.listing.recursive(on, &s.folder, &s.tracks);
            w.set_selected(0);
            show_library(&w, s);
            if !s.listing.shown.is_empty() {
                w.invoke_show_row(0);
            }
        });
    }
    {
        let (state, weak) = (state.clone(), window.as_weak());
        window.on_sort(move |column| {
            let Some(w) = weak.upgrade() else {
                return;
            };
            let mut s = state.borrow_mut();
            let s = &mut *s;
            let row = s
                .listing
                .sort_selected(column, w.get_selected(), &s.folder, &s.tracks);
            w.set_selected(row.unwrap_or_default() as i32);
            show_library(&w, s);
            if let Some(i) = row {
                w.invoke_show_row(i as i32);
            }
        });
    }
    {
        let (state, window_weak) = (state.clone(), window.as_weak());
        window.on_search(move |query| {
            let Some(w) = window_weak.upgrade() else {
                return;
            };
            let mut s = state.borrow_mut();
            let s = &mut *s;
            s.listing.search(query.as_str(), &s.folder, &s.tracks);
            w.set_selected(0);
            show_library(&w, s);
            w.invoke_show_row(0);
        });
    }
    {
        let (state, weak) = (state.clone(), window.as_weak());
        window.on_category(move |category| {
            let Some(w) = weak.upgrade() else {
                return;
            };
            let mut s = state.borrow_mut();
            let s = &mut *s;
            s.listing.category(category, &s.folder, &s.tracks);
            w.set_selected(0);
            show_library(&w, s);
            w.invoke_show_row(0);
        });
    }
    {
        let (state, window_weak) = (state.clone(), window.as_weak());
        window.on_select_folder(move |row| {
            let Some(w) = window_weak.upgrade() else {
                return;
            };
            let mut s = state.borrow_mut();
            let s = &mut *s;
            s.listing.open(row.max(0) as usize, &s.folder, &s.tracks);
            w.set_selected(0);
            show_library(&w, s);
        });
    }
    {
        let (state, window_weak) = (state.clone(), window.as_weak());
        window.on_toggle_folder(move |row| {
            let Some(w) = window_weak.upgrade() else {
                return;
            };
            let mut s = state.borrow_mut();
            s.listing.toggle(row.max(0) as usize);
            show_library(&w, &s);
        });
    }
    {
        // Never silently replace an off-screen track on a double tap.
        let (load, decks) = (load.clone(), decks.clone());
        let layers = layers.clone();
        let weak = window.as_weak();
        window.on_activate(move |row| {
            if let Some(w) = weak.upgrade() {
                w.set_selected(row);
            }
            let four = weak.upgrade().is_some_and(|w| w.get_four_channels());
            let visible = layers.visible();
            let candidates = (0..DECKS).filter(|d| four || visible.contains(d));
            if let Some(d) = candidates
                .clone()
                .find(|&d| !decks[d].play.get_bool())
                .or_else(|| candidates.clone().find(|&d| decks[d].guard.allows()))
            {
                load(d);
            } else if let Some(w) = weak.upgrade() {
                w.set_status(decks[visible[0]].guard.blocked_message().into());
            }
        });
    }
    {
        let load = load.clone();
        window.on_load(move |d| load(d as usize));
    }
    {
        let (window_weak, state) = (window.as_weak(), state.clone());
        window.on_rescan(move || scan(window_weak.clone(), state.clone(), None));
    }
    {
        let (weak, state) = (window.as_weak(), state.clone());
        window.global::<SourceUi>().on_filter_usb(move |slot| {
            if !(0..2).contains(&slot) {
                return;
            }
            let slot = slot as usize;
            let mut s = state.borrow_mut();
            // A cached browser must not put filtered files back on screen.
            s.saved[slot] = None;
            if s.active_source == slot {
                drop(s);
                scan(weak.clone(), state.clone(), None);
            }
        });
    }
    {
        // The tree's refresh button: the newest backup, and the folder, again.
        let (window_weak, state) = (window.as_weak(), state.clone());
        window
            .global::<LibraryEdit>()
            .on_update_collection(move || scan(window_weak.clone(), state.clone(), None));
    }
    let _source_monitor = folder::monitor(&window);

    // Automix: the desktop's, on the tablet's list.
    let automix = Rc::new(RefCell::new(automix::AutoMix::new(&registry)));
    {
        let a = automix.clone();
        window.on_automix_toggle(move || a.borrow_mut().toggle());
        let a = automix.clone();
        window.on_automix_mix_now(move || a.borrow_mut().mix_now());
        let a = automix.clone();
        window.on_automix_skip(move || a.borrow_mut().skip());
        let a = automix.clone();
        window.on_automix_set_length(move |i| a.borrow_mut().set_length(i.max(0) as usize));
        let a = automix.clone();
        window.on_automix_set_style(move |i| a.borrow_mut().set_style(i.max(0) as usize));
        let a = automix.clone();
        window.on_automix_set_repeat(move |on| a.borrow_mut().set_repeat(on));
    }
    {
        let (state, window_weak) = (state.clone(), window.as_weak());
        window.on_queue_add(move |row| {
            let mut s = state.borrow_mut();
            let s = &mut *s;
            let Some(track) = s.picked(row).cloned() else {
                return;
            };
            let track = &track;
            if let Some(path) = path_of(track).filter(|p| s.cloud.contains(*p)) {
                folder::download(path);
                if let Some(w) = window_weak.upgrade() {
                    w.set_status("That track is still downloading from iCloud".into());
                }
                return;
            }
            s.queue.add(track);
        });
    }
    {
        let state = state.clone();
        window.on_queue_remove(move |first, last| {
            state
                .borrow_mut()
                .queue
                .remove_rows(first.max(0) as usize, last.max(0) as usize)
        });
    }
    {
        let (engine, loaded) = (engine.clone(), engine.loaded_tracks());
        window.on_make_hq(move |d| {
            let track = loaded
                .read()
                .ok()
                .and_then(|t| t.get(d as usize).cloned().flatten());
            if let Some(track) = track.filter(|t| stem_info(t, 0.).can_prepare_hq) {
                engine.prepare_hq_stems(&track);
            }
        });
    }
    scan(
        window.as_weak(),
        state.clone(),
        Some((engine.clone(), cue_store.clone())),
    );

    // Every frame: the controller's browsing, the decks, the waveforms.
    let frame = slint::Timer::default();
    {
        let window_weak = window.as_weak();
        let visual = engine.visual_positions();
        let loaded = engine.loaded_tracks();
        let mut feedback = feedback::Monitor::new(&registry);
        let mut artwork = thumbnails::BrowserImages::new(&window);
        let mut elapsed = 0.0;
        let mut next_timer_tick = Instant::now();
        let mut frames = 0u32;
        let mut last_frame = Instant::now();
        let mut shown_queue = u64::MAX;
        // Keep the same model throughout playback. Only notify rows that
        // changed. Replacing the full model makes Slint rebind every deck.
        let deck_rows = Rc::new(VecModel::from(vec![DeckView::default(); DECKS]));
        window.set_decks(ModelRc::from(deck_rows.clone()));
        let mut details: [wave::ScrollCache; DECKS] = Default::default();
        let mut deck_info: [(usize, DeckInfo); DECKS] = Default::default();
        let mut source_names: [(usize, SharedString); DECKS] = Default::default();
        #[cfg(all(target_os = "ios", target_env = "sim"))]
        let mut preview = preview::Preview::enabled(&window);
        frame.start(
            slint::TimerMode::Repeated,
            Duration::from_millis(16),
            move || {
                let Some(w) = window_weak.upgrade() else {
                    return;
                };
                frames = frames.wrapping_add(1);
                let now = Instant::now();
                let dt = now.duration_since(last_frame).as_secs_f64();
                last_frame = now;
                // Automix carries on in the background too.
                {
                    let tracks = loaded.read().map(|t| t.clone()).unwrap_or_default();
                    let mut s = state.borrow_mut();
                    let mut host = AutomixHost {
                        queue: &mut s.queue,
                        engine: &engine,
                        cues: &cue_store.borrow(),
                    };
                    automix.borrow_mut().tick(&mut host, &tracks, dt.min(0.1));
                }
                master_tempo.keep();
                if frames.is_multiple_of(12) {
                    deck_effects.keep();
                }
                // Follow changes and interruptions even in the background.
                if frames.is_multiple_of(30) {
                    update_audio(&engine, &output, session::take_resumed());
                }
                // Hot cues set or cleared, from the screen or a controller.
                {
                    let tracks = loaded.read().map(|t| t.clone()).unwrap_or_default();
                    let mut store = cue_store.borrow_mut();
                    for (d, t) in tracks.iter().enumerate().take(DECKS) {
                        cue_keeper.follow(&mut store, d, t.as_deref(), &engine);
                    }
                    let context = smart_pads::Context {
                        tracks: &tracks,
                        decks: &decks[..],
                        engine: &engine,
                        store: &store,
                    };
                    for (d, bank) in smart_banks.borrow_mut().iter_mut().enumerate() {
                        bank.update(d, &context);
                    }
                }
                if w.get_clock_running() {
                    elapsed += dt;
                }
                if w.get_reset_clock() {
                    elapsed = 0.;
                    w.set_reset_clock(false);
                    next_timer_tick = now;
                }
                // In the background (the music playing on), only follow
                // the audio route: iPadOS stops an app that draws there.
                if !session::on_screen() {
                    return;
                }

                feedback.update(&w, now);
                if w.get_hq_needs_download() && !models::hq_needs_download() {
                    w.set_hq_needs_download(false);
                }
                stem_bank.update(&w, &loaded, now);
                for (d, request) in pad_tabs.iter().enumerate() {
                    let tab = request.get();
                    if (0.0..=7.0).contains(&tab) && request.set_if_unchanged(tab, -1.).is_some() {
                        w.invoke_pad_mode(d as i32, tab as i32);
                    }
                }
                if frames.is_multiple_of(4) {
                    if w.get_panel() == 0 && !w.global::<SourceUi>().get_shown() {
                        artwork.update(&w, &state.borrow());
                    } else {
                        artwork.pause();
                    }
                }
                if now >= next_timer_tick {
                    let seconds = elapsed as i32;
                    w.set_clock_seconds(seconds);
                    next_timer_tick = now + Duration::from_millis(100);
                }
                // The desktop parts redraw when a control they read changes.
                let version = controls_version();
                if version != last_version {
                    last_version = version;
                    let controls = w.global::<Controls>();
                    controls.set_tick(controls.get_tick().wrapping_add(1));
                }

                // Refresh a reconnected drive in place while performing.
                if let Some(picked) = folder::take_picked() {
                    artwork.pause();
                    let browse = !picked.automatic || w.get_panel() == 0;
                    let restored = {
                        let mut s = state.borrow_mut();
                        let restored =
                            s.switch_source(picked.path, w.get_selected(), w.get_folders_focused());
                        w.set_selected(restored.map_or(0, |(row, _)| row));
                        w.set_source_name(source_label(&s.folder));
                        w.global::<FilesUi>()
                            .set_recursive(s.listing.includes_subfolders());
                        show_library(&w, &s);
                        restored.map(|(_, folders)| {
                            (s.listing.query.clone(), s.listing.section(), folders)
                        })
                    };
                    if let Some((query, section, folders)) = restored {
                        w.invoke_restore_source_view(query.into(), section, folders, browse);
                        if browse && w.get_selected() >= 0 {
                            w.invoke_show_row(w.get_selected());
                        }
                    } else if browse {
                        w.invoke_source_open();
                    } else {
                        // The hidden browser still owns its old input text,
                        // category and scroll position. Match the new listing
                        // without taking focus from the live performance.
                        w.invoke_restore_source_view("".into(), 0, false, false);
                    }
                    scan(window_weak.clone(), state.clone(), None);
                }
                // Every few seconds: the iCloud tracks that have arrived.
                if frames.is_multiple_of(240) {
                    arrived(&w, &mut state.borrow_mut());
                }

                {
                    let mut request = returning.borrow_mut();
                    if let Some((deck, requested, previous, root)) = request.as_ref() {
                        if w.get_panel() != 0 || *root != state.borrow().folder {
                            request.take();
                        } else if opendj_engine::loader::asked(*deck).is_none() {
                            let changed = loaded.read().is_ok_and(|t| {
                                t[*deck].as_ref().is_some_and(|new| {
                                    new.id == requested.id
                                        && path_of(new) == path_of(requested)
                                        && new.audio.as_ref().is_some_and(|a| {
                                            previous
                                                .as_ref()
                                                .is_none_or(|old| !old.ptr_eq(&Arc::downgrade(a)))
                                        })
                                })
                            });
                            if changed {
                                layers.select(*deck);
                                w.set_panel(3);
                            }
                            request.take();
                        }
                    }
                }
                // The browser and the controller follow the same picker.
                let mut nav = Browser {
                    panel: w.get_panel(),
                    folders: w.get_folders_focused(),
                };
                let view = maximize.get_bool();
                let layout_step = take(&layout) as i32;
                let steps: f64 = browse.iter().map(|(c, sign)| take(c) * sign).sum();
                let back_pressed = back.pressed();
                let enter_pressed = next.pressed() | enter.pressed();
                let source = w.global::<SourceUi>();
                let selecting = source.get_shown() && source.get_mode() == 0;
                let view_pressed = view != maximized || layout_step == 1;
                let related_pressed = related.pressed();
                let palette_pressed = palette.pressed();
                if selecting {
                    let highlight =
                        navigation::source_step(source.get_highlight(), steps.round() as i32);
                    source.set_highlight(highlight);
                    if back_pressed || view_pressed {
                        source.set_shown(false);
                    } else if enter_pressed {
                        source.set_shown(false);
                        source.invoke_select_slot(highlight);
                    }
                } else if related_pressed || palette_pressed {
                    let section = if related_pressed {
                        // Prefer the active player. With no deck loaded use
                        // the highlighted track on this particular source.
                        let deck = w.get_active_deck() as usize;
                        let reference = loaded
                            .read()
                            .ok()
                            .and_then(|t| t.get(deck).cloned().flatten())
                            .or_else(|| state.borrow().picked(w.get_selected()).cloned());
                        state
                            .borrow_mut()
                            .listing
                            .set_reference(reference.as_deref());
                        6
                    } else if nav.panel == 0 && state.borrow().listing.section() == 4 {
                        0
                    } else {
                        4
                    };
                    w.invoke_controller_category(section);
                    nav.open(section != 0);
                } else if view_pressed {
                    nav.view();
                    w.invoke_close_browser_overlays();
                }
                if layout_step == 2 && !engine.producer().enabled() {
                    w.set_four_channels(true);
                }
                if !selecting && (back_pressed || enter_pressed) {
                    let row = w.get_current_folder();
                    let folder = usize::try_from(row)
                        .ok()
                        .and_then(|i| w.get_folders().row_data(i));
                    // The first BACK goes to the tree. A second BACK
                    // collapses an open folder. A push expands a parent
                    // before another push enters its track list.
                    let fold = nav.folders
                        && folder.is_some_and(|f| {
                            (back_pressed && f.children == 2) || (enter_pressed && f.children == 1)
                        });
                    if fold {
                        w.invoke_toggle_folder(row);
                    }
                    nav.open(back_pressed || fold);
                }
                let zoom_step = i32::from(zoom_out.pressed()) - i32::from(zoom_in.pressed());
                if zoom_step != 0 {
                    w.set_zoom_index((w.get_zoom_index() + zoom_step).clamp(0, 4));
                }
                if enqueue.pressed() && !selecting {
                    w.invoke_queue_add(w.get_selected());
                }
                if let Some(column) = controller_column(take(&sort) as i32).filter(|_| !selecting) {
                    nav.open(false);
                    // A simultaneous encoder step starts from the highlighted
                    // track's new position in the reordered list.
                    w.invoke_sort(column);
                }
                let target = nav.turn(
                    if selecting { 0 } else { steps.round() as i32 },
                    (w.get_current_folder(), w.get_folders().row_count()),
                    (w.get_selected(), w.get_rows().row_count()),
                );
                if w.get_panel() != nav.panel {
                    w.set_panel(nav.panel);
                }
                if w.get_folders_focused() != nav.folders {
                    w.set_folders_focused(nav.folders);
                }
                let widget = if selecting || nav.folders { 2. } else { 3. };
                if focus.get() != widget {
                    focus.set(widget);
                }
                maximized = nav.panel == 0;
                if view != maximized {
                    maximize.set_if_unchanged(f64::from(view), f64::from(maximized));
                }
                match target {
                    Some(Target::Folder(i)) => w.invoke_select_folder(i),
                    Some(Target::Track(i)) => {
                        w.set_selected(i);
                        w.global::<LibraryEdit>().invoke_pick_rows(i, i, false);
                        w.invoke_show_row(i);
                    }
                    None => {}
                }
                for (d, button) in loads.iter_mut().enumerate() {
                    if button.pressed() && !selecting {
                        load(d);
                    }
                }

                // About twice a second: alerts, the controllers, and the
                // audio route (a controller's sound card plugged in or out).
                if frames.is_multiple_of(30) {
                    let mut s = state.borrow_mut();
                    if let Some(alert) = engine.take_alerts().pop() {
                        w.set_status(alert.clone().into());
                        s.status = Some((alert, now));
                    } else if s
                        .status
                        .as_ref()
                        .is_some_and(|(_, at)| now.duration_since(*at) > ALERT_TIME)
                    {
                        s.status = None;
                        w.set_status(SharedString::new());
                    }
                    let names: Vec<String> = (*controllers)
                        .as_ref()
                        .map(|c| c.connected().into_iter().map(|c| c.port).collect())
                        .unwrap_or_default();
                    w.set_controllers(names.join(", ").into());
                    let rows = controller_rows((*controllers).as_ref());
                    if rows != last_rows {
                        w.set_controller_rows(ModelRc::new(VecModel::from(rows.clone())));
                        last_rows = rows;
                    }
                    show_audio(&w, &output.borrow(), &engine);
                    session::keep_awake();
                }

                // The decks, drawn at the window's real pixel size.
                let scale = w.window().scale_factor();
                let width = (w.window().size().width).clamp(256, 2800);
                let visible = layers.visible();
                w.set_left_deck(visible[0] as i32);
                w.set_right_deck(visible[1] as i32);
                let four = w.get_four_channels();
                let zoom = w.get_zoom_index();
                let performance = w.get_panel() == 3;
                let wave_size = wave::DetailSize::for_row(
                    width,
                    w.get_channel_height(),
                    scale,
                    performance,
                    four && !w.get_four_addresses(),
                );
                let overview_height = (36.0 * scale) as u32;
                let tracks = loaded.read().map(|t| t.clone()).unwrap_or_default();
                // Read the playheads back-to-back. Rasterizing the first waveform
                // can otherwise span another audio buffer before deck two is read.
                let positions: [f64; DECKS] = std::array::from_fn(|d| visual.seconds(d, now));
                let mut views = Vec::with_capacity(DECKS);
                for (d, c) in decks.iter().enumerate() {
                    let Some(track) = &tracks[d] else {
                        views.push(DeckView::default());
                        continue;
                    };
                    let seconds = positions[d].clamp(0., track.duration.max(0.));
                    // Hidden tracks keep playing. Publish just the switcher's
                    // metadata, and skip both waveform rasterizers.
                    if (!four || w.get_panel() == 0) && !visible.contains(&d) {
                        views.push(DeckView {
                            loaded: true,
                            playing: c.play.get_bool(),
                            title: track.title.clone().into(),
                            remaining: format!("-{}", clock(track.duration - seconds)).into(),
                            ..Default::default()
                        });
                        continue;
                    }
                    let mut guard = state.borrow_mut();
                    let s = &mut *guard;
                    let id = Arc::as_ptr(track) as usize;
                    let finest = track.waveform.levels.first().map_or(0, Vec::len);
                    let signal = stem_bank.waves.waveform(d, track);
                    let deck_look = if Arc::ptr_eq(signal, &track.waveform) {
                        look.get()
                    } else {
                        wave::Look {
                            style: wave::Style::Stems,
                            palette: 0,
                        }
                    };
                    let (drawn, size, image) = &mut s.overviews[d];
                    let half = (width / 2).max(1);
                    if drawn.as_ptr() != Arc::as_ptr(signal) || *size != (half, overview_height) {
                        *image = Image::from_rgba8(wave::overview(
                            signal,
                            deck_look,
                            half,
                            overview_height,
                        ));
                        *drawn = Arc::downgrade(signal);
                        *size = (half, overview_height);
                    }
                    let overview = image.clone();
                    let (cover_id, cover) = &mut s.covers[d];
                    if *cover_id != id {
                        *cover = track.cover.as_ref().map(|c| {
                            let mut px = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(
                                c.width, c.height,
                            );
                            px.make_mut_bytes().copy_from_slice(&c.rgba);
                            Image::from_rgba8(px)
                        });
                        *cover_id = id;
                    }
                    // The phrases, found again as the waveform fills in.
                    let (phrased_id, phrased_len, phrases) = &mut s.phrases[d];
                    if *phrased_id != id || (*phrased_len != finest && frames.is_multiple_of(60)) {
                        *phrases = beat_counter::track_phrases(track);
                        (*phrased_id, *phrased_len) = (id, finest);
                    }
                    let playing = c.play.get_bool();
                    let count = beat_count(track, seconds, playing, phrases);
                    let bpm = c.bpm.get();
                    let span = wave_span(zoom, track.bpm_at(seconds));
                    // The detailed waveform rasterizer centers on its time
                    // argument. Keep the chosen cursor and cue markers aligned.
                    let center = if performance {
                        seconds + span * (0.5 - f64::from(w.get_cursor_ratio()))
                    } else {
                        seconds
                    };
                    let detail_image = if w.get_panel() == 0
                        || selecting
                        || (w.get_four_addresses() && !visible.contains(&d))
                    {
                        Image::default()
                    } else {
                        details[d].draw(track, signal, deck_look, center, span, wave_size)
                    };
                    // A deck keeps the label of the drive that loaded it.
                    // No volume metadata lookups on the scrolling hot path.
                    if source_names[d].0 != id {
                        let source = match path_of(track) {
                            _ if track.id & link_ui::TRACK_FLAG != 0 => "Link".into(),
                            Some(p) if folder::slot_for(p).is_some() => source_label(p),
                            Some(p) if p.starts_with(&s.folder) => w.get_source_name(),
                            None if matches!(
                                &track.source,
                                opendj_engine::Source::Stream { .. }
                            ) =>
                            {
                                "HTTPS".into()
                            }
                            _ => "Files".into(),
                        };
                        source_names[d] = (id, source);
                    }
                    // Prepare/status and model progress don't need 60 Hz
                    // polling or a new pair of Slint lists on every tick.
                    if deck_info[d].0 != id
                        || frames.is_multiple_of(12)
                        || (!deck_info[d].1.stem_hq
                            && track
                                .audio
                                .as_ref()
                                .and_then(|a| a.stems())
                                .is_some_and(|s| {
                                    s.playing_quality() == opendj_engine::stems::Quality::High
                                        && s.current().decoded() > 0
                                }))
                    {
                        deck_info[d] = (id, stem_info(track, seconds));
                    }
                    let bpm_text = if bpm > 0. && bpm.is_finite() {
                        format!("{bpm:.1}")
                    } else {
                        String::new()
                    };
                    let decimals = bpm_text.find('.').unwrap_or(bpm_text.len());
                    let elapsed_text = detailed_clock(seconds);
                    let remain_text = detailed_clock(track.duration - seconds);
                    let elapsed_ms = elapsed_text.len() - 4;
                    let remain_ms = remain_text.len() - 4;
                    views.push(DeckView {
                        loaded: true,
                        source_name: source_names[d].1.clone(),
                        wave_ready: finest > 0,
                        number: if track.id & link_ui::TRACK_FLAG != 0
                            || matches!(&track.source, opendj_engine::Source::Stream { .. })
                        {
                            "–".into()
                        } else {
                            format!("{:02}", (track.id & 0xffff_ffff).saturating_add(1)).into()
                        },
                        bars: c.bars(track, seconds).into(),
                        smart_label: smart_banks.borrow()[d].label().into(),
                        smart_names: smart_banks.borrow()[d].names(),
                        title: track.title.clone().into(),
                        artist: track.artist.clone().into(),
                        bpm_whole: bpm_text[..decimals].into(),
                        bpm_decimal: bpm_text[decimals..].into(),
                        bpm: bpm_text.into(),
                        key: track.key.clone().into(),
                        elapsed: clock(seconds).into(),
                        time_detail: elapsed_text[..elapsed_ms].into(),
                        time_ms: elapsed_text[elapsed_ms..].into(),
                        remain_detail: remain_text[..remain_ms].into(),
                        remain_ms: remain_text[remain_ms..].into(),
                        seconds: seconds as f32,
                        duration: track.duration as f32,
                        span: span as f32,
                        remaining: format!("-{}", clock(track.duration - seconds)).into(),
                        playing,
                        tempo: c.tempo_text().into(),
                        loop_size: c.loop_text(track).into(),
                        looping: c.looping.get_bool(),
                        loop_pending: c.loop_pending.get_bool(),
                        loop_start: c.loop_start.get() as f32,
                        loop_end: c.loop_end.get() as f32,
                        count,
                        cue_lit: c.cue_lit.get_bool(),
                        has_cover: cover.is_some(),
                        cover: cover.clone().unwrap_or_default(),
                        initials: initials(track).into(),
                        overview,
                        playhead: if track.duration > 0.0 {
                            (seconds / track.duration).clamp(0.0, 1.0) as f32
                        } else {
                            0.0
                        },
                        info: deck_info[d].1.clone(),
                        wave: detail_image,
                    });
                }
                for (d, view) in views.into_iter().enumerate() {
                    if deck_rows.row_data(d).as_ref() != Some(&view) {
                        deck_rows.set_row_data(d, view);
                    }
                }
                automix.borrow().show(&w, &tracks);
                #[cfg(all(target_os = "ios", target_env = "sim"))]
                if let Some(check) = preview.as_mut() {
                    check.update(&w, &registry, positions, dt);
                }
                // The list marks the tracks on the decks.
                {
                    let on: Vec<Option<PathBuf>> = tracks
                        .iter()
                        .take(DECKS)
                        .map(|t| t.as_deref().and_then(path_of).map(|p| p.to_path_buf()))
                        .collect();
                    let mut s = state.borrow_mut();
                    if s.on_decks != on {
                        s.on_decks = on;
                        w.set_rows(s.listing.rows(&s.tracks, &s.cloud, &s.on_decks));
                    }
                }
                {
                    let s = state.borrow();
                    if s.queue.version != shown_queue {
                        shown_queue = s.queue.version;
                        let (rows, total) = library::side_rows(&s.queue.tracks);
                        w.set_automix_list(rows);
                        w.set_automix_total(total);
                    }
                }
            },
        );
    }

    window.run()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn hq_retry_explains_resource_limits_without_exposing_paths() {
        assert!(hq_problem("HQ needs more memory (300 MiB free)").contains("memory"));
        assert!(hq_problem("couldn't download: No space left on device").contains("storage"));
        assert!(hq_problem("couldn't download model").contains("connection"));
        assert!(hq_problem("couldn't download model: timed out").contains("timed out"));
        assert!(hq_problem("HQ backing: Metal failed").contains("CPU"));
        assert!(hq_problem("HQ backing: Metal timeout").contains("CPU"));
        assert!(hq_problem("HQ vocal model prediction failed").contains("vocals"));
        assert!(hq_problem("HQ vocal model: checksum mismatch").contains("download"));
        assert!(!hq_problem("failed to decode /private/file").contains("private"));
    }

    #[test]
    fn starting_a_model_is_not_zero_percent() {
        for state in [None, Some(0.), Some(-1.), Some(f32::NAN)] {
            assert_eq!(hq_progress(state), ("Start…".into(), -1.));
        }
        assert_eq!(hq_progress(Some(0.003)), ("<1%".into(), 0.003));
        assert_eq!(hq_progress(Some(0.42)), (String::new(), 0.42));
    }

    #[test]
    fn zoom_tracks_four_beat_bars_in_source_time() {
        for (i, bars) in [1., 2., 4., 8., 16.].into_iter().enumerate() {
            assert_eq!(wave_span(i as i32, 128.) * 128. / 60., bars * 4.);
        }
        assert_eq!(wave_span(2, 0.), 8.);
        assert_eq!(wave_span(2, f64::NAN), 8.);
    }

    #[test]
    fn time_display_and_library_controller_ids() {
        assert_eq!(loop_label(0.75), "3/4");
        assert_eq!(detailed_clock(60.125), "01:00.125");
        assert_eq!(detailed_clock(-0.1), "00:00.000");
        assert_eq!(
            [1, 2, 15, 20].map(controller_column),
            [Some(1), Some(0), Some(2), Some(3)]
        );
        assert_eq!(controller_column(0), None);
    }

    #[test]
    fn clock_reads_minutes_and_seconds() {
        assert_eq!(clock(0.0), "0:00");
        assert_eq!(clock(61.4), "1:01");
        assert_eq!(clock(-3.0), "0:00");
    }

    #[test]
    fn flx10_follows_touch_layers_and_keeps_hidden_decks_playing() {
        let reg = ControlRegistry::new();
        let _engine = opendj_engine::engine::Engine::new(&reg, 48_000.);
        let decks: [DeckControls; DECKS] = std::array::from_fn(|d| DeckControls::new(&reg, d));
        let layers = Layers::new(&reg);
        reg.free("[Library]", "focused_widget").set(3.);
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../res/controllers/Pioneer-DDJ-FLX10.opendj-mapping");
        let mut map = opendj_controllers::Controller::new(
            "Pioneer DDJ-FLX10",
            opendj_controllers::Mapping::load(&path).unwrap(),
            reg.clone(),
        )
        .unwrap();
        assert!(map.errors().is_empty(), "{:?}", map.errors());
        assert_eq!(layers.visible(), [0, 1]);
        for d in 0..4u8 {
            map.receive(&[0x90 + d, 0x0b, 127]);
            map.receive(&[0x90 + d, 0x0b, 0]);
        }
        map.receive(&[0x92, 0x3c, 127]);
        assert_eq!(layers.visible(), [2, 1]);
        layers.select(3);
        assert_eq!(layers.visible(), [2, 3]);
        map.receive(&[0x90, 0x3c, 127]);
        layers.select(1);
        assert_eq!(layers.visible(), [0, 1]);
        assert!(decks.iter().all(|d| d.play.get_bool()));
        assert!(map.errors().is_empty(), "{:?}", map.errors());
        map.shutdown();
    }

    #[test]
    fn music_folder_follows_the_environment() {
        // Only checks the override; the defaults depend on the machine.
        let dir = Path::new("/tmp/opendj-tablet-music");
        std::env::set_var("OPENDJ_MUSIC", dir);
        assert_eq!(music_folder(), dir);
        std::env::remove_var("OPENDJ_MUSIC");
    }

    #[test]
    fn initials_come_from_the_artist() {
        let mut t = opendj_engine::scan::read_track(0, Path::new("x.mp3"));
        t.artist = "coastline FM".into();
        assert_eq!(initials(&t), "CF");
        t.artist = String::new();
        t.title = "Midnight Circuit (Dub)".into();
        assert_eq!(initials(&t), "MC");
    }

    #[test]
    fn headphones_only_with_four_channels() {
        assert_eq!(audio_setup(2).routes.len(), 1);
        let four = audio_setup(4);
        assert_eq!(four.routes.len(), 2);
        assert_eq!(
            (four.routes[1].role, four.routes[1].pair),
            (Role::Headphones, 1)
        );
    }

    #[test]
    fn only_the_supported_controllers() {
        let files: Vec<_> = controller_files().collect();
        assert!(files.contains(&"Numark NS6II.opendj-mapping"));
        assert!(files.contains(&"Numark-NS6II-scripts.js"));
        assert!(files.contains(&"devices/Numark NS6II.opendj-device"));
        assert!(files.contains(&"Pioneer-DDJ-FLX10.opendj-mapping"));
        assert!(files.contains(&"Pioneer-DDJ-FLX10-script.js"));
        for screen in [
            "Pioneer-DDJ-FLX10-screens.opendj-mapping",
            "Pioneer-DDJ-FLX10-screens.js",
        ] {
            assert_eq!(files.contains(&screen), !cfg!(target_os = "ios"));
        }
        assert!(files.contains(&"devices/Pioneer DDJ-FLX10.opendj-device"));
        assert!(files.contains(&"Pioneer-DDJ-FLX4.opendj-mapping"));
        assert!(files.contains(&"Allen and Heath Xone K2 - 2 Decks.opendj-mapping"));
        let res = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../res/controllers");
        for f in files {
            assert!(res.join(f).is_file(), "{f} is in res/controllers");
        }
    }

    /// The Xone:K2's mapping (format 2) finds its device file where the
    /// app copies the files, as the iPad build bundles them.
    #[test]
    fn every_bundled_mapping_reads_with_its_files() {
        // A version 2 mapping needs its device file, found beside it or
        // among the bundled ones (all of res/controllers/devices, which the
        // Xcode build copies whole): without it the controller does nothing.
        let res = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../res/controllers");
        let dir = std::env::temp_dir().join(format!("tablet-controllers-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for f in controller_files() {
            std::fs::create_dir_all(dir.join(f).parent().unwrap()).unwrap();
            std::fs::copy(res.join(f), dir.join(f)).unwrap();
        }
        let mappings: Vec<&str> = controller_files()
            .filter(|f| f.ends_with(".opendj-mapping"))
            .collect();
        assert!(mappings.len() >= 2);
        let failed: Vec<String> = mappings
            .iter()
            .filter_map(|f| {
                opendj_controllers::format::OpenDjMapping::read(&dir.join(f))
                    .err()
                    .map(|e| format!("{f}: {e:?}"))
            })
            .collect();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(failed.is_empty(), "{failed:?}");
    }
}
