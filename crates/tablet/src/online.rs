//! Online sources are deliberately separate. The provider view has no path
//! to the audio engine. Only the user's direct file has a deck destination.
use super::{online_file as file, online_pages, AppWindow, DeckControls, OnlineUi, DECKS};
use opendj_engine::{decode, loader, Audio, AudioEngine, LoadedTracks};
use slint::ComponentHandle;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Weak};
use std::time::Duration;

type Result<T> = std::result::Result<T, &'static str>;
const INVALID: &str = "Couldn’t decode this file. Check its length and audio format.";
const CHANGED: &str = "Deck changed or playing. Pause it and load again.";

#[derive(Default)]
struct Progress {
    stop: AtomicBool,
    decoding: AtomicBool,
    bytes: AtomicUsize,
}
struct Job {
    file: file::File,
    progress: Arc<Progress>,
    reply: mpsc::Sender<Result<Arc<Audio>>>,
}

fn fetch(source: &file::File, progress: &Progress) -> Result<Arc<Audio>> {
    let stopped = || progress.stop.load(Ordering::Relaxed);
    if stopped() {
        return Err("Cancelled.");
    }
    let builder = ureq::Agent::config_builder();
    #[cfg(target_os = "ios")]
    let builder = builder.tls_config(
        ureq::tls::TlsConfig::builder()
            .provider(ureq::tls::TlsProvider::NativeTls)
            .root_certs(ureq::tls::RootCerts::PlatformVerifier)
            .build(),
    );
    let agent: ureq::Agent = builder
        .max_redirects(0)
        .timeout_global(Some(Duration::from_secs(90)))
        .build()
        .into();
    let mut response = agent
        .get(source.url.as_str())
        .header("Accept-Encoding", "identity")
        .call()
        .map_err(|_| "Can’t open that audio file. Check the link and connection.")?;
    if response.status().as_u16() != 200 {
        return Err("Use the final direct file link, without redirects.");
    }
    let headers = response.headers();
    if let Some(mime) = headers.get("content-type").and_then(|h| h.to_str().ok()) {
        let kind = mime
            .split(';')
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        if !(kind.starts_with("audio/")
            || matches!(
                kind.as_str(),
                "application/octet-stream" | "application/ogg" | "video/mp4"
            ))
        {
            return Err("The link returned a page or unsupported file.");
        }
    }
    let size = headers
        .get("content-length")
        .and_then(|h| h.to_str().ok())
        .and_then(|n| n.parse().ok());
    let reader = response
        .body_mut()
        .with_config()
        .limit(file::MAX_BYTES as u64 + 1)
        .reader();
    let data = file::read_audio(reader, size, &progress.stop, &progress.bytes)?;
    progress.decoding.store(true, Ordering::Relaxed);
    let name = format!("online.{}", source.extension);
    let decoder =
        decode::Decoder::open_memory_bounded(&name, data, file::MAX_FRAMES).map_err(|_| INVALID)?;
    let audio = decoder
        .run(|a| !stopped() && file::allowed(a.sample_rate, a.decoded()))
        .map_err(|_| INVALID)?;
    if !file::allowed(audio.sample_rate, audio.len()) {
        return Err(file::SIZE);
    }
    Ok(audio)
}

struct Pending {
    deck: usize,
    previous: Option<Weak<Audio>>,
    title: String,
    progress: Arc<Progress>,
    result: mpsc::Receiver<Result<Arc<Audio>>>,
}
impl Drop for Pending {
    fn drop(&mut self) {
        self.progress.stop.store(true, Ordering::Relaxed);
    }
}

// Analysis replaces the track object as the waveform fills in. Its audio
// remains the same. A new file, even a reload of the same song, must win.
fn current(loaded: &LoadedTracks, deck: usize) -> Result<Option<Weak<Audio>>> {
    let guard = loaded.read().map_err(|_| CHANGED)?;
    Ok(guard[deck]
        .as_ref()
        .and_then(|t| t.audio.as_ref())
        .map(Arc::downgrade))
}

