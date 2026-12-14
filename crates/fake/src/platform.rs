//! The fake platform's state, the helpers tests script it with, and what it says it supports.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use snappy_core::error::WindowError;
use snappy_core::geometry::{Point, Rect, Size};
use snappy_core::keys::{Combo, Modifier, Mods, Os};
use snappy_core::send_to_back::Restacking;
use snappy_core::terminal_command::TerminalCommand;
use snappy_core::workspace::ParkingPolicy;
use snappy_platform::{
    Capabilities, CapsLockRefusal, CapsLockUndo, Display, LiveControl, MarkedWindow, Platform, RecoveryKey,
    Remedy, TrayMenu, WindowId, WindowInfo, WindowSystem,
};

use crate::display_blink::AwayDisplay;
use crate::fake_window::{Answering, FakeWindow};
use crate::overlay::OverlayCall;

#[derive(Debug, Clone)]
pub struct FakePlatform {
    pub platform: Os,
    pub parking: ParkingPolicy,
    pub restacking: Restacking,
    pub needs_permission: bool,
    /// What `live_control` answers.
    pub live_control: LiveControl,
    /// What `notes` answers.
    pub notes: Vec<String>,
    /// What `terminal_command` answers.
    pub terminal_command: TerminalCommand,
    /// Why `add_terminal_command` refuses, when it does.
    pub terminal_command_refusal: Option<String>,
    /// How many times adding the terminal command started.
    pub terminal_command_adds: usize,
    /// Remedies applied, in order.
    pub remedies: Vec<Remedy>,
    /// The drag key the engine last said it uses.
    pub drag_modifier: Option<Modifier>,
    pub displays: Vec<Display>,
    pub windows: BTreeMap<WindowId, FakeWindow>,
    /// Front to back.
    pub stacking: Vec<WindowId>,
    pub focused: Option<WindowId>,
    /// The windows Snappy focused, raised, lowered, or restacked, in order.
    pub stack_changes: Vec<(WindowId, StackChange)>,
    /// How many times the window list is read after each raise or focus before it shows the
    /// new order, as a window server shows a raise a frame or two late. `usize::MAX` never
    /// does.
    pub stack_lag: usize,
    /// Reads left before the window list shows the last raise or focus.
    pub unshown_reads: usize,
    /// How many more times lowering a window is refused, as KWin refuses one it hasn't made
    /// active yet.
    pub lowering_refusals: usize,
    pub granted: bool,
    pub settings_page_opens: usize,
    pub access_requests: usize,
    pub waiting_for_grant: bool,
    pub registered: Vec<(u32, Combo)>,
    /// The registered shortcuts that report being let go as well.
    pub reporting_release: BTreeSet<u32>,
    /// How many times shortcuts were registered.
    pub registrations: usize,
    /// Chords some other app owns.
    pub taken_elsewhere: BTreeSet<Combo>,
    /// The modifiers Caps Lock stands for while held, while it is the Snappy key.
    pub caps_lock_held_as: Option<Mods>,
    /// Holding Caps Lock as the Snappy key is refused with this, as when the system
    /// already remaps it.
    pub caps_lock_refusal: Option<CapsLockRefusal>,
    /// What holding Caps Lock returns to undo it in a later run.
    pub caps_lock_undo: CapsLockUndo,
    /// Changes of earlier runs undone, in order.
    pub caps_lock_undone: Vec<CapsLockUndo>,
    /// How many times Caps Lock was turned on or off.
    pub caps_lock_toggles: usize,
    /// Turning Caps Lock on or off fails with this, as when the system doesn't take it.
    pub caps_lock_toggle_failure: Option<String>,
    pub press_monitoring: bool,
    pub drag_monitoring: bool,
    pub overlay: Vec<OverlayCall>,
    /// The windows each display outlines now; displays without any are absent.
    pub marks: BTreeMap<String, Vec<MarkedWindow>>,
    /// How many times marks were sent.
    pub mark_calls: usize,
    pub tray: TrayMenu,
    pub on_managed_desktop: bool,
    pub login_item: bool,
    /// Changing the login item fails with this message.
    pub login_item_error: Option<String>,
    pub self_activations: usize,
    pub time: f64,
    /// Window writes and bounds-change brackets, in order.
    pub writes: Vec<(WindowId, &'static str)>,
    /// What `end_bounds_change` reports the app needs before its frame is final.
    pub restore_delay: Duration,
    /// How many times Snappy looked for windows filling zones.
    pub occupancy_queries: usize,
    /// How many times Snappy listed every window, which is slow on some platforms.
    pub window_listings: usize,
    /// How many times Snappy listed one app's windows to enroll an app it hadn't met.
    pub app_listings: usize,
    /// The windows whose state Snappy read, in order.
    pub state_reads: Vec<WindowId>,
    pub pointer: Point,
    /// Writes to stopped and lagging apps' windows, oldest first, waiting for their apps to
    /// answer.
    pub queued: Vec<(WindowId, QueuedWrite)>,
    /// Seconds reading the displays takes on the platform clock, as over a busy session bus.
    pub display_read_delay: f64,
    /// The main display while it's away (`main_display_goes`).
    pub away: Option<AwayDisplay>,
    /// The display that's away comes back right after Snappy reads this window's frame, as
    /// while Snappy places windows for the displays without it.
    pub display_returns_after_reading: Option<WindowId>,
}

/// A write an app hasn't applied yet.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum QueuedWrite {
    Position(Point),
    Size(Size),
    /// A workspace hide to this origin.
    Hide(Point),
    /// A workspace show at this origin.
    Show(Point),
}

