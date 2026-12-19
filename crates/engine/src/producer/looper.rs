//! Four independent MIDI loops. A take is a single pass, including an overdub.
//! Each take has a full four-beat count-in. Note starts have an optional grid.
//! Storage is reserved at construction and retained across clears and resets.

use super::voices::{Voices, INSTRUMENTS, PADS};

const BAR: f64 = 4.0;
const EPS: f64 = 1e-8;
const SLOTS: usize = 4;
const TAKES: usize = 8;
const EVENTS: usize = 4096;
// Quantization scratch space is shared by all passes. Each note start
// initializes its entry before the matching key-up, even across a bar.
type Gates = [[(f64, f64, u16); 128]];
// A note and its release share a gate number unique within the slot.
const RELEASED: u16 = u16::MAX;
const _: () = assert!(EVENTS * TAKES <= RELEASED as usize);

const EMPTY: u8 = 0;
const ARMED: u8 = 1;
const RECORDING: u8 = 2;
const PLAYING: u8 = 3;
const OVERDUB: u8 = 4;
const STOPPED: u8 = 5;

#[derive(Clone, Copy)]
enum Event {
    Key(u8, u8, u8), // instrument, key, velocity (zero releases)
    Bend(f32),
    Sustain(bool),
}

struct Timed {
    at: f64,
    event: Event,
    order: u16,
    gate: u16,
}

struct Take {
    events: Vec<Timed>,
    origin: f64,
    grid: f64,
    cursor: usize,
    has_notes: bool,
    overflow: bool,
}

impl Take {
    fn new() -> Self {
        Self {
            events: Vec::with_capacity(EVENTS),
            origin: 0.,
            grid: 0.,
            cursor: 0,
            has_notes: false,
            overflow: false,
        }
    }

    fn push(&mut self, beat: f64, event: Event) {
        let at = beat - self.origin;
        // A wheel can send hundreds of messages a second. Retain the latest
        // value per 1/96 beat without moving a note attack or release.
        if let Some(last) = self.events.last_mut() {
            if matches!(event, Event::Bend(_))
                && matches!(last.event, Event::Bend(_))
                && at - last.at < 1. / 96.
            {
                last.event = event;
                return;
            }
        }
        if self.events.len() == EVENTS {
            // Never play an incomplete pass that could be missing note-offs.
            self.overflow = true;
            return;
        }
        self.has_notes |= matches!(event, Event::Key(_, _, 1..));
        self.events.push(Timed {
            at,
            event,
            order: self.events.len() as u16,
            gate: 0,
        });
    }

    fn start(&mut self, beat: f64, live: &Live, grid: f64) {
        self.events.clear();
        self.origin = beat;
        self.grid = grid;
        self.cursor = 0;
        self.has_notes = false;
        self.overflow = false;
        if live.bend != 0. {
            self.push(beat, Event::Bend(live.bend));
        }
        if live.pedal {
            self.push(beat, Event::Sustain(true));
        }
        // Carry a chord held across the downbeat, never replay a pad struck
        // during the count-in.
        for (instrument, key, velocity) in live.held() {
            self.push(beat, Event::Key(instrument, key, velocity));
        }
    }

    fn close(&mut self, beat: f64, span: f64, live: &Live, gates: &mut Gates) {
        // Release any notes that extend past the punch-out. Do this only
        // on playback of this take. The player's live keys stay untouched.
        for (instrument, key, _) in live.held() {
            self.push(beat, Event::Key(instrument, key, 0));
        }
        if live.pedal {
            self.push(beat, Event::Sustain(false));
        }
        if live.bend != 0. {
            self.push(beat, Event::Bend(0.));
        }
        if self.grid > 0. && self.has_notes && !self.overflow {
            self.quantize(span, gates);
        }
        self.origin += span;
    }

    fn quantize(&mut self, span: f64, held: &mut Gates) {
        // The keyboard and the carrier may share a pitch. Move each onset
        // and key-up together, independently for each instrument.
        for e in &mut self.events {
            let Event::Key(instrument, key, velocity) = e.event else {
                continue;
            };
            if velocity == 0 {
                let (start, snapped, gate) = held[instrument as usize][key as usize];
                e.gate = gate;
                e.at = (snapped + (e.at - start).max(1. / 96.)).min(span);
            } else {
                let nearest = (e.at / self.grid).round() * self.grid;
                let snapped = if nearest + EPS >= span { 0. } else { nearest };
                if instrument != PADS {
                    e.gate = e.order;
                    held[instrument as usize][key as usize] = (e.at, snapped, e.gate);
                }
                e.at = snapped;
            }
        }
        // No allocation. Keep MIDI order for simultaneous strikes or pedal
        // changes, including notes that snapped forward onto the downbeat.
        self.events
            .sort_unstable_by(|a, b| a.at.total_cmp(&b.at).then(a.order.cmp(&b.order)));
    }

