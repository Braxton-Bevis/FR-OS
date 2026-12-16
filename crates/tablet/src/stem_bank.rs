//! On-demand NS6II stem bank. Requests follow the decoded audio rather
//! than a deck number, so replacing a song cancels its pending work.
use crate::{AppWindow, DECKS};
use opendj_control::{ControlHandle, ControlRegistry};
use opendj_engine::{deck_group, separation, Audio, LoadedTracks};
use std::sync::{mpsc, Arc, Weak};
use std::time::{Duration, Instant};

struct Side {
    mode: ControlHandle,
    prepare: ControlHandle,
    position: ControlHandle,
    active: bool,
    requested: Weak<Audio>,
    pending: bool,
    ready: bool,
}

struct Job {
    audio: Weak<Audio>,
    position: ControlHandle,
    loaded: LoadedTracks,
}

impl Job {
    fn run(&self) -> Result<(), String> {
        let Some(audio) = self.audio.upgrade() else {
            return Ok(());
        };
        let current = || {
            self.loaded.read().is_ok_and(|decks| {
                decks
                    .iter()
                    .flatten()
                    .any(|t| t.audio.as_ref().is_some_and(|a| Arc::ptr_eq(a, &audio)))
            })
        };
        if current() && audio.stems().is_none() {
            // Keep the UI and renderer free. Spleeter starts at the current
            // play position and supplies the remaining chunks progressively.
            let from =
                (self.position.get().clamp(0., 1.) * audio.len().saturating_sub(1) as f64) as usize;
            separation::separate_fast(&audio, from, current)?;
        }
        Ok(())
    }
}

pub struct Bank {
    sides: [Side; DECKS],
    jobs: mpsc::SyncSender<Job>,
    errors: mpsc::Receiver<Weak<Audio>>,
    until: Option<Instant>,
}

impl Bank {
    pub fn new(reg: &ControlRegistry) -> Self {
        let (jobs, rx) = mpsc::sync_channel::<Job>(DECKS);
        let (tx, errors) = mpsc::channel();
        // One model at a time even when several decks enter stem mode.
        let _ = std::thread::Builder::new()
            .name("tablet-stems".into())
            .stack_size(8 << 20)
            .spawn(move || {
                while let Ok(job) = rx.recv() {
                    if let Err(e) = job.run() {
                        eprintln!("Stem preparation failed: {e}");
                        let _ = tx.send(job.audio);
                    }
                }
            });
        Self {
            sides: std::array::from_fn(|deck| {
                let g = deck_group(deck);
                Side {
                    mode: reg.free(&g, "stem_mode"),
                    prepare: reg.free(&g, "prepare_stems"),
                    position: reg.get(&g, "playposition").unwrap(),
                    active: false,
                    requested: Weak::new(),
                    pending: false,
                    ready: false,
                }
            }),
            jobs,
            errors,
            until: None,
        }
    }

    pub fn update(&mut self, w: &AppWindow, loaded: &LoadedTracks, now: Instant) {
        let mut notice = None;
        for failed in self.errors.try_iter() {
            for (i, side) in self.sides.iter_mut().enumerate() {
                if side.requested.ptr_eq(&failed) {
                    side.pending = false;
                    if side.active {
                        notice = Some(format!(
                            "DECK {}   Stems unavailable · Check network and storage",
                            i + 1
                        ));
                    }
                }
            }
        }
        for (i, side) in self.sides.iter_mut().enumerate() {
            let mode = side.mode.get_bool();
            let changed = mode != side.active;
            side.active = mode;
            let press = crate::take(&side.prepare) > 0.;
            let deck = i + 1;
            if !mode {
                if changed && notice.is_none() {
                    notice = Some(format!("DECK {deck}    FX controls"));
                }
                continue;
            }
            let audio = loaded
                .read()
                .ok()
                .and_then(|tracks| tracks[i].as_ref()?.audio.clone());
            let Some(audio) = audio else {
                if changed || press {
                    notice = Some(format!("DECK {deck}    STEMS · Load a track"));
                }
                continue;
            };
            let weak = Arc::downgrade(&audio);
            let switched = !side.requested.ptr_eq(&weak);
            if switched {
                side.requested = weak.clone();
                side.pending = false;
                side.ready = false;
            }
            if audio.stems().is_some_and(|s| s.current().decoded() != 0) {
                if changed || !side.ready {
                    notice = Some(format!(
                        "DECK {deck}   STEMS    Vocals / Music / Bass / Drums"
                    ));
                }
                side.ready = true;
                side.pending = false;
                continue;
            }
            if changed || switched || press {
                notice = Some(format!("DECK {deck}    Preparing stems…"));
                side.pending = true;
            }
            if side.pending && audio.is_complete() && !audio.is_empty() && audio.stems().is_none() {
                let job = Job {
                    audio: weak,
                    position: side.position.clone(),
                    loaded: loaded.clone(),
                };
                match self.jobs.try_send(job) {
                    Ok(()) => side.pending = false,
                    Err(mpsc::TrySendError::Full(_)) => (),
                    Err(mpsc::TrySendError::Disconnected(_)) => {
                        side.pending = false;
                        notice = Some(format!("DECK {deck}    Stems unavailable"));
                    }
                }
            }
        }
        if let Some(text) = notice {
            w.set_stem_notice(text.into());
            self.until = Some(now + Duration::from_secs(3));
        } else if self.until.is_some_and(|end| now >= end) {
            self.until = None;
            w.set_stem_notice(Default::default());
        }
    }
}
