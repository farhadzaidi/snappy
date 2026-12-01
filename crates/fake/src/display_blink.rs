//! The main display going away for a moment and coming back, as through a KVM switch, the way
//! macOS handles it: coordinates are anchored at the main display's top-left, so they shift
//! when it goes and shift back when it returns, and the windows it held are moved onto the
//! display left and put back once it returns.

use snappy_core::geometry::{Point, Rect};
use snappy_platform::{Display, WindowId};

use crate::platform::FakePlatform;

/// The main display while it's away.
#[derive(Debug, Clone, PartialEq)]
pub struct AwayDisplay {
    display: Display,
    /// Where the display that became main sat while this one was main.
    anchor: Point,
    /// The windows moved off it: where each was, and where the system put it.
    displaced: Vec<(WindowId, Rect, Point)>,
}

impl FakePlatform {
    /// The main display, listed first, goes away. The next display becomes main at the
    /// origin, and each window that was on the main display is put on it in the same place in
    /// proportion, below the menu bar.
    pub fn main_display_goes(&mut self) {
        if self.displays.len() < 2 {
            return;
        }
        let display = self.displays.remove(0);
        let anchor = self.displays[0].frame.origin();
        for remaining in &mut self.displays {
            remaining.frame = shifted(remaining.frame, anchor, -1.0);
            remaining.work_area = shifted(remaining.work_area, anchor, -1.0);
        }
        let main = self.displays[0].clone();
        let mut displaced = Vec::new();
        for (id, window) in &mut self.windows {
            if display.frame.intersection(window.frame).is_some() {
                let put = in_proportion(window.frame, &display, &main);
                displaced.push((*id, window.frame, put));
                window.frame = window.frame.with_origin(put);
            } else {
                window.frame = shifted(window.frame, anchor, -1.0);
            }
        }
        self.away = Some(AwayDisplay {
            display,
            anchor,
            displaced,
        });
    }

    /// The display that went away comes back as main: coordinates are anchored at it again,
    /// and the windows moved off it go back where they were, unless something moved them
    /// since.
    pub fn main_display_returns(&mut self) {
        let Some(away) = self.away.take() else {
            return;
        };
        for display in &mut self.displays {
            display.frame = shifted(display.frame, away.anchor, 1.0);
            display.work_area = shifted(display.work_area, away.anchor, 1.0);
        }
        self.displays.insert(0, away.display);
        for (id, window) in &mut self.windows {
            let put_back = away
                .displaced
                .iter()
                .find(|(displaced, _, put)| displaced == id && window.frame.origin() == *put);
            window.frame = match put_back {
                Some((_, was, _)) => *was,
                None => shifted(window.frame, away.anchor, 1.0),
            };
        }
    }
}

/// `rect` moved by `by`, scaled by `sign`.
fn shifted(rect: Rect, by: Point, sign: f64) -> Rect {
    rect.with_origin(Point::new(rect.x + by.x * sign, rect.y + by.y * sign))
}

/// Where a window at `frame` on `from` goes on `to`: the same place in proportion, its size
/// kept, with its top no higher than the work area's.
fn in_proportion(frame: Rect, from: &Display, to: &Display) -> Point {
    let (old, new) = (from.frame, to.frame);
    let x = new.x + (frame.x - old.x) * new.width / old.width;
    let y = new.y + (frame.y - old.y) * new.height / old.height;
    Point::new(x, y.max(to.work_area.y))
}
