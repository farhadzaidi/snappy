//! The links at the foot of the Settings page. The UI names one of a fixed few, so the window
//! can't have the app open any other address. The license and the notices open as installed
//! beside the program, or, when they aren't there, as the repository has them at this version.

use std::path::{Path, PathBuf};

use serde::Deserialize;
use tauri::AppHandle;

/// Snappy's repository.
const REPOSITORY: &str = "https://github.com/farhadzaidi/snappy";
/// Snappy's license, as the repository and every package name it.
const LICENSE_FILE: &str = "LICENSE";
/// The licenses of what Snappy contains, as the repository and every package name them.
const NOTICES_FILE: &str = "THIRD-PARTY-NOTICES.md";
/// Where the Linux packages and the tarball put the license files, under the prefix whose
/// `bin` holds the programs.
const LINUX_LICENSE_FOLDER: &str = "share/licenses/snappy-app";
/// Where the macOS app keeps them, in `Snappy.app/Contents`.
const MACOS_LICENSE_FOLDER: &str = "Resources";
/// How far `Snappy.app/Contents` is above the folder of the window's program, which is in
/// `Contents/Helpers/Snappy App.app/Contents/MacOS`.
const MACOS_CONTENTS_ABOVE_PROGRAM: usize = 4;

/// A link the UI can ask to open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Link {
    License,
    Source,
    Issues,
    Notices,
}

/// Where a platform's packages put the license files, relative to the window's program.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Layout {
    /// The macOS app, from the .pkg, the .dmg, or Homebrew: in its `Contents/Resources`.
    MacApp,
    /// The MSI and the setup program: beside the programs.
    BesidePrograms,
    /// The .deb, the .rpm, and the tarball: in `share/licenses/snappy-app` under the prefix.
    Prefix,
}

/// This platform's layout. Chosen with `cfg!` rather than `#[cfg]`, so every layout builds
/// and is tested on any machine.
const LAYOUT: Layout = if cfg!(target_os = "macos") {
    Layout::MacApp
} else if cfg!(target_os = "windows") {
    Layout::BesidePrograms
} else {
    Layout::Prefix
};

impl Layout {
    /// The folder the license files are in, for the program at `program`.
    fn license_folder(self, program: &Path) -> Option<PathBuf> {
        let programs = program.parent()?;
        match self {
            Layout::MacApp => Some(
                programs
                    .ancestors()
                    .nth(MACOS_CONTENTS_ABOVE_PROGRAM)?
                    .join(MACOS_LICENSE_FOLDER),
            ),
            Layout::BesidePrograms => Some(programs.to_path_buf()),
            Layout::Prefix => Some(programs.parent()?.join(LINUX_LICENSE_FOLDER)),
        }
    }
}

impl Link {
    /// Where the installed copy of the link's file would be, for the program at `program`.
    fn installed_file(self, layout: Layout, program: &Path) -> Option<PathBuf> {
        let name = match self {
            Link::License => LICENSE_FILE,
            Link::Notices => NOTICES_FILE,
            Link::Source | Link::Issues => return None,
        };
        Some(layout.license_folder(program)?.join(name))
    }

    /// The link's page online. The license and the notices are those of Snappy `version`,
    /// as its release's tag has them.
    fn page(self, version: &str) -> String {
        match self {
            Link::Source => REPOSITORY.to_owned(),
            Link::Issues => format!("{REPOSITORY}/issues"),
            Link::License => format!("{REPOSITORY}/blob/v{version}/{LICENSE_FILE}"),
            Link::Notices => format!("{REPOSITORY}/blob/v{version}/{NOTICES_FILE}"),
        }
    }
}

