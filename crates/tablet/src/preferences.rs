//! Deck and mixer choices shared by the touch controls and MIDI mappings.
//! Settings are read and saved only on the app thread.
use crate::{deck_group, settings, ControlHandle, ControlRegistry, DECKS};
use serde_json::{json, Value};

const MIXER: &str = "[Mixer]";
const PROFILE: &str = "[Mixer Profile]";
const RANGES: [u64; 4] = [6, 10, 16, 100];

fn write(reg: &ControlRegistry, group: &str, key: &str, value: f64) {
    if let Some(handle) = reg.get(group, key) {
        handle.set(value);
    }
}

fn each_deck(reg: &ControlRegistry, key: &str, value: f64) {
    for d in 0..DECKS {
        write(reg, &deck_group(d), key, value);
    }
}

fn direction(inverted: bool) -> f64 {
    // Normal: moving down increases tempo, as on a Pioneer player.
    if inverted {
        1.0
    } else {
        -1.0
    }
}

/// Called once, before loading music or starting the controller mappings.
/// Initialize the controls directly, including when no audio route is open.
pub fn restore(reg: &ControlRegistry) {
    restore_from(reg, &settings::load());
}

pub fn set_load_faded(reg: &ControlRegistry, on: bool) {
    reg.free("[Controls]", "AllowLoadWithFaderDown")
        .set_bool(on);
    settings::save(|v| v["load_with_fader_down"] = json!(on));
}

fn restore_from(reg: &ControlRegistry, v: &Value) {
    reg.free("[Controls]", "AllowLoadWithFaderDown")
        .set_bool(v["load_with_fader_down"].as_bool().unwrap_or(true));
    let enabled = v["crossfader_enabled"].as_bool().unwrap_or(true);
    let reverse = v["crossfader_reverse"].as_bool().unwrap_or(false);
    let curve = v["crossfader_curve"]
        .as_u64()
        .filter(|&c| c < 3)
        .unwrap_or(0);
    let inverted = v["tempo_inverted"].as_bool().unwrap_or(false);
    let range = v["tempo_range"]
        .as_u64()
        .filter(|r| RANGES.contains(r))
        .unwrap_or(10);

    write(reg, MIXER, "crossfader_enabled", enabled as u8 as f64);
    write(reg, PROFILE, "xFaderReverse", reverse as u8 as f64);
    write(reg, PROFILE, "xFaderShape", curve as f64);
    each_deck(reg, "rate_dir", direction(inverted));
    each_deck(reg, "rateRange", range as f64 / 100.);
    for d in 0..DECKS {
        let enabled = v["master_tempo"][d].as_bool().unwrap_or(true);
        write(reg, &deck_group(d), "keylock", enabled as u8 as f64);
    }
}

/// The hardware and the on-screen picker both set loaded_effect. Persist
/// the selection by name, never the live enable state or knob positions.
pub struct DeckEffects {
    slots: Vec<ControlHandle>,
    last: Vec<usize>,
}

impl DeckEffects {
    pub fn new(reg: &ControlRegistry) -> Self {
        Self::restore(reg, &settings::load())
    }

    fn restore(reg: &ControlRegistry, config: &Value) -> Self {
        use opendj_engine::{effect_group, AVAILABLE_EFFECTS, EFFECTS_PER_UNIT};
        let mut slots = Vec::new();
        for deck in 0..DECKS {
            for slot in 0..EFFECTS_PER_UNIT {
                let group = effect_group(deck, slot);
                let handle = reg.get(&group, "loaded_effect").expect("FX slot");
                let name = config["deck_effects"][slots.len()].as_str();
                // A pre-11 save snapshots untouched defaults on every deck.
                // Replace those defaults once, preserving other custom choices.
                let old = config["deck_fx_version"].as_u64().unwrap_or_default() < 11;
                let name = match (slot, name) {
                    (0, Some("Sweep" | "Echo")) | (1, Some("Echo")) if old => None,
                    _ => name,
                };
                let choice = match name {
                    Some("") => Some(0),
                    _ => name
                        .and_then(|n| AVAILABLE_EFFECTS.iter().position(|s| *s == n))
                        .map(|i| i + 1),
                };
                let default = match slot {
                    0 => Some(6), // Phaser
                    1 => Some(2), // Reverb
                    _ => None,
                };
                if let Some(id) = choice.or(default) {
                    handle.set(id as f64);
                    match opendj_engine::effect_name(id as f64) {
                        "Phaser" if slot == 0 => {
                            write(reg, &group, "beats", 16.);
                            write(reg, &group, "meta", 0.35);
                        }
                        "Reverb" if slot == 1 => write(reg, &group, "meta", 0.3),
                        "Sweep" => write(reg, &group, "meta", 0.5),
                        _ => (),
                    }
                }
                slots.push(handle);
            }
        }
        let last = slots.iter().map(|s| s.get() as usize).collect();
        Self { slots, last }
    }

