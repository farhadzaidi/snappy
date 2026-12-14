//! Deleting Snappy's files and folders, keeping the settings file when asked.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// How many times a folder is tried again, and how long apart. The app's web view can hold
/// its files for a moment after the app exits.
const RETRIES: u32 = 6;
const RETRY_PAUSE: Duration = Duration::from_millis(500);

/// A file or folder that couldn't be deleted, and why.
#[derive(Debug)]
pub struct NotDeleted {
    pub path: PathBuf,
    pub error: io::Error,
}

/// Deletes `target`, a file or a folder with everything in it, except `keep` and the folders
/// that lead to it. True when anything was deleted. When something can't be deleted, the rest
/// still goes, and each thing left is named itself rather than a folder it's in, so that a
/// folder holding `keep` is never taken for one to delete whole.
pub fn remove(target: &Path, keep: Option<&Path>) -> Result<bool, Vec<NotDeleted>> {
    let mut left = Vec::new();
    let removed = remove_into(target, keep, &mut left);
    if left.is_empty() { Ok(removed) } else { Err(left) }
}

/// Whether `path` is `keep` or a folder that leads to it, which mustn't be deleted whole.
pub fn holds_kept(path: &Path, keep: Option<&Path>) -> bool {
    keep.is_some_and(|keep| keep.starts_with(path))
}

fn remove_into(target: &Path, keep: Option<&Path>, left: &mut Vec<NotDeleted>) -> bool {
    let mut fail = |error| {
        left.push(NotDeleted {
            path: target.to_path_buf(),
            error,
        });
        false
    };
    let metadata = match fs::symlink_metadata(target) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return false,
        Err(error) => return fail(error),
    };
    if keep == Some(target) {
        return false;
    }
    if !metadata.is_dir() {
        return fs::remove_file(target).map_or_else(fail, |()| true);
    }
    if holds_kept(target, keep) {
        let entries = match fs::read_dir(target) {
            Ok(entries) => entries,
            Err(error) => return fail(error),
        };
        let mut removed = false;
        for entry in entries {
            match entry {
                Ok(entry) => removed |= remove_into(&entry.path(), keep, left),
                Err(error) => {
                    left.push(NotDeleted {
                        path: target.to_path_buf(),
                        error,
                    });
                }
            }
        }
        return removed;
    }
    remove_folder(target).map_or_else(fail, |()| true)
}

fn remove_folder(folder: &Path) -> io::Result<()> {
    let mut tries = 0;
    loop {
        match fs::remove_dir_all(folder) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(_) if tries < RETRIES => {
                tries += 1;
                std::thread::sleep(RETRY_PAUSE);
            }
            other => return other,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> std::path::PathBuf {
        let folder = std::env::temp_dir().join(format!("snappy-uninstall-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(folder.join("state/logs")).unwrap();
        fs::write(folder.join("settings.json"), "{}").unwrap();
        fs::write(folder.join("state/workspace-journal.json"), "{}").unwrap();
        fs::write(folder.join("state/logs/debug.jsonl"), "").unwrap();
        folder
    }

    #[test]
    fn a_folder_goes_with_everything_in_it_and_a_missing_one_is_nothing_to_do() {
        let folder = scratch("all");
        assert!(remove(&folder, None).unwrap());
        assert!(!folder.exists());
        assert!(!remove(&folder, None).unwrap());
    }

    #[test]
    fn keeping_the_settings_keeps_only_the_settings_file() {
        let folder = scratch("keep");
        let settings = folder.join("settings.json");
        assert!(remove(&folder, Some(&settings)).unwrap());
        assert!(settings.exists());
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
        assert!(!remove(&settings, Some(&settings)).unwrap());
        assert!(!remove(&folder, Some(&settings)).unwrap(), "nothing else is left");
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn the_settings_and_the_folders_that_lead_to_them_never_go_whole() {
        let settings = Path::new("/home/me/.config/snappy/settings.json");
        assert!(holds_kept(settings, Some(settings)));
        assert!(holds_kept(Path::new("/home/me/.config/snappy"), Some(settings)));
        assert!(!holds_kept(
            Path::new("/home/me/.config/snappy/other.json"),
            Some(settings)
        ));
        assert!(!holds_kept(
            Path::new("/home/me/.local/state/snappy"),
            Some(settings)
        ));
        assert!(!holds_kept(Path::new("/home/me/.config/snappy"), None));
    }

    /// A file in a folder that can't be written can't be deleted, except by root.
    #[cfg(unix)]
    #[test]
    fn what_cant_be_deleted_is_named_itself_rather_than_the_folder_that_holds_the_settings() {
        use std::os::unix::fs::PermissionsExt;
        let folder = std::env::temp_dir().join(format!("snappy-uninstall-stuck-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        let settings = folder.join("settings.json");
        fs::write(&settings, "{}").unwrap();
        fs::write(folder.join("other.json"), "{}").unwrap();
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o555)).unwrap();
        let writable = fs::write(folder.join("probe"), "").is_ok();
        let result = remove(&folder, Some(&settings));
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o755)).unwrap();
        if writable {
            fs::remove_dir_all(&folder).unwrap();
            return;
        }
        let left = result.unwrap_err();
        let paths: Vec<_> = left.iter().map(|left| left.path.clone()).collect();
        assert!(paths.contains(&folder.join("other.json")), "{paths:?}");
        assert!(
            paths.iter().all(|path| !holds_kept(path, Some(&settings))),
            "{paths:?}"
        );
        assert!(settings.exists());
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_folder_apart_from_the_settings_goes_whole() {
        let folder = scratch("apart");
        let settings = folder.join("settings.json");
        assert!(remove(&folder.join("state"), Some(&settings)).unwrap());
        assert!(!folder.join("state").exists());
        assert!(settings.exists());
        fs::remove_dir_all(&folder).unwrap();
    }
}
