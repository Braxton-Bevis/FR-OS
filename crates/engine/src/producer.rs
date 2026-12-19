//! Opt-in keyboard and four performance loops. All event storage is bounded.
//! The app thread creates the bank on first activation, decodes samples, and
//! reclaims retired buffers. The audio callback owns the transport and voices.
mod capture;
mod looper;
mod pitch;
mod voices;

pub use capture::SamplerStatus;
pub(crate) use capture::{DeckInput, Failure};
use concurrent_queue::ConcurrentQueue;
use looper::Looper;
use std::sync::{
    atomic::{
        AtomicBool, AtomicU32,
        Ordering::{AcqRel, Acquire, Relaxed, Release},
    },
    Arc, OnceLock,
};
use voices::Voices;
pub use voices::PRESETS;

const LIVE: u8 = 4;
const CLICK_ON: u32 = 1;
const CLICK_CUE: u32 = 2;
const LEVELS: [f32; 8] = [0.76, 0.76, 0.76, 0.76, 0.8, 0.65, 0.38, 0.7];

#[derive(Clone, Copy)]
enum Event {
    Note(u8, u8, u8),
    Pad(u8, u8, u32),
    Bend(f32),
    Pedal(bool),
    Loop(usize, u8, u8),
}
struct Sample {
    slot: u8,
    data: Box<[f32]>,
    rate: f32,
}
struct Bus {
    install: ConcurrentQueue<Box<Studio>>,
    events: ConcurrentQueue<(u32, Event)>,
    samples: ConcurrentQueue<Sample>,
    blank: ConcurrentQueue<Box<[f32]>>,
    retired: ConcurrentQueue<Box<[f32]>>,
}
struct Control {
    bus: OnceLock<Bus>,
    rate: f32,
    active: AtomicBool,
    generation: AtomicU32,
    memory: [AtomicU32; 4],
    held: [AtomicU32; 4],
    levels: [AtomicU32; 11],
    pitch: AtomicU32,
    sampler: capture::Monitor,
    instrument: AtomicU32,
    bars: AtomicU32,
    grid: AtomicU32,
    live_grid: AtomicBool,
    fixed_velocity: AtomicBool,
    scale: AtomicU32,
    source: AtomicU32,
    detected: AtomicU32,
    tempo: AtomicU32,
    following: AtomicBool,
    click: AtomicU32,
    clock: AtomicU32,
    route: AtomicU32,
    reserved: AtomicBool,
    overflow: AtomicBool,
}

/// Copyable across UI, MIDI and decoder threads.
#[derive(Clone)]
pub struct Producer(Arc<Control>);

#[derive(Default, Clone, Copy, Debug)]
pub struct LoopStatus {
    pub state: u8,
    pub progress: f32,
    pub bars: u8,
    pub queued: u8,
    pub full: bool,
    /// Four full beats counting down to punch-in, or zero outside the count.
    pub count_in: u8,
}

