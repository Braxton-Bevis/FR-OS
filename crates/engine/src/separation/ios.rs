//! iOS keeps the original mix playing until a complete, validated two-pass
//! separation can be swapped in. In particular, HTDemucs's fourth
//! output here is a prediction on the vocal-reduced mix, never the vocal.

use std::path::Path;
use std::sync::{atomic::Ordering, Arc};

use opendj_separation::{
    burn::prelude::Backend,
    htdemucs::{HtDemucs, SegmentNet, STOPPED},
    isolation,
    rates::Rates,
    Cpu, Gpu, SAMPLE_RATE,
};

use super::{
    cache_hq, caught, channels, gpu_off, model_or_fetch, with_gpu_model, Audio, StemSource,
    GPU_FAILED, GPU_MODEL, HTDEMUCS, MEL_ROFORMER, MODELS,
};

const VOCAL_MODEL: [(&str, &str); 1] = [(
    MEL_ROFORMER,
    "312c38e5b698f8dfaa4d6064e8f79010744825828917871a9d22673a43eb7fe5",
)];

unsafe extern "C" {
    fn fr_available_memory() -> u64;
}

fn check_memory(samples: usize, original_samples: usize) -> Result<(), String> {
    // Backing, vocals, drums and bass at stereo fp32. The HT overlap and
    // projection scratch now have fixed sizes. Also account for the
    // original-rate PCM while resampling, especially on 96/192 kHz files.
    const MIB: u64 = 1 << 20;
    let model_frames = samples as u64;
    let source_frames = original_samples as u64;
    let work = model_frames.saturating_mul(32);
    let resampling = source_frames
        .saturating_mul(16)
        .saturating_add(model_frames.saturating_mul(16));
    let needed = work.max(resampling).saturating_add(1100 * MIB);
    // SAFETY: the bundled bridge takes no arguments, owns no Rust memory
    // and returns UINT64_MAX if this device cannot provide an estimate.
    let available = unsafe { fr_available_memory() };
    if available < needed {
        return Err(format!(
            "HQ needs more memory ({} MiB free, ~{} needed). Unload other decks and retry.",
            available / MIB,
            needed.div_ceil(MIB)
        ));
    }
    Ok(())
}

fn check_job(keep_going: &dyn Fn() -> bool) -> Result<(), String> {
    keep_going().then_some(()).ok_or_else(|| STOPPED.to_owned())
}

fn valid(stem: &[Vec<f32>; 2], len: usize) -> bool {
    stem.iter()
        .all(|c| c.len() == len && c.iter().all(|s| s.is_finite()))
}

fn remove_vocals(
    mix: &mut [Vec<f32>; 2],
    vocals: &[Vec<f32>; 2],
    samples: usize,
) -> Result<(), String> {
    if !valid(vocals, samples) || !valid(mix, samples) {
        return Err("HQ vocal pass returned invalid audio".into());
    }
    for (ch, v) in mix.iter_mut().zip(vocals) {
        for (sample, voice) in ch.iter_mut().zip(v) {
            *sample -= voice;
        }
    }
    Ok(())
}

/// Try both HTDemucs backends on the very same vocal-reduced waveform.
/// Never fall through to a command-line separator on the original song.
fn backing_stems(
    weights: &Path,
    backing: [&[f32]; 2],
    progress: &mut dyn FnMut(usize, usize),
    keep_going: &dyn Fn() -> bool,
) -> Result<[[Vec<f32>; 2]; 2], String> {
    let mut separate = |net: &dyn SegmentNet| {
        let out = isolation::rhythm(net, backing, progress, keep_going)?;
        if !out.iter().all(|s| valid(s, backing[0].len())) {
            return Err("HTDemucs returned invalid samples".into());
        }
        Ok(out)
    };
    if !gpu_off() {
        let mut result = caught(|| with_gpu_model(weights, |m| separate(m)));
        // The next +HQ starts with a different model. Don't retain the
        // HTDemucs weights throughout that prediction on a phone.
        // The CubeCL server outlives a model. Return unused pooled pages
        // after synchronization, including between consecutive tracks.
        let model = GPU_MODEL.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(model) = model {
            let cleanup = caught(|| {
                drop(model);
                let device = Default::default();
                Gpu::sync(&device).map_err(|e| e.to_string())?;
                Gpu::memory_cleanup(&device);
                Ok(())
            });
            if let Err(e) = cleanup {
                result = Err(e);
            }
        }
        check_job(keep_going)?;
        match result {
            Ok(out) => {
                eprintln!("HTDemucs backing complete on Metal");
                return Ok(out);
            }
            Err(e) => {
                eprintln!("HTDemucs GPU unavailable: {e}. Retrying on CPU.");
                GPU_FAILED.store(true, Ordering::Relaxed);
            }
        }
    }
    let data = std::fs::read(weights).map_err(|e| e.to_string())?;
    let model = HtDemucs::<Cpu>::load(&data, &Default::default())?;
    drop(data);
    separate(&model)
}

