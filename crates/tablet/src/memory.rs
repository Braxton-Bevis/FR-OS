//! Controller CUE/LOOP CALL, MEMORY and DELETE on the tablet's cue store.
//! Follows the desktop browser's memory_call conventions for paused decks,
//! saved loops, and skipping the point just passed when calling backwards.

use crate::automix::Press;
use opendj_control::{ControlHandle, ControlRegistry};
use opendj_engine::{deck_group, Hotcue, MEMORY_CUE};

const ON_POINT: f64 = 0.25;

pub(super) struct Memory {
    buttons: [Press; 4],
    position: ControlHandle,
    duration: ControlHandle,
    play: ControlHandle,
    cue: ControlHandle,
    looping: ControlHandle,
    start: ControlHandle,
    end: ControlHandle,
    pending: [ControlHandle; 2],
    prepare: ControlHandle,
}

impl Memory {
    pub(super) fn new(reg: &ControlRegistry, deck: usize) -> Self {
        let group = deck_group(deck);
        let control = |key| reg.free(&group, key);
        Self {
            buttons: ["memory_prev", "memory_next", "memory_set", "memory_delete"]
                .map(|k| Press::new(control(k))),
            position: control("playposition"),
            duration: control("duration"),
            play: control("play"),
            cue: control("cue_point"),
            looping: control("loop_enabled"),
            start: control("loop_start_position"),
            end: control("loop_end_position"),
            pending: [control("saved_loop_start"), control("saved_loop_end")],
            prepare: control("saved_loop_prepare"),
        }
    }

    pub(super) fn presses(&mut self) -> [bool; 4] {
        self.buttons.each_mut().map(Press::pressed)
    }

    /// Returns true when an edit needs persisting.
    pub(super) fn apply(&self, events: [bool; 4], cues: &mut Vec<Hotcue>) -> bool {
        let [prev, next, save, delete] = events;
        let duration = self.duration.get();
        if duration <= 0.0 {
            return false;
        }
        let mut now = self.position.get() * duration;
        if prev || next {
            let points = cues
                .iter()
                .filter(|c| c.is_memory() && (0.0..=duration).contains(&c.seconds));
            let target = if next {
                points
                    .filter(|c| c.seconds > now + 0.01)
                    .min_by(|a, b| a.seconds.total_cmp(&b.seconds))
            } else {
                points
                    .filter(|c| c.seconds < now - ON_POINT)
                    .max_by(|a, b| a.seconds.total_cmp(&b.seconds))
            };
            if let Some(point) = target {
                now = point.seconds;
                self.position.set(now / duration);
                if !self.play.get_bool() {
                    self.cue.set(now);
                }
                if let Some(end) = point
                    .end
                    .filter(|&end| end > now && end <= duration && !self.looping.get_bool())
                {
                    self.pending[0].set(now);
                    self.pending[1].set(end);
                    self.prepare.set_bool(true);
                    self.prepare.set_bool(false);
                }
            }
        }

        let (start, end) = (self.start.get(), self.end.get());
        let in_loop = self.looping.get_bool() && start >= 0.0 && end > start && end <= duration;
        let (seconds, end) = if in_loop {
            (start, Some(end))
        } else {
            (now, None)
        };
        let matching = cues
            .iter()
            .position(|c| c.is_memory() && (c.seconds - seconds).abs() < 0.01 && c.end == end);
        if delete {
            let nearby = cues
                .iter()
                .enumerate()
                .filter(|(_, c)| c.is_memory() && (c.seconds - now).abs() < ON_POINT)
                .min_by(|(_, a), (_, b)| {
                    (a.seconds - now).abs().total_cmp(&(b.seconds - now).abs())
                })
                .map(|(i, _)| i);
            if let Some(i) = nearby.or(matching) {
                cues.remove(i);
                return true;
            }
        } else if save && matching.is_none() && (0.0..=duration).contains(&seconds) {
            let mut number = MEMORY_CUE;
            while cues.iter().any(|c| c.number == number) {
                number += 1;
            }
            cues.push(Hotcue {
                number,
                seconds,
                end,
                ..Default::default()
            });
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_loops_calls_and_deletes_leave_pads_and_playback_alone() {
        let reg = ControlRegistry::new();
        let m = Memory::new(&reg, 2);
        let pad = Hotcue {
            number: 1,
            seconds: 15.,
            ..Default::default()
        };
        let mut cues = vec![pad.clone()];
        let save = [false, false, true, false];
        let delete = [false, false, false, true];
        m.duration.set(100.);
        m.position.set(0.15);
        assert!(!m.apply(delete, &mut cues));
        assert!(m.apply(save, &mut cues));
        assert!(!m.apply(save, &mut cues));
        m.start.set(30.);
        m.end.set(35.);
        m.position.set(0.32);
        m.looping.set(1.);
        assert!(m.apply(save, &mut cues));
        assert_eq!(cues[2].end, Some(35.));
        m.looping.set(0.);
        m.start.set(0.);
        m.end.set(0.);
        m.play.set(1.);
        m.position.set(0.4);
        assert!(!m.apply([true, false, false, false], &mut cues));
        assert_eq!(m.position.get(), 0.3);
        assert_eq!((m.pending[0].get(), m.pending[1].get()), (30., 35.));
        assert_eq!(m.prepare.version(), 2);
        m.start.set(30.);
        m.end.set(35.);
        assert_eq!(m.cue.get(), 0.);
        assert!(m.play.get_bool());
        m.position.set(0.33);
        m.looping.set(1.);
        assert!(m.apply(delete, &mut cues));
        m.looping.set(0.);
        m.position.set(0.15);
        assert!(m.apply(delete, &mut cues));
        assert_eq!(cues, vec![pad]);
    }
}