impl Producer {
    fn new(rate: f32) -> Self {
        Self(Arc::new(Control {
            bus: OnceLock::new(),
            rate,
            active: false.into(),
            generation: 0.into(),
            memory: Default::default(),
            held: Default::default(),
            levels: std::array::from_fn(|i| LEVELS.get(i).copied().unwrap_or(0.).to_bits().into()),
            pitch: 0.into(),
            sampler: Default::default(),
            instrument: 0.into(),
            bars: 4.into(),
            grid: 0.into(),
            live_grid: false.into(),
            fixed_velocity: false.into(),
            scale: 24.into(),
            source: 0.into(),
            detected: 0.into(),
            tempo: 120.into(),
            following: true.into(),
            click: 0.into(),
            clock: 0.into(),
            route: 0.into(),
            reserved: false.into(),
            overflow: false.into(),
        }))
    }
    pub fn enabled(&self) -> bool {
        self.0.active.load(Acquire)
    }
    /// Call from the app thread. Leaving Producer Mode silences all voices.
    /// Finished takes stay available for the remainder of this session.
    pub fn set_enabled(&self, enabled: bool) {
        if enabled {
            self.0.bus.get_or_init(|| {
                let install = ConcurrentQueue::bounded(1);
                let _ = install.push(Box::new(Studio::new(self.0.rate)));
                Bus {
                    install,
                    events: ConcurrentQueue::bounded(512),
                    samples: ConcurrentQueue::bounded(4),
                    blank: ConcurrentQueue::bounded(1),
                    retired: ConcurrentQueue::bounded(4),
                }
            });
        }
        if !enabled {
            self.0.active.store(false, Release);
            self.set_route(0);
            self.set_source(0);
            // Preserve the destination so a previously private click cannot
            // come back on the master after returning to Producer Mode.
            self.0.click.fetch_and(!CLICK_ON, Release);
            self.panic();
        } else {
            self.0.active.store(true, Release);
        }
    }
    fn send(&self, e: Event) {
        let generation = self.0.generation.load(Acquire);
        if self.enabled() {
            if let Some(bus) = self.0.bus.get() {
                if bus.events.push((generation, e)).is_err() {
                    self.0.overflow.store(true, Release);
                    self.panic();
                }
            }
        }
    }
    pub fn take_overflow(&self) -> bool {
        self.0.overflow.swap(false, AcqRel)
    }
    pub fn panic(&self) {
        self.cancel_capture();
        self.0.pitch.store(0, Release);
        self.0.generation.fetch_add(1, AcqRel);
    }
    pub fn set_instrument(&self, id: u8) {
        self.0
            .instrument
            .store(id.min(4 + PRESETS.len() as u8) as u32, Release);
    }
    pub fn instrument(&self) -> u8 {
        self.0.instrument.load(Acquire) as u8
    }
    pub fn note_on(&self, key: u8, velocity: u8) {
        if key < 128 {
            let instrument = self.instrument();
            if instrument == 4 && (36..=51).contains(&key) && velocity != 0 {
                self.pad(key - 36, velocity);
            } else {
                // Resolve once at the strike so the monitor, live grid and
                // recorded note use exactly the same velocity. Keep releases.
                let velocity =
                    if velocity != 0 && instrument != voices::PADS && self.fixed_velocity() {
                        100
                    } else {
                        velocity.min(127)
                    };
                self.send(Event::Note(instrument, key, velocity));
            }
        }
    }
    pub fn note_off(&self, key: u8) {
        self.note_on(key, 0);
    }
    pub fn pad(&self, index: u8, velocity: u8) {
        if index < 16 && velocity > 0 {
            self.send(Event::Pad(
                index,
                velocity.min(127),
                self.0.sampler.config(),
            ));
        }
    }
    pub fn pitch(&self, value: f32) {
        if value.is_finite() && self.enabled() {
            let value = value.clamp(-1., 1.);
            self.0.pitch.store(value.to_bits(), Release);
            self.send(Event::Bend(value * 2.));
        }
    }
    /// Current bipolar performance wheel position. Zero is concert pitch.
    pub fn pitch_value(&self) -> f32 {
        f32::from_bits(self.0.pitch.load(Acquire))
    }
    pub fn sustain(&self, on: bool) {
        self.send(Event::Pedal(on));
    }
    pub fn held(&self, key: u8) -> bool {
        key < 128 && self.0.held[(key / 32) as usize].load(Relaxed) & (1 << (key % 32)) != 0
    }
    pub fn level(&self, index: usize, value: f32) {
        if let Some(param) = self.0.levels.get(index) {
            if value.is_finite() {
                param.store(value.clamp(0., 1.).to_bits(), Relaxed);
            }
        }
    }
    pub fn level_value(&self, index: usize) -> f32 {
        self.0
            .levels
            .get(index)
            .map_or(0., |a| f32::from_bits(a.load(Relaxed)))
    }
    /// 0 free, 1 quarter, 2 eighth, 3 sixteenth, 4 thirty-second, 5 eighth triplets.
    pub fn set_grid(&self, index: u8) {
        self.0.grid.store(index.min(5).into(), Relaxed);
    }
    /// When enabled, live attacks wait for the next subdivision too.
    pub fn set_live_grid(&self, on: bool) {
        self.0.live_grid.store(on, Relaxed);
    }
    /// Equalize new keyboard attacks without flattening pad or follower dynamics.
    pub fn set_fixed_velocity(&self, on: bool) {
        self.0.fixed_velocity.store(on, Relaxed);
    }
    pub fn fixed_velocity(&self) -> bool {
        self.0.fixed_velocity.load(Relaxed)
    }
    pub fn grid(&self) -> u8 {
        self.0.grid.load(Relaxed) as u8
    }
    /// Key::index(), or 24 for chromatic.
    pub fn set_scale(&self, index: u8) {
        self.0.scale.store(index.min(24).into(), Relaxed);
    }
    pub fn scale(&self) -> u8 {
        self.0.scale.load(Relaxed) as u8
    }
    /// Off, then vocal and instrument per deck. This is an internal MIDI
    /// destination, never raw deck sound or a write to an external device.
    pub fn set_source(&self, index: u8) {
        self.0.source.store(index.min(8).into(), Release);
    }
    pub fn source(&self) -> u8 {
        self.0.source.load(Acquire) as u8
    }
    /// 0 unavailable, 1 listening, 2..129 active MIDI note plus two.
    pub fn detected(&self) -> u8 {
        self.0.detected.load(Relaxed) as u8
    }
    pub fn set_bars(&self, bars: u8) {
        if [1, 2, 4, 8].contains(&bars) {
            self.0.bars.store(bars as u32, Relaxed);
        }
    }
    pub fn loop_action(&self, slot: usize, action: u8) {
        if slot < 4 && action < 4 {
            self.send(Event::Loop(slot, action, self.0.bars.load(Relaxed) as u8));
        }
    }
    pub fn status(&self, slot: usize) -> LoopStatus {
        let v = self.0.memory.get(slot).map_or(0, |s| s.load(Relaxed));
        LoopStatus {
            state: (v & 7) as u8,
            bars: ((v >> 3) & 15) as u8,
            queued: ((v >> 7) & 3) as u8,
            full: v & 512 != 0,
            progress: ((v >> 10) & 0xffff) as f32 / 65535.,
            count_in: ((v >> 26) & 7) as u8,
        }
    }
    pub fn set_clock(&self, tempo: u32, follow: bool, click: bool) {
        self.0.tempo.store(tempo.clamp(45, 240), Relaxed);
        self.0.following.store(follow, Relaxed);
        if click {
            self.0.click.fetch_or(CLICK_ON, Relaxed);
        } else {
            self.0.click.fetch_and(!CLICK_ON, Relaxed);
        }
    }
    /// Route the metronome exclusively to the cue bus. Without a headphone
    /// route it stays silent. The render thread reads both flags together.
    pub fn set_click_cue(&self, on: bool) {
        if on {
            self.0.click.fetch_or(CLICK_CUE, Relaxed);
        } else {
            self.0.click.fetch_and(!CLICK_CUE, Relaxed);
        }
    }
    pub fn click_cue(&self) -> bool {
        self.0.click.load(Relaxed) & CLICK_CUE != 0
    }
    /// Current BPM, beat in the bar (1..4), and whether a deck leads.
    pub fn clock(&self) -> (f32, u8, bool) {
        let v = self.0.clock.load(Relaxed);
        ((v >> 4) as f32 / 10., ((v >> 1) & 7) as u8, v & 1 != 0)
    }
    /// 0 muted, 1 explicit monitor in master, 2+ dedicated hardware pair + 2.
    /// Booth is otherwise unused on tablet. Keep silence on it through route
    /// transitions, including when a USB device disappears mid-note.
    pub fn reserve_send(&self) {
        self.0.reserved.store(true, Release);
    }
    pub fn set_route(&self, route: u32) {
        if route >= 2 {
            self.0.reserved.store(true, Release);
        }
        self.0.route.store(route, Release);
    }
    pub fn route(&self) -> u32 {
        self.0.route.load(Acquire)
    }
    pub fn collect(&self) {
        if let Some(bus) = self.0.bus.get() {
            while bus.retired.pop().is_ok() {}
        }
    }
    /// Slot 0 plays chromatically, slots 1..16 replace the corresponding pads.
    pub fn sample(&self, slot: u8, data: Box<[f32]>, rate: f32) -> bool {
        if !self.enabled()
            || slot > 16
            || !(8000.0..=192000.0).contains(&rate)
            || data.is_empty()
            || data.len() > (rate * 10.) as usize
            || !data.iter().all(|v| v.is_finite())
        {
            return false;
        }
        self.collect();
        self.0
            .bus
            .get()
            .is_some_and(|bus| bus.samples.push(Sample { slot, data, rate }).is_ok())
    }
}

