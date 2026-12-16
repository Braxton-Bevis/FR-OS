//! Touch and controllers share the same screen and picker focus. Selecting
//! a row previews that folder, while pressing the encoder enters its tracks.

/// Library column IDs in common-controller-scripts.js and the equivalent
/// tablet table columns. An unknown controller ID must not clear a sort.
pub fn controller_column(key: i32) -> Option<i32> {
    match key {
        1 => Some(1),  // artist
        2 => Some(0),  // title
        13 => Some(4), // time
        15 => Some(2), // tempo
        20 => Some(3), // key
        _ => None,
    }
}

/// SOURCE rows are USB 1, USB 2, then the local iPad library.
pub fn source_step(highlight: i32, steps: i32) -> i32 {
    let row: i32 = match highlight {
        0 => 0,
        1 => 1,
        _ => 2,
    };
    match row.saturating_add(steps).clamp(0, 2) {
        2 => -1,
        n => n,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Folder(i32),
    Track(i32),
}

pub struct Browser {
    pub panel: i32,
    pub folders: bool,
}

impl Browser {
    pub fn view(&mut self) {
        // A tap or a turn can already have changed the panel since VIEW
        // was last pressed. Toggle the screen that is actually visible.
        self.panel = if self.panel == 0 { 3 } else { 0 };
        self.folders = false;
    }

    pub fn open(&mut self, folders: bool) {
        self.panel = 0;
        self.folders = folders;
    }

    pub fn turn(&mut self, steps: i32, folder: (i32, usize), song: (i32, usize)) -> Option<Target> {
        if steps == 0 {
            return None;
        }
        if self.panel != 0 {
            self.open(false);
        }
        let (at, count) = if self.folders { folder } else { song };
        let last = i32::try_from(count.checked_sub(1)?).unwrap_or(i32::MAX);
        let next = at.max(0).saturating_add(steps).clamp(0, last);
        Some(if self.folders {
            Target::Folder(next)
        } else {
            Target::Track(next)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{controller_column, Browser, Target::*};

    #[test]
    fn source_dial_keeps_one_two_ipad_order_and_clamps() {
        use super::source_step;
        assert_eq!(source_step(0, 1), 1);
        assert_eq!(source_step(1, 1), -1);
        assert_eq!(source_step(-1, -1), 1);
        assert_eq!(source_step(1, -1), 0);
        assert_eq!(source_step(1, i32::MIN), 0);
        assert_eq!(source_step(-1, i32::MAX), -1);
    }

    #[test]
    fn view_dial_back_and_enter_share_the_visible_focus() {
        let mut nav = Browser {
            panel: 3,
            folders: false,
        };
        nav.view();
        assert_eq!(nav.panel, 0);
        assert_eq!(nav.turn(1, (0, 3), (0, 10)), Some(Track(1)));
        nav.open(true);
        assert_eq!(nav.turn(1, (0, 3), (1, 10)), Some(Folder(1)));
        assert_eq!(nav.turn(1, (1, 3), (0, 10)), Some(Folder(2)));
        assert_eq!(nav.turn(-1, (2, 3), (0, 10)), Some(Folder(1)));
        nav.open(false);
        assert_eq!(nav.turn(5, (1, 3), (0, 10)), Some(Track(5)));
        nav.view();
        assert_eq!(nav.panel, 3);
        assert_eq!(nav.turn(-5, (1, 3), (3, 10)), Some(Track(0)));
        nav.view();
        assert_eq!(nav.panel, 3);
    }

    #[test]
    fn touch_then_view_and_empty_sources() {
        let mut nav = Browser {
            panel: 0,
            folders: true,
        };
        nav.view();
        assert_eq!(nav.panel, 3);
        assert_eq!(nav.turn(1, (0, 5), (-1, 0)), None);
        assert_eq!(nav.panel, 0);
        assert!(!nav.folders);
        nav.open(true);
        assert_eq!(nav.turn(1, (-1, 0), (0, 5)), None);
        nav.open(false);
        assert_eq!(nav.turn(i32::MAX, (0, 2), (1, 9)), Some(Track(8)));
    }

    #[test]
    fn ns6ii_view_back_area_and_prepare_sort_codes() {
        assert_eq!(
            [15, 2, 20, 1, 13, 0].map(controller_column),
            [Some(2), Some(0), Some(3), Some(1), Some(4), None]
        );
    }
}
