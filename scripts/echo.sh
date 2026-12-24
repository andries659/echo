#!/usr/bin/env bash
# A menu for everything. Run:  scripts/echo.sh
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"   # also works when started with: sh scripts/x.sh
set -euo pipefail
dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cat <<'MENU'

  ECHO

  1) Start the server (this PC only)
  2) Start the server for a phone on Wi-Fi (--lan)
  3) Run the desktop app
  4) Connect phone with wireless debugging
  5) Reconnect phone (already paired)
  6) Let phone reach the server (adb reverse)
  7) Run on the phone with live reload
  8) Build the APK and install it on the phone
  q) Quit

MENU
read -rp "Pick one: " c
case "$c" in
  1) exec "$dir/server.sh" ;;
  2) exec "$dir/server.sh" --lan ;;
  3) exec "$dir/dev.sh" ;;
  4) exec "$dir/phone-connect.sh" ;;
  5) exec "$dir/phone-connect.sh" --again ;;
  6) exec "$dir/phone-reverse.sh" ;;
  7) exec "$dir/phone-dev.sh" ;;
  8) exec "$dir/phone-install.sh" ;;
  *) exit 0 ;;
esac
