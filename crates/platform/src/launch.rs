//! How the daemon is started: its subcommand and flags, and the environment it reads. Login
//! items, the app, and the test harnesses start it with these.

/// Start without opening the app's window, as at login.
pub const BACKGROUND: &str = "--background";
/// Stop the running daemon the way installing a new build does, leaving every window where
/// it is, and wait for it to exit.
pub const STOP_FOR_RESTART: &str = "--stop-for-restart";
/// The subcommand that quits the running daemon, bringing back every window it hid, removes
/// everything Snappy added to the system and its files except the settings, then removes the
/// program the way it was installed: `snappy uninstall`.
pub const UNINSTALL: &str = "uninstall";
/// After `UNINSTALL`, delete the settings file too.
pub const DELETE_SETTINGS: &str = "--delete-settings";
/// After `UNINSTALL`, leave the program where it is: only Snappy's changes and files go.
pub const KEEP_PROGRAM: &str = "--keep-program";
/// After `UNINSTALL`, go ahead without asking first.
pub const YES: &str = "--yes";
/// What older macOS adds to the arguments of an app it launches. It isn't a flag of
/// Snappy's, and is ignored.
pub const PROCESS_SERIAL_NUMBER_PREFIX: &str = "-psn_";
/// Names a folder to hold every file instead of the standard locations.
pub const HOME_ENV: &str = "SNAPPY_HOME";
/// Set to 1 to turn the debug log on whatever the settings say.
pub const DEBUG_ENV: &str = "SNAPPY_DEBUG";
