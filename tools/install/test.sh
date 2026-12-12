#!/bin/bash
# Runs install.sh against each way it installs Snappy on Linux, in throwaway containers, never
# on this machine: the .deb on Ubuntu, the .rpm on Fedora, and the tarball into ~/.local. Each
# installs an older release, updates it to a newer one, stopping the running Snappy for a
# restart and starting it again, then finds it up to date. The script's refusals are checked
# too: as root, on a glibc older than Snappy needs, a download that doesn't match its checksum,
# and a format other than the one Snappy was installed from.
#
#   tools/install/test.sh
#
# The packages are made in a container with nfpm from packaging/linux/nfpm.yaml, as the release
# workflow makes them, from stand-ins for the two programs that note when they start and stop.
# The releases are folders laid out as GitHub's are, which SNAPPY_RELEASES_URL points the
# script at. Output goes to target/live/install/.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
# shellcheck source=tools/live/build/nfpm.sh
source "$here/../live/build/nfpm.sh"
root="$(cd "$here/../.." && pwd)"
out="$root/target/live/install"
rm -rf "$out/releases"
mkdir -p "$out/releases"
fetch_nfpm "$out/nfpm"

old=0.0.9
new="$(grep -m1 '^version' "$root/Cargo.toml" | cut -d'"' -f2)"

# In a container, as root: packages each version with nfpm (at /nfpm), from a copy of the
# repository's packaging files, into a folder laid out as a GitHub release is. The tarball holds
# the .deb's files under one folder, as the release workflow makes it.
read -r -d '' make_releases <<'MAKE' || true
set -euo pipefail
export ARCH="$(dpkg --print-architecture)" MACHINE="$(uname -m)"
for version in "$@"; do
    repo="/tmp/repo-$version"
    mkdir -p "$repo/target/release"
    cp -a /work/LICENSE.md /work/packaging /work/assets "$repo/"
    # The daemon notes each start with its arguments, and each stop for a restart.
    cat >"$repo/target/release/snappy" <<DAEMON
#!/bin/sh
# Snappy $version
echo "start \$*" >>"\$HOME/snappy-runs"
trap 'echo restart >>"\$HOME/snappy-runs"; exit 0' USR2
while :; do sleep 0.1; done
DAEMON
    printf '#!/bin/sh\n# Snappy %s\n' "$version" >"$repo/target/release/snappy-app"
    chmod 755 "$repo/target/release/snappy" "$repo/target/release/snappy-app"
    release="/releases/download/v$version"
    mkdir -p "$release"
    deb="$release/snappy-app_${version}_$ARCH.deb"
    (cd "$repo" && export VERSION="$version" &&
        /nfpm package --config packaging/linux/nfpm.yaml --packager deb --target "$deb" &&
        /nfpm package --config packaging/linux/nfpm.yaml --packager rpm \
            --target "$release/snappy-app-$version-1.$MACHINE.rpm") >/dev/null
    top="snappy-app-$version-linux-$MACHINE"
    mkdir -p "/tmp/tree-$version/$top"
    dpkg-deb --extract "$deb" "/tmp/tree-$version/$top"
    tar --create --gzip --file "$release/$top.tar.gz" --directory "/tmp/tree-$version" \
        --sort=name --owner=0 --group=0 --numeric-owner "$top"
    # Every release holds the macOS package, whose name the script reads the version from.
    : >"$release/Snappy-$version-macos-universal.pkg"
    (cd "$release" && sha256sum -- * >SHA256SUMS)
done
chown -R "$(stat -c %u:%g /releases)" /releases
MAKE

echo "Making releases $old and ${new}…"
docker run --rm --volume "$root:/work:ro" --volume "$out/nfpm:/nfpm:ro" --volume "$out/releases:/releases" \
    ubuntu:24.04 bash -c "$make_releases" _ "$old" "$new" >"$out/releases.log" 2>&1 ||
    { echo "FAIL making the releases; see $out/releases.log"; exit 1; }