/// What Snappy waits for an app that doesn't answer before giving up, on the platform clock.
pub const PRETEND_TIMEOUT: f64 = 0.25;

/// A change Snappy asked for to a window's place in the stack.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StackChange {
    /// Focused, which raises it.
    Focus,
    /// Raised alone, without focusing it.
    Raise,
    Lower,
    /// Put directly behind this window.
    StackBelow(WindowId),
}

impl Default for FakePlatform {
    fn default() -> Self {
        Self {
            platform: Os::MacOs,
            parking: ParkingPolicy::CornerSliver,
            restacking: Restacking::RaiseOnly,
            needs_permission: true,
            live_control: LiveControl::Available,
            notes: Vec::new(),
            terminal_command: TerminalCommand::Unavailable,
            terminal_command_refusal: None,
            terminal_command_adds: 0,
            remedies: Vec::new(),
            drag_modifier: None,
            displays: vec![Self::main_display()],
            windows: BTreeMap::new(),
            stacking: Vec::new(),
            focused: None,
            stack_changes: Vec::new(),
            stack_lag: 0,
            unshown_reads: 0,
            lowering_refusals: 0,
            granted: true,
            settings_page_opens: 0,
            access_requests: 0,
            waiting_for_grant: false,
            registered: Vec::new(),
            reporting_release: BTreeSet::new(),
            registrations: 0,
            taken_elsewhere: BTreeSet::new(),
            caps_lock_held_as: None,
            caps_lock_refusal: None,
            caps_lock_undo: CapsLockUndo("fake".into()),
            caps_lock_undone: Vec::new(),
            caps_lock_toggles: 0,
            caps_lock_toggle_failure: None,
            press_monitoring: false,
            drag_monitoring: false,
            overlay: Vec::new(),
            marks: BTreeMap::new(),
            mark_calls: 0,
            tray: TrayMenu::default(),
            on_managed_desktop: true,
            login_item: false,
            login_item_error: None,
            self_activations: 0,
            time: 0.0,
            writes: Vec::new(),
            restore_delay: Duration::ZERO,
            occupancy_queries: 0,
            window_listings: 0,
            app_listings: 0,
            state_reads: Vec::new(),
            pointer: Point::new(720.0, 450.0),
            queued: Vec::new(),
            display_read_delay: 0.0,
            away: None,
            display_returns_after_reading: None,
        }
    }
}

impl FakePlatform {
    pub fn main_display() -> Display {
        Display {
            id: "main".into(),
            name: "Built-in Display".into(),
            frame: Rect::new(0.0, 0.0, 1440.0, 900.0),
            work_area: Rect::new(0.0, 25.0, 1440.0, 875.0),
            scale: 2.0,
        }
    }

    /// Add a window on top of the others and focus it.
    pub fn open(&mut self, id: u64, window: FakeWindow) -> WindowId {
        let id = WindowId(id);
        self.windows.insert(id, window);
        self.stacking.insert(0, id);
        self.focused = Some(id);
        id
    }

