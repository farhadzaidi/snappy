//! Switching workspaces, sending windows to them, and deleting them. Each runs on the queue:
//! it changes where windows belong in core at once, then visits the windows out of step in
//! passes within a time budget, handing control back between steps. A window a change can't
//! reach stays where it is, and the user is told.

use std::collections::BTreeSet;
use std::rc::Rc;

use snappy_core::error::WindowError;
use snappy_core::placement::bounds::CancelToken;
use snappy_core::workspace::{Goal, Left, STILL_MOVING, Session, not_sent_message};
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
use super::members::{enroll, sync_tabs};
use super::rounds::{
    PassEnd, Purpose, Round, SWITCH_BUDGET_SECONDS, conclude, learn_tabs_within, retry_later, save_records,
    submit_reconcile,
};
use super::visiting::{Visited, visit_yielding};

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

/// What happens once windows are sent to another workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AfterSend {
    /// Stay, focusing the window used most recently among those left.
    Stay,
    /// Switch there too.
    Follow,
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
            Some("workspaces aren't running")
        } else if core.workspaces.paused {
            Some("paused on another desktop")
        } else if core.workspaces.display_update_pending {
            core.workspaces.deferred_switch = Some(DeferredSwitch {
                target: target.to_owned(),
                focus,
            });
            Some("waiting for displays to settle")
        } else if core.settings.workspaces.item(target).is_none() {
            Some("no such workspace")
        } else if current == target && !needs_visits(&core) {
            Some("already there")
        } else {
            None
        };
        if let Some(reason) = refused {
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

async fn switch<P: Platform + 'static>(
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
async fn focus_first<P: Platform + 'static>(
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

fn now<P: Platform>(shared: &Shared<P>) -> f64 {
    shared.core.borrow().platform.now()
}

/// The hidden tabs that went along with `windows`, by the shown tab they sit behind, for
/// the debug log.
fn tabs_along(session: &Session, windows: &[WindowId]) -> serde_json::Value {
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

/// Send the focused window to the previous or next workspace in saved order, wrapping like
/// `cycle`, and stay.
pub(crate) fn send_and_stay<P: Platform + 'static>(shared: &Rc<Shared<P>>, step: isize) {
    if let Some(target) = adjacent(shared, step) {
        send_focused(shared, &target, AfterSend::Stay);
    }
}

/// The workspace `step` away from the one being switched to, or the active one.
fn adjacent<P: Platform>(shared: &Shared<P>, step: isize) -> Option<String> {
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

/// Send the focused window to `target`, then do what `then` says. To stay, a selection is
/// sent instead of the focused window, and focus moves to the window used most recently
/// among those left, so pressing again sends that one.
pub(crate) fn send_focused<P: Platform + 'static>(shared: &Rc<Shared<P>>, target: &str, then: AfterSend) {
    let mut core = shared.core.borrow_mut();
    if !core.workspaces.is_running() {
        return;
    }
    // The send is newer than a switch held back until displays settle, and would cancel it
    // were it running.
    core.workspaces.deferred_switch = None;
    drop(core);
    let target = target.to_owned();
    shared.submit_workspace(move |shared, cancel| async move {
        run_change(&shared, send(&shared, &cancel, &target, then)).await;
    });
}

/// What a send did.
struct Sent<'a> {
    target: &'a str,
    then: AfterSend,
    /// The windows that belong to the target now.
    windows: Vec<WindowId>,
    /// The window focused after, when staying.
    focused: Option<WindowId>,
    /// What to tell the user about a window that couldn't be sent.
    failure: Option<String>,
}

/// The windows a send is for.
struct Chosen {
    windows: Vec<WindowId>,
    /// The focused window, when it's the one sent, for the debug log.
    focused: Option<WindowInfo>,
}

