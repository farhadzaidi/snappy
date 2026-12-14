//! The daemon under test: scratch settings, launch, and stop.

use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use snappy_core::settings::Settings;
use snappy_engine::{Paths, file_names};
use snappy_platform::launch;

use crate::input::pause;

/// Where the daemon's standard output and errors go, in its home folder.
pub const DAEMON_OUTPUT: &str = "daemon.log";

/// How long the daemon gets to register shortcuts and observers after it appears.
const SETTLE_AFTER_LAUNCH: u64 = 1500;
const LAUNCH_TIMEOUT: Duration = Duration::from_secs(10);
/// Added to the program's name for the copy kept while uninstalling.
const PROGRAM_COPY_SUFFIX: &str = ".before-uninstall";

pub struct Daemon {
    app: PathBuf,
    home: PathBuf,
    /// The daemon process when the runner started it directly, so it can be reaped
    /// instead of lingering as a zombie that still looks like it runs.
    child: Mutex<Option<Child>>,
}

impl Daemon {
    /// `app` is the Snappy app bundle on macOS, the daemon binary elsewhere. `home` holds
    /// every file the daemon writes (`SNAPPY_HOME`).
    pub fn new(app: &Path, home: &Path) -> Self {
        Self {
            app: app.to_owned(),
            home: home.to_owned(),
            child: Mutex::new(None),
        }
    }

    /// Where the daemon keeps each of its files.
    pub fn paths(&self) -> Paths {
        Paths::in_folder(&self.home)
    }

    pub fn debug_log(&self) -> PathBuf {
        self.paths().log(file_names::DEBUG_LOG)
    }

    pub fn home(&self) -> &Path {
        &self.home
    }

    pub fn write_settings(&self, settings: &Settings) -> Result<(), String> {
        std::fs::create_dir_all(&self.home).map_err(|error| error.to_string())?;
        let bytes = settings.to_json().map_err(|error| error.to_string())?;
        std::fs::write(self.paths().settings, bytes).map_err(|error| error.to_string())
    }

    pub fn start(&self) -> Result<(), String> {
        self.launch()?;
        let started = Instant::now();
        while !self.is_running() {
            if started.elapsed() > LAUNCH_TIMEOUT {
                return Err("the daemon didn't start".to_owned());
            }
            pause(100);
        }
        pause(SETTLE_AFTER_LAUNCH);
        Ok(())
    }

    /// Launch through Launch Services, so the daemon is responsible for its own permissions
    /// instead of inheriting the runner's.
    #[cfg(target_os = "macos")]
    fn launch(&self) -> Result<(), String> {
        let status = Command::new("open")
            .arg("-n")
            .arg("--env")
            .arg(format!("{}={}", launch::HOME_ENV, self.home.display()))
            .args(["--env", &format!("{}=1", launch::DEBUG_ENV)])
            .arg(&self.app)
            .args(["--args", launch::BACKGROUND])
            .status()
            .map_err(|error| error.to_string())?;
        status
            .success()
            .then_some(())
            .ok_or_else(|| format!("open exited with {status}"))
    }