fn prepare(
    path: &Path,
    track: &Audio,
    progress: &mut dyn FnMut(usize, usize),
    keep_going: &dyn Fn() -> bool,
) -> Result<StemSource, String> {
    let rate = track.sample_rate;
    if rate == 0 || track.is_empty() || !track.is_complete() {
        return Err("HQ needs the complete track".into());
    }
    let there = Rates::new(rate, SAMPLE_RATE);
    let n = there.out_len(track.len());
    check_memory(n, track.len())?;
    check_job(keep_going)?;
    let mel =
        model_or_fetch(MEL_ROFORMER, &VOCAL_MODEL).map_err(|e| format!("HQ vocal model: {e}"))?;
    check_job(keep_going)?;
    let ht = model_or_fetch(HTDEMUCS, &MODELS).map_err(|e| format!("HQ backing model: {e}"))?;
    check_job(keep_going)?;
    // Other decks may have loaded during the downloads.
    check_memory(n, track.len())?;
    let back = (rate != SAMPLE_RATE).then(|| Rates::new(SAMPLE_RATE, rate));
    let mut backing = channels(track);
    if back.is_some() {
        for channel in &mut backing {
            check_job(keep_going)?;
            *channel = opendj_separation::resample(channel, rate, SAMPLE_RATE)?;
        }
    }
    if !valid(&backing, n) {
        return Err("Invalid decoded HQ audio".into());
    }
    let vocals = isolation::vocals(
        &mel,
        [&backing[0], &backing[1]],
        &mut |done, total| progress(60 * done / total.max(1), 100),
        keep_going,
    )
    .map_err(|e| format!("HQ vocals: {e}"))?;
    check_job(keep_going)?;
    remove_vocals(&mut backing, &vocals, n)?;
    let input = [backing[0].as_slice(), backing[1].as_slice()];
    let mut furthest = 60;
    let [drums, bass] = backing_stems(
        &ht,
        input,
        &mut |done, total| {
            furthest = furthest.max(60 + 34 * done / total.max(1));
            progress(furthest, 100);
        },
        keep_going,
    )
    .map_err(|e| format!("HQ backing: {e}"))?;
    drop(backing);
    check_job(keep_going)?;
    // cache_hq always skips Other. Its exact value is derived on playback.
    let stems = vec![drums, bass, Default::default(), vocals];
    progress(97, 100);
    cache_hq(path, track, stems, back, 1, keep_going).map_err(|e| format!("HQ cache: {e}"))
}

pub(super) fn run(
    path: &Path,
    live: &[(Arc<Audio>, usize)],
    progress: &mut dyn FnMut(usize, usize),
    keep_going: &dyn Fn() -> bool,
) -> Result<StemSource, String> {
    check_job(keep_going)?;
    let source = if let Some(cached) = crate::stems::find(path) {
        cached
    } else {
        let track = match live.iter().find(|(a, _)| a.is_complete() && !a.is_empty()) {
            Some((a, _)) => a.clone(),
            None => Arc::new(crate::decode::decode(path)?),
        };
        prepare(path, &track, progress, keep_going)?
    };
    // Decode exactly what the next deck load will use, including the
    // reconstructed Other channel and kick/hat split. load_stems only
    // publishes the upgrade once all of it is available.
    for (audio, _) in live {
        check_job(keep_going)?;
        crate::loader::load_stems(audio, &source, keep_going)
            .map_err(|e| format!("HQ playback: {e}"))?;
    }
    check_job(keep_going)?;
    progress(100, 100);
    Ok(source)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backing_input_preserves_stereo_alignment_and_polarity() {
        let mut mix = [vec![0.5, -0.25], vec![-0.5, 0.25]];
        let voice = [vec![0.25, 0.5], vec![-0.25, -0.5]];
        remove_vocals(&mut mix, &voice, 2).unwrap();
        assert_eq!(mix, [vec![0.25, -0.75], vec![-0.25, 0.75]]);
    }

    #[test]
    fn bad_vocal_estimate_never_reaches_the_backing_model() {
        let mut mix = [vec![0.5], vec![0.25]];
        let original = mix.clone();
        for right in [vec![], vec![0.1, 0.2], vec![f32::NAN], vec![f32::INFINITY]] {
            assert!(remove_vocals(&mut mix, &[vec![0.1], right], 1).is_err());
            assert_eq!(mix, original);
        }
    }
}
