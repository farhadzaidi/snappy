//! Parking windows on Snappy's own desktop, and following the desktop in use.

use snappy_core::geometry::{Point, Rect};
use snappy_platform::{DesktopGuard, PlatformEvent, WindowSystem};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{ClientMessageEvent, ConnectionExt as _, EventMask};

use crate::support::{Desktop, desktop, id, wait_until};

#[test]
fn parked_windows_wait_on_snappys_desktop_and_return_exactly() {
    let mut desktop = desktop!();
    let window = desktop.open_plain(Rect::new(300.0, 200.0, 400.0, 300.0));
    let home = desktop.platform.frame(id(window)).unwrap();
    let displays = desktop.platform.displays();
    let desktops = desktop.desktop_count();
    let names: Vec<String> = (1..=desktops).map(|number| format!("Desk {number}")).collect();
    desktop.set_desktop_names(&names);
    desktop.platform.bind(&displays);
    assert_eq!(desktop.desktop_count(), desktops + 1);
    assert_eq!(desktop.desktop_names().last().map(String::as_str), Some("Snappy"));
    assert!(desktop.platform.on_managed_desktop());

    desktop
        .platform
        .hide_for_workspace(id(window), home.origin())
        .unwrap();
    assert!(desktop.platform.state(id(window)).unwrap().on_parking_desktop);
    assert_eq!(desktop.window_desktop(window), Some(desktops));
    assert!(wait_until(|| !desktop.is_viewable(window)), "hidden at once");
    assert_eq!(
        desktop.platform.frame(id(window)).unwrap(),
        home,
        "the frame is untouched"
    );
    assert!(
        !desktop
            .platform
            .visible_windows(None)
            .iter()
            .any(|info| info.id == id(window))
    );

    desktop
        .platform
        .show_for_workspace(id(window), home.origin())
        .unwrap();
    assert!(!desktop.platform.state(id(window)).unwrap().on_parking_desktop);
    assert_eq!(desktop.window_desktop(window), Some(0));
    assert!(wait_until(|| desktop.is_viewable(window)));
    assert_eq!(desktop.frame_becomes(window, home), home);

    desktop.platform.clear();
    assert!(wait_until(|| desktop.desktop_count() == desktops));
    assert_eq!(desktop.desktop_names(), names, "the user's names are kept");
    desktop.set_desktop_names(&[]);
}

/// A window manager that's slow to apply a hide may move the window to another desktop long
/// after Snappy asked, with its frame untouched; that still reaches the engine as a move.
#[test]
fn a_hide_the_window_manager_applies_late_is_reported_as_moved() {
    let mut desktop = desktop!();
    let window = desktop.open_plain(Rect::new(300.0, 200.0, 400.0, 300.0));
    let home = desktop.platform.frame(id(window)).unwrap();
    let displays = desktop.platform.displays();
    desktop.platform.bind(&displays);
    let parking = desktop.desktop_count() - 1;
    // Listing the windows tracks them, as the engine's windows are.
    desktop.platform.visible_windows(None);

    let stopped = WindowManagerStopped::new();
    desktop
        .platform
        .hide_for_workspace(id(window), home.origin())
        .unwrap();
    assert_ne!(desktop.window_desktop(window), Some(parking), "not applied yet");
    desktop.drain();
    drop(stopped);

    assert!(wait_until(|| desktop.window_desktop(window) == Some(parking)));
    assert_eq!(
        desktop.expect(|event| *event == PlatformEvent::WindowMoved(id(window))),
        Some(PlatformEvent::WindowMoved(id(window)))
    );
    desktop
        .platform
        .show_for_workspace(id(window), home.origin())
        .unwrap();
    desktop.platform.clear();
}

