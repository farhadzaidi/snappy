#!/bin/bash
# Runs uninstall.sh, and through it `snappy uninstall`, against each way Snappy is installed
# on Linux, in throwaway containers, never on this machine: the .deb on Ubuntu, the .rpm on
# Fedora, and copies of the tarball in ~/.local and /usr/local. Each is run twice, keeping the
# settings and with --delete-settings, and checks the package or copy is gone, Snappy's other
# files with it, the settings kept or deleted, and that a second run finds nothing to remove.
# First, with a window Snappy hid that it can't bring back, each checks it stops and removes
# nothing, unless given --force, and with Open at login it can't remove, that the program stays.
# The copy in ~/.local also has the lines install.sh adds to put ~/.local/bin on the PATH, which
# have to go, and only they, both through `snappy uninstall` and, with the copy already deleted,
# through the script alone.
#
#   tools/uninstall/test.sh
#
# The daemon is built in the live suites' build container. The packages, made with nfpm from
# packaging/linux/nfpm.yaml as the release workflow makes them, hold it beside a stand-in for
# the app, which the script never runs, and are installed without their dependencies, which
# the script never needs. The copies are the .deb's files. Output goes to target/live/uninstall/.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
# shellcheck source=tools/live/build/build.sh
source "$here/../live/build/build.sh"
# shellcheck source=tools/live/build/nfpm.sh
source "$here/../live/build/nfpm.sh"
root="$(cd "$here/../.." && pwd)"
out="$root/target/live/uninstall"
mkdir -p "$out"
fetch_nfpm "$out/nfpm"

echo "Building the daemon…"
build_in_container '
    cargo build -p snappy --bin snappy
    mkdir -p /work/target/live/uninstall/bin
    cp /target/debug/snappy /work/target/live/uninstall/bin/'

# Inside each container, as root: lays out the packaging files from the repository at /work
# with the daemon and the stand-in where nfpm.yaml finds the programs, adds a user who may use
# sudo, and runs the checks as that user. `package deb` or `package rpm` makes that package,
# as /tmp/snappy-app.deb or .rpm.
read -r -d '' prepare <<'PREPARE' || true
set -euo pipefail
pkg=/tmp/pkg
mkdir -p "$pkg/target/release"
cp -a /work/LICENSE /work/NOTICE /work/THIRD-PARTY-NOTICES.md /work/packaging /work/assets "$pkg/"
install -m755 /work/target/live/uninstall/bin/snappy "$pkg/target/release/snappy"
printf '#!/bin/sh\nexit 1\n' >"$pkg/target/release/snappy-app"
chmod 755 "$pkg/target/release/snappy-app"
package() {
    (cd "$pkg" && VERSION="$version" ARCH="$(uname -m | sed 's/x86_64/amd64/; s/aarch64/arm64/')" \
        /work/target/live/uninstall/nfpm package --config packaging/linux/nfpm.yaml --packager "$1" \
        --target "/tmp/snappy-app.$1" >/dev/null)
}
useradd --create-home person
mkdir -p /etc/sudoers.d
echo 'person ALL=(ALL) NOPASSWD: ALL' >/etc/sudoers.d/person
PREPARE

# As the user: Snappy's files as a run leaves them, then the script, then the checks.
read -r -d '' check <<'CHECK' || true
set -uo pipefail
fail() { echo "FAIL $*"; exit 1; }
eval "$(grep -E '^(posix|fish)_path_line=' /work/tools/install/install.sh)"
home_copy=false
[[ -x ~/.local/bin/snappy ]] && home_copy=true
# The lines install.sh adds for a copy in ~/.local, beside the person's own.
leave_path_lines() {
    printf 'export EDITOR=vi\n%s\nalias ll="ls -l"\n' "$posix_path_line" >~/.bashrc
    mkdir -p ~/.config/fish/conf.d
    printf '%s\n' "$fish_path_line" >~/.config/fish/conf.d/snappy.fish
}
path_lines_gone() {
    [[ "$(cat ~/.bashrc)" == $'export EDITOR=vi\nalias ll="ls -l"' ]] || fail "~/.bashrc isn't as it was: $(cat ~/.bashrc)"
    [[ ! -e ~/.config/fish/conf.d/snappy.fish ]] || fail "the fish file is still there"
}
leave_files() {
    mkdir -p ~/.config/snappy ~/.local/state/snappy/logs ~/.config/autostart \
        ~/.local/share/gnome-shell/extensions/snappy@farhadzaidi.github.io \
        ~/.local/share/io.github.farhadzaidi.Snappy.App
    echo '{}' >~/.config/snappy/settings.json
    echo '{}' >~/.local/state/snappy/logs/drops.json
    printf '[Desktop Entry]\nExec="/usr/bin/snappy" --background\n' >~/.config/autostart/snappy.desktop
    echo '{}' >~/.local/share/gnome-shell/extensions/snappy@farhadzaidi.github.io/metadata.json
    if $home_copy; then leave_path_lines; fi
}
gone() {
    local path
    for path in "$@"; do [[ ! -e "$path" ]] || fail "$path is still there"; done
}
leave_files
echo "== --help, run as the README runs it"
said="$(bash -c "$(cat /work/tools/uninstall/uninstall.sh)" _ --help)" || fail "--help failed"
grep -qF -- "--delete-settings   delete Snappy's settings too" <<<"$said" || fail "--help didn't say the options: $said"
installed || fail "--help removed the program"
echo "== without a terminal to ask in"
said="$(bash /work/tools/uninstall/uninstall.sh </dev/null)" && fail "it went on without asking: $said"
echo "$said"
grep -q "There's no terminal to ask in." <<<"$said" || fail "it didn't say why it stopped"
[[ -e ~/.config/snappy/settings.json && -e ~/.local/state/snappy ]] || fail "it removed something without asking"
installed || fail "it removed the program without asking"

