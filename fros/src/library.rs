use super::*;
use dj::{key::Key, scan, BeatGrid, Hotcue};

pub fn clock(t: f64) -> String {
    let s = t.abs() as u64;
    format!("{:02}:{:02}", s / 60, s % 60)
}
pub fn key(t: &Track) -> String {
    Key::parse(&t.key)
        .map(|k| format!("{}  /  {}", k.camelot(), k.name()))
        .unwrap_or_else(|| {
            if t.key.is_empty() {
                "—".into()
            } else {
                t.key.clone()
            }
        })
}
pub fn demo(path: &Path, id: usize) -> Arc<Track> {
    let mut t = scan::read_track(id, path);
    let (title, bpm, k) = if id == 0 {
        ("Meridian", 126., "Am")
    } else {
        ("Night Relay", 128., "Dm")
    };
    t.title = title.into();
    t.artist = "Fundravers  /  Test Pressing".into();
    t.key = k.into();
    t.info.key_detected = Some(false);
    t.set_grid(BeatGrid::constant(bpm, 0.));
    t.info.grid_locked = true;
    t.info.fixed_grid = true;
    t.info.hotcues = [0, 8, 16, 24, 28, 32, 48, 56]
        .into_iter()
        .enumerate()
        .map(|(i, bar)| Hotcue {
            number: i,
            seconds: t.seconds_at(4. * bar as f64),
            ..Default::default()
        })
        .collect();
    Arc::new(t)
}
struct ExportRow {
    order: usize,
    title: String,
    artist: String,
    bpm: f64,
    key: String,
    playlists: String,
}

impl ExportRow {
    fn apply(&self, t: &mut Track) {
        if !self.title.is_empty() {
            t.title.clone_from(&self.title);
        }
        if !self.artist.is_empty() {
            t.artist.clone_from(&self.artist);
        }
        if !self.key.is_empty() {
            t.key.clone_from(&self.key);
            t.info.key_detected = Some(false);
        }
        // The PDB has tempo but no beat phase. Leave grid analysis enabled.
        if self.bpm.is_finite() && self.bpm > 0. {
            t.bpm = self.bpm;
        }
        if !self.playlists.is_empty() {
            if !t.info.comment.is_empty() {
                t.info.comment.push(' ');
            }
            t.info.comment.push_str(&self.playlists);
        }
    }
}

fn export_index(root: &Path) -> HashMap<PathBuf, ExportRow> {
    // Embed our own parser. Never execute a script from the selected volume.
    let mut command = std::process::Command::new(if cfg!(windows) { "py" } else { "python3" });
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.arg("-3").creation_flags(0x08000000);
    }
    let result = command
        .args(["-I", "-B", "-c", include_str!("../export_index.py")])
        .arg(root)
        .output();
    let bytes = match result {
        Ok(out) if out.status.success() => out.stdout,
        Ok(out) => {
            eprintln!(
                "USB index skipped: {}",
                String::from_utf8_lossy(&out.stderr)
            );
            return HashMap::new();
        }
        Err(e) => {
            eprintln!("USB index skipped: {e}");
            return HashMap::new();
        }
    };
    let mut index = HashMap::new();
    for (order, line) in String::from_utf8_lossy(&bytes).lines().enumerate() {
        let fields: Vec<_> = line.split('\t').collect();
        let [path, title, artist, bpm, key, lists] = fields.as_slice() else {
            continue;
        };
        if path.contains([':', '\\']) || path.split('/').any(|part| matches!(part, "" | "." | ".."))
        {
            continue;
        }
        index.insert(
            root.join(path),
            ExportRow {
                order,
                title: title.trim().into(),
                artist: artist.trim().into(),
                bpm: bpm.parse().unwrap_or_default(),
                key: key.trim().into(),
                playlists: lists.trim().into(),
            },
        );
    }
    index
}