/// A show applied late after a hide that landed is reported too.
#[test]
fn a_show_the_window_manager_applies_late_after_a_hide_is_reported_as_moved() {
    let mut desktop = desktop!();
    let window = desktop.open_plain(Rect::new(300.0, 200.0, 400.0, 300.0));
    let home = desktop.platform.frame(id(window)).unwrap();
    let displays = desktop.platform.displays();
    desktop.platform.bind(&displays);
    desktop.platform.visible_windows(None);
    desktop
        .platform
        .hide_for_workspace(id(window), home.origin())
        .unwrap();

    let stopped = WindowManagerStopped::new();
    desktop
        .platform
        .show_for_workspace(id(window), home.origin())
        .unwrap();
    assert_ne!(desktop.window_desktop(window), Some(0), "not applied yet");
    desktop.drain();
    drop(stopped);

    assert!(wait_until(|| desktop.window_desktop(window) == Some(0)));
    assert_eq!(
        desktop.expect(|event| *event == PlatformEvent::WindowMoved(id(window))),
        Some(PlatformEvent::WindowMoved(id(window)))
    );
    desktop.platform.clear();
}

/// Property changes are watched only while a move to another desktop is outstanding, as some
/// apps change one with every keypress; a pager's move of a window isn't one.
#[test]
fn a_window_snappy_isnt_moving_between_desktops_has_its_properties_left_unwatched() {
    let mut desktop = desktop!();
    let window = desktop.open_plain(Rect::new(300.0, 200.0, 400.0, 300.0));
    // Listing the windows tracks them.
    desktop.platform.visible_windows(None);
    desktop.drain();

    move_as_a_pager_does(&desktop, window, 1);
    assert!(wait_until(|| desktop.window_desktop(window) == Some(1)));
    assert_eq!(
        desktop.expect(|event| *event == PlatformEvent::WindowMoved(id(window))),
        None
    );
}

/// A hide the window manager applies late, after which a pager puts the window on yet another
/// desktop, ends the watch all the same: the window left the desktop it was on.
#[test]
fn a_window_that_lands_on_another_desktop_than_asked_has_its_properties_left_unwatched() {
    let mut desktop = desktop!();
    let window = desktop.open_plain(Rect::new(300.0, 200.0, 400.0, 300.0));
    let home = desktop.platform.frame(id(window)).unwrap();
    let displays = desktop.platform.displays();
    desktop.platform.bind(&displays);
    desktop.platform.visible_windows(None);

    let stopped = WindowManagerStopped::new();
    desktop
        .platform
        .hide_for_workspace(id(window), home.origin())
        .unwrap();
    move_as_a_pager_does(&desktop, window, 2);
    drop(stopped);
    assert!(wait_until(|| desktop.window_desktop(window) == Some(2)));
    desktop.drain();

    move_as_a_pager_does(&desktop, window, 1);
    assert!(wait_until(|| desktop.window_desktop(window) == Some(1)));
    assert_eq!(
        desktop.expect(|event| *event == PlatformEvent::WindowMoved(id(window))),
        None
    );
    move_as_a_pager_does(&desktop, window, 0);
    assert!(wait_until(|| desktop.window_desktop(window) == Some(0)));
    desktop.platform.clear();
}

/// The source a pager's request names, in EWMH's numbering.
const FROM_PAGER: u32 = 2;

/// Ask the window manager to put `window` on `number`, as a pager does.
fn move_as_a_pager_does(desktop: &Desktop, window: u32, number: u32) {
    let event = ClientMessageEvent::new(
        32,
        window,
        desktop.atom("_NET_WM_DESKTOP"),
        [number, FROM_PAGER, 0, 0, 0],
    );
    let mask = EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY;
    desktop
        .client
        .send_event(false, desktop.root, mask, event)
        .unwrap();
    desktop.client.flush().unwrap();
}

/// The session's window manager, xfwm4, stopped until dropped, so it applies nothing
/// meanwhile.
struct WindowManagerStopped {
    pid: String,
}

