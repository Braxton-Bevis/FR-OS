//! Offline high-isolation pass at 44.1 kHz. Run only on a separation worker.
//! First isolate voice, release its model, then separate the backing with
//! [`rhythm`] using HTDemucs and stereo-linked residual correction.

mod backing;
mod clarity;
pub use clarity::refine;
pub mod progressive;
mod projection;
mod spectral;

use std::ffi::{c_char, c_void, CString};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::ptr::NonNull;

use crate::htdemucs::STOPPED;
use spectral::{reflected, Transform, BINS, HOP, PAD, SIZE};

pub use backing::{rhythm, CheckedGpu, CHECK_RHYTHM};
pub use projection::fuse;

const RATE: usize = crate::SAMPLE_RATE as usize;
const BLOCK: usize = 8 * RATE;
const STEP: usize = 4 * RATE;
const FADE: usize = 3 * RATE / 2;
const FRAMES: usize = 1 + BLOCK / HOP;
// [801 frames, 1025 bins, L/R, real/imaginary]
const VALUES: usize = FRAMES * BINS * 4;

unsafe extern "C" {
    fn fr_mel_create(path: *const c_char) -> *mut c_void;
    fn fr_mel_predict(ctx: *mut c_void, input: *const f32, output: *mut f32) -> i32;
    fn fr_mel_free(ctx: *mut c_void);
}

struct Model(NonNull<c_void>);

impl Drop for Model {
    fn drop(&mut self) {
        // SAFETY: this handle came from fr_mel_create and has one owner.
        unsafe { fr_mel_free(self.0.as_ptr()) }
    }
}

impl Model {
    fn predict(&mut self, input: &[f32], output: &mut [f32]) -> Result<(), String> {
        if input.len() != VALUES || output.len() != VALUES {
            return Err("Incorrect vocal tensor size".into());
        }
        // SAFETY: both slices live through this synchronous call, are disjoint,
        // and contain exactly one full stereo complex spectrogram each.
        let status =
            unsafe { fr_mel_predict(self.0.as_ptr(), input.as_ptr(), output.as_mut_ptr()) };
        if status != 0 {
            return Err(format!("Vocal prediction failed ({status})"));
        }
        Ok(())
    }
}

fn check(keep_going: &dyn Fn() -> bool) -> Result<(), String> {
    if keep_going() {
        Ok(())
    } else {
        Err(STOPPED.into())
    }
}

fn zeros(n: usize) -> Result<Vec<f32>, String> {
    let mut buffer = Vec::new();
    buffer.try_reserve_exact(n).map_err(|e| e.to_string())?;
    buffer.resize(n, 0.);
    Ok(buffer)
}

/// One full-length stereo vocal estimate. The model is released on return,
/// including on cancellation, before a worker starts the backing model.
pub fn vocals(
    path: &Path,
    channels: [&[f32]; 2],
    progress: &mut dyn FnMut(usize, usize),
    keep_going: &dyn Fn() -> bool,
) -> Result<[Vec<f32>; 2], String> {
    check(keep_going)?;
    if channels[0].is_empty() || channels[0].len() != channels[1].len() {
        return Err("Expected equal, nonempty stereo audio".into());
    }
    let mut model = open(path)?;
    blend(channels, progress, keep_going, |x, y| model.predict(x, y))
}

fn open(path: &Path) -> Result<Model, String> {
    let path = CString::new(path.as_os_str().as_bytes()).map_err(|e| e.to_string())?;
    // SAFETY: the path is NUL-terminated and alive through model destruction.
    let handle = unsafe { fr_mel_create(path.as_ptr()) };
    Ok(Model(
        NonNull::new(handle).ok_or("Could not load vocal model")?,
    ))
}

