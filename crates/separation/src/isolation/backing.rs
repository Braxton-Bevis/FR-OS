//! HTDemucs on the vocal-reduced mix. Match the reference 7.8 s training
//! windows with 25% overlap, centered short tails and no random shifts.

use demucs_core::{CHUNK_STRIDE as STRIDE, TRAINING_LENGTH as WINDOW};

use super::spectral::{HOP, SIZE};
use super::{check, projection, zeros};
use crate::htdemucs::{SegmentNet, Stem, HTDEMUCS};

type Stereo = [Vec<f32>; 2];

// A projected sample uses all overlapping analysis windows, plus two
// extra frames either side for the five-frame power smoother.
const GUARD: usize = SIZE.div_ceil(HOP) * HOP + 2 * HOP;
const _: () = assert!(STRIDE.is_multiple_of(HOP) && STRIDE > 2 * GUARD && WINDOW < 2 * STRIDE);

/// Mid-channel normalization across the whole track, as in the lab. Pure
/// side signals get a stereo fallback instead of an almost-zero divisor.
fn normalization([l, r]: [&[f32]; 2]) -> Result<(f32, f32), String> {
    let n = l.len() as f64;
    let mid = || l.iter().zip(r).map(|(&l, &r)| (l as f64 + r as f64) * 0.5);
    let mean = mid().sum::<f64>() / n;
    let mut std = (mid().map(|v| (v - mean).powi(2)).sum::<f64>() / (n - 1.).max(1.)).sqrt();
    if std < 1e-8 {
        let power = l
            .iter()
            .chain(r)
            .map(|&v| (v as f64 - mean).powi(2))
            .sum::<f64>();
        std = (power / (2. * n)).sqrt().max(1e-8);
    }
    if !mean.is_finite() || !std.is_finite() {
        return Err("Nonfinite backing mix".into());
    }
    Ok((mean as f32, std as f32))
}

/// Validate *before* residual projection. Otherwise an empty network
/// prediction reconstructs perfectly by sending the entire mix to Other.
/// Raw source estimates need not sum exactly. Give them 6 dB of latitude,
/// including centered tail padding, and allow truly silent input.
fn check_estimates(input: [&[f32]; 2], prediction: &[Stem]) -> Result<(), String> {
    let [d, b, m, v] = prediction else {
        return Err("Invalid HTDemucs source count".into());
    };
    if prediction.iter().zip(HTDEMUCS.stems).any(|(s, id)| {
        s.id != *id || s.left.len() != input[0].len() || s.right.len() != input[1].len()
    }) {
        return Err("Unexpected HTDemucs output shape or order".into());
    }
    let mut energy = 0.0f64;
    let mut error = 0.0f64;
    for (x, drums, bass, music, vocals) in [
        (&input[0], &d.left, &b.left, &m.left, &v.left),
        (&input[1], &d.right, &b.right, &m.right, &v.right),
    ] {
        for (i, sample) in x.iter().enumerate() {
            let diff = sample - (drums[i] + bass[i] + music[i] + vocals[i]);
            energy += f64::from(*sample).powi(2);
            error += f64::from(diff).powi(2);
        }
    }
    if !energy.is_finite() || !error.is_finite() || error > 0.25 * energy + 1e-7 * WINDOW as f64 {
        return Err("Invalid HTDemucs backing reconstruction".into());
    }
    Ok(())
}

/// A Metal backend can return the correct tensor shape with the entire
/// backing in Other. Recheck a near-empty rhythm prediction on the CPU.
/// The CPU is allowed to confirm a genuinely unaccompanied instrument.
pub struct CheckedGpu<'a>(pub &'a dyn SegmentNet);

pub const CHECK_RHYTHM: &str = "Verify nearly silent drums and bass on CPU";

impl SegmentNet for CheckedGpu<'_> {
    fn separate_segment(&self, left: &[f32], right: &[f32]) -> Result<Vec<Stem>, String> {
        let parts = self.0.separate_segment(left, right)?;
        // Detect damaged GPU tensors here so the caller can retry just
        // this window before any samples enter the overlap accumulator.
        check_estimates([left, right], &parts)?;
        if let [d, b, _, _] = &parts[..] {
            let power =
                |channel: &[f32]| channel.iter().map(|&x| f64::from(x).powi(2)).sum::<f64>();
            let input = power(left) + power(right);
            let rhythm = power(&d.left) + power(&d.right) + power(&b.left) + power(&b.right);
            if input > 1e-6 * left.len() as f64 && rhythm < 1e-5 * input {
                return Err(CHECK_RHYTHM.into());
            }
        }
        Ok(parts)
    }
}

