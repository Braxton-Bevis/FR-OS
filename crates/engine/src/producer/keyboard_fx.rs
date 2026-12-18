//! Keyboard sends live before each lane's level. No effect buffer is shared
//! between loop lanes, drum pads, captured audio or the talkbox carrier.
use super::{sine, LANES};

const MAX_RATE: usize = 384_000;
const ROOM: [f32; 4] = [0.0297, 0.0331, 0.0379, 0.0419];

struct Line {
    samples: Box<[f32]>,
    cursor: usize,
    valid: usize,
}

impl Line {
    fn new(capacity: usize) -> Self {
        Self {
            samples: vec![0.; capacity].into_boxed_slice(),
            cursor: 0,
            valid: 0,
        }
    }

    // Invalidate history in constant time, including during a panic.
    fn clear(&mut self) {
        self.valid = 0;
    }

    fn read(&self, frames: usize) -> f32 {
        if frames > self.valid {
            return 0.;
        }
        let i = if self.cursor < frames {
            self.cursor + self.samples.len() - frames
        } else {
            self.cursor - frames
        };
        self.samples[i]
    }

    fn push(&mut self, x: f32) {
        self.samples[self.cursor] = x;
        self.cursor += 1;
        if self.cursor == self.samples.len() {
            self.cursor = 0;
        }
        self.valid = (self.valid + 1).min(self.samples.len());
    }
}

struct Returns {
    echo: Line,
    room: [Line; 4],
    damped: [f32; 4],
}

impl Returns {
    fn new() -> Self {
        Self {
            echo: Line::new(MAX_RATE),
            room: ROOM.map(|seconds| Line::new((seconds * MAX_RATE as f32).ceil() as usize)),
            damped: [0.; 4],
        }
    }

    fn clear_room(&mut self) {
        self.damped = [0.; 4];
        for l in &mut self.room {
            l.clear();
        }
    }

    fn echo(&mut self, x: f32, from: usize, to: usize, mix: f32) -> f32 {
        if self.echo.valid == 0 && x == 0. {
            return 0.;
        }
        // Crossfade taps on tempo changes. Sweeping the read position would
        // bend the pitch of a sustained chord as the DJ moves the slider.
        let mut y = self.echo.read(from);
        if from != to {
            y += (self.echo.read(to) - y) * mix;
        }
        self.echo.push(quiet(x + 0.39 * y));
        y
    }

    fn reverb(&mut self, x: f32, taps: [usize; 4], damping: f32) -> f32 {
        if self.room[0].valid == 0 && x == 0. {
            return 0.;
        }
        // Four incommensurate delays. Reflect the return vector through a
        // unit-length axis before feeding it back (Householder matrix).
        let mut sum = 0.;
        for ((l, y), tap) in self.room.iter().zip(&mut self.damped).zip(taps) {
            *y = quiet(*y + damping * (l.read(tap) - *y));
            sum += *y;
        }
        let [a, b, c, d] = self.damped;
        for (line, y) in self.room.iter_mut().zip(self.damped) {
            line.push(quiet(x * 0.5 + 0.84 * (y - 0.5 * sum)));
        }
        0.5 * (a - b + c - d)
    }
}

fn quiet(x: f32) -> f32 {
    if x.abs() < 1e-8 {
        0.
    } else {
        x
    }
}

pub(super) struct Effects {
    lanes: [Returns; LANES],
    target: [f32; 3],
    amounts: [f32; 3],
    phase: f32,
    beat_step: f32,
    room: [usize; 4],
    damping: f32,
    from: usize,
    to: usize,
    requested: usize,
    crossfade: f32,
    fade_step: f32,
}

impl Effects {
    pub(super) fn new() -> Self {
        Self {
            lanes: std::array::from_fn(|_| Returns::new()),
            target: [0.; 3],
            amounts: [0.; 3],
            phase: 0.,
            beat_step: 2. / 48_000.,
            room: [1; 4],
            damping: 1.,
            from: 0,
            to: 0,
            requested: 1,
            crossfade: 1.,
            fade_step: 1.,
        }
    }

    pub(super) fn stop(&mut self, lane: usize) {
        self.lanes[lane].echo.clear();
        self.lanes[lane].clear_room();
    }

    pub(super) fn clear(&mut self) {
        for i in 0..LANES {
            self.stop(i);
        }
        self.from = 0;
        self.to = 0;
        self.phase = 0.;
        self.crossfade = 1.;
    }

