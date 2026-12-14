//! What a workspace change came to: the windows it left where they were and why, whether to
//! try them again, and what to tell the user.

use std::collections::BTreeMap;

use crate::window::WindowId;

/// Why a change left a window where it was.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Left {
    /// Its app didn't answer in time, now or earlier in the same pass.
    NotResponding,
    /// The pass ran out of time before reaching it.
    OutOfTime,
    /// Full screen, or a sheet open.
    CantMove,
    /// It was told to move and didn't end up there.
    Refused,
    /// Its record or tab group changed between reading it and acting on it.
    Changed,
    /// No screen corner is free to hide it in.
    NoSpot,
    /// Minimized while its workspace shows; it shows when un-minimized.
    Minimized,
    /// The user pressed or is dragging it.
    HeldByUser,
    /// A newer change took over, or workspaces stopped.
    Cancelled,
}

impl Left {
    /// The reason as the debug log names it.
    pub fn name(self) -> &'static str {
        match self {
            Left::NotResponding => "notResponding",
            Left::OutOfTime => "outOfTime",
            Left::CantMove => "cantMove",
            Left::Refused => "refused",
            Left::Changed => "changed",
            Left::NoSpot => "noSpot",
            Left::Minimized => "minimized",
            Left::HeldByUser => "heldByUser",
            Left::Cancelled => "cancelled",
        }
    }

    /// Worth trying again a moment later: the window may move then without the user doing
    /// anything, or the user is told what to do.
    pub fn is_retried(self) -> bool {
        !matches!(self, Left::Minimized | Left::HeldByUser | Left::Cancelled)
    }
}

/// What the windows of a change came to so far: those placed and those left, each by its
/// latest visit.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Tally {
    moved: usize,
    left: BTreeMap<WindowId, Left>,
}

impl Tally {
    /// `window` is where the change wants it now; `moved` says whether it had to move.
    pub fn placed(&mut self, window: WindowId, moved: bool) {
        self.left.remove(&window);
        if moved {
            self.moved += 1;
        }
    }

    pub fn leave(&mut self, window: WindowId, why: Left) {
        self.left.insert(window, why);
    }

    pub fn moved(&self) -> usize {
        self.moved
    }

    pub fn left(&self) -> &BTreeMap<WindowId, Left> {
        &self.left
    }

    /// Windows worth trying again.
    pub fn retried(&self) -> Vec<WindowId> {
        self.left
            .iter()
            .filter(|(_, why)| why.is_retried())
            .map(|(window, _)| *window)
            .collect()
    }

    /// What to tell the user about the windows left once a change for `cause` is over, if
    /// anything: one message, for the first reason present in the order the user can act on.
    /// `active` names the workspace showing, which switching to again tries them once more.
    pub fn message(&self, cause: Cause, active: &str) -> Option<String> {
        let count = |reasons: &[Left]| self.left.values().filter(|why| reasons.contains(why)).count();
        let not_responding = count(&[Left::NotResponding, Left::OutOfTime]);
        let cant_move = count(&[Left::CantMove]);
        let refused = count(&[Left::Refused, Left::Changed]);
        let again = Again { cause, active };
        if not_responding > 0 {
            Some(not_responding_message(not_responding, &again))
        } else if cant_move > 0 {
            Some(cant_move_message(cant_move, &again))
        } else if refused > 0 {
            Some(refused_message(refused, &again))
        } else if count(&[Left::NoSpot]) > 0 {
            Some(NO_SPOT.to_owned())
        } else {
            None
        }
    }
}

/// What a change that left windows was for, which says how the message about them reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cause {
    Switch,
    Send,
    Displays,
    Resume,
    Deletion,
}

/// While a change carries on after reporting.
pub const STILL_MOVING: &str = "An app is slow to respond, so some windows are still moving.";
/// Parking needs a screen corner that leaves no more than a sliver of the window showing.
pub const NO_SPOT: &str = "No screen corner is free to hide windows in with these displays.";

/// When the windows were left, and what tries them once more: switching again after a
/// switch, else switching to the workspace showing.
struct Again<'a> {
    cause: Cause,
    active: &'a str,
}

impl Again<'_> {
    /// Added to "stayed where it was", saying when, unless the user just asked for the change.
    fn when(&self) -> &'static str {
        match self.cause {
            Cause::Switch | Cause::Send => "",
            Cause::Displays => " when the displays changed",
            Cause::Resume => " when Snappy resumed",
            Cause::Deletion => " when its workspace was deleted",
        }
    }

    /// What to do, to start a sentence.
    fn to_start(&self) -> String {
        match self.cause {
            Cause::Switch => "Switch again".to_owned(),
            _ => format!("Switch to {} again", self.active),
        }
    }

    /// What to do, to end a sentence.
    fn to_end(&self) -> String {
        match self.cause {
            Cause::Switch => "switch again".to_owned(),
            _ => format!("switch to {} again", self.active),
        }
    }
}

fn not_responding_message(windows: usize, again: &Again) -> String {
    let (when, what) = (again.when(), again.to_start());
    match windows {
        1 => format!(
            "An app isn't responding, so a window stayed where it was{when}. {what} once it responds."
        ),
        _ => format!(
            "An app isn't responding, so {windows} windows stayed where they were{when}. {what} once it responds."
        ),
    }
}

