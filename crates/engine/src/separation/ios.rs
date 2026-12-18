//! On supported devices each complete HQ section can play during separation.
//! HTDemucs sees the vocal-reduced mix and never replaces the vocal estimate.

use std::path::Path;
use std::sync::{atomic::Ordering, Arc};

use opendj_separation::{
    burn::prelude::Backend,
    htdemucs::{HtDemucs, SegmentNet, Stem, STOPPED},
    isolation::{self, progressive},
    rates::Rates,
    Cpu, Gpu, SAMPLE_RATE,
};

use super::{
    cache_hq, caught, channels, default_info, gpu_off, model_or_fetch, split_drums, stem_frames,
    with_gpu_model, Audio, Quality, StemSource, Stems, Stretches, CHUNK, GPU_FAILED, GPU_MODEL,
    HTDEMUCS, MEL_ROFORMER, MODELS, SPLIT_LEAD,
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

fn cpu_backing(weights: &Path) -> Result<HtDemucs<Cpu>, String> {
    let bytes = std::fs::read(weights).map_err(|e| e.to_string())?;
    HtDemucs::<Cpu>::load(&bytes, &Default::default())
}

/// On a roomy device verify just the suspect 7.8-second window. Replaying
/// the whole job would also redo the (independent) Kim vocal pass and any
/// windows already checked. Keep only one CPU model for this job.
struct CheckedMetal<'a> {
    net: &'a dyn SegmentNet,
    weights: &'a Path,
    fallback: std::cell::OnceCell<HtDemucs<Cpu>>,
    keep: &'a dyn Fn() -> bool,
}

impl SegmentNet for CheckedMetal<'_> {
    fn separate_segment(&self, l: &[f32], r: &[f32]) -> Result<Vec<Stem>, String> {
        let result = isolation::CheckedGpu(self.net).separate_segment(l, r);
        if !matches!(&result, Err(e) if e == isolation::CHECK_RHYTHM) {
            return result;
        }
        check_job(self.keep)?;
        // SAFETY: no pointers cross the memory query. If the estimate
        // is unavailable, let with_backing release Metal before retrying.
        let free = unsafe { fr_available_memory() };
        if free == u64::MAX || free < (2 << 30) {
            return result;
        }
        if self.fallback.get().is_none() {
            let _ = self.fallback.set(cpu_backing(self.weights)?);
        }
        let cpu = self.fallback.get().ok_or("CPU check unavailable")?;
        cpu.separate_segment(l, r)
    }
}

fn with_backing<T>(
    cpu: bool,
    weights: &Path,
    keep_going: &dyn Fn() -> bool,
    mut separate: impl FnMut(&dyn SegmentNet) -> Result<T, String>,
) -> Result<T, String> {
    if !cpu && !gpu_off() {
        let mut result = caught(|| {
            with_gpu_model(weights, |net| {
                separate(&CheckedMetal {
                    net,
                    weights,
                    fallback: std::cell::OnceCell::new(),
                    keep: keep_going,
                })
            })
        });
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
                eprintln!("HTDemucs backing validation complete");
                return Ok(out);
            }
            Err(e) => {
                eprintln!("HTDemucs GPU unavailable: {e}. Retrying on CPU.");
                // A quiet intro can be legitimate. Do not blacklist the GPU
                // for the rest of the set just because we verified this track.
                if e != isolation::CHECK_RHYTHM {
                    GPU_FAILED.store(true, Ordering::Relaxed);
                }
            }
        }
    }
    separate(&cpu_backing(weights)?)
}

/// Only the worker writes these chunks. Sharing one sparse bank between
/// identical tracks avoids allocating a second copy of the live output.
struct Live<'a> {
    track: &'a Audio,
    targets: &'a [(Arc<Audio>, usize)],
    back: Option<Rates>,
    bank: Arc<Stems>,
    spans: Stretches,
}

impl<'a> Live<'a> {
    fn new(track: &'a Audio, targets: &'a [(Arc<Audio>, usize)], back: Option<Rates>) -> Self {
        let mut info = default_info();
        split_drums(&mut info);
        // A retry can safely finish the same immutable HQ windows.
        let bank = track.stems().cloned().unwrap_or_else(|| {
            Arc::new(Stems::separated(
                info,
                track.sample_rate,
                track.len(),
                Quality::High,
            ))
        });
        Self {
            track,
            targets,
            back,
            bank,
            spans: Stretches::default(),
        }
    }

