//! Optional live smoke run. Capture actual Slint windows and sample openDJ's
//! post-mix feed. The feed alone cannot establish that a speaker made sound.
use super::*;
pub struct Check {
    created: Instant,
    started: Option<Instant>,
    base: [f64; 4],
    stage: usize,
    output: dj::OutputFeed,
    buffer: Vec<f32>,
    samples: usize,
    peak: f32,
    capture: Option<PathBuf>,
    intervals: Vec<f64>,
    last: Instant,
    seconds: f64,
}
impl Check {
    pub fn new(c: &Core) -> Option<Self> {
        std::env::var_os("FROS_SMOKE")?;
        assert!(c.library.all.len() >= 2, "smoke mode requires --demo");
        let output = c.engine.take_output_feed().expect("engine output");
        output.set_active(true);
        let seconds = std::env::var("FROS_SECONDS")
            .ok()
            .and_then(|n| n.parse::<f64>().ok())
            .unwrap_or(6.)
            .clamp(5., 45.);
        Some(Self {
            created: Instant::now(),
            started: None,
            base: [0.; 4],
            stage: 0,
            output,
            buffer: vec![],
            samples: 0,
            peak: 0.,
            capture: std::env::var_os("FROS_CAPTURE").map(PathBuf::from),
            intervals: vec![],
            last: Instant::now(),
            seconds,
        })
    }
    fn capture(&self, w: &Deck, name: &str) {
        let Some(folder) = self.capture.as_ref() else {
            return;
        };
        std::fs::create_dir_all(folder).unwrap();
        let img = w.window().take_snapshot().expect("Slint capture");
        eprintln!("{name} {}x{}", img.width(), img.height());
        image::save_buffer(
            folder.join(format!("{name}.png")),
            img.as_bytes(),
            img.width(),
            img.height(),
            image::ColorType::Rgba8,
        )
        .unwrap();
    }
    pub fn tick(&mut self, c: &mut Core, w: &[Deck; 2], now: Instant) {
        self.buffer.clear();
        self.output.drain_into(&mut self.buffer);
        let pos = c.engine.visual_positions();
        let Some(started) = self.started else {
            let tracks = c.engine.loaded_tracks();
            let all = tracks.read().unwrap();
            if now.duration_since(self.created).as_secs() > 8 {
                panic!(
                    "load timeout, seconds={:?} ready={:?} tracks={:?}",
                    (0..4).map(|d| pos.seconds(d, now)).collect::<Vec<_>>(),
                    c.ready,
                    all.iter()
                        .map(|t| t
                            .as_ref()
                            .map(|t| (&t.title, t.waveform.levels.first().map(Vec::len))))
                        .collect::<Vec<_>>()
                );
            }
            if !c.ready.iter().all(|v| *v)
                || !all.iter().all(|opt| {
                    opt.as_ref().is_some_and(|t| {
                        !t.waveform.is_empty() && t.audio.as_ref().is_some_and(|a| a.is_complete())
                    })
                })
                || (0..4).any(|d| pos.seconds(d, now) < 10.)
            {
                return;
            }
            self.started = Some(now);
            self.last = now;
            self.base = std::array::from_fn(|d| pos.seconds(d, now));
            eprintln!(
                "Tracks loaded in {:.3}s, positions {:?}",
                now.duration_since(self.created).as_secs_f64(),
                self.base
            );
            for d in 0..4 {
                c.ctrl(d, "volume").set(0.06);
                c.ctrl(d, "play").set(1.);
            }
            return;
        };
        let sec = now.duration_since(started).as_secs_f64();
        self.intervals.push((now - self.last).as_secs_f64() * 1000.);
        self.last = now;
        for v in &self.buffer {
            assert!(v.is_finite());
            self.peak = self.peak.max(v.abs());
        }
        self.samples += self.buffer.len();
        match self.stage {
            0 if sec > 0.55 => {
                self.capture(&w[0], "left");
                self.capture(&w[1], "right");
                c.action(0, &w[0], "browse");
                self.stage = 1;
            }
            1 if sec > 1.1 => {
                assert_eq!((w[0].get_page(), w[1].get_page()), (1, 0));
                self.capture(&w[0], "library-playing");
                if c.preview_main {
                    c.action(0, &w[0], "preview");
                    assert!(c.preview.is_none());
                }
                c.action(0, &w[0], "browse");
                c.rig.send(2, "layer");
                c.rig.send(3, "layer");
                self.stage = 2;
            }
            2 if sec > 1.6 => {
                assert_eq!((w[0].get_deck(), w[1].get_deck()), (3, 4));
                c.action(1, &w[1], "setup");
                self.stage = 3;
            }
            3 if sec > 2.1 => {
                self.capture(&w[1], "diagnostics");
                c.action(1, &w[1], "setup");
                c.rig.send(0, "layer");
                c.rig.send(1, "layer");
                c.load(0, 1);
                c.seek(1, 0.);
                self.stage = 4;
            }
            4 if sec >= self.seconds => {
                let delta: [f64; 4] = std::array::from_fn(|d| pos.seconds(d, now) - self.base[d]);
                for d in 0..4 {
                    c.ctrl(d, "play").set(0.);
                }
                self.intervals.sort_by(f64::total_cmp);
                let q = |v: usize| self.intervals[self.intervals.len() * v / 100];
                let health = |k| c.reg.get("[App]", k).unwrap().get();
                eprintln!("seconds={sec:.3} positions_delta={delta:?} stereo_frames={} peak={:.5} ui_ms_p50={:.2} p95={:.2} ticks={} overloads={} audio_load_peak={} RT_denied={} route={}",self.samples/2,self.peak,q(50),q(95),self.intervals.len(),health("audio_latency_overload_count"),health("audio_latency_peak"),c.engine.realtime_denied(),c.engine.status());
                assert!(delta.iter().all(|v| *v > self.seconds * 0.6));
                assert!(self.peak > 0.0001 && self.samples > 44100);
                assert_eq!(
                    c.engine.loaded_tracks().read().unwrap()[0]
                        .as_ref()
                        .unwrap()
                        .id,
                    0
                );
                assert_eq!((w[0].get_deck(), w[1].get_deck()), (1, 2));
                self.stage = 5;
            }
            5 if sec >= self.seconds + 0.2 => {
                c.seek(0, 0.25);
                c.action(1, &w[1], "info");
                self.stage = 6;
            }
            6 if sec >= self.seconds + 0.55 => {
                assert!((c.ctrl(0, "playposition").get() - 0.25).abs() < 0.01);
                self.capture(&w[1], "track-info");
                c.action(1, &w[1], "info");
                c.action(0, &w[0], "reference");
                c.action(0, &w[0], "reference");
                c.action(0, &w[0], "loop");
                self.stage = 7;
            }
            7 if sec >= self.seconds + 0.95 => {
                assert!(c.ctrl(0, "loop_enabled").get_bool());
                assert!(w[0].get_phase_mode());
                self.capture(&w[0], "phase");
                c.action(0, &w[0], "loop");
                c.action(0, &w[0], "browse");
                c.faces[0].browser.cursor = 1;
                c.action(0, &w[0], "load");
                self.stage = 8;
            }
            8 if sec >= self.seconds + 1.8 => {
                let loaded = c.engine.loaded_tracks();
                let all = loaded.read().unwrap();
                assert_eq!(all[0].as_ref().unwrap().id, 1);
                assert_eq!(all[2].as_ref().unwrap().id, 0);
                assert_eq!(w[0].get_track(), "Night Relay");
                assert_eq!(w[1].get_page(), 0);
                eprintln!(
                    "PASS protected load and seek, layer state, phase, loop and paused replacement"
                );
                drop(all);
                c.action(1, &w[1], "keys");
                c.action(1, &w[1], "pitch_up");
                self.base[1] = pos.seconds(1, now);
                self.stage = 9;
            }
            9 if sec >= self.seconds + 2.2 => {
                assert_eq!(c.ctrl(1, "pitch").get(), 1.);
                assert_eq!(c.ctrl(3, "pitch").get(), 0.);
                assert_ne!(w[1].get_playing_key(), "Dm");
                self.capture(&w[1], "key-shift");
                c.action(1, &w[1], "reset_key");
                c.action(1, &w[1], "jumps");
                c.action(1, &w[1], "longer");
                c.action(1, &w[1], "next");
                self.stage = 10;
            }
            10 if sec >= self.seconds + 2.65 => {
                assert_eq!(c.ctrl(1, "pitch").get(), 0.);
                assert_eq!(w[1].get_playing_key(), "Dm");
                assert_eq!(c.ctrl(1, "beatjump_size").get(), 8.);
                assert_eq!(c.ctrl(3, "beatjump_size").get(), 4.);
                // Night Relay has a locked 128 BPM grid.
                let jump = pos.seconds(1, now) - self.base[1];
                assert!((jump - 8. * 60. / 128.).abs() < 0.06, "jump {jump}");
                self.capture(&w[1], "beat-jump");
                eprintln!("PASS semitone shift, key reset, eight-beat jump and layer isolation");
                self.stage = 11;
                c.action(0, &w[0], "browse");
            }
            11 if sec >= self.seconds + 3.1 && (c.library.ready() || sec > self.seconds + 45.) => {
                c.faces[0].browser.change(5);
                c.action(0, &w[0], "tag");
                self.stage = 12;
            }
            12 => {
                self.capture(&w[0], "library");
                if c.library.all.len() >= 12 {
                    for i in [0, 2, 5, 8, 10] {
                        c.faces[0].browser.cursor = i;
                        c.action(0, &w[0], "tag");
                    }
                }
                c.action(0, &w[0], "tagged");
                self.stage = 13;
            }
            13 => {
                assert_eq!(
                    w[0].get_list_size(),
                    if c.library.all.len() >= 12 { 6 } else { 1 }
                );
                assert_eq!(w[1].get_page(), 0);
                self.capture(&w[0], "tag-list");
                if c.preview_main {
                    c.action(0, &w[0], "preview");
                }
                self.created = now;
                self.peak = 0.;
                self.stage = 14;
            }
            14 if (now - self.created).as_secs_f64() > 0.8 => {
                if c.preview_main {
                    assert!(w[0].get_preview_id() >= 0);
                    assert!(w[0].get_preview_pos() > 0.);
                    assert!(self.peak > 0.0001);
                    assert!((0..4).all(|d| !c.ctrl(d, "play").get_bool()));
                    self.capture(&w[0], "preview");
                    c.action(0, &w[0], "preview");
                    assert!(c.preview.is_none());
                }
                eprintln!("PASS tag list, independent browser and preview checks");
                self.stage = 15;
                c.action(0, &w[0], "harmonic");
            }
            15 => {
                assert!(c.faces[0].browser.rows.iter().all(|&i| dj::key::Key::parse(
                    &c.library.all[i].key
                )
                .unwrap()
                .compatible(dj::key::Key::parse("Dm").unwrap())));
                c.action(0, &w[0], "near");
                c.action(0, &w[0], "bpm");
                self.stage = 16;
            }
            16 => {
                let rows = &c.faces[0].browser.rows;
                assert!(rows.len() >= 2);
                assert!(rows
                    .iter()
                    .all(|&i| (c.library.all[i].bpm - 128.).abs() <= 4.));
                assert!(rows
                    .windows(2)
                    .all(|pair| c.library.all[pair[0]].bpm <= c.library.all[pair[1]].bpm));
                self.capture(&w[0], "tempo-filter");
                c.action(0, &w[0], "played");
                self.stage = 17;
            }
            17 => {
                assert_eq!(w[0].get_list_size(), 2);
                eprintln!("PASS key and tempo filters, BPM sort, played history");
                slint::quit_event_loop().unwrap();
            }
            _ => (),
        }
    }
}
