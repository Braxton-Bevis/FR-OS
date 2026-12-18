//! Replay mapping messages through QuickJS and a real registry. No MIDI or
//! audio device is opened. See docs/ns6ii-ipad.md for the hardware checks.
use super::{controller_files, DeckControls, Layers};
use opendj_control::ControlRegistry;
use opendj_controllers::{match_mapping, Controller, Mapping};
use opendj_engine::{
    engine::{Command, Engine},
    synth,
};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

const FILE: &str = "Numark NS6II.opendj-mapping";

fn path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../res/controllers")
        .join(FILE)
}

fn press(map: &mut Controller, status: u8, note: u8) {
    map.receive(&[status, note, 127]);
    map.receive(&[status - 0x10, note, 0]);
}

fn controller(reg: &Arc<ControlRegistry>) -> Controller {
    let map =
        Controller::new("Numark NS6II", Mapping::load(&path()).unwrap(), reg.clone()).unwrap();
    assert!(map.errors().is_empty(), "{:?}", map.errors());
    map
}

#[test]
fn tablet_mapping_and_port_aliases() {
    let files: Vec<_> = controller_files().collect();
    for file in [
        FILE,
        "Numark-NS6II-scripts.js",
        "devices/Numark NS6II.opendj-device",
        "lodash.mixxx.js",
        "common-controller-scripts.js",
        "midi-components-0.0.js",
    ] {
        assert!(files.contains(&file), "Missing {file}");
    }
    let mappings = vec![("Numark NS6II".to_owned(), path())];
    for name in [
        "NS6II",
        "Numark NS6II MIDI 1",
        "Numark NS6 II",
        "NS6MK2",
        "NS62",
    ] {
        assert_eq!(
            match_mapping(name, &mappings),
            Some(path().as_path()),
            "{name}"
        );
    }
    assert!(match_mapping("Numark NS6", &mappings).is_none());
}

#[test]
fn deck_layers_transport_library_and_displays() {
    let reg = ControlRegistry::new();
    let _engine = Engine::new(&reg, 48000.);
    let decks: [_; 4] = std::array::from_fn(|d| DeckControls::new(&reg, d));
    let layers = Layers::new(&reg);
    let view = reg.toggle("[Master]", "maximize_library");
    let mut map = controller(&reg);
    for d in 0..4u8 {
        map.receive(&[0x90 + d, 0x08, 127]);
        assert_eq!(layers.visible()[usize::from(d % 2)], usize::from(d));
        press(&mut map, 0x90 + d, 0x00);
        press(&mut map, 0x9f, 0x02 + d);
    }
    assert!(decks
        .iter()
        .all(|deck| deck.play.get_bool() && deck.load.get_bool()));
    map.receive(&[0xbf, 0x00, 1]);
    map.receive(&[0xbf, 0x00, 1]);
    assert_eq!(reg.free("[Library]", "MoveVertical").get(), 2.);
    press(&mut map, 0x9f, 0x1b);
    assert_eq!(reg.free("[Library]", "AutoDjAddBottom").get(), 1.);

    press(&mut map, 0x9f, 0x0e);
    assert!(view.get_bool());
    press(&mut map, 0x9f, 0x0e);
    assert!(!view.get_bool());

    let ch = |key| reg.get("[Channel1]", key).unwrap();
    map.take_output();
    press(&mut map, 0x90, 0x02);
    assert!(ch("sync_enabled").get_bool());
    assert!(map.take_output().contains(&vec![0x90, 0x02, 127]));
    // Plain SYNC must turn off immediately, even with a nonzero release
    // velocity, without issuing another one-shot match to the engine.
    let before_off = ch("beatsync").version();
    map.receive(&[0x90, 0x02, 127]);
    assert!(!ch("sync_enabled").get_bool());
    assert!(map.take_output().contains(&vec![0x90, 0x02, 0]));
    map.receive(&[0x80, 0x02, 64]);
    assert!(!ch("sync_enabled").get_bool());
    assert_eq!(ch("beatsync").version(), before_off);
    press(&mut map, 0x90, 0x02);
    assert!(ch("sync_enabled").get_bool());
    assert!(map.take_output().contains(&vec![0x90, 0x02, 127]));
    map.receive(&[0x90, 0x20, 127]);
    for (note, column) in [(0x13, 15.), (0x12, 2.), (0x1e, 20.), (0x14, 1.)] {
        press(&mut map, 0x9f, note);
        assert_eq!(reg.free("[Library]", "sort_column_toggle").get(), column);
    }
    press(&mut map, 0x90, 0x03);
    assert!(!ch("sync_enabled").get_bool());
    assert!(map.take_output().contains(&vec![0x90, 0x02, 0]));
    press(&mut map, 0x90, 0x03);
    assert!(
        !ch("sync_enabled").get_bool(),
        "Shift + SYNC always disables"
    );
    let before = ch("quantize").get_bool();
    press(&mut map, 0x94, 0x04);
    assert!(ch("slip_enabled").get_bool());
    assert_eq!(ch("quantize").get_bool(), before);
    map.receive(&[0x94, 0x04, 127]);
    map.poll(Instant::now() + Duration::from_millis(600));
    map.receive(&[0x84, 0x04, 0]);
    assert_ne!(ch("quantize").get_bool(), before);
    assert!(ch("slip_enabled").get_bool());
    ch("rateRange").set(0.1);
    press(&mut map, 0x90, 0x2b);
    assert_eq!(ch("rate_range_set").get(), 0.16);
    map.receive(&[0x80, 0x20, 0]);
    map.take_output();
    ch("duration").set(200.);
    ch("bpm").set(128.);
    ch("playposition").set(0.25);
    let start = Instant::now();
    for i in 0..20 {
        map.poll(start + Duration::from_millis(i));
    }
    let out = map.take_output();
    for kind in [1, 3, 4] {
        assert!(
            out.iter()
                .any(|msg| msg.starts_with(&[0xf0, 0, 0x20, 0x7f, 1, kind])
                    && msg.ends_with(&[0xf7])),
            "SysEx field {kind}"
        );
    }
    map.shutdown();
    assert!(map.errors().is_empty(), "{:?}", map.errors());
}

