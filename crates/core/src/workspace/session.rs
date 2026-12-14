use std::collections::{BTreeMap, BTreeSet};

use super::parking::{ParkingPolicy, same_spot};
use crate::geometry::{Point, Rect};
use crate::window::WindowId;

/// One window's place in the workspaces: where it belongs, and where it was last seen.
#[derive(Debug, Clone, PartialEq)]
pub struct Member {
    /// The workspace it belongs to.
    pub workspace: String,
    /// Its home: where it shows while its workspace is active.
    pub frame: Rect,
    /// Where it was last seen hidden; `None` when last seen shown.
    pub parked: Option<Point>,
    /// Every spot a hide that may still land could put it at. An app or desktop may apply a
    /// queued hide long after it was sent, and no read tells which request it reflects, so
    /// each of these spots stays where recovery looks for the window until the hide is known
    /// to have landed and the window is seen elsewhere since (`SentHide`).
    pub pending: Vec<Point>,
}

impl Member {
    /// A member last seen at `frame`, shown.
    pub fn shown(workspace: impl Into<String>, frame: Rect) -> Self {
        Self {
            workspace: workspace.into(),
            frame,
            parked: None,
            pending: Vec::new(),
        }
    }
}

/// What a restart needs to bring a window back: its home and every spot it may be hidden at.
#[derive(Debug, Clone, PartialEq)]
pub struct JournalEntry {
    pub window: WindowId,
    pub workspace: String,
    pub frame: Rect,
    pub parked: Option<Point>,
    pub pending: Vec<Point>,
}

/// The tabs of one window, where the app makes each tab a window of its own and shows only
/// the selected one, as macOS does. A group moves, hides, and changes workspace as one
/// window: its shown tab. The hidden tabs keep stale frames and never move themselves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tabs {
    pub shown: WindowId,
    pub hidden: Vec<WindowId>,
}

/// Window groups, which one is showing, and where each window was last seen. Changes of
/// intent are made here at once; the engine then visits windows one by one to carry them
/// out (`placing`), and a window it can't reach stays recorded where it was seen.
#[derive(Debug, Clone)]
pub struct Session {
    active: String,
    pub(super) members: BTreeMap<WindowId, Member>,
    last_focused: BTreeMap<String, WindowId>,
    /// Member windows in the order they were focused, the most recent last.
    recent: Vec<WindowId>,
    pub(super) policy: ParkingPolicy,
    /// Work areas after a display change; windows that show are kept reachable inside them.
    pub(super) work_areas: Option<Vec<Rect>>,
    /// Members hidden as tabs, and the shown tab each sits behind.
    tabs: BTreeMap<WindowId, WindowId>,
    /// Members to look at for the displays as they are now, whatever their records say.
    unchecked: BTreeSet<WindowId>,
    /// Members reported moved while a change runs, since a visit last read them.
    moved: BTreeSet<WindowId>,
    /// The hides sent this session whose spots are still pending somewhere.
    hides: Vec<SentHide>,
}

/// A hide Snappy sent, and the windows whose pending spot it accounts for. A window keeps
/// the spot while any hide it may still be moved by does. A window applies what it's asked
/// in order, so once a show sent to it after the hide is seen to land, the hide has landed
/// too; then each window it may have moved, its tabs and its app's other windows, drops the
/// spot when it's next seen somewhere else.
#[derive(Debug, Clone, PartialEq)]
struct SentHide {
    spot: Point,
    /// The shown tab the hide was sent to.
    to: WindowId,
    landed: bool,
    /// The windows the spot is pending on because of this hide.
    owned: BTreeSet<WindowId>,
}

impl Session {
    pub fn new(active: impl Into<String>, policy: ParkingPolicy) -> Self {
        Self {
            active: active.into(),
            members: BTreeMap::new(),
            last_focused: BTreeMap::new(),
            recent: Vec::new(),
            policy,
            work_areas: None,
            tabs: BTreeMap::new(),
            unchecked: BTreeSet::new(),
            moved: BTreeSet::new(),
            hides: Vec::new(),
        }
    }

    pub fn active(&self) -> &str {
        &self.active
    }

    pub fn members(&self) -> &BTreeMap<WindowId, Member> {
        &self.members
    }

    pub fn member(&self, window: WindowId) -> Option<&Member> {
        self.members.get(&window)
    }

