//! User-facing messages for refusals and errors, worded the same on every platform.

use snappy_core::error::WindowError;

pub use snappy_core::eligibility::NOT_STANDARD;

pub const ELEVATED: &str = "Snappy can't move windows of apps running as administrator.";
pub const NO_FOCUSED_WINDOW: &str = "No movable window is focused.";
pub const WINDOW_GONE: &str = "The window is no longer available.";
pub const STAYS_ON_TOP: &str = "Snappy can't put a window that stays on top behind others.";
pub const UNDER_ONE_ON_TOP: &str = "Snappy can't put a window back under one that stays on top.";
pub const CAPS_LOCK_REMAPPED: &str = "Caps Lock is already remapped by the Scancode Map in the registry. Remove that to use Caps Lock as the Snappy key.";
pub const CAPS_LOCK_UNAVAILABLE: &str = "Snappy couldn't watch the keyboard for Caps Lock. Try again.";

pub const LOGIN_ITEM_NOT_CHANGED: &str = "Snappy couldn't change Open at login.";

/// What `snappy uninstall` says about Open at login.
pub const LOGIN_ITEM_REMOVED: &str = "Turned off Open at login.";
pub const LOGIN_ITEM_NOT_REMOVED: &str =
    "Snappy couldn't turn off Open at login. Turn it off in Settings > Apps > Startup.";

/// What `snappy uninstall` says about the program itself.
pub const INSTALLED_WITH_SETUP: &str = "Snappy was installed with its setup program.";
pub const INSTALLED_WITH_MSI: &str = "Snappy was installed with its .msi package.";
pub const SETUP_REMOVES: &str = "Snappy's uninstaller removes the program as soon as this finishes.";
pub const MSI_REMOVES: &str = "Windows Installer removes the program as soon as this finishes.";
pub const PROGRAM_NOT_REMOVED: &str =
    "Snappy couldn't start removing its program. Uninstall it in Settings > Apps > Installed apps.";

pub fn copied_to(folder: &std::path::Path) -> String {
    format!("Snappy is a copy in {}.", folder.display())
}

pub fn copy_removed_on_exit(folder: &std::path::Path) -> String {
    format!("{} is deleted as soon as this finishes.", folder.display())
}

pub fn deleted_once_closed(folder: &std::path::Path) -> String {
    format!("{} is deleted once Snappy's window closes.", folder.display())
}

pub fn not_deleted_once_closed(folder: &std::path::Path) -> String {
    format!(
        "Couldn't delete {} while Snappy's window has it open. Delete it once the window closes.",
        folder.display()
    )
}

pub fn unavailable(message: &str) -> WindowError {
    WindowError::unavailable(message)
}
