#!/bin/sh
# Installs Snappy on a Mac or a Linux PC, or updates it to the latest release. Published with
# each release, so people can run:
#
#   curl -fsSL https://github.com/farhadzaidi/snappy/releases/latest/download/install.sh | sh
#
# What it does and its options are in `show_help`, which --help prints; piped to sh, this
# file can't read itself.
#
# Written for any POSIX sh, since the command above pipes it to sh. Nothing runs before the
# last line, so a download cut short runs nothing.
set -u

releases=https://github.com/farhadzaidi/snappy/releases
bundle_id=io.github.farhadzaidi.Snappy
app=/Applications/Snappy.app
# Homebrew's name for Snappy's cask.
cask=snappy
# The packages' name, which `snappy` is taken by in several distributions.
package=snappy-app
# The oldest systems Snappy runs on: the app's LSMinimumSystemVersion, and the glibc of
# Ubuntu 22.04, which the Linux packages are built on.
minimum_macos=14.0
minimum_glibc=2.35
# How long a running Snappy gets to stop for a restart.
stop_seconds=30
# The lines that put ~/.local/bin on the PATH, for POSIX shells, bash, and zsh, and for fish,
# each adding it only when it isn't there yet. `snappy uninstall` takes out exactly these
# (snappy-linux's shell_path), so they're written as they are here.
# shellcheck disable=SC2016 # written to the file unexpanded
posix_path_line='case ":$PATH:" in *":$HOME/.local/bin:"*) ;; *) export PATH="$HOME/.local/bin:$PATH" ;; esac # Added by the Snappy installer'
# shellcheck disable=SC2016
fish_path_line='contains -- $HOME/.local/bin $PATH; or set -gx PATH $HOME/.local/bin $PATH # Added by the Snappy installer'

say() {
    printf '%s\n' "$*"
}

show_help() {
    cat <<'HELP'
Installs Snappy on a Mac or a Linux PC, or updates it to the latest release:

  curl -fsSL https://github.com/farhadzaidi/snappy/releases/latest/download/install.sh | sh

Options, after `sh -s --` in that command (`... | sh -s -- --no-open`):
  --dmg       on macOS, copy Snappy from the disk image instead of running the .pkg installer
  --tarball   on Linux, copy the tarball's files into ~/.local instead of installing a package
  --no-open   don't open Snappy afterwards
  --no-modify-path
              with the tarball, don't offer to add ~/.local/bin to your PATH

This downloads the latest release's file for this computer into a temporary folder, checks
it against the release's SHA256SUMS, and installs it: on macOS the .pkg, into /Applications;
on Linux the .deb or the .rpm with the system's package manager, or else the tarball's files
into ~/.local. Run again, it updates Snappy the same way, or says it's up to date. It leaves
a copy from Homebrew to `brew upgrade`, and says so before anything asks for a password.

The .pkg and the packages put the snappy command on your PATH; with --dmg, Snappy's settings
offer to, under Terminal. With the tarball, when
~/.local/bin isn't on it, it asks to add one line to your shell's startup file, which
`snappy uninstall` takes out again.
HELP
}

# Says why it stopped and stops. A Snappy stopped for a restart starts again first, the copy
# that's in place, so a failed update doesn't leave it off with windows hidden in other
# workspaces.
fail() {
    say "$*"
    if $stopped; then
        if [ "$system" = Darwin ]; then
            open -g "$app" --args --background
        elif [ -n "${DISPLAY:-}${WAYLAND_DISPLAY:-}" ]; then
            start_in_background "$program" --background
        else
            say "Start Snappy again from your apps, or run snappy."
        fi
    fi
    exit 1
}

# Whether version $1 is older than version $2, both numbers joined by dots.
older() {
    [ "$1" != "$2" ] &&
        [ "$(printf '%s\n%s\n' "$1" "$2" | sort -t. -k1,1n -k2,2n -k3,3n | head -n 1)" = "$1" ]
}

# Runs a command, showing what it said only if it fails.
quietly() {
    "$@" </dev/null >"$work/output" 2>&1 || {
        cat "$work/output"
        return 1
    }
}

# Downloads URL $1 to the file $2.
fetch() {
    curl -fsSL --retry 2 -o "$2" "$1"
}

