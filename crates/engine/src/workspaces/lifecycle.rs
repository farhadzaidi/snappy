//! Starting, suspending, resuming, detaching, and stopping workspaces.

use std::collections::BTreeMap;
use std::rc::Rc;

use snappy_core::error::WindowError;
use snappy_core::workspace::{Goal, Session};
use snappy_platform::{Platform, RecoveryKey, WindowId};

use crate::log_event::LogEvent;
use crate::ops::Shared;
use crate::state::EngineState;
use crate::{messages, selection};

use super::access::Access;
use super::containment;
use super::events::{Discovery, discover_focused};
use super::journal::{save_journal, write_journal};
use super::members::{enroll, refresh_members, sync_all_tabs};
use super::recovery::{
    ParkedWindows, SavedWindow, read_windows, recover, rejoin, remembered_entry, save_membership,
    windows_may_be_hidden,
};
use super::rounds::{Purpose, submit_reconcile};
use super::visiting::{read_facts, visit_now};

/// Start or stop workspaces to match settings and permission.
pub(crate) fn configure<P: Platform>(core: &mut EngineState<P>) {
    let wanted =
        core.settings.workspaces.enabled && core.has_permission() && core.live_control.is_available();
    let lost_control =
        core.settings.workspaces.enabled && core.has_permission() && !core.live_control.is_available();
    match (wanted, core.workspaces.session.is_some()) {
        (true, false) => start(core),
        (false, true) if lost_control => suspend(core),
        (false, true) => {
            if let Err(error) = stop(core) {
                core.announce_error(&error.to_string());
            }
        }
        (true, true) | (false, false) => {}
    }
    core.update_tray();
}

/// Start or stop workspaces as `configure` does, as Snappy launches. With workspaces turned
/// off, a window the last run sent a hide to may have been hidden by it late, after that run
/// last looked, so the journal is gone through to bring such windows back.
pub(crate) fn configure_at_launch<P: Platform>(core: &mut EngineState<P>) {
    configure(core);
    // Whether a hide's process still runs is for recovery to tell, from the windows it lists.
    let off = !core.settings.workspaces.enabled && core.workspaces.session.is_none();
    if off
        && windows_may_be_hidden(&core.paths, |_| true)
        && !recover(core, ParkedWindows::BringBack).complete
    {
        announce_not_brought_back(core);
    }
}

fn announce_not_brought_back<P: Platform>(core: &mut EngineState<P>) {
    let message = if core.capabilities.needs_permission {
        messages::NOT_BROUGHT_BACK_CHECK_ACCESS
    } else {
        "Some hidden windows couldn't be brought back. Quit and reopen Snappy to retry."
    };
    core.announce_error(message);
}

/// Live control went away. The session stays as it was and nothing is moved: the platform
/// may already have shown the hidden windows, and `resume` hides them again.
fn suspend<P: Platform>(core: &mut EngineState<P>) {
    if std::mem::replace(&mut core.workspaces.suspended, true) {
        return;
    }
    selection::clear(core, "workspaces suspended");
    core.trace(LogEvent::WorkspacesSuspended, || serde_json::json!({}));
    core.publish_state();
}

/// Live control is back, or the platform started over: bind to the desktop in use again, and
/// look at every window on the queue, since the platform may have shown or moved any of them
/// meanwhile.
pub(crate) fn resume<P: Platform + 'static>(shared: &Rc<Shared<P>>) {
    let paused = {
        let mut core = shared.core.borrow_mut();
        let Some(session) = core.workspaces.session.as_mut() else {
            return;
        };
        session.check_all();
        core.workspaces.suspended = false;
        let displays = core.displays.clone();
        core.platform.bind(&displays);
        core.workspaces.paused = !core.platform.on_managed_desktop();
        core.publish_state();
        core.workspaces.paused
    };
    if !paused {
        submit_reconcile(shared, Purpose::Resume);
    }
}

/// Start tracking. Windows a previous run left parked for a workspace that isn't showing
/// rejoin it where they are, so a restart while apps keep running changes nothing on
/// screen; every other window joins the active workspace.
fn start<P: Platform>(core: &mut EngineState<P>) {
    let recovered = recover(core, ParkedWindows::Keep);
    if !recovered.complete {
        announce_not_brought_back(core);
        return;
    }
    let displays = core.displays.clone();
    core.platform.bind(&displays);
    core.workspaces.paused = false;
    let membership = core.paths.membership();
    let remembered = read_windows(core, &membership).unwrap_or_default();
    let running: Vec<RecoveryKey> = core
        .platform
        .all_windows()
        .into_iter()
        .filter_map(|info| info.recovery_key)
        .collect();
    let (live, stale): (Vec<SavedWindow>, Vec<SavedWindow>) = remembered
        .into_iter()
        .partition(|entry| running.iter().any(|key| key.same_process(&entry.key)));
    core.workspaces.remembered = live;
    let carried = recovered.carried.len();
    core.workspaces.carried = recovered.carried;
    let mut session = Session::new(
        core.settings.workspaces.active_id.clone(),
        core.capabilities.parking,
    );

    for (info, entry) in &recovered.kept {
        rejoin(core, &mut session, info, entry);
    }
    // Visible windows, plus minimized ones that remember a workspace, and
    // windows still waiting on the parking desktop.
    let visible = core.platform.visible_windows(None);
    let mut candidates = visible.clone();
    for info in core.platform.all_windows() {
        let hidden = !visible.iter().any(|v| v.id == info.id);
        let state = core.platform.state(info.id).unwrap_or_default();
        let remembered_minimized = state.minimized && remembered_entry(core, &info).is_some();
        if hidden && (remembered_minimized || state.on_parking_desktop) {
            candidates.push(info);
        }
    }
    for info in candidates {
        enroll(core, &mut session, &info);
    }
    sync_all_tabs(core, &mut session);
    save_journal(core, &session);

    let windows = session.members().len();
    let active = session.active().to_owned();
    let mut rejoined: BTreeMap<String, usize> = BTreeMap::new();
    for (info, _) in &recovered.kept {
        if let Some(member) = session.member(info.id) {
            *rejoined.entry(member.workspace.clone()).or_default() += 1;
        }
    }
    core.workspaces.session = Some(session);
    core.workspaces.session_generation += 1;
    core.trace(LogEvent::WorkspacesStarted, || {
        serde_json::json!({
            "active": active,
            "windows": windows,
            "rejoined": rejoined,
            "returned": recovered.returned,
            "leftAlone": recovered.left_alone,
            "staleJournal": recovered.stale,
            "closed": recovered.closed,
            "carried": carried,
            "staleMembership": stale.len(),
        })
    });
    discover_focused(core, Discovery::Start);
    core.publish_state();
}

