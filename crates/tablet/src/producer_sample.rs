//! Grab source audio at the deck cursor, before DJ processing. The engine and
//! visual cursor stay on the UI thread. Only the PCM copy runs on a worker.

use opendj_engine::{AudioEngine, LoadedTracks, Source, Track};
use std::sync::{mpsc, Arc};
use std::time::Instant;

pub fn capture(
    engine: &AudioEngine,
    deck: usize,
    beats: u8,
    slot: u8,
) -> mpsc::Receiver<Result<String, String>> {
    let (tx, rx) = mpsc::channel();
    let loaded = engine.loaded_tracks();
    let producer = engine.producer().clone();
    let result = (|| -> Result<(), String> {
        if !producer.enabled() || slot > 16 || !matches!(beats, 1 | 2 | 4) {
            return Err("Check sample settings".into());
        }
        let track = source(&loaded, deck)?;
        let start = engine.visual_positions().seconds(deck, Instant::now());
        let reply = tx.clone();
        std::thread::Builder::new()
            .name("Producer sample".into())
            .spawn(move || {
                let result = extract(&track, start, beats).and_then(|(data, rate)| {
                    // Analysis can replace a track's metadata while it plays.
                    // Its decoded audio stays the same unless another song loads.
                    let current = source(&loaded, deck)?;
                    if !matches!((&current.audio, &track.audio), (Some(a), Some(b)) if Arc::ptr_eq(a, b)) {
                        return Err("Deck changed · retry".into());
                    }
                    if !producer.sample(slot, data, rate) {
                        return Err("Sampler busy · retry".into());
                    }
                    Ok(if slot == 0 { "Sample ready · C4".into() } else { format!("Pad {slot} ready") })
                });
                let _ = reply.send(result);
            })
            .map_err(|_| "Sampler busy · retry")?;
        Ok(())
    })();
    if let Err(message) = result {
        let _ = tx.send(Err(message));
    }
    rx
}

fn source(loaded: &LoadedTracks, deck: usize) -> Result<Arc<Track>, String> {
    let tracks = loaded.try_read().map_err(|_| "Deck busy · retry")?;
    if tracks.iter().flatten().any(|t| t.protection().is_some()) {
        return Err("Protected audio loaded".into());
    }
    let track = tracks
        .get(deck)
        .and_then(Option::as_ref)
        .ok_or("Load a track first")?;
    if !matches!(track.source, Source::File(_)) {
        return Err("Use a local file".into());
    }
    Ok(track.clone())
}

fn extract(track: &Track, start: f64, beats: u8) -> Result<(Box<[f32]>, f32), String> {
    let audio = track.audio.as_ref().ok_or("Audio still loading")?;
    if !(8000..=192_000).contains(&audio.sample_rate) {
        return Err("Unsupported sample rate".into());
    }
    if !start.is_finite() || start < 0. {
        return Err("Cue inside the track".into());
    }
    let bpm = track.bpm_at(start);
    if !bpm.is_finite() || bpm <= 0. {
        return Err("Waiting for track BPM".into());
    }
    let rate = f64::from(audio.sample_rate);
    let start_frame = (start * rate).round() as usize;
    let span = track.beats_from(start, f64::from(beats)) - start;
    if !span.is_finite() || !(0.005..=10.).contains(&span) {
        return Err("Choose a shorter sample".into());
    }
    let count = (span * rate).round() as usize;
    if count > audio.decoded().saturating_sub(start_frame) {
        return Err(if audio.is_complete() {
            "Too close to track end".into()
        } else {
            "Audio still loading".into()
        });
    }
    let mut data = Vec::with_capacity(count);
    for i in start_frame..start_frame + count {
        let [left, right] = audio.frame(i);
        let sample = 0.5 * left + 0.5 * right;
        if !sample.is_finite() {
            return Err("Invalid audio".into());
        }
        data.push(sample);
    }
    // A short attack preserves the transient. A slightly longer tail cuts
    // clicks when a sustained sound crosses the end of the captured phrase.
    let attack = (rate * 0.001).round() as usize;
    let release = (rate * 0.004).round() as usize;
    for (i, sample) in data.iter_mut().take(attack).enumerate() {
        *sample *= i as f32 / attack as f32;
    }
    for (i, sample) in data.iter_mut().rev().take(release).enumerate() {
        *sample *= i as f32 / release as f32;
    }
    Ok((data.into_boxed_slice(), rate as f32))
}

#[cfg(test)]
mod tests {
    use super::*;
    use opendj_engine::{Audio, BeatGrid, GridMarker, Protection};

    fn local() -> Track {
        let mut track = Track::streamed("", "", "", "");
        track.source = Source::File("phrase.wav".into());
        track.bpm = 120.;
        let mut frames = vec![[0., 0.]; 24_000];
        frames[4000..].fill([0.25, 0.75]);
        track.audio = Some(Arc::new(Audio::from_frames(8000, frames)));
        track
    }

    #[test]
    fn follows_source_tempo_changes() {
        let mut track = local();
        track.set_grid(BeatGrid::new(vec![
            GridMarker {
                seconds: 0.,
                bpm: 120.,
            },
            GridMarker {
                seconds: 2.,
                bpm: 60.,
            },
        ]));
        // Half a second to the change, then one second at 60 BPM.
        assert_eq!(extract(&track, 1.5, 2).unwrap().0.len(), 12_000);
    }

    #[test]
    fn uses_source_rate_cursor_beats_and_fades() {
        let track = local();
        for beats in [1, 2, 4] {
            let (data, rate) = extract(&track, 0.5, beats).unwrap();
            assert_eq!(rate, 8000.);
            assert_eq!(data.len(), usize::from(beats) * 4000);
            assert_eq!(data[0], 0.);
            assert!(data[1] > 0. && data[1] < 0.5);
            assert_eq!(data[8], 0.5);
            assert_eq!(data[data.len() - 1], 0.);
        }
    }

    #[test]
    fn refuses_incomplete_or_invalid_material() {
        let mut track = local();
        assert!(extract(&track, 2., 4).is_err());
        assert!(extract(&track, f64::NAN, 1).is_err());
        track.bpm = 0.;
        assert!(extract(&track, 0., 1).is_err());
    }

    #[test]
    fn local_files_only_on_an_existing_deck() {
        let loaded = LoadedTracks::default();
        assert!(source(&loaded, usize::MAX).is_err());
        loaded.write().unwrap()[0] = Some(Arc::new(Track::streamed("service", "", "", "")));
        assert!(source(&loaded, 0).is_err());
        loaded.write().unwrap()[0] = Some(Arc::new(local()));
        assert!(source(&loaded, 0).is_ok());
        let other = local();
        other.audio.as_ref().unwrap().protect(Protection {
            service: "service".into(),
        });
        loaded.write().unwrap()[1] = Some(Arc::new(other));
        assert!(source(&loaded, 0).is_err());
    }
}
