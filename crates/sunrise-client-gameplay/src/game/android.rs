//! MERIDIAN PORT: the Android bridge (docs/meridian.md, "Engine patches"). The engine is built
//! for desktop first; on a phone, Meridian's shell (`crates/meridian-android`) runs the same
//! engine from NativeActivity, and the few places where a desktop assumption shows through come
//! here instead. Three small services:
//!
//! 1. the `AndroidApp` NativeActivity gave the process, which winit's event loop cannot build
//!    without (`runtime/loading_screen.rs`);
//! 2. the launcher's extra game arguments, read by the engine's startup
//!    (`sunrise_client::entry::prepare`);
//! 3. touch-to-pointer mapping, so fingers drive the desktop input path the engine already has
//!    (docs/meridian.md, "Input").
//!
//! Compiled only for an Android client build; every other target never sees this module.
#![allow(clippy::wildcard_imports)]

use std::sync::OnceLock;
use winit::event::{ElementState, MouseButton, TouchPhase, WindowEvent};
use winit::platform::android::activity::AndroidApp;

static ANDROID_APP: OnceLock<AndroidApp> = OnceLock::new();
static LAUNCH_ARGS: OnceLock<Vec<String>> = OnceLock::new();

/// Meridian's shell stores the app here before the engine starts; the event loop takes it once,
/// when it builds. A second activity in the same process is refused by the shell (one event loop
/// per process), so `set` losing to an older value is a bug it reports, not a player's problem.
pub fn set_android_app(app: AndroidApp) -> Result<(), AndroidApp> {
    ANDROID_APP.set(app)
}

/// The app, for the shell's own JNI calls (the display cutout's insets, haptics).
pub fn android_app() -> Option<&'static AndroidApp> {
    ANDROID_APP.get()
}

/// The app, cloned for the event loop builder in `runtime/loading_screen.rs`.
pub(crate) fn take_android_app() -> Option<AndroidApp> {
    ANDROID_APP.get().cloned()
}

/// Meridian's shell stores the launcher's extra game arguments here before the engine starts;
/// `sunrise_client::entry::prepare` appends them to the command it validates.
pub fn set_launch_args(args: Vec<String>) {
    let _ = LAUNCH_ARGS.set(args);
}

/// The stored arguments, exactly once per process.
pub fn launch_args() -> Option<Vec<String>> {
    LAUNCH_ARGS.get().cloned()
}

/// NativeActivity reports fingers as winit `Touch` events; the engine's input path speaks the
/// desktop devices it already has. This maps one touch onto them: the first contact moves the
/// pointer and presses its left button, a move drags it, and lifting the finger releases the
/// button. Cancelled counts as released, so a stray cancel never leaves a button stuck down.
///
/// This is the basic layer every menu click and look-drag runs on; Meridian's own touch layout
/// (the joystick and the action buttons, Meridian's flagship feature) sits on top of it and is
/// the next port item (docs/meridian.md, "Roadmap").
pub fn pointer_events(event: WindowEvent) -> Vec<WindowEvent> {
    match event {
        WindowEvent::Touch(touch) => {
            let device_id = touch.device_id;
            // The vendored winit reports the touch's position in physical pixels directly.
            let position = touch.location;
            match touch.phase {
                TouchPhase::Started => vec![
                    WindowEvent::CursorMoved {
                        device_id,
                        position,
                    },
                    WindowEvent::MouseInput {
                        device_id,
                        state: ElementState::Pressed,
                        button: MouseButton::Left,
                    },
                ],
                TouchPhase::Moved => vec![WindowEvent::CursorMoved {
                    device_id,
                    position,
                }],
                TouchPhase::Ended | TouchPhase::Cancelled => vec![WindowEvent::MouseInput {
                    device_id,
                    state: ElementState::Released,
                    button: MouseButton::Left,
                }],
            }
        }
        other => vec![other],
    }
}
