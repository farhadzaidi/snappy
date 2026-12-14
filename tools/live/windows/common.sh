#!/bin/bash
# Shared by the Windows scripts: the test machine they reach (tools/live/machine.sh) and the
# folder in its user's home that builds are copied into. Sourced by the other scripts.

# shellcheck source=tools/live/machine.sh
source "$(dirname "${BASH_SOURCE[0]}")/../machine.sh"
require_machine windows

# The folder, relative to the user's home for scp, and its full path for commands.
# shellcheck disable=SC2034
{
    live_folder=live
    live_path="C:\\Users\\$TEST_MACHINE_USER\\live"
}