impl WindowManagerStopped {
    fn new() -> WindowManagerStopped {
        let pid = std::fs::read_dir("/proc")
            .unwrap()
            .filter_map(Result::ok)
            .find(|entry| {
                std::fs::read_to_string(entry.path().join("comm")).is_ok_and(|name| name.trim() == "xfwm4")
            })
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .unwrap();
        signal("-STOP", &pid);
        WindowManagerStopped { pid }
    }
}

impl Drop for WindowManagerStopped {
    fn drop(&mut self) {
        signal("-CONT", &self.pid);
    }
}

fn signal(which: &str, pid: &str) {
    let sent = std::process::Command::new("kill")
        .args([which, pid])
        .status()
        .unwrap();
    assert!(sent.success());
}

#[test]
fn showing_a_parked_window_reapplies_its_saved_position() {
    let mut desktop = desktop!();
    let window = desktop.open_plain(Rect::new(300.0, 200.0, 400.0, 300.0));
    let home = desktop.platform.frame(id(window)).unwrap();
    let displays = desktop.platform.displays();
    desktop.platform.bind(&displays);
    desktop
        .platform
        .hide_for_workspace(id(window), home.origin())
        .unwrap();

    let saved = home.with_origin(Point::new(500.0, 260.0));
    desktop
        .platform
        .show_for_workspace(id(window), saved.origin())
        .unwrap();
    assert_eq!(desktop.platform.frame(id(window)).unwrap(), saved);
    assert!(wait_until(|| desktop.is_viewable(window)));
    desktop.platform.clear();
}

#[test]
fn a_restarted_daemon_finds_windows_left_on_the_parking_desktop() {
    let mut desktop = desktop!();
    let window = desktop.open_plain(Rect::new(300.0, 200.0, 400.0, 300.0));
    let home = desktop.platform.frame(id(window)).unwrap();
    let displays = desktop.platform.displays();
    let desktops = desktop.desktop_count();
    desktop.platform.bind(&displays);
    desktop
        .platform
        .hide_for_workspace(id(window), home.origin())
        .unwrap();

    let mut restarted = desktop!();
    let platform = &mut restarted.platform;
    assert!(platform.state(id(window)).unwrap().on_parking_desktop);
    // Xfwm4 takes moving and resizing out of a parked window's allowed actions.
    let parked = platform
        .all_windows()
        .into_iter()
        .find(|info| info.id == id(window))
        .expect("the parked window is listed");
    assert!(parked.recovery_key.is_some());
    platform.show_for_workspace(id(window), home.origin()).unwrap();
    assert!(wait_until(|| desktop.is_viewable(window)));
    platform.bind(&displays);
    assert_eq!(
        desktop.desktop_count(),
        desktops + 1,
        "the same desktop is reused"
    );
    platform.clear();
    assert!(wait_until(|| desktop.desktop_count() == desktops));
}

#[test]
fn desktop_guard_follows_the_native_desktop() {
    let mut desktop = desktop!();
    let displays = desktop.platform.displays();
    desktop.platform.bind(&displays);
    assert!(desktop.platform.on_managed_desktop());

    let switch_to = |desktop: &Desktop, number: u32| {
        let event = ClientMessageEvent::new(
            32,
            desktop.root,
            desktop.atom("_NET_CURRENT_DESKTOP"),
            [number, 0, 0, 0, 0],
        );
        let mask = EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY;
        desktop
            .client
            .send_event(false, desktop.root, mask, event)
            .unwrap();
        desktop.client.flush().unwrap();
    };
    switch_to(&desktop, 1);
    assert!(wait_until(|| !desktop.platform.on_managed_desktop()));
    assert_eq!(
        desktop.expect(|event| *event == PlatformEvent::NativeDesktopChanged),
        Some(PlatformEvent::NativeDesktopChanged)
    );
    switch_to(&desktop, 0);
    assert!(wait_until(|| desktop.platform.on_managed_desktop()));
    desktop.platform.clear();
    assert!(!desktop.platform.on_managed_desktop());
}
