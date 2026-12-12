//! Removing Snappy from its window. The app runs the daemon's own `snappy uninstall`, told to
//! go ahead since the window already asked, relays each line it says to the UI, and closes once
//! it has finished. The uninstall quits the daemon, which closes the app's pipes, so the app
//! stays open until the uninstall ends rather than quitting with the daemon.

use std::ffi::OsString;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use serde::{Serialize, Serializer};
use snappy_platform::launch;
use tauri::{AppHandle, Emitter};
use thiserror::Error;

/// The event that carries each line the uninstall says to the web UI.
pub const UNINSTALL_EVENT: &str = "snappy://uninstall";

/// How long the result stays on screen after a complete uninstall before the app closes. On
/// Windows the installer's uninstaller starts the moment `snappy uninstall` exits, and it can't
/// delete a program that's still running, so the app closes at once.
#[cfg(windows)]
const CLOSE_AFTER: Duration = Duration::ZERO;
#[cfg(not(windows))]
const CLOSE_AFTER: Duration = Duration::from_secs(2);

/// How long the uninstall's last lines get to arrive once it has exited.
const LAST_LINES_WAIT: Duration = Duration::from_millis(500);

/// Whether an uninstall is running, and whether the daemon has gone.
#[derive(Default)]
pub struct Uninstall {
    running: AtomicBool,
    daemon_gone: AtomicBool,
}

/// How an uninstall ended. `daemon_connected` says whether the app still has a daemon to talk
/// to, as when the uninstall stopped before quitting it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Outcome {
    pub succeeded: bool,
    pub daemon_connected: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum UninstallError {
    #[error("Snappy couldn't start uninstalling. Run snappy uninstall in a terminal instead.")]
    NotStarted,
    #[error("Snappy is already uninstalling.")]
    AlreadyRunning,
}

/// The UI shows the message as it is.
impl Serialize for UninstallError {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl Uninstall {
    /// The daemon closed the pipes. True when the app stays open for a running uninstall,
    /// which quits the daemon on its way.
    pub fn outlives_daemon(&self) -> bool {
        self.daemon_gone.store(true, Ordering::Release);
        self.running.load(Ordering::Acquire)
    }

    /// Run `snappy uninstall` to its end, sending the UI each line it says. After a complete
    /// uninstall the app closes by itself; otherwise it stays open to show what went wrong.
    pub fn run(&self, app: &AppHandle, delete_settings: bool) -> Result<Outcome, UninstallError> {
        if self.running.swap(true, Ordering::AcqRel) {
            return Err(UninstallError::AlreadyRunning);
        }
        let result = uninstall(app, delete_settings);
        let daemon_connected = !self.daemon_gone.load(Ordering::Acquire);
        let outcome = result.map(|succeeded| Outcome {
            succeeded,
            daemon_connected,
        });
        if outcome.is_ok_and(|outcome| outcome.succeeded) {
            let app = app.clone();
            thread::spawn(move || {
                thread::sleep(CLOSE_AFTER);
                app.exit(0);
            });
        } else {
            self.running.store(false, Ordering::Release);
        }
        outcome
    }
}

/// Runs the uninstall and relays its output. True when it says everything is gone.
fn uninstall(app: &AppHandle, delete_settings: bool) -> Result<bool, UninstallError> {
    let program = daemon_program().ok_or(UninstallError::NotStarted)?;
    let mut command = Command::new(program);
    command
        .args(arguments(delete_settings))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        /// No console window for the uninstall or what it starts.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = command.spawn().map_err(|_| UninstallError::NotStarted)?;
    // What the uninstall starts may hold its output open after it exits, so the uninstall's
    // exit ends the wait, and the output is read only a moment longer.
    let (finished, read_all) = mpsc::channel();
    if let Some(output) = child.stdout.take() {
        let app = app.clone();
        thread::spawn(move || {
            for line in BufReader::new(output).lines().map_while(Result::ok) {
                if let Err(error) = app.emit(UNINSTALL_EVENT, line) {
                    eprintln!("snappy-app: couldn't relay the uninstall's progress: {error}");
                }
            }
            let _ = finished.send(());
        });
    }
    let succeeded = child.wait().is_ok_and(|status| status.success());
    let _ = read_all.recv_timeout(LAST_LINES_WAIT);
    Ok(succeeded)
}

/// What the window asks `snappy uninstall`: to go ahead, since the window asked first.
fn arguments(delete_settings: bool) -> Vec<OsString> {
    let mut arguments = vec![launch::UNINSTALL.into(), launch::YES.into()];
    if delete_settings {
        arguments.push(launch::DELETE_SETTINGS.into());
    }
    arguments
}

/// The daemon's program, which removes the copy of Snappy it belongs to: inside the macOS app
/// when the app is in one, and beside the app's program otherwise.
fn daemon_program() -> Option<PathBuf> {
    let app = std::env::current_exe().ok()?;
    daemon_beside(app.parent()?)
}

fn daemon_beside(folder: &Path) -> Option<PathBuf> {
    [
        folder.join(launch::BUNDLED_DAEMON),
        folder.join(launch::DAEMON_PROGRAM),
    ]
    .into_iter()
    .find(|path| path.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_uninstall_goes_ahead_and_deletes_the_settings_only_when_asked() {
        assert_eq!(arguments(false), ["uninstall", "--yes"]);
        assert_eq!(arguments(true), ["uninstall", "--yes", "--delete-settings"]);
    }

    #[test]
    fn the_daemon_is_found_inside_the_macos_app_or_beside_the_app() {
        let root = std::env::temp_dir().join(format!("snappy-app-uninstall-{}", std::process::id()));
        let helper = root.join("Snappy.app/Contents/Helpers/Snappy App.app/Contents/MacOS");
        let bundled = root
            .join("Snappy.app/Contents/MacOS")
            .join(launch::DAEMON_PROGRAM);
        let loose = root.join("bin");
        std::fs::create_dir_all(&helper).unwrap();
        std::fs::create_dir_all(bundled.parent().unwrap()).unwrap();
        std::fs::create_dir_all(&loose).unwrap();
        std::fs::write(&bundled, "").unwrap();
        std::fs::write(loose.join(launch::DAEMON_PROGRAM), "").unwrap();

        let found = daemon_beside(&helper).unwrap();
        assert_eq!(found.canonicalize().unwrap(), bundled.canonicalize().unwrap());
        assert_eq!(daemon_beside(&loose), Some(loose.join(launch::DAEMON_PROGRAM)));
        assert_eq!(daemon_beside(&root), None);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_running_uninstall_keeps_the_window_after_the_daemon_quits() {
        let uninstall = Uninstall::default();
        assert!(
            !uninstall.outlives_daemon(),
            "with no uninstall, the app goes with the daemon"
        );
        uninstall.running.store(true, Ordering::Release);
        assert!(
            uninstall.outlives_daemon(),
            "a running uninstall keeps the window"
        );
    }
}
