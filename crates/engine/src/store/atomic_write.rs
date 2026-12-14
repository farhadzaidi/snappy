//! Writing a file whole or not at all, through a temporary file renamed into place.

use std::fs;
use std::io::Write;
use std::path::Path;

use serde::Serialize;

/// What a write has to survive besides Snappy itself crashing, which a renamed file always
/// does: the file is in the system's cache by then.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Durability {
    /// A power loss or a kernel panic too, so the file reaches the disk before the rename.
    /// On macOS that's a full flush, which can take a long time on a busy disk.
    PowerLoss,
    /// Only Snappy crashing: for state that describes running apps' windows, which a power
    /// loss ends along with the apps.
    Crash,
}

/// Write JSON readable only by the user.
pub(super) fn write_json<T: Serialize>(path: &Path, value: &T) -> std::io::Result<()> {
    let bytes = serde_json::to_vec_pretty(value).map_err(std::io::Error::other)?;
    write_atomic(path, &bytes, true, Durability::PowerLoss)
}

/// Write via a temporary file in the same folder and rename it into place.
pub(super) fn write_atomic(
    path: &Path,
    bytes: &[u8],
    private: bool,
    durability: Durability,
) -> std::io::Result<()> {
    let folder = path.parent().unwrap_or(Path::new("."));
    fs::create_dir_all(folder)?;
    let temporary = folder.join(format!(
        ".{}.tmp",
        path.file_name().and_then(|n| n.to_str()).unwrap_or("snappy")
    ));
    {
        let mut file = fs::File::create(&temporary)?;
        file.write_all(bytes)?;
        if durability == Durability::PowerLoss {
            file.sync_all()?;
        }
    }
    if private {
        restrict_to_owner(&temporary)?;
    }
    fs::rename(&temporary, path)
}

#[cfg(unix)]
fn restrict_to_owner(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o600))
}

#[cfg(not(unix))]
fn restrict_to_owner(_path: &Path) -> std::io::Result<()> {
    Ok(())
}