    fn changed(&mut self) -> Option<Vec<&'static str>> {
        let mut changed = false;
        for (slot, last) in self.slots.iter().zip(&mut self.last) {
            let id = slot.get() as usize;
            if id != *last {
                *last = id;
                changed = true;
            }
        }
        changed.then(|| {
            self.last
                .iter()
                .map(|&id| opendj_engine::effect_name(id as f64))
                .collect()
        })
    }

    pub fn keep(&mut self) {
        if let Some(choices) = self.changed() {
            settings::save(|v| {
                v["deck_effects"] = json!(choices);
                v["deck_fx_version"] = json!(11);
            });
        }
    }
}

/// Track the actual four controls, including manual changes from controller
/// mappings. Restoring the defaults every load would undo the DJ's choices.
pub struct MasterTempo {
    locks: [ControlHandle; DECKS],
    last: [bool; DECKS],
}

impl MasterTempo {
    pub fn new(reg: &ControlRegistry) -> Self {
        let locks =
            std::array::from_fn(|d| reg.get(&deck_group(d), "keylock").expect("deck keylock"));
        let last = locks.each_ref().map(ControlHandle::get_bool);
        Self { locks, last }
    }

    fn changed(&mut self) -> Option<[bool; DECKS]> {
        let now = self.locks.each_ref().map(ControlHandle::get_bool);
        if now == self.last {
            return None;
        }
        self.last = now;
        Some(now)
    }

    pub fn keep(&mut self) {
        if let Some(now) = self.changed() {
            settings::save(|v| v["master_tempo"] = json!(now));
        }
    }
}

/// Bypass the manual fader without overwriting its live position.
pub fn set_crossfader_enabled(reg: &ControlRegistry, on: bool) {
    write(reg, MIXER, "crossfader_enabled", on as u8 as f64);
    settings::save(|v| v["crossfader_enabled"] = json!(on));
}

pub fn set_crossfader_reverse(reg: &ControlRegistry, on: bool) {
    write(reg, PROFILE, "xFaderReverse", on as u8 as f64);
    settings::save(|v| v["crossfader_reverse"] = json!(on));
}

/// Smooth, linear, scratch.
pub fn set_crossfader_curve(reg: &ControlRegistry, index: i32) {
    if (0..=2).contains(&index) {
        write(reg, PROFILE, "xFaderShape", f64::from(index));
        settings::save(|v| v["crossfader_curve"] = json!(index));
    }
}

/// Live changes move the fader at a buffer boundary to keep the same tempo.
pub fn set_tempo_inverted(reg: &ControlRegistry, on: bool) {
    each_deck(reg, "rate_dir_set", direction(on));
    settings::save(|v| v["tempo_inverted"] = json!(on));
}

