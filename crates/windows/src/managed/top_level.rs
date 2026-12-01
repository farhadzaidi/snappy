//! Other apps' top-level windows: finding, reading, and moving them from the engine thread.

use std::sync::Arc;
use std::time::{Duration, Instant};

use snappy_core::error::WindowError;
use snappy_core::geometry::{Point, Rect, Size, round};
use snappy_platform::{WindowId, WindowInfo, WindowState};
use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GA_ROOT, GWL_EXSTYLE, GetAncestor, GetForegroundWindow, GetWindowLongW, HWND_BOTTOM,
    HWND_TOP, IsWindow, SET_WINDOW_POS_FLAGS, SW_RESTORE, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_NOZORDER, SetForegroundWindow, SetWindowPos, ShowWindowAsync,
    WS_EX_TOPMOST, WindowFromPoint,
};
use windows::core::BOOL;

use super::frames::{Borders, extent, pixel};
use super::identity::handle_of;
use super::minimized::Minimized;
use super::record::{self, Record, extended_frame, hwnd, visible_frame, window_rect};
use crate::dispatch::Dispatcher;
use crate::events::cursor;
use crate::messages::{
    NO_FOCUSED_WINDOW, NOT_STANDARD, STAYS_ON_TOP, UNDER_ONE_ON_TOP, WINDOW_GONE, unavailable,
};
use crate::shared::{Shared, lock};

/// Writes run on the window's own thread. Wait this long for the window to change,
/// rereading this often.
const WRITE_WAIT: Duration = Duration::from_millis(50);
const WRITE_POLL: Duration = Duration::from_millis(1);
/// A workspace move is checked right after it's made. Wait this long for it to land.
const PLACE_TIMEOUT: Duration = Duration::from_millis(250);
const PLACE_POLL: Duration = Duration::from_millis(5);
/// Workspace moves count as landed within this distance.
const PLACE_TOLERANCE: f64 = 3.0;

/// Async positioning keeps a hung window from blocking the engine thread.
const WRITE_FLAGS: SET_WINDOW_POS_FLAGS =
    SET_WINDOW_POS_FLAGS(SWP_NOZORDER.0 | SWP_NOACTIVATE.0 | SWP_NOOWNERZORDER.0 | SWP_ASYNCWINDOWPOS.0);
/// Lowering and raising change only the window's place in the z-order, asynchronously like
/// every write.
const RESTACK_FLAGS: SET_WINDOW_POS_FLAGS =
    SET_WINDOW_POS_FLAGS(SWP_NOMOVE.0 | SWP_NOSIZE.0 | SWP_NOACTIVATE.0 | SWP_ASYNCWINDOWPOS.0);

pub struct Windows {
    shared: Arc<Shared>,
    dispatcher: Dispatcher,
}

unsafe extern "system" fn collect_window(window: HWND, data: LPARAM) -> BOOL {
    // SAFETY: `data` is the vector `top_level` passed, alive for the enumeration.
    let found = unsafe { &mut *(data.0 as *mut Vec<u32>) };
    found.push(record::handle(window));
    BOOL(1)
}

/// Top-level windows, front to back.
fn top_level() -> Vec<u32> {
    let mut handles: Vec<u32> = Vec::new();
    // SAFETY: the callback only pushes into `handles`, which outlives the call.
    let _ = unsafe { EnumWindows(Some(collect_window), LPARAM(&raw mut handles as isize)) };
    handles
}

impl Windows {
    pub fn new(shared: Arc<Shared>, dispatcher: Dispatcher) -> Windows {
        Windows { shared, dispatcher }
    }

    /// The window `id` still names.
    fn resolve(&self, id: WindowId) -> Result<HWND, WindowError> {
        let owner = lock(&self.shared.registry)
            .owner(id)
            .ok_or_else(|| unavailable(WINDOW_GONE))?;
        let window = hwnd(handle_of(id));
        // SAFETY: a plain query.
        let alive = unsafe { IsWindow(Some(window)) }.as_bool();
        if alive && record::pid(window) == Some(owner.pid) {
            Ok(window)
        } else {
            Err(unavailable(WINDOW_GONE))
        }
    }