#[test]
fn slip_requests_stems_and_toggles_the_same_deck_while_preparing() {
    let reg = ControlRegistry::new();
    let _engine = Engine::new(&reg, 48_000.);
    reg.free("[Master]", "tablet_stems").set_bool(true);
    for deck in 1..=4 {
        for key in [
            "stem_slip",
            "stem_busy",
            "stem_original",
            "prepare_stems",
            "stem_mode",
        ] {
            reg.free(&format!("[Channel{deck}]"), key);
        }
    }
    let mut map = controller(&reg);
    let left = |key| reg.get("[Channel1]", key).unwrap();
    let event = left("stem_slip");
    press(&mut map, 0x90, 0x1f);
    assert!(super::take(&event) > 0.);
    assert!(super::take(&left("prepare_stems")) > 0.);
    assert!(!left("stem_original").get_bool());
    left("stem_busy").set_bool(true);
    for expected in [true, false] {
        press(&mut map, 0x90, 0x1f);
        assert!(super::take(&event) > 0.);
        assert_eq!(left("stem_original").get_bool(), expected);
        assert!(!left("prepare_stems").get_bool());
    }
    assert!(!reg.get("[Channel2]", "stem_slip").unwrap().get_bool());
    map.shutdown();
    assert!(map.errors().is_empty(), "{:?}", map.errors());
}

