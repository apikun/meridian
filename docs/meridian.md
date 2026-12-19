# Meridian on Sunrise

**Meridian** is the Android port of Minecraft: Java Edition that
[10yukine/meridian](https://github.com/10yukine/meridian) ships: a touch-first phone client with
no JVM in the game. That project boots the Horizon engine. This branch is the same product idea
built on **[Sunrise](https://github.com/sunrise-org/sunrise)** instead: the Minecraft rewrite in
Rust becomes the game, and Meridian's shell boots it from NativeActivity on a phone.

The branch is the Sunrise tree (the whole engine, its docs and its history-free single commit on
top) plus the pieces in the table below. Nothing on the desktop path changed: every engine patch
is `#[cfg(target_os = "android")]` and marked `MERIDIAN PORT`, so a desktop `cargo build` of
`sunrise-official` behaves exactly as upstream's does.

## What is in the port

| Piece | Path | What it is |
| --- | --- | --- |
| Android shell | `crates/meridian-android/` | `libmeridian.so`: NativeActivity's `android_main` (via the `meridian_on_create` forwarder), the launcher hand-off, the JNI helpers and the shell's own hooks, adapted from 10yukine/meridian's crate of the same name |
| Engine bridge | `crates/sunrise-client-gameplay/src/game/android.rs` | The `AndroidApp` the event loop needs, the launcher's arguments, and the touch-to-pointer mapping, filled in by the shell and read by the engine (`MERIDIAN PORT`) |
| Engine patches | `crates/sunrise-client-gameplay/src/game/runtime/loading_screen.rs`, `.../window_handler.rs`, `crates/sunrise-client/src/entry.rs` | The event loop builds with `with_android_app` on Android; fingers dispatch as pointer events; startup appends the hand-off arguments |
| Android packaging | `packaging/android/` | `AndroidManifest.xml`, the Java glue (`java/`, MeridianActivity), `Build-Apk.ps1`, `Test-Phone.ps1`, the icons (`res/`), the build guide (`README.md`), adapted from 10yukine/meridian's |
| This document | `docs/meridian.md` | The port's architecture and roadmap |

## How a start works

1. Android taps the icon. `MeridianActivity` (NativeActivity, `java/`) loads `libmeridian.so` and
   calls `meridian_on_create` (`crates/meridian-android/src/native_mods.rs`), which hands control
   to android-activity's `ANativeActivity_onCreate`; that spawns the thread running
   `android_main`.
2. `android_main` (`crates/meridian-android/src/lib.rs`) raises the thread's stack floor to the
   engine's worker size (the `.init_array` trick the horizon shell used), makes the app's private
   folder the game home (`SUNRISE_HOME`), reads the launcher's hand-off file
   (`<home>/launch.json`) and changes into the profile's game folder.
3. The shell stores the `AndroidApp` and the hand-off arguments in the engine bridge
   (`game/android.rs`), registers the official Sunrise parts (`sunrise_official::register()`) and
   its own hooks (the display cutout's insets), then calls `sunrise_game::main_with`
   (`sunrise-official`'s built-ins) — the engine's own entry, the same one the desktop
   executable uses.
4. The engine's startup (`sunrise_client::entry::prepare`) appends the hand-off arguments, the
   event loop builds with the stored app, and the game runs. Fingers reach the desktop input path
   through the touch mapping; when the engine ends, the process exits so Android starts a fresh
   one next time.

## Hand-off

`<home>/launch.json` is the file a Meridian launcher process writes before it starts the game:

```json
{
  "profile": "default",
  "args": ["--fullscreen"]
}
```

`profile` names the folder under `<home>/profiles/` the process changes into; `args` carries
extra game arguments in the shape the desktop command line takes (`--fullscreen`, `--creative`,
...). With no file, or one that does not parse, the default profile runs with no extras, and the
log says so. v1 ships no launcher UI: the default profile is what runs (see the roadmap). The
same `meridian_on_create` forwarder the horizon shell has is kept, so a validated custom game
library can still replace the bundled one (`MERIDIAN_GAME_LIBRARY`).

## Input

The engine's input path speaks the desktop devices it has. On Android, NativeActivity reports
fingers as winit `Touch` events, and the bridge maps one touch onto the pointer: first contact
moves the pointer and presses the left button, a move drags it, lifting releases it. That is what
menus, the HUD and look-drag run on. The touch layout editor — Meridian's joystick, its movable
action buttons and the import of Amethyst and Pojav layouts — is the flagship item still to port;
it sits on top of this layer and replaces it per layout, which is why the mapping lives in one
place (`game/android.rs::pointer_events`).

## Building

See [packaging/android/README.md](../packaging/android/README.md). A host `cargo check -p
meridian-android` is cheap: the crate is `cfg(target_os = "android")`, so other targets build an
empty library and no engine code. A real build is
`cargo build -p meridian-android --target aarch64-linux-android --profile fast` with the NDK's
clang wrapper as the linker (the script sets it up).

## Roadmap

Ported and working, in v1 order of landing:

1. The shell, the hand-off, the engine patches and the packaging above (this commit).
2. Microsoft account sign-in on the phone: the horizon shell's OAuth flow
   (`horizon-client/src/mobile_launcher/auth.rs`) against the engine's account store, so a real
   account plays instead of the default one.
3. The touch layout: the joystick and action buttons, the layout editor, and the Amethyst and
   Pojav layout imports, as the engine's input hooks grow the points they need.
4. The launcher UI: profiles, skins, Modrinth packs and shaders, and the world import/export,
   through the engine's platform registries (`sunrise_platform::{pages, settings}`).
5. Wasm mods on the phone: the wasm std member and the mod compiler hooks the horizon shell
   carries (`build.rs`, `set_mod_compiler`), once a wasm mod host lands in the engine's mod
   stack.
6. The perf and haptics surface: the frame pacing hooks (the screen's fastest refresh rate is
   already read), vibration for blocks broken and hits taken, and the gyroscope for look.

## Attribution

The Android shell, the Java glue and the packaging adapt 10yukine/meridian's work
(MIT-licensed; the adapted files carry their notices), which itself adapts Starling's. The
engine is Sunrise's. This port keeps Sunrise's PolyForm-Shield license for the tree it adds to;
the MIT-licensed adapted files stay under MIT with their headers kept.
