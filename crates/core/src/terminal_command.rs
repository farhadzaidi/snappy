//! The `snappy` command in a terminal on macOS, a link in a folder on every terminal's `PATH`
//! to the program inside Snappy's app: which files in that place are Snappy's links, to
//! replace or remove, and which belong to something else and stay, and whether Snappy's
//! settings offer to add it.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Where the .pkg installer links the command, a folder every macOS terminal has on its
/// `PATH`.
pub const COMMAND_LINK: &str = "/usr/local/bin/snappy";
/// Where Homebrew on Apple silicon links the cask's command, which terminals find through
/// Homebrew's own setup.
pub const HOMEBREW_LINK: &str = "/opt/homebrew/bin/snappy";
/// The program's name, inside the app's `Contents/MacOS`, and the command's.
pub const PROGRAM: &str = "snappy";

/// What's where the command goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommandFile {
    Missing,
    /// A symbolic link to `target`, resolved against the link's folder when relative.
    Link {
        target: PathBuf,
        target_exists: bool,
    },
    /// A file, folder, or anything else that isn't a symbolic link.
    Other,
}

impl CommandFile {
    /// Whether it's a link to Snappy's program in some app, so Snappy may replace it.
    pub fn is_snappy_link(&self) -> bool {
        matches!(self, CommandFile::Link { target, .. } if is_snappy_program(target))
    }
}

/// How the command stands for the running copy, as Snappy's settings show it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TerminalCommand {
    /// Not offered: on Windows and Linux, whose installers and packages put the command on the
    /// `PATH`, for a program that isn't inside an app, such as a development build, and for a
    /// copy running from a place that goes away, such as a mounted disk image.
    Unavailable,
    /// No link runs this copy; the settings offer to add one.
    Missing,
    /// Being added, which may wait on the administrator's password.
    Adding,
    /// A link runs this copy.
    Ready,
}

/// How the command stands for `program`, the running copy's, given what's at each place a
/// terminal finds it: ready when any of them links to it.
pub fn status(program: &Path, files: &[CommandFile]) -> TerminalCommand {
    let runs_program =
        |file: &CommandFile| matches!(file, CommandFile::Link { target, .. } if target == program);
    if !is_snappy_program(program) || is_temporary_place(program) {
        TerminalCommand::Unavailable
    } else if files.iter().any(runs_program) {
        TerminalCommand::Ready
    } else {
        TerminalCommand::Missing
    }
}

/// Whether Snappy may put its link where `file` is: nothing's there, or a link of Snappy's,
/// such as one to a copy that's gone. Anything else belongs to someone else.
pub fn may_add_over(file: &CommandFile) -> bool {
    matches!(file, CommandFile::Missing) || file.is_snappy_link()
}

/// Whether `path` is the program inside an app, `<app>.app/Contents/MacOS/snappy`.
pub fn is_snappy_program(path: &Path) -> bool {
    let named = |path: Option<&Path>, name: &str| path.and_then(Path::file_name).is_some_and(|n| n == name);
    let macos = path.parent();
    let contents = macos.and_then(Path::parent);
    let bundle = contents.and_then(Path::parent);
    path.file_name().is_some_and(|name| name == PROGRAM)
        && named(macos, "MacOS")
        && named(contents, "Contents")
        && bundle
            .and_then(Path::extension)
            .is_some_and(|extension| extension == "app")
}

/// Whether `path` is somewhere that goes away, where a link to it would soon break: a disk
/// image or other volume under `/Volumes`, or the temporary copy macOS runs a downloaded app
/// from until it's moved to Applications (App Translocation).
pub fn is_temporary_place(path: &Path) -> bool {
    path.starts_with("/Volumes")
        || path
            .components()
            .any(|component| component.as_os_str() == "AppTranslocation")
}

