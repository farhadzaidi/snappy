//! Workspace changes on the queue, carried out in passes and rounds
//! (docs/engine.md, "Workspace changes in passes").

use std::collections::BTreeSet;
use std::rc::Rc;
use std::time::Duration;

use snappy_core::error::WindowError;
use snappy_core::placement::bounds::CancelToken;
use snappy_core::workspace::{Cause, Goal, Left, STILL_MOVING, Session, Tally};
use snappy_platform::{Platform, WindowId};

use crate::log_event::LogEvent;
use crate::ops::Shared;
use crate::state::EngineState;

use super::access::{Access, apps_in_order, held_by_user};
use super::containment;
use super::events::run_change;
use super::journal::save_journal;
use super::members::learn_app_tabs;
use super::recovery::save_membership;
use super::visiting::{Visited, visit_yielding};

/// How long a pass of a workspace change admits windows, in seconds on the platform clock.
/// Soft: a window already being placed is finished, and later passes carry on with the rest.
pub const SWITCH_BUDGET_SECONDS: f64 = 1.0;
/// How long after a change the windows it left for a reason worth retrying are tried once
/// more, in seconds.
pub const CATCH_UP_DELAY_SECONDS: f64 = 1.0;

/// How a pass ended.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum PassEnd {
    /// Every window it could visit was visited.
    Done,
    /// Its time ran out with windows still to visit.
    OutOfTime,
    /// A newer change took over, or workspaces stopped.
    Cancelled,
    /// The journal couldn't be written; nothing more moves.
    Unsaved(WindowError),
}

/// The visits of one round: what each window came to, and which were visited.
#[derive(Debug, Default)]
pub(super) struct Round {
    pub tally: Tally,
    pub passes: usize,
    visited: BTreeSet<WindowId>,
}

impl Round {
    /// One pass with `access`, visiting the windows out of step that this round hasn't
    /// visited yet. A window whose app didn't answer earlier in the pass is left without
    /// asking, and isn't counted as visited, so a later pass asks its app once more.
    pub async fn pass<P: Platform + 'static>(
        &mut self,
        shared: &Rc<Shared<P>>,
        access: &mut Access,
    ) -> PassEnd {
        self.passes += 1;
        let mut skipped = BTreeSet::new();
        loop {
            let next = shared.with_session(|_, session| {
                session
                    .needs_visit()
                    .into_iter()
                    .find(|window| !self.visited.contains(window) && !skipped.contains(window))
            });
            let window = match next {
                None => return PassEnd::Cancelled,
                Some(None) => return PassEnd::Done,
                Some(Some(window)) => window,
            };
            if !access.answers(&shared.core.borrow(), window) {
                self.tally.leave(window, Left::NotResponding);
                skipped.insert(window);
                continue;
            }
            match visit_yielding(shared, access, window, Goal::Reconcile).await {
                Visited::Left(Left::OutOfTime) => {
                    self.tally.leave(window, Left::OutOfTime);
                    return PassEnd::OutOfTime;
                }
                Visited::Left(Left::Cancelled) => return PassEnd::Cancelled,
                Visited::Unsaved(error) => return PassEnd::Unsaved(error),
                Visited::Placed { moved } => self.tally.placed(window, moved),
                Visited::Left(why) => self.tally.leave(window, why),
                Visited::Closed | Visited::Skipped => {}
            }
            self.visited.insert(window);
        }
    }

    /// Count `window` as visited by this round, by a visit made outside its passes, so they
    /// don't visit it again.
    pub fn note_visited(&mut self, window: WindowId) {
        self.visited.insert(window);
    }

    /// Carry on after a pass that ran out of time: passes with fresh time until every window
    /// was visited once. Each pass admits at least one window, so this ends.
    pub async fn rest<P: Platform + 'static>(
        &mut self,
        shared: &Rc<Shared<P>>,
        first: &Access,
        mut end: PassEnd,
    ) -> PassEnd {
        while end == PassEnd::OutOfTime {
            let mut access = first.next_pass(deadline_from_now(shared));
            end = self.pass(shared, &mut access).await;
            tokio::task::yield_now().await;
        }
        end
    }
}

/// Learn the tabs of `apps`, one at a time with control handed back between them, until
/// `deadline`. Returns the apps whose tabs were read.
pub(super) async fn learn_tabs_within<P: Platform + 'static>(
    shared: &Rc<Shared<P>>,
    cancel: &CancelToken,
    apps: &[u32],
    deadline: f64,
) -> BTreeSet<u32> {
    let mut read = BTreeSet::new();
    for pid in apps {
        if cancel.is_cancelled() || shared.core.borrow().platform.now() >= deadline {
            break;
        }
        if shared.with_session(|core, session| learn_app_tabs(core, session, *pid)) == Some(true) {
            read.insert(*pid);
        }
        tokio::task::yield_now().await;
    }
    read
}

/// When a pass starting now runs out of time.
pub(super) fn deadline_from_now<P: Platform>(shared: &Shared<P>) -> f64 {
    shared.core.borrow().platform.now() + SWITCH_BUDGET_SECONDS
}