    /// Every window, front to back: the stacked ones, then any a test added to `windows`
    /// alone.
    pub fn front_to_back(&self) -> Vec<WindowId> {
        let unstacked = self.windows.keys().filter(|id| !self.stacking.contains(id));
        self.stacking.iter().chain(unstacked).copied().collect()
    }

    pub fn frame_of(&self, id: WindowId) -> Rect {
        self.windows[&id].frame
    }

    /// Open a new tab in `shown`'s window, as its app does: the new tab shows, at the
    /// group's frame, with focus, and every other tab hides behind it.
    pub fn add_tab(&mut self, id: u64, shown: WindowId) -> WindowId {
        let group = self.windows[&shown].clone();
        let tab = self.open(id, FakeWindow::new(&group.app, group.pid, group.frame));
        self.hide_group_behind(shown, tab);
        tab
    }

    /// Show `tab` in its group, as clicking it does: it takes the group's frame and the
    /// shown tab's place, and the others hide behind it.
    pub fn select_tab(&mut self, tab: WindowId) {
        let Some(shown) = self.windows.get(&tab).and_then(|window| window.tab_of) else {
            return;
        };
        let frame = self.windows[&shown].frame;
        self.hide_group_behind(shown, tab);
        if let Some(window) = self.windows.get_mut(&tab) {
            window.tab_of = None;
            window.frame = frame;
        }
        self.focus(tab);
    }

    /// Hide `shown` and every tab behind it behind `tab`, which shows in their place.
    fn hide_group_behind(&mut self, shown: WindowId, tab: WindowId) {
        for window in self.windows.values_mut() {
            if window.tab_of == Some(shown) {
                window.tab_of = Some(tab);
            }
        }
        if let Some(window) = self.windows.get_mut(&shown) {
            window.tab_of = Some(tab);
        }
    }

    /// Drag `tab` out of its group into a window of its own at `frame`, focused. When it
    /// was the shown tab, the group shows its first other tab where it was.
    pub fn tear_out(&mut self, tab: WindowId, frame: Rect) {
        let behind: Vec<WindowId> = self
            .windows
            .iter()
            .filter(|(_, window)| window.tab_of == Some(tab))
            .map(|(id, _)| *id)
            .collect();
        if let Some(next) = behind.first().copied() {
            let group_frame = self.windows[&tab].frame;
            for other in &behind {
                if let Some(window) = self.windows.get_mut(other) {
                    window.tab_of = (*other != next).then_some(next);
                }
            }
            if let Some(window) = self.windows.get_mut(&next) {
                window.frame = group_frame;
            }
        }
        if let Some(window) = self.windows.get_mut(&tab) {
            window.tab_of = None;
            window.frame = frame;
        }
        self.focus(tab);
    }

    /// `pid`'s app applies its oldest write still waiting, as an app does once it answers.
    pub(crate) fn answer_one(&mut self, pid: u32) {
        let Some(index) = self
            .queued
            .iter()
            .position(|(window, _)| self.windows.get(window).is_some_and(|w| w.pid == pid))
        else {
            return;
        };
        let (window, write) = self.queued.remove(index);
        let _ = match write {
            QueuedWrite::Position(origin) => self.apply_position(window, origin),
            QueuedWrite::Size(size) => self.apply_size(window, size),
            QueuedWrite::Hide(origin) => self.apply_workspace(window, origin, true),
            QueuedWrite::Show(origin) => self.apply_workspace(window, origin, false),
        };
    }

    /// `pid`'s app answers again: it's no longer stopped, and applies every write waiting, in
    /// order.
    pub fn answer(&mut self, pid: u32) {
        for window in self.windows.values_mut().filter(|window| window.pid == pid) {
            if window.answering == Answering::Stopped {
                window.answering = Answering::Promptly;
            }
        }
        while self
            .queued
            .iter()
            .any(|(window, _)| self.windows.get(window).is_some_and(|w| w.pid == pid))
        {
            self.answer_one(pid);
        }
    }

    /// The cost of asking `id`'s app something: its answer delay, and for a stopped app a
    /// pretend timeout and no answer.
    pub(crate) fn ask(&mut self, id: WindowId) -> Result<(), WindowError> {
        let Some(window) = self.windows.get(&id) else {
            return Ok(());
        };
        self.time += window.answer_delay;
        if window.answering == Answering::Stopped {
            self.time += PRETEND_TIMEOUT;
            return Err(not_responding());
        }
        Ok(())
    }