    fn next(&self) -> f64 {
        self.origin + self.events[self.cursor].at
    }
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Pending {
    #[default]
    None,
    Capture,
    Play,
    Stop,
    Finish,
}

struct Live {
    keys: Box<[[u8; 128]]>,
    pedal: bool,
    bend: f32,
}

impl Live {
    fn new() -> Self {
        Self {
            keys: vec![[0; 128]; INSTRUMENTS].into_boxed_slice(),
            pedal: false,
            bend: 0.,
        }
    }

    fn clear(&mut self) {
        self.keys.fill([0; 128]);
        self.bend = 0.;
        self.pedal = false;
    }

    fn held(&self) -> impl Iterator<Item = (u8, u8, u8)> + '_ {
        self.keys.iter().enumerate().flat_map(|(instrument, keys)| {
            keys.iter().enumerate().filter_map(move |(key, &velocity)| {
                (velocity != 0).then_some((instrument as u8, key as u8, velocity))
            })
        })
    }
}

struct Slot {
    takes: [Take; TAKES],
    /// Completed takes. During capture the write pass is takes[count].
    count: usize,
    bars: u8,
    state: u8,
    pending: Pending,
    capture_at: f64,
    origin: f64,
    next_event: f64,
    overflow: bool,
    silence: bool,
    /// A previous layer or shifted key-off mustn't choke a newer retrigger.
    owner: Box<[[u16; 128]]>,
}

impl Slot {
    fn new() -> Self {
        Self {
            takes: std::array::from_fn(|_| Take::new()),
            count: 0,
            bars: 0,
            state: EMPTY,
            pending: Pending::None,
            capture_at: 0.,
            origin: 0.,
            next_event: f64::INFINITY,
            overflow: false,
            silence: false,
            owner: vec![[RELEASED; 128]; INSTRUMENTS].into_boxed_slice(),
        }
    }

    fn capturing(&self) -> bool {
        matches!(self.state, RECORDING | OVERDUB)
    }

    fn span(&self) -> f64 {
        self.bars as f64 * BAR
    }

    fn stop(&mut self) {
        self.pending = Pending::None;
        self.state = if self.count == 0 { EMPTY } else { STOPPED };
        self.silence = true;
        self.next_event = f64::INFINITY;
    }

    fn release(&mut self, lane: u8, voices: &mut Voices) {
        voices.stop(lane);
        self.owner.fill([RELEASED; 128]);
        self.silence = false;
    }

    fn cancel(&mut self) {
        self.pending = Pending::None;
        if self.state == ARMED {
            self.state = EMPTY;
        }
    }

    fn resume(&mut self, beat: f64) {
        let span = self.span();
        // An overdub can begin on any bar. Preserve its offset from the
        // original phrase and start at the corresponding event on re-launch.
        for take in &mut self.takes[..self.count] {
            let phase = (self.origin - take.origin).rem_euclid(span);
            take.origin = beat - phase;
            take.cursor = take.events.partition_point(|e| e.at < phase);
            if take.cursor == take.events.len() {
                take.origin += span;
                take.cursor = 0;
            }
        }
        self.origin = beat;
        self.state = PLAYING;
        self.next_event = beat;
    }

    fn on_beat(&mut self, beat: f64, live: &Live, handoff: bool, grid: f64, gates: &mut Gates) {
        if self.pending == Pending::Capture {
            if beat < self.capture_at {
                return;
            }
        } else if self.capturing() {
            // The new take's bar one can be on any deck beat. Count whole
            // bars from punch-in, even when finishing a long pass early.
            let elapsed = beat - self.takes[self.count].origin;
            if !handoff
                && elapsed < self.span()
                && (self.pending == Pending::None || elapsed.rem_euclid(BAR) != 0.)
            {
                return;
            }
        } else if beat.rem_euclid(BAR) != 0. {
            // Stop and relaunch still use the shared transport's bar line.
            return;
        }
        let pending = std::mem::take(&mut self.pending);
        if self.capturing() {
            let span = self.span();
            let take = &mut self.takes[self.count];
            take.close(beat, span, live, gates);
            self.overflow = take.overflow;
            if take.has_notes && !take.overflow {
                self.count += 1;
                self.next_event = self.next_event.min(take.next());
            }
            self.state = if self.count == 0 { EMPTY } else { PLAYING };
        }
        match pending {
            Pending::Capture => {
                if self.count == 0 {
                    self.origin = beat;
                    self.state = RECORDING;
                } else {
                    self.state = OVERDUB;
                }
                self.overflow = false;
                self.takes[self.count].start(beat, live, grid);
            }
            Pending::Play => self.resume(beat),
            Pending::Stop => self.stop(),
            Pending::None | Pending::Finish => {}
        }
    }

