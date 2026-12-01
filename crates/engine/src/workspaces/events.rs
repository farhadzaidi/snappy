//! Reacting to what the platform reports: focus changes, windows that close, apps that
//! quit, and desktop and display changes. Windows that move are `containment`'s.

use std::future::Future;
use std::rc::Rc;
use std::time::Duration;

use snappy_core::geometry::Rect;
use snappy_core::workspace::Session;
use snappy_platform::{Platform, WindowId, WindowInfo};

use crate::log_event::LogEvent;
use crate::ops::{Cancel, Shared};
use crate::state::{DragSession, EngineState};

use super::members::{Enrolled, enroll, forget, forget_key, sync_tabs};
use super::rounds::{Purpose, submit_display_update, submit_reconcile};
use super::switching::{SwitchFocus, request_switch};

/// Wait this long for a display change to settle.
pub const DISPLAY_SETTLE: Duration = Duration::from_millis(350);
/// Retry reading displays that weren't usable yet once after this long.
const DISPLAY_RETRY: Duration = Duration::from_millis(750);
/// Longest enrolling a newly seen app's visible windows may take in all, in seconds on the
/// platform clock; an app slower than that is carried on with at its next focus change.
const DISCOVERY_BUDGET: f64 = 0.5;

// MARK: Discovery and focus

/// Why the focused window is being looked at, which says what joins and whether its
/// workspace may be followed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Discovery {
    /// Focus changed, by an app's activation or within the app; only an activation may
    /// follow a window to its workspace. The app's other visible windows join too.
    FocusChanged { by_activation: bool },
    /// Workspaces started: the focused app's visible windows join.
    Start,
    /// A switch is about to run: only the focused window joins.
    Switch,
}

/// React to the frontmost app or its focused window changing. While a workspace change runs,
/// the focused window is looked at once it's over instead, so discovery never runs between
/// its steps.
pub(crate) fn focus_changed<P: Platform + 'static>(shared: &Rc<Shared<P>>, by_activation: bool) {
    let follow = {
        let mut core = shared.core.borrow_mut();
        if !core.workspaces.is_running() {
            return;
        }
        if core.workspaces.change_running() {
            core.workspaces.discovery_owed = true;
            return;
        }
        discover_focused(&mut core, Discovery::FocusChanged { by_activation })
    };
    if let Some(target) = follow {
        request_switch(shared, &target, SwitchFocus::Workspace);
    }
}

/// Enroll the focused window, and its app's as `discovery` says. Returns a workspace to
/// switch to when an activation revealed a window of another workspace.
pub(super) fn discover_focused<P: Platform>(
    core: &mut EngineState<P>,
    discovery: Discovery,
) -> Option<String> {
    core.with_session(|core, session| discover_focused_into(core, session, discovery))
        .flatten()
}

pub(super) fn discover_focused_into<P: Platform>(
    core: &mut EngineState<P>,
    session: &mut Session,
    discovery: Discovery,
) -> Option<String> {
    let by_activation = discovery == Discovery::FocusChanged { by_activation: true };
    let siblings = discovery != Discovery::Switch;
    if core.workspaces.paused {
        return None;
    }
    let focused = match core.platform.focused_window() {
        Ok(info) => Some(info),
        Err(error) => {
            core.trace(
                LogEvent::FocusedWindowUnknown,
                || serde_json::json!({ "reason": error.to_string() }),
            );
            None
        }
    };
    // Tabs change as the user picks them, so learn the focused app's groups first: a tab
    // shown for the first time joins its group, and follows like a member when that group
    // is on another workspace. A switch learns every member's tabs right after this, the
    // focused app's among them, and never follows.
    let known = focused
        .as_ref()
        .is_some_and(|info| session.member(info.id).is_some());
    if let Some(info) = &focused
        && discovery != Discovery::Switch
    {
        sync_tabs(core, session, &[info.id]);
    }
    if let Some(info) = &focused
        && let Some(member) = session.member(info.id)
        && (known || member.workspace != session.active())
    {
        if member.workspace == session.active() {
            session.note_focus(info.id);
            if siblings && !core.workspaces.discovered.contains(&info.pid) {
                discover_rest_of_app(core, session, info);
            }
            return None;
        }
        let now = core.platform.now();
        return core
            .workspaces
            .focus
            .follow(&member.workspace, session.active(), by_activation, now)
            .map(str::to_owned);
    }

    if siblings && let Some(info) = &focused {
        discover_rest_of_app(core, session, info);
    }
    if let Some(info) = focused {
        enroll(core, session, &info);
        session.note_focus(info.id);
    }
    None
}

