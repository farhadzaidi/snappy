//! Displays that change while a workspace change runs or waits: the change holds while they
//! settle, then finishes for the new displays, and the display update waits for it rather
//! than cancel it.

use snappy_core::geometry::Rect;
use snappy_core::keys::{KeyChord, Modifier};
use snappy_engine::SWITCH_BUDGET_SECONDS;
use snappy_platform::{PlatformEvent, WindowId};

use crate::support::{
    LEFT_ZONE, active, default_workspaces, drag_window_three, edit_window, enable_workspaces, event, focus,
    four_windows, four_windows_home, frame_of, halfway_scenario, hotkey_id, is_parked, live_engine,
    parking_spot, press_default, scenario, send_to, settle, side_display, side_display_update_started,
    snappy, steps_until, switch_to, two_zoned_windows, window_counts, with_window,
};
#[test]
fn a_window_dragged_while_displays_change_during_a_switch_isnt_hidden_under_the_hand() {
    scenario(|| async {
        let engine = live_engine("drag-through-displays", four_windows());
        enable_workspaces(&engine);
        drag_window_three(&engine);
        event(&engine, PlatformEvent::HotKey(switch_to(&engine, 2)));
        steps_until(&engine, "the first window hidden", |engine| is_parked(engine, 1)).await;
        engine.with_platform(|p| p.displays.push(side_display()));
        event(&engine, PlatformEvent::DisplaysChanged);
        settle(&engine).await;
        assert_eq!(active(&engine), "workspace-2");
        assert!([1, 2, 4].iter().all(|id| is_parked(&engine, *id)));
        assert!(
            !is_parked(&engine, 3),
            "the window being dragged stays with the pointer"
        );
    });
}

#[test]
fn new_displays_during_a_switch_finish_it_for_the_new_displays() {
    halfway_scenario("displays-during-switch", |engine| async move {
        engine.with_platform(|p| p.displays.push(side_display()));
        event(&engine, PlatformEvent::DisplaysChanged);
        settle(&engine).await;
        assert_eq!(active(&engine), "workspace-2");
        for id in 1..=4 {
            assert_eq!(
                frame_of(&engine, id).origin(),
                parking_spot(&engine, four_windows_home(id))
            );
        }
    });
}

#[test]
fn new_displays_before_a_switch_takes_effect_dont_drop_it() {
    scenario(|| async {
        let engine = live_engine("displays-before-commit", four_windows());
        enable_workspaces(&engine);
        // Every call to an app shows on the platform clock.
        for id in 1..=4 {
            edit_window(&engine, id, |window| window.answer_delay = 0.001);
        }
        let before = engine.with_platform(|p| p.time);
        event(&engine, PlatformEvent::HotKey(switch_to(&engine, 2)));
        steps_until(&engine, "the switch asked an app something", |engine| {
            engine.with_platform(|p| p.time) > before
        })
        .await;
        assert_eq!(active(&engine), "workspace-1", "the switch hasn't taken effect");
        engine.with_platform(|p| p.displays.push(side_display()));
        event(&engine, PlatformEvent::DisplaysChanged);
        settle(&engine).await;
        assert_eq!(active(&engine), "workspace-2");
        for id in 1..=4 {
            assert_eq!(
                frame_of(&engine, id).origin(),
                parking_spot(&engine, four_windows_home(id))
            );
        }
    });
}

#[test]
fn a_switch_held_up_while_displays_settle_still_focuses_a_window_once_it_ends() {
    scenario(|| async {
        let engine = live_engine("focus-after-displays", four_windows());
        enable_workspaces(&engine);
        engine.with_platform(|p| p.focused = Some(WindowId(4)));
        event(&engine, PlatformEvent::HotKey(send_to(&engine, 2)));
        settle(&engine).await;
        event(&engine, PlatformEvent::HotKey(switch_to(&engine, 2)));
        steps_until(&engine, "window 4 shown", |engine| !is_parked(engine, 4)).await;
        engine.with_platform(|p| p.displays.push(side_display()));
        event(&engine, PlatformEvent::DisplaysChanged);
        tokio::task::yield_now().await;
        // The displays take longer to settle than the switch has to focus a window.
        engine.with_platform(|p| p.time += 3.0 * SWITCH_BUDGET_SECONDS);
        settle(&engine).await;
        assert_eq!(engine.with_platform(|p| p.focused), Some(WindowId(4)));
        assert_eq!(engine.with_platform(|p| p.self_activations), 0);
    });
}