#[test]
fn direct_stems_with_independent_touch_effects_and_waveform_toggle() {
    let reg = ControlRegistry::new();
    let _engine = Engine::new(&reg, 48_000.);
    reg.free("[Master]", "tablet_stems").set_bool(true);
    let ready = reg.free("[Channel1]", "stem_ready");
    reg.free("[Channel1]", "stem_busy");
    reg.free("[Channel1]", "stem_mode");
    reg.free("[Channel1]", "stem_slip");
    let original = reg.free("[Channel1]", "stem_original");
    let prepare = reg.free("[Channel1]", "prepare_stems");
    let mut map = controller(&reg);
    let muted = |n| {
        reg.get(&format!("[Channel1_Stem{n}]"), "mute")
            .unwrap()
            .get_bool()
    };
    press(&mut map, 0x98, 0);
    assert!(prepare.get_bool());
    press(&mut map, 0x98, 0x00);
    assert!(!muted(1) && !muted(2) && !muted(5));
    // Allocating the five internal bands doesn't make them playable.
    reg.get("[Channel1]", "stem_count").unwrap().set(5.);
    map.poll(Instant::now());
    press(&mut map, 0x98, 0x00);
    assert!(!muted(1) && !muted(2) && !muted(5));
    ready.set_bool(true);
    map.take_output();
    map.poll(Instant::now());
    assert!(map.take_output().contains(&vec![0x98, 0x00, 127]));
    press(&mut map, 0x98, 0);
    assert!(muted(1) && muted(2) && muted(5));
    assert!(!muted(3) && !muted(4));
    press(&mut map, 0x98, 1);
    assert!(muted(3) && !muted(4));
    press(&mut map, 0x98, 2);
    assert!((1..=5).all(muted));
    press(&mut map, 0x98, 4);
    assert!((1..=5).all(|n| !muted(n)));
    // From TAP's full mix, FX2 alone must leave both drum bands, bass and
    // vocals at unity. The previous sequence pressed FX1 before FX2.
    press(&mut map, 0x98, 1);
    for n in 1..=5 {
        assert_eq!(muted(n), n == 3, "FX2 changed the wrong stem {n}");
        let level = reg.get(&format!("[Channel1_Stem{n}]"), "volume").unwrap();
        assert_eq!(level.get(), 1.);
    }
    press(&mut map, 0x98, 1);
    assert!((1..=5).all(|n| !muted(n)));
    press(&mut map, 0x98, 2);
    let fx = reg
        .get("[EffectRack1_EffectUnit1_Effect1]", "enabled")
        .unwrap();
    press(&mut map, 0x90, 0x1f);
    assert!(original.get_bool());
    map.receive(&[0x9f, 0x59, 64]);
    map.receive(&[0x98, 0x20, 127]);
    assert!(fx.get_bool());
    press(&mut map, 0x98, 0x00);
    assert!(muted(1) && muted(4) && fx.get_bool());
    map.receive(&[0x88, 0x20, 64]);
    assert!(!fx.get_bool());
    press(&mut map, 0x90, 0x1f);
    assert!(!original.get_bool());
    assert!(muted(1) && muted(4));
    map.shutdown();
    assert!(map.errors().is_empty(), "{:?}", map.errors());
}

#[test]
fn mixer_touch_fx_and_hold_release() {
    let reg = ControlRegistry::new();
    let _engine = Engine::new(&reg, 48000.);
    let mut map = controller(&reg);
    let read = |group, key| reg.get(group, key).unwrap().get();
    press(&mut map, 0x90, 0x1b);
    assert_eq!(read("[Channel1]", "pfl"), 1.);
    map.receive(&[0x91, 0x1b, 127]);
    assert_eq!(read("[Channel1]", "pfl"), 0.);
    map.receive(&[0x90, 0x1b, 127]);
    assert_eq!(read("[Channel1]", "pfl"), 1.);
    assert_eq!(read("[Channel2]", "pfl"), 1.);
    for (value, shape) in [(0, 0.), (64, 1.), (127, 2.)] {
        map.receive(&[0xbf, 9, value]);
        assert_eq!(read("[Mixer Profile]", "xFaderShape"), shape);
    }
    map.receive(&[0x9f, 0x59, 127]);
    map.receive(&[0x90, 0x17, 127]);
    let kill = || read("[EqualizerRack1_[Channel1]_Effect1]", "button_parameter3");
    assert_eq!(kill(), 1.);
    map.receive(&[0x80, 0x17, 0]);
    assert_eq!(kill(), 0.);
    map.receive(&[0x9f, 0x5a, 64]);
    map.receive(&[0xb0, 0x1a, 127]);
    assert_eq!(read("[Channel1]", "beatlooproll_0.0625_activate"), 1.);
    map.receive(&[0x9f, 0x5a, 0]);
    assert_eq!(read("[Channel1]", "beatlooproll_0.0625_activate"), 0.);
    press(&mut map, 0x94, 0x10);
    press(&mut map, 0x94, 0x10);
    map.receive(&[0x94, 0x14, 127]);
    assert_eq!(read("[Channel1]", "beatlooproll_0.5_activate"), 1.);
    map.receive(&[0x84, 0x14, 0]);
    assert_eq!(read("[Channel1]", "beatlooproll_0.5_activate"), 0.);
    map.shutdown();
    assert!(map.errors().is_empty(), "{:?}", map.errors());
}

