//! How the running copy of Snappy was installed on Linux, and removing it that way: its .deb
//! or .rpm package, through the system's package manager, or a copy of the tarball's files,
//! one by one.

use std::ffi::OsStr;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use snappy_platform::uninstall::{InstalledProgram, Removal};

use crate::admin::run_as_admin;
use crate::messages;

/// The packages' name, which `snappy` is taken by in several distributions.
pub const PACKAGE: &str = "snappy-app";
/// Where the packages put Snappy; a package manager owns what's there.
const PACKAGE_PREFIX: &str = "/usr";
/// What the tarball holds under its `usr/`, as `tools/release/linux.sh` lays it out. A copy
/// is removed file by file, so nothing else in its folder goes.
pub const TARBALL_FILES: [&str; 6] = [
    "bin/snappy",
    "bin/snappy-app",
    "share/applications/io.github.farhadzaidi.Snappy.desktop",
    "share/icons/hicolor/scalable/apps/io.github.farhadzaidi.Snappy.svg",
    "share/icons/hicolor/256x256/apps/io.github.farhadzaidi.Snappy.png",
    "share/licenses/snappy-app/LICENSE.md",
];
/// The folder only the tarball's license is in.
const LICENSE_FOLDER: &str = "share/licenses/snappy-app";

/// Runs its arguments as a command, as root.
const RUN_ARGUMENTS: &str = r#"exec "$@""#;
/// As root, deletes the files after `$1`, then the folder `$1`, which stays when it holds
/// anything else. Fails when any file is still there.
const REMOVE_FILES: &str =
    r#"folder=$1; shift; rm -f -- "$@"; status=$?; rmdir -- "$folder" 2>/dev/null; exit $status"#;

pub struct Installation {
    kind: Kind,
}

enum Kind {
    Deb,
    Rpm,
    /// The tarball's files under `prefix`, such as `~/.local` or `/usr/local`.
    Copy {
        prefix: PathBuf,
        needs_admin: bool,
    },
}

/// How the running copy was installed, when it's one Snappy can remove.
pub fn find() -> Option<Installation> {
    let executable = std::env::current_exe().ok()?.canonicalize().ok()?;
    let prefix = executable
        .parent()
        .filter(|folder| folder.file_name().is_some_and(|name| name == "bin"))?
        .parent()?
        .to_path_buf();
    let kind = if prefix == Path::new(PACKAGE_PREFIX) {
        if deb_installed() {
            Kind::Deb
        } else if rpm_installed() {
            Kind::Rpm
        } else {
            return None;
        }
    } else if prefix.join(TARBALL_FILES[1]).is_file() {
        Kind::Copy {
            needs_admin: !writable(&prefix.join("bin")),
            prefix,
        }
    } else {
        return None;
    };
    Some(Installation { kind })
}

/// Whether this process runs as root, whose home isn't the person's.
pub fn runs_as_root() -> bool {
    std::fs::metadata("/proc/self").is_ok_and(|process| process.uid() == 0)
}

impl InstalledProgram for Installation {
    fn origin(&self) -> String {
        match &self.kind {
            Kind::Deb => messages::INSTALLED_FROM_DEB.to_owned(),
            Kind::Rpm => messages::INSTALLED_FROM_RPM.to_owned(),
            Kind::Copy { prefix, .. } => messages::copied_to(prefix),
        }
    }

    fn needs_admin(&self) -> bool {
        match &self.kind {
            Kind::Deb | Kind::Rpm => true,
            Kind::Copy { needs_admin, .. } => *needs_admin,
        }
    }

    fn remove(&self) -> Removal {
        match &self.kind {
            Kind::Deb | Kind::Rpm => {
                let removal = self.package_removal();
                let arguments: Vec<&OsStr> = removal.iter().map(OsStr::new).collect();
                if run_as_admin(RUN_ARGUMENTS, &arguments) {
                    Removal::Removed(messages::PACKAGE_REMOVED.to_owned())
                } else {
                    Removal::Failed(messages::package_not_removed(PACKAGE))
                }
            }
            Kind::Copy { prefix, needs_admin } => {
                if remove_copy(prefix, *needs_admin) {
                    Removal::Removed(messages::copy_removed(prefix))
                } else {
                    Removal::Failed(messages::copy_not_removed(prefix))
                }
            }
        }
    }
}

