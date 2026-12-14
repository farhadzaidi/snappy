#!/bin/bash
# Runs the install test's smoke script on a test machine (tools/live/machine.sh names it)
# instead of a GitHub-hosted runner: copies the script, the files it reads, and a Release run's
# packages onto the machine, and runs it there with SNAPPY_TEST_MACHINE=1. On Windows it runs
# on the desktop, as a person's install would.
#
#   tools/install/smoke/machine.sh pkg|homebrew <folder with the release's macOS files> [version]
#   tools/install/smoke/machine.sh msi|setup <folder with the release's Windows files> [version]
#
# Get a Release run's packages with `gh run download <run ID> --dir <folder>`. The script
# installs Snappy for real, so use a machine you can throw away or reset afterwards.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
# shellcheck source=tools/live/machine.sh
source "$here/../../live/machine.sh"

way="${1:-}"
folder="${2:-}"
version="${3:-}"
[[ -d "$folder" ]] || { echo "Usage: $0 pkg|homebrew|msi|setup <folder> [version]" >&2; exit 2; }

case "$way" in
    pkg | homebrew)
        require_machine macos
        stage="$(mktemp -d)"
        trap 'rm -f "$stage/smoke.tar"; rmdir "$stage"' EXIT
        # The repository's files the script reads, laid out as in the repository, and the packages.
        tar -C "$root" -cf "$stage/smoke.tar" tools/install/smoke/macos.sh tools/uninstall/uninstall.sh packaging/homebrew
        machine_ssh 'mkdir -p ~/.Trash && { [ ! -e ~/smoke ] || mv ~/smoke ~/.Trash/smoke-$(date +%s); } && mkdir -p ~/smoke/packages'
        machine_ssh 'tar -C ~/smoke -xf -' <"$stage/smoke.tar"
        find "$folder" -name 'Snappy-*-macos-*' -type f -exec cp {} "$stage/" \;
        for file in "$stage"/Snappy-*; do
            machine_copy "$file" machine:smoke/packages/
            rm -f "$file"
        done
        # An SSH command's shell reads no startup files, so it lacks Homebrew's PATH a terminal has.
        machine_ssh "for brew in /opt/homebrew/bin/brew /usr/local/bin/brew; do [ -x \$brew ] && eval \"\$(\$brew shellenv)\" && break; done; cd ~/smoke && SNAPPY_TEST_MACHINE=1 bash tools/install/smoke/macos.sh $way packages $version"
        ;;
    msi | setup)
        require_machine windows
        smoke='C:\Users\'"$TEST_MACHINE_USER"'\smoke'
        machine_ssh "if (Test-Path '$smoke') { Rename-Item '$smoke' \"smoke-\$(Get-Date -Format yyyyMMddHHmmss)\" }; New-Item -ItemType Directory -Force -Path '$smoke\\tools\\install\\smoke', '$smoke\\tools\\uninstall', '$smoke\\packages' | Out-Null"
        machine_copy "$here/windows.ps1" machine:smoke/tools/install/smoke/
        machine_copy "$root/tools/uninstall/uninstall.ps1" machine:smoke/tools/uninstall/
        while IFS= read -r file; do
            machine_copy "$file" machine:smoke/packages/
        done < <(find "$folder" -type f \( -name 'Snappy-*-windows-*.msi' -o -name 'Snappy-*-windows-*-setup.exe' \))
        # desktop.sh runs commands from the live folder.
        "$here/../../live/windows/desktop.sh" \
            "powershell -NoProfile -ExecutionPolicy Bypass -Command \"\$env:SNAPPY_TEST_MACHINE = '1'; & '$smoke\\tools\\install\\smoke\\windows.ps1' -Package $way -Folder '$smoke\\packages'${version:+ -Version $version}; exit \$LASTEXITCODE\"" 900
        ;;
    *)
        echo "Usage: $0 pkg|homebrew|msi|setup <folder> [version]" >&2
        exit 2
        ;;
esac