# Downloads the release's file $1 into the work folder and checks it against SHA256SUMS.
download() {
    say "Downloading $1…"
    fetch "$releases/download/v$version/$1" "$work/$1" ||
        fail "Couldn't download $1. Check your connection and try again."
    expected="$(awk -v name="$1" '{ file = $2; sub(/^\*/, "", file); if (file == name) { print tolower($1); exit } }' "$work/SHA256SUMS")"
    if command -v sha256sum >/dev/null 2>&1; then
        actual="$(sha256sum "$work/$1" | cut -d ' ' -f 1)"
    else
        actual="$(shasum -a 256 "$work/$1" | cut -d ' ' -f 1)"
    fi
    [ -n "$expected" ] && [ "$expected" = "$actual" ] ||
        fail "$1 doesn't match the release's SHA256SUMS, so it wasn't installed. Try again later."
}

# The process IDs of the person's running Snappy daemons.
running_daemons() {
    if [ "$system" = Darwin ]; then
        pgrep -U "$(id -u)" -x snappy
    else
        for folder in /proc/[0-9]*; do
            [ "$(cat "$folder/comm" 2>/dev/null)" = snappy ] &&
                [ "$(stat -c %u "$folder" 2>/dev/null)" = "$(id -u)" ] &&
                say "${folder#/proc/}"
        done
    fi
    return 0
}

# Stops each running Snappy for a restart, which leaves windows hidden in other workspaces
# where they are, and waits for it to exit. Sets `was_running`, and `stopped` until the new
# copy is in place.
stop_for_restart() {
    was_running=false
    pids="$(running_daemons)"
    [ -n "$pids" ] || return 0
    was_running=true
    stopped=true
    # shellcheck disable=SC2086 # one process ID per word
    kill -USR2 $pids 2>/dev/null
    tenths=0
    while [ "$tenths" -lt $((stop_seconds * 10)) ]; do
        # shellcheck disable=SC2086
        kill -0 $pids 2>/dev/null || return 0
        sleep 0.1
        tenths=$((tenths + 1))
    done
}

# Says Snappy is up to date and stops, or that the installed one is newer than the release.
stop_if_current() {
    [ -n "$1" ] || return 0
    if [ "$1" = "$version" ]; then
        say "Snappy $version is already installed, the latest release."
        exit 0
    fi
    if older "$version" "$1"; then
        say "Snappy $1 is installed, which is newer than the latest release, $version."
        exit 0
    fi
}

# Says Snappy is in place, given the version it replaced, if that's known.
done_message() {
    if [ -n "$1" ]; then
        say "Updated Snappy from $1 to $version."
    elif [ -n "$installed_from" ]; then
        say "Updated Snappy to $version."
    else
        say "Installed Snappy $version."
    fi
}

# Stops on a Mac older than Snappy supports, or with Homebrew's copy of Snappy.
check_macos() {
    macos="$(sw_vers -productVersion)"
    older "$macos" "$minimum_macos" && fail "Snappy needs macOS ${minimum_macos%.0} or later, and this Mac has $macos."
    for brew in "$(command -v brew)" /opt/homebrew/bin/brew /usr/local/bin/brew; do
        if [ -n "$brew" ] && [ -d "${brew%/bin/brew}/Caskroom/$cask" ]; then
            fail "Snappy is installed with Homebrew, so update it with brew upgrade --cask $cask."
        fi
    done
}

