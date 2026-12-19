// Adapted from 10yukine/meridian's `crates/meridian-android/src/native_mods.rs` (Apache-free MIT
// header kept below), which itself adapts Starling's `android.rs` and `android_lib.rs`
// (https://github.com/starling-client/starling, 5432370d5736), written by Vasysik and the
// Starling contributors. Copyright (c) 2026 Ludovic Marie and the Horizon contributors, under the
// MIT license (packaging/android/README.md notes the full notice). SPDX-License-Identifier: MIT

//! Android entry forwarding for custom native-mod `libmeridian.so` builds.

use std::ffi::CString;
use std::os::unix::ffi::OsStrExt;

/// `NativeActivity` entry point (`android.app.func_name = "meridian_on_create"`).
///
/// When `MERIDIAN_GAME_LIBRARY` is set by `MeridianActivity` (having already `System.load`ed the
/// validated custom `.so`), this resolves that library's `ANativeActivity_onCreate` via
/// `dlopen`/`dlsym` and hands control to it; otherwise it starts the APK's bundled game.
///
/// # Safety
///
/// Must be called only by Android's `NativeActivity` loader with valid `ANativeActivity` and
/// saved-state pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn meridian_on_create(
    activity: *mut libc::c_void,
    saved_state: *mut libc::c_void,
    saved_state_size: libc::size_t,
) {
    unsafe extern "C" {
        fn ANativeActivity_onCreate(
            activity: *mut libc::c_void,
            saved_state: *mut libc::c_void,
            saved_state_size: libc::size_t,
        );
    }

    type OnCreateFn = unsafe extern "C" fn(*mut libc::c_void, *mut libc::c_void, libc::size_t);
    let own: OnCreateFn = ANativeActivity_onCreate;

    if let Some(path) = std::env::var_os("MERIDIAN_GAME_LIBRARY")
        && !path.is_empty()
        && let Ok(c_path) = CString::new(path.as_bytes())
    {
        // SAFETY: `c_path` is NUL-terminated; `ANativeActivity_onCreate` matches the C NDK
        // NativeActivity signature inside the custom `libmeridian.so` loaded by MeridianActivity.
        let sym = unsafe {
            let handle = libc::dlopen(c_path.as_ptr(), libc::RTLD_NOW | libc::RTLD_GLOBAL);
            if handle.is_null() {
                std::ptr::null_mut()
            } else {
                libc::dlsym(handle, c"ANativeActivity_onCreate".as_ptr())
            }
        };
        if !sym.is_null() && sym != own as *mut libc::c_void {
            // SAFETY: see above; pointer was resolved from `ANativeActivity_onCreate` in another DSO.
            let target: OnCreateFn = unsafe { std::mem::transmute(sym) };
            unsafe { target(activity, saved_state, saved_state_size) };
            return;
        }
        eprintln!(
            "Meridian: MERIDIAN_GAME_LIBRARY lacked ANativeActivity_onCreate; refusing custom startup"
        );
        std::process::exit(1);
    }

    // SAFETY: NativeActivity arguments passed directly through to bundled `ANativeActivity_onCreate`.
    unsafe { own(activity, saved_state, saved_state_size) };
}
