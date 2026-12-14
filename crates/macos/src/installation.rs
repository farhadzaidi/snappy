//! How the running copy of Snappy was installed on macOS, and removing it that way: with
//! Homebrew, with the .pkg installer, or by dragging it from the disk image. The `snappy`
//! command's link in /usr/local/bin, which the .pkg installer or Snappy's settings made, goes
//! with the app it runs.

use std::ffi::OsStr;
use std::io::Write;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use snappy_core::terminal_command::{COMMAND_LINK, removes_with};
use snappy_platform::uninstall::{InstalledProgram, Removal};

use crate::admin::run_as_admin;
use crate::messages;
use crate::terminal_command::{command_file, writable};

/// Homebrew's name for Snappy's cask.
pub const CASK: &str = "snappy";
/// The receipt the .pkg installer leaves, named by the pkg identifier in the release workflow.
pub const RECEIPT: &str = "io.github.farhadzaidi.Snappy.pkg";
/// The app the .pkg installer puts in its install location, as its component list names it.
const PKG_BUNDLE: &str = "Snappy.app";
/// The lines of `pkgutil --pkg-info` that say where a package installed to.
const RECEIPT_VOLUME: &str = "volume: ";
const RECEIPT_LOCATION: &str = "location: ";
/// Deletes the links after the app, `$1`, that are still links, as root. A link to the app
/// goes with it behind one password.
const REMOVE: &str =
    r#"rm -rf -- "$1" && shift && for link do [ ! -L "$link" ] || rm -f -- "$link" || exit 1; done"#;
/// Deletes the app, `$1`, forgets the receipt, `$2`, and deletes the links after them, as
/// root, behind one password.
const REMOVE_WITH_RECEIPT: &str = r#"rm -rf -- "$1" && pkgutil --forget "$2" >/dev/null && shift 2 && for link do [ ! -L "$link" ] || rm -f -- "$link" || exit 1; done"#;
/// Deletes the link `$1` when it's still a link, as root.
const REMOVE_LINK: &str = r#"[ ! -L "$1" ] || rm -f -- "$1""#;
/// Where Homebrew lives on Apple silicon and on Intel, when it isn't on the `PATH`.
const HOMEBREW_PREFIXES: [&str; 2] = ["/opt/homebrew", "/usr/local"];

pub struct Installation {
    bundle: PathBuf,
    kind: Kind,
    /// The command's link, when it runs this app's program or one that's gone, and goes with
    /// the app.
    command: Option<CommandLink>,
}

enum Kind {
    Homebrew {
        brew: PathBuf,
    },
    /// The .pkg installer, which leaves the app owned by root and a receipt.
    Installer,
    /// Dragged from the disk image; deleting it needs an administrator only where the person
    /// can't.
    Copy {
        needs_admin: bool,
    },
}

struct CommandLink {
    path: PathBuf,
    /// Its folder isn't the person's to change, as /usr/local/bin usually isn't.
    needs_admin: bool,
}

/// How the running copy was installed, when it runs from inside an app.
pub fn find() -> Option<Installation> {
    let executable = std::env::current_exe().ok()?.canonicalize().ok()?;
    let bundle = bundle_of(&executable)?;
    let kind = if let Some(brew) = homebrew().filter(|_| in_applications(&bundle)) {
        Kind::Homebrew { brew }
    } else if pkg_receipt().is_some_and(|receipt| installed_by_pkg(&bundle, &receipt)) {
        Kind::Installer
    } else {
        Kind::Copy {
            needs_admin: !can_delete(&bundle),
        }
    };
    let path = PathBuf::from(COMMAND_LINK);
    let command = removes_with(&command_file(&path), &bundle).then(|| CommandLink {
        needs_admin: !path.parent().is_some_and(writable),
        path,
    });
    Some(Installation {
        bundle,
        kind,
        command,
    })
}

/// Whether this process runs as root, whose home isn't the person's.
pub fn runs_as_root() -> bool {
    // SAFETY: no preconditions.
    unsafe { libc::geteuid() == 0 }
}

impl InstalledProgram for Installation {
    fn origin(&self) -> String {
        match self.kind {
            Kind::Homebrew { .. } => messages::INSTALLED_WITH_HOMEBREW.to_owned(),
            Kind::Installer => messages::installed_with_pkg(&self.bundle),
            Kind::Copy { .. } => messages::copied_to(&self.bundle),
        }
    }

    fn needs_admin(&self) -> bool {
        self.app_needs_admin() || self.command.as_ref().is_some_and(|command| command.needs_admin)
    }

    /// The app, then the command's link. When both need an administrator, one password
    /// removes both.
    fn remove(&self) -> Vec<Removal> {
        let link_with_app = self
            .command
            .as_ref()
            .filter(|command| command.needs_admin && self.app_needs_admin());
        let links: Vec<&OsStr> = link_with_app
            .map(|command| command.path.as_os_str())
            .into_iter()
            .collect();
        let app = self.remove_app(&links);
        let app_removed = matches!(app, Removal::Removed(_));
        let mut removals = vec![app];
        if app_removed && let Some(command) = &self.command {
            removals.push(if link_with_app.is_some() {
                Removal::Removed(messages::command_removed(&command.path))
            } else {
                self.remove_command(command)
            });
        }
        removals
    }
}

