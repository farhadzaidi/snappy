//! Windows and displays on the fake platform.

use std::time::Duration;

use snappy_core::error::WindowError;
use snappy_core::geometry::{Point, Rect, Size};
use snappy_core::send_to_back::Restacking;
use snappy_core::window::WindowSnapshot;
use snappy_platform::{
    Display, HiddenTab, TabEvidence, TabGroup, WindowId, WindowInfo, WindowState, WindowSystem,
};

use crate::platform::{FakePlatform, PRETEND_TIMEOUT, QueuedWrite, StackChange, not_responding};

/// For a restacking this desktop's capabilities say it can't do.
const CANT_RESTACK: &str = "This desktop can't restack windows that way.";
const NOT_ACTIVE_YET: &str = "This desktop lowers only the active window.";

impl WindowSystem for FakePlatform {
    fn displays(&mut self) -> Vec<Display> {
        self.time += self.display_read_delay;
        self.displays.clone()
    }

    fn window_at(&mut self, point: Point) -> Result<WindowInfo, WindowError> {
        let id = self
            .stacking
            .iter()
            .copied()
            .find(|id| {
                self.windows
                    .get(id)
                    .is_some_and(|w| w.is_shown() && w.frame.contains(point))
            })
            .ok_or_else(|| WindowError::unavailable("No window at the pointer."))?;
        self.eligible(id)
    }

    fn focused_window(&mut self) -> Result<WindowInfo, WindowError> {
        let id = self
            .focused
            .ok_or_else(|| WindowError::unavailable("No movable window is focused."))?;
        self.eligible(id)
    }

    fn frame(&mut self, window: WindowId) -> Result<Rect, WindowError> {
        self.ask(window)?;
        let frame = self.window(window)?.frame;
        if self.display_returns_after_reading == Some(window) {
            self.display_returns_after_reading = None;
            self.main_display_returns();
        }
        Ok(frame)
    }

    fn set_size(&mut self, window: WindowId, size: Size) -> Result<(), WindowError> {
        self.writes.push((window, "size"));
        if let Some(answer) = self.defer(window, QueuedWrite::Size(size)) {
            return answer;
        }
        self.apply_size(window, size)
    }

    fn set_position(&mut self, window: WindowId, origin: Point) -> Result<(), WindowError> {
        self.writes.push((window, "position"));
        if let Some(answer) = self.defer(window, QueuedWrite::Position(origin)) {
            return answer;
        }
        self.apply_position(window, origin)
    }

    fn state(&mut self, window: WindowId) -> Result<WindowState, WindowError> {
        self.state_reads.push(window);
        self.ask(window)?;
        let (state, unanswered) = self
            .window(window)
            .map(|window| (window.state, window.state_unanswered))?;
        if unanswered {
            self.time += PRETEND_TIMEOUT;
            return Err(not_responding());
        }
        Ok(state)
    }

    fn is_closed(&mut self, window: WindowId) -> bool {
        !self.windows.contains_key(&window)
    }

    fn visible_windows(&mut self, app: Option<&str>) -> Vec<WindowInfo> {
        self.front_to_back()
            .into_iter()
            .filter(|id| {
                self.windows.get(id).is_some_and(|w| {
                    w.is_shown()
                        && !w.state.minimized
                        && !w.state.full_screen
                        && app.is_none_or(|app| w.app == app)
                })
            })
            .filter_map(|id| self.info(id))
            .collect()
    }

    /// Like macOS, hidden tabs are listed only while their group is minimized.
    fn all_windows(&mut self) -> Vec<WindowInfo> {
        self.window_listings += 1;
        self.windows
            .iter()
            .filter(|(_, window)| window.tab_of.is_none() || window.state.minimized)
            .filter_map(|(id, _)| self.info(*id))
            .collect()
    }