/// Enroll the visible windows of `info`'s app within `DISCOVERY_BUDGET`. The app counts as
/// discovered once every window is enrolled or turned down for good, so focusing a window
/// already enrolled lists it no more; until then each focus change in it carries on,
/// skipping the windows already enrolled. A window not enrolled yet getting focus lists it
/// again regardless, as the app may have opened more than that one.
fn discover_rest_of_app<P: Platform>(core: &mut EngineState<P>, session: &mut Session, info: &WindowInfo) {
    let deadline = core.platform.now() + DISCOVERY_BUDGET;
    let limit = Duration::from_secs_f64(DISCOVERY_BUDGET);
    let Ok(siblings) = core.platform.app_windows(&info.app, limit) else {
        return;
    };
    let mut answered = true;
    for sibling in &siblings {
        if core.platform.now() >= deadline {
            return;
        }
        answered &= enroll(core, session, sibling) == Enrolled::Done;
    }
    if answered {
        core.workspaces.discovered.insert(info.pid);
    }
}

/// Run `change`, a workspace change. While it runs, a window that moves is left to it
/// (`containment`) and a focus change is looked at once it's over. Then activations may follow
/// windows to their workspace again after a moment.
pub(super) async fn run_change<P: Platform, T>(shared: &Shared<P>, change: impl Future<Output = T>) -> T {
    shared.core.borrow_mut().workspaces.changing = true;
    let result = change.await;
    end_change(&mut shared.core.borrow_mut());
    result
}

fn end_change<P: Platform>(core: &mut EngineState<P>) {
    core.workspaces.changing = false;
    let now = core.platform.now();
    core.workspaces.focus.change_ended(now);
    if let Some(session) = core.workspaces.session.as_mut() {
        session.forget_moves();
    }
    if std::mem::take(&mut core.workspaces.discovery_owed) && core.workspaces.is_running() {
        discover_focused(core, Discovery::FocusChanged { by_activation: false });
        core.publish_state();
    }
}

pub(crate) fn window_destroyed<P: Platform>(core: &mut EngineState<P>, window: WindowId) {
    if core
        .with_session(|core, session| forget(core, session, window))
        .is_none()
    {
        forget_key(core, window);
    }
    core.publish_state();
}

pub(crate) fn app_terminated<P: Platform>(core: &mut EngineState<P>, pid: u32) {
    let gone: Vec<WindowId> = core
        .workspaces
        .keys
        .iter()
        .filter(|(_, key)| key.pid == pid)
        .map(|(window, _)| *window)
        .collect();
    for window in gone {
        window_destroyed(core, window);
    }
    core.workspaces.remembered.retain(|entry| entry.key.pid != pid);
    core.workspaces.carried.retain(|entry| entry.key.pid != pid);
    core.workspaces.discovered.remove(&pid);
}

// MARK: Desktops and displays

pub(crate) fn native_desktop_changed<P: Platform + 'static>(shared: &Rc<Shared<P>>) {
    let back = {
        let mut core = shared.core.borrow_mut();
        if core.workspaces.session.is_none() || core.workspaces.suspended {
            return;
        }
        let was_paused = core.workspaces.paused;
        core.workspaces.paused = !core.platform.on_managed_desktop();
        let paused = core.workspaces.paused;
        core.trace(
            LogEvent::NativeDesktop,
            || serde_json::json!({ "paused": paused }),
        );
        // Back on the managed desktop, windows are placed for the displays as they are now,
        // unless displays are still settling, whose update does it once they have.
        let back =
            was_paused && !paused && !core.workspaces.display_update_pending && use_displays(&mut core, 1);
        let now = core.platform.now();
        let active = core.workspaces.session.as_ref().map(|s| s.active().to_owned());
        let count = core.workspaces.session.as_ref().map_or(0, |s| s.members().len());
        core.diagnostics
            .record_lifecycle(now, "nativeDesktopChanged", paused, active, count);
        core.update_tray();
        core.publish_state();
        back
    };
    if back {
        submit_reconcile(shared, Purpose::Resume);
    }
}

