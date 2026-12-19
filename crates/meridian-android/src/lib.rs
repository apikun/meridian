//! Meridian's Android entry (`libmeridian.so`). NativeActivity calls [`android_main`], which
//! boots the sunrise engine with the app's private folder as its home and the default profile's
//! folder as its game folder: saves, options and logs, and the prepared resources at
//! `.local/sunrise-client/<version>`, where `sunrise-prepare` writes them on a PC
//! (packaging/android/README.md). android-activity sends stdout and stderr to logcat (tag
//! `RustStdoutStderr`).
//!
//! This is the sunrise-powered rewrite of 10yukine/meridian's Android shell: where that project
//! booted the horizon engine (`horizon_game::main`), this one registers the official Sunrise
//! parts through `sunrise_platform::hooks` and starts `sunrise_game::main_with`, the engine's
//! own entry (docs/layers.md, "How a Sunrise crate plugs in"). What the port adds to the engine
//! itself is listed in docs/meridian.md ("Engine patches").
#![cfg(target_os = "android")]

use sunrise_client_gameplay::game::android;
use winit::platform::android::activity::AndroidApp;

mod activity;
mod launch;
mod native_mods;
mod signin;

/// The event-loop thread's stack: `sunrise-threads::GAME_THREAD_STACK_BYTES` (8 MiB, the worker
/// floor `stack_for` enforces) plus headroom for the client tick this thread also runs. Like the
/// horizon shell, this is set while the library loads, before android-activity spawns the thread
/// that calls [`android_main`], so std's default becomes this floor.
const MAIN_STACK: &str = "12582912"; // 12 MiB = 8 MiB + 4 MiB headroom
const GAME_THREAD_STACK_BYTES: usize = 8 * 1024 * 1024;
const _: () = assert!(GAME_THREAD_STACK_BYTES == 8 * 1024 * 1024);

/// Runs when Android loads the library, before NativeActivity starts the thread that calls
/// [`android_main`].
#[used]
#[unsafe(link_section = ".init_array")]
static MAIN_STACK_AT_LOAD: extern "C" fn() = {
    extern "C" fn set_main_stack() {
        // SAFETY: runs while the library loads, before any thread of this library exists.
        unsafe { std::env::set_var("RUST_MIN_STACK", MAIN_STACK) };
    }
    set_main_stack
};

/// Flushes Rust stdio and ends the process directly: Android must not reuse this process for the
/// next launch (winit makes one event loop per process), and the engine's exit path runs no C++
/// destructors against live Android UI or ART JIT threads.
fn exit_process_now() -> ! {
    let _ = std::io::Write::flush(&mut std::io::stdout());
    let _ = std::io::Write::flush(&mut std::io::stderr());
    // SAFETY: libc's immediate exit; no atexit handlers registered that need to run.
    unsafe { libc::_exit(0) }
}

#[unsafe(no_mangle)]
fn android_main(app: AndroidApp) {
    eprintln!("Meridian: android_main");
    let Some(home) = app.internal_data_path() else {
        eprintln!("Meridian: Android gave the app no internal data folder");
        return;
    };
    let tmp = home.join("tmp");
    if let Err(error) =
        std::fs::create_dir_all(&tmp).and_then(|()| std::env::set_current_dir(&home))
    {
        eprintln!("Meridian: cannot use {}: {error}", home.display());
        return;
    }
    // SAFETY: no thread of ours reads the environment yet: the engine has not started.
    // Android's /data/local/tmp is not the app's to write.
    unsafe {
        // The game home: settings, accounts, `.sunrise-cache` and the prepared resources
        // (`.local/sunrise-client/<version>`) live here, as `--home` names on a computer.
        std::env::set_var("SUNRISE_HOME", &home);
        std::env::set_var("TMPDIR", &tmp);
    }
    // The engine's event loop cannot build on Android without this app
    // (crates/sunrise-client-gameplay/src/game/runtime/loading_screen.rs, "MERIDIAN PORT").
    if android::set_android_app(app).is_err() {
        eprintln!("Meridian: activity started again in a running process; exiting for a fresh one");
        exit_process_now();
    }
    // The launcher's hand-off (docs/meridian.md, "Hand-off"): the arguments the game runs with,
    // and the profile folder the process changes into, as `--game-dir` names on a computer.
    let mut launch = launch::take(&home);
    // The stored account, renewed quietly when its Minecraft token ran out: the session file
    // the engine reads once and deletes (docs/meridian.md, "Sign-in"). Nothing stored, or a
    // refresh Microsoft refused, starts the game offline as before; the title screen's Sign in
    // offers the fresh one.
    if let Some(path) = signin::restore_session(&home) {
        launch.push("--session-file", &path.to_string_lossy());
    }
    let game_dir = launch.game_dir(&home);
    if let Err(error) =
        std::fs::create_dir_all(&game_dir).and_then(|()| std::env::set_current_dir(&game_dir))
    {
        eprintln!(
            "Meridian: cannot use profile {}: {error}",
            game_dir.display()
        );
        return;
    }
    android::set_launch_args(launch.args());
    // The official Sunrise parts, exactly as the desktop executable registers them
    // (crates/sunrise-official/src/main.rs), then the engine itself. The engine's safe-area
    // hook comes from this shell: the display cutout's insets reach the HUD on a phone
    // (crates/meridian-android/src/activity.rs). The sign-in registers its provider, the title
    // screen's Sign in row and its lang file the same way.
    sunrise_official::register();
    activity::register_meridian_hooks();
    signin::register();
    sunrise_game::main_with(sunrise_official::BUILTINS);
    eprintln!("Meridian: the engine returned; ending the process");
    exit_process_now();
}
