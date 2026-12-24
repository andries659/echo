#!/usr/bin/env bash
# Run the desktop app in development (start the server in another terminal first: scripts/server.sh).
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"   # also works when started with: sh scripts/x.sh
set -euo pipefail
. "$(dirname "${BASH_SOURCE[0]}")/_env.sh"
need cargo "Install Rust from https://rustup.rs"
need npm "Install Node.js."
npm_install_if_needed
cd "$APP"
say "Starting the desktop app (Ctrl+C stops it)"
exec npm run tauri dev
