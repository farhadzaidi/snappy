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
pub const UNINSTALLED: &str = "Snappy is uninstalled.";
pub const CLEANED_UP: &str = "Removed Snappy's changes and files.";
pub const NOT_DONE: &str = "Some of Snappy's changes or files are still there.";
pub const CLOSE_WINDOW: &str = "Press Enter to close this window.";

/// The one question asked before anything changes.
pub fn question(options: UninstallOptions, needs_admin: bool) -> String {
    let question = match (options.keep_program, options.delete_settings) {
        (false, false) => "Uninstall Snappy, keeping your settings?",
        (false, true) => "Uninstall Snappy and delete your settings?",
        (true, false) => "Remove Snappy's changes and files, keeping your settings and the program?",
        (true, true) => "Remove Snappy's changes, files, and settings, keeping the program?",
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
    fn the_question_says_what_happens_to_the_settings_and_the_program() {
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
        let keeping = UninstallOptions {
            keep_program: true,
            ..options
        };
        assert!(question(keeping, false).contains("keeping your settings and the program"));
    }

    #[test]
    fn the_question_says_first_when_sudo_will_ask_for_a_password() {
        assert!(
            question(UninstallOptions::default(), true)
                .starts_with("Removing the program needs your password")
        );
    }
}
