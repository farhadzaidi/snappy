#!/bin/sh
# Installs Snappy on a Mac or a Linux PC, or updates it to the latest release. Published with
# each release, so people can run:
#
#   curl -fsSL https://github.com/farhadzaidi/snappy/releases/latest/download/install.sh | sh
#
# Options, after `sh -s --` in that command (`... | sh -s -- --no-open`):
#   --dmg       on macOS, copy Snappy from the disk image instead of running the .pkg installer
#   --tarball   on Linux, copy the tarball's files into ~/.local instead of installing a package
#   --no-open   don't open Snappy afterwards
#
# This downloads the latest release's file for this computer into a temporary folder, checks
# it against the release's SHA256SUMS, and installs it: on macOS the .pkg, into /Applications;
# on Linux the .deb or the .rpm with the system's package manager, or else the tarball's files
# into ~/.local. Run again, it updates Snappy the same way, or says it's up to date. It leaves
# a copy from Homebrew to `brew upgrade`, and says so before anything asks for a password.
#
# Written for any POSIX sh, since the command above pipes it to sh. Nothing runs before the
# last line, so a download cut short runs nothing.
set -u

# Where the releases are. Tests point it at a local copy laid out the same way.
releases="${SNAPPY_RELEASES_URL:-https://github.com/farhadzaidi/snappy/releases}"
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

say() {
    printf '%s\n' "$*"
}

fail() {
    say "$*"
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
# where they are, and waits for it to exit. Sets `was_running`.
stop_for_restart() {
    was_running=false
    pids="$(running_daemons)"
    [ -n "$pids" ] || return 0
    was_running=true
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
        stop_for_restart
        say "Copying Snappy into /Applications…"
        if ! { $as rm -rf "/Applications/.Snappy.app.new" &&
            $as ditto "$mounted/Snappy.app" "/Applications/.Snappy.app.new" &&
            $as rm -rf "$app" &&
            $as mv "/Applications/.Snappy.app.new" "$app"; }; then
            fail "Couldn't copy Snappy into /Applications."
        fi
        hdiutil detach -quiet "$mounted" && mounted=
        done_message "$installed"
        if $open; then
            say "Opening Snappy…"
            open "$app"
        elif $was_running; then
            open -g "$app" --args --background
        fi
    else
        file="Snappy-$version-macos-universal.pkg"
        download "$file"
        # The installer stops a running Snappy for a restart and starts it again itself.
        say "Installing Snappy with the macOS installer needs your password for sudo."
        sudo installer -pkg "$work/$file" -target / >/dev/null || fail "Snappy wasn't installed."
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
        stop_for_restart
        say "Copying Snappy into ~/.local…"
        # Each file is replaced by renaming over it, which a running program allows.
        for path in $(cd "$tree" && find . -type f); do
            if ! { mkdir -p "$(dirname "$prefix/$path")" &&
                cp "$tree/$path" "$prefix/$path.new" &&
                mv -f "$prefix/$path.new" "$prefix/$path"; }; then
                fail "Couldn't copy Snappy into ~/.local."
            fi
        done
        program="$prefix/bin/snappy"
    else
        # The package managers run as root, which can't always read a private folder.
        chmod 755 "$work" && chmod 644 "$work/$file"
        say "Installing the .$format needs your password for sudo."
        # Asked first, so Snappy keeps running if the password isn't given.
        sudo true || fail "Snappy wasn't installed."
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
        program=/usr/bin/snappy
    fi
    done_message "$installed"

    if [ "$format" = tarball ]; then
        if ldd "$prefix/bin/snappy-app" 2>/dev/null | grep -q 'not found'; then
            say "Snappy's window needs WebKitGTK 4.1 and GTK 3. Install them with your package manager."
        fi
        # shellcheck disable=SC2088 # the folder as people write it
        case ":$PATH:" in
            *":$prefix/bin:"*) ;;
            *) say "~/.local/bin isn't on your PATH. Add it, or log out and back in if your system adds it then, to run snappy and start it from your apps." ;;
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
    format=
    open=true
    for argument in "$@"; do
        case "$argument" in
            --dmg) format=dmg ;;
            --tarball) format=tarball ;;
            --no-open) open=false ;;
            -h | --help)
                sed -n '2,16p' "$0" 2>/dev/null | sed 's/^# \{0,1\}//'
                exit 0
                ;;
            *) fail "$argument isn't an option. Use --dmg, --tarball, --no-open, or none." ;;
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
