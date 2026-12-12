//! What the Windows installers run when they remove Snappy. Settings > Apps runs `snappy
//! uninstall` for the setup program, with the daemon's own subcommand and flags; the
//! uninstallers themselves run none of Snappy's code. Homebrew's cask is checked with the
//! files it trashes, in `src/paths.rs`.
#![allow(clippy::unwrap_used)]

use std::path::Path;

use snappy_platform::launch;

fn repository_file(path: &str) -> String {
    std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").join(path)).unwrap()
}

#[test]
fn settings_apps_runs_snappys_uninstall_for_the_setup_program() {
    let setup = repository_file("packaging/windows/snappy.nsi");
    let program = "\"$INSTDIR\\snappy.exe\"";
    assert!(setup.contains(&format!("\"UninstallString\" '{program} {}'", launch::UNINSTALL)));
    assert!(setup.contains(&format!(
        "\"QuietUninstallString\" '{program} {} {}'",
        launch::UNINSTALL,
        launch::YES
    )));
}

#[test]
fn the_setup_programs_uninstaller_runs_no_program() {
    let setup = repository_file("packaging/windows/snappy.nsi");
    let uninstall = setup.split("Section \"Uninstall\"").nth(1).unwrap();
    assert!(!uninstall.contains("Exec"));
}

#[test]
fn the_windows_installer_package_runs_no_program_of_snappys() {
    let package = repository_file("packaging/windows/snappy.wxs");
    assert!(!package.contains("[INSTALLFOLDER]snappy.exe&quot;"));
}