    /// Start the binary directly, with its output appended to `daemon.log` in its home.
    #[cfg(not(target_os = "macos"))]
    fn launch(&self) -> Result<(), String> {
        std::fs::create_dir_all(&self.home).map_err(|error| error.to_string())?;
        let log = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.home.join(DAEMON_OUTPUT))
            .map_err(|error| error.to_string())?;
        let errors = log.try_clone().map_err(|error| error.to_string())?;
        let child = Command::new(&self.app)
            .arg(launch::BACKGROUND)
            .env(launch::HOME_ENV, &self.home)
            .env(launch::DEBUG_ENV, "1")
            .stdout(log)
            .stderr(errors)
            .spawn()
            .map_err(|error| error.to_string())?;
        *self.child.lock().unwrap_or_else(PoisonError::into_inner) = Some(child);
        Ok(())
    }

    /// Ask the daemon to quit, as `killall` or `taskkill` would, and wait for it to finish.
    pub fn quit(&self) -> Result<(), String> {
        processes::request_quit();
        let started = Instant::now();
        while self.is_running() {
            if started.elapsed() > LAUNCH_TIMEOUT {
                return Err("the daemon didn't quit".to_owned());
            }
            pause(100);
        }
        Ok(())
    }

    /// Stop the daemon the way installing a new build does, leaving every window where it
    /// is, then start it again.
    pub fn restart(&self) -> Result<(), String> {
        processes::request_restart()?;
        let started = Instant::now();
        while self.is_running() {
            if started.elapsed() > LAUNCH_TIMEOUT {
                return Err("the daemon didn't stop for the restart".to_owned());
            }
            pause(100);
        }
        self.start()
    }

    /// Open Snappy's window as opening Snappy.app again does, from Finder or Spotlight.
    #[cfg(target_os = "macos")]
    pub fn open_window(&self) -> Result<(), String> {
        let status = Command::new("open")
            .arg(&self.app)
            .status()
            .map_err(|error| error.to_string())?;
        status
            .success()
            .then_some(())
            .ok_or_else(|| format!("open exited with {status}"))
    }

    /// The process ID of the app that shows Snappy's window, while it runs.
    #[cfg(target_os = "macos")]
    pub fn app_pid(&self) -> Option<i32> {
        processes::app_pid()
    }

    /// End the app that shows Snappy's window at once, closing the window.
    #[cfg(target_os = "macos")]
    pub fn end_app(&self) {
        processes::kill_app();
        let started = Instant::now();
        while processes::app_pid().is_some() && started.elapsed() < LAUNCH_TIMEOUT {
            pause(100);
        }
    }

    /// Runs `snappy uninstall` against this daemon's files, settings included, and waits for
    /// it. Returns what it said; errs with that when it fails. Uninstalling removes a program
    /// it can tell how it was installed, as it does the macOS app wherever it is, so the
    /// program is put back from a copy afterwards, for the scenarios after.
    pub fn uninstall(&self) -> Result<String, String> {
        let copy = self.copy_program()?;
        let output = Command::new(self.executable())
            .args([launch::UNINSTALL, launch::DELETE_SETTINGS, launch::YES])
            .env(launch::HOME_ENV, &self.home)
            .output()
            .map_err(|error| error.to_string());
        self.reap();
        self.put_program_back(&copy)?;
        let output = output?;
        let said = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        if output.status.success() {
            Ok(said)
        } else {
            Err(format!("snappy uninstall exited with {}: {said}", output.status))
        }
    }

    /// Copies the program beside itself, where `put_program_back` finds it. `ditto` keeps the
    /// app's signature, which Accessibility is granted to.
    fn copy_program(&self) -> Result<PathBuf, String> {
        let mut name = self.app.file_name().unwrap_or_default().to_os_string();
        name.push(PROGRAM_COPY_SUFFIX);
        let copy = self.app.with_file_name(name);
        let copied = if cfg!(target_os = "macos") {
            Command::new("ditto")
                .arg(&self.app)
                .arg(&copy)
                .status()
                .map_err(|error| error.to_string())?
                .success()
        } else {
            std::fs::copy(&self.app, &copy).is_ok()
        };
        copied
            .then_some(copy)
            .ok_or_else(|| format!("couldn't copy {} before uninstalling", self.app.display()))
    }

    /// Puts the program back when uninstalling removed it; otherwise lets go of the copy.
    fn put_program_back(&self, copy: &Path) -> Result<(), String> {
        if self.app.exists() {
            return if copy.is_dir() {
                std::fs::remove_dir_all(copy)
            } else {
                std::fs::remove_file(copy)
            }
            .map_err(|error| error.to_string());
        }
        std::fs::rename(copy, &self.app).map_err(|error| error.to_string())
    }

    /// The daemon's own program: inside the bundle on macOS.
    fn executable(&self) -> PathBuf {
        if cfg!(target_os = "macos") {
            self.app.join("Contents/MacOS/snappy")
        } else {
            self.app.clone()
        }
    }

    /// The daemon's process ID while it runs.
    pub fn pid(&self) -> Option<i32> {
        processes::pid()
    }

    /// Stop the daemon abruptly, as a crash would.
    pub fn kill(&self) {
        processes::kill();
        let started = Instant::now();
        while self.is_running() && started.elapsed() < LAUNCH_TIMEOUT {
            pause(100);
        }
    }

    fn is_running(&self) -> bool {
        self.reap();
        processes::pid().is_some()
    }

    /// Collect the exit status of a daemon this runner started, once it has ended.
    fn reap(&self) {
        let mut child = self.child.lock().unwrap_or_else(PoisonError::into_inner);
        if child
            .as_mut()
            .is_some_and(|process| !matches!(process.try_wait(), Ok(None)))
        {
            *child = None;
        }
    }
}

