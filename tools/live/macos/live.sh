#!/bin/bash
# Run the live scenarios on the macOS test machine, never on the desktop you work at.
#
#   tools/live/macos/live.sh [scenario name prefix]
#
# Builds the signed app, the runner, and the fixture app; copies them onto the machine; grants
# the app Accessibility there; runs the scenarios on its desktop; and copies the results and
# screenshots back to target/live/macos/out.
#
# Uninstalling takes Snappy off the Accessibility list, so the uninstalling scenarios run last,
# each on its own after granting Accessibility again, with their results in out/<scenario>.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
# shellcheck source=tools/live/machine.sh
source "$here/../machine.sh"
require_machine macos
stage="$root/target/live/macos"
only="${1:-}"

cd "$root"
tools/macos/bundle.sh >/dev/null
cargo build --release -p snappy-live

mkdir -p "$stage"
# The stage's own files, by name, so nothing here deletes a folder tree.
mv "$stage/payload" "$stage/payload.old.$$" 2>/dev/null || true
mv "$stage/out" "$stage/out.old.$$" 2>/dev/null || true
mkdir -p "$stage/payload" "$stage/out"
cp -R dist/Snappy.app "$stage/payload/"
cp target/release/snappy-live target/release/snappy-fixture "$stage/payload/"

machine_ssh 'sw_vers -productVersion && csrutil status' || true

# The last run's payload goes to the machine's Trash rather than being deleted, so nothing
# here deletes a folder tree on the machine.
tar -C "$stage/payload" -cf - . | machine_ssh \
    'mkdir -p ~/.Trash && { [ ! -e ~/live ] || mv ~/live ~/.Trash/live-$(date +%s); } && mkdir -p ~/live && tar -C ~/live -xf -'

# Grant Accessibility to this exact build, matched by its code signature. Writing the system
# TCC database needs System Integrity Protection off and sudo without a password.
codesign -d -r- dist/Snappy.app 2>&1 | sed -n 's/^\(# \)\{0,1\}designated => //p' >"$stage/requirement.txt"
csreq -r "$stage/requirement.txt" -b "$stage/requirement.bin"
csreq="$(xxd -p "$stage/requirement.bin" | tr -d '\n')"
# The runner sends keys and clicks, which WindowServer drops unless the program sending them may
# post events (kTCCServicePostEvent), so it gets that and Accessibility too, by its path.
grant_accessibility() {
    machine_ssh "sudo sqlite3 '/Library/Application Support/com.apple.TCC/TCC.db' \"INSERT OR REPLACE INTO access (service, client, client_type, auth_value, auth_reason, auth_version, csreq, flags) VALUES ('kTCCServiceAccessibility', 'io.github.farhadzaidi.Snappy', 0, 2, 4, 1, X'$csreq', 0), ('kTCCServiceAccessibility', '/Users/$TEST_MACHINE_USER/live/snappy-live', 1, 2, 4, 1, NULL, 0), ('kTCCServicePostEvent', '/Users/$TEST_MACHINE_USER/live/snappy-live', 1, 2, 4, 1, NULL, 0);\" && sudo killall tccd 2>/dev/null; true"
}

# System prompts left on screen would cover the test windows and catch their clicks.
machine_ssh "killall UserNotificationCenter 2>/dev/null; true"

live() {
    "$here/desktop.sh" "SNAPPY_LIVE_SANDBOX=1 ~/live/snappy-live --app ~/live/Snappy.app --fixture ~/live/snappy-fixture $*" 1800
}

status=0
if [[ "$only" != uninstalling* ]]; then
    grant_accessibility
    live --out "~/live/out" ${only:+--only "$only"} --skip uninstalling || status=1
fi

for scenario in uninstalling_quits uninstalling_after_a_crash; do
    [[ -z "$only" || "$scenario" == "$only"* || "$only" == "$scenario"* ]] || continue
    echo "== $scenario"
    grant_accessibility
    live --out "~/live/out/$scenario" --only "$scenario" || status=1
done

# sh, not the login shell: zsh, macOS's, stops at a pattern that matches nothing.
machine_ssh "sh -c 'cd ~/live/out && tar -cf - \$(ls results.json *.png home/logs/*.json* */results.json */*.png */home/logs/*.json* 2>/dev/null)'" |
    tar -C "$stage/out" -xf - || true
echo "Results: $stage/out/results.json and $stage/out/<uninstalling scenario>/results.json"
exit "$status"
