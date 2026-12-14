//! What `snappy uninstall` removes on macOS once the daemon is gone: the login item, which
//! only a program inside the app can unregister, and Snappy's entry in the Accessibility list,
//! which outlives the app. Quitting already gave Caps Lock back.

use std::process::{Command, Stdio};

use snappy_platform::RecoveryKey;
use snappy_platform::uninstall::Removal;

use crate::instance::DAEMON_BUNDLE_ID;
use crate::messages::{
    ACCESSIBILITY_NOT_RESET, ACCESSIBILITY_RESET, LOGIN_ITEM_NOT_REMOVED, LOGIN_ITEM_REMOVED,
};
use crate::{apps, login_item};

/// The system's tool for clearing privacy grants.
const TCCUTIL: &str = "/usr/bin/tccutil";

pub fn remove_login_item() -> Removal {
    if !login_item::is_enabled() {
        return Removal::Nothing;
    }
    match login_item::set_enabled(false) {
        Ok(()) => Removal::Removed(LOGIN_ITEM_REMOVED.to_owned()),
        Err(error) => {
            eprintln!("snappy: can't unregister the login item: {error}");
            Removal::Failed(LOGIN_ITEM_NOT_REMOVED.to_owned())
        }
    }
}

/// Takes Snappy off the Accessibility list. macOS finds the entry by the app's bundle, so this
/// runs while the app is still there, before any installer removes it. When it can't, as when
/// Snappy was never on the list, the entry is harmless, so it's left to tidy rather than
/// stopping the program's removal.
pub fn remove_accessibility() -> Removal {
    let reset = Command::new(TCCUTIL)
        .args(["reset", "Accessibility", DAEMON_BUNDLE_ID])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success());
    if reset {
        Removal::Removed(ACCESSIBILITY_RESET.to_owned())
    } else {
        Removal::LeftToTidy(ACCESSIBILITY_NOT_RESET.to_owned())
    }
}

/// Whether the process `key` names still runs: its process ID's process started then.
pub fn process_runs(key: &RecoveryKey) -> bool {
    i32::try_from(key.pid)
        .ok()
        .and_then(apps::launch_time)
        .is_some_and(|launched| key.launched_at(launched))
}
