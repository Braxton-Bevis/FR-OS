//! Visible browser rows only. All tag reads and analysis lookups run off
//! the UI and audio threads. Results follow the file through sorts, rather
//! than being delivered to a row number which could now be another song.
use super::*;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender};

struct Request {
    generation: u64,
    path: PathBuf,
    album: String,
    analysis: Option<PathBuf>,
    cancelled: Arc<AtomicBool>,
}

struct Artwork {
    request: Request,
    bins: Vec<[u8; 4]>,
    cover: Option<opendj_engine::cover::Cover>,
}

#[derive(Default)]
struct Images {
    bins: Vec<[u8; 4]>,
    look: wave::Look,
    wave: Option<Image>,
    cover: Option<Image>,
}

pub struct BrowserImages {
    visible: Rc<Cell<(usize, usize)>>,
    previous: std::ops::Range<usize>,
    look: wave::Look,
    generation: u64,
    pending: HashMap<PathBuf, Arc<AtomicBool>>,
    cache: HashMap<PathBuf, Images>,
    send: SyncSender<Request>,
    results: Receiver<Artwork>,
}

fn mini(bins: &[[u8; 4]], look: wave::Look) -> Option<Image> {
    if bins.is_empty() {
        return None;
    }
    const WIDTH: usize = 360;
    const HEIGHT: usize = 68;
    let mut img = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(WIDTH as u32, HEIGHT as u32);
    let pixels = img.make_mut_bytes();
    let colours = look.preview();
    for x in 0..WIDTH {
        let start = x * bins.len() / WIDTH;
        let end = ((x + 1) * bins.len() / WIDTH).max(start + 1);
        let &[peak, rms, mid, high] = bins[start..end].iter().max_by_key(|s| s[0])?;
        let total = (usize::from(peak) * 2 + usize::from(rms)) * HEIGHT / (255 * 3);
        let low = 255usize.saturating_sub(usize::from(mid) + usize::from(high));
        let bass = total * low / 255;
        let body = total * (255 - usize::from(high)) / 255;
        for y in 0..total {
            let at = 4 * ((HEIGHT - 1 - y) * WIDTH + x);
            let rgba = if y + 1 >= total || y >= body {
                colours[2]
            } else if y < bass {
                colours[0]
            } else {
                colours[1]
            };
            pixels[at..at + 4].copy_from_slice(&rgba);
        }
    }
    Some(Image::from_rgba8(img))
}

/// With no exported preview and no local analysis, stream into a fixed
/// number of buckets. The decoder never holds a whole song in memory.
fn from_audio(request: &Request) -> Option<Vec<[u8; 4]>> {
    let decoder = opendj_engine::decode::Decoder::open(&request.path).ok()?;
    let (_, frames) = decoder.frames()?;
    if frames == 0 {
        return None;
    }
    let mut peaks = [[0f32; 4]; 720];
    let stride = frames.div_ceil(peaks.len() as u64);
    let mut frame = 0u64;
    let mut last = 0f32;
    let mut low = 0f32;
    decoder
        .stream(|rate, samples| {
            if request.cancelled.load(Ordering::Relaxed) {
                return false;
            }
            let coeff = (1100.0 / rate as f32).min(1.);
            for stereo in samples.chunks_exact(2) {
                let v = if stereo[0].abs() > stereo[1].abs() {
                    stereo[0]
                } else {
                    stereo[1]
                };
                low += (v - low) * coeff;
                let hi = (v - last) * 0.5;
                last = v;
                let peak = &mut peaks[((frame / stride) as usize).min(719)];
                peak[0] = peak[0].max(v.abs());
                peak[1] += v * v;
                peak[2] += (v - low - hi).abs();
                peak[3] += hi.abs();
                frame += 1;
            }
            true
        })
        .ok()?;
    let n = stride as f32;
    let byte = |v: f32| (v.clamp(0., 1.) * 255.).round() as u8;
    Some(
        peaks
            .iter()
            .map(|&[peak, power, mid, high]| {
                let rms = (power / n).sqrt();
                let total = n * rms.max(0.001);
                [byte(peak), byte(rms), byte(mid / total), byte(high / total)]
            })
            .collect(),
    )
}

