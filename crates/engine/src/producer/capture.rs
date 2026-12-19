//! The sampler records the isolated stereo channel after its deck effects.
//! Arming on the UI thread supplies storage. The render thread only writes
//! into that buffer, swaps it with a voice slot, and returns old storage.
use super::{Control, Producer, Rack, Studio, Voices};
use std::sync::atomic::{
    AtomicU32,
    Ordering::{AcqRel, Acquire, Relaxed, Release},
};

const ARM: u32 = 4;
const RECORD_Q: u32 = 8;
const PLAY_Q: u32 = 16;
const QUICK: u32 = 1 << 10;
const ARM_BITS: u32 = ARM | QUICK;
const STEP: u32 = 1 << 11;
const SETTINGS: u32 = STEP - 1;
const MAX_FRAMES: usize = 24 * 48000;

#[derive(Debug, Clone, Copy)]
pub struct SamplerStatus {
    /// 0 idle, 1 waiting for the beat, 2 recording, 3 stopping on the
    /// next beat, 4 awaiting the deck snapshot, 5 error and 6 captured.
    pub state: u8,
    pub armed: bool,
    /// Zero-based, or 255 for no target.
    pub pad: u8,
    pub progress: f32,
    /// Bit 0 is pad 1. Loaded includes live takes and user replacements.
    pub loaded: u16,
    pub playing: u16,
    pub queued: u16,
    pub message: &'static str,
}

impl SamplerStatus {
    /// First zero-based factory slot. User sounds are never quick targets.
    pub fn first_free_pad(&self) -> Option<u8> {
        first_free_pad(self.loaded)
    }
}

fn first_free_pad(loaded: u16) -> Option<u8> {
    (loaded != u16::MAX).then(|| loaded.trailing_ones() as u8)
}

#[derive(Default)]
pub(super) struct Monitor {
    config: AtomicU32,
    state: AtomicU32,
    loaded: AtomicU32,
    pads: AtomicU32,
    rate: AtomicU32,
}
impl Monitor {
    pub(super) fn config(&self) -> u32 {
        self.config.load(Acquire)
    }
    pub(super) fn mark(&self, slot: u8) {
        if (1..=16).contains(&slot) {
            self.loaded.fetch_or(1 << (slot - 1), Relaxed);
        }
    }
    fn disarm(&self, expected: u32) -> bool {
        self.config
            .compare_exchange(expected, expected & !ARM_BITS, AcqRel, Relaxed)
            .is_ok()
    }
    pub(super) fn silence(&self) {
        self.state.store(0, Release);
        self.pads.store(0, Release);
    }
}

impl Producer {
    /// UI thread only. Choose a zero-based deck and a beat length, or zero
    /// to stop with a second tap. Changing settings discards an open take.
    pub fn configure_sampler(
        &self,
        deck: usize,
        armed: bool,
        beats: u8,
        quantize_record: bool,
        quantize_play: bool,
    ) {
        if deck >= 4 || !matches!(beats, 0 | 1 | 2 | 4 | 8 | 16) {
            self.cancel_capture();
            return;
        }
        let old = self.0.sampler.config();
        let settings = deck as u32
            | ((beats as u32) << 5)
            | if armed && self.enabled() { ARM } else { 0 }
            | if quantize_record { RECORD_Q } else { 0 }
            | if quantize_play { PLAY_Q } else { 0 };
        self.update_sampler(old, settings);
    }

    /// UI thread only. Use the selected deck, length and quantization.
    /// Arming and selecting a free pad form one request, so a concurrent
    /// hardware strike cannot redirect the take to a custom pad.
    pub fn record_next_pad(&self) {
        let old = self.0.sampler.config();
        if old & ARM == 0 && self.enabled() && self.sampler_status().first_free_pad().is_some() {
            self.update_sampler(old, (old & SETTINGS) | ARM_BITS);
        }
    }

    /// A late Finish tap must never launch a newly recorded sample.
    pub fn finish_pad_take(&self) {
        let cfg = self.0.sampler.config();
        let status = self.sampler_status();
        if cfg & ARM != 0 && status.state == 2 && status.pad < 16 {
            self.send(super::Event::Pad(status.pad, 110, cfg));
        }
    }

