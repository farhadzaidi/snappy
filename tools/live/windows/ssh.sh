#!/bin/bash
# Run a command on the Windows test machine, or open a shell with no arguments. The remote
# shell is Windows PowerShell. This is an SSH session, with no desktop; desktop.sh runs a
# command on the desktop.
#
#   tools/live/windows/ssh.sh "Get-ComputerInfo | Select OsName, OsArchitecture"
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
# shellcheck source=tools/live/windows/common.sh
source "$here/common.sh"

if [[ $# -eq 0 ]]; then
    options=()
    while IFS= read -r line; do options+=("$line"); done < <(ssh_options)
    exec ssh -t "${options[@]}" "$TEST_MACHINE_USER@$TEST_MACHINE_HOST"
fi
machine_ssh "$@"
