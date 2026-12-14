//! Switching workspaces, and deleting them. Each runs on the queue: it changes where windows
//! belong in core at once, then visits the windows out of step in passes within a time
//! budget, handing control back between steps. A window a change can't reach stays where it
//! is, and the user is told.

use std::collections::BTreeSet;
use std::rc::Rc;

use snappy_core::error::WindowError;
use snappy_core::placement::bounds::CancelToken;
use snappy_core::workspace::{STILL_MOVING, Session};
use snappy_ipc::ToApp;
use snappy_platform::{Platform, WindowId, WindowInfo};

use crate::diagnostics::{PhaseClock, SwitchTiming};
use crate::log_event::LogEvent;
use crate::ops::Shared;
use crate::selection;
use crate::state::EngineState;

use super::access::{Access, apps_in_order, pid_of};
use super::containment;
use super::events::{Discovery, discover_focused_into, run_change};
use super::members::enroll;
use super::rounds::{
    PassEnd, Purpose, Round, SWITCH_BUDGET_SECONDS, conclude, learn_tabs_within, save_records,
    submit_reconcile,
};

/// What gets focus once a switch is done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SwitchFocus {
    /// The window taken along or used last on the workspace, or Snappy when there is none.
    Workspace,
    /// The app's window, which the switch was made to reveal.
    App,
}

/// A switch asked for while displays were changing, to run once they settle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DeferredSwitch {
    pub target: String,
    pub focus: SwitchFocus,
}

/// Why a switch asked for didn't run, as the debug log names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Skipped {
    NotRunning,
    Paused,
    DisplaysSettling,
    NoSuchWorkspace,
    AlreadyThere,
}

impl Skipped {
    fn name(self) -> &'static str {
        match self {
            Skipped::NotRunning => "workspaces aren't running",
            Skipped::Paused => "paused on another desktop",
            Skipped::DisplaysSettling => "waiting for displays to settle",
            Skipped::NoSuchWorkspace => "no such workspace",
            Skipped::AlreadyThere => "already there",
        }
    }
}

/// Switch to `target`, then focus what `focus` says.
pub(crate) fn request_switch<P: Platform + 'static>(
    shared: &Rc<Shared<P>>,
    target: &str,
    focus: SwitchFocus,
) {
    {
        let mut core = shared.core.borrow_mut();
        let current = core
            .workspaces
            .requested
            .clone()
            .unwrap_or_else(|| core.settings.workspaces.active_id.clone());
        let refused = if core.workspaces.session.is_none() {
            Some(Skipped::NotRunning)
        } else if core.workspaces.paused {
            Some(Skipped::Paused)
        } else if core.workspaces.display_update_pending {
            core.workspaces.deferred_switch = Some(DeferredSwitch {
                target: target.to_owned(),
                focus,
            });
            Some(Skipped::DisplaysSettling)
        } else if core.settings.workspaces.item(target).is_none() {
            Some(Skipped::NoSuchWorkspace)
        } else if current == target && !needs_visits(&core) {
            Some(Skipped::AlreadyThere)
        } else {
            None
        };
        if let Some(reason) = refused {
            let reason = reason.name();
            core.trace(
                LogEvent::WorkspaceSwitchSkipped,
                || serde_json::json!({ "to": target, "reason": reason }),
            );
            return;
        }
    }
    let requested_at = shared.core.borrow().platform.now();
    let switch_target = target.to_owned();
    shared.submit_workspace(move |shared, cancel| async move {
        run_change(
            &shared,
            switch(&shared, &cancel, &switch_target, focus, requested_at),
        )
        .await;
    });
    // After submitting, which cancels whatever was in flight and with it any earlier request.
    shared.core.borrow_mut().workspaces.requested = Some(target.to_owned());
}

/// Whether some window is out of step, so asking for the active workspace again places it.
fn needs_visits<P: Platform>(core: &EngineState<P>) -> bool {
    core.workspaces
        .session
        .as_ref()
        .is_some_and(|session| !session.needs_visit().is_empty())
}

/// What a switch committed to before moving anything.
struct Committed {
    previous: String,
    selected: Vec<WindowId>,
    along: Vec<WindowId>,
    arrived: Vec<WindowId>,
}

