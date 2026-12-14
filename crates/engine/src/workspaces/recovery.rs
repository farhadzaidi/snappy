//! What a restart keeps: the journal and membership files, picking up the windows a
//! previous run left parked, and windows rejoining their workspaces.

use std::path::Path;

use serde::{Deserialize, Serialize};
use snappy_core::geometry::{Point, Rect};
use snappy_core::placement::bounds::fitted_origin;
use snappy_core::workspace::{
    Found, Journaled, Member, Relaunch, Session, is_parked, reachable, relaunch, sits_at,
};
use snappy_platform::{Platform, RecoveryKey, WindowInfo, WindowState};

use crate::log_event::LogEvent;
use crate::state::EngineState;
use crate::store::{Durability, Paths, ReadState, StateFile, read_state, remove_state, write_state};

/// One window's saved workspace state on disk, in the journal and membership files.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SavedWindow {
    pub key: RecoveryKey,
    pub workspace_id: String,
    pub frame: Rect,
    /// Where it was last seen hidden.
    pub parked_origin: Option<Point>,
    /// Where it was hidden before; read from older journals, never written.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prior_parked_origin: Option<Point>,
    /// Every spot a hide was sent it to, which a queued hide may still reach.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pending_origins: Vec<Point>,
}

impl SavedWindow {
    fn last_seen_hidden(&self) -> bool {
        self.parked_origin.is_some() || self.prior_parked_origin.is_some()
    }
}

/// The journal and membership files.
#[derive(Serialize, Deserialize)]
struct SavedWindows {
    windows: Vec<SavedWindow>,
}

impl StateFile for SavedWindows {
    const VERSION: u32 = 1;

    /// Before versions, the file was the list itself.
    fn unversioned(value: serde_json::Value) -> Option<Self> {
        serde_json::from_value(value).ok().map(|windows| Self { windows })
    }
}

/// Whether the journal a run left lists a window it last saw hidden, or can't be read to tell.
/// A run that quit lists the windows it brought back only for the spots their hides went to,
/// which a late hide may still reach.
pub fn windows_left_hidden(paths: &Paths) -> bool {
    journal_lists(paths, SavedWindow::last_seen_hidden)
}

/// Whether a window the journal a run left lists may be hidden now: one last seen hidden,
/// one a hide was sent to whose process `runs` still, as a hide lands late only while its
/// app runs, or any when the journal can't be read to tell.
pub fn windows_may_be_hidden(paths: &Paths, runs: impl Fn(&RecoveryKey) -> bool) -> bool {
    journal_lists(paths, |window| {
        window.last_seen_hidden() || (!window.pending_origins.is_empty() && runs(&window.key))
    })
}

/// Whether the journal lists a window `matches` accepts; true when it can't be read.
fn journal_lists(paths: &Paths, matches: impl Fn(&SavedWindow) -> bool) -> bool {
    match read_state::<SavedWindows>(&paths.journal()) {
        ReadState::Missing => false,
        ReadState::Read(file) => file.windows.iter().any(matches),
        ReadState::MovedAside(_) => true,
    }
}

/// The journal's or membership's windows; none when the file is missing or was unreadable.
pub(super) fn read_windows<P: Platform>(core: &mut EngineState<P>, path: &Path) -> Option<Vec<SavedWindow>> {
    core.read_state::<SavedWindows>(path)
        .read()
        .map(|file| file.windows)
}

/// The journal and membership describe running apps' windows, so they needn't survive a
/// power loss, which ends the apps too; recovery drops entries of processes no longer running.
pub(super) fn write_windows(path: &Path, windows: &[SavedWindow]) -> std::io::Result<()> {
    let file = SavedWindows {
        windows: windows.to_vec(),
    };
    write_state(path, &file, Durability::Crash)
}