    fn record(&self, id: WindowId) -> Result<Record, WindowError> {
        let window = self.resolve(id)?;
        record::read(window, &self.shared).ok_or_else(|| unavailable(WINDOW_GONE))
    }

    /// Describes a window and starts reporting its process's moves.
    fn info(&self, record: &Record) -> WindowInfo {
        let (info, minted) = record.describe(&self.shared);
        if minted.new_process {
            let pid = info.pid;
            self.dispatcher.post(move |main| main.hooks.watch_process(pid));
        }
        info
    }

    fn managed(&self, window: HWND) -> Result<WindowInfo, WindowError> {
        let record = record::read(window, &self.shared).ok_or_else(|| unavailable(NOT_STANDARD))?;
        record.facts.check()?;
        Ok(self.info(&record))
    }

    /// The top-level window under `point`.
    pub fn window_at(&self, point: Point) -> Result<WindowInfo, WindowError> {
        let (x, y) = (pixel(point.x), pixel(point.y));
        let (Some(x), Some(y)) = (x, y) else {
            return Err(unavailable(NOT_STANDARD));
        };
        // SAFETY: plain queries.
        let window = unsafe {
            GetAncestor(
                WindowFromPoint(windows::Win32::Foundation::POINT { x, y }),
                GA_ROOT,
            )
        };
        if window.is_invalid() {
            return Err(unavailable(NOT_STANDARD));
        }
        self.managed(window)
    }

    pub fn focused_window(&self) -> Result<WindowInfo, WindowError> {
        // SAFETY: a plain query.
        let window = unsafe { GetForegroundWindow() };
        if window.is_invalid() {
            return Err(unavailable(NO_FOCUSED_WINDOW));
        }
        self.managed(window)
    }

    pub fn frame(&self, id: WindowId) -> Result<Rect, WindowError> {
        visible_frame(self.resolve(id)?).ok_or_else(|| unavailable(WINDOW_GONE))
    }

    pub fn state(&self, id: WindowId) -> Result<WindowState, WindowError> {
        let facts = self.record(id)?.facts;
        Ok(WindowState {
            full_screen: facts.full_screen(),
            has_sheet: facts.has_modal_popup,
            minimized: facts.minimized,
            on_parking_desktop: false,
        })
    }

    pub fn is_closed(&self, id: WindowId) -> bool {
        self.resolve(id).is_err()
    }

    /// Eligible windows, front to back, that pass `keep`.
    fn eligible(&self, keep: impl Fn(&Record) -> bool) -> Vec<WindowInfo> {
        top_level()
            .into_iter()
            .filter_map(|handle| record::read(hwnd(handle), &self.shared))
            .filter(|record| record.facts.check().is_ok() && keep(record))
            .map(|record| self.info(&record))
            .collect()
    }

    /// Eligible windows that aren't minimized, optionally of one app. Cloaked windows,
    /// such as those on other virtual desktops, are never eligible.
    pub fn visible_windows(&self, app: Option<&str>) -> Vec<WindowInfo> {
        self.eligible(|record| !record.facts.minimized && app.is_none_or(|app| record.process.app == app))
    }

    pub fn all_windows(&self) -> Vec<WindowInfo> {
        self.eligible(|_| true)
    }

    /// Visible eligible windows filling any of `frames`.
    pub fn windows_occupying(&self, frames: &[Rect]) -> Vec<WindowInfo> {
        self.eligible(|record| {
            !record.facts.minimized && frames.iter().any(|zone| fills(record.frame, *zone))
        })
    }

    /// Restores a maximized window so the write applies to its restored frame. Both
    /// requests run in order on the window's thread.
    fn restore_if_maximized(&self, window: HWND, record: &Record) {
        if record.facts.maximized {
            // SAFETY: posts the request to the window's thread.
            let _ = unsafe { ShowWindowAsync(window, SW_RESTORE) };
        }
    }

