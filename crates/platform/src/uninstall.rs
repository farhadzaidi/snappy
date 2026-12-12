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
    /// Whether removing it runs `snappy uninstall --keep-program` while the person watches, as
    /// Homebrew's cask does, so this run leaves quitting Snappy and removing its changes and
    /// files to that one rather than doing it twice.
    fn removal_cleans_up(&self) -> bool {
        false
    }
    /// Removes the program the way it was installed.
    fn remove(&self) -> Removal;
}
