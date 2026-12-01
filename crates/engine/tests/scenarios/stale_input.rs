//! Input that waited too long while Snappy was busy: presses are dropped instead of replayed
//! as a burst, and what a dropped press would have ended still ends.

use snappy_core::geometry::Point;
use snappy_core::keys::Mods;
use snappy_engine::LogEvent;
use snappy_platform::{PlatformEvent, WindowId};

use crate::support::{
    FLOATING, LEFT_ZONE, TOO_LONG, active, edit_window, enable_workspaces, event, event_that_waited,
    frame_of, live_engine, logged, press, scenario, settle, shift, status_text, switch_to, with_window,
};

const SKIPPED: &str = "Snappy was busy, so it skipped a shortcut. Press it again.";

/// Where a drag of the floating window grabs it, and where it lets go over the left zone.
const GRIP: Point = Point::new(500.0, 215.0);
const OVER_LEFT_ZONE: Point = Point::new(200.0, 300.0);

/// Press the floating window's title bar and drag it over the left zone, holding Shift.
fn drag_over_the_left_zone(engine: &snappy_engine::Engine<snappy_fake::FakePlatform>) {
    press(engine, GRIP, shift());
    let moved = FLOATING.with_origin(Point::new(OVER_LEFT_ZONE.x - 200.0, OVER_LEFT_ZONE.y - 15.0));
    edit_window(engine, 1, |window| window.frame = moved);
    event(
        engine,
        PlatformEvent::PointerDragged {
            at: OVER_LEFT_ZONE,
            mods: shift(),
        },
    );
}

#[test]
fn workspace_shortcuts_that_waited_too_long_are_dropped_and_said_once_a_stall() {
    scenario(|| async {
        let name = "stale-switches";
        let engine = live_engine(name, with_window(FLOATING));
        engine.force_debug_log();
        enable_workspaces(&engine);
        for number in [2, 3] {
            event_that_waited(
                &engine,
                PlatformEvent::HotKey(switch_to(&engine, number)),
                TOO_LONG,
            );
        }
        settle(&engine).await;
        assert_eq!(active(&engine), "workspace-1", "nothing replayed");
        assert_eq!(status_text(&engine), SKIPPED);
        let dropped = logged(name, LogEvent::InputDropped);
        assert_eq!(dropped.len(), 2);
        assert!(dropped.iter().all(|record| record["kind"] == "shortcut"
            && record["action"] == "switchWorkspace"
            && record["waitedMs"].as_f64().unwrap() >= TOO_LONG.as_secs_f64() * 1000.0));
        let skipped_said = |name: &str| {
            logged(name, LogEvent::Status)
                .iter()
                .filter(|record| record["message"] == SKIPPED)
                .count()
        };
        assert_eq!(skipped_said(name), 1, "once for the stall");

        event(&engine, PlatformEvent::HotKey(switch_to(&engine, 2)));
        settle(&engine).await;
        assert_eq!(active(&engine), "workspace-2", "a press in time is acted on");
        event_that_waited(&engine, PlatformEvent::HotKey(switch_to(&engine, 3)), TOO_LONG);
        assert_eq!(skipped_said(name), 2, "a new stall is said again");
    });
}

#[test]
fn a_late_release_is_still_handled() {
    scenario(|| async {
        let engine = live_engine("stale-release", with_window(FLOATING));
        drag_over_the_left_zone(&engine);
        event_that_waited(
            &engine,
            PlatformEvent::PointerUp {
                at: OVER_LEFT_ZONE,
                mods: shift(),
            },
            TOO_LONG,
        );
        settle(&engine).await;
        assert_eq!(frame_of(&engine, 1), LEFT_ZONE, "the drop snapped");
    });
}

#[test]
fn a_dropped_press_ends_the_drag_before_it() {
    scenario(|| async {
        let name = "stale-press-ends-drag";
        let engine = live_engine(name, with_window(FLOATING));
        engine.force_debug_log();
        drag_over_the_left_zone(&engine);
        let dragged = engine.with_platform(|p| p.frame_of(WindowId(1)));
        // The release went unheard, and the next press waited too long.
        event_that_waited(
            &engine,
            PlatformEvent::PointerDown {
                at: GRIP,
                mods: Mods::NONE,
                window: None,
                frame: None,
            },
            TOO_LONG,
        );
        event(
            &engine,
            PlatformEvent::PointerUp {
                at: OVER_LEFT_ZONE,
                mods: shift(),
            },
        );
        settle(&engine).await;
        assert_eq!(frame_of(&engine, 1), dragged, "the old drag didn't drop");
        assert_eq!(logged(name, LogEvent::InputDropped)[0]["kind"], "pointerDown");
    });
}