    fn play(&mut self, beat: f64, lane: u8, voices: &mut Voices) {
        if self.silence {
            self.release(lane, voices);
        }
        if beat + EPS < self.next_event {
            return;
        }
        self.next_event = f64::INFINITY;
        let span = self.span();
        // Bound even a malformed flood of simultaneous MIDI messages.
        // A backlog drains on subsequent samples, including its releases.
        let mut budget = 64;
        for (index, take) in self.takes[..self.count].iter_mut().enumerate() {
            while budget > 0 && take.next() <= beat + EPS {
                let hit = &take.events[take.cursor];
                match hit.event {
                    Event::Key(PADS, k, v) => voices.note(lane, PADS, k, v),
                    Event::Key(instr, k, v) => {
                        let owner = &mut self.owner[instr as usize][k as usize];
                        let gate = hit.gate * TAKES as u16 + index as u16;
                        if v != 0 || *owner == gate {
                            voices.note(lane, instr, k, v);
                            *owner = if v == 0 { RELEASED } else { gate };
                        }
                    }
                    Event::Bend(value) => voices.bend(lane, value),
                    Event::Sustain(on) => voices.sustain(lane, on),
                }
                take.cursor += 1;
                if take.cursor == take.events.len() {
                    take.cursor = 0;
                    take.origin += span;
                }
                budget -= 1;
            }
            self.next_event = self.next_event.min(take.next());
        }
    }
}

pub struct Looper {
    slots: [Slot; SLOTS],
    live: Live,
    gates: Box<Gates>,
    now: f64,
    next_beat: f64,
    following: bool,
    step: f64,
    tempo: f64,
    grid: f64,
}

impl Looper {
    /// Construct off the audio thread. All subsequent operations reuse storage.
    pub fn new() -> Self {
        Self {
            slots: std::array::from_fn(|_| Slot::new()),
            live: Live::new(),
            gates: vec![[(0., 0., 0); 128]; INSTRUMENTS].into_boxed_slice(),
            now: 0.,
            next_beat: 0.,
            following: false,
            step: 2. / 48_000.,
            tempo: 120.,
            grid: 0.,
        }
    }

    /// Latch the grid when a pass starts. Earlier takes keep their timing.
    pub fn set_grid(&mut self, index: u8) {
        self.grid = match index {
            1 => 1.,      // 1/4
            2 => 0.5,     // 1/8
            3 => 0.25,    // 1/16
            4 => 0.125,   // 1/32
            5 => 1. / 3., // 1/8 triplets
            _ => 0.,
        };
    }

    fn idle(&self) -> bool {
        self.slots
            .iter()
            .all(|s| matches!(s.state, EMPTY | STOPPED) && s.pending == Pending::None)
    }

    pub fn begin_block(&mut self, beat: Option<f64>, bpm: f64, rate: f32) {
        if bpm.is_finite() && bpm > 0. {
            self.tempo = bpm.clamp(20., 400.);
        }
        let rate = if rate.is_finite() && rate > 0. {
            rate
        } else {
            48_000.
        };
        self.step = self.tempo / 60. / rate as f64;
        let beat = beat.filter(|b| b.is_finite());
        self.following = beat.is_some();
        if let Some(target) = beat {
            if self.idle() {
                self.now = target.rem_euclid(BAR);
                self.next_beat = (self.now - EPS).ceil();
            } else {
                // Keep the clock monotonic over seeks, jogs, leader changes
                // and DJ beat loops. Follow the pulse without dropping notes
                // or rewinding an in-progress recording.
                let error = target - self.now;
                self.step *= 1. + (error - error.round()).clamp(-0.04, 0.04);
            }
        }
    }

    pub(super) fn beat_if_due(&mut self) {
        if self.now + EPS < self.next_beat {
            return;
        }
        let handoff = self
            .slots
            .iter()
            .any(|s| s.pending == Pending::Capture && self.next_beat >= s.capture_at);
        for slot in &mut self.slots {
            slot.on_beat(
                self.next_beat,
                &self.live,
                handoff,
                self.grid,
                &mut self.gates,
            );
        }
        self.next_beat += 1.;
    }

    /// Tick once before generating the sample on all four loop lanes.
    pub fn tick(&mut self, voices: &mut Voices) {
        self.beat_if_due();
        for (lane, slot) in self.slots.iter_mut().enumerate() {
            slot.play(self.now, lane as u8, voices);
        }
        self.now += self.step;
    }

    fn write(&mut self, event: Event) {
        if let Some(slot) = self.slots.iter_mut().find(|s| s.capturing()) {
            slot.takes[slot.count].push(self.now.max(slot.takes[slot.count].origin), event);
        }
    }

    /// Observe live input. The live lane monitors and resolves the original
    /// instrument for key-up, even if the player has since changed patches.
    pub fn input(&mut self, instrument: u8, key: u8, velocity: u8) {
        if instrument as usize >= INSTRUMENTS || key > 127 {
            return;
        }
        self.beat_if_due();
        if instrument == PADS {
            if velocity > 0 {
                self.write(Event::Key(PADS, key, velocity));
            }
            return;
        }
        let held = &mut self.live.keys[instrument as usize][key as usize];
        if std::mem::replace(held, velocity) != 0 {
            self.write(Event::Key(instrument, key, 0));
        }
        if velocity > 0 {
            self.write(Event::Key(instrument, key, velocity));
        }
    }

