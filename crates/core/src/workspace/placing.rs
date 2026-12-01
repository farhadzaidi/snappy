//! Placing one window at a time: what a read says about where it is (`observe`), where a
//! change wants it (`placement`), and the records an effect leaves first, so that a window
//! is never somewhere its records can't bring it back from.

use super::parking::{
    ParkingPolicy, is_parked, parking_origin, reachable, shows_on, sits_at, title_bar_reachable,
};
use super::report::Left;
use super::session::{Member, Session, add_spot};
use crate::geometry::{Point, Rect};
use crate::window::WindowId;

/// What a visit is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Goal {
    /// Put the window where its workspace and the displays say: shown while its workspace
    /// is active, hidden otherwise.
    Reconcile,
    /// Show it whatever its workspace, as when quitting or turning workspaces off.
    Restore,
    /// Hide it for another workspace, which it then belongs to.
    Send(String),
}

/// What one read of a window found.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WindowFacts {
    pub frame: Rect,
    /// Neither full screen nor showing a sheet.
    pub movable: bool,
    pub minimized: bool,
    /// On the platform's parking desktop; only desktop parking reports it.
    pub on_parking_desktop: bool,
}

/// What a visit does with a window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Placement {
    /// Where it should be already.
    Stays,
    /// Bring it on screen with its frame at this origin.
    Show(Point),
    /// Hide it at this spot.
    Hide(Point),
    /// Record it hidden at this spot without moving it: a minimized window isn't on screen.
    RecordHidden(Point),
    /// Record it shown without moving it: it's at its home already.
    RecordShown,
    /// Leave it where it is.
    Leave(Left),
}

impl Placement {
    /// Whether the window has to be moved.
    pub fn moves(self) -> bool {
        matches!(self, Placement::Show(_) | Placement::Hide(_))
    }
}

impl Session {
    /// Record what a read of `window` found. Records change only by seeing: a window seen
    /// hidden is recorded hidden where it is; one seen shown is recorded shown, and its home
    /// is taken from it only when it was believed shown already, so a window its app
    /// brought back keeps its home. A minimized window isn't on screen, so only seeing it
    /// hidden changes whether it's recorded hidden; its frame is where it comes back, so one
    /// believed shown still takes its home from it, but only where it shows on a display
    /// Snappy knows, never off screen, as where a hide that landed late put it. That holds
    /// under desktop parking too, where a frame off every display is no home either. Pending
    /// spots never change here.
    pub fn observe(&mut self, window: WindowId, facts: &WindowFacts, displays: &[Rect]) {
        let policy = self.policy;
        let Some(member) = self.members.get_mut(&window) else {
            return;
        };
        let believed_shown = member.parked.is_none();
        if seen_hidden(policy, member, facts, displays) {
            member.parked = Some(facts.frame.origin());
        } else if believed_shown && (!facts.minimized || shows_on(facts.frame, displays)) {
            member.frame = facts.frame;
        } else if !facts.minimized {
            member.parked = None;
        }
        self.follow_tabs(window);
    }

    /// Where `goal` wants `window`, which was just observed as `facts`.
    pub fn placement(
        &self,
        window: WindowId,
        goal: &Goal,
        facts: &WindowFacts,
        displays: &[Rect],
    ) -> Placement {
        let Some(member) = self.members.get(&window) else {
            return Placement::Stays;
        };
        let hidden = member.parked.is_some();
        match goal {
            Goal::Reconcile => {
                let show = member.workspace == self.active();
                self.reconcile(window, show, hidden, facts, displays)
            }
            Goal::Send(to) if *to == self.active() => Placement::Stays,
            Goal::Send(_) => self.reconcile(window, false, hidden, facts, displays),
            Goal::Restore if !hidden => Placement::Stays,
            Goal::Restore => {
                let home = self.home_origin(window);
                if self.shown_at(facts, home) {
                    Placement::RecordShown
                } else if facts.movable {
                    Placement::Show(home)
                } else {
                    Placement::Leave(Left::CantMove)
                }
            }
        }
    }

    /// Shown when `show`, hidden otherwise, with hidden ones at the current displays' parking
    /// spot. A shown window stays where the system put it after a display change, unless the
    /// user can't reach its title bar: the system places windows for the new displays itself,
    /// and may move them back while Snappy works, as when a display that blinked out returns.
    /// `hidden` is whether the window is recorded hidden.
    fn reconcile(
        &self,
        window: WindowId,
        show: bool,
        hidden: bool,
        facts: &WindowFacts,
        displays: &[Rect],
    ) -> Placement {
        let wanted = match (show, hidden) {
            (true, false) => {
                let pulled_in = self
                    .work_areas
                    .as_deref()
                    .filter(|areas| !title_bar_reachable(facts.frame, areas))
                    .map(|areas| reachable(facts.frame, areas).origin());
                match pulled_in {
                    Some(origin) if !facts.minimized && !sits_at(facts.frame, origin) => {
                        Placement::Show(origin)
                    }
                    _ => return Placement::Stays,
                }
            }
            (true, true) if facts.minimized => return Placement::Leave(Left::Minimized),
            (true, true) => Placement::Show(self.home_origin(window)),
            (false, _) => match parking_origin(self.policy, facts.frame, displays) {
                None if hidden => return Placement::Stays,
                None => return Placement::Leave(Left::NoSpot),
                Some(_) if hidden && facts.minimized => return Placement::Stays,
                Some(spot) if hidden && sits_at(facts.frame, spot) => return Placement::Stays,
                Some(spot) if facts.minimized => return Placement::RecordHidden(spot),
                Some(spot) => Placement::Hide(spot),
            },
        };
        if facts.movable {
            wanted
        } else {
            Placement::Leave(Left::CantMove)
        }
    }

