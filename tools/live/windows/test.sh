#!/bin/bash
# Build the Windows adapter's tests on this computer and run them on the Windows test
# machine's desktop: the unit tests and the integration tests, which only run there.
#
#   tools/live/windows/test.sh [test name filter]
#
# Cross-compiles with cargo-xwin for the machine's architecture (TEST_MACHINE_ARCH: arm64,
# the default, or x64), copies the test programs onto the machine, and runs them one test at
# a time, since they share one screen and keyboard.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
# shellcheck source=tools/live/windows/common.sh
source "$here/common.sh"
filter="${1:-}"
case "${TEST_MACHINE_ARCH:-arm64}" in
    arm64) target=aarch64-pc-windows-msvc ;;
    x64) target=x86_64-pc-windows-msvc ;;
    *) echo "TEST_MACHINE_ARCH is arm64 or x64." >&2; exit 1 ;;
esac

cd "$root"
programs="$(cargo xwin test -p snappy-windows --target "$target" --no-run --message-format json 2>/dev/null |
    python3 -I -c '
import json, sys
for line in sys.stdin:
    message = json.loads(line)
    if message.get("reason") == "compiler-artifact" and message.get("executable") and message["profile"]["test"]:
        print(message["executable"])
')"
[[ -n "$programs" ]] || { echo "The tests didn't build." >&2; exit 1; }

machine_ssh "New-Item -ItemType Directory -Force -Path '$live_path' | Out-Null"
commands=()
while IFS= read -r program; do
    name="$(basename "$program")"
    machine_copy "$program" "machine:$live_folder/$name"
    commands+=("$name --test-threads=1 $filter")
done <<<"$programs"

status=0
for command in "${commands[@]}"; do
    echo "== $command"
    "$here/desktop.sh" "$command" || status=$?
done
exit "$status"
