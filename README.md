<p align="center">
  <img src="docs/media/banner.webp" alt="Sunrise: the game you know, rebuilt in Rust" width="100%">
</p>

<h1 align="center">Meridian</h1>

<p align="center">
  <strong>Minecraft: Java Edition 26.3 on Android, powered by Sunrise.</strong><br>
  The Meridian phone port — touch-first, no JVM in the game — booting the
  <a href="https://github.com/sunrise-org/sunrise">Sunrise</a> engine instead of Horizon.
</p>

<p align="center">
  <a href="docs/meridian.md"><strong>The port's architecture</strong></a> ·
  <a href="packaging/android/README.md"><strong>Build the APK</strong></a> ·
  <a href="https://github.com/10yukine/meridian"><strong>Upstream Meridian (Horizon)</strong></a> ·
  <a href="https://github.com/sunrise-org/sunrise"><strong>The engine</strong></a>
</p>

---

## What this branch is

A working port of [10yukine/meridian](https://github.com/10yukine/meridian)'s Android shell onto
[Sunrise](https://github.com/sunrise-org/sunrise), Sunrise's Rust rewrite of Minecraft:

- **`crates/meridian-android`** — the phone's entry (`libmeridian.so`). NativeActivity's
  `android_main` sets the game home, reads the launcher's hand-off, registers the official
  Sunrise parts and Meridian's own hooks, and starts `sunrise_game::main_with`, the engine's own
  entry.
- **Four small `MERIDIAN PORT` patches in the engine** (all `#[cfg(target_os = "android")]`): the
  event loop accepts the NativeActivity app, fingers dispatch as pointer events, and the startup
  reads the hand-off arguments. The desktop build is byte-for-byte upstream behavior.
- **`packaging/android/`** — the manifest, the Java glue (MeridianActivity), the APK build script
  and the phone test script, adapted from the upstream project's.
- The **full Sunrise engine**, unchanged otherwise, with its own docs.

Everything is described in [docs/meridian.md](docs/meridian.md), with the roadmap (Microsoft
sign-in on the phone, the touch layout editor, the launcher UI, wasm mods).

## Try it

```powershell
# One-time: prepare the game files from your own Java Edition installation.
$resources = Join-Path $PWD '.local/sunrise-client/26.3'
cargo run --locked --profile fast -p sunrise-prepare -- --prepare `
    --minecraft-dir <your .minecraft> --server-jar <server jar> --output $resources

# Build the APK and install it with the resources on a phone.
pwsh -File packaging/android/Build-Apk.ps1 -Profile fast
pwsh -File packaging/android/Test-Phone.ps1 -Resources $resources
```

You need an ARM64 phone running Android 8.0 or later with Vulkan support. Details, signing and
the release build: [packaging/android/README.md](packaging/android/README.md).

## The engine underneath

Everything below `crates/sunrise-*` is
[Sunrise](https://github.com/sunrise-org/sunrise) — the same rules and the same terrain as the
Java game, checked against it by differential tests, in one native program with no Java. Its
README, its docs and its roadmap live here unchanged; start at
[docs/layers.md](docs/layers.md) for how a crate plugs in, and at
[docs/meridian.md](docs/meridian.md) for how this port plugs in.

## Licenses

The engine tree keeps Sunrise's PolyForm-Shield license (`LICENSE`). The adapted Meridian files
(`crates/meridian-android`, `packaging/android/java`) stay under MIT with their original
notices kept ([details](docs/meridian.md#attribution)).
