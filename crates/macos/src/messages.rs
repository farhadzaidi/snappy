//! User-facing messages for refusals and errors, worded the same on every platform.

use snappy_core::error::WindowError;

pub use snappy_core::eligibility::NOT_STANDARD;

pub const NO_PERMISSION: &str = "Enable Accessibility for Snappy in System Settings first.";
pub const NO_FOCUSED_WINDOW: &str = "No movable window is focused.";
pub const WINDOW_GONE: &str = "The window is no longer available.";
pub const NOT_RESPONDING: &str = "The app isn't responding. Try again when it is.";
pub const CLOSED_OR_REVOKED: &str = "The window is closed or Accessibility access was revoked.";
pub const UNAVAILABLE_OR_FULL_SCREEN: &str = "The window is unavailable or in full screen.";

pub const CAPS_LOCK_IN_KEY_MAPPING: &str = "Caps Lock is already remapped by a key mapping (hidutil or a keyboard app). Remove that to use Caps Lock as the Snappy key.";
pub const CAPS_LOCK_IN_MODIFIER_KEYS: &str = "Caps Lock is already remapped by System Settings (Keyboard Shortcuts, Modifier Keys). Remove that to use Caps Lock as the Snappy key.";
pub const CAPS_LOCK_UNMAPPABLE: &str = "macOS didn't let Snappy remap Caps Lock. Try again in a moment.";
pub const CAPS_LOCK_UNWATCHED: &str =
    "Snappy couldn't watch Caps Lock. Check that Accessibility is on for Snappy in System Settings.";

pub const SWAP_NEEDS_PERMISSION: &str = "Accessibility access is required to swap windows.";
pub const SWAP_LIST_UNREADABLE: &str = "Couldn't check which window occupies the zone.";
pub const SWAP_UNSUPPORTED_OCCUPANT: &str = "An unsupported app occupies that zone. The swap was cancelled.";
pub const SWAP_NOT_RESPONDING: &str = "An app in that zone isn't responding. The swap was cancelled.";
pub const SWAP_NOT_SWAPPABLE: &str = "A window in that zone doesn't allow swapping. The drag was cancelled.";
pub const SWAP_UNIDENTIFIED: &str = "The window in that zone couldn't be identified safely. Try again.";

/// What `snappy uninstall` says about Open at login.
pub const LOGIN_ITEM_REMOVED: &str = "Turned off Open at login.";
pub const LOGIN_ITEM_NOT_REMOVED: &str =
    "Snappy couldn't turn off Open at login. Turn it off in System Settings > General > Login Items.";
/// What `snappy uninstall` says about the Accessibility list.
pub const ACCESSIBILITY_RESET: &str = "Took Snappy off the Accessibility list.";
pub const ACCESSIBILITY_NOT_RESET: &str = "Snappy couldn't take itself off the Accessibility list. \
     If it's still there, remove it in System Settings > Privacy & Security > Accessibility.";

/// An app rejected a position or size write.
pub fn declined(code: i32) -> WindowError {
    WindowError::refused(format!(
        "The app declined the window move (Accessibility error {code})."
    ))
}

/// What macOS's password dialog says when `snappy uninstall` has no terminal for sudo to ask in.
pub const ADMIN_PROMPT: &str = "Snappy needs an administrator's password to remove itself.";

/// What Snappy's settings say about adding the `snappy` command to the terminal.
pub const COMMAND_PROMPT: &str = "Snappy needs an administrator's password to add the snappy command.";
pub const COMMAND_ADDED: &str = "You can now run snappy in Terminal.";
pub const COMMAND_NOT_ADDED: &str = "Snappy couldn't add the snappy command. Try again.";

pub fn command_taken(link: &std::path::Path) -> String {
    format!(
        "Something else is already at {}, so Snappy left it as it is.",
        link.display()
    )
}

/// What `snappy uninstall` says about the program itself.
pub const INSTALLED_WITH_HOMEBREW: &str = "Snappy was installed with Homebrew.";
pub const REMOVED_WITH_HOMEBREW: &str = "Removed Snappy with Homebrew.";
pub const HOMEBREW_FAILED: &str =
    "Homebrew couldn't remove Snappy. Run brew uninstall --cask snappy to try again.";

pub fn installed_with_pkg(bundle: &std::path::Path) -> String {
    format!(
        "Snappy was installed in {} with its .pkg installer.",
        bundle.display()
    )
}

pub fn copied_to(bundle: &std::path::Path) -> String {
    format!("Snappy is in {}.", bundle.display())
}

pub fn deleted(bundle: &std::path::Path) -> String {
    format!("Deleted {}.", bundle.display())
}

pub fn deleted_with_receipt(bundle: &std::path::Path) -> String {
    format!("Deleted {} and its installer's receipt.", bundle.display())
}

pub fn command_removed(link: &std::path::Path) -> String {
    format!("Deleted the snappy command, {}.", link.display())
}

pub fn command_not_removed(link: &std::path::Path) -> String {
    format!(
        "Couldn't delete the snappy command, {}. Delete it to finish.",
        link.display()
    )
}

pub fn not_deleted(bundle: &std::path::Path) -> String {
    format!(
        "Couldn't delete {}. Drag it to the Trash to finish.",
        bundle.display()
    )
}

pub fn unavailable(message: &str) -> WindowError {
    WindowError::unavailable(message)
}

/// The app didn't answer within the Accessibility timeout.
pub fn not_responding() -> WindowError {
    WindowError::NotResponding(NOT_RESPONDING.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn declined_names_the_accessibility_error() {
        assert_eq!(
            declined(-25204).to_string(),
            "The app declined the window move (Accessibility error -25204)."
        );
        assert!(matches!(declined(-25200), WindowError::Refused(_)));
    }

    #[test]
    fn an_app_that_doesnt_answer_says_so() {
        assert_eq!(
            not_responding(),
            WindowError::NotResponding("The app isn't responding. Try again when it is.".into())
        );
    }

    #[test]
    fn unavailable_messages_are_shown_as_written() {
        assert_eq!(
            unavailable(NO_FOCUSED_WINDOW).to_string(),
            "No movable window is focused."
        );
        assert_eq!(
            unavailable(SWAP_UNIDENTIFIED).to_string(),
            "The window in that zone couldn't be identified safely. Try again."
        );
    }
}
