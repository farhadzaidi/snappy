//! Hides whose outcome isn't known yet: an app may apply a queued hide long after it was
//! sent. Every spot a hide went to stays journaled until the hide is known to have landed,
//! so a window is never hidden somewhere a restart can't bring it back from.

use std::time::Duration;

use snappy_core::geometry::{Point, Rect};
use snappy_core::keys::Mods;
use snappy_engine::{CATCH_UP_DELAY_SECONDS, DISPLAY_SETTLE, Engine, LogEvent};
use snappy_fake::{Answering, FakePlatform, FakeWindow};
use snappy_ipc::Command;
use snappy_platform::{PlatformEvent, WindowId};

use crate::support::{
    LEFT_ZONE, RIGHT_ZONE, active, command, edit_window, enable_workspaces, event, focus, frame_of, frozen,
    hidden_in_journal, hotkey_id, is_parked, journaled, live_engine, logged, on_parking_desktop,
    parking_on_a_desktop, paths_kept, press, relaunched, scenario, send_to, settle, side_display, snappy,
    steps_until, stopped_for_restart, switch_to, two_zoned_windows, writes_to,
};

const EDITOR: u32 = 100;
/// Half the wait before a delayed round.
const HALF_THE_DELAY: Duration = Duration::from_millis((CATCH_UP_DELAY_SECONDS * 500.0) as u64);

/// Drag window 1 `by` points to the right from `at`, as the system moves it under the
/// pointer and reports it. Returns where the pointer is then.
fn drag_by(engine: &Engine<FakePlatform>, at: Point, by: f64) -> Point {
    let to = Point::new(at.x + by, at.y);
    edit_window(engine, 1, |window| {
        let origin = window.frame.origin();
        window.frame = window.frame.with_origin(Point::new(origin.x + by, origin.y));
    });
    event(
        engine,
        PlatformEvent::PointerDragged {
            at: to,
            mods: Mods::NONE,
        },
    );
    event(engine, PlatformEvent::WindowMoved(WindowId(1)));
    to
}

/// The editor answers at last: the hide it was sent lands, and it answers at once from then
/// on.
fn late_hide_lands(engine: &Engine<FakePlatform>) {
    engine.with_platform(|p| p.answer(EDITOR));
    edit_window(engine, 1, |window| window.answering = Answering::Promptly);
}

/// How many times Snappy read window `id`'s state.
fn state_reads(engine: &Engine<FakePlatform>, id: u64) -> usize {
    engine.with_platform(|p| p.state_reads.iter().filter(|read| **read == WindowId(id)).count())
}

/// The pending spots the journal keeps for window `id`.
fn pending_spots(name: &str, id: u64) -> usize {
    journaled(name)
        .iter()
        .find(|entry| entry["key"]["window"] == id.to_string().as_str())
        .and_then(|entry| entry["pendingOrigins"].as_array().map(Vec::len))
        .unwrap_or(0)
}

/// Workspaces on with the editor, window 1, lagging: its app takes moves and applies them
/// only when it answers. A switch to workspace 2 has sent it a hide it hasn't applied.
async fn hide_queued(name: &str, fake: FakePlatform) -> Engine<FakePlatform> {
    let engine = live_engine(name, fake);
    enable_workspaces(&engine);
    edit_window(&engine, 1, |window| window.answering = Answering::Lagging);
    event(&engine, PlatformEvent::HotKey(switch_to(&engine, 2)));
    settle(&engine).await;
    assert_eq!(frame_of(&engine, 1), LEFT_ZONE, "not applied yet");
    assert_eq!(pending_spots(name, 1), 1, "where it may yet go is journaled");
    engine
}

#[test]
fn a_hide_that_lands_after_the_app_answers_is_still_journaled_and_brought_back() {
    scenario(|| async {
        let name = "pending-late";
        let engine = hide_queued(name, two_zoned_windows()).await;
        late_hide_lands(&engine);
        assert!(is_parked(&engine, 1), "the hide landed late");

        event(&engine, PlatformEvent::QuitRequested);
        assert_eq!(
            frame_of(&engine, 1),
            LEFT_ZONE,
            "quitting found it hidden and brought it back"
        );
        assert!(hidden_in_journal(name).is_empty());
    });
}

#[test]
fn a_restart_while_a_hide_is_queued_keeps_its_entry_and_gives_the_window_its_spots() {
    scenario(|| async {
        let name = "pending-restart";
        let engine = hide_queued(name, two_zoned_windows()).await;
        let platform = stopped_for_restart(&engine);

        let engine = relaunched(name, platform);
        assert_eq!(
            pending_spots(name, 1),
            1,
            "kept, though the window is in plain view"
        );
        late_hide_lands(&engine);
        assert!(is_parked(&engine, 1));
        // It joined the workspace showing, as any window seen in view at launch does, and the
        // late hide is caught as soon as it's seen.
        event(&engine, PlatformEvent::WindowMoved(WindowId(1)));
        engine.idle().await;
        assert_eq!(frame_of(&engine, 1), LEFT_ZONE);
    });
}