/// A window a previous run left parked for a workspace that isn't showing joins it again,
/// keeping its home frame, and stays where it is.
pub(super) fn rejoin<P: Platform>(
    core: &mut EngineState<P>,
    session: &mut Session,
    info: &WindowInfo,
    entry: &SavedWindow,
) {
    let Some(key) = info.recovery_key.clone() else {
        return;
    };
    let displays = core.display_frames();
    let policy = core.capabilities.parking;
    let parked_now = core
        .platform
        .state(info.id)
        .is_ok_and(|state| is_parked(policy, info.frame, &displays, state.on_parking_desktop));
    // A home frame that is itself a parking spot would strand the window when it returns.
    let home_origin = if is_parked(policy, entry.frame, &displays, false) {
        let area = core.display_of(info.frame).map(|display| display.work_area);
        fitted_origin(entry.frame.origin(), info.frame.size(), area)
    } else {
        entry.frame.origin()
    };
    let member = Member {
        workspace: entry.workspace_id.clone(),
        frame: Rect::from_origin_size(home_origin, info.frame.size()),
        parked: if parked_now {
            Some(info.frame.origin())
        } else {
            entry.parked_origin.or(Some(info.frame.origin()))
        },
        pending: entry.pending_origins.clone(),
    };
    core.trace(LogEvent::WorkspaceJoin, || {
        serde_json::json!({
            "window": info.id.0,
            "app": info.app,
            "workspace": member.workspace,
            "frame": member.frame,
            "rejoined": true,
        })
    });
    core.workspaces.keys.insert(info.id, key);
    session.enroll(info.id, member);
}

pub(super) fn remembered_entry<P: Platform>(core: &EngineState<P>, info: &WindowInfo) -> Option<SavedWindow> {
    let key = info.recovery_key.as_ref()?;
    core.workspaces
        .remembered
        .iter()
        .find(|entry| entry.key.same_window(key))
        .cloned()
}

/// What launch recovery did with the windows a previous run left parked.
#[derive(Default)]
pub(super) struct Recovered {
    /// No window that should have come back is still parked.
    pub(super) complete: bool,
    /// Windows still parked for a workspace that isn't showing, which stay that way.
    pub(super) kept: Vec<(WindowInfo, SavedWindow)>,
    /// Entries with pending spots kept for windows that haven't joined, by their own keys.
    pub(super) carried: Vec<SavedWindow>,
    pub(super) returned: usize,
    /// Moved away from their parked spot while Snappy wasn't running.
    pub(super) left_alone: usize,
    /// Their process is gone, or its ID now belongs to a later process.
    pub(super) stale: usize,
    /// Their process runs, but no window of it is theirs any more.
    pub(super) closed: usize,
}

/// What becomes of the windows a previous run left parked for a workspace that isn't
/// showing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ParkedWindows {
    /// They stay parked, journaled, to rejoin their workspace, as workspaces start.
    Keep,
    /// They come back, as workspaces stop.
    BringBack,
}

/// Which running window a journal entry is.
enum Match<'a> {
    /// The window with its recovery key.
    Exact(&'a WindowInfo),
    /// The only other window of its process with its size, at a spot it was seen parked at:
    /// the same window, whose token changed.
    ByPosition(&'a WindowInfo),
    /// Several windows of its process could be it.
    Ambiguous(usize),
    None,
}

/// Match every entry it can by recovery key first, across the whole journal, and only then
/// by position, among the windows no entry has by key, so a guess never takes another
/// entry's window.
fn match_entries<'a>(entries: &[SavedWindow], windows: &'a [WindowInfo]) -> Vec<Match<'a>> {
    let exact: Vec<Option<&WindowInfo>> = entries
        .iter()
        .map(|entry| {
            windows.iter().find(|w| {
                w.recovery_key
                    .as_ref()
                    .is_some_and(|key| key.same_window(&entry.key))
            })
        })
        .collect();
    let claimed: Vec<_> = exact.iter().flatten().map(|window| window.id).collect();
    entries
        .iter()
        .zip(exact)
        .map(|(entry, exact)| {
            if let Some(window) = exact {
                return Match::Exact(window);
            }
            let journaled = journaled(entry, true);
            let by_position: Vec<&WindowInfo> = windows
                .iter()
                .filter(|w| !claimed.contains(&w.id) && same_process(w, &entry.key))
                .filter(|w| journaled.found_at(w.frame))
                .collect();
            match by_position.as_slice() {
                [] => Match::None,
                [window] => Match::ByPosition(window),
                several => Match::Ambiguous(several.len()),
            }
        })
        .collect()
}

