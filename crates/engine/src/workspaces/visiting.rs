//! Visiting one window: read it, let core decide, carry out at most one effect, and read it
//! back. Each step asks the adapter at most one thing, so a change can stop between them.

use std::rc::Rc;
use std::time::Duration;

use snappy_core::error::WindowError;
use snappy_core::geometry::Rect;
use snappy_core::workspace::{Goal, Left, Member, Placement, Session, WindowFacts};
use snappy_platform::{Platform, WindowId, WindowState};

use crate::ops::Shared;
use crate::state::EngineState;

use super::access::{Access, pid_of};
use super::journal::{carry_hide, write_journal};
use super::members::forget;

/// How often a change held off while displays settle looks again.
const DISPLAYS_SETTLING_CHECK: Duration = Duration::from_millis(50);

/// What a visit came to.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Visited {
    /// Where the change wants it; `moved` when it had to move.
    Placed {
        moved: bool,
    },
    Left(Left),
    /// It closed and left the session.
    Closed,
    /// No longer one the change visits: not a member any more, or a hidden tab now.
    Skipped,
    /// The journal couldn't be written, so nothing was moved, and the change stops.
    Unsaved(WindowError),
}

impl Visited {
    /// Whether the window needs nothing more from the change: placed, closed, or no longer
    /// one it visits.
    pub fn is_settled(&self) -> bool {
        matches!(self, Visited::Placed { .. } | Visited::Closed | Visited::Skipped)
    }
}

/// One window's visit, a step at a time.
pub(super) struct Visit {
    window: WindowId,
    goal: Goal,
    step: Step,
}

enum Step {
    ReadState,
    ReadFrame(WindowState),
    /// `decided_on` is the record the placement was decided from.
    Act {
        facts: WindowFacts,
        placement: Placement,
        decided_on: Member,
    },
    ReadBack {
        facts: WindowFacts,
        placement: Placement,
    },
}

impl Visit {
    pub fn new(window: WindowId, goal: Goal) -> Self {
        Self {
            window,
            goal,
            step: Step::ReadState,
        }
    }

    /// Begin again from the first read, when what was read may be out of date.
    fn start_over(&mut self) {
        self.step = Step::ReadState;
    }

    /// Take the next step. Returns what the visit came to once it's over.
    pub fn advance<P: Platform>(
        &mut self,
        core: &mut EngineState<P>,
        session: &mut Session,
        access: &mut Access,
    ) -> Option<Visited> {
        let window = self.window;
        let allowed = match self.step {
            Step::ReadState => access.admit(core, session, window),
            // A read-back only records what an effect did, which must be known whatever
            // happens next.
            Step::ReadBack { .. } => Ok(()),
            Step::ReadFrame(_) | Step::Act { .. } => access.continues(core, session, window),
        };
        if let Err(visited) = allowed {
            return Some(visited);
        }
        match std::mem::replace(&mut self.step, Step::ReadState) {
            Step::ReadState => {
                session.begin_read(window);
                match core.platform.state(window) {
                    Ok(state) => self.step = Step::ReadFrame(state),
                    Err(error) => return Some(failed(core, session, access, window, &error)),
                }
            }
            Step::ReadFrame(state) => {
                let frame = match core.platform.frame(window) {
                    Ok(frame) => frame,
                    Err(error) => return Some(failed(core, session, access, window, &error)),
                };
                let facts = facts_from(&state, frame);
                let displays = core.display_frames();
                session.observe(window, &facts, &displays);
                let placement = session.placement(window, &self.goal, &facts, &displays);
                if placement.moves()
                    && let Some(decided_on) = session.member(window).cloned()
                {
                    self.step = Step::Act {
                        facts,
                        placement,
                        decided_on,
                    };
                } else {
                    return Some(self.settle(core, session, placement, &facts));
                }
            }
            Step::Act {
                facts,
                placement,
                decided_on,
            } => {
                // Nothing about the window may have changed since core decided.
                if session.member(window) != Some(&decided_on) {
                    return Some(Visited::Left(Left::Changed));
                }
                let sent = match placement {
                    Placement::Hide(spot) => {
                        if let Some(pid) = pid_of(core, window) {
                            carry_hide(core, pid, spot);
                        }
                        if let Err(error) = self.begin(core, session, placement) {
                            return Some(Visited::Unsaved(error));
                        }
                        core.platform.hide_for_workspace(window, spot)
                    }
                    Placement::Show(origin) => core.platform.show_for_workspace(window, origin),
                    _ => Ok(()),
                };
                match sent {
                    Ok(()) => self.step = Step::ReadBack { facts, placement },
                    Err(error) => return Some(failed(core, session, access, window, &error)),
                }
            }
            Step::ReadBack { facts, placement } => {
                let read = core.platform.frame(window).and_then(|frame| {
                    // Under desktop parking only the platform can tell where the window is.
                    let on_parking_desktop = if core.capabilities.parking.moves_windows() {
                        facts.on_parking_desktop
                    } else {
                        core.platform.state(window)?.on_parking_desktop
                    };
                    Ok(WindowFacts {
                        frame,
                        on_parking_desktop,
                        ..facts
                    })
                });
                let facts = match read {
                    Ok(facts) => facts,
                    Err(error) => return Some(failed(core, session, access, window, &error)),
                };
                let displays = core.display_frames();
                if !session.read_back(window, placement, &facts, &displays) {
                    return Some(Visited::Left(Left::Refused));
                }
                return Some(Visited::Placed { moved: true });
            }
        }
        None
    }

