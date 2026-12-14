//! Workspace changes hand control back between steps, so inputs, events and newer changes
//! are handled while one runs. The newest change decides where windows end, presses and
//! drags keep their windows, and what a change committed is finished by whatever runs next.

use snappy_core::geometry::{Point, Rect};
use snappy_core::keys::Mods;
use snappy_core::placement::swap::WhenTaken;
use snappy_core::settings::HistoryStep;
use snappy_engine::{CONTAINMENT_RETRY, Engine};
use snappy_fake::{FakePlatform, FakeWindow};
use snappy_ipc::Command;
use snappy_platform::{LiveControl, PlatformEvent, WindowId};

use crate::support::{
    LEFT_ZONE, active, command, drag_window_three, drop_outcomes, edit_window, enable_workspaces, event,
    focus, focused, four_windows, four_windows_home, four_windows_title_bar, frame_of, frozen,
    halfway_scenario, hidden_in_journal, hotkey_id, is_parked, live_engine, press_on, remembered_workspaces,
    scenario, send_to, settle, shift, shows_error, side_display_update_started, snappy, status_text,
    steps_until, switch_to, undo, window_counts,
};

fn all_home(engine: &Engine<FakePlatform>) -> bool {
    (1..=4).all(|id| frame_of(engine, id) == four_windows_home(id))
}

#[test]
fn a_newer_switch_takes_over_a_running_one_and_windows_end_where_it_says() {
    halfway_scenario("newer-switch", |engine| async move {
        event(&engine, PlatformEvent::HotKey(switch_to(&engine, 1)));
        settle(&engine).await;
        assert_eq!(active(&engine), "workspace-1");
        assert!(
            all_home(&engine),
            "the newer switch brought back the window the first hid"
        );
        assert!(hidden_in_journal("newer-switch").is_empty());
    });
}

#[test]
fn a_press_during_a_switch_is_handled_between_windows_and_its_window_is_left_alone() {
    halfway_scenario("press-during-switch", |engine| async move {
        let at = four_windows_title_bar(3);
        event(
            &engine,
            PlatformEvent::PointerDown {
                at,
                mods: Mods::NONE,
                window: Some(WindowId(3)),
                frame: None,
            },
        );
        event(&engine, PlatformEvent::PointerUp { at, mods: Mods::NONE });
        settle(&engine).await;
        assert_eq!(
            active(&engine),
            "workspace-2",
            "the press didn't cancel the switch"
        );
        assert!([1, 2, 4].iter().all(|id| is_parked(&engine, *id)));
        assert_eq!(
            frame_of(&engine, 3),
            four_windows_home(3),
            "the pressed window stays under the hand"
        );
        assert!(!shows_error(&engine), "leaving it alone isn't a failure");

        event(&engine, PlatformEvent::HotKey(switch_to(&engine, 2)));
        settle(&engine).await;
        assert!(is_parked(&engine, 3), "asking again hides it");
    });
}

#[test]
fn a_window_closing_between_the_steps_of_a_switch_leaves_it_and_the_switch_goes_on() {
    halfway_scenario("close-during-switch", |engine| async move {
        engine.with_platform(|p| p.windows.remove(&WindowId(3)));
        event(&engine, PlatformEvent::WindowDestroyed(WindowId(3)));
        settle(&engine).await;
        assert_eq!(active(&engine), "workspace-2");
        assert!([1, 2, 4].iter().all(|id| is_parked(&engine, *id)));
        assert_eq!(hidden_in_journal("close-during-switch"), [1, 2, 4]);
        assert_eq!(window_counts(&engine)["workspace-1"], 3);
        assert!(!shows_error(&engine));
    });
}

#[test]
fn a_switch_to_an_empty_workspace_activates_snappy() {
    halfway_scenario("switch-to-empty", |engine| async move {
        settle(&engine).await;
        assert_eq!(engine.with_platform(|p| p.self_activations), 1);
        assert_eq!(focused(&engine), None);
    });
}

/// Every window of workspace 1 hidden, recorded so, with workspace 2 showing.
fn all_on_workspace_two(engine: &Engine<FakePlatform>, name: &str) -> bool {
    active(engine) == "workspace-2"
        && (1..=4).all(|id| is_parked(engine, id))
        && hidden_in_journal(name) == [1, 2, 3, 4]
}

