//! Stereo-linked residual projection. Five frames of power and three of
//! residual suffice to match the centered filter without a song-sized STFT.

use realfft::num_complex::Complex32;

use super::check;
use super::spectral::{Transform, BINS, HOP, PAD, SIZE};

type Stereo = [Vec<f32>; 2];
type Powers = [f32; 3];

/// Keep vocals fixed. Redistribute the difference between the backing mix
/// (original minus vocals) and HTDemucs' drums, bass and other estimates.
/// All signals must share sample zero, 44.1 kHz rate and length. The caller
/// must discard the mutable stems on error or cancellation.
pub fn fuse(
    backing_mix: [&[f32]; 2],
    vocals: Stereo,
    stems: &mut [Stereo],
    keep_going: &dyn Fn() -> bool,
) -> Result<(), String> {
    check(keep_going)?;
    let n = backing_mix[0].len();
    if n == 0
        || backing_mix[1].len() != n
        || stems.len() != 4
        || vocals
            .iter()
            .chain(stems[..3].iter().flatten())
            .any(|x| x.len() != n)
    {
        return Err("Mismatched stem lengths or count".into());
    }
    if vocals.iter().flatten().any(|sample| !sample.is_finite()) {
        return Err("Nonfinite vocal samples".into());
    }
    stems[3] = vocals;
    project(backing_mix, &mut stems[..3], keep_going)
}

/// Correct one complete or guarded interval in place, without allocating
/// unused vocals or retaining instruments after the rhythm is finalized.
pub(super) fn project(
    backing_mix: [&[f32]; 2],
    stems: &mut [Stereo],
    keep_going: &dyn Fn() -> bool,
) -> Result<(), String> {
    let n = backing_mix[0].len();
    let mut fft = Transform::new();
    let mut power = [(); 5].map(|_| vec![[0.; 3]; BINS]);
    let mut residual = [(); 3].map(|_| [(); 2].map(|_| vec![Complex32::default(); BINS]));
    let mut average = vec![[0.; 3]; BINS];
    let mut weights = vec![[0.; 2]; BINS];
    let mut correction = [(); 2].map(|_| [(); 2].map(|_| vec![0.; SIZE]));
    let mut gain = vec![0.; SIZE];

    let last = n / HOP;
    let mut next = 0;
    for frame in 0..=last {
        if frame % 25 == 0 {
            check(keep_going)?;
        }
        // Read two frames ahead *before* writing the oldest samples. All
        // future frames (including the reflected tail) see original estimates.
        while next <= last.min(frame + 2) {
            let row = &mut power[next % 5];
            row.fill([0.; 3]);
            for (ch, mix) in backing_mix.iter().enumerate() {
                for (s, stem) in stems[..3].iter().enumerate() {
                    let bins = fft.analyse(n, next, |i| stem[ch][i])?;
                    for (p, z) in row.iter_mut().zip(bins) {
                        p[s] += 0.5 * z.norm_sqr();
                    }
                }
                let bins = fft.analyse(n, next, |i| {
                    mix[i] - (stems[0][ch][i] + stems[1][ch][i] + stems[2][ch][i])
                })?;
                residual[next % 3][ch].copy_from_slice(bins);
            }
            next += 1;
        }
        linked_weights(&power, frame, last, &mut average, &mut weights);
        for (s, stereo) in correction.iter_mut().enumerate() {
            for (dest, spec) in stereo.iter_mut().zip(&residual[frame % 3]) {
                for ((out, z), w) in fft.bins.iter_mut().zip(spec).zip(&weights) {
                    *out = z * w[s];
                }
                fft.add(dest)?;
            }
        }
        fft.add_weights(&mut gain);

        // The next frame begins one hop later. Samples before it are final.
        // On the last frame, also drain the remaining unpadded tail.
        let origin = frame * HOP;
        let first = PAD.saturating_sub(origin);
        let end = if frame == last { PAD + n - origin } else { HOP };
        for j in first..end {
            let i = origin + j - PAD;
            for (ch, mix) in backing_mix.iter().enumerate() {
                let drums = stems[0][ch][i] + correction[0][ch][j] / gain[j];
                let bass = stems[1][ch][i] + correction[1][ch][j] / gain[j];
                let other = mix[i] - (drums + bass);
                if !other.is_finite() {
                    return Err("Nonfinite stem projection".into());
                }
                stems[0][ch][i] = drums;
                stems[1][ch][i] = bass;
                stems[2][ch][i] = other;
            }
        }
        for buf in correction.iter_mut().flatten().chain([&mut gain]) {
            buf.copy_within(HOP.., 0);
            buf[SIZE - HOP..].fill(0.);
        }
    }
    check(keep_going)
}

/// Nearest-edge 5-frame × 3-bin mean power, identical on both channels.
/// Assign a silent neighborhood to "other" by using a tiny prior on it.
fn linked_weights(
    power: &[Vec<Powers>; 5],
    frame: usize,
    last: usize,
    average: &mut [Powers],
    weights: &mut [[f32; 2]],
) {
    let rows = [0, 1, 2, 3, 4].map(|i| &power[(frame + i).saturating_sub(2).min(last) % 5]);
    for (i, values) in average.iter_mut().enumerate() {
        for (s, y) in values.iter_mut().enumerate() {
            *y = (rows.iter().map(|row| row[i][s] as f64).sum::<f64>() / 5.) as f32;
        }
    }
    for (i, w) in weights.iter_mut().enumerate() {
        let left = average[i.saturating_sub(1)];
        let mid = average[i];
        let right = average[(i + 1).min(BINS - 1)];
        let [d, b, o] =
            [0, 1, 2].map(|s| ((left[s] as f64 + mid[s] as f64 + right[s] as f64) / 3.) as f32);
        let sum = d + b + (o + 1e-8);
        *w = [d / sum, b / sum];
    }
}
