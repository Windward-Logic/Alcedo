#!/bin/bash
# Runs one end-to-end check (picker.mjs, about.mjs, accounts-add.mjs, account-remove.mjs, account-settings.mjs, auth-banner.mjs, columns.mjs, conversations.mjs, delete.mjs, editor-guard.mjs, errors.mjs, folders.mjs, guard.mjs, hostile.mjs, large.mjs, link-menu.mjs, links.mjs,
# attachments.mjs, compose.mjs, drag-open.mjs, drafts.mjs, formats.mjs, popout.mjs, recipients.mjs, reply.mjs, reply-hostile.mjs, move.mjs, reload.mjs, search.mjs, search-menu.mjs, select.mjs, send.mjs or shot.mjs) against the real app on mock data. Needs tauri-driver (cargo install tauri-driver) and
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
# extension.mjs runs through seeded.sh (e2e/seeded.sh e2e/headless.sh e2e/run-e2e.sh
# extension.mjs) against the test binary: APP=.../alcedo-desktop-test-ext, the real
# engine and the seeded demo database; the accounts are offline at once.
# Every run also has fake-desktop-bus.py on the private bus (a notification
# server and a tray watcher, which the headless shell lacks); it is stopped,
# and checked gone, when the run ends. desktop-bus.mjs checks it answers.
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
DRIVER_PID='' COUNTER_PID='' FAKE_PID='' NODE_PID=''
# One clean-up for every way the run ends; set before anything starts.
bus_has() {
  gdbus call --session --dest org.freedesktop.DBus --object-path /org/freedesktop/DBus \
    --method org.freedesktop.DBus.NameHasOwner "$1" 2>/dev/null | grep -q true
}
cleanup() {
  local status=$?
  set +e
  [ -n "$NODE_PID" ] && kill "$NODE_PID" 2>/dev/null
  [ -n "$DRIVER_PID" ] && kill "$DRIVER_PID" 2>/dev/null
  [ -n "$COUNTER_PID" ] && kill "$COUNTER_PID" 2>/dev/null
  # A run stopped half-way leaves the app the driver started: stop this
  # run's own (its binary, in this sandbox), never another.
  local pid
  for pid in $(pgrep -f -- "$APP"); do
    tr '\0' '\n' <"/proc/$pid/environ" 2>/dev/null |
      grep -qxF "ALCEDO_E2E_SANDBOX=$ALCEDO_E2E_SANDBOX" && kill "$pid" 2>/dev/null
  done
  if [ -n "$FAKE_PID" ]; then
    kill "$FAKE_PID" 2>/dev/null
    wait "$FAKE_PID" 2>/dev/null
    local gone=0
    for _ in $(seq 1 20); do
      if ! kill -0 "$FAKE_PID" 2>/dev/null && ! bus_has org.freedesktop.Notifications; then
        gone=1
        break
      fi
      sleep 0.1
    done
    if [ "$gone" = 1 ]; then
      echo "run-e2e.sh: the fake desktop bus is gone" >&2
    else
      echo "run-e2e.sh: FAILED: the fake desktop bus outlived the run" >&2
      kill -9 "$FAKE_PID" 2>/dev/null
      status=1
    fi
  fi
  rm -rf "$WORK"
  exit "$status"
}
trap cleanup EXIT
trap 'exit 143' TERM INT HUP
python3 -I "$HERE/counter.py" 18080 18443 >"$WORK/counter.log" 2>&1 &
COUNTER_PID=$!
# Phase 6: the notification server and tray watcher the app's real D-Bus code
# talks to (the headless shell has neither). Its records, one JSON line each,
# are what the checks read.
export E2E_DESKTOP_BUS_LOG="$WORK/desktop-bus.jsonl"
: >"$E2E_DESKTOP_BUS_LOG"
python3 -I "$HERE/fake-desktop-bus.py" "$E2E_DESKTOP_BUS_LOG" >"$WORK/desktop-bus.out" 2>&1 &
FAKE_PID=$!
# ALCEDO_E2E_COLOR_SCHEME (light or dark) also gives it the desktop's color-scheme portal.
for name in org.freedesktop.Notifications org.kde.StatusNotifierWatcher dev.alcedo.E2E.FakeDesktop ${ALCEDO_E2E_COLOR_SCHEME:+org.freedesktop.portal.Desktop}; do
  for _ in $(seq 1 50); do
    bus_has "$name" && break
    sleep 0.1
  done
  bus_has "$name" || {
    echo "run-e2e.sh: the fake desktop bus did not take $name" >&2
    cat "$WORK/desktop-bus.out" >&2
    exit 2
  }
done
# Links never reach a real browser: xdg-open (what the opener runs first) and
# gio are stubs that only write their arguments to opened.log.
mkdir -p "$WORK/bin"
for opener in xdg-open gio; do
  printf '#!/bin/sh\necho "$*" >> "%s/opened.log"\n' "$WORK" >"$WORK/bin/$opener"
  chmod +x "$WORK/bin/$opener"
