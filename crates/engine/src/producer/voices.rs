//! Fixed polyphony for four loop lanes and live playing. Only construction
//! synthesizes the factory samples. Rendering borrows the active PCM, including
//! during note release, so sample ownership never reaches a voice.

use std::f32::consts::TAU;

#[path = "keyboard_fx.rs"]
mod keyboard_fx;
#[path = "patches.rs"]
mod patches;
pub use patches::PRESETS;

const LANES: usize = 5;
const POLYPHONY: usize = 32;
const PIANO: u8 = 0;
const SYNTH: u8 = 1;
const TALK: u8 = 2;
const SAMPLER: u8 = 3;
pub(super) const PADS: u8 = 4;
pub(super) const INSTRUMENTS: usize = PADS as usize + 1 + PRESETS.len();
const FACTORY_RATE: f32 = 32_000.;

struct Slot {
    factory: Box<[f32]>,
    user: Box<[f32]>,
    // The recorder swaps a full capacity allocation. Only this prefix is valid.
    // Zero denotes a mono file or a built-in sample.
    stereo_frames: usize,
    rate: f32,
}

impl Slot {
    fn audio(&self) -> (&[f32], f32) {
        if self.user.is_empty() {
            (&self.factory, FACTORY_RATE)
        } else {
            (&self.user, self.rate)
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Voice {
    lane: u8,
    key: u8,
    instrument: u8,
    velocity: f32,
    down: bool,
    releasing: bool,
    order: u64,
    hz: f32,
    phase: f32,
    overtone: f32,
    strike: f32,
    body: f32,
    decay: f32,
    amp: f32,
    filter: f32,
    position: f64,
    last: f32,
    side: f32,
    patch: patches::Oscillators,
}

fn pitch(semitones: f32) -> f32 {
    (semitones / 12.).exp2()
}

fn frequency(key: u8) -> f32 {
    440. * pitch(key as f32 - 69.)
}

// Phase is in cycles. Corrected parabolic sine, with peak error < 0.0011.
fn sine(phase: f32) -> f32 {
    let x = phase - (phase + 0.5).floor();
    let y = x * (8. - 16. * x.abs());
    y * (0.775 + 0.225 * y.abs())
}

// PolyBLEP smooths each side of the saw's discontinuity over one sample.
fn saw(phase: &mut f32, step: f32) -> f32 {
    let p = *phase;
    *phase = (p + step).fract();
    saw_at(p, step)
}

fn saw_at(p: f32, step: f32) -> f32 {
    let edge = if p < step {
        (1. - p / step).powi(2)
    } else if p > 1. - step {
        -((p - 1.) / step + 1.).powi(2)
    } else {
        0.
    };
    p * 2. - 1. + edge
}

// Milliseconds to a one-pole coefficient. Redone only when the host changes
// its sample rate, the release dial moves or a piano key is struck.
fn approach(rate: f32, ms: f32) -> f32 {
    -(-1000. / (rate * ms)).exp_m1()
}

struct Timing {
    rate: f32,
    glide: f32,
    attack: f32,
    pluck: f32,
    damp: f32,
    fast: f32,
}

impl Timing {
    fn new(rate: f32, release: f32) -> Self {
        let rate = if rate.is_finite() && (8_000.0..=384_000.0).contains(&rate) {
            rate
        } else {
            48_000.
        };
        Self {
            rate,
            glide: approach(rate, 4.0),
            attack: approach(rate, 1.1),
            pluck: approach(rate, 155.),
            damp: approach(rate, 5. + 280. * release * release),
            fast: approach(rate, 0.45),
        }
    }

    fn piano_decay(&self, hz: f32) -> f32 {
        approach(self.rate, 1450. / (1. + hz / 650.))
    }
}

#[derive(Default, Clone, Copy)]
struct Held {
    key: u8,
    velocity: u8,
}

/// A separate, last-note-priority mono voice for each lane. This oscillator
/// never enters the music bus, even during a note steal, stop or pedal tail.
struct Carrier {
    held: [Held; 128],
    count: usize,
    hz: f32,
    target: f32,
    phase: f32,
    amp: f32,
    level: f32,
    filter: f32,
}

impl Carrier {
    fn new() -> Self {
        Self {
            held: [Held::default(); 128],
            count: 0,
            hz: 0.,
            target: 0.,
            phase: 0.,
            amp: 0.,
            level: 0.,
            filter: 0.,
        }
    }

    fn note(&mut self, key: u8, velocity: u8, sustain: bool) {
        if let Some(i) = self.held[..self.count].iter().position(|h| h.key == key) {
            self.held.copy_within(i + 1..self.count, i);
            self.count -= 1;
        }
        if velocity != 0 {
            // At most 128 unique MIDI keys and we removed any previous entry.
            self.held[self.count] = Held { key, velocity };
            self.count += 1;
        }
        if let Some(h) = self.held[..self.count].last() {
            self.target = frequency(h.key);
            if self.level == 0. {
                self.hz = self.target;
            }
            self.level = 0.15 * (0.35 + 0.65 * h.velocity as f32 / 127.);
        } else if !sustain {
            self.level = 0.;
        }
    }

    fn frame(&mut self, t: &Timing, bend: f32, tone: f32) -> f32 {
        if self.level == 0. && self.amp < 0.00001 {
            self.amp = 0.;
            self.filter = 0.;
            return 0.;
        }
        self.amp += (self.level - self.amp) * t.attack;
        self.hz += (self.target - self.hz) * t.glide;
        let wave = saw(&mut self.phase, (self.hz * bend / t.rate).min(0.44));
        // A bright saw supplies the harmonics the player's mouth shapes.
        let cutoff = (TAU * (2_000. + 10_000. * tone) / t.rate).min(1.);
        self.filter += (wave - self.filter) * cutoff;
        self.filter * self.amp
    }
}

struct Lane {
    sustain: bool,
    bend: f32,
    target: f32,
    carrier: Carrier,
    tail: f32,
    side_tail: f32,
}

impl Lane {
    fn new() -> Self {
        Self {
            sustain: false,
            bend: 1.,
            target: 1.,
            carrier: Carrier::new(),
            tail: 0.,
            side_tail: 0.,
        }
    }
}

impl Voice {
    fn slot(&self) -> Option<usize> {
        match self.instrument {
            SAMPLER => Some(0),
            PADS => Some((self.key - 35) as usize),
            _ => None,
        }
    }

    fn sample(&mut self, slot: &Slot, rate: f32, bend: f32) -> Option<f32> {
        let (audio, src_rate) = slot.audio();
        let i = self.position as usize;
        let alpha = (self.position - i as f64) as f32;
        let stride = if slot.stereo_frames > 0 { 2 } else { 1 };
        let frames = if stride == 2 {
            slot.stereo_frames
        } else {
            audio.len()
        };
        if i >= frames {
            return None;
        }
        // Preserve the mono import limiter. A live stereo take may contain
        // additional headroom from post-EQ and inserted deck effects.
        let limit = if stride == 2 { 4. } else { 1. };
        let read = |channel| {
            let a = audio[i * stride + channel];
            let b = if i + 1 < frames {
                audio[(i + 1) * stride + channel]
            } else {
                0.
            };
            let sample: f32 = a + (b - a) * alpha;
            if sample.is_finite() {
                sample.clamp(-limit, limit)
            } else {
                0.
            }
        };
        let left = read(0);
        let right = if stride == 2 { read(1) } else { left };
        // C4 is unity. A pad always runs at the imported file's native pitch.
        let ratio = if self.instrument == SAMPLER {
            self.hz * bend
        } else {
            1.
        };
        let step = ratio as f64 * src_rate as f64 / rate as f64;
        self.position += step;
        let remaining = (frames as f64 - self.position).max(0.) / step;
        let fade = ((remaining as f32 + 1.) * 500. / rate).min(1.);
        let gain = 0.5 * fade * if self.instrument == PADS { 0.59 } else { 0.36 };
        self.side = (left - right) * gain * self.amp * self.velocity;
        Some((left + right) * gain)
    }

    fn piano(&mut self, step: f32, tone: f32) -> f32 {
        // A struck tine: faster decay of high, slightly inharmonic partials.
        // Reduce phase modulation as its sidebands approach Nyquist.
        let index = (0.012 + self.strike * (0.035 + 0.17 * self.velocity * self.velocity))
            * (0.35 + 0.95 * tone)
            * (1. - step * 7.).max(0.);
        let value = sine(self.phase + index * sine(self.overtone));
        self.phase = (self.phase + step).fract();
        self.overtone = (self.overtone + step * 2.006).fract();
        value * self.body * 0.225
    }

    fn synth(&mut self, step: f32, tone: f32, rate: f32) -> f32 {
        let wave = 0.55 * saw(&mut self.phase, step) + 0.45 * saw(&mut self.overtone, step * 1.004);
        // A short velocity-sensitive filter envelope keeps the attack clear.
        let hz = 230. + tone * tone * 8100. + self.strike * self.velocity * 3400.;
        self.filter += (wave - self.filter) * (TAU * hz / rate).min(1.);
        self.filter * (0.235 + 0.070 * self.strike)
    }

    fn frame(
        &mut self,
        slots: &[Slot; 17],
        t: &Timing,
        bend: f32,
        tone: f32,
        beat_step: f32,
    ) -> Option<f32> {
        if self.releasing {
            self.amp -= self.amp * t.damp;
            if self.amp < 0.00002 {
                return None;
            }
        } else {
            let attack = if self.instrument == PADS {
                t.fast
            } else if self.instrument > PADS {
                self.patch.attack
            } else {
                t.attack
            };
            self.amp += (1. - self.amp) * attack;
        }
        let value = if let Some(i) = self.slot() {
            self.sample(&slots[i], t.rate, bend)?
        } else {
            let step = (self.hz * bend / t.rate).min(0.44);
            if self.instrument <= SYNTH && self.strike > 0.000001 {
                self.strike -= self.strike * t.pluck;
            }
            if self.instrument == PIANO {
                self.body -= self.body * self.decay;
                if self.body < 0.00002 {
                    return None;
                }
                self.piano(step, tone)
            } else if self.instrument == SYNTH {
                self.synth(step, tone, t.rate)
            } else {
                self.patch
                    .sample(step, tone, t.rate, self.velocity, beat_step)?
            }
        };
        self.last = value * self.amp * self.velocity;
        Some(self.last)
    }
}

pub(super) struct Voices {
    timing: Timing,
    fx: keyboard_fx::Effects,
    lanes: [Lane; LANES],
    slots: [Slot; 17],
    voices: [Voice; POLYPHONY],
    active: usize,
    order: u64,
    carrier: [f32; LANES],
    side: [f32; LANES],
    tone: f32,
    target: f32,
    release: f32,
}

impl Voices {
    pub(super) fn new(rate: f32) -> Self {
        Self {
            timing: Timing::new(rate, 0.35),
            fx: keyboard_fx::Effects::new(),
            lanes: std::array::from_fn(|_| Lane::new()),
            slots: std::array::from_fn(|slot| Slot {
                factory: factory_sample(slot),
                user: Box::default(),
                stereo_frames: 0,
                rate: FACTORY_RATE,
            }),
            voices: [Voice::default(); POLYPHONY],
            active: 0,
            order: 0,
            carrier: [0.; LANES],
            side: [0.; LANES],
            tone: 0.65,
            target: 0.65,
            release: 0.35,
        }
    }

    pub(super) fn set_sample_rate(&mut self, rate: f32) {
        self.timing = Timing::new(rate, self.release);
        self.clear_effects();
        for voice in &mut self.voices[..self.active] {
            voice.decay = self.timing.piano_decay(voice.hz);
            voice.patch.set_sample_rate(self.timing.rate);
        }
    }

    pub(super) fn effects(&mut self, modulation: f32, reverb: f32, delay: f32, bpm: f32) {
        self.fx
            .set(modulation, reverb, delay, bpm, self.timing.rate);
    }

    pub(super) fn clear_effects(&mut self) {
        self.fx.clear();
    }

    pub(super) fn tone(&mut self, value: f32) {
        if value.is_finite() {
            self.target = value.clamp(0., 1.);
        }
    }

    pub(super) fn release(&mut self, value: f32) {
        if value.is_finite() && self.release != value {
            self.release = value.clamp(0., 1.);
            self.timing = Timing::new(self.timing.rate, self.release);
        }
    }

    pub(super) fn bend(&mut self, lane: u8, semitones: f32) {
        if let Some(l) = self.lanes.get_mut(lane as usize) {
            if semitones.is_finite() {
                l.target = pitch(semitones.clamp(-24., 24.));
            }
        }
    }

    pub(super) fn sustain(&mut self, lane: u8, on: bool) {
        let Some(l) = self.lanes.get_mut(lane as usize) else {
            return;
        };
        l.sustain = on;
        if !on {
            if l.carrier.count == 0 {
                l.carrier.level = 0.;
            }
            for v in &mut self.voices[..self.active] {
                if v.lane == lane && !v.down && v.instrument != PADS {
                    v.releasing = true;
                }
            }
        }
    }

    /// Return the old user allocation to the loader for disposal, even for
    /// invalid input. An empty box restores the built-in sample.
    pub(super) fn replace_sample(
        &mut self,
        slot: u8,
        samples: Box<[f32]>,
        rate: f32,
    ) -> Box<[f32]> {
        let slot = slot as usize;
        if slot >= self.slots.len() || (!samples.is_empty() && !(1.0..=768_000.).contains(&rate)) {
            return samples;
        }
        self.cut(|v| v.slot() == Some(slot));
        self.slots[slot].rate = rate;
        self.slots[slot].stereo_frames = 0;
        std::mem::replace(&mut self.slots[slot].user, samples)
    }

    /// Transfer ownership without shrinking or freeing the recorder's allocation.
    pub(super) fn replace_stereo(
        &mut self,
        slot: u8,
        samples: Box<[f32]>,
        rate: f32,
        frames: usize,
    ) -> Box<[f32]> {
        if !(1..=16).contains(&slot)
            || frames == 0
            || frames > samples.len() / 2
            || !(1.0..=768_000.).contains(&rate)
        {
            return samples;
        }
        let old = self.replace_sample(slot, samples, rate);
        self.slots[slot as usize].stereo_frames = frames;
        old
    }

    pub(super) fn pad_mask(&self) -> u16 {
        self.voices[..self.active]
            .iter()
            .filter(|v| v.instrument == PADS)
            .fold(0, |m, v| m | (1 << (v.key - 36)))
    }

    /// Companion to frame() for the stereo live sampler. L/R = mid ± side.
    pub(super) fn side(&self) -> [f32; LANES] {
        self.side
    }

    fn remove(&mut self, i: usize) {
        self.active -= 1;
        let v = self.voices[i];
        self.lanes[v.lane as usize].tail += v.last;
        self.lanes[v.lane as usize].side_tail += v.side;
        self.voices[i] = self.voices[self.active];
    }

    fn cut(&mut self, f: impl Fn(&Voice) -> bool) {
        for i in (0..self.active).rev() {
            if f(&self.voices[i]) {
                self.remove(i);
            }
        }
    }

    pub(super) fn stop(&mut self, lane: u8) {
        let Some(l) = self.lanes.get_mut(lane as usize) else {
            return;
        };
        l.sustain = false;
        l.bend = 1.;
        l.target = 1.;
        l.carrier.count = 0;
        l.carrier.level = 0.;
        self.fx.stop(lane as usize);
        self.cut(|v| v.lane == lane);
    }

    /// Loss of a stem target must release its carrier even if the keyboard
    /// pedal is down. Leave other sustained voices and held notes alone.
    pub(super) fn release_followed(&mut self, lane: u8, key: u8) {
        if let Some(l) = self.lanes.get_mut(lane as usize) {
            l.carrier.note(key, 0, false);
        }
    }

    pub(super) fn note(&mut self, lane: u8, instrument: u8, key: u8, velocity: u8) {
        let Some(l) = self.lanes.get_mut(lane as usize) else {
            return;
        };
        if key > 127 || instrument as usize >= INSTRUMENTS {
            return;
        }
        let velocity = velocity.min(127);
        if instrument == TALK {
            l.carrier.note(key, velocity, l.sustain);
            return;
        }
        if instrument == PADS {
            if velocity == 0 || !(36..=51).contains(&key) {
                return;
            }
            // Closed/open hats choke each other only for the factory kit.
            let hats = (38..=39).contains(&key)
                && self.slots[3].user.is_empty()
                && self.slots[4].user.is_empty();
            self.cut(|v| {
                v.lane == lane
                    && v.instrument == PADS
                    && (v.key == key || (hats && (38..=39).contains(&v.key)))
            });
        } else {
            for v in &mut self.voices[..self.active] {
                if v.lane == lane && v.instrument == instrument && v.key == key {
                    v.down = false;
                    v.releasing |= velocity != 0 || !l.sustain;
                }
            }
            if velocity == 0 {
                return;
            }
        }
        if self.active == POLYPHONY {
            // Prefer a released tail over a finger still on the keyboard.
            if let Some((index, _)) = self
                .voices
                .iter()
                .enumerate()
                .min_by_key(|(_, v)| (!v.releasing, v.down && v.instrument != PADS, v.order))
            {
                self.remove(index);
            }
        }
        let hz = if instrument == SAMPLER {
            pitch(key as f32 - 60.)
        } else {
            frequency(key)
        };
        let vel = velocity as f32 / 127.;
        self.order = self.order.wrapping_add(1);
        self.voices[self.active] = Voice {
            lane,
            key,
            instrument,
            velocity: vel * (0.55 + 0.45 * vel),
            down: true,
            releasing: false,
            order: self.order,
            hz,
            strike: 1.,
            body: 1.,
            decay: self.timing.piano_decay(hz),
            patch: patches::Oscillators::new(instrument, self.timing.rate),
            ..Voice::default()
        };
        self.active += 1;
    }

    /// Mono music per loop and live lane. Read carrier() immediately after.
    pub(super) fn frame(&mut self) -> [f32; LANES] {
        self.tone += (self.target - self.tone) * self.timing.glide;
        let mut music = [0.; LANES];
        let mut keys = [0.; LANES];
        let (vibrato, beat_step) = self.fx.next(self.timing.rate, self.timing.glide);
        for (i, lane) in self.lanes.iter_mut().enumerate() {
            lane.bend += (lane.target - lane.bend) * self.timing.glide;
            self.carrier[i] = lane.carrier.frame(&self.timing, lane.bend, self.tone);
            // Declick abrupt voice steals, pad retriggers and stops. Discard
            // the residual once inaudible so an idle lane reaches exact zero.
            lane.tail -= lane.tail * self.timing.fast;
            if lane.tail.abs() < 0.000001 {
                lane.tail = 0.;
            }
            music[i] = lane.tail;
            lane.side_tail -= lane.side_tail * self.timing.fast;
            if lane.side_tail.abs() < 0.000001 {
                lane.side_tail = 0.;
            }
            self.side[i] = lane.side_tail;
        }
        for i in (0..self.active).rev() {
            let v = &mut self.voices[i];
            let lane = v.lane as usize;
            if let Some(value) = v.frame(
                &self.slots,
                &self.timing,
                self.lanes[lane].bend * vibrato,
                self.tone,
                beat_step,
            ) {
                if v.instrument != PADS {
                    keys[lane] += value;
                }
                music[lane] += value;
                self.side[lane] += v.side;
            } else {
                music[lane] += v.last;
                self.side[lane] += v.side;
                self.remove(i);
            }
        }
        self.fx.mix(&keys, &mut music);
        music
    }

    pub(super) fn carrier(&self) -> [f32; LANES] {
        self.carrier
    }
}

/// Bake the C4 mallet and the 16 one-shots once, off the render thread.
/// Inharmonic metallic modes for cymbals, filtered noise and pitch envelopes
/// for skins. The two toms, clave and congas work as a second percussion bank.
fn factory_sample(slot: usize) -> Box<[f32]> {
    let seconds = [
        1.6, 0.70, 0.38, 0.09, 0.5, 0.42, 0.12, 0.52, 0.40, 1.2, 0.12, 0.12, 0.38, 0.36, 0.29,
        0.22, 1.0,
    ][slot];
    let n = (FACTORY_RATE * seconds) as usize;
    let mut out = Vec::with_capacity(n);
    let mut seed = 77 + slot as u32;
    let mut low = 0.;
    let mut peak = 0.001_f32;
    for i in 0..n {
        let t = i as f32 / FACTORY_RATE;
        let decay = |hz: f32| (-t * hz).exp();
        let tone = |hz: f32| (TAU * hz * t).sin();
        let skin = |hz: f32, sweep: f32, time: f32| {
            (TAU * (hz * t + sweep / time * (1. - decay(time)))).sin()
        };
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        let white = (seed >> 8) as f32 / 8_388_608. - 1.;
        low += (white - low) * 0.65;
        let hiss = white - low;
        let metal = |hz: f32| {
            0.7 * hiss + 0.10 * (tone(hz) + tone(hz * 1.43) + tone(hz * 1.85) + tone(hz * 2.17))
        };
        let x = match slot {
            0 => {
                tone(261.626) * decay(4.2)
                    + 0.4 * tone(1049.) * decay(11.)
                    + 0.24 * tone(2575.) * decay(35.)
            }
            1 => (1.55 * skin(52., 165., 57.) + 0.32 * white * decay(450.)).tanh() * decay(7.5),
            2 => {
                (0.85 * skin(182., 70., 100.) + 0.35 * tone(321.)) * decay(27.)
                    + (0.35 * white + hiss) * decay(14.)
            }
            3 => metal(6071.) * decay(74.),
            4 => metal(6437.) * decay(10.),
            5 => {
                let burst = if t < 0.030 {
                    (-(t % 0.010) * 420.).exp()
                } else {
                    0.62 * (-(t - 0.030) * 15.).exp()
                };
                (0.5 * low + hiss) * burst
            }
            6 => (tone(531.) + tone(1733.) + 0.62 * white) * decay(60.),
            7 => skin(88., 77., 57.) * decay(9.),
            8 => skin(135., 70., 52.) * decay(13.),
            9 => (metal(2452.) + 0.6 * metal(5423.) + 0.6 * white) * decay(4.8),
            10 => hiss * t * 100. * decay(73.),
            11 => (tone(2280.) + 0.55 * tone(3430.)) * decay(62.),
            12 => ((tone(539.) + tone(811.)) * 2.).tanh() * decay(15.),
            13 => (skin(173., 80., 40.) + 0.25 * tone(334.)) * decay(15.),
            14 => (skin(244., 94., 47.) + 0.16 * tone(458.)) * decay(18.),
            15 => metal(5421.) * (0.74 + 0.26 * tone(58.)) * decay(25.),
            _ => (metal(3529.) + 0.1 * tone(851.)) * decay(5.5),
        };
        peak = peak.max(x.abs());
        out.push(x);
    }
    let level = match slot {
        0 => 0.82,
        1 => 0.90,
        2 | 5 => 0.74,
        3 | 4 | 9 | 10 | 15 | 16 => 0.39,
        _ => 0.56,
    };
    for sample in &mut out {
        *sample *= level / peak;
    }
    out.into_boxed_slice()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rms(v: &mut Voices, lane: usize, frames: usize) -> f32 {
        let sum = (0..frames).map(|_| v.frame()[lane].powi(2)).sum::<f32>();
        (sum / frames as f32).sqrt()
    }

    #[test]
    fn velocity_pedal_and_release_are_lane_and_instrument_specific() {
        let mut v = Voices::new(48_000.);
        v.note(4, PIANO, 60, 115);
        let loud = rms(&mut v, 4, 2400);
        v.stop(4);
        assert!(rms(&mut v, 4, 480) < loud * 0.4);
        v.note(4, PIANO, 60, 40);
        let soft = rms(&mut v, 4, 2400);
        assert!(loud > soft * 2. && soft > 0.01);

        v.sustain(4, true);
        v.note(4, PIANO, 60, 0);
        v.note(2, SYNTH, 60, 100);
        v.note(4, SYNTH, 60, 0);
        assert!(rms(&mut v, 4, 2400) > 0.01);
        v.sustain(4, false);
        rms(&mut v, 4, 48_000);
        let frame = v.frame();
        assert_eq!(frame[4], 0.);
        assert!(rms(&mut v, 2, 4096) > 0.02);
    }

    #[test]
    fn repeat_release_under_pedal_cannot_resurrect_damped_voices() {
        let mut v = Voices::new(48_000.);
        v.note(1, SYNTH, 64, 110);
        rms(&mut v, 1, 2400);
        v.note(1, SYNTH, 64, 0);
        v.sustain(1, true);
        v.note(1, SYNTH, 64, 0);
        rms(&mut v, 1, 48_000);
        assert_eq!(v.active, 0);
    }

    #[test]
    fn talkbox_isolated_last_note_priority_bend_and_pedal_at_both_rates() {
        let mut v = Voices::new(48_000.);
        for rate in [44_100, 48_000] {
            v.set_sample_rate(rate as f32);
            v.note(1, TALK, 57, 120);
            v.note(1, TALK, 65, 120);
            v.note(1, TALK, 69, 120);
            v.note(1, TALK, 65, 0);
            let hz = |v: &mut Voices| {
                let mut rises = 0;
                let mut prev = 0.;
                for i in 0..rate / 4 + 2000 {
                    assert_eq!(v.frame(), [0.; LANES]);
                    let [a, x, b, c, d] = v.carrier();
                    assert_eq!([a, b, c, d], [0.; 4]);
                    assert!(x.abs() < 0.151);
                    if i >= 2000 && prev <= 0. && x > 0. {
                        rises += 1;
                    }
                    prev = x;
                }
                rises * 4
            };
            assert!((436..=444).contains(&hz(&mut v)));
            v.note(1, TALK, 69, 0);
            assert!((216..=224).contains(&hz(&mut v)));
            v.sustain(1, true);
            v.note(1, TALK, 57, 0);
            v.bend(1, 12.);
            assert!((436..=444).contains(&hz(&mut v)));
            v.sustain(1, false);
            rms(&mut v, 1, 2000);
            assert_eq!(v.carrier(), [0.; LANES]);
            v.stop(1);
        }
    }

    #[test]
    fn stop_with_music_and_carrier_on_same_lane_keeps_buses_separate() {
        let mut v = Voices::new(48_000.);
        v.note(3, TALK, 69, 120);
        v.note(3, SYNTH, 52, 120);
        v.note(2, SYNTH, 52, 120);
        let mut carrier_energy = 0.;
        for _ in 0..2400 {
            let frame = v.frame();
            assert_eq!(frame[3], frame[2]);
            assert_eq!(v.carrier()[2], 0.);
            carrier_energy += v.carrier()[3].powi(2);
        }
        assert!(carrier_energy > 1.);
        v.stop(3);
        rms(&mut v, 3, 1024);
        assert_eq!(v.carrier(), [0.; LANES]);
        assert_eq!(v.frame()[3], 0.);
        assert!(rms(&mut v, 2, 2400) > 0.02);
    }

    #[test]
    fn sample_root_resampling_pitch_and_ownership() {
        let mut v = Voices::new(48_000.);
        let pcm = vec![0.6; 2400].into_boxed_slice();
        let ptr = pcm.as_ptr();
        assert!(v.replace_sample(0, pcm, 24_000.).is_empty());
        v.note(0, SAMPLER, 60, 110);
        v.note(1, SAMPLER, 72, 110);
        assert!(rms(&mut v, 1, 2200) > 0.1);
        rms(&mut v, 1, 700);
        let frame = v.frame();
        assert_eq!(frame[1], 0.);
        assert!(frame[0] > 0.1);
        v.set_sample_rate(24_000.);
        rms(&mut v, 0, 1100);
        assert_eq!(v.active, 0);

        v.note(3, SAMPLER, 48, 127);
        rms(&mut v, 3, 50);
        let old = v.replace_sample(0, Box::default(), 0.);
        assert_eq!(old.as_ptr(), ptr);
        assert_eq!(v.active, 0);
        let rejected = v.replace_sample(255, old, 48_000.);
        assert_eq!(rejected.as_ptr(), ptr);
        let rejected = v.replace_sample(0, rejected, f32::NAN);
        assert_eq!(rejected.as_ptr(), ptr);
        assert!(v.slots[0].user.is_empty());
    }

    #[test]
    fn all_factory_sounds_play_without_files_and_end() {
        let mut v = Voices::new(48_000.);
        for slot in 0..=16 {
            let (mode, key) = if slot == 0 {
                (SAMPLER, 60)
            } else {
                (PADS, 35 + slot)
            };
            v.note(4, mode, key, 120);
            if slot > 0 {
                v.note(4, mode, key, 0);
            }
            let level = rms(&mut v, 4, 1024);
            assert!((0.008..0.5).contains(&level), "slot {slot}, rms {level}");
            v.stop(4);
            rms(&mut v, 4, 500);
        }
        v.note(1, PADS, 39, 127);
        v.note(1, PADS, 38, 127);
        assert_eq!(v.active, 1);
        rms(&mut v, 1, 6000);
        assert_eq!(v.active, 0);
        assert_eq!(v.frame(), [0.; LANES]);
    }

    #[test]
    fn assigned_pad_ignores_key_up_and_bend_and_keeps_native_duration() {
        let mut v = Voices::new(48_000.);
        assert!(v
            .replace_sample(16, vec![0.5; 2400].into_boxed_slice(), 24_000.)
            .is_empty());
        v.bend(4, 12.);
        v.note(4, PADS, 51, 127);
        v.note(4, PADS, 51, 0);
        rms(&mut v, 4, 4200);
        assert!(v.frame()[4] > 0.2);
        rms(&mut v, 4, 1200);
        assert_eq!(v.frame()[4], 0.);
    }

    #[test]
    fn extreme_controls_full_polyphony_and_malformed_input_stay_finite() {
        let mut v = Voices::new(f32::NAN);
        for value in [0., 1., f32::NAN, f32::INFINITY, -1.] {
            v.tone(value);
            v.release(value);
            v.effects(value, value, value, value);
            v.bend(4, value);
            v.set_sample_rate(value);
            v.note(255, 2, 255, 255);
            v.note(3, 2, 255, 255);
            v.stop(128);
            v.sustain(128, true);
            for key in 0..128 {
                v.note(4, TALK, key, 127);
                v.note(key % 4, key % 2, key, 127);
                assert!(v.frame().iter().all(|x| x.is_finite()));
                assert!(v.carrier().iter().all(|x| x.is_finite()));
            }
            assert_eq!(v.active, POLYPHONY);
        }
        for i in 0..LANES {
            v.stop(i as u8);
        }
        rms(&mut v, 4, 2048);
        assert_eq!(v.frame(), [0.; LANES]);
        assert_eq!(v.carrier(), [0.; LANES]);
    }

    #[test]
    fn preset_bank_is_audible_distinct_and_releases() {
        let mut v = Voices::new(48_000.);
        let mut renders = Vec::new();
        v.release(0.);
        for (index, &(family, patch)) in PRESETS.iter().enumerate() {
            assert!(!family.is_empty() && !patch.is_empty());
            assert!(!PRESETS[..index].iter().any(|&(_, n)| n == patch));
            let id = index as u8 + PADS + 1;
            v.note(4, id, 60, 115);
            let audio: Vec<_> = (0..12000).map(|_| v.frame()[4]).collect();
            assert!(audio.iter().all(|x| x.abs() < 1.), "{patch}: peak");
            assert!(audio.iter().any(|x| x.abs() > 0.025), "{patch}: level");
            assert!(!renders.contains(&audio), "{patch}: duplicate");
            renders.push(audio);
            v.note(4, id, 60, 0);
            rms(&mut v, 4, 4096);
            assert_eq!(v.active, 0, "{patch}: stuck key");
            assert_eq!(v.frame(), [0.; LANES]);
        }
        v.note(4, INSTRUMENTS as u8, 60, 127);
        assert_eq!(v.active, 0);
    }

    #[test]
    fn modulation_bends_keys_but_all_three_sends_skip_pads_and_carrier() {
        let mut a = Voices::new(44_100.);
        let mut b = Voices::new(44_100.);
        a.effects(1., 1., 1., 120.);
        for v in [&mut a, &mut b] {
            v.note(1, PADS, 36, 100);
            v.note(1, TALK, 61, 100);
            v.note(2, PADS + 1, 69, 100);
        }
        let mut difference = 0.;
        for frame in 0..44_100 {
            let wet = a.frame();
            let dry = b.frame();
            assert_eq!(wet[1], dry[1]);
            assert_eq!(a.carrier(), b.carrier());
            // Before the first room reflection or delay repeat.
            if frame < 1200 {
                difference += (wet[2] - dry[2]).abs();
            }
        }
        assert!(difference > 1.);
    }

    #[test]
    fn stereo_pads_preserve_opposite_phase_and_trim_to_the_take() {
        let mut v = Voices::new(48_000.);
        let mut a = vec![0.5; 9600];
        for i in (1..4800).step_by(2) {
            a[i] = -0.5;
        }
        let ptr = a.as_ptr();
        assert!(v
            .replace_stereo(16, a.into_boxed_slice(), 24_000., 2400)
            .is_empty());
        v.note(4, PADS, 51, 127);
        for _ in 0..4400 {
            assert_eq!(v.frame(), [0.; LANES]);
            assert_eq!(v.pad_mask(), 1 << 15);
        }
        assert!(v.side()[4] > 0.25);
        for _ in 0..1300 {
            v.frame();
        }
        assert_eq!(v.side(), [0.; LANES]);
        assert_eq!(v.pad_mask(), 0);
        let old = v.replace_sample(16, vec![0.25; 1200].into_boxed_slice(), 48_000.);
        assert_eq!(old.as_ptr(), ptr);
        let rejected = v.replace_stereo(16, old, 48_000., 5000);
        assert_eq!(rejected.as_ptr(), ptr);
        v.note(0, PADS, 51, 127);
        assert!(rms(&mut v, 0, 1000) > 0.1);
        assert_eq!(v.side(), [0.; LANES]);
    }
}
