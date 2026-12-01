//! Keeping parked windows hidden when their app or the system brings them back on screen.
//!
//! While displays change, the system moves windows and the displays Snappy knows are out of
//! date, so a window revealed then is left to the display update, which parks every window
//! again against the final displays. Otherwise a revealed window is parked again at once.
//! One that won't hide is tried once more a moment later, and only one still showing after
//! that is reported, with what the user can do about it.

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::time::Duration;

use snappy_core::error::WindowError;
use snappy_core::workspace::{Goal, is_parked};
use snappy_platform::{Platform, WindowId};

use crate::debug_log::Level;
use crate::log_event::LogEvent;
use crate::ops::Shared;
use crate::state::EngineState;

use super::access::Access;
use super::journal::save_journal;
use super::visiting::{Visited, visit_now};

/// Park a revealed window again at most this often, in seconds.
const CONTAINMENT_INTERVAL: f64 = 1.0;
/// Try a window that wouldn't hide once more after this long.
pub const CONTAINMENT_RETRY: Duration = Duration::from_secs(1);

/// What containment is waiting on, and what it has told the user.
#[derive(Default)]
pub(crate) struct Containment {
    /// When each window was last parked again.
    tried_at: BTreeMap<WindowId, f64>,
    /// Windows revealed while displays settled, which the display update parks again.
    held: BTreeSet<WindowId>,
    /// Windows that wouldn't hide, waiting to be tried once more.
    retrying: BTreeSet<WindowId>,
    /// Windows still showing after their retry.
    showing: BTreeSet<WindowId>,
    /// The status that tells the user about `showing`.
    notice: Option<u64>,
}

impl Containment {
    /// How many windows were revealed while displays settled.
    pub fn held(&self) -> usize {
        self.held.len()
    }
}

/// What one try at hiding a window again came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    /// Hidden already, or not a window of a workspace that isn't showing.
    Hidden,
    HiddenAgain,
    Showing,
}

/// A window moved: park it again when it belongs to a workspace that isn't showing, and show
/// it again when it's hidden though its workspace shows.
pub(crate) fn window_moved<P: Platform + 'static>(shared: &Rc<Shared<P>>, window: WindowId) {
    let outcome = {
        let mut core = shared.core.borrow_mut();
        let workspaces = &core.workspaces;
        if !workspaces.is_running() || workspaces.is_hidden_tab(window) {
            return;
        }
        if workspaces.change_running() {
            return leave_to_change(&mut core, window);
        }
        if !core.platform.on_managed_desktop() {
            return;
        }
        // Where a window shows can't be judged against displays that are going out of date;
        // the display update looks at every window once they settle.
        if core.workspaces.display_update_pending {
            if core.workspaces.is_inactive(window) {
                core.workspaces.containment.held.insert(window);
            }
            return;
        }
        if !core.workspaces.is_inactive(window) {
            return show_if_hidden(&mut core, window);
        }
        let now = core.platform.now();
        let containment = &core.workspaces.containment;
        let recently = containment
            .tried_at
            .get(&window)
            .is_some_and(|at| now - at < CONTAINMENT_INTERVAL);
        if recently || containment.retrying.contains(&window) {
            return;
        }
        attempt(&mut core, window, 1)
    };
    if outcome == Outcome::Showing {
        retry_later(shared, vec![window]);
    }
}

/// While a change runs, a window that moved is only marked to be looked at again: by the
/// change if it hasn't visited it since, else after it. Snappy's own moves are reported
/// meanwhile too, and a visit outside the change would ignore what it honors, such as a
/// window the user has their hand on.
fn leave_to_change<P: Platform>(core: &mut EngineState<P>, window: WindowId) {
    if let Some(session) = core.workspaces.session.as_mut() {
        session.mark_moved(window);
    }
}

/// A window of the active workspace moved. One recorded hidden, as when it's un-minimized,
/// is shown. One recorded shown that a hide was ever sent to may have been hidden by that
/// hide landing late; one read tells, and it's shown again if so. One that can't be read or
/// shown waits to be looked at again, so the next change, or switching to its workspace
/// again, shows it.
fn show_if_hidden<P: Platform>(core: &mut EngineState<P>, window: WindowId) {
    let Some(member) = core
        .workspaces
        .session
        .as_ref()
        .and_then(|session| session.member(window))
    else {
        return;
    };
    let hidden = if member.parked.is_some() {
        Ok(true)
    } else if member.pending.is_empty() {
        Ok(false)
    } else {
        looks_hidden(core, window)
    };
    if hidden == Ok(false) {
        return;
    }
    core.with_session(|core, session| {
        let shown = hidden.is_ok()
            && visit_now(core, session, &mut Access::default(), window, Goal::Reconcile).is_settled();
        if !shown {
            session.mark_unchecked(window);
        }
        save_journal(core, session);
    });
}

