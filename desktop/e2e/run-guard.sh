#!/bin/bash
# Origin guard check, end to end: dbus-run-session -- e2e/headless.sh e2e/run-guard.sh
# Needs a debug build (npx tauri build --debug --no-bundle). The app's log goes to
# a file through a wrapper, because WebKitWebDriver swallows its output.
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
BINARY=${APP:-$HERE/../src-tauri/target/debug/alcedo-desktop}
WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT
touch "$WORK/app.log"
printf '#!/bin/sh\nexec "%s" "$@" >>"%s" 2>&1\n' "$BINARY" "$WORK/app.log" >"$WORK/app"
chmod +x "$WORK/app"
APP="$WORK/app" E2E_APP_LOG="$WORK/app.log" ALCEDO_E2E_GUARD=1 RUST_LOG=alcedo_desktop=warn \
  "$HERE/run-e2e.sh" guard.mjs