pub fn set_tempo_range(reg: &ControlRegistry, index: i32) {
    if let Some(&percent) = RANGES.get(index as usize) {
        each_deck(reg, "rate_range_set", percent as f64 / 100.);
        settings::save(|v| v["tempo_range"] = json!(percent));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn house_defaults_survive_the_first_audio_buffer_and_saved_slots_win() {
        let reg = ControlRegistry::new();
        let (mut engine, _input) = opendj_engine::engine::Engine::new(&reg, 48_000.);
        let mut choices = DeckEffects::restore(&reg, &json!({}));
        engine.process(&mut [0.; 1024], 2);
        for d in 0..DECKS {
            for (slot, name) in ["Phaser", "Reverb", "Gate"].iter().enumerate() {
                let group = opendj_engine::effect_group(d, slot);
                assert_eq!(
                    opendj_engine::effect_name(reg.get(&group, "loaded_effect").unwrap().get()),
                    *name
                );
                assert!(!reg.get(&group, "enabled").unwrap().get_bool());
            }
            let slot = opendj_engine::effect_group(d, 0);
            assert_eq!(reg.get(&slot, "beats").unwrap().get(), 16.);
            assert_eq!(reg.get(&slot, "meta").unwrap().get(), 0.35);
        }
        assert!(choices.changed().is_none());
        choices.slots[0].set(39.);
        choices.slots[1].set(0.);
        let saved = choices.changed().unwrap();
        let after =
            DeckEffects::restore(&reg, &json!({"deck_effects":saved, "deck_fx_version": 11}));
        assert_eq!(after.last[0..3], [39, 0, 7]);
        assert_eq!(
            reg.get(&opendj_engine::effect_group(0, 0), "meta")
                .unwrap()
                .get(),
            0.5
        );
        let old = DeckEffects::restore(
            &reg,
            &json!({"deck_effects":["Sweep","Echo","Gate","Filter","Reverb","Gate"]}),
        );
        assert_eq!(old.last[..6], [6, 2, 7, 3, 2, 7]);
    }

    #[test]
    fn faded_load_defaults_on_and_remembers_off() {
        let reg = ControlRegistry::new();
        let setting = reg.free("[Controls]", "AllowLoadWithFaderDown");
        restore_from(&reg, &json!({}));
        assert!(setting.get_bool());
        restore_from(&reg, &json!({"load_with_fader_down":false}));
        assert!(!setting.get_bool());
    }

    #[test]
    fn restore_handles_existing_and_invalid_settings_and_preserves_the_fader() {
        let reg = ControlRegistry::new();
        let _engine = opendj_engine::engine::Engine::new(&reg, 48_000.);
        let get = |group: &str, key: &str| reg.get(group, key).unwrap().get();
        write(&reg, "[Master]", "crossfader", -0.5);
        restore_from(
            &reg,
            &json!({
                "crossfader_enabled": false,
                "crossfader_reverse": true,
                "crossfader_curve": 2,
                "tempo_inverted": true,
                "tempo_range": 16
            }),
        );
        assert_eq!(get(MIXER, "crossfader_enabled"), 0.);
        assert_eq!(get(PROFILE, "xFaderReverse"), 1.);
        assert_eq!(get(PROFILE, "xFaderShape"), 2.);
        for d in 0..DECKS {
            assert_eq!(get(&deck_group(d), "rate_dir"), 1.);
            assert_eq!(get(&deck_group(d), "rateRange"), 0.16);
        }
        restore_from(&reg, &json!({"crossfader_curve": 3, "tempo_range": 0}));
        assert_eq!(get(MIXER, "crossfader_enabled"), 1.);
        assert_eq!(get("[Master]", "crossfader"), -0.5);
        assert_eq!(get(PROFILE, "xFaderReverse"), 0.);
        assert_eq!(get(PROFILE, "xFaderShape"), 0.);
        for d in 0..DECKS {
            assert_eq!(get(&deck_group(d), "rate_dir"), -1.);
            assert_eq!(get(&deck_group(d), "rateRange"), 0.10);
        }
    }

    #[test]
    fn master_tempo_defaults_on_but_remembers_independent_deck_changes() {
        let reg = ControlRegistry::new();
        let _engine = opendj_engine::engine::Engine::new(&reg, 48_000.);
        restore_from(&reg, &json!({}));
        let mut watch = MasterTempo::new(&reg);
        assert_eq!(watch.last, [true; DECKS]);
        assert_eq!(watch.changed(), None);
        reg.get("[Channel3]", "keylock").unwrap().toggle();
        let saved = watch.changed().unwrap();
        assert_eq!(saved, [true, true, false, true]);
        assert_eq!(watch.changed(), None);
        each_deck(&reg, "keylock", 0.);
        restore_from(&reg, &json!({"master_tempo": saved}));
        assert_eq!(MasterTempo::new(&reg).last, saved);
    }

    #[test]
    fn inverting_all_four_decks_mirrors_fader_motion_and_preserves_speed() {
        let reg = ControlRegistry::new();
        let (mut engine, _input) = opendj_engine::engine::Engine::new(&reg, 48_000.);
        restore_from(&reg, &json!({}));
        each_deck(&reg, "rate", 0.5);
        engine.process(&mut [0.; 128], 2);
        for d in 0..DECKS {
            assert_eq!(reg.get(&deck_group(d), "speed").unwrap().get(), 0.95);
        }
        each_deck(&reg, "rate_dir_set", direction(true));
        each_deck(&reg, "rate_range_set", 0.16);
        engine.process(&mut [0.; 128], 2);
        for d in 0..DECKS {
            let group = deck_group(d);
            assert_eq!(reg.get(&group, "speed").unwrap().get(), 0.95);
            let fader = reg.get(&group, "rate").unwrap();
            assert_eq!(fader.get(), -0.3125);
            fader.set_parameter(1.);
        }
        engine.process(&mut [0.; 128], 2);
        for d in 0..DECKS {
            assert_eq!(reg.get(&deck_group(d), "speed").unwrap().get(), 1.16);
        }
    }
}
