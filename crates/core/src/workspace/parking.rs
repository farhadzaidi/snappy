use crate::geometry::{Point, Rect, Size, largest_overlap};

/// A parked window may cover any display by at most this much in width or height.
const SLIVER: f64 = 1.1;
/// Off-screen parking keeps windows this far outside every display.
const OFF_SCREEN_MARGIN: f64 = 64.0;
/// A window this close to its parking position counts as parked.
const PARKED_TOLERANCE: f64 = 4.0;
/// The strip along a window's top that holds its title bar, with the usual decorations.
const TITLE_BAR_HEIGHT: f64 = 24.0;
/// How wide a part of a title bar the user needs to grab it.
const GRAB_WIDTH: f64 = 40.0;

/// How a platform hides workspace windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParkingPolicy {
    /// macOS pulls fully off-screen windows back, so park at an exposed lower corner
    /// with a one-point sliver left on screen.
    CornerSliver,
    /// Park entirely outside every display.
    OffScreen,
    /// Move windows to a native desktop of Snappy's own, leaving their frames where they
    /// are. Only the platform can tell whether a window is there.
    Desktop,
}

impl ParkingPolicy {
    /// Whether parking moves windows, so a frame alone shows whether a window is parked.
    pub fn moves_windows(self) -> bool {
        !matches!(self, ParkingPolicy::Desktop)
    }
}

/// Where a window now at `frame` waits while parked, or `None` when no safe position
/// exists. Desktop parking leaves it where it is.
pub fn parking_origin(policy: ParkingPolicy, frame: Rect, displays: &[Rect]) -> Option<Point> {
    let size = frame.size();
    if size.width <= 1.0 || size.height <= 1.0 || displays.is_empty() {
        return None;
    }
    match policy {
        ParkingPolicy::CornerSliver => corner_sliver(size, displays),
        ParkingPolicy::OffScreen => Some(off_screen(size, displays)),
        ParkingPolicy::Desktop => Some(frame.origin()),
    }
}

/// Try the lowest displays first, right corner then left; accept the first position that
/// shows at most a sliver on every display.
fn corner_sliver(size: Size, displays: &[Rect]) -> Option<Point> {
    let mut lowest_first: Vec<Rect> = displays.to_vec();
    lowest_first.sort_by(|a, b| b.max_y().total_cmp(&a.max_y()));

    lowest_first.iter().find_map(|display| {
        let y = display.min_y().max(display.max_y() - size.height);
        [display.max_x() - 1.0, display.min_x() - size.width + 1.0]
            .into_iter()
            .map(|x| Point::new(x, y))
            .find(|&origin| shows_only_a_sliver(Rect::from_origin_size(origin, size), displays))
    })
}

fn shows_only_a_sliver(parked: Rect, displays: &[Rect]) -> bool {
    displays.iter().all(|display| {
        parked
            .intersection(*display)
            .is_none_or(|shown| shown.width <= SLIVER || shown.height <= SLIVER)
    })
}

/// Left of every display, aligned with the top of the highest one.
fn off_screen(size: Size, displays: &[Rect]) -> Point {
    let left = displays
        .iter()
        .map(|display| display.min_x())
        .fold(f64::INFINITY, f64::min);
    let top = displays
        .iter()
        .map(|display| display.min_y())
        .fold(f64::INFINITY, f64::min);
    Point::new(left - size.width - OFF_SCREEN_MARGIN, top)
}

/// True when a window at `frame` is parked. `on_parking_desktop` is what the platform
/// reports, and decides alone under desktop parking. Where parking moves windows, a window
/// is parked when it shows at most a sliver on every display, wherever that is: a spot
/// parked at for an earlier arrangement of displays counts too, and so does any window
/// the user can't reach.
pub fn is_parked(policy: ParkingPolicy, frame: Rect, displays: &[Rect], on_parking_desktop: bool) -> bool {
    if !policy.moves_windows() {
        return on_parking_desktop;
    }
    !displays.is_empty() && shows_only_a_sliver(frame, displays)
}

/// True when a window at `frame` shows more than a sliver on one of `displays`; never when no
/// display is known.
pub(super) fn shows_on(frame: Rect, displays: &[Rect]) -> bool {
    !displays.is_empty() && !shows_only_a_sliver(frame, displays)
}

/// True when a window at `frame` sits at `origin`, within what parking and returning leave
/// it off by.
pub fn sits_at(frame: Rect, origin: Point) -> bool {
    same_spot(frame.origin(), origin)
}

/// True when two parking spots are the same, within what parking leaves a window off by.
pub(super) fn same_spot(a: Point, b: Point) -> bool {
    (a.x - b.x).abs() < PARKED_TOLERANCE && (a.y - b.y).abs() < PARKED_TOLERANCE
}

/// True when two windows have the same size, within the same allowance.
pub(super) fn same_size(a: Size, b: Size) -> bool {
    (a.width - b.width).abs() < PARKED_TOLERANCE && (a.height - b.height).abs() < PARKED_TOLERANCE
}

