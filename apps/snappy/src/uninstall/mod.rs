//! `snappy uninstall`: undo everything Snappy added to the system, through the same code
//! that adds it, delete its files except the settings, and remove the program the way it was
//! installed. The uninstall scripts in `tools/uninstall/` find the program and run this.
//!
//! It asks once before changing anything. Then it quits the running daemon the way the menu's
//! Quit does, so hidden windows come back and Caps Lock is given back. When nothing runs but
//! an earlier run may have left windows hidden or Caps Lock changed, as a crash does, Snappy
//! starts once to pick that up and quits. Then each adapter removes what it added outside
//! Snappy's folders, the folders go, and the adapter removes the program.

mod folders;
mod messages;
mod prompt;
mod run;
mod system;

pub use prompt::wait_to_close;
pub use run::run;
