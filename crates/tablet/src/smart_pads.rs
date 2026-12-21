//! Explicit, temporary Smart Cues for the player. One job per deck, bound
//! to the decoded audio rather than a filename or changing waveform Arc.
use super::{path_of, usb_cues, AudioEngine, DeckControls, Track};
use crate::cues::CueStore;
use opendj_engine::{
    loader,
    phrases::{self, Phrase, PhraseKind},
    smart_cues::{self, SmartCue, SLOTS},
    track::CueSource,
    Audio, MarkerKind,
};
use slint::{ModelRc, SharedString, VecModel};
use std::sync::{mpsc, Arc, Weak};
use std::time::{Duration, Instant};

type ResultSet = Result<Vec<SmartCue>, &'static str>;
const PROTECTED: &str = "CUES EXIST";
const UNAVAILABLE: &str = "CHECK USB";

fn grid_ready(track: &Track) -> bool {
    track.info.fixed_grid || track.info.grid_locked || !track.info.grid_from.is_empty()
}

fn sections(track: &Track) -> Vec<Phrase> {
    let mut found: Vec<_> = track
        .info
        .markers
        .iter()
        .filter(|m| m.kind == MarkerKind::Phrase && (0.0..track.duration).contains(&m.seconds))
        .filter_map(|m| {
            Some(Phrase {
                start: m.seconds,
                kind: PhraseKind::from_name(m.name.trim())?,
                energy: 0,
            })
        })
        .collect();
    if found.is_empty() {
        return phrases::detect(track);
    }
    found.sort_by(|a, b| a.start.total_cmp(&b.start));
    found.dedup_by(|b, a| (b.start - a.start).abs() < 0.001);
    found
}

fn suggest(track: &Track) -> ResultSet {
    if track.info.hotcues.iter().any(|cue| !cue.is_memory()) {
        return Err(PROTECTED);
    }
    match &track.info.cue_source {
        CueSource::Unverified => return Err(UNAVAILABLE),
        CueSource::Protected => return Err(PROTECTED),
        CueSource::Analysis(file) => {
            if usb_cues::has_hot_cues(file).map_err(|_| UNAVAILABLE)? {
                return Err(PROTECTED);
            }
        }
        CueSource::Inline => {}
    }
    if !track.bpm.is_finite() || track.bpm <= 0. || !track.duration.is_finite() {
        return Err("NO GRID");
    }
    let phrases = sections(track);
    // A short or featureless clip should not acquire arbitrary jumps.
    if phrases.is_empty() {
        return Err("NO PHRASES");
    }
    let mut set = smart_cues::phrases_set(track, &phrases);
    // The engine keeps the earlier slot when two cues share a bar.
    // If the intro goes directly to the drop, E is the more useful pad.
    if phrases.first().is_some_and(|p| p.kind == PhraseKind::Intro)
        && phrases.get(1).is_some_and(|p| p.kind == PhraseKind::Drop)
        && !set.iter().any(|p| p.slot == 4)
    {
        if let Some(end) = set.iter_mut().find(|p| p.slot == 1) {
            end.slot = 4;
        }
    }
    set.retain(|p| p.seconds.is_finite() && p.seconds <= 3600.);
    if set.is_empty() {
        return Err("NO CUES");
    }
    Ok(set)
}

pub(super) struct Context<'a> {
    pub tracks: &'a [Option<Arc<Track>>],
    pub decks: &'a [DeckControls],
    pub engine: &'a AudioEngine,
    pub store: &'a CueStore,
}

enum Work {
    Waiting,
    Computing(Arc<Track>, mpsc::Receiver<ResultSet>),
}

#[derive(Default)]
pub(super) struct Bank {
    audio: Option<Weak<Audio>>,
    tapped: bool,
    work: Option<Work>,
    since: Option<Instant>,
    notice: Option<(&'static str, Instant)>,
    proposed: Vec<SmartCue>,
    mask: u32,
    names: ModelRc<SharedString>,
}

impl Bank {
    pub fn tap(&mut self) {
        self.tapped = true;
    }

    pub fn label(&self) -> &'static str {
        if let Some((msg, _)) = self.notice {
            return msg;
        }
        if self.work.is_some() {
            return "ANALYZING…";
        }
        if self.mask != 0 {
            return "CLEAR SMART";
        }
        "SMART CUES"
    }

    pub fn names(&self) -> ModelRc<SharedString> {
        self.names.clone()
    }

