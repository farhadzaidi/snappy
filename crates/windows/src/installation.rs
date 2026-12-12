//! How the running copy of Snappy was installed on Windows, and removing it that way: the
//! setup program's uninstaller, Windows Installer for the .msi, or deleting a copy in the
//! usual folder. Both installers list Snappy under Settings > Apps, and handing over to them
//! takes it off that list.
//!
//! A running program can't delete itself, so the removal starts once `snappy uninstall`
//! has exited: a hidden PowerShell waits for this process, then runs it.

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use snappy_platform::uninstall::{InstalledProgram, Removal};
use windows::Win32::Foundation::{ERROR_SUCCESS, FILETIME};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, RRF_RT_REG_SZ, RegCloseKey, RegEnumKeyExW,
    RegGetValueW, RegOpenKeyExW,
};
use windows::Win32::System::Threading::CREATE_NO_WINDOW;
use windows::core::{PCWSTR, PWSTR};

use crate::messages;
use crate::wide::{from_wide, wide};

/// Where Settings > Apps finds what to uninstall.
const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall";
/// What both installers name Snappy and its publisher in that list.
const DISPLAY_NAME: &str = "Snappy";
pub const PUBLISHER: &str = "Syed F Zaidi";
/// The setup program's uninstaller, beside the programs.
const UNINSTALLER: &str = "uninstall.exe";
/// Where both installers put Snappy, under `%LOCALAPPDATA%`.
const INSTALL_FOLDER: &str = r"Programs\Snappy";

pub struct Installation {
    folder: PathBuf,
    kind: Kind,
}

enum Kind {
    /// The -setup.exe's uninstaller.
    SetupProgram { uninstaller: PathBuf },
    /// The .msi, by its product code.
    WindowsInstaller { product_code: String },
    /// The programs copied into the usual folder by hand.
    Copy,
}

/// An entry under Settings > Apps that Snappy's installers wrote.
struct Entry {
    key: String,
    install_location: Option<String>,
}

/// How the running copy was installed, when it's one Snappy can remove.
pub fn find() -> Option<Installation> {
    let folder = std::env::current_exe().ok()?.parent()?.to_path_buf();
    let usual = std::env::var_os("LOCALAPPDATA").map(|local| PathBuf::from(local).join(INSTALL_FOLDER));
    let in_usual_folder = usual.as_deref().is_some_and(|usual| same_path(usual, &folder));
    let entries = entries();
    let from_setup = entries.iter().any(|entry| {
        entry
            .install_location
            .as_deref()
            .is_some_and(|location| same_path(Path::new(location), &folder))
    });
    let kind = if from_setup && folder.join(UNINSTALLER).is_file() {
        Kind::SetupProgram {
            uninstaller: folder.join(UNINSTALLER),
        }
    } else if let Some(entry) = entries.iter().find(|entry| is_product_code(&entry.key)) {
        if !in_usual_folder {
            return None;
        }
        Kind::WindowsInstaller {
            product_code: entry.key.clone(),
        }
    } else if in_usual_folder {
        Kind::Copy
    } else {
        return None;
    };
    Some(Installation { folder, kind })
}

impl InstalledProgram for Installation {
    fn origin(&self) -> String {
        match self.kind {
            Kind::SetupProgram { .. } => messages::INSTALLED_WITH_SETUP.to_owned(),
            Kind::WindowsInstaller { .. } => messages::INSTALLED_WITH_MSI.to_owned(),
            Kind::Copy => messages::copied_to(&self.folder),
        }
    }

    /// Both installers install for the current user only.
    fn needs_admin(&self) -> bool {
        false
    }

    fn remove(&self) -> Removal {
        let (action, removing) = match &self.kind {
            // The uninstaller runs from a copy of itself in %TEMP%, and the original it starts
            // from can still be open when that copy deletes it, which leaves it and its folder.
            Kind::SetupProgram { uninstaller } => (
                format!(
                    "Start-Process -FilePath {} -ArgumentList '/S' -Wait; \
                     Remove-Item -LiteralPath {} -Recurse -Force -ErrorAction SilentlyContinue",
                    quoted(uninstaller),
                    quoted(&self.folder)
                ),
                messages::SETUP_REMOVES.to_owned(),
            ),
            Kind::WindowsInstaller { product_code } => (
                format!(
                    "Start-Process -FilePath msiexec.exe -ArgumentList '/x',{},'/passive','/norestart' -Wait",
                    quoted(Path::new(product_code))
                ),
                messages::MSI_REMOVES.to_owned(),
            ),
            Kind::Copy => (
                format!(
                    "Remove-Item -LiteralPath {} -Recurse -Force",
                    quoted(&self.folder)
                ),
                messages::copy_removed_on_exit(&self.folder),
            ),
        };
        match after_this_exits(&action) {
            Ok(()) => Removal::Removed(removing),
            Err(error) => {
                eprintln!("snappy: can't start removing the program: {error}");
                Removal::Failed(messages::PROGRAM_NOT_REMOVED.to_owned())
            }
        }
    }
}

/// Runs `action`, a PowerShell command, once this process has exited, in a PowerShell with no
/// window of its own that outlives this one. It holds none of this process's standard handles,
/// so whoever reads what `snappy uninstall` says, such as Snappy's window, sees the end of it
/// when it exits rather than when the PowerShell does.
pub(crate) fn after_this_exits(action: &str) -> std::io::Result<()> {
    let script = format!(
        "Wait-Process -Id {} -ErrorAction SilentlyContinue; {action}",
        std::process::id()
    );
    let powershell = std::env::var_os("SystemRoot")
        .map(|root| PathBuf::from(root).join(r"System32\WindowsPowerShell\v1.0\powershell.exe"))
        .filter(|path| path.is_file())
        .unwrap_or_else(|| PathBuf::from("powershell.exe"));
    Command::new(powershell)
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            &script,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW.0)
        .spawn()
        .map(|_| ())
}

