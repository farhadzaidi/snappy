//! Workspace changes that can't reach every window: apps that don't answer, dialogs, and
//! apps that keep a window from moving. The rest of the windows change, and the user is told.

use snappy_fake::{Answering, PRETEND_TIMEOUT};
use snappy_platform::{PlatformEvent, WindowId};

use crate::support::{
    LEFT_ZONE, RIGHT_ZONE, TERMINAL, TERMINAL_FOURTH, TERMINAL_THIRD, active, edit_terminal_windows,
    edit_window, enable_workspaces, event, frame_of, hidden_in_journal, is_parked, journaled, live_engine,
    parking_spot, scenario, send_to, settle, side_display, status_text, switch_to, two_zoned_windows,
    window_counts, with_a_terminal,
};

#[test]
fn a_stopped_app_costs_a_switch_two_waits_at_most_and_its_windows_stay_where_they_are() {
    scenario(|| async {
        let name = "partial-stopped";
        let engine = live_engine(name, with_a_terminal());
        enable_workspaces(&engine);
        edit_terminal_windows(&engine, |window| window.answering = Answering::Stopped);

        let waited_since = |before: f64| engine.with_platform(|p| p.time) - before;
        let before = engine.with_platform(|p| p.time);
        event(&engine, PlatformEvent::HotKey(switch_to(&engine, 2)));
        engine.idle().await;
        let waited = waited_since(before);
        assert!(
            waited <= 2.0 * PRETEND_TIMEOUT + 1e-9,
            "its tab scan and one read, then never asked again: {waited} s"
        );
        settle(&engine).await;
        let waited = waited_since(before);
        assert!(
            waited <= 4.0 * PRETEND_TIMEOUT + 1e-9,
            "the delayed round asks once more: {waited} s"
        );
        assert_eq!(active(&engine), "workspace-2");
        assert!(
            is_parked(&engine, 1) && is_parked(&engine, 2),
            "the rest switched"
        );
        assert_eq!(
            (frame_of(&engine, 3), frame_of(&engine, 4)),
            (TERMINAL_THIRD, TERMINAL_FOURTH)
        );
        assert_eq!(
            status_text(&engine),
            "An app isn't responding, so 2 windows stayed where they were. Switch again once it responds."
        );
        let mut hidden = hidden_in_journal(name);
        hidden.sort();
        assert_eq!(hidden, [1, 2], "the journal lists exactly the windows hidden");

        engine.with_platform(|p| p.answer(TERMINAL));
        event(&engine, PlatformEvent::HotKey(switch_to(&engine, 2)));
        settle(&engine).await;
        assert!(
            is_parked(&engine, 3) && is_parked(&engine, 4),
            "switching again finishes it"
        );
    });
}

#[test]
fn a_window_with_a_dialog_stays_and_the_rest_switch() {
    scenario(|| async {
        let engine = live_engine("partial-dialog", two_zoned_windows());
        enable_workspaces(&engine);
        edit_window(&engine, 1, |window| window.state.has_sheet = true);
        event(&engine, PlatformEvent::HotKey(switch_to(&engine, 2)));
        settle(&engine).await;
        assert_eq!(active(&engine), "workspace-2");
        assert!(is_parked(&engine, 2));
        assert_eq!(frame_of(&engine, 1), LEFT_ZONE, "it stays where it was");
        assert_eq!(
            status_text(&engine),
            "A window has a dialog open or is full screen, so it stayed where it was. Close the dialog or leave full screen, then switch again."
        );

        edit_window(&engine, 1, |window| window.state.has_sheet = false);
        event(&engine, PlatformEvent::HotKey(switch_to(&engine, 2)));
        settle(&engine).await;
        assert!(
            is_parked(&engine, 1),
            "asking for the active workspace again places it"
        );
    });
}

