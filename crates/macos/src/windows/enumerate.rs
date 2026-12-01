//! Listing windows: visible ones, every one, and the ones filling zones at a swap drop.

use std::time::Duration;

use snappy_core::error::WindowError;
use snappy_core::geometry::Rect;
use snappy_platform::WindowInfo;

use super::eligibility::AppFacts;
use super::occupancy::{
    ServerWindow, SwapCandidate, has_on_screen_window, is_on_screen, match_occupants, occupants_by_process,
    same_frame, unambiguous,
};
use super::operations::has_sheet;
use super::registry;
use super::server;
use super::stack_order::stacking_positions;
use super::time_limit::TimeLimit;
use super::tracked::{Windows, answered_minimized, answered_window_facts, gone};
use crate::apps;
use crate::ax::{self, AxElement, AxError, answered, names};
use crate::messages::{
    SWAP_LIST_UNREADABLE, SWAP_NEEDS_PERMISSION, SWAP_NOT_RESPONDING, SWAP_UNSUPPORTED_OCCUPANT, unavailable,
};
use crate::thresholds::{AX_ENUMERATION_TIMEOUT, AX_RECOVERY_TIMEOUT};

impl Windows {
    /// Visible managed windows on the current Space, optionally of one app, frontmost
    /// first. Apps come in no particular order, so windows are put in the order of the
    /// window server's list, which never names them (`stacking_positions`). Only the apps
    /// that list shows a window of are looked at: most running apps have none here, and
    /// each one asked is a round trip.
    pub fn visible_windows(&self, only: Option<&str>) -> Vec<WindowInfo> {
        if !ax::is_trusted() {
            return Vec::new();
        }
        let rows = server::on_screen_windows().unwrap_or_default();
        // An app that doesn't answer lists no windows here.
        let mut windows: Vec<(usize, WindowInfo)> = shown_apps(only, &rows)
            .flat_map(|facts| {
                self.visible_windows_of(&facts, &rows, &TimeLimit::NONE)
                    .unwrap_or_default()
            })
            .collect();
        windows.sort_by_key(|(position, _)| *position);
        windows.into_iter().map(|(_, window)| window).collect()
    }

    /// `app`'s windows as `visible_windows` lists them, within about `limit`. An app that
    /// doesn't answer, or takes longer, is reported as not responding, never as having no
    /// windows, so it's asked again later.
    pub fn app_windows(&self, app: &str, limit: Duration) -> Result<Vec<WindowInfo>, WindowError> {
        if !ax::is_trusted() {
            return Ok(Vec::new());
        }
        let limit = TimeLimit::starting_now(limit);
        let rows = server::on_screen_windows().unwrap_or_default();
        let mut windows = Vec::new();
        for facts in shown_apps(Some(app), &rows) {
            windows.extend(self.visible_windows_of(&facts, &rows, &limit).map_err(gone)?);
        }
        windows.sort_by_key(|(position, _)| *position);
        Ok(windows.into_iter().map(|(_, window)| window).collect())
    }

    /// Eligible, unminimized windows that the window server shows on screen, each with where
    /// it stands in the window server's front-to-back list. Windows sharing an identical
    /// frame are skipped unless one is focused or the window server shows each of them
    /// (`unambiguous`). Accessibility lists an app's windows front to back, so the ones kept
    /// with one frame take that frame's rows in this order, and each window kept is known by
    /// its row's number from then on. Each question is a round trip to the app, so the frame,
    /// which rules out the windows on other Spaces, is asked first.
    /// A timeout in any read, or `limit` passing, is an error, so a window is never left
    /// out only because its app was slow to answer.
    fn visible_windows_of(
        &self,
        facts: &AppFacts,
        rows: &[ServerWindow],
        limit: &TimeLimit,
    ) -> Result<Vec<(usize, WindowInfo)>, AxError> {
        let Some(application) = AxElement::application(facts.pid, AX_ENUMERATION_TIMEOUT) else {
            return Ok(Vec::new());
        };
        let mut candidates: Vec<(AxElement, Rect)> = Vec::new();
        for window in listed_windows(&application)? {
            limit.check()?;
            let Some(frame) = answered(window.frame())? else {
                continue;
            };
            if is_on_screen(frame, facts.pid, rows)
                && answered_window_facts(&window)?.check().is_ok()
                && !answered_minimized(&window)?
            {
                candidates.push((window, frame));
            }
        }
        let focused = application.element_attribute(names::FOCUSED_WINDOW);
        let focused =
            focused.and_then(|focused| candidates.iter().position(|(window, _)| *window == focused));
        let frames: Vec<Rect> = candidates.iter().map(|(_, frame)| *frame).collect();
        let kept: Vec<&(AxElement, Rect)> = candidates
            .iter()
            .zip(unambiguous(&frames, focused, facts.pid, rows))
            .filter(|(_, keep)| *keep)
            .map(|(candidate, _)| candidate)
            .collect();
        let kept_frames: Vec<Rect> = kept.iter().map(|(_, frame)| *frame).collect();
        Ok(kept
            .iter()
            .zip(stacking_positions(&kept_frames, facts.pid, rows))
            .map(|((window, frame), position)| {
                let info = self.describe(window, *frame, facts);
                if let Some(row) = rows.get(position) {
                    registry::lock(&self.registry).set_number(info.id, row.number);
                }
                (position, info)
            })
            .collect())
    }

