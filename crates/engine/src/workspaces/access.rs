//! What a workspace change knows while it visits windows: when its pass runs out of time,
//! whether a newer change took over, the apps that didn't answer it, and which windows it
//! may still visit.

use std::collections::BTreeSet;

use snappy_core::geometry::Rect;
use snappy_core::placement::bounds::CancelToken;
use snappy_core::workspace::{Left, Session};
use snappy_platform::{Platform, WindowId};

use crate::state::{DragSession, EngineState};

use super::visiting::Visited;

/// The default is for a change that runs to its end at once, as quitting does.
#[derive(Debug, Default)]
pub(super) struct Access {
    /// What a change on the queue checks between steps; none for one that runs at once.
    queued: Option<Queued>,
    /// Processes that didn't answer in time. Asking them again would only wait again.
    unanswered: BTreeSet<u32>,
}

/// A pass of a change on the queue, which other events and inputs run between the steps of.
#[derive(Debug, Clone)]
struct Queued {
    /// When the pass stops admitting windows, on the platform clock.
    deadline: f64,
    /// The operation's own; cancelled when a newer one takes over.
    cancel: CancelToken,
    /// The session the change began with; a session started since is another's.
    generation: u64,
    /// For a display update, the frames of the displays it places windows for.
    displays: Option<Vec<Rect>>,
}

impl Access {
    /// A pass of a queued change: it admits windows until `deadline`.
    pub fn pass(deadline: f64, cancel: &CancelToken, generation: u64) -> Self {
        Self {
            queued: Some(Queued {
                deadline,
                cancel: cancel.clone(),
                generation,
                displays: None,
            }),
            unanswered: BTreeSet::new(),
        }
    }

    /// The same change placing windows for the displays at `frames`, which stops once the
    /// platform's displays differ.
    pub fn for_displays(mut self, frames: Vec<Rect>) -> Self {
        if let Some(queued) = self.queued.as_mut() {
            queued.displays = Some(frames);
        }
        self
    }

    /// The change's next pass, with fresh time until `deadline` and every app asked again.
    pub fn next_pass(&self, deadline: f64) -> Self {
        Self {
            queued: self.queued.clone().map(|queued| Queued { deadline, ..queued }),
            unanswered: BTreeSet::new(),
        }
    }

    /// When the pass stops admitting windows, on the platform clock; never, for a change that
    /// runs at once.
    pub fn deadline(&self) -> f64 {
        self.queued
            .as_ref()
            .map_or(f64::INFINITY, |queued| queued.deadline)
    }

    /// Give the pass `seconds` more, for time it spent waiting on something other than its
    /// windows.
    pub fn postpone(&mut self, seconds: f64) {
        if let Some(queued) = self.queued.as_mut() {
            queued.deadline += seconds;
        }
    }

    /// Whether the change must hold off because displays are settling. One on the queue may
    /// have worked out positions for the displays as they were, which would land somewhere
    /// else on the new ones; one that runs at once has no events in between to wait for.
    pub fn waits_for_displays<P: Platform>(&self, core: &EngineState<P>) -> bool {
        self.queued.is_some() && core.workspaces.display_update_pending
    }

    /// Whether the pass's time is up.
    pub fn out_of_time<P: Platform>(&self, core: &EngineState<P>) -> bool {
        self.queued
            .as_ref()
            .is_some_and(|queued| core.platform.now() >= queued.deadline)
    }

    /// Whether the change may start a visit to `window` now. A visit already started isn't
    /// held to the deadline, so a window whose reads alone outlast a pass still gets placed.
    /// The deadline is checked before the displays are read, which can take a while, so a
    /// fresh pass always admits its first window.
    pub fn admit<P: Platform>(
        &self,
        core: &mut EngineState<P>,
        session: &Session,
        window: WindowId,
    ) -> Result<(), Visited> {
        self.still_on(core, session, window)?;
        if self.out_of_time(core) {
            return Err(Visited::Left(Left::OutOfTime));
        }
        self.displays_unchanged(core)?;
        if !self.answers(core, window) {
            return Err(Visited::Left(Left::NotResponding));
        }
        Ok(())
    }