impl BrowserImages {
    pub fn new(window: &AppWindow) -> Self {
        let visible = Rc::new(Cell::new((0, 18)));
        let cells = visible.clone();
        window.on_visible_rows(move |first, count| {
            cells.set((first.max(0) as usize, count.clamp(0, 36) as usize))
        });
        let (send, rx) = sync_channel::<Request>(6);
        let (tx, results) = sync_channel(6);
        std::thread::spawn(move || {
            while let Ok(request) = rx.recv() {
                if request.cancelled.load(Ordering::Relaxed) {
                    continue;
                }
                let bins = request
                    .analysis
                    .as_deref()
                    .and_then(usb_wave::exported)
                    .or_else(|| {
                        opendj_engine::cache::overview(&request.path).filter(|x| !x.is_empty())
                    })
                    .or_else(|| from_audio(&request))
                    .unwrap_or_default();
                if request.cancelled.load(Ordering::Relaxed) {
                    continue;
                }
                let cover = opendj_engine::cover::find_sized(&request.path, &request.album, 90);
                if tx
                    .send(Artwork {
                        request,
                        bins,
                        cover,
                    })
                    .is_err()
                {
                    break;
                }
            }
        });
        Self {
            visible,
            previous: 0..0,
            look: wave::Look::default(),
            generation: 0,
            cache: HashMap::new(),
            pending: HashMap::new(),
            send,
            results,
        }
    }
    pub fn pause(&mut self) {
        for flag in self.pending.values() {
            flag.store(true, Ordering::Relaxed);
        }
        self.pending.clear();
    }

    pub fn update(&mut self, w: &AppWindow, state: &State) {
        let look = wave::Look::from_picks(w.get_wave_style(), w.get_wave_palette());
        let recolour = self.look != look;
        self.look = look;
        if self.generation != state.scan_id {
            self.generation = state.scan_id;
            self.cache.clear();
            self.pause();
        }
        for data in self.results.try_iter().take(3) {
            if data.request.generation != self.generation
                || data.request.cancelled.load(Ordering::Relaxed)
            {
                continue;
            }
            let path = data.request.path;
            self.pending.remove(&path);
            let wave = mini(&data.bins, look);
            let cover = data.cover.map(|art| {
                let mut buf =
                    slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(art.width, art.height);
                buf.make_mut_bytes().copy_from_slice(&art.rgba);
                Image::from_rgba8(buf)
            });
            if self.cache.len() >= 128 {
                self.cache.clear();
            }
            self.cache.insert(
                path,
                Images {
                    wave,
                    cover,
                    bins: data.bins,
                    look,
                },
            );
        }
        let (first, count) = self.visible.get();
        let rows = w.get_rows();
        let visible = first..first.saturating_add(count).min(rows.row_count());
        self.pending.retain(|path, flag| {
            let keep = visible.clone().any(|row| {
                state.picked(row as i32).and_then(|t| path_of(t)) == Some(path.as_path())
            });
            if !keep {
                flag.store(true, Ordering::Relaxed);
            }
            keep
        });
        // A VecModel retains every row as the user scrolls. Drop GPU image
        // references on the way out so the cache bounds the working set.
        for i in std::mem::replace(&mut self.previous, visible.clone()) {
            if recolour || !visible.contains(&i) {
                if let Some(mut row) = rows.row_data(i) {
                    if row.has_wave || row.has_cover {
                        row.wave = Image::default();
                        row.cover = Image::default();
                        row.has_wave = false;
                        row.has_cover = false;
                        rows.set_row_data(i, row);
                    }
                }
            }
        }
        for i in visible {
            let Some(t) = state.picked(i as i32) else {
                continue;
            };
            let Some(path) = path_of(t).filter(|p| !state.cloud.contains(*p)) else {
                continue;
            };
            let Some(mut row) = rows.row_data(i) else {
                continue;
            };
            let old = (row.has_wave, row.has_cover);
            // The deck overview follows the live stem mix. A library row
            // always uses the whole track, even if all parts are muted.
            if let Some(images) = self.cache.get_mut(path) {
                if images.look != look {
                    images.wave = mini(&images.bins, look);
                    images.look = look;
                }
                if !row.has_wave {
                    if let Some(wave) = &images.wave {
                        row.wave = wave.clone();
                        row.has_wave = true;
                    }
                }
                if !row.has_cover {
                    if let Some(art) = &images.cover {
                        row.cover = art.clone();
                        row.has_cover = true;
                    }
                }
            } else if !self.pending.contains_key(path) {
                let cancelled = Arc::new(AtomicBool::new(false));
                let request = Request {
                    generation: self.generation,
                    path: path.to_owned(),
                    album: t.album.clone(),
                    analysis: state.analysis.get(path).cloned(),
                    cancelled: cancelled.clone(),
                };
                if self.send.try_send(request).is_ok() {
                    self.pending.insert(path.to_owned(), cancelled);
                }
            }
            if old != (row.has_wave, row.has_cover) {
                rows.set_row_data(i, row);
            }
        }
    }
}
