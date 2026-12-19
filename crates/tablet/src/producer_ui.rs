//! The keyboard subscription, metering timer and dedicated carrier output
//! only run when Producer Mode is on. Never persist the hardware send.
use crate::{
    audio_setup, deck_group,
    producer_bank::{Bank, Change},
    producer_midi::Keyboard,
    producer_sample, session, settings, AppWindow, AudioEngine, ControlHandle, ControlRegistry,
    LoopView, Role, Route, Studio, DECKS,
};
use opendj_controllers::Controllers;
use opendj_engine::{key::Key, producer::PRESETS};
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
    prepare: [ControlHandle; DECKS],
    held: Rc<VecModel<bool>>,
    loops: Rc<VecModel<LoopView>>,
    levels: Rc<VecModel<f32>>,
    grab: RefCell<Option<Receiver<Result<producer_sample::Grab, String>>>>,
    bank: RefCell<Bank>,
    pads: Rc<VecModel<i32>>,
    touches: Cell<u128>,
    previous: Cell<i32>,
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
    fn release_touches(&self) {
        let mut mask = self.touches.replace(0);
        while mask != 0 {
            let note = mask.trailing_zeros();
            mask &= mask - 1;
            self.engine.producer().note_off(note as u8);
        }
    }

    fn choose(&self, w: &AppWindow, k: i32) {
        if !(0..(5 + PRESETS.len() as i32)).contains(&k) {
            return;
        }
        let s = w.global::<Studio>();
        self.grab.borrow_mut().take();
        self.bank.borrow_mut().cancel();
        s.set_busy(self.bank.borrow().busy());
        let p = self.engine.producer();
        if k != 2 {
            p.set_source(0);
            self.previous.set(k);
        }
        if k >= 5 {
            s.set_family((k - 5) / 8);
        }
        p.set_instrument(k as u8);
        s.set_sound(k);
        s.set_library(false);
        s.set_status("".into());
    }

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
            self.bank.borrow_mut().open();
            self.keyboard.borrow().set_bank(s.get_fx());
            self.keyboard.borrow_mut().set_enabled(true);
            s.invoke_sampler(
                w.get_left_deck(),
                false,
                s.get_record_index(),
                s.get_record_q(),
                s.get_play_q(),
            );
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
            self.release_touches();
            self.bank.borrow_mut().cancel();
            s.set_library(false);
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
                count_in: info.count_in.into(),
                bars: info.bars.into(),
                progress: info.progress,
                queued: info.queued.into(),
                full: info.full,
            };
            if self.loops.row_data(k).as_ref() != Some(&view) {
                self.loops.set_row_data(k, view);
            }
        }
        for k in 0..12 {
            let value = if k == 11 {
                (p.pitch_value() + 1.) * 0.5
            } else {
                p.level_value(k)
            };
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
        s.set_cue_available(w.get_phones());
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
        if w.get_panel() != 3 || !s.get_keyboard() {
            self.release_touches();
        }
        if s.get_record_deck() != w.get_left_deck() && s.get_record_deck() != w.get_right_deck() {
            s.invoke_sampler(
                w.get_left_deck(),
                false,
                s.get_record_index(),
                s.get_record_q(),
                s.get_play_q(),
            );
        }
        if (w.get_panel() != 3 || s.get_page() != 1) && p.sampler_status().armed {
            p.cancel_capture();
        }
        let sampler = p.sampler_status();
        s.set_take(sampler.state.into());
        s.set_free_pad(sampler.first_free_pad().map_or(-1, i32::from));
        s.set_pad(if sampler.pad < 16 {
            sampler.pad.into()
        } else {
            -1
        });
        s.set_armed(sampler.armed);
        s.set_progress(sampler.progress);
        if s.get_message() != sampler.message {
            s.set_message(sampler.message.into());
        }
        for i in 0..16 {
            let bit = 1u16 << i;
            // Keep the custom-sample bit independent of playing/queued
            // so it remains visible while the pad is performing.
            let activity = if sampler.queued & bit != 0 {
                4
            } else if sampler.playing & bit != 0 {
                2
            } else {
                0
            };
            let state = activity | i32::from(sampler.loaded & bit != 0);
            if self.pads.row_data(i) != Some(state) {
                self.pads.set_row_data(i, state);
            }
        }
        let change = self.bank.borrow_mut().poll(p);
        if let Some(result) = change {
            let names = self.bank.borrow().names();
            match result {
                Ok(Change::Loaded(index)) => {
                    self.choose(&w, 3);
                    if let Some(name) = names.get(index) {
                        s.set_sample_name(name.into());
                    }
                }
                Ok(Change::Removed(_index)) => s.set_status("Copy removed".into()),
                Ok(Change::List) => s.set_status("".into()),
                Err(err) => s.set_status(err.into()),
            }
            s.set_imports(
                Rc::new(VecModel::from(
                    names
                        .into_iter()
                        .map(slint::SharedString::from)
                        .collect::<Vec<_>>(),
                ))
                .into(),
            );
        }
        let mut grab = self.grab.borrow_mut();
        if let Some(receiver) = grab.as_ref() {
            let done = match receiver.try_recv() {
                Ok(result) => Some(match result.and_then(|grab| grab.install(&self.engine)) {
                    Ok(msg) => {
                        s.set_sample_name("Deck sample".into());
                        msg
                    }
                    Err(msg) => msg,
                }),
                Err(TryRecvError::Disconnected) => Some("Capture interrupted".to_owned()),
                Err(TryRecvError::Empty) => None,
            };
            if let Some(message) = done {
                s.set_status(message.into());
                s.set_busy(false);
                *grab = None;
            }
        }
        s.set_busy(grab.is_some() || self.bank.borrow().busy());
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
        prepare: std::array::from_fn(|i| registry.free(&deck_group(i), "prepare_stems")),
        held: Rc::new(VecModel::from(vec![false; 128])),
        loops: Rc::new(VecModel::from(vec![LoopView::default(); 4])),
        levels: Rc::new(VecModel::from(vec![0.; 12])),
        timer: Timer::default(),
        tick: Cell::default(),
        four: Cell::default(),
        grab: RefCell::default(),
        pads: Rc::new(VecModel::from(vec![0; 16])),
        bank: RefCell::default(),
        touches: Cell::default(),
        previous: Cell::default(),
    });
    let s = w.global::<Studio>();
    s.set_pads(panel.pads.clone().into());
    s.set_presets(
        Rc::new(VecModel::from(
            PRESETS
                .iter()
                .map(|(_, name)| slint::SharedString::from(*name))
                .collect::<Vec<_>>(),
        ))
        .into(),
    );
    s.set_families(
        Rc::new(VecModel::from(
            PRESETS
                .iter()
                .step_by(8)
                .map(|(family, _)| slint::SharedString::from(*family))
                .collect::<Vec<_>>(),
        ))
        .into(),
    );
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
        if !(0..128).contains(&k) {
            return;
        }
        let bit = 1u128 << k;
        if v == 0 {
            if state.touches.get() & bit == 0 {
                return;
            }
            state.touches.set(state.touches.get() & !bit);
            p.note_off(k as u8);
        } else {
            state.touches.set(state.touches.get() | bit);
            p.note_on(k as u8, v as u8);
        }
    });
    connect!(on_hit, |state, _s, p, k| {
        p.pad(k as u8, 110);
    });
    connect!(on_select_sound, |state, _s, _p, k| {
        if let Some(w) = state.window.upgrade() {
            state.choose(&w, k);
        }
    });
    connect!(on_change_page, |state, s, p, k| {
        if !(0..=3).contains(&k) {
            return;
        }
        let Some(w) = state.window.upgrade() else {
            return;
        };
        let old = s.get_page();
        s.set_library(false);
        if k == old {
            return;
        }
        state.release_touches();
        if old == 0 {
            state.bank.borrow_mut().cancel();
            state.grab.borrow_mut().take();
            s.set_busy(state.bank.borrow().busy());
            s.set_status("".into());
        }
        if old == 1 {
            p.cancel_capture();
        }
        if k == 3 {
            state.choose(&w, 2);
        } else if old == 3 {
            state.choose(&w, state.previous.get());
        }
        s.set_page(k);
        settings::save(|v| v["producer_page"] = serde_json::json!(k));
    });
    connect!(on_display_keys, |state, s, _p, on| {
        if !on {
            state.release_touches();
        }
        s.set_show_keys(on);
        settings::save(|v| v["producer_keys"] = serde_json::json!(on));
    });
    connect!(on_change_bank, |state, s, _p, fx| {
        state.keyboard.borrow().set_bank(fx);
        s.set_fx(fx);
        settings::save(|v| v["producer_fx"] = serde_json::json!(fx));
    });
    connect!(on_reset_bank, |state, _s, _p| {
        state.keyboard.borrow().reset_bank();
    });
    connect!(on_manage, |state, s, _p, action, index| {
        if s.get_busy() || index < 0 {
            return;
        }
        let mut bank = state.bank.borrow_mut();
        s.set_status("".into());
        match action {
            0 => bank.import(),
            1 => bank.select(index as usize),
            2 => bank.remove(index as usize),
            _ => return,
        }
        s.set_busy(bank.busy());
    });
    connect!(on_quick_record, |state, s, p, finish| {
        if s.get_page() != 1 {
            return;
        }
        if finish {
            p.finish_pad_take();
        } else {
            p.record_next_pad();
            state.refresh();
        }
    });
    connect!(on_sampler, |state, s, p, deck, armed, index, rec, play| {
        let Some(&beats) = [0, 1, 2, 4, 8, 16].get(index as usize) else {
            return;
        };
        if !(0..DECKS as i32).contains(&deck) {
            return;
        }
        let armed = armed && s.get_page() == 1;
        p.configure_sampler(deck as usize, armed, beats, rec, play);
        if (s.get_record_index(), s.get_record_q(), s.get_play_q()) != (index, rec, play) {
            settings::save(|v| {
                v["producer_record_index"] = serde_json::json!(index);
                v["producer_record_q"] = serde_json::json!(rec);
                v["producer_play_q"] = serde_json::json!(play);
            });
        }
        s.set_record_deck(deck);
        s.set_armed(armed);
        s.set_record_index(index);
        s.set_record_q(rec);
        s.set_play_q(play);
    });
    connect!(on_action, |state, _s, p, k, a| {
        p.loop_action(k as usize, a as u8);
    });
    connect!(on_length, |state, s, p, bars| {
        p.set_bars(bars as u8);
        s.set_bars(bars);
    });
    connect!(on_set_level, |state, _s, p, k, v| {
        if k == 11 {
            p.pitch(2. * v - 1.);
        } else {
            p.level(k as usize, v);
        }
    });
    connect!(on_clock, |state, s, p, bpm, follow, click| {
        let tempo = bpm.clamp(45, 240);
        s.set_tempo(tempo);
        s.set_follow(follow);
        s.set_click(click);
        p.set_clock(tempo as u32, follow, click);
    });
    connect!(on_click_output, |state, s, p, cue| {
        // Changing the destination is explicit. Losing a headphone route
        // never sends the click to the audience.
        p.set_click_cue(cue);
        s.set_click_cue(cue);
    });
    connect!(on_velocity, |state, s, p, fixed| {
        p.set_fixed_velocity(fixed);
        s.set_fixed_velocity(fixed);
        settings::save(|v| v["producer_fixed_velocity"] = serde_json::json!(fixed));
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
        state.touches.set(0);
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
    connect!(on_stem, |state, _s, p, k| {
        if !(0..=2 * DECKS as i32).contains(&k) {
            return;
        }
        p.set_source(k as u8);
        if k > 0 {
            // Use the same per-track mode, readiness and download handling
            // as touch and MIDI requests, including the default Fast path.
            state.prepare[(k as usize - 1) / 2].set_bool(true);
        }
        state.refresh();
    });
    connect!(on_capture, |state, s, p, d, beats, slot| {
        let mut grab = state.grab.borrow_mut();
        if slot == 0 && grab.is_none() && !s.get_busy() {
            state.bank.borrow_mut().cancel();
            s.set_busy(true);
            s.set_status("Sampling…".into());
            *grab = Some(producer_sample::capture(
                &state.engine,
                d as usize,
                beats as u8,
            ));
        }
    });
    let saved = settings::load();
    let fixed = saved["producer_fixed_velocity"].as_bool().unwrap_or(false);
    p.set_fixed_velocity(fixed);
    s.set_fixed_velocity(fixed);
    p.set_click_cue(true);
    s.set_click_cue(true);
    s.set_show_keys(saved["producer_keys"].as_bool().unwrap_or(false));
    s.set_fx(saved["producer_fx"].as_bool().unwrap_or(true));
    s.set_record_index(
        saved["producer_record_index"]
            .as_u64()
            .filter(|n| *n <= 5)
            .unwrap_or(3) as i32,
    );
    s.set_record_q(saved["producer_record_q"].as_bool().unwrap_or(true));
    s.set_play_q(saved["producer_play_q"].as_bool().unwrap_or(false));
    let page = saved["producer_page"]
        .as_u64()
        .filter(|n| *n <= 3)
        .unwrap_or(0) as i32;
    s.set_page(page);
    if page == 3 {
        panel.choose(w, 2);
    }
    if saved["producer_mode"].as_bool() == Some(true) {
        panel.enable(true);
    }
}