#[test]
fn a_snap_pressed_during_a_switch_doesnt_show_the_window_its_workspace_took_away() {
    halfway_scenario("snap-during-switch", |engine| async move {
        engine.with_platform(|p| p.focused = Some(WindowId(4)));
        event(
            &engine,
            PlatformEvent::HotKey(hotkey_id(&engine, &snappy("Digit1"))),
        );
        settle(&engine).await;
        assert!(
            all_on_workspace_two(&engine, "snap-during-switch"),
            "the switch finished, and the snap didn't show the window again"
        );
    });
}

#[test]
fn an_undo_pressed_during_a_switch_waits_for_it_and_undoes_on_the_workspace_switched_to() {
    scenario(|| async {
        let name = "undo-during-switch";
        let engine = live_engine(name, four_windows());
        enable_workspaces(&engine);
        command(
            &engine,
            Command::SetHistoryShortcut {
                step: HistoryStep::Undo,
                chord: Some(snappy("KeyU")),
            },
        );
        engine.with_platform(|p| p.focused = Some(WindowId(4)));
        event(
            &engine,
            PlatformEvent::HotKey(hotkey_id(&engine, &snappy("Digit1"))),
        );
        settle(&engine).await;
        assert_eq!(frame_of(&engine, 4), LEFT_ZONE);

        event(&engine, PlatformEvent::HotKey(switch_to(&engine, 2)));
        steps_until(&engine, "the first window hidden", |engine| is_parked(engine, 1)).await;
        undo(&engine);
        settle(&engine).await;
        assert!(all_on_workspace_two(&engine, name), "the switch finished");

        event(&engine, PlatformEvent::HotKey(switch_to(&engine, 1)));
        settle(&engine).await;
        assert_eq!(
            frame_of(&engine, 4),
            LEFT_ZONE,
            "workspace 1's snap wasn't undone"
        );
        undo(&engine);
        settle(&engine).await;
        assert_eq!(frame_of(&engine, 4), four_windows_home(4), "and still can be");
    });
}

#[test]
fn a_drop_during_a_switch_doesnt_show_the_window_its_workspace_took_away() {
    scenario(|| async {
        let name = "drop-during-switch";
        let engine = live_engine(name, four_windows());
        enable_workspaces(&engine);
        // A drop on a window stacks on it rather than swap, so the drop is a snap.
        command(
            &engine,
            Command::SetWhenTaken {
                choice: WhenTaken::Stack,
            },
        );
        drag_window_three(&engine);
        event(&engine, PlatformEvent::HotKey(switch_to(&engine, 2)));
        steps_until(&engine, "the first window hidden", |engine| is_parked(engine, 1)).await;
        assert!(!is_parked(&engine, 3), "dropped before the switch reached it");
        event(
            &engine,
            PlatformEvent::PointerUp {
                at: Point::new(300.0, 400.0),
                mods: shift(),
            },
        );
        settle(&engine).await;
        assert!(all_on_workspace_two(&engine, name), "the switch finished");
        assert_eq!(drop_outcomes(name), ["interruptedByNewInteraction"]);
    });
}

#[test]
fn a_settings_change_during_a_switch_lets_it_finish() {
    halfway_scenario("settings-during-switch", |engine| async move {
        command(&engine, Command::SetDebugLog { enabled: true });
        settle(&engine).await;
        assert!(all_on_workspace_two(&engine, "settings-during-switch"));
    });
}

