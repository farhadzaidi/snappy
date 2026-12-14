//! The main display blinking out for a moment, as a KVM switch makes it do, while Snappy
//! places windows for the displays left: macOS moves every coordinate and puts the windows
//! back once the display returns, so nothing Snappy worked out for the displays without it may
//! land afterwards.

use std::collections::BTreeMap;

use snappy_core::geometry::Rect;
use snappy_core::layout::{Spacing, preset, zone_frame};
use snappy_engine::{Engine, LogEvent};
use snappy_fake::{FakePlatform, FakeWindow};
use snappy_platform::{Display, PlatformEvent, WindowId};

use crate::support::{
    FLOATING, active, enable_workspaces, event, focus, frame_of, live_engine, logged, paths_kept,
    saved_windows, scenario, send_to, settle, steps_until, switch_to,
};

/// The external display, main: the menu bar and the origin are on it.
fn external() -> Display {
    Display {
        id: "external".into(),
        name: "External".into(),
        frame: Rect::new(0.0, 0.0, 2560.0, 1440.0),
        work_area: Rect::new(0.0, 25.0, 2560.0, 1415.0),
        scale: 1.0,
    }
}

/// The built-in display, to the external one's left.
fn built_in() -> Display {
    let mut display = FakePlatform::main_display();
    display.frame = Rect::new(-1440.0, 0.0, 1440.0, 900.0);
    display.work_area = Rect::new(-1440.0, 25.0, 1440.0, 875.0);
    display
}

/// The built-in display, to the external one's right, so a window parked at its corner stays
/// parked whichever of the two is main.
fn built_in_on_the_right() -> Display {
    let mut display = built_in();
    display.frame = Rect::new(2560.0, 0.0, 1440.0, 900.0);
    display.work_area = Rect::new(2560.0, 25.0, 1440.0, 875.0);
    display
}

/// Zone `index` of the halves layout on the external display.
fn external_half(index: usize) -> Rect {
    let halves = preset("halves").unwrap();
    zone_frame(halves.zones[index].rect, external().work_area, Spacing::STANDARD)
}

/// Windows 1 and 2 in the external display's halves, window 1 focused.
async fn zoned_on_the_external_display(name: &str) -> Engine<FakePlatform> {
    let mut fake = FakePlatform {
        displays: vec![external(), built_in()],
        ..FakePlatform::default()
    };
    fake.open(2, FakeWindow::new("com.example.browser", 200, external_half(1)));
    fake.open(1, FakeWindow::new("com.example.editor", 100, external_half(0)));
    let engine = live_engine(name, fake);
    engine.force_debug_log();
    enable_workspaces(&engine);
    for window in [2, 1] {
        focus(&engine, window);
    }
    settle(&engine).await;
    engine
}

/// As `zoned_on_the_external_display`, with window 3 sent to workspace 2, parked at the
/// external display's corner.
async fn zoned_and_one_hidden(name: &str) -> Engine<FakePlatform> {
    let engine = zoned_on_the_external_display(name).await;
    engine.with_platform(|p| {
        p.open(3, FakeWindow::new("com.example.terminal", 300, FLOATING));
    });
    focus(&engine, 3);
    event(&engine, PlatformEvent::HotKey(send_to(&engine, 2)));
    settle(&engine).await;
    focus(&engine, 1);
    settle(&engine).await;
    assert_eq!(frame_of(&engine, 3).x, 2559.0);
    engine
}

/// The external display goes, and comes back while Snappy places windows for the built-in
/// display alone, right after it read the last window it visits; then the display change is
/// reported.
async fn blink(engine: &Engine<FakePlatform>, last_visited: u64) {
    engine.with_platform(|p| {
        p.main_display_goes();
        p.display_returns_after_reading = Some(WindowId(last_visited));
    });
    event(engine, PlatformEvent::DisplaysChanged);
    settle(engine).await;
    assert!(
        engine.with_platform(|p| p.away.is_none()),
        "the display came back during the update"
    );
}

/// The display change of the display's return reaches Snappy, and its update runs.
async fn return_reported(engine: &Engine<FakePlatform>) {
    event(engine, PlatformEvent::DisplaysChanged);
    settle(engine).await;
}

/// Each window's home in the membership file, by number.
fn remembered_homes(name: &str) -> BTreeMap<u64, Rect> {
    saved_windows(&paths_kept(name).membership())
        .iter()
        .map(|entry| {
            let window = entry["key"]["window"].as_str().unwrap().parse().unwrap();
            (window, serde_json::from_value(entry["frame"].clone()).unwrap())
        })
        .collect()
}

#[test]
fn a_display_that_returns_during_the_update_leaves_windows_in_their_zones() {
    let name = "blink-zones";
    scenario(|| async {
        let engine = zoned_and_one_hidden(name).await;
        blink(&engine, 3).await;
        assert_eq!(frame_of(&engine, 1), external_half(0));
        assert_eq!(frame_of(&engine, 2), external_half(1));
        let stopped: Vec<bool> = logged(name, LogEvent::DisplaysUpdated)
            .iter()
            .map(|record| record["stopped"].as_bool().unwrap())
            .collect();
        assert_eq!(stopped, [true], "the update stopped once the displays changed");

        return_reported(&engine).await;
        assert_eq!(frame_of(&engine, 1), external_half(0));
        assert_eq!(frame_of(&engine, 2), external_half(1));
        assert_eq!(active(&engine), "workspace-1");

        event(&engine, PlatformEvent::HotKey(switch_to(&engine, 2)));
        settle(&engine).await;
        event(&engine, PlatformEvent::HotKey(switch_to(&engine, 1)));
        settle(&engine).await;
        assert_eq!(frame_of(&engine, 1), external_half(0), "its home is its zone");
        assert_eq!(frame_of(&engine, 2), external_half(1));
    });
}