/// Whether `window` looks hidden now: on the parking desktop, or showing at most a sliver.
fn looks_hidden<P: Platform>(core: &mut EngineState<P>, window: WindowId) -> Result<bool, WindowError> {
    let policy = core.capabilities.parking;
    if !policy.moves_windows() {
        return Ok(core.platform.state(window)?.on_parking_desktop);
    }
    let displays = core.display_frames();
    Ok(is_parked(policy, core.platform.frame(window)?, &displays, false))
}

/// The display update parked every window again, so none is left revealed.
pub(super) fn all_hidden<P: Platform>(core: &mut EngineState<P>) {
    let containment = &mut core.workspaces.containment;
    containment.held.clear();
    containment.showing.clear();
    withdraw_notice(core);
}

/// Stop reporting windows that no longer belong to a workspace that isn't showing, such as
/// after a switch to theirs, and take the notice back once none is left.
pub(super) fn review<P: Platform>(core: &mut EngineState<P>) {
    let workspaces = &core.workspaces;
    let still: BTreeSet<WindowId> = workspaces
        .containment
        .showing
        .iter()
        .copied()
        .filter(|window| workspaces.is_inactive(*window))
        .collect();
    core.workspaces.containment.showing = still;
    if core.workspaces.containment.showing.is_empty() {
        withdraw_notice(core);
    }
}

/// A window closed.
pub(super) fn forget<P: Platform>(core: &mut EngineState<P>, window: WindowId) {
    let containment = &mut core.workspaces.containment;
    containment.tried_at.remove(&window);
    containment.held.remove(&window);
    containment.retrying.remove(&window);
    stop_reporting(core, window);
}

/// Try `windows` once more after `CONTAINMENT_RETRY`, and tell the user about those still
/// showing then.
pub(super) fn retry_later<P: Platform + 'static>(shared: &Rc<Shared<P>>, windows: Vec<WindowId>) {
    if windows.is_empty() {
        return;
    }
    shared
        .core
        .borrow_mut()
        .workspaces
        .containment
        .retrying
        .extend(&windows);
    let shared = Rc::clone(shared);
    tokio::task::spawn_local(async move {
        tokio::time::sleep(CONTAINMENT_RETRY).await;
        let mut core = shared.core.borrow_mut();
        let mut showing = false;
        for window in windows {
            // Closed meanwhile, or left for the display update or a resume to hide.
            if !core.workspaces.containment.retrying.remove(&window) || !core.workspaces.is_running() {
                continue;
            }
            if core.workspaces.change_running() {
                leave_to_change(&mut core, window);
                continue;
            }
            if core.workspaces.display_update_pending {
                core.workspaces.containment.held.insert(window);
                continue;
            }
            if attempt(&mut core, window, 2) == Outcome::Showing {
                core.workspaces.containment.showing.insert(window);
                showing = true;
            }
        }
        if showing {
            post_notice(&mut core);
        }
    });
}

/// Park `window` again where the current displays put parked windows, and log the outcome.
/// `attempt` counts the tries for this reveal.
fn attempt<P: Platform>(core: &mut EngineState<P>, window: WindowId, attempt: u32) -> Outcome {
    let now = core.platform.now();
    let tried = core.with_session(|core, session| {
        core.workspaces.containment.tried_at.insert(window, now);
        let visited = visit_now(core, session, &mut Access::default(), window, Goal::Reconcile);
        save_journal(core, session);
        (visited, session.active().to_owned(), session.members().len())
    });
    let Some((visited, active, count)) = tried else {
        return Outcome::Hidden;
    };

    let (outcome, error) = match visited {
        Visited::Placed { moved: true } => {
            core.diagnostics
                .record_lifecycle(now, "containedRevealedWindow", false, Some(active), count);
            (Outcome::HiddenAgain, None)
        }
        Visited::Placed { moved: false } | Visited::Closed | Visited::Skipped => (Outcome::Hidden, None),
        Visited::Left(why) => (Outcome::Showing, Some(why.name().to_owned())),
        Visited::Unsaved(error) => (Outcome::Showing, Some(error.to_string())),
    };
    if outcome != Outcome::Showing {
        stop_reporting(core, window);
    }
    log_attempt(core, window, attempt, outcome, error);
    outcome
}

