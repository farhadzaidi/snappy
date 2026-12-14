//! What `snappy uninstall` asks of each adapter: stopping the running daemon the way the
//! menu's Quit does, removing what Snappy added to the system outside its own folders, and
//! finding and removing the program itself the way it was installed.

/// What asking the running daemon to quit came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuitRequest {
    /// The daemon quit, bringing back every window it had hidden.
    Quit,
    /// No daemon was running.
    NotRunning,
    /// The daemon was asked but still runs after the wait, or couldn't be asked.
    StillRunning,
}

/// What removing one thing Snappy added came to, each with a sentence for the person
/// removing Snappy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Removal {
    /// It was there and now isn't.
    Removed(String),
    /// There was nothing to remove.
    Nothing,
    /// It's still there.
    Failed(String),
    /// It may still be there, but it's harmless and only the person can tidy it, such as a
    /// stale entry in a privacy list: said, but it doesn't keep the program from being removed.
    LeftToTidy(String),
}

/// The copy of Snappy that's running, as its adapter found it installed: the program
/// `snappy uninstall` removes once Snappy's changes and files are gone.
pub trait InstalledProgram {
    /// How it was installed, as a sentence for the person removing it, such as "Snappy was
    /// installed with Homebrew."
    fn origin(&self) -> String;
    /// Whether removing it needs an administrator's password, which the person is told
    /// before they agree.
    fn needs_admin(&self) -> bool;
    /// Removes the program the way it was installed, and what its installer added with it,
    /// such as a link that runs it from a terminal: what each came to, in order.
    fn remove(&self) -> Vec<Removal>;
}

/// Whether sudo can take care of a removal that needs an administrator: there's a terminal for
/// it to ask for the password in, or it needs none. Run from Snappy's window, with no terminal,
/// the adapters ask through the system's own password dialog instead.
#[cfg(unix)]
pub fn sudo_can_ask() -> bool {
    use std::process::{Command, Stdio};
    std::fs::File::open(TERMINAL).is_ok()
        || Command::new("sudo")
            .args(["-n", "true"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
}

/// The terminal a program was run from, when it was run from one.
#[cfg(unix)]
const TERMINAL: &str = "/dev/tty";
