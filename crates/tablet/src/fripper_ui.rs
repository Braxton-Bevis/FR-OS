//! The Files provider can block on Wi-Fi or iCloud. Polling, verification,
//! tags and copies all run on one bounded worker, outside the audio and UI loops.
use super::{
    folder,
    fripper::{Queue, State},
    online_pages, AppWindow, FripperUi, OnlineUi, Track,
};
use slint::ComponentHandle;
use std::{
    cell::RefCell,
    collections::HashMap,
    path::PathBuf,
    rc::Rc,
    sync::{
        atomic::{AtomicUsize, Ordering},
        mpsc, Arc,
    },
    time::{Duration, Instant},
};

pub const TRACK_FLAG: usize = 1usize << 60;

struct Job {
    root: PathBuf,
    epoch: usize,
    submit: Option<String>,
    refresh: bool,
}
#[derive(Clone)]
struct Row {
    link: String,
    text: String,
    track: Option<Arc<Track>>,
}
enum Event {
    Rows(Vec<Row>),
    Change(Row),
    Notice(&'static str),
    Submitted,
    Retry,
    Done,
}

fn run(jobs: mpsc::Receiver<Job>, out: mpsc::Sender<(usize, Event)>, generation: Arc<AtomicUsize>) {
    let mut current: Option<Queue> = None;
    let mut cached = HashMap::<String, Arc<Track>>::new();
    let mut rejected = std::collections::HashSet::<String>::new();
    let mut epoch = 0;
    let Some(config) = opendj_engine::paths::config_base() else {
        return;
    };
    let library = super::local_music_folder();
    for job in jobs {
        let live = || generation.load(Ordering::Relaxed) == job.epoch;
        let emit = |ev| {
            let _ = out.send((job.epoch, ev));
        };
        if !live() {
            continue;
        }
        if epoch != job.epoch || current.as_ref().is_none_or(|q| q.root != job.root) {
            cached.clear();
            rejected.clear();
            epoch = job.epoch;
            match Queue::open(job.root, &library, &config) {
                Ok(q) => current = Some(q),
                Err(e) => {
                    current = None;
                    if job.submit.is_some() {
                        emit(Event::Retry);
                    }
                    emit(Event::Notice(e));
                    emit(Event::Done);
                    continue;
                }
            }
        }
        let Some(queue) = current.as_mut() else {
            continue;
        };
        if job.refresh {
            rejected.clear();
        }
        cached.retain(|_, t| {
            super::path_of(t).is_some_and(|p| p.symlink_metadata().is_ok_and(|m| m.is_file()))
        });
        if let Some(url) = job.submit {
            if !live() {
                continue;
            }
            if let Err(e) = queue.submit(&url) {
                emit(Event::Retry);
                emit(Event::Notice(e));
                emit(Event::Done);
                continue;
            }
            emit(Event::Submitted);
            cached.remove(&url);
            rejected.remove(&url);
            rejected.retain(|k| queue.urls.contains(k));
            cached.retain(|k, _| queue.urls.contains(k));
            emit(Event::Notice(
                "Request saved. Keep the PC companion running.",
            ));
        }
        let rows: Vec<_> = queue
            .urls
            .iter()
            .map(|url| {
                let ready = cached.get(url).cloned();
                Row {
                    link: url.clone(),
                    text: if ready.is_some() {
                        "Ready · on iPad"
                    } else {
                        "Checking PC…"
                    }
                    .into(),
                    track: ready,
                }
            })
            .collect();
        emit(Event::Rows(rows));
        for url in &queue.urls {
            if !live() {
                break;
            }
            if cached.contains_key(url) || rejected.contains(url) {
                continue;
            }
            let mut row = Row {
                link: url.clone(),
                text: String::new(),
                track: None,
            };
            let mut tick = Instant::now();
            let result = queue.check(
                url,
                |p| {
                    opendj_engine::decode::Decoder::validate_file(
                        p,
                        super::online_file::MAX_FRAMES,
                        |rate, frames| live() && super::online_file::allowed(rate, frames),
                    )
                    .is_ok()
                },
                |n, total| {
                    if n != total && tick.elapsed() >= Duration::from_millis(300) {
                        tick = Instant::now();
                        emit(Event::Change(Row {
                            link: url.clone(),
                            text: format!("Downloading to iPad · {}%", n * 100 / total),
                            track: None,
                        }));
                    }
                    live()
                },
            );
            if !live() {
                break;
            }
            match result {
                Ok(State::Ready(path)) => {
                    let id =
                        usize::from_str_radix(&super::fripper::digest(url.as_bytes())[..12], 16)
                            .unwrap_or(0)
                            | TRACK_FLAG;
                    let track = Arc::new(opendj_engine::scan::read_track(id, &path));
                    row.text = "Ready · on iPad".into();
                    row.track = Some(track.clone());
                    cached.insert(url.clone(), track);
                }
                Err(super::fripper::BAD_AUDIO) => {
                    rejected.insert(url.clone());
                    row.text = super::fripper::BAD_AUDIO.into();
                }
                Ok(State::Waiting(t)) | Err(t) => row.text = t.into(),
            }
            emit(Event::Change(row));
        }
        emit(Event::Done);
    }
}

#[derive(Default)]
struct View {
    root: Option<PathBuf>,
    rows: Vec<Row>,
    selected: usize,
    pending: std::collections::VecDeque<String>,
    busy: bool,
    retry: bool,
    refresh: bool,
    epoch: usize,
    follow: Option<String>,
}
impl View {
    fn show(&self, ui: &FripperUi<'_>) {
        ui.set_count(self.rows.len() as i32);
        ui.set_pending(!self.pending.is_empty());
        ui.set_retry(self.retry);
        ui.set_position(self.selected as i32 + 1);
        let row = self.rows.get(self.selected);
        ui.set_ready(row.is_some_and(|r| r.track.is_some()));
        if let Some(r) = row {
            let link = r.link.trim_start_matches("https://");
            ui.set_link(link.into());
            ui.set_title(
                r.track
                    .as_ref()
                    .map_or_else(
                        || {
                            link.replace("soundcloud.com/", "SoundCloud · ")
                                .replace("tidal.com/track/", "TIDAL · Track ")
                        },
                        |t| t.title.clone(),
                    )
                    .into(),
            );
            ui.set_state(r.text.clone().into());
        }
    }
    fn send(&mut self, w: &AppWindow, input: &str) {
        let ui = w.global::<FripperUi>();
        let online = w.global::<OnlineUi>();
        let Some(link) = online_pages::track_url(input) else {
            online.set_status("Paste one public TIDAL or SoundCloud track URL. Open short links first, then share.".into());
            return;
        };
        ui.set_active(true);
        online.set_shown(true);
        self.retry = false;
        if self.pending.len() >= 16 {
            ui.set_notice("Queue busy. Try again shortly.".into());
            return;
        }
        if !self.pending.contains(&link) {
            self.pending.push_back(link);
        }
        ui.set_notice(
            if self.root.is_some() {
                "Sending to PC…"
            } else {
                "Choose the shared folder to send this request."
            }
            .into(),
        );
        self.show(&ui);
    }
}

pub fn setup(w: &AppWindow, load: impl Fn(usize, Arc<Track>) -> bool + 'static) -> slint::Timer {
    let (tx, jobs) = mpsc::sync_channel(1);
    let (out, rx) = mpsc::channel();
    let generation = Arc::new(AtomicUsize::new(0));
    let worker = generation.clone();
    let _ = std::thread::Builder::new()
        .name("fripper-files".to_owned())
        .spawn(move || run(jobs, out, worker));
    let view = Rc::new(RefCell::new(View::default()));
    let ui = w.global::<FripperUi>();
    ui.on_connect(folder::pick_fripper);
    {
        let view = view.clone();
        let generation = generation.clone();
        let weak = w.as_weak();
        ui.on_forget(move || {
            folder::forget_fripper();
            generation.fetch_add(1, Ordering::Relaxed);
            *view.borrow_mut() = View::default();
            if let Some(w) = weak.upgrade() {
                let ui = w.global::<FripperUi>();
                ui.set_folder("".into());
                ui.set_notice("Disconnected. Saved tracks remain in Files.".into());
                view.borrow().show(&ui);
            }
        });
    }
    {
        let view = view.clone();
        let weak = w.as_weak();
        ui.on_send(move |s| {
            if let Some(w) = weak.upgrade() {
                view.borrow_mut().send(&w, s.as_str());
            }
        });
    }
    {
        let view = view.clone();
        let weak = w.as_weak();
        ui.on_step(move |n| {
            if let Some(w) = weak.upgrade() {
                let mut v = view.borrow_mut();
                if !v.rows.is_empty() {
                    v.selected = (v.selected as i32 + n).rem_euclid(v.rows.len() as i32) as usize;
                    let ui = w.global::<FripperUi>();
                    ui.set_notice("".into());
                    v.show(&ui);
                }
            }
        });
    }
    {
        let view = view.clone();
        let weak = w.as_weak();
        ui.on_refresh(move || {
            let mut v = view.borrow_mut();
            v.refresh = true;
            v.retry = false;
            if let Some(w) = weak.upgrade() {
                w.global::<FripperUi>().set_notice("".into());
            }
        });
    }
    {
        let view = view.clone();
        let weak = w.as_weak();
        ui.on_load(move |d| {
            let Some(w) = weak.upgrade() else { return };
            let v = view.borrow();
            if let Some(t) = v.rows.get(v.selected).and_then(|r| r.track.clone()) {
                if load(d as usize, t) {
                    w.global::<OnlineUi>().set_shown(false);
                    w.global::<FripperUi>().set_notice("".into());
                } else {
                    w.global::<FripperUi>().set_notice(
                        "Pause this deck or lower its channel fader if enabled.".into(),
                    );
                }
            }
        });
    }
    let weak = w.as_weak();
    let timer = slint::Timer::default();
    let mut next = Instant::now();
    let mut was_open = false;
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(200),
        move || {
            let Some(w) = weak.upgrade() else { return };
            if !super::session::on_screen() {
                return;
            }
            let ui = w.global::<FripperUi>();
            let mut v = view.borrow_mut();
            let open = ui.get_active() && w.global::<OnlineUi>().get_shown();
            if open && !was_open {
                v.refresh = true;
            }
            was_open = open;
            let root = folder::fripper_folder();
            if root != v.root {
                // Never forward a request intended for a different PC.
                // Preserve the first link while the user pairs the first folder.
                let cancelled = v.root.is_some() && !v.pending.is_empty();
                if cancelled {
                    v.pending.clear();
                }
                v.root = root;
                v.rows.clear();
                v.selected = 0;
                v.busy = false;
                v.refresh = true;
                v.follow = None;
                v.retry = false;
                v.epoch = generation.fetch_add(1, Ordering::Relaxed) + 1;
                ui.set_folder(
                    v.root
                        .as_ref()
                        .map(|p| super::folder_name(p))
                        .unwrap_or_default()
                        .into(),
                );
                ui.set_notice(
                    if cancelled {
                        "Folder changed. Send the track again for this PC."
                    } else {
                        ""
                    }
                    .into(),
                );
                v.show(&ui);
            }
            if let Some(text) = folder::fripper_notice() {
                ui.set_notice(text.into());
            }
            while let Some(input) = online_pages::take_shared() {
                v.send(&w, &input);
            }
            while let Ok((epoch, ev)) = rx.try_recv() {
                if v.epoch != epoch {
                    continue;
                }
                match ev {
                    Event::Submitted => {
                        v.pending.pop_front();
                        v.retry = false;
                        v.show(&ui);
                    }
                    Event::Retry => {
                        v.retry = true;
                        v.follow = None;
                        v.show(&ui);
                    }
                    Event::Notice(s) => ui.set_notice(s.into()),
                    Event::Rows(mut rows) => {
                        // Do not flash the list back to "Checking" on every poll.
                        for row in &mut rows {
                            if row.track.is_none() {
                                if let Some(prev) = v
                                    .rows
                                    .iter()
                                    .find(|r| r.link == row.link && r.track.is_none())
                                {
                                    row.text.clone_from(&prev.text);
                                }
                            }
                        }
                        if let Some(link) = v.follow.take() {
                            v.selected = rows.iter().position(|r| r.link == link).unwrap_or(0);
                        }
                        v.rows = rows;
                        v.selected = v.selected.min(v.rows.len().saturating_sub(1));
                        v.show(&ui);
                    }
                    Event::Change(row) => {
                        if let Some(i) = v.rows.iter().position(|r| r.link == row.link) {
                            if row.track.is_some() && v.rows[i].track.is_none() {
                                ui.set_notice("Saved in On My iPad → FR-OS → FRipper".into());
                            }
                            v.rows[i] = row;
                            if v.selected == i {
                                v.show(&ui);
                            }
                        }
                    }
                    Event::Done => {
                        v.busy = false;
                        next = Instant::now() + Duration::from_secs(4);
                    }
                }
            }
            if v.busy || (v.retry && !v.refresh) {
                return;
            }
            let Some(root) = v.root.clone() else { return };
            if !v.refresh
                && v.pending.is_empty()
                && (Instant::now() < next || v.rows.iter().all(|r| r.track.is_some()))
            {
                return;
            }
            let submit = v.pending.front().cloned();
            match tx.try_send(Job {
                root,
                epoch: v.epoch,
                submit: submit.clone(),
                refresh: v.refresh,
            }) {
                Ok(()) => {
                    v.busy = true;
                    v.refresh = false;
                    v.follow = submit;
                }
                Err(mpsc::TrySendError::Full(_)) => (),
                Err(_) => {
                    ui.set_notice("Restart FR-OS to reconnect to the PC.".into());
                    v.refresh = false;
                }
            }
        },
    );
    timer
}
