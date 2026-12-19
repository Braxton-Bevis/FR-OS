//! Standalone performance MIDI. No DAW handshake, device writes, allocations
//! or disk reads in the input path. Channels in the protocol are zero based.

const GRID: usize = 8;
// Keep legacy Learn slots 0..=8 stable across upgrades. FX targets follow Grid.
pub const MOD: usize = 9;
pub const PITCH: usize = 12;
pub const TARGETS: usize = PITCH + 1;
const FX: [usize; 8] = [PITCH, MOD, 5, 6, 10, 11, 4, 7];
pub type Assignments = [u16; TARGETS];

#[derive(Debug, PartialEq)]
pub enum Action {
    NoteOn(u8, u8),
    NoteOff(u8),
    Pad(u8, u8),
    Sustain(bool),
    Bend(f32),
    Level(usize, f32),
    Grid(u8),
    Loop(usize, u8),
    Run(usize, bool),
}

/// The looper's action 1 toggles on the next boundary. A second Play or
/// Stop must not reverse a queued choice or arm a recording on an empty slot.
pub fn needs_toggle(state: u8, queued: u8, play: bool) -> bool {
    match state {
        1..=4 => play == (queued == 2), // armed, recording, playing or overdubbing
        5 => play == (queued == 0),     // stopped, possibly queued to launch
        _ => false,
    }
}

