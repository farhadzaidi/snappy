//! The daemon is a windowed program with no console of its own, so what it prints for a
//! command run from a terminal would go nowhere. Attaching to the terminal that started it
//! makes its standard output and error that terminal's. Started from no terminal, as Settings >
//! Apps starts the setup program's uninstall, a command can open a console window of its own.

use windows::Win32::System::Console::{ATTACH_PARENT_PROCESS, AllocConsole, AttachConsole};

/// Writes from here on go to the console of the program that started this one, when it has
/// one. Output that was redirected stays where it was sent. False when there's no such console.
pub fn attach_to_parent_console() -> bool {
    // SAFETY: attaching has no preconditions; without a parent console it fails harmlessly.
    unsafe { AttachConsole(ATTACH_PARENT_PROCESS) }.is_ok()
}

/// Opens a console window of this program's own, which its standard input, output, and error
/// then use. The window closes when the program exits. False when it couldn't be opened.
pub fn open_console() -> bool {
    // SAFETY: no preconditions; it fails when the process already has a console.
    unsafe { AllocConsole() }.is_ok()
}
