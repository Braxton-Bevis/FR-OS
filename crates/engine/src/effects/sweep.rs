//! Bipolar Sweep. The left side is a stereo-linked downward gate, the
//! right side progressively narrows a unity-peak band-pass. No delay line.
use super::Svf;

#[derive(Default)]
pub(super) struct Sweep {
    band: Svf,
    envelope: f32,
    decay: f32,
    threshold: f32,
    attack: f32,
    release: f32,
    reduction: f32,
    gate_depth: f32,
    band_depth: f32,
    wet: f32,
}

impl Sweep {
    pub fn prepare(&mut self, rate: f32, colour: f32, level: f32) {
        // Both middle positions of a 7-bit knob are dry.
        let side = 2.0 * colour.clamp(0., 1.) - 1.;
        let amount = ((side.abs() - 0.01) / 0.99).max(0.);
        let left = if side < 0. { amount } else { 0. };
        let right = if side > 0. { amount } else { 0. };
        self.decay = (-1. / (rate * (0.075 - 0.063 * left))).exp();
        self.attack = 1. - (-1. / (rate * 0.0008)).exp();
        self.release = 1. - (-1. / (rate * 0.004)).exp();
        self.threshold = 10f32.powf((-64. + 56. * left) / 20.);
        self.gate_depth = level * (left * 3.).min(1.);
        self.band_depth = level * (right * 3.).min(1.);
        self.band.set(rate, 1000., 0.055 * 80f32.powf(right));
    }

    #[inline]
    pub fn process(&mut self, x: [f32; 2]) -> [f32; 2] {
        self.envelope = (self.envelope * self.decay).max(x[0].abs()).max(x[1].abs());
        // Soft knee and separate attack/release avoid chatter on quiet tails.
        let open = ((self.envelope / self.threshold - 0.55) / 0.9).clamp(0., 1.);
        let target = self.gate_depth * (1. - open * open * (3. - 2. * open));
        let rate = if target < self.reduction {
            self.attack
        } else {
            self.release
        };
        self.reduction += rate * (target - self.reduction);
        self.wet += self.release * (self.band_depth - self.wet);
        let bp = self.band.process(x)[1];
        if self.reduction < 1e-6 && self.wet < 1e-6 {
            return x;
        }
        std::array::from_fn(|c| {
            (x[c] + self.wet * (self.band.k * bp[c] - x[c])) * (1. - self.reduction)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn gain(knob: f32, frequency: f32, amplitude: f32) -> f32 {
        let mut fx = Sweep::default();
        fx.prepare(48_000., knob, 1.);
        let mut sum = 0.;
        for i in 0..24000 {
            let sample = amplitude * (std::f32::consts::TAU * frequency * i as f32 / 48000.).sin();
            let y = fx.process([sample, -sample]);
            assert_eq!(y[0], -y[1]);
            if i >= 12000 {
                sum += y[0] * y[0];
            }
        }
        (sum / 6000.).sqrt() / amplitude
    }

    #[test]
    fn gate_preserves_attacks_and_closes_on_quiet_audio() {
        assert!(gain(0., 200., 0.05) < 0.01);
        assert!(gain(0., 200., 0.9) > 0.98);
    }

    #[test]
    fn passband_narrows_around_the_mids() {
        assert!(gain(1., 1000., 0.5) > 0.98);
        for f in [80., 10000.] {
            assert!(gain(1., f, 0.5) < 0.05);
            assert!(gain(0.7, f, 0.5) > gain(1., f, 0.5));
        }
    }

    #[test]
    fn center_and_zero_level_are_transparent() {
        for (knob, amount) in [
            (0.5, 1.),
            (63. / 127., 1.),
            (64. / 127., 1.),
            (1., 0.),
            (0., 0.),
        ] {
            let mut fx = Sweep::default();
            fx.prepare(44_100., knob, amount);
            assert_eq!(fx.process([0.23, -0.45]), [0.23, -0.45]);
        }
    }
}