#[test]
fn a_window_dragged_past_the_end_of_a_switch_isnt_hidden_under_the_hand() {
    scenario(|| async {
        let engine = live_engine("drag-through-switch", four_windows());
        enable_workspaces(&engine);
        drag_window_three(&engine);
        event(&engine, PlatformEvent::HotKey(switch_to(&engine, 2)));
        settle(&engine).await;
        assert_eq!(active(&engine), "workspace-2");
        assert!([1, 2, 4].iter().all(|id| is_parked(&engine, *id)));
        assert!(
            !is_parked(&engine, 3),
            "the window being dragged stays with the pointer"
        );

        // The drag goes on after the switch, and the platform reports each move.
        let at = Point::new(
            four_windows_title_bar(3).x + 60.0,
            four_windows_title_bar(3).y + 40.0,
        );
        edit_window(&engine, 3, |window| {
            window.frame = window
                .frame
                .with_origin(Point::new(window.frame.x + 20.0, window.frame.y + 10.0))
        });
        event(&engine, PlatformEvent::PointerDragged { at, mods: Mods::NONE });
        event(&engine, PlatformEvent::WindowMoved(WindowId(3)));
        settle(&engine).await;
        assert!(!is_parked(&engine, 3), "still under the hand");

        event(&engine, PlatformEvent::PointerUp { at, mods: Mods::NONE });
        settle(&engine).await;
        assert!(is_parked(&engine, 3), "hidden once let go");
    });
}

#[test]
fn a_hide_retried_while_a_switch_runs_leaves_a_window_the_user_holds_alone() {
    scenario(|| async {
        let engine = live_engine("retry-during-switch", four_windows());
        enable_workspaces(&engine);
        focus(&engine, 4);
        event(&engine, PlatformEvent::HotKey(send_to(&engine, 2)));
        settle(&engine).await;
        assert!(is_parked(&engine, 4));
        // Its app shows it again and ignores the first try at hiding it, so another is due.
        edit_window(&engine, 4, |window| window.frame = four_windows_home(4));
        frozen(&engine, 4, true);
        event(&engine, PlatformEvent::WindowMoved(WindowId(4)));
        assert_eq!(frame_of(&engine, 4), four_windows_home(4));
        frozen(&engine, 4, false);

        event(&engine, PlatformEvent::HotKey(switch_to(&engine, 3)));
        steps_until(&engine, "the switch hid window 1", |engine| is_parked(engine, 1)).await;
        press_on(&engine, four_windows_title_bar(4), Mods::NONE, WindowId(4));
        tokio::time::advance(CONTAINMENT_RETRY).await;
        steps_until(&engine, "the switch hid every window it moves", |engine| {
            (1..=3).all(|id| is_parked(engine, id))
        })
        .await;
        assert_eq!(
            frame_of(&engine, 4),
            four_windows_home(4),
            "the window under the hand stays there"
        );
    });
}

#[test]
fn deleting_a_workspace_during_a_switch_lets_the_deletion_finish_placing_windows() {
    halfway_scenario("delete-during-switch", |engine| async move {
        command(
            &engine,
            Command::DeleteWorkspace {
                workspace: "workspace-3".into(),
            },
        );
        settle(&engine).await;
        assert_eq!(active(&engine), "workspace-2");
        assert!(
            (1..=4).all(|id| is_parked(&engine, id)),
            "the deletion's round placed the rest"
        );
        assert!(!shows_error(&engine));
    });
}

#[test]
fn a_send_cancelled_by_deleting_its_workspace_leaves_the_window_in_one_that_exists() {
    let name = "delete-during-send";
    scenario(|| async {
        let engine = live_engine(name, four_windows());
        enable_workspaces(&engine);
        // A minimized window is sent by recording it hidden, with no move to wait for.
        engine.with_platform(|p| {
            let window = p.windows.get_mut(&WindowId(1)).unwrap();
            window.state.minimized = true;
            window.answer_delay = 0.01;
        });
        focus(&engine, 1);
        settle(&engine).await;
        let before = engine.with_platform(|p| p.time);
        event(&engine, PlatformEvent::HotKey(send_to(&engine, 2)));
        steps_until(&engine, "the send read the window", |engine| {
            engine.with_platform(|p| p.time) > before
        })
        .await;
        command(
            &engine,
            Command::DeleteWorkspace {
                workspace: "workspace-2".into(),
            },
        );
        settle(&engine).await;
        let workspace = remembered_workspaces(name)[&1].clone();
        assert!(
            engine.settings().workspaces.item(&workspace).is_some(),
            "it belongs to {workspace}"
        );
    });
}