pub(super) async fn switch<P: Platform + 'static>(
    shared: &Rc<Shared<P>>,
    cancel: &CancelToken,
    target: &str,
    focus: SwitchFocus,
    requested_at: f64,
) {
    let (started, generation) = {
        let core = shared.core.borrow();
        (core.platform.now(), core.workspaces.session_generation)
    };
    // The first pass's time counts from when the switch starts running, discovery included.
    let deadline = started + SWITCH_BUDGET_SECONDS;
    let mut clock = PhaseClock::new(requested_at);
    let mut timing = SwitchTiming {
        queue_ms: clock.lap(started),
        ..SwitchTiming::default()
    };
    let Some(committed) = commit(
        shared,
        cancel,
        generation,
        target,
        deadline,
        &mut clock,
        &mut timing,
    )
    .await
    else {
        let mut core = shared.core.borrow_mut();
        // A cancelled switch leaves the request to the newer one, which owns it.
        if !cancel.is_cancelled() && core.workspaces.requested.as_deref() == Some(target) {
            core.workspaces.requested = None;
        }
        core.publish_state();
        return;
    };

    let mut round = Round::default();
    let mut access = Access::pass(deadline, cancel, generation);
    let first = round.pass(shared, &mut access).await;
    timing.window_ms = clock.lap(now(shared));
    if first != PassEnd::Cancelled {
        // Counted from the pass's deadline, which time spent waiting for displays moved.
        let until = access.deadline() + SWITCH_BUDGET_SECONDS;
        focus_after_switch(shared, &mut access, focus, &committed.arrived, until).await;
    }
    publish_switch(shared, target, &committed, &first, &mut clock, &mut timing);

    // Publishing saved what the first pass did; only later passes leave more to save.
    let more_passes = first == PassEnd::OutOfTime;
    let end = round.rest(shared, &access, first).await;
    let mut core = shared.core.borrow_mut();
    if more_passes {
        save_records(&mut core);
    }
    timing.total_ms = clock.total(core.platform.now());
    timing.passes = round.passes;
    timing.moved = round.tally.moved();
    timing.left = round.tally.left().len();
    let (previous, windows, total_ms, left, passes) = (
        &committed.previous,
        timing.windows,
        timing.total_ms,
        timing.left,
        timing.passes,
    );
    core.trace(LogEvent::WorkspaceSwitch, || {
        serde_json::json!({
            "from": previous, "to": target, "windows": windows, "left": left, "passes": passes,
            "totalMs": total_ms,
        })
    });
    core.diagnostics.record_switch(timing);
    drop(core);
    conclude(shared, &round, end, Purpose::Switch);
}

/// Learn the tabs the switch needs, save the new active workspace, and change where windows
/// belong. Returns `None`, having changed nothing, when the switch was cancelled, workspaces
/// stopped, or the settings couldn't be saved.
async fn commit<P: Platform + 'static>(
    shared: &Rc<Shared<P>>,
    cancel: &CancelToken,
    generation: u64,
    target: &str,
    deadline: f64,
    clock: &mut PhaseClock,
    timing: &mut SwitchTiming,
) -> Option<Committed> {
    let focused = shared.with_session(|core, session| {
        discover_focused_into(core, session, Discovery::Switch);
        core.platform.focused_window().ok().map(|info| info.pid)
    })?;
    let apps = shared.with_session(|core, session| apps_to_learn(core, session, target, focused))?;
    let read = learn_tabs_within(shared, cancel, &apps, deadline).await;
    timing.discovery_ms = clock.lap(now(shared));

    let mut core = shared.core.borrow_mut();
    let replaced = core.workspaces.session_generation != generation;
    if cancel.is_cancelled() || replaced || !core.workspaces.is_running() {
        return None;
    }
    // Saved before anything moves, so a failure changes nothing.
    if !commit_active(&mut core, target) {
        return None;
    }
    if core.workspaces.requested.as_deref() == Some(target) {
        core.workspaces.requested = None;
    }
    timing.settings_ms = clock.lap(core.platform.now());
    let selected = core.selection.windows.clone();
    core.with_session(|core, session| {
        let previous = session.active().to_owned();
        let along = taken_along(core, session, &selected, &read);
        let arrived = session.switch(target, &along);
        timing.windows = session.members().len();
        Committed {
            previous,
            selected,
            along,
            arrived,
        }
    })
}

