//! Workspace changes in passes of about a second each: a slow app's windows are placed by
//! later passes after the change reports, and what a change leaves gets one more round a
//! moment later.

use std::time::Duration;

use snappy_core::workspace::STILL_MOVING;
use snappy_engine::{CATCH_UP_DELAY_SECONDS, DISPLAY_SETTLE, LogEvent, SWITCH_BUDGET_SECONDS};
use snappy_platform::{PlatformEvent, WindowId};

use crate::support::{
    FLOATING, RIGHT_ZONE, active, edit_terminal_windows, edit_window, enable_workspaces, event, focused,
    frame_of, frozen, hotkey_id, is_parked, live_engine, logged, parking_spot, scenario, send_to, settle,
    side_display, snappy, status_text, steps_until, switch_to, two_zoned_windows, with_a_terminal,
    with_window,
};
#[test]
fn a_slow_app_finishes_in_passes_after_the_switch_reports() {
    scenario(|| async {
        let engine = live_engine("partial-slow", with_a_terminal());
        enable_workspaces(&engine);
        // Each call takes a third of a pass, so the Terminal's windows take several.
        edit_terminal_windows(&engine, |window| {
            window.answer_delay = SWITCH_BUDGET_SECONDS / 3.0
        });
        event(&engine, PlatformEvent::HotKey(switch_to(&engine, 2)));
        steps_until(&engine, "the switch reported", |engine| {
            status_text(engine) == STILL_MOVING
        })
        .await;
        assert_eq!(active(&engine), "workspace-2");
        assert!(
            !(is_parked(&engine, 3) && is_parked(&engine, 4)),
            "a Terminal window is still to move"
        );

        settle(&engine).await;
        assert!((1..=4).all(|id| is_parked(&engine, id)), "later passes moved it");
        assert_ne!(
            status_text(&engine),
            STILL_MOVING,
            "the quiet status is taken back"
        );
        let timing = engine.switch_timings().pop().unwrap();
        assert!(timing.passes > 1 && timing.left == 0, "{timing:?}");
    });
}

#[test]
fn a_window_whose_reads_take_longer_than_a_pass_still_moves() {
    scenario(|| async {
        let engine = live_engine("partial-long-reads", with_window(FLOATING));
        enable_workspaces(&engine);
        // Its two reads alone outlast a pass.
        edit_window(&engine, 1, |window| {
            window.answer_delay = 0.6 * SWITCH_BUDGET_SECONDS
        });
        event(&engine, PlatformEvent::HotKey(switch_to(&engine, 2)));
        settle(&engine).await;
        assert!(is_parked(&engine, 1));
        assert_eq!(engine.switch_timings().pop().unwrap().passes, 1);
    });
}

#[test]
fn focus_after_a_switch_stops_looking_at_the_deadline() {
    scenario(|| async {
        let engine = live_engine("partial-focus-deadline", two_zoned_windows());
        enable_workspaces(&engine);
        engine.with_platform(|p| p.focused = Some(WindowId(2)));
        event(&engine, PlatformEvent::HotKey(send_to(&engine, 2)));
        settle(&engine).await;
        // Hiding the editor alone takes longer than the time a switch has to report.
        edit_window(&engine, 1, |window| {
            window.answer_delay = 0.55 * SWITCH_BUDGET_SECONDS
        });
        let activations = engine.with_platform(|p| p.self_activations);
        event(&engine, PlatformEvent::HotKey(switch_to(&engine, 2)));
        settle(&engine).await;
        assert!(is_parked(&engine, 1) && !is_parked(&engine, 2));
        assert_ne!(
            focused(&engine),
            Some(WindowId(2)),
            "too late to look for a window to focus"
        );
        assert_eq!(engine.with_platform(|p| p.self_activations), activations + 1);
    });
}

#[test]
fn a_display_update_whose_display_reads_outlast_a_pass_still_places_windows() {
    scenario(|| async {
        let name = "partial-slow-displays";
        let engine = live_engine(name, two_zoned_windows());
        engine.force_debug_log();
        enable_workspaces(&engine);
        engine.with_platform(|p| p.focused = Some(WindowId(2)));
        event(&engine, PlatformEvent::HotKey(send_to(&engine, 2)));
        settle(&engine).await;

        engine.with_platform(|p| {
            p.display_read_delay = 1.1 * SWITCH_BUDGET_SECONDS;
            p.displays.push(side_display());
        });
        event(&engine, PlatformEvent::DisplaysChanged);
        tokio::time::sleep(DISPLAY_SETTLE).await;
        steps_until(&engine, "the display update finished", |_| {
            !logged(name, LogEvent::DisplaysUpdated).is_empty()
        })
        .await;
        let spot = parking_spot(&engine, RIGHT_ZONE);
        assert_eq!(frame_of(&engine, 2).origin(), spot, "parked for the new displays");
    });
}

#[test]
fn the_delayed_round_waits_for_a_newer_operation_instead_of_cancelling_it() {
    scenario(|| async {
        let name = "partial-delayed-round";
        let engine = live_engine(name, two_zoned_windows());
        engine.force_debug_log();
        enable_workspaces(&engine);
        engine.with_platform(|p| p.focused = Some(WindowId(2)));
        event(&engine, PlatformEvent::HotKey(send_to(&engine, 2)));
        settle(&engine).await;
        let sheet = |shown: bool| {
            edit_window(&engine, 1, |window| window.state.has_sheet = shown);
        };
        sheet(true);
        event(&engine, PlatformEvent::HotKey(switch_to(&engine, 2)));
        engine.idle().await;
        sheet(false);
        assert!(!is_parked(&engine, 1), "left for the delayed round");

        // A snap the app is slow to follow, still running when the delayed round is due.
        tokio::time::sleep(Duration::from_secs_f64(CATCH_UP_DELAY_SECONDS) - Duration::from_millis(100))
            .await;
        engine.with_platform(|p| p.focused = Some(WindowId(2)));
        frozen(&engine, 2, true);
        event(
            &engine,
            PlatformEvent::HotKey(hotkey_id(&engine, &snappy("Digit1"))),
        );
        tokio::time::sleep(Duration::from_millis(200)).await;
        frozen(&engine, 2, false);
        settle(&engine).await;
        assert!(
            is_parked(&engine, 1),
            "the delayed round ran once the snap was done"
        );
        let snaps = logged(name, LogEvent::Snap);
        assert_eq!(snaps.len(), 1);
        assert_ne!(
            snaps[0]["outcome"], "interruptedByNewInteraction",
            "the snap wasn't cancelled"
        );
    });
}
