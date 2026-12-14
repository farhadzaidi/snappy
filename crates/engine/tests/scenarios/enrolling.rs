//! Windows joining workspaces as their apps are met: a new window getting focus brings its
//! app's other windows, within a time budget, and an app that doesn't answer is tried again.

use snappy_core::geometry::Rect;
use snappy_engine::Engine;
use snappy_fake::{FakePlatform, FakeWindow};
use snappy_platform::WindowId;

use crate::support::{
    edit_window, enable_workspaces, focus, four_windows, live_engine, scenario, window_counts,
};
/// Open window `id` of a notes app below the editor's windows, without focusing it.
fn open_notes_window(engine: &Engine<FakePlatform>, id: u64) {
    let frame = Rect::new(100.0 * id as f64, 520.0, 300.0, 200.0);
    engine.with_platform(|p| {
        p.open(id, FakeWindow::new("com.example.notes", 900, frame));
    });
}

#[test]
fn a_new_window_of_a_known_app_getting_focus_enrolls_the_app_s_other_new_windows_too() {
    scenario(|| async {
        let engine = live_engine("known-app-new-windows", four_windows());
        enable_workspaces(&engine);
        let listings = || engine.with_platform(|p| p.app_listings);
        open_notes_window(&engine, 5);
        focus(&engine, 5);
        let first = listings();
        open_notes_window(&engine, 6);
        open_notes_window(&engine, 7);
        focus(&engine, 6);
        assert_eq!(listings(), first + 1, "its app is listed again");
        assert_eq!(
            window_counts(&engine)["workspace-1"],
            7,
            "the new window not focused joined too"
        );
    });
}

#[test]
fn focusing_a_known_window_of_an_app_already_enrolled_doesnt_list_the_app_again() {
    scenario(|| async {
        let engine = live_engine("known-app-window", four_windows());
        enable_workspaces(&engine);
        let listings = || engine.with_platform(|p| p.app_listings);
        open_notes_window(&engine, 5);
        focus(&engine, 5);
        let first = listings();
        focus(&engine, 5);
        assert_eq!(listings(), first, "not listed again");
    });
}

#[test]
fn an_app_whose_windows_take_too_long_to_enroll_carries_on_when_a_known_window_is_focused() {
    scenario(|| async {
        let engine = live_engine("discovery-carries-on", four_windows());
        enable_workspaces(&engine);
        engine.with_platform(|p| {
            for id in 5..=8 {
                let frame = Rect::new(100.0 * id as f64, 520.0, 300.0, 200.0);
                let mut window = FakeWindow::new("com.example.slow", 500, frame);
                window.answer_delay = 0.2;
                p.open(id, window);
            }
        });
        focus(&engine, 8);
        let first = window_counts(&engine)["workspace-1"];
        assert!(first < 8, "the budget ran out with {first} windows enrolled");
        // Each focus enrolls at least the window it starts on.
        for _ in first..8 {
            focus(&engine, 8);
        }
        assert_eq!(window_counts(&engine)["workspace-1"], 8, "the rest joined");
    });
}

#[test]
fn an_app_that_doesnt_answer_about_one_of_its_windows_is_enrolled_again_when_focused() {
    scenario(|| async {
        let engine = live_engine("discovery-unanswered", four_windows());
        enable_workspaces(&engine);
        engine.with_platform(|p| {
            for id in [5, 6] {
                let frame = Rect::new(300.0 * id as f64 - 1200.0, 520.0, 280.0, 200.0);
                p.open(id, FakeWindow::new("com.example.slow", 500, frame));
            }
            p.windows.get_mut(&WindowId(6)).unwrap().state_unanswered = true;
        });
        focus(&engine, 5);
        assert_eq!(
            window_counts(&engine)["workspace-1"],
            5,
            "window 6 isn't enrolled yet"
        );
        edit_window(&engine, 6, |window| window.state_unanswered = false);
        focus(&engine, 5);
        assert_eq!(window_counts(&engine)["workspace-1"], 6, "window 6 joined");
    });
}
