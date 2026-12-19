//! A transient readout of engine controls. The UI polls only version counters
//! until something moves, so touch and MIDI produce identical feedback.
use super::{AppWindow, DialValue, DECKS};
use opendj_control::{ControlHandle, ControlRegistry};
use opendj_engine::{
    color_fx_name, deck_group, effect_group, effect_name, eq_group, parameter_names,
    quick_effect_group, BEAT_FX_UNIT, EFFECTS_PER_UNIT, MAX_PARAMETERS,
};
use std::time::{Duration, Instant};

struct Watch {
    control: ControlHandle,
    version: u32,
    priority: u8,
    render: Box<dyn Fn(&ControlHandle) -> DialValue>,
}

fn dial(title: &str, caption: &str, value: String, level: f64, centered: bool) -> DialValue {
    DialValue {
        title: title.into(),
        caption: caption.into(),
        value: value.into(),
        amount: level.clamp(0., 1.) as f32,
        centered,
    }
}

pub struct Monitor {
    watches: Vec<Watch>,
    expires: Option<Instant>,
    since: Instant,
    last_direct: Option<Instant>,
}

impl Monitor {
    fn watch(
        &mut self,
        control: ControlHandle,
        priority: u8,
        render: impl Fn(&ControlHandle) -> DialValue + 'static,
    ) {
        self.watches.push(Watch {
            version: control.version(),
            control,
            priority,
            render: Box::new(render),
        });
    }

    pub fn new(reg: &ControlRegistry) -> Self {
        let mut m = Self {
            watches: Vec::new(),
            expires: None,
            since: Instant::now(),
            last_direct: None,
        };
        for deck in 0..DECKS {
            let caption = format!("DECK {}", deck + 1);
            for (group, key, title) in [
                (deck_group(deck), "pregain", "Trim"),
                (eq_group(deck), "parameter3", "High"),
                (eq_group(deck), "parameter2", "Mid"),
                (eq_group(deck), "parameter1", "Low"),
            ] {
                if let Some(c) = reg.get(&group, key) {
                    let caption = caption.clone();
                    m.watch(c, 2, move |c| {
                        let value = if c.get() > 0.0001 {
                            format!("{:+.1} dB", 20. * c.get().log10())
                        } else {
                            "KILL".into()
                        };
                        dial(title, &caption, value, c.get_parameter(), true)
                    });
                }
            }
            let color = quick_effect_group(deck);
            if let (Some(kind), Some(level)) = (
                reg.get(&color, "loaded_chain_preset"),
                reg.get(&color, "super1"),
            ) {
                for c in [kind.clone(), level.clone()] {
                    let (kind, level) = (kind.clone(), level.clone());
                    let label = format!("{caption}   COLOR FX");
                    m.watch(c, 3, move |_| {
                        let amount = level.get_parameter();
                        let name = color_fx_name(kind.get());
                        dial(
                            if name.is_empty() { "Color FX" } else { name },
                            &label,
                            if name.is_empty() {
                                "OFF".into()
                            } else {
                                format!("{:+.0}%", amount * 200. - 100.)
                            },
                            amount,
                            true,
                        )
                    });
                }
            }
            for slot in 0..EFFECTS_PER_UNIT {
                m.slot(reg, deck, slot, format!("{caption}   FX {}", slot + 1));
            }
        }
        m.slot(reg, BEAT_FX_UNIT, 0, "BEAT FX".into());
        if let Some(route) = reg.get(&opendj_engine::effect_unit_group(BEAT_FX_UNIT), "route") {
            m.watch(route, 6, |c| {
                let label = match c.get() as usize {
                    1 => "Deck 1",
                    2 => "Deck 2",
                    3 => "Deck 3",
                    4 => "Deck 4",
                    5 => "1 + 2",
                    6 => "Master",
                    _ => "Off",
                };
                dial("Beat FX", "CHANNEL", label.to_owned(), c.get() / 6., false)
            });
        }
        m
    }

