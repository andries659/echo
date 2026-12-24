#!/usr/bin/env bash
# Start the ECHO server.
#   scripts/server.sh          this PC only (127.0.0.1:8787), for the desktop app
#   scripts/server.sh --lan    all network interfaces, so a phone on your Wi-Fi can reach it
#
# Set ECHO_KLIPY_KEY in the environment or your .env to turn the GIF picker on.
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"   # also works when started with: sh scripts/x.sh
set -euo pipefail
. "$(dirname "${BASH_SOURCE[0]}")/_env.sh"
need cargo "Install Rust from https://rustup.rs"
cd "$ROOT"
case "${1:-}" in
  "") ;;
  --lan)
    export ECHO_BIND="0.0.0.0:$PORT"
    ip="$(lan_ip)"
    [ -n "$ip" ] || ip="YOUR-PC-IP"
    say "Listening on every network interface. In the phone app, use the address  http://$ip:$PORT"
    echo "If the phone can't connect, open the port:  sudo ufw allow $PORT/tcp"
    ;;
  *) fail "Unknown option '$1'. Use --lan or nothing." ;;
esac
say "Starting the server (Ctrl+C stops it)"
exec cargo run -p echo-server