    pub fn update(&mut self, d: usize, ctx: &Context<'_>) {
        let Some(track) = ctx.tracks.get(d).and_then(Option::as_ref) else {
            if self.audio.is_some() || self.tapped {
                *self = Self::default();
            }
            return;
        };
        let Some(audio) = &track.audio else {
            *self = Self::default();
            return;
        };
        if self
            .audio
            .as_ref()
            .is_none_or(|old| old.as_ptr() != Arc::as_ptr(audio))
        {
            *self = Self {
                audio: Some(Arc::downgrade(audio)),
                ..Default::default()
            };
        }
        // Do not use the outgoing deck’s controls for the incoming file.
        if !ctx.engine.cues_match(d, audio) {
            return;
        }
        let mask = ctx.decks[d].session_hotcues.get() as u32;
        if self.mask != mask {
            // Switch banks only once the audio callback accepted this set.
            if self.mask == 0 && mask != 0 {
                ctx.decks[d].hotcue_page.set(0.);
            }
            self.mask = mask;
            let mut names = vec![SharedString::default(); SLOTS];
            for cue in &self.proposed {
                if mask & (1 << cue.slot) != 0 {
                    names[cue.slot] = cue.name.as_str().into();
                }
            }
            self.names = ModelRc::new(VecModel::from(names));
        }
        self.notice = self
            .notice
            .filter(|(_, at)| at.elapsed() < Duration::from_secs(3));
        if !self.tapped && self.work.is_none() {
            return;
        }
        let tapped = std::mem::take(&mut self.tapped);
        let result = self.advance(tapped, d, track, ctx);
        if let Err(message) = result {
            self.work = None;
            self.notice = Some((message, Instant::now()));
        }
    }

