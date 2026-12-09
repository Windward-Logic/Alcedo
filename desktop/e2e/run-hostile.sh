#!/bin/bash
# Sandbox check, end to end: dbus-run-session -- e2e/headless.sh e2e/run-hostile.sh
HERE=$(cd "$(dirname "$0")" && pwd)
ALCEDO_MOCK=hostile ALCEDO_MOCK_TRACKER=https://127.0.0.1:18443 exec "$HERE/run-e2e.sh" hostile.mjs