fn same_process(window: &WindowInfo, key: &RecoveryKey) -> bool {
    window
        .recovery_key
        .as_ref()
        .is_some_and(|own| own.same_process(key))
}

fn journaled(entry: &SavedWindow, workspace_exists: bool) -> Journaled<'_> {
    Journaled {
        workspace: &entry.workspace_id,
        workspace_exists,
        size: entry.frame.size(),
        parked: entry.parked_origin,
        prior_parked: entry.prior_parked_origin,
        pending: &entry.pending_origins,
    }
}

/// Go through the windows a previous run left parked.
pub(super) fn recover<P: Platform>(core: &mut EngineState<P>, parked: ParkedWindows) -> Recovered {
    let path = core.paths.journal();
    // Without a readable journal, windows found parked join as at any start: the workspace
    // membership remembers, or brought back on screen.
    let Some(entries) = read_windows(core, &path) else {
        return Recovered {
            complete: true,
            ..Recovered::default()
        };
    };
    let windows = core.platform.all_windows();
    let active = (parked == ParkedWindows::Keep).then(|| core.settings.workspaces.active_id.clone());
    let mut recovered = Recovered::default();
    let mut remaining = Vec::new();

    for (entry, found) in entries.iter().zip(match_entries(&entries, &windows)) {
        let window = match found {
            Match::Exact(window) => window,
            Match::ByPosition(window) => {
                // The window found gets a copy; the entry stays under its own key, which
                // may still be another window's that wasn't listed.
                if !entry.pending_origins.is_empty() {
                    recovered.carried.push(entry.clone());
                }
                window
            }
            Match::Ambiguous(count) => {
                log_ambiguous(core, entry, &windows, count);
                remaining.push(entry.clone());
                continue;
            }
            Match::None => {
                recovered.not_found(entry, &windows);
                continue;
            }
        };
        let entry = SavedWindow {
            key: window.recovery_key.clone().unwrap_or_else(|| entry.key.clone()),
            ..entry.clone()
        };
        match relaunch_found(core, window, &entry, active.as_deref()) {
            Relaunch::StaysParked => recovered.kept.push((window.clone(), entry)),
            Relaunch::LeftAlone => recovered.left_alone += 1,
            Relaunch::Pending => recovered.carried.push(seen_shown(entry)),
            Relaunch::ComesBack => {
                if !bring_back(core, window, &entry) {
                    remaining.push(entry);
                    continue;
                }
                recovered.returned += 1;
                // Back, but a queued hide may still land, so its spots stay journaled.
                if !entry.pending_origins.is_empty() {
                    recovered.carried.push(seen_shown(entry));
                }
            }
        }
    }

    // Kept windows stay journaled until the session takes them over, so a crash before then
    // still finds them.
    let journal: Vec<SavedWindow> = remaining
        .iter()
        .cloned()
        .chain(recovered.kept.iter().map(|(_, entry)| entry.clone()))
        .chain(recovered.carried.iter().cloned())
        .collect();
    let saved = if journal.is_empty() {
        remove_state(&path)
    } else {
        write_windows(&path, &journal)
    };
    recovered.complete = saved.is_ok() && remaining.is_empty();
    recovered
}

