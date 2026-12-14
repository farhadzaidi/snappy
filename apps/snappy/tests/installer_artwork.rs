//! The installers' pictures, drawn by `packaging/branding/generate.py`: each installer finds the
//! files it names, and the disk image's window matches the background drawn for it.
#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};

fn repository_path(path: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").join(path)
}

fn repository_file(path: &str) -> String {
    std::fs::read_to_string(repository_path(path)).unwrap()
}

fn release_workflow() -> String {
    repository_file(".github/workflows/release.yml")
}

/// The value of a `NAME = value` line of the generator, such as `(170, 165)`.
fn generator_value(name: &str) -> String {
    let generator = repository_file("packaging/branding/generate.py");
    let prefix = format!("{name} = ");
    generator
        .lines()
        .find_map(|line| line.strip_prefix(&prefix))
        .unwrap()
        .to_owned()
}

#[test]
fn the_windows_installers_find_their_pictures() {
    for (installer, picture) in [
        ("packaging/windows/snappy.wxs", "msi-banner.bmp"),
        ("packaging/windows/snappy.wxs", "msi-dialog.bmp"),
        ("packaging/windows/snappy.nsi", "setup-welcome.bmp"),
        ("packaging/windows/snappy.nsi", "setup-header.bmp"),
    ] {
        assert!(repository_file(installer).contains(&format!("\\packaging\\windows\\{picture}\"")));
        assert!(
            repository_path(&format!("packaging/windows/{picture}")).is_file(),
            "{picture}"
        );
    }
}

#[test]
fn the_installer_package_finds_its_pictures_and_text() {
    let distribution = repository_file("packaging/macos/installer/Distribution.xml");
    let files: Vec<&str> = distribution
        .split(" file=\"")
        .skip(1)
        .map(|rest| rest.split('"').next().unwrap())
        .collect();
    assert_eq!(files.len(), 4);
    for file in files {
        assert!(
            repository_path(&format!("packaging/macos/installer/resources/{file}")).is_file(),
            "{file}"
        );
    }
}

#[test]
fn the_disk_image_finds_its_background() {
    assert!(release_workflow().contains("\"background\": \"packaging/macos/dmg/background.tiff\""));
    assert!(repository_path("packaging/macos/dmg/background.tiff").is_file());
}

/// ship lays out the disk image's window from the release workflow's dmg field, sizing the
/// window's content and centring each icon at the points given.
#[test]
fn the_disk_images_window_is_laid_out_as_its_background_is_drawn() {
    let workflow = release_workflow();
    let point = |name: &str| generator_value(name).trim_matches(['(', ')']).replace(", ", ",");
    assert!(workflow.contains(&format!(
        "\"window-size\": \"{}\"",
        point("DMG_WINDOW").replace(',', "x")
    )));
    assert!(workflow.contains(&format!("\"app-position\": \"{}\"", point("DMG_APP"))));
    assert!(workflow.contains(&format!(
        "\"applications-position\": \"{}\"",
        point("DMG_APPLICATIONS")
    )));
}
