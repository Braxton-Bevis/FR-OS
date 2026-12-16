//! One stacked surface or two independent displays backed by one openDJ engine.
mod controller;
mod display;
mod library;
mod validation;
mod wave;
mod windows_midi;
slint::include_modules!();
use library::{clock, key, Browser};
use opendj_control::{ControlHandle, ControlRegistry};
use opendj_engine::{self as dj, deck_group, AudioEngine, AudioSetup, Track};
use slint::{
    winit_030::WinitWindowAccessor, Color, ComponentHandle, Image, ModelRc, Timer, TimerMode,
    VecModel,
};
use std::{
    cell::RefCell,
    collections::HashSet,
    path::{Path, PathBuf},
    rc::Rc,
    sync::{mpsc, Arc},
    time::{Duration, Instant},
};
use wave::{Strip, HEAD};
fn list<T: 'static + Clone>(items: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(items))
}

struct Face {
    page: i32,
    tool: i32,
    browser: Browser,
    zoom: usize,
    stacked: bool,
    reference: usize,
    bands: bool,
    elapsed: bool,
    clear: bool,
    note: Option<(String, Instant)>,
    last: Option<display::ImageKey>,
    ref_last: Option<display::ImageKey>,
    monitor: usize,
}
impl Face {
    fn new(side: usize) -> Self {
        Self {
            page: 0,
            tool: 0,
            browser: Browser::default(),
            zoom: 2,
            stacked: true,
            reference: 0,
            bands: true,
            elapsed: false,
            clear: false,
            note: None,
            last: None,
            ref_last: None,
            monitor: side,
        }
    }
    fn tell(&mut self, s: &str) {
        self.note = Some((s.into(), Instant::now()));
    }
}
struct Core {
    engine: AudioEngine,
    reg: Arc<ControlRegistry>,
    rig: controller::Rig,
    midi: Option<windows_midi::WindowsMidi>,
    library: library::Library,
    preview: Option<(usize, usize, Instant)>,
    preview_main: bool,
    faces: [Face; 2],
    single: Option<usize>,
    channels: usize,
    focused_player: bool,
    lane_cache: [Option<display::ImageKey>; 4],
    focus: usize,
    release: Vec<(ControlHandle, Instant)>,
    ready: [bool; 4],
    demo_start: Instant,
    last_frame: Instant,
    frame_ms: f64,
    trace: bool,
}
fn layer(side: usize, upper: bool) -> usize {
    side + if upper { 2 } else { 0 }
}
fn bank(side: usize) -> &'static str {
    if side == 0 {
        "deck3"
    } else {
        "deck4"
    }
}
fn monitor(w: &Deck, next: Option<usize>) -> String {
    let mut text = "Display follows window manager".to_string();
    w.window().with_winit_window(|win| {
        let mons: Vec<_> = win.available_monitors().collect();
        if mons.is_empty() {
            return;
        }
        if let Some(n) = next {
            let m = &mons[n % mons.len()];
            win.set_fullscreen(None);
            win.set_outer_position(m.position());
            win.set_fullscreen(Some(
                slint::winit_030::winit::window::Fullscreen::Borderless(Some(m.clone())),
            ));
        }
        if let Some(m) = win.current_monitor() {
            text = format!(
                "Display   {}   /   {} × {}    •    {} available",
                m.name().unwrap_or_default(),
                m.size().width,
                m.size().height,
                mons.len()
            );
        }
    });
    text
}
impl Core {
    fn ctrl(&self, d: usize, k: &str) -> ControlHandle {
        self.reg
            .get(&deck_group(d), k)
            .unwrap_or_else(|| panic!("missing {k}"))
    }
    fn active(&self, s: usize) -> usize {
        let s = s ^ self.single.unwrap_or(0);
        if self.channels == 2 {
            return s;
        }
        layer(s, self.reg.free("[Controller]", bank(s)).get_bool())
    }
    fn select_deck(&mut self, d: usize) {
        if d < self.channels {
            self.single = Some(d % 2);
            self.reg.free("[Controller]", bank(d % 2)).set_bool(d >= 2);
            self.faces[0].clear = false;
            self.faces[0].tool = 0;
        }
    }
    fn push(&mut self, d: usize, k: &str) {
        let c = self.ctrl(d, k);
        c.set(1.);
        self.release
            .push((c, Instant::now() + Duration::from_millis(75)));
    }
    fn load(&mut self, d: usize, i: usize) {
        if self.channels == 2 && d >= 2 {
            self.faces[0].tell("SELECT 4 CH TO LOAD DECK 3 OR 4");
            return;
        }
        self.select_deck(d);
        let face = if self.single.is_some() { 0 } else { d % 2 };
        self.ready[d] = true;
        if self.ctrl(d, "play").get_bool() {
            self.faces[face].tell("PAUSE BEFORE LOADING A TRACK");
            return;
        }
        if let Some(t) = self.library.all.get(i) {
            if self.engine.load_track(d, t.clone()) {
                self.faces[face].page = 0;
                self.faces[face].last = None;
                self.faces[face].tell("LOADING TRACK");
            }
        }
    }
    fn action(&mut self, s: usize, w: &Deck, cmd: &str) {
        self.focus = s;
        let d = self.active(s);
        if self.trace {
            eprintln!("action side={s} cmd={cmd} deck={}", d + 1);
        }
        // An explicit transport operation always takes priority over a demo seek.
        if matches!(
            cmd,
            "play" | "cue" | "loop" | "prev" | "next" | "sim-play" | "sim-cue"
        ) {
            self.ready[d] = true;
        }
        if self.channels > 0 {
            match cmd {
                "two" | "four" | "player" => {
                    if cmd == "player" {
                        self.focused_player = !self.focused_player;
                    } else {
                        self.channels = if cmd == "two" { 2 } else { 4 };
                        self.focused_player = false;
                    }
                    if self.channels == 2 && (2..4).any(|i| self.ctrl(i, "play").get_bool()) {
                        self.faces[0].tell("DECK 3 OR 4 STILL PLAYING");
                    }
                    self.faces[0].page = 0;
                    self.faces[0].last = None;
                    self.faces[0].clear = false;
                    return;
                }
                "layer" if self.channels == 2 => {
                    self.select_deck(d ^ 1);
                    return;
                }
                "FULLSCREEN" if std::env::var("FROS_PRIVATE_X").as_deref() == Ok("1") => {
                    println!("FULLSCREEN");
                    return;
                }
                _ => {}
            }
        }
        let f = &mut self.faces[s];
        match cmd {
            "back" => {
                f.page = 0;
                f.tool = 0;
                f.clear = false;
                w.set_query("".into());
            }
            "browse" => {
                f.page = if f.page == 1 { 0 } else { 1 };
                f.browser.dirty = true;
            }
            "setup" => f.page = if f.page == 2 { 0 } else { 2 },
            "info" => f.page = if f.page == 3 { 0 } else { 3 },
            "pads" => f.tool = 0,
            "cue-bank" => {
                f.clear = false;
                f.tool = 0;
                self.reg.free(&deck_group(d), "hotcue_page").toggle();
            }
            "range" => {
                let range = self.ctrl(d, "rateRange").get();
                let next = [0.06, 0.08, 0.1, 0.16, 1.0]
                    .into_iter()
                    .find(|&r| r > range + 0.001)
                    .unwrap_or(0.06);
                self.ctrl(d, "rate_range_set").set(next);
            }
            "loops" | "keys" | "jumps" => {
                let tool = match cmd {
                    "loops" => 1,
                    "keys" => 2,
                    _ => 3,
                };
                f.tool = if f.tool == tool { 0 } else { tool };
            }
            "pitch_up" | "pitch_down" | "reset_key" => self.push(d, cmd),
            "shorter" | "longer" => {
                let size = self.ctrl(d, "beatjump_size");
                size.set((size.get() * if cmd == "shorter" { 0.5 } else { 2. }).clamp(0.125, 128.));
            }
            "reference" => {
                f.reference = (f.reference + 1) % 3;
                f.stacked = true;
                f.ref_last = None;
            }
            "slower" => self.push(d, "rate_perm_down"),
            "faster" => self.push(d, "rate_perm_up"),
            "zero" => self.push(d, "rate_set_zero"),
            "PFL" => self.ctrl(d, "pfl").toggle(),
            "SLIP" => self.ctrl(d, "slip_enabled").toggle(),
            "load" if f.page == 1 => {
                if let Some(&i) = f.browser.rows.get(f.browser.cursor) {
                    self.load(d, i);
                }
            }
            "UP" | "up" => f.browser.change(-1),
            "DOWN" | "down" => f.browser.change(1),
            "source" => f.browser.sort_by(1),
            "SORT" => f.browser.sort_by(2),
            "bpm" => f.browser.sort_by(3),
            "key" => f.browser.sort_by(4),
            "all" => f.browser.filter_by(0),
            "tagged" => f.browser.filter_by(1),
            "played" => f.browser.filter_by(2),
            "harmonic" => f.browser.filter_by(3),
            "near" => f.browser.filter_by(4),
            "files" => f.browser.filter_by(5),
            "tag" => {
                if let Some(i) = f.browser.selected() {
                    if !self.library.tagged.insert(i) {
                        self.library.tagged.remove(&i);
                    }
                    for face in &mut self.faces {
                        face.browser.dirty = true;
                    }
                }
            }
            "preview" => {
                if self.preview.is_some_and(|(owner, _, _)| owner == s) {
                    self.stop_preview();
                } else if let Some(i) = f.browser.selected() {
                    self.audition(s, i, 0.);
                }
            }
            "layer" => {
                self.reg.free("[Controller]", bank(d % 2)).toggle();
                f.clear = false;
                f.tool = 0;
            }
            "play" => self.ctrl(d, "play").toggle(),
            "cue" => self.push(d, "cue_gotoandstop"),
            "loop" => self.push(d, "beatloop_activate"),
            "half" => self.push(d, "loop_halve"),
            "double" => self.push(d, "loop_double"),
            "prev" => self.push(d, "beatjump_backward"),
            "next" => self.push(d, "beatjump_forward"),
            "in" => {
                f.zoom = (f.zoom + 1).min(4);
                f.last = None;
            }
            "out" => {
                f.zoom = f.zoom.saturating_sub(1);
                f.last = None;
            }
            "reset-zoom" => {
                f.zoom = 2;
                f.last = None;
            }
            "stack" | "STACK" => {
                f.stacked = !f.stacked;
                f.ref_last = None;
            }
            "RGB / 3 BAND" => {
                self.lane_cache = [None; 4];
                f.bands = !f.bands;
                f.last = None;
                f.ref_last = None;
            }
            "time" => f.elapsed = !f.elapsed,
            "SYNC" => self.ctrl(d, "sync_enabled").toggle(),
            "MASTER" => {
                let c = self.ctrl(d, "sync_leader");
                c.set(if c.get() == 2. { 0. } else { 2. });
            }
            "MT" => self.ctrl(d, "keylock").toggle(),
            "QUANTIZE" => self.ctrl(d, "quantize").toggle(),
            "REVERSE" => self.ctrl(d, "reverse").toggle(),
            "CLEAR PAD" => {
                f.clear = !f.clear;
                f.page = 0;
                if f.clear {
                    f.tool = 0;
                    f.tell("TAP ONE PAD TO CLEAR");
                }
            }
            "FULLSCREEN" => w.window().set_fullscreen(!w.window().is_fullscreen()),
            "DISPLAY" => {
                f.monitor += 1;
                monitor(w, Some(f.monitor));
            }
            k if k.starts_with("sim-") => self
                .rig
                .send(if k == "sim-layer" { d ^ 2 } else { d }, &k[4..]),
            _ => (),
        }
    }
    fn seek(&mut self, s: usize, pos: f32) {
        let d = self.active(s);
        self.ready[d] = true;
        if self.ctrl(d, "play").get_bool() {
            self.faces[s].tell("NEEDLE LOCK   /   PAUSE TO SEEK");
        } else {
            self.ctrl(d, "playposition").set(pos.clamp(0., 1.) as f64);
        }
    }
    fn pad(&mut self, s: usize, i: i32) {
        let d = self.active(s);
        self.ready[d] = true;
        let key = if std::mem::take(&mut self.faces[s].clear) {
            "clear"
        } else {
            "activate"
        };
        let offset = if self.reg.free(&deck_group(d), "hotcue_page").get_bool() {
            8
        } else {
            0
        };
        self.push(d, &format!("hotcue_{}_{key}", offset + i + 1));
    }
    fn stem(&mut self, s: usize, i: usize) {
        let d = self.active(s);
        if self.ctrl(d, "stem_count").get() < 4. {
            self.faces[s].tell("NO PREPARED STEMS   /   ORIGINAL MIX");
            return;
        }
        let c = self.reg.free(&dj::stem_group(d, i), "mute");
        c.toggle();
        if i == 0 {
            self.reg
                .free(&dj::stem_group(d, 4), "mute")
                .set_bool(c.get_bool());
        }
    }
    fn stop_preview(&mut self) {
        self.reg.free(dj::preview::PREVIEW_GROUP, "main").set(0.);
        self.engine.preview(None, false);
        self.preview = None;
    }
    fn audition(&mut self, s: usize, i: usize, fraction: f32) {
        if self.preview.is_some() {
            self.stop_preview();
        }
        if self.preview_main && (0..4).any(|d| self.ctrl(d, "play").get_bool()) {
            self.faces[s].tell("STEREO PREVIEW   /   PAUSE ALL DECKS FIRST");
            return;
        }
        if !self.preview_main && std::env::var_os("FROS_PHONES").is_none() {
            self.faces[s].tell("PREVIEW NEEDS A HEADPHONE ROUTE");
            return;
        }
        let t = &self.library.all[i];
        let dj::Source::File(path) = &t.source else {
            return;
        };
        let group = dj::preview::PREVIEW_GROUP;
        self.reg
            .free(group, "volume")
            .set(if self.preview_main { 0.12 } else { 0.45 });
        self.reg.free(group, "main").set_bool(self.preview_main);
        self.engine.preview_stream(
            path.clone(),
            fraction.clamp(0., 0.999) as f64 * t.duration,
            true,
        );
        self.preview = Some((s, i, Instant::now()));
    }
    fn tick(&mut self, windows: &[Deck; 2], now: Instant) {
        self.frame_ms =
            0.95 * self.frame_ms + 0.05 * now.duration_since(self.last_frame).as_secs_f64() * 1000.;
        self.last_frame = now;
        self.release.retain(|(c, due)| {
            if now >= *due {
                c.set(0.);
                false
            } else {
                true
            }
        });
        self.rig.tick();
        if let Some(input) = self.midi.as_mut() {
            if let Some(s) = input.tick(&self.reg) {
                if self.single.is_some() {
                    self.single = Some(s);
                    self.faces[0].clear = false;
                } else {
                    self.focus = s;
                }
            }
            for w in windows {
                w.set_device(input.label().into());
            }
        }
        let knob = self.reg.free("[Library]", "MoveVertical");
        let delta = knob.get().round() as isize;
        if delta != 0 {
            knob.set(0.);
            let f = &mut self.faces[self.focus];
            f.page = 1;
            f.browser.change(delta);
        }
        let tracks = self.engine.loaded_tracks().read().unwrap().clone();
        if self.ready.iter().all(|x| *x) {
            self.library.warm();
        }
        if self.library.update() {
            for face in &mut self.faces {
                face.browser.dirty = true;
            }
        }
        if let Some((s, _, start)) = self.preview {
            let ended = !self.reg.free(dj::preview::PREVIEW_GROUP, "play").get_bool()
                && now.duration_since(start) > Duration::from_secs(2);
            if ended
                || self.faces[s].page != 1
                || (self.preview_main && (0..4).any(|d| self.ctrl(d, "play").get_bool()))
            {
                self.stop_preview();
            }
        }
        for (d, track) in tracks.iter().enumerate() {
            let load = self.reg.free(&deck_group(d), "LoadSelectedTrack");
            if load.get_bool() {
                load.set(0.);
                let side = if self.single.is_some()
                    || (self.midi.is_some() && self.faces[self.focus].page == 1)
                {
                    self.focus
                } else {
                    d % 2
                };
                let browser = &self.faces[side].browser;
                if let Some(&i) = browser.rows.get(browser.cursor) {
                    self.load(d, i);
                } else if self.midi.is_some() {
                    self.faces[side].page = 1;
                    self.faces[side].tell("SELECT A TRACK THEN PRESS LOAD");
                }
            }
            if let Some(t) = track {
                if !self.ready[d]
                    && self.ctrl(d, "track_loaded").get_bool()
                    && t.duration > 0.
                    && t.audio.as_ref().is_some_and(|a| a.is_complete())
                {
                    // Loading finishes asynchronously. The engine may reset the
                    // position after publishing track_loaded. Confirm the seek
                    // with the engine's visual time before considering it done.
                    let at = self.engine.visual_positions().seconds(d, now);
                    if t.id < 2
                        && at < 0.05
                        && !self.ctrl(d, "play").get_bool()
                        && now.duration_since(self.demo_start) < Duration::from_secs(3)
                        && std::env::var("FROS_HARDWARE").as_deref() != Ok("1")
                    {
                        let beat = if d % 2 == 0 { 62. } else { 126. };
                        self.ctrl(d, "playposition")
                            .set(t.seconds_at(beat) / t.duration);
                    } else {
                        self.ready[d] = true;
                    }
                }
                if self.ctrl(d, "play").get_bool() && self.library.played.insert(t.id) {
                    for face in &mut self.faces {
                        face.browser.dirty = true;
                    }
                }
            }
        }
        for alert in self.engine.take_alerts() {
            eprintln!("{alert}");
            self.faces[self.focus].tell(&alert);
        }
        for (s, w) in windows.iter().enumerate() {
            if s == 1 && self.single.is_some() {
                break;
            }
            self.render(s, w, &tracks, now);
            if self.channels > 0 && !self.focused_player && self.faces[0].page == 0 {
                self.render_lanes(w, &tracks, now);
            }
        }
    }
}
fn bind(w: &Deck, s: usize, core: &Rc<RefCell<Core>>) {
    let a = core.clone();
    let weak = w.as_weak();
    w.on_lane_action(move |i, cmd| {
        let mut c = a.borrow_mut();
        if i < 0 || i as usize >= c.channels {
            return;
        }
        let d = i as usize;
        if d != c.active(0) {
            c.select_deck(d);
        }
        if cmd != "select" {
            if let Some(w) = weak.upgrade() {
                c.action(0, &w, &cmd);
            }
        }
    });
    let weak = w.as_weak();
    let a = core.clone();
    w.on_action(move |cmd| {
        if let Some(w) = weak.upgrade() {
            a.borrow_mut().action(s, &w, &cmd)
        }
    });
    let a = core.clone();
    w.on_pad(move |i| a.borrow_mut().pad(s, i));
    let a = core.clone();
    w.on_seek(move |x| a.borrow_mut().seek(s, x));
    let a = core.clone();
    w.on_stem(move |i| a.borrow_mut().stem(s, i as usize));
    let a = core.clone();
    w.on_level(move |value| {
        let c = a.borrow();
        c.ctrl(c.active(s), "volume")
            .set(f64::from(value.clamp(0., 1.)));
    });
    let a = core.clone();
    w.on_pick(move |i| {
        let mut c = a.borrow_mut();
        c.focus = s;
        let b = &mut c.faces[s].browser;
        b.cursor = b.start() + i as usize;
        b.moved = true;
    });
    let a = core.clone();
    w.on_audition(move |row, position| {
        let mut c = a.borrow_mut();
        let b = &mut c.faces[s].browser;
        b.cursor = b.start() + row as usize;
        b.moved = true;
        if let Some(i) = b.selected() {
            c.audition(s, i, position);
        }
    });
}
fn position(w: &Deck, s: usize) {
    w.window().with_winit_window(|win| {
        use slint::winit_030::winit::dpi::{PhysicalPosition, PhysicalSize};
        if let Some(mon) = win.current_monitor() {
            let size = mon.size();
            let pos = mon.position();
            let width = if std::env::var_os("FROS_NATIVE").is_some() {
                1280
            } else {
                ((size.width.saturating_sub(150)) / 2).clamp(512, 1280)
            };
            let height = width * 5 / 8;
            let _ = win.request_inner_size(PhysicalSize::new(width, height));
            let x = pos.x + size.width as i32 / 2 + if s == 0 { -(width as i32) - 8 } else { 8 };
            win.set_outer_position(PhysicalPosition::new(
                x,
                pos.y + (size.height as i32 - height as i32) / 2,
            ));
        }
    });
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let mut songs = Vec::new();
    let mut practice_folder = None;
    let mut files = vec![];
    while let Some(arg) = args.next() {
        if arg == "--demo" {
            let folder = PathBuf::from(args.next().ok_or("--demo needs a folder")?);
            for (id, file) in ["01 - Meridian.wav", "02 - Night Relay.wav"]
                .iter()
                .enumerate()
            {
                let path = folder.join(file);
                if !path.is_file() {
                    return Err(format!("Missing {}", path.display()).into());
                }
                songs.push(library::demo(&path, id));
            }
            practice_folder = Some(folder);
        } else {
            files.push(PathBuf::from(arg));
        }
    }
    if let Some(folder) = practice_folder.filter(|_| files.is_empty()) {
        library::practice(&folder, &mut songs);
    }
    let mut incoming = Some(library::scan_worker(files, songs.len()));
    let mut known = HashSet::<PathBuf>::new();
    let mut found = 0;
    let mut explicit = false;
    let single = (std::env::var("FROS_SINGLE").as_deref() == Ok("1")).then_some(0);
    let reg = ControlRegistry::new();
    dj::separation::set_hq_auto(false);
    dj::separation::set_on_load(std::env::var_os("FROS_SEPARATE").is_some());
    let mut setup = AudioSetup {
        buffer_frames: std::env::var("FROS_BUFFER")
            .ok()
            .and_then(|s| s.parse().ok())
            .filter(|n| dj::BUFFER_SIZES.contains(n)),
        ..Default::default()
    };
    if let Ok(name) = std::env::var("FROS_OUTPUT") {
        setup.routes[0].device = name;
    }
    if std::env::var_os("FROS_PHONES").is_some() {
        setup.routes.push(dj::Route {
            role: dj::Role::Headphones,
            device: setup.routes[0].device.clone(),
            pair: 1,
        });
    }
    let r = reg.clone();
    let engine = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(move || AudioEngine::start(r, &setup))?
        .join()
        .expect("engine initialization");
    eprintln!(
        "FR-OS audio: {} at {} Hz",
        engine.status(),
        engine.sample_rate()
    );
    let rig = controller::Rig::new(reg.clone());
    let (ui_tx, ui_rx) = mpsc::channel();
    let midi = windows_midi::WindowsMidi::open(reg.clone(), ui_tx)?;
    eprintln!("{}", rig.status());
    let windows = [Deck::new()?, Deck::new()?];
    let c = Core {
        reg,
        engine,
        rig,
        midi,
        library: library::Library::new(songs),
        preview: None,
        preview_main: std::env::var_os("WSL_DISTRO_NAME").is_some()
            && std::env::var_os("FROS_PHONES").is_none()
            && std::env::var("FROS_HARDWARE").as_deref() != Ok("1"),
        faces: [Face::new(0), Face::new(1)],
        single,
        channels: if single.is_some() { 2 } else { 0 },
        focused_player: false,
        lane_cache: [None; 4],
        focus: 0,
        release: vec![],
        ready: [false; 4],
        demo_start: Instant::now(),
        last_frame: Instant::now(),
        frame_ms: 16.,
        trace: std::env::var_os("FROS_TRACE").is_some(),
    };
    for d in 0..4 {
        c.ctrl(d, "volume").set(0.45);
        c.ctrl(d, "keylock").set(1.);
        if !c.library.all.is_empty() {
            c.engine.load_track(d, c.library.all[d % 2].clone());
        }
    }
    let mut test = validation::Check::new(&c);
    let state = Rc::new(RefCell::new(c));
    for (s, w) in windows.iter().enumerate() {
        if s == 1 && single.is_some() {
            break;
        }
        w.set_side(if s == 0 { "LEFT" } else { "RIGHT" }.into());
        bind(w, s, &state);
        w.show()?;
        position(w, s);
        // WSLg can replace pre-map geometry when the Windows frame appears.
        if std::env::var_os("WSL_DISTRO_NAME").is_some()
            && std::env::var_os("FROS_NATIVE").is_none()
        {
            let weak = w.as_weak();
            Timer::single_shot(Duration::from_millis(550), move || {
                if let Some(w) = weak.upgrade() {
                    position(&w, s);
                }
            });
        }
    }
    let timer = Timer::default();
    let mut queue = vec![];
    let mut last_deck = usize::MAX;
    let mut last_channels = 0;
    let state_copy = state.clone();
    timer.start(TimerMode::Repeated, Duration::from_millis(16), move || {
        let mut c = state_copy.borrow_mut();
        for line in ui_rx.try_iter().take(256) {
            if let Some(path) = line.strip_prefix("SOURCE ") {
                queue.push(PathBuf::from(path));
            } else if let Some(d) = line
                .strip_prefix("DECK ")
                .and_then(|s| s.parse::<usize>().ok())
            {
                c.select_deck(d);
            }
        }
        if incoming.is_none() && !queue.is_empty() {
            explicit = true;
            found = 0;
            incoming = Some(library::scan_worker(
                std::mem::take(&mut queue),
                c.library.all.len(),
            ));
        }
        if let Some(rx) = &incoming {
            for _ in 0..32 {
                match rx.try_recv() {
                    Ok(mut track) => {
                        if explicit && found == 0 {
                            windows[0].set_query("".into());
                            c.focus = 0;
                            let f = &mut c.faces[0];
                            f.page = 1;
                            f.browser.filter_by(0);
                            f.browser.filter_by(5);
                        }
                        found += 1;
                        if let dj::Source::File(path) = &track.source {
                            if !known.insert(path.clone()) {
                                continue;
                            }
                        }
                        Arc::make_mut(&mut track).id = c.library.all.len();
                        c.library.all.push(track);
                    }
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        incoming = None;
                        if explicit {
                            if found == 0 {
                                println!("SOURCE No playable files found");
                            } else {
                                println!("SOURCE {} files in library", known.len());
                            }
                        }
                        break;
                    }
                }
            }
        }
        let now = Instant::now();
        c.tick(&windows, now);
        if last_channels != c.channels {
            last_channels = c.channels;
            println!("MODE {last_channels}");
        }
        if single.is_some() && last_deck != c.active(0) {
            last_deck = c.active(0);
            println!("DECK {last_deck}");
        }
        if let Some(v) = test.as_mut() {
            v.tick(&mut c, &windows, now);
        }
    });
    slint::run_event_loop()?;
    timer.stop();
    state.borrow().engine.close_devices();
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sides_never_cross() {
        assert_eq!(
            [
                layer(0, false),
                layer(0, true),
                layer(1, false),
                layer(1, true)
            ],
            [0, 2, 1, 3]
        );
    }
}
