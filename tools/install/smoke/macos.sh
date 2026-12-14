#!/bin/bash
# Installs a release's macOS package on a GitHub-hosted runner, checks that a new terminal runs
# the installed Snappy as `snappy`, uninstalls it with `snappy uninstall`, and checks that the
# app, the command, and Snappy's files are gone and that uninstalling again finds nothing. Run
# by .github/workflows/install-test.yml, once for each way:
#
#   tools/install/smoke/macos.sh pkg <folder with the release's macOS files> [version]
#   tools/install/smoke/macos.sh homebrew <folder with the release's macOS files> [version]
#
# pkg runs `sudo installer -pkg`; homebrew renders packaging/homebrew/snappy.rb.template
# against the folder's disk image, in a tap of its own, and runs `brew install --cask`. The
# version is read from the files' names unless given. Nothing starts Snappy itself: --version
# and uninstall need no window server.
#
# It installs into /Applications and changes /usr/local/bin, so it refuses to run anywhere
# but a GitHub-hosted runner, which is thrown away afterwards, or a test machine, where
# tools/install/smoke/machine.sh runs it with SNAPPY_TEST_MACHINE=1.
set -euo pipefail

way="${1:-}"
folder="${2:-}"
version="${3:-}"
root="$(cd "$(dirname "$0")/../../.." && pwd)"

app=/Applications/Snappy.app
program="$app/Contents/MacOS/snappy"
command_link=/usr/local/bin/snappy
receipt=io.github.farhadzaidi.Snappy.pkg
cask=snappy
# What Snappy keeps in the home folder, which uninstalling with --delete-settings deletes.
files=("$HOME/Library/Application Support/Snappy" "$HOME/Library/Logs/Snappy")

fail() {
    echo "FAIL $*"
    exit 1
}

[[ "${GITHUB_ACTIONS:-}" == true && "${RUNNER_ENVIRONMENT:-}" == github-hosted ]] || [[ "${SNAPPY_TEST_MACHINE:-}" == 1 ]] ||
    fail "this installs Snappy for real, so it runs only on a GitHub-hosted runner or a test machine"
[[ "$way" == pkg || "$way" == homebrew ]] && [[ -d "$folder" ]] ||
    fail "usage: $0 pkg|homebrew <folder> [version]"

pkg="$(find "$folder" -name 'Snappy-*-macos-universal.pkg' | head -n 1)"
dmg="$(find "$folder" -name 'Snappy-*-macos-universal.dmg' | head -n 1)"
[[ -n "$pkg" && -n "$dmg" ]] || fail "$folder doesn't hold the .pkg and the .dmg"
named="$(basename "$pkg" | sed 's/^Snappy-\(.*\)-macos-universal\.pkg$/\1/')"
version="${version:-$named}"
[[ "$named" == "$version" ]] || fail "the packages are $named's, not $version's"

# Runs $1 in a new login shell with nothing of this one's environment, as a new Terminal
# window does: its PATH comes from /etc/paths and the shell's own startup files. Homebrew's
# bin folder isn't in /etc/paths, so for Homebrew the runner's own PATH comes along.
in_new_shell() {
    if [[ "$way" == homebrew ]]; then
        env -i HOME="$HOME" USER="$USER" PATH="$PATH" /bin/zsh -lc "$1"
    else
        env -i HOME="$HOME" USER="$USER" /bin/zsh -lc "$1"
    fi
}

# Where a new terminal finds snappy: /usr/local/bin for the .pkg, Homebrew's bin for the cask.
expected_command() {
    if [[ "$way" == homebrew ]]; then
        echo "$(brew --prefix)/bin/snappy"
    else
        echo "$command_link"
    fi
}

install_pkg() {
    echo "== Installing $(basename "$pkg")"
    sudo installer -pkg "$pkg" -target / || fail "the installer failed"
    [[ "$(readlink "$command_link")" == "$program" ]] || fail "$command_link doesn't link to $program"
    pkgutil --pkg-info "$receipt" >/dev/null || fail "there's no receipt"
}

install_cask() {
    echo "== Installing the cask, from $(basename "$dmg")"
    local tap=snappy-test/local sum
    sum="$(shasum -a 256 "$dmg" | cut -d' ' -f1)"
    brew tap-new --no-git "$tap" >/dev/null
    local casks
    casks="$(brew --repository "$tap")/Casks"
    mkdir -p "$casks"
    # The release's cask, with its download from this folder rather than GitHub.
    sed -e "s/@VERSION@/$version/" -e "s/@SHA256_MACOS_DMG@/$sum/" \
        -e "s#^  url .*#  url \"file://$(cd "$(dirname "$dmg")" && pwd)/$(basename "$dmg")\"#" \
        "$root/packaging/homebrew/snappy.rb.template" >"$casks/$cask.rb"
    brew install --cask "$tap/$cask" || fail "brew couldn't install the cask"
    # A dry run's app is signed ad hoc and not notarized, which Gatekeeper refuses to run once
    # Homebrew has quarantined it; a release's is notarized.
    xattr -dr com.apple.quarantine "$app" 2>/dev/null || true
}

check_installed() {
    echo "== Checking snappy in a new shell"
    local found said
    found="$(in_new_shell 'command -v snappy')" || fail "a new shell doesn't find snappy"
    [[ "$found" == "$(expected_command)" ]] || fail "a new shell runs $found, not $(expected_command)"
    [[ "$(realpath "$found")" == "$(realpath "$program")" ]] || fail "snappy is $(realpath "$found"), not $program"
    said="$(in_new_shell 'snappy --version')" || fail "snappy --version failed: $said"
    [[ "$said" == "Snappy $version" ]] || fail "snappy --version says \"$said\", not \"Snappy $version\""
    echo "$found: $said"
}

uninstall() {
    echo "== snappy uninstall --yes --delete-settings"
    # Some of what Snappy keeps, as a run leaves it.
    mkdir -p "${files[@]}"
    echo '{}' >"${files[0]}/settings.json"
    "$program" uninstall --yes --delete-settings </dev/null || fail "snappy uninstall failed"
}

check_removed() {
    echo "== Checking nothing is left"
    [[ ! -e "$app" ]] || fail "$app is still there"
    [[ ! -e "$command_link" && ! -L "$command_link" ]] || fail "$command_link is still there"
    [[ ! -e "$(expected_command)" && ! -L "$(expected_command)" ]] || fail "$(expected_command) is still there"
    ! pkgutil --pkg-info "$receipt" >/dev/null 2>&1 || fail "the receipt is still there"
    [[ ! -d "$(brew --prefix)/Caskroom/$cask" ]] || fail "Homebrew still lists the cask"
    local file
    for file in "${files[@]}"; do
        [[ ! -e "$file" ]] || fail "$file is still there"
    done
    ! in_new_shell 'command -v snappy' >/dev/null || fail "a new shell still finds snappy"

    echo "== Uninstalling again"
    local said
    said="$(bash "$root/tools/uninstall/uninstall.sh" --yes --delete-settings </dev/null 2>&1)" ||
        fail "the second uninstall failed: $said"
    echo "$said"
    [[ "$said" == "Snappy isn't installed." ]] || fail "the second uninstall found something"
}

if [[ "$way" == pkg ]]; then
    install_pkg
else
    install_cask
fi
check_installed
uninstall
check_removed
echo "PASS $way"
