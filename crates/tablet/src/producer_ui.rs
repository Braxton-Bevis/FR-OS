//! The keyboard subscription, metering timer and dedicated carrier output
//! only run when Producer Mode is on. Never persist the hardware send.
use crate::{
    audio_setup, deck_group, producer_midi::Keyboard, producer_sample, session, settings,
    AppWindow, AudioEngine, ControlHandle, ControlRegistry, LoopView, Role, Route, Studio, DECKS,
};
use opendj_controllers::Controllers;
use opendj_engine::key::Key;
use slint::{ComponentHandle, Model, Timer, TimerMode, VecModel};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::mpsc::{Receiver, TryRecvError},
    time::Duration,
};

struct Panel {
    window: slint::Weak<AppWindow>,
    engine: Rc<AudioEngine>,
    output: Rc<RefCell<session::Output>>,
    keyboard: RefCell<Keyboard>,
    keys: [Option<ControlHandle>; DECKS],
    held: Rc<VecModel<bool>>,
    loops: Rc<VecModel<LoopView>>,
    levels: Rc<VecModel<f32>>,
    grab: RefCell<Option<Receiver<Result<String, String>>>>,
    timer: Timer,
    tick: Cell<u32>,
    four: Cell<bool>,
}

fn name(note: u8) -> String {
    let names = [
        "C", "C#", "D", "Eb", "E", "F", "F#", "G", "Ab", "A", "Bb", "B",
    ];
    format!("{}{}", names[note as usize % 12], note as i32 / 12 - 1)
}

impl Panel {
    fn route(&self, pair: i32) {
        let p = self.engine.producer();
        let channels = self.output.borrow().channels;
        let previous = p.route();
        if previous < 2 && pair < 0 {
            p.set_route(u32::from(pair == -2));
            return;
        }
        let mut setup = audio_setup(channels);
        let next = match pair {
            -2 => 1,
            x if (0..i32::from(channels / 2)).contains(&x)
                && setup.routes.iter().all(|r| i32::from(r.pair) != x) =>
            {
                setup.routes.push(Route {
                    role: Role::Booth,
                    device: String::new(),
                    pair: x as u16,
                });
                x as u32 + 2
            }
            _ => 0,
        };
        if previous == next {
            return;
        }
        p.set_route(0);
        if next >= 2 || previous >= 2 {
            // Reserve the bus before the output graph starts rendering it.
            p.reserve_send();
            self.engine.set_outputs(&setup);
        }
        p.set_route(next);
    }

    fn enable(self: &Rc<Self>, on: bool) {
        let Some(w) = self.window.upgrade() else {
            return;
        };
        let s = w.global::<Studio>();
        let p = self.engine.producer();
        if on == p.enabled() {
            return;
        }
        if on {
            self.four.set(w.get_four_channels());
            w.set_four_channels(false);
            w.set_panel(3);
            p.set_enabled(true);
            self.keyboard.borrow_mut().set_enabled(true);
            s.set_enabled(true);
            self.refresh();
            let weak = Rc::downgrade(self);
            self.timer
                .start(TimerMode::Repeated, Duration::from_millis(40), move || {
                    if let Some(panel) = weak.upgrade() {
                        panel.refresh();
                    }
                });
        } else {
            self.timer.stop();
            self.keyboard.borrow_mut().set_enabled(false);
            self.route(-1);
            p.set_enabled(false);
            self.grab.borrow_mut().take();
            s.set_busy(false);
            s.set_status("".into());
            s.set_enabled(false);
            s.set_click(false);
            w.set_four_channels(self.four.get());
        }
    }