fn cant_move_message(windows: usize, again: &Again) -> String {
    let (when, what) = (again.when(), again.to_end());
    match windows {
        1 => format!(
            "A window has a dialog open or is full screen, so it stayed where it was{when}. Close the dialog or leave full screen, then {what}."
        ),
        _ => format!(
            "{windows} windows have a dialog open or are full screen, so they stayed where they were{when}. Close the dialogs or leave full screen, then {what}."
        ),
    }
}

fn refused_message(windows: usize, again: &Again) -> String {
    let (when, what) = (again.when(), again.to_start());
    match windows {
        1 => format!(
            "An app kept a window from moving, so it stayed where it was{when}. {what} to try once more."
        ),
        _ => format!(
            "Apps kept {windows} windows from moving, so they stayed where they were{when}. {what} to try once more."
        ),
    }
}

/// Why a window wasn't sent to another workspace, when nothing was sent at all.
pub fn not_sent_message(why: Left) -> Option<&'static str> {
    match why {
        Left::NotResponding | Left::OutOfTime => {
            Some("The app isn't responding, so the window wasn't sent. Try again once it responds.")
        }
        Left::CantMove => Some(
            "The window has a dialog open or is full screen, so it wasn't sent. Close the dialog or leave full screen, then try again.",
        ),
        Left::NoSpot => Some(NO_SPOT),
        Left::Refused | Left::Changed | Left::Minimized | Left::HeldByUser | Left::Cancelled => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn left(reasons: &[Left]) -> Tally {
        let mut tally = Tally::default();
        for (index, why) in reasons.iter().enumerate() {
            tally.leave(WindowId(index as u64), *why);
        }
        tally
    }

    #[test]
    fn an_app_not_responding_is_reported_first_and_counts_windows_out_of_time_with_it() {
        assert_eq!(
            left(&[Left::Refused, Left::NotResponding])
                .message(Cause::Switch, "Work")
                .unwrap(),
            "An app isn't responding, so a window stayed where it was. Switch again once it responds."
        );
        assert_eq!(
            left(&[Left::NotResponding, Left::OutOfTime, Left::NotResponding])
                .message(Cause::Switch, "Work")
                .unwrap(),
            "An app isn't responding, so 3 windows stayed where they were. Switch again once it responds."
        );
    }

    #[test]
    fn dialogs_and_full_screen_come_before_refusals() {
        assert_eq!(
            left(&[Left::Refused, Left::CantMove])
                .message(Cause::Switch, "Work")
                .unwrap(),
            "A window has a dialog open or is full screen, so it stayed where it was. Close the dialog or leave full screen, then switch again."
        );
        assert_eq!(
            left(&[Left::CantMove, Left::CantMove])
                .message(Cause::Switch, "Work")
                .unwrap(),
            "2 windows have a dialog open or are full screen, so they stayed where they were. Close the dialogs or leave full screen, then switch again."
        );
    }

    #[test]
    fn refusals_count_windows_that_changed_under_the_change() {
        assert_eq!(
            left(&[Left::Refused]).message(Cause::Switch, "Work").unwrap(),
            "An app kept a window from moving, so it stayed where it was. Switch again to try once more."
        );
        assert_eq!(
            left(&[Left::Refused, Left::Changed])
                .message(Cause::Switch, "Work")
                .unwrap(),
            "Apps kept 2 windows from moving, so they stayed where they were. Switch again to try once more."
        );
        assert_eq!(
            left(&[Left::NoSpot]).message(Cause::Switch, "Work").as_deref(),
            Some(NO_SPOT)
        );
    }

    #[test]
    fn windows_the_user_holds_minimized_or_cancelled_are_neither_reported_nor_retried() {
        let tally = left(&[Left::HeldByUser, Left::Minimized, Left::Cancelled]);
        assert_eq!(tally.message(Cause::Switch, "Work"), None);
        assert!(tally.retried().is_empty());
    }

    #[test]
    fn a_window_placed_later_is_no_longer_left() {
        let mut tally = left(&[Left::NotResponding]);
        assert_eq!(tally.retried(), vec![WindowId(0)]);
        tally.placed(WindowId(0), true);
        assert_eq!(tally.message(Cause::Switch, "Work"), None);
        assert_eq!(tally.moved(), 1);
    }

    #[test]
    fn a_change_the_user_didnt_ask_for_says_when_and_names_the_workspace_to_switch_to() {
        let not_responding = left(&[Left::NotResponding]);
        assert_eq!(
            not_responding.message(Cause::Displays, "Work").unwrap(),
            "An app isn't responding, so a window stayed where it was when the displays changed. Switch to Work again once it responds."
        );
        assert_eq!(
            left(&[Left::CantMove]).message(Cause::Resume, "Work").unwrap(),
            "A window has a dialog open or is full screen, so it stayed where it was when Snappy resumed. Close the dialog or leave full screen, then switch to Work again."
        );
        assert_eq!(
            left(&[Left::Refused, Left::Refused])
                .message(Cause::Deletion, "Work")
                .unwrap(),
            "Apps kept 2 windows from moving, so they stayed where they were when its workspace was deleted. Switch to Work again to try once more."
        );
        assert_eq!(
            not_responding.message(Cause::Send, "Work").unwrap(),
            "An app isn't responding, so a window stayed where it was. Switch to Work again once it responds."
        );
    }

    #[test]
    fn a_send_says_why_nothing_was_sent() {
        assert_eq!(
            not_sent_message(Left::NotResponding),
            Some("The app isn't responding, so the window wasn't sent. Try again once it responds.")
        );
        assert_eq!(not_sent_message(Left::NoSpot), Some(NO_SPOT));
        assert_eq!(not_sent_message(Left::HeldByUser), None);
    }
}
