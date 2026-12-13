#!/bin/bash
# Runs one end-to-end check (picker.mjs, about.mjs, accounts-add.mjs, account-remove.mjs, account-settings.mjs, auth-banner.mjs, columns.mjs, conversations.mjs, delete.mjs, editor-guard.mjs, errors.mjs, folders.mjs, guard.mjs, hostile.mjs, large.mjs, links.mjs,
# attachments.mjs, compose.mjs, drafts.mjs, formats.mjs, popout.mjs, recipients.mjs, reply.mjs, reply-hostile.mjs, move.mjs, reload.mjs, search.mjs, select.mjs, send.mjs or shot.mjs) against the real app on mock data. Needs tauri-driver (cargo install tauri-driver) and
# WebKitWebDriver (webkit2gtk-driver). Build first:
#   npx tauri build --debug --no-bundle
# Run inside the private headless shell:
#   ALCEDO_MOCK=large e2e/headless.sh e2e/run-e2e.sh large.mjs
# errors.mjs needs ALCEDO_MOCK=sync-error (every sync is refused once).
# drafts.mjs runs on ALCEDO_MOCK=1, and again on ALCEDO_MOCK=draft-error (crash and recover).
# send.mjs runs on ALCEDO_MOCK=1: its failing send uses a recipient the mock server refuses.
# accounts-add.mjs runs on ALCEDO_MOCK=1: its sign-ins are the demo's fake flow, and its
# refused login is the mock server's wrong password.
# account-settings.mjs runs on ALCEDO_MOCK=1: its refused password is the mock
# server's wrong password, and its photo comes through ALCEDO_E2E_PICK_DIR.
# account-remove.mjs runs on ALCEDO_MOCK=1: it removes a demo account; nothing signs in.
# auth-banner.mjs runs on ALCEDO_MOCK=auth-required: its sign-in is the demo's
# fake flow (held for a while through ALCEDO_E2E_SIGN_IN_HOLD), and its new
# password one the mock server takes.
# server-rules.mjs runs on ALCEDO_MOCK=server-rules: Alice's server has another
# program's filters, and Replace puts the demo's rules there.
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
# Only inside headless.sh's private session: on any other bus the app's helpers
# (the desktop portal, the keyring) are the owner's own.
"$HERE/private-session.sh" --check || {
  echo "run-e2e.sh: run it through e2e/headless.sh" >&2
  exit 2
}
SCRIPT=$1
shift
APP=${APP:-$HERE/../src-tauri/target/debug/alcedo-desktop}
WORK=$(mktemp -d)
python3 -I "$HERE/counter.py" 18080 18443 >"$WORK/counter.log" 2>&1 &
COUNTER_PID=$!
# Links never reach a real browser: xdg-open (what the opener runs first) and
# gio are stubs that only write their arguments to opened.log.
mkdir -p "$WORK/bin"
for opener in xdg-open gio; do
  printf '#!/bin/sh\necho "$*" >> "%s/opened.log"\n' "$WORK" >"$WORK/bin/$opener"
  chmod +x "$WORK/bin/$opener"
done
touch "$WORK/opened.log"
export PATH="$WORK/bin:$PATH"
export E2E_OPENED_LOG="$WORK/opened.log"
# Mock engine and throwaway settings only: the real mail store is never opened.
export ALCEDO_MOCK=${ALCEDO_MOCK:-1}
export ALCEDO_DESKTOP_CONFIG_DIR="$WORK/config"
# A second guard: whatever asks the system for the user's data folder (local
# compose drafts, the webview's own storage) gets the throwaway one.
export XDG_DATA_HOME="$WORK/data"
mkdir -p "$XDG_DATA_HOME"
# And the user's config folder: OAuth settings (alcedo/oauth.toml) or any other
# config a run reads are never the owner's own.
export XDG_CONFIG_HOME="$WORK/xdg-config"
mkdir -p "$XDG_CONFIG_HOME"
# attachments.mjs and account-settings.mjs: the folder a debug build's file
# dialogs answer from (they cannot be driven). Read only by debug builds on mock data.
export ALCEDO_E2E_PICK_DIR="$WORK/pick"
mkdir -p "$ALCEDO_E2E_PICK_DIR"
# auth-banner.mjs: while this file exists, the demo's fake browser sign-in
# waits instead of signing in at once (debug builds on mock data only). Not
# created here: the check makes and deletes it.
export ALCEDO_E2E_SIGN_IN_HOLD="$WORK/sign-in-hold"
tauri-driver --port 4444 --native-port 4445 >"$WORK/driver.log" 2>&1 &
DRIVER_PID=$!
trap 'kill $DRIVER_PID $COUNTER_PID 2>/dev/null; rm -rf "$WORK"' EXIT
for _ in $(seq 1 50); do
  curl -sf http://127.0.0.1:4444/status >/dev/null && break
  sleep 0.1
done
timeout 300 node "$HERE/$SCRIPT" "$APP" "$WORK/counter.log" "$@"