impl Recovered {
    /// No running window is `entry`'s. A hidden tab isn't listed, and a hide sent to it may
    /// still land, so an entry with pending spots is carried while its process runs.
    fn not_found(&mut self, entry: &SavedWindow, windows: &[WindowInfo]) {
        let running = windows.iter().any(|w| same_process(w, &entry.key));
        if running && !entry.pending_origins.is_empty() {
            self.carried.push(entry.clone());
        } else if running {
            self.closed += 1;
        } else {
            self.stale += 1;
        }
    }
}

/// Several of its process's windows sit where `entry` was parked; which is which can't be
/// told, so it waits rather than bringing back the wrong one.
fn log_ambiguous<P: Platform>(
    core: &mut EngineState<P>,
    entry: &SavedWindow,
    windows: &[WindowInfo],
    count: usize,
) {
    let process: Vec<&RecoveryKey> = windows
        .iter()
        .filter_map(|w| w.recovery_key.as_ref())
        .filter(|key| key.pid == entry.key.pid)
        .collect();
    core.flag(
        LogEvent::WorkspaceWindowNotFound,
        || serde_json::json!({ "key": entry.key, "sameProcess": process, "atParkedSpot": count }),
    );
}

/// What becomes of `window`, found for `entry`, with `active` showing.
fn relaunch_found<P: Platform>(
    core: &mut EngineState<P>,
    window: &WindowInfo,
    entry: &SavedWindow,
    active: Option<&str>,
) -> Relaunch {
    let state = core.platform.state(window.id).ok();
    let now = Found {
        frame: window.frame,
        minimized: state.is_some_and(|state| state.minimized),
        on_parking_desktop: state.is_some_and(|state| state.on_parking_desktop),
        movable: state.is_some_and(WindowState::movable),
    };
    let workspace_exists = core.settings.workspaces.item(&entry.workspace_id).is_some();
    let displays = core.display_frames();
    relaunch(
        core.capabilities.parking,
        &displays,
        &journaled(entry, workspace_exists),
        &now,
        active,
    )
}

/// Show `window` at its home again. Returns whether it's back.
fn bring_back<P: Platform>(core: &mut EngineState<P>, window: &WindowInfo, entry: &SavedWindow) -> bool {
    let home = reachable(entry.frame, &core.work_areas()).origin();
    core.platform.show_for_workspace(window.id, home).is_ok()
        && core
            .platform
            .frame(window.id)
            .is_ok_and(|frame| sits_at(frame, home))
        && !core
            .platform
            .state(window.id)
            .is_ok_and(|state| state.on_parking_desktop)
}

/// An entry for a window just seen somewhere other than where it was last seen hidden: only
/// its pending spots are left to keep.
fn seen_shown(entry: SavedWindow) -> SavedWindow {
    SavedWindow {
        parked_origin: None,
        prior_parked_origin: None,
        ..entry
    }
}

/// Give a window joining the session the pending spots of the entry carried for it, and stop
/// carrying that entry.
pub(super) fn claim_carried<P: Platform>(
    core: &mut EngineState<P>,
    session: &mut Session,
    info: &WindowInfo,
) {
    let Some(key) = &info.recovery_key else {
        return;
    };
    let (claimed, carried): (Vec<SavedWindow>, Vec<SavedWindow>) =
        std::mem::take(&mut core.workspaces.carried)
            .into_iter()
            .partition(|entry| entry.key.same_window(key));
    core.workspaces.carried = carried;
    for entry in claimed {
        session.restore_pending(info.id, &entry.pending_origins);
    }
}

