//! The journal of hidden windows: what a restart needs to bring every window back. It's
//! written from the session's records, plus the entries a previous run left with pending
//! spots whose windows haven't joined the session yet.

use snappy_core::error::WindowError;
use snappy_core::geometry::Point;
use snappy_core::workspace::{JournalEntry, Session, add_spot};
use snappy_platform::Platform;

use crate::state::EngineState;
use crate::store::remove_state;

use super::recovery::{SavedWindow, write_windows};

/// Write the journal: `entries` from the session, and the entries carried from recovery.
pub(super) fn write_journal<P: Platform>(
    core: &mut EngineState<P>,
    entries: &[JournalEntry],
) -> Result<(), WindowError> {
    let path = core.paths.journal();
    let tracked: Option<Vec<SavedWindow>> = entries
        .iter()
        .map(|entry| {
            core.workspaces.keys.get(&entry.window).map(|key| SavedWindow {
                key: key.clone(),
                workspace_id: entry.workspace.clone(),
                frame: entry.frame,
                parked_origin: entry.parked,
                prior_parked_origin: None,
                pending_origins: entry.pending.clone(),
            })
        })
        .collect();
    let mut saved = tracked.ok_or_else(unsaved)?;
    saved.extend(core.workspaces.carried.iter().cloned());
    if saved.is_empty() {
        return remove_state(&path).map_err(|_| unsaved());
    }
    write_windows(&path, &saved).map_err(|_| unsaved())
}

fn unsaved() -> WindowError {
    WindowError::unavailable("Snappy couldn't save its list of hidden windows, so nothing was moved.")
}

/// Write the session's journal, telling the user when it can't be.
pub(super) fn save_journal<P: Platform>(core: &mut EngineState<P>, session: &Session) {
    let journal = session.journal();
    if let Err(error) = write_journal(core, &journal) {
        core.announce_error(&error.to_string());
    }
}

/// A hide of a window of process `pid` is about to be sent to `spot`: entries carried for
/// that process, which may be tabs of the window's group that a restart forgot, keep the spot
/// too.
pub(super) fn carry_hide<P: Platform>(core: &mut EngineState<P>, pid: u32, spot: Point) {
    let policy = core.capabilities.parking;
    for entry in core
        .workspaces
        .carried
        .iter_mut()
        .filter(|entry| entry.key.pid == pid)
    {
        add_spot(policy, &mut entry.pending_origins, spot);
    }
}