/// What a workspace change is for, which says what's logged after its round, where windows
/// of other workspaces that won't hide are reported, and whether what it leaves is tried
/// once more.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Purpose {
    /// Windows placed for new displays, after this many tries at reading usable ones.
    Displays { attempt: u32 },
    /// Live control came back, or Snappy is back on its desktop.
    Resume,
    /// A workspace was deleted.
    Deletion,
    /// Another try at the windows a change for this cause left.
    CatchUp(Cause),
    /// A switch.
    Switch,
    /// Windows sent to another workspace.
    Send,
}

impl Purpose {
    /// What the change was for, as its message about windows left says.
    fn cause(self) -> Cause {
        match self {
            Purpose::Displays { .. } => Cause::Displays,
            Purpose::Resume => Cause::Resume,
            Purpose::Deletion => Cause::Deletion,
            Purpose::CatchUp(cause) => cause,
            Purpose::Switch => Cause::Switch,
            Purpose::Send => Cause::Send,
        }
    }
}

/// Run a round of visits on the queue for a change already made to the session, then try
/// what it left once more a moment later, and report.
pub(super) fn submit_reconcile<P: Platform + 'static>(shared: &Rc<Shared<P>>, purpose: Purpose) {
    shared.submit_workspace(move |shared, cancel| async move {
        reconcile(&shared, &cancel, purpose).await;
    });
}

/// Run a round for new displays once the workspace change in flight, if any, is done, rather
/// than cancel it: what a switch or a send was asked to do lives only in it, while every
/// window the displays changed stays marked to be looked at whichever runs first.
pub(super) fn submit_display_update<P: Platform + 'static>(shared: &Rc<Shared<P>>, attempt: u32) {
    shared.submit_after_workspace_change(move |shared, cancel| async move {
        reconcile(&shared, &cancel, Purpose::Displays { attempt }).await;
    });
}

/// Run a round as a workspace change, then look at the windows that moved after their visit
/// in it as moves are looked at while no change runs.
async fn reconcile<P: Platform + 'static>(shared: &Rc<Shared<P>>, cancel: &CancelToken, purpose: Purpose) {
    for window in run_change(shared, visit_round(shared, cancel, purpose)).await {
        containment::window_moved(shared, window);
    }
}

/// A round of visits for `purpose`. Returns the windows to look at once the change is over.
async fn visit_round<P: Platform + 'static>(
    shared: &Rc<Shared<P>>,
    cancel: &CancelToken,
    purpose: Purpose,
) -> Vec<WindowId> {
    let generation = shared.core.borrow().workspaces.session_generation;
    let deadline = deadline_from_now(shared);
    let apps = shared
        .with_session(|core, session| apps_out_of_step(core, session))
        .unwrap_or_default();
    learn_tabs_within(shared, cancel, &apps, deadline).await;
    let mut round = Round::default();
    let mut access = Access::pass(deadline, cancel, generation);
    if let Purpose::Displays { .. } = purpose {
        access = access.for_displays(shared.core.borrow().display_frames());
    }
    let first = round.pass(shared, &mut access).await;
    let mut end = round.rest(shared, &access, first).await;
    let revealed = {
        let mut core = shared.core.borrow_mut();
        // The displays may have changed during the last window's last step.
        if access.displays_unchanged(&mut core).is_err() {
            end = PassEnd::Cancelled;
        }
        log_round(&mut core, purpose, &round, &end);
        match purpose {
            // What stopped a display update places windows and saves for itself; what this one
            // saw may belong to displays that are gone already.
            Purpose::Displays { .. } if end == PassEnd::Cancelled => Vec::new(),
            Purpose::Displays { .. } => {
                save_records(&mut core);
                containment::all_hidden(&mut core);
                take_revealed(&core, &mut round.tally)
            }
            _ => {
                save_records(&mut core);
                Vec::new()
            }
        }
    };
    containment::retry_later(shared, revealed);
    let moved = match (purpose, &end) {
        (Purpose::CatchUp(_), PassEnd::Done | PassEnd::OutOfTime) => {
            moved_after_last_round(&shared.core.borrow())
        }
        _ => Vec::new(),
    };
    conclude(shared, &round, end, purpose);
    moved
}

/// The apps owning windows out of step, each once, whose tabs a round learns first.
fn apps_out_of_step<P: Platform>(core: &EngineState<P>, session: &Session) -> Vec<u32> {
    apps_in_order(core, session.needs_visit())
}

/// Windows of workspaces that aren't showing that a display change left showing go to
/// containment, which tries once more and tells the user which workspace they're from. One
/// left because the user has their hand on it waits for the next change instead, as it would
/// after any other.
fn take_revealed<P: Platform>(core: &EngineState<P>, tally: &mut Tally) -> Vec<WindowId> {
    let Some(session) = core.workspaces.session.as_ref() else {
        return Vec::new();
    };
    let revealed: Vec<WindowId> = tally
        .left()
        .iter()
        .filter(|(window, why)| **why != Left::HeldByUser && session.is_inactive(**window))
        .map(|(window, _)| *window)
        .collect();
    for window in &revealed {
        tally.placed(*window, false);
    }
    revealed
}

