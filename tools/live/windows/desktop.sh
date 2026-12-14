#!/bin/bash
# Run a command on the Windows test machine's desktop and wait for it. Programs started over
# SSH run in a session with no desktop, so this runs the command as a one-time scheduled task
# with the logged-on user's interactive token (desktop.ps1), collects its output from a file,
# and exits with its exit code. The SSH user must be the one logged on to the desktop.
#
#   tools/live/windows/desktop.sh 'snappy-windows-tests.exe --test-threads=1' [timeout seconds]
#
# The command runs with cmd.exe in the live folder, the one other scripts copy builds into,
# with SNAPPY_WINDOWS_TEST=1 and SNAPPY_LIVE_SANDBOX=1 set for the tests and the live runner.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
# shellcheck source=tools/live/windows/common.sh
source "$here/common.sh"

command="$1"
timeout="${2:-600}"
# Each run gets its own output files: a program the command starts in the background, such
# as Snappy itself, keeps the redirected output open and would block the next run's.
run="task-$(date +%s)-$$"

script="$(mktemp)"
trap 'rm -f "$script"' EXIT
printf '@echo off\r\ncd /d %s\r\nset SNAPPY_WINDOWS_TEST=1\r\nset SNAPPY_LIVE_SANDBOX=1\r\n%s > %s.out 2>&1\r\necho %%ERRORLEVEL%% > %s.done\r\n' \
    "$live_path" "$command" "$run" "$run" >"$script"

machine_ssh "New-Item -ItemType Directory -Force -Path '$live_path' | Out-Null; Remove-Item -ErrorAction Ignore '$live_path\\task-*.out', '$live_path\\task-*.done'; exit 0"
machine_copy "$script" "machine:$live_folder/$run.cmd"
machine_copy "$here/desktop.ps1" "machine:$live_folder/desktop.ps1"

status=0
# Windows runs no scripts by default; this session allows them for itself.
machine_ssh "Set-ExecutionPolicy -Scope Process Bypass -Force; & '$live_path\\desktop.ps1' -Script '$live_path\\$run.cmd' -Seconds $timeout; exit \$LASTEXITCODE" || status=$?
machine_ssh "Get-Content -Raw -ErrorAction Ignore '$live_path\\$run.out'; Remove-Item -ErrorAction Ignore '$live_path\\$run.cmd'" || true
if [[ "$status" == 124 ]]; then
    echo "The desktop task didn't finish within $timeout seconds." >&2
    exit 124
fi
# The command's own exit code, which the task wrote; the task's result when it wrote none.
code="$(machine_ssh "if (Test-Path '$live_path\\$run.done') { (Get-Content '$live_path\\$run.done').Trim() }" | tr -d '\r')"
exit "${code:-$((status == 0 ? 1 : status))}"