/// Save every tracked window's workspace, with the remembered windows not tracked now. A
/// remembered window is dropped when it closes or its app quits, and an entry whose process
/// went without saying so is dropped at the next start, which never applies it to another
/// process, so saving needn't list every window to check.
pub(super) fn save_membership<P: Platform>(core: &mut EngineState<P>, session: &Session) {
    let tracked: Vec<SavedWindow> = session
        .members()
        .iter()
        .filter_map(|(window, member)| {
            core.workspaces.keys.get(window).map(|key| SavedWindow {
                key: key.clone(),
                workspace_id: member.workspace.clone(),
                frame: member.frame,
                parked_origin: member.parked,
                prior_parked_origin: None,
                pending_origins: Vec::new(),
            })
        })
        .collect();
    let workspaces = &core.settings.workspaces;
    let kept = core.workspaces.remembered.iter().filter(|entry| {
        !tracked.iter().any(|t| t.key.same_window(&entry.key))
            && workspaces.item(&entry.workspace_id).is_some()
    });
    let entries: Vec<SavedWindow> = tracked.iter().cloned().chain(kept.cloned()).collect();
    if let Err(error) = write_windows(&core.paths.membership(), &entries) {
        core.announce_error(&format!("Couldn't save workspace membership: {error}"));
    }
    core.workspaces.remembered = entries;
}

#[cfg(test)]
mod tests {
    use snappy_core::geometry::{Point, Rect};
    use snappy_platform::{RecoveryKey, WindowId, WindowInfo};

    use super::{Match, SavedWindow, match_entries};

    const FRAME: Rect = Rect::new(100.0, 80.0, 800.0, 600.0);
    const SPOT: Point = Point::new(1439.0, 300.0);

    fn key(pid: u32, window: &str) -> RecoveryKey {
        RecoveryKey {
            pid,
            launch_time: 1.0,
            window: window.to_owned(),
        }
    }

    fn entry(window: &str) -> SavedWindow {
        SavedWindow {
            key: key(7, window),
            workspace_id: "two".to_owned(),
            frame: FRAME,
            parked_origin: Some(SPOT),
            prior_parked_origin: None,
            pending_origins: Vec::new(),
        }
    }

    fn running(id: u64, window: &str, origin: Point) -> WindowInfo {
        WindowInfo {
            id: WindowId(id),
            app: "com.example.app".to_owned(),
            pid: 7,
            frame: FRAME.with_origin(origin),
            recovery_key: Some(key(7, window)),
        }
    }

    fn found(matches: &[Match]) -> Vec<Option<u64>> {
        matches
            .iter()
            .map(|found| match found {
                Match::Exact(window) | Match::ByPosition(window) => Some(window.id.0),
                Match::Ambiguous(_) | Match::None => None,
            })
            .collect()
    }

    #[test]
    fn an_entry_takes_the_window_with_its_key() {
        let windows = [running(1, "a", SPOT), running(2, "b", SPOT)];
        let matches = match_entries(&[entry("b")], &windows);
        assert!(matches!(matches[0], Match::Exact(window) if window.id == WindowId(2)));
    }

    #[test]
    fn a_window_whose_token_changed_is_found_at_its_parked_spot() {
        let windows = [running(1, "new", SPOT)];
        let matches = match_entries(&[entry("old")], &windows);
        assert!(matches!(matches[0], Match::ByPosition(window) if window.id == WindowId(1)));
    }

    #[test]
    fn a_guess_by_position_never_takes_a_window_another_entry_has_by_key() {
        let windows = [running(1, "a", SPOT)];
        let matches = match_entries(&[entry("gone"), entry("a")], &windows);
        assert_eq!(found(&matches), [None, Some(1)]);
        assert!(matches!(matches[0], Match::None));
    }

    #[test]
    fn several_windows_at_the_spot_leave_the_entry_unmatched() {
        let windows = [running(1, "x", SPOT), running(2, "y", SPOT)];
        let matches = match_entries(&[entry("gone")], &windows);
        assert!(matches!(matches[0], Match::Ambiguous(2)));
    }

    #[test]
    fn a_window_elsewhere_or_of_another_process_isnt_the_entrys() {
        let mut other_process = running(2, "y", SPOT);
        other_process.recovery_key = Some(key(8, "y"));
        let windows = [running(1, "x", FRAME.origin()), other_process];
        let matches = match_entries(&[entry("gone")], &windows);
        assert!(matches!(matches[0], Match::None));
    }
}
