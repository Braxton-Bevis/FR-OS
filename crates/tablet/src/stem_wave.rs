//! Render the selected parts from the same PCM and stem controls as playback.
//! One background worker for all decks. Its inputs reference audio weakly, and
//! a change of track or audible parts immediately invalidates older results.

use crate::DECKS;
use opendj_control::{ControlHandle, ControlRegistry};
use opendj_engine::stems::{Stems, HIHAT_STEM, MAX_STEMS};
use opendj_engine::track::WaveformBin;
use opendj_engine::{deck_group, stem_group, Audio, Track, Waveform};
use std::sync::{mpsc, Arc, Weak};
use std::time::{Duration, Instant};

// ~768 KiB of finest bins per deck, plus a similar amount for the mip levels.
// Long tracks use fewer bins per second. Never store a second copy of the audio.
const BIN_BUDGET: usize = 96 * 1024;
const SECONDS: usize = 4;
type Gains = [f32; MAX_STEMS];

struct Part {
    mute: ControlHandle,
    volume: ControlHandle,
}

struct View {
    parts: [Part; MAX_STEMS],
    position: ControlHandle,
    original: ControlHandle,
    visible: ControlHandle,
    track_revision: ControlHandle,
    last_track: f64,
    audio: Weak<Audio>,
    gains: Option<Gains>,
    revision: u64,
    pending: bool,
    last_sent: Option<Instant>,
    image: Option<Arc<Waveform>>,
    coverage: Vec<usize>,
}

impl View {
    fn gains(&self, audio: &Audio) -> Option<Gains> {
        let stems = audio.stems()?;
        let n = stems.count();
        let mut levels = self.parts.each_ref().map(|p| {
            if p.mute.get_bool() {
                0.
            } else {
                p.volume.get() as f32
            }
        });
        // The engine mutes the split HiHat when Drums is muted. Moving the
        // kick volume by itself, in contrast, leaves its independent level.
        if stems.drums_split() && self.parts[0].mute.get_bool() {
            levels[HIHAT_STEM] = 0.;
        }
        levels[n..].fill(0.);
        (audio.is_complete() && !audio.is_empty() && n >= 4).then_some(levels)
    }
}

struct Selection {
    deck: usize,
    revision: u64,
    audio: Weak<Audio>,
    position: ControlHandle,
    gains: Option<Gains>,
}

struct Update {
    deck: usize,
    revision: u64,
    image: Arc<Waveform>,
    coverage: Vec<usize>,
}

pub struct Waves {
    views: [View; DECKS],
    requests: mpsc::SyncSender<Selection>,
    updates: mpsc::Receiver<Update>,
    silent: Arc<Waveform>,
}

impl Waves {
    pub fn new(reg: &ControlRegistry) -> Self {
        let (requests, jobs) = mpsc::sync_channel(DECKS);
        let (tx, updates) = mpsc::sync_channel(DECKS);
        let _ = std::thread::Builder::new()
            .name("tablet-stem-wave".into())
            .spawn(move || render(jobs, tx));
        Self {
            views: std::array::from_fn(|d| View {
                parts: std::array::from_fn(|s| {
                    let g = stem_group(d, s);
                    Part {
                        mute: reg.get(&g, "mute").unwrap(),
                        volume: reg.get(&g, "volume").unwrap(),
                    }
                }),
                position: reg.get(&deck_group(d), "playposition").unwrap(),
                original: reg.free(&deck_group(d), "stem_original"),
                visible: reg.free(&deck_group(d), "stem_mode"),
                track_revision: reg.free(&deck_group(d), "stem_revision"),
                last_track: 0.,
                gains: None,
                audio: Weak::new(),
                revision: 0,
                pending: false,
                last_sent: None,
                image: None,
                coverage: Vec::new(),
            }),
            requests,
            updates,
            silent: Arc::new(Waveform {
                bins_per_second: 512.,
                ..Default::default()
            }),
        }
    }

