# ECHO on Android

The same Tauri project builds an Android app. The Rust core, the network client and the React interface are all shared with the desktop app. On a phone the layout changes: you see one screen at a time (conversation list or conversation), settings fill the whole screen, the composer has a Send button, the Android back button works, and you tap your own message to edit or delete it.

You build the APK on your Linux PC with Android Studio's SDK and NDK. The server keeps running on your PC, and the phone connects to it over your Wi-Fi.

## 1. One-time setup

You need Android Studio with these installed (Settings → Languages & Frameworks → Android SDK):

- **SDK Platforms:** one recent platform, for example Android 15 (API 35)
- **SDK Tools:** Android SDK Build-Tools, Android SDK Platform-Tools, NDK (Side by side), Android SDK Command-line Tools

Add these lines to `~/.bashrc` (or `~/.zshrc`), then open a new terminal. Adjust the paths if Android Studio or the SDK lives somewhere else. The SDK path is shown at the top of the same settings page.

```sh
export JAVA_HOME="$HOME/android-studio/jbr"        # or /opt/android-studio/jbr, the JDK bundled with Android Studio
export ANDROID_HOME="$HOME/Android/Sdk"
export NDK_HOME="$ANDROID_HOME/ndk/$(ls -1 $ANDROID_HOME/ndk | sort -V | tail -1)"
export PATH="$ANDROID_HOME/platform-tools:$PATH"
```

Add the Rust targets for Android:

```sh
rustup target add aarch64-linux-android armv7-linux-androideabi i686-linux-android x86_64-linux-android
```

Check the setup: `java -version`, `adb version` and `ls $NDK_HOME` should all work.

## 2. Generate the Android project (once)

```sh
cd apps/desktop
npm install
npm run tauri android init
```

This creates `apps/desktop/src-tauri/gen/android`, a normal Gradle project. It's listed in `.gitignore`, so it isn't committed. Run `init` again only if you delete that folder.

## 3. Start the server so the phone can reach it

By default the server only listens on `127.0.0.1`, which only the PC itself can reach. Start it on all network interfaces instead:

```sh
ECHO_BIND=0.0.0.0:8787 cargo run -p echo-server
```

Find your PC's address on your local network:

```sh
hostname -I | awk '{print $1}'      # for example 192.168.1.20
```

If you use a firewall, open the port: `sudo ufw allow 8787/tcp` (ufw) or `sudo firewall-cmd --add-port=8787/tcp` (firewalld).

From the phone's browser, `http://192.168.1.20:8787/health` should answer. If it doesn't, the phone and PC aren't on the same network, or the firewall is blocking the port.

## 4. Run it on your phone (development, with live reload)

1. On the phone, turn on Developer options (Settings → About phone → tap **Build number** 7 times), then turn on **USB debugging**.
2. Plug the phone in and accept the "Allow USB debugging?" prompt. `adb devices` should list the phone as `device`.
3. Run:

   ```sh
   cd apps/desktop
   npm run tauri android dev
   ```

   Desktop dev (`npm run tauri dev`, Vite on port 1420) and phone dev (Vite on port 1430, set in `src-tauri/tauri.android.conf.json`) use different ports, so you can run both at once in two terminals. The second Rust build waits briefly for the first one's build lock, then carries on.

   The first build takes several minutes because Gradle downloads its dependencies. The app then opens on the phone. Changes to the React code reload instantly. Changes to Rust code rebuild and reinstall the app.

   If the CLI asks which device to use, pick your phone. The CLI tells the dev server to listen on your PC's network address so the phone can load the interface. Your phone and PC must be on the same Wi-Fi for this.