    pub fn input_sustain(&mut self, on: bool) {
        if self.live.pedal != on {
            self.beat_if_due();
            self.live.pedal = on;
            self.write(Event::Sustain(on));
        }
    }

    pub fn input_bend(&mut self, semitones: f32) {
        if semitones.is_finite() && self.live.bend != semitones {
            self.beat_if_due();
            self.live.bend = semitones;
            self.write(Event::Bend(semitones));
        }
    }

    /// 0 arm / overdub / resume, 1 start or stop, 2 undo, 3 clear.
    pub fn command(&mut self, slot: usize, action: u8, bars: u8, voices: &mut Voices) {
        let free_start = !self.following && self.idle();
        let Some(s) = self.slots.get_mut(slot) else {
            return;
        };
        if action == 3 {
            s.count = 0;
            s.overflow = false;
            s.stop();
            s.release(slot as u8, voices);
            return;
        }
        if action == 2 {
            if s.pending != Pending::None {
                s.cancel();
                return;
            }
            s.overflow = false;
            if s.capturing() {
                s.state = if s.count == 0 { EMPTY } else { PLAYING };
            } else if s.count > 0 {
                s.count -= 1;
                if s.count == 0 {
                    s.stop();
                }
                s.release(slot as u8, voices);
            }
            return;
        }
        if action > 1 {
            return;
        }
        let next = match (s.state, action) {
            (ARMED, _) => {
                s.cancel();
                return;
            }
            (EMPTY, 0) => {
                s.bars = match bars {
                    1 | 2 | 4 | 8 => bars,
                    _ => 1,
                };
                s.state = ARMED;
                Pending::Capture
            }
            (STOPPED, _) => Pending::Play,
            (PLAYING, 0) if s.count < TAKES => Pending::Capture,
            (RECORDING | OVERDUB, 0) => Pending::Finish,
            (PLAYING | RECORDING | OVERDUB, 1) => Pending::Stop,
            _ => return,
        };
        if s.pending == next {
            s.cancel();
            return;
        }
        s.pending = next;
        if next == Pending::Capture {
            // Free first take starts counting immediately. Otherwise stay
            // on the live pulse but never borrow a partial bar for count-in.
            if free_start {
                self.now = ((self.now - EPS) / BAR).ceil() * BAR;
                self.next_beat = self.now;
            }
            s.capture_at = (self.now - EPS).ceil() + BAR;
            // A replacement arm gets its own count-in. The previous take
            // keeps recording until its natural end or the new punch-in.
            for (i, other) in self.slots.iter_mut().enumerate() {
                if i != slot && other.pending == Pending::Capture {
                    other.cancel();
                }
            }
        }
    }

    pub fn state(&self, slot: usize) -> u8 {
        self.slots.get(slot).map_or(EMPTY, |s| s.state)
    }

    /// Zero while waiting for the first whole pulse, then 4, 3, 2, 1.
    pub fn count_in(&self, slot: usize) -> u8 {
        self.slots.get(slot).map_or(0, |s| {
            let remaining = (s.capture_at - self.now - EPS).ceil();
            if s.pending == Pending::Capture && (1.0..=BAR).contains(&remaining) {
                remaining as u8
            } else {
                0
            }
        })
    }

    pub fn whole_beat(&self) -> i64 {
        (self.now + EPS).floor() as i64
    }

    /// Keep the click accent and on-screen beat lights together from the
    /// first count-in pulse through the last recorded bar.
    pub fn beat_in_bar(&self) -> u8 {
        for k in 0..SLOTS {
            let left = self.count_in(k);
            if left > 0 {
                return 5 - left;
            }
        }
        let origin = self
            .slots
            .iter()
            .find(|s| s.capturing())
            .map_or(0, |s| s.takes[s.count].origin as i64);
        (self.whole_beat() - origin).rem_euclid(4) as u8 + 1
    }

    pub fn queued(&self, slot: usize) -> u8 {
        match self.slots.get(slot).map(|s| s.pending) {
            None | Some(Pending::None) => 0,
            Some(Pending::Stop) => 2,
            _ => 1,
        }
    }

    pub fn full(&self, slot: usize) -> bool {
        self.slots.get(slot).is_some_and(|s| {
            s.overflow || s.count == TAKES || (s.capturing() && s.takes[s.count].overflow)
        })
    }

    pub fn progress(&self, slot: usize) -> f32 {
        let Some(s) = self.slots.get(slot) else {
            return 0.;
        };
        if s.pending == Pending::Capture {
            return (1. - (s.capture_at - self.now) / BAR).clamp(0., 1.) as f32;
        }
        match s.state {
            // A new layer can start halfway through an existing phrase.
            // Show how much of the recording window the performer has used.
            RECORDING | OVERDUB => {
                ((self.now - s.takes[s.count].origin) / s.span()).clamp(0., 1.) as f32
            }
            PLAYING => ((self.now - s.origin).rem_euclid(s.span()) / s.span()) as f32,
            _ => 0.,
        }
    }