    pub fn update(&mut self, tracks: &[Option<Arc<Track>>]) {
        for (deck, view) in self.views.iter_mut().enumerate() {
            let audio = tracks[deck].as_ref().and_then(|t| t.audio.as_ref());
            let identity = audio.map(Arc::downgrade).unwrap_or_default();
            let revision = view.track_revision.get();
            if revision != view.last_track {
                view.original.set_bool(false);
                view.last_track = revision;
            }
            let gains = audio.and_then(|a| view.gains(a));
            let same_audio = view.audio.ptr_eq(&identity);
            if !same_audio || view.gains != gains {
                // Continuous 14-bit isolator moves must not flash silence or
                // starve the renderer. Only changes to the audible parts
                // or track invalidate the waveform already on screen.
                let mask = |g: Gains| g.map(|v| v != 0.);
                if !same_audio || view.gains.map(mask) != gains.map(mask) {
                    view.revision = view.revision.wrapping_add(1);
                    view.last_sent = None;
                    // Swap the visible image only when the new mix arrives.
                    // A single muted part used to blank the entire lane and
                    // track address while the worker was still rendering.
                    if !same_audio || gains.is_none() || !view.visible.get_bool() {
                        view.image = None;
                        view.coverage.clear();
                    }
                    if gains.is_some_and(|g| g.iter().all(|&v| v == 0.)) {
                        view.image = Some(self.silent.clone());
                    }
                }
                view.pending |= gains.is_some() || view.gains.is_some();
                view.audio = identity;
                view.gains = gains;
            }
            if view.pending
                && view
                    .last_sent
                    .is_none_or(|t| t.elapsed() >= Duration::from_millis(120))
            {
                let request = Selection {
                    deck,
                    revision: view.revision,
                    audio: view.audio.clone(),
                    position: view.position.clone(),
                    gains,
                };
                match self.requests.try_send(request) {
                    Ok(()) => {
                        view.pending = false;
                        view.last_sent = Some(Instant::now());
                    }
                    Err(mpsc::TrySendError::Full(_)) => (),
                    Err(mpsc::TrySendError::Disconnected(_)) => {
                        view.pending = false;
                        view.image = None;
                    }
                }
            }
        }
        for frame in self.updates.try_iter().take(DECKS) {
            let view = &mut self.views[frame.deck];
            if view.revision == frame.revision {
                view.image = Some(frame.image);
                view.coverage = frame.coverage;
            }
        }
        for (deck, view) in self.views.iter().enumerate() {
            let available = tracks[deck]
                .as_ref()
                .and_then(|t| t.audio.as_ref())
                .is_some_and(|a| {
                    let frame = (view.position.get().clamp(0., 1.)
                        * a.len().saturating_sub(1) as f64)
                        as usize;
                    let frames = (a.sample_rate as usize).max(1) * SECONDS;
                    let tile = frame / frames;
                    let rendered = view.coverage.get(tile).copied().unwrap_or_default();
                    // Wait for the first tile only. A seek or HQ refresh must
                    // not flash the full USB mix underneath isolated parts.
                    if view.visible.get_bool() && view.image.is_some() {
                        return true;
                    }
                    a.stems().is_some_and(|s| {
                        s.ready_at(frame)
                            && (view
                                .image
                                .as_ref()
                                .is_some_and(|w| Arc::ptr_eq(w, &self.silent))
                                || (rendered > 0
                                    && rendered
                                        == s.preview_revision(
                                            tile * frames..((tile + 1) * frames).min(a.len()),
                                        )))
                    })
                });
            view.visible
                .set_bool(!view.original.get_bool() && available && view.image.is_some());
        }
    }

    pub fn waveform<'a>(&'a self, deck: usize, track: &'a Track) -> &'a Arc<Waveform> {
        let view = &self.views[deck];
        // A load can finish between the control snapshot and drawing.
        if let (Some(audio), Some(image)) = (&track.audio, &view.image) {
            if view.visible.get_bool() && view.audio.as_ptr() == Arc::as_ptr(audio) {
                return image;
            }
        }
        &track.waveform
    }
}

struct Work {
    job: Selection,
    gains: Gains,
    // Linear per-part peaks. Muting or moving an isolator needs only a
    // fresh composite, never another full walk over the decoded recording.
    bins: Vec<[u16; MAX_STEMS]>,
    remix: bool,
    bins_per_tile: usize,
    frames_per_tile: usize,
    versions: Vec<usize>,
    progress: Option<(usize, usize)>,
    todo: Vec<usize>,
    last: Option<Instant>,
}

impl Work {
    fn new(job: Selection) -> Option<Self> {
        let gains = job.gains?;
        let audio = job.audio.upgrade()?;
        let frames_per_tile = (audio.sample_rate as usize).max(1) * SECONDS;
        let tiles = audio.len().div_ceil(frames_per_tile);
        if tiles == 0 || tiles > BIN_BUDGET {
            return None;
        }
        let bins_per_tile = (BIN_BUDGET / tiles).min(512 * SECONDS);
        let length = (audio.len() * bins_per_tile).div_ceil(frames_per_tile);
        Some(Self {
            job,
            gains,
            bins: vec![[0; MAX_STEMS]; length],
            remix: false,
            bins_per_tile,
            frames_per_tile,
            versions: vec![0; tiles],
            progress: None,
            todo: Vec::new(),
            last: None,
        })
    }

