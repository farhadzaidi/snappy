#!/bin/bash
# Copy files into or out of the Windows test machine over SSH. A path starting with `machine:`
# is on the machine, relative to the user's home folder unless absolute.
#
#   tools/live/windows/copy.sh target/app.exe machine:live/      # onto the machine
#   tools/live/windows/copy.sh -r machine:live/out target/out     # off the machine
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
# shellcheck source=tools/live/windows/common.sh
source "$here/common.sh"

machine_copy "$@"
