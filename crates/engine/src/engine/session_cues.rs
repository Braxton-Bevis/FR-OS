//! Apply a precomputed set between buffers. No analysis, file access or
//! mutation of the loaded Track. Keep the last Arc off the audio thread.
use super::{Arc, Deck, Engine, Returned, HOTCUE_CUE};
use crate::smart_cues::{Edit, SLOTS};

impl Engine {
    pub(crate) fn cue_owners(
        &self,
    ) -> [Arc<std::sync::atomic::AtomicPtr<crate::Audio>>; crate::NUM_DECKS] {
        self.decks.each_ref().map(|d| d.cue_owner.clone())
    }

    pub(super) fn apply_session_cues(&mut self) {
        let Some(queue) = &mut self.cue_edits else {
            return;
        };
        if self.returned.is_full() {
            return;
        }
        // At most one operation per buffer. The UI can retry a full queue.
        if let Ok(edit) = queue.pop() {
            self.decks[edit.deck].apply_session_cues(&edit);
            let _ = self.returned.push(Returned::Done(edit.track));
        }
    }
}

impl Deck {
    fn apply_session_cues(&self, edit: &Edit) {
        let (Some(current), Some(expected)) = (&self.audio, &edit.track.audio) else {
            return;
        };
        if !Arc::ptr_eq(current, expected) {
            return;
        }
        let pads = &self.c.hotcues;
        let owned = &self.c.session_hotcues;
        let Some(positions) = edit.positions else {
            let mask = owned.get() as u32;
            for (i, pad) in pads.iter().take(SLOTS).enumerate() {
                if mask & (1 << i) != 0 {
                    pad.enabled.set_bool(false);
                    pad.kind.set(0.);
                    pad.end_position.set(-1.);
                    pad.status.set(0.);
                }
            }
            // The watcher that sees a cleared mask must also see the disabled pads.
            std::sync::atomic::fence(std::sync::atomic::Ordering::Release);
            owned.force(0.);
            return;
        };
        // Recheck both banks at the actual point of application. No filling
        // gaps in a DJ's bank, including a loop placed during analysis.
        if pads.iter().any(|pad| pad.enabled.get_bool()) || owned.get() != 0. {
            return;
        }
        let duration = self.c.duration.get();
        let mut mask = 0u32;
        for (i, &at) in positions.iter().enumerate() {
            if (0.0..duration).contains(&at) && at <= 3600. {
                mask |= 1 << i;
            }
        }
        // Publish ownership first so the cue watcher never saves a suggestion.
        owned.force(mask as f64);
        std::sync::atomic::fence(std::sync::atomic::Ordering::Release);
        for (i, &at) in positions.iter().enumerate() {
            if mask & (1 << i) != 0 {
                let pad = &pads[i];
                pad.position.set(at);
                pad.end_position.set(-1.);
                pad.kind.set(HOTCUE_CUE);
                pad.enabled.set_bool(true);
                pad.status.set(1.);
            }
        }
    }
}