/// Wait for the display change to settle, then place windows for the new displays, reading
/// them once more if they weren't usable yet. Until then windows the system moves are left
/// alone (`containment`), since the displays Snappy knows are out of date and the system may
/// still be moving them. A workspace change already running isn't stopped, and the update
/// waits for it, so what it was asked to do isn't lost, as on GNOME, where parking a window
/// can add a desktop and so change the work areas in the middle of a send.
pub(crate) fn displays_changed<P: Platform + 'static>(shared: &Rc<Shared<P>>) {
    shared.cancel(Cancel::AllButWorkspaceChange);
    let generation = {
        let mut core = shared.core.borrow_mut();
        // The drag no longer snaps, but the hand is still on the window, which a workspace
        // change running on leaves alone as it would while the drag went on.
        if let DragSession::Tracking { window, .. } = core.drag {
            core.protect(window);
        }
        core.end_drag();
        core.set_preview(None);
        core.workspaces.display_generation += 1;
        core.workspaces.display_update_pending = true;
        core.workspaces.display_generation
    };
    let shared = Rc::clone(shared);
    tokio::task::spawn_local(async move {
        tokio::time::sleep(DISPLAY_SETTLE).await;
        if !apply_display_change(&shared, generation, 1) {
            tokio::time::sleep(DISPLAY_RETRY).await;
            apply_display_change(&shared, generation, 2);
        }
        let deferred = {
            let mut core = shared.core.borrow_mut();
            if core.workspaces.display_update_pending {
                None
            } else {
                core.workspaces.deferred_switch.take()
            }
        };
        // A switch asked for meanwhile takes over the placing; every window it doesn't get to
        // stays marked to be looked at.
        if let Some(deferred) = deferred {
            request_switch(&shared, &deferred.target, deferred.focus);
        }
    });
}

/// Read the displays and place windows for them on the queue. Returns false when they
/// weren't usable on the first try, to try once more later; true when finished.
fn apply_display_change<P: Platform + 'static>(
    shared: &Rc<Shared<P>>,
    generation: u64,
    attempt: u32,
) -> bool {
    let update_now = {
        let mut core = shared.core.borrow_mut();
        if core.workspaces.display_generation != generation {
            return true;
        }
        core.displays = core.platform.displays();
        // On another desktop, the displays are used once Snappy is back there.
        let paused = core.workspaces.paused;
        let used = !paused && use_displays(&mut core, attempt);
        if !paused && !used && attempt == 1 {
            return false;
        }
        core.workspaces.display_update_pending = false;
        core.configure_hotkeys();
        core.prepare_overlays();
        core.refresh_marks();
        core.update_tray();
        core.publish_state();
        used && core.workspaces.is_running()
    };
    if update_now {
        submit_display_update(shared, attempt);
    }
    true
}

/// Give the session the displays as they are now, which marks every window to be looked at
/// for them, and bind the platform to them. False when the displays aren't usable yet, which
/// the next change of displays fixes; nothing changes then. Only on the managed desktop.
fn use_displays<P: Platform>(core: &mut EngineState<P>, attempt: u32) -> bool {
    let (displays, areas) = (core.display_frames(), core.work_areas());
    let usable = |rects: &[Rect]| !rects.is_empty() && rects.iter().all(|rect| rect.is_usable(1.0));
    if !usable(&displays) || !usable(&areas) {
        let (count, held) = (displays.len(), core.workspaces.containment.held());
        core.flag(LogEvent::DisplaysUpdated, || {
            serde_json::json!({ "attempt": attempt, "displays": count, "held": held, "error": "unusable" })
        });
        return false;
    }
    let bound = core.displays.clone();
    core.platform.bind(&bound);
    if let Some(session) = core.workspaces.session.as_mut() {
        session.set_displays(&areas);
    }
    true
}