/// Record a try that moved a window or failed to, with its app's identifier.
fn log_attempt<P: Platform>(
    core: &mut EngineState<P>,
    window: WindowId,
    attempt: u32,
    outcome: Outcome,
    error: Option<String>,
) {
    let (label, level) = match (outcome, attempt) {
        (Outcome::Hidden, _) => return,
        (Outcome::HiddenAgain, _) => ("hiddenAgain", Level::Info),
        (Outcome::Showing, 1) => ("retrying", Level::Warn),
        (Outcome::Showing, _) => ("stillShowing", Level::Warn),
    };
    // Looking the app up lists every window, so only while the log is on.
    if !core.debug.is_on() {
        return;
    }
    let app = core
        .platform
        .all_windows()
        .into_iter()
        .find(|info| info.id == window)
        .map(|info| info.app);
    core.log(level, LogEvent::Containment, || {
        let mut details = serde_json::json!({
            "window": window.0,
            "app": app,
            "attempt": attempt,
            "outcome": label,
        });
        if let Some(error) = error {
            details["error"] = serde_json::json!(error);
        }
        details
    });
}

/// Tell the user which workspace's windows won't stay hidden, and how to hide them.
fn post_notice<P: Platform>(core: &mut EngineState<P>) {
    let Some(session) = core.workspaces.session.as_ref() else {
        return;
    };
    let showing = &core.workspaces.containment.showing;
    let workspaces: BTreeSet<&str> = showing
        .iter()
        .filter_map(|window| session.member(*window))
        .map(|member| member.workspace.as_str())
        .collect();
    let names: Vec<&str> = workspaces
        .iter()
        .filter_map(|id| core.settings.workspaces.item(id))
        .map(|workspace| workspace.name.as_str())
        .collect();
    let message = still_showing_message(&names, showing.len());
    core.announce_error(&message);
    core.workspaces.containment.notice = core.status().map(|status| status.id);
}

fn still_showing_message(workspaces: &[&str], windows: usize) -> String {
    match (workspaces, windows) {
        ([workspace], 1) => {
            format!("A window from {workspace} won't stay hidden; switch there and back to hide it.")
        }
        ([workspace], _) => {
            format!("Windows from {workspace} won't stay hidden; switch there and back to hide them.")
        }
        _ => "Windows from other workspaces won't stay hidden; switch to each and back to hide them."
            .to_owned(),
    }
}

/// `window` no longer needs reporting; take the notice back once no window does.
fn stop_reporting<P: Platform>(core: &mut EngineState<P>, window: WindowId) {
    let containment = &mut core.workspaces.containment;
    containment.showing.remove(&window);
    if containment.showing.is_empty() {
        withdraw_notice(core);
    }
}

/// Clear the notice while it is still the current status, the way a quiet status clears
/// an error.
fn withdraw_notice<P: Platform>(core: &mut EngineState<P>) {
    let Some(notice) = core.workspaces.containment.notice.take() else {
        return;
    };
    if core.status().is_some_and(|status| status.id == notice) {
        core.announce_quietly("Every window from another workspace is hidden.");
    }
}

#[cfg(test)]
mod tests {
    use super::still_showing_message;

    #[test]
    fn the_notice_names_the_one_workspace_and_counts_its_windows() {
        assert_eq!(
            still_showing_message(&["Workspace 2"], 1),
            "A window from Workspace 2 won't stay hidden; switch there and back to hide it."
        );
        assert_eq!(
            still_showing_message(&["Workspace 2"], 2),
            "Windows from Workspace 2 won't stay hidden; switch there and back to hide them."
        );
    }

    #[test]
    fn the_notice_about_several_workspaces_names_none() {
        assert_eq!(
            still_showing_message(&["Workspace 2", "Workspace 3"], 2),
            "Windows from other workspaces won't stay hidden; switch to each and back to hide them."
        );
    }
}
