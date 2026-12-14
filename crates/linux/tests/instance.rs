//! The daemon's lock, in a test program of its own. Starting a program copies the open files
//! of the process that starts it, a held lock included, until the new program has loaded, so
//! a lock let go of here could still be held by a program another test was starting. Nothing
//! in this file starts a program, and cargo runs one test program at a time.

use std::time::Duration;

use snappy_linux::{Claim, claim, request_quit};
use snappy_platform::PlatformEvent;
use snappy_platform::uninstall::QuitRequest;

#[test]
fn second_launch_signals_the_daemon_to_open_the_app() {
    let folder = std::env::temp_dir().join(format!("snappy-instance-{}", std::process::id()));
    let path = folder.join("daemon.lock");
    let Claim::Primary(mut lock) = claim(&path).unwrap() else {
        panic!("the first claim must win");
    };
    let (events, received) = std::sync::mpsc::channel();
    lock.publish(events).unwrap();
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        std::process::id().to_string()
    );

    assert!(matches!(claim(&path).unwrap(), Claim::Secondary));
    let event = received.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(event, PlatformEvent::OpenAppRequested);

    drop(lock);
    assert!(matches!(claim(&path).unwrap(), Claim::Primary(_)));
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn asking_to_quit_finds_nothing_when_no_daemon_holds_the_lock() {
    let folder = std::env::temp_dir().join(format!("snappy-quit-{}", std::process::id()));
    let path = folder.join("daemon.lock");
    assert_eq!(request_quit(&path, Duration::ZERO), QuitRequest::NotRunning);

    let Claim::Primary(lock) = claim(&path).unwrap() else {
        panic!("the first claim must win");
    };
    drop(lock);
    assert_eq!(request_quit(&path, Duration::ZERO), QuitRequest::NotRunning);
    std::fs::remove_dir_all(&folder).unwrap();
}
