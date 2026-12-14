#!/bin/bash
# Checks that the e2e sandbox (private-session.sh, used by headless.sh and
# frame-shot.sh) can never start a Secret Service or reach the owner's session.
# Nothing here asks a bus to start a service until the bus has been shown to list
# none. Run from desktop/:  bash e2e/check-private-session.sh
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
FAILED=0
pass() { echo "ok   $1"; }
fail() { echo "FAIL $1"; FAILED=1; }

# 1. A plain dbus-run-session (the old harness) is refused: its bus can start the
#    system's session services, the keyring among them. This only lists names.
if out=$(dbus-run-session -- "$HERE/private-session.sh" --check 2>&1); then
  fail "a plain dbus-run-session passed the check"
else
  case "$out" in
    *"the bus can start services"*org.freedesktop.secrets*) pass "a plain dbus-run-session is refused (it lists org.freedesktop.secrets)" ;;
    *) fail "a plain dbus-run-session was refused for another reason: $out" ;;
  esac
fi

# 2. run-e2e.sh refuses to start the app outside the sandbox.
if out=$(dbus-run-session -- "$HERE/run-e2e.sh" reload.mjs 2>&1); then
  fail "run-e2e.sh ran outside the sandbox"
else
  case "$out" in
    *"run it through e2e/headless.sh"*) pass "run-e2e.sh refuses a plain dbus-run-session" ;;
    *) fail "run-e2e.sh failed for another reason: $out" ;;
  esac
fi

# 2b. The fake desktop bus (run-e2e.sh's notification server and tray watcher)
#     refuses to start on any bus but the sandbox's, before it touches one.
#     A time limit, so a fake that did start cannot hold this check (and the
#     e2e lock) forever.
if out=$(timeout 10 dbus-run-session -- python3 -I "$HERE/fake-desktop-bus.py" /dev/null 2>&1); then
  fail "the fake desktop bus started outside the sandbox"
else
  case "$out" in
    *"run it inside e2e/private-session.sh"*) pass "the fake desktop bus refuses a plain dbus-run-session" ;;
    *) fail "the fake desktop bus failed for another reason: $out" ;;
  esac
fi

# 3. Inside the sandbox, with the headless shell running (the full harness).
INSIDE=$(cat <<'EOF'
set -u
e2e/private-session.sh --check || { echo "FAIL inside: the check refused the sandbox"; exit 1; }
echo "ok   inside: the bus lists no service that it could start"
err=$(gdbus call --session --dest org.freedesktop.DBus --object-path /org/freedesktop/DBus \
  --method org.freedesktop.DBus.StartServiceByName org.freedesktop.secrets 0 2>&1)
case "$err" in
  *ServiceUnknown*) echo "ok   inside: asking for org.freedesktop.secrets fails at once (ServiceUnknown)" ;;
  *) echo "FAIL inside: org.freedesktop.secrets answered: $err"; exit 1 ;;
esac
pid=$(gdbus call --session --dest org.freedesktop.DBus --object-path /org/freedesktop/DBus \
  --method org.freedesktop.DBus.GetConnectionUnixProcessID org.freedesktop.DBus | sed -E 's/.*uint32 ([0-9]+).*/\1/')
benv=$(tr '\0' '\n' <"/proc/$pid/environ")
for var in HOME XDG_RUNTIME_DIR XDG_DATA_HOME XDG_CONFIG_HOME XDG_CACHE_HOME XDG_STATE_HOME; do
  case "$(printf '%s\n' "$benv" | sed -n "s/^$var=//p")" in
    "$ALCEDO_E2E_SANDBOX"/*) ;;
    *) echo "FAIL inside: the bus's own $var is outside the sandbox"; exit 1 ;;
  esac
done
if printf '%s\n' "$benv" | grep -qE '^(GNOME_KEYRING_CONTROL|SSH_AUTH_SOCK|DISPLAY)='; then
  echo "FAIL inside: the bus holds a socket of the owner's session"; exit 1
fi
echo "ok   inside: the bus (and so anything it could start) has only throwaway folders"
[ -e "$XDG_RUNTIME_DIR/keyring" ] && { echo "FAIL inside: a keyring folder is in the runtime folder"; exit 1; }
[ -S "$XDG_RUNTIME_DIR/alcedo-test" ] || { echo "FAIL inside: the headless shell did not start"; exit 1; }
echo "ok   inside: the headless shell runs on the sandbox's runtime folder, with no keyring socket"
EOF
)
if out=$(cd "$HERE/.." && e2e/headless.sh bash -c "$INSIDE" 2>&1); then
  printf '%s\n' "$out" | grep -E '^(ok|FAIL) '
else
  printf '%s\n' "$out" | grep -E '^(ok|FAIL) ' || printf '%s\n' "$out" | tail -5
  fail "inside the headless sandbox"
fi

# 4. Nothing the runs above made is left: no keyring daemon started from a sandbox.
if pgrep -f 'gnome-keyring-daemon --start --foreground' >/dev/null; then
  fail "a D-Bus-started gnome-keyring-daemon is running"
else
  pass "no D-Bus-started gnome-keyring-daemon is running"
fi
exit $FAILED
