//! What the NDK cannot do, `MeridianActivity` (`packaging/android/java`) does, reached over JNI;
//! and what the engine asks of its platform, the shell answers through `sunrise_platform::hooks`
//! (docs/layers.md, "How a Sunrise crate plugs in"). Adapted from 10yukine/meridian's
//! `crates/meridian-android/src/activity.rs`, which credits Starling's `android.rs`.
//!
//! v1 carries what the engine's [`Hooks`] can ask for on a phone: the display cutout's insets
//! (`safe_area`) and the screen's fastest refresh rate, which feeds the game's frame pacing once
//! a hook for it exists. The sign-in (`signin.rs`) adds the browser (`openLink`) and the
//! clipboard (`copyText`) the device-code flow needs. The rest of the Meridian set (pointer
//! capture, the file pickers, haptics, gyroscope, multicast) waits for matching engine hook
//! points (docs/meridian.md, "Roadmap"); the Java side already implements all of them.
use jni::objects::{JObject, JString, JValue};
use sunrise_platform::hooks::{Hooks, Insets};

/// The shell's in-game part: registered like any Sunrise crate's hooks, before the game starts.
pub(crate) static MERIDIAN_HOOKS: MeridianHooks = MeridianHooks;

struct MeridianHooks;

impl Hooks for MeridianHooks {
    /// The physical pixels the display cutout reserves, so the HUD keeps clear of the camera.
    fn safe_area(&self, _target: [u32; 2]) -> Option<Insets> {
        let [left, top, right, bottom] = safe_insets();
        let inset = left.max(top).max(right).max(bottom);
        (inset > 0).then_some(Insets {
            left,
            top,
            right,
            bottom,
        })
    }
}

/// Registers the shell's part with the engine's hook registry. Panics are fine here: nothing has
/// started yet, and Android reports them through logcat.
pub(crate) fn register_meridian_hooks() {
    if let Err(error) = sunrise_platform::hooks::register(&MERIDIAN_HOOKS) {
        eprintln!("Meridian: the Android hooks did not register: {error}");
    }
}

/// Runs `f` with the activity on the calling thread, which stays attached to the VM. None when
/// the call threw (the exception is logged and cleared).
fn with_activity<R>(
    f: impl FnOnce(&mut jni::JNIEnv, &JObject) -> jni::errors::Result<R>,
) -> Option<R> {
    let app = sunrise_client_gameplay::game::android::android_app()?;
    // SAFETY: the VM and the activity are NativeActivity's, alive as long as the process; the
    // activity is a global reference, which this neither deletes nor keeps.
    let vm = unsafe { jni::JavaVM::from_raw(app.vm_as_ptr().cast()) }.ok()?;
    let mut env = vm.attach_current_thread_permanently().ok()?;
    let activity = unsafe { JObject::from_raw(app.activity_as_ptr().cast()) };
    let result = f(&mut env, &activity);
    if env.exception_check().unwrap_or(false) {
        let _ = env.exception_describe();
        let _ = env.exception_clear();
    }
    result.ok()
}

/// `MeridianActivity.safeInsets`: the display cutout's insets (left, top, right, bottom), pixels.
fn safe_insets() -> [u32; 4] {
    // Asked every event-loop pass on a thread that stays attached: the array goes with a local
    // frame of its own.
    with_activity(|env, activity| {
        env.with_local_frame(4, |env| {
            let array = env.call_method(activity, "safeInsets", "()[I", &[])?.l()?;
            let mut insets = [0; 4];
            env.get_int_array_region(&jni::objects::JIntArray::from(array), 0, &mut insets)?;
            Ok(insets)
        })
    })
    .map_or([0; 4], |insets| insets.map(|pixels| pixels.max(0) as u32))
}

/// `MeridianActivity.maxRefreshRate`: fastest display refresh rate (Hz), cached once per process.
#[allow(dead_code)] // carried for the frame-pacing hook the engine adds next
pub(crate) fn max_refresh_rate() -> f32 {
    static RATE: std::sync::OnceLock<f32> = std::sync::OnceLock::new();
    *RATE.get_or_init(|| {
        with_activity(|env, activity| env.call_method(activity, "maxRefreshRate", "()F", &[])?.f())
            .filter(|&hz| hz.is_finite() && hz > 0.0)
            .unwrap_or(60.0)
    })
}

/// `MeridianActivity.vibrate`: the phone's motor through `steps` of (milliseconds, strength).
/// Kept for the engine hook that plays block-break and hit haptics (docs/meridian.md).
#[allow(dead_code)]
pub(crate) fn vibrate(steps: &[(u32, u8)]) {
    // The thread stays attached, so the two arrays go with a local frame of their own.
    with_activity(|env, activity| {
        let timings: Vec<i64> = steps.iter().map(|s| i64::from(s.0)).collect();
        let amplitudes: Vec<i32> = steps.iter().map(|s| i32::from(s.1)).collect();
        env.with_local_frame(4, |env| {
            let timings_array = env.new_long_array(timings.len() as i32)?;
            env.set_long_array_region(&timings_array, 0, &timings)?;
            let amplitudes_array = env.new_int_array(amplitudes.len() as i32)?;
            env.set_int_array_region(&amplitudes_array, 0, &amplitudes)?;
            env.call_method(
                activity,
                "vibrate",
                "([J[I)V",
                &[
                    JValue::Object(&timings_array),
                    JValue::Object(&amplitudes_array),
                ],
            )
            .map(drop)
        })
    });
}

/// Reads a Java string for the `with_activity` helpers.
fn java_string<'local>(
    env: &mut jni::JNIEnv<'local>,
    text: &str,
) -> jni::errors::Result<JString<'local>> {
    env.new_string(text)
}

/// `MeridianActivity.openLink`: the browser on the sign-in's verification page; false where
/// no browser can open (the sign-in page's Copy link and the shown URL stay).
pub(crate) fn open_link(url: &str) -> bool {
    with_activity(|env, activity| {
        let url = java_string(env, url)?;
        env.with_local_frame(4, |env| {
            env.call_method(
                activity,
                "openLink",
                "(Ljava/lang/String;)Z",
                &[JValue::Object(&url)],
            )?
            .z()
        })
    })
    .unwrap_or(false)
}

/// `MeridianActivity.copyText`: the sign-in's user code, for pasting it at the verification
/// page on another device.
pub(crate) fn copy_text(text: &str) {
    with_activity(|env, activity| {
        let text = java_string(env, text)?;
        env.with_local_frame(4, |env| {
            env.call_method(
                activity,
                "copyText",
                "(Ljava/lang/String;)V",
                &[JValue::Object(&text)],
            )
            .map(drop)
        })
    });
}