    fn publish(
        &mut self,
        stable: std::ops::Range<usize>,
        parts: &progressive::Parts,
        keep: &dyn Fn() -> bool,
    ) -> Result<(), String> {
        self.spans.add(stable);
        let len = self.track.len();
        let n = parts[0][0].len();
        for k in 0..len.div_ceil(CHUNK) {
            let start = k * CHUNK;
            if self.bank.has(start) {
                continue;
            }
            let lead = start.min(SPLIT_LEAD);
            let out = start - lead..(start + CHUNK).min(len);
            let need = self
                .back
                .map_or_else(|| out.clone(), |b| b.input_for(out.clone(), n));
            if !self.spans.covers(&need) {
                continue;
            }
            check_job(keep)?;
            let channel = |v: &Vec<f32>| match self.back {
                Some(b) => b.resample_part(&v[need.clone()], need.start, out.clone()),
                None => v[out.clone()].to_vec(),
            };
            let [drums, bass, vocal] = parts.each_ref().map(|p| p.each_ref().map(channel));
            let mut other = [vec![0.; out.len()], vec![0.; out.len()]];
            for (i, j) in out.clone().enumerate() {
                let mix = self.track.frame(j);
                for c in 0..2 {
                    other[c][i] = mix[c] - (drums[c][i] + bass[c][i] + vocal[c][i]);
                }
            }
            if !valid(&other, out.len()) {
                return Err("Nonfinite live HQ samples".into());
            }
            let p = [&drums, &bass, &other, &vocal].map(|v| [v[0].as_slice(), v[1].as_slice()]);
            self.bank.fill(
                k,
                stem_frames(&p, [0, 1, 2, 3], lead, self.track.sample_rate),
            );
        }
        self.attach();
        Ok(())
    }

    fn attach(&self) {
        if self.bank.decoded() == 0 {
            return;
        }
        for (audio, _) in self.targets {
            // Two decks can share a song but have different readiness
            // preferences if the DJ changed Settings between loads.
            if audio.is_complete()
                && audio.len() == self.track.len()
                && audio.sample_rate == self.track.sample_rate
                && audio.stems().is_none()
                && (!audio.stem_options.whole_track || self.bank.is_complete())
            {
                audio.set_stems(self.bank.clone());
            }
        }
    }
}

fn prepare(
    path: &Path,
    track: &Audio,
    live: &[(Arc<Audio>, usize)],
    playhead: &dyn Fn() -> usize,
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
    // For the cue-first path both models are resident. Budget for the
    // 32-byte model-rate working set plus the 20-byte live stem frames.
    // Keep the sequential path available for long songs and memory pressure.
    let extra = (n as u64)
        .saturating_mul(32)
        .saturating_add((track.len() as u64).saturating_mul(20))
        .saturating_add(1250 << 20);
    // SAFETY: no arguments or borrowed data cross this boundary.
    let can_stream =
        n >= progressive::WINDOW && !live.is_empty() && unsafe { fr_available_memory() } >= extra;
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
    if can_stream {
        let mut active = Live::new(track, live, back);
        let cursor = || {
            // Publish the entire chunk under the needle, including the
            // preceding lookahead and filter history. Targeting the needle
            // alone can postpone a chunk crossing a join until wraparound.
            let at = playhead().min(track.len() - 1);
            let chunk = at.saturating_sub(rate as usize / 3) / CHUNK * CHUNK;
            let start = chunk.saturating_sub(SPLIT_LEAD);
            back.map_or(start, |b| b.input_for(start..start + 1, n).start)
        };
        let mut furthest = 0;
        let [drums, bass, voice] = with_backing(track.stem_options.cpu, &ht, keep_going, |net| {
            // The overlap history belongs to one attempt. Already published
            // chunks remain immutable even if Metal has to retry on CPU.
            active.spans = Stretches::default();
            progressive::separate(
                &mel,
                net,
                [&backing[0], &backing[1]],
                cursor(),
                track.stem_options.studio,
                keep_going,
                |stable, parts, done, total| {
                    active.publish(stable, parts, keep_going)?;
                    furthest = furthest.max(94 * done / total);
                    progress(furthest, 100);
                    Ok(cursor())
                },
            )
        })?;
        drop(backing);
        check_job(keep_going)?;
        if active.bank.decoded() != track.len() {
            return Err("Incomplete HQ playback".into());
        }
        progress(97, 100);
        let stems = vec![drums, bass, Default::default(), voice];
        let result = cache_hq(path, track, stems, back, 1, keep_going)
            .map_err(|e| format!("HQ cache: {e}"))?;
        active.bank.finish();
        active.attach();
        return Ok(result);
    }
    let mut vocals = isolation::vocals(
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
    let [drums, bass] = with_backing(track.stem_options.cpu, &ht, keep_going, |net| {
        let out = isolation::rhythm(
            net,
            input,
            &mut |done, total| {
                furthest = furthest.max(60 + 34 * done / total.max(1));
                progress(furthest, 100);
            },
            keep_going,
        )?;
        if !out.iter().all(|s| valid(s, n)) {
            return Err("HTDemucs returned invalid samples".into());
        }
        Ok(out)
    })
    .map_err(|e| format!("HQ backing: {e}"))?;
    if track.stem_options.studio {
        isolation::refine(&mut vocals, input, keep_going)?;
    }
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
    playhead: &dyn Fn() -> usize,
    progress: &mut dyn FnMut(usize, usize),
    keep_going: &dyn Fn() -> bool,
) -> Result<StemSource, String> {
    check_job(keep_going)?;
    let loaded = live.iter().find(|(a, _)| a.is_complete() && !a.is_empty());
    let cached = match loaded {
        Some((a, _)) => crate::stems::find_for_audio(path, a),
        None => crate::stems::find(path),
    };
    let source = if let Some(cached) = cached {
        cached
    } else {
        let track = match loaded {
            Some((a, _)) => a.clone(),
            None => Arc::new(crate::decode::decode(path)?),
        };
        prepare(path, &track, live, playhead, progress, keep_going)?
    };
    // The live bank is already attached. Cached or sequential renders
    // still need decoding and validation against the original track.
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
