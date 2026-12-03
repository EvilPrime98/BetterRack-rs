# BetterRack for Android

A Tauri 2 app (`dev.betterrack.android`): `br-server` runs on the device, on a random loopback port with a
new API key each launch, and `web-react` is shown in the system WebView. The Capacitor app
(`web-react/android`) is a separate client that is also named "BetterRack".

## Build

Needs the Android SDK and NDK (`ANDROID_HOME`, `NDK_HOME`), a JDK, the Rust Android targets, and
`pnpm install` in both `web-react/` and this folder.

```sh
pnpm android:apk   # debug APK for arm64 and x86_64; builds web-react first
```

The APK is written to `src-tauri/gen/android/app/build/outputs/apk/universal/debug/`.

## Layout

- `src-tauri/src/server.rs`: starts `br-server` and injects `window.__BR_LOCAL_SERVER__` into the page.
- `src-tauri/src/saf.rs`: Storage Access Framework access.
- `src-tauri/src/picker.rs` and `FolderPickerPlugin.kt` (under `src-tauri/gen/android`): the folder picker.

Store downloads are written to `<data>/staging`, then copied into the chosen folder through SAF. A folder
added before write access was requested has to be added again. Creating, deleting, moving and flattening
library files are rejected on device folders, and their controls are hidden.