    fn borders(window: HWND) -> Result<Borders, WindowError> {
        let outer = window_rect(window).ok_or_else(|| unavailable(WINDOW_GONE))?;
        let visible = extended_frame(window).ok_or_else(|| unavailable(WINDOW_GONE))?;
        Ok(Borders::between(outer, visible))
    }

    /// Posts a change to the window's thread, then waits briefly for the window to
    /// change, so the settle procedure's first read already sees the result instead of
    /// waiting out its schedule. A hung window only costs the wait.
    fn write(
        window: HWND,
        target: (i32, i32, i32, i32),
        flags: SET_WINDOW_POS_FLAGS,
    ) -> Result<(), WindowError> {
        let before = window_rect(window).ok_or_else(|| unavailable(WINDOW_GONE))?;
        let (x, y, width, height) = target;
        let unchanged = if flags.contains(SWP_NOSIZE) {
            before.x == f64::from(x) && before.y == f64::from(y)
        } else {
            before.width == f64::from(width) && before.height == f64::from(height)
        };
        if unchanged {
            return Ok(());
        }
        // SAFETY: posts the change to the window's thread.
        unsafe { SetWindowPos(window, None, x, y, width, height, WRITE_FLAGS | flags) }
            .map_err(|_| unavailable(WINDOW_GONE))?;
        let deadline = Instant::now() + WRITE_WAIT;
        while window_rect(window) == Some(before) && Instant::now() < deadline {
            std::thread::sleep(WRITE_POLL);
        }
        Ok(())
    }

    /// Asks a minimized window to come back with its window rectangle at `target`, then
    /// waits briefly for that to land, as `write` does. Each request carries the whole
    /// rectangle, so a resize a hung app hasn't applied yet is undone by a move that follows
    /// it; the settle procedure's reads catch that, and minimized windows are rarely resized.
    fn write_minimized(window: HWND, minimized: &Minimized, target: Rect) -> Result<(), WindowError> {
        let before = minimized.window();
        let unchanged = [
            (before.x, target.x),
            (before.y, target.y),
            (before.width, target.width),
            (before.height, target.height),
        ]
        .iter()
        .all(|(now, wanted)| *now == round(*wanted));
        if unchanged {
            return Ok(());
        }
        minimized.request(target)?;
        let deadline = Instant::now() + WRITE_WAIT;
        while Minimized::is(window)
            && Minimized::read(window).is_ok_and(|now| now.window() == before)
            && Instant::now() < deadline
        {
            std::thread::sleep(WRITE_POLL);
        }
        Ok(())
    }

    /// Moves a window. A minimized one stays minimized and comes back at `origin`.
    pub fn set_position(&self, id: WindowId, origin: Point) -> Result<(), WindowError> {
        let record = self.record(id)?;
        let window = record.hwnd;
        if let Some(minimized) = &record.minimized {
            let minimized = minimized.as_ref().map_err(Clone::clone)?;
            return Self::write_minimized(window, minimized, minimized.window_at(origin));
        }
        self.restore_if_maximized(window, &record);
        let target = Self::borders(window)?.window_origin(origin);
        let (Some(x), Some(y)) = (pixel(target.x), pixel(target.y)) else {
            return Err(WindowError::InvalidFrame);
        };
        Self::write(window, (x, y, 0, 0), SWP_NOSIZE)
    }

    /// Resizes a window. A minimized one stays minimized and comes back at `size`.
    pub fn set_size(&self, id: WindowId, size: Size) -> Result<(), WindowError> {
        let record = self.record(id)?;
        let window = record.hwnd;
        if let Some(minimized) = &record.minimized {
            let minimized = minimized.as_ref().map_err(Clone::clone)?;
            return Self::write_minimized(window, minimized, minimized.window_sized(size));
        }
        self.restore_if_maximized(window, &record);
        let target = Self::borders(window)?.window_size(size);
        let (Some(width), Some(height)) = (extent(target.width), extent(target.height)) else {
            return Err(WindowError::InvalidFrame);
        };
        Self::write(window, (0, 0, width, height), SWP_NOMOVE)
    }

