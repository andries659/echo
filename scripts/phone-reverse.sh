#!/usr/bin/env bash
# Let the phone reach this PC's server (8787) and the live-reload dev server (1430, 1431) as 127.0.0.1
# (works over USB or wireless debugging).
# Use this instead of  server.sh --lan  when you don't want the server open to your whole network.
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"   # also works when started with: sh scripts/x.sh
set -euo pipefail
. "$(dirname "${BASH_SOURCE[0]}")/_env.sh"
android_env
one_phone
for p in "$PORT" 1430 1431; do adb reverse "tcp:$p" "tcp:$p" || fail "adb reverse tcp:$p failed."; done
say "Done. In the phone app, the server address is  http://127.0.0.1:$PORT  (start the server with scripts/server.sh)."
echo "Run this again if you reconnect the phone."
