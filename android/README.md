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

## Release

```sh
pnpm android:apk:release   # one minified APK per ABI
```

The APKs are written to `src-tauri/gen/android/app/build/outputs/apk/<abi>/release/`. To sign them,
set `ANDROID_KEYSTORE` (path to the keystore), `ANDROID_KEYSTORE_PASS` and `ANDROID_KEY_ALIAS`, or
`storeFile`, `password` and `keyAlias` in `src-tauri/gen/android/keystore.properties` (not
committed). Without them the APKs are unsigned and cannot be installed.

`.github/workflows/android.yml` builds the same APKs. It signs them when the repository has the
`ANDROID_KEYSTORE_B64`, `ANDROID_KEYSTORE_PASS` and `ANDROID_KEY_ALIAS` secrets.

## Layout

- `src-tauri/src/server.rs`: starts `br-server`, adds the app-private download folder on first launch
  and injects `window.__BR_LOCAL_SERVER__` into the page.
- `src-tauri/src/saf.rs`: Storage Access Framework access.
- `src-tauri/src/picker.rs` and `FolderPickerPlugin.kt` (under `src-tauri/gen/android`): the folder picker.
- `src-tauri/src/device.rs` and `DevicePlugin.kt`: the downloads notification (`KeepAliveService.kt`),
  external links, saving a copy of a comic and the server key (`KeyVault.kt`).

Store downloads default to `<data>/downloads`, which is removed when the app is uninstalled. For a
device folder they are written to `<data>/staging`, then copied in through SAF. A folder added before
write access was requested has to be added again before it can be changed.