impl Installation {
    /// The package manager's command that removes the package, to run as root.
    fn package_removal(&self) -> Vec<&'static str> {
        match self.kind {
            Kind::Deb if on_path("apt-get") => vec!["apt-get", "remove", "-y", PACKAGE],
            Kind::Deb => vec!["dpkg", "--remove", PACKAGE],
            _ if on_path("dnf") => vec!["dnf", "remove", "-y", PACKAGE],
            _ if on_path("zypper") => vec!["zypper", "--non-interactive", "remove", PACKAGE],
            _ => vec!["rpm", "-e", PACKAGE],
        }
    }
}

fn remove_copy(prefix: &Path, needs_admin: bool) -> bool {
    let files: Vec<PathBuf> = TARBALL_FILES
        .iter()
        .map(|file| prefix.join(file))
        .filter(|file| file.exists())
        .collect();
    let licenses = prefix.join(LICENSE_FOLDER);
    if needs_admin {
        let arguments: Vec<&OsStr> = std::iter::once(licenses.as_os_str())
            .chain(files.iter().map(|file| file.as_os_str()))
            .collect();
        return run_as_admin(REMOVE_FILES, &arguments);
    }
    let mut removed = true;
    for file in &files {
        removed &= std::fs::remove_file(file).is_ok();
    }
    // Left in place when it holds anything else.
    let _ = std::fs::remove_dir(&licenses);
    removed
}

fn deb_installed() -> bool {
    Command::new("dpkg-query")
        .args(["-W", "-f=${Status}", PACKAGE])
        .stderr(Stdio::null())
        .output()
        .is_ok_and(|output| output.stdout == b"install ok installed")
}

fn rpm_installed() -> bool {
    succeeded(
        Command::new("rpm")
            .args(["-q", PACKAGE])
            .stdout(Stdio::null())
            .stderr(Stdio::null()),
    )
}

pub(crate) fn on_path(program: &str) -> bool {
    std::env::var_os("PATH")
        .is_some_and(|path| std::env::split_paths(&path).any(|folder| folder.join(program).is_file()))
}

/// The person owns `folder` and may write in it. Root never gets here.
fn writable(folder: &Path) -> bool {
    let Ok(user) = std::fs::metadata("/proc/self").map(|process| process.uid()) else {
        return false;
    };
    std::fs::metadata(folder)
        .is_ok_and(|metadata| metadata.uid() == user && metadata.permissions().mode() & 0o200 != 0)
}

fn succeeded(command: &mut Command) -> bool {
    command.status().is_ok_and(|status| status.success())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repository_file(path: &str) -> String {
        std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").join(path)).unwrap()
    }

    #[test]
    fn a_copy_is_exactly_what_the_tarball_holds() {
        let staging = repository_file("tools/release/linux.sh");
        let mut staged: Vec<&str> = staging
            .lines()
            .filter_map(|line| line.split("\"$tree/usr/").nth(1)?.split('"').next())
            .collect();
        staged.sort_unstable();
        let mut files = TARBALL_FILES.to_vec();
        files.sort_unstable();
        assert_eq!(files, staged);
        assert!(TARBALL_FILES.iter().any(|file| file.starts_with(LICENSE_FOLDER)));
    }

    #[test]
    fn the_packages_are_named_as_they_are_built() {
        assert!(repository_file("packaging/linux/control").starts_with(&format!("Package: {PACKAGE}\n")));
        assert!(
            repository_file("packaging/linux/snappy-app.spec")
                .lines()
                .any(|line| line.split_whitespace().eq(["Name:", PACKAGE]))
        );
    }
}
