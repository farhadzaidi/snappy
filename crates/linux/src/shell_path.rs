//! The line `install.sh` adds to the shell's startup file when it copies the tarball's files
//! into `~/.local` and `~/.local/bin` isn't on the `PATH`, and taking exactly that line out
//! again when that copy goes. Each startup file it may be in holds one of two lines: one for
//! POSIX shells, bash, and zsh, and one for fish, whose file in `conf.d` is Snappy's own.

use std::path::{Path, PathBuf};

use snappy_platform::uninstall::Removal;

use crate::{messages, xdg};

/// The line for bash, zsh, and `~/.profile`. It adds the folder only when it isn't there yet,
/// so a shell started from another doesn't add it twice.
pub const POSIX_LINE: &str = r#"case ":$PATH:" in *":$HOME/.local/bin:"*) ;; *) export PATH="$HOME/.local/bin:$PATH" ;; esac # Added by the Snappy installer"#;
/// The line for fish.
pub const FISH_LINE: &str = "contains -- $HOME/.local/bin $PATH; or set -gx PATH $HOME/.local/bin $PATH # Added by the Snappy installer";
/// fish's startup file that `install.sh` makes, in fish's folder under the config home.
const FISH_FILE: &str = "fish/conf.d/snappy.fish";

/// A startup file the line may be in, and which line.
struct StartupFile {
    path: PathBuf,
    line: &'static str,
    /// Snappy made the file for the line, so it goes once the line has.
    own: bool,
}

/// Takes the line out of every startup file `install.sh` may have put it in.
pub fn remove_lines() -> Vec<Removal> {
    startup_files()
        .iter()
        .filter_map(|file| {
            let text = std::fs::read_to_string(&file.path).ok()?;
            let rest = without_line(&text, file.line)?;
            let removed = if file.own && rest.trim().is_empty() {
                std::fs::remove_file(&file.path)
            } else {
                std::fs::write(&file.path, rest)
            };
            Some(match removed {
                Ok(()) => Removal::Removed(messages::path_line_removed(&file.path)),
                Err(error) => {
                    eprintln!("snappy: can't change {}: {error}", file.path.display());
                    Removal::Failed(messages::path_line_not_removed(&file.path))
                }
            })
        })
        .collect()
}

/// The files `install.sh` writes the line to, for each shell, as `install.sh` picks them.
fn startup_files() -> Vec<StartupFile> {
    let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else {
        return Vec::new();
    };
    let zsh_folder = std::env::var_os("ZDOTDIR")
        .filter(|folder| !folder.is_empty())
        .map_or_else(|| home.clone(), PathBuf::from);
    let posix = |path: PathBuf| StartupFile {
        path,
        line: POSIX_LINE,
        own: false,
    };
    let mut files = vec![
        posix(home.join(".bashrc")),
        posix(zsh_folder.join(".zshrc")),
        posix(home.join(".profile")),
    ];
    if let Some(config) = xdg::config_home() {
        files.push(StartupFile {
            path: config.join(FISH_FILE),
            line: FISH_LINE,
            own: true,
        });
    }
    files
}

/// `text` without each line that's exactly `line`, or `None` when it has none.
fn without_line(text: &str, line: &str) -> Option<String> {
    let kept: Vec<&str> = text
        .split_inclusive('\n')
        .filter(|each| each.trim_end_matches(['\n', '\r']) != line)
        .collect();
    let rest = kept.concat();
    (rest.len() != text.len()).then_some(rest)
}

/// Whether `prefix`, where a copy of the tarball's files is, is the one `install.sh` copies
/// them into, `~/.local`, whose `bin` the line is for.
pub fn is_home_prefix(prefix: &Path) -> bool {
    std::env::var_os("HOME").is_some_and(|home| prefix == Path::new(&home).join(".local"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_exact_line_comes_out_and_everything_else_stays() {
        let text = format!("alias ll='ls -l'\n{POSIX_LINE}\nexport EDITOR=vi\n");
        assert_eq!(
            without_line(&text, POSIX_LINE).as_deref(),
            Some("alias ll='ls -l'\nexport EDITOR=vi\n")
        );
        let last = format!("export EDITOR=vi\n{POSIX_LINE}");
        assert_eq!(
            without_line(&last, POSIX_LINE).as_deref(),
            Some("export EDITOR=vi\n")
        );
        let edited = format!("# {POSIX_LINE}\n{POSIX_LINE} # mine\n");
        assert_eq!(
            without_line(&edited, POSIX_LINE),
            None,
            "a line someone changed stays"
        );
        assert_eq!(without_line("export EDITOR=vi\n", POSIX_LINE), None);
        let windows = format!("{FISH_LINE}\r\n");
        assert_eq!(without_line(&windows, FISH_LINE).as_deref(), Some(""));
    }

    fn repository_file(path: &str) -> String {
        std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").join(path)).unwrap()
    }

    #[test]
    fn install_sh_writes_these_lines_to_these_files() {
        let script = repository_file("tools/install/install.sh");
        assert!(script.contains(&format!("\nposix_path_line='{POSIX_LINE}'\n")));
        assert!(script.contains(&format!("\nfish_path_line='{FISH_LINE}'\n")));
        assert!(script.contains(&format!("/{FISH_FILE}\"")));
        for file in [
            "\"$HOME/.bashrc\"",
            "\"${ZDOTDIR:-$HOME}/.zshrc\"",
            "\"$HOME/.profile\"",
        ] {
            assert!(script.contains(file), "install.sh doesn't write {file}");
        }
    }

    #[test]
    fn uninstall_sh_takes_out_the_same_lines() {
        let script = repository_file("tools/uninstall/uninstall.sh");
        assert!(script.contains(&format!("\nposix_path_line='{POSIX_LINE}'\n")));
        assert!(script.contains(&format!("\nfish_path_line='{FISH_LINE}'\n")));
        assert!(script.contains(&format!("/{FISH_FILE}\"")));
    }
}
