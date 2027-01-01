// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The confined process on macOS: a sandbox profile that denies everything.
//! `sandbox_init` is marked deprecated since 10.8, with no replacement for a
//! process that is no app bundle; Chromium and Firefox confine theirs with
//! the same call and its variants.

use std::ffi::{CStr, c_char, c_int};
use std::io;

const PROFILE: &CStr = c"(version 1)(deny default)";

// The declarations are those of <sandbox.h>, in libSystem.
#[expect(unsafe_code, reason = "macOS sandbox call (D850)")]
unsafe extern "C" {
    fn sandbox_init(profile: *const c_char, flags: u64, error: *mut *mut c_char) -> c_int;
    fn sandbox_free_error(error: *mut c_char);
}

/// Closes every descriptor but the first three. The usual limit is 256.
#[expect(unsafe_code, reason = "POSIX descriptor call (D850)")]
#[expect(clippy::unnecessary_wraps, reason = "Linux can fail here")]
pub(super) fn close_others() -> io::Result<()> {
    for descriptor in 3..4096 {
        // SAFETY: the process has just started and uses no descriptor above
        // 2; closing one that is not open only fails.
        let _was_open = unsafe { libc::close(descriptor) };
    }
    Ok(())
}

#[expect(unsafe_code, reason = "macOS sandbox call (D850)")]
/// The profile says nothing of threads, which macOS lets any process start.
pub(super) fn confine(_threads: bool) -> io::Result<()> {
    let mut error = std::ptr::null_mut();
    // SAFETY: the profile is NUL-terminated and `error` a valid out-pointer.
    let status = unsafe { sandbox_init(PROFILE.as_ptr(), 0, &raw mut error) };
    if !error.is_null() {
        // SAFETY: `error` came from `sandbox_init` and is freed once.
        unsafe { sandbox_free_error(error) };
    }
    if status == 0 {
        Ok(())
    } else {
        Err(io::Error::from(io::ErrorKind::PermissionDenied))
    }
}

/// Reading another process's memory takes its task port, which macOS gives
/// to a debugger with an entitlement alone: there is nothing to try.
pub(super) fn reads_memory(_pid: libc::pid_t) -> bool {
    false
}