#[test]
fn a_window_whose_app_keeps_it_from_moving_stays_recorded_where_it_is() {
    scenario(|| async {
        let name = "partial-frozen";
        let engine = live_engine(name, two_zoned_windows());
        enable_workspaces(&engine);
        edit_window(&engine, 2, |window| window.frozen = true);
        event(&engine, PlatformEvent::HotKey(switch_to(&engine, 2)));
        settle(&engine).await;
        assert!(is_parked(&engine, 1));
        assert_eq!(frame_of(&engine, 2), RIGHT_ZONE);
        assert_eq!(
            status_text(&engine),
            "An app kept a window from moving, so it stayed where it was. Switch again to try once more."
        );
        assert_eq!(hidden_in_journal(name), [1]);
    });
}

#[test]
fn a_send_the_app_doesnt_answer_changes_nothing_and_says_so() {
    scenario(|| async {
        let engine = live_engine("partial-send-stopped", with_a_terminal());
        enable_workspaces(&engine);
        engine.with_platform(|p| p.focused = Some(WindowId(3)));
        edit_terminal_windows(&engine, |window| window.answering = Answering::Stopped);
        event(&engine, PlatformEvent::HotKey(send_to(&engine, 2)));
        settle(&engine).await;
        assert_eq!(
            status_text(&engine),
            "The app isn't responding, so the window wasn't sent. Try again once it responds."
        );
        assert_eq!(window_counts(&engine)["workspace-1"], 4);
        assert_eq!(frame_of(&engine, 3), TERMINAL_THIRD);
    });
}

#[test]
fn a_send_whose_hide_is_uncertain_belongs_to_the_target_and_is_finished_later() {
    scenario(|| async {
        let name = "partial-send-lagging";
        let engine = live_engine(name, with_a_terminal());
        enable_workspaces(&engine);
        engine.with_platform(|p| p.focused = Some(WindowId(3)));
        edit_terminal_windows(&engine, |window| window.answering = Answering::Lagging);
        event(&engine, PlatformEvent::HotKey(send_to(&engine, 2)));
        settle(&engine).await;
        assert_eq!(
            frame_of(&engine, 3),
            TERMINAL_THIRD,
            "the app hasn't applied it yet"
        );
        assert_eq!(
            window_counts(&engine)["workspace-2"],
            1,
            "it belongs to workspace 2 already"
        );
        assert!(
            journaled(name)
                .iter()
                .any(|entry| entry["key"]["window"] == "3" && !entry["pendingOrigins"].is_null()),
            "where it may yet be hidden is journaled"
        );

        edit_terminal_windows(&engine, |window| window.answering = Answering::Promptly);
        engine.with_platform(|p| p.answer(TERMINAL));
        event(&engine, PlatformEvent::WindowMoved(WindowId(3)));
        assert!(is_parked(&engine, 3));
        assert_eq!(active(&engine), "workspace-1");
    });
}

#[test]
fn new_displays_with_an_app_that_doesnt_answer_place_the_rest() {
    scenario(|| async {
        let engine = live_engine("partial-displays-stopped", with_a_terminal());
        enable_workspaces(&engine);
        engine.with_platform(|p| p.focused = Some(WindowId(2)));
        event(&engine, PlatformEvent::HotKey(send_to(&engine, 2)));
        settle(&engine).await;
        edit_terminal_windows(&engine, |window| window.answering = Answering::Stopped);

        engine.with_platform(|p| p.displays.push(side_display()));
        event(&engine, PlatformEvent::DisplaysChanged);
        settle(&engine).await;
        settle(&engine).await;
        let spot = parking_spot(&engine, RIGHT_ZONE);
        assert_eq!(frame_of(&engine, 2).origin(), spot, "parked for the new displays");
        assert_eq!(
            status_text(&engine),
            "An app isn't responding, so 2 windows stayed where they were when the displays changed. Switch to Workspace 1 again once it responds.",
            "worded for the display change, after the round that tried them once more"
        );
    });
}
