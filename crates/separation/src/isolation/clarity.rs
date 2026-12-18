//! Reduce correlated leakage after separation. The same small correction is
//! applied to both channels. Rhythm is already final, so the correction goes
//! between voice and Other only. No model rerun or extra track-length buffer.
use super::{check, Transform, BINS, HOP, PAD, SIZE};
use realfft::num_complex::Complex32;

pub fn refine(
    voice: &mut [Vec<f32>; 2],
    backing: [&[f32]; 2],
    keep: &dyn Fn() -> bool,
) -> Result<(), String> {
    check(keep)?;
    let n = voice[0].len();
    if n == 0 || n != voice[1].len() || backing.iter().any(|x| x.len() != n) {
        return Err("Missing aligned vocal or backing samples".into());
    }
    let mut fft = Transform::new();
    let mut v = [(); 2].map(|_| vec![Complex32::default(); BINS]);
    let mut b = v.clone();
    let mut correction = [(); 2].map(|_| vec![0.; SIZE]);
    let mut gain = vec![0.; SIZE];
    let last = n / HOP;
    for frame in 0..=last {
        if frame % 25 == 0 {
            check(keep)?;
        }
        for ch in 0..2 {
            v[ch].copy_from_slice(fft.analyse(n, frame, |i| voice[ch][i])?);
            b[ch].copy_from_slice(fft.analyse(n, frame, |i| backing[ch][i])?);
        }
        for i in 0..BINS {
            let mut power = 2e-8;
            let mut cross = 0.;
            for ch in 0..2 {
                power += v[ch][i].norm_sqr() + b[ch][i].norm_sqr();
                cross += (v[ch][i] * b[ch][i].conj()).re;
            }
            // Opposite phase is not evidence of bleed. The ratio is
            // bounded by 1/2 and goes to zero with either source alone.
            let amount = (cross / power).clamp(0., 0.5);
            for ch in 0..2 {
                v[ch][i] = amount * (0.15 * v[ch][i] - 0.20 * b[ch][i]);
            }
        }
        for ch in 0..2 {
            fft.bins.copy_from_slice(&v[ch]);
            fft.add(&mut correction[ch])?;
        }
        fft.add_weights(&mut gain);
        // Finalize only samples the next centered FFT will never read.
        let origin = frame * HOP;
        let end = if frame == last { PAD + n - origin } else { HOP };
        for j in PAD.saturating_sub(origin)..end {
            for ch in 0..2 {
                let sample = &mut voice[ch][origin + j - PAD];
                *sample += correction[ch][j] / gain[j];
                if !sample.is_finite() {
                    return Err("Invalid vocal refinement".into());
                }
            }
        }
        for row in correction.iter_mut().chain([&mut gain]) {
            row.copy_within(HOP.., 0);
            row[SIZE - HOP..].fill(0.);
        }
    }
    check(keep)
}
