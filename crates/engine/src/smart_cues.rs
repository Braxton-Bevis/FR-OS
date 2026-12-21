//! Smart Cues: hot cues placed from a track's phrases.
//!
//! The Phrases set has eight fixed slots, so the same pad means the same
//! thing on every track. Every cue sits on a bar line of the grid.
//!
//! | slot | where |
//! |---|---|
//! | 1 Start | the first bar line with music |
//! | 2 Intro end | the start of the first phrase after the Intro |
//! | 3 All in | the first Chorus, Verse or Drop (not when that is the first Drop) |
//! | 4 Build | the phrase right before the first Drop, whatever its label |
//! | 5 Drop | the first Drop |
//! | 6 Break | the longest Breakdown after the first Drop |
//! | 7 Drop 2 | the first Drop after that Break |
//! | 8 Outro | the start of the Outro, else 16 bars before the music ends |
//!
//! A slot whose section is missing, or that would land on a cue an earlier
//! slot already holds, stays empty. Each cue is named after the phrase it
//! sits in, with the bars into it when it isn't on the phrase's start
//! ("Build + 4"), and takes that phrase's colour.
//!
//! Placement partly follows ClubCraft's `analysis/cues.rs`
//! (Copyright (c) 2026 the ClubCraft authors, MIT licence).

use crate::phrases::{Phrase, PhraseKind};
use crate::track::{Hotcue, Track};

/// Slots in the Phrases set (and pads in a bank).
pub const SLOTS: usize = 8;

/// A bounded edit for a specific load. The deck keeps its original track metadata.
pub(crate) struct Edit {
    pub deck: usize,
    pub track: std::sync::Arc<Track>,
    pub positions: Option<[f64; SLOTS]>,
}

/// Beats in a bar; the grid's bars start on every fourth beat from beat 0.
const BAR: f64 = 4.0;
/// How far before the music's end the Outro cue goes without an Outro.
const OUTRO_FALLBACK_BARS: f64 = 16.0;

/// One cue of the Phrases set, before it is put on a pad.
#[derive(Clone, Debug, PartialEq)]
pub struct SmartCue {
    /// 0..[`SLOTS`]: the pad in its bank.
    pub slot: usize,
    pub seconds: f64,
    pub name: String,
    pub color: Option<u32>,
}

/// The colour the overview draws a phrase in.
pub fn kind_color(kind: PhraseKind) -> u32 {
    match kind {
        PhraseKind::Intro | PhraseKind::Outro => 0x245a78,
        PhraseKind::Build => 0x9472d5,
        PhraseKind::Drop => 0xca4b68,
        PhraseKind::Breakdown => 0xe99b68,
        PhraseKind::Chorus => 0x48c5a1,
        PhraseKind::Verse => 0xc9a94e,
    }
}