install_macos() {
    installed=''
    installed_from=''
    if [ "$(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$app/Contents/Info.plist" 2>/dev/null)" = "$bundle_id" ]; then
        installed="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$app/Contents/Info.plist" 2>/dev/null)"
    fi
    stop_if_current "$installed"

    if [ "$format" = dmg ]; then
        file="Snappy-$version-macos-universal.dmg"
        download "$file"
        mkdir "$work/disk"
        hdiutil attach -quiet -nobrowse -noautoopen -readonly -mountpoint "$work/disk" "$work/$file" ||
            fail "Couldn't open $file."
        mounted="$work/disk"
        # A copy from the .pkg belongs to root, and /Applications may need an administrator.
        as=
        if [ ! -w /Applications ] || { [ -e "$app" ] && [ "$(stat -f %u "$app")" != "$(id -u)" ]; }; then
            say "Copying Snappy into /Applications needs your password for sudo."
            as=sudo
            sudo true || fail "Snappy wasn't installed."
        fi
        # The new copy goes in beside the old one, which moves aside only once it's complete
        # and comes back if the new one can't take its place, so there's always a Snappy.
        new="/Applications/.Snappy.app.new"
        old="/Applications/.Snappy.app.old"
        say "Copying Snappy into /Applications…"
        if ! { $as rm -rf "$new" "$old" && $as ditto "$mounted/Snappy.app" "$new"; }; then
            $as rm -rf "$new"
            fail "Couldn't copy Snappy into /Applications."
        fi
        hdiutil detach -quiet "$mounted" && mounted=
        stop_for_restart
        if [ -e "$app" ] && ! $as mv "$app" "$old"; then
            $as rm -rf "$new"
            fail "Couldn't replace Snappy in /Applications."
        fi
        if ! $as mv "$new" "$app"; then
            [ -e "$old" ] && $as mv "$old" "$app"
            $as rm -rf "$new"
            fail "Couldn't replace Snappy in /Applications."
        fi
        stopped=false
        $as rm -rf "$old"
        done_message "$installed"
        # No installer links the command for a copy from the disk image; Snappy's settings do.
        [ -L /usr/local/bin/snappy ] ||
            say "To use snappy in Terminal, choose Add under Terminal in Snappy's settings."
        if $open; then
            say "Opening Snappy…"
            open "$app"
        elif $was_running; then
            open -g "$app" --args --background
        fi
    else
        file="Snappy-$version-macos-universal.pkg"
        download "$file"
        # The installer stops a running Snappy for a restart and starts it again itself, but
        # only once it has installed, so a Snappy it stopped and left off starts here.
        say "Installing Snappy with the macOS installer needs your password for sudo."
        pids="$(running_daemons)"
        if ! sudo installer -pkg "$work/$file" -target / >/dev/null; then
            [ -n "$pids" ] && [ -z "$(running_daemons)" ] && stopped=true
            fail "Snappy wasn't installed."
        fi
        done_message "$installed"
        if $open; then
            say "Opening Snappy…"
            open "$app"
        fi
    fi
}

# Stops on a PC Snappy doesn't run on, and sets `arch` and `deb_arch` to its architecture.
check_linux() {
    case "$(uname -m)" in
        x86_64 | amd64) arch=x86_64 deb_arch=amd64 ;;
        aarch64 | arm64) arch=aarch64 deb_arch=arm64 ;;
        *) fail "Snappy runs on x86_64 and Arm64 PCs, and this one is $(uname -m)." ;;
    esac
    glibc="$(getconf GNU_LIBC_VERSION 2>/dev/null | sed -n 's/^glibc //p')"
    [ -n "$glibc" ] || fail "Snappy needs glibc $minimum_glibc or later, and this system doesn't use glibc."
    older "$glibc" "$minimum_glibc" &&
        fail "Snappy needs glibc $minimum_glibc or later, as in Ubuntu 22.04, and this system has $glibc."
}

