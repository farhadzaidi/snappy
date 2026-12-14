#!/bin/bash
# Runs on the macOS test machine, copied there by desktop.sh: runs a command in the logged-in
# user's desktop session, waits for it, prints what it wrote, and exits with its exit code.
#
#   bash in-session.sh <timeout seconds> <command>
#
# A process started over SSH belongs to the SSH session, not the desktop's: macOS may refuse it
# the screen, the window server, or privacy permissions. So the command runs as a one-time
# launchd agent in the user's GUI domain, as if the user had started it. Bootstrapping into
# that domain needs sudo.
set -euo pipefail

timeout="$1"
command="$2"
uid="$(id -u)"
id="$(date +%s)-$$"
label="io.github.farhadzaidi.Snappy.live.$id"
work="$HOME/live/session"
mkdir -p "$work"
out="$work/desktop-$id.out"
done_file="$work/desktop-$id.done"
plist="$work/desktop-$id.plist"
script="$work/desktop-$id.sh"

printf '#!/bin/bash\ncd "$HOME"\n%s\n' "$command" >"$script"
chmod 755 "$script"
cat >"$plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>$label</string>
  <key>ProgramArguments</key>
  <array>
    <string>/bin/bash</string>
    <string>-c</string>
    <string>"$script" &gt;"$out" 2&gt;&amp;1; echo \$? &gt;"$done_file"</string>
  </array>
  <key>RunAtLoad</key><true/>
  <key>LimitLoadToSessionType</key><string>Aqua</string>
</dict>
</plist>
EOF

finish() {
    sudo launchctl bootout "gui/$uid/$label" 2>/dev/null || true
    rm -f "$plist" "$script"
}
trap finish EXIT

sudo launchctl bootstrap "gui/$uid" "$plist"
deadline=$((SECONDS + timeout))
until [[ -s "$done_file" ]]; do
    if ((SECONDS >= deadline)); then
        echo "The desktop command didn't end within $timeout seconds." >&2
        cat "$out" 2>/dev/null || true
        exit 124
    fi
    sleep 1
done
cat "$out"
status="$(cat "$done_file")"
rm -f "$out" "$done_file"
exit "$status"