impl Pending {
    fn poll(&self, engine: &AudioEngine, decks: &[DeckControls; DECKS]) -> Result<bool> {
        if !decks[self.deck].guard.allows() || loader::asked(self.deck).is_some() {
            return Err(CHANGED);
        }
        match (&self.previous, current(&engine.loaded_tracks(), self.deck)?) {
            (None, None) => (),
            (Some(a), Some(b)) if Weak::ptr_eq(a, &b) => (),
            _ => return Err(CHANGED),
        }
        match self.result.try_recv() {
            Ok(audio) => {
                if engine.load_user_audio(self.deck, &self.title, audio?) {
                    Ok(true)
                } else {
                    Err(CHANGED)
                }
            }
            Err(mpsc::TryRecvError::Empty) => Ok(false),
            Err(_) => Err("The audio worker stopped. Reopen FR-AZ and try again."),
        }
    }
}

pub fn setup(window: &AppWindow, engine: Rc<AudioEngine>, decks: Rc<[DeckControls; DECKS]>) {
    let ui = window.global::<OnlineUi>();
    let weak = window.as_weak();
    let controls = decks.clone();
    ui.on_open(move |provider, input| {
        let Some(w) = weak.upgrade() else { return };
        let ui = w.global::<OnlineUi>();
        if controls.iter().any(|d| d.play.get_bool()) {
            ui.set_status("Pause all decks before opening a service player.".into());
            return;
        }
        if let Err(reason) = online_pages::open(provider, input.as_str()) {
            ui.set_status(reason.into());
        }
    });

    // One worker and one queued job. Repeated cancellation never starts a
    // pile of concurrent HTTP requests, even if a server stalls on a read.
    let (send, jobs) = mpsc::sync_channel::<Job>(1);
    let _worker = std::thread::Builder::new()
        .name("user-audio".into())
        .spawn(move || {
            for job in jobs {
                let _ = job.reply.send(fetch(&job.file, &job.progress));
            }
        });
    let active = Rc::new(RefCell::new(None::<Pending>));
    let timer = Rc::new(slint::Timer::default());
    let cancel = active.clone();
    let stop = timer.clone();
    let weak = window.as_weak();
    ui.on_cancel(move || {
        stop.stop();
        cancel.borrow_mut().take();
        if let Some(w) = weak.upgrade() {
            w.global::<OnlineUi>().set_busy(false);
        }
    });
    let weak = window.as_weak();
    ui.on_load(move |index, input| {
        let Some(w) = weak.upgrade() else { return };
        let ui = w.global::<OnlineUi>();
        let deck = index as usize;
        if active.borrow().is_some() || deck >= DECKS {
            return;
        }
        let start = || -> Result<Pending> {
            if !decks[deck].guard.allows() || loader::asked(deck).is_some() {
                return Err("Choose an idle deck or lower its channel fader if enabled.");
            }
            let previous = current(&engine.loaded_tracks(), deck)?;
            let file = file::parse(input.as_str(), decode::EXTENSIONS)?;
            let title = file.title.clone();
            let progress = Arc::new(Progress::default());
            let (reply, result) = mpsc::channel();
            send.try_send(Job {
                file,
                progress: progress.clone(),
                reply,
            })
            .map_err(|_| "Previous transfer is closing. Try again shortly.")?;
            Ok(Pending {
                deck,
                previous,
                title,
                progress,
                result,
            })
        };
        match start() {
            Ok(p) => *active.borrow_mut() = Some(p),
            Err(e) => {
                ui.set_status(e.into());
                return;
            }
        }
        ui.set_busy(true);
        ui.set_status("Connecting…".into());
        let (weak, active, engine, decks) =
            (w.as_weak(), active.clone(), engine.clone(), decks.clone());
        let stop = Rc::downgrade(&timer);
        timer.start(
            slint::TimerMode::Repeated,
            Duration::from_millis(100),
            move || {
                let Some(w) = weak.upgrade() else { return };
                let ui = w.global::<OnlineUi>();
                let mut state = active.borrow_mut();
                let Some(p) = state.as_ref() else { return };
                match p.poll(&engine, &decks) {
                    Ok(false) => {
                        let n = p.progress.bytes.load(Ordering::Relaxed);
                        if p.progress.decoding.load(Ordering::Relaxed) {
                            ui.set_status("Decoding audio…".into());
                        } else if n > 0 {
                            ui.set_status(
                                format!("{:.1} MiB received", n as f64 / 1048576.0).into(),
                            );
                        }
                        return;
                    }
                    Ok(true) => {
                        ui.set_shown(false);
                        w.invoke_select_layer(deck as i32);
                        w.set_panel(3);
                    }
                    Err(e) => ui.set_status(e.into()),
                }
                state.take();
                ui.set_busy(false);
                if let Some(t) = stop.upgrade() {
                    t.stop();
                }
            },
        );
    });
}
