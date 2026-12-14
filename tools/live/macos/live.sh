#!/bin/bash
# Run the live scenarios in the macOS test VM, never on this Mac's desktop.
#
#   tools/live/macos/live.sh [scenario name prefix]
#
# Builds the signed app, the runner, and the fixture app; copies them into the Tart VM
# `snappy-macos`; grants the app Accessibility there; runs the scenarios; and copies the
# results and screenshots back to target/live/macos/out.
#
# Uninstalling takes Snappy off the Accessibility list, so the uninstalling scenarios run last,
# each on its own after granting Accessibility again, with their results in out/<scenario>.
set -euo pipefail

root="$(cd "$(dirname "$0")/../../.." && pwd)"
vm="${SNAPPY_MACOS_VM:-snappy-macos}"
tart="${TART:-$(command -v tart || echo "$HOME/.local/bin/tart")}"
stage="$root/target/live/macos"
only="${1:-}"

cd "$root"
tools/macos/bundle.sh >/dev/null
cargo build --release -p snappy-live

rm -rf "$stage"
mkdir -p "$stage/payload" "$stage/out"
cp -R dist/Snappy.app "$stage/payload/"
cp target/release/snappy-live target/release/snappy-fixture "$stage/payload/"

# The VM runs headless. Start it when it isn't running.
running="$("$tart" list --format json | python3 -c 'import json, sys; print(any(v["Name"] == sys.argv[1] and v["Running"] for v in json.load(sys.stdin)))' "$vm")"
if [[ "$running" != True ]]; then
    "$tart" run --no-graphics "$vm" >"$stage/vm.log" 2>&1 &
    "$tart" ip "$vm" --wait 180 >/dev/null
    sleep 20
fi

in_vm() { "$tart" exec "$vm" /bin/sh -c "$1"; }

# The last run's payload goes to the VM's Trash rather than being deleted, so nothing here
# deletes a folder tree inside the VM.
tar -C "$stage/payload" -cf - . | "$tart" exec -i "$vm" /bin/sh -c \
    'mkdir -p ~/.Trash && { [ ! -e ~/live ] || mv ~/live ~/.Trash/live-$(date +%s); } && mkdir -p ~/live && tar -C ~/live -xf -'

# Grant Accessibility to this exact build, matched by its code signature.
codesign -d -r- dist/Snappy.app 2>&1 | sed -n 's/^\(# \)\{0,1\}designated => //p' >"$stage/requirement.txt"
csreq -r "$stage/requirement.txt" -b "$stage/requirement.bin"
csreq="$(xxd -p "$stage/requirement.bin" | tr -d '\n')"
grant_accessibility() {
    in_vm "sudo sqlite3 '/Library/Application Support/com.apple.TCC/TCC.db' \"INSERT OR REPLACE INTO access (service, client, client_type, auth_value, auth_reason, auth_version, csreq, flags) VALUES ('kTCCServiceAccessibility', 'io.github.farhadzaidi.Snappy', 0, 2, 4, 1, X'$csreq', 0);\" && sudo killall tccd 2>/dev/null; true"
}

# System prompts left on screen would cover the test windows and catch their clicks.
in_vm "killall UserNotificationCenter 2>/dev/null; true"

live() {
    in_vm "SNAPPY_LIVE_SANDBOX=1 ~/live/snappy-live --app ~/live/Snappy.app --fixture ~/live/snappy-fixture $*"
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

in_vm 'cd ~/live/out && tar -cf - $(ls results.json *.png home/logs/*.json* */results.json */*.png */home/logs/*.json* 2>/dev/null)' |
    tar -C "$stage/out" -xf - || true
echo "Results: $stage/out/results.json and $stage/out/<uninstalling scenario>/results.json"
exit "$status"
