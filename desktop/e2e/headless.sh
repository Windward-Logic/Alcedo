#!/bin/bash
# Runs "$@" against a private headless GNOME Shell (Wayland display
# alcedo-test, one 1600x900 monitor), so the test never touches your desktop.
# Start it inside dbus-run-session:  dbus-run-session -- e2e/headless.sh CMD
set -u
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