#[derive(Clone, Copy)]
struct Strike {
    at: u64,
    inst: u8,
    key: u8,
    velocity: u8,
    short: bool,
}

struct Studio {
    // One pending strike per key plus separate one-shot pad ownership.
    // The sample clock remains monotonic through a transport seek or wrap.
    strikes: [Option<Strike>; 144],
    due: u64,
    sample_clock: u64,
    voices: Voices,
    sampler: capture::Sampler,
    looper: Looper,
    rate: f32,
    generation: u32,
    keys: [u8; 128],
    mapped: [u8; 128],
    scale: u8,
    detector: pitch::Detector,
    source: u8,
    playing: Option<u8>,
    listening: bool,
    gain: [f32; 8],
    target: [f32; 8],
    click: u32,
    beat: i64,
    tick: f32,
    click_hz: f32,
    route: u32,
    pending: Option<Box<[f32]>>,
}
impl Studio {
    fn new(rate: f32) -> Self {
        Self {
            strikes: [None; 144],
            due: u64::MAX,
            sample_clock: 0,
            voices: Voices::new(rate),
            sampler: Default::default(),
            looper: Looper::new(),
            rate,
            generation: 0,
            keys: [255; 128],
            mapped: [0; 128],
            scale: 24,
            detector: Default::default(),
            source: 0,
            playing: None,
            listening: false,
            gain: LEVELS,
            target: LEVELS,
            click: 0,
            beat: -1,
            tick: 0.,
            click_hz: 0.,
            route: 0,
            pending: None,
        }
    }
    fn silence(&mut self, s: &Control) {
        self.voices.stop(LIVE);
        self.voices.clear_effects();
        self.sampler.silence();
        s.sampler.silence();
        self.looper.panic(&mut self.voices);
        self.keys.fill(255);
        self.strikes.fill(None);
        self.due = u64::MAX;
        self.detector.reset();
        self.playing = None;
        self.listening = false;
        s.detected.store(0, Relaxed);
        for h in &s.held {
            h.store(0, Relaxed);
        }
        self.tick = 0.;
        self.beat = -1;
    }
    fn melody_off(&mut self) {
        if let Some(note) = self.playing.take() {
            if self
                .keys
                .iter()
                .zip(self.mapped.iter())
                .any(|(&i, &n)| i == 2 && n == note)
            {
                return;
            }
            self.voices.release_followed(LIVE, note);
            self.looper.input(2, note, 0);
        }
    }
    fn follow(&mut self, s: &Control, sample: Option<f32>, shift: i16) {
        let Some(value) = sample else {
            if self.listening {
                self.melody_off();
                self.detector.reset();
                self.listening = false;
                s.detected.store(0, Relaxed);
            }
            return;
        };
        if !self.listening {
            self.listening = true;
            s.detected.store(1, Relaxed);
        }
        if let Some((note, velocity)) = self.detector.push(value, self.rate) {
            self.melody_off();
            if velocity > 0 {
                let key = snap((i16::from(note) + shift).clamp(0, 127) as u8, self.scale);
                self.playing = Some(key);
                self.voices.note(LIVE, 2, key, velocity);
                self.looper.input(2, key, velocity);
            }
            s.detected
                .store(self.playing.map_or(1, |k| k + 2) as u32, Relaxed);
        }
    }
    fn schedule(&mut self, s: &Control, event: Event, tempo: f64) {
        if let Event::Pad(index, velocity, cfg) = event {
            self.pad_press(s, index, velocity, cfg, tempo);
            return;
        }
        if let Event::Note(inst, key, velocity) = event {
            let pad = inst == 4 && velocity != 0;
            if pad && !(36..=51).contains(&key) {
                return;
            }
            let slot = if pad {
                128 + usize::from(key - 36)
            } else {
                key as usize
            };
            if velocity == 0 {
                // A tap released before the grid still needs a short gate.
                if let Some(hit) = self.strikes[slot].as_mut() {
                    if hit.velocity > 0 {
                        hit.short = true;
                        return;
                    }
                }
                self.strikes[slot] = None;
            } else {
                self.strikes[slot] = None;
                let div = match s.grid.load(Relaxed) {
                    1 => 1.,
                    2 => 2.,
                    3 => 4.,
                    4 => 8.,
                    5 => 3.,
                    _ => 0.,
                };
                if div > 0. && s.live_grid.load(Relaxed) {
                    let pos = self.looper.beat() * div;
                    let delay = (((pos - 1e-7).ceil() - pos) * 60. * f64::from(self.rate)
                        / (tempo.clamp(20., 400.) * div))
                        .round() as u64;
                    if delay > 0 {
                        let at = self.sample_clock + delay;
                        self.strikes[slot] = Some(Strike {
                            at,
                            inst,
                            key,
                            velocity,
                            short: false,
                        });
                        self.due = self.due.min(at);
                        return;
                    }
                }
            }
        }
        self.event(s, event);
    }
    fn fire(&mut self, s: &Control) {
        self.due = u64::MAX;
        for i in 0..self.strikes.len() {
            let Some(mut hit) = self.strikes[i] else {
                continue;
            };
            if hit.at <= self.sample_clock {
                self.strikes[i] = None;
                self.event(s, Event::Note(hit.inst, hit.key, hit.velocity));
                if !hit.short || hit.velocity == 0 {
                    continue;
                }
                hit.velocity = 0;
                hit.at = self.sample_clock + (0.055 * self.rate) as u64;
                self.strikes[i] = Some(hit);
            }
            self.due = self.due.min(hit.at);
        }
    }
    fn event(&mut self, s: &Control, e: Event) {
        match e {
            Event::Note(mut inst, key, vel) => {
                let k = key as usize;
                // A pad hit is a one-shot, independent of a piano key with
                // the same number. Preserve note ownership across mode changes.
                if vel == 0 {
                    inst = std::mem::replace(&mut self.keys[k], 255);
                    if inst == 255 {
                        return;
                    }
                    s.held[k / 32].fetch_and(!(1 << (k % 32)), Relaxed);
                } else if inst != 4 {
                    if self.keys[k] != 255 {
                        self.event(s, Event::Note(inst, key, 0));
                    }
                    self.keys[k] = inst;
                    self.mapped[k] = snap(key, self.scale);
                    s.held[k / 32].fetch_or(1 << (k % 32), Relaxed);
                }
                let key = if inst == 4 { key } else { self.mapped[k] };
                // Two adjacent chromatic keys can land on one scale degree.
                if vel == 0 && inst == 2 && self.playing == Some(key) {
                    return;
                }
                if vel == 0
                    && self
                        .keys
                        .iter()
                        .zip(self.mapped.iter())
                        .any(|(&i, &n)| i == inst && n == key)
                {
                    return;
                }
                self.voices.note(LIVE, inst, key, vel);
                self.looper.input(inst, key, vel);
            }
            Event::Pad(..) => {} // Consumed by schedule before the loop grid.
            Event::Bend(v) => {
                self.voices.bend(LIVE, v);
                self.looper.input_bend(v);
            }
            Event::Pedal(on) => {
                self.voices.sustain(LIVE, on);
                self.looper.input_sustain(on);
            }
            Event::Loop(k, a, b) => self.looper.command(k, a, b, &mut self.voices),
        }
    }
    fn click_sample(&mut self) -> f32 {
        if self.click & CLICK_ON == 0 {
            return 0.;
        }
        let beat = self.looper.whole_beat();
        if self.beat != beat {
            // Enabling halfway through a beat must not sound a partial count.
            if self.beat >= 0 || (self.looper.beat() - beat as f64).abs() < 1e-8 {
                self.looper.beat_if_due();
                self.click_hz = if self.looper.beat_in_bar() == 1 {
                    1450.
                } else {
                    920.
                };
                self.tick = 0.018;
            }
            self.beat = beat;
        }
        if self.tick <= 0. {
            return 0.;
        }
        let x = (self.tick * std::f32::consts::TAU * self.click_hz).sin() * self.tick * 5.;
        self.tick -= 1. / self.rate;
        x
    }
    fn frame(&mut self, s: &Control, deck: [f32; 2]) -> ([f32; 2], f32, f32) {
        self.sampler
            .record(deck, &mut self.voices, self.rate, &s.sampler);
        if self.sample_clock >= self.due {
            self.fire(s);
        }
        self.sample_clock += 1;
        let click = self.click_sample();
        self.looper.tick(&mut self.voices);
        let audio = self.voices.frame();
        let tube = self.voices.carrier();
        let stereo = self.voices.side();
        let mut side = 0.;
        let mut music = 0.;
        let mut carrier = 0.;
        for i in [0, 1, 2, 3, 4, 7] {
            self.gain[i] += (self.target[i] - self.gain[i]) * 0.005;
            if i < 5 {
                music += audio[i] * self.gain[i];
                side += stereo[i] * self.gain[i];
                carrier += tube[i] * self.gain[i];
            }
        }
        let cue = if self.click & CLICK_CUE != 0 {
            click
        } else {
            music += click;
            0.
        };
        let carrier = (carrier * self.gain[7]).clamp(-0.3, 0.3);
        let mid = music * self.gain[7] + if self.route == 1 { carrier } else { 0. };
        let side = side * self.gain[7];
        (
            [mid + side, mid - side],
            if self.route >= 2 { carrier } else { 0. },
            cue,
        )
    }
}

