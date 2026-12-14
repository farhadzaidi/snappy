//! Each system's part of `snappy uninstall`: asking the running daemon to quit, what its
//! adapters added outside Snappy's folders, and how the program was installed.

use std::time::Duration;

use snappy_engine::Paths;
use snappy_platform::RecoveryKey;
use snappy_platform::uninstall::{InstalledProgram, QuitRequest, Removal};

/// How long the running daemon gets to quit, as the installers allow.
const QUIT_WAIT: Duration = Duration::from_secs(30);

#[cfg(target_os = "linux")]
pub fn request_quit(paths: &Paths) -> QuitRequest {
    snappy_linux::request_quit(&snappy_linux::lock_path(&paths.state_dir), QUIT_WAIT)
}

/// Whichever desktop Snappy ran on, as it may have run on more than one. KDE's keyboard
/// settings stop naming Snappy's XKB option before the option's files go.
#[cfg(target_os = "linux")]
pub fn remove_additions() -> Vec<Removal> {
    vec![
        snappy_linux::uninstall::remove_login_item(),
        snappy_gnome::uninstall::remove_extension(),
        snappy_kwin::uninstall::remove_keyboard_settings(),
        snappy_kwin::uninstall::remove_shortcuts(),
        snappy_linux::uninstall::remove_keyboard_option(),
    ]
}

#[cfg(target_os = "linux")]
pub fn process_runs(key: &RecoveryKey) -> bool {
    snappy_linux::uninstall::process_runs(key)
}

#[cfg(target_os = "linux")]
pub fn find_installation() -> Option<Box<dyn InstalledProgram>> {
    snappy_linux::installation::find().map(|program| Box::new(program) as Box<dyn InstalledProgram>)
}

#[cfg(target_os = "linux")]
pub fn runs_as_root() -> bool {
    snappy_linux::installation::runs_as_root()
}

#[cfg(target_os = "macos")]
pub fn request_quit(paths: &Paths) -> QuitRequest {
    snappy_macos::request_quit(&paths.state_dir, QUIT_WAIT)
}

#[cfg(target_os = "macos")]
pub fn remove_additions() -> Vec<Removal> {
    vec![
        snappy_macos::uninstall::remove_login_item(),
        snappy_macos::uninstall::remove_accessibility(),
    ]
}

#[cfg(target_os = "macos")]
pub fn process_runs(key: &RecoveryKey) -> bool {
    snappy_macos::uninstall::process_runs(key)
}

#[cfg(target_os = "macos")]
pub fn find_installation() -> Option<Box<dyn InstalledProgram>> {
    snappy_macos::installation::find().map(|program| Box::new(program) as Box<dyn InstalledProgram>)
}

#[cfg(target_os = "macos")]
pub fn runs_as_root() -> bool {
    snappy_macos::installation::runs_as_root()
}

#[cfg(windows)]
pub fn request_quit(_paths: &Paths) -> QuitRequest {
    snappy_windows::request_quit(QUIT_WAIT)
}

#[cfg(windows)]
pub fn remove_additions() -> Vec<Removal> {
    vec![snappy_windows::uninstall::remove_login_item()]
}

#[cfg(windows)]
pub fn process_runs(key: &RecoveryKey) -> bool {
    snappy_windows::uninstall::process_runs(key)
}

#[cfg(windows)]
pub fn find_installation() -> Option<Box<dyn InstalledProgram>> {
    snappy_windows::installation::find().map(|program| Box::new(program) as Box<dyn InstalledProgram>)
}

/// Snappy's installers install for the current user, and an administrator's session keeps the
/// person's own folders, so running elevated changes nothing.
#[cfg(windows)]
pub fn runs_as_root() -> bool {
    false
}

/// Deletes `target` later, when deleting it now failed with `error` only because a running
/// program holds it open: on Windows, the web view of Snappy's window, which runs the
/// uninstall and closes once it's done. Elsewhere files held open delete like any others.
#[cfg(windows)]
pub fn remove_once_released(target: &std::path::Path, error: &std::io::Error) -> Option<Removal> {
    snappy_windows::uninstall::held_open(error)
        .then(|| snappy_windows::uninstall::remove_once_released(target))
}

#[cfg(not(windows))]
pub fn remove_once_released(_target: &std::path::Path, _error: &std::io::Error) -> Option<Removal> {
    None
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
pub fn request_quit(_paths: &Paths) -> QuitRequest {
    QuitRequest::NotRunning
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
pub fn remove_additions() -> Vec<Removal> {
    Vec::new()
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
pub fn process_runs(_key: &RecoveryKey) -> bool {
    false
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
pub fn find_installation() -> Option<Box<dyn InstalledProgram>> {
    None
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
pub fn runs_as_root() -> bool {
    false
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    fn repository_file(path: &str) -> String {
        std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").join(path)).unwrap()
    }

    #[test]
    fn the_windows_installers_give_a_quitting_snappy_as_long() {
        let seconds = QUIT_WAIT.as_secs();
        assert!(
            repository_file("packaging/windows/snappy.nsi")
                .contains(&format!("\n!define QUIT_WAIT_SECONDS {seconds}\n"))
        );
        assert!(
            repository_file("packaging/windows/snappy.wxs")
                .contains(&format!("<?define QuitWaitSeconds = {seconds} ?>"))
        );
        assert!(
            repository_file("packaging/windows/stop-for-restart.ps1")
                .contains(&format!("\n$StopWaitSeconds = {seconds}\n"))
        );
    }
}
