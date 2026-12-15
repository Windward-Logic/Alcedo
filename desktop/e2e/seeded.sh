#!/bin/bash
# Runs CMD in a private session (see private-session.sh) against a freshly seeded
# demo database: the demo accounts and mail, written into $ALCEDO_E2E_SANDBOX/mail.db,
# with every server at 127.0.0.1:9 so the app is offline at once. CMD sees ALCEDO_DB
# pointing at that file; a debug build then keeps its secrets in memory (see
# secret_stores/mod.rs), so nothing reaches the owner's keyring or ~/.local/share/alcedo.
#
#   e2e/seeded.sh CMD [ARGS...]
#
# ALCEDO_SEED_BIN overrides the seeder binary (default: the seed_demo_db example,
# built here, before the sandbox hides cargo's home folder).
set -u
SELF=$(cd "$(dirname "$0")" && pwd)/$(basename "$0")
HERE=$(dirname "$SELF")

if [ "${1:-}" = --seed-and-run ]; then
  shift
  : "${ALCEDO_E2E_SANDBOX:?seeded.sh: not inside a private session}"
  DB="$ALCEDO_E2E_SANDBOX/mail.db"
  "$ALCEDO_SEED_BIN" "$DB" || exit 1
  export ALCEDO_DB="$DB"
  # Tells run-e2e.sh to use the real engine on this file (and only this file).
  export ALCEDO_E2E_SEEDED=1
  exec "$@"
fi

if [ $# -eq 0 ]; then
  echo "usage: $0 CMD [ARGS...]" >&2
  exit 2
fi

if [ -z "${ALCEDO_SEED_BIN:-}" ]; then
  ROOT=$(cd "$HERE/../.." && pwd)
  (cd "$ROOT" && cargo build -q -p alcedo-app --example seed_demo_db) || exit 1
  ALCEDO_SEED_BIN="${CARGO_TARGET_DIR:-$ROOT/target}/debug/examples/seed_demo_db"
fi
export ALCEDO_SEED_BIN
exec "$HERE/private-session.sh" "$SELF" --seed-and-run "$@"
