//! How the daemon is started: its subcommand and flags, and the environment it reads. Login
//! items, the app, and the test harnesses start it with these.

/// Start without opening the app's window, as at login.
pub const BACKGROUND: &str = "--background";
/// Print Snappy's version and exit, for bug reports.
pub const VERSION: &str = "--version";
/// The subcommand that quits the running daemon, bringing back every window it hid, removes
/// everything Snappy added to the system and its files except the settings, then removes the
/// program the way it was installed: `snappy uninstall`.
pub const UNINSTALL: &str = "uninstall";
/// After `UNINSTALL`, delete the settings file too.
pub const DELETE_SETTINGS: &str = "--delete-settings";
/// After `UNINSTALL`, go ahead without asking first.
pub const YES: &str = "--yes";
/// After `UNINSTALL`, go on even when windows Snappy hid can't be brought back, and remove the
/// program even when something else couldn't be removed.
pub const FORCE: &str = "--force";
/// The daemon's program, beside the app's outside the macOS app.
pub const DAEMON_PROGRAM: &str = if cfg!(windows) { "snappy.exe" } else { "snappy" };
/// The app's program, beside the daemon's outside the macOS app.
pub const APP_PROGRAM: &str = if cfg!(windows) {
    "snappy-app.exe"
} else {
    "snappy-app"
};
/// Inside the macOS app, the app's program from the daemon's folder, `Snappy.app/Contents/MacOS`.
pub const BUNDLED_APP: &str = "../Helpers/Snappy App.app/Contents/MacOS/snappy-app";
/// Inside the macOS app, the daemon's program from the app's folder.
pub const BUNDLED_DAEMON: &str = "../../../../MacOS/snappy";
/// What older macOS adds to the arguments of an app it launches. It isn't a flag of
/// Snappy's, and is ignored.
pub const PROCESS_SERIAL_NUMBER_PREFIX: &str = "-psn_";
/// Names a folder to hold every file instead of the standard locations.
pub const HOME_ENV: &str = "SNAPPY_HOME";
/// Set to 1 to turn the debug log on whatever the settings say.
pub const DEBUG_ENV: &str = "SNAPPY_DEBUG";

#[cfg(test)]
mod tests {
    use std::path::{Component, Path, PathBuf};

    use super::*;

    /// `path` with each `..` taking away the folder before it.
    fn resolved(path: &Path) -> PathBuf {
        let mut resolved = PathBuf::new();
        for component in path.components() {
            match component {
                Component::ParentDir => {
                    resolved.pop();
                }
                other => resolved.push(other),
            }
        }
        resolved
    }

    #[test]
    fn inside_the_macos_app_each_program_finds_the_other() {
        let daemon_folder = Path::new("/Applications/Snappy.app/Contents/MacOS");
        let app = resolved(&daemon_folder.join(BUNDLED_APP));
        assert_eq!(app.file_name().unwrap(), "snappy-app");
        let daemon = resolved(&app.parent().unwrap().join(BUNDLED_DAEMON));
        assert_eq!(daemon, daemon_folder.join("snappy"));
    }
}
