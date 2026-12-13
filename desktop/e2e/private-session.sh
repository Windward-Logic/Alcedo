#!/bin/bash
# Runs "$@" in a session cut off from the owner's own desktop session:
#   - its own D-Bus bus, on which NO service can be started by D-Bus activation (the
#     bus config below names no service folder at all);
#   - throwaway home, runtime, data, config, cache and state folders, set BEFORE the
#     bus starts, because a bus hands its own environment to whatever it starts;
#   - no display, keyring, ssh-agent or session-manager sockets of the owner's session.
#
# Why: a plain `dbus-run-session` uses the system's session services with the caller's
# real folders. In the e2e runs the headless shell's helpers (the desktop portal, GNOME
# Online Accounts) asked for org.freedesktop.secrets, so the bus started
# gnome-keyring-daemon: with the real runtime folder it reached the owner's running
# keyring daemon, and with a private runtime folder (the GNOME capture tool) it started
# a new Secret Service over the real ~/.local/share/keyrings.
#
#   e2e/private-session.sh CMD [ARGS...]   run CMD inside a fresh sandbox
#   e2e/private-session.sh --check         exit 0 only when already inside one
#
# CMD runs with ALCEDO_E2E_SANDBOX set to the throwaway folder, deleted afterwards.
# Called again from inside a sandbox, it checks the sandbox and runs CMD there.
set -u
SELF=$(cd "$(dirname "$0")" && pwd)/$(basename "$0")

# Fails (and says why) unless this process runs inside a sandbox made below. It only
# lists names on the bus: it never asks the bus to start anything.
check_sandbox() {
  local box=${ALCEDO_E2E_SANDBOX:-} ok=0 var names
  if [ -z "$box" ] || [ ! -d "$box" ]; then
    echo "private-session: not inside a private session (ALCEDO_E2E_SANDBOX unset)" >&2
    box=/nonexistent ok=1
  fi
  case "${DBUS_SESSION_BUS_ADDRESS:-}" in
    *"path=$box/"*) ;;
    *) echo "private-session: the session bus is not the sandbox's own" >&2; ok=1 ;;
  esac
  for var in HOME XDG_RUNTIME_DIR XDG_DATA_HOME XDG_CONFIG_HOME XDG_CACHE_HOME XDG_STATE_HOME; do
    case "${!var:-}" in
      "$box"/*) ;;
      *) echo "private-session: $var is outside the sandbox" >&2; ok=1 ;;
    esac
  done
  for var in GNOME_KEYRING_CONTROL SSH_AUTH_SOCK DISPLAY; do
    if [ -n "${!var:-}" ]; then
      echo "private-session: $var is set" >&2
      ok=1
    fi
  done
  if ! names=$(gdbus call --session --dest org.freedesktop.DBus \
      --object-path /org/freedesktop/DBus --method org.freedesktop.DBus.ListActivatableNames); then
    echo "private-session: cannot list the bus's activatable names" >&2
    ok=1
  elif [ "$names" != "(['org.freedesktop.DBus'],)" ]; then
    echo "private-session: the bus can start services: $names" >&2
    ok=1
  fi
  return $ok
}

if [ "${1:-}" = --check ]; then
  check_sandbox
  exit $?
fi
if [ "${1:-}" = --inside ]; then
  shift
  check_sandbox || exit 3
  exec "$@"
fi
if [ $# -eq 0 ]; then
  echo "usage: $0 CMD [ARGS...] | --check" >&2
  exit 2
fi
if [ -n "${ALCEDO_E2E_SANDBOX:-}" ]; then
  check_sandbox || exit 3
  exec "$@"
fi

BOX=$(mktemp -d)
mkdir -p "$BOX"/{home,run,data,config,cache,state}
chmod 700 "$BOX/run"
# Unix socket paths hold at most 107 bytes; the shell's Wayland socket and the bus's
# own go in run/.
if [ ${#BOX} -gt 80 ]; then
  echo "private-session: TMPDIR is too deep for socket paths ($BOX)" >&2
  rm -rf "$BOX"
  exit 2
fi
cat >"$BOX/bus.conf" <<EOF
<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN"
 "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig>
  <type>session</type>
  <keep_umask/>
  <listen>unix:dir=$BOX/run</listen>
  <auth>EXTERNAL</auth>
  <!-- No <servicedir> and no <standard_session_servicedirs/>: nothing can be activated. -->
  <policy context="default">
    <allow send_destination="*" eavesdrop="true"/>
    <allow eavesdrop="true"/>
    <allow own="*"/>
  </policy>
</busconfig>
EOF
env -u DBUS_SESSION_BUS_ADDRESS -u GNOME_KEYRING_CONTROL -u SSH_AUTH_SOCK -u GPG_AGENT_INFO \
  -u DISPLAY -u WAYLAND_DISPLAY -u XAUTHORITY -u SESSION_MANAGER \
  ALCEDO_E2E_SANDBOX="$BOX" HOME="$BOX/home" XDG_RUNTIME_DIR="$BOX/run" \
  XDG_DATA_HOME="$BOX/data" XDG_CONFIG_HOME="$BOX/config" XDG_CACHE_HOME="$BOX/cache" \
  XDG_STATE_HOME="$BOX/state" GSETTINGS_BACKEND="${GSETTINGS_BACKEND:-memory}" \
  dbus-run-session --config-file="$BOX/bus.conf" -- "$SELF" --inside "$@"
STATUS=$?
rm -rf "$BOX"
exit $STATUS
