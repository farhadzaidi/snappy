#!/bin/bash
# Run the live scenarios against the Windows daemon on the Windows test machine, never on
# the desktop you work at.
#
#   tools/live/windows/live.sh [scenario name prefix]
#
# Cross-compiles the daemon, the runner, and the fixture app with cargo-xwin for the
# machine's architecture (TEST_MACHINE_ARCH: arm64, the default, or x64); copies them onto
# the machine; runs the scenarios on its desktop; and copies the results, screenshots, the
# daemon's output, and its debug log to target/live/windows/out.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
# shellcheck source=tools/live/windows/common.sh
source "$here/common.sh"
only="${1:-}"
results="$root/target/live/windows/out"
case "${TEST_MACHINE_ARCH:-arm64}" in
    arm64) target=aarch64-pc-windows-msvc ;;
    x64) target=x86_64-pc-windows-msvc ;;
    *) echo "TEST_MACHINE_ARCH is arm64 or x64." >&2; exit 1 ;;
esac

cd "$root"
cargo xwin build --release --target "$target" -p snappy -p snappy-live

# The last run's results are moved aside rather than deleted, so nothing here deletes a
# folder tree on the machine.
machine_ssh "New-Item -ItemType Directory -Force -Path '$live_path' | Out-Null; if (Test-Path '$live_path\\out') { Rename-Item '$live_path\\out' \"out-\$(Get-Date -Format yyyyMMddHHmmss)\" }; exit 0"
for program in snappy snappy-live snappy-fixture; do
    machine_copy "target/$target/release/$program.exe" "machine:$live_folder/$program.exe"
done

status=0
"$here/desktop.sh" "snappy-live.exe --app $live_path\\snappy.exe --fixture $live_path\\snappy-fixture.exe --out $live_path\\out${only:+ --only $only}" 900 ||
    status=$?

mkdir -p "$results"
find "$results" -mindepth 1 -maxdepth 1 -type f -delete
machine_copy -r "machine:$live_folder/out/." "$results" || true
echo "Results: $results/results.json"
exit "$status"
