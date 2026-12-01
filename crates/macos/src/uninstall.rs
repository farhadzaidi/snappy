//! What `snappy --uninstall` removes on macOS once the daemon is gone: the login item, which
//! only a program inside the app can unregister. Quitting already gave Caps Lock back.

use snappy_platform::RecoveryKey;
use snappy_platform::uninstall::Removal;

use crate::messages::{LOGIN_ITEM_NOT_REMOVED, LOGIN_ITEM_REMOVED};
use crate::{apps, login_item};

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

/// Whether the process `key` names still runs: its process ID's process started then.
pub fn process_runs(key: &RecoveryKey) -> bool {
    i32::try_from(key.pid)
        .ok()
        .and_then(apps::launch_time)
        .is_some_and(|launched| key.launched_at(launched))
}
