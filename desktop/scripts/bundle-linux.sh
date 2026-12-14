#!/bin/bash
# Build the three Linux packages (.deb, .rpm, AppImage) into
# src-tauri/target/release/bundle. Nothing is installed or run.
#
# Two bundle passes, because the AppImage needs the real .desktop template and
# the .deb/.rpm need the hidden stub (tauri.linux.conf.json, tauri.appimage.conf.json).
# linuxdeploy unpacks itself into $TMPDIR, so it must be a folder under the
# home disk, never /tmp (a RAM disk).
set -euo pipefail
cd "$(dirname "$0")/.."

TMPDIR="${TMPDIR:-$HOME/git/.alcedo-bundle-tmp}"
case "$TMPDIR" in
  /tmp|/tmp/*) echo "bundle-linux: TMPDIR must not be under /tmp (was $TMPDIR)" >&2; exit 1 ;;
esac
mkdir -p "$TMPDIR"
export TMPDIR

BUNDLE_CONFIG=src-tauri/tauri.bundle.conf.json
python3 scripts/bundle_inputs.py
npx tauri build --no-bundle --config "$BUNDLE_CONFIG"
npx tauri bundle --bundles deb,rpm --config "$BUNDLE_CONFIG"
npx tauri bundle --bundles appimage --config "$BUNDLE_CONFIG" --config src-tauri/tauri.appimage.conf.json
ls -l src-tauri/target/release/bundle/*/
