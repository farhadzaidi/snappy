#!/bin/bash
# Removes Snappy from a Mac or a Linux PC, however it was installed. Published with each
# release, so people can run:
#
#   /bin/bash -c "$(curl -fsSL https://github.com/farhadzaidi/snappy/releases/latest/download/uninstall.sh)"
#
# What it does and its options are in `show_help`, which --help prints; run that way, this
# file can't read itself.
set -uo pipefail

show_help() {
    cat <<'HELP'
Removes Snappy from a Mac or a Linux PC, however it was installed:

  /bin/bash -c "$(curl -fsSL https://github.com/farhadzaidi/snappy/releases/latest/download/uninstall.sh)"

Options, after `_` in that command (`... uninstall.sh)" _ --delete-settings`):
  --delete-settings   delete Snappy's settings too; they're kept otherwise
  --yes               answer yes to every question
  --force             uninstall even when hidden windows can't be brought back or
                      something else can't be removed

This finds Snappy and runs `snappy uninstall`, which asks once, quits Snappy so hidden
windows come back, undoes its changes, deletes its files, and removes the program the way
it was installed. Without a program to run, it offers to delete the files Snappy left.
HELP
}

delete_settings=false
assume_yes=false
for argument in "$@"; do
    case "$argument" in
        --delete-settings) delete_settings=true ;;
        --yes) assume_yes=true ;;
        --force) ;;
        -h | --help)
            show_help
            exit 0
            ;;
        *)
            echo "$argument isn't an option. Use --delete-settings, --yes, --force, or none."
            exit 2
            ;;
    esac
done

bundle_id=io.github.farhadzaidi.Snappy
# The receipt the .pkg installer leaves, named by the pkg identifier in the release workflow.
receipt=io.github.farhadzaidi.Snappy.pkg
# The lines install.sh adds to put ~/.local/bin on the PATH for the tarball's copy, as it
# writes them.
# shellcheck disable=SC2016 # matched unexpanded
posix_path_line='case ":$PATH:" in *":$HOME/.local/bin:"*) ;; *) export PATH="$HOME/.local/bin:$PATH" ;; esac # Added by the Snappy installer'
# shellcheck disable=SC2016
fish_path_line='contains -- $HOME/.local/bin $PATH; or set -gx PATH $HOME/.local/bin $PATH # Added by the Snappy installer'

say() {
    printf '%s\n' "$*"
}

# Asks a yes-or-no question on the terminal, even when this script came through a pipe.
ask() {
    if $assume_yes; then
        return 0
    fi
    local answer
    if ! { printf '%s [y/N] ' "$1" >/dev/tty && read -r answer </dev/tty; } 2>/dev/null; then
        say "There's no terminal to ask in. Run this in a terminal, or add --yes."
        exit 1
    fi
    [[ "$answer" == [yY]* ]]
}

# The installed Snappy's program, if there is one.
find_program() {
    local candidate
    case "$(uname -s)" in
        Darwin)
            for candidate in /Applications "$HOME/Applications"; do
                if [[ -x "$candidate/Snappy.app/Contents/MacOS/snappy" ]] &&
                    [[ "$(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$candidate/Snappy.app/Contents/Info.plist" 2>/dev/null)" == "$bundle_id" ]]; then
                    echo "$candidate/Snappy.app/Contents/MacOS/snappy"
                    return
                fi
            done
            ;;
        Linux)
            for candidate in /usr/bin "$HOME/.local/bin" /usr/local/bin; do
                if [[ -x "$candidate/snappy" && -x "$candidate/snappy-app" ]]; then
                    echo "$candidate/snappy"
                    return
                fi
            done
            ;;
    esac
}

# Runs `snappy uninstall` with the program at $1, passing the options on. Its questions go
# to the terminal, even when this script came through a pipe.
uninstall_with() {
    local program="$1"
    shift
    if { : </dev/tty; } 2>/dev/null; then
        "$program" uninstall "$@" </dev/tty
    else
        "$program" uninstall "$@"
    fi
}

