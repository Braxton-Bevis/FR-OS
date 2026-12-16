//! Library Link has no path from a provider page or a URL to the LAN client.
//! Only a selected file from a paired computer can be copied. LOAD is separate.
use super::{
    library_link::{Client, Song},
    AppWindow, LinkSong, LinkUi, OnlineUi, Track,
};
use slint::{ComponentHandle, ModelRc, VecModel};
use std::{
    cell::RefCell,
    rc::Rc,
    sync::{
        atomic::{AtomicUsize, Ordering},
        mpsc, Arc,
    },
    time::{Duration, Instant},
};

pub const TRACK_FLAG: usize = 1usize << 60;

enum Job {
    Connect(String, String),
    Refresh,
    Copy(Song),
    Disconnect,
}
enum Reply {
    Library(Vec<Song>),
    Progress(String),
    Copied(Arc<Track>, &'static str),
    Error(&'static str),
}

fn worker(
    rx: mpsc::Receiver<(usize, Job)>,
    tx: mpsc::Sender<(usize, Reply)>,
    epoch: Arc<AtomicUsize>,
) {
    let mut client: Option<Client> = None;
    let library = super::local_music_folder().join("Library Link");
    for (serial, job) in rx {
        let live = || epoch.load(Ordering::Relaxed) == serial;
        if !live() {
            continue;
        }
        if matches!(job, Job::Disconnect) {
            client = None;
            continue;
        }
        let outcome = (|| match job {
            Job::Connect(address, code) => {
                client = None;
                let connection = Client::connect(&address, &code)?;
                if !live() {
                    return Err("Cancelled.");
                }
                let tracks = connection.list()?;
                if live() {
                    client = Some(connection);
                }
                Ok(Reply::Library(tracks))
            }
            Job::Refresh => Ok(Reply::Library(
                client
                    .as_ref()
                    .ok_or("Reconnect to the computer.")?
                    .list()?,
            )),
            Job::Copy(song) => {
                let mut tick = Instant::now();
                let path = client.as_ref().ok_or("Reconnect to the computer.")?.fetch(
                    &song,
                    &library,
                    |n, total| {
                        if tick.elapsed() >= Duration::from_millis(250) {
                            tick = Instant::now();
                            let message = if n >= total {
                                "Checking audio…".to_string()
                            } else {
                                format!("Copying · {}%", n * 100 / total.max(1))
                            };
                            let _ = tx.send((serial, Reply::Progress(message)));
                        }
                        live()
                    },
                )?;
                let id = usize::from_str_radix(&song.id[..12], 16).unwrap_or(0) | TRACK_FLAG;
                let mut track = opendj_engine::scan::read_track(id, &path);
                if track.title.is_empty()
                    || track.title.contains(&song.id)
                    || track.title.ends_with(']') && track.title.contains(&song.id[..12])
                {
                    track.title = song.title;
                }
                if track.artist.is_empty() {
                    track.artist = song.artist;
                }
                let prefs = super::settings::load();
                let mut status = "Saved in Files · Library Link";
                if prefs["prep_auto"].as_bool().unwrap_or(false) {
                    let _ = tx.send((serial, Reply::Progress("Analyzing local copy…".into())));
                    match opendj_engine::loader::analyse_file(&track, false) {
                        Ok(analyzed) => {
                            track = analyzed;
                            status = "Analyzed · ready to load";
                        }
                        Err(_) => {
                            return Ok(Reply::Copied(
                                Arc::new(track),
                                "Saved · analysis failed. Retry in DJ USB.",
                            ))
                        }
                    }
                }
                let track = Arc::new(track);
                if live() && prefs["prep_auto_export"].as_bool().unwrap_or(false) {
                    let progress = |_: f32, msg: String| {
                        let _ = tx.send((serial, Reply::Progress(msg)));
                    };
                    status = if super::dj_usb::after_copy(track.clone(), &prefs, &progress).is_ok()
                    {
                        "Ready · Files → FR-OS → DJ USB Exports"
                    } else {
                        "Saved · export failed. Retry in DJ USB."
                    };
                }
                Ok(Reply::Copied(track, status))
            }
            Job::Disconnect => unreachable!(),
        })();
        if live()
            && tx
                .send((serial, outcome.unwrap_or_else(Reply::Error)))
                .is_err()
        {
            break;
        }
    }
}

fn category(name: &str) -> (i32, &'static str) {
    match name {
        "tidal" => (1, "TIDAL"),
        "soundcloud" => (2, "SoundCloud"),
        _ => (3, "Local"),
    }
}
fn matches_query(song: &Song, query: &str, filter: i32) -> bool {
    (filter == 0 || category(&song.source).0 == filter)
        && (query.is_empty()
            || song.title.to_lowercase().contains(query)
            || song.artist.to_lowercase().contains(query))
}
struct View {
    tx: mpsc::SyncSender<(usize, Job)>,
    epoch: Arc<AtomicUsize>,
    songs: Vec<Song>,
    indexes: Vec<usize>,
    copy: Option<Arc<Track>>,
}
impl View {
    fn apply(&mut self, ui: &LinkUi<'_>, query: &str, filter: i32) {
        let needle = query.trim().to_lowercase();
        self.indexes.clear();
        let rows: Vec<_> = self
            .songs
            .iter()
            .enumerate()
            .filter_map(|(i, s)| {
                if !matches_query(s, &needle, filter) {
                    return None;
                }
                self.indexes.push(i);
                Some(LinkSong {
                    title: s.title.as_str().into(),
                    artist: s.artist.as_str().into(),
                    source: category(&s.source).1.into(),
                    format: s.ext.to_uppercase().into(),
                })
            })
            .collect();
        ui.set_query(query.into());
        ui.set_category(filter);
        ui.set_songs(ModelRc::new(VecModel::from(rows)));
        self.select(ui, -1);
    }
    fn select(&mut self, ui: &LinkUi<'_>, i: i32) {
        self.copy = None;
        ui.set_ready(false);
        ui.set_selected(i);
        ui.set_message("".into());
    }
    fn send(&self, ui: &LinkUi<'_>, job: Job, msg: &str) {
        let serial = self.epoch.fetch_add(1, Ordering::Relaxed) + 1;
        let busy = !matches!(job, Job::Disconnect);
        match self.tx.try_send((serial, job)) {
            Ok(()) => {
                ui.set_busy(busy);
                ui.set_message(msg.into());
            }
            Err(_) => {
                ui.set_busy(false);
                ui.set_message("Wait a moment and reconnect.".into());
            }
        }
    }
}

pub fn setup(w: &AppWindow, load: impl Fn(usize, Arc<Track>) -> bool + 'static) -> slint::Timer {
    let epoch = Arc::new(AtomicUsize::new(0));
    let (tx, rx) = mpsc::sync_channel(2);
    let (events, results) = mpsc::channel();
    let running = epoch.clone();
    let _ = std::thread::Builder::new()
        .name("library-link".into())
        .spawn(move || worker(rx, events, running));
    let view = Rc::new(RefCell::new(View {
        tx,
        epoch,
        songs: Vec::new(),
        indexes: Vec::new(),
        copy: None,
    }));
    let ui = w.global::<LinkUi>();
    {
        let weak = w.as_weak();
        let view = view.clone();
        ui.on_connect(move |addr, code| {
            let Some(w) = weak.upgrade() else { return };
            let ui = w.global::<LinkUi>();
            if ui.get_busy() || ui.get_connected() {
                return;
            }
            ui.set_address(addr.trim().into());
            view.borrow().send(
                &ui,
                Job::Connect(addr.to_string(), code.to_string()),
                "Connecting to the computer…",
            );
        });
    }
    {
        let weak = w.as_weak();
        let view = view.clone();
        ui.on_filter(move |q, f| {
            if let Some(w) = weak.upgrade() {
                let ui = w.global::<LinkUi>();
                if !ui.get_busy() {
                    view.borrow_mut().apply(&ui, q.as_str(), f);
                }
            }
        });
    }
    {
        let weak = w.as_weak();
        let view = view.clone();
        ui.on_select(move |i| {
            let Some(w) = weak.upgrade() else { return };
            let ui = w.global::<LinkUi>();
            let mut v = view.borrow_mut();
            if !ui.get_busy() && v.indexes.get(i as usize).is_some() && ui.get_selected() != i {
                v.select(&ui, i);
            }
        });
    }
    {
        let weak = w.as_weak();
        let view = view.clone();
        ui.on_refresh(move || {
            let Some(w) = weak.upgrade() else { return };
            let ui = w.global::<LinkUi>();
            if !ui.get_busy() {
                view.borrow()
                    .send(&ui, Job::Refresh, "Refreshing the library…");
            }
        });
    }
    {
        let weak = w.as_weak();
        let view = view.clone();
        ui.on_disconnect(move || {
            let Some(w) = weak.upgrade() else { return };
            let ui = w.global::<LinkUi>();
            let mut v = view.borrow_mut();
            v.songs.clear();
            v.apply(&ui, "", 0);
            ui.set_connected(false);
            v.send(
                &ui,
                Job::Disconnect,
                "Disconnected. Your copied tracks are still in Files.",
            );
        });
    }
    {
        let weak = w.as_weak();
        let view = view.clone();
        ui.on_cancel(move || {
            let Some(w) = weak.upgrade() else { return };
            let ui = w.global::<LinkUi>();
            let v = view.borrow();
            v.epoch.fetch_add(1, Ordering::Relaxed);
            ui.set_busy(false);
            ui.set_message("Cancelled.".into());
        });
    }
    {
        let weak = w.as_weak();
        let view = view.clone();
        ui.on_fetch(move || {
            let Some(w) = weak.upgrade() else { return };
            let ui = w.global::<LinkUi>();
            if ui.get_busy() {
                return;
            }
            let v = view.borrow();
            if let Some(&idx) = v.indexes.get(ui.get_selected() as usize) {
                v.send(&ui, Job::Copy(v.songs[idx].clone()), "Preparing the copy…");
            }
        });
    }
    {
        let weak = w.as_weak();
        let view = view.clone();
        ui.on_load(move |d| {
            let Some(w) = weak.upgrade() else { return };
            let ui = w.global::<LinkUi>();
            if ui.get_busy() || !ui.get_ready() {
                return;
            }
            let Some(track) = view.borrow().copy.clone() else {
                return;
            };
            if load(d as usize, track) {
                w.global::<OnlineUi>().set_shown(false);
                ui.set_message("Ready in Files".into());
            } else {
                ui.set_message("Deck busy. Check playback and fader.".into());
            }
        });
    }
    let weak = w.as_weak();
    let timer = slint::Timer::default();
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(125),
        move || {
            if !super::session::on_screen() {
                return;
            }
            let Some(w) = weak.upgrade() else { return };
            for (serial, event) in results.try_iter() {
                let mut v = view.borrow_mut();
                if serial != v.epoch.load(Ordering::Relaxed) {
                    continue;
                }
                let ui = w.global::<LinkUi>();
                ui.set_busy(matches!(event, Reply::Progress(_)));
                match event {
                    Reply::Library(tracks) => {
                        v.songs = tracks;
                        ui.set_connected(true);
                        v.apply(&ui, ui.get_query().as_str(), ui.get_category());
                    }
                    Reply::Progress(s) => ui.set_message(s.into()),
                    Reply::Copied(track, status) => {
                        v.copy = Some(track);
                        ui.set_ready(true);
                        ui.set_message(status.into());
                    }
                    Reply::Error(msg) => ui.set_message(msg.into()),
                }
            }
        },
    );
    timer
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn text_and_source_filters_intersect() {
        let song = Song {
            id: "0".repeat(64),
            title: "Carefree".into(),
            artist: "Kevin MacLeod".into(),
            ext: "mp3".into(),
            source: "soundcloud".into(),
            bytes: 10,
        };
        assert!(matches_query(&song, "care", 0));
        assert!(matches_query(&song, "macleod", 2));
        assert!(!matches_query(&song, "care", 1));
        assert!(!matches_query(&song, "different", 2));
    }
}