    /// Moves a window for a workspace change and waits briefly for the move to land, so
    /// the check that follows sees it.
    pub fn place(&self, id: WindowId, origin: Point) -> Result<(), WindowError> {
        self.set_position(id, origin)?;
        let deadline = Instant::now() + PLACE_TIMEOUT;
        loop {
            let frame = self.frame(id)?;
            let landed =
                (frame.x - origin.x).abs() < PLACE_TOLERANCE && (frame.y - origin.y).abs() < PLACE_TOLERANCE;
            if landed || Instant::now() >= deadline {
                return Ok(());
            }
            std::thread::sleep(PLACE_POLL);
        }
    }

    /// Puts a window behind every other, leaving its frame, a maximized state, and focus
    /// alone. A window that stays on top would lose that for good, so it's left in front.
    pub fn lower(&self, id: WindowId) -> Result<(), WindowError> {
        let window = self.resolve(id)?;
        if stays_on_top(window) {
            return Err(unavailable(STAYS_ON_TOP));
        }
        // SAFETY: posts the change to the window's thread.
        unsafe { SetWindowPos(window, Some(HWND_BOTTOM), 0, 0, 0, 0, RESTACK_FLAGS) }
            .map_err(|_| unavailable(WINDOW_GONE))
    }

    /// Puts a window directly behind `sibling` in the z-order, leaving its frame, a maximized
    /// state, and focus alone. Behind a window that stays on top, it would stay on top too,
    /// so it's left where it is, at the top of the others.
    pub fn stack_below(&self, id: WindowId, sibling: WindowId) -> Result<(), WindowError> {
        let window = self.resolve(id)?;
        let sibling = self.resolve(sibling)?;
        if stays_on_top(sibling) && !stays_on_top(window) {
            return Err(unavailable(UNDER_ONE_ON_TOP));
        }
        // SAFETY: posts the change to the window's thread, after any focusing on its way.
        unsafe { SetWindowPos(window, Some(sibling), 0, 0, 0, 0, RESTACK_FLAGS) }
            .map_err(|_| unavailable(WINDOW_GONE))
    }

    /// Raises a window and makes it the foreground window. Activating alone leaves a window
    /// that's already the foreground one where it is in the z-order, as a lowered one is, so
    /// it's raised first, on its own thread, after any lowering still on its way there.
    pub fn focus(&self, id: WindowId) {
        if let Ok(window) = self.resolve(id) {
            // SAFETY: posts the change to the window's thread.
            let _ = unsafe { SetWindowPos(window, Some(HWND_TOP), 0, 0, 0, 0, RESTACK_FLAGS) };
            // SAFETY: a plain request; Windows refuses it unless input just happened.
            let _ = unsafe { SetForegroundWindow(window) };
        }
    }

    /// Makes Snappy's hidden window the foreground, so typing reaches no app.
    pub fn activate_self(&self) {
        // SAFETY: a plain request for this process's own window.
        let _ = unsafe { SetForegroundWindow(self.dispatcher.window()) };
    }

    pub fn pointer(&self) -> Point {
        cursor()
    }
}

/// Whether a window stays on top of the others.
fn stays_on_top(window: HWND) -> bool {
    // SAFETY: a plain read of the window's extended style.
    let extended = unsafe { GetWindowLongW(window, GWL_EXSTYLE) } as u32;
    extended & WS_EX_TOPMOST.0 != 0
}

/// A window fills a zone by the same rule snapping uses.
fn fills(frame: Rect, zone: Rect) -> bool {
    snappy_core::placement::swap::fills_zone(frame, zone)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn occupants_fill_the_zone_within_tolerance() {
        let zone = Rect::new(12.0, 12.0, 940.0, 1004.0);
        assert!(fills(Rect::new(14.0, 10.0, 936.0, 1008.0), zone));
        assert!(!fills(Rect::new(100.0, 12.0, 852.0, 1004.0), zone));
    }

    #[test]
    fn handles_round_trip_with_sign_extension() {
        assert_eq!(record::handle(hwnd(0x0001_02a4)), 0x0001_02a4);
        assert_eq!(record::handle(hwnd(0xffff_fff0)), 0xffff_fff0);
    }
}
