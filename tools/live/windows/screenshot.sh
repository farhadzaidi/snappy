#!/bin/bash
# Save what the Windows test machine's desktop shows as a PNG.
#
#   tools/live/windows/screenshot.sh [file, default target/live/windows/screen.png]
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
# shellcheck source=tools/live/windows/common.sh
source "$here/common.sh"

file="${1:-$root/target/live/windows/screen.png}"
mkdir -p "$(dirname "$file")"
machine_ssh "New-Item -ItemType Directory -Force -Path '$live_path' | Out-Null"
machine_copy "$here/screenshot.ps1" "machine:$live_folder/screenshot.ps1"
"$here/desktop.sh" 'powershell -NoProfile -ExecutionPolicy Bypass -File screenshot.ps1 screen.png' 60 >/dev/null
machine_copy "machine:$live_folder/screen.png" "$file"
echo "$file"
