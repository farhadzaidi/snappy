//! Running part of `snappy uninstall` as root: through sudo when it can ask for the password,
//! and otherwise through macOS's own password dialog, as when Snappy's window runs the
//! uninstall with no terminal to ask in.

use std::ffi::OsStr;
use std::process::{Command, Stdio};

use snappy_platform::uninstall::sudo_can_ask;

use crate::messages::ADMIN_PROMPT;

const SHELL: &str = "/bin/sh";
const OSASCRIPT: &str = "/usr/bin/osascript";
/// Runs its second argument as a shell script, with the rest, each quoted, as its `$1`, `$2`, …,
/// with an administrator's rights once the password dialog, which shows the first argument,
/// is answered.
const DIALOG_SCRIPT: [&str; 7] = [
    "on run argv",
    "set command to \"/bin/sh -c \" & quoted form of item 2 of argv & \" sh\"",
    "repeat with argument in rest of rest of argv",
    "set command to command & \" \" & quoted form of (argument as text)",
    "end repeat",
    "do shell script command with prompt (item 1 of argv) with administrator privileges",
    "end run",
];

/// Runs `script` as root, with `arguments` as its `$1`, `$2`, …. False when it fails, or the
/// person doesn't give the password.
pub fn run_as_admin(script: &str, arguments: &[&OsStr]) -> bool {
    let mut command = if sudo_can_ask() {
        let mut sudo = Command::new("sudo");
        sudo.args([SHELL, "-c", script, "sh"]);
        sudo
    } else {
        let mut osascript = Command::new(OSASCRIPT);
        for line in DIALOG_SCRIPT {
            osascript.args(["-e", line]);
        }
        osascript.args([ADMIN_PROMPT, script]).stdout(Stdio::null());
        osascript
    };
    command
        .args(arguments)
        .status()
        .is_ok_and(|status| status.success())
}