    fn refresh(&self) {
        let Some(w) = self.window.upgrade() else {
            return;
        };
        let s = w.global::<Studio>();
        let p = self.engine.producer();
        p.collect();
        for k in 0..4 {
            let info = p.status(k);
            let view = LoopView {
                state: info.state.into(),
                bars: info.bars.into(),
                progress: info.progress,
                queued: info.queued.into(),
                full: info.full,
            };
            if self.loops.row_data(k).as_ref() != Some(&view) {
                self.loops.set_row_data(k, view);
            }
        }
        for k in 0..8 {
            let value = p.level_value(k);
            if self.levels.row_data(k) != Some(value) {
                self.levels.set_row_data(k, value);
            }
        }
        for key in 0..128 {
            let value = p.held(key as u8);
            if self.held.row_data(key) != Some(value) {
                self.held.set_row_data(key, value);
            }
        }
        let (bpm, beat, linked) = p.clock();
        if beat > 0 {
            s.set_beat(beat.into());
        }
        s.set_linked(linked);
        s.set_grid(p.grid().into());
        let tick = self.tick.get();
        self.tick.set(tick.wrapping_add(1));
        if tick.is_multiple_of(5) {
            s.set_midi(self.keyboard.borrow().status().into());
            s.set_bpm(
                if linked {
                    format!("{bpm:.1}")
                } else {
                    s.get_tempo().to_string()
                }
                .into(),
            );
        }
        let mode = s.get_key_mode();
        if mode != 2 && mode != 4 {
            let key = match mode {
                1 => Some(w.get_left_deck()),
                3 => Some(w.get_right_deck()),
                _ => None,
            }
            .and_then(|d| self.keys.get(d as usize)?.as_ref())
            .and_then(|h| Key::from_mixxx_number(h.get()));
            s.set_key_deck(if mode == 1 {
                w.get_left_deck() + 1
            } else {
                w.get_right_deck() + 1
            });
            p.set_scale(key.map_or(24, Key::index));
        }
        let label = Key::from_index(p.scale()).map_or_else(
            || if mode == 0 { "Free" } else { "—" }.to_owned(),
            Key::name,
        );
        if s.get_scale() != label {
            s.set_scale(label.into());
        }
        let route = match p.route() {
            0 => -1,
            1 => -2,
            n => n as i32 - 2,
        };
        if s.get_pair() != route {
            s.set_pair(route);
            s.set_route(match route {
                -1 => "Muted".into(),
                -2 => "Master monitor".into(),
                pair => format!("Out {}–{}", pair * 2 + 1, pair * 2 + 2).into(),
            });
        }
        s.set_source(p.source().into());
        if p.source() != 0 {
            let text = match p.detected() {
                0 => "Play + prep stems".to_owned(),
                1 => "Listening".to_owned(),
                n => format!("MIDI  {}", name(n - 2)),
            };
            s.set_melody(if route == -1 {
                "Muted · Output".into()
            } else {
                text.into()
            });
        }
        let mut grab = self.grab.borrow_mut();
        if let Some(receiver) = grab.as_ref() {
            let done = match receiver.try_recv() {
                Ok(Ok(msg) | Err(msg)) => Some(msg),
                Err(TryRecvError::Disconnected) => Some("Capture interrupted".to_owned()),
                Err(TryRecvError::Empty) => None,
            };
            if let Some(message) = done {
                s.set_status(message.into());
                s.set_busy(false);
                *grab = None;
            }
        }
        if p.take_overflow() {
            s.set_status("MIDI overflow · stopped".into());
        }
    }
}

