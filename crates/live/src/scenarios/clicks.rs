//! Clicking a window in a zone brings only that window to the front, as it would without
//! Snappy: the app's window in the other zone keeps its place behind the window over it.

use std::time::Instant;

use snappy_core::geometry::{Point, Rect};
use snappy_core::keys::Mods;

use super::Outcome;
use super::support::{
    Context, SETTLE_TIMEOUT, StackWindow, TITLE_BAR_GRIP, floating, on_the_third_workspace, stack_order,
    timed, wait_order,
};
use crate::fixture::Fixture;
use crate::input::{POINTER_REST_MS, pause};

const LEFT: &str = "clicked-left";
const RIGHT: &str = "clicked-right";
/// A second app's window over the middle of both zones.
const COVER: &str = "clicked-cover";
/// How long the stack must keep the order expected once it shows it, for whatever reacts to
/// the click late, such as Snappy hearing of the focus change.
const SETTLED_MS: u128 = 600;

/// Two of an app's windows dragged into the left and right zones, and a second app's window
/// over the middle of both, in front. Clicking the left window's title bar where it shows
/// brings it in front of the second app's window, and the right one stays behind it.
pub(super) fn clicking_a_zoned_window_raises_only_it(context: &mut Context) -> Result<Outcome, String> {
    on_the_third_workspace(context, |context| {
        let mut other_app = context.fixture.another()?;
        let outcome = click_one_of_two_zoned(context, &mut other_app);
        drop(other_app);
        outcome
    })
}

fn click_one_of_two_zoned(context: &mut Context, other_app: &mut Fixture) -> Result<Outcome, String> {
    let (left, right) = (context.zone(0)?, context.zone(1)?);
    for (id, zone, offset) in [(RIGHT, right, 60.0), (LEFT, left, 80.0)] {
        context.open(id, floating(&context.display, offset))?;
        context.drag_window(id, zone.center(), context.drag_mods())?;
        context.wait_in(id, zone)?;
    }
    let area = context.display.work_area;
    let cover = Rect::new(
        area.x + area.width * 0.25,
        area.y + area.height * 0.25,
        area.width * 0.5,
        area.height * 0.5,
    );
    other_app.open(COVER, cover, None, None)?;
    other_app.focus(COVER)?;
    pause(300);

    let windows = [
        StackWindow {
            id: COVER,
            pid: other_app.pid(),
            frame: other_app.frame(COVER)?,
        },
        StackWindow {
            id: LEFT,
            pid: context.fixture.pid(),
            frame: context.fixture.frame(LEFT)?,
        },
        StackWindow {
            id: RIGHT,
            pid: context.fixture.pid(),
            frame: context.fixture.frame(RIGHT)?,
        },
    ];
    wait_order(&windows, &[COVER, LEFT, RIGHT])?;

    let (left, cover) = (windows[1].frame, windows[0].frame);
    let showing = Point::new((left.x + cover.x) / 2.0, left.y + TITLE_BAR_GRIP);
    context.begin();
    context.input.pointer_down(showing, Mods::NONE)?;
    pause(POINTER_REST_MS);
    context.input.pointer_up(showing, Mods::NONE)?;
    watch_settled(&windows, &[LEFT, COVER, RIGHT])?;
    Ok(timed(context.elapsed_ms()))
}

/// Watch the window list until it has shown `expected`, front to back, for `SETTLED_MS`.
fn watch_settled(windows: &[StackWindow], expected: &[&'static str]) -> Result<(), String> {
    let started = Instant::now();
    let mut seen: Vec<Vec<&'static str>> = Vec::new();
    let mut settled_since: Option<Instant> = None;
    loop {
        let listed = stack_order(windows)?;
        if seen.last() != Some(&listed) {
            seen.push(listed.clone());
        }
        if listed == expected {
            let since = *settled_since.get_or_insert_with(Instant::now);
            if since.elapsed().as_millis() >= SETTLED_MS {
                return Ok(());
            }
        } else {
            settled_since = None;
        }
        if started.elapsed() > SETTLE_TIMEOUT {
            return Err(format!(
                "the stack never settled as {expected:?}; it went {seen:?}"
            ));
        }
        pause(5);
    }
}
