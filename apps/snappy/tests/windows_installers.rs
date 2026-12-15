//! The Windows installers, `packaging/windows/`: what the setup program, the MSI, the scripts
//! the MSI runs, and the release's Windows builds must agree on, which only a build on Windows
//! would otherwise show.
#![allow(clippy::unwrap_used)]

use std::path::Path;

fn repository_file(path: &str) -> String {
    std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").join(path)).unwrap()
}

fn setup_program() -> String {
    repository_file("packaging/windows/snappy.nsi")
}

/// The value of the setup program's `!define name "value"` or `!define name value`.
fn setup_define(name: &str) -> String {
    let setup = setup_program();
    let prefix = format!("!define {name} ");
    let line = setup.lines().find(|line| line.starts_with(&prefix)).unwrap();
    line[prefix.len()..].trim().trim_matches('"').to_owned()
}

#[test]
fn an_update_goes_where_the_setup_program_last_installed() {
    let setup = setup_program();
    assert!(setup.contains("InstallDirRegKey HKCU \"${UNINSTALL_KEY}\" \"InstallLocation\""));
    assert!(setup.contains("WriteRegStr HKCU \"${UNINSTALL_KEY}\" \"InstallLocation\" \"$INSTDIR\""));
    assert!(setup_define("UNINSTALL_KEY").ends_with(r"\Uninstall\Snappy"));
}

fn package() -> String {
    repository_file("packaging/windows/snappy.wxs")
}

fn stop_script() -> String {
    repository_file("packaging/windows/stop-for-restart.ps1")
}

fn start_script() -> String {
    repository_file("packaging/windows/start-after-restart.ps1")
}

/// The line of `text` that starts with `prefix`, after it.
fn after<'a>(text: &'a str, prefix: &str) -> &'a str {
    let line = text.lines().find(|line| line.starts_with(prefix)).unwrap();
    &line[prefix.len()..]
}

#[test]
fn the_msi_scripts_leave_and_look_for_the_same_mark() {
    let mark = "$RestartMark = ";
    assert_eq!(after(&stop_script(), mark), after(&start_script(), mark));
    assert!(after(&stop_script(), mark).contains("$env:TEMP"));
}

#[test]
fn a_mark_an_unfinished_msi_install_left_never_starts_snappy_unasked() {
    let stop = stop_script();
    let cleared = stop.find("Remove-Item -LiteralPath $RestartMark").unwrap();
    assert!(cleared < stop.find("exit 0").unwrap());
}

/// The package's element that starts with `start`, up to its end.
fn element<'a>(package: &'a str, start: &str) -> &'a str {
    let element = &package[package.find(start).unwrap()..];
    &element[..element.find("/>").unwrap()]
}

#[test]
fn a_failed_or_cancelled_msi_install_starts_snappy_again() {
    let package = package();
    let action = element(&package, "<CustomAction Id=\"StartAfterRollback\"");
    assert!(action.contains("DllEntry=\"WixQuietExec\""));
    assert!(action.contains("Execute=\"rollback\""));
    let command = element(&package, "<SetProperty Id=\"StartAfterRollback\"");
    assert!(command.contains("-EncodedCommand $(var.StartAfterRestart)"));
    assert!(package.contains("<Custom Action=\"StartAfterRollback\" After=\"InstallInitialize\""));
}

#[test]
fn the_msi_starts_snappy_from_the_folder_it_installed_into() {
    let start = start_script();
    assert!(!start.contains("LOCALAPPDATA"));
    assert!(start.contains("Get-ItemProperty -LiteralPath 'HKCU:\\Software\\Snappy'"));
    assert!(start.contains(").InstallFolder"));
    let package = package();
    let value = element(
        &package,
        "<RegistryValue Root=\"HKCU\" Key=\"Software\\Snappy\" Name=\"InstallFolder\"",
    );
    assert!(value.contains("Value=\"[INSTALLFOLDER]\""));
}

