//! Deck and mixer choices shared by the touch controls and MIDI mappings.
//! Settings are read and saved only on the app thread.
use crate::{deck_group, settings, ControlRegistry, DECKS};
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

fn restore_from(reg: &ControlRegistry, v: &Value) {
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
