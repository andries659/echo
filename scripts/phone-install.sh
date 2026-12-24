#!/usr/bin/env bash
# Build the app as an APK and install it on the connected phone.
#   scripts/phone-install.sh            64-bit ARM only (nearly every phone, much faster)
#   scripts/phone-install.sh --all      every architecture
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"   # also works when started with: sh scripts/x.sh
set -euo pipefail
. "$(dirname "${BASH_SOURCE[0]}")/_env.sh"
android_env
need cargo "Install Rust from https://rustup.rs"
need npm "Install Node.js."
npm_install_if_needed
one_phone
[ -d "$APP/src-tauri/gen/android" ] || { say "First run: generating the Android project"; (cd "$APP" && npm run tauri android init) || fail "'tauri android init' failed."; }
cd "$APP"
target=(--target aarch64)
[ "${1:-}" = "--all" ] && target=()
say "Building the APK (debug)"
npm run tauri android build -- --debug --apk "${target[@]}" || fail "The build failed. The error is above."
apk="src-tauri/gen/android/app/build/outputs/apk/universal/debug/app-universal-debug.apk"
[ -f "$apk" ] || fail "The build finished but the APK isn't where I expected: $apk"
say "Installing on the phone"
adb install -r "$apk" || fail "Install failed. Check the phone for a prompt, and that it's unlocked."
say "Installed. In the app, point it at your server: http://$(lan_ip):$PORT (run scripts/server.sh --lan), or use scripts/phone-reverse.sh and http://127.0.0.1:$PORT"
