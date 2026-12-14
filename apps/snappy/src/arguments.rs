//! The daemon's command line: what it's asked to do. Anything it doesn't know is refused, so
//! a mistyped or newer option never starts Snappy instead.
//!
//! `snappy [--background]` runs the daemon, `snappy --version` prints its version, and
//! `snappy uninstall [--delete-settings] [--yes] [--force]` removes Snappy.

use std::ffi::OsString;

use snappy_platform::launch;

/// What the command line asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Request {
    /// Run as the daemon; `background` starts without opening the app's window.
    Run { background: bool },
    /// Print the version and exit.
    Version,
    /// Quit the running daemon, remove everything Snappy added and its files, and remove the
    /// program.
    Uninstall(UninstallOptions),
}

/// How far `snappy uninstall` goes, and whether it asks first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct UninstallOptions {
    /// Delete the settings file too, which otherwise stays for installing Snappy again.
    pub delete_settings: bool,
    /// Go ahead without asking.
    pub yes: bool,
    /// Go on even when windows Snappy hid can't be brought back, and remove the program even
    /// when something else couldn't be removed.
    pub force: bool,
}

/// Why the command line can't be followed. The message is for whoever typed it.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ArgumentError {
    #[error(
        "{0} isn't one of Snappy's options. Run snappy on its own, snappy --background, snappy --version, or snappy uninstall."
    )]
    Unknown(String),
    #[error("{0} isn't an option of snappy uninstall. It takes --delete-settings, --yes, and --force.")]
    UnknownUninstallOption(String),
}

/// Reads the arguments after the program's name.
pub fn parse(arguments: impl IntoIterator<Item = OsString>) -> Result<Request, ArgumentError> {
    let mut arguments = arguments.into_iter().map(|argument| {
        argument
            .into_string()
            .map_err(|argument| argument.to_string_lossy().into_owned())
    });
    let mut background = false;
    let mut first = true;
    while let Some(argument) = arguments.next() {
        let text = argument.map_err(ArgumentError::Unknown)?;
        match text.as_str() {
            launch::UNINSTALL if first => return uninstall(arguments),
            launch::VERSION if first => {
                return match arguments.next() {
                    None => Ok(Request::Version),
                    Some(extra) => Err(ArgumentError::Unknown(extra.unwrap_or_else(|lossy| lossy))),
                };
            }
            launch::BACKGROUND => background = true,
            _ if text.starts_with(launch::PROCESS_SERIAL_NUMBER_PREFIX) => {}
            _ => return Err(ArgumentError::Unknown(text)),
        }
        first = false;
    }
    Ok(Request::Run { background })
}

/// Reads the options after `uninstall`.
fn uninstall(arguments: impl Iterator<Item = Result<String, String>>) -> Result<Request, ArgumentError> {
    let mut options = UninstallOptions::default();
    for argument in arguments {
        let text = argument.map_err(ArgumentError::UnknownUninstallOption)?;
        match text.as_str() {
            launch::DELETE_SETTINGS => options.delete_settings = true,
            launch::YES => options.yes = true,
            launch::FORCE => options.force = true,
            _ => return Err(ArgumentError::UnknownUninstallOption(text)),
        }
    }
    Ok(Request::Uninstall(options))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(arguments: &[&str]) -> Result<Request, ArgumentError> {
        parse(arguments.iter().map(OsString::from))
    }

    #[test]
    fn no_arguments_runs_and_opens_the_window_and_background_runs_quietly() {
        assert_eq!(parsed(&[]), Ok(Request::Run { background: false }));
        assert_eq!(parsed(&["--background"]), Ok(Request::Run { background: true }));
    }

    #[test]
    fn uninstall_keeps_the_settings_and_asks_unless_told_otherwise() {
        assert_eq!(
            parsed(&["uninstall"]),
            Ok(Request::Uninstall(UninstallOptions::default()))
        );
        assert_eq!(
            parsed(&["uninstall", "--yes", "--delete-settings"]),
            Ok(Request::Uninstall(UninstallOptions {
                delete_settings: true,
                yes: true,
                force: false,
            }))
        );
        assert_eq!(
            parsed(&["uninstall", "--force"]),
            Ok(Request::Uninstall(UninstallOptions {
                force: true,
                ..UninstallOptions::default()
            }))
        );
    }

    #[test]
    fn uninstall_takes_only_its_own_options() {
        assert_eq!(
            parsed(&["uninstall", "--background"]),
            Err(ArgumentError::UnknownUninstallOption("--background".to_owned()))
        );
        assert_eq!(
            parsed(&["uninstall", "--keep-settings"]),
            Err(ArgumentError::UnknownUninstallOption(
                "--keep-settings".to_owned()
            ))
        );
        assert_eq!(
            parsed(&["uninstall", "--keep-program"]),
            Err(ArgumentError::UnknownUninstallOption("--keep-program".to_owned()))
        );
        assert_eq!(
            parsed(&["uninstall", "uninstall"]),
            Err(ArgumentError::UnknownUninstallOption("uninstall".to_owned()))
        );
    }

    #[test]
    fn version_prints_alone_and_refuses_anything_after_it() {
        assert_eq!(parsed(&["--version"]), Ok(Request::Version));
        assert_eq!(
            parsed(&["--version", "--background"]),
            Err(ArgumentError::Unknown("--background".to_owned()))
        );
        assert_eq!(
            parsed(&["--background", "--version"]),
            Err(ArgumentError::Unknown("--version".to_owned()))
        );
    }

    #[test]
    fn unknown_arguments_are_refused_rather_than_starting_snappy() {
        assert_eq!(parsed(&["-v"]), Err(ArgumentError::Unknown("-v".to_owned())));
        assert_eq!(
            parsed(&["--uninstall"]),
            Err(ArgumentError::Unknown("--uninstall".to_owned()))
        );
        assert_eq!(
            parsed(&["--delete-settings"]),
            Err(ArgumentError::Unknown("--delete-settings".to_owned()))
        );
        assert_eq!(
            parsed(&["--background", "uninstall"]),
            Err(ArgumentError::Unknown("uninstall".to_owned()))
        );
    }

    #[test]
    fn the_process_serial_number_older_macos_adds_is_ignored() {
        assert_eq!(parsed(&["-psn_0_12345"]), Ok(Request::Run { background: false }));
    }

    #[test]
    fn there_is_no_flag_to_stop_for_a_restart() {
        assert_eq!(
            parsed(&["--stop-for-restart"]),
            Err(ArgumentError::Unknown("--stop-for-restart".to_owned()))
        );
    }
}