#[test]
fn slicer_and_saved_loops_reach_the_audio_engine() {
    let reg = ControlRegistry::new();
    let (mut engine, mut input) = Engine::new(&reg, 48_000.);
    let mut map = controller(&reg);
    let mut track = (*synth::sample_library()[0]).clone();
    track.duration = 12.;
    track.bpm = 120.;
    track.first_beat = 0.;
    track.audio = Some(Arc::new(synth::render_with(120., 0., 12., 42)));
    assert!(input
        .send(Command::Load {
            deck: 0,
            track: Arc::new(track)
        })
        .is_ok());
    let mut run = || {
        let mut buffer = [0f32; 1024];
        engine.process(&mut buffer, 2);
        assert!(buffer.iter().all(|v| v.is_finite()));
    };
    let ch = |key| reg.get("[Channel1]", key).unwrap().get();
    run();
    press(&mut map, 0x90, 0);
    run();
    press(&mut map, 0x94, 9);
    run();
    assert_eq!(ch("slicer_enabled"), 1.);
    assert_eq!(ch("slicer_loop"), 0.);
    map.receive(&[0x94, 0x15, 127]);
    run();
    assert_eq!(ch("slicer_2_activate"), 1.);
    press(&mut map, 0x94, 9);
    run();
    assert_eq!(ch("slicer_loop"), 1.);
    assert_eq!(ch("slicer_2_activate"), 0.);
    press(&mut map, 0x94, 0x10);
    run();
    assert_eq!(ch("slicer_enabled"), 0.);
    map.take_output();
    press(&mut map, 0x94, 0x1a);
    run();
    assert_eq!(ch("loop_enabled"), 1.);
    map.poll(Instant::now());
    assert!(map.take_output().contains(&vec![0x94, 0x1a, 12]));
    let length = ch("loop_end_position") - ch("loop_start_position");
    assert!(
        (length - 2.).abs() < 1e-6,
        "4 beats at 120 BPM, got {length}"
    );
    press(&mut map, 0x94, 0x0e);
    press(&mut map, 0x94, 0x14);
    run();
    assert_eq!(ch("hotcue_9_enabled"), 1.);
    assert!(ch("hotcue_9_endposition") > ch("hotcue_9_position"));
    map.poll(Instant::now());
    assert!(map.take_output().contains(&vec![0x94, 0x14, 12]));
    press(&mut map, 0x94, 0x1c);
    run();
    assert_eq!(ch("hotcue_9_enabled"), 0.);
    for (note, beats) in [(0x1b, 8.), (0x22, 16.), (0x23, 32.), (0x1a, 4.)] {
        map.take_output();
        press(&mut map, 0x94, note);
        run();
        assert_eq!(ch("loop_enabled"), 1.);
        assert_eq!(ch("beatloop_size"), beats);
        map.poll(Instant::now());
        assert!(map.take_output().contains(&vec![0x94, note, 12]));
    }
    map.shutdown();
    assert!(map.errors().is_empty(), "{:?}", map.errors());
}

#[test]
fn strip_seeks_when_paused_and_glides_during_synced_playback() {
    let reg = ControlRegistry::new();
    let (mut engine, mut input) = Engine::new(&reg, 48_000.);
    reg.get("[Master]", "sync_relock").unwrap().set_bool(true);
    let mut map = controller(&reg);
    let mut track = (*synth::sample_library()[0]).clone();
    track.duration = 12.;
    track.bpm = 120.;
    track.first_beat = 0.;
    track.audio = Some(Arc::new(synth::render_with(120., 0., 12., 42)));
    assert!(input
        .send(Command::Load {
            deck: 0,
            track: Arc::new(track)
        })
        .is_ok());
    let mut run = || {
        let mut buffer = [0f32; 1024];
        engine.process(&mut buffer, 2);
        assert!(buffer.iter().all(|v| v.is_finite()));
    };
    let ch = |key| reg.get("[Channel1]", key).unwrap().get();
    run();
    map.receive(&[0xb0, 0x2b, 32]);
    map.receive(&[0xb0, 0x4b, 0]);
    run();
    assert_eq!(ch("play"), 0.);
    assert_eq!(ch("scrub_enable"), 0.);
    assert!((ch("playposition") - 0.25).abs() < 0.001);
    press(&mut map, 0x90, 0x00);
    press(&mut map, 0x90, 0x02);
    run();
    map.receive(&[0xb0, 0x2b, 64]);
    map.receive(&[0xb0, 0x4b, 0]);
    run();
    assert_eq!(ch("scrub_enable"), 1.);
    assert_eq!(ch("scrub_position"), 0.5);
    assert_eq!(ch("sync_enabled"), 1.);
    map.poll(Instant::now() + Duration::from_millis(200));
    assert_eq!(ch("scrub_enable"), 0.);
    assert_eq!(ch("playposition"), 0.5);
    for _ in 0..20 {
        run();
    }
    assert!(
        (0.5..0.53).contains(&ch("playposition")),
        "position {}, playing {}, sync {}, speed {}",
        ch("playposition"),
        ch("play"),
        ch("sync_enabled"),
        ch("speed")
    );
    assert_eq!(ch("sync_enabled"), 1.);
    assert_eq!(ch("play"), 1.);
    map.shutdown();
    assert!(map.errors().is_empty(), "{:?}", map.errors());
}
