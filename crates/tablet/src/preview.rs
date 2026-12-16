//! Opt-in Simulator measurements. No hardware commands or audio-thread hooks.
//! The timer measures UI updates, not displayed frames or speaker latency.
use super::*;

pub struct Preview {
    start: Instant,
    times: Vec<f64>,
    first: [f64; DECKS],
    stage: usize,
    initial_overloads: f64,
    ready: bool,
    rendered: Rc<RefCell<Vec<Instant>>>,
}

impl Preview {
    pub fn enabled(window: &AppWindow) -> Option<Self> {
        std::env::var_os("FROS_SIM_CHECK")?;
        let rendered = Rc::new(RefCell::new(Vec::with_capacity(2500)));
        let stamps = rendered.clone();
        if let Err(err) = window.window().set_rendering_notifier(move |phase, _| {
            if matches!(phase, slint::RenderingState::AfterRendering) {
                let mut samples = stamps.borrow_mut();
                if samples.len() < 2500 {
                    samples.push(Instant::now());
                }
            }
        }) {
            eprintln!("FROS check: renderer timing unavailable {err:?}");
        }
        Some(Self {
            ready: false,
            rendered,
            start: Instant::now(),
            times: Vec::new(),
            first: [0.; DECKS],
            stage: 0,
            initial_overloads: 0.,
        })
    }

    pub fn update(
        &mut self,
        w: &AppWindow,
        registry: &ControlRegistry,
        positions: [f64; DECKS],
        dt: f64,
    ) {
        let get = |key| registry.get("[App]", key).map_or(0., |c| c.get());
        let elapsed = self.start.elapsed().as_secs_f64();
        if self.stage == 0 {
            // Never start user tracks. This run is only for the bundled set.
            let rows = w.get_decks();
            if !(0..DECKS).all(|d| {
                rows.row_data(d)
                    .is_some_and(|row| row.loaded && !row.playing)
            }) {
                return;
            }
            if !w.get_status().starts_with("Practice tracks") {
                return;
            }
            if !self.ready {
                eprintln!("FROS check: four decks playable after {elapsed:.3}s");
                self.ready = true;
            }
            if elapsed < 6. {
                return;
            }
            self.rendered.borrow_mut().clear();
            for d in 0..DECKS {
                if let Some(level) = registry.get(&deck_group(d), "volume") {
                    level.set(0.06);
                }
                w.invoke_play(d as i32);
            }
            self.start = Instant::now();
            self.stage = 1;
            self.first = positions;
            self.initial_overloads = get("audio_latency_overload_count");
            eprintln!("FROS check: play");
            return;
        }
        if self.stage > 6 {
            if self.stage <= 22 && std::env::var_os("FROS_SIM_CONTROLS").is_some() {
                self.controls(w, registry, elapsed);
            } else {
                self.stage = 23;
            }
            return;
        }
        self.times.push(1000. * dt);
        match self.stage {
            1 if elapsed >= 3. => {
                w.set_four_channels(true);
                eprintln!("FROS check: four");
            }
            2 if elapsed >= 6. => {
                w.set_panel(2);
                eprintln!("FROS check: mixer");
            }
            3 if elapsed >= 9. => {
                w.set_panel(1);
                eprintln!("FROS check: fx");
            }
            4 if elapsed >= 12. => {
                w.set_panel(0);
                w.invoke_search("Relay".into());
                eprintln!("FROS check: search rows={}", w.get_rows().row_count());
            }
            5 if elapsed >= 15. => {
                w.invoke_search("".into());
                w.set_four_channels(false);
                eprintln!("FROS check: library");
            }
            6 if elapsed >= 18. => {
                for d in 0..DECKS {
                    if let Some(play) = registry.get(&deck_group(d), "play") {
                        play.set(0.);
                    }
                }
                let mut intervals: Vec<_> = self
                    .rendered
                    .borrow()
                    .windows(2)
                    .map(|p| (p[1] - p[0]).as_secs_f64() * 1000.)
                    .collect();
                intervals.sort_by(f64::total_cmp);
                if !intervals.is_empty() {
                    eprintln!(
                        "FROS check: render intervals={} median_ms={:.2} p95_ms={:.2}",
                        intervals.len(),
                        intervals[intervals.len() / 2],
                        intervals[intervals.len() * 95 / 100]
                    );
                }
                let delta: [f64; DECKS] = std::array::from_fn(|d| positions[d] - self.first[d]);
                self.times.sort_by(f64::total_cmp);
                let q = |p| self.times[self.times.len() * p / 100];
                eprintln!("FROS check: seconds={elapsed:.3} delta={delta:?} updates={} median_ms={:.2} p95_ms={:.2} overloads={} peak={}",
                    self.times.len(), q(50), q(95), get("audio_latency_overload_count") - self.initial_overloads, get("audio_latency_peak"));
            }
            _ => return,
        }
        self.stage += 1;
    }
}

