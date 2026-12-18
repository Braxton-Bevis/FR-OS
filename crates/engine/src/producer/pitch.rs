//! Single-voice melody follower for a separated stem. Uses the difference
//! function and cumulative mean normalization from de Cheveigné & Kawahara,
//! [YIN (2002)](https://doi.org/10.1121/1.1458024), with rolling sums and a
//! MIDI gate. A chord, dense backing track or breath has no reliable single
//! pitch. Prefer an isolated lead, and feed silence while the stem is paused.
//!
//! The supported range is C2–B5. At 48 kHz we measure 120 samples at 8 kHz,
//! allow 128 samples of history and confirm on a second hop (~40 ms at start).
//! Each input does constant filter work, each decimated sample updates 128
//! differences, and every 40th decimated sample can scan those once. All
//! storage is inline. There is no FFT, heap, queue, or audio output here.

const WINDOW: usize = 120;
const MAX_LAG: usize = 128;
const HOP: usize = 40;
const HISTORY: usize = 256;
const MASK: usize = HISTORY - 1;

pub(super) struct Detector {
    rate: f32,
    stride: usize,
    dc_k: f32,
    lp_k: f32,
    dc: f32,
    low: [f32; 3],
    bucket: f32,
    count: usize,
    ring: [f32; HISTORY],
    head: usize,
    // f64 accumulation prevents drift on long takes with loud/quiet passages.
    power: f64,
    difference: [f64; MAX_LAG + 1],
    current: Option<u8>,
    candidate: Option<u8>,
    missed: u8,
}

impl Default for Detector {
    fn default() -> Self {
        Self {
            rate: 0.,
            stride: 1,
            dc_k: 0.,
            lp_k: 0.,
            dc: 0.,
            low: [0.; 3],
            bucket: 0.,
            count: 0,
            ring: [0.; HISTORY],
            head: 0,
            power: 0.,
            difference: [0.; MAX_LAG + 1],
            current: None,
            candidate: None,
            missed: 0,
        }
    }
}

impl Detector {
    /// Discard the history and gate, e.g. after a seek or stem switch.
    /// The caller should separately release its previous carrier note.
    pub(super) fn reset(&mut self) {
        *self = Self::default();
    }

    /// Consume one mono frame. None keeps the previous target. A new
    /// (key, velocity) replaces it, and (key, 0) closes the gate once.
    #[inline]
    pub(super) fn push(&mut self, sample: f32, rate: f32) -> Option<(u8, u8)> {
        if self.rate != rate || rate == 0. {
            let off = self.current.map(|n| (n, 0));
            if !(8000.0..=192000.0).contains(&rate) {
                if self.rate != 0. {
                    self.reset();
                }
                return off;
            }
            self.reset();
            self.rate = rate;
            self.stride = (rate / 8000.).ceil() as usize;
            let k = -std::f32::consts::TAU / rate;
            self.dc_k = 1. - (k * 35.).exp();
            self.lp_k = 1. - (k * 1600.).exp();
            if off.is_some() {
                return off;
            }
        }

        let mut x = if sample.is_finite() {
            sample.clamp(-2., 2.)
        } else {
            0.
        };
        self.dc += self.dc_k * (x - self.dc);
        x -= self.dc;
        for s in &mut self.low {
            *s += self.lp_k * (x - *s);
            x = *s;
        }
        self.bucket += x;
        self.count += 1;
        if self.count < self.stride {
            return None;
        }
        self.count = 0;
        let sample = self.bucket / self.stride as f32;
        self.bucket = 0.;
        self.update(sample)
    }