    /// Every managed window, including minimized, hidden, and parked ones. Journal
    /// replay relies on this list, so it uses the recovery timeout.
    pub fn all_windows(&self) -> Vec<WindowInfo> {
        if !ax::is_trusted() {
            return Vec::new();
        }
        managed_apps()
            .flat_map(|facts| {
                let Some(application) = AxElement::application(facts.pid, AX_RECOVERY_TIMEOUT) else {
                    return Vec::new();
                };
                listed_or_none(&application, AX_RECOVERY_TIMEOUT)
                    .into_iter()
                    .filter_map(|window| self.info(&window, &facts).ok())
                    .collect()
            })
            .collect()
    }

    /// The windows filling any of `zones` at a swap drop: window-server frames
    /// that fill a zone, matched to their owners' Accessibility windows. Any doubt
    /// cancels the swap with its message.
    pub fn windows_occupying(&self, zones: &[Rect]) -> Result<Vec<WindowInfo>, WindowError> {
        if !ax::is_trusted() {
            return Err(unavailable(SWAP_NEEDS_PERMISSION));
        }
        let rows = server::on_screen_windows().ok_or_else(|| unavailable(SWAP_LIST_UNREADABLE))?;
        let mut found = Vec::new();
        for (pid, frames) in occupants_by_process(&rows, zones, apps::own_pid()) {
            let app = apps::running(pid).ok_or_else(|| unavailable(SWAP_UNSUPPORTED_OCCUPANT))?;
            let facts = apps::facts(&app);
            if !facts.is_supported() {
                return Err(unavailable(SWAP_UNSUPPORTED_OCCUPANT));
            }
            found.extend(self.occupants_of(&facts, &frames)?);
        }
        Ok(found)
    }

    fn occupants_of(&self, facts: &AppFacts, frames: &[Rect]) -> Result<Vec<WindowInfo>, WindowError> {
        let application = AxElement::application(facts.pid, AX_ENUMERATION_TIMEOUT)
            .ok_or_else(|| unavailable(SWAP_NOT_RESPONDING))?;
        let windows = application
            .elements_attribute(names::WINDOWS, AX_ENUMERATION_TIMEOUT)
            .map_err(|_| unavailable(SWAP_NOT_RESPONDING))?;
        let candidates: Vec<SwapCandidate> = windows
            .iter()
            .map(|window| swap_candidate(window, frames))
            .collect::<Result<_, _>>()
            .map_err(|_| unavailable(SWAP_NOT_RESPONDING))?;
        let matched = match_occupants(frames, &candidates)?;
        Ok(matched
            .into_iter()
            .filter_map(|index| Some(self.describe(&windows[index], candidates[index].frame?, facts)))
            .collect())
    }
}

/// Running apps, optionally only `only`, that Snappy may manage and that show a window in
/// the window server's list `rows`. Most running apps show none here, and each one asked is
/// a round trip.
fn shown_apps<'a>(only: Option<&'a str>, rows: &'a [ServerWindow]) -> impl Iterator<Item = AppFacts> + 'a {
    apps::all_running()
        .into_iter()
        .filter(|app| has_on_screen_window(apps::pid(app), rows))
        .map(|app| apps::facts(&app))
        .filter(|facts| facts.is_supported() && !facts.hidden)
        .filter(move |facts| only.is_none_or(|only| facts.identifier == only))
}

/// Running apps whose windows Snappy may manage.
fn managed_apps() -> impl Iterator<Item = AppFacts> {
    apps::all_running()
        .into_iter()
        .map(|app| apps::facts(&app))
        .filter(AppFacts::is_supported)
}

/// An app's windows, each set to answer within `timeout`. Unresponsive apps list none.
fn listed_or_none(application: &AxElement, timeout: f32) -> Vec<AxElement> {
    application
        .elements_attribute(names::WINDOWS, timeout)
        .unwrap_or_default()
}

/// The app's windows. A timeout is an error, never "no windows", which would make every
/// window Snappy knows look like a hidden tab, or an app Snappy hasn't met look like one
/// with no windows.
pub(super) fn listed_windows(application: &AxElement) -> Result<Vec<AxElement>, AxError> {
    Ok(answered(application.elements_attribute(names::WINDOWS, AX_ENUMERATION_TIMEOUT))?.unwrap_or_default())
}

/// Reads a window's frame, and its swappability only when the frame matches one of
/// `frames`, since the others are never consulted. A timeout in any read is an error, never
/// read as an answer.
fn swap_candidate(window: &AxElement, frames: &[Rect]) -> Result<SwapCandidate, AxError> {
    let frame = answered(window.frame())?;
    let relevant = frame.is_some_and(|frame| frames.iter().any(|server| same_frame(frame, *server)));
    if !relevant {
        return Ok(SwapCandidate {
            frame,
            minimized: false,
            movable: true,
        });
    }
    Ok(SwapCandidate {
        frame,
        minimized: answered_minimized(window)?,
        movable: answered_window_facts(window)?.check().is_ok() && !has_sheet(window)?,
    })
}