/// Whether removing the app `bundle` removes the command too: only a link to Snappy's
/// program in that app, or in an app that's gone. A link to another copy that's still
/// there, and anything that isn't Snappy's, stays.
pub fn removes_with(file: &CommandFile, bundle: &Path) -> bool {
    match file {
        CommandFile::Link {
            target,
            target_exists,
        } => is_snappy_program(target) && (target.starts_with(bundle) || !target_exists),
        CommandFile::Missing | CommandFile::Other => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const APP: &str = "/Applications/Snappy.app";
    const PROGRAM_IN_APP: &str = "/Applications/Snappy.app/Contents/MacOS/snappy";

    fn link(target: &str, target_exists: bool) -> CommandFile {
        CommandFile::Link {
            target: PathBuf::from(target),
            target_exists,
        }
    }

    #[test]
    fn only_the_program_inside_an_app_is_snappys() {
        assert!(is_snappy_program(Path::new(PROGRAM_IN_APP)));
        assert!(is_snappy_program(Path::new(
            "/Users/me/Downloads/Snappy 2.app/Contents/MacOS/snappy"
        )));
        assert!(!is_snappy_program(Path::new(
            "/Applications/Snappy.app/Contents/MacOS/snappy-app"
        )));
        assert!(!is_snappy_program(Path::new("/opt/homebrew/bin/snappy")));
        assert!(!is_snappy_program(Path::new("/opt/Snappy/Contents/MacOS/snappy")));
        assert!(!is_snappy_program(Path::new("snappy")));
    }

    #[test]
    fn a_copy_in_a_place_that_goes_away_isnt_offered_the_command() {
        let translocated =
            "/private/var/folders/xy/abc/T/AppTranslocation/99D2B109/d/Snappy.app/Contents/MacOS/snappy";
        let disk_image = "/Volumes/Snappy/Snappy.app/Contents/MacOS/snappy";
        for program in [translocated, disk_image] {
            assert!(is_temporary_place(Path::new(program)));
            assert_eq!(
                status(Path::new(program), &[CommandFile::Missing]),
                TerminalCommand::Unavailable
            );
        }
        assert!(!is_temporary_place(Path::new(PROGRAM_IN_APP)));
        assert!(!is_temporary_place(Path::new(
            "/Users/me/Applications/Snappy.app/Contents/MacOS/snappy"
        )));
    }

    #[test]
    fn removing_an_app_removes_only_a_link_to_it_or_to_an_app_thats_gone() {
        let app = Path::new(APP);
        assert!(removes_with(&link(PROGRAM_IN_APP, true), app));
        assert!(removes_with(
            &link("/Users/me/Downloads/Snappy.app/Contents/MacOS/snappy", false),
            app
        ));
        assert!(
            !removes_with(
                &link("/Users/me/Applications/Snappy.app/Contents/MacOS/snappy", true),
                app
            ),
            "another copy that's still there keeps its command"
        );
        assert!(!removes_with(
            &link("/usr/local/Cellar/snappy/1.0/bin/snappy", false),
            app
        ));
        assert!(!removes_with(&CommandFile::Other, app));
        assert!(!removes_with(&CommandFile::Missing, app));
    }

    #[test]
    fn the_command_is_ready_only_when_a_link_runs_this_copy() {
        let program = Path::new(PROGRAM_IN_APP);
        assert_eq!(
            status(program, &[link(PROGRAM_IN_APP, true)]),
            TerminalCommand::Ready
        );
        assert_eq!(
            status(program, &[CommandFile::Missing, link(PROGRAM_IN_APP, true)]),
            TerminalCommand::Ready,
            "Homebrew's link counts too"
        );
        let elsewhere = "/Users/me/Downloads/Snappy.app/Contents/MacOS/snappy";
        assert_eq!(
            status(program, &[link(elsewhere, true)]),
            TerminalCommand::Missing
        );
        assert_eq!(status(program, &[CommandFile::Other]), TerminalCommand::Missing);
        assert_eq!(status(program, &[CommandFile::Missing]), TerminalCommand::Missing);
        assert_eq!(
            status(
                Path::new("/Users/me/snappy/target/debug/snappy"),
                &[CommandFile::Missing]
            ),
            TerminalCommand::Unavailable,
            "a development build isn't offered the command"
        );
    }

    #[test]
    fn snappy_adds_its_link_only_over_nothing_or_a_link_of_its_own() {
        assert!(may_add_over(&CommandFile::Missing));
        assert!(may_add_over(&link(PROGRAM_IN_APP, true)));
        assert!(may_add_over(&link(
            "/Users/me/Downloads/Snappy.app/Contents/MacOS/snappy",
            false
        )));
        assert!(!may_add_over(&CommandFile::Other), "a file of someone else's");
        assert!(
            !may_add_over(&link("/opt/tools/snappy", true)),
            "a link of someone else's"
        );
    }

    #[test]
    fn the_app_reads_each_state_by_its_name() {
        let names: Vec<String> = [
            TerminalCommand::Unavailable,
            TerminalCommand::Missing,
            TerminalCommand::Adding,
            TerminalCommand::Ready,
        ]
        .iter()
        .map(|state| serde_json::to_string(state).unwrap())
        .collect();
        assert_eq!(
            names,
            [r#""unavailable""#, r#""missing""#, r#""adding""#, r#""ready""#]
        );
        let protocol = repository_file("apps/app/ui/src/bridge/protocol.ts");
        assert!(protocol.contains(&format!("export type TerminalCommand = {};", names.join(" | "))));
    }

    #[test]
    fn only_a_link_to_snappys_program_is_snappys_to_replace() {
        assert!(link(PROGRAM_IN_APP, false).is_snappy_link());
        assert!(!link("/opt/tools/snappy", true).is_snappy_link());
        assert!(!CommandFile::Other.is_snappy_link());
        assert!(!CommandFile::Missing.is_snappy_link());
    }

    fn repository_file(path: &str) -> String {
        std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").join(path)).unwrap()
    }

    #[test]
    fn the_installer_and_the_cask_link_the_command_where_it_is_looked_for() {
        let postinstall = repository_file("packaging/macos/installer/scripts/postinstall");
        assert!(postinstall.contains(&format!("\ncommand_link={COMMAND_LINK}\n")));
        let cask = repository_file("packaging/homebrew/snappy.rb.template");
        assert!(cask.contains(&format!(
            "binary \"#{{appdir}}/Snappy.app/Contents/MacOS/{PROGRAM}\""
        )));
    }
}