    fn update(&mut self, x: f32) -> Option<(u8, u8)> {
        let i = self.head & MASK;
        let j = i.wrapping_sub(WINDOW) & MASK;
        let old = self.ring[j];
        self.ring[i] = x;
        self.power += f64::from(x * x) - f64::from(old * old);
        for lag in 1..=MAX_LAG {
            let add = x - self.ring[i.wrapping_sub(lag) & MASK];
            let remove = old - self.ring[j.wrapping_sub(lag) & MASK];
            self.difference[lag] += f64::from(add * add) - f64::from(remove * remove);
        }
        self.head = self.head.wrapping_add(1);
        if self.head < WINDOW + MAX_LAG || !self.head.is_multiple_of(HOP) {
            return None;
        }

        let power = (self.power / WINDOW as f64) as f32;
        let floor = if self.current.is_some() { 0.002 } else { 0.004 };
        let quiet = power < floor * floor;
        let pitch = if quiet { None } else { self.estimate() };
        if let Some(midi) = pitch {
            self.missed = 0;
            // Keep a note through small vibrato. Confirm a new target on
            // the next hop, tolerating a small drift across a rounding edge.
            if self.current.is_some_and(|n| (midi - n as f32).abs() < 0.70) {
                self.candidate = None;
                return None;
            }
            if let Some(n) = self.candidate.filter(|n| (midi - *n as f32).abs() < 0.60) {
                self.current = Some(n);
                self.candidate = None;
                let velocity = (power.sqrt().sqrt() * 175.).clamp(1., 127.) as u8;
                return Some((n, velocity));
            }
            self.candidate = Some(midi.round() as u8);
        } else {
            self.candidate = None;
            self.missed = self.missed.saturating_add(1);
            // Bridge short unvoiced gaps but stop promptly on silence.
            if self.missed >= if quiet { 2 } else { 5 } {
                return self.current.take().map(|n| (n, 0));
            }
        }
        None
    }

    fn estimate(&self) -> Option<f32> {
        let d = &self.difference;
        let mut cumulative = d[1];
        let mut period = 0.;
        let mut threshold = 0.18;
        for lag in 2..MAX_LAG {
            let (left, mid, right) = (d[lag - 1], d[lag], d[lag + 1]);
            cumulative += mid;
            if left <= mid || mid > right || cumulative <= 1e-12 {
                continue;
            }
            // Parabolic refinement of each trough before thresholding
            // keeps fractional periods accurate near the top of the range.
            let delta = (left - right) * 0.5 / (left + right - 2. * mid);
            let trough = mid - (left - right) * delta * 0.25;
            let residual = trough * lag as f64 / cumulative;
            if residual < threshold {
                period = lag as f64 + delta;
                // The same interpolation error occupies more of a short
                // period. Allow a little more residual on high notes.
                if residual < (5. / (period * period)).clamp(0.06, 0.1) {
                    break;
                }
                // An unusually strong second harmonic can make a half
                // period plausible. Only switch for a much better trough.
                threshold = residual * 0.3;
            }
        }
        if period == 0. {
            return None;
        }
        let hz = self.rate / (self.stride as f32 * period as f32);
        if !(63.6..=1016.).contains(&hz) {
            return None;
        }
        Some(69. + 12. * (hz / 440.).log2())
    }
}

#[cfg(test)]
mod tests {
    use super::Detector;
    use std::f32::consts::TAU;

