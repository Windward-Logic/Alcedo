#!/bin/bash
# The test-only probe page (src-tauri/src/e2e_guard.rs) must never ship: build a
# release binary and look for its route and switch in it. Run the debug build
# first (npx tauri build --debug --no-bundle): finding both there shows that the
# search can find them at all.
set -euo pipefail
cd "$(dirname "$0")/.."
MARKERS=(/msg/e2e-guard ALCEDO_E2E_GUARD)
for marker in "${MARKERS[@]}"; do
  grep -aqF "$marker" src-tauri/target/debug/alcedo-desktop ||
    { echo "FAILED: '$marker' is not in the debug binary, so the search proves nothing"; exit 1; }
done
npx tauri build --no-bundle
for marker in "${MARKERS[@]}"; do
  if grep -aqF "$marker" src-tauri/target/release/alcedo-desktop; then
    echo "FAILED: '$marker' is in the release binary"
    exit 1
  fi
done
echo "PASSED: the release binary has no test-only probe page"