    /// Whether `window` may be hidden without a read to tell: recorded hidden, or sent a
    /// hide that may land late.
    pub fn may_be_hidden(&self, window: WindowId) -> bool {
        self.members
            .get(&window)
            .is_some_and(|member| member.parked.is_some() || !member.pending.is_empty())
    }

    /// Windows in `workspace`, counting a tab group once.
    pub fn window_count(&self, workspace: &str) -> usize {
        self.members
            .iter()
            .filter(|(window, member)| member.workspace == workspace && !self.is_hidden_tab(**window))
            .count()
    }

    /// True when `window` is tracked in a workspace that isn't showing.
    pub fn is_inactive(&self, window: WindowId) -> bool {
        self.members
            .get(&window)
            .is_some_and(|member| member.workspace != self.active)
    }

    /// Start tracking a window. Already-tracked windows keep their state.
    pub fn enroll(&mut self, window: WindowId, member: Member) {
        self.members.entry(window).or_insert(member);
    }

    pub fn discard(&mut self, window: WindowId) {
        self.members.remove(&window);
        self.unchecked.remove(&window);
        self.moved.remove(&window);
        self.last_focused.retain(|_, focused| *focused != window);
        self.recent.retain(|focused| *focused != window);
        self.tabs
            .retain(|hidden, shown| *hidden != window && *shown != window);
        for hide in &mut self.hides {
            hide.owned.remove(&window);
        }
        self.hides.retain(|hide| !hide.owned.is_empty());
    }

    /// Whether `window` is a tab hidden behind another member.
    pub fn is_hidden_tab(&self, window: WindowId) -> bool {
        self.tabs.contains_key(&window)
    }

    /// The window that stands for `window`'s tab group: the shown tab it sits behind, else
    /// `window` itself.
    pub fn tab_root(&self, window: WindowId) -> WindowId {
        self.tabs.get(&window).copied().unwrap_or(window)
    }

    /// The windows that stand for `windows`' tab groups, each once, in the order of the
    /// first window of each group.
    pub fn tab_roots(&self, windows: &[WindowId]) -> Vec<WindowId> {
        let mut roots: Vec<WindowId> = Vec::new();
        for window in windows {
            let root = self.tab_root(*window);
            if !roots.contains(&root) {
                roots.push(root);
            }
        }
        roots
    }

    /// Whether `window` is tracked in the active workspace and last seen shown.
    pub fn shows(&self, window: WindowId) -> bool {
        self.members
            .get(&window)
            .is_some_and(|member| member.workspace == self.active && member.parked.is_none())
    }

    /// The members hidden as tabs behind `shown`.
    pub fn tabs_behind(&self, shown: WindowId) -> Vec<WindowId> {
        self.tabs
            .iter()
            .filter(|(_, in_front)| **in_front == shown)
            .map(|(hidden, _)| *hidden)
            .collect()
    }

    /// Replace what is known about the tab groups of the `refreshed` members with
    /// `groups`, then put every hidden tab where its shown tab is: in its workspace, with
    /// its home and where it was seen, so a group never spans workspaces. Each member of a
    /// group ends up with every pending spot of the group, since a hide that lands on any of
    /// them may move them all, and any of them may be the one left when the others close.
    /// Returns the hidden tabs that changed workspace.
    pub fn update_tabs(&mut self, groups: &[Tabs], refreshed: &[WindowId]) -> Vec<WindowId> {
        self.tabs
            .retain(|hidden, shown| !refreshed.contains(hidden) && !refreshed.contains(shown));
        for group in groups {
            if !self.members.contains_key(&group.shown) {
                continue;
            }
            self.tabs.remove(&group.shown);
            for hidden in &group.hidden {
                if *hidden != group.shown && self.members.contains_key(hidden) {
                    self.tabs.insert(*hidden, group.shown);
                    self.unchecked.remove(hidden);
                }
            }
        }

        let mut moved = Vec::new();
        for shown in self.tabs.values().copied().collect::<BTreeSet<_>>() {
            let group: Vec<WindowId> = std::iter::once(shown).chain(self.tabs_behind(shown)).collect();
            let mut pending = Vec::new();
            for member in group.iter().filter_map(|window| self.members.get(window)) {
                for spot in &member.pending {
                    add_spot(self.policy, &mut pending, *spot);
                }
            }
            for window in &group {
                if let Some(member) = self.members.get_mut(window) {
                    member.pending = pending.clone();
                }
            }
            let before: Vec<(WindowId, String)> = self
                .tabs_behind(shown)
                .into_iter()
                .filter_map(|hidden| Some((hidden, self.members.get(&hidden)?.workspace.clone())))
                .collect();
            self.follow_tabs(shown);
            moved.extend(
                before
                    .into_iter()
                    .filter(|(hidden, workspace)| {
                        self.members
                            .get(hidden)
                            .is_some_and(|member| member.workspace != *workspace)
                    })
                    .map(|(hidden, _)| hidden),
            );
        }
        self.forget_focus_elsewhere();
        moved
    }