    /// Where `window` shows: its home, kept reachable after a display change.
    fn home_origin(&self, window: WindowId) -> Point {
        let home = self
            .members
            .get(&window)
            .map(|member| member.frame)
            .unwrap_or_default();
        match &self.work_areas {
            Some(areas) => reachable(home, areas).origin(),
            None => home.origin(),
        }
    }

    /// Whether a window read as `facts` shows with its frame at `origin`.
    fn shown_at(&self, facts: &WindowFacts, origin: Point) -> bool {
        sits_at(facts.frame, origin) && (self.policy.moves_windows() || !facts.on_parking_desktop)
    }

    /// Whether `placement` was carried out, by the read just observed as `facts`. A hide is
    /// carried out once the window looks hidden on `displays`: one still at a spot a hide
    /// once put it, which new displays left in view, isn't.
    pub fn reached(&self, placement: Placement, facts: &WindowFacts, displays: &[Rect]) -> bool {
        match placement {
            Placement::Show(origin) => self.shown_at(facts, origin),
            Placement::Hide(_) => is_parked(self.policy, facts.frame, displays, facts.on_parking_desktop),
            Placement::Stays | Placement::RecordHidden(_) | Placement::RecordShown => true,
            Placement::Leave(_) => false,
        }
    }

    // MARK: Record changes for effects

    /// Make the records `placement` leaves before it's carried out, which the journal must
    /// list first (`journal_after`): a send's window belongs to its new workspace from now
    /// on, and a minimized window is recorded hidden where it would be parked. A hide's spot
    /// stays pending from now on for the window's tab group and for `same_app`, the other
    /// windows of its process, since a queued hide may move a whole group whether or not
    /// Snappy knows it. Other placements leave no record first.
    pub fn begin(&mut self, window: WindowId, goal: &Goal, placement: Placement, same_app: &[WindowId]) {
        let (Placement::Hide(spot) | Placement::RecordHidden(spot)) = placement else {
            return;
        };
        if let Goal::Send(to) = goal {
            self.begin_send(window, to);
        }
        if let Placement::Hide(_) = placement {
            self.begin_hide(window, spot, same_app);
        } else {
            self.record_hidden(window, spot);
        }
    }

    /// Record what a read after carrying out `placement` found, and return whether the
    /// window got where it was meant to. One that did needs no other look for the displays as
    /// they are now, and a show that landed gives it its home where it landed.
    pub fn read_back(
        &mut self,
        window: WindowId,
        placement: Placement,
        facts: &WindowFacts,
        displays: &[Rect],
    ) -> bool {
        self.observe(window, facts, displays);
        if !self.reached(placement, facts, displays) {
            return false;
        }
        if let Placement::Show(_) = placement {
            self.record_shown(window, facts.frame);
        }
        self.mark_checked(window);
        true
    }

    fn begin_hide(&mut self, window: WindowId, spot: Point, same_app: &[WindowId]) {
        let policy = self.policy;
        let mut covered = self.tab_group(window);
        covered.extend_from_slice(same_app);
        for member in covered {
            if let Some(member) = self.members.get_mut(&member) {
                add_spot(policy, &mut member.pending, spot);
            }
        }
    }

    /// `window` and its tab group belong to `to` from now on.
    fn begin_send(&mut self, window: WindowId, to: &str) {
        let root = self.tab_root(window);
        if let Some(member) = self.members.get_mut(&root) {
            to.clone_into(&mut member.workspace);
        }
        self.follow_tabs(root);
    }

    fn record_hidden(&mut self, window: WindowId, spot: Point) {
        if let Some(member) = self.members.get_mut(&window) {
            member.parked = Some(spot);
        }
        self.follow_tabs(window);
    }

    /// Record `window` shown at `frame`, its home from now on: a show landed there, or it
    /// was found there already.
    pub fn record_shown(&mut self, window: WindowId, frame: Rect) {
        if let Some(member) = self.members.get_mut(&window) {
            member.parked = None;
            member.frame = frame;
        }
        self.follow_tabs(window);
    }
}

/// Whether `member`, read as `facts`, is hidden. Under desktop parking only the platform can
/// tell. Otherwise a window still at the spot it was last seen hidden at counts, even if new
/// displays made that an ordinary position, and so does any window showing at most a sliver,
/// unless it's minimized: a minimized window isn't on screen wherever its frame says, and it
/// comes back to its own. One minimized off screen at one of its pending spots counts all the
/// same: a hide that landed late put it there, and it would come back there.
fn seen_hidden(policy: ParkingPolicy, member: &Member, facts: &WindowFacts, displays: &[Rect]) -> bool {
    if !policy.moves_windows() {
        return facts.on_parking_desktop;
    }
    let at_pending_spot = member.pending.iter().any(|spot| sits_at(facts.frame, *spot));
    member.parked.is_some_and(|spot| sits_at(facts.frame, spot))
        || (is_parked(policy, facts.frame, displays, false) && (!facts.minimized || at_pending_spot))
}