// Exercise the real Slint touch handlers without a MIDI device. This runs
// only in a Simulator on the four bundled practice tracks.
fn drag(w: &AppWindow, from: f32, to: f32, y: f32) {
    use slint::platform::{PointerEventButton, WindowEvent};
    use slint::LogicalPosition;
    let button = PointerEventButton::Left;
    w.window().dispatch_event(WindowEvent::PointerPressed {
        position: LogicalPosition::new(from, y),
        button,
    });
    for i in 1..=4 {
        w.window().dispatch_event(WindowEvent::PointerMoved {
            position: LogicalPosition::new(from + (to - from) * i as f32 / 4., y),
        });
    }
    w.window().dispatch_event(WindowEvent::PointerReleased {
        position: LogicalPosition::new(to, y),
        button,
    });
}

impl Preview {
    fn controls(&mut self, w: &AppWindow, reg: &ControlRegistry, elapsed: f64) {
        let deck = |key| reg.get("[Channel1]", key).unwrap();
        let fx = |key| reg.get("[EffectRack1_EffectUnit5_Effect1]", key).unwrap();
        let logical = w.window().size().to_logical(w.window().scale_factor());
        let width = logical.width;
        let height = logical.height;
        let time = elapsed - 18.;
        let row = w.get_decks().row_data(0).unwrap();
        let other = |key| reg.get("[Channel2]", key).unwrap();
        let report = |step: &str| {
            let follower = w.get_decks().row_data(1).unwrap();
            // The two fixtures have an exact beat grid starting at zero.
            let delta = (row.seconds * 126. - follower.seconds * 128.) / 60.;
            eprintln!(
                "FROS sync: {step} enabled={} leader={} bpm1={} bpm2={} beat_error={:.4}",
                other("sync_enabled").get(),
                deck("sync_leader").get(),
                row.bpm,
                follower.bpm,
                (delta - delta.round()).abs()
            );
        };
        match self.stage {
            7 => {
                w.set_panel(3);
                w.set_four_channels(false);
                w.set_show_beat_fx(true);
                w.invoke_play(0);
                eprintln!(
                    "FROS controls: start {width} by {height} keylock={}",
                    deck("keylock").get()
                );
            }
            8 if time > 0.8 => {
                // The fifth Echo X-Pad should select 3/4 and release back
                // to OFF. Use the actual touch path before enabling FX.
                let x = width * 0.79;
                let y = height - 54. - (width * 0.163).clamp(152., 226.) - 36.;
                drag(w, x, x, y);
                deck("beatloop_size").set(4.);
                deck("beatloop_activate").set(1.);
                fx("meta").set(0.68);
                fx("enabled").set(1.);
            }
            9 if time > 1.15 => {
                deck("beatloop_activate").set(0.);
                let dial = w.get_dial();
                eprintln!(
                    "FROS controls: x-pad beats={} pingpong={}",
                    fx("beats").get(),
                    fx("parameter3").get()
                );
                eprintln!(
                    "FROS controls: loop active={} range={}..{} dial={} {} {}",
                    row.looping, row.loop_start, row.loop_end, dial.caption, dial.title, dial.value
                );
            }
            10 if time > 3.0 => {
                fx("enabled").set(0.);
                drag(w, width * 0.1, width * 0.32, height - 76.);
            }
            11 if time > 3.65 => {
                eprintln!(
                    "FROS controls: overview live={} loop={} playhead={} position={}",
                    row.playing, row.looping, row.playhead, row.seconds
                );
                self.first[0] = row.seconds as f64;
                drag(
                    w,
                    width * 0.62,
                    width * 0.28,
                    94. + w.get_channel_height() / 2.,
                );
            }
            12 if time > 4.1 => {
                eprintln!(
                    "FROS controls: scrub live={} delta={:.3}",
                    row.playing,
                    row.seconds as f64 - self.first[0]
                );
                deck("play").set(0.);
                w.invoke_pick_folder();
            }
            13 if time > 5.5 => {
                w.global::<SourceUi>().set_shown(false);
                w.set_panel(0);
            }
            14 if time > 6.0 => {
                let player = (height * 0.104).clamp(72., 98.);
                let cell = ((height - 52. - player - 42.) / 6.).clamp(47., 91.);
                drag(w, 42., 42., 94. + cell * 3.5);
                eprintln!("FROS controls: keys count={}", w.get_folders().row_count());
            }
            15 if time > 8.0 => {
                w.set_panel(3);
                w.set_show_beat_fx(false);
                w.invoke_play(0);
            }
            16 if time > 8.4 => {
                other("sync_enabled").set_bool(true);
                w.invoke_play(1);
            }
            17 if time > 9.8 => {
                report("playing");
                w.invoke_play(1);
            }
            18 if time > 10.3 => {
                w.invoke_play(1);
            }
            19 if time > 11.7 => {
                report("resumed");
                other("jog").set(-50.);
            }
            20 if time > 12.1 => {
                other("jog").set(0.);
            }
            21 if time > 14.8 => {
                report("jog-release");
                for d in 0..2 {
                    reg.get(&deck_group(d), "play").unwrap().set_bool(false);
                }
                other("sync_enabled").set_bool(false);
                w.invoke_open_settings();
                eprintln!("FROS controls: settings");
            }
            22 if time > 16.3 => {
                eprintln!("FROS controls: complete");
            }
            _ => return,
        }
        self.stage += 1;
    }
}
