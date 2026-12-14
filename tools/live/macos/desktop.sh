#!/bin/bash
# Run a command on the macOS test machine's desktop and wait for it. A process started over
# SSH belongs to the SSH session, which macOS may refuse the window server, screen capture,
# and privacy permissions, so the command runs as a one-time launchd agent in the logged-on
# user's GUI domain (in-session.sh), as if the user had started it.
#
#   tools/live/macos/desktop.sh '~/live/snappy-live --help' [timeout seconds]
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
# shellcheck source=tools/live/machine.sh
source "$here/../machine.sh"
require_machine macos

command="$1"
timeout="${2:-600}"
machine_ssh 'mkdir -p ~/live'
machine_copy "$here/in-session.sh" machine:live/in-session.sh
machine_ssh "/bin/bash ~/live/in-session.sh $timeout $(printf %q "$command")"