#[test]
fn a_hide_that_lands_late_on_a_window_of_the_active_workspace_is_shown_again() {
    scenario(|| async {
        let name = "pending-active";
        let engine = hide_queued(name, two_zoned_windows()).await;
        event(&engine, PlatformEvent::HotKey(switch_to(&engine, 1)));
        settle(&engine).await;
        assert_eq!(active(&engine), "workspace-1");
        late_hide_lands(&engine);
        assert!(is_parked(&engine, 1));
        event(&engine, PlatformEvent::WindowMoved(WindowId(1)));
        engine.idle().await;
        assert_eq!(frame_of(&engine, 1), LEFT_ZONE);
    });
}

#[test]
fn a_hide_that_lands_late_during_the_switch_back_is_shown_again() {
    scenario(|| async {
        let name = "pending-during-switch";
        let engine = hide_queued(name, two_zoned_windows()).await;
        event(&engine, PlatformEvent::HotKey(switch_to(&engine, 1)));
        steps_until(&engine, "the switch showed window 2", |engine| {
            frame_of(engine, 2) == RIGHT_ZONE
        })
        .await;
        late_hide_lands(&engine);
        assert!(is_parked(&engine, 1));
        event(&engine, PlatformEvent::WindowMoved(WindowId(1)));
        settle(&engine).await;
        assert_eq!(active(&engine), "workspace-1");
        assert_eq!(frame_of(&engine, 1), LEFT_ZONE);
    });
}

#[test]
fn a_late_desktop_hide_on_a_window_of_the_active_workspace_is_shown_again() {
    scenario(|| async {
        let name = "pending-desktop";
        let engine = hide_queued(name, parking_on_a_desktop(two_zoned_windows())).await;
        event(&engine, PlatformEvent::HotKey(switch_to(&engine, 1)));
        settle(&engine).await;
        late_hide_lands(&engine);
        assert!(on_parking_desktop(&engine, 1));
        assert_eq!(
            frame_of(&engine, 1),
            LEFT_ZONE,
            "desktop parking leaves the frame alone"
        );
        event(&engine, PlatformEvent::WindowMoved(WindowId(1)));
        engine.idle().await;
        assert!(!on_parking_desktop(&engine, 1));
    });
}

#[test]
fn a_late_desktop_hide_landing_between_the_reads_of_a_visit_is_caught() {
    scenario(|| async {
        let name = "pending-between-reads";
        let engine = hide_queued(name, parking_on_a_desktop(two_zoned_windows())).await;
        event(&engine, PlatformEvent::HotKey(switch_to(&engine, 1)));
        settle(&engine).await;
        let reads = state_reads(&engine, 1);
        engine.with_platform(|p| p.displays.push(side_display()));
        event(&engine, PlatformEvent::DisplaysChanged);
        tokio::time::sleep(DISPLAY_SETTLE).await;
        steps_until(&engine, "the display update read window 1's state", |engine| {
            state_reads(engine, 1) > reads
        })
        .await;
        late_hide_lands(&engine);
        assert!(on_parking_desktop(&engine, 1), "landed after its state was read");
        event(&engine, PlatformEvent::WindowMoved(WindowId(1)));
        settle(&engine).await;
        assert!(!on_parking_desktop(&engine, 1));
    });
}

#[test]
fn a_hide_that_lands_late_during_the_last_round_is_shown_again() {
    scenario(|| async {
        let name = "pending-during-last-round";
        let engine = hide_queued(name, two_zoned_windows()).await;
        // Neither app answers the switch back, and window 1 is reported moved while it runs, so
        // a delayed round comes for both windows, and none comes after it.
        for id in [1, 2] {
            edit_window(&engine, id, |window| window.answering = Answering::Stopped);
        }
        let reads = state_reads(&engine, 2);
        event(&engine, PlatformEvent::HotKey(switch_to(&engine, 1)));
        steps_until(&engine, "the switch back asked about window 2", |engine| {
            state_reads(engine, 2) > reads
        })
        .await;
        event(&engine, PlatformEvent::WindowMoved(WindowId(1)));
        tokio::time::sleep(HALF_THE_DELAY).await;
        assert_eq!(active(&engine), "workspace-1");
        for id in [1, 2] {
            edit_window(&engine, id, |window| window.answering = Answering::Promptly);
        }
        let reads = state_reads(&engine, 2);
        tokio::time::sleep(HALF_THE_DELAY).await;
        steps_until(
            &engine,
            "the delayed round visited window 1 and began on window 2",
            |engine| state_reads(engine, 2) > reads,
        )
        .await;
        late_hide_lands(&engine);
        assert!(is_parked(&engine, 1));
        event(&engine, PlatformEvent::WindowMoved(WindowId(1)));
        settle(&engine).await;
        assert_eq!(frame_of(&engine, 1), LEFT_ZONE);
    });
}

