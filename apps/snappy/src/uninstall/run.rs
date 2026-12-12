//! The steps of `snappy uninstall`, in order, each said as it happens.

use std::path::Path;
use std::process::ExitCode;

use snappy_engine::{Paths, windows_left_hidden, windows_may_be_hidden};
use snappy_platform::uninstall::{QuitRequest, Removal};

use super::messages::{
    AS_ROOT, CLEANED_UP, NO_HOME, NO_TERMINAL, NOT_DONE, NOT_FOUND, NOT_RUNNING, NOT_SETTLED,
    NOTHING_CHANGED, QUIT, SETTLING, STILL_HIDDEN, STILL_RUNNING, UNINSTALLED, deleted,
    deleted_besides_settings, deleted_contents, kept_settings, not_deleted, question,
};
use super::prompt::{self, Answer};
use super::{folders, system};
use crate::arguments::UninstallOptions;
use crate::paths;
use crate::runtime::Mode;

/// Removes everything Snappy added and its files, keeping the settings file unless told to
/// delete it, then the program, unless told to keep it. Asks first, unless told not to.
/// Fails while Snappy still runs, and when anything is left.
pub fn run(options: UninstallOptions) -> ExitCode {
    if system::runs_as_root() {
        println!("{AS_ROOT}");
        return ExitCode::FAILURE;
    }
    let Some(paths) = paths::snappy_paths() else {
        println!("{NO_HOME}");
        return ExitCode::FAILURE;
    };
    let program = if options.keep_program {
        None
    } else {
        let program = system::find_installation();
        match &program {
            Some(program) => println!("{}", program.origin()),
            None => println!("{NOT_FOUND}"),
        }
        program
    };
    if !options.yes {
        let needs_admin = program.as_ref().is_some_and(|program| program.needs_admin());
        match prompt::ask(&question(options, needs_admin)) {
            Answer::Yes => {}
            Answer::No => {
                println!("{NOTHING_CHANGED}");
                return ExitCode::FAILURE;
            }
            Answer::NoTerminal => {
                println!("{NO_TERMINAL}");
                return ExitCode::FAILURE;
            }
        }
    }

    let keep = (!options.delete_settings).then_some(paths.settings.as_path());
    let removed_program = program.is_some();
    let handed_over = program
        .as_ref()
        .is_some_and(|program| program.removal_cleans_up());
    let complete = match program {
        // The program's removal runs this cleanup itself, keeping the settings, and says so.
        // Settings to delete go first, so it doesn't say it kept them; the files after find
        // anything that run couldn't delete.
        Some(program) if handed_over => {
            if keep.is_none() {
                let _ = folders::remove(&paths.settings, None);
            }
            report(program.remove()) & remove_files(&paths, keep)
        }
        program => {
            if !quit(&paths) {
                return ExitCode::FAILURE;
            }
            let mut complete = true;
            for removal in system::remove_additions() {
                complete &= report(removal);
            }
            complete &= remove_files(&paths, keep);
            if let Some(program) = program {
                complete &= report(program.remove());
            }
            complete
        }
    };
    if keep.is_some() && !handed_over && paths.settings.exists() {
        println!("{}", kept_settings(&paths.settings));
    }

    if !complete {
        println!("{NOT_DONE}");
        return ExitCode::FAILURE;
    }
    println!("{}", if removed_program { UNINSTALLED } else { CLEANED_UP });
    ExitCode::SUCCESS
}

/// Quits the running daemon, or settles what an earlier run left. False while it still runs.
fn quit(paths: &Paths) -> bool {
    match system::request_quit(paths) {
        QuitRequest::Quit => println!("{QUIT}"),
        QuitRequest::NotRunning => {
            println!("{NOT_RUNNING}");
            if left_behind(paths) {
                settle(paths);
            }
        }
        QuitRequest::StillRunning => {
            println!("{STILL_RUNNING}");
            return false;
        }
    }
    if windows_left_hidden(paths) {
        println!("{STILL_HIDDEN}");
    }
    true
}

/// Deletes Snappy's files and folders, all but `keep`. False when any is still there.
fn remove_files(paths: &Paths, keep: Option<&Path>) -> bool {
    let mut complete = true;
    for target in paths::uninstall_targets(paths) {
        match folders::remove(&target, keep) {
            // Only what's in a folder that leads to the settings goes, even when they're gone.
            Ok(true) if keep.is_some_and(|keep| keep.starts_with(&target)) => {
                let kept = keep.is_some_and(Path::exists);
                println!(
                    "{}",
                    if kept {
                        deleted_besides_settings(&target)
                    } else {
                        deleted_contents(&target)
                    }
                );
            }
            Ok(true) => println!("{}", deleted(&target)),
            Ok(false) => {}
            Err(error) => {
                println!("{}", not_deleted(&target, &error));
                complete = false;
            }
        }
    }
    complete
}

/// Says how removing one thing went. False when it's still there.
fn report(removal: Removal) -> bool {
    match removal {
        Removal::Removed(message) => println!("{message}"),
        Removal::Nothing => {}
        Removal::Failed(message) => {
            println!("{message}");
            return false;
        }
    }
    true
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
