#!/bin/bash
# The test-only probe page (src-tauri/src/e2e_guard.rs) must never ship: build a
# release binary and look for its route and switch in it (and the other
# test-only switches: the file-dialog answer, the sign-in hold, the e2e
# sandbox itself, and Phase 6's opened-file, clipboard and save answers, the
# fixed network state and the demo's new-mail hook). Run the debug build
# first (npx tauri build --debug --no-bundle): finding both there shows that the
# search can find them at all. The same for the test-only editor page
# (editor-harness.html, e2e/editor-guard.mjs): the debug build's dist/ has it,
# the release build's dist/ (what the release binary holds) must not.
# `check-release.sh --bundled <binary>...` only searches the given binaries
# (extracted from the Linux packages) for the same markers: no build, no debug
# binary. scripts/check_packages.py calls it.
set -euo pipefail
cd "$(dirname "$0")/.."
MARKERS=(/msg/e2e-guard ALCEDO_E2E_GUARD ALCEDO_E2E_PICK_DIR ALCEDO_E2E_SIGN_IN_HOLD
  ALCEDO_E2E_SANDBOX E2E_OPENED_LOG ALCEDO_E2E_SAVE_DIR ALCEDO_E2E_CLIPBOARD_LOG
  ALCEDO_E2E_NETWORK ALCEDO_E2E_DELIVER ALCEDO_E2E_CLOSE_MAIN)
if [ "${1:-}" = "--bundled" ]; then
  shift
  [ "$#" -gt 0 ] || { echo "usage: check-release.sh --bundled <binary>..."; exit 2; }
  for binary in "$@"; do
    [ -f "$binary" ] || { echo "FAILED: $binary is not a file"; exit 1; }
    for marker in "${MARKERS[@]}"; do
      if grep -aqF "$marker" "$binary"; then
        echo "FAILED: '$marker' is in $binary"
        exit 1
      fi
    done
  done
  echo "PASSED: no test-only marker in $* (${MARKERS[*]})"
  exit 0
fi
for marker in "${MARKERS[@]}"; do
  grep -aqF "$marker" src-tauri/target/debug/alcedo-desktop ||
    { echo "FAILED: '$marker' is not in the debug binary, so the search proves nothing"; exit 1; }
done
HARNESS_MARKER=alcedoEditorHarness
[ -e dist/editor-harness.html ] && grep -rqF "$HARNESS_MARKER" dist ||
  { echo "FAILED: the debug build's dist/ has no editor harness, so the search proves nothing"; exit 1; }
npx tauri build --no-bundle
if [ -e dist/editor-harness.html ] || grep -rqF "$HARNESS_MARKER" dist; then
  echo "FAILED: the release build's dist/ has the test-only editor page"
  exit 1
fi
for marker in "${MARKERS[@]}"; do
  if grep -aqF "$marker" src-tauri/target/release/alcedo-desktop; then
    echo "FAILED: '$marker' is in the release binary"
    exit 1
  fi
done
echo "PASSED: the release binary has no test-only probe page, editor page or e2e switch (${MARKERS[*]})"