    /// Give every hidden tab behind `shown` its shown tab's workspace, home and last-seen
    /// place. Each keeps its own pending spots.
    pub(super) fn follow_tabs(&mut self, shown: WindowId) {
        let Some(front) = self.members.get(&shown).cloned() else {
            return;
        };
        for hidden in self.tabs_behind(shown) {
            if let Some(member) = self.members.get_mut(&hidden) {
                member.workspace.clone_from(&front.workspace);
                member.frame = front.frame;
                member.parked = front.parked;
            }
        }
    }

    /// A workspace's last focused window must still belong to it.
    fn forget_focus_elsewhere(&mut self) {
        let members = &self.members;
        self.last_focused.retain(|workspace, window| {
            members
                .get(window)
                .is_some_and(|member| member.workspace == *workspace)
        });
    }

    pub fn note_focus(&mut self, window: WindowId) {
        if let Some(member) = self.members.get(&window) {
            self.last_focused.insert(member.workspace.clone(), window);
            self.recent.retain(|focused| *focused != window);
            self.recent.push(window);
        }
    }

    /// Member windows in the order they were last focused, the most recent first.
    pub fn recently_focused(&self) -> impl Iterator<Item = WindowId> + '_ {
        self.recent.iter().rev().copied()
    }

    // MARK: Intent

    /// Make `target` the active workspace. The active workspace's windows in `along` that
    /// were last seen shown join `target` where they are, a tab taking its whole group.
    /// Nothing moves here: visits carry the change out. Returns the windows that joined,
    /// one per group.
    pub fn switch(&mut self, target: &str, along: &[WindowId]) -> Vec<WindowId> {
        let arriving: Vec<WindowId> = self
            .tab_roots(along)
            .into_iter()
            .filter(|window| self.shows(*window))
            .collect();
        for window in &arriving {
            if let Some(member) = self.members.get_mut(window) {
                member.workspace = target.to_owned();
            }
            self.follow_tabs(*window);
        }
        self.active = target.to_owned();
        self.forget_focus_elsewhere();
        arriving
    }

    /// Move a deleted workspace's windows to `destination`, which becomes active if the
    /// deleted one was.
    pub fn remove_workspace(&mut self, id: &str, destination: &str) {
        for member in self.members.values_mut() {
            if member.workspace == id {
                member.workspace = destination.to_owned();
            }
        }
        if self.active == id {
            destination.clone_into(&mut self.active);
        }
        self.last_focused.remove(id);
        self.forget_focus_elsewhere();
    }

    /// Use `areas` for windows that show from now on, and look at every window again, since
    /// the system may have moved any of them.
    pub fn set_displays(&mut self, areas: &[Rect]) {
        self.work_areas = Some(areas.to_vec());
        self.check_all();
    }

    /// Look at every window again at the next visits, as after losing control or coming
    /// back to the managed desktop, when anything may have moved.
    pub fn check_all(&mut self) {
        self.unchecked = self
            .members
            .keys()
            .copied()
            .filter(|window| !self.is_hidden_tab(*window))
            .collect();
    }

    /// A visit found `window` in place or placed it for the displays as they are now.
    pub fn mark_checked(&mut self, window: WindowId) {
        self.unchecked.remove(&window);
    }

    /// Look at `window` again at the next visits, as after it moved while nothing could
    /// look at it.
    pub fn mark_unchecked(&mut self, window: WindowId) {
        if self.members.contains_key(&window) && !self.is_hidden_tab(window) {
            self.unchecked.insert(window);
        }
    }

    /// Whether `window` is waiting to be looked at again.
    pub fn is_unchecked(&self, window: WindowId) -> bool {
        self.unchecked.contains(&window)
    }

    /// `window` moved while a change runs: it's looked at again, by the change if it hasn't
    /// read the window since, else after it.
    pub fn mark_moved(&mut self, window: WindowId) {
        if self.members.contains_key(&window) && !self.is_hidden_tab(window) {
            self.unchecked.insert(window);
            self.moved.insert(window);
        }
    }

    /// A visit is about to read `window`; only a move reported after this read can make what
    /// it reads out of date.
    pub fn begin_read(&mut self, window: WindowId) {
        self.moved.remove(&window);
    }

    /// Whether `window` was reported moved since a visit last read it.
    pub fn moved_since_read(&self, window: WindowId) -> bool {
        self.moved.contains(&window)
    }

    /// The windows reported moved during the change that weren't looked at after the move.
    pub fn moved_since_visited(&self) -> Vec<WindowId> {
        self.moved
            .iter()
            .copied()
            .filter(|window| self.unchecked.contains(window))
            .collect()
    }

    /// The change is over; moves reported from now on are looked at as they come.
    pub fn forget_moves(&mut self) {
        self.moved.clear();
    }

    /// Hidden exactly when its workspace isn't showing, and not waiting to be looked at for
    /// new displays. Pending spots are history and never count.
    pub fn in_step(&self, window: WindowId) -> bool {
        self.members.get(&window).is_some_and(|member| {
            member.parked.is_some() == (member.workspace != self.active) && !self.unchecked.contains(&window)
        })
    }

    fn belongs_to_active(&self, window: WindowId) -> bool {
        self.members
            .get(&window)
            .is_some_and(|member| member.workspace == self.active)
    }

    /// The windows a change still has to visit, one per tab group: those to show first, so
    /// the screen is never left empty, then those to hide.
    pub fn needs_visit(&self) -> Vec<WindowId> {
        let mut windows: Vec<WindowId> = self
            .members
            .keys()
            .copied()
            .filter(|window| !self.is_hidden_tab(*window) && !self.in_step(*window))
            .collect();
        windows.sort_by_key(|window| !self.belongs_to_active(*window));
        windows
    }

    // MARK: Focus

    /// Where focus goes after a switch, in order: the windows that joined it, the last one
    /// first, then the workspace's last focused window, then its other windows. Only windows
    /// last seen shown, never a hidden tab; whether each can take focus is the caller's to
    /// check.
    pub fn focus_after_switch(&self, arrived: &[WindowId]) -> Vec<WindowId> {
        let remembered = self
            .last_focused
            .get(&self.active)
            .map(|window| self.tab_root(*window));
        let members = self.members.keys().copied();
        self.focusable(arrived.iter().rev().copied().chain(remembered).chain(members))
    }

    /// Where focus goes after windows were sent away: the most recently focused window left,
    /// then the workspace's other windows.
    pub fn focus_after_send(&self) -> Vec<WindowId> {
        let recent = self.recently_focused().map(|window| self.tab_root(window));
        let members = self.members.keys().copied();
        self.focusable(recent.chain(members))
    }

    fn focusable(&self, candidates: impl Iterator<Item = WindowId>) -> Vec<WindowId> {
        let mut windows: Vec<WindowId> = Vec::new();
        for window in candidates {
            // Focusing a hidden tab would make its app show that tab instead.
            if self.shows(window) && !self.is_hidden_tab(window) && !windows.contains(&window) {
                windows.push(window);
            }
        }
        windows
    }

    // MARK: Journal

    /// What a restart needs: every window last seen hidden or with pending spots. A hidden
    /// tab comes back with its shown tab, so it's listed only for its pending spots.
    pub fn journal(&self) -> Vec<JournalEntry> {
        self.members
            .iter()
            .filter_map(|(window, member)| {
                let parked = member.parked.filter(|_| !self.is_hidden_tab(*window));
                (parked.is_some() || !member.pending.is_empty()).then(|| JournalEntry {
                    window: *window,
                    workspace: member.workspace.clone(),
                    frame: member.frame,
                    parked,
                    pending: member.pending.clone(),
                })
            })
            .collect()
    }

    /// The journal as it will be once `change` is made to `window`'s record, to be written
    /// before the change can happen on screen.
    pub fn journal_after(&self, window: WindowId, change: impl FnOnce(&mut Session)) -> Vec<JournalEntry> {
        let mut next = self.clone();
        if next.members.contains_key(&window) {
            change(&mut next);
        }
        next.journal()
    }

    // MARK: Pending spots

    /// Keep `spot` pending on `covered`, the windows a hide sent to `to` may move, until the
    /// hide is known to have landed and each is seen elsewhere. A window that had the spot
    /// already, for a reason this session didn't see, as a previous run's journal, keeps it.
    pub(super) fn add_pending(&mut self, to: WindowId, spot: Point, covered: &[WindowId]) {
        let policy = self.policy;
        let mut owned = BTreeSet::new();
        for window in covered {
            let Some(member) = self.members.get_mut(window) else {
                continue;
            };
            let had = member
                .pending
                .iter()
                .any(|known| same_pending(policy, *known, spot));
            let accounted = self
                .hides
                .iter()
                .any(|hide| same_pending(policy, hide.spot, spot) && hide.owned.contains(window));
            if !had || accounted {
                owned.insert(*window);
            }
            add_spot(policy, &mut member.pending, spot);
        }
        if !owned.is_empty() {
            self.hides.push(SentHide {
                spot,
                to,
                landed: false,
                owned,
            });
        }
    }

    /// A show sent to `window` was seen to land, so every hide sent it before has landed.
    /// It's at its home, which is no spot a hide sent it to.
    pub(super) fn show_landed(&mut self, window: WindowId) {
        let root = self.tab_root(window);
        for hide in &mut self.hides {
            if hide.to == root {
                hide.landed = true;
            }
        }
        self.seen_off_spots(window, |_| true);
    }

    /// `window` was read at `frame`, on the parking desktop or not: it drops the spots of
    /// hides that landed that it isn't at.
    pub(super) fn seen_at(&mut self, window: WindowId, frame: Rect, on_parking_desktop: bool) {
        let policy = self.policy;
        self.seen_off_spots(window, |spot| {
            if policy.moves_windows() {
                !super::parking::sits_at(frame, spot)
            } else {
                !on_parking_desktop
            }
        });
    }

    fn seen_off_spots(&mut self, window: WindowId, off: impl Fn(Point) -> bool) {
        let policy = self.policy;
        let mut dropped = Vec::new();
        for hide in &mut self.hides {
            if hide.landed && off(hide.spot) && hide.owned.remove(&window) {
                dropped.push(hide.spot);
            }
        }
        if dropped.is_empty() {
            return;
        }
        self.hides.retain(|hide| !hide.owned.is_empty());
        let hides = &self.hides;
        let still_owed = |spot: Point| {
            hides
                .iter()
                .any(|hide| same_pending(policy, hide.spot, spot) && hide.owned.contains(&window))
        };
        if let Some(member) = self.members.get_mut(&window) {
            member.pending.retain(|known| {
                !dropped.iter().any(|spot| same_pending(policy, *known, *spot)) || still_owed(*known)
            });
        }
    }

    /// Give `window` back the pending spots a previous run journaled for it.
    pub fn restore_pending(&mut self, window: WindowId, spots: &[Point]) {
        let group = self.tab_group(window);
        for member in group {
            if let Some(member) = self.members.get_mut(&member) {
                for spot in spots {
                    add_spot(self.policy, &mut member.pending, *spot);
                }
            }
        }
    }

    /// `window`'s tab group, its shown tab first; `window` alone when it isn't in one.
    pub(super) fn tab_group(&self, window: WindowId) -> Vec<WindowId> {
        let root = self.tab_root(window);
        std::iter::once(root).chain(self.tabs_behind(root)).collect()
    }
}

/// Whether two pending spots are the same one: under desktop parking there's only the one
/// marker.
fn same_pending(policy: ParkingPolicy, a: Point, b: Point) -> bool {
    !policy.moves_windows() || same_spot(a, b)
}

/// Add `spot` to `spots` unless it's there already. Under desktop parking every hide goes to
/// the same desktop, so one marker stands for them all.
pub fn add_spot(policy: ParkingPolicy, spots: &mut Vec<Point>, spot: Point) {
    if !policy.moves_windows() {
        *spots = vec![spot];
    } else if !spots.iter().any(|known| same_spot(*known, spot)) {
        spots.push(spot);
    }
}