impl Installation {
    fn app_needs_admin(&self) -> bool {
        match self.kind {
            Kind::Homebrew { .. } => false,
            Kind::Installer => true,
            Kind::Copy { needs_admin } => needs_admin,
        }
    }

    /// Removes the app, and `links` with it when they need the same password.
    fn remove_app(&self, links: &[&OsStr]) -> Removal {
        match &self.kind {
            Kind::Homebrew { brew } => {
                let removal = Command::new(brew).args(["uninstall", "--cask", CASK]).output();
                if repeated(removal, &mut std::io::stdout(), &mut std::io::stderr()) {
                    Removal::Removed(messages::REMOVED_WITH_HOMEBREW.to_owned())
                } else {
                    Removal::Failed(messages::HOMEBREW_FAILED.to_owned())
                }
            }
            Kind::Installer => {
                let arguments = [self.bundle.as_os_str(), OsStr::new(RECEIPT)];
                if run_as_admin(REMOVE_WITH_RECEIPT, &[&arguments, links].concat()) {
                    Removal::Removed(messages::deleted_with_receipt(&self.bundle))
                } else {
                    Removal::Failed(messages::not_deleted(&self.bundle))
                }
            }
            Kind::Copy { needs_admin } => {
                let deleted = if *needs_admin {
                    run_as_admin(REMOVE, &[&[self.bundle.as_os_str()], links].concat())
                } else {
                    std::fs::remove_dir_all(&self.bundle).is_ok()
                };
                if deleted {
                    Removal::Removed(messages::deleted(&self.bundle))
                } else {
                    Removal::Failed(messages::not_deleted(&self.bundle))
                }
            }
        }
    }

    /// Removes the command's link once the app is gone, unless that took it already, as
    /// Homebrew does with the link it made.
    fn remove_command(&self, command: &CommandLink) -> Removal {
        if !removes_with(&command_file(&command.path), &self.bundle) {
            return Removal::Nothing;
        }
        let removed = if command.needs_admin {
            run_as_admin(REMOVE_LINK, &[command.path.as_os_str()])
        } else {
            std::fs::remove_file(&command.path).is_ok()
        };
        if removed {
            Removal::Removed(messages::command_removed(&command.path))
        } else {
            Removal::Failed(messages::command_not_removed(&command.path))
        }
    }
}

/// The app whose program `executable` is: `<app>.app/Contents/MacOS/<program>`.
fn bundle_of(executable: &Path) -> Option<PathBuf> {
    let macos = executable
        .parent()
        .filter(|folder| folder.file_name().is_some_and(|name| name == "MacOS"))?;
    let contents = macos
        .parent()
        .filter(|folder| folder.file_name().is_some_and(|name| name == "Contents"))?;
    let bundle = contents.parent()?;
    (bundle.extension()? == "app").then(|| bundle.to_path_buf())
}

/// Homebrew's `brew`, when it has Snappy's cask installed: the one on the `PATH`, or else
/// in either usual place.
fn homebrew() -> Option<PathBuf> {
    let on_path = std::env::var_os("PATH")
        .into_iter()
        .flat_map(|path| std::env::split_paths(&path).collect::<Vec<_>>())
        .map(|folder| folder.join("brew"));
    let usual = HOMEBREW_PREFIXES
        .iter()
        .map(|prefix| Path::new(prefix).join("bin/brew"));
    on_path.chain(usual).find(|brew| {
        brew.is_file()
            && brew
                .parent()
                .and_then(Path::parent)
                .is_some_and(|prefix| prefix.join("Caskroom").join(CASK).is_dir())
    })
}

/// Homebrew installs apps into either Applications folder.
fn in_applications(bundle: &Path) -> bool {
    let home = std::env::var_os("HOME").map(|home| PathBuf::from(home).join("Applications"));
    bundle
        .parent()
        .is_some_and(|folder| folder == Path::new("/Applications") || Some(folder) == home.as_deref())
}