#[test]
fn a_window_dragged_during_the_last_round_isnt_hidden_under_the_hand() {
    scenario(|| async {
        let name = "pending-dragged-last-round";
        let mut fake = two_zoned_windows();
        fake.open(
            3,
            FakeWindow::new("com.example.terminal", 300, Rect::new(300.0, 300.0, 400.0, 300.0)),
        );
        let engine = live_engine(name, fake);
        enable_workspaces(&engine);
        for id in [3, 1] {
            focus(&engine, id);
        }
        event(&engine, PlatformEvent::HotKey(send_to(&engine, 2)));
        settle(&engine).await;
        assert!(is_parked(&engine, 1));
        // Its app shows it again, and the user takes hold of it.
        edit_window(&engine, 1, |window| window.frame = LEFT_ZONE);
        let grip = Point::new(LEFT_ZONE.x + 100.0, LEFT_ZONE.y + 10.0);
        press(&engine, grip, Mods::NONE);

        // The browser doesn't answer the switch, so a delayed round comes, the last. The user
        // drags the window while each runs.
        edit_window(&engine, 2, |window| window.answering = Answering::Stopped);
        let reads = state_reads(&engine, 3);
        event(&engine, PlatformEvent::HotKey(switch_to(&engine, 3)));
        steps_until(&engine, "the switch began on window 3", |engine| {
            state_reads(engine, 3) > reads
        })
        .await;
        let dragged = drag_by(&engine, grip, 40.0);
        tokio::time::sleep(HALF_THE_DELAY).await;
        assert_eq!(active(&engine), "workspace-3");
        edit_window(&engine, 2, |window| window.answering = Answering::Promptly);
        let reads = state_reads(&engine, 2);
        tokio::time::sleep(HALF_THE_DELAY).await;
        steps_until(&engine, "the delayed round began on window 2", |engine| {
            state_reads(engine, 2) > reads
        })
        .await;
        drag_by(&engine, dragged, 40.0);
        settle(&engine).await;
        assert!(is_parked(&engine, 2) && is_parked(&engine, 3));
        assert_eq!(
            frame_of(&engine, 1).origin(),
            Point::new(LEFT_ZONE.x + 80.0, LEFT_ZONE.y),
            "still under the hand"
        );
    });
}

#[test]
fn a_late_hide_that_cant_be_checked_when_it_lands_is_shown_by_switching_there_again() {
    scenario(|| async {
        let name = "pending-unchecked";
        let engine = hide_queued(name, two_zoned_windows()).await;
        event(&engine, PlatformEvent::HotKey(switch_to(&engine, 1)));
        settle(&engine).await;
        engine.with_platform(|p| p.answer(EDITOR));
        edit_window(&engine, 1, |window| window.answering = Answering::Stopped);
        event(&engine, PlatformEvent::WindowMoved(WindowId(1)));
        assert!(
            is_parked(&engine, 1),
            "its app didn't answer when asked where it was"
        );

        edit_window(&engine, 1, |window| window.answering = Answering::Promptly);
        event(&engine, PlatformEvent::HotKey(switch_to(&engine, 1)));
        settle(&engine).await;
        assert_eq!(frame_of(&engine, 1), LEFT_ZONE);
    });
}

#[test]
fn the_engine_tells_core_which_windows_share_a_hidden_windows_process() {
    scenario(|| async {
        let name = "pending-process";
        let mut fake = two_zoned_windows();
        fake.open(
            3,
            FakeWindow::new(
                "com.example.editor",
                EDITOR,
                Rect::new(300.0, 200.0, 400.0, 300.0),
            ),
        );
        let engine = live_engine(name, fake);
        enable_workspaces(&engine);
        engine.with_platform(|p| p.focused = Some(WindowId(1)));
        event(&engine, PlatformEvent::HotKey(send_to(&engine, 2)));
        settle(&engine).await;
        assert!(is_parked(&engine, 1));
        // Core keeps a hide's spot for the windows it's told share the process: window 3
        // does, and window 2, another app's, doesn't.
        assert_eq!(pending_spots(name, 3), 1);
        assert_eq!(pending_spots(name, 2), 0, "another app's window");
    });
}