# Without Snappy's program to run, offers to delete the files it left: everything but the
# settings, unless asked to delete those too.
leftovers() {
    local settings_folder folders=() found=() folder
    if [[ "$(uname -s)" == Darwin ]]; then
        settings_folder="$HOME/Library/Application Support/Snappy"
        folders=("$HOME/Library/Logs/Snappy" "$HOME/Library/WebKit/$bundle_id.App"
            "$HOME/Library/Caches/$bundle_id" "$HOME/Library/Caches/$bundle_id.App")
    else
        settings_folder="${XDG_CONFIG_HOME:-$HOME/.config}/snappy"
        folders=("${XDG_STATE_HOME:-$HOME/.local/state}/snappy"
            "${XDG_DATA_HOME:-$HOME/.local/share}/$bundle_id.App" "${XDG_CACHE_HOME:-$HOME/.cache}/$bundle_id.App")
    fi
    for folder in "${folders[@]}"; do
        [[ -e "$folder" ]] && found+=("$folder")
    done
    # On macOS the settings folder holds Snappy's state too, which always goes.
    local others=()
    if [[ -d "$settings_folder" ]]; then
        while IFS= read -r -d '' folder; do
            others+=("$folder")
        done < <(find "$settings_folder" -mindepth 1 -maxdepth 1 ! -name settings.json -print0)
    fi
    if $delete_settings && [[ -e "$settings_folder" ]]; then
        found+=("$settings_folder")
    else
        found+=(${others[@]+"${others[@]}"})
    fi
    if [[ ${#found[@]} -eq 0 ]]; then
        if [[ -e "$settings_folder/settings.json" ]]; then
            say "Your settings are still in $settings_folder. Add --delete-settings to delete them."
        fi
        return
    fi
    say "Snappy's files are still here:"
    printf '  %s\n' "${found[@]}"
    if ask "Delete them?"; then
        rm -rf -- "${found[@]}" && say "Deleted them."
    fi
}

# The line install.sh added to a shell's startup file, after the tarball's copy was deleted by
# hand: offers to take exactly that line out, writing through a file that's a link. fish's
# file is the installer's own, so it goes once it holds nothing else.
path_lines() {
    [[ "$(uname -s)" == Linux ]] || return 0
    local file line rest
    for file in "$HOME/.bashrc" "${ZDOTDIR:-$HOME}/.zshrc" "$HOME/.profile" \
        "${XDG_CONFIG_HOME:-$HOME/.config}/fish/conf.d/snappy.fish"; do
        line="$posix_path_line"
        [[ "$file" == *.fish ]] && line="$fish_path_line"
        if [[ ! -f "$file" ]] || ! grep -qxF -- "$line" "$file"; then
            continue
        fi
        ask "Snappy's installer put ~/.local/bin on your PATH in $file. Take it off?" || continue
        # The x keeps the file's last newline from going with the command substitution.
        rest="$(grep -vxF -- "$line" "$file"; echo x)"
        rest="${rest%x}"
        if [[ "$file" == *.fish && -z "${rest//[[:space:]]/}" ]]; then
            rm -f -- "$file"
        else
            printf '%s' "$rest" >"$file"
        fi && say "Took ~/.local/bin off the PATH in $file."
    done
}

# A receipt the .pkg installer left after its app was deleted by hand.
forget_receipt() {
    [[ "$(uname -s)" == Darwin ]] && pkgutil --pkg-info "$receipt" >/dev/null 2>&1 || return 0
    ask "Snappy's installer left a receipt. Forgetting it needs your password for sudo. Go on?" || return 0
    sudo pkgutil --forget "$receipt" >/dev/null && say "Forgot the installer's receipt."
}

case "$(uname -s)" in
    Darwin | Linux) ;;
    *)
        say "This removes Snappy from macOS and Linux. On Windows, use uninstall.ps1."
        exit 1
        ;;
esac

program="$(find_program)"
if [[ -n "$program" ]]; then
    uninstall_with "$program" "$@"
    exit
fi
say "Snappy isn't installed."
leftovers
path_lines
forget_receipt
