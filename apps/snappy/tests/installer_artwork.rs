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
    assert!(repository_file("tools/release/macos.sh").contains("\"$dmg_layout/background.tiff\""));
    assert!(repository_path("packaging/macos/dmg/background.tiff").is_file());
}

#[test]
fn the_disk_images_window_is_laid_out_as_its_background_is_drawn() {
    let settings = repository_file("packaging/macos/dmg/settings.py");
    let window = generator_value("DMG_WINDOW");
    let (width, height) = window.trim_matches(['(', ')']).split_once(", ").unwrap();
    assert!(settings.contains(&format!("({width}, {height} + 28))")));
    assert!(settings.contains(&format!("app_name: {},", generator_value("DMG_APP"))));
    assert!(settings.contains(&format!(
        "\"Applications\": {},",
        generator_value("DMG_APPLICATIONS")
    )));
}
