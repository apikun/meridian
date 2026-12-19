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
| Sign-in | `crates/meridian-login/`, `crates/meridian-android/src/signin.rs` | The Microsoft device-code flow and the phone's account store (adapted from `meridian-launcher`'s `account.rs`), and the provider the title screen's sign-in page drives |
| Engine bridge | `crates/sunrise-client-gameplay/src/game/android.rs` | The `AndroidApp` the event loop needs, the launcher's arguments, and the touch-to-pointer mapping, filled in by the shell and read by the engine (`MERIDIAN PORT`) |
| Engine patches | `crates/sunrise-client-gameplay/src/game/runtime/loading_screen.rs`, `.../window_handler.rs`, `crates/sunrise-client/src/entry.rs` | The event loop builds with `with_android_app` on Android; fingers dispatch as pointer events; startup appends the hand-off arguments |
| Sign-in page | `crates/sunrise-hooks/src/signin.rs`, `crates/sunrise-hooks/src/title.rs`, `crates/sunrise-client/src/title.rs`, `crates/sunrise-client/src/title/{preset_buttons,draw}.rs` | The generic sign-in provider registry and the title screen's sign-in page over it (`MERIDIAN PORT`) |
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
   (`<home>/launch.json`), hands the stored account's renewed session to the engine
   (`--session-file`, "Sign-in" below) and changes into the profile's game folder.
3. The shell stores the `AndroidApp` and the hand-off arguments in the engine bridge
   (`game/android.rs`), registers the official Sunrise parts (`sunrise_official::register()`),
   its own hooks (the display cutout's insets) and the sign-in provider, then calls
   `sunrise_game::main_with` (`sunrise-official`'s built-ins) — the engine's own entry, the same
   one the desktop executable uses.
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

## Sign-in

The engine signs in nobody itself — it reads a session file at start (`read_client_auth`) and
hands live sessions to joins (`auth::current()`). The port carries the Microsoft sign-in the
horizon shell's launcher had, adapted from `meridian-launcher`'s `account.rs` (MIT,
docs/microsoft-account.md for the flow and the app registration):

- **`crates/meridian-login`** is the flow: `device_code` → the player approves
  `verification_uri` with `user_code` on any device → `wait_for_sign_in` polls → Xbox Live, XSTS,
  the Minecraft services, the owner gate (`entitlements/mcstore`) and the profile. `renew` turns
  a stored refresh token into a fresh session; a refused one marks the account
  `sign_in_required` in the store.
- **The store** keeps the accounts on the phone: `<home>/accounts.json` holds the public
  profiles and which one plays; each account's tokens live in `<home>/accounts/<uuid>.json`,
  owner-only (0600), the way the engine demands of session files. No keychain on Android — the
  app's private folder is the phone's.
- **At start**, `android_main` calls `restore_session` (`signin.rs`): a stored account is
  renewed quietly if its Minecraft token ran out, and the fresh session file goes to the engine
  as `--session-file`. Nothing stored, or a refresh Microsoft refused, starts the game offline
  as before.
- **On screen**, the title screen grew a sign-in page (`Mode::SignIn`, MERIDIAN PORT): the
  `sunrise_hooks::signin` registry takes one provider, the shell (`meridian-android`) registers
  it, and the page shows the flow's state — the user code with Copy and Open in Browser (through
  `MeridianActivity.copyText`/`openLink`, since the desktop opener and arboard have no Android
  backend), the sign-in phases, and the errors as they come. A finished sign-in hands the
  session to the engine's auth live (`poll_sign_in` → `auth::set_current` +
  `prepare_chat_keys`), so the account plays without a restart; the account-status fetch then
  unlocks Multiplayer as at any start.

A build without an app registration cannot sign in: `MERIDIAN_MSA_CLIENT_ID` (the run-time
variable wins over the build-time one) is empty, the title row hides, and the game stays
offline — the same story docs/microsoft-account.md tells for the desktop.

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
2. Microsoft account sign-in on the phone: the OAuth flow and the account store
   (`crates/meridian-login`), the session hand-off at start, and the title screen's sign-in
   page (see "Sign-in" above), so a real account plays instead of the default one.
3. The touch layout: the joystick and action buttons, the layout editor, and the Amethyst and
   Pojav layout imports, as the engine's input hooks grow the points they need.
4. The launcher UI: profiles, skins, Modrinth packs and shaders, and the world import/export,
   through the engine's platform registries (`sunrise_platform::{pages, settings}`); the sign-in
   page moves under it with the account switcher, sign-out and the offline-name profiles the
   horizon launcher had.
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