#[test]
fn hidden_windows_stay_hidden_when_the_main_display_blinks_out() {
    let name = "blink-hidden";
    scenario(|| async {
        let engine = zoned_and_one_hidden(name).await;
        let parked = frame_of(&engine, 3).origin();
        blink(&engine, 3).await;
        assert_eq!(
            frame_of(&engine, 3).origin(),
            parked,
            "put back, and no hide worked out without the display landed on it"
        );

        return_reported(&engine).await;
        assert_eq!(frame_of(&engine, 3).origin(), parked);
        event(&engine, PlatformEvent::HotKey(switch_to(&engine, 2)));
        settle(&engine).await;
        assert_eq!(frame_of(&engine, 3), FLOATING, "it comes back to its home");
    });
}

#[test]
fn the_membership_keeps_zone_frames_across_a_display_blink() {
    let name = "blink-membership";
    scenario(|| async {
        let engine = zoned_on_the_external_display(name).await;
        for workspace in [2, 1] {
            event(&engine, PlatformEvent::HotKey(switch_to(&engine, workspace)));
            settle(&engine).await;
        }
        let zones = BTreeMap::from([(1, external_half(0)), (2, external_half(1))]);
        assert_eq!(remembered_homes(name), zones);

        // The display returns during the update's very last step, a read of a window that
        // stays where it is.
        blink(&engine, 2).await;
        assert_eq!(
            remembered_homes(name),
            zones,
            "what the update saw with the display away isn't saved"
        );
        return_reported(&engine).await;
        assert_eq!(remembered_homes(name), zones);
    });
}

#[test]
fn a_switch_the_display_returns_during_shows_windows_for_the_returned_display() {
    let name = "blink-switch";
    scenario(|| async {
        let mut fake = FakePlatform {
            displays: vec![external(), built_in_on_the_right()],
            ..FakePlatform::default()
        };
        // Past the built-in display's width, so with only the built-in display known it would
        // be shown further left.
        let right_side = Rect::new(1600.0, 200.0, 800.0, 600.0);
        fake.open(1, FakeWindow::new("com.example.editor", 100, right_side));
        let engine = live_engine(name, fake);
        enable_workspaces(&engine);
        focus(&engine, 1);
        event(&engine, PlatformEvent::HotKey(send_to(&engine, 2)));
        settle(&engine).await;
        engine.with_platform(|p| p.main_display_goes());
        event(&engine, PlatformEvent::DisplaysChanged);
        settle(&engine).await;

        // The display returns once the switch has read the window and worked out where to
        // show it, and the change is reported before the window is shown.
        engine.with_platform(|p| p.display_returns_after_reading = Some(WindowId(1)));
        event(&engine, PlatformEvent::HotKey(switch_to(&engine, 2)));
        steps_until(&engine, "the display returned", |engine| {
            engine.with_platform(|p| p.away.is_none())
        })
        .await;
        event(&engine, PlatformEvent::DisplaysChanged);
        settle(&engine).await;
        assert_eq!(active(&engine), "workspace-2");
        assert_eq!(frame_of(&engine, 1), right_side);

        for workspace in [1, 2] {
            event(&engine, PlatformEvent::HotKey(switch_to(&engine, workspace)));
            settle(&engine).await;
        }
        assert_eq!(frame_of(&engine, 1), right_side, "its home is where it was");
    });
}

#[test]
fn a_window_put_back_while_the_returning_display_settles_is_left_to_the_display_update() {
    let name = "blink-settling";
    scenario(|| async {
        let engine = zoned_on_the_external_display(name).await;
        // Past the built-in display's width, so with only the built-in display known it would
        // look hidden.
        let right_side = Rect::new(1600.0, 200.0, 800.0, 600.0);
        engine.with_platform(|p| p.open(3, FakeWindow::new("com.example.terminal", 300, right_side)));
        focus(&engine, 3);
        settle(&engine).await;
        // Hides were sent to every window, so a move of any of them is checked for a late one.
        for workspace in [2, 1] {
            event(&engine, PlatformEvent::HotKey(switch_to(&engine, workspace)));
            settle(&engine).await;
        }
        assert_eq!(frame_of(&engine, 3), right_side);

        engine.with_platform(|p| p.main_display_goes());
        event(&engine, PlatformEvent::DisplaysChanged);
        settle(&engine).await;
        engine.with_platform(|p| p.main_display_returns());
        assert_eq!(frame_of(&engine, 3), right_side, "the system put it back");
        event(&engine, PlatformEvent::DisplaysChanged);
        event(&engine, PlatformEvent::WindowMoved(WindowId(3)));
        assert_eq!(frame_of(&engine, 3), right_side);

        settle(&engine).await;
        assert_eq!(frame_of(&engine, 3), right_side);
        assert_eq!(frame_of(&engine, 1), external_half(0));
    });
}
