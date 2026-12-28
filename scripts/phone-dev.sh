#!/usr/bin/env bash
# Run the app on the connected phone with live reload.
# Start the server with  scripts/server.sh --lan  in another terminal first.
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"   # also works when started with: sh scripts/x.sh
set -euo pipefail
. "$(dirname "${BASH_SOURCE[0]}")/_env.sh"
android_env
need cargo "Install Rust from https://rustup.rs"
need npm "Install Node.js."
npm_install_if_needed
one_phone
[ -d "$APP/src-tauri/gen/android" ] || { say "First run: generating the Android project"; (cd "$APP" && npm run tauri android init) || fail "'tauri android init' failed."; }
# The phone's own "localhost" must lead back to this PC, or the app shows "webpage not available".
for p in "$PORT" 1430 1431; do adb reverse "tcp:$p" "tcp:$p" || fail "adb reverse tcp:$p failed."; done
echo "In the phone app, set the server address to  http://127.0.0.1:$PORT  (start scripts/server.sh on this PC)."
cd "$APP"
say "Starting the app on your phone (the first build takes several minutes; Ctrl+C stops it)"
exec npm run tauri android dev -- --host 127.0.0.1