#[test]
fn turning_workspaces_off_during_a_switch_brings_every_window_back_and_hides_none_after() {
    halfway_scenario("off-during-switch", |engine| async move {
        command(&engine, Command::SetWorkspacesEnabled { enabled: false });
        settle(&engine).await;
        assert!(
            all_home(&engine),
            "nothing the switch had left to do happened after"
        );
        assert!(hidden_in_journal("off-during-switch").is_empty());
        assert!(!shows_error(&engine));
    });
}

#[test]
fn losing_control_during_a_switch_stops_it_and_getting_it_back_finishes_it() {
    halfway_scenario("control-lost-during-switch", |engine| async move {
        engine.with_platform(|p| p.live_control = LiveControl::unavailable("The extension is off."));
        event(&engine, PlatformEvent::LiveControlChanged);
        settle(&engine).await;
        assert!(!is_parked(&engine, 4), "nothing moves without control");
        assert_eq!(status_text(&engine), "The extension is off.");

        engine.with_platform(|p| p.live_control = LiveControl::Available);
        event(&engine, PlatformEvent::LiveControlChanged);
        settle(&engine).await;
        assert_eq!(active(&engine), "workspace-2");
        assert!((1..=4).all(|id| is_parked(&engine, id)));
    });
}

#[test]
fn quitting_during_a_switch_brings_every_window_back() {
    halfway_scenario("quit-during-switch", |engine| async move {
        engine.shutdown();
        settle(&engine).await;
        assert!(all_home(&engine));
        assert!(hidden_in_journal("quit-during-switch").is_empty());
    });
}

#[test]
fn a_focus_change_during_a_workspace_change_is_discovered_once_it_ends() {
    scenario(|| async {
        let engine = live_engine("focus-during-change", four_windows());
        enable_workspaces(&engine);
        side_display_update_started(&engine).await;
        engine.with_platform(|p| {
            p.open(
                9,
                FakeWindow::new("com.example.notes", 900, Rect::new(500.0, 520.0, 300.0, 200.0)),
            );
        });
        focus(&engine, 9);
        assert_eq!(
            window_counts(&engine)["workspace-1"],
            4,
            "not looked at between steps"
        );
        settle(&engine).await;
        assert_eq!(
            window_counts(&engine)["workspace-1"],
            5,
            "it joins once the change is over"
        );
    });
}

#[test]
fn an_activation_during_a_switch_doesnt_follow_the_window_back() {
    halfway_scenario("activation-during-switch", |engine| async move {
        // Window 1, hidden already, belongs to workspace 1, which an activation would follow.
        let pid = engine.with_platform(|p| {
            p.focused = Some(WindowId(1));
            p.windows[&WindowId(1)].pid
        });
        event(
            &engine,
            PlatformEvent::FocusChanged {
                pid,
                by_activation: true,
            },
        );
        settle(&engine).await;
        assert_eq!(active(&engine), "workspace-2");
        assert!((1..=4).all(|id| is_parked(&engine, id)));
    });
}

#[test]
fn a_send_during_a_switch_finishes_hiding_the_windows_the_switch_left_on_screen() {
    scenario(|| async {
        let engine = live_engine("send-during-switch", four_windows());
        enable_workspaces(&engine);
        focus(&engine, 4);
        event(&engine, PlatformEvent::HotKey(send_to(&engine, 2)));
        settle(&engine).await;
        // A slow app, so the switch is still hiding workspace 1's windows when the send comes.
        for id in 1..=4 {
            edit_window(&engine, id, |window| window.answer_delay = 0.2);
        }
        event(&engine, PlatformEvent::HotKey(switch_to(&engine, 2)));
        steps_until(&engine, "window 4 shown and window 1 hidden", |engine| {
            !is_parked(engine, 4) && is_parked(engine, 1)
        })
        .await;
        assert!(!is_parked(&engine, 3), "the switch is still running");
        engine.with_platform(|p| p.focused = Some(WindowId(4)));
        event(&engine, PlatformEvent::HotKey(send_to(&engine, 3)));
        settle(&engine).await;
        assert_eq!(active(&engine), "workspace-2");
        assert!(
            (1..=4).all(|id| is_parked(&engine, id)),
            "workspace 1's windows are hidden, and the sent window too"
        );
        assert_eq!(window_counts(&engine)["workspace-3"], 1);
        assert!(!shows_error(&engine));
    });
}
