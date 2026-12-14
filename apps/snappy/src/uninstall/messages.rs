//! What `snappy uninstall` tells the person running it. What each adapter removes, and how
//! it says the program was installed, is worded in the adapter's own messages.

use std::path::Path;

use crate::arguments::UninstallOptions;

pub const NO_HOME: &str = "Snappy couldn't find your home folder.";
pub const AS_ROOT: &str = "Run this as yourself, without sudo. It asks for your password when it needs it.";
pub const NOT_FOUND: &str =
    "Snappy couldn't tell how this copy was installed, so its program stays where it is.";
pub const NO_TERMINAL: &str = "There's no terminal to ask in. Run this in a terminal, or add --yes.";
pub const NOTHING_CHANGED: &str = "Nothing was changed.";
pub const QUIT: &str = "Quit Snappy.";
pub const NOT_RUNNING: &str = "Snappy wasn't running.";
pub const STILL_RUNNING: &str = "Snappy didn't quit. Quit it from its menu, then run this again.";
pub const SETTLING: &str = "Starting Snappy once to put back what an earlier run may have left.";
pub const NOT_SETTLED: &str = "Snappy couldn't start to put things back.";
pub const STILL_HIDDEN: &str = "Some windows Snappy hid couldn't be brought back.";
pub const BRING_BACK_FIRST: &str = "Nothing was removed, so Snappy can still bring them back. Open Snappy, quit it from its menu, then run this again.";
pub const FORCE_HINT: &str = "To uninstall anyway, add --force.";
pub const UNINSTALLED: &str = "Snappy is uninstalled.";
pub const CLEANED_UP: &str = "Removed Snappy's changes and files.";
pub const NOT_DONE: &str = "Some of Snappy's changes or files are still there.";
pub const PROGRAM_KEPT: &str = "Snappy is still installed, so you can run this again.";
pub const CLOSE_WINDOW: &str = "Press Enter to close this window.";

/// The one question asked before anything changes.
pub fn question(options: UninstallOptions, needs_admin: bool) -> String {
    let question = if options.delete_settings {
        "Uninstall Snappy and delete your settings?"
    } else {
        "Uninstall Snappy, keeping your settings?"
    };
    if needs_admin {
        format!("Removing the program needs your password, for sudo. {question}")
    } else {
        question.to_owned()
    }
}

pub fn deleted(path: &Path) -> String {
    format!("Deleted {}.", path.display())
}

pub fn deleted_besides_settings(path: &Path) -> String {
    format!("Deleted everything in {} but your settings.", path.display())
}

pub fn deleted_contents(path: &Path) -> String {
    format!("Deleted everything in {}.", path.display())
}

pub fn not_deleted(path: &Path, error: &std::io::Error) -> String {
    format!("Couldn't delete {}: {error}.", path.display())
}

pub fn kept_settings(path: &Path) -> String {
    format!(
        "Kept your settings in {}, for installing Snappy again.",
        path.display()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_question_says_what_happens_to_the_settings() {
        let options = UninstallOptions::default();
        assert_eq!(
            question(options, false),
            "Uninstall Snappy, keeping your settings?"
        );
        let deleting = UninstallOptions {
            delete_settings: true,
            ..options
        };
        assert_eq!(
            question(deleting, false),
            "Uninstall Snappy and delete your settings?"
        );
    }

    #[test]
    fn the_question_says_first_when_sudo_will_ask_for_a_password() {
        assert!(
            question(UninstallOptions::default(), true)
                .starts_with("Removing the program needs your password")
        );
    }
}
