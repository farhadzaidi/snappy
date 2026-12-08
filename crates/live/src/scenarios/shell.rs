//! What Snappy shows of its own: the zone overlay, the menu bar item, and Snappy's window.

#[cfg(target_os = "macos")]
use std::time::Duration;
use std::time::Instant;

use snappy_core::geometry::Point;
#[cfg(target_os = "macos")]
use snappy_core::geometry::Rect;
#[cfg(target_os = "macos")]
use snappy_core::keys::KeyCode;
use snappy_core::keys::Mods;

use super::Outcome;
use super::support::SETTLE_TIMEOUT;
use super::support::{Context, daemon_windows_above, floating};
use crate::input::pause;
use crate::screen::{FLOATING_LAYER, NORMAL_LAYER, on_screen_windows, screenshot};

/// How long Snappy's app may be in front before its window is listed on screen. The window
/// is ordered in just before the app is made active, and the list can trail it by a frame.
#[cfg(target_os = "macos")]
const ACTIVE_BEFORE_SHOWN_GRACE: Duration = Duration::from_millis(250);
/// How long Snappy's window gets to come forward: the app's start, and the 3 seconds a UI that
/// doesn't draw gets before the window shows anyway, with room to spare.
#[cfg(target_os = "macos")]
const WINDOW_TIMEOUT: Duration = Duration::from_secs(10);

/// The process owning the frontmost normal window.
fn frontmost_normal_window_pid() -> Result<Option<i32>, String> {
    Ok(on_screen_windows()?
        .into_iter()
        .find(|window| window.layer == NORMAL_LAYER)
        .map(|window| window.pid))
}

/// Also checks the hovered zone's caption: none for the setting's own action, and the
/// opposite action named while the swap key is held, saved as `overlay_caption.png`.
pub(super) fn overlay_floats(context: &mut Context) -> Result<Outcome, String> {
    context.open("overlay", floating(&context.display, 260.0))?;
    let frame = context.fixture.frame("overlay")?;
    let front_before = frontmost_normal_window_pid()?;
    let shift = context.drag_mods();
    let reversing = context.inverting_mods()?;
    let swap_key: Mods = reversing
        .iter()
        .filter(|modifier| !shift.contains(*modifier))
        .collect();
    let reversed = if context.settings.snapping.when_taken.swaps(true) {
        "Swap"
    } else {
        "Stack"
    };
    let hovered = context.zone(0)?.center();
    let seen = context.captions().len();
    let grip = Context::grip(frame);
    let input = &mut *context.input;
    input.modifiers(shift, true)?;
    input.pointer_down(grip, shift)?;
    pause(30);
    for step in 1..=6 {
        input.pointer_drag(
            Point::new(grip.x - 20.0 * f64::from(step), grip.y + 20.0 * f64::from(step)),
            shift,
        )?;
        pause(16);
    }
    input.pointer_drag(hovered, shift)?;
    pause(200);
    let shown = daemon_windows_above(context, FLOATING_LAYER)?;
    let front_during = frontmost_normal_window_pid()?;
    let plain_captions = context.captions().split_off(seen);

    let input = &mut *context.input;
    input.modifiers(swap_key, true)?;
    input.pointer_drag(Point::new(hovered.x + 10.0, hovered.y + 10.0), reversing)?;
    let captioned = context.wait_caption(seen, reversed);
    screenshot(&context.out.join("overlay_caption.png"));

    // Letting go of the modifiers first cancels the snap, so the drop leaves the window be.
    let input = &mut *context.input;
    input.modifiers(reversing, false)?;
    pause(50);
    input.pointer_up(grip, Mods::NONE)?;
    pause(300);
    let after = daemon_windows_above(context, FLOATING_LAYER)?;

    let covers_display = shown
        .iter()
        .any(|overlay| overlay.contains_rect(context.display.work_area));
    if !covers_display {
        return Err(format!(
            "no overlay covered the display during the drag: {shown:?}"
        ));
    }
    if front_during != front_before {
        return Err("the overlay changed which window is in front".to_owned());
    }
    if !plain_captions.is_empty() {
        return Err(format!(
            "the setting's own action showed a caption: {plain_captions:?}"
        ));
    }
    captioned?;
    if after
        .iter()
        .any(|overlay| overlay.contains_rect(context.display.work_area))
    {
        return Err("the overlay stayed on screen after the drop".to_owned());
    }
    Ok(Outcome::default())
}

/// Windows shows the item as a notification-area icon; the shell reports where it is.
#[cfg(windows)]
pub(super) fn menu_bar_item(context: &mut Context) -> Result<Outcome, String> {
    let pid = context.daemon.pid().ok_or("the daemon isn't running")?;
    let pid = u32::try_from(pid).map_err(|error| error.to_string())?;
    let started = Instant::now();
    while !snappy_windows::reference::has_tray_icon(pid) {
        if started.elapsed() > SETTLE_TIMEOUT {
            return Err(format!("process {pid} has no notification-area icon"));
        }
        pause(100);
    }
    Ok(Outcome::default())
}

#[cfg(target_os = "macos")]
pub(super) fn menu_bar_item(context: &mut Context) -> Result<Outcome, String> {
    status_item(context).map(|_| Outcome::default())
}

/// The daemon's item in the menu bar.
#[cfg(target_os = "macos")]
fn status_item(context: &Context) -> Result<Rect, String> {
    let items = daemon_windows_above(context, crate::screen::STATUS_BAR_LAYER)?;
    let menu_bar_bottom = context.display.work_area.y;
    items
        .iter()
        .find(|item| item.max_y() <= menu_bar_bottom + 1.0 && item.width > 0.0)
        .copied()
        .ok_or_else(|| format!("no status item in the menu bar: {items:?}"))
}