install_linux() {

    # How Snappy is installed already, which is how it's updated.
    installed=''
    installed_from=''
    if command -v dpkg-query >/dev/null 2>&1 &&
        dpkg-query -W -f '${Status}' "$package" 2>/dev/null | grep -q ' installed$'; then
        installed_from=deb
        installed="$(dpkg-query -W -f '${Version}' "$package")"
    elif command -v rpm >/dev/null 2>&1 && rpm -q "$package" >/dev/null 2>&1; then
        installed_from=rpm
        installed="$(rpm -q --qf '%{VERSION}' "$package")"
    elif [ -x "$HOME/.local/bin/snappy-app" ]; then
        installed_from=tarball
    elif [ -x /usr/local/bin/snappy-app ]; then
        fail "Snappy is copied into /usr/local. Uninstall it first, then run this again."
    fi
    if [ -n "$installed_from" ] && [ -n "$format" ] && [ "$format" != "$installed_from" ]; then
        fail "Snappy is installed from the .$installed_from. Run this without --$format to update it, or uninstall Snappy first."
    fi
    if [ -z "$format" ]; then
        if [ -n "$installed_from" ]; then
            format="$installed_from"
        elif command -v apt-get >/dev/null 2>&1 || command -v dpkg >/dev/null 2>&1; then
            format=deb
        elif command -v dnf >/dev/null 2>&1 || command -v zypper >/dev/null 2>&1 || command -v rpm >/dev/null 2>&1; then
            format=rpm
        else
            format=tarball
        fi
        if [ "$format" != tarball ] && ! command -v sudo >/dev/null 2>&1; then
            [ -n "$installed_from" ] && fail "Updating the .$format needs sudo, which isn't installed."
            say "sudo isn't installed, so Snappy goes into ~/.local instead of being installed as a package."
            format=tarball
        fi
    fi
    stop_if_current "$installed"

    case "$format" in
        deb) file="snappy-app_${version}_${deb_arch}.deb" ;;
        rpm) file="snappy-app-$version-1.$arch.rpm" ;;
        tarball) file="snappy-app-$version-linux-$arch.tar.gz" ;;
    esac
    download "$file"

    if [ "$format" = tarball ]; then
        prefix="$HOME/.local"
        tar -xzf "$work/$file" -C "$work" || fail "Couldn't unpack $file."
        tree="$work/snappy-app-$version-linux-$arch/usr"
        [ -d "$tree" ] || fail "$file doesn't hold Snappy's files."
        # The tarball names no version, so a copy that matches it file for file is current.
        current=true
        for path in $(cd "$tree" && find . -type f); do
            cmp -s "$tree/$path" "$prefix/$path" || current=false
        done
        if [ "$installed_from" = tarball ] && $current; then
            say "Snappy $version is already installed, the latest release."
            exit 0
        fi
        program="$prefix/bin/snappy"
        say "Copying Snappy into ~/.local…"
        # Every file is copied in beside the one it replaces before Snappy stops, then renamed
        # over it, which a running program allows, so a copy that fails leaves the old files.
        for path in $(cd "$tree" && find . -type f); do
            if ! { mkdir -p "$(dirname "$prefix/$path")" && cp "$tree/$path" "$prefix/$path.new"; }; then
                remove_new_files
                fail "Couldn't copy Snappy into ~/.local."
            fi
        done
        stop_for_restart
        for path in $(cd "$tree" && find . -type f); do
            if ! mv -f "$prefix/$path.new" "$prefix/$path"; then
                remove_new_files
                fail "Couldn't copy Snappy into ~/.local."
            fi
        done
        stopped=false
    else
        # The package managers run as root, which can't always read a private folder.
        chmod 755 "$work" && chmod 644 "$work/$file"
        say "Installing the .$format needs your password for sudo."
        # Asked first, so Snappy keeps running if the password isn't given.
        sudo true || fail "Snappy wasn't installed."
        program=/usr/bin/snappy
        stop_for_restart
        say "Installing the .$format, with anything it needs…"
        if [ "$format" = deb ] && command -v apt-get >/dev/null 2>&1; then
            quietly sudo apt-get install -y "$work/$file"
        elif [ "$format" = deb ]; then
            quietly sudo dpkg -i "$work/$file"
        elif command -v dnf >/dev/null 2>&1; then
            quietly sudo dnf install -y "$work/$file"
        elif command -v zypper >/dev/null 2>&1; then
            quietly sudo zypper --non-interactive install --allow-unsigned-rpm "$work/$file"
        else
            quietly sudo rpm -U "$work/$file"
        fi || fail "Snappy wasn't installed."
        stopped=false
    fi
    done_message "$installed"

    if [ "$format" = tarball ]; then
        if ldd "$prefix/bin/snappy-app" 2>/dev/null | grep -q 'not found'; then
            say "Snappy's window needs WebKitGTK 4.1 and GTK 3. Install them with your package manager."
        fi
        case ":$PATH:" in
            *":$prefix/bin:"*) ;;
            *) offer_path ;;
        esac
    fi
    if [ -z "${DISPLAY:-}${WAYLAND_DISPLAY:-}" ]; then
        $was_running && say "Start Snappy again from your apps, or run snappy, to use the new version."
        $was_running || say "Start Snappy from your apps, or run snappy."
        return
    fi
    if $open; then
        say "Opening Snappy…"
        start_in_background "$program"
    elif $was_running; then
        start_in_background "$program" --background
    fi
    case "${XDG_CURRENT_DESKTOP:-}:${XDG_SESSION_TYPE:-}" in
        *GNOME*:wayland) say "On GNOME, Snappy may ask you to log out and back in once, to load its extension." ;;
    esac
}

# Sets `startup_file` to the startup file of the person's shell, and `path_line` to the line
# that puts ~/.local/bin on the PATH there.
pick_startup_file() {
    path_line="$posix_path_line"
    case "${SHELL##*/}" in
        bash) startup_file="$HOME/.bashrc" ;;
        zsh) startup_file="${ZDOTDIR:-$HOME}/.zshrc" ;;
        fish)
            startup_file="${XDG_CONFIG_HOME:-$HOME/.config}/fish/conf.d/snappy.fish"
            path_line="$fish_path_line"
            ;;
        *) startup_file="$HOME/.profile" ;;
    esac
}

