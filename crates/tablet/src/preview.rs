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