/// What `pkgutil --pkg-info` says of the .pkg installer's receipt, when there is one.
fn pkg_receipt() -> Option<String> {
    let output = Command::new("/usr/sbin/pkgutil")
        .args(["--pkg-info", RECEIPT])
        .stderr(Stdio::null())
        .output()
        .ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

/// Whether `bundle` is the app the receipt, as `pkgutil --pkg-info` describes it, installed:
/// a copy run from elsewhere, such as Downloads, is a copy, even with the installer's app in
/// place too.
fn installed_by_pkg(bundle: &Path, receipt: &str) -> bool {
    let field = |name: &str| receipt.lines().find_map(|line| line.strip_prefix(name));
    let (Some(volume), Some(location)) = (field(RECEIPT_VOLUME), field(RECEIPT_LOCATION)) else {
        return false;
    };
    let installed = Path::new(volume.trim())
        .join(location.trim().trim_start_matches('/'))
        .join(PKG_BUNDLE);
    bundle == installed
}

/// The person owns the app and may change the folder it's in.
fn can_delete(bundle: &Path) -> bool {
    // SAFETY: no preconditions.
    let user = unsafe { libc::geteuid() };
    let owned = std::fs::metadata(bundle).is_ok_and(|metadata| metadata.uid() == user);
    owned && bundle.parent().is_some_and(writable)
}

/// Whether the program `output` came from succeeded, with what it said repeated to `out` and
/// `errors`. Homebrew's own uninstall quits Snappy's window, which may hold the other end of
/// this program's output: written to directly, the next line would end Homebrew halfway.
/// Collected here, its output goes nowhere once no one reads it.
fn repeated(output: std::io::Result<Output>, out: &mut impl Write, errors: &mut impl Write) -> bool {
    let Ok(output) = output else {
        return false;
    };
    let _ = out.write_all(&output.stdout);
    let _ = errors.write_all(&output.stderr);
    output.status.success()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_program_inside_an_app_has_one() {
        assert_eq!(
            bundle_of(Path::new("/Applications/Snappy.app/Contents/MacOS/snappy")),
            Some(PathBuf::from("/Applications/Snappy.app"))
        );
        assert_eq!(
            bundle_of(Path::new("/Users/me/snappy/target/release/snappy")),
            None
        );
        assert_eq!(bundle_of(Path::new("/opt/Snappy/Contents/MacOS/snappy")), None);
    }

    const RECEIPT_INFO: &str = "package-id: io.github.farhadzaidi.Snappy.pkg\nversion: 1.0.0\n\
        volume: /\nlocation: Applications\ninstall-time: 1765000000\n";

    #[test]
    fn only_the_app_the_installer_put_in_place_counts_as_installed_by_it() {
        assert!(installed_by_pkg(
            Path::new("/Applications/Snappy.app"),
            RECEIPT_INFO
        ));
        assert!(
            !installed_by_pkg(Path::new("/Users/me/Downloads/Snappy.app"), RECEIPT_INFO),
            "a copy run from Downloads, with the installer's app still in place"
        );
        assert!(!installed_by_pkg(
            Path::new("/Applications/Snappy 2.app"),
            RECEIPT_INFO
        ));
        let elsewhere = RECEIPT_INFO.replace("volume: /", "volume: /Volumes/Other/");
        assert!(installed_by_pkg(
            Path::new("/Volumes/Other/Applications/Snappy.app"),
            &elsewhere
        ));
        assert!(!installed_by_pkg(
            Path::new("/Applications/Snappy.app"),
            &elsewhere
        ));
        assert!(!installed_by_pkg(
            Path::new("/Applications/Snappy.app"),
            "package-id: x\n"
        ));
    }

    /// A writer whose reader has gone, as Snappy's window's pipe once Homebrew quits it.
    struct Closed;

    impl Write for Closed {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            Err(std::io::ErrorKind::BrokenPipe.into())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Err(std::io::ErrorKind::BrokenPipe.into())
        }
    }

    #[test]
    fn homebrew_is_heard_out_and_repeated_even_with_no_one_reading() {
        let run = |script: &str| Command::new("/bin/sh").args(["-c", script]).output();
        let (mut out, mut errors) = (Vec::new(), Vec::new());
        assert!(repeated(
            run("echo Uninstalling; echo Warning >&2"),
            &mut out,
            &mut errors
        ));
        assert_eq!(
            (out.as_slice(), errors.as_slice()),
            (&b"Uninstalling\n"[..], &b"Warning\n"[..])
        );
        assert!(repeated(run("echo one; echo two"), &mut Closed, &mut Closed));
        assert!(!repeated(run("echo Error >&2; exit 1"), &mut Closed, &mut Closed));
    }

    #[test]
    fn homebrew_counts_only_in_an_applications_folder() {
        assert!(in_applications(Path::new("/Applications/Snappy.app")));
        assert!(!in_applications(Path::new("/Users/me/dist/Snappy.app")));
    }

    fn repository_file(path: &str) -> String {
        std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").join(path)).unwrap()
    }

    #[test]
    fn the_cask_and_the_receipt_are_named_as_they_are_built() {
        assert!(
            repository_file("packaging/homebrew/snappy.rb.template")
                .starts_with(&format!("cask \"{CASK}\" do"))
        );
        let workflow = repository_file(".github/workflows/release.yml");
        assert!(workflow.contains(&format!("\"identifier\": \"{RECEIPT}\"")));
        assert!(
            repository_file("packaging/macos/installer/component.plist").contains(&format!(
                "<key>RootRelativeBundlePath</key>\n\t\t<string>{PKG_BUNDLE}</string>"
            ))
        );
    }
}