// Driver names include "Launchkey MK2 49", "Launchkey 49 MK3 MIDI",
// "Launchkey [MK3] MIDI" and a Windows MIDIIN2 secondary interface.
// Normalize only for identification. Keep the full port name for Learn.
fn compact(name: &str) -> String {
    name.chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

/// Only primary Launchkey MIDI ports should be picked automatically. A
/// manually selected keyboard must also pass these filters.
pub fn eligible(name: &str) -> bool {
    let name = compact(name);
    ![
        "daw",
        "midiin2",
        "incontrol",
        "ddj",
        "ns6",
        "xdj",
        "djm",
        "xone",
    ]
    .iter()
    .any(|part| name.contains(part))
        && !name.ends_with("midi2")
        && !name.ends_with("port2")
        && !name.ends_with("portb")
}

pub fn launchkey(name: &str) -> bool {
    compact(name).contains("launchkey")
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Model {
    Other,
    Launchkey,
    Mk2,
    Mk3,
}

impl Model {
    fn of(name: &str) -> Self {
        let name = compact(name);
        if !name.contains("launchkey") {
            Self::Other
        } else if name.contains("mini") || name.contains("mk4") || name.contains("mkiv") {
            Self::Launchkey
        } else if name.contains("mk3") || name.contains("mkiii") {
            Self::Mk3
        } else if name.contains("mk2")
            || name.contains("mkii")
            || name.contains("launchkey49")
            || name.contains("launchkey61")
        {
            Self::Mk2
        } else {
            Self::Launchkey
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Pickup {
    control: u16,
    previous: u8,
}

impl Pickup {
    // A knob and a fader can both move the same parameter. Don't count
    // switching between them as crossing the on-screen value.
    fn matches(&mut self, control: u16, value: u8, current: f32) -> bool {
        let target = (current * 127.).round() as u8;
        let hit = value.abs_diff(target) <= 2
            || self.control == control
                && (self.previous.min(value)..=self.previous.max(value)).contains(&target);
        *self = Self {
            control,
            previous: value,
        };
        hit
    }
}

pub struct Mapping {
    model: Model,
    // A keyboard and its chord mode can hold the same note simultaneously.
    held: [u16; 128],
    pedals: u16,
    bent: bool,
    buttons: u32,
    slot: usize,
    pub slot_hint: Option<usize>,
    pickup: [Pickup; TARGETS],
    pub waiting: Option<(usize, u8, u8)>,
    pub learning: Option<usize>,
    // 1 + channel * 128 + CC. Zero means the standard assignment.
    pub assignments: Assignments,
    other: Assignments,
    fx: bool,
    modulated: bool,
    pub changed: bool,
}

impl Mapping {
    pub fn new(port: &str, assignments: Assignments) -> Self {
        Self {
            model: Model::of(port),
            held: [0; 128],
            pedals: 0,
            bent: false,
            buttons: 0,
            slot: 0,
            slot_hint: None,
            pickup: [Pickup::default(); TARGETS],
            waiting: None,
            learning: None,
            assignments,
            other: Assignments::default(),
            fx: false,
            modulated: false,
            changed: false,
        }
    }

    pub fn banks(&self) -> [Assignments; 2] {
        if self.fx {
            [self.other, self.assignments]
        } else {
            [self.assignments, self.other]
        }
    }

    pub fn set_bank(&mut self, fx: bool) {
        if self.fx == fx {
            return;
        }
        std::mem::swap(&mut self.assignments, &mut self.other);
        self.fx = fx;
        self.pickup = [Pickup::default(); TARGETS];
        self.waiting = None;
        self.learning = None;
    }

    pub fn reset_bank(&mut self) {
        self.assignments = Assignments::default();
        self.pickup = [Pickup::default(); TARGETS];
        self.waiting = None;
        self.learning = None;
        self.changed = true;
    }

    pub fn learn(&mut self, index: usize) {
        self.learning = (index < TARGETS && self.learning != Some(index)).then_some(index);
        self.waiting = None;
    }

    /// Release only the keyboard's live notes. A device disconnect or an
    /// All Notes Off message must never erase a take or stop playing loops.
    pub fn release(&mut self, mut send: impl FnMut(Action)) {
        if self.pedals != 0 {
            send(Action::Sustain(false));
        }
        if self.bent {
            send(Action::Bend(0.));
        }
        for (key, channels) in self.held.iter().enumerate() {
            if *channels != 0 {
                send(Action::NoteOff(key as u8));
            }
        }
        if self.modulated {
            send(Action::Level(8, 0.));
        }
        self.pedals = 0;
        self.bent = false;
        self.modulated = false;
        self.held.fill(0);
        self.buttons = 0;
        self.slot_hint = None;
        self.learning = None;
        self.waiting = None;
        self.pickup = [Pickup::default(); TARGETS];
    }

    // Only a rising edge can start a recording. Keep distinct edge bits
    // for each of the three fader-button ranges and the transport row.
    fn press(&mut self, index: u8, value: u8) -> bool {
        let bit = 1u32 << index;
        if value == 0 {
            self.buttons &= !bit;
            false
        } else if self.buttons & bit == 0 && self.learning.is_none() {
            self.buttons |= bit;
            true
        } else {
            false
        }
    }

    fn select(&mut self, slot: usize) {
        self.slot = slot;
        self.slot_hint = Some(slot);
        self.waiting = None;
    }

    // MK2 basic mode and MK3 standalone use different transport orders,
    // channels and even opposite TRACK arrow numbers. Never control DJ decks.
    fn transport(
        &mut self,
        channel: u8,
        key: u8,
        value: u8,
        send: &mut impl FnMut(Action),
    ) -> bool {
        let button = match (self.model, channel, key) {
            (Model::Mk2, 0, 103) | (Model::Mk3, 15, 102) => 0,
            (Model::Mk2, 0, 102) | (Model::Mk3, 15, 103) => 1,
            (Model::Mk2, 0, 115) | (Model::Mk3, 15, 115) => 2,
            (Model::Mk2, 0, 114) | (Model::Mk3, 15, 116) => 3,
            (Model::Mk2, 0, 117) | (Model::Mk3, 15, 117) => 4,
            (Model::Mk2, 0, 116) | (Model::Mk3, 15, 118) => 5,
            _ => return false,
        };
        if matches!(value, 0 | 127) && self.press(24 + button, value) {
            match button {
                0 => self.select((self.slot + 3) % 4),
                1 => self.select((self.slot + 1) % 4),
                2 | 3 => send(Action::Run(self.slot, button == 2)),
                4 => send(Action::Loop(self.slot, 0)),
                _ => send(Action::Loop(self.slot, 1)),
            }
        }
        true
    }

    pub fn input(
        &mut self,
        [status, key, value]: [u8; 3],
        level: impl Fn(usize) -> f32,
        mut send: impl FnMut(Action),
    ) {
        if key > 127 || value > 127 {
            return;
        }
        let channel = status & 15;
        let bit: u16 = 1 << channel;
        let kind = status & 0xf0;
        if kind == 0xb0 && self.transport(channel, key, value, &mut send) {
            return;
        }
        match kind {
            // Launchkey Drum mode, first bank. Pads are one-shots and a
            // pad release must never release the same pitch played on keys.
            0x80 | 0x90 if channel == 9 && (36..=51).contains(&key) => {
                if kind == 0x90 && value > 0 {
                    send(Action::Pad(key - 36, value));
                }
            }
            0x90 if value != 0 => {
                self.held[key as usize] |= bit;
                send(Action::NoteOn(key, value));
            }
            0x80 | 0x90 => {
                let held = &mut self.held[key as usize];
                if *held & bit != 0 {
                    *held &= !bit;
                    if *held == 0 {
                        send(Action::NoteOff(key));
                    }
                }
            }
            0xe0 => {
                let raw = i32::from(value) * 128 + i32::from(key) - 8192;
                self.bent = raw != 0;
                send(Action::Bend(
                    raw as f32 / if raw < 0 { 8192. } else { 8191. },
                ));
            }
            0xb0 if key == 64 => {
                let old = self.pedals;
                if value >= 64 {
                    self.pedals |= bit;
                } else {
                    self.pedals &= !bit;
                }
                if (old == 0) != (self.pedals == 0) {
                    send(Action::Sustain(self.pedals != 0));
                }
            }
            0xb0 if matches!(key, 120 | 123) => self.release(send),
            0xb0 if key == 121 => {
                self.bent = false;
                self.pedals = 0;
                if self.modulated {
                    send(Action::Level(8, 0.));
                    self.modulated = false;
                }
                send(Action::Sustain(false));
                send(Action::Bend(0.));
            }
            // Optional momentary buttons in a Custom bank. Rising edges
            // only. Clearing a take is deliberately a touch-only action.
            0xb0 if channel == 0
                && ((80..=87).contains(&key)
                    || self.model != Model::Other && (11..=18).contains(&key)
                    || self.model == Model::Mk2 && (51..=58).contains(&key)) =>
            {
                // Novation's example fader buttons use 11..18. Require
                // momentary 127/0 so a partial expression CC doesn't arm.
                let (index, offset) = if key >= 80 {
                    (key - 80, 0)
                } else if key >= 51 && matches!(value, 0 | 127) {
                    (key - 51, 16)
                } else if matches!(value, 0 | 127) {
                    (key - 11, 8)
                } else {
                    return;
                };
                if self.press(index + offset, value) {
                    self.select(usize::from(index % 4));
                    send(Action::Loop(self.slot, index / 4));
                }
            }
            // Channel 16 carries Launchkey standalone DAW buttons. Bank
            // select, channel mode and special pedal CCs aren't knobs.
            0xb0 if channel != 15 && !matches!(key, 0 | 32 | 64..=69 | 120..=127) => {
                let control = 1 + u16::from(channel) * 128 + u16::from(key);
                if let Some(i) = self.learning.take() {
                    for id in &mut self.assignments {
                        if *id == control {
                            *id = 0;
                        }
                    }
                    self.assignments[i] = control;
                    self.changed = true;
                    self.pickup[i] = Pickup {
                        control,
                        previous: value,
                    };
                    if i != GRID {
                        self.waiting = Some((i, value, (level(i) * 127.).round() as u8));
                    }
                    return;
                }
                let learned = self.assignments.iter().position(|id| *id == control);
                let standard = match (channel, key) {
                    (_, 1) => Some(MOD),
                    (0, 21..=28) if self.fx => Some(FX[usize::from(key - 21)]),
                    (0, 21..=28) => Some(usize::from(key - 21)),
                    (0, 7) if self.model == Model::Mk2 => Some(7),
                    (0, 48) if self.model == Model::Mk2 => Some(GRID),
                    (0, 41..=48) => Some(usize::from(key - 41)),
                    // The ninth Launchkey slider is the rightmost fader.
                    (0, 71..=77) if self.model != Model::Other => Some(usize::from(key - 71)),
                    (0, 78) if self.model != Model::Other => Some(GRID),
                    (0, 79) if self.model != Model::Other => Some(7),
                    (0, 88) => Some(GRID),
                    _ => None,
                };
                if let Some(i) = learned.or_else(|| standard.filter(|&i| self.assignments[i] == 0))
                {
                    if i == GRID {
                        self.waiting = None;
                        send(Action::Grid((u16::from(value) * 6 / 128) as u8));
                    } else if (i == MOD && key == 1)
                        || self.pickup[i].matches(control, value, level(i))
                    {
                        self.waiting = None;
                        if i == PITCH {
                            let delta = f32::from(value) - 64.;
                            self.bent = delta != 0.;
                            send(Action::Bend(delta / if value < 64 { 64. } else { 63. }));
                        } else {
                            if i == MOD {
                                self.modulated = value != 0;
                            }
                            send(Action::Level(
                                if i > GRID { i - 1 } else { i },
                                f32::from(value) / 127.,
                            ));
                        }
                    } else {
                        self.waiting = Some((i, value, (level(i) * 127.).round() as u8));
                    }
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fresh() -> Mapping {
        Mapping::new("generic", Assignments::default())
    }

    fn send(map: &mut Mapping, message: [u8; 3]) -> Vec<Action> {
        let mut events = vec![];
        map.input(
            message,
            |i| {
                assert!(i != GRID && i < TARGETS);
                0.5
            },
            |e| events.push(e),
        );
        events
    }

    #[test]
    fn only_primary_launchkey_ports_auto_connect() {
        for port in [
            "Launchkey Mini MK3 MIDI",
            "Launchkey 49 MK3",
            "Launchkey Mini 37 MK4 MIDI",
            "Launchkey 61 MK4 MIDI",
        ] {
            assert!(eligible(port) && launchkey(port));
        }
        for port in [
            "Launchkey MK4 DAW",
            "MIDIIN2 (Launchkey MIDI)",
            "Launchkey MK3 MIDI 2",
            "DDJ-FLX10",
            "Numark NS6II",
        ] {
            assert!(!eligible(port));
        }
        assert!(eligible("MIDI 25 Keys") && !launchkey("MIDI 25 Keys"));
    }

    #[test]
    fn drum_bank_is_velocity_sensitive_and_separate_from_the_keys() {
        let mut m = fresh();
        for i in 0..16 {
            let note = i + 36;
            assert_eq!(send(&mut m, [0x90, note, 30]), [Action::NoteOn(note, 30)]);
            assert_eq!(send(&mut m, [0x99, note, i + 1]), [Action::Pad(i, i + 1)]);
            assert!(send(&mut m, [0x99, note, 0]).is_empty());
            assert!(send(&mut m, [0x89, note, 100]).is_empty());
            assert_eq!(send(&mut m, [0x90, note, 0]), [Action::NoteOff(note)]);
        }
        assert_eq!(send(&mut m, [0x99, 52, 1]), [Action::NoteOn(52, 1)]);
    }

    #[test]
    fn overlapping_keyboard_and_chord_channels_release_once() {
        let mut m = fresh();
        send(&mut m, [0x90, 60, 80]);
        send(&mut m, [0x92, 60, 111]);
        assert!(send(&mut m, [0x90, 60, 0]).is_empty());
        assert_eq!(send(&mut m, [0x82, 60, 40]), [Action::NoteOff(60)]);
        assert!(send(&mut m, [0x82, 60, 40]).is_empty());
    }

    #[test]
    fn bend_and_sustain_reset_on_disconnect_without_stopping_loops() {
        let mut m = fresh();
        assert_eq!(send(&mut m, [0xe0, 0, 0]), [Action::Bend(-1.)]);
        assert_eq!(send(&mut m, [0xe0, 0, 64]), [Action::Bend(0.)]);
        assert_eq!(send(&mut m, [0xe0, 127, 127]), [Action::Bend(1.)]);
        assert_eq!(send(&mut m, [0xb0, 64, 64]), [Action::Sustain(true)]);
        assert_eq!(send(&mut m, [0xb0, 64, 63]), [Action::Sustain(false)]);
        send(&mut m, [0xb0, 64, 127]);
        send(&mut m, [0x90, 60, 40]);
        let mut events = vec![];
        m.release(|e| events.push(e));
        assert_eq!(
            events,
            [
                Action::Sustain(false),
                Action::Bend(0.),
                Action::NoteOff(60)
            ]
        );
        assert!(send(&mut m, [0xb0, 123, 0]).is_empty());
    }

    #[test]
    fn bank_buttons_only_trigger_on_the_first_press() {
        let mut m = fresh();
        for i in 0..8 {
            let down = [0xb0, 80 + i, 127];
            assert_eq!(
                send(&mut m, down),
                [Action::Loop(usize::from(i % 4), i / 4)]
            );
            assert!(send(&mut m, down).is_empty());
            assert!(send(&mut m, [0xb0, 80 + i, 0]).is_empty());
            assert_eq!(send(&mut m, down).len(), 1);
        }
        assert!(send(&mut m, [0xb0, 89, 127]).is_empty());
    }

    #[test]
    fn faders_and_knobs_must_reach_current_level_before_takeover() {
        let mut m = fresh();
        for i in 0..8 {
            assert!(send(&mut m, [0xb0, 21 + i, 5]).is_empty());
            assert!(send(&mut m, [0xb0, 41 + i, 120]).is_empty());
            assert_eq!(
                send(&mut m, [0xb0, 41 + i, 30]),
                [Action::Level(usize::from(i), 30. / 127.)]
            );
            assert_eq!(
                send(&mut m, [0xb0, 21 + i, 64]),
                [Action::Level(usize::from(i), 64. / 127.)]
            );
        }
    }

    #[test]
    fn learn_ignores_reserved_messages_and_assigns_only_one_level_per_channel_cc() {
        let mut m = fresh();
        m.learn(3);
        for msg in [
            [0xbf, 117, 127],
            [0x90, 255, 255],
            [0xb0, 64, 127],
            [0xb0, 80, 127],
        ] {
            send(&mut m, msg);
            assert_eq!(m.learning, Some(3));
        }
        assert!(send(&mut m, [0xb2, 74, 100]).is_empty());
        assert!(m.changed && m.learning.is_none());
        assert!(send(&mut m, [0xb1, 74, 64]).is_empty());
        assert!(send(&mut m, [0xb0, 24, 64]).is_empty());
        assert_eq!(send(&mut m, [0xb2, 74, 0]), [Action::Level(3, 0.)]);
        m.learn(5);
        send(&mut m, [0xb2, 74, 0]);
        let mut restored = Mapping::new("generic", m.assignments);
        assert_eq!(
            send(&mut restored, [0xb2, 74, 64]),
            [Action::Level(5, 64. / 127.)]
        );
        m.learn(3);
        m.learn(3);
        assert_eq!(m.learning, None);
    }

    #[test]
    fn launchkey_mk3_and_mk4_custom_fader_bank_is_scoped_to_launchkeys() {
        let mut m = Mapping::new("Launchkey", Assignments::default());
        for i in 0..7 {
            assert_eq!(
                send(&mut m, [0xb0, 71 + i, 64]),
                [Action::Level(usize::from(i), 64. / 127.)]
            );
        }
        assert_eq!(send(&mut m, [0xb0, 78, 127]), [Action::Grid(5)]);
        assert_eq!(send(&mut m, [0xb0, 79, 64]), [Action::Level(7, 64. / 127.)]);
        assert_eq!(send(&mut m, [0xb0, 11, 127]), [Action::Loop(0, 0)]);
        assert_eq!(send(&mut m, [0xb0, 18, 127]), [Action::Loop(3, 1)]);
        assert!(send(&mut m, [0xbf, 74, 64]).is_empty());
        assert!(send(&mut fresh(), [0xb0, 11, 127]).is_empty());
        assert!(send(&mut fresh(), [0xb0, 74, 64]).is_empty());
    }

    #[test]
    fn grid_has_six_positions_and_supports_learn() {
        let mut m = fresh();
        for (i, v) in [0, 22, 43, 64, 86, 127].into_iter().enumerate() {
            assert_eq!(send(&mut m, [0xb0, 88, v]), [Action::Grid(i as u8)]);
        }
        m.learn(GRID);
        assert!(send(&mut m, [0xb3, 15, 63]).is_empty());
        assert!(send(&mut m, [0xb0, 88, 127]).is_empty());
        assert_eq!(send(&mut m, [0xb3, 15, 127]), [Action::Grid(5)]);
    }

    #[test]
    fn wheel_is_immediate_but_knobs_use_pickup_and_fx_faders_still_mix() {
        let mut m = Mapping::new("Launchkey", Assignments::default());
        assert_eq!(send(&mut m, [0xb0, 1, 127]), [Action::Level(8, 1.)]);
        m.set_bank(true);
        assert!(send(&mut m, [0xb0, 21, 2]).is_empty());
        assert_eq!(send(&mut m, [0xb0, 21, 64]), [Action::Bend(0.)]);
        assert_eq!(send(&mut m, [0xb0, 21, 127]), [Action::Bend(1.)]);
        for (cc, index) in [
            (22, 8),
            (23, 5),
            (24, 6),
            (25, 9),
            (26, 10),
            (27, 4),
            (28, 7),
            (71, 0),
        ] {
            assert_eq!(
                send(&mut m, [0xb0, cc, 64]),
                [Action::Level(index, 64. / 127.)]
            );
        }
        let mut out = vec![];
        m.release(|e| out.push(e));
        assert_eq!(out, [Action::Bend(0.), Action::Level(8, 0.)]);
        assert_eq!(send(&mut m, [0xb0, 21, 64]), [Action::Bend(0.)]);
    }
    #[test]
    fn learn_banks_are_independent_and_switch_does_not_release_notes() {
        let mut m = fresh();
        m.learn(2);
        send(&mut m, [0xb0, 90, 64]);
        send(&mut m, [0x90, 60, 100]);
        m.set_bank(true);
        assert!(send(&mut m, [0xb0, 90, 64]).is_empty());
        m.learn(10);
        send(&mut m, [0xb0, 90, 64]);
        assert_eq!(send(&mut m, [0xb0, 90, 64]), [Action::Level(9, 64. / 127.)]);
        assert_eq!(m.banks()[1][10], 91);
        m.reset_bank();
        assert!(send(&mut m, [0xb0, 90, 64]).is_empty());
        m.set_bank(false);
        assert_eq!(send(&mut m, [0xb0, 90, 64]), [Action::Level(2, 64. / 127.)]);
        assert_eq!(send(&mut m, [0x80, 60, 0]), [Action::NoteOff(60)]);
    }
}

#[cfg(test)]
mod launchkey_49_tests {
    use super::*;

    fn play(mapping: &mut Mapping, msg: [u8; 3]) -> Vec<Action> {
        let mut events = vec![];
        mapping.input(msg, |_| 0.5, |action| events.push(action));
        events
    }

    #[test]
    fn windows_and_ios_launchkey_primary_interfaces_are_distinct_from_remote_ports() {
        for (port, model) in [
            ("Launchkey 49 MK2 MIDI", Model::Mk2),
            ("Launchkey [MKII] 49 MIDI", Model::Mk2),
            ("Launchkey 49", Model::Mk2),
            ("Launchkey MK3 49 MIDI", Model::Mk3),
            ("Launchkey [MK3] MIDI", Model::Mk3),
            ("Launchkey 49 MK3 MIDI In", Model::Mk3),
            ("Launchkey 49 MK4 MIDI", Model::Launchkey),
            ("Launchkey Mini MK3", Model::Launchkey),
        ] {
            assert!(eligible(port) && launchkey(port), "{port}");
            assert!(Model::of(port) == model, "{port}");
        }
        for port in [
            "Launchkey MK2 49 InControl",
            "Launchkey 49 In Control",
            "Launchkey MK3 49 DAW",
            "MIDIIN2 (Launchkey MK3 49)",
            "MIDI IN 2 (Launchkey 49)",
            "Launchkey 49 Port B",
            "Launchkey 49 Port 2",
            "Launchkey 49 MIDI 2",
        ] {
            assert!(!eligible(port), "{port}");
        }
    }

    #[test]
    fn mk2_and_mk3_basic_keys_drums_knobs_faders_and_loop_buttons() {
        for (port, slider, master, button) in [
            ("Launchkey MK2 49", 41, 7, 51),
            ("Launchkey MK3 49 MIDI", 71, 79, 11),
        ] {
            let mut m = Mapping::new(port, Assignments::default());
            for key in 36..=84 {
                assert_eq!(play(&mut m, [0x90, key, 88]), [Action::NoteOn(key, 88)]);
                if key <= 51 {
                    assert_eq!(play(&mut m, [0x99, key, 77]), [Action::Pad(key - 36, 77)]);
                    assert!(play(&mut m, [0x99, key, 0]).is_empty());
                }
                assert_eq!(play(&mut m, [0x90, key, 0]), [Action::NoteOff(key)]);
            }
            for cc in 0..8u8 {
                assert_eq!(
                    play(&mut m, [0xb0, 21 + cc, 64]),
                    [Action::Level(cc as usize, 64. / 127.)]
                );
                let down = [0xb0, button + cc, 127];
                assert_eq!(
                    play(&mut m, down),
                    [Action::Loop((cc % 4) as usize, cc / 4)]
                );
                assert!(play(&mut m, down).is_empty());
                assert!(play(&mut m, [0xb0, button + cc, 0]).is_empty());
            }
            m.set_bank(true);
            assert_eq!(play(&mut m, [0xb0, 21, 64]), [Action::Bend(0.)]);
            for n in 0..7 {
                assert_eq!(
                    play(&mut m, [0xb0, slider + n, 64]),
                    [Action::Level(n as usize, 64. / 127.)]
                );
            }
            assert_eq!(play(&mut m, [0xb0, slider + 7, 127]), [Action::Grid(5)]);
            assert_eq!(
                play(&mut m, [0xb0, master, 64]),
                [Action::Level(7, 64. / 127.)]
            );
            assert_eq!(play(&mut m, [0xb0, 1, 127]), [Action::Level(8, 1.)]);
            assert_eq!(play(&mut m, [0xe0, 0, 0]), [Action::Bend(-1.)]);
            assert_eq!(play(&mut m, [0xb0, 64, 127]), [Action::Sustain(true)]);
        }
    }

    #[test]
    fn transport_is_loop_only_and_follows_the_selected_slot_and_model() {
        for (port, ch, left, right, stop, cycle) in [
            ("Launchkey 49 MK2", 0xb0, 103, 102, 114, 116),
            ("Launchkey 49 MK3", 0xbf, 102, 103, 116, 118),
        ] {
            let mut m = Mapping::new(port, Assignments::default());
            assert!(play(&mut m, [ch, left, 127]).is_empty());
            assert_eq!(m.slot_hint.take(), Some(3));
            for (cc, event) in [
                (115, Action::Run(3, true)),
                (stop, Action::Run(3, false)),
                (117, Action::Loop(3, 0)),
                (cycle, Action::Loop(3, 1)),
            ] {
                assert_eq!(play(&mut m, [ch, cc, 127]), [event]);
                assert!(play(&mut m, [ch, cc, 127]).is_empty());
                assert!(play(&mut m, [ch, cc, 0]).is_empty());
            }
            play(&mut m, [ch, right, 127]);
            assert_eq!(m.slot_hint, Some(0));
            assert!(play(&mut m, [ch ^ 15, 117, 127]).is_empty());
        }
        for name in [
            "DDJ-FLX10",
            "Generic",
            "Launchkey Mini MK3",
            "Launchkey MK4 49",
        ] {
            let mut m = Mapping::new(name, Assignments::default());
            for ch in [0xb0, 0xbf] {
                assert!(play(&mut m, [ch, 117, 127]).is_empty());
                assert!(play(&mut m, [ch, 51, 127]).is_empty());
            }
        }
        assert!(!needs_toggle(0, 0, true));
        assert!(!needs_toggle(0, 0, false));
        assert!(needs_toggle(1, 1, false));
        assert!(!needs_toggle(3, 0, true));
        assert!(needs_toggle(3, 0, false));
        assert!(!needs_toggle(3, 2, false));
        assert!(needs_toggle(5, 0, true));
        assert!(!needs_toggle(5, 1, true));
        assert!(needs_toggle(5, 1, false));
    }
}