/// The apps whose tabs a switch to `target` may act on, each once, the focused app first:
/// those of the windows in the workspace being left and the one being shown, of the selection,
/// and of every window out of step.
fn apps_to_learn<P: Platform>(
    core: &EngineState<P>,
    session: &Session,
    target: &str,
    focused: Option<u32>,
) -> Vec<u32> {
    let involved = session
        .members()
        .iter()
        .filter(|(window, member)| {
            member.workspace == session.active()
                || member.workspace == target
                || core.selection.contains(**window)
                || !session.in_step(**window)
        })
        .map(|(window, _)| *window);
    let mut apps: Vec<u32> = focused.into_iter().collect();
    apps.extend(
        apps_in_order(core, involved)
            .into_iter()
            .filter(|pid| Some(*pid) != focused),
    );
    apps
}

/// The selected windows a switch takes along. Taking a window along changes its group's
/// membership, which a later tab scan can't undo, so a window with tabs Snappy knows of goes
/// only when its app's tabs were read during this switch.
fn taken_along<P: Platform>(
    core: &EngineState<P>,
    session: &Session,
    selected: &[WindowId],
    read: &BTreeSet<u32>,
) -> Vec<WindowId> {
    selected
        .iter()
        .copied()
        .filter(|window| {
            let root = session.tab_root(*window);
            let has_tabs = root != *window || !session.tabs_behind(root).is_empty();
            !has_tabs || pid_of(core, root).is_some_and(|pid| read.contains(&pid))
        })
        .collect()
}

/// Focus what `focus` says once the first pass is over.
async fn focus_after_switch<P: Platform + 'static>(
    shared: &Rc<Shared<P>>,
    access: &mut Access,
    focus: SwitchFocus,
    arrived: &[WindowId],
    until: f64,
) {
    if focus == SwitchFocus::App {
        shared.core.borrow_mut().send_to_app(ToApp::Focus);
        return;
    }
    let candidates = shared
        .with_session(|_, session| session.focus_after_switch(arrived))
        .unwrap_or_default();
    if focus_first(shared, access, &candidates, until).await.is_none() {
        let mut core = shared.core.borrow_mut();
        if access.runs(&core) {
            core.platform.activate_self();
        }
    }
}

/// Focus the first of `candidates` that can take focus: not full screen, no sheet, not
/// minimized. Each check is a read, so apps that didn't answer are skipped and the search
/// stops at `until`, or once a newer change takes over. Returns the window focused.
pub(super) async fn focus_first<P: Platform + 'static>(
    shared: &Rc<Shared<P>>,
    access: &mut Access,
    candidates: &[WindowId],
    until: f64,
) -> Option<WindowId> {
    for window in candidates {
        if now(shared) >= until {
            return None;
        }
        let focused = shared.with_session(|core, session| {
            if !access.runs(core) {
                return None;
            }
            if !access.answers(core, *window) {
                return Some(false);
            }
            match core.platform.state(*window) {
                Ok(state) if state.movable() && !state.minimized => {
                    core.platform.focus(*window);
                    session.note_focus(*window);
                    Some(true)
                }
                Err(WindowError::NotResponding(_)) => {
                    access.not_responding(core, *window);
                    Some(false)
                }
                Ok(_) | Err(_) => Some(false),
            }
        })??;
        if focused {
            return Some(*window);
        }
        tokio::task::yield_now().await;
    }
    None
}

