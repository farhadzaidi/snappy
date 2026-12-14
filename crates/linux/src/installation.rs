//! How the running copy of Snappy was installed on Linux, and removing it that way: its .deb
//! or .rpm package, through the system's package manager, or a copy of the tarball's files,
//! one by one, with the line that put a copy in `~/.local` on the `PATH`.

use std::ffi::OsStr;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use snappy_platform::uninstall::{InstalledProgram, Removal};

use crate::admin::run_as_admin;
use crate::{messages, shell_path};

/// The packages' name, which `snappy` is taken by in several distributions.
pub const PACKAGE: &str = "snappy-app";
/// Where the packages put Snappy; a package manager owns what's there.
const PACKAGE_PREFIX: &str = "/usr";
/// What the tarball holds under its `usr/`, the .deb's files from `packaging/linux/nfpm.yaml`. A copy
/// is removed file by file, so nothing else in its folder goes.
pub const TARBALL_FILES: [&str; 9] = [
    "bin/snappy",
    "bin/snappy-app",
    "share/applications/io.github.farhadzaidi.Snappy.desktop",
    "share/metainfo/io.github.farhadzaidi.Snappy.metainfo.xml",
    "share/icons/hicolor/scalable/apps/io.github.farhadzaidi.Snappy.svg",
    "share/icons/hicolor/256x256/apps/io.github.farhadzaidi.Snappy.png",
    "share/licenses/snappy-app/LICENSE",
    "share/licenses/snappy-app/NOTICE",
    "share/licenses/snappy-app/THIRD-PARTY-NOTICES.md",
];
/// The folder only the tarball's license, its additional terms, and the notices are in.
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

    /// The program, then, for a copy in `~/.local` once it's gone, the line `install.sh` added
    /// to put `~/.local/bin` on the `PATH`.
    fn remove(&self) -> Vec<Removal> {
        let program = self.remove_program();
        let removed = matches!(program, Removal::Removed(_));
        let mut removals = vec![program];
        if removed
            && let Kind::Copy { prefix, .. } = &self.kind
            && shell_path::is_home_prefix(prefix)
        {
            removals.extend(shell_path::remove_lines());
        }
        removals
    }
}

impl Installation {
    fn remove_program(&self) -> Removal {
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
        let config = repository_file("packaging/linux/nfpm.yaml");
        // The packaged files' destinations; the .deb and the .rpm each carry the license files.
        let mut packaged: Vec<&str> = config
            .lines()
            .filter_map(|line| line.trim_start().strip_prefix("dst: /usr/"))
            .collect();
        packaged.sort_unstable();
        packaged.dedup();
        let mut files = TARBALL_FILES.to_vec();
        files.sort_unstable();
        assert_eq!(files, packaged);
        assert!(TARBALL_FILES.iter().any(|file| file.starts_with(LICENSE_FOLDER)));
    }

    #[test]
    fn the_packages_are_named_as_they_are_built() {
        let config = repository_file("packaging/linux/nfpm.yaml");
        assert!(config.lines().any(|line| line == format!("name: {PACKAGE}")));
    }
}