/// Stop for a restart: every window stays where it is, parked ones included, and the journal
/// and membership are saved for the next launch to pick up.
pub(crate) fn detach<P: Platform>(core: &mut EngineState<P>) {
    selection::clear(core, "restarting");
    let Some(mut session) = core.workspaces.session.take() else {
        return;
    };
    refresh_members(core, &mut session);
    capture_homes(core, &mut session, &mut Access::default());
    let journal = session.journal();
    let journal = write_journal(core, &journal).map(|()| journal.len());
    save_membership(core, &session);
    let active = session.active().to_owned();
    let windows = session.members().len();
    match journal {
        Ok(parked) => core.trace(
            LogEvent::WorkspacesDetached,
            || serde_json::json!({ "active": active, "windows": windows, "parked": parked }),
        ),
        Err(error) => core.flag(
            LogEvent::WorkspacesDetached,
            || serde_json::json!({ "active": active, "windows": windows, "error": error.to_string() }),
        ),
    }
}

/// A parked window couldn't come back yet. It stays parked and journaled for a retry, and
/// a running session keeps running.
#[derive(Debug, thiserror::Error)]
#[error("A hidden window couldn't be brought back yet.")]
pub(crate) struct StillHidden;

/// Return every parked window and stop tracking, including windows a previous run left
/// parked when workspaces never started.
pub(crate) fn stop<P: Platform>(core: &mut EngineState<P>) -> Result<(), StillHidden> {
    selection::clear(core, "workspaces stopped");
    let Some(mut session) = core.workspaces.session.take() else {
        return if recover(core, ParkedWindows::BringBack).complete {
            Ok(())
        } else {
            Err(StillHidden)
        };
    };
    // A change still on the queue belongs to the session ending here, even one kept running
    // for the windows that couldn't come back.
    core.workspaces.session_generation += 1;
    refresh_members(core, &mut session);
    let mut access = Access::default();
    let unread = capture_homes(core, &mut session, &mut access);
    // A window that couldn't be read may have been hidden by a hide that landed late.
    let returned = restore_all(core, &mut session, &mut access)
        && !unread.iter().any(|window| session.may_be_hidden(*window));
    save_journal(core, &session);
    save_membership(core, &session);
    let now = core.platform.now();
    core.workspaces.focus.change_ended(now);

    if returned {
        core.workspaces.keys.clear();
        core.platform.clear();
        containment::review(core);
    } else {
        core.workspaces.session = Some(session);
    }
    core.update_tray();
    core.publish_state();
    if returned { Ok(()) } else { Err(StillHidden) }
}

/// Look at every window believed shown before the session ends or is handed to the next
/// run: its home is taken from where it is, and one a hide that landed late put away is
/// recorded hidden, so it's brought back too. Apps that don't answer are asked once. Returns
/// the windows that couldn't be read.
fn capture_homes<P: Platform>(
    core: &mut EngineState<P>,
    session: &mut Session,
    access: &mut Access,
) -> Vec<WindowId> {
    // In any workspace: a window a change couldn't hide is believed shown in one that isn't.
    let shown: Vec<WindowId> = session
        .members()
        .iter()
        .filter(|(window, member)| member.parked.is_none() && !session.is_hidden_tab(**window))
        .map(|(window, _)| *window)
        .collect();
    let mut unread = Vec::new();
    for window in shown {
        if !access.answers(core, window) {
            unread.push(window);
            continue;
        }
        match read_facts(core, window) {
            Ok(facts) => {
                let displays = core.display_frames();
                session.observe(window, &facts, &displays);
            }
            Err(WindowError::NotResponding(_)) => {
                access.not_responding(core, window);
                unread.push(window);
            }
            Err(_) => {}
        }
    }
    unread
}

/// Bring every window recorded hidden back on screen. Returns whether all came back; those
/// that didn't stay recorded hidden and journaled.
fn restore_all<P: Platform>(core: &mut EngineState<P>, session: &mut Session, access: &mut Access) -> bool {
    let hidden: Vec<WindowId> = session
        .members()
        .iter()
        .filter(|(window, member)| member.parked.is_some() && !session.is_hidden_tab(**window))
        .map(|(window, _)| *window)
        .collect();
    let mut all_back = true;
    for window in hidden {
        all_back &= visit_now(core, session, access, window, Goal::Restore).is_settled();
    }
    all_back
}