# Inside each container, as root: a user who may use sudo, and stand-ins for the packages
# Snappy's depend on, so the package managers have nothing to download.
read -r -d '' prepare <<'PREPARE' || true
set -euo pipefail
useradd --create-home person
mkdir -p /etc/sudoers.d
echo 'person ALL=(ALL) NOPASSWD: ALL' >/etc/sudoers.d/person
if command -v dpkg-deb >/dev/null; then
    for dependency in libwebkit2gtk-4.1-0 libgtk-3-0; do
        mkdir -p "/tmp/$dependency/DEBIAN"
        printf 'Package: %s\nVersion: 99\nArchitecture: all\nMaintainer: none <none@example.com>\nDescription: stand-in\n' \
            "$dependency" >"/tmp/$dependency/DEBIAN/control"
        dpkg-deb --build "/tmp/$dependency" "/tmp/$dependency.deb" >/dev/null
        dpkg -i "/tmp/$dependency.deb" >/dev/null
    done
fi
if command -v rpmbuild >/dev/null; then
    for dependency in webkit2gtk4.1 gtk3; do
        printf 'Name: %s\nVersion: 99\nRelease: 1\nSummary: stand-in\nLicense: MIT\nBuildArch: noarch\n%%description\nstand-in\n%%files\n' \
            "$dependency" >"/tmp/$dependency.spec"
        rpmbuild -bb "/tmp/$dependency.spec" --define '_topdir /tmp/rpm' >/dev/null 2>&1
    done
    rpm -i --nosignature /tmp/rpm/RPMS/noarch/*.rpm
fi
PREPARE

# As the user: helpers for the checks that follow.
read -r -d '' helpers <<'HELPERS' || true
set -uo pipefail
fail() { echo "FAIL $*"; exit 1; }
# Makes `version` the latest release.
publish() {
    rm -rf /tmp/release
    mkdir -p /tmp/release/latest/download
    ln -s /releases/download /tmp/release/download
    cp "/releases/download/v$1/SHA256SUMS" /tmp/release/latest/download/
}
export SNAPPY_RELEASES_URL=file:///tmp/release
# Runs the script, as curl | sh would, and shows and keeps what it said.
install() {
    said="$(sh -s -- "$@" </work/tools/install/install.sh 2>&1)"
    status=$?
    printf '%s\n' "$said" | sed 's/^/  | /'
    return "$status"
}
says() { grep -qF -- "$1" <<<"$said" || fail "it didn't say: $1"; }
starts() { cat ~/snappy-runs 2>/dev/null | grep -c '^start'; }
runs() { [[ "$(starts)" == "$1" ]] || fail "Snappy started $(starts) times, not $1"; }
running() { pgrep -u "$(id -u)" -x snappy >/dev/null; }
wait_running() {
    for _ in $(seq 50); do running && return 0; sleep 0.1; done
    fail "Snappy isn't running"
}
no_leftovers() { ! ls -d /tmp/snappy-install.* >/dev/null 2>&1 || fail "it left its temporary folder"; }
HELPERS

# The steps every format goes through: `installed_version` prints the installed version, as
# the user, and `program` is where Snappy's program lands.
read -r -d '' upgrade <<'UPGRADE' || true
echo "== $old, with no display"
publish "$old"
install $options || fail "it didn't install $old"
says "The latest release is Snappy $old."
says "Installed Snappy $old."
says "Start Snappy from your apps, or run snappy."
[[ -z "${path_note:-}" ]] || says "$path_note"
[[ "$(installed_version)" == "$old" ]] || fail "$old isn't installed"
runs 0
no_leftovers

echo "== $new, with Snappy running"
setsid "$program" </dev/null >/dev/null 2>&1 &
wait_running
publish "$new"
DISPLAY=:0 install $options || fail "it didn't update to $new"
says "$updated"
says "Opening Snappy"
[[ "$(installed_version)" == "$new" ]] || fail "$new isn't installed"
grep -q '^restart$' ~/snappy-runs || fail "Snappy wasn't stopped for a restart"
wait_running
runs 2
grep -q "# Snappy $new" "$program" || fail "the program isn't $new's"
no_leftovers

echo "== $new again"
DISPLAY=:0 install $options || fail "the second run failed"
says "Snappy $new is already installed, the latest release."
runs 2
no_leftovers
UPGRADE

# Runs `steps` as the user in `image`, after `setup` as root.
run() {
    local name="$1" image="$2" setup="$3" steps="$4"
    echo "== $name, in $image"
    if docker run --rm --volume "$root:/work:ro" --volume "$out/releases:/releases:ro" "$image" bash -c "
        $setup
        $prepare
        su person --shell /bin/bash --command $(printf %q "old=$old; new=$new; $helpers
            $steps
            echo PASS")" >"$out/$name.log" 2>&1; then
        echo "pass $name"
    else
        echo "FAIL $name; see $out/$name.log"
        status=1
    fi
}

status=0

run deb ubuntu:24.04 "
    apt-get update -qq && apt-get install -y -qq curl sudo procps >/dev/null" "
    options=
    program=/usr/bin/snappy
    updated='Updated Snappy from $old to $new.'
    installed_version() { dpkg-query -W -f '\${Version}' snappy-app; }
    $upgrade
    echo '== an older latest release'
    publish $old
    install || fail 'the run failed'
    says 'Snappy $new is installed, which is newer than the latest release, $old.'
    [[ \"\$(installed_version)\" == $new ]] || fail 'it went back to $old'
    echo '== --tarball over the .deb'
    install --tarball && fail 'it went on with the tarball'
    says 'Snappy is installed from the .deb. Run this without --tarball to update it, or uninstall Snappy first.'
    [[ ! -e ~/.local/bin/snappy ]] || fail 'it copied the tarball anyway'"

run rpm fedora:45 "
    dnf install -y -q rpm-build sudo procps-ng >/dev/null" "
    options=
    program=/usr/bin/snappy
    updated='Updated Snappy from $old to $new.'
    installed_version() { rpm -q --qf '%{VERSION}' snappy-app; }
    $upgrade"

run tarball ubuntu:24.04 "
    apt-get update -qq && apt-get install -y -qq curl sudo procps >/dev/null" "
    options=--tarball
    updated='Updated Snappy to $new.'
    program=~/.local/bin/snappy
    installed_version() { grep -o '# Snappy .*' ~/.local/bin/snappy | cut -d' ' -f3; }
    echo '== a download that doesn'\''t match its checksum'
    publish $old
    sed -i 's/^[0-9a-f]\{8\}/00000000/' /tmp/release/latest/download/SHA256SUMS
    install --tarball && fail 'it went on with a bad download'
    says \"snappy-app-$old-linux-\$(uname -m).tar.gz doesn't match the release's SHA256SUMS, so it wasn't installed.\"
    [[ ! -e ~/.local/bin/snappy ]] || fail 'it installed a bad download'
    no_leftovers
    path_note='~/.local/bin isn'\''t on your PATH.'
    $upgrade
    [[ -e ~/.local/share/applications/io.github.farhadzaidi.Snappy.desktop ]] || fail 'the desktop entry is missing'
    ! ls ~/.local/bin/*.new >/dev/null 2>&1 || fail 'it left a half-copied file'
    echo '== $new again, with ~/.local/bin on the PATH'
    PATH=~/.local/bin:\$PATH install --tarball || fail 'the run failed'
    says 'Snappy $new is already installed, the latest release.'
    ! grep -qF 'PATH' <<<\"\$said\" || fail 'it spoke of the PATH'"

run refusals ubuntu:20.04 "
    apt-get update -qq && apt-get install -y -qq curl sudo >/dev/null" "
    publish $new
    echo '== as root'
    said=\"\$(sudo SNAPPY_RELEASES_URL=\$SNAPPY_RELEASES_URL sh /work/tools/install/install.sh 2>&1)\" && fail 'it ran as root'
    says 'Run this as yourself, not as root.'
    echo '== on glibc 2.31'
    install && fail 'it went on with an old glibc'
    [[ \"\$said\" == 'Snappy needs glibc 2.35 or later, as in Ubuntu 22.04, and this system has 2.31.' ]] ||
        fail 'it said more than that'
    says 'Snappy needs glibc 2.35 or later, as in Ubuntu 22.04, and this system has 2.31.'
    no_leftovers
    echo '== with an unknown option and the wrong format'
    install --msi && fail 'it took --msi'
    says \"--msi isn't an option. Use --dmg, --tarball, --no-open, or none.\"
    install --dmg && fail 'it took --dmg'
    says '--dmg is for macOS. On Linux, use --tarball or neither.'"

exit "$status"