    fn play(d: &mut Detector, rate: f32, ms: u32, mut x: impl FnMut(f32) -> f32) -> Vec<(u8, u8)> {
        (0..(rate as usize * ms as usize / 1000))
            .filter_map(|i| d.push(x(i as f32 / rate), rate))
            .collect()
    }
    fn noise() -> impl FnMut() -> f32 {
        let mut seed = 411709u32;
        move || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed as i32 as f32 / i32::MAX as f32
        }
    }

    #[test]
    fn every_note_c2_through_b5_locks_once_at_different_audio_rates() {
        fn assert_send<T: Send>() {}
        assert_send::<Detector>();
        for rate in [44100., 48000., 96000.] {
            for key in 36..=83 {
                let mut d = Detector::default();
                let f = 440. * 2f32.powf((key as f32 - 69.) / 12.);
                let on = play(&mut d, rate, 60, |t| 0.15 * (t * f * TAU).sin());
                assert!(
                    matches!(on.as_slice(), [(k, 1..=127)] if *k == key),
                    "{rate} Hz key {key}: {on:?}"
                );
                assert_eq!(
                    play(&mut d, rate, 55, |_| 0.),
                    [(key, 0)],
                    "{rate} Hz key {key}"
                );
            }
        }
    }

    #[test]
    fn weak_fundamental_beneath_a_loud_second_harmonic_avoids_octave_jumps() {
        for rate in [44100., 48000.] {
            for key in 36..=83 {
                let mut d = Detector::default();
                let f = 440. * 2f32.powf((key as f32 - 69.) / 12.);
                let notes = play(&mut d, rate, 180, |t| {
                    let phase = TAU * f * t;
                    0.046 * phase.sin() + 0.2 * (2. * phase).sin()
                });
                assert!(
                    matches!(notes.as_slice(), [(k, 1..=127)] if *k == key),
                    "{rate} Hz key {key}: {notes:?}"
                );
            }
        }
    }

    #[test]
    fn no_phantom_trigger_on_silence_dc_noise_or_invalid_audio() {
        let mut d = Detector::default();
        let mut n = noise();
        for x in [0., 0.38, f32::NAN, f32::INFINITY] {
            assert!(play(&mut d, 48000., 150, |_| x).is_empty());
        }
        assert!(play(&mut d, 48000., 1000, |_| n() * 0.25).is_empty());
        assert!(play(&mut d, 48000., 250, |t| 0.002 * (t * 440. * TAU).sin()).is_empty());
    }

    #[test]
    fn finds_missing_fundamental_and_resists_noise_and_vibrato() {
        let mut d = Detector::default();
        let mut n = noise();
        let on = play(&mut d, 48000., 900, |t| {
            let p = TAU * 220. * t + (TAU * 5. * t).sin() * 1.2;
            0.1 * (2. * p).sin() + 0.055 * (3. * p).sin() + 0.025 * n()
        });
        assert!(matches!(on.as_slice(), [(57, 1..=127)]), "{on:?}");
        assert_eq!(play(&mut d, 48000., 120, |_| 0.1 * n()), [(57, 0)]);
    }

    #[test]
    fn follows_changes_without_double_attacks_then_retriggers_after_rest() {
        let mut d = Detector::default();
        for (freq, key) in [(329.63, 64), (220., 57), (440., 69), (293.66, 62)] {
            let on = play(&mut d, 48000., 180, |t| 0.24 * (TAU * freq * t).sin());
            assert!(
                matches!(on.as_slice(), [(k,1..=127)] if *k==key),
                "key {key}: {on:?}"
            );
        }
        assert_eq!(play(&mut d, 48000., 120, |_| 0.), [(62, 0)]);
        let again = play(&mut d, 48000., 80, |t| 0.05 * (TAU * 293.66 * t).sin());
        assert!(matches!(again.as_slice(), [(62, 1..=127)]), "{again:?}");
    }

    #[test]
    fn rate_changes_release_old_key_and_reset_clears_history() {
        let mut d = Detector::default();
        let tone = |t: f32| 0.1 * (TAU * 110. * t).sin();
        let first = play(&mut d, 48000., 80, tone);
        assert!(matches!(first.as_slice(), [(45, 1..=127)]));
        assert_eq!(d.push(0., 44100.), Some((45, 0)));
        assert!(matches!(
            play(&mut d, 44100., 80, tone).as_slice(),
            [(45, 1..=127)]
        ));
        assert_eq!(d.push(0., f32::NAN), Some((45, 0)));
        assert_eq!(d.push(0., 0.), None);
        assert!(matches!(
            play(&mut d, 44100., 80, tone).as_slice(),
            [(45, 1..=127)]
        ));
        d.reset();
        assert!(play(&mut d, 44100., 120, |_| 0.).is_empty());
    }
}