/// `frame` moved into the work area it overlaps most, so as much of it as possible is
/// reachable. Sizes never change.
pub fn reachable(frame: Rect, areas: &[Rect]) -> Rect {
    let Some(index) = largest_overlap(frame, areas) else {
        return frame;
    };
    let area = areas[index];
    let x = frame
        .x
        .max(area.min_x())
        .min((area.max_x() - frame.width).max(area.min_x()));
    let y = frame
        .y
        .max(area.min_y())
        .min((area.max_y() - frame.height).max(area.min_y()));
    frame.with_origin(Point::new(x, y))
}

/// True when enough of `frame`'s title bar is in a work area for the user to grab it and
/// move the window.
pub(super) fn title_bar_reachable(frame: Rect, areas: &[Rect]) -> bool {
    let bar = Rect::new(frame.x, frame.y, frame.width, TITLE_BAR_HEIGHT.min(frame.height));
    let width = GRAB_WIDTH.min(bar.width);
    areas.iter().any(|area| {
        bar.intersection(*area)
            .is_some_and(|part| part.width >= width && part.height >= bar.height / 2.0)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAIN: Rect = Rect::new(0.0, 0.0, 1440.0, 900.0);
    const WINDOW: Rect = Rect::new(100.0, 80.0, 800.0, 600.0);

    #[test]
    fn corner_parking_leaves_one_sliver() {
        let origin = parking_origin(ParkingPolicy::CornerSliver, WINDOW, &[MAIN]).unwrap();
        assert_eq!(origin, Point::new(1439.0, 300.0));
        assert!(is_parked(
            ParkingPolicy::CornerSliver,
            Rect::new(1440.0, 301.0, 800.0, 600.0),
            &[MAIN],
            false
        ));
    }

    #[test]
    fn any_window_showing_only_a_sliver_counts_as_parked() {
        let parked = |frame| is_parked(ParkingPolicy::OffScreen, frame, &[MAIN], false);
        assert!(
            parked(Rect::new(-2000.0, 0.0, 800.0, 600.0)),
            "off screen, wherever"
        );
        assert!(
            parked(Rect::new(1439.0, 120.0, 800.0, 600.0)),
            "a one-point sliver"
        );
        assert!(
            !parked(Rect::new(1400.0, 120.0, 800.0, 600.0)),
            "mostly off screen but reachable"
        );
        assert!(!parked(WINDOW));
        assert!(!is_parked(ParkingPolicy::OffScreen, WINDOW, &[], false));
    }

    #[test]
    fn a_frame_shows_on_known_displays_only() {
        assert!(shows_on(WINDOW, &[MAIN]));
        assert!(
            !shows_on(Rect::new(1439.0, 120.0, 800.0, 600.0), &[MAIN]),
            "a sliver"
        );
        assert!(!shows_on(Rect::new(-32000.0, -32000.0, 160.0, 28.0), &[MAIN]));
        assert!(!shows_on(WINDOW, &[]), "no display known");
    }

    #[test]
    fn corner_parking_avoids_neighboring_displays() {
        let right = Rect::new(1440.0, 0.0, 1920.0, 1080.0);
        let origin = parking_origin(ParkingPolicy::CornerSliver, WINDOW, &[MAIN, right]).unwrap();
        let parked = Rect::from_origin_size(origin, Size::new(800.0, 600.0));
        assert!(shows_only_a_sliver(parked, &[MAIN, right]));
    }

    #[test]
    fn off_screen_parking_touches_no_display() {
        let origin = parking_origin(ParkingPolicy::OffScreen, WINDOW, &[MAIN]).unwrap();
        assert!(
            Rect::from_origin_size(origin, Size::new(800.0, 600.0))
                .intersection(MAIN)
                .is_none()
        );
    }

    #[test]
    fn desktop_parking_leaves_the_frame_where_it_is() {
        assert_eq!(
            parking_origin(ParkingPolicy::Desktop, WINDOW, &[MAIN]),
            Some(WINDOW.origin())
        );
        assert!(!ParkingPolicy::Desktop.moves_windows());
    }

    #[test]
    fn desktop_parking_asks_the_platform_whether_a_window_is_parked() {
        assert!(is_parked(ParkingPolicy::Desktop, WINDOW, &[MAIN], true));
        assert!(!is_parked(ParkingPolicy::Desktop, WINDOW, &[MAIN], false));
        assert!(!is_parked(ParkingPolicy::OffScreen, WINDOW, &[MAIN], true));
    }

    #[test]
    fn reachable_pulls_windows_into_the_best_area() {
        let moved = reachable(Rect::new(1300.0, 850.0, 400.0, 300.0), &[MAIN]);
        assert_eq!(moved, Rect::new(1040.0, 600.0, 400.0, 300.0));
    }

    #[test]
    fn a_title_bar_is_in_reach_while_enough_of_it_is_in_a_work_area() {
        let area = Rect::new(0.0, 25.0, 1440.0, 875.0);
        let reach = |x: f64, y: f64| title_bar_reachable(Rect::new(x, y, 800.0, 600.0), &[area]);
        assert!(reach(100.0, 80.0));
        assert!(
            reach(1300.0, 600.0),
            "mostly off the display, its bar still in reach"
        );
        assert!(!reach(1420.0, 300.0), "too little of the bar to grab");
        assert!(!reach(100.0, -200.0), "above the display");
        assert!(!reach(100.0, 890.0), "the bar under the bottom edge");
        assert!(!reach(100.0, 0.0), "the bar behind the menu bar");
    }
}