// A fresh prediction overwrites both spectra. Keep the FFT plan,
// normalization and scratch buffers for all windows in one worker job.
struct Workspace {
    input: Vec<f32>,
    output: Vec<f32>,
    temp: Vec<f32>,
    gain: Vec<f32>,
    total: Vec<f32>,
    fft: Transform,
    ramp: Vec<f32>,
}
impl Workspace {
    fn new() -> Result<Self, String> {
        let input = zeros(VALUES)?;
        let output = zeros(VALUES)?;
        let temp = zeros(BLOCK + SIZE)?;
        let mut gain = zeros(BLOCK + SIZE)?;
        let total = zeros(BLOCK)?;
        let fft = Transform::new();
        for frame in 0..FRAMES {
            fft.add_weights(&mut gain[frame * HOP..]);
        }
        let ramp: Vec<f32> = (0..FADE)
            .map(|i| {
                (std::f32::consts::FRAC_PI_2 * i as f32 / (FADE - 1) as f32)
                    .sin()
                    .powi(2)
            })
            .collect();

        Ok(Self {
            input,
            output,
            temp,
            gain,
            total,
            fft,
            ramp,
        })
    }
}
fn blend(
    channels: [&[f32]; 2],
    progress: &mut dyn FnMut(usize, usize),
    keep_going: &dyn Fn() -> bool,
    predict: impl FnMut(&[f32], &mut [f32]) -> Result<(), String>,
) -> Result<[Vec<f32>; 2], String> {
    check(keep_going)?;
    blend_in(
        &mut Workspace::new()?,
        channels,
        progress,
        keep_going,
        predict,
    )
}

fn blend_in(
    work: &mut Workspace,
    channels: [&[f32]; 2],
    progress: &mut dyn FnMut(usize, usize),
    keep_going: &dyn Fn() -> bool,
    mut predict: impl FnMut(&[f32], &mut [f32]) -> Result<(), String>,
) -> Result<[Vec<f32>; 2], String> {
    check(keep_going)?;
    let n = channels[0].len();
    let mut result = [zeros(n)?, zeros(n)?];
    let Workspace {
        input,
        output,
        temp,
        gain,
        total,
        fft,
        ramp,
    } = work;
    total.fill(0.);
    // Equal spacing lands the final window at the end without a duplicate.
    let span = n.saturating_sub(BLOCK);
    let steps = span.div_ceil(STEP);
    let offset = |i: usize| (i as u128 * span as u128 / steps.max(1) as u128) as usize;
    let len = n.min(BLOCK);
    for i in 0..=steps {
        check(keep_going)?;
        let start = offset(i);
        let end = start + len;
        for (frame, row) in input
            .as_chunks_mut::<{ BINS * 4 }>()
            .0
            .iter_mut()
            .enumerate()
        {
            for (ch, samples) in channels.iter().enumerate() {
                // A short recording is first reflected to 8 s. Center padding
                // then reflects the edges of that block independently.
                let bins = fft.analyse(BLOCK, frame, |j| samples[start + reflected(j, len)])?;
                for (pair, z) in row.as_chunks_mut::<4>().0.iter_mut().zip(bins) {
                    pair[2 * ch] = z.re;
                    pair[2 * ch + 1] = z.im;
                }
            }
        }
        check(keep_going)?;
        if input.iter().any(|v| !v.is_finite()) {
            return Err("Nonfinite vocal input".into());
        }
        predict(input, output)?;
        check(keep_going)?;
        if output.iter().any(|v| !v.is_finite()) {
            return Err("Nonfinite vocal prediction".into());
        }

        // Reuse the now-unused input buffer for the block's blend weights.
        let weights = &mut input[..len];
        weights.fill(1.);
        if start > 0 {
            weights[..FADE].copy_from_slice(ramp);
        }
        if end < n {
            for (weight, value) in weights.iter_mut().rev().zip(ramp.iter()) {
                *weight *= value;
            }
        }
        for (sum, w) in total.iter_mut().zip(weights.iter()) {
            *sum += w;
        }
        for (ch, track) in result.iter_mut().enumerate() {
            temp.fill(0.);
            for (frame, row) in output.as_chunks::<{ BINS * 4 }>().0.iter().enumerate() {
                for (z, pair) in fft.bins.iter_mut().zip(row.as_chunks::<4>().0) {
                    z.re = pair[2 * ch];
                    z.im = pair[2 * ch + 1];
                }
                fft.add(&mut temp[frame * HOP..])?;
            }
            for j in 0..len {
                track[start + j] += (temp[PAD + j] / gain[PAD + j]) * weights[j];
            }
        }

        // Finalize the part untouched by future windows. Only one block's
        // weight accumulator is needed, even on hour-long recordings.
        let done = if i == steps {
            len
        } else {
            offset(i + 1) - start
        };
        for track in &mut result {
            for (sample, sum) in track[start..start + done].iter_mut().zip(total.iter()) {
                *sample /= sum;
                if !sample.is_finite() {
                    return Err("Invalid vocal overlap".into());
                }
            }
        }
        total.copy_within(done.., 0);
        total[BLOCK - done..].fill(0.);
        progress(i + 1, steps + 1);
    }
    check(keep_going)?;
    Ok(result)
}

#[cfg(test)]
mod tests;
