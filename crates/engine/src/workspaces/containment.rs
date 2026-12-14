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

use snappy_core::placement::bounds::CancelToken;
use snappy_core::workspace::{Goal, Left};
use snappy_platform::{Platform, WindowId};

use crate::debug_log::Level;
use crate::log_event::LogEvent;
use crate::ops::Shared;
use crate::state::EngineState;

use super::access::{Access, held_by_user};
use super::events::run_change;
use super::journal::save_journal;
use super::rounds::moved_after_last_round;
use super::visiting::{Visited, visit_now, visit_yielding};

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
    /// Windows that moved while the user had their hand on them, looked at once let go.
    in_hand: BTreeSet<WindowId>,
    /// Windows of the active workspace that may be hidden, for the look on the queue.
    to_show: BTreeSet<WindowId>,
    /// What cancels the look on the queue, while one waits.
    show_queued: Option<CancelToken>,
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
        // Hiding or showing a window the user is dragging would pull it from under the
        // pointer; it's looked at once they let go.
        let in_hand = core
            .workspaces
            .session
            .as_ref()
            .is_some_and(|session| held_by_user(&core, session, window));
        if in_hand {
            core.workspaces.containment.in_hand.insert(window);
            return;
        }
        if !core.workspaces.is_inactive(window) {
            let queue = show_if_hidden(&mut core, window);
            drop(core);
            if queue {
                submit_show(shared);
            }
            return;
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

/// The pointer was let go: look at the windows that moved while the user held them.
pub(crate) fn pointer_released<P: Platform + 'static>(shared: &Rc<Shared<P>>) {
    let released = std::mem::take(&mut shared.core.borrow_mut().workspaces.containment.in_hand);
    for window in released {
        window_moved(shared, window);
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

/// A window of the active workspace moved. One that may be hidden, as one un-minimized or
/// one a hide that landed late put away, is looked at on the queue, which shows it if a read
/// finds it hidden (core's `observe`). Until then it waits to be looked at, so a change that
/// runs first, or switching to its workspace again, shows it. Returns whether a look needs
/// to be put on the queue.
fn show_if_hidden<P: Platform>(core: &mut EngineState<P>, window: WindowId) -> bool {
    let Some(session) = core.workspaces.session.as_mut() else {
        return false;
    };
    if !session.may_be_hidden(window) {
        return false;
    }
    session.mark_unchecked(window);
    let containment = &mut core.workspaces.containment;
    containment.to_show.insert(window);
    // One look on the queue at a time takes every window that moved before it starts.
    !containment
        .show_queued
        .as_ref()
        .is_some_and(|queued| !queued.is_cancelled())
}

/// Look at the windows that may be hidden once the operation in flight is done, cancelling
/// nothing.
fn submit_show<P: Platform + 'static>(shared: &Rc<Shared<P>>) {
    let queued = shared.submit_look(|shared, cancel| async move {
        show_hidden(&shared, &cancel).await;
    });
    shared.core.borrow_mut().workspaces.containment.show_queued = Some(queued);
}

/// Visit each window that may be hidden, as a workspace change, so it honors the user's hand
/// and moves only through the queue. Moves reported meanwhile are looked at after.
async fn show_hidden<P: Platform + 'static>(shared: &Rc<Shared<P>>, cancel: &CancelToken) {
    let (windows, generation) = {
        let mut core = shared.core.borrow_mut();
        // A window that moves from now on needs another look.
        core.workspaces.containment.show_queued = None;
        let windows = std::mem::take(&mut core.workspaces.containment.to_show);
        (windows, core.workspaces.session_generation)
    };
    let moved = run_change(shared, async {
        let mut access = Access::pass(f64::INFINITY, cancel, generation);
        for window in windows {
            let visited = visit_yielding(shared, &mut access, window, Goal::Reconcile).await;
            if visited == Visited::Left(Left::Cancelled) {
                break;
            }
        }
        shared.with_session(|core, session| save_journal(core, session));
        moved_after_last_round(&shared.core.borrow())
    })
    .await;
    for window in moved {
        window_moved(shared, window);
    }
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
    containment.in_hand.remove(&window);
    containment.to_show.remove(&window);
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