pub fn scan_worker(paths: Vec<PathBuf>, start: usize) -> mpsc::Receiver<Arc<Track>> {
    let (tx, rx) = mpsc::sync_channel(128);
    std::thread::spawn(move || {
        let mut id = start;
        let mut exports: HashMap<PathBuf, ExportRow> = HashMap::new();
        let mut loaded = HashSet::<PathBuf>::new();
        for p in paths {
            // Only open audio discovered by the regular scanner or explicitly
            // selected by the DJ. PDB paths are lookup keys, never file inputs.
            let mut files = if p.is_dir() {
                scan::find_audio_files(&p)
            } else if p.is_file() && scan::is_audio(&p) {
                vec![p.clone()]
            } else {
                eprintln!("No music source: {}", p.display());
                continue;
            };
            if let Some(root) = p.ancestors().find(|dir| {
                loaded.contains(*dir) || dir.join("PIONEER/rekordbox/export.pdb").is_file()
            }) {
                if loaded.insert(root.to_path_buf()) {
                    exports.extend(export_index(root));
                }
            }
            files.sort_by_key(|f| exports.get(f).map_or(usize::MAX, |row| row.order));
            for file in files {
                let mut track = scan::read_track(id, &file);
                if let Some(row) = exports.get(&file) {
                    row.apply(&mut track);
                }
                if tx.send(Arc::new(track)).is_err() {
                    return;
                }
                id += 1;
            }
        }
    });
    rx
}
const PAGE: usize = 12;

pub fn practice(folder: &Path, songs: &mut Vec<Arc<Track>>) {
    for (n, line) in include_str!("../practice.tsv").lines().enumerate() {
        let mut parts = line.split('\t');
        let title = parts.next().unwrap();
        let bpm = parts.next().unwrap().parse::<f64>().unwrap();
        let key = parts.nth(1).unwrap();
        let path = folder.join(format!("{:02} - {title}.wav", n + 3));
        if !path.exists() {
            continue;
        }
        let mut t = scan::read_track(songs.len(), &path);
        t.title = title.into();
        t.artist = "Fundravers  /  Practice Series".into();
        t.key = key.into();
        t.info.key_detected = Some(false);
        t.set_grid(BeatGrid::constant(bpm, 0.));
        t.info.grid_locked = true;
        t.info.fixed_grid = true;
        songs.push(Arc::new(t));
    }
}

