//! The steps of `snappy uninstall`, in order, each said as it happens.

use std::io::Write;
use std::path::Path;
use std::process::ExitCode;

use snappy_engine::{Paths, windows_left_hidden, windows_may_be_hidden};
use snappy_platform::uninstall::{QuitRequest, Removal};

use super::folders::NotDeleted;
use super::messages::{
    AS_ROOT, BRING_BACK_FIRST, CLEANED_UP, FORCE_HINT, NO_HOME, NO_TERMINAL, NOT_DONE, NOT_FOUND,
    NOT_RUNNING, NOT_SETTLED, NOTHING_CHANGED, PROGRAM_KEPT, QUIT, SETTLING, STILL_HIDDEN, STILL_RUNNING,
    UNINSTALLED, deleted, deleted_besides_settings, deleted_contents, kept_settings, not_deleted, question,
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
/// Fails while Snappy still runs, when windows it hid are still hidden unless forced, and
/// when anything is left.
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

    if !quit(&paths, options.force) {
        return ExitCode::FAILURE;
    }
    let mut complete = true;
    for removal in system::remove_additions() {
        complete &= report(removal);
    }
    let keep = (!options.delete_settings).then_some(paths.settings.as_path());
    complete &= remove_files(&paths, keep);
    let found_program = program.is_some();
    let removing_program = found_program && removes_program(complete, options.force);
    if let Some(program) = program.filter(|_| removing_program) {
        for removal in program.remove() {
            complete &= report(removal);
        }
    }
    if keep.is_some() && paths.settings.exists() {
        say!("{}", kept_settings(&paths.settings));
    }

    if !complete {
        say!("{NOT_DONE}");
        if found_program && !removing_program {
            say!("{PROGRAM_KEPT}");
            say!("{FORCE_HINT}");
        }
        return ExitCode::FAILURE;
    }
    say!("{}", if removing_program { UNINSTALLED } else { CLEANED_UP });
    ExitCode::SUCCESS
}

/// Whether the program goes, once everything else has: only when nothing else is left, unless
/// `force`. The program that stays can run this again, and on Windows Snappy's window, which
/// stays open to show what's left, would still be running from it.
fn removes_program(nothing_left: bool, force: bool) -> bool {
    nothing_left || force
}

/// Quits the running daemon, or settles what an earlier run left. False while it still runs,
/// and, unless `force`, while windows it hid are still hidden: the journal that says where
/// they are goes with Snappy's files, and only Snappy can bring them back.
fn quit(paths: &Paths, force: bool) -> bool {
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
        if !force {
            say!("{BRING_BACK_FIRST}");
            say!("{FORCE_HINT}");
            return false;
        }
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
            Err(left) => {
                for NotDeleted { path, error } in left {
                    complete &= remove_later(&path, &error, keep);
                }
            }
        }
    }
    complete
}

/// Deletes `path` once whatever holds it open lets go, when that's why it couldn't be deleted
/// now. The settings, and a folder that leads to them, are never handed over, since that
/// deletes them whole. False when it's still there.
fn remove_later(path: &Path, error: &std::io::Error, keep: Option<&Path>) -> bool {
    let later = if folders::holds_kept(path, keep) {
        None
    } else {
        system::remove_once_released(path, error)
    };
    match later {
        Some(removal) => report(removal),
        None => {
            say!("{}", not_deleted(path, error));
            false
        }
    }
}

/// Says how removing one thing went. False when it's still there.
fn report(removal: Removal) -> bool {
    match removal {
        Removal::Removed(message) | Removal::LeftToTidy(message) => say!("{message}"),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_program_stays_while_anything_else_is_left_unless_forced() {
        assert!(removes_program(true, false));
        assert!(!removes_program(false, false));
        assert!(removes_program(false, true));
    }

    #[test]
    fn something_left_to_tidy_by_hand_doesnt_count_as_left_behind() {
        assert!(report(Removal::LeftToTidy("Remove it by hand.".to_owned())));
        assert!(report(Removal::Removed("Removed.".to_owned())));
        assert!(report(Removal::Nothing));
        assert!(!report(Removal::Failed("Still there.".to_owned())));
    }
}