# Asks a yes-or-no question on the terminal, even when this script came through a pipe, yes
# unless answered no. Fails with status 2 when there's no terminal to ask in.
ask() {
    { printf '%s [Y/n] ' "$1" >/dev/tty; } 2>/dev/null || return 2
    read -r answer </dev/tty || return 2
    case "$answer" in
        [nN]*) return 1 ;;
    esac
}

# With ~/.local/bin off the PATH, offers to add the line that puts it there to the shell's
# startup file, once. Without a terminal to ask in, or told not to, says the line instead.
offer_path() {
    pick_startup_file
    shown="$startup_file"
    case "$shown" in
        "$HOME"/*) shown="~${shown#"$HOME"}" ;;
    esac
    if [ -f "$startup_file" ] && grep -qxF -- "$path_line" "$startup_file"; then
        say "Open a new terminal to run snappy."
        return
    fi
    # shellcheck disable=SC2088 # the folder as people write it
    if $modify_path && ask "~/.local/bin isn't on your PATH. Add it in $shown, so snappy runs in a terminal?"; then
        # A file that doesn't end its last line would join it to this one.
        if mkdir -p "$(dirname "$startup_file")" &&
            { [ ! -s "$startup_file" ] || [ -z "$(tail -c 1 "$startup_file")" ] || printf '\n' >>"$startup_file"; } &&
            printf '%s\n' "$path_line" >>"$startup_file"; then
            say "Added ~/.local/bin to your PATH in $shown. Open a new terminal to run snappy."
            return
        fi
        say "Couldn't change $shown."
    fi
    # shellcheck disable=SC2088
    say "~/.local/bin isn't on your PATH. To run snappy in a terminal, add this line to $shown:"
    say "  $path_line"
}

# Deletes the files a tarball install copied in beside the ones they were to replace.
remove_new_files() {
    for path in $(cd "$tree" && find . -type f); do
        rm -f "$prefix/$path.new"
    done
}

# Starts Snappy apart from this terminal, so closing it leaves Snappy running.
start_in_background() {
    if command -v setsid >/dev/null 2>&1; then
        setsid "$@" </dev/null >/dev/null 2>&1 &
    else
        nohup "$@" </dev/null >/dev/null 2>&1 &
    fi
}

cleanup() {
    [ -n "${mounted:-}" ] && hdiutil detach -quiet -force "$mounted"
    [ -n "${work:-}" ] && rm -rf "$work"
}

main() {
    system=
    stopped=false
    format=
    open=true
    modify_path=true
    for argument in "$@"; do
        case "$argument" in
            --dmg) format=dmg ;;
            --tarball) format=tarball ;;
            --no-open) open=false ;;
            --no-modify-path) modify_path=false ;;
            -h | --help)
                show_help
                exit 0
                ;;
            *) fail "$argument isn't an option. Use --dmg, --tarball, --no-open, --no-modify-path, or none." ;;
        esac
    done

    system="$(uname -s)"
    case "$system" in
        Darwin) [ "$format" = tarball ] && fail "--tarball is for Linux. On macOS, use --dmg or neither." ;;
        Linux) [ "$format" = dmg ] && fail "--dmg is for macOS. On Linux, use --tarball or neither." ;;
        *) fail "This installs Snappy on macOS and Linux. On Windows, use install.ps1." ;;
    esac
    [ "$(id -u)" != 0 ] || fail "Run this as yourself, not as root. It asks for your password when it needs sudo."
    if [ "$system" = Darwin ]; then
        check_macos
    else
        check_linux
    fi
    command -v curl >/dev/null 2>&1 || fail "This needs curl. Install it with your package manager, then run this again."

    work="$(mktemp -d "${TMPDIR:-/tmp}/snappy-install.XXXXXX")" || fail "Couldn't make a temporary folder."
    mounted=
    was_running=false
    trap cleanup EXIT
    trap 'exit 1' HUP INT TERM

    say "Finding the latest release…"
    fetch "$releases/latest/download/SHA256SUMS" "$work/SHA256SUMS" ||
        fail "Couldn't reach GitHub to find the latest release. Check your connection and try again."
    # Every release holds the macOS package, whose name carries the version.
    version="$(sed -n 's/^[0-9a-fA-F]\{64\} [ *]Snappy-\([0-9.]*\)-macos-universal\.pkg$/\1/p' "$work/SHA256SUMS" | head -n 1)"
    [ -n "$version" ] || fail "The latest release doesn't list Snappy's files. Try again later."
    say "The latest release is Snappy $version."

    if [ "$system" = Darwin ]; then
        install_macos
    else
        install_linux
    fi
}

main "$@"