// Only tiny browser images cross the thread boundary. The decoder and full
// waveform are dropped here. Never hold a deck's decoded audio in this cache.
use std::collections::HashMap;
struct Detail {
    id: usize,
    bpm: f64,
    key: String,
    wave: Vec<u8>,
    cover: Option<dj::cover::Cover>,
}
fn prepare(track: &Track) -> Detail {
    let mut detail = Detail {
        id: track.id,
        bpm: track.bpm,
        key: track.key.clone(),
        wave: vec![],
        cover: None,
    };
    let dj::Source::File(path) = &track.source else {
        return detail;
    };
    detail.cover = dj::cover::find_sized(path, &track.album, 56);
    // Avoid whole-file decoding for long recordings or unknown lengths.
    let mut cached = dj::cache::load(path);
    if track.duration > 0. && track.duration <= 900. && cached.is_none() {
        if let Err(e) = dj::loader::analyse_file(track, false) {
            eprintln!("Browser analysis skipped {}: {e}", track.title);
            return detail;
        }
        cached = dj::cache::load(path);
    }
    if let Some(a) = cached {
        if detail.bpm <= 0. {
            detail.bpm = a.bpm;
        }
        if let Some(k) = a.key.filter(|_| detail.key.is_empty()) {
            detail.key = k.name();
        }
        if !a.waveform.is_empty() {
            let mut view = track.clone();
            view.waveform = Arc::new(a.waveform);
            if view.duration <= 0. {
                view.duration =
                    view.waveform.levels[0].len() as f64 / view.waveform.bins_per_second;
            }
            detail.wave = wave::thumbnail(&view);
        }
    }
    detail
}
struct Thumb {
    art: Image,
    wave: Image,
    used: u64,
}
pub struct Library {
    pub tagged: HashSet<usize>,
    pub played: HashSet<usize>,
    pub covers: Vec<Image>,
    pub all: Vec<Arc<Track>>,
    thumbs: HashMap<usize, Thumb>,
    pending: HashSet<usize>,
    jobs: mpsc::SyncSender<Arc<Track>>,
    done: mpsc::Receiver<Detail>,
    seq: u64,
}
impl Library {
    pub fn demo_count(&self) -> usize {
        self.covers.len()
    }
    pub fn new(all: Vec<Arc<Track>>) -> Self {
        let (jobs, rx) = mpsc::sync_channel::<Arc<Track>>(24);
        let (send, done) = mpsc::sync_channel(4);
        std::thread::spawn(move || {
            while let Ok(t) = rx.recv() {
                if send.send(prepare(&t)).is_err() {
                    break;
                }
            }
        });
        Self {
            covers: (0..all.len()).map(wave::sleeve).collect(),
            all,
            played: HashSet::new(),
            tagged: HashSet::new(),
            thumbs: HashMap::new(),
            pending: HashSet::new(),
            jobs,
            done,
            seq: 0,
        }
    }
    fn request(&mut self, i: usize) {
        self.seq += 1;
        if let Some(entry) = self.thumbs.get_mut(&i) {
            entry.used = self.seq;
        } else if !self.pending.contains(&i) && self.jobs.try_send(self.all[i].clone()).is_ok() {
            self.pending.insert(i);
        }
    }
    pub fn update(&mut self) -> bool {
        let mut changed = false;
        for d in self.done.try_iter().take(4) {
            changed = true;
            self.pending.remove(&d.id);
            let t = Arc::make_mut(&mut self.all[d.id]);
            if t.bpm <= 0. && d.bpm > 0. {
                t.bpm = d.bpm;
            }
            if t.key.is_empty() {
                t.key = d.key;
                t.info.key_detected = Some(true);
            }
            let art = self
                .covers
                .get(d.id)
                .cloned()
                .or_else(|| {
                    d.cover.map(|c| {
                        Image::from_rgba8(
                            slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(
                                &c.rgba, c.width, c.height,
                            ),
                        )
                    })
                })
                .unwrap_or_default();
            let wave = if d.wave.is_empty() {
                Image::default()
            } else {
                Image::from_rgb8(
                    slint::SharedPixelBuffer::<slint::Rgb8Pixel>::clone_from_slice(
                        &d.wave, 210, 44,
                    ),
                )
            };
            if self.thumbs.len() >= 192 {
                if let Some((&id, _)) = self.thumbs.iter().min_by_key(|(_, v)| v.used) {
                    self.thumbs.remove(&id);
                }
            }
            self.seq += 1;
            self.thumbs.insert(
                d.id,
                Thumb {
                    art,
                    wave,
                    used: self.seq,
                },
            );
        }
        changed
    }
    pub fn warm(&mut self) {
        for i in 0..self.covers.len() {
            self.request(i);
        }
    }
    pub fn ready(&self) -> bool {
        self.pending.is_empty()
    }
}

