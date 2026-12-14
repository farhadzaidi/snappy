//! Sending windows to another workspace: the focused window, or the selection, hidden for
//! the target workspace on the queue, staying or following them there.

use std::rc::Rc;

use snappy_core::placement::bounds::CancelToken;
use snappy_core::workspace::{Goal, Left, not_sent_message};
use snappy_platform::{Platform, WindowId, WindowInfo};

use crate::log_event::LogEvent;
use crate::ops::Shared;
use crate::selection;
use crate::state::EngineState;

use super::access::Access;
use super::events::run_change;
use super::members::{enroll, sync_tabs};
use super::rounds::{PassEnd, Purpose, Round, SWITCH_BUDGET_SECONDS, conclude, retry_later, save_records};
use super::switching::{SwitchFocus, adjacent, focus_first, now, switch, tabs_along};
use super::visiting::{Visited, visit_yielding};

/// What happens once windows are sent to another workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AfterSend {
    /// Stay, focusing the window used most recently among those left.
    Stay,
    /// Switch there too.
    Follow,
}

/// Send the focused window to the previous or next workspace in saved order, wrapping like
/// `cycle`, and stay.
pub(crate) fn send_and_stay<P: Platform + 'static>(shared: &Rc<Shared<P>>, step: isize) {
    if let Some(target) = adjacent(shared, step) {
        send_focused(shared, &target, AfterSend::Stay);
    }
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
    let mut unsaved = false;
    for window in &chosen.windows {
        let visited = visit_yielding(shared, &mut access, *window, Goal::Send(target.to_owned())).await;
        round.note_visited(*window);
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
                unsaved = true;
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
        return;
    }
    // The send cancelled whatever change ran or waited, a switch or a display update, whose
    // windows not yet visited are still out of step; the send's round finishes them.
    let behind = shared.with_session(|_, session| !session.needs_visit().is_empty()) == Some(true);
    if !unsaved && end == PassEnd::Done && behind {
        let first = round.pass(shared, &mut access).await;
        end = round.rest(shared, &access, first).await;
        save_records(&mut shared.core.borrow_mut());
    }
    match (&sent.failure, &end) {
        (None, _) | (Some(_), PassEnd::Unsaved(_)) => conclude(shared, &round, end, Purpose::Send),
        (Some(_), PassEnd::Cancelled) => {}
        // The message about what couldn't be sent stays; what was left still gets its retry.
        (Some(_), PassEnd::Done | PassEnd::OutOfTime) => {
            retry_later(shared, &round, Purpose::Send);
        }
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