    fn update_sampler(&self, old: u32, settings: u32) {
        let m = &self.0.sampler;
        if old & SETTINGS == settings {
            return;
        }
        if settings & ARM != 0 {
            let beats = (settings >> 5) & 31;
            let Some(bus) = self.0.bus.get() else {
                return;
            };
            self.collect();
            let rate = (m.rate.load(Acquire) as f32)
                .max(self.0.rate)
                .clamp(8000., 384000.);
            // Size shorter takes for down to 40 BPM. Bound a full manual
            // take to 24 seconds or 1,152,000 stereo frames, whichever first.
            let seconds = if beats == 0 { 24. } else { 1.5 * beats as f32 };
            let n = ((seconds * rate).ceil() as usize).min(MAX_FRAMES);
            let _ = bus.blank.force_push(vec![0.; 2 * n].into_boxed_slice());
        }
        m.state.store(0, Release);
        let new = (old.wrapping_add(STEP) & !SETTINGS) | settings;
        if settings & QUICK == 0 {
            m.config.store(new, Release);
        } else {
            // A MIDI panic during buffer allocation cancels this request.
            let _ = m.config.compare_exchange(old, new, AcqRel, Relaxed);
        }
    }

    /// Safe on MIDI and app threads, including while a pad is queued.
    pub fn cancel_capture(&self) {
        let m = &self.0.sampler;
        // Also invalidate pad events sent just before leaving the sampler.
        let _ = m
            .config
            .try_update(AcqRel, Acquire, |c| Some(c.wrapping_add(STEP) & !ARM_BITS));
        m.state.store(0, Release);
    }

    pub fn sampler_status(&self) -> SamplerStatus {
        let m = &self.0.sampler;
        let cfg = m.config();
        let armed = cfg & ARM != 0;
        let packed = m.state.load(Acquire);
        let state = match (packed & 7) as u8 {
            0 if cfg & QUICK != 0 => 4,
            n => n,
        };
        let pads = m.pads.load(Acquire);
        SamplerStatus {
            state,
            armed,
            pad: (((packed >> 3) & 31) as u8).wrapping_sub(1),
            progress: ((packed >> 16) as f32) / 65535.,
            loaded: m.loaded.load(Relaxed) as u16,
            playing: pads as u16,
            queued: (pads >> 16) as u16,
            message: match state {
                1 => "Waiting for beat",
                2 => "Recording",
                3 => "Stopping on beat",
                4 => "Waiting for deck",
                5 => Failure::text((packed >> 8) as u8),
                6 => "Pad ready",
                _ if armed => "Tap a pad to record",
                _ => "Tap a pad to play",
            },
        }
    }
    pub(crate) fn sampler_deck(&self) -> Option<usize> {
        let cfg = self.0.sampler.config();
        (cfg & (ARM | PLAY_Q) != 0).then_some((cfg & 3) as usize)
    }
}

#[derive(Debug, Clone, Copy)]
#[repr(u8)]
pub(crate) enum Failure {
    Play,
    Local,
    Protected,
    Changed,
    Grid,
    Rate,
    Short,
    Busy,
    Length,
    Invalid,
}
impl Failure {
    fn text(code: u8) -> &'static str {
        match code {
            k if k == Self::Local as u8 => "Use a local track",
            k if k == Self::Protected as u8 => "Protected audio loaded",
            k if k == Self::Changed as u8 => "Deck changed",
            k if k == Self::Grid as u8 => "Wait for BPM or use free time",
            k if k == Self::Rate as u8 => "Audio output changed",
            k if k == Self::Short as u8 => "Take too short",
            k if k == Self::Busy as u8 => "Sampler busy · retry",
            k if k == Self::Length as u8 => "Choose fewer beats",
            k if k == Self::Invalid as u8 => "Invalid audio",
            _ => "Play the selected deck",
        }
    }
}

/// Snapshot before the deck advances. Track analysis can replace the
/// metadata, so the identity is that of the decoded audio allocation.
#[derive(Debug, Clone, Copy)]
pub(crate) struct DeckInput {
    deck: usize,
    identity: usize,
    clock: Option<(f64, f64)>,
    error: Option<Failure>,
}
impl DeckInput {
    pub(crate) fn blocked(deck: usize, why: Failure) -> Self {
        Self {
            deck,
            identity: 0,
            clock: None,
            error: Some(why),
        }
    }
    pub(crate) fn local(deck: usize, identity: usize, tempo: f64, beat: f64) -> Self {
        let clock = (tempo.is_finite() && (1.0..=1000.).contains(&tempo) && beat.is_finite())
            .then_some((tempo, beat));
        Self {
            deck,
            identity,
            clock,
            error: None,
        }
    }
}
impl Rack {
    /// Published once per block. No stale deck is reused on the next block.
    pub(crate) fn set_sampler_input(&mut self, input: DeckInput) {
        self.input = Some(input);
    }