#[test]
fn a_failed_setup_install_starts_snappy_again() {
    let setup = setup_program();
    let failed = &setup[setup.find("Function .onInstFailed").unwrap()..];
    let failed = &failed[..failed.find("FunctionEnd").unwrap()];
    assert!(failed.contains("!insertmacro StartSnappyAgain"));
}

#[test]
fn the_setup_programs_waits_are_named() {
    for line in setup_program().lines() {
        for wait in ["Sleep ", "/TIMEOUT=", ">= "] {
            if let Some(at) = line.find(wait) {
                let value = &line[at + wait.len()..];
                assert!(!value.starts_with(|c: char| c.is_ascii_digit()), "{line}");
            }
        }
    }
}

#[test]
fn the_setup_program_refuses_while_the_msi_is_installed() {
    let package = package();
    let upgrade_code = element(&package, "<Package ")
        .split("UpgradeCode=\"")
        .nth(1)
        .unwrap()
        .split('"')
        .next()
        .unwrap()
        .to_owned();
    assert_eq!(setup_define("MSI_UPGRADE_CODE"), format!("{{{upgrade_code}}}"));
    let setup = setup_program();
    let init = &setup[setup.find("Function .onInit").unwrap()..];
    let init = &init[..init.find("FunctionEnd").unwrap()];
    assert!(init.contains("msi::MsiEnumRelatedProductsW(w \"${MSI_UPGRADE_CODE}\""));
    assert!(init.contains("Abort"));
}

#[test]
fn the_msi_refuses_while_the_setup_program_is_installed() {
    let package = package();
    let search = element(&package, "<RegistrySearch Id=\"FindSetupProgram\"");
    assert!(search.contains(&format!("Key=\"{}\"", setup_define("UNINSTALL_KEY"))));
    assert!(search.contains("Root=\"HKCU\""));
    assert!(setup_program().contains("WriteRegStr HKCU \"${UNINSTALL_KEY}\" \"UninstallString\""));
    assert!(search.contains("Name=\"UninstallString\""));
    assert!(package.contains("<Launch Condition=\"Installed OR NOT SETUPPROGRAMINSTALLED\""));
}

#[test]
fn the_msi_stops_snappy_only_once_it_may_install() {
    assert!(package().contains("<Custom Action=\"SetStopForRestart\" After=\"LaunchConditions\""));
}

#[test]
fn the_windows_installers_show_the_license_without_asking_to_accept_it() {
    let setup = setup_program();
    assert!(setup.contains("!define MUI_LICENSEPAGE_BUTTON \"$(^InstallBtn)\""));
    assert!(setup.contains("!insertmacro MUI_PAGE_LICENSE \"${LICENSE_RTF}\""));
    assert!(!setup.contains("MUI_LICENSEPAGE_CHECKBOX"));
    assert!(!setup.contains("MUI_LICENSEPAGE_RADIOBUTTONS"));
    let package = package();
    assert!(package.contains("<Text SourceFile=\"$(var.LicenseRtf)\" />"));
    assert!(!package.contains("LicenseAgreementDlg\""));
    assert!(!package.contains("LicenseAccepted"));
    let license_page = package
        .split("<Dialog Id=\"SnappyLicenseDlg\"")
        .nth(1)
        .unwrap_or_default();
    assert!(license_page.contains("Text=\"!(loc.VerifyReadyDlgInstall)\""));
}

#[test]
fn the_windows_builds_write_the_license_where_the_installers_read_it() {
    let workflow = repository_file(".github/workflows/release.yml");
    let license = r#"\\target\\installer\\License.rtf""#;
    assert_eq!(
        workflow
            .matches("; ./packaging/windows/license-rtf.ps1 target/installer/License.rtf\"")
            .count(),
        2
    );
    assert_eq!(
        workflow
            .matches(&format!("\"LicenseRtf\": \"${{GITHUB_WORKSPACE}}{license}"))
            .count(),
        2
    );
    assert_eq!(
        workflow
            .matches(&format!("\"LICENSE_RTF\": \"${{GITHUB_WORKSPACE}}{license}"))
            .count(),
        2
    );
}