    fn frames(&self, tile: usize, len: usize) -> std::ops::Range<usize> {
        let start = tile * self.frames_per_tile;
        start..(start + self.frames_per_tile).min(len)
    }

    fn refresh(&mut self, stems: &Stems, len: usize) {
        let progress = (stems.decoded(), stems.upgrade().map_or(0, |s| s.decoded()));
        if self.progress == Some(progress) {
            return;
        }
        self.progress = Some(progress);
        self.todo.clear();
        for (tile, version) in self.versions.iter().enumerate() {
            if *version != stems.preview_revision(self.frames(tile, len)) {
                self.todo.push(tile);
            }
        }
    }

    /// One small tile per turn so a newly isolated part or a seek on
    /// another deck can take priority. A complete mix sleeps between checks.
    fn step(&mut self) -> Option<Update> {
        let Some(audio) = self.job.audio.upgrade() else {
            self.todo.clear();
            return None;
        };
        let stems = audio.stems()?;
        self.refresh(stems, audio.len());
        let head = self.job.position.get().clamp(0., 1.) * audio.len() as f64;
        let here = head as usize / self.frames_per_tile;
        let rate = self.bins_per_tile as f64 / SECONDS as f64;
        if let Some((index, _)) = self
            .todo
            .iter()
            .enumerate()
            .min_by_key(|(_, t)| t.abs_diff(here))
        {
            let tile = self.todo.swap_remove(index);
            let range = self.frames(tile, audio.len());
            self.versions[tile] = stems.preview_revision(range.clone());
            let start = tile * self.bins_per_tile;
            let end = (start + self.bins_per_tile).min(self.bins.len());
            self.bins[start..end].fill([0; MAX_STEMS]);
            for (offset, i) in range.enumerate() {
                if let Some(parts) = stems.preview_parts(i) {
                    let bin =
                        &mut self.bins[start + offset * self.bins_per_tile / self.frames_per_tile];
                    for (peak, [l, r]) in bin.iter_mut().zip(parts) {
                        *peak = (*peak).max(l.unsigned_abs()).max(r.unsigned_abs());
                    }
                }
            }
        } else if !self.remix {
            return None;
        }
        let now = Instant::now();
        let initial = self.last.is_none() && self.versions.len() - self.todo.len() >= 3;
        let due = self
            .last
            .is_some_and(|last| now.duration_since(last) >= Duration::from_millis(150));
        if !self.remix && !initial && !due && !self.todo.is_empty() {
            return None;
        }
        self.remix = false;
        self.last = Some(now);
        let split = stems.drums_split();
        let bins = self
            .bins
            .iter()
            .map(|peaks| {
                let mut out: WaveformBin = [0; 8];
                let level = |i: usize| f32::from(peaks[i]) * self.gains[i] / 32768.;
                for (i, value) in out[..4].iter_mut().enumerate() {
                    let mut v = level(i);
                    if i == 0 && split {
                        v = v.max(level(HIHAT_STEM));
                    }
                    *value = (v.sqrt() * 255.).round() as u8;
                }
                // Seed both peak and energy lanes. Coarser waveform levels
                // can now distinguish a brief transient from a sustained part.
                out.copy_within(0..4, 4);
                out
            })
            .collect();
        Some(Update {
            deck: self.job.deck,
            revision: self.job.revision,
            image: Arc::new(Waveform::from_finest(rate, bins)),
            coverage: self.versions.clone(),
        })
    }
}