done
touch "$WORK/opened.log"
export PATH="$WORK/bin:$PATH"
# Also where an e2e run's file opener writes each file it opens (one path a
# line): attachments never reach a real program.
export E2E_OPENED_LOG="$WORK/opened.log"
# Mock engine and throwaway settings. The one exception is a seeded run
# (seeded.sh, for extension.mjs): the real engine on the demo database that
# seeded.sh wrote INSIDE this sandbox. ALCEDO_DB must name a file there, or the
# run falls back to the mock engine: the owner's own mail store is never opened.
if [ -n "${ALCEDO_DB:-}" ] && [ "${ALCEDO_E2E_SEEDED:-}" = 1 ] && [ -f "$ALCEDO_DB" ] &&
  [ "$(dirname "$(realpath "$ALCEDO_DB")")" = "$(realpath "$ALCEDO_E2E_SANDBOX")" ]; then
  unset ALCEDO_MOCK
else
  unset ALCEDO_DB ALCEDO_E2E_SEEDED
  export ALCEDO_MOCK=${ALCEDO_MOCK:-1}
fi
export ALCEDO_DESKTOP_CONFIG_DIR="$WORK/config"
# A second guard: whatever asks the system for the user's data folder (local
# compose drafts, the webview's own storage) gets the throwaway one.
export XDG_DATA_HOME="$WORK/data"
mkdir -p "$XDG_DATA_HOME"
# And the user's config folder: OAuth settings (alcedo/oauth.toml) or any other
# config a run reads are never the owner's own.
export XDG_CONFIG_HOME="$WORK/xdg-config"
mkdir -p "$XDG_CONFIG_HOME"
# "Search the web" starts the default browser itself, so that is a stub too,
# never the computer's own: it writes "firefox" and its arguments to opened.log.
printf '#!/bin/sh\necho "firefox $*" >> "%s/opened.log"\n' "$WORK" >"$WORK/bin/firefox"
chmod +x "$WORK/bin/firefox"
mkdir -p "$XDG_DATA_HOME/applications"
printf '[Desktop Entry]\nType=Application\nName=Stub\nExec=%s %%u\nMimeType=x-scheme-handler/https;\n' \
  "$WORK/bin/firefox" >"$XDG_DATA_HOME/applications/firefox.desktop"
printf '[Default Applications]\nx-scheme-handler/https=firefox.desktop\n' >"$XDG_CONFIG_HOME/mimeapps.list"
# attachments.mjs and account-settings.mjs: the folder a debug build's file
# dialogs answer from (they cannot be driven). Read only by debug builds on mock data.
export ALCEDO_E2E_PICK_DIR="$WORK/pick"
mkdir -p "$ALCEDO_E2E_PICK_DIR"
# auth-banner.mjs: while this file exists, the demo's fake browser sign-in
# waits instead of signing in at once (debug builds on mock data only). Not
# created here: the check makes and deletes it.
export ALCEDO_E2E_SIGN_IN_HOLD="$WORK/sign-in-hold"
# Phase 6, read only by a debug build on mock data inside the sandbox:
# where every save dialog answers (the dialog cannot be driven) ...
export ALCEDO_E2E_SAVE_DIR="$WORK/saved"
mkdir -p "$ALCEDO_E2E_SAVE_DIR"
# ... each copied text, as one JSON string a line ...
export ALCEDO_E2E_CLIPBOARD_LOG="$WORK/clipboard.log"
touch "$ALCEDO_E2E_CLIPBOARD_LOG"
# ... and new demo mail: each file a check puts here (1-contact, 2-code,
# 3-blocked) delivers one mail to the first Inbox, and is deleted.
export ALCEDO_E2E_DELIVER="$WORK/deliver"
mkdir -p "$ALCEDO_E2E_DELIVER"
# message-window.mjs: a file put here closes the main window as its close
# button does (a WebDriver close only closes the page). Debug builds on mock
# data inside the sandbox only; the file is deleted once taken.
export ALCEDO_E2E_CLOSE_MAIN="$WORK/close-main"
# ALCEDO_E2E_NETWORK (online, limited, portal, local, offline) is not set here:
# only network.mjs's run sets it, so every other check sees the host's state.
tauri-driver --port 4444 --native-port 4445 >"$WORK/driver.log" 2>&1 &
DRIVER_PID=$!
for _ in $(seq 1 50); do
  curl -sf http://127.0.0.1:4444/status >/dev/null && break
  sleep 0.1
done
# In the background, so a stop (TERM) reaches the clean-up at once: bash
# runs a trap only after the command in the foreground ends.
timeout 300 node "$HERE/$SCRIPT" "$APP" "$WORK/counter.log" "$@" &
NODE_PID=$!
wait "$NODE_PID"
