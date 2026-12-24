# Helper scripts

Run these from anywhere inside the repo. `scripts/echo.sh` shows a menu of all of them.

| Script | What it does |
| --- | --- |
| `scripts/server.sh` | Starts the server on this PC only (`127.0.0.1:8787`). |
| `scripts/server.sh --lan` | Starts it on every network interface so a phone on your Wi-Fi can reach it, and prints the address to type into the phone app. |
| `scripts/dev.sh` | Runs the desktop app (`npm install` the first time). |
| `scripts/phone-connect.sh` | Pairs and connects your phone over wireless debugging. `--again` skips pairing. |
| `scripts/phone-reverse.sh` | `adb reverse` so the phone reaches the server (8787) and the live-reload dev server (1430, 1431) as `127.0.0.1`. `phone-dev.sh` does this for you. |
| `scripts/phone-dev.sh` | Runs the app on the phone with live reload. |
| `scripts/phone-install.sh` | Builds a debug APK (64-bit ARM; `--all` for every architecture) and installs it. |

The Android scripts find Android Studio's JDK, the SDK and the newest NDK on their own (see `_env.sh`). If yours are somewhere unusual, `export JAVA_HOME=...` and `ANDROID_HOME=...` first. Wireless debugging needs Android 11 or newer, and the phone and PC on the same Wi-Fi. See [ANDROID.md](ANDROID.md) for the full guide.
