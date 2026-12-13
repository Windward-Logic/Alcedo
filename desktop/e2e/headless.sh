#!/bin/bash
# Runs "$@" against a private headless GNOME Shell (Wayland display
# alcedo-test, one 1600x900 monitor), so the test never touches your desktop.
#   e2e/headless.sh CMD
# The shell and CMD run in e2e/private-session.sh's sandbox: a bus that can start
# no service and throwaway folders, so nothing reaches the owner's keyring, online
# accounts, settings or GNOME Shell extensions. Older callers still wrap this in
# dbus-run-session; that outer bus is left unused.
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
"$HERE/private-session.sh" --check 2>/dev/null || exec "$HERE/private-session.sh" "$0" "$@"
LOG=$(mktemp)
gnome-shell --headless --wayland --no-x11 --virtual-monitor 1600x900 \
  --wayland-display=alcedo-test >"$LOG" 2>&1 &
SHELL_PID=$!
for _ in $(seq 1 50); do
  [ -S "$XDG_RUNTIME_DIR/alcedo-test" ] && break
  sleep 0.2
done
WAYLAND_DISPLAY=alcedo-test GDK_BACKEND=wayland "$@"
STATUS=$?
kill "$SHELL_PID"
wait "$SHELL_PID" 2>/dev/null
rm -f "$LOG"
exit $STATUS
