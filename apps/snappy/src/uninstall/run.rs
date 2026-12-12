//! The steps of `snappy uninstall`, in order, each said as it happens.

use std::io::Write;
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

/// Says a line of what's happening. Whoever reads it may stop listening, as Snappy's window
/// does when Homebrew quits it, and that never stops the uninstall.
macro_rules! say {
    ($($line:tt)*) => {{
        let _ = writeln!(std::io::stdout(), $($line)*);
    }};
}

/// Removes everything Snappy added and its files, keeping the settings file unless told to
/// delete it, then the program. Asks first, unless told not to.
/// Fails while Snappy still runs, and when anything is left.
pub fn run(options: UninstallOptions) -> ExitCode {
    if system::runs_as_root() {
        say!("{AS_ROOT}");
        return ExitCode::FAILURE;
    }
    let Some(paths) = paths::snappy_paths() else {
        say!("{NO_HOME}");
        return ExitCode::FAILURE;
    };
    let program = system::find_installation();
    match &program {
        Some(program) => say!("{}", program.origin()),
        None => say!("{NOT_FOUND}"),
    }
    if !options.yes {
        let needs_admin = program.as_ref().is_some_and(|program| program.needs_admin());
        match prompt::ask(&question(options, needs_admin)) {
            Answer::Yes => {}
            Answer::No => {
                say!("{NOTHING_CHANGED}");
                return ExitCode::FAILURE;
            }
            Answer::NoTerminal => {
                say!("{NO_TERMINAL}");
                return ExitCode::FAILURE;
            }
        }
    }

    if !quit(&paths) {
        return ExitCode::FAILURE;
    }
    let mut complete = true;
    for removal in system::remove_additions() {
        complete &= report(removal);
    }
    let keep = (!options.delete_settings).then_some(paths.settings.as_path());
    complete &= remove_files(&paths, keep);
    let removed_program = program.is_some();
    if let Some(program) = program {
        complete &= report(program.remove());
    }
    if keep.is_some() && paths.settings.exists() {
        say!("{}", kept_settings(&paths.settings));
    }

    if !complete {
        say!("{NOT_DONE}");
        return ExitCode::FAILURE;
    }
    say!("{}", if removed_program { UNINSTALLED } else { CLEANED_UP });
    ExitCode::SUCCESS
}

/// Quits the running daemon, or settles what an earlier run left. False while it still runs.
fn quit(paths: &Paths) -> bool {
    match system::request_quit(paths) {
        QuitRequest::Quit => say!("{QUIT}"),
        QuitRequest::NotRunning => {
            say!("{NOT_RUNNING}");
            if left_behind(paths) {
                settle(paths);
            }
        }
        QuitRequest::StillRunning => {
            say!("{STILL_RUNNING}");
            return false;
        }
    }
    if windows_left_hidden(paths) {
        say!("{STILL_HIDDEN}");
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
                say!(
                    "{}",
                    if kept {
                        deleted_besides_settings(&target)
                    } else {
                        deleted_contents(&target)
                    }
                );
            }
            Ok(true) => say!("{}", deleted(&target)),
            Ok(false) => {}
            Err(error) => match system::remove_once_released(&target, &error) {
                Some(removal) => complete &= report(removal),
                None => {
                    say!("{}", not_deleted(&target, &error));
                    complete = false;
                }
            },
        }
    }
    complete
}

/// Says how removing one thing went. False when it's still there.
fn report(removal: Removal) -> bool {
    match removal {
        Removal::Removed(message) => say!("{message}"),
        Removal::Nothing => {}
        Removal::Failed(message) => {
            say!("{message}");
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
    say!("{SETTLING}");
    if let Err(error) = crate::platform::run(paths.clone(), Mode::Settle) {
        eprintln!("snappy: {error}");
        say!("{NOT_SETTLED}");
    }
}
