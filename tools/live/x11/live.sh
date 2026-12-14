#!/bin/bash
# Run the live scenarios against the X11 daemon in the Linux development container,
# never on this machine's desktop.
#
#   tools/live/x11/live.sh [scenario name prefix]
#
# In the container it builds the daemon, the runner, and the fixture app; starts the
# headless X session (x11-session.sh); runs the scenarios; and copies the results,
# screenshots, the daemon's output, and its debug log to target/live/x11/out.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/../../.." && pwd)"
results="target/live/x11/out"

if [[ "${1:-}" != --in-container ]]; then
    rm -rf "$root/$results"
    mkdir -p "$root/$results"
    status=0
    "$here/run.sh" tools/live/x11/live.sh --in-container "${1:-}" || status=$?
    echo "Results: $root/$results/results.json"
    exit "$status"
fi

# Inside the container, at the repository root. A target folder of its own keeps other
# builds in the shared volume from replacing these binaries mid-run.
only="${2:-}"
export CARGO_TARGET_DIR=/target/live
cargo build --release -p snappy -p snappy-live

# The scenarios run as a person would, not as the container's root: `snappy uninstall`
# refuses root. Root keeps the X server and its window manager; the scenarios get a D-Bus
# session of their own, as root's refuses another user.
user=snappy
bin="$(mktemp -d)"
out="$(mktemp -d)/out"
for program in snappy snappy-live snappy-fixture; do
    cp "$CARGO_TARGET_DIR/release/$program" "$bin/"
done
chown -R "$user" "$bin" "$(dirname "$out")"

status=0
SNAPPY_LIVE_SANDBOX=1 "$here/x11-session.sh" runuser -u "$user" -- dbus-run-session -- \
    "$bin/snappy-live" --app "$bin/snappy" --fixture "$bin/snappy-fixture" \
    --out "$out" ${only:+--only "$only"} || status=$?

cd "$out"
tar -cf - $(ls -d results.json *.png home/daemon.log home/logs 2>/dev/null) | tar -C "/work/$results" -xf - || true
exit "$status"
