#!/usr/bin/env bash
# Run the desktop (Tauri) app from this checkout.
#
#   scripts/run-desktop.sh          your own accounts and mail store
#   scripts/run-desktop.sh --demo   demo accounts, no network, no real mail
#
# With --demo, ALCEDO_MOCK picks another demo (see desktop/src-tauri/app/src/engine.rs).
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT/desktop"

case "${1:-}" in
  "") unset ALCEDO_MOCK ;;
  --demo) export ALCEDO_MOCK="${ALCEDO_MOCK:-1}" ;;
  *)
    echo "usage: $0 [--demo]" >&2
    exit 2
    ;;
esac

if [[ -z "${C_INCLUDE_PATH:-}" ]] && command -v gcc >/dev/null 2>&1; then
  gcc_include="$(gcc -print-file-name=include)"
  if [[ -n "$gcc_include" && -f "$gcc_include/stddef.h" ]]; then
    export C_INCLUDE_PATH="$gcc_include"
  fi
fi

# node_modules/.package-lock.json is what npm last installed.
if [[ ! -f node_modules/.package-lock.json || package-lock.json -nt node_modules/.package-lock.json ]]; then
  npm ci
fi

export RUST_LOG="${RUST_LOG:-alcedo=info}"

exec npm run tauri dev
