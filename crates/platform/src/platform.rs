//! The whole platform: what it supports, and every trait an adapter implements.

use snappy_core::keys::Os;
use snappy_core::send_to_back::Restacking;
use snappy_core::terminal_command::TerminalCommand;
use snappy_core::workspace::ParkingPolicy;

use crate::caps_lock::CapsLock;
use crate::desktop_guard::DesktopGuard;
use crate::hotkeys::HotKeys;
use crate::input::Input;
use crate::live_control::{LiveControl, Remedy};
use crate::login_item::LoginItem;
use crate::messages::UNSUPPORTED;
use crate::overlay::Overlay;
use crate::permissions::Permissions;
use crate::tray::Tray;
use crate::windows::WindowSystem;

/// What a platform supports.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Capabilities {
    pub platform: Os,
    pub parking: ParkingPolicy,
    /// How it changes another app's window's place in the stack, which decides how a window
    /// goes to the back.
    pub restacking: Restacking,
    /// macOS asks for Accessibility; Windows and Linux need nothing.
    pub needs_permission: bool,
}

pub trait Platform:
    WindowSystem + Input + HotKeys + CapsLock + Overlay + Permissions + DesktopGuard + Tray + LoginItem
{
    fn capabilities(&self) -> Capabilities;
    /// Whether live control can run now. Adapters where this changes while Snappy runs
    /// report `LiveControlChanged`.
    fn live_control(&mut self) -> LiveControl;
    /// Carry out a remedy `live_control` offered. Errors are sentences for the user.
    fn apply_remedy(&mut self, _remedy: Remedy) -> Result<(), String> {
        Err(UNSUPPORTED.to_owned())
    }
    /// Short notes about the desktop that affect Snappy, such as another tool that also
    /// snaps windows. Read at start and on `NotesChanged`, and shown in the app's window.
    fn notes(&mut self) -> Vec<String> {
        Vec::new()
    }
    /// The `snappy` command in a terminal, where Snappy's settings offer to add it: on macOS,
    /// for a copy no installer linked. Elsewhere the installers put it on the `PATH`.
    fn terminal_command(&mut self) -> TerminalCommand {
        TerminalCommand::Unavailable
    }
    /// Start adding the command, which may wait on the administrator's password, and report
    /// `TerminalCommandAdded` once it's done. Errors are sentences for the user, such as
    /// for a file that isn't Snappy's in its place.
    fn add_terminal_command(&mut self) -> Result<(), String> {
        Err(UNSUPPORTED.to_owned())
    }
    /// Monotonic seconds.
    fn now(&self) -> f64;
}
