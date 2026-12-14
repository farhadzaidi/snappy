#!/bin/bash
# Writes THIRD-PARTY-NOTICES.md: the license of every Rust crate and JavaScript package
# Snappy's programs contain, which every package and installer carries beside LICENSE.md.
#
#   tools/notices.sh           write it
#   tools/notices.sh --check   fail when the file isn't what the lockfiles give (CI runs this)
#
# Needs cargo-about 0.9 (cargo install --locked cargo-about --features cli) and the app's
# packages installed (pnpm -C apps/app/ui install). The crates come from Cargo.lock alone:
# `cargo fetch` gets them, then cargo-about runs --frozen, so nothing else changes the file.
# packaging/notices/ holds cargo-about's config and template.
set -euo pipefail
cd "$(dirname "$0")/.."

output=THIRD-PARTY-NOTICES.md
check=false
case "${1:-}" in
    "") ;;
    --check) check=true ;;
    *) echo "Usage: tools/notices.sh [--check]" >&2; exit 2 ;;
esac

command -v cargo-about >/dev/null || {
    echo "Install cargo-about first: cargo install --locked cargo-about --features cli" >&2
    exit 1
}
[[ -d apps/app/ui/node_modules ]] || {
    echo "Install the app's packages first: pnpm -C apps/app/ui install" >&2
    exit 1
}

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

cargo fetch --quiet
cargo about generate --frozen -c packaging/notices/about.toml packaging/notices/about.hbs \
    -o "$work/rust.md" 2>"$work/cargo-about.log" || {
    cat "$work/cargo-about.log" >&2
    exit 1
}
pnpm -C apps/app/ui licenses list --prod --json >"$work/js.json"

python3 - "$work/rust.md" "$work/js.json" >"$work/$output" <<'PY'
import json, os, sys

rust, js = sys.argv[1], sys.argv[2]
print("# Third-party notices\n")
print("Snappy includes the open-source software below, each used under the license reproduced")
print("here. The crates under the Mozilla Public License 2.0 are unmodified, and their source is")
print("on [crates.io](https://crates.io), on each crate's page.\n")
print("## Rust crates\n")
print(open(rust).read().strip() + "\n")
print("## JavaScript packages, in Snappy's window\n")
names = ("LICENSE", "LICENSE.md", "LICENSE.txt", "LICENSE-MIT", "license", "license.md")
packages = sorted(
    (p["name"], p["versions"][0], license_id, p["paths"][0])
    for license_id, entries in json.load(open(js)).items()
    for p in entries
)
for name, version, license_id, path in packages:
    text = next((open(os.path.join(path, n)).read().strip()
                 for n in names if os.path.isfile(os.path.join(path, n))), None)
    print(f"### {name} {version} ({license_id})\n")
    if text is None:
        # Some packages ship only their license's name; the texts are above.
        print("The package comes without a license file; the license texts are above.\n")
    else:
        print(f"```\n{text}\n```\n")
PY

if $check; then
    if ! diff -q "$work/$output" "$output" >/dev/null 2>&1; then
        echo "$output is out of date. Run tools/notices.sh and commit it." >&2
        exit 1
    fi
    echo "$output is up to date."
else
    cp "$work/$output" "$output"
    echo "Wrote $output."
fi