/// The Phrases set for `track`, whose phrases are `phrases` (earliest
/// first). Empty without a tempo.
pub fn phrases_set(track: &Track, phrases: &[Phrase]) -> Vec<SmartCue> {
    if track.bpm <= 0.0 || track.duration <= 0.0 {
        return Vec::new();
    }
    let bar_of = |seconds: f64| (track.beat_at(seconds) / BAR).round();
    let at_bar = |bar: f64| track.seconds_at(bar * BAR);
    let snap = |seconds: f64| at_bar(bar_of(seconds));
    let end_of = |i: usize| phrases.get(i + 1).map_or(track.duration, |p| p.start);
    let first_drop = phrases.iter().position(|p| p.kind == PhraseKind::Drop);

    let mut at: [Option<f64>; SLOTS] = [None; SLOTS];
    // 1 Start: the first bar line at or after the track's start.
    let first_bar = (track.beat_at(0.0) / BAR - 1e-6).ceil();
    at[0] = Some(at_bar(first_bar));
    // 2 Intro end.
    if phrases.first().is_some_and(|p| p.kind == PhraseKind::Intro) {
        at[1] = phrases.get(1).map(|p| p.start);
    }
    // 3 All in.
    if let Some(i) = phrases.iter().position(|p| {
        matches!(
            p.kind,
            PhraseKind::Chorus | PhraseKind::Verse | PhraseKind::Drop
        )
    }) {
        if Some(i) != first_drop {
            at[2] = Some(phrases[i].start);
        }
    }
    if let Some(d) = first_drop {
        // 4 Build: the phrase leading into the drop, unless it is the intro.
        if d > 0 && !(d == 1 && phrases[0].kind == PhraseKind::Intro) {
            at[3] = Some(phrases[d - 1].start);
        }
        // 5 Drop.
        at[4] = Some(phrases[d].start);
        // 6 Break: the longest after the drop (the first of equals).
        let mut longest: Option<(usize, f64)> = None;
        for (i, p) in phrases.iter().enumerate().skip(d + 1) {
            let len = end_of(i) - p.start;
            if p.kind == PhraseKind::Breakdown && longest.is_none_or(|(_, l)| len > l + 1e-6) {
                longest = Some((i, len));
            }
        }
        if let Some((b, _)) = longest {
            at[5] = Some(phrases[b].start);
            // 7 Drop 2.
            at[6] = phrases
                .iter()
                .skip(b + 1)
                .find(|p| p.kind == PhraseKind::Drop)
                .map(|p| p.start);
        }
    }
    // 8 Outro.
    at[7] = match phrases
        .iter()
        .enumerate()
        .skip(1)
        .find(|(_, p)| p.kind == PhraseKind::Outro)
    {
        Some((_, p)) => Some(p.start),
        None => {
            let last_bar = (track.beat_at(track.duration) / BAR).floor();
            let bar = last_bar - OUTRO_FALLBACK_BARS;
            (bar > first_bar).then(|| at_bar(bar))
        }
    };

    let mut out: Vec<SmartCue> = Vec::new();
    for (slot, seconds) in at.iter().enumerate() {
        let Some(seconds) = seconds.map(snap) else {
            continue;
        };
        if seconds < 0.0 || seconds >= track.duration {
            continue;
        }
        if out.iter().any(|c| (c.seconds - seconds).abs() < 1e-3) {
            continue;
        }
        let (name, color) = match phrases
            .iter()
            .rposition(|p| bar_of(p.start) <= bar_of(seconds))
        {
            Some(i) => {
                let p = &phrases[i];
                let into = (bar_of(seconds) - bar_of(p.start)) as i64;
                let name = if into > 0 {
                    format!("{} + {into}", p.kind.name())
                } else {
                    p.kind.name().to_string()
                };
                (name, Some(kind_color(p.kind)))
            }
            None if slot == 0 => ("Start".to_string(), None),
            None => (
                format!("Bar {}", (bar_of(seconds) - first_bar) as i64 + 1),
                None,
            ),
        };
        out.push(SmartCue {
            slot,
            seconds,
            name,
            color,
        });
    }
    out
}

