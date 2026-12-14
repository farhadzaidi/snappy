#!/bin/bash
# How the macOS and Windows scripts reach the test machine they run on: a VM or a spare
# computer, never the one you work at. Sourced by the scripts in tools/live/macos and
# tools/live/windows. The machine is named by these settings:
#
#   TEST_MACHINE_HOST          its address
#   TEST_MACHINE_PORT          its SSH port (22)
#   TEST_MACHINE_USER          the user to log in as, who must be logged on to its desktop
#   TEST_MACHINE_KEY           the private key that user accepts
#   TEST_MACHINE_OS            macos or windows, checked against the script's
#   TEST_MACHINE_KNOWN_HOSTS   where its host key is kept (target/live/known_hosts)
#
# docs/sandboxes.md says what each machine needs.

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"

# Ends the script unless the settings name a machine running the given OS.
require_machine() {
    local os="$1" name
    for name in TEST_MACHINE_HOST TEST_MACHINE_USER TEST_MACHINE_KEY TEST_MACHINE_OS; do
        if [[ -z "${!name:-}" ]]; then
            echo "Set $name to name the test machine. docs/sandboxes.md lists the settings." >&2
            exit 1
        fi
    done
    if [[ "$TEST_MACHINE_OS" != "$os" ]]; then
        echo "This script runs on a $os test machine, and TEST_MACHINE_OS is $TEST_MACHINE_OS." >&2
        exit 1
    fi
    [[ -f "$TEST_MACHINE_KEY" ]] || { echo "No SSH key at $TEST_MACHINE_KEY (TEST_MACHINE_KEY)." >&2; exit 1; }
    known_hosts="${TEST_MACHINE_KNOWN_HOSTS:-$root/target/live/known_hosts}"
    mkdir -p "$(dirname "$known_hosts")"
}

ssh_options() {
    printf '%s\n' \
        -i "$TEST_MACHINE_KEY" \
        -p "${TEST_MACHINE_PORT:-22}" \
        -o IdentitiesOnly=yes \
        -o BatchMode=yes \
        -o StrictHostKeyChecking=accept-new \
        -o "UserKnownHostsFile=$known_hosts" \
        -o ConnectTimeout=10 \
        -o ServerAliveInterval=15 \
        -o LogLevel=ERROR
}

# Runs a command on the test machine, in an SSH session: no desktop.
# shellcheck disable=SC2029
machine_ssh() {
    local options=()
    while IFS= read -r line; do options+=("$line"); done < <(ssh_options)
    ssh "${options[@]}" "$TEST_MACHINE_USER@$TEST_MACHINE_HOST" "$@"
}

# Copies files with scp. A path starting with `machine:` is on the test machine, relative to
# the user's home folder unless absolute.
machine_copy() {
    local options=() args=() arg
    while IFS= read -r line; do
        # scp names the port with -P where ssh uses -p.
        [[ "$line" == -p ]] && line=-P
        options+=("$line")
    done < <(ssh_options)
    for arg in "$@"; do
        case "$arg" in
            machine:*) args+=("$TEST_MACHINE_USER@$TEST_MACHINE_HOST:${arg#machine:}") ;;
            *) args+=("$arg") ;;
        esac
    done
    scp -q "${options[@]}" "${args[@]}"
}