fn log_round<P: Platform>(core: &mut EngineState<P>, purpose: Purpose, round: &Round, end: &PassEnd) {
    let (moved, left, passes) = (round.tally.moved(), round.tally.left().len(), round.passes);
    match purpose {
        Purpose::Displays { attempt } => {
            let (displays, held) = (core.displays.len(), core.workspaces.containment.held());
            let stopped = *end == PassEnd::Cancelled;
            core.trace(LogEvent::DisplaysUpdated, || {
                serde_json::json!({
                    "attempt": attempt, "displays": displays, "moved": moved, "left": left,
                    "passes": passes, "held": held, "stopped": stopped,
                })
            });
        }
        Purpose::Resume => {
            let active = core.settings.workspaces.active_id.clone();
            core.trace(
                LogEvent::WorkspacesResumed,
                || serde_json::json!({ "active": active, "moved": moved, "left": left, "passes": passes }),
            );
        }
        Purpose::Deletion | Purpose::CatchUp(_) | Purpose::Switch | Purpose::Send => {}
    }
}

/// Save the journal and membership, which describe what the change committed whether or not
/// it finished.
pub(super) fn save_records<P: Platform>(core: &mut EngineState<P>) {
    core.with_session(|core, session| {
        save_journal(core, session);
        save_membership(core, session);
    });
}

/// After a round for `purpose`: one more round a moment later (`retry_later`), else report
/// what's left. A cancelled change reports nothing; the newer one does.
pub(super) fn conclude<P: Platform + 'static>(
    shared: &Rc<Shared<P>>,
    round: &Round,
    end: PassEnd,
    purpose: Purpose,
) {
    match end {
        PassEnd::Cancelled => {}
        PassEnd::Unsaved(error) => shared.core.borrow_mut().announce_error(&error.to_string()),
        PassEnd::Done | PassEnd::OutOfTime => {
            if !retry_later(shared, round, purpose) {
                report(&mut shared.core.borrow_mut(), &round.tally, purpose.cause());
            }
        }
    }
}

/// One more round a moment later for the windows `round` left for a reason worth retrying or
/// that moved after their visit, unless it was that round already. Returns whether there's
/// one.
pub(super) fn retry_later<P: Platform + 'static>(
    shared: &Rc<Shared<P>>,
    round: &Round,
    purpose: Purpose,
) -> bool {
    let moved_since = !moved_since_visited(&shared.core.borrow()).is_empty();
    let catching_up = matches!(purpose, Purpose::CatchUp(_));
    let retry = !catching_up && (!round.tally.retried().is_empty() || moved_since);
    if retry {
        catch_up_later(shared, purpose.cause());
    }
    retry
}

/// The windows reported moved during the change that weren't looked at after the move.
fn moved_since_visited<P: Platform>(core: &EngineState<P>) -> Vec<WindowId> {
    core.workspaces
        .session
        .as_ref()
        .map(Session::moved_since_visited)
        .unwrap_or_default()
}

/// No round follows the last one, so the windows that moved after their visit in it are
/// looked at as moves are while no change runs, except one the user has their hand on, which
/// waits for the next change.
pub(super) fn moved_after_last_round<P: Platform>(core: &EngineState<P>) -> Vec<WindowId> {
    let Some(session) = core.workspaces.session.as_ref() else {
        return Vec::new();
    };
    moved_since_visited(core)
        .into_iter()
        .filter(|window| !held_by_user(core, session, *window))
        .collect()
}

/// Tell the user what was left where it was, if anything; a status saying windows were still
/// moving is taken back once nothing is left.
pub(super) fn report<P: Platform>(core: &mut EngineState<P>, tally: &Tally, cause: Cause) {
    let active = core.settings.workspaces.active_id.clone();
    let name = core
        .settings
        .workspaces
        .item(&active)
        .map_or(active.as_str(), |workspace| workspace.name.as_str());
    match tally.message(cause, name) {
        Some(message) => core.announce_error(&message),
        None => {
            if core.status().is_some_and(|status| status.message == STILL_MOVING) {
                core.dismiss_status();
            }
        }
    }
}

/// Try the windows left once more after `CATCH_UP_DELAY_SECONDS`, once the operation running
/// then, if any, is done, which it doesn't cancel. A newer workspace change running then
/// visits what's out of step itself, and reports.
fn catch_up_later<P: Platform + 'static>(shared: &Rc<Shared<P>>, cause: Cause) {
    let shared = Rc::clone(shared);
    tokio::task::spawn_local(async move {
        tokio::time::sleep(Duration::from_secs_f64(CATCH_UP_DELAY_SECONDS)).await;
        if shared.core.borrow().workspaces.is_running() {
            shared.submit_catch_up(move |shared, cancel| async move {
                reconcile(&shared, &cancel, Purpose::CatchUp(cause)).await;
            });
        }
    });
}