/// Append one prediction to the unprojected tail. A centered short window
/// takes real preceding samples if available, and zeros only beyond the track.
fn append(
    net: &dyn SegmentNet,
    mix: [&[f32]; 2],
    start: usize,
    (mean, std): (f32, f32),
    tile: &mut [Stereo; 3],
) -> Result<(), String> {
    let len = WINDOW.min(mix[0].len() - start);
    let trim = (WINDOW - len) / 2;
    let input = mix.map(|source| {
        let mut x = vec![0.; WINDOW];
        let at = start.saturating_sub(trim);
        let pad = trim.saturating_sub(start);
        for (out, sample) in x[pad..].iter_mut().zip(&source[at..]) {
            *out = (sample - mean) / std;
        }
        x
    });
    let prediction = net.separate_segment(&input[0], &input[1])?;
    check_estimates([&input[0], &input[1]], &prediction)?;
    let overlap = if start == 0 {
        0
    } else {
        (WINDOW - STRIDE).min(len)
    };
    for (part, (dst, stem)) in tile.iter_mut().zip(prediction).enumerate() {
        // Restore DC once to instruments. The fourth estimate was made on
        // the backing and must never be mixed into the isolated vocals.
        let dc = if part == 2 { mean } else { 0. };
        for (out, samples) in dst.iter_mut().zip([stem.left, stem.right]) {
            let from = out.len() - overlap;
            out.resize(from + len, 0.);
            for (i, (value, sample)) in out[from..].iter_mut().zip(&samples[trim..]).enumerate() {
                let next = sample * std + dc;
                // Adjacent triangular weights are O-i and i+1, both positive.
                // Outside the overlap a single estimate has unit weight.
                *value = if i < overlap {
                    let w = (i + 1) as f32 / (WINDOW - STRIDE + 1) as f32;
                    *value * (1. - w) + next * w
                } else {
                    next
                };
            }
        }
    }
    Ok(())
}

/// Return corrected drums and bass only. The cache derives instruments from
/// the original minus those two and vocals, so it needs no fourth timeline.
pub fn rhythm(
    net: &dyn SegmentNet,
    backing_mix: [&[f32]; 2],
    progress: &mut dyn FnMut(usize, usize),
    keep_going: &dyn Fn() -> bool,
) -> Result<[[Vec<f32>; 2]; 2], String> {
    check(keep_going)?;
    let n = backing_mix[0].len();
    if n == 0 || backing_mix[1].len() != n {
        return Err("Invalid backing mix length".into());
    }
    let scale = normalization(backing_mix)?;
    let mut output = [[zeros(n)?, zeros(n)?], [zeros(n)?, zeros(n)?]];
    let mut tile: [Stereo; 3] = Default::default();
    let mut written = 0;
    for (i, start) in (0..n).step_by(STRIDE).enumerate() {
        check(keep_going)?;
        append(net, backing_mix, start, scale, &mut tile)?;
        check(keep_going)?;
        let a = start.saturating_sub(2 * GUARD);
        let b = (start + STRIDE).min(n);
        // Delay one guard of output. Keep twice that much original context
        // plus the unblended overlap for the next pass, all on the STFT grid.
        let mut next: [Stereo; 3] = Default::default();
        let end = if b == n {
            n
        } else {
            for (src, dst) in tile.iter_mut().flatten().zip(next.iter_mut().flatten()) {
                dst.extend_from_slice(&src[b - a - 2 * GUARD..]);
                src.truncate(b - a);
            }
            b - GUARD
        };
        projection::project(backing_mix.map(|c| &c[a..b]), &mut tile, keep_going)?;
        for (dst, src) in output.iter_mut().flatten().zip(tile.iter().flatten()) {
            dst[written..end].copy_from_slice(&src[written - a..end - a]);
        }
        written = end;
        tile = next;
        progress(i + 1, n.div_ceil(STRIDE));
    }
    check(keep_going)?;
    Ok(output)
}

/// One training window, with the same residual correction as the offline
/// pass. Adjacent windows crossfade after both networks have run.
pub(super) fn window(
    net: &dyn SegmentNet,
    mix: [&[f32]; 2],
    keep_going: &dyn Fn() -> bool,
) -> Result<[Stereo; 2], String> {
    debug_assert_eq!(mix[0].len(), WINDOW);
    let mut tile = Default::default();
    append(net, mix, 0, normalization(mix)?, &mut tile)?;
    check(keep_going)?;
    projection::project(mix, &mut tile, keep_going)?;
    let [drums, bass, _] = tile;
    Ok([drums, bass])
}