fn render(rx: mpsc::Receiver<Selection>, tx: mpsc::SyncSender<Update>) {
    opendj_engine::background::lower_priority();
    let mut slots: [Option<Work>; DECKS] = Default::default();
    loop {
        let waiting = slots.iter().flatten().all(|w| w.todo.is_empty());
        let first = if waiting {
            match rx.recv_timeout(Duration::from_millis(80)) {
                Ok(job) => Some(job),
                Err(mpsc::RecvTimeoutError::Timeout) => None,
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
            }
        } else {
            None
        };
        for job in first.into_iter().chain(rx.try_iter()).take(DECKS) {
            let deck = job.deck;
            if let (Some(work), Some(gains)) = (&mut slots[deck], job.gains) {
                if work.job.audio.ptr_eq(&job.audio) {
                    work.job = job;
                    work.gains = gains;
                    work.remix = true;
                    continue;
                }
            }
            slots[deck] = Work::new(job);
        }
        for work in slots.iter_mut().flatten() {
            if let Some(frame) = work.step() {
                if tx.send(frame).is_err() {
                    return;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use opendj_engine::stems::{default_info, StemInfo};

    fn fixture() -> Arc<Audio> {
        let mut info = default_info();
        info.push(StemInfo {
            name: "HiHat".into(),
            color: 0,
        });
        let frames: Vec<_> = (0..44100)
            .map(|i| {
                let mut parts = [[0.; 2]; MAX_STEMS];
                parts[0] = [0.125; 2];
                parts[3] = [if i < 22050 { 0.25 } else { 0. }; 2];
                parts[4] = [0.5; 2];
                parts
            })
            .collect();
        let audio = Arc::new(Audio::from_frames(44100, vec![[0.875; 2]; frames.len()]));
        assert!(audio.set_stems(Stems::from_frames(info, 44100, &frames)));
        audio
    }

    fn registry() -> Arc<ControlRegistry> {
        let reg = ControlRegistry::new();
        for d in 0..DECKS {
            reg.free(&deck_group(d), "playposition");
            for s in 0..MAX_STEMS {
                reg.toggle(&stem_group(d, s), "mute");
                reg.free(&stem_group(d, s), "volume").set(1.);
            }
        }
        reg
    }

    #[test]
    fn isolated_preview_measures_selected_pcm_with_a_stable_peak_reference() {
        let audio = fixture();
        let job = Selection {
            deck: 0,
            revision: 3,
            audio: Arc::downgrade(&audio),
            position: registry().get(&deck_group(0), "playposition").unwrap(),
            gains: Some([0., 0., 0., 1., 0.]),
        };
        let mut work = Work::new(job).unwrap();
        let update = work.step().unwrap();
        assert_eq!(update.revision, 3);
        let bins = &update.image.levels[0];
        assert_eq!(bins.len(), 512);
        assert_eq!(bins[50][3], 128);
        assert_eq!(bins[400][3], 0);
        assert!(work.step().is_none(), "no changes, no more work");
        drop(audio);
        assert!(work.job.audio.upgrade().is_none());
    }

    #[test]
    fn isolator_motion_preserves_display_until_a_part_drops_out() {
        let reg = registry();
        let mut bank = Waves::new(&reg);
        let mut track = opendj_engine::scan::read_track(0, std::path::Path::new("none.mp3"));
        track.audio = Some(fixture());
        let track = Arc::new(track);
        let mut tracks: [Option<Arc<Track>>; DECKS] = Default::default();
        tracks[0] = Some(track.clone());
        let volume = reg.get(&stem_group(0, 3), "volume").unwrap();
        volume.set(0.9);
        bank.update(&tracks);
        let first = bank.views[0].revision;
        assert!(!Arc::ptr_eq(bank.waveform(0, &track), &bank.silent));
        for n in (1..90).rev() {
            volume.set(f64::from(n) / 100.);
            bank.update(&tracks);
            assert_eq!(bank.views[0].revision, first);
            assert!(!Arc::ptr_eq(bank.waveform(0, &track), &bank.silent));
        }
        volume.set(0.);
        bank.update(&tracks);
        assert_ne!(bank.views[0].revision, first);
        assert_eq!(bank.views[0].gains.unwrap()[3], 0.);
    }

    #[test]
    fn partial_mute_keeps_this_tracks_picture_until_its_replacement_arrives() {
        let reg = registry();
        let mut bank = Waves::new(&reg);
        // Hold the worker's reply to make the frame between mute and redraw deterministic.
        let (requests, _jobs) = mpsc::sync_channel(DECKS);
        let (tx, updates) = mpsc::sync_channel(DECKS);
        bank.requests = requests;
        bank.updates = updates;
        let mut t = opendj_engine::scan::read_track(0, std::path::Path::new("none.mp3"));
        t.audio = Some(fixture());
        let t = Arc::new(t);
        let mut tracks: [Option<Arc<Track>>; DECKS] = Default::default();
        tracks[0] = Some(t.clone());
        bank.update(&tracks);
        let send = |revision, value| {
            let image = Arc::new(Waveform::from_finest(512., vec![[value; 8]; 512]));
            tx.send(Update {
                deck: 0,
                revision,
                image: image.clone(),
                coverage: vec![1],
            })
            .unwrap();
            image
        };
        let before = bank.views[0].revision;
        let first = send(before, 90);
        bank.update(&tracks);
        assert!(Arc::ptr_eq(bank.waveform(0, &t), &first));
        reg.get(&stem_group(0, 3), "mute").unwrap().set_bool(true);
        send(before, 120);
        bank.update(&tracks);
        assert!(Arc::ptr_eq(bank.waveform(0, &t), &first));
        let replacement = send(bank.views[0].revision, 42);
        bank.update(&tracks);
        assert!(Arc::ptr_eq(bank.waveform(0, &t), &replacement));
        for i in 0..3 {
            reg.get(&stem_group(0, i), "mute").unwrap().set_bool(true);
        }
        bank.update(&tracks);
        assert!(Arc::ptr_eq(bank.waveform(0, &t), &bank.silent));
    }

    #[test]
    fn automatic_stem_view_and_original_override_are_deck_local() {
        let reg = registry();
        let mut bank = Waves::new(&reg);
        let mut t = opendj_engine::scan::read_track(0, std::path::Path::new("none.mp3"));
        t.audio = Some(fixture());
        let track = Arc::new(t);
        let mut tracks: [Option<Arc<Track>>; DECKS] = Default::default();
        tracks[0] = Some(track.clone());
        tracks[1] = Some(track.clone());
        let standard = |b: &Waves, d| Arc::ptr_eq(b.waveform(d, &track), &track.waveform);
        let wait = |b: &mut Waves| {
            for _ in 0..200 {
                b.update(&tracks);
                if b.views[..2]
                    .iter()
                    .all(|v| v.image.as_ref().is_some_and(|w| !w.is_empty()))
                {
                    return;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            panic!("stem worker did not publish");
        };
        wait(&mut bank);
        assert!(!standard(&bank, 0) && !standard(&bank, 1));
        assert_eq!(
            &bank.waveform(0, &track).levels[0][10][..4],
            &[180, 0, 0, 128]
        );
        // Simulate a render revision changing under the playhead.
        bank.views[0].coverage.clear();
        bank.update(&tracks);
        assert!(!standard(&bank, 0));
        reg.get(&deck_group(0), "stem_original")
            .unwrap()
            .set_bool(true);
        bank.update(&tracks);
        assert!(standard(&bank, 0) && !standard(&bank, 1));
        reg.get(&stem_group(0, 3), "mute").unwrap().set_bool(true);
        wait(&mut bank);
        assert!(standard(&bank, 0));
        reg.get(&deck_group(0), "stem_revision").unwrap().set(1.);
        bank.update(&tracks);
        assert!(!standard(&bank, 0));
        assert_eq!(bank.waveform(0, &track).levels[0][10][3], 0);
        assert_eq!(bank.waveform(1, &track).levels[0][10][3], 128);
    }

    #[test]
    fn drums_include_hats_and_all_and_reload_clear_previous_mix() {
        let reg = registry();
        let mut bank = Waves::new(&reg);
        let mut track = opendj_engine::scan::read_track(0, std::path::Path::new("none.mp3"));
        track.audio = Some(fixture());
        let first = Arc::new(track);
        let mut tracks: [Option<Arc<Track>>; DECKS] = Default::default();
        tracks[0] = Some(first.clone());
        let mute = |i| reg.get(&stem_group(0, i), "mute").unwrap();
        let original = |t: &Track, bank: &Waves| Arc::ptr_eq(bank.waveform(0, t), &t.waveform);
        bank.update(&tracks);
        assert_eq!(bank.views[0].gains, Some([1.; MAX_STEMS]));
        mute(0).set_bool(true);
        bank.update(&tracks);
        assert_eq!(bank.views[0].gains, Some([0., 1., 1., 1., 0.]));
        for i in 1..4 {
            mute(i).set_bool(true);
        }
        bank.update(&tracks);
        assert!(bank
            .waveform(0, &first)
            .levels
            .iter()
            .flatten()
            .all(|b| *b == [0; 8]));
        let mut second = (*first).clone();
        second.audio = Some(fixture());
        assert!(
            original(&second, &bank),
            "load between control and waveform reads"
        );
        for i in 0..4 {
            mute(i).set_bool(false);
        }
        bank.update(&tracks);
        assert_eq!(bank.views[0].gains, Some([1.; MAX_STEMS]));
        tracks[0] = None;
        bank.update(&tracks);
        assert!(bank.views[0].image.is_none());
    }
}