/// Open `link`: the installed file in its viewer when there is one and the system doesn't
/// refuse it, else the page in the browser. Opened with the plugin's functions, not its
/// commands, so the web view, which has no opener permissions, can't open anything itself.
/// A browser that doesn't start leaves nothing for the user to do differently, so it isn't
/// reported.
pub fn open(app: &AppHandle, link: Link) {
    let version = app.package_info().version.to_string();
    let file = std::env::current_exe()
        .ok()
        .and_then(|program| link.installed_file(LAYOUT, &program))
        .filter(|file| file.is_file());
    if let Some(file) = file
        && tauri_plugin_opener::open_path(&file, None::<&str>).is_ok()
    {
        return;
    }
    let _ = tauri_plugin_opener::open_url(link.page(&version), None::<&str>);
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Link; 4] = [Link::License, Link::Source, Link::Issues, Link::Notices];

    #[test]
    fn the_source_and_bug_links_open_the_repository_and_its_issues() {
        assert_eq!(
            Link::Source.page("1.1.0"),
            "https://github.com/farhadzaidi/snappy"
        );
        assert_eq!(
            Link::Issues.page("1.1.0"),
            "https://github.com/farhadzaidi/snappy/issues"
        );
        for layout in [Layout::MacApp, Layout::BesidePrograms, Layout::Prefix] {
            for link in [Link::Source, Link::Issues] {
                assert_eq!(
                    link.installed_file(layout, Path::new("/usr/bin/snappy-app")),
                    None
                );
            }
        }
    }

    #[test]
    fn the_license_and_notices_pages_are_those_of_this_versions_tag() {
        assert_eq!(
            Link::License.page("1.1.0"),
            "https://github.com/farhadzaidi/snappy/blob/v1.1.0/LICENSE"
        );
        assert_eq!(
            Link::Notices.page("1.1.0"),
            "https://github.com/farhadzaidi/snappy/blob/v1.1.0/THIRD-PARTY-NOTICES.md"
        );
    }

    #[test]
    fn the_macos_app_keeps_the_files_in_its_resources() {
        let program =
            Path::new("/Applications/Snappy.app/Contents/Helpers/Snappy App.app/Contents/MacOS/snappy-app");
        assert_eq!(
            Link::License.installed_file(Layout::MacApp, program),
            Some(PathBuf::from(
                "/Applications/Snappy.app/Contents/Resources/LICENSE"
            ))
        );
        assert_eq!(
            Link::Notices.installed_file(Layout::MacApp, program),
            Some(PathBuf::from(
                "/Applications/Snappy.app/Contents/Resources/THIRD-PARTY-NOTICES.md"
            ))
        );
    }

    #[test]
    fn the_windows_installers_put_the_files_beside_the_programs() {
        let folder = Path::new("C:/Users/me/AppData/Local/Programs/Snappy");
        let program = folder.join("snappy-app.exe");
        assert_eq!(
            Link::License.installed_file(Layout::BesidePrograms, &program),
            Some(folder.join("LICENSE"))
        );
        assert_eq!(
            Link::Notices.installed_file(Layout::BesidePrograms, &program),
            Some(folder.join("THIRD-PARTY-NOTICES.md"))
        );
    }

    #[test]
    fn linux_installs_keep_the_files_under_their_prefix() {
        for (program, folder) in [
            ("/usr/bin/snappy-app", "/usr/share/licenses/snappy-app"),
            (
                "/home/me/.local/bin/snappy-app",
                "/home/me/.local/share/licenses/snappy-app",
            ),
        ] {
            let folder = Path::new(folder);
            assert_eq!(
                Link::License.installed_file(Layout::Prefix, Path::new(program)),
                Some(folder.join("LICENSE"))
            );
            assert_eq!(
                Link::Notices.installed_file(Layout::Prefix, Path::new(program)),
                Some(folder.join("THIRD-PARTY-NOTICES.md"))
            );
        }
    }

    /// The packaging puts the files where the links look for them.
    #[test]
    fn the_packages_install_the_files_where_the_links_look() {
        let bundle = include_str!("../../../../tools/macos/bundle.sh");
        assert!(bundle.contains(r#"helper="$app/Contents/Helpers/Snappy App.app""#));
        assert!(bundle.contains(&format!(
            r#"cp {LICENSE_FILE} NOTICE {NOTICES_FILE} "$app/Contents/{MACOS_LICENSE_FOLDER}/""#
        )));
        assert!(bundle.contains(r#""$helper/Contents/MacOS/snappy-app""#));

        let nfpm = include_str!("../../../../packaging/linux/nfpm.yaml");
        assert!(nfpm.contains("dst: /usr/bin/snappy-app"));
        for file in [LICENSE_FILE, NOTICES_FILE] {
            assert!(
                nfpm.contains(&format!("dst: /usr/{LINUX_LICENSE_FOLDER}/{file}")),
                "{file}"
            );
        }

        let msi = include_str!("../../../../packaging/windows/snappy.wxs");
        let setup = include_str!("../../../../packaging/windows/snappy.nsi");
        assert!(msi.contains(r#"Source="$(var.BinDir)\snappy-app.exe""#));
        assert!(setup.contains(r#"File "${BINDIR}\snappy-app.exe""#));
        for file in [LICENSE_FILE, NOTICES_FILE] {
            assert!(msi.contains(&format!(r#"Source="$(var.Root)\{file}""#)), "{file}");
            assert!(setup.contains(&format!(r#"File "${{ROOT}}\{file}""#)), "{file}");
        }
    }

    #[test]
    fn the_window_cant_name_any_other_link() {
        for other in ["https://example.com", "/etc/passwd", "License", ""] {
            assert!(
                serde_json::from_value::<Link>(serde_json::Value::String(other.into())).is_err(),
                "{other}"
            );
        }
    }

    /// The UI asks for each link by the name the shell reads.
    #[test]
    fn the_ui_names_the_links_alike() {
        let bridge = include_str!("../../ui/src/bridge/bridge.ts");
        for link in ALL {
            let name = format!("{link:?}").to_lowercase();
            let parsed: Link = serde_json::from_value(serde_json::Value::String(name.clone())).unwrap();
            assert_eq!(parsed, link);
            assert!(bridge.contains(&format!("\"{name}\"")), "{name}");
        }
    }
}