    fn advance(
        &mut self,
        tapped: bool,
        d: usize,
        track: &Arc<Track>,
        ctx: &Context<'_>,
    ) -> Result<(), &'static str> {
        let Context {
            tracks,
            decks,
            engine,
            store,
        } = ctx;
        self.notice = None;
        if loader::asked(d).is_some() {
            return Err("LOADING");
        }
        if tapped && self.work.take().is_some() {
            return Err("CANCELLED");
        }
        if tapped && self.mask != 0 {
            return engine
                .session_cues(d, track.clone(), None)
                .then_some(())
                .ok_or("TRY AGAIN");
        }
        let path = path_of(track).ok_or("LOCAL ONLY")?;
        match track.info.cue_source {
            CueSource::Protected => return Err(PROTECTED),
            CueSource::Unverified => return Err(UNAVAILABLE),
            _ => {}
        }
        // Check the same song on either layer and both pad banks. Recheck
        // while waiting for analysis and immediately before sending the edit.
        if (tapped && store.has_hot_cues(path))
            || tracks.iter().enumerate().any(|(i, t)| {
                t.as_ref().is_some_and(|t| {
                    path_of(t) == Some(path)
                        && (t.info.hotcues.iter().any(|c| !c.is_memory())
                            || decks[i].hotcues.iter().any(|(on, _)| on.get_bool()))
                })
            })
        {
            return Err(PROTECTED);
        }
        if tapped {
            self.since = Some(Instant::now());
            self.work = Some(Work::Waiting);
        }
        if self
            .since
            .is_some_and(|at| at.elapsed() > Duration::from_secs(90))
        {
            return Err("TRY AGAIN");
        }
        match self.work.as_ref() {
            Some(Work::Waiting) => {
                // The last partial waveform can cover the whole file before
                // the loader publishes the fitted grid. A BPM tag alone is
                // insufficient to find bar lines on that first load.
                if !phrases::waveform_ready(track) || !grid_ready(track) {
                    return Ok(());
                }
                let snapshot = track.clone();
                let (send, recv) = mpsc::sync_channel(1);
                std::thread::Builder::new()
                    .name("smart-cues".into())
                    .spawn(move || {
                        let _ = send.send(suggest(&snapshot));
                    })
                    .map_err(|_| "TRY AGAIN")?;
                self.work = Some(Work::Computing(track.clone(), recv));
            }
            Some(Work::Computing(snapshot, recv)) => {
                let set = match recv.try_recv() {
                    Ok(result) => result?,
                    Err(mpsc::TryRecvError::Empty) => return Ok(()),
                    Err(_) => return Err("TRY AGAIN"),
                };
                if store.has_hot_cues(path) {
                    return Err(PROTECTED);
                }
                if snapshot.grid != track.grid
                    || snapshot.bpm != track.bpm
                    || snapshot.first_beat != track.first_beat
                    || snapshot.duration != track.duration
                {
                    return Err("GRID CHANGED");
                }
                let mut times = [-1.; SLOTS];
                for cue in &set {
                    times[cue.slot] = cue.seconds;
                }
                if !engine.session_cues(d, track.clone(), Some(times)) {
                    return Err("TRY AGAIN");
                }
                self.proposed = set;
                self.work = None;
            }
            None => {}
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use opendj_engine::{BeatGrid, Hotcue, MEMORY_CUE};

    fn song() -> Track {
        use PhraseKind::*;
        let mut t = (*opendj_engine::sample_library()[0]).clone();
        t.duration = 192.;
        t.set_grid(BeatGrid::constant(120., 0.));
        t.info.hotcues.clear();
        let parts: Vec<_> = [Intro, Build, Drop, Breakdown, Drop, Outro]
            .into_iter()
            .enumerate()
            .map(|(i, kind)| Phrase {
                start: i as f64 * 32.,
                kind,
                energy: 0,
            })
            .collect();
        t.info.markers = phrases::to_markers(&parts, t.duration);
        t
    }

    #[test]
    fn a_full_sized_preview_is_not_ready_even_with_a_locked_grid() {
        let mut track = song();
        track.info.grid_locked = true;
        let preview = opendj_engine::analysis::Analyser::new(44100, 44100 * 192).waveform();
        assert!(preview.levels[0].len() as f64 >= preview.bins_per_second * track.duration);
        track.waveform = Arc::new(preview);
        assert!(grid_ready(&track));
        assert!(!phrases::waveform_ready(&track));
    }

    #[test]
    fn a_tempo_tag_alone_does_not_release_a_waiting_request() {
        let mut track = song();
        assert!(!grid_ready(&track));
        track.info.grid_from = "analysis".into();
        assert!(grid_ready(&track));
        track.info.grid_from.clear();
        track.info.fixed_grid = true;
        assert!(grid_ready(&track));
    }

    #[test]
    fn finds_both_drops_and_break_without_touching_memory_points() {
        let mut t = song();
        t.info.hotcues.push(Hotcue {
            number: MEMORY_CUE,
            seconds: 20.,
            ..Default::default()
        });
        let before = t.info.clone();
        let set = suggest(&t).unwrap();
        assert_eq!(t.info, before);
        assert_eq!(
            set.iter().map(|c| (c.slot, c.seconds)).collect::<Vec<_>>(),
            [(0, 0.), (1, 32.), (4, 64.), (5, 96.), (6, 128.), (7, 160.)]
        );
    }

    #[test]
    fn first_drop_wins_when_intro_ends_on_the_same_bar() {
        let mut t = song();
        t.info.markers.remove(1);
        let set = suggest(&t).unwrap();
        assert!(!set.iter().any(|p| p.slot == 1));
        assert!(set.iter().any(|p| p.slot == 4 && p.seconds == 64.));
        assert_eq!(set.iter().filter(|p| p.seconds == 64.).count(), 1);
    }

    #[test]
    fn every_pad_in_either_bank_protects_the_whole_song() {
        let mut t = song();
        for number in 0..16 {
            t.info.hotcues = vec![Hotcue {
                number,
                seconds: 1.,
                end: Some(4.),
                ..Default::default()
            }];
            assert_eq!(suggest(&t), Err(PROTECTED));
        }
        t.info.hotcues.clear();
        t.info.cue_source = CueSource::Protected;
        assert_eq!(suggest(&t), Err(PROTECTED));
    }

    #[test]
    fn refuses_unverified_exports_and_missing_grid() {
        let mut t = song();
        t.info.cue_source = CueSource::Unverified;
        assert_eq!(suggest(&t), Err(UNAVAILABLE));
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("ANLZ0000.DAT");
        t.info.cue_source = CueSource::Analysis(path.clone());
        assert_eq!(suggest(&t), Err(UNAVAILABLE));
        std::fs::write(&path, b"broken").unwrap();
        assert_eq!(suggest(&t), Err(UNAVAILABLE));
        assert_eq!(std::fs::read(&path).unwrap(), b"broken");
        t.info.cue_source = CueSource::Inline;
        t.bpm = 0.;
        assert_eq!(suggest(&t), Err("NO GRID"));
        t.bpm = 120.;
        t.info.markers.clear();
        t.waveform = Default::default();
        assert_eq!(suggest(&t), Err("NO PHRASES"));
    }
}
