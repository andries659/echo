#!/usr/bin/env bash
# Connect your phone over wireless debugging (Android 11 or newer).
#
# On the phone: Settings, Developer options, Wireless debugging (on). The phone and PC must be on the same Wi-Fi.
#   scripts/phone-connect.sh            asks you for everything
#   scripts/phone-connect.sh --again    only reconnect (the phone was already paired with this PC)
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"   # also works when started with: sh scripts/x.sh
set -euo pipefail
. "$(dirname "${BASH_SOURCE[0]}")/_env.sh"
android_env

if [ "${1:-}" != "--again" ]; then
  say "Pairing (only needed once per PC)"
  echo "On the phone: Wireless debugging, then 'Pair device with pairing code'."
  echo "Type the IP address and port shown in that popup, for example 192.168.1.50:37215"
  read -rp "Pairing IP:port: " pair
  [ -n "$pair" ] || fail "Nothing typed."
  adb pair "$pair" || fail "Pairing failed. Check the code, and that the pairing popup is still open on the phone."
fi

say "Connecting"
echo "Now use the IP address and port on the MAIN Wireless debugging screen. It's a different port from pairing."
read -rp "Connect IP:port: " conn
[ -n "$conn" ] || fail "Nothing typed."
adb connect "$conn" || fail "Couldn't connect. Is Wireless debugging still on, and are you on the same Wi-Fi?"
say "Connected:"
adb devices