async fn send<P: Platform + 'static>(
    shared: &Rc<Shared<P>>,
    cancel: &CancelToken,
    target: &str,
    then: AfterSend,
) {
    let (deadline, generation) = {
        let core = shared.core.borrow();
        (
            core.platform.now() + SWITCH_BUDGET_SECONDS,
            core.workspaces.session_generation,
        )
    };
    let chosen = {
        let mut core = shared.core.borrow_mut();
        if then == AfterSend::Follow || !selection::has_windows(&mut core) {
            focused_to_send(&mut core)
        } else {
            selected_to_send(&mut core)
        }
    };
    let Some(chosen) = chosen else {
        return;
    };

    let mut access = Access::pass(deadline, cancel, generation);
    let mut round = Round::default();
    let mut sent = Sent {
        target,
        then,
        windows: Vec::new(),
        focused: None,
        failure: None,
    };
    let mut end = PassEnd::Done;
    for window in &chosen.windows {
        let visited = visit_yielding(shared, &mut access, *window, Goal::Send(target.to_owned())).await;
        let belongs = shared.with_session(|_, session| {
            session
                .member(*window)
                .is_some_and(|member| member.workspace == target)
        }) == Some(true);
        if belongs {
            sent.windows.push(*window);
        }
        if visited == Visited::Left(Left::Cancelled) {
            end = PassEnd::Cancelled;
        }
        match visited {
            Visited::Placed { moved } => round.tally.placed(*window, moved),
            Visited::Left(why) if belongs => round.tally.leave(*window, why),
            Visited::Left(why) => sent.failure = sent.failure.or(not_sent_message(why).map(str::to_owned)),
            Visited::Unsaved(error) => {
                sent.failure = Some(error.to_string());
                break;
            }
            Visited::Closed | Visited::Skipped => {}
        }
    }
    if then == AfterSend::Stay && !sent.windows.is_empty() && !cancel.is_cancelled() {
        let candidates = shared
            .with_session(|_, session| session.focus_after_send())
            .unwrap_or_default();
        let until = access.deadline() + SWITCH_BUDGET_SECONDS;
        sent.focused = focus_first(shared, &mut access, &candidates, until).await;
    }
    publish_send(shared, &chosen, &sent);

    if then == AfterSend::Follow && !sent.windows.is_empty() && !cancel.is_cancelled() {
        let now = now(shared);
        switch(shared, cancel, target, SwitchFocus::Workspace, now).await;
    } else if sent.failure.is_none() {
        conclude(shared, &round, end, Purpose::Send);
    } else if end != PassEnd::Cancelled {
        // The message about what couldn't be sent stays; what was sent and left still gets
        // its retry.
        retry_later(shared, &round, Purpose::Send);
    }
}

/// The focused window, enrolled first, when it's on the active workspace.
fn focused_to_send<P: Platform>(core: &mut EngineState<P>) -> Option<Chosen> {
    let focused = match core.platform.focused_window() {
        Ok(info) => info,
        Err(_) => {
            core.announce_error("Focus a window to send it to a workspace.");
            return None;
        }
    };
    let in_active = core.with_session(|core, session| {
        enroll(core, session, &focused);
        sync_tabs(core, session, &[focused.id]);
        session
            .member(focused.id)
            .is_some_and(|member| member.workspace == session.active())
    })?;
    if !in_active {
        core.announce_error("Focus a window on the current workspace first.");
        return None;
    }
    Some(Chosen {
        windows: vec![focused.id],
        focused: Some(focused),
    })
}

/// The selected windows on the active workspace, one per tab group.
fn selected_to_send<P: Platform>(core: &mut EngineState<P>) -> Option<Chosen> {
    let chosen = core.selection.windows.clone();
    let windows = core.with_session(|core, session| {
        sync_tabs(core, session, &chosen);
        session
            .tab_roots(&chosen)
            .into_iter()
            .filter(|root| {
                session
                    .member(*root)
                    .is_some_and(|member| member.workspace == session.active())
            })
            .collect()
    })?;
    Some(Chosen {
        windows,
        focused: None,
    })
}

/// After a send: save, log, tell the user what wasn't sent, and drop what was sent from the
/// selection and the undo histories.
fn publish_send<P: Platform>(shared: &Shared<P>, chosen: &Chosen, sent: &Sent) {
    for window in &sent.windows {
        for history in shared.histories.borrow_mut().values_mut() {
            history.forget(*window);
        }
    }
    let mut core = shared.core.borrow_mut();
    if !sent.windows.is_empty() {
        save_records(&mut core);
        let windows: Vec<u64> = sent.windows.iter().map(|window| window.0).collect();
        let tabs = core
            .workspaces
            .session
            .as_ref()
            .map(|session| tabs_along(session, &sent.windows))
            .unwrap_or_default();
        let app = chosen.focused.as_ref().map(|info| info.app.clone());
        core.trace(LogEvent::WorkspaceSend, || {
            serde_json::json!({
                "windows": windows,
                "app": app,
                "to": sent.target,
                "stay": sent.then == AfterSend::Stay,
                "focused": sent.focused.map(|window| window.0),
                "tabs": tabs,
            })
        });
    }
    if let Some(message) = &sent.failure {
        core.announce_error(message);
    }
    // A tab group goes whole, so any of its tabs selected goes too.
    let groups = core.workspaces.tab_roots(&sent.windows);
    selection::remove_groups(&mut core, &groups, "sent to another workspace");
    core.publish_state();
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
