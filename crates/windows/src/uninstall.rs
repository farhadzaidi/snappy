//! What `snappy uninstall` removes on Windows once the daemon is gone: Open at login, and
//! the folders a running program holds open, once it lets go. Caps Lock changes nothing in
//! the system, so there's nothing to give back.

use std::path::Path;

use snappy_platform::RecoveryKey;
use snappy_platform::uninstall::Removal;
use windows::Win32::Foundation::ERROR_SHARING_VIOLATION;

use crate::installation::{after_this_exits, quoted};
use crate::login_item;
use crate::managed::process;
use crate::messages::{self, LOGIN_ITEM_NOT_REMOVED, LOGIN_ITEM_REMOVED};

/// How many times, half a second apart, a folder held open is tried again once this process
/// has exited: the web view's processes let go a moment after Snappy's window closes.
const RELEASE_TRIES: u32 = 60;

pub fn remove_login_item() -> Removal {
    match login_item::remove_any_copy() {
        Ok(true) => Removal::Removed(LOGIN_ITEM_REMOVED.to_owned()),
        Ok(false) => Removal::Nothing,
        Err(_) => Removal::Failed(LOGIN_ITEM_NOT_REMOVED.to_owned()),
    }
}

/// Whether the process `key` names still runs: its process ID's process started then.
pub fn process_runs(key: &RecoveryKey) -> bool {
    process::owner(key.pid).is_some_and(|owner| key.launched_at(process::launch_seconds(owner)))
}

/// Whether deleting failed because a running program holds the file open.
pub fn held_open(error: &std::io::Error) -> bool {
    error.raw_os_error() == Some(ERROR_SHARING_VIOLATION.0 as i32)
}

/// Deletes `folder` once this process has exited and whatever holds it open lets go, as the
/// web view of Snappy's window holds its data while the window shows the uninstall, and the
/// window closes once the uninstall is done.
pub fn remove_once_released(folder: &Path) -> Removal {
    let folder_text = quoted(folder);
    let action = format!(
        "for ($i = 0; $i -lt {RELEASE_TRIES} -and (Test-Path -LiteralPath {folder_text}); $i++) {{ \
         Remove-Item -LiteralPath {folder_text} -Recurse -Force -ErrorAction SilentlyContinue; \
         if (Test-Path -LiteralPath {folder_text}) {{ Start-Sleep -Milliseconds 500 }} }}"
    );
    match after_this_exits(&action) {
        Ok(()) => Removal::Removed(messages::deleted_once_closed(folder)),
        Err(_) => Removal::Failed(messages::not_deleted_once_closed(folder)),
    }
}
