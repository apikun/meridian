# Meridian (Sunrise port) Android APKs

Use PowerShell 7.4 or newer on Windows (the scripts also run on Linux). Install the Rust
`aarch64-linux-android` target, Android platform 36, Build Tools 36.0.0, NDK 28.2.13676358,
`adb`, and a JDK 17 or newer (`javac` on PATH). Set `ANDROID_HOME` to the SDK.

This is the Android shell of **Meridian on Sunrise**: the same idea as
[10yukine/meridian](https://github.com/10yukine/meridian) — Minecraft: Java Edition played on a
phone, no JVM in the game — booting the [Sunrise](https://github.com/sunrise-org/sunrise) engine
instead of Horizon. What the shell and the engine patches do is documented in
[docs/meridian.md](../../docs/meridian.md).

## Build

From the repository root:

```powershell
pwsh -File packaging/android/Build-Apk.ps1 -Profile fast
```

The APK is `target/android/meridian-dev-arm64-v8a.apk`. The package is
`io.github.apikun.meridian.dev`, with Android 8.0 (API 26) as the minimum. The script aligns the
APK for 16 KB pages and signs it with the local key at `$HOME/.android/meridian-debug.keystore`
(made on first run). Keep this key to install later debug builds over an existing copy and
preserve its data.

## Build a signed release

Set these environment variables in the process that runs the build.

| Variable | Value |
| --- | --- |
| `MERIDIAN_RELEASE_KEYSTORE` | Path to the signing keystore |
| `MERIDIAN_RELEASE_KEY_ALIAS` | Signing key alias in that keystore |
| `MERIDIAN_RELEASE_STORE_PASS` | Keystore password |
| `MERIDIAN_RELEASE_KEY_PASS` | Signing key password |
| `MERIDIAN_MSA_CLIENT_ID` | The Azure app registration's client ID, for Microsoft sign-in (optional; a build without it stays offline) |

`MERIDIAN_MSA_CLIENT_ID` is baked into the release build (`option_env!`) and a run-time
`MERIDIAN_MSA_CLIENT_ID` overrides it. The registration is Meridian's own, personal Microsoft
accounts only, with public client flows on — what to register and what Mojang must approve
afterwards is docs/microsoft-account.md's first section. Never use another project's client ID.

```powershell
pwsh -File packaging/android/Build-Apk.ps1 -Release -VersionCode 1 -VersionName 0.1.0
```

`-Release` builds the non-debuggable `io.github.apikun.meridian` package using the Rust `release`
profile by default and writes `target/android/meridian-release-arm64-v8a.apk`. The build reads
the passwords from the environment and verifies the APK signature and 16 KB alignment. Keep the
release keystore and passwords outside the repository. Use the same signing key and increase the
version code for app updates.

## Prepare game files on the PC

Sunrise runs the game's own prepared resources, read from your own installation of the Minecraft
version pinned by `research-lock.json` (26.3) and the matching server JAR. Point `$minecraft` at
your Java Edition installation and `$serverJar` at the pinned server JAR on this PC:

```powershell
$resources = Join-Path $PWD '.local/sunrise-client/26.3'
cargo run --locked --profile fast -p sunrise-prepare -- --prepare --minecraft-dir $minecraft `
    --server-jar $serverJar --output $resources
```

Add `--complete` if your installation has the full assets and you want sounds and the full
completeness check. Keep the prepared files local. They are separate from the APK.

## Run on a phone

```powershell
pwsh -File packaging/android/Test-Phone.ps1 -Resources $resources
```

Use `-Serial <adb-serial>` when multiple devices are connected. The script installs with
`adb install -r`, copies the resource contents into the debug app's private
`files/.local/sunrise-client/26.3/` through ADB, then launches `MeridianActivity` (NativeActivity,
`java/`) and saves the startup logcat beside the APK. It uploads a temporary tar archive to
Android's shell storage, extracts it under `run-as`, and removes the archive.

The capture includes game output under `RustStdoutStderr` and Android activity messages under
`RustAndroidGlue`.

The resource copy is for the first setup. It refuses to replace existing resources and checks
that the PC output matches the checkout's Minecraft and preparation versions. On repeat launches,
omit `-Resources` to use the existing copy. Use `-InstallOnly` to stage the APK and optional
resources without opening the app.

The native bootstrap smoke check ends when Android opens the activity and the app has a live
process. Test rendering, touch, and save/resume separately on a disposable world.

## What v1 does not do yet

The v1 shell starts the engine and maps touch to pointer input (docs/meridian.md has the full
list). Microsoft account sign-in on the phone is in (the title screen's Sign in row;
docs/meridian.md's "Sign-in"): what is still to come is the touch layout editor, the profile and
skins screens and wasm mods; `docs/meridian.md`'s roadmap tracks them.
