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

    let ch = |key| reg.get("[Channel1]", key).unwrap();
    press(&mut map, 0x90, 0x02);
    assert!(ch("sync_enabled").get_bool());
    map.receive(&[0x90, 0x20, 127]);
    for (note, column) in [(0x13, 15.), (0x12, 2.), (0x1e, 20.), (0x14, 1.)] {
        press(&mut map, 0x9f, note);
        assert_eq!(reg.free("[Library]", "sort_column_toggle").get(), column);
    }
    press(&mut map, 0x90, 0x03);
    assert!(!ch("sync_enabled").get_bool());
    let before = ch("quantize").get_bool();
    press(&mut map, 0x94, 0x04);
    assert_ne!(ch("quantize").get_bool(), before);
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
    press(&mut map, 0x94, 0x17);
    run();
    assert_eq!(ch("loop_enabled"), 1.);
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
    press(&mut map, 0x94, 0x1c);
    run();
    assert_eq!(ch("hotcue_9_enabled"), 0.);
    map.shutdown();
    assert!(map.errors().is_empty(), "{:?}", map.errors());
}