/// Clicking the menu bar item opens its menu every time. The press reaches the engine
/// too, which looks up the window under the pointer while AppKit builds the menu's
/// accessibility on the main thread; a lookup that asks Accessibility about Snappy's own
/// item races it, and the daemon crashes within a few dozen openings.
#[cfg(target_os = "macos")]
pub(super) fn menu_bar_menu_opens(context: &mut Context) -> Result<Outcome, String> {
    const OPENINGS: u32 = 40;
    let item = status_item(context)?.center();
    let escape = KeyCode::new("Escape");
    for opening in 1..=OPENINGS {
        let input = &mut *context.input;
        input.pointer_down(item, Mods::NONE)?;
        input.pointer_up(item, Mods::NONE)?;
        wait_menu(context, true).map_err(|error| format!("opening {opening}: {error}"))?;
        context.input.key(&escape, Mods::NONE)?;
        wait_menu(context, false).map_err(|error| format!("opening {opening}: {error}"))?;
    }
    Ok(Outcome::default())
}

/// Waits until the daemon's menu is open, or closed when `open` is false.
#[cfg(target_os = "macos")]
fn wait_menu(context: &Context, open: bool) -> Result<(), String> {
    let started = Instant::now();
    while daemon_windows_above(context, crate::screen::POPUP_MENU_LAYER)?.is_empty() == open {
        if started.elapsed() > SETTLE_TIMEOUT {
            let change = if open { "open" } else { "close" };
            return Err(format!("the menu didn't {change}"));
        }
        pause(20);
    }
    Ok(())
}

#[cfg(not(target_os = "macos"))]
pub(super) fn menu_bar_menu_opens(_context: &mut Context) -> Result<Outcome, String> {
    Ok(Outcome::skipped(
        "Only macOS answers Accessibility requests about Snappy's own item inside the daemon.",
    ))
}

/// X11's status item is a StatusNotifierItem on the session bus, not a window. It is
/// drawn by the desktop's tray host, so this checks that the daemon registered it. On GNOME
/// on Wayland, Snappy's extension puts the item in the top bar.
#[cfg(target_os = "linux")]
pub(super) fn menu_bar_item(context: &mut Context) -> Result<Outcome, String> {
    if crate::desktop::gnome::is_session() {
        let started = Instant::now();
        while !crate::desktop::gnome::indicator_shown()? {
            if started.elapsed() > SETTLE_TIMEOUT {
                return Err("Snappy's item isn't in the top bar".to_owned());
            }
            pause(100);
        }
        return Ok(Outcome::default());
    }
    let pid = context.daemon.pid().ok_or("the daemon isn't running")?;
    let started = Instant::now();
    loop {
        let names = crate::screen::session_bus_names()?;
        let prefix = format!("org.kde.StatusNotifierItem-{pid}-");
        if let Some(name) = names.iter().find(|name| name.starts_with(&prefix)) {
            return Ok(Outcome {
                elapsed_ms: None,
                note: Some(format!("registered as {name}; no tray host runs here to draw it")),
                ..Outcome::default()
            });
        }
        if started.elapsed() > SETTLE_TIMEOUT {
            return Err(format!(
                "no StatusNotifierItem of process {pid} on the session bus"
            ));
        }
        pause(100);
    }
}

/// Opening Snappy.app again opens Snappy's window, and the app becomes the active app only
/// once that window shows. Active while it starts, it can lose the activation to the pointer's
/// events backing up, and its window then shows in front without taking clicks.
#[cfg(target_os = "macos")]
pub(super) fn app_window_activates_once_shown(context: &mut Context) -> Result<Outcome, String> {
    let daemon = context.daemon;
    daemon.open_window()?;
    let shown = wait_app_in_front(daemon);
    if shown.is_err() {
        // The runner's own screenshot comes after the window is gone.
        screenshot(&context.out.join("app_window.png"));
    }
    daemon.end_app();
    shown.map(|()| Outcome::default())
}

#[cfg(not(target_os = "macos"))]
pub(super) fn app_window_activates_once_shown(_context: &mut Context) -> Result<Outcome, String> {
    Ok(Outcome::skipped(
        "Only on macOS can Snappy's app become active before its window shows.",
    ))
}

/// Waits until Snappy's app is in front with its window on screen. Errs once the app has
/// been in front for longer than `ACTIVE_BEFORE_SHOWN_GRACE` with no window shown.
#[cfg(target_os = "macos")]
fn wait_app_in_front(daemon: &crate::session::Daemon) -> Result<(), String> {
    let started = Instant::now();
    let mut windowless_since = None;
    loop {
        let app = daemon.app_pid();
        if app.is_some() && crate::desktop::macos::frontmost_pid() == app {
            if shows_normal_window(app)? {
                return Ok(());
            }
            let since = *windowless_since.get_or_insert_with(Instant::now);
            if since.elapsed() > ACTIVE_BEFORE_SHOWN_GRACE {
                return Err("Snappy's app became the active app before its window showed".to_owned());
            }
        }
        if started.elapsed() > WINDOW_TIMEOUT {
            return Err("Snappy's window didn't come forward".to_owned());
        }
        pause(10);
    }
}

#[cfg(target_os = "macos")]
fn shows_normal_window(pid: Option<i32>) -> Result<bool, String> {
    Ok(on_screen_windows()?
        .iter()
        .any(|window| Some(window.pid) == pid && window.layer == NORMAL_LAYER))
}
