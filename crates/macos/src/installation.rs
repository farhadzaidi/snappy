//! How the running copy of Snappy was installed on macOS, and removing it that way: with
//! Homebrew, with the .pkg installer, or by dragging it from the disk image. Removing it also
//! takes Snappy off the Accessibility list, which outlives the app.

use std::ffi::CString;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use snappy_platform::uninstall::{InstalledProgram, Removal};

use crate::instance::DAEMON_BUNDLE_ID;
use crate::messages;

/// Homebrew's name for Snappy's cask.
pub const CASK: &str = "snappy";
/// The receipt the .pkg installer leaves, as `tools/release/macos.sh` names it.
pub const RECEIPT: &str = "io.github.farhadzaidi.Snappy.pkg";
/// Where Homebrew lives on Apple silicon and on Intel, when it isn't on the `PATH`.
const HOMEBREW_PREFIXES: [&str; 2] = ["/opt/homebrew", "/usr/local"];

pub struct Installation {
    bundle: PathBuf,
    kind: Kind,
}

enum Kind {
    Homebrew {
        brew: PathBuf,
    },
    /// The .pkg installer, which leaves the app owned by root and a receipt.
    Installer,
    /// Dragged from the disk image; deleting it needs sudo only where the person can't.
    Copy {
        needs_admin: bool,
    },
}

/// How the running copy was installed, when it runs from inside an app.
pub fn find() -> Option<Installation> {
    let executable = std::env::current_exe().ok()?.canonicalize().ok()?;
    let bundle = bundle_of(&executable)?;
    let kind = if let Some(brew) = homebrew().filter(|_| in_applications(&bundle)) {
        Kind::Homebrew { brew }
    } else if has_receipt() {
        Kind::Installer
    } else {
        Kind::Copy {
            needs_admin: !can_delete(&bundle),
        }
    };
    Some(Installation { bundle, kind })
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
        match self.kind {
            Kind::Homebrew { .. } => false,
            Kind::Installer => true,
            Kind::Copy { needs_admin } => needs_admin,
        }
    }

    fn remove(&self) -> Removal {
        // macOS finds the entry by the app's bundle, so this goes before the app does.
        let accessibility_reset = succeeded(
            Command::new("/usr/bin/tccutil")
                .args(["reset", "Accessibility", DAEMON_BUNDLE_ID])
                .stdout(Stdio::null())
                .stderr(Stdio::null()),
        );
        let mut removal = match &self.kind {
            Kind::Homebrew { brew } => {
                if succeeded(Command::new(brew).args(["uninstall", "--cask", CASK])) {
                    Removal::Removed(messages::REMOVED_WITH_HOMEBREW.to_owned())
                } else {
                    Removal::Failed(messages::HOMEBREW_FAILED.to_owned())
                }
            }
            Kind::Installer => {
                if sudo(&["rm", "-rf", "--"], &self.bundle)
                    && succeeded(
                        Command::new("sudo")
                            .args(["pkgutil", "--forget", RECEIPT])
                            .stdout(Stdio::null()),
                    )
                {
                    Removal::Removed(messages::deleted_with_receipt(&self.bundle))
                } else {
                    Removal::Failed(messages::not_deleted(&self.bundle))
                }
            }
            Kind::Copy { needs_admin } => {
                let deleted = if *needs_admin {
                    sudo(&["rm", "-rf", "--"], &self.bundle)
                } else {
                    std::fs::remove_dir_all(&self.bundle).is_ok()
                };
                if deleted {
                    Removal::Removed(messages::deleted(&self.bundle))
                } else {
                    Removal::Failed(messages::not_deleted(&self.bundle))
                }
            }
        };
        if !accessibility_reset && let Removal::Removed(message) = &mut removal {
            message.push(' ');
            message.push_str(messages::ACCESSIBILITY_STILL_LISTED);
        }
        removal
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

fn has_receipt() -> bool {
    succeeded(
        Command::new("/usr/sbin/pkgutil")
            .args(["--pkg-info", RECEIPT])
            .stdout(Stdio::null())
            .stderr(Stdio::null()),
    )
}

/// The person owns the app and may change the folder it's in.
fn can_delete(bundle: &Path) -> bool {
    // SAFETY: no preconditions.
    let user = unsafe { libc::geteuid() };
    let owned = std::fs::metadata(bundle).is_ok_and(|metadata| metadata.uid() == user);
    let writable = bundle
        .parent()
        .and_then(|folder| CString::new(folder.as_os_str().as_bytes()).ok())
        // SAFETY: the path is a valid C string for the duration of the call.
        .is_some_and(|folder| unsafe { libc::access(folder.as_ptr(), libc::W_OK) } == 0);
    owned && writable
}

/// Runs `command` on `path` with sudo, which asks for the password in the terminal.
fn sudo(command: &[&str], path: &Path) -> bool {
    succeeded(Command::new("sudo").args(command).arg(path))
}

fn succeeded(command: &mut Command) -> bool {
    command.status().is_ok_and(|status| status.success())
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
        let build = repository_file("tools/release/macos.sh");
        assert!(build.contains(&format!("\npackage_id={RECEIPT}\n")));
        assert!(build.contains(r#"--identifier "$package_id""#));
    }
}
