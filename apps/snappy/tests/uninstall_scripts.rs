//! The uninstall scripts in `tools/uninstall/` find the installed program, run its
//! `uninstall` subcommand with their options, and name a few things Snappy calls itself; these check
//! the names they share with the rest of the repository.
#![allow(clippy::unwrap_used)]

use std::path::Path;

use snappy_platform::launch;

fn repository_file(path: &str) -> String {
    std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").join(path)).unwrap()
}

#[test]
fn both_scripts_pass_snappys_own_flags_on() {
    let shell = repository_file("tools/uninstall/uninstall.sh");
    for flag in [launch::DELETE_SETTINGS, launch::YES, launch::FORCE] {
        assert!(
            shell.contains(&format!("        {flag}) ")),
            "uninstall.sh doesn't take {flag}"
        );
    }
    assert!(shell.contains(&format!("\"$program\" {} \"$@\"", launch::UNINSTALL)));
    let powershell = repository_file("tools/uninstall/uninstall.ps1");
    for flag in [
        launch::UNINSTALL,
        launch::DELETE_SETTINGS,
        launch::YES,
        launch::FORCE,
    ] {
        assert!(
            powershell.contains(&format!("'{flag}'")),
            "uninstall.ps1 doesn't pass {flag}"
        );
    }
}

#[test]
fn the_shell_script_names_the_bundle_and_the_receipt() {
    let script = repository_file("tools/uninstall/uninstall.sh");
    assert!(script.contains("\nbundle_id=io.github.farhadzaidi.Snappy\n"));
    assert!(
        repository_file("packaging/macos/Snappy.plist")
            .contains("<string>io.github.farhadzaidi.Snappy</string>")
    );
    assert!(script.contains("\nreceipt=io.github.farhadzaidi.Snappy.pkg\n"));
    assert!(
        repository_file(".github/workflows/release.yml")
            .contains("\"identifier\": \"io.github.farhadzaidi.Snappy.pkg\"")
    );
}

#[test]
fn the_powershell_script_names_the_installers_publisher() {
    let script = repository_file("tools/uninstall/uninstall.ps1");
    assert!(script.contains("$Publisher = 'Syed F Zaidi'"));
    assert!(repository_file("packaging/windows/snappy.wxs").contains("Manufacturer=\"Syed F Zaidi\""));
    assert!(repository_file("packaging/windows/snappy.nsi").contains("!define PUBLISHER \"Syed F Zaidi\""));
}

#[test]
fn every_release_carries_both_scripts() {
    let workflow = repository_file(".github/workflows/release.yml");
    let lists = |text: &str| workflow.lines().any(|line| line.trim() == text);
    for script in ["uninstall.sh", "uninstall.ps1"] {
        assert!(lists(script), "{script} isn't expected");
        assert!(
            lists(&format!("tools/uninstall/{script}")),
            "{script} isn't attached"
        );
    }
}
