//! User-facing messages the Linux adapters share.

pub use snappy_core::eligibility::{FULL_SCREEN, NOT_MOVABLE, NOT_STANDARD};

/// The refusal when the keyboard layout itself makes Caps Lock another key.
pub const LAYOUT_REMAPS_CAPS_LOCK: &str = "Caps Lock is already remapped by the keyboard layout. Choose a layout that \
     keeps Caps Lock to use Caps Lock as the Snappy key.";

/// What `snappy uninstall` says it removed, or couldn't.
pub const LOGIN_ITEM_REMOVED: &str = "Turned off Open at login.";
pub const LOGIN_ITEM_NOT_REMOVED: &str = "Snappy couldn't turn off Open at login.";
pub const KEYBOARD_OPTION_REMOVED: &str = "Removed Snappy's Caps Lock keyboard option.";
pub const KEYBOARD_OPTION_NOT_REMOVED: &str = "Snappy couldn't remove its Caps Lock keyboard option.";

/// What `snappy uninstall` says about the program itself.
pub const INSTALLED_FROM_DEB: &str = "Snappy was installed from its .deb package.";
pub const INSTALLED_FROM_RPM: &str = "Snappy was installed from its .rpm package.";
pub const PACKAGE_REMOVED: &str = "Removed Snappy's package.";

pub fn package_not_removed(package: &str) -> String {
    format!("Snappy's package is still installed. Remove the {package} package with your package manager.")
}

pub fn copied_to(prefix: &std::path::Path) -> String {
    format!("Snappy is a copy in {}.", prefix.display())
}

pub fn copy_removed(prefix: &std::path::Path) -> String {
    format!("Deleted the copy of Snappy in {}.", prefix.display())
}

pub fn copy_not_removed(prefix: &std::path::Path) -> String {
    format!("Some of Snappy's files are still in {}.", prefix.display())
}

/// What `snappy uninstall` says about the line `install.sh` added to a shell's startup file.
pub fn path_line_removed(file: &std::path::Path) -> String {
    format!("Took ~/.local/bin off the PATH in {}.", file.display())
}

pub fn path_line_not_removed(file: &std::path::Path) -> String {
    format!(
        "Couldn't take ~/.local/bin off the PATH in {}. Delete the line that ends with \"# Added by the Snappy installer\".",
        file.display()
    )
}