    /// A stopped app doesn't answer the listing.
    fn app_windows(&mut self, app: &str, _limit: Duration) -> Result<Vec<WindowInfo>, WindowError> {
        self.app_listings += 1;
        self.ask_app(|window| window.app == app)?;
        Ok(self.visible_windows(Some(app)))
    }

    fn windows_occupying(&mut self, frames: &[Rect]) -> Result<Vec<WindowInfo>, WindowError> {
        self.occupancy_queries += 1;
        let mut found = Vec::new();
        for (id, window) in &self.windows {
            let fills = frames
                .iter()
                .any(|frame| snappy_core::placement::swap::fills_zone(window.frame, *frame));
            if fills && window.is_shown() {
                found.extend(self.info(*id));
            }
        }
        Ok(found)
    }

    /// The fake knows its groups, so every hidden tab it reports is one it remembers. A
    /// stopped app doesn't answer the scan.
    fn tab_groups(&mut self, pid: u32) -> Result<Vec<TabGroup>, WindowError> {
        self.ask_app(|window| window.pid == pid)?;
        Ok(self
            .windows
            .iter()
            .filter(|(_, window)| window.tab_of.is_none() && window.pid == pid)
            .filter_map(|(id, _)| {
                let hidden: Vec<HiddenTab> = self
                    .windows
                    .iter()
                    .filter(|(_, window)| window.tab_of == Some(*id))
                    .map(|(hidden, _)| HiddenTab {
                        window: *hidden,
                        evidence: TabEvidence::Remembered,
                    })
                    .collect();
                let shown = self.info(*id)?;
                (!hidden.is_empty()).then_some(TabGroup {
                    shown,
                    tabs: hidden.len() + 1,
                    hidden,
                })
            })
            .collect())
    }

    /// Focusing raises the window, as every platform does. Focusing a hidden tab shows it.
    fn focus(&mut self, window: WindowId) {
        self.stack_changes.push((window, StackChange::Focus));
        if self.ask(window).is_err() {
            return;
        }
        if self
            .windows
            .get(&window)
            .is_some_and(|target| target.tab_of.is_some())
        {
            return self.select_tab(window);
        }
        self.focused = Some(window);
        self.stacking.retain(|id| *id != window);
        self.stacking.insert(0, window);
        self.unshown_reads = self.stack_lag;
    }

    /// Lowering keeps focus where it is, as the desktops that lower windows do.
    fn lower(&mut self, window: WindowId) -> Result<(), WindowError> {
        if !matches!(self.restacking, Restacking::Lower { .. }) {
            return Err(WindowError::unavailable(CANT_RESTACK));
        }
        if self.lowering_refusals > 0 {
            self.lowering_refusals -= 1;
            return Err(WindowError::unavailable(NOT_ACTIVE_YET));
        }
        self.stack_changes.push((window, StackChange::Lower));
        self.window(window)?;
        self.stacking.retain(|id| *id != window);
        self.stacking.push(window);
        Ok(())
    }

    fn stack_below(&mut self, window: WindowId, sibling: WindowId) -> Result<(), WindowError> {
        if self.restacking != (Restacking::Lower { stack_below: true }) {
            return Err(WindowError::unavailable(CANT_RESTACK));
        }
        self.stack_changes
            .push((window, StackChange::StackBelow(sibling)));
        self.window(window)?;
        self.stacking.retain(|id| *id != window);
        let place = self
            .stacking
            .iter()
            .position(|id| *id == sibling)
            .map_or(0, |at| at + 1);
        self.stacking.insert(place, window);
        Ok(())
    }

