//! On-demand controller and touch stem bank. Requests follow the decoded audio rather
//! than a deck number, so replacing a song cancels its pending work.
mod hq;

use crate::{AppWindow, DECKS};
use opendj_control::{ControlHandle, ControlRegistry};
use opendj_engine::{deck_group, separation, Audio, LoadedTracks};
use std::sync::{mpsc, Arc, Weak};
use std::time::{Duration, Instant};

struct Side {
    controller: ControlHandle,
    original: ControlHandle,
    prepare: ControlHandle,
    approve_fast: ControlHandle,
    slip: ControlHandle,
    panel: ControlHandle,
    usable: ControlHandle,
    busy: ControlHandle,
    download: ControlHandle,
    position: ControlHandle,
    last_original: bool,
    requested: Weak<Audio>,
    pending: bool,
    queued: bool,
    failed: bool,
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
        if current() && audio.stems().is_none() && !audio.is_protected() {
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
    pub waves: crate::stem_wave::Waves,
    sides: [Side; DECKS],
    jobs: mpsc::SyncSender<Job>,
    errors: mpsc::Receiver<Weak<Audio>>,
    until: Option<Instant>,
}

impl Bank {
    pub fn new(reg: &ControlRegistry) -> Self {
        reg.free("[Master]", "tablet_stems").set_bool(true);
        let (jobs, rx) = mpsc::sync_channel::<Job>(DECKS);
        let (tx, errors) = mpsc::channel();
        // One background worker handles Fast jobs across all decks. HQ
        // decks use the engine queue exclusively and never get sent here.
        let _ = std::thread::Builder::new()
            .name("tablet-stems".into())
            .stack_size(8 << 20)
            .spawn(move || {
                while let Ok(job) = rx.recv() {
                    let result =
                        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| job.run()))
                            .unwrap_or_else(|_| Err("Stem prediction failed".to_string()));
                    if let Err(e) = result {
                        eprintln!("Stem preparation failed: {e}");
                        let _ = tx.send(job.audio);
                    }
                }
            });
        Self {
            waves: crate::stem_wave::Waves::new(reg),
            sides: std::array::from_fn(|deck| {
                let g = deck_group(deck);
                Side {
                    original: reg.free(&g, "stem_original"),
                    controller: reg.free(&g, "stem_controller"),
                    prepare: reg.free(&g, "prepare_stems"),
                    approve_fast: reg.free(&g, "stem_fast_approved"),
                    slip: reg.free(&g, "stem_slip"),
                    panel: reg.free(&g, "stem_panel"),
                    usable: reg.free(&g, "stem_ready"),
                    busy: reg.free(&g, "stem_busy"),
                    download: {
                        let c = reg.free(&g, "stem_download");
                        c.set(-1.);
                        c
                    },
                    position: reg.get(&g, "playposition").unwrap(),
                    last_original: false,
                    requested: Weak::new(),
                    pending: false,
                    queued: false,
                    failed: false,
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
                    side.queued = false;
                    side.failed = true;
                    let message = if failed.upgrade().is_some_and(|a| a.stems().is_some()) {
                        "Stems interrupted · Reload the track"
                    } else {
                        "Stems failed · Check Wi-Fi and storage, then retry"
                    };
                    notice = Some(format!("DECK {}   {message}", i + 1));
                }
            }
        }
        let Ok(tracks) = loaded.read().map(|t| t.clone()) else {
            return;
        };
        self.waves.update(&tracks);
        for (i, side) in self.sides.iter_mut().enumerate() {
            let approved = crate::take(&side.approve_fast) > 0.;
            let original = side.original.get_bool();
            let changed = original != side.last_original;
            side.last_original = original;
            let press = crate::take(&side.prepare) > 0.;
            let slip = crate::take(&side.slip) > 0.;
            if slip {
                w.invoke_slip_view(i as i32, !original);
            }
            let panel = side.panel.get_bool();
            let deck = i + 1;
            let Some(audio) = tracks[i].as_ref().and_then(|t| t.audio.as_ref()) else {
                side.requested = Weak::new();
                side.pending = false;
                side.queued = false;
                side.busy.set_bool(false);
                side.usable.set_bool(false);
                side.download.set(-1.);
                if press {
                    notice = Some(format!("DECK {deck}    STEMS · Load a track"));
                }
                continue;
            };
            let weak = Arc::downgrade(audio);
            let switched = !side.requested.ptr_eq(&weak);
            if switched {
                side.failed = false;
                side.requested = weak.clone();
                side.pending = false;
                side.queued = false;
                side.busy.set_bool(false);
                side.usable.set_bool(false);
            }
            let direct_hq = crate::models::ON_DEMAND && !audio.fast_stems_only();
            side.download.set(if !direct_hq && side.queued {
                f64::from(crate::models::fast_download())
            } else {
                -1.
            });
            let approved = approved && !switched && !direct_hq;
            let requested = press || approved || (panel && switched) || (slip && !original);
            let frame =
                (side.position.get().clamp(0., 1.) * audio.len().saturating_sub(1) as f64) as usize;
            let ready = audio.stems().is_some_and(|s| {
                s.ready_at(frame)
                    && (!direct_hq || s.playing_quality() == opendj_engine::stems::Quality::High)
            });
            let was_ready = side.usable.get_bool();
            side.usable.set_bool(ready);
            if !switched && was_ready && !ready && direct_hq {
                notice = Some(format!(
                    "DECK {deck}   Outside prepared HQ audio · Original mix"
                ));
            }
            if changed && !switched {
                let view = if original {
                    "Original waveform"
                } else if ready {
                    "Stem waveform"
                } else {
                    "Preparing stem waveform…"
                };
                notice = Some(format!("DECK {deck}    {view}"));
            }
            if ready {
                if requested || (!was_ready && (panel || side.queued)) {
                    notice = Some(if side.controller.get_bool() {
                        format!("DECK {deck}   FX1 Bass + Drums    FX2 Instruments    FX3 Vocals    TAP All")
                    } else if direct_hq {
                        if audio.stems().is_some_and(|s| s.current().is_complete()) {
                            format!("DECK {deck}   Full track ready")
                        } else {
                            format!("DECK {deck}   Cue ready · Preparing the rest")
                        }
                    } else {
                        format!("DECK {deck}   Stems ready")
                    });
                }
                side.busy.set_bool(false);
                side.pending = false;
                side.queued = false;
                continue;
            }
            if direct_hq {
                // SLIP, the NS6II stem keys and touch pads all request the
                // same bank. Never expose Fast between request and completion.
                let track = tracks[i].as_ref().expect("loaded audio");
                let path = crate::path_of(track);
                let status = path.and_then(opendj_engine::stems::separation);
                use opendj_engine::stems::Separation;
                let busy = matches!(status, Some(Separation::Waiting | Separation::Running));
                let native = path.is_some_and(opendj_engine::stems::is_ni_stem);
                let failed = matches!(status, Some(Separation::Failed(_)));
                // Hardware can request separation while the waiting panel is
                // hidden. Report a failed job once when it leaves the queue.
                if side.queued {
                    if let Some(Separation::Failed(reason)) = &status {
                        notice = Some(format!("DECK {deck}   {}", crate::hq_problem(reason)));
                    }
                }
                let action = hq::action(
                    requested,
                    path.is_some() && !busy && !native,
                    w.get_hq_needs_download(),
                    failed,
                );
                match action {
                    hq::Action::Confirm => w.invoke_confirm_stems(i as i32, false),
                    hq::Action::Prepare => {
                        w.invoke_make_hq(i as i32);
                        notice = Some(format!("DECK {deck}   Preparing HQ stems…"));
                    }
                    hq::Action::Idle => {}
                }
                side.queued = busy || action == hq::Action::Prepare;
                side.busy.set_bool(side.queued);
                continue;
            }
            if side.failed && audio.stems().is_some() {
                side.busy.set_bool(false);
                if requested {
                    notice = Some(format!("DECK {deck}    Reload this track to retry stems"));
                }
                continue;
            }
            if requested || (was_ready && panel) {
                if !side.pending && !side.queued && audio.stems().is_none() {
                    let path = tracks[i].as_deref().and_then(crate::path_of);
                    if path.is_some_and(opendj_engine::stems::is_ni_stem) {
                        notice = Some(format!("DECK {deck}    Loading original STEM file"));
                        continue;
                    }
                    if audio.is_protected() {
                        notice = Some(format!("DECK {deck}    Stems unavailable for this source"));
                        continue;
                    }
                    if !approved && crate::models::fast_needs_download() {
                        w.invoke_confirm_stems(i as i32, true);
                        continue;
                    }
                    side.pending = true;
                }
                notice = Some(format!(
                    "DECK {deck}    Preparing Fast stems at the playhead…"
                ));
            }
            if side.pending && audio.is_complete() && !audio.is_empty() && audio.stems().is_none() {
                let job = Job {
                    audio: weak,
                    position: side.position.clone(),
                    loaded: loaded.clone(),
                };
                match self.jobs.try_send(job) {
                    Ok(()) => {
                        side.failed = false;
                        side.pending = false;
                        side.queued = true;
                    }
                    Err(mpsc::TrySendError::Full(_)) => (),
                    Err(mpsc::TrySendError::Disconnected(_)) => {
                        side.pending = false;
                        notice = Some(format!("DECK {deck}    Stems unavailable"));
                    }
                }
            }
            side.busy
                .set_bool(side.pending || side.queued || audio.stems().is_some());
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
