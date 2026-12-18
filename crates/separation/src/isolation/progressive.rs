//! Prepare the cue first. Each window gets one Kim Vocal 2 pass, one
//! HTDemucs pass on the backing, then stereo-linked residual correction.
//! Only finalized samples are published. A seek can reprioritize the next
//! window without changing the rendered result.
use std::{ops::Range, path::Path};

use super::{backing, blend_in, check, open, refine, zeros, Workspace, BLOCK, RATE};
use crate::htdemucs::SegmentNet;

pub const WINDOW: usize = demucs_core::TRAINING_LENGTH;
const STEP: usize = WINDOW - RATE * 3 / 2;
const FADE: usize = RATE * 3 / 5;
const _: () = assert!(WINDOW <= BLOCK && STEP > 4 * FADE && WINDOW - STEP > 2 * FADE);

type Stereo = [Vec<f32>; 2];
/// Drums, bass and voice. Subtract these from the source for instruments.
pub type Parts = [Stereo; 3];

struct Plan {
    starts: Vec<usize>,
    cuts: Vec<usize>,
    done: Vec<bool>,
}

impl Plan {
    fn new(n: usize) -> Self {
        let span = n - WINDOW;
        let steps = span.div_ceil(STEP);
        let starts: Vec<_> = (0..=steps)
            .map(|i| (i as u128 * span as u128 / steps.max(1) as u128) as usize)
            .collect();
        // Only the central 1.2 seconds of a join are crossfaded. Even a
        // short final interval has full model context and no triple overlap.
        let cuts = std::iter::once(0)
            .chain(starts.windows(2).map(|w| (w[0] + WINDOW + w[1]) / 2))
            .chain(std::iter::once(n))
            .collect();
        Self {
            starts,
            cuts,
            done: vec![false; steps + 1],
        }
    }

    fn next(&self, at: usize) -> usize {
        let n = self.done.len();
        let pivot = self.cuts[1..n].partition_point(|&k| k.saturating_add(FADE) <= at);
        (pivot..n).chain(0..pivot).find(|&k| !self.done[k]).unwrap()
    }

    fn add(&mut self, i: usize, dst: &mut Parts, src: Parts, ramp: &[f32]) -> Range<usize> {
        let last = i + 1 == self.done.len();
        let a = self.cuts[i];
        let b = self.cuts[i + 1];
        let start = if i == 0 { a } else { a - FADE };
        let end = if last { b } else { b + FADE };
        for (out, input) in dst.iter_mut().flatten().zip(src.into_iter().flatten()) {
            let audio = &input[start - self.starts[i]..end - self.starts[i]];
            for (k, (x, y)) in out[start..end].iter_mut().zip(audio).enumerate() {
                let w = if i != 0 && k < ramp.len() {
                    ramp[k]
                } else if !last && end - start - k <= ramp.len() {
                    1.0 - ramp[ramp.len() - (end - start - k)]
                } else {
                    1.0
                };
                *x += y * w;
            }
        }
        self.done[i] = true;
        let first = if i == 0 || self.done[i - 1] {
            start
        } else {
            a + FADE
        };
        let stop = if last || self.done[i + 1] {
            end
        } else {
            b - FADE
        };
        first..stop
    }
}

/// Only Ready exposes audio. Loading and vocal milestones can advance
/// progress while the first HTDemucs prediction is still pending.
pub enum Stage<'a> {
    Loaded,
    Vocals(usize, usize),
    Ready(Range<usize>, &'a Parts, usize, usize),
}

/// Ready receives disjoint, immutable intervals at 44.1 kHz. Return the
/// playhead for the next iteration, using the same time base.
pub fn separate(
    weights: &Path,
    net: &dyn SegmentNet,
    mix: [&[f32]; 2],
    from: usize,
    studio: bool,
    keep: &dyn Fn() -> bool,
    mut report: impl FnMut(Stage<'_>) -> Result<usize, String>,
) -> Result<Parts, String> {
    check(keep)?;
    let mut model = open(weights)?;
    let mut work = Workspace::new()?;
    report(Stage::Loaded)?;
    render_watched(
        mix,
        from,
        keep,
        report,
        |ch| {
            blend_in(&mut work, ch, &mut |_, _| {}, keep, |x, y| {
                model.predict(x, y)
            })
        },
        net,
        studio,
    )
}

#[cfg(test)]
pub(super) fn render(
    mix: [&[f32]; 2],
    at: usize,
    keep: &dyn Fn() -> bool,
    mut ready: impl FnMut(Range<usize>, &Parts, usize, usize) -> Result<usize, String>,
    vocal: impl FnMut([&[f32]; 2]) -> Result<Stereo, String>,
    net: &dyn SegmentNet,
    studio: bool,
) -> Result<Parts, String> {
    render_watched(
        mix,
        at,
        keep,
        |stage| match stage {
            Stage::Ready(span, parts, step, count) => ready(span, parts, step, count),
            _ => Ok(at),
        },
        vocal,
        net,
        studio,
    )
}

pub(super) fn render_watched(
    mix: [&[f32]; 2],
    mut at: usize,
    keep: &dyn Fn() -> bool,
    mut report: impl FnMut(Stage<'_>) -> Result<usize, String>,
    mut vocal: impl FnMut([&[f32]; 2]) -> Result<Stereo, String>,
    net: &dyn SegmentNet,
    studio: bool,
) -> Result<Parts, String> {
    let n = mix[0].len();
    if n < WINDOW || mix[1].len() != n {
        return Err("Invalid HQ window input".into());
    }
    let mut plan = Plan::new(n);
    let stereo = || Ok::<_, String>([zeros(n)?, zeros(n)?]);
    let mut output = [stereo()?, stereo()?, stereo()?];
    let ramp: Vec<_> = (0..2 * FADE)
        .map(|k| {
            (std::f32::consts::FRAC_PI_2 * k as f32 / (2 * FADE - 1) as f32)
                .sin()
                .powi(2)
        })
        .collect();
    let count = plan.starts.len();
    for step in 1..=count {
        check(keep)?;
        let i = plan.next(at.min(n - 1));
        let pos = plan.starts[i];
        let a = pos
            .saturating_sub((BLOCK - WINDOW) / 2)
            .min(n.saturating_sub(BLOCK));
        let mut voice = vocal(mix.map(|ch| &ch[a..(a + BLOCK).min(n)]))?;
        check(keep)?;
        report(Stage::Vocals(step, count))?;
        check(keep)?;
        let mut backing = [zeros(WINDOW)?, zeros(WINDOW)?];
        for ((dest, original), v) in backing.iter_mut().zip(mix).zip(&mut voice) {
            let trim = pos - a;
            v.copy_within(trim..trim + WINDOW, 0);
            v.truncate(WINDOW);
            for ((x, y), z) in dest.iter_mut().zip(&original[pos..]).zip(v) {
                *x = y - *z;
            }
        }
        let [drums, bass] = backing::window(net, [&backing[0], &backing[1]], keep)?;
        check(keep)?;
        if studio {
            refine(&mut voice, [&backing[0], &backing[1]], keep)?;
        }
        let parts = [drums, bass, voice];
        if parts.iter().flatten().flatten().any(|x| !x.is_finite()) {
            return Err("Nonfinite HQ prediction".into());
        }
        let stable = plan.add(i, &mut output, parts, &ramp);
        at = report(Stage::Ready(stable, &output, step, count))?;
    }
    check(keep)?;
    Ok(output)
}