/// The daemon's process ID while it runs, for code that has no `Daemon` at hand.
pub fn daemon_pid() -> Option<i32> {
    processes::pid()
}

/// Finding and stopping the daemon by its process name.
#[cfg(unix)]
mod processes {
    use std::process::Command;

    const PROCESS: &str = "snappy";
    /// The app the daemon starts to show Snappy's window.
    #[cfg(target_os = "macos")]
    const APP_PROCESS: &str = "snappy-app";

    /// SIGTERM, which the daemon handles like the menu's Quit.
    pub fn request_quit() {
        let _ = Command::new("pkill").args(["-TERM", "-x", PROCESS]).status();
    }

    /// SIGUSR2, which stops the daemon for a restart.
    pub fn request_restart() -> Result<(), String> {
        let status = Command::new("pkill")
            .args(["-USR2", "-x", PROCESS])
            .status()
            .map_err(|error| error.to_string())?;
        status
            .success()
            .then_some(())
            .ok_or_else(|| format!("pkill exited with {status}"))
    }

    pub fn kill() {
        let _ = Command::new("pkill").args(["-KILL", "-x", PROCESS]).status();
    }

    pub fn pid() -> Option<i32> {
        pid_of(PROCESS)
    }

    #[cfg(target_os = "macos")]
    pub fn app_pid() -> Option<i32> {
        pid_of(APP_PROCESS)
    }

    #[cfg(target_os = "macos")]
    pub fn kill_app() {
        let _ = Command::new("pkill").args(["-KILL", "-x", APP_PROCESS]).status();
    }

    fn pid_of(process: &str) -> Option<i32> {
        let output = Command::new("pgrep").args(["-x", process]).output().ok()?;
        String::from_utf8_lossy(&output.stdout)
            .lines()
            .next()?
            .trim()
            .parse()
            .ok()
    }
}

#[cfg(windows)]
mod processes {
    use std::process::Command;

    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{EVENT_MODIFY_STATE, OpenEventW, SetEvent};
    use windows::core::PCWSTR;

    const IMAGE: &str = "snappy.exe";

    /// A close request to the daemon's window, which it handles like the menu's Quit.
    pub fn request_quit() {
        if let Some(pid) = pid().and_then(|pid| u32::try_from(pid).ok()) {
            snappy_windows::reference::request_quit(pid);
        }
    }

    /// Sets the event the daemon stops for a restart on, as the installers do.
    pub fn request_restart() -> Result<(), String> {
        let name: Vec<u16> = snappy_windows::RESTART_EVENT
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        // SAFETY: the name is null-terminated and outlives the call.
        let event = unsafe { OpenEventW(EVENT_MODIFY_STATE, false, PCWSTR(name.as_ptr())) }
            .map_err(|error| format!("Snappy isn't waiting for a restart: {}", error.message()))?;
        // SAFETY: a valid event handle, closed once set.
        let set = unsafe { SetEvent(event) };
        // SAFETY: the handle isn't used after this.
        let _ = unsafe { CloseHandle(event) };
        set.map_err(|error| error.message())
    }

    pub fn kill() {
        let _ = Command::new("taskkill").args(["/F", "/IM", IMAGE]).output();
    }

    /// From `tasklist`'s CSV output: `"snappy.exe","1234",...`.
    pub fn pid() -> Option<i32> {
        let filter = format!("IMAGENAME eq {IMAGE}");
        let output = Command::new("tasklist")
            .args(["/FI", &filter, "/FO", "CSV", "/NH"])
            .output()
            .ok()?;
        String::from_utf8_lossy(&output.stdout)
            .lines()
            .find_map(|line| line.split(',').nth(1)?.trim_matches('"').parse().ok())
    }
}
