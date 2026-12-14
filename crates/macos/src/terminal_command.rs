//! The `snappy` command in a terminal: what's where its link goes, and adding the link to the
//! running app's program when Snappy's settings ask, for a copy no installer linked.

use std::ffi::{CString, OsStr};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use snappy_core::terminal_command::{
    COMMAND_LINK, CommandFile, HOMEBREW_LINK, TerminalCommand, is_snappy_program, is_temporary_place,
    may_add_over, status,
};
use snappy_platform::PlatformEvent;

use crate::admin::run_in_password_dialog;
use crate::events::emit;
use crate::{main_thread, messages};

/// Links `$2` to `$1` as root, making its folder first, unless something that isn't a link
/// has taken its place since Snappy looked.
const ADD_LINK: &str =
    r#"{ [ -L "$2" ] || [ ! -e "$2" ]; } && mkdir -p -- "${2%/*}" && ln -sfh -- "$1" "$2""#;

/// How the command stands for the running copy.
pub fn current() -> TerminalCommand {
    let Some(program) = running_program() else {
        return TerminalCommand::Unavailable;
    };
    let files = [COMMAND_LINK, HOMEBREW_LINK].map(|place| command_file(Path::new(place)));
    status(&program, &files)
}

/// Links the command to the running copy's program, on a thread of its own, since it may wait
/// on the password dialog, and reports `TerminalCommandAdded`. Refuses at once when something
/// that isn't Snappy's is in the link's place.
pub fn add() -> Result<(), String> {
    let program = running_program().ok_or(messages::COMMAND_NOT_ADDED)?;
    let link = PathBuf::from(COMMAND_LINK);
    if !may_add_over(&command_file(&link)) {
        return Err(messages::command_taken(&link));
    }
    std::thread::Builder::new()
        .name("terminal-command".into())
        .spawn(move || {
            let added = link_program(&program, &link);
            let message = if added {
                messages::COMMAND_ADDED
            } else {
                messages::COMMAND_NOT_ADDED
            };
            let event = PlatformEvent::TerminalCommandAdded {
                added,
                message: message.to_owned(),
            };
            main_thread::spawn(move |_| emit(event));
        })
        .map(|_| ())
        .map_err(|error| {
            eprintln!("snappy: can't start adding the terminal command: {error}");
            messages::COMMAND_NOT_ADDED.to_owned()
        })
}

/// Puts the link in place: itself where the person may change the folder, as with Homebrew on
/// Intel, and otherwise as root after the password dialog.
fn link_program(program: &Path, link: &Path) -> bool {
    if link.parent().is_some_and(writable) {
        let replaced = match std::fs::symlink_metadata(link) {
            Ok(metadata) if metadata.file_type().is_symlink() => std::fs::remove_file(link).is_ok(),
            Ok(_) => false,
            Err(_) => true,
        };
        return replaced && std::os::unix::fs::symlink(program, link).is_ok();
    }
    run_in_password_dialog(
        messages::COMMAND_PROMPT,
        ADD_LINK,
        &[program.as_os_str(), link.as_os_str()],
    )
}

/// The running program, when it's Snappy's inside an app somewhere that lasts, not a disk
/// image or the temporary copy macOS runs a downloaded app from.
fn running_program() -> Option<PathBuf> {
    let program = std::env::current_exe().ok()?.canonicalize().ok()?;
    (is_snappy_program(&program) && !is_temporary_place(&program)).then_some(program)
}

/// What's at `path`, without following a link there.
pub fn command_file(path: &Path) -> CommandFile {
    match std::fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() => match std::fs::read_link(path) {
            Ok(target) => {
                // A relative target is relative to the link's folder; joining keeps an absolute one.
                let target = match path.parent() {
                    Some(folder) => folder.join(target),
                    None => target,
                };
                CommandFile::Link {
                    // Through any links on the way, to compare with the running program.
                    target: target.canonicalize().unwrap_or(target),
                    target_exists: path.exists(),
                }
            }
            Err(_) => CommandFile::Other,
        },
        Ok(_) => CommandFile::Other,
        Err(_) => CommandFile::Missing,
    }
}

/// Whether the person may add and delete files in `folder`.
pub fn writable(folder: &Path) -> bool {
    CString::new(OsStr::as_bytes(folder.as_os_str()))
        // SAFETY: the path is a valid C string for the duration of the call.
        .is_ok_and(|folder| unsafe { libc::access(folder.as_ptr(), libc::W_OK) } == 0)
}
