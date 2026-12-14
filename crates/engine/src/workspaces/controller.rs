//! What the engine keeps about running workspaces between events.

use std::collections::{BTreeMap, BTreeSet};

use snappy_core::keys::Os;
use snappy_core::workspace::{FocusPolicy, Session};
use snappy_platform::{Platform, RecoveryKey, WindowId};

use crate::ops::Shared;
use crate::state::EngineState;

use super::containment::Containment;
use super::recovery::SavedWindow;
use super::switching::DeferredSwitch;

#[derive(Default)]
pub(crate) struct WorkspaceController {
    pub session: Option<Session>,
    /// Counts the sessions started and stopped, so a queued change can tell the session it
    /// began with is over.
    pub session_generation: u64,
    /// A workspace change runs (`events::run_change`).
    pub(super) changing: bool,
    /// Focus changed while a change ran; the window focused is looked at once it's over.
    pub discovery_owed: bool,
    /// Apps whose visible windows have all been enrolled.
    pub discovered: BTreeSet<u32>,
    /// On another native desktop.
    pub paused: bool,
    /// Live control went away; nothing moves until it returns (`resume`).
    pub suspended: bool,
    pub focus: FocusPolicy,
    pub keys: BTreeMap<WindowId, RecoveryKey>,
    pub remembered: Vec<SavedWindow>,
    /// Journal entries with pending spots that a previous run left for windows that haven't
    /// joined the session, kept in every journal written until they join or close.
    pub carried: Vec<SavedWindow>,
    pub containment: Containment,
    /// Displays changed and haven't settled yet.
    pub display_update_pending: bool,
    pub(super) display_generation: u64,
    /// A switch on its way; previous/next count from here.
    pub requested: Option<String>,
    /// A switch asked for while displays were changing, run once they settle.
    pub deferred_switch: Option<DeferredSwitch>,
}

impl WorkspaceController {
    pub fn is_running(&self) -> bool {
        self.session.is_some() && !self.paused && !self.suspended
    }

    /// Whether a workspace change runs, which windows that move and focus changes wait for.
    pub fn change_running(&self) -> bool {
        self.changing
    }

    pub fn window_count(&self, workspace: &str) -> usize {
        self.session
            .as_ref()
            .map_or(0, |session| session.window_count(workspace))
    }

    pub fn is_inactive(&self, window: WindowId) -> bool {
        self.session
            .as_ref()
            .is_some_and(|session| session.is_inactive(window))
    }

    /// The shown tab `window` sits behind, as last learned, else `window` itself.
    pub fn tab_root(&self, window: WindowId) -> WindowId {
        self.session
            .as_ref()
            .map_or(window, |session| session.tab_root(window))
    }

    /// The windows that stand for `windows`' tab groups, each once (`Session::tab_roots`).
    pub fn tab_roots(&self, windows: &[WindowId]) -> Vec<WindowId> {
        match &self.session {
            Some(session) => session.tab_roots(windows),
            None => windows.to_vec(),
        }
    }

    pub fn is_hidden_tab(&self, window: WindowId) -> bool {
        self.session
            .as_ref()
            .is_some_and(|session| session.is_hidden_tab(window))
    }

    pub fn pause_message(&self, platform: Os) -> Option<String> {
        self.paused
            .then_some(match platform {
                Os::MacOs => "Paused on another macOS desktop. Return to the original desktop to resume.",
                _ => "Paused on another virtual desktop. Return to the original desktop to resume.",
            })
            .map(str::to_owned)
    }
}

impl<P: Platform> EngineState<P> {
    /// Run `step` on the session, taken out of the controller while it runs so that `step`
    /// has the rest of the state too, and put back after; `None` when there's no session.
    pub(crate) fn with_session<T>(&mut self, step: impl FnOnce(&mut Self, &mut Session) -> T) -> Option<T> {
        let mut session = self.workspaces.session.take()?;
        let result = step(self, &mut session);
        self.workspaces.session = Some(session);
        Some(result)
    }
}

impl<P: Platform> Shared<P> {
    /// `EngineState::with_session` on the engine's state.
    pub(crate) fn with_session<T>(
        &self,
        step: impl FnOnce(&mut EngineState<P>, &mut Session) -> T,
    ) -> Option<T> {
        self.core.borrow_mut().with_session(step)
    }
}
