//! The steps of `snappy --uninstall`, in order, each said as it happens.

use std::process::ExitCode;

use snappy_engine::{Paths, windows_left_hidden, windows_may_be_hidden};
use snappy_platform::launch::UNINSTALL_SCRIPT_ENV;
use snappy_platform::uninstall::{QuitRequest, Removal};

use super::messages::{
    DONE, NO_HOME, NOT_DONE, NOT_RUNNING, NOT_SETTLED, QUIT, REMOVE_PROGRAM, SETTLING, STILL_HIDDEN,
    STILL_RUNNING, deleted, kept_settings, not_deleted,
};
use super::{folders, system};
use crate::paths;
use crate::runtime::Mode;

/// Removes everything Snappy added and its files, keeping the settings file when
/// `keep_settings` says so. Fails while Snappy still runs, and when anything is left.
pub fn run(keep_settings: bool) -> ExitCode {
    let Some(paths) = paths::snappy_paths() else {
        println!("{NO_HOME}");
        return ExitCode::FAILURE;
    };
    match system::request_quit(&paths) {
        QuitRequest::Quit => println!("{QUIT}"),
        QuitRequest::NotRunning => {
            println!("{NOT_RUNNING}");
            if left_behind(&paths) {
                settle(&paths);
            }
        }
        QuitRequest::StillRunning => {
            println!("{STILL_RUNNING}");
            return ExitCode::FAILURE;
        }
    }
    if windows_left_hidden(&paths) {
        println!("{STILL_HIDDEN}");
    }

    let mut complete = true;
    for removal in system::remove_additions() {
        match removal {
            Removal::Removed(message) => println!("{message}"),
            Removal::Nothing => {}
            Removal::Failed(message) => {
                println!("{message}");
                complete = false;
            }
        }
    }
    let keep = keep_settings.then_some(paths.settings.as_path());
    for target in paths::uninstall_targets(&paths) {
        match folders::remove(&target, keep) {
            Ok(true) => println!("{}", deleted(&target)),
            Ok(false) => {}
            Err(error) => {
                println!("{}", not_deleted(&target, &error));
                complete = false;
            }
        }
    }
    if keep_settings && paths.settings.exists() {
        println!("{}", kept_settings(&paths.settings));
    }

    if complete {
        println!("{DONE}");
        if std::env::var_os(UNINSTALL_SCRIPT_ENV).is_none() {
            println!("{REMOVE_PROGRAM}");
        }
        ExitCode::SUCCESS
    } else {
        println!("{NOT_DONE}");
        ExitCode::FAILURE
    }
}

/// Whether an earlier run may have left windows hidden or Caps Lock changed. The journal
/// outlives a quit, listing the spots hides went to, so only a window last seen hidden or one
/// whose app still runs, which a late hide may have reached since, counts.
fn left_behind(paths: &Paths) -> bool {
    windows_may_be_hidden(paths, system::process_runs) || paths.caps_lock().exists()
}

/// Starts Snappy once to pick up what an earlier run left, and quits.
fn settle(paths: &Paths) {
    println!("{SETTLING}");
    if let Err(error) = crate::platform::run(paths.clone(), Mode::Settle) {
        eprintln!("snappy: {error}");
        println!("{NOT_SETTLED}");
    }
}