fn snap(key: u8, scale: u8) -> u8 {
    if scale >= 24 {
        return key;
    }
    let degree = (key + 12 - scale % 12) % 12;
    let allowed = if scale < 12 {
        [0, 2, 4, 5, 7, 9, 11]
    } else {
        [0, 2, 3, 5, 7, 8, 10]
    };
    if allowed.contains(&degree) {
        key
    } else if key == 0 {
        1
    } else {
        key - 1
    }
}

pub(crate) struct Rack {
    pub handle: Producer,
    studio: Option<Box<Studio>>,
    pub reserved: bool,
    active: bool,
    input: Option<DeckInput>,
}

impl Rack {
    pub(crate) fn new(rate: f32) -> Self {
        Self {
            handle: Producer::new(rate),
            studio: None,
            reserved: false,
            active: false,
            input: None,
        }
    }
    pub(crate) fn begin(&mut self, leader: Option<(f64, f64)>, rate: f32) -> bool {
        let input = self.input.take();
        let s = &self.handle.0;
        self.reserved = s.reserved.load(Acquire);
        let enabled = self.handle.enabled();
        if !enabled && !self.active {
            return false;
        }
        let Some(bus) = s.bus.get() else {
            return false;
        };
        if self.studio.is_none() {
            self.studio = bus.install.pop().ok();
        }
        let Some(st) = self.studio.as_mut() else {
            return false;
        };
        let generation = s.generation.load(Acquire);
        if st.generation != generation || !enabled {
            st.silence(s);
            st.generation = generation;
        }
        self.active = enabled;
        if !enabled {
            return false;
        }
        let rate_changed = st.rate != rate;
        if rate_changed {
            st.rate = rate;
            st.voices.set_sample_rate(rate);
        }
        if st.pending.is_none() {
            if let Ok(sample) = bus.samples.pop() {
                s.sampler.mark(sample.slot);
                st.pending = Some(
                    st.voices
                        .replace_sample(sample.slot, sample.data, sample.rate),
                );
            }
        }
        if let Some(old) = st.pending.take() {
            st.pending = bus.retired.push(old).err().map(|e| e.into_inner());
        }
        let leader = leader.filter(|&(b, p)| {
            s.following.load(Relaxed) && b.is_finite() && b > 0. && p.is_finite()
        });
        let tempo = leader.map_or_else(|| s.tempo.load(Relaxed) as f64, |x| x.0);
        st.scale = self.handle.scale();
        let source = self.handle.source();
        if st.source != source {
            st.follow(s, None, 0);
            st.source = source;
        }
        st.looper.set_grid(self.handle.grid());
        st.looper.begin_block(leader.map(|x| x.1), tempo, rate);
        st.target = std::array::from_fn(|i| self.handle.level_value(i));
        st.voices.tone(st.target[5]);
        st.voices.release(st.target[6]);
        st.voices.effects(
            self.handle.level_value(8),
            self.handle.level_value(9),
            self.handle.level_value(10),
            tempo as f32,
        );
        st.sampler_begin(s, input, rate_changed);
        st.route = self.handle.route();
        let click = s.click.load(Relaxed);
        if st.click != click {
            st.click = click;
            st.tick = 0.;
            st.beat = -1;
        }
        for _ in 0..512 {
            let Ok((g, event)) = bus.events.pop() else {
                break;
            };
            if g == generation {
                st.schedule(s, event, tempo);
            }
        }
        st.sampler_status(s);
        st.looper.beat_if_due();
        let beat = st.looper.beat_in_bar() as u32;
        s.clock.store(
            (((tempo * 10.).round() as u32) << 4) | (beat << 1) | leader.is_some() as u32,
            Relaxed,
        );
        for (k, memory) in s.memory.iter().enumerate() {
            let info = (st.looper.state(k) as u32)
                | ((st.looper.bars(k) as u32) << 3)
                | ((st.looper.queued(k) as u32) << 7)
                | ((st.looper.full(k) as u32) << 9)
                | (((st.looper.progress(k).clamp(0., 1.) * 65535.) as u32) << 10)
                | ((st.looper.count_in(k) as u32) << 26);
            memory.store(info, Relaxed);
        }
        true
    }
    pub(crate) fn source(&self) -> u8 {
        self.studio.as_ref().map_or(0, |st| st.source)
    }
    #[inline]
    pub(crate) fn follow(&mut self, sample: Option<f32>, shift: i16) {
        if let Some(st) = self.studio.as_mut() {
            st.follow(&self.handle.0, sample, shift);
        }
    }
    #[inline]
    pub(crate) fn frame_stereo(&mut self, deck: [f32; 2]) -> ([f32; 2], f32, f32) {
        self.studio
            .as_mut()
            .map_or(([0.; 2], 0., 0.), |st| st.frame(&self.handle.0, deck))
    }
    #[cfg(test)]
    fn frame(&mut self) -> (f32, f32) {
        let (music, carrier, _) = self.frame_stereo([0.; 2]);
        (music[0], carrier)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const RATE: f32 = 48000.;
    fn rack() -> (Rack, Producer) {
        let r = Rack::new(RATE);
        let p = r.handle.clone();
        p.set_enabled(true);
        (r, p)
    }

    #[test]
    fn cue_click_counts_four_full_pulses_then_records_and_never_reaches_the_send() {
        let (mut r, p) = rack();
        p.set_click_cue(true);
        p.set_clock(120, true, true);
        p.set_route(3);
        p.loop_action(2, 0);
        r.begin(Some((120., 2.75)), RATE);
        assert_eq!(p.status(2).count_in, 0);
        for _ in 0..6000 {
            assert_eq!(r.frame_stereo([0.; 2]), ([0.; 2], 0., 0.));
        }
        for count in (1..=4).rev() {
            r.begin(None, RATE);
            let status = p.status(2);
            assert_eq!(status.count_in, count);
            assert!((status.progress - (4 - count) as f32 * 0.25).abs() < 0.0001);
            assert_eq!(p.clock().1, 5 - count);
            let mut peak = 0f32;
            for i in 0..24000 {
                let (main, tube, click) = r.frame_stereo([0.; 2]);
                assert_eq!((main, tube), ([0.; 2], 0.));
                peak = peak.max(click.abs());
                if i >= 900 {
                    assert_eq!(click, 0.);
                }
            }
            assert!(peak > 0.01);
        }
        r.begin(None, RATE);
        assert_eq!(p.status(2).state, 2);
        assert_eq!(p.status(2).count_in, 0);
        assert_eq!(p.clock().1, 1);
        p.set_click_cue(false);
        r.begin(None, RATE);
        let (music, tube, click) = r.frame_stereo([0.; 2]);
        assert!(music[0].abs() > 0.001);
        assert_eq!((tube, click), (0., 0.));
        p.set_click_cue(true);
        p.set_enabled(false);
        p.set_enabled(true);
        assert!(p.click_cue());
        r.begin(None, RATE);
        assert_eq!(r.frame_stereo([0.; 2]), ([0.; 2], 0., 0.));
    }

    #[test]
    fn free_count_restarts_the_click_even_during_the_first_live_beat() {
        let (mut r, p) = rack();
        p.set_clock(120, false, true);
        p.set_click_cue(true);
        r.begin(None, RATE);
        for _ in 0..6000 {
            r.frame();
        }
        p.loop_action(0, 0);
        for count in (1..=4).rev() {
            r.begin(None, RATE);
            assert_eq!(p.status(0).count_in, count);
            assert!(r.frame_stereo([0.; 2]).2.abs() > 0.01);
            for _ in 1..24000 {
                r.frame();
            }
        }
        r.begin(None, RATE);
        assert_eq!(p.status(0).state, 2);
    }

    #[test]
    fn fixed_keyboard_velocity_is_recorded_but_pads_and_releases_stay_intact() {
        let take = |velocity, fixed| {
            let (mut r, p) = rack();
            p.set_clock(240, false, false);
            p.set_bars(1);
            p.set_fixed_velocity(fixed);
            p.loop_action(0, 0);
            r.begin(None, RATE);
            for _ in 0..48000 {
                r.frame();
            }
            p.note_on(64, velocity);
            r.begin(None, RATE);
            assert!(p.held(64));
            let live: Vec<_> = (0..512).map(|_| r.frame().0).collect();
            p.note_off(64);
            p.set_fixed_velocity(false);
            r.begin(None, RATE);
            assert!(!p.held(64));
            for _ in 512..48000 {
                r.frame();
            }
            r.begin(None, RATE);
            assert_eq!(p.status(0).state, 3);
            let repeat: Vec<_> = (0..512).map(|_| r.frame().0).collect();
            assert!(repeat.iter().any(|x| x.abs() > 0.0001));
            (live, repeat)
        };
        let normal = take(100, false);
        assert_eq!(take(8, true), normal);
        assert_eq!(take(127, true), normal);
        assert_ne!(take(8, false), normal);
        let (_r, p) = rack();
        p.set_fixed_velocity(true);
        p.set_instrument(voices::PADS);
        p.note_on(36, 19);
        assert!(matches!(
            p.0.bus.get().unwrap().events.pop(),
            Ok((_, Event::Pad(0, 19, _)))
        ));
    }

    #[test]
    fn opt_in_silence_and_stale_events() {
        let mut r = Rack::new(RATE);
        let p = r.handle.clone();
        assert!(!r.begin(None, RATE));
        assert!(p.0.bus.get().is_none());
        p.set_enabled(true);
        p.note_on(60, 100);
        p.set_enabled(false);
        p.set_enabled(true);
        assert!(r.begin(None, RATE));
        assert!(!p.held(60));
        for _ in 0..512 {
            assert_eq!(r.frame(), (0., 0.));
        }
        p.note_on(64, 127);
        assert!(r.begin(None, RATE));
        assert!((0..512).any(|_| r.frame().0.abs() > 0.001));
        p.set_enabled(false);
        assert!(!r.begin(None, RATE));
        assert!(!p.held(64));
    }

    #[test]
    fn scale_preserves_key_up_after_patch_change() {
        let (mut r, p) = rack();
        for scale in 0..24 {
            for k in 0..128 {
                let n = snap(k, scale);
                assert!(n.abs_diff(k) <= 1);
                assert_eq!(snap(n, scale), n);
            }
        }
        p.set_scale(0);
        p.note_on(60, 110);
        p.note_on(61, 110);
        p.note_off(61);
        r.begin(None, RATE);
        assert!(p.held(60));
        assert!(!p.held(61));
        p.set_scale(4);
        p.set_instrument(2);
        p.note_off(60);
        r.begin(None, RATE);
        assert!(!p.held(60));
        for _ in 0..96000 {
            r.frame();
        }
        assert!(r.frame().0.abs() < 0.001);
    }

    #[test]
    fn carrier_never_leaks_and_stops_on_source_loss() {
        let (mut r, p) = rack();
        p.set_source(1);
        p.set_route(3);
        r.begin(Some((123., 4.)), RATE);
        assert_eq!(r.source(), 1);
        assert_eq!(p.clock(), (123., 1, true));
        let mut peak = 0f32;
        for i in 0..24000 {
            r.follow(
                Some((i as f32 * 220. * std::f32::consts::TAU / RATE).sin() * 0.2),
                0,
            );
            let (main, tube) = r.frame();
            assert_eq!(main, 0.);
            peak = peak.max(tube.abs());
        }
        assert!(peak > 0.001 && peak <= 0.3);
        assert_eq!(p.detected(), 59);
        p.sustain(true);
        r.begin(None, RATE);
        r.follow(None, 0);
        assert_eq!(p.detected(), 0);
        for _ in 0..12000 {
            r.frame();
        }
        assert_eq!(r.frame().1, 0.);
        p.set_route(0);
        p.set_instrument(2);
        p.note_on(67, 127);
        r.begin(None, RATE);
        for _ in 0..2048 {
            assert_eq!(r.frame(), (0., 0.));
        }
        p.set_route(1);
        r.begin(None, RATE);
        assert!((0..1200).any(|_| r.frame().0.abs() > 0.001));
        p.set_enabled(false);
        assert_eq!(p.route(), 0);
        assert_eq!(p.source(), 0);
    }
    #[test]
    fn live_grid_quantizes_short_notes_and_panic_cancels_them() {
        let (mut r, p) = rack();
        p.set_grid(3);
        p.set_live_grid(true);
        p.note_on(60, 100);
        p.note_off(60);
        r.begin(Some((120., 3.875)), RATE);
        for _ in 0..3000 {
            assert_eq!(r.frame(), (0., 0.));
        }
        r.begin(Some((120., 0.)), RATE);
        r.frame();
        assert!(p.held(60));
        for _ in 0..2800 {
            r.frame();
        }
        assert!(!p.held(60));
        p.note_on(70, 110);
        r.begin(None, RATE);
        p.panic();
        r.begin(None, RATE);
        for _ in 0..10000 {
            r.frame();
        }
        assert!(!p.held(70));
    }
    #[test]
    fn overflow_flushes_notes_and_sample_buffers_recycle() {
        let (mut r, p) = rack();
        p.note_on(70, 100);
        r.begin(None, RATE);
        for _ in 0..513 {
            p.note_on(64, 100);
        }
        assert!(p.take_overflow());
        r.begin(None, RATE);
        assert!(!p.held(70) && !p.held(64));
        assert!(!p.sample(0, vec![f32::NAN].into(), RATE));
        for _ in 0..20 {
            assert!(p.sample(0, vec![0.3; 500].into(), RATE));
            r.begin(None, RATE);
            p.collect();
        }
    }
}
