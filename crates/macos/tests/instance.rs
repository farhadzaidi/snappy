//! The daemon's lock, in a test program of its own. Starting a program copies the open files
//! of the process that starts it, a held lock included, until the new program has loaded, so
//! a lock let go of here could still be held by a program another test was starting. Nothing
//! in this file starts a program, and cargo runs one test program at a time.

#![cfg(target_os = "macos")]

use std::time::Duration;

use snappy_macos::{Claim, claim, lock_path, request_quit};
use snappy_platform::uninstall::QuitRequest;

#[test]
fn a_second_claim_finds_the_lock_taken() {
    let folder = std::env::temp_dir().join(format!("snappy-instance-{}", std::process::id()));
    let first = claim(&folder).unwrap();
    assert!(matches!(first, Claim::Primary(_)));
    assert!(matches!(claim(&folder).unwrap(), Claim::Secondary));
    assert_eq!(
        std::fs::read_to_string(lock_path(&folder)).unwrap(),
        std::process::id().to_string(),
        "a second claim leaves the daemon's ID in place"
    );
    drop(first);
    assert_eq!(request_quit(&folder, Duration::ZERO), QuitRequest::NotRunning);
    assert!(matches!(claim(&folder).unwrap(), Claim::Primary(_)));
    let _ = std::fs::remove_dir_all(&folder);
}
