//! The install scripts in `tools/install/` download a release's packages by name, find what's
//! installed by what the packages call themselves, and refuse systems older than Snappy
//! supports; these check the names and limits they share with the rest of the repository.
#![allow(clippy::unwrap_used)]

use std::path::Path;

use snappy_platform::launch;

fn repository_file(path: &str) -> String {
    std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").join(path)).unwrap()
}

/// Whether the release workflow has a line that is `text`, as its file lists are written.
fn release_lists(text: &str) -> bool {
    repository_file(".github/workflows/release.yml")
        .lines()
        .any(|line| line.trim() == text)
}

#[test]
fn every_release_carries_both_scripts() {
    for script in ["install.sh", "install.ps1"] {
        assert!(release_lists(script), "{script} isn't expected");
        assert!(
            release_lists(&format!("tools/install/{script}")),
            "{script} isn't attached"
        );
    }
}

#[test]
fn the_scripts_download_the_files_the_release_holds() {
    let released = release_lists;
    let shell = repository_file("tools/install/install.sh");
    for (script, release) in [
        (
            "Snappy-$version-macos-universal.pkg",
            "Snappy-{version}-macos-universal.pkg",
        ),
        (
            "Snappy-$version-macos-universal.dmg",
            "Snappy-{version}-macos-universal.dmg",
        ),
    ] {
        assert!(
            shell.contains(&format!("file=\"{script}\"")),
            "install.sh doesn't fetch {script}"
        );
        assert!(released(release), "the release doesn't hold {release}");
    }
    for (script, arch, deb_arch) in [
        ("snappy-app_${version}_${deb_arch}.deb", "x86_64", "amd64"),
        ("snappy-app-$version-1.$arch.rpm", "x86_64", "amd64"),
        ("snappy-app-$version-linux-$arch.tar.gz", "x86_64", "amd64"),
    ] {
        assert!(
            shell.contains(&format!("file=\"{script}\"")),
            "install.sh doesn't fetch {script}"
        );
        for (arch, deb_arch) in [(arch, deb_arch), ("aarch64", "arm64")] {
            let release = script
                .replace("${version}", "{version}")
                .replace("$version", "{version}")
                .replace("${deb_arch}", deb_arch)
                .replace("$arch", arch);
            assert!(released(&release), "the release doesn't hold {release}");
            let architectures = format!(") arch={arch} deb_arch={deb_arch} ;;");
            assert!(shell.contains(&architectures), "install.sh doesn't know {arch}");
        }
    }
    // Every release names its version in the macOS package, where both scripts read it.
    assert!(shell.contains("Snappy-\\([0-9.]*\\)-macos-universal\\.pkg$"));
    let powershell = repository_file("tools/install/install.ps1");
    assert!(powershell.contains("Snappy-([0-9.]+)-macos-universal\\.pkg$"));
    for (script, kind) in [
        ("\"Snappy-$version-windows-$arch.msi\"", ".msi"),
        ("\"Snappy-$version-windows-$arch-setup.exe\"", "-setup.exe"),
    ] {
        assert!(powershell.contains(script), "install.ps1 doesn't fetch {script}");
        for arch in ["x64", "arm64"] {
            assert!(released(&format!("Snappy-{{version}}-windows-{arch}{kind}")));
            assert!(
                powershell.contains(&format!("{{ '{arch}' }}")),
                "install.ps1 doesn't know {arch}"
            );
        }
    }
}

#[test]
fn the_shell_script_finds_snappy_by_the_names_the_packages_use() {
    let script = repository_file("tools/install/install.sh");
    assert!(script.contains("\nbundle_id=io.github.farhadzaidi.Snappy\n"));
    assert!(
        repository_file("packaging/macos/Snappy.plist")
            .contains("<string>io.github.farhadzaidi.Snappy</string>")
    );
    assert!(script.contains("\ncask=snappy\n"));
    assert!(repository_file("packaging/homebrew/snappy.rb.template").contains("cask \"snappy\" do"));
    assert!(script.contains("\npackage=snappy-app\n"));
    assert!(repository_file("packaging/linux/nfpm.yaml").contains("\nname: snappy-app\n"));
}

#[test]
fn the_shell_script_restarts_snappy_without_opening_its_window() {
    let script = repository_file("tools/install/install.sh");
    assert!(script.contains(&format!("--args {}\n", launch::BACKGROUND)));
    assert!(script.contains(&format!(
        "start_in_background \"$program\" {}\n",
        launch::BACKGROUND
    )));
}

#[test]
fn the_powershell_script_restarts_a_snappy_a_failed_install_stopped() {
    let script = repository_file("tools/install/install.ps1");
    assert!(script.contains(&format!("-ArgumentList '{}'\n", launch::BACKGROUND)));
    assert!(script.contains("\n    $RestartMark = 'snappy-restart'\n"));
    assert!(repository_file("packaging/windows/stop-for-restart.ps1").contains("'snappy-restart'"));
}

#[test]
fn the_powershell_script_names_the_installers_publisher() {
    let script = repository_file("tools/install/install.ps1");
    assert!(script.contains("$Publisher = 'Syed F Zaidi'"));
    assert!(repository_file("packaging/windows/snappy.wxs").contains("Manufacturer=\"Syed F Zaidi\""));
    assert!(repository_file("packaging/windows/snappy.nsi").contains("!define PUBLISHER \"Syed F Zaidi\""));
}

#[test]
fn the_shell_script_refuses_the_systems_the_readme_doesnt_support() {
    let script = repository_file("tools/install/install.sh");
    let readme = repository_file("README.md");
    assert!(script.contains("\nminimum_macos=14.0\n"));
    assert!(
        repository_file("packaging/macos/Snappy.plist")
            .contains("<key>LSMinimumSystemVersion</key>\n\t<string>14.0</string>")
    );
    assert!(readme.contains("runs on macOS 14 or later"));
    assert!(script.contains("\nminimum_glibc=2.35\n"));
    assert!(readme.contains("glibc 2.35 or later"));
}