    /// Whether a visit to `window` may take its next step, after handing control back since
    /// the last one.
    pub fn continues<P: Platform>(
        &self,
        core: &mut EngineState<P>,
        session: &Session,
        window: WindowId,
    ) -> Result<(), Visited> {
        self.still_on(core, session, window)?;
        self.displays_unchanged(core)
    }

    /// Whether the change still runs: not cancelled or replaced by a newer one, and
    /// workspaces neither stopped nor paused. A change that runs at once always does.
    pub fn runs<P: Platform>(&self, core: &EngineState<P>) -> bool {
        self.queued.as_ref().is_none_or(|queued| {
            // The session itself is out of the controller while a step runs on it.
            let workspaces = &core.workspaces;
            let replaced = workspaces.session_generation != queued.generation;
            let stopped = workspaces.paused || workspaces.suspended;
            !queued.cancel.is_cancelled() && !replaced && !stopped
        })
    }

    /// The checks every step makes: the change still runs, the window is still one it
    /// visits, and for a queued change, the user doesn't have their hand on the window.
    fn still_on<P: Platform>(
        &self,
        core: &EngineState<P>,
        session: &Session,
        window: WindowId,
    ) -> Result<(), Visited> {
        if !self.runs(core) {
            return Err(Visited::Left(Left::Cancelled));
        }
        if session.member(window).is_none() || session.is_hidden_tab(window) {
            return Err(Visited::Skipped);
        }
        if self.queued.is_some() && held_by_user(core, session, window) {
            return Err(Visited::Left(Left::HeldByUser));
        }
        Ok(())
    }

    /// Whether the displays are still the ones a display update read; always, for any other
    /// change. The system re-anchors every coordinate when the main display comes or goes, so
    /// a position worked out for the old displays would land somewhere else; the change of
    /// displays brings an update of its own.
    pub fn displays_unchanged<P: Platform>(&self, core: &mut EngineState<P>) -> Result<(), Visited> {
        let Some(planned) = self.queued.as_ref().and_then(|queued| queued.displays.as_ref()) else {
            return Ok(());
        };
        let current: Vec<Rect> = core
            .platform
            .displays()
            .iter()
            .map(|display| display.frame)
            .collect();
        if current == *planned {
            Ok(())
        } else {
            Err(Visited::Left(Left::Cancelled))
        }
    }

    /// `window`'s app didn't answer.
    pub fn not_responding<P: Platform>(&mut self, core: &EngineState<P>, window: WindowId) {
        if let Some(pid) = pid_of(core, window) {
            self.unanswered.insert(pid);
        }
    }

    /// Whether `window`'s app answered every question so far.
    pub fn answers<P: Platform>(&self, core: &EngineState<P>, window: WindowId) -> bool {
        pid_of(core, window).is_none_or(|pid| !self.unanswered.contains(&pid))
    }
}

/// Whether the user pressed `window`'s tab group during the operation, or is dragging it.
pub(super) fn held_by_user<P: Platform>(core: &EngineState<P>, session: &Session, window: WindowId) -> bool {
    let group = session.tab_root(window);
    let pressed = core.protected.iter().any(|held| session.tab_root(*held) == group);
    let dragged =
        matches!(&core.drag, DragSession::Tracking { window: held, .. } if session.tab_root(*held) == group);
    pressed || dragged
}

pub(super) fn pid_of<P: Platform>(core: &EngineState<P>, window: WindowId) -> Option<u32> {
    core.workspaces.keys.get(&window).map(|key| key.pid)
}

/// The processes owning `windows`, each once, in the order of their first window.
pub(super) fn apps_in_order<P: Platform>(
    core: &EngineState<P>,
    windows: impl IntoIterator<Item = WindowId>,
) -> Vec<u32> {
    let mut apps: Vec<u32> = Vec::new();
    for pid in windows.into_iter().filter_map(|window| pid_of(core, window)) {
        if !apps.contains(&pid) {
            apps.push(pid);
        }
    }
    apps
}