    /// Raising lands as core's `Raises` counts on, as on macOS. A window whose app is hung
    /// can't be raised.
    fn raise(&mut self, window: WindowId) -> Result<(), WindowError> {
        if self.restacking != Restacking::RaiseOnly {
            return Err(WindowError::unavailable(CANT_RESTACK));
        }
        self.stack_changes.push((window, StackChange::Raise));
        let app = self.writable(window)?.app.clone();
        let active = self
            .focused
            .and_then(|focused| self.windows.get(&focused))
            .map(|w| w.app.clone());
        self.stacking.retain(|id| *id != window);
        let place = match active {
            Some(active) if active != app => self
                .stacking
                .iter()
                .position(|id| self.windows.get(id).is_some_and(|w| w.app == active))
                .map_or(0, |front| front + 1),
            _ => 0,
        };
        self.stacking.insert(place, window);
        self.unshown_reads = self.stack_lag;
        Ok(())
    }

    /// Shows the order once `stack_lag` reads have passed since the last raise or focus.
    fn shows_in_order(&mut self, windows: &[WindowSnapshot]) -> bool {
        if self.unshown_reads > 0 {
            self.unshown_reads -= 1;
            return false;
        }
        let order = self.front_to_back();
        let places: Vec<Option<usize>> = windows
            .iter()
            .map(|window| order.iter().position(|id| *id == window.id))
            .collect();
        places.iter().all(Option::is_some) && places.windows(2).all(|pair| pair[0] < pair[1])
    }

    fn begin_bounds_change(&mut self, window: WindowId) {
        self.writes.push((window, "beginBoundsChange"));
    }

    fn end_bounds_change(&mut self, window: WindowId) -> Duration {
        self.writes.push((window, "endBoundsChange"));
        self.restore_delay
    }

    fn hide_for_workspace(&mut self, window: WindowId, parked: Point) -> Result<(), WindowError> {
        self.place_for_workspace(window, parked, true)
    }

    fn show_for_workspace(&mut self, window: WindowId, origin: Point) -> Result<(), WindowError> {
        self.place_for_workspace(window, origin, false)
    }

    fn activate_self(&mut self) {
        self.self_activations += 1;
        self.focused = None;
    }

    fn pointer(&mut self) -> Point {
        self.pointer
    }
}

impl FakePlatform {
    /// A workspace hide or show, recorded as the writes it is: a move where parking moves
    /// windows; a desktop change, and for a show a move first, under desktop parking.
    fn place_for_workspace(
        &mut self,
        window: WindowId,
        origin: Point,
        hidden: bool,
    ) -> Result<(), WindowError> {
        let moves = self.parking.moves_windows();
        if moves || !hidden {
            self.writes.push((window, "position"));
        }
        if !moves {
            self.writes.push((window, "desktop"));
        }
        let write = if hidden {
            QueuedWrite::Hide(origin)
        } else {
            QueuedWrite::Show(origin)
        };
        if let Some(answer) = self.defer(window, write) {
            return answer;
        }
        self.apply_workspace(window, origin, hidden)
    }

    pub(crate) fn apply_workspace(
        &mut self,
        window: WindowId,
        origin: Point,
        hidden: bool,
    ) -> Result<(), WindowError> {
        if self.parking.moves_windows() || !hidden {
            self.apply_position(window, origin)?;
        }
        if self.parking.moves_windows() {
            return Ok(());
        }
        self.set_parking_desktop(window, hidden)
    }

    pub(crate) fn apply_position(&mut self, window: WindowId, origin: Point) -> Result<(), WindowError> {
        self.writable(window)?;
        let target = self.window_mut(window)?;
        if !target.frozen {
            target.frame = target.frame.with_origin(origin);
        }
        Ok(())
    }

    pub(crate) fn apply_size(&mut self, window: WindowId, size: Size) -> Result<(), WindowError> {
        let frame = self.writable(window)?.frame;
        let on_display = self.fully_on_a_display(frame);
        let target = self.window_mut(window)?;
        if target.frozen || (target.strict_resize && !on_display) {
            return Ok(());
        }
        let accepted = Size::new(
            size.width.max(target.min_size.width),
            size.height.max(target.min_size.height),
        );
        target.frame = Rect::from_origin_size(target.frame.origin(), accepted);
        Ok(())
    }
}
