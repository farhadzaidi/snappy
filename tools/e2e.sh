#!/bin/bash
# Run the app's end-to-end tests in Playwright's own container, in Chromium and WebKit. Some
# tests measure how text lays out, so they run with the container's fonts on every machine,
# CI included, rather than whatever fonts the host has.
#
#   tools/e2e.sh                          # every test, in both browsers
#   tools/e2e.sh --project=chromium       # any other arguments go to `playwright test`
#
# Needs Docker, and `pnpm -C apps/app/ui install` run first.
set -euo pipefail
cd "$(dirname "$0")/.."

ui=apps/app/ui
# The image's version must match the Playwright the tests are written against.
version="$(node -p "require('./$ui/package.json').devDependencies['@playwright/test']")"
pnpm_version="$(node -p "require('./$ui/package.json').packageManager.split('@')[1]")"

# node_modules holds native tools built for the host, such as Rolldown's binding. Off Linux the
# container can't load them, so it gets node_modules of its own, in a volume, installed there.
modules=()
install=""
if [[ "$(uname -s)" != Linux ]]; then
    modules=(-v "snappy-e2e-node-modules:/work/$ui/node_modules")
    install='npx -y "$PNPM" install --frozen-lockfile >/dev/null || exit 1;'
fi

# The container runs as root; hand its results, and the caches Vite writes into node_modules,
# back to whoever ran this, or the next local test run can't write them.
exec docker run --rm --init --ipc=host \
    -v "$PWD:/work" ${modules[@]+"${modules[@]}"} -w "/work/$ui" \
    -e CI -e SNAPPY_UI_PORT -e OWNER="$(id -u):$(id -g)" -e PNPM="pnpm@$pnpm_version" \
    "mcr.microsoft.com/playwright:v$version-noble" \
    bash -c "$install"'npx -y "$PNPM" exec playwright test "$@"
        status=$?
        chown -R "$OWNER" test-results playwright-report node_modules/.vite node_modules/.vite-temp 2>/dev/null
        exit $status' bash "$@"