echo "== with a window Snappy hid still hidden"
journal=~/.local/state/snappy/workspace-journal.json
journal_text='{"version": 1, "windows": [{"key": {"pid": 4194304, "launchTime": 0, "window": "1"},
    "workspaceId": "1", "frame": {"x": 0, "y": 0, "width": 800, "height": 600},
    "parkedOrigin": {"x": -30000, "y": 0}}]}'
echo "$journal_text" >"$journal"
said="$(bash /work/tools/uninstall/uninstall.sh --yes)" && fail "it went on with a window hidden: $said"
echo "$said"
grep -q "Some windows Snappy hid couldn't be brought back." <<<"$said" || fail "it didn't say a window is hidden"
grep -q "Open Snappy, quit it from its menu, then run this again." <<<"$said" || fail "it didn't say what to do"
[[ -e "$journal" && -e ~/.config/autostart/snappy.desktop ]] || fail "it removed something with a window hidden"
installed || fail "it removed the program with a window hidden"
# As Snappy does once it has brought the window back.
rm "$journal"

echo "== with Open at login it can't remove"
chmod a-w ~/.config/autostart
said="$(bash /work/tools/uninstall/uninstall.sh --yes)" && fail "it said it finished with Open at login left: $said"
chmod u+w ~/.config/autostart
echo "$said"
grep -q "Snappy is still installed, so you can run this again." <<<"$said" || fail "it didn't say the program stays"
[[ -e ~/.config/autostart/snappy.desktop ]] || fail "Open at login is gone after all"
installed || fail "it removed the program with Open at login left"
leave_files

if [[ "$mode" == delete ]]; then
    echo "== uninstalling with --delete-settings, and --force with a window still hidden"
    echo "$journal_text" >"$journal"
    bash /work/tools/uninstall/uninstall.sh --yes --delete-settings --force || fail "it didn't finish"
    gone ~/.config/snappy
else
    echo "== uninstalling, keeping the settings"
    bash /work/tools/uninstall/uninstall.sh --yes || fail "it didn't finish"
    [[ -e ~/.config/snappy/settings.json ]] || fail "the settings are gone"
fi
gone ~/.local/state/snappy ~/.config/autostart/snappy.desktop \
    ~/.local/share/gnome-shell/extensions/snappy@farhadzaidi.github.io ~/.local/share/io.github.farhadzaidi.Snappy.App
installed && fail "Snappy is still installed"
if $home_copy; then path_lines_gone; fi

echo "== again, with nothing installed"
said="$(bash /work/tools/uninstall/uninstall.sh --yes --delete-settings)" || fail "the second run failed: $said"
echo "$said"
grep -q "Snappy isn't installed." <<<"$said" || fail "the second run didn't say Snappy isn't installed"
gone ~/.config/snappy

if $home_copy; then
    echo "== the PATH lines of a copy deleted by hand"
    leave_path_lines
    said="$(bash /work/tools/uninstall/uninstall.sh --yes)" || fail "the run failed: $said"
    echo "$said"
    grep -qF "Took ~/.local/bin off the PATH in $HOME/.bashrc." <<<"$said" || fail "it didn't say it took the line out"
    path_lines_gone
fi
echo "PASS"
CHECK

# Runs the checks in `image` for one way of installing, once keeping the settings and once
# deleting them: `install` installs it as root, and `installed`, as the user, says whether
# it's still there.
run() {
    local name="$1" image="$2" install="$3" installed="$4" mode
    for mode in keep delete; do
        echo "== $name, $mode settings, in $image"
        if docker run --rm --volume "$root:/work:ro" "$image" bash -c "
            version=$version
            $prepare
            $install
            su person --shell /bin/bash --command $(printf %q "mode=$mode; installed() { $installed; }; $check")" \
            >"$out/$name-$mode.log" 2>&1; then
            echo "pass $name, $mode settings"
        else
            echo "FAIL $name, $mode settings; see $out/$name-$mode.log"
            status=1
        fi
    done
}

version="$(grep -m1 '^version' "$root/Cargo.toml" | cut -d'"' -f2)"
status=0

run deb ubuntu:24.04 "
    apt-get update -qq && apt-get install -y -qq sudo >/dev/null
    package deb
    dpkg --force-depends -i /tmp/snappy-app.deb" \
    "dpkg-query -W snappy-app >/dev/null 2>&1 && [[ -e /usr/bin/snappy ]]"

run rpm fedora:45 "
    dnf install -y -q sudo util-linux >/dev/null
    package rpm
    rpm -i --nodeps --nosignature /tmp/snappy-app.rpm" \
    "rpm -q snappy-app >/dev/null 2>&1"

run home-copy ubuntu:24.04 "
    apt-get update -qq && apt-get install -y -qq sudo >/dev/null
    package deb
    mkdir -p /tmp/tree /home/person/.local && dpkg-deb --extract /tmp/snappy-app.deb /tmp/tree
    cp -a /tmp/tree/usr/. /home/person/.local/ && chown -R person: /home/person/.local" \
    "[[ -e ~/.local/bin/snappy || -e ~/.local/share/applications/io.github.farhadzaidi.Snappy.desktop ]]"

run system-copy ubuntu:24.04 "
    apt-get update -qq && apt-get install -y -qq sudo >/dev/null
    package deb
    mkdir -p /tmp/tree && dpkg-deb --extract /tmp/snappy-app.deb /tmp/tree
    cp -a /tmp/tree/usr/. /usr/local/" \
    "[[ -e /usr/local/bin/snappy || -e /usr/local/share/licenses/snappy-app ]]"

exit "$status"