    /// Stop on the first frame beyond the track. An automatic take that
    /// landed exactly at EOF has already committed on the preceding frame.
    pub(crate) fn sampler_stopped(&mut self) {
        if let Some(st) = self.studio.as_mut() {
            st.strikes[128..].fill(None);
            if st.sampler.active() {
                st.sampler.end(&self.handle.0.sampler, Some(Failure::Play));
            }
        }
    }
}
fn delay((bpm, beat): (f64, f64), rate: f32) -> u64 {
    let frames = 60. * rate as f64 / bpm;
    let distance = (beat.round() - beat).abs() * frames;
    if distance <= 0.5 {
        0
    } else {
        ((beat.ceil() - beat) * frames).round() as u64
    }
}

#[derive(Default)]
pub(super) struct Sampler {
    config: u32,
    input: Option<DeckInput>,
    state: u8,
    pad: u8,
    target: f64,
    elapsed: f64,
    beat_step: f64,
    remaining: u64,
    data: Box<[f32]>,
    frames: usize,
    error: Option<Failure>,
}
impl Sampler {
    pub(super) fn silence(&mut self) {
        self.state = 0;
        self.input = None;
    }
    fn active(&self) -> bool {
        (1..=3).contains(&self.state)
    }
    fn publish(&self, m: &Monitor) {
        let frac = if self.state == 6 {
            1.
        } else if self.active() {
            if self.target > 0. {
                self.elapsed / self.target
            } else {
                2. * self.frames as f64 / self.data.len() as f64
            }
        } else {
            0.
        };
        let value = self.state as u32
            | if self.state == 0 {
                0
            } else {
                (self.pad as u32 + 1) << 3
            }
            | (self.error.map_or(0, |why| why as u32) << 8)
            | ((frac.clamp(0., 1.) * 65535.) as u32) << 16;
        m.state.store(value, Release);
    }
    fn end(&mut self, m: &Monitor, error: Option<Failure>) -> bool {
        if !m.disarm(self.config) {
            self.state = 0;
            return false;
        }
        self.config &= !ARM_BITS;
        self.error = error;
        self.state = if error.is_some() { 5 } else { 6 };
        self.publish(m);
        true
    }
    fn press(&mut self, s: &Control, pad: u8, rate: f32) {
        let m = &s.sampler;
        if self.active() {
            if pad != self.pad {
                return;
            }
            if self.state == 1 {
                self.state = 0;
                m.disarm(self.config);
                self.config &= !ARM_BITS;
                return;
            }
            if self.state == 2 {
                self.remaining = if self.config & RECORD_Q != 0 {
                    self.input
                        .and_then(|x| x.clock)
                        .map_or(0, |clock| delay(clock, rate))
                } else {
                    0
                };
                self.state = 3;
            }
            return;
        }
        self.pad = pad;
        self.error = None;
        self.frames = 0;
        self.elapsed = 0.;
        self.target = (self.config >> 5 & 31) as f64;
        let Some(input) = self.input else {
            self.end(m, Some(Failure::Changed));
            return;
        };
        if let Some(why) = input.error {
            self.end(m, Some(why));
            return;
        }
        let quantized = self.config & RECORD_Q != 0;
        if (self.target > 0. || quantized) && input.clock.is_none() {
            self.end(m, Some(Failure::Grid));
            return;
        }
        if !self.data.is_empty() {
            self.end(m, Some(Failure::Busy));
            return;
        }
        let Some(blank) = s.bus.get().and_then(|bus| bus.blank.pop().ok()) else {
            self.end(m, Some(Failure::Busy));
            return;
        };
        self.data = blank;
        if let Some((tempo, _)) = input.clock {
            if self.target * rate as f64 * 60. / tempo > (self.data.len() / 2) as f64 + 0.5 {
                self.end(m, Some(Failure::Length));
                return;
            }
        }
        self.remaining = if quantized {
            input.clock.map_or(0, |clock| delay(clock, rate))
        } else {
            0
        };
        self.state = if self.remaining == 0 { 2 } else { 1 };
    }
    /// Called for each frame only while capturing or waiting at a boundary.
    pub(super) fn record(&mut self, frame: [f32; 2], voices: &mut Voices, rate: f32, m: &Monitor) {
        if !self.active() {
            return;
        }
        if self.state == 1 {
            self.remaining -= 1;
            if self.remaining == 0 {
                self.state = 2;
            }
            return;
        }
        if self.state == 3 && self.remaining == 0 {
            self.finish(voices, rate, m);
            return;
        }
        if !frame.iter().all(|v| v.is_finite()) {
            self.end(m, Some(Failure::Invalid));
            return;
        }
        let i = self.frames * 2;
        self.data[i] = frame[0];
        self.data[i + 1] = frame[1];
        self.frames += 1;
        if self.state == 3 {
            self.remaining -= 1;
        }
        let step = self.beat_step;
        self.elapsed += step;
        if self.state == 3 && self.remaining == 0
            || self.target > 0. && self.elapsed + 0.5 * step >= self.target
        {
            self.finish(voices, rate, m);
        } else if i + 2 == self.data.len() {
            if self.target == 0. {
                self.finish(voices, rate, m);
            } else {
                self.end(m, Some(Failure::Length));
            }
        }
    }
    fn finish(&mut self, voices: &mut Voices, rate: f32, m: &Monitor) {
        if self.frames < (rate * 0.005) as usize {
            self.end(m, Some(Failure::Short));
            return;
        }
        if self.end(m, None) {
            let slot = self.pad + 1;
            let data = std::mem::take(&mut self.data);
            self.data = voices.replace_stereo(slot, data, rate, self.frames);
            m.mark(slot);
        }
    }
}

