//! Model STFT. Unlike Spleeter's, frame zero is centered on sample zero.
//! Both passes use a periodic Hann. At hop 441 the overlap gain varies.

use std::sync::Arc;

use realfft::num_complex::Complex32;
use realfft::{ComplexToReal, RealFftPlanner, RealToComplex};

pub(super) const SIZE: usize = 2048;
pub(super) const PAD: usize = SIZE / 2;
pub(super) const BINS: usize = PAD + 1;
pub(super) const HOP: usize = 441;

/// NumPy reflect padding excludes endpoints and repeats on very short clips.
pub(super) fn reflected(i: usize, n: usize) -> usize {
    if i < n {
        return i;
    }
    if n == 1 {
        return 0;
    }
    let period = 2 * (n - 1);
    let at = i % period;
    at.min(period - at)
}

pub(super) struct Transform {
    forward: Arc<dyn RealToComplex<f32>>,
    inverse: Arc<dyn ComplexToReal<f32>>,
    window: Vec<f32>,
    time: Vec<f32>,
    scratch: Vec<Complex32>,
    pub bins: Vec<Complex32>,
}

impl Transform {
    pub fn new() -> Self {
        let mut planner = RealFftPlanner::new();
        let forward = planner.plan_fft_forward(SIZE);
        let inverse = planner.plan_fft_inverse(SIZE);
        let scratch = forward.get_scratch_len().max(inverse.get_scratch_len());
        Self {
            forward,
            inverse,
            window: (0..SIZE)
                .map(|i| {
                    (0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / SIZE as f64).cos()) as f32
                })
                .collect(),
            time: vec![0.; SIZE],
            scratch: vec![Complex32::default(); scratch],
            bins: vec![Complex32::default(); BINS],
        }
    }

    /// Read one centered frame, reusing all FFT scratch space.
    pub fn analyse(
        &mut self,
        n: usize,
        frame: usize,
        sample: impl Fn(usize) -> f32,
    ) -> Result<&[Complex32], String> {
        let center = frame * HOP;
        let pairs = self.time.iter_mut().zip(&self.window);
        if center >= PAD && center + PAD <= n {
            let start = center - PAD;
            for (i, (x, w)) in pairs.enumerate() {
                *x = sample(start + i) * w;
            }
        } else {
            for (i, (x, w)) in pairs.enumerate() {
                *x = sample(reflected((center + i).abs_diff(PAD), n)) * w;
            }
        }
        self.forward
            .process_with_scratch(&mut self.time, &mut self.bins, &mut self.scratch)
            .map_err(|e| e.to_string())?;
        Ok(&self.bins)
    }

    /// Add one inverse frame at the start of dst. DC and Nyquist are real.
    pub fn add(&mut self, dst: &mut [f32]) -> Result<(), String> {
        self.bins[0].im = 0.;
        self.bins[BINS - 1].im = 0.;
        self.inverse
            .process_with_scratch(&mut self.bins, &mut self.time, &mut self.scratch)
            .map_err(|e| e.to_string())?;
        for ((y, x), w) in dst.iter_mut().zip(&self.time).zip(&self.window) {
            *y += x * (1. / SIZE as f32) * w;
        }
        Ok(())
    }

    pub fn add_weights(&self, dst: &mut [f32]) {
        for (y, w) in dst.iter_mut().zip(&self.window) {
            *y += w * w;
        }
    }
}
