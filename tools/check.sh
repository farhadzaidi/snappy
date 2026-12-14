#!/bin/bash
# The full check from AGENTS.md.
set -euo pipefail
cd "$(dirname "$0")/.."
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test --workspace
# The GNOME Shell extensions are plain JavaScript modules; GNOME Shell is the only place they
# run, so their syntax is checked here.
for file in crates/gnome/extension/*.js tools/live/gnome/test-extension/*.js; do
    node --input-type=module --check <"$file" || { echo "in $file" >&2; exit 1; }
done
# The KWin script's files start with QML's `.import` and `.pragma` lines, which aren't
# JavaScript; the rest is checked as a classic script.
for file in crates/kwin/script/*.js; do
    sed -E 's/^\.(import|pragma) .*//' "$file" | node --check || { echo "in $file" >&2; exit 1; }
done
# What software centers show for Snappy on Linux. appstreamcli is Linux's own tool; elsewhere
# the check says it skipped.
metainfo=packaging/linux/io.github.farhadzaidi.Snappy.metainfo.xml
if command -v appstreamcli >/dev/null; then
    appstreamcli validate --no-net "$metainfo"
else
    echo "Skipped checking $metainfo: appstreamcli isn't installed."
fi
# The licenses Snappy's packages carry, as Cargo.lock and the app's lockfile give them.
if command -v cargo-about >/dev/null && [[ -d apps/app/ui/node_modules ]]; then
    tools/notices.sh --check
else
    echo "Skipped checking THIRD-PARTY-NOTICES.md: it needs cargo-about and the app's packages."
fi
if [[ -f apps/app/ui/package.json ]]; then
    pnpm -C apps/app/ui check
fi