/// The Smart cues as hot cues on bank `bank` (0 = A, 1 = B), the first
/// `count` slots only, leaving every pad that holds one of `own` cues as
/// it is.
pub fn on_pads(set: &[SmartCue], own: &[Hotcue], bank: usize, count: usize) -> Vec<Hotcue> {
    set.iter()
        .filter(|c| c.slot < count.min(SLOTS))
        .map(|c| (bank * SLOTS + c.slot, c))
        .filter(|(n, _)| !own.iter().any(|o| o.number == *n))
        .map(|(number, c)| Hotcue {
            number,
            seconds: c.seconds,
            name: c.name.clone(),
            end: None,
            color: c.color,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::beats::BeatGrid;
    use crate::track::Source;

    /// A 120 BPM track (2 s bars) whose phrases are `parts` (kind, bars)
    /// in turn, from the first beat at `lead_in` seconds.
    fn track(parts: &[(PhraseKind, usize)], lead_in: f64) -> (Track, Vec<Phrase>) {
        let bars: usize = parts.iter().map(|(_, b)| b).sum();
        let mut t = Track {
            id: 0,
            artist: String::new(),
            title: String::new(),
            album: String::new(),
            genre: String::new(),
            rating: 0,
            bpm: 120.0,
            key: String::new(),
            duration: 0.0,
            first_beat: 0.0,
            grid: Default::default(),
            source: Source::Synth { seed: 0 },
            waveform: Default::default(),
            audio: None,
            cover: None,
            info: Default::default(),
        };
        t.set_grid(BeatGrid::constant(120.0, lead_in));
        t.duration = lead_in + bars as f64 * 2.0 + 1.0;
        let mut start = lead_in;
        let phrases = parts
            .iter()
            .enumerate()
            .map(|(i, &(kind, b))| {
                let p = Phrase {
                    start: if i == 0 { 0.0 } else { start },
                    kind,
                    energy: 0,
                };
                start += b as f64 * 2.0;
                p
            })
            .collect();
        (t, phrases)
    }

    fn slots(set: &[SmartCue]) -> Vec<(usize, f64, &str)> {
        set.iter()
            .map(|c| (c.slot, c.seconds, c.name.as_str()))
            .collect()
    }

    use PhraseKind::*;

    #[test]
    fn club_track_fills_every_slot_but_all_in() {
        let (t, p) = track(
            &[
                (Intro, 16),
                (Build, 8),
                (Drop, 32),
                (Breakdown, 16),
                (Build, 8),
                (Drop, 32),
                (Outro, 16),
            ],
            0.0,
        );
        let set = phrases_set(&t, &p);
        assert_eq!(
            slots(&set),
            vec![
                (0, 0.0, "Intro"),
                (1, 32.0, "Build"),
                (4, 48.0, "Drop"),
                (5, 112.0, "Breakdown"),
                (6, 160.0, "Drop"),
                (7, 224.0, "Outro"),
            ]
        );
        // Intro end and Build are the same bar: one cue, in the earlier slot.
        assert!(set.iter().all(|c| c.slot != 3 && c.slot != 2));
        assert_eq!(set[2].color, Some(0xca4b68));
    }

    #[test]
    fn song_gets_all_in_and_a_build_before_the_drop() {
        let (t, p) = track(
            &[
                (Intro, 8),
                (Verse, 16),
                (Breakdown, 8),
                (Drop, 16),
                (Breakdown, 8),
                (Breakdown, 16),
                (Drop, 16),
                (Outro, 8),
            ],
            0.0,
        );
        let set = phrases_set(&t, &p);
        assert_eq!(
            slots(&set),
            vec![
                (0, 0.0, "Intro"),
                (1, 16.0, "Verse"),
                (3, 48.0, "Breakdown"),
                (4, 64.0, "Drop"),
                (5, 112.0, "Breakdown"),
                (6, 144.0, "Drop"),
                (7, 176.0, "Outro"),
            ]
        );
    }

    #[test]
    fn start_is_the_first_bar_after_a_lead_in() {
        // First beat at 0.5 s: the first bar line is there, inside the
        // Intro that starts at 0.
        let (t, p) = track(&[(Intro, 8), (Drop, 16), (Outro, 8)], 0.5);
        let set = phrases_set(&t, &p);
        assert_eq!(set[0].slot, 0);
        assert!((set[0].seconds - 0.5).abs() < 1e-9);
        assert_eq!(set[0].name, "Intro");
    }

    #[test]
    fn no_outro_falls_back_sixteen_bars_before_the_end() {
        let (t, p) = track(&[(Intro, 8), (Drop, 32)], 0.0);
        let set = phrases_set(&t, &p);
        let outro = set.iter().find(|c| c.slot == 7).unwrap();
        // 40 bars, the last bar line at bar 40 (80 s): 16 bars before is 48 s.
        assert_eq!(outro.seconds, 48.0);
        assert_eq!(outro.name, "Drop + 16");
    }

    #[test]
    fn without_phrases_only_start_and_end() {
        let (t, _) = track(&[(Intro, 40)], 0.0);
        let set = phrases_set(&t, &[]);
        assert_eq!(slots(&set), vec![(0, 0.0, "Start"), (7, 48.0, "Bar 25")]);
    }

    #[test]
    fn cues_snap_to_bar_lines() {
        let (t, mut p) = track(&[(Intro, 8), (Drop, 16), (Outro, 8)], 0.0);
        // A phrase start a little off its bar.
        p[1].start += 0.3;
        let set = phrases_set(&t, &p);
        // Intro end and Drop are the same bar: it lands in slot 2.
        let drop = set.iter().find(|c| c.slot == 1).unwrap();
        assert_eq!((drop.seconds, drop.name.as_str()), (16.0, "Drop"));
    }

    #[test]
    fn no_tempo_no_cues() {
        let (mut t, p) = track(&[(Intro, 8), (Drop, 16)], 0.0);
        t.bpm = 0.0;
        assert!(phrases_set(&t, &p).is_empty());
    }

    #[test]
    fn pads_skip_own_cues_and_follow_bank_and_count() {
        let (t, p) = track(&[(Intro, 16), (Build, 8), (Drop, 32), (Outro, 16)], 0.0);
        let set = phrases_set(&t, &p);
        let own = vec![Hotcue {
            number: 0,
            seconds: 3.0,
            ..Default::default()
        }];
        // Bank A: pad 1 is the DJ's.
        let a = on_pads(&set, &own, 0, SLOTS);
        assert!(a.iter().all(|c| c.number != 0));
        assert!(a.iter().any(|c| c.number == 4 && c.seconds == 48.0));
        // Bank B: pads 9-16, the DJ's pad 1 doesn't matter.
        let b = on_pads(&set, &own, 1, SLOTS);
        assert_eq!(b.first().map(|c| c.number), Some(8));
        // Four cues only: slots 1-4.
        let four = on_pads(&set, &[], 1, 4);
        assert!(four.iter().all(|c| c.number < 12));
    }
}