    /// Finish a visit whose placement needs no move.
    fn settle<P: Platform>(
        &self,
        core: &mut EngineState<P>,
        session: &mut Session,
        placement: Placement,
        facts: &WindowFacts,
    ) -> Visited {
        let window = self.window;
        match placement {
            Placement::Leave(why) => return Visited::Left(why),
            Placement::RecordShown => session.record_shown(window, facts.frame),
            Placement::RecordHidden(_) => {
                if let Err(error) = self.begin(core, session, placement) {
                    return Visited::Unsaved(error);
                }
            }
            Placement::Stays | Placement::Show(_) | Placement::Hide(_) => {}
        }
        // A move reported since the state was read, as a late hide landing between the two
        // reads, may have changed what it said, so the window waits to be looked at again.
        if !session.moved_since_read(window) {
            session.mark_checked(window);
        }
        Visited::Placed { moved: false }
    }

    /// Make the records `placement` leaves before it's carried out, with the journal they
    /// make written first, so the window is never somewhere the journal can't bring it back
    /// from.
    fn begin<P: Platform>(
        &self,
        core: &mut EngineState<P>,
        session: &mut Session,
        placement: Placement,
    ) -> Result<(), WindowError> {
        let same_app = match placement {
            Placement::Hide(_) => same_app(core, session, self.window),
            _ => Vec::new(),
        };
        let begin = |next: &mut Session| next.begin(self.window, &self.goal, placement, &same_app);
        write_journal(core, &session.journal_after(self.window, begin))?;
        begin(session);
        Ok(())
    }
}

/// What a read of `window`'s state, then its frame, found.
pub(super) fn read_facts<P: Platform>(
    core: &mut EngineState<P>,
    window: WindowId,
) -> Result<WindowFacts, WindowError> {
    let state = core.platform.state(window)?;
    Ok(facts_from(&state, core.platform.frame(window)?))
}

fn facts_from(state: &WindowState, frame: Rect) -> WindowFacts {
    WindowFacts {
        frame,
        movable: state.movable(),
        minimized: state.minimized,
        on_parking_desktop: state.on_parking_desktop,
    }
}

/// A visit that couldn't read or move its window: its app didn't answer, it closed, or it
/// refused.
fn failed<P: Platform>(
    core: &mut EngineState<P>,
    session: &mut Session,
    access: &mut Access,
    window: WindowId,
    error: &WindowError,
) -> Visited {
    if matches!(error, WindowError::NotResponding(_)) {
        access.not_responding(core, window);
        Visited::Left(Left::NotResponding)
    } else if core.platform.is_closed(window) {
        forget(core, session, window);
        Visited::Closed
    } else {
        Visited::Left(Left::Refused)
    }
}

/// The other members of `window`'s process, which a hide of it may move too.
fn same_app<P: Platform>(core: &EngineState<P>, session: &Session, window: WindowId) -> Vec<WindowId> {
    let pid = pid_of(core, window);
    session
        .members()
        .keys()
        .copied()
        .filter(|member| *member != window && pid.is_some() && pid_of(core, *member) == pid)
        .collect()
}

/// Run a visit to its end without stopping, for changes that must finish at once.
pub(super) fn visit_now<P: Platform>(
    core: &mut EngineState<P>,
    session: &mut Session,
    access: &mut Access,
    window: WindowId,
    goal: Goal,
) -> Visited {
    let mut visit = Visit::new(window, goal);
    loop {
        if let Some(visited) = visit.advance(core, session, access) {
            return visited;
        }
    }
}

/// Run a visit a step at a time, handing control back between steps so that inputs and
/// events are handled meanwhile. The session stays in the engine's state between steps.
/// While displays settle it takes no step, and then starts over, since what it read and
/// decided was for the displays as they were.
pub(super) async fn visit_yielding<P: Platform>(
    shared: &Rc<Shared<P>>,
    access: &mut Access,
    window: WindowId,
    goal: Goal,
) -> Visited {
    let mut visit = Visit::new(window, goal);
    loop {
        if access.waits_for_displays(&shared.core.borrow()) {
            wait_for_displays(shared, access).await;
            visit.start_over();
        }
        let step = shared.with_session(|core, session| visit.advance(core, session, access));
        match step {
            Some(Some(visited)) => return visited,
            Some(None) => tokio::task::yield_now().await,
            None => return Visited::Left(Left::Cancelled),
        }
    }
}

/// Wait until displays have settled or the change stops running. The wait doesn't count
/// against the pass's time.
async fn wait_for_displays<P: Platform>(shared: &Shared<P>, access: &mut Access) {
    let started = shared.core.borrow().platform.now();
    loop {
        let waiting = {
            let core = shared.core.borrow();
            access.waits_for_displays(&core) && access.runs(&core)
        };
        if !waiting {
            break;
        }
        tokio::time::sleep(DISPLAYS_SETTLING_CHECK).await;
    }
    let waited = shared.core.borrow().platform.now() - started;
    access.postpone(waited);
}