4. On the sign-in screen, tap **Change server** at the bottom and enter `http://192.168.1.20:8787` (your PC's address from step 3). Then sign in or create an account.

To use the Android emulator instead of a phone, start an emulator from Android Studio's Device Manager before step 3. On the emulator, use `http://10.0.2.2:8787` as the server address: that's how the emulator reaches the PC.

## 5. Build an APK to install

A debug APK installs directly, with no signing setup:

```sh
cd apps/desktop
npm run tauri android build -- --debug --apk --target aarch64
adb install -r src-tauri/gen/android/app/build/outputs/apk/universal/debug/app-universal-debug.apk
```

`--target aarch64` builds only for 64-bit ARM, which covers almost every phone from the last several years and is much faster than building all four architectures. Leave it out to build for every architecture. You can also copy the APK to the phone and open it there. Android asks you to allow installing from that source.

A **release** APK (`npm run tauri android build -- --apk`) is smaller and faster, but Android refuses to install it until it's signed. Follow Tauri's guide to create a keystore and configure signing: <https://v2.tauri.app/distribute/sign/android/>. Never commit the keystore or its passwords.

## If the phone can't connect

On a real phone, `tauri android dev` loads the interface from your PC's network address (`http://<PC IP>:1430`), not from `localhost`. The app then reaches the server on port 8787 the same way. So if the phone can't reach your PC over Wi-Fi, both fail at once.

1. **Check the server isn't only listening on the PC itself.** On the PC, run `ss -ltnp | grep -E '8787|1430'`. You want `0.0.0.0:8787`. If it shows `127.0.0.1:8787`, your `.env` (copied from `.env.example`) is setting `ECHO_BIND=127.0.0.1:8787`. Start the server with `ECHO_BIND=0.0.0.0:8787`, which takes priority over `.env`.
2. **Test from the phone's browser.** Open `http://<PC IP>:8787/health`. If it doesn't load, either your firewall is blocking the ports, or the router keeps Wi-Fi devices apart ("client isolation" or "AP isolation", common on guest networks). To open the ports:
   - ufw: `sudo ufw allow 8787/tcp && sudo ufw allow 1420:1421/tcp && sudo ufw allow 1430:1431/tcp`
   - firewalld: `sudo firewall-cmd --add-port=8787/tcp --add-port=1420-1421/tcp --add-port=1430-1431/tcp`
3. **Or skip Wi-Fi and use the USB cable.** Run `adb reverse tcp:8787 tcp:8787` (and `tcp:1430`, `tcp:1431` for dev mode). Then:
   - In the app, use `http://127.0.0.1:8787` as the server address.
   - For dev mode, run `npm run tauri android dev -- --host 127.0.0.1`.
   - Run `adb reverse` again after replugging the phone.

## How the Android build differs from desktop

- **Sign-in storage:** the refresh token is encrypted with a key held in the Android Keystore, and only the encrypted value is saved in the app's private storage. Uninstalling the app removes it. If the Keystore can't be opened, the app works but asks you to sign in each time, and a banner says so. It never falls back to saving the token unencrypted.
- **Networking:** all traffic goes through the Rust core, the same as desktop. Plain `http://` works for a server on your own network. Use `https://` for any server reachable from the internet.
- **Active sessions:** the device shows up as "ECHO on Android".

## Known limitations

- The Android Keystore support uses the `android-keyring` crate, which calls itself experimental. If you find you're signed out after restarting the app, tell me and I'll look at it.
- Rust logs go to standard output, which Android discards, so they aren't in `adb logcat`. Errors still show up in the app itself.
- Profile pictures and banners are fetched by the Rust core and cached in the app's cache folder, the same as on desktop. Picking an image uses Android's file picker.
- There are no push notifications. Messages arrive only while the app is open, and it reconnects when you return to it.
- The layout leaves room for the status bar and notch using the system's safe-area values. Some Android versions report these as zero inside apps, in which case content can sit under the status bar. Tell me if you see that on your phone.
- Voice channels use the phone's WebView (WebRTC) and ask for microphone permission the first time you join. The permission is declared in the vendored notification plugin's manifest (`src-tauri/vendor/README.md`), so it is picked up by the build. Voice stops when Android freezes the app in the background, as messages do; it hasn't been run on a phone yet. Re-run `npm run tauri android dev` after pulling this phase so Gradle merges the new permissions.
- iOS uses the same code but needs a Mac with Xcode to build, so it hasn't been tried.
