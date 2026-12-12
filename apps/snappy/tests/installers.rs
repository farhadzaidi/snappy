//! Every installer that removes Snappy runs Snappy's own `uninstall` first, leaving the program
//! to itself; these check each one calls it with the daemon's own subcommand and flags.
#![allow(clippy::unwrap_used)]

use std::path::Path;

use snappy_platform::launch;

fn repository_file(path: &str) -> String {
    std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").join(path)).unwrap()
}

/// What an installer passes to the program: uninstall, keep the program, don't ask.
fn arguments() -> String {
    format!("{} {} {}", launch::UNINSTALL, launch::KEEP_PROGRAM, launch::YES)
}

#[test]
fn the_setup_program_runs_snappys_uninstall_before_deleting_the_program() {
    let setup = repository_file("packaging/windows/snappy.nsi");
    let uninstall = setup.split("Section \"Uninstall\"").nth(1).unwrap();
    let call = uninstall
        .find(&format!("ExecWait '\"$INSTDIR\\snappy.exe\" {}'", arguments()))
        .unwrap();
    assert!(
        call < uninstall
            .find("Delete /REBOOTOK \"$INSTDIR\\snappy.exe\"")
            .unwrap()
    );
}

#[test]
fn the_windows_installer_package_runs_snappys_uninstall_only_when_uninstalling() {
    let package = repository_file("packaging/windows/snappy.wxs");
    assert!(package.contains(&format!(
        "Value=\"&quot;[INSTALLFOLDER]snappy.exe&quot; {}\"",
        arguments()
    )));
    assert!(package.contains(
        "<Custom Action=\"UninstallSnappy\" After=\"InstallInitialize\"\n              \
         Condition=\"REMOVE~=&quot;ALL&quot; AND NOT UPGRADINGPRODUCTCODE\" />"
    ));
}

#[test]
fn homebrew_runs_snappys_uninstall_from_the_app_only_under_brew_uninstall() {
    let cask = repository_file("packaging/homebrew/snappy.rb.template");
    let uninstall = cask.split("\n  uninstall early_script:").nth(1).unwrap();
    assert!(uninstall.contains("*\"/brew.rb uninstall \"*)"));
    assert!(uninstall.contains(&format!("exec \"$0\" {} ;;", arguments())));
    assert!(uninstall.contains("\"#{appdir}/Snappy.app/Contents/MacOS/snappy\","));
}