    pub(super) fn set(&mut self, wheel: f32, reverb: f32, delay: f32, bpm: f32, rate: f32) {
        self.target =
            [wheel, reverb, delay].map(|v| if v.is_finite() { v.clamp(0., 1.) } else { 0. });
        let bpm = if bpm.is_finite() && bpm > 0. {
            bpm.clamp(20., 400.)
        } else {
            120.
        };
        self.beat_step = bpm / (60. * rate);
        self.room = ROOM.map(|sec| (sec * rate).round() as usize);
        self.damping = 1. - (-28_000. / rate).exp();
        // Dotted eighth repeat. Halve for a very slow clock at an extreme
        // sample rate so the repeats always land on a musical division.
        let mut delay_frames = 0.75 / self.beat_step;
        if delay_frames > MAX_RATE as f32 {
            delay_frames *= 0.5;
        }
        if delay_frames > MAX_RATE as f32 {
            delay_frames *= 0.5;
        }
        self.requested = delay_frames.round() as usize;
        self.fade_step = 1. / (0.025 * rate);
    }

    pub(super) fn next(&mut self, rate: f32, smooth: f32) -> (f32, f32) {
        let old = self.amounts;
        for (now, target) in self.amounts.iter_mut().zip(self.target) {
            *now += (target - *now) * smooth;
            if (*now - target).abs() < 0.00001 {
                *now = target;
            }
        }
        let [wheel, rev, delay] = self.amounts;
        if old[1] > 0. && rev == 0. {
            for lane in &mut self.lanes {
                lane.clear_room();
            }
        }
        if old[2] > 0. && delay == 0. {
            for lane in &mut self.lanes {
                lane.echo.clear();
            }
        }
        if self.crossfade >= 1. {
            self.from = self.to;
            self.to = self.requested;
            if self.from == 0 || delay == 0. {
                self.from = self.to;
            }
            if self.from != self.to {
                self.crossfade = 0.;
            }
        } else {
            self.crossfade = (self.crossfade + self.fade_step).min(1.);
        }
        self.phase = (self.phase + 5.4 / rate).fract();
        // 35 cents at full wheel, independent of the player's bend range.
        (1. + 0.0203 * wheel * sine(self.phase), self.beat_step)
    }

    pub(super) fn mix(&mut self, keys: &[f32; LANES], music: &mut [f32; LANES]) {
        let [_, rev, delay] = self.amounts;
        if rev == 0. && delay == 0. {
            return;
        }
        for ((fx, &x), output) in self.lanes.iter_mut().zip(keys).zip(music) {
            let mut wet = 0.;
            if delay > 0. {
                wet += 0.66 * delay * fx.echo(x, self.from, self.to, self.crossfade);
            }
            if rev > 0. {
                wet += 0.75 * rev * fx.reverb(x, self.room, self.damping);
            }
            // Limit the returns independently so the dry signal stays intact.
            *output += wet / (1. + wet.abs());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn tick(fx: &mut Effects, x: f32) -> [f32; LANES] {
        fx.next(48_000., 0.005);
        let mut out = [0.; LANES];
        fx.mix(&[0., 0., 0., x, x], &mut out);
        out
    }

    #[test]
    fn echo_is_tempo_synced_and_stops_only_the_requested_lane() {
        for (tempo, frames) in [(120., 18000), (90., 24000), (160., 13500)] {
            let mut fx = Effects::new();
            fx.set(0., 0., 1., tempo, 48_000.);
            assert_eq!(tick(&mut fx, 1.), [0.; LANES]);
            for _ in 1..frames {
                assert_eq!(tick(&mut fx, 0.), [0.; LANES]);
            }
            fx.stop(3);
            let first = tick(&mut fx, 0.);
            assert_eq!(first[..4], [0.; 4]);
            assert!(first[4] > 0.3);
            for _ in 1..frames {
                assert_eq!(tick(&mut fx, 0.), [0.; LANES]);
            }
            let second = tick(&mut fx, 0.);
            assert!(second[4] > 0. && second[4] < first[4]);
            fx.clear();
            for _ in 0..frames * 2 {
                assert_eq!(tick(&mut fx, 0.), [0.; LANES]);
            }
        }
    }

    #[test]
    fn room_reflects_decays_and_never_replays_stale_audio() {
        let mut fx = Effects::new();
        fx.set(0., 1., 0., 120., 48_000.);
        tick(&mut fx, 1.);
        for _ in 1..1426 {
            assert_eq!(tick(&mut fx, 0.), [0.; LANES]);
        }
        assert!(tick(&mut fx, 0.)[3] > 0.01);
        let early: f32 = (0..24_000).map(|_| tick(&mut fx, 0.)[3].abs()).sum();
        let late: f32 = (0..24_000).map(|_| tick(&mut fx, 0.)[3].abs()).sum();
        assert!(early > late && late > 0.);
        tick(&mut fx, 1.);
        fx.set(0., 0., 0., 120., 48_000.);
        for _ in 0..3000 {
            tick(&mut fx, 0.);
        }
        fx.set(0., 1., 0., 120., 48_000.);
        for _ in 0..24_000 {
            assert_eq!(tick(&mut fx, 0.), [0.; LANES]);
        }
    }
}