/// `path` as a single-quoted PowerShell string, in which only a quote needs doubling.
pub(crate) fn quoted(path: &Path) -> String {
    format!("'{}'", path.display().to_string().replace('\'', "''"))
}

/// Windows paths compare without case, and with or without a trailing backslash.
fn same_path(a: &Path, b: &Path) -> bool {
    let normal = |path: &Path| path.display().to_string().trim_end_matches('\\').to_lowercase();
    normal(a) == normal(b)
}

/// Windows Installer names a product's entry by its product code, a GUID in braces.
fn is_product_code(key: &str) -> bool {
    key.len() == 38 && key.starts_with('{') && key.ends_with('}')
}

/// The entries under Settings > Apps named Snappy, from Snappy's publisher.
fn entries() -> Vec<Entry> {
    let mut entries = Vec::new();
    for root in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        for key in subkeys(root, UNINSTALL_KEY) {
            let path = format!(r"{UNINSTALL_KEY}\{key}");
            if value(root, &path, "DisplayName").as_deref() == Some(DISPLAY_NAME)
                && value(root, &path, "Publisher").as_deref() == Some(PUBLISHER)
            {
                entries.push(Entry {
                    install_location: value(root, &path, "InstallLocation")
                        .filter(|location| !location.is_empty()),
                    key,
                });
            }
        }
    }
    entries
}

/// The names of the keys under `path`.
fn subkeys(root: HKEY, path: &str) -> Vec<String> {
    let mut key = HKEY::default();
    let path = wide(path);
    // SAFETY: the path is null-terminated and `key` receives the opened handle.
    if unsafe { RegOpenKeyExW(root, PCWSTR(path.as_ptr()), None, KEY_READ, &mut key) } != ERROR_SUCCESS {
        return Vec::new();
    }
    let mut names = Vec::new();
    for index in 0.. {
        let mut name = [0u16; 256];
        let mut length = name.len() as u32;
        let mut written = FILETIME::default();
        // SAFETY: the buffer and its length in characters match; the key is open.
        let result = unsafe {
            RegEnumKeyExW(
                key,
                index,
                Some(PWSTR(name.as_mut_ptr())),
                &mut length,
                None,
                None,
                None,
                Some(&mut written),
            )
        };
        if result != ERROR_SUCCESS {
            break;
        }
        names.push(from_wide(&name));
    }
    // SAFETY: the key was opened above and isn't used after this.
    let _ = unsafe { RegCloseKey(key) };
    names
}

/// The string value `name` of the key at `path`.
fn value(root: HKEY, path: &str, name: &str) -> Option<String> {
    let (path, name) = (wide(path), wide(name));
    let mut buffer = [0u16; 1024];
    let mut size = (buffer.len() * 2) as u32;
    // SAFETY: both names are null-terminated, and the buffer and its byte size match.
    let read = unsafe {
        RegGetValueW(
            root,
            PCWSTR(path.as_ptr()),
            PCWSTR(name.as_ptr()),
            RRF_RT_REG_SZ,
            None,
            Some(buffer.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    (read == ERROR_SUCCESS).then(|| from_wide(&buffer))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_compare_as_windows_does() {
        assert!(same_path(
            Path::new(r"C:\Users\Me\AppData\Local\Programs\Snappy\"),
            Path::new(r"c:\users\me\appdata\local\programs\snappy")
        ));
        assert!(!same_path(Path::new(r"C:\Snappy"), Path::new(r"C:\Snappy2")));
    }

    #[test]
    fn only_a_braced_guid_is_a_product_code() {
        assert!(is_product_code("{6CED7E1A-9AB2-4F84-A6C2-C991C32746DD}"));
        assert!(!is_product_code("Snappy"));
    }

    #[test]
    fn quotes_in_paths_are_doubled_for_powershell() {
        assert_eq!(quoted(Path::new(r"C:\O'Neil\Snappy")), r"'C:\O''Neil\Snappy'");
    }

    fn repository_file(path: &str) -> String {
        std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").join(path)).unwrap()
    }

    #[test]
    fn the_installers_list_snappy_under_the_names_this_looks_for() {
        let setup = repository_file("packaging/windows/snappy.nsi");
        assert!(setup.contains(&format!("!define PRODUCT \"{DISPLAY_NAME}\"")));
        assert!(setup.contains(&format!("!define PUBLISHER \"{PUBLISHER}\"")));
        assert!(setup.contains(&format!("WriteUninstaller \"$INSTDIR\\{UNINSTALLER}\"")));
        assert!(setup.contains(&format!("InstallDir \"$LOCALAPPDATA\\{INSTALL_FOLDER}\"")));
        let package = repository_file("packaging/windows/snappy.wxs");
        assert!(package.contains(&format!("<Package Name=\"{DISPLAY_NAME}\"")));
        assert!(package.contains(&format!("Manufacturer=\"{PUBLISHER}\"")));
        assert!(package.contains("<Directory Id=\"LocalProgramsFolder\" Name=\"Programs\">"));
        assert!(package.contains("<Directory Id=\"INSTALLFOLDER\" Name=\"Snappy\" />"));
    }
}
