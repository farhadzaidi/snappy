//! Running part of `snappy uninstall` as root: through sudo when it can ask for the password,
//! and otherwise through polkit's `pkexec`, whose password dialog the desktop shows, as when
//! Snappy's window runs the uninstall with no terminal to ask in.

use std::ffi::OsStr;
use std::process::Command;

use snappy_platform::uninstall::sudo_can_ask;

const SHELL: &str = "/bin/sh";
const PKEXEC: &str = "pkexec";

/// Runs `script` as root, with `arguments` as its `$1`, `$2`, …, behind one password. False
/// when it fails, or the person doesn't give the password.
pub fn run_as_admin(script: &str, arguments: &[&OsStr]) -> bool {
    // Without pkexec, sudo still gets its chance, and says why it can't ask.
    let elevate = if sudo_can_ask() || !crate::installation::on_path(PKEXEC) {
        "sudo"
    } else {
        PKEXEC
    };
    Command::new(elevate)
        .args([SHELL, "-c", script, "sh"])
        .args(arguments)
        .status()
        .is_ok_and(|status| status.success())
}