#[derive(Default)]
pub struct Browser {
    pub cursor: usize,
    pub rows: Vec<usize>,
    query: String,
    pub sort: i32,
    pub filter: i32,
    pub dirty: bool,
    pub moved: bool,
    reference: (String, i32),
    count: usize,
    current: Option<usize>,
}
impl Browser {
    pub fn start(&self) -> usize {
        self.cursor
            .saturating_sub(5)
            .min(self.rows.len().saturating_sub(PAGE))
    }
    pub fn change(&mut self, delta: isize) {
        self.cursor = self
            .cursor
            .saturating_add_signed(delta)
            .min(self.rows.len().saturating_sub(1));
        self.moved = true;
    }
    pub fn selected(&self) -> Option<usize> {
        self.rows.get(self.cursor).copied()
    }
    pub fn sort_by(&mut self, n: i32) {
        self.sort = if self.sort == n { -n } else { n };
        self.dirty = true;
    }
    pub fn filter_by(&mut self, n: i32) {
        self.filter = if self.filter == n { 0 } else { n };
        self.rows.clear();
        self.cursor = 0;
        self.dirty = true;
    }
    pub fn refresh(
        &mut self,
        w: &Deck,
        lib: &mut Library,
        current: Option<usize>,
        ref_key: String,
        bpm: f64,
    ) {
        let query = w.get_query().trim().to_lowercase();
        let reference = (ref_key, (bpm * 10.).round() as i32);
        if !self.dirty
            && !self.moved
            && self.query == query
            && self.reference == reference
            && self.current == current
            && self.count == lib.all.len()
        {
            return;
        }
        let reindex = self.query != query
            || self.count != lib.all.len()
            || self.reference != reference
            || self.dirty;
        let keep = if self.query == query {
            self.selected()
        } else {
            self.cursor = 0;
            None
        };
        self.query = query;
        self.current = current;
        self.reference = reference;
        self.count = lib.all.len();
        let k = Key::parse(&self.reference.0);
        let fits = |t: &Track| {
            k.zip(Key::parse(&t.key))
                .is_some_and(|(a, b)| a.compatible(b))
        };
        let all = &lib.all;
        if reindex {
            self.rows = (0..all.len())
                .filter(|&i| {
                    let t = &all[i];
                    let show = match self.filter {
                        1 => lib.tagged.contains(&i),
                        2 => lib.played.contains(&i),
                        3 => fits(t),
                        4 => bpm > 0. && t.bpm > 0. && (t.bpm - bpm).abs() <= 4.,
                        5 => i >= lib.demo_count(),
                        _ => true,
                    };
                    show && (self.query.is_empty()
                        || t.title.to_lowercase().contains(&self.query)
                        || t.artist.to_lowercase().contains(&self.query)
                        || t.info.comment.to_lowercase().contains(&self.query))
                })
                .collect();
            match self.sort.abs() {
                2 => self
                    .rows
                    .sort_by_cached_key(|&i| all[i].title.to_lowercase()),
                3 => self
                    .rows
                    .sort_by(|&i, &j| all[i].bpm.total_cmp(&all[j].bpm)),
                4 => self.rows.sort_by_cached_key(|&i| {
                    Key::parse(&all[i].key).map(|k| (k.camelot_number(), k.camelot()))
                }),
                _ => (),
            }
            if self.sort < 0 {
                self.rows.reverse();
            }
            if let Some(j) = keep.and_then(|i| self.rows.iter().position(|x| *x == i)) {
                self.cursor = j;
            }
        }
        self.change(0);
        self.dirty = false;
        self.moved = false;
        w.set_selected((self.cursor - self.start()) as i32);
        w.set_list_filter(self.filter);
        w.set_order(self.sort);
        w.set_is_tagged(self.selected().is_some_and(|i| lib.tagged.contains(&i)));
        w.set_status(format!("{:04}", self.rows.len()).into());
        w.set_list_size(self.rows.len() as i32);
        w.set_first_row(self.start() as i32);
        w.set_demo_list(lib.all.len() == lib.covers.len());
        let mut songs = vec![];
        for &i in self.rows.iter().skip(self.start()).take(PAGE) {
            lib.request(i);
            let t = &lib.all[i];
            let thumb = lib.thumbs.get(&i);
            let key = Key::parse(&t.key)
                .map(|k| k.name().to_string())
                .unwrap_or_else(|| "—".into());
            songs.push(Song {
                number: format!("{:03}", i + 1).into(),
                name: t.title.clone().into(),
                artist: t.artist.clone().into(),
                bpm: if t.bpm > 0. {
                    format!("{:.1}", t.bpm).into()
                } else {
                    "—".into()
                },
                musical_key: key.into(),
                compatible: fits(t),
                tagged: lib.tagged.contains(&i),
                played: lib.played.contains(&i),
                loaded: Some(i) == current,
                id: i as i32,
                art: thumb.map(|v| v.art.clone()).unwrap_or_default(),
                waveform: thumb.map(|v| v.wave.clone()).unwrap_or_default(),
                pending: thumb.is_none(),
                length: clock(t.duration).into(),
            });
        }
        w.set_songs(list(songs));
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn independent_navigation() {
        let mut l = Browser::default();
        let r = Browser::default();
        l.rows = (0..20).collect();
        l.change(100);
        assert_eq!((l.start(), l.cursor), (8, 19));
        assert_eq!(r.cursor, 0);
        l.change(-24);
        assert_eq!(l.start(), 0);
    }
    #[test]
    fn labels() {
        assert_eq!(clock(125.97), "02:05");
        assert_eq!(clock(-1.), "00:01");
    }
}
