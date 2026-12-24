# Shared setup for the ECHO scripts. Sourced by the others, not run by itself.
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
APP="$ROOT/apps/desktop"
PORT=8787

say()  { printf '\n\033[1;36m==>\033[0m %s\n' "$*"; }
fail() { printf '\n\033[1;31mFAILED:\033[0m %s\n' "$*" >&2; exit 1; }

need() { command -v "$1" >/dev/null 2>&1 || fail "'$1' isn't installed or isn't on your PATH. $2"; }

lan_ip() { hostname -I 2>/dev/null | awk '{print $1}'; }

# Find Android Studio's JDK, the Android SDK and the newest NDK. Anything you
# already exported is kept.
android_env() {
  if [ -z "${JAVA_HOME:-}" ]; then
    for d in "$HOME/android-studio/jbr" /opt/android-studio/jbr /snap/android-studio/current/android-studio/jbr /usr/local/android-studio/jbr; do
      [ -d "$d" ] && JAVA_HOME="$d" && break
    done
  fi
  export JAVA_HOME
  [ -n "${JAVA_HOME:-}" ] || fail "Couldn't find Android Studio's JDK. Set JAVA_HOME first, e.g.  export JAVA_HOME=\$HOME/android-studio/jbr"
  export ANDROID_HOME="${ANDROID_HOME:-$HOME/Android/Sdk}"
  [ -d "$ANDROID_HOME" ] || fail "Couldn't find the Android SDK at $ANDROID_HOME. Set ANDROID_HOME first."
  if [ -z "${NDK_HOME:-}" ]; then
    local newest
    newest="$(ls -1 "$ANDROID_HOME/ndk" 2>/dev/null | sort -V | tail -1)"
    [ -n "$newest" ] || fail "No NDK in $ANDROID_HOME/ndk. Install it in Android Studio: SDK Manager, SDK Tools, NDK (Side by side)."
    NDK_HOME="$ANDROID_HOME/ndk/$newest"
  fi
  export NDK_HOME
  export PATH="$ANDROID_HOME/platform-tools:$PATH"
  need adb "It comes with the Android SDK (platform-tools)."
}

npm_install_if_needed() {
  if [ ! -d "$APP/node_modules" ]; then
    say "First run: npm install"
    (cd "$APP" && npm install) || fail "npm install failed."
  fi
}

# Exactly one phone must be connected.
one_phone() {
  local n
  n="$(adb devices | awk 'NR>1 && $2=="device"' | wc -l)"
  [ "$n" -ge 1 ] || fail "No phone is connected. Run  scripts/phone-connect.sh  (wireless) or plug it in with USB debugging on."
  [ "$n" -eq 1 ] || fail "More than one device is connected. Disconnect the others (adb disconnect) and try again."
}