    fn slot(&mut self, reg: &ControlRegistry, unit: usize, slot: usize, label: String) {
        let group = effect_group(unit, slot);
        let get = |key| reg.get(&group, key);
        let (Some(kind), Some(on), Some(level)) =
            (get("loaded_effect"), get("enabled"), get("meta"))
        else {
            return;
        };
        // Use the same name as the X-Pad when Echo has full cross-feedback.
        let display_name = {
            let kind = kind.clone();
            let stereo = get("parameter3");
            move || {
                let id = kind.get();
                if unit == BEAT_FX_UNIT
                    && id == 1.0
                    && stereo.as_ref().is_some_and(|c| c.get() >= 0.999)
                {
                    "Ping Pong"
                } else {
                    effect_name(id)
                }
            }
        };
        for i in 0..MAX_PARAMETERS {
            if let Some(c) = reg.get(&group, &format!("parameter{}", i + 1)) {
                let display_name = display_name.clone();
                let (kind, label) = (kind.clone(), label.clone());
                self.watch(c, 1, move |c| {
                    let Some(name) = parameter_names(kind.get()).get(i) else {
                        return DialValue::default();
                    };
                    let p = c.get_parameter();
                    dial(
                        name,
                        &format!("{}   {}", label, display_name()),
                        format!("{:.0}%", p * 100.),
                        p,
                        false,
                    )
                });
            }
        }
        if let Some(beats) = get("beats") {
            let display_name = display_name.clone();
            let label = label.clone();
            self.watch(beats, 2, move |c| {
                let beats = c.get().abs();
                if beats == 0. {
                    return DialValue::default();
                }
                dial(
                    display_name(),
                    &format!("{label}   BEATS"),
                    super::loop_label(beats),
                    (beats.log2() + 6.) / 12.,
                    false,
                )
            });
        }
        for (c, priority) in [(level.clone(), 3), (kind.clone(), 4), (on.clone(), 5)] {
            let display_name = display_name.clone();
            let (level, on, label) = (level.clone(), on.clone(), label.clone());
            self.watch(c, priority, move |_| {
                let p = level.get_parameter();
                let state = if on.get_bool() { "ON" } else { "OFF" };
                let name = display_name();
                let sweep = name == "Sweep";
                let value = match p {
                    _ if !sweep => format!("{:.0}%", p * 100.),
                    _ if p < 0.495 => format!("Gate {:.0}%", (0.5 - p) * 200.),
                    _ if p > 0.505 => format!("Band {:.0}%", (p - 0.5) * 200.),
                    _ => "Dry".into(),
                };
                dial(name, &format!("{label}   {state}"), value, p, sweep)
            });
        }
    }

    fn changed(&mut self, now: Instant) -> Option<DialValue> {
        let mut winner = None;
        let mut rank = 0;
        for w in &mut self.watches {
            let version = w.control.version();
            if w.version != version {
                w.version = version;
                if w.priority >= rank {
                    rank = w.priority;
                    winner = Some(w);
                }
            }
        }
        let w = winner?;
        // The engine mirrors a macro movement into its linked parameters
        // on the next audio block. Keep the original knob on screen.
        if rank < 3
            && self
                .last_direct
                .is_some_and(|t| now.duration_since(t) < Duration::from_millis(85))
        {
            return None;
        }
        if rank >= 3 {
            self.last_direct = Some(now);
        }
        let value = (w.render)(&w.control);
        (!value.title.is_empty()).then_some(value)
    }

    pub fn update(&mut self, window: &AppWindow, now: Instant) {
        if let Some(readout) = self.changed(now) {
            if now.duration_since(self.since) >= Duration::from_millis(600) {
                window.set_dial(readout);
                self.expires = Some(now + Duration::from_millis(1350));
            }
        } else if self.expires.is_some_and(|end| now >= end) {
            self.expires = None;
            window.set_dial(DialValue::default());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn live_fx_prefers_direct_controls_and_observes_independent_decks() {
        let reg = ControlRegistry::new();
        let _engine = opendj_engine::engine::Engine::new(&reg, 44100.);
        let mut m = Monitor::new(&reg);
        let now = Instant::now();
        assert!(m.changed(now).is_none());
        let group = effect_group(BEAT_FX_UNIT, 0);
        reg.get(&group, "meta").unwrap().set(0.72);
        reg.get(&group, "enabled").unwrap().set_bool(true);
        let v = m.changed(now).unwrap();
        assert_eq!(v.caption.as_str(), "BEAT FX   ON");
        assert_eq!(v.value.as_str(), "72%");
        assert!(m.changed(now).is_none());
        reg.get(&quick_effect_group(3), "super1")
            .unwrap()
            .set_parameter(0.25);
        let v = m.changed(now).unwrap();
        assert!(v.caption.starts_with("DECK 4"));
        assert!(v.centered);
    }
}
