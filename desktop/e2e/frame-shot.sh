#!/bin/bash
# Screenshot of the whole headless desktop, window frame and corners included
# (WebDriver screenshots show only the page). Starts its own GNOME Shell with
# fresh settings, so no extension or setting from your desktop is used; unsafe
# mode only opens that private shell's screenshot API.
# Build first (npx tauri build --debug --no-bundle), then:
#   e2e/frame-shot.sh OUT.png [EVAL]
# Like headless.sh, it runs in e2e/private-session.sh's sandbox (a bus that can start
# no service, throwaway folders).
# EVAL is optional GNOME Shell JavaScript run after the first screenshot (for
# example to maximize the window); a second screenshot goes to OUT-2.png.
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
"$HERE/private-session.sh" --check 2>/dev/null || exec "$HERE/private-session.sh" "$0" "$@"
OUT=$1
EVAL=${2:-}
APP=${APP:-$HERE/../src-tauri/target/debug/alcedo-desktop}
export XDG_RUNTIME_DIR=$(mktemp -d)
chmod 700 "$XDG_RUNTIME_DIR"
export XDG_CONFIG_HOME=$(mktemp -d)
export XDG_DATA_HOME=$(mktemp -d)   # drafts and webview storage never touch the user's own
CFG=$(mktemp -d)
trap 'kill $APP_PID $SHELL_PID 2>/dev/null; wait 2>/dev/null; rm -rf "$CFG" "$XDG_RUNTIME_DIR" "$XDG_CONFIG_HOME" "$XDG_DATA_HOME"' EXIT
gnome-shell --headless --wayland --no-x11 --unsafe-mode --virtual-monitor 1600x900 \
  --wayland-display=frame-test >/dev/null 2>&1 &
SHELL_PID=$!
for _ in $(seq 1 50); do
  [ -S "$XDG_RUNTIME_DIR/frame-test" ] && break
  sleep 0.2
done
printf '{"window_width":900,"window_height":600}' >"$CFG/settings-mock.json"
WAYLAND_DISPLAY=frame-test GDK_BACKEND=wayland GTK_THEME=${GTK_THEME:-Yaru-blue} \
  ALCEDO_MOCK=1 ALCEDO_DESKTOP_CONFIG_DIR=$CFG "$APP" >/dev/null 2>&1 &
APP_PID=$!
screenshot() {
  gdbus call --session --dest org.gnome.Shell.Screenshot --object-path /org/gnome/Shell/Screenshot \
    --method org.gnome.Shell.Screenshot.Screenshot false false "$1" >/dev/null
}
sleep 8
screenshot "$OUT"
if [ -n "$EVAL" ]; then
  gdbus call --session --dest org.gnome.Shell --object-path /org/gnome/Shell \
    --method org.gnome.Shell.Eval "$EVAL" >/dev/null
  sleep 2
  screenshot "${OUT%.png}-2.png"
fi
echo "saved $OUT"