#[test]
fn a_minimized_window_is_recorded_hidden_without_moving_and_stays_journaled_until_it_shows() {
    scenario(|| async {
        let name = "pending-minimized";
        let engine = live_engine(name, two_zoned_windows());
        enable_workspaces(&engine);
        edit_window(&engine, 1, |window| window.state.minimized = true);
        event(&engine, PlatformEvent::HotKey(switch_to(&engine, 2)));
        settle(&engine).await;
        assert_eq!(writes_to(&engine, 1), 0);
        assert!(hidden_in_journal(name).contains(&1));

        event(&engine, PlatformEvent::HotKey(switch_to(&engine, 1)));
        settle(&engine).await;
        assert!(
            hidden_in_journal(name).contains(&1),
            "still minimized, so still journaled"
        );
        edit_window(&engine, 1, |window| window.state.minimized = false);
        event(&engine, PlatformEvent::WindowMoved(WindowId(1)));
        engine.idle().await;
        assert!(
            !hidden_in_journal(name).contains(&1),
            "seen shown once un-minimized"
        );
        assert_eq!(writes_to(&engine, 1), 0, "it was home all along");
    });
}

#[test]
fn quitting_brings_back_a_minimized_hidden_window() {
    scenario(|| async {
        let name = "pending-minimized-quit";
        let engine = live_engine(name, parking_on_a_desktop(two_zoned_windows()));
        enable_workspaces(&engine);
        edit_window(&engine, 1, |window| window.state.minimized = true);
        event(&engine, PlatformEvent::HotKey(switch_to(&engine, 2)));
        settle(&engine).await;
        event(&engine, PlatformEvent::QuitRequested);
        assert!(hidden_in_journal(name).is_empty());
        assert_eq!(frame_of(&engine, 1), LEFT_ZONE);
    });
}

#[test]
fn turning_workspaces_off_waits_for_a_window_a_queued_hide_may_still_hide() {
    scenario(|| async {
        let name = "pending-off";
        let engine = hide_queued(name, two_zoned_windows()).await;
        edit_window(&engine, 1, |window| window.answering = Answering::Stopped);
        command(&engine, Command::SetWorkspacesEnabled { enabled: false });
        assert!(
            engine.settings().workspaces.enabled,
            "its app didn't answer, so it may yet be hidden"
        );

        late_hide_lands(&engine);
        assert!(is_parked(&engine, 1));
        command(&engine, Command::SetWorkspacesEnabled { enabled: false });
        assert!(!engine.settings().workspaces.enabled);
        assert_eq!(frame_of(&engine, 1), LEFT_ZONE, "brought back");
    });
}

#[test]
fn a_launch_with_workspaces_off_brings_back_a_window_a_late_hide_put_away() {
    scenario(|| async {
        let name = "pending-launch-off";
        let engine = hide_queued(name, two_zoned_windows()).await;
        edit_window(&engine, 1, |window| window.answering = Answering::Stopped);
        event(&engine, PlatformEvent::QuitRequested);
        let mut platform = engine.with_platform(|p| p.clone());
        platform.answer(EDITOR);
        platform.writes.clear();
        assert!(
            platform.frame_of(WindowId(1)).x >= 1439.0,
            "the hide landed after quitting"
        );

        let file = paths_kept(name).settings;
        let mut settings: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        settings["workspaces"]["enabled"] = false.into();
        std::fs::write(&file, settings.to_string()).unwrap();
        let engine = relaunched(name, platform);
        assert_eq!(frame_of(&engine, 1), LEFT_ZONE);
    });
}

#[test]
fn a_window_a_late_hide_put_away_is_shown_after_the_move_in_flight_without_cancelling_it() {
    scenario(|| async {
        let name = "pending-after-snap";
        let engine = hide_queued(name, two_zoned_windows()).await;
        engine.force_debug_log();
        event(&engine, PlatformEvent::HotKey(switch_to(&engine, 1)));
        settle(&engine).await;
        late_hide_lands(&engine);
        assert!(is_parked(&engine, 1));

        // A snap the app is slow to follow is in flight when the late hide is reported.
        engine.with_platform(|p| p.focused = Some(WindowId(2)));
        frozen(&engine, 2, true);
        event(
            &engine,
            PlatformEvent::HotKey(hotkey_id(&engine, &snappy("Digit1"))),
        );
        event(&engine, PlatformEvent::WindowMoved(WindowId(1)));
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(is_parked(&engine, 1), "every move waits its turn in the queue");

        frozen(&engine, 2, false);
        settle(&engine).await;
        assert_eq!(frame_of(&engine, 1), LEFT_ZONE);
        let snaps = logged(name, LogEvent::Snap);
        assert_eq!(snaps.len(), 1);
        assert_ne!(
            snaps[0]["outcome"], "interruptedByNewInteraction",
            "the snap wasn't cancelled"
        );
    });
}