pub fn bind(
    w: &AppWindow,
    engine: Rc<AudioEngine>,
    controllers: Rc<Option<Controllers>>,
    output: Rc<RefCell<session::Output>>,
    registry: &ControlRegistry,
) {
    let p = engine.producer().clone();
    let panel = Rc::new(Panel {
        window: w.as_weak(),
        engine,
        output,
        keyboard: RefCell::new(Keyboard::new(p.clone(), controllers)),
        keys: std::array::from_fn(|i| registry.get(&deck_group(i), "key")),
        held: Rc::new(VecModel::from(vec![false; 128])),
        loops: Rc::new(VecModel::from(vec![LoopView::default(); 4])),
        levels: Rc::new(VecModel::from(vec![0.; 8])),
        timer: Timer::default(),
        tick: Cell::default(),
        four: Cell::default(),
        grab: RefCell::default(),
    });
    let s = w.global::<Studio>();
    s.set_held(panel.held.clone().into());
    s.set_loops(panel.loops.clone().into());
    s.set_levels(panel.levels.clone().into());
    // Keep only a weak window in callbacks owned by Slint.
    macro_rules! connect {
        ($method:ident,|$state:ident,$ui:ident,$rack:ident $(,$arg:ident)*| $body:block) => {{
            let $state=panel.clone();
            s.$method(move |$($arg),*| {
                if let Some(window)=$state.window.upgrade() {
                    let $ui=window.global::<Studio>();
                    let $rack=$state.engine.producer();
                    if $rack.enabled() $body
                }
            });
        }};
    }
    let owner = panel.clone();
    s.on_toggle(move |on| {
        owner.enable(on);
        settings::save(|v| v["producer_mode"] = serde_json::json!(on));
    });
    connect!(on_note, |state, _s, p, k, v| {
        if v == 0 {
            p.note_off(k as u8);
        } else {
            p.note_on(k as u8, v as u8);
        }
    });
    connect!(on_hit, |state, _s, p, k| {
        p.pad(k as u8, 110);
    });
    connect!(on_select_sound, |state, s, p, k| {
        if k != 2 {
            p.set_source(0);
        }
        p.set_instrument(k as u8);
        s.set_sound(k);
        s.set_status("".into());
    });
    connect!(on_action, |state, _s, p, k, a| {
        p.loop_action(k as usize, a as u8);
    });
    connect!(on_length, |state, s, p, bars| {
        p.set_bars(bars as u8);
        s.set_bars(bars);
    });
    connect!(on_set_level, |state, _s, p, k, v| {
        p.level(k as usize, v);
    });
    connect!(on_clock, |state, s, p, bpm, follow, click| {
        let tempo = bpm.clamp(45, 240);
        s.set_tempo(tempo);
        s.set_follow(follow);
        s.set_click(click);
        p.set_clock(tempo as u32, follow, click);
    });
    connect!(on_match_key, |state, s, p, k| {
        s.set_key_mode(if p.scale() >= 24 && (k == 2 || k == 4) {
            (k + 1) % 5
        } else {
            k
        });
        state.refresh();
    });
    connect!(on_snap_live, |state, s, p, on| {
        p.set_live_grid(on);
        s.set_live_grid(on);
    });
    connect!(on_snap, |state, s, p, k| {
        p.set_grid(k as u8);
        s.set_grid(k);
    });
    connect!(on_stop, |state, s, p| {
        p.set_source(0);
        p.panic();
        s.set_click(false);
        p.set_clock(s.get_tempo() as u32, s.get_follow(), false);
    });
    connect!(on_next_port, |state, _s, p| {
        state.keyboard.borrow_mut().next_port();
        state.refresh();
    });
    connect!(on_learn, |state, _s, p, k| {
        state.keyboard.borrow_mut().learn(k as usize);
        state.refresh();
    });
    connect!(on_audio, |state, _s, p, k| {
        state.route(k);
        state.refresh();
    });
    let weak = w.as_weak();
    connect!(on_stem, |state, _s, p, k| {
        p.set_source(k as u8);
        if k > 0 {
            let deck = (k - 1) / 2;
            let needs = state
                .engine
                .loaded_tracks()
                .try_read()
                .ok()
                .is_some_and(|tracks| {
                    tracks
                        .get(deck as usize)
                        .and_then(Option::as_ref)
                        .is_some_and(|t| {
                            t.audio.as_ref().is_some_and(|a| a.stems().is_none())
                                && crate::stem_info(t, 0.).can_prepare_hq
                        })
                });
            if let Some(w) = weak.upgrade().filter(|_| needs) {
                w.invoke_request_hq(deck);
            }
        }
        state.refresh();
    });
    connect!(on_capture, |state, s, p, d, beats, slot| {
        let mut grab = state.grab.borrow_mut();
        if grab.is_none() {
            s.set_busy(true);
            s.set_status("Sampling…".into());
            *grab = Some(producer_sample::capture(
                &state.engine,
                d as usize,
                beats as u8,
                slot as u8,
            ));
        }
    });
    if settings::load()["producer_mode"].as_bool() == Some(true) {
        panel.enable(true);
    }
}