impl Studio {
    pub(super) fn sampler_begin(
        &mut self,
        s: &Control,
        source: Option<DeckInput>,
        rate_changed: bool,
    ) {
        let m = &s.sampler;
        let cap = &mut self.sampler;
        m.rate.store(self.rate as u32, Relaxed);
        let cfg = m.config();
        let input = source.filter(|x| x.deck == (cfg & 3) as usize);
        let changed = cap.input.map(|x| x.identity) != input.map(|x| x.identity);
        if cap.config != cfg || changed || rate_changed {
            self.strikes[128..].fill(None);
        }
        if cap.config != cfg {
            cap.state = 0;
            cap.config = cfg;
        } else if cap.active() {
            let problem = if rate_changed {
                Some(Failure::Rate)
            } else if let Some(why) = input.and_then(|x| x.error) {
                Some(why)
            } else if changed {
                Some(Failure::Changed)
            } else if cfg & QUICK != 0 && m.loaded.load(Relaxed) & (1 << cap.pad) != 0 {
                // The pad was free when we started, but a user sample
                // arrived during a take or while waiting for the beat.
                Some(Failure::Busy)
            } else if (cap.target > 0. || cfg & RECORD_Q != 0)
                && input.and_then(|x| x.clock).is_none()
            {
                Some(Failure::Grid)
            } else {
                None
            };
            if problem.is_some() {
                cap.end(m, problem);
            }
        }
        cap.input = input;
        cap.beat_step = input
            .and_then(|x| x.clock)
            .map_or(0., |(bpm, _)| bpm / (60. * self.rate as f64));
        if !cap.active() && !cap.data.is_empty() {
            if let Some(bus) = s.bus.get() {
                if let Err(err) = bus.retired.push(std::mem::take(&mut cap.data)) {
                    cap.data = err.into_inner();
                }
            }
        }
        // The audio callback may have taken a deck snapshot just before
        // the request arrived. Wait for our selected deck, then recheck
        // occupancy after applying any pending sample imports.
        if cap.config & QUICK != 0 && !cap.active() && input.is_some() {
            if let Some(pad) = first_free_pad(m.loaded.load(Relaxed) as u16) {
                cap.press(s, pad, self.rate);
            } else {
                m.disarm(cap.config);
                cap.config &= !ARM_BITS;
            }
        }
    }
    pub(super) fn sampler_status(&self, s: &Control) {
        let m = &s.sampler;
        let mask = self.strikes[128..]
            .iter()
            .enumerate()
            .fold(0u32, |bits, (k, x)| bits | ((x.is_some() as u32) << k));
        m.pads
            .store(self.voices.pad_mask() as u32 | mask << 16, Release);
        self.sampler.publish(m);
    }
    pub(super) fn pad_press(&mut self, s: &Control, index: u8, velocity: u8, cfg: u32, tempo: f64) {
        if cfg != self.sampler.config || cfg != s.sampler.config() {
            return;
        }
        if cfg & ARM != 0 {
            if cfg & QUICK == 0 || self.sampler.active() {
                self.sampler.press(s, index, self.rate);
            }
            return;
        }
        let slot = 128 + index as usize;
        if self.strikes[slot].take().is_some() {
            return;
        }
        let wait = if cfg & PLAY_Q == 0 {
            0
        } else {
            let clock = self
                .sampler
                .input
                .and_then(|x| x.clock)
                .unwrap_or((tempo, self.looper.beat()));
            delay(clock, self.rate)
        };
        let key = index + 36;
        if wait == 0 {
            self.event(s, super::Event::Note(4, key, velocity));
        } else {
            let at = self.sample_clock + wait;
            self.strikes[slot] = Some(super::Strike {
                at,
                inst: 4,
                key,
                velocity,
                short: false,
            });
            self.due = self.due.min(at);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::producer::{Producer, Rack};
    const RATE: f32 = 8_000.;
    fn rack() -> (Rack, Producer) {
        let rack = Rack::new(RATE);
        let p = rack.handle.clone();
        p.set_enabled(true);
        (rack, p)
    }
    fn block(r: &mut Rack, id: usize, beat: f64) {
        let source = DeckInput::local(1, id, 120., beat);
        r.set_sampler_input(source);
        assert!(r.begin(Some((100., 2.234)), RATE));
    }
    fn pad(r: &Rack) -> &Sampler {
        &r.studio.as_ref().unwrap().sampler
    }

    #[test]
    fn live_record_quantizes_to_selected_deck_and_preserves_stereo() {
        let (mut r, p) = rack();
        p.configure_sampler(1, true, 1, true, false);
        p.pad(15, 127);
        block(&mut r, 4, 0.75);
        assert_eq!(p.sampler_status().state, 1);
        for _ in 0..1000 {
            r.frame_stereo([0.99, 0.99]);
        }
        block(&mut r, 4, 1.);
        for _ in 0..2000 {
            r.frame_stereo([0.35, -0.35]);
        }
        block(&mut r, 4, 1.5);
        assert!((p.sampler_status().progress - 0.5).abs() < 0.001);
        for _ in 0..2000 {
            r.frame_stereo([0.35, -0.35]);
        }
        let status = p.sampler_status();
        assert_eq!(status.loaded, 1 << 15);
        assert_eq!(status.state, 6);
        assert!(!status.armed);
        p.set_grid(1);
        p.set_live_grid(true);
        p.pad(15, 127);
        block(&mut r, 4, 2.25);
        assert_eq!(p.sampler_status().playing, 1 << 15);
        for n in 0..4000 {
            let ([l, h], tube, _) = r.frame_stereo([0.; 2]);
            assert_eq!(tube, 0.);
            assert!((l + h).abs() < 0.00001);
            if (20..3900).contains(&n) {
                assert!(l > 0.08 && h < -0.08);
            }
        }
        for _ in 0..200 {
            r.frame();
        }
        block(&mut r, 4, 3.);
        assert_eq!(p.sampler_status().playing, 0);
    }
    #[test]
    fn manual_stop_quantizes_and_separate_pad_launch_waits() {
        let (mut r, p) = rack();
        p.configure_sampler(1, true, 0, true, true);
        p.pad(1, 127);
        block(&mut r, 4, 1.);
        for _ in 0..3100 {
            r.frame_stereo([0.75; 2]);
        }
        p.pad(1, 100);
        block(&mut r, 4, 1.775);
        assert_eq!(p.sampler_status().state, 3);
        for _ in 0..899 {
            r.frame_stereo([0.75; 2]);
        }
        assert_eq!(p.sampler_status().loaded, 0);
        r.frame_stereo([0.75; 2]);
        assert_eq!(p.sampler_status().loaded, 2);
        p.pad(1, 127);
        block(&mut r, 4, 4.875);
        assert_eq!(p.sampler_status().queued, 2);
        for _ in 0..500 {
            assert_eq!(r.frame(), (0., 0.));
        }
        assert!(r.frame().0 > 0.);
    }
    #[test]
    fn manual_ungridded_take_and_protection_keep_previous_sample() {
        let (mut r, p) = rack();
        let raw = DeckInput::local(1, 10, 0., 0.);
        p.configure_sampler(1, true, 0, false, false);
        p.pad(0, 100);
        r.set_sampler_input(raw);
        r.begin(None, RATE);
        for _ in 0..200 {
            r.frame_stereo([-0.8, -0.8]);
        }
        p.pad(0, 100);
        r.set_sampler_input(raw);
        r.begin(None, RATE);
        r.frame_stereo([0.; 2]);
        assert_eq!(p.sampler_status().loaded, 1);
        p.configure_sampler(1, true, 0, false, false);
        p.pad(0, 100);
        block(&mut r, 10, 0.);
        for _ in 0..200 {
            r.frame_stereo([0.7; 2]);
        }
        r.set_sampler_input(DeckInput::blocked(1, Failure::Protected));
        r.begin(None, RATE);
        assert_eq!(p.sampler_status().state, 5);
        assert!(!p.sampler_status().armed);
        p.pad(0, 127);
        block(&mut r, 10, 1.);
        assert!(r.frame().0 < 0.);
    }
    #[test]
    fn stale_source_and_configuration_changes_abort() {
        let (mut r, p) = rack();
        for action in 0..7 {
            p.configure_sampler(1, true, 2, false, false);
            p.pad(4, 120);
            block(&mut r, 91, 1.);
            for _ in 0..150 {
                r.frame_stereo([0.63; 2]);
            }
            match action {
                0 => block(&mut r, 92, 2.),
                1 => {
                    p.panic();
                    block(&mut r, 91, 2.);
                }
                2 => {
                    p.cancel_capture();
                    block(&mut r, 91, 2.);
                }
                3 => {
                    p.set_enabled(false);
                    r.begin(None, RATE);
                    p.set_enabled(true);
                    block(&mut r, 91, 2.);
                }
                4 => {
                    r.set_sampler_input(DeckInput::local(1, 91, 120., 1.));
                    r.begin(None, 48000.);
                    block(&mut r, 91, 2.);
                }
                5 => {
                    r.set_sampler_input(DeckInput::blocked(1, Failure::Play));
                    r.begin(None, RATE);
                }
                _ => {
                    p.configure_sampler(0, false, 0, false, false);
                    block(&mut r, 91, 2.);
                }
            }
            assert!(!p.sampler_status().armed);
            assert_eq!(p.sampler_status().loaded, 0);
            assert!(!pad(&r).active());
        }
        p.configure_sampler(1, true, 1, false, false);
        p.pad(4, 127);
        p.cancel_capture();
        block(&mut r, 91, 2.);
        assert_eq!(r.frame(), (0., 0.));
    }

    #[test]
    fn queued_notes_are_cancelled_by_disarm_source_change_and_eof() {
        let (mut r, p) = rack();
        for action in 0..4 {
            p.configure_sampler(1, false, 0, false, true);
            p.pad(2, 80);
            block(&mut r, 3, 0.75);
            assert_eq!(p.sampler_status().queued, 4);
            match action {
                0 => {
                    p.cancel_capture();
                    block(&mut r, 3, 0.75);
                }
                1 => block(&mut r, 4, 0.75),
                2 => r.sampler_stopped(),
                _ => {
                    // A second tap before the beat cancels a queued launch.
                    p.pad(2, 80);
                    block(&mut r, 3, 0.75);
                }
            }
            for _ in 0..1200 {
                assert_eq!(r.frame(), (0., 0.));
            }
        }
        p.configure_sampler(1, true, 1, false, false);
        p.pad(2, 110);
        block(&mut r, 3, 0.);
        for _ in 0..3999 {
            r.frame_stereo([0.5; 2]);
        }
        r.sampler_stopped();
        r.frame_stereo([0.; 2]);
        assert_eq!(p.sampler_status().loaded, 0);
        assert_eq!(p.sampler_status().state, 5);
    }

    #[test]
    fn quick_record_uses_the_first_free_pad_and_waits_for_the_selected_deck() {
        let (mut r, p) = rack();
        p.0.sampler.mark(1);
        p.0.sampler.mark(3);
        p.configure_sampler(1, false, 1, true, false);
        assert_eq!(p.sampler_status().first_free_pad(), Some(1));
        p.record_next_pad();
        p.record_next_pad(); // A double tap must not queue two takes.
        p.pad(0, 100); // Simultaneous controller press on a custom pad.
        r.begin(None, RATE); // The deck snapshot can precede the arm request.
        assert!(p.sampler_status().armed);
        assert_eq!(p.sampler_status().state, 4);
        block(&mut r, 7, 0.75);
        assert_eq!(p.sampler_status().state, 1);
        assert_eq!(p.sampler_status().pad, 1);
        for _ in 0..1000 {
            r.frame_stereo([0.; 2]);
        }
        block(&mut r, 7, 1.);
        assert_eq!(p.sampler_status().state, 2);
        for _ in 0..4000 {
            r.frame_stereo([0.3; 2]);
        }
        let done = p.sampler_status();
        assert_eq!(done.state, 6);
        assert!(!done.armed);
        assert_eq!(done.loaded, 0b111);
        assert_eq!(done.first_free_pad(), Some(3));
    }

    #[test]
    fn quick_record_rechecks_incoming_samples_and_invalidates_queued_pad_launches() {
        let (mut r, p) = rack();
        p.configure_sampler(1, false, 1, true, true);
        p.pad(2, 100);
        block(&mut r, 9, 1.25);
        assert_eq!(p.sampler_status().queued, 4);
        p.record_next_pad();
        assert!(p.sample(1, vec![0.25; 400].into(), RATE));
        block(&mut r, 9, 1.5);
        let waiting = p.sampler_status();
        assert_eq!((waiting.state, waiting.pad), (1, 1));
        assert_eq!(waiting.queued, 0);
        // An incoming replacement can also land while waiting for the beat.
        assert!(p.sample(2, vec![0.45; 400].into(), RATE));
        block(&mut r, 9, 1.75);
        let aborted = p.sampler_status();
        assert!(!aborted.armed);
        assert_eq!(aborted.state, 5);
        assert_eq!(aborted.loaded, 3);
    }

    #[test]
    fn quick_record_handles_cancel_manual_finish_and_a_full_bank() {
        let (mut r, p) = rack();
        p.configure_sampler(1, false, 0, false, false);
        for slot in 1..=15 {
            p.0.sampler.mark(slot);
        }
        p.record_next_pad();
        p.cancel_capture();
        block(&mut r, 7, 1.);
        assert_eq!(p.sampler_status().state, 0);
        p.record_next_pad();
        block(&mut r, 7, 1.);
        assert_eq!(p.sampler_status().pad, 15);
        for _ in 0..200 {
            r.frame_stereo([0.2; 2]);
        }
        p.finish_pad_take();
        block(&mut r, 7, 1.);
        r.frame_stereo([0.; 2]);
        assert_eq!(p.sampler_status().first_free_pad(), None);
        p.finish_pad_take();
        p.record_next_pad();
        block(&mut r, 7, 2.);
        assert_eq!(p.sampler_status().playing, 0);
        assert!(!p.sampler_status().armed);
        assert_eq!(p.sampler_status().loaded, u16::MAX);
        p.configure_sampler(1, true, 0, false, false);
        p.pad(2, 100);
        block(&mut r, 7, 2.);
        assert_eq!(p.sampler_status().state, 2);
        assert_eq!(p.sampler_status().pad, 2);
    }

    #[test]
    fn failed_or_cancelled_take_never_overwrites_the_pad() {
        let (mut r, p) = rack();
        for action in 0..5 {
            p.configure_sampler(1, true, 4, true, false);
            p.pad(13, 127);
            match action {
                0 => r.set_sampler_input(DeckInput::blocked(1, Failure::Local)),
                1 => r.set_sampler_input(DeckInput::local(1, 8, 0., 1.)),
                2 => r.set_sampler_input(DeckInput::local(1, 8, 20., 1.)),
                3 => r.set_sampler_input(DeckInput::local(1, 8, 120., 1.)),
                _ => r.set_sampler_input(DeckInput::local(1, 8, 120., 1.5)),
            }
            r.begin(None, RATE);
            if action == 3 {
                r.frame_stereo([f32::NAN, 0.]);
            } else if action == 4 {
                assert_eq!(p.sampler_status().state, 1);
                p.pad(13, 127);
                block(&mut r, 8, 1.5);
            }
            let status = p.sampler_status();
            assert!(!status.armed);
            assert_eq!(status.state, if action == 4 { 0 } else { 5 });
            assert_eq!(status.loaded, 0);
        }
    }
}
