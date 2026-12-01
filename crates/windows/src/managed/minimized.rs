//! Minimized windows. Windows keeps a minimized window far off screen, at (-32000, -32000)
//! at 100% scale, showing only its title bar there, so Snappy takes its frame from where it
//! comes back: the normal rectangle of its placement. Moving a minimized window changes that
//! rectangle and leaves it minimized. One minimized while maximized comes back maximized,
//! and still reports that rectangle, where it goes once restored from maximized. Placements
//! are in the caller's DPI space, physical pixels for Snappy, even for apps that aren't DPI
//! aware.

use snappy_core::error::WindowError;
use snappy_core::geometry::{Point, Rect, Size};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromRect, MonitorFromWindow,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GetWindowLongW, GetWindowPlacement, IsIconic, SW_SHOWMINNOACTIVE, SetWindowPlacement,
    WINDOWPLACEMENT, WPF_ASYNCWINDOWPLACEMENT, WS_EX_TOOLWINDOW,
};

use super::frames::{Borders, extent, pixel};
use super::record::{extended_frame, rect, window_rect};
use crate::messages::{WINDOW_GONE, unavailable};

/// A minimized window and where it comes back.
#[derive(Debug, Clone)]
pub struct Minimized {
    hwnd: HWND,
    placement: WINDOWPLACEMENT,
    /// Its window rectangle once restored, in screen coordinates.
    window: Rect,
    borders: Borders,
}

impl Minimized {
    /// Whether the window is minimized.
    pub fn is(hwnd: HWND) -> bool {
        // SAFETY: a plain query.
        unsafe { IsIconic(hwnd) }.as_bool()
    }

    /// Where a minimized window comes back. An error when that can't be read, never the
    /// frame it has while minimized, which is off screen. Reading the placement sends the
    /// window no message.
    pub fn read(hwnd: HWND) -> Result<Minimized, WindowError> {
        let gone = || unavailable(WINDOW_GONE);
        let mut placement = WINDOWPLACEMENT {
            length: size_of::<WINDOWPLACEMENT>() as u32,
            ..WINDOWPLACEMENT::default()
        };
        // SAFETY: a valid out pointer with its length set.
        unsafe { GetWindowPlacement(hwnd, &mut placement) }.map_err(|_| gone())?;
        // For a minimized window, the nearest monitor is the one it comes back on.
        // SAFETY: a plain query.
        let monitor = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
        let offset = workspace_offset(hwnd, monitor).ok_or_else(gone)?;
        let normal = rect(placement.rcNormalPosition);
        let window = window_rect(hwnd).ok_or_else(gone)?;
        let borders = Borders::between(window, extended_frame(hwnd).ok_or_else(gone)?).restored();
        Ok(Minimized {
            hwnd,
            placement,
            window: Rect::new(
                normal.x + offset.x,
                normal.y + offset.y,
                normal.width,
                normal.height,
            ),
            borders,
        })
    }

    /// The frame users see once it's restored.
    pub fn frame(&self) -> Rect {
        self.borders.visible_frame(self.window)
    }

    /// Its window rectangle once restored, invisible borders included.
    pub fn window(&self) -> Rect {
        self.window
    }

    /// Its window rectangle once restored, moved so its visible frame starts at `origin`.
    pub fn window_at(&self, origin: Point) -> Rect {
        Rect::from_origin_size(self.borders.window_origin(origin), self.window.size())
    }

    /// Its window rectangle once restored, sized so its visible frame is `size`.
    pub fn window_sized(&self, size: Size) -> Rect {
        Rect::from_origin_size(self.window.origin(), self.borders.window_size(size))
    }

    /// Asks for it to come back with its window rectangle at `target`, keeping it minimized
    /// and how it comes back (maximized or not). Like every write, the request runs on the
    /// window's own thread, so a hung app can't block the caller. Restored by the user before
    /// the request runs, it's minimized again; that's the moment between a read and a write.
    pub fn request(&self, target: Rect) -> Result<(), WindowError> {
        let screen = screen_rect(target).ok_or(WindowError::InvalidFrame)?;
        // SAFETY: a plain query with a valid rectangle.
        let monitor = unsafe { MonitorFromRect(&screen, MONITOR_DEFAULTTONEAREST) };
        let offset = workspace_offset(self.hwnd, monitor).ok_or_else(|| unavailable(WINDOW_GONE))?;
        let mut placement = self.placement;
        placement.rcNormalPosition = workspace_rect(screen, offset).ok_or(WindowError::InvalidFrame)?;
        placement.flags |= WPF_ASYNCWINDOWPLACEMENT;
        placement.showCmd = SW_SHOWMINNOACTIVE.0 as u32;
        // SAFETY: a placement read from this window, with its length set.
        unsafe { SetWindowPlacement(self.hwnd, &placement) }.map_err(|_| unavailable(WINDOW_GONE))
    }
}

/// `frame` in whole pixels, or `None` when it isn't representable.
fn screen_rect(frame: Rect) -> Option<RECT> {
    let (left, top) = (pixel(frame.x)?, pixel(frame.y)?);
    let (width, height) = (extent(frame.width)?, extent(frame.height)?);
    Some(RECT {
        left,
        top,
        right: left.checked_add(width)?,
        bottom: top.checked_add(height)?,
    })
}

/// `screen` in workspace coordinates, `offset` from screen ones.
fn workspace_rect(screen: RECT, offset: Point) -> Option<RECT> {
    let (dx, dy) = (pixel(offset.x)?, pixel(offset.y)?);
    Some(RECT {
        left: screen.left.checked_sub(dx)?,
        top: screen.top.checked_sub(dy)?,
        right: screen.right.checked_sub(dx)?,
        bottom: screen.bottom.checked_sub(dy)?,
    })
}

/// How far `monitor`'s workspace coordinates, which placements use, are from screen
/// coordinates: the work area's offset, as a taskbar at the top or left moves it. Tool
/// windows' placements are in screen coordinates.
fn workspace_offset(hwnd: HWND, monitor: HMONITOR) -> Option<Point> {
    // SAFETY: a plain read of the window's extended style.
    let extended = unsafe { GetWindowLongW(hwnd, GWL_EXSTYLE) } as u32;
    if extended & WS_EX_TOOLWINDOW.0 != 0 {
        return Some(Point::default());
    }
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..MONITORINFO::default()
    };
    // SAFETY: cbSize is set.
    unsafe { GetMonitorInfoW(monitor, &mut info) }
        .as_bool()
        .then(|| offset_between(rect(info.rcMonitor), rect(info.rcWork)))
}

/// What workspace coordinates add to give screen coordinates on a monitor.
fn offset_between(monitor: Rect, work_area: Rect) -> Point {
    Point::new(work_area.x - monitor.x, work_area.y - monitor.y)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workspace_coordinates_start_at_the_work_area() {
        let monitor = Rect::new(1920.0, 0.0, 1920.0, 1080.0);
        let below_a_taskbar_on_top = Rect::new(1920.0, 48.0, 1920.0, 1032.0);
        assert_eq!(
            offset_between(monitor, below_a_taskbar_on_top),
            Point::new(0.0, 48.0)
        );
        let above_a_taskbar_at_the_bottom = Rect::new(0.0, 0.0, 1920.0, 1032.0);
        assert_eq!(
            offset_between(Rect::new(0.0, 0.0, 1920.0, 1080.0), above_a_taskbar_at_the_bottom),
            Point::default()
        );
    }
}
