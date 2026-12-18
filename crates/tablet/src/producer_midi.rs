//! Producer Mode subscribes to the controller manager's existing keyboard
//! inputs only while enabled. Mapped DJ controllers keep their own path.

mod map;

use self::map::{Action, Assignments, Mapping};
use crate::settings;
use opendj_controllers::Controllers;
use opendj_engine::producer::Producer;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub struct Keyboard {
    producer: Producer,
    controllers: Rc<Option<Controllers>>,
    enabled: bool,
    state: RefCell<State>,
}

#[derive(Default)]
struct State {
    // None picks a Launchkey. Other devices require an explicit choice.
    manual: Option<String>,
    active: Option<(String, Arc<Mutex<Mapping>>)>,
    last_scan: Option<Instant>,
    available: Vec<String>,
    hint: Option<(Instant, String)>,
}

fn send(producer: &Producer, action: Action) {
    match action {
        Action::NoteOn(key, velocity) => producer.note_on(key, velocity),
        Action::NoteOff(key) => producer.note_off(key),
        Action::Pad(key, velocity) => producer.pad(key, velocity),
        Action::Bend(amount) => producer.pitch(amount),
        Action::Sustain(on) => producer.sustain(on),
        Action::Level(index, value) => producer.level(index, value),
        Action::Grid(index) => producer.set_grid(index),
        Action::Loop(slot, action) => producer.loop_action(slot, action),
    }
}

impl Keyboard {
    pub fn new(producer: Producer, controllers: Rc<Option<Controllers>>) -> Self {
        Self {
            producer,
            controllers,
            enabled: false,
            state: RefCell::default(),
        }
    }

    pub fn set_enabled(&mut self, on: bool) {
        if on == self.enabled {
            return;
        }
        self.enabled = on;
        if let Some(controllers) = &*self.controllers {
            let mut state = self.state.borrow_mut();
            if on {
                state.refresh(controllers, &self.producer, false);
            } else {
                state.disconnect(controllers, &self.producer);
            }
        }
    }

    pub fn next_port(&mut self) {
        if self.enabled {
            if let Some(controllers) = &*self.controllers {
                self.state
                    .borrow_mut()
                    .refresh(controllers, &self.producer, true);
            }
        }
    }

    pub fn learn(&mut self, index: usize) {
        if let Some((_, mapping)) = &self.state.borrow().active {
            mapping.lock().unwrap().learn(index);
        }
    }

    /// Called from the UI update, never from audio or MIDI. Device scans
    /// happen on the manager thread. This only checks its cached names.
    pub fn status(&self) -> String {
        let Some(controllers) = &*self.controllers else {
            return "MIDI unavailable".into();
        };
        if !self.enabled {
            return "MIDI off".into();
        }
        let mut state = self.state.borrow_mut();
        if state
            .last_scan
            .is_none_or(|t| t.elapsed() >= Duration::from_millis(300))
        {
            state.refresh(controllers, &self.producer, false);
            state.save();
        }
        if let Some((port, mapping)) = &state.active {
            const NAMES: [&str; 9] = [
                "Loop 1", "Loop 2", "Loop 3", "Loop 4", "Live", "Tone", "Release", "Master", "Grid",
            ];
            let (learning, waiting) = {
                let mut map = mapping.lock().unwrap();
                (map.learning, map.waiting.take())
            };
            if let Some(index) = learning {
                return format!("{} · move knob", NAMES[index]);
            }
            let port = port.clone();
            if let Some((index, position, target)) = waiting {
                let direction = if position < target { "↑" } else { "↓" };
                let percent = (f32::from(target) * 100. / 127.).round();
                state.hint = Some((
                    Instant::now(),
                    format!("{} · {direction} {percent}%", NAMES[index]),
                ));
            }
            if let Some((time, hint)) = &state.hint {
                if time.elapsed() < Duration::from_millis(1200) {
                    return hint.clone();
                }
            }
            return port;
        }
        if state.manual.is_some() {
            "MIDI disconnected · tap".into()
        } else if state.available.is_empty() {
            "Connect MIDI".into()
        } else {
            "MIDI · tap to select".into()
        }
    }
}

impl Drop for Keyboard {
    fn drop(&mut self) {
        self.set_enabled(false);
    }
}

impl State {
    fn save(&self) {
        let Some((port, mapping)) = &self.active else {
            return;
        };
        let assignments = {
            let mut map = mapping.lock().unwrap();
            if !std::mem::take(&mut map.changed) {
                return;
            }
            map.assignments
        };
        // Never block MIDI on filesystem access. Keep different keyboards'
        // Learn assignments separate, even across app launches.
        settings::save(|v| {
            if !v["producer_midi"].is_object() {
                v["producer_midi"] = serde_json::json!({});
            }
            v["producer_midi"][port] = serde_json::json!(assignments);
        });
    }

    fn disconnect(&mut self, controllers: &Controllers, producer: &Producer) {
        if let Some((_, mapping)) = &self.active {
            controllers.set_keyboard_tap(None);
            mapping
                .lock()
                .unwrap()
                .release(|event| send(producer, event));
            self.save();
            self.active = None;
            self.hint = None;
        }
    }

    fn refresh(&mut self, controllers: &Controllers, producer: &Producer, advance: bool) {
        self.last_scan = Some(Instant::now());
        self.available = controllers.keyboards();
        self.available.retain(|port| {
            map::eligible(port)
                && !opendj_controllers::is_system_port(port)
                && !opendj_controllers::routing::is_daw_port(port)
        });
        let auto = self.available.iter().find(|port| map::launchkey(port));
        if advance {
            let mut ports = self.available.iter().filter(|port| Some(*port) != auto);
            if let Some(current) = &self.manual {
                ports.find(|port| *port == current);
            }
            self.manual = ports.next().cloned();
        }
        let selected = self
            .manual
            .as_ref()
            .or(auto)
            .filter(|port| self.available.contains(port))
            .cloned();
        if self.active.as_ref().map(|(port, _)| port) == selected.as_ref() {
            return;
        }
        self.disconnect(controllers, producer);
        let Some(port) = selected else { return };
        let assignments: Assignments =
            serde_json::from_value(settings::load()["producer_midi"][&port].clone())
                .unwrap_or_default();
        let mapping = Arc::new(Mutex::new(Mapping::new(map::launchkey(&port), assignments)));
        self.active = Some((port.clone(), mapping.clone()));
        let producer = producer.clone();
        controllers.set_keyboard_tap(Some(Box::new(move |source, message| {
            if source != port {
                return;
            }
            let mut map = mapping.lock().unwrap();
            let emit = |event| send(&producer, event);
            match message {
                Some(data) => map.input(data, |i| producer.level_value(i), emit),
                None => map.release(emit),
            }
        })));
    }
}