#[test]
fn new_displays_interrupted_by_a_switch_are_finished_by_it() {
    scenario(|| async {
        let engine = live_engine("switch-during-displays", four_windows());
        enable_workspaces(&engine);
        engine.with_platform(|p| p.focused = Some(WindowId(4)));
        event(&engine, PlatformEvent::HotKey(send_to(&engine, 2)));
        settle(&engine).await;
        assert!(is_parked(&engine, 4));

        side_display_update_started(&engine).await;
        event(&engine, PlatformEvent::HotKey(switch_to(&engine, 3)));
        settle(&engine).await;
        assert_eq!(active(&engine), "workspace-3");
        for id in 1..=4 {
            assert_eq!(
                frame_of(&engine, id).origin(),
                parking_spot(&engine, four_windows_home(id)),
                "window {id} is parked for the new displays"
            );
        }
    });
}

#[test]
fn send_and_switch_still_follows_the_window_when_the_displays_change_during_the_send() {
    scenario(|| async {
        let engine = live_engine("send-and-switch-displays", two_zoned_windows());
        enable_workspaces(&engine);
        let chord = KeyChord::new("Digit2", [Modifier::Ctrl, Modifier::Alt]);
        event(&engine, PlatformEvent::HotKey(hotkey_id(&engine, &chord)));
        steps_until(&engine, "the send hid window 1", |engine| is_parked(engine, 1)).await;
        // Parking a window can add a desktop, and with it new work areas.
        event(&engine, PlatformEvent::DisplaysChanged);
        settle(&engine).await;
        assert_eq!(engine.settings().workspaces.active_id, "workspace-2");
        assert_eq!(frame_of(&engine, 1), LEFT_ZONE, "the sent window shows");
        assert!(is_parked(&engine, 2));
    });
}

#[test]
fn a_send_while_displays_settle_takes_over_from_a_switch_asked_for_before_it() {
    scenario(|| async {
        let engine = live_engine("send-after-held-switch", two_zoned_windows());
        enable_workspaces(&engine);
        event(&engine, PlatformEvent::DisplaysChanged);
        event(&engine, PlatformEvent::HotKey(switch_to(&engine, 2)));
        event(&engine, PlatformEvent::HotKey(send_to(&engine, 3)));
        settle(&engine).await;
        assert_eq!(active(&engine), "workspace-1");
        assert!(is_parked(&engine, 1));
        assert_eq!(window_counts(&engine)["workspace-3"], 1);
    });
}

#[test]
fn new_displays_partway_through_sending_a_selection_dont_stop_it() {
    scenario(|| async {
        let engine = default_workspaces("send-selection-displays", four_windows());
        for window in [2, 4] {
            focus(&engine, window);
            press_default(&engine, "Enter").await;
        }
        focus(&engine, 1);
        event(
            &engine,
            PlatformEvent::HotKey(hotkey_id(&engine, &snappy("Slash"))),
        );
        steps_until(&engine, "the send hid window 2", |engine| is_parked(engine, 2)).await;
        // Parking a window can add a desktop, and with it new work areas, which take longer
        // to settle than the send has.
        event(&engine, PlatformEvent::DisplaysChanged);
        tokio::task::yield_now().await;
        engine.with_platform(|p| p.time += SWITCH_BUDGET_SECONDS);
        settle(&engine).await;
        assert!(is_parked(&engine, 2) && is_parked(&engine, 4));
        assert_eq!(window_counts(&engine)["workspace-2"], 2);
    });
}

#[test]
fn a_switch_asked_for_while_displays_change_runs_once_they_settle() {
    scenario(|| async {
        let start = Rect::new(300.0, 200.0, 600.0, 400.0);
        let engine = live_engine("switch-during-display-change", with_window(start));
        enable_workspaces(&engine);
        event(&engine, PlatformEvent::DisplaysChanged);
        let switch_two = hotkey_id(&engine, &KeyChord::new("Digit2", [Modifier::Ctrl]));
        event(&engine, PlatformEvent::HotKey(switch_two));
        assert_eq!(
            engine.settings().workspaces.active_id,
            "workspace-1",
            "held while settling"
        );
        settle(&engine).await;
        assert_eq!(engine.settings().workspaces.active_id, "workspace-2");
        assert!(
            engine.with_platform(|p| p.frame_of(WindowId(1)).x) >= 1439.0,
            "parked"
        );
    });
}

#[test]
fn new_displays_interrupted_by_a_send_are_finished_by_it() {
    scenario(|| async {
        let engine = live_engine("send-during-displays", four_windows());
        enable_workspaces(&engine);
        engine.with_platform(|p| p.focused = Some(WindowId(4)));
        event(&engine, PlatformEvent::HotKey(send_to(&engine, 2)));
        settle(&engine).await;
        assert!(is_parked(&engine, 4));

        side_display_update_started(&engine).await;
        engine.with_platform(|p| p.focused = Some(WindowId(3)));
        event(&engine, PlatformEvent::HotKey(send_to(&engine, 3)));
        settle(&engine).await;
        assert_eq!(active(&engine), "workspace-1");
        for id in [3, 4] {
            assert_eq!(
                frame_of(&engine, id).origin(),
                parking_spot(&engine, four_windows_home(id)),
                "window {id} is parked for the new displays"
            );
        }
    });
}