    /// The cost of asking the app of the windows `of_app` picks something, as `ask` for one
    /// of them, a stopped one if any is.
    pub(crate) fn ask_app(&mut self, of_app: impl Fn(&FakeWindow) -> bool) -> Result<(), WindowError> {
        let asked = self
            .windows
            .iter()
            .filter(|(_, window)| of_app(window))
            .max_by_key(|(_, window)| window.answering == Answering::Stopped)
            .map(|(id, _)| *id);
        asked.map_or(Ok(()), |id| self.ask(id))
    }

    /// Asks `id`'s app to apply `write`. A stopped or lagging app queues it, and the answer
    /// is what Snappy hears back then; `None` when the write applies at once.
    pub(crate) fn defer(&mut self, id: WindowId, write: QueuedWrite) -> Option<Result<(), WindowError>> {
        let answering = self.windows.get(&id)?.answering;
        let answer = self.ask(id);
        if matches!(answering, Answering::Stopped | Answering::Lagging) {
            self.queued.push((id, write));
            return Some(answer);
        }
        None
    }

    pub fn last_overlay(&self) -> Option<&OverlayCall> {
        self.overlay.last()
    }

    pub(crate) fn window(&self, id: WindowId) -> Result<&FakeWindow, WindowError> {
        self.windows
            .get(&id)
            .ok_or_else(|| WindowError::unavailable("The window is no longer available."))
    }

    pub(crate) fn window_mut(&mut self, id: WindowId) -> Result<&mut FakeWindow, WindowError> {
        self.windows
            .get_mut(&id)
            .ok_or_else(|| WindowError::unavailable("The window is no longer available."))
    }

    /// The window, unless its app is hung and a write to it fails.
    pub(crate) fn writable(&self, id: WindowId) -> Result<&FakeWindow, WindowError> {
        let window = self.window(id)?;
        if window.answering == Answering::Hung {
            return Err(WindowError::unavailable("The app isn't answering."));
        }
        Ok(window)
    }

    pub(crate) fn info(&self, id: WindowId) -> Option<WindowInfo> {
        self.windows.get(&id).map(|window| WindowInfo {
            id,
            app: window.app.clone(),
            pid: window.pid,
            frame: window.frame,
            recovery_key: Some(RecoveryKey {
                pid: window.pid,
                launch_time: window.launch_time,
                window: id.0.to_string(),
            }),
        })
    }

    pub(crate) fn eligible(&self, id: WindowId) -> Result<WindowInfo, WindowError> {
        let window = self.window(id)?;
        if window.state.full_screen {
            return Err(WindowError::unavailable(
                "Leave full screen before tiling this window.",
            ));
        }
        self.info(id)
            .ok_or_else(|| WindowError::unavailable("The window is no longer available."))
    }

    /// Move a window onto or off the parking desktop, unless it ignores every write.
    pub(crate) fn set_parking_desktop(&mut self, window: WindowId, on: bool) -> Result<(), WindowError> {
        let target = self.window_mut(window)?;
        if !target.frozen {
            target.state.on_parking_desktop = on;
        }
        Ok(())
    }

    pub(crate) fn fully_on_a_display(&self, frame: Rect) -> bool {
        self.displays
            .iter()
            .any(|display| display.frame.contains_rect(frame))
    }
}

pub(crate) fn not_responding() -> WindowError {
    WindowError::NotResponding("The app isn't responding.".into())
}

impl Platform for FakePlatform {
    fn capabilities(&self) -> Capabilities {
        Capabilities {
            platform: self.platform,
            parking: self.parking,
            restacking: self.restacking,
            needs_permission: self.needs_permission,
        }
    }

    fn live_control(&mut self) -> LiveControl {
        self.live_control.clone()
    }

    fn apply_remedy(&mut self, remedy: Remedy) -> Result<(), String> {
        self.remedies.push(remedy);
        Ok(())
    }

    fn notes(&mut self) -> Vec<String> {
        self.notes.clone()
    }

    fn terminal_command(&mut self) -> TerminalCommand {
        self.terminal_command
    }

    fn add_terminal_command(&mut self) -> Result<(), String> {
        if let Some(refusal) = &self.terminal_command_refusal {
            return Err(refusal.clone());
        }
        self.terminal_command_adds += 1;
        Ok(())
    }

    fn now(&self) -> f64 {
        self.time
    }
}