/// After the first pass: save, refresh shortcuts and overlays, and tell the app and the user.
/// A switch still placing windows says so quietly.
fn publish_switch<P: Platform>(
    shared: &Shared<P>,
    target: &str,
    committed: &Committed,
    first: &PassEnd,
    clock: &mut PhaseClock,
    timing: &mut SwitchTiming,
) {
    let mut core = shared.core.borrow_mut();
    save_records(&mut core);
    timing.membership_ms = clock.lap(core.platform.now());
    core.configure_hotkeys();
    core.prepare_overlays();
    timing.refresh_ms = clock.lap(core.platform.now());
    timing.succeeded = true;
    let Committed {
        selected,
        along,
        arrived,
        ..
    } = committed;
    if !selected.is_empty() {
        let windows: Vec<u64> = arrived.iter().map(|window| window.0).collect();
        let tabs = core
            .workspaces
            .session
            .as_ref()
            .map(|session| tabs_along(session, arrived))
            .unwrap_or_default();
        core.trace(LogEvent::SelectionTakenAlong, || {
            serde_json::json!({ "to": target, "windows": windows, "selected": selected.len(), "tabs": tabs })
        });
    }
    // Windows that couldn't go along stay selected, and so do windows selected meanwhile.
    if along.len() == selected.len() && !selected.is_empty() && core.selection.windows == *selected {
        selection::clear(&mut core, "taken along");
    } else if !arrived.is_empty() {
        selection::remove_groups(&mut core, arrived, "taken along");
    }
    if *first == PassEnd::OutOfTime {
        core.announce_quietly(STILL_MOVING);
    }
    containment::review(&mut core);
    core.update_tray();
    core.publish_state();
    timing.published_ms = clock.total(core.platform.now());
}

pub(super) fn now<P: Platform>(shared: &Shared<P>) -> f64 {
    shared.core.borrow().platform.now()
}

/// The hidden tabs that went along with `windows`, by the shown tab they sit behind, for
/// the debug log.
pub(super) fn tabs_along(session: &Session, windows: &[WindowId]) -> serde_json::Value {
    let groups: serde_json::Map<String, serde_json::Value> = session
        .tab_roots(windows)
        .into_iter()
        .filter_map(|root| {
            let hidden: Vec<u64> = session.tabs_behind(root).iter().map(|window| window.0).collect();
            (!hidden.is_empty()).then(|| (root.0.to_string(), serde_json::json!(hidden)))
        })
        .collect();
    serde_json::Value::Object(groups)
}

/// Save only the new active workspace.
fn commit_active<P: Platform>(core: &mut EngineState<P>, target: &str) -> bool {
    let mut next = core.settings.clone();
    next.workspaces.active_id = target.to_owned();
    match core.store.save(&next) {
        Ok(()) => {
            core.settings = next;
            true
        }
        Err(error) => {
            core.announce_error(&format!("Couldn't save the workspace selection: {error}"));
            false
        }
    }
}

/// Previous or next workspace in saved order.
pub(crate) fn cycle<P: Platform + 'static>(shared: &Rc<Shared<P>>, step: isize) {
    if let Some(target) = adjacent(shared, step) {
        request_switch(shared, &target, SwitchFocus::Workspace);
    }
}

/// The workspace `step` away from the one being switched to, or the active one.
pub(super) fn adjacent<P: Platform>(shared: &Shared<P>, step: isize) -> Option<String> {
    let core = shared.core.borrow();
    let from = core
        .workspaces
        .requested
        .clone()
        .unwrap_or_else(|| core.settings.workspaces.active_id.clone());
    core.settings
        .workspaces
        .adjacent(&from, step)
        .map(|item| item.id.clone())
}

/// Whether `info` shows on the active workspace, enrolling it first, so it can be
/// selected. Always true while workspaces don't run.
pub(crate) fn shown_on_active_workspace<P: Platform>(core: &mut EngineState<P>, info: &WindowInfo) -> bool {
    if !core.workspaces.is_running() {
        return true;
    }
    core.with_session(|core, session| {
        enroll(core, session, info);
        session.shows(info.id)
    })
    .unwrap_or(true)
}

/// Delete a workspace, moving its windows to `destination`. They're placed on the queue;
/// windows that can't move right now stay where they are, and the user is told.
pub(crate) fn remove_workspace<P: Platform + 'static>(shared: &Rc<Shared<P>>, id: &str, destination: &str) {
    {
        let mut core = shared.core.borrow_mut();
        let Some(session) = core.workspaces.session.as_mut() else {
            return;
        };
        session.remove_workspace(id, destination);
        save_records(&mut core);
        containment::review(&mut core);
    }
    submit_reconcile(shared, Purpose::Deletion);
}