    pub fn bars(&self, slot: usize) -> u8 {
        self.slots
            .get(slot)
            .map_or(0, |s| if s.state == EMPTY { 0 } else { s.bars })
    }

    pub fn beat(&self) -> f64 {
        self.now
    }

    /// Immediately silence loop lanes, retaining only complete takes.
    pub fn panic(&mut self, voices: &mut Voices) {
        self.live.clear();
        for (lane, slot) in self.slots.iter_mut().enumerate() {
            slot.stop();
            slot.release(lane as u8, voices);
        }
    }

    /// Drop all takes without reallocating. The caller resets its voice bank.
    #[cfg(test)]
    pub fn reset(&mut self) {
        self.live.clear();
        self.now = 0.;
        self.next_beat = 0.;
        self.following = false;
        for slot in &mut self.slots {
            slot.count = 0;
            slot.overflow = false;
            slot.stop();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // A small clock keeps the sequence tests fast. The signal tests below
    // use the actual output rates.
    const FRAME_BAR: usize = 200;

    fn pair() -> (Looper, Voices) {
        let mut l = Looper::new();
        l.begin_block(None, 120., 100.);
        (l, Voices::new(48_000.))
    }

    fn frames(l: &mut Looper, v: &mut Voices, count: usize) {
        for _ in 0..count {
            l.tick(v);
        }
    }

    #[test]
    fn every_deck_phase_gets_four_complete_beats_before_the_first_recorded_pad() {
        for beat in [0., 0.5, 1., 2.5, 3., 3.98] {
            let (mut l, mut v) = pair();
            l.begin_block(Some(beat), 120., 100.);
            l.command(0, 0, 1, &mut v);
            frames(
                &mut l,
                &mut v,
                ((beat.ceil() - beat) * 50.).round() as usize,
            );
            for count in (1..=4).rev() {
                l.input(PADS, 37, 90);
                assert_eq!(l.state(0), ARMED, "armed at {beat}");
                assert_eq!(l.count_in(0), count);
                assert_eq!(l.beat_in_bar(), 5 - count);
                frames(&mut l, &mut v, 50);
            }
            l.input(PADS, 36, 88);
            assert_eq!(l.state(0), RECORDING);
            assert_eq!(l.count_in(0), 0);
            assert_eq!(l.beat_in_bar(), 1);
            frames(&mut l, &mut v, FRAME_BAR + 1);
            assert_eq!(l.state(0), PLAYING);
            let recorded = &l.slots[0].takes[0].events;
            assert_eq!(recorded.len(), 1);
            assert!(matches!(recorded[0].event, Event::Key(PADS, 36, 88)));
            assert!(recorded[0].at < EPS);
        }
    }

    #[test]
    fn free_count_starts_now_and_rearming_after_cancel_always_gets_four_beats() {
        let (mut l, mut v) = pair();
        frames(&mut l, &mut v, 137);
        l.command(3, 0, 1, &mut v);
        assert_eq!(l.count_in(3), 4);
        frames(&mut l, &mut v, 153);
        assert_eq!(l.count_in(3), 1);
        l.command(3, 2, 1, &mut v);
        assert_eq!(l.count_in(3), 0);
        l.command(3, 0, 1, &mut v);
        assert_eq!(l.count_in(3), 4);
        frames(&mut l, &mut v, 100);
        assert_eq!(l.count_in(3), 2);
        l.begin_block(None, 60., 100.);
        frames(&mut l, &mut v, 200);
        assert_eq!(l.state(3), ARMED);
        l.tick(&mut v);
        assert_eq!(l.state(3), RECORDING);
    }

    #[test]
    fn arm_and_record_exact_lengths_even_if_tempo_changes() {
        let (mut l, mut v) = pair();
        for bars in [1, 2, 4, 8] {
            l.reset();
            l.begin_block(Some(-0.5), 120., 100.);
            l.command(0, 0, bars, &mut v);
            assert_eq!((l.state(0), l.bars(0), l.queued(0)), (ARMED, bars, 1));
            frames(&mut l, &mut v, 25 + FRAME_BAR);
            assert_eq!(l.state(0), ARMED);
            l.input(0, 60, 100);
            assert_eq!(l.state(0), RECORDING);
            frames(&mut l, &mut v, 100 * bars as usize);
            assert!((l.progress(0) - 0.5).abs() < 0.0001);
            l.input(0, 60, 0);
            l.begin_block(None, 60., 100.);
            frames(&mut l, &mut v, 200 * bars as usize);
            assert_eq!(l.state(0), RECORDING);
            l.tick(&mut v);
            assert_eq!(l.state(0), PLAYING);
            assert_eq!(l.slots[0].owner[0][60], 0);
            frames(&mut l, &mut v, 200 * bars as usize);
            assert_eq!(l.slots[0].owner[0][60], RELEASED);
        }
    }

    #[test]
    fn silent_pass_is_discarded_and_only_one_lane_can_arm() {
        let (mut l, mut v) = pair();
        l.command(0, 0, 8, &mut v);
        l.command(1, 0, 2, &mut v);
        assert_eq!(l.state(0), EMPTY);
        l.command(1, 0, 8, &mut v);
        assert_eq!(l.state(1), EMPTY);
        l.command(2, 0, 1, &mut v);
        l.input_bend(1.);
        l.input_sustain(true);
        frames(&mut l, &mut v, 2 * FRAME_BAR + 1);
        assert_eq!(l.state(2), EMPTY);
        assert_eq!(l.bars(2), 0);
    }

    #[test]
    fn stop_relaunch_and_undo_keep_overdub_on_its_original_bar() {
        let (mut l, mut v) = pair();
        l.command(2, 0, 2, &mut v);
        frames(&mut l, &mut v, FRAME_BAR);
        l.input(PADS, 36, 100);
        frames(&mut l, &mut v, 2 * FRAME_BAR);
        l.beat_if_due();
        l.command(2, 0, 1, &mut v);
        assert_eq!(l.queued(2), 1);
        for count in (1..=4).rev() {
            assert_eq!(l.count_in(2), count);
            l.input(PADS, 37, 90);
            frames(&mut l, &mut v, 50);
        }
        l.input(1, 61, 80);
        assert_eq!(l.state(2), OVERDUB);
        assert!(l.progress(2) < 0.001);
        frames(&mut l, &mut v, 40);
        l.input(1, 61, 0);
        frames(&mut l, &mut v, 2 * FRAME_BAR - 40 + 1);
        assert_eq!(l.slots[2].count, 2);
        assert_eq!(l.slots[2].takes[1].events.len(), 2);
        assert_eq!(l.slots[2].owner[1][61], 1);
        l.command(2, 1, 1, &mut v);
        assert_eq!(l.queued(2), 2);
        assert_eq!(l.state(2), PLAYING);
        frames(&mut l, &mut v, FRAME_BAR);
        assert_eq!(l.state(2), STOPPED);
        l.command(2, 1, 1, &mut v);
        frames(&mut l, &mut v, FRAME_BAR);
        assert_eq!(l.state(2), PLAYING);
        assert_eq!(l.slots[2].owner[1][61], RELEASED);
        frames(&mut l, &mut v, FRAME_BAR);
        assert_eq!(l.slots[2].owner[1][61], 1);
        l.command(2, 2, 1, &mut v);
        assert_eq!(l.slots[2].count, 1);
        assert_eq!(l.state(2), PLAYING);
        assert_eq!(l.slots[2].owner[1][61], RELEASED);
        l.command(2, 3, 1, &mut v);
        assert_eq!(l.state(2), EMPTY);
    }

    #[test]
    fn count_in_carries_keys_and_controls_and_wrap_balances_them() {
        let (mut l, mut v) = pair();
        l.begin_block(Some(3.), 120., 100.);
        l.command(0, 0, 1, &mut v);
        l.input(PADS, 37, 88);
        l.input(2, 73, 70);
        l.input_sustain(true);
        l.input_bend(-2.);
        frames(&mut l, &mut v, 2 * FRAME_BAR + 1);
        let take = &l.slots[0].takes[0];
        assert_eq!(take.events.len(), 6);
        assert!(matches!(take.events[0].event, Event::Bend(-2.)));
        assert!(matches!(take.events[1].event, Event::Sustain(true)));
        assert!(matches!(take.events[2].event, Event::Key(2, 73, 70)));
        assert!(matches!(take.events[3].event, Event::Key(2, 73, 0)));
        assert!(matches!(take.events[4].event, Event::Sustain(false)));
        assert!(matches!(take.events[5].event, Event::Bend(0.)));
        assert_eq!(take.events[3].at, BAR);
        assert_eq!(l.live.keys[2][73], 70);
    }

    #[test]
    fn handoff_and_panic_keep_only_completed_passes() {
        let (mut l, mut v) = pair();
        l.command(0, 0, 2, &mut v);
        frames(&mut l, &mut v, FRAME_BAR);
        l.input(PADS, 36, 90);
        l.tick(&mut v);
        l.command(1, 0, 1, &mut v);
        frames(&mut l, &mut v, FRAME_BAR - 1);
        l.beat_if_due();
        assert_eq!(l.state(0), RECORDING);
        assert_eq!(l.count_in(1), 1);
        frames(&mut l, &mut v, 50);
        l.input(2, 48, 96);
        assert_eq!(l.state(0), PLAYING);
        assert_eq!(l.state(1), RECORDING);
        l.panic(&mut v);
        assert_eq!(l.state(0), STOPPED);
        assert_eq!(l.state(1), EMPTY);
        assert_eq!(l.live.keys[2][48], 0);
        assert_eq!(l.queued(0), 0);
    }

    #[test]
    fn overflow_never_plays_an_incomplete_take_or_allocates_more_space() {
        let (mut l, mut v) = pair();
        let base = l.slots[1].takes[0].events.as_ptr();
        l.command(1, 0, 1, &mut v);
        frames(&mut l, &mut v, FRAME_BAR);
        for _ in 0..=EVENTS {
            l.input(1, 50, 127);
        }
        assert!(l.full(1));
        frames(&mut l, &mut v, FRAME_BAR + 1);
        assert_eq!(l.state(1), EMPTY);
        assert!(l.full(1));
        l.command(1, 3, 1, &mut v);
        assert!(!l.full(1));
        assert_eq!(l.slots[1].takes[0].events.as_ptr(), base);
    }

    #[test]
    fn capacity_is_finite_and_undo_allows_a_new_overdub() {
        let (mut l, mut v) = pair();
        l.command(0, 0, 1, &mut v);
        frames(&mut l, &mut v, FRAME_BAR);
        l.input(PADS, 36, 80);
        frames(&mut l, &mut v, FRAME_BAR + 1);
        for _ in 1..TAKES {
            l.command(0, 0, 1, &mut v);
            frames(&mut l, &mut v, FRAME_BAR + 50);
            l.input(PADS, 36, 80);
            frames(&mut l, &mut v, FRAME_BAR);
        }
        assert!(l.full(0));
        l.command(0, 0, 1, &mut v);
        assert_eq!(l.queued(0), 0);
        l.command(0, 2, 1, &mut v);
        assert!(!l.full(0));
        l.command(0, 0, 1, &mut v);
        assert_eq!(l.queued(0), 1);
    }

    #[test]
    fn seek_and_missing_tempo_never_rewind_a_take() {
        let (mut l, mut v) = pair();
        l.begin_block(Some(16.), 120., 100.);
        l.command(3, 0, 1, &mut v);
        frames(&mut l, &mut v, FRAME_BAR);
        l.input(3, 62, 70);
        frames(&mut l, &mut v, 50);
        let before = l.beat();
        l.begin_block(Some(-24.8), 120., 100.);
        frames(&mut l, &mut v, 50);
        assert!((0.95..=1.05).contains(&(l.beat() - before)));
        l.begin_block(Some(f64::NAN), f64::NAN, f32::NAN);
        l.tick(&mut v);
        assert!(l.beat().is_finite());
        l.begin_block(None, 120., 100.);
        frames(&mut l, &mut v, 105);
        assert_eq!(l.state(3), PLAYING);
        l.command(99, 0, 255, &mut v);
        l.input(255, 255, 255);
        assert_eq!(l.state(99), EMPTY);
    }

    #[test]
    fn record_grid_latches_per_take_preserving_length_wheel_and_pedal() {
        let (mut l, mut v) = pair();
        // Hit at beat .62, release at .92. The pedal and wheel start at .82.
        for (grid, snapped) in [
            (0, 0.62),
            (1, 1.),
            (2, 0.5),
            (3, 0.5),
            (4, 0.625),
            (5, 2. / 3.),
            (99, 0.62),
        ] {
            l.reset();
            l.set_grid(grid);
            l.command(2, 0, 1, &mut v);
            frames(&mut l, &mut v, FRAME_BAR + 31);
            l.set_grid(0);
            l.input(0, 61, 127);
            l.input(PADS, 37, 96);
            frames(&mut l, &mut v, 10);
            l.input_bend(0.5);
            l.input_sustain(true);
            frames(&mut l, &mut v, 5);
            l.input(0, 61, 0);
            frames(&mut l, &mut v, FRAME_BAR - 46 + 1);
            let events = &l.slots[2].takes[0].events;
            assert!(events.windows(2).all(|w| w[0].at <= w[1].at));
            for e in events {
                let expected = match e.event {
                    Event::Key(0, 61, 127) | Event::Key(PADS, 37, 96) => snapped,
                    Event::Key(0, 61, 0) => snapped + 0.30,
                    Event::Bend(0.5) | Event::Sustain(true) => 0.82,
                    Event::Bend(0.) | Event::Sustain(false) => BAR,
                    _ => panic!("unexpected event"),
                };
                assert!((e.at - expected).abs() < EPS);
            }
            assert_eq!(events.len(), 7);
        }
    }

    #[test]
    fn a_late_attack_plays_on_the_first_downbeat_with_a_paired_release() {
        let (mut l, mut v) = pair();
        l.command(0, 0, 1, &mut v);
        l.set_grid(3);
        frames(&mut l, &mut v, 2 * FRAME_BAR - 4);
        l.input(0, 60, 100);
        frames(&mut l, &mut v, 5);
        assert_eq!(l.state(0), PLAYING);
        assert_ne!(l.slots[0].owner[0][60], RELEASED);
        assert_eq!(l.live.keys[0][60], 100);
        let e = &l.slots[0].takes[0].events;
        assert_eq!(e[0].at, 0.);
        assert!((e[1].at - 0.08).abs() < EPS);
        frames(&mut l, &mut v, 4);
        assert_eq!(l.slots[0].owner[0][60], RELEASED);
    }

    #[test]
    fn same_grid_retrigger_survives_previous_key_up() {
        let (mut l, mut v) = pair();
        l.set_grid(1);
        l.command(0, 0, 1, &mut v);
        frames(&mut l, &mut v, FRAME_BAR);
        l.input(0, 61, 88);
        frames(&mut l, &mut v, 4);
        l.input(0, 61, 110);
        frames(&mut l, &mut v, 10);
        l.input(0, 61, 0);
        frames(&mut l, &mut v, FRAME_BAR - 14 + 5);
        assert_ne!(l.slots[0].owner[0][61], RELEASED);
        frames(&mut l, &mut v, 6);
        assert_eq!(l.slots[0].owner[0][61], RELEASED);
    }

    #[test]
    fn carrier_and_piano_can_hold_the_same_pitch_independently() {
        let (mut l, mut v) = pair();
        l.begin_block(Some(3.5), 120., 100.);
        l.set_grid(3);
        l.command(0, 0, 1, &mut v);
        l.input(2, 60, 70);
        l.input(0, 60, 90);
        frames(&mut l, &mut v, 25 + FRAME_BAR + 10);
        l.input(0, 60, 0);
        frames(&mut l, &mut v, 20);
        l.input(2, 60, 0);
        frames(&mut l, &mut v, FRAME_BAR - 30 + 11);
        assert_eq!(l.slots[0].owner[0][60], RELEASED);
        assert_ne!(l.slots[0].owner[2][60], RELEASED);
        frames(&mut l, &mut v, 20);
        assert_eq!(l.slots[0].owner[2][60], RELEASED);
    }

    #[test]
    fn program_identity_survives_grid_same_pitch_and_live_patch_changes() {
        let (mut l, mut v) = pair();
        l.begin_block(Some(3.5), 120., 100.);
        l.set_grid(3);
        l.command(0, 0, 1, &mut v);
        let a = PADS + 1;
        let b = INSTRUMENTS as u8 - 1;
        l.input(a, 60, 96);
        l.input(b, 60, 112);
        l.input(b + 1, 60, 127);
        frames(&mut l, &mut v, 25 + FRAME_BAR + 10);
        l.input(a, 60, 0);
        frames(&mut l, &mut v, 20);
        l.input(b, 60, 0);
        frames(&mut l, &mut v, FRAME_BAR - 30 + 11);
        assert_eq!(l.slots[0].owner[a as usize][60], RELEASED);
        assert_ne!(l.slots[0].owner[b as usize][60], RELEASED);
        assert_eq!(l.slots[0].takes[0].events.len(), 4);
        frames(&mut l, &mut v, 20);
        assert_eq!(l.slots[0].owner[b as usize][60], RELEASED);
        l.input(b, 42, 100);
        let ptr = l.live.keys.as_ptr();
        l.panic(&mut v);
        assert_eq!(l.live.keys.as_ptr(), ptr);
        assert_eq!(l.live.held().count(), 0);
    }

    #[test]
    fn four_slots_play_together_and_stop_independently() {
        let (mut l, mut v) = pair();
        for i in 0..SLOTS {
            l.command(i, 0, 1, &mut v);
            frames(&mut l, &mut v, FRAME_BAR);
            l.input(0, 60, 100);
            frames(&mut l, &mut v, 20);
            l.input(0, 60, 0);
            frames(&mut l, &mut v, FRAME_BAR - 20);
        }
        l.tick(&mut v);
        for slot in &l.slots {
            assert_eq!(slot.state, PLAYING);
            assert_ne!(slot.owner[0][60], RELEASED);
        }
        l.command(0, 1, 1, &mut v);
        l.command(1, 3, 1, &mut v);
        l.command(2, 1, 1, &mut v);
        l.command(2, 1, 1, &mut v); // cancel stop
        frames(&mut l, &mut v, FRAME_BAR);
        assert_eq!(
            l.slots.each_ref().map(|s| s.state),
            [STOPPED, EMPTY, PLAYING, PLAYING]
        );
        assert_eq!(
            l.slots.each_ref().map(|s| s.owner[0][60] == RELEASED),
            [true, true, false, false]
        );
    }

    #[test]
    fn no_live_doubling_and_correct_first_repeat_at_both_ios_rates() {
        for rate in [44_100, 48_000] {
            let mut l = Looper::new();
            let mut v = Voices::new(rate as f32);
            l.begin_block(None, 120., rate as f32);
            l.command(3, 0, 1, &mut v);
            frames(&mut l, &mut v, rate * 2);
            l.input(PADS, 36, 118);
            frames(&mut l, &mut v, rate * 2);
            assert_eq!(v.frame(), [0.; 5]);
            let mut peak: f32 = 0.;
            for _ in 0..128 {
                l.tick(&mut v);
                let [a, b, c, d, live] = v.frame();
                assert_eq!([a, b, c, live], [0.; 4]);
                peak = peak.max(d.abs());
            }
            assert!(peak > 0.01);
        }
    }
}
