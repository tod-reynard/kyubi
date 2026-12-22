// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The POSIX calls, through `libc` (D35). Every `unsafe` block holds one
//! operation and says why it is sound; nothing here decides policy.

use std::ffi::CStr;
use std::io;

/// The longest host name read: POSIX's `HOST_NAME_MAX` is 64 on Linux and
/// 255 on macOS and the BSDs, without the NUL.
const HOST_NAME_BUF: usize = 256;

/// The largest buffer `getpwuid_r` is given before kyubi gives up: an
/// entry's strings, all together.
const PASSWD_BUF_MAX: usize = 1 << 20;

/// The text of a byte buffer up to its first NUL, or all of it.
fn c_text(buf: &[u8]) -> String {
    let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
    String::from_utf8_lossy(buf.get(..end).unwrap_or_default()).into_owned()
}

/// The host name, from `gethostname`.
#[expect(unsafe_code, reason = "POSIX host name query (D35)")]
pub(crate) fn host_name() -> io::Result<String> {
    let mut buf = vec![0u8; HOST_NAME_BUF + 1];
    // SAFETY: `buf` holds `buf.len()` writable bytes, and the call writes at
    // most that many. A name it cut short may lack its NUL; `c_text` reads
    // to the buffer's end then.
    let status = unsafe { libc::gethostname(buf.as_mut_ptr().cast(), buf.len()) };
    if status != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(c_text(&buf))
}

/// The effective user's name, from its entry in the user database.
#[expect(unsafe_code, reason = "POSIX user database query (D35)")]
pub(crate) fn user_name() -> io::Result<String> {
    // SAFETY: `geteuid` takes nothing and always succeeds.
    let uid = unsafe { libc::geteuid() };
    let mut size = 1024usize;
    loop {
        let mut buf = vec![0u8; size];
        let mut entry = std::mem::MaybeUninit::<libc::passwd>::uninit();
        let mut found: *mut libc::passwd = std::ptr::null_mut();
        // SAFETY: `entry` is a writable `passwd`, `buf` holds `buf.len()`
        // writable bytes for the entry's strings, and `found` is a valid
        // out-pointer; the call writes nothing beyond them.
        let status = unsafe {
            libc::getpwuid_r(
                uid,
                entry.as_mut_ptr(),
                buf.as_mut_ptr().cast(),
                buf.len(),
                &raw mut found,
            )
        };
        if status == libc::ERANGE && size < PASSWD_BUF_MAX {
            size *= 2;
            continue;
        }
        if status != 0 {
            return Err(io::Error::from_raw_os_error(status));
        }
        if found.is_null() {
            return Err(io::Error::from(io::ErrorKind::NotFound));
        }
        // SAFETY: on success `found` points at `entry`, which the call
        // filled in.
        let name = unsafe { (*found).pw_name };
        if name.is_null() {
            return Err(io::Error::from(io::ErrorKind::NotFound));
        }
        // SAFETY: `name` is a NUL-terminated string the call wrote into
        // `buf`, which lives until the end of this iteration.
        let text = unsafe { CStr::from_ptr(name) };
        return Ok(text.to_string_lossy().into_owned());
    }
}

/// Sets an open file's extended attribute `name` to `value`.
#[cfg(target_os = "macos")]
#[expect(unsafe_code, reason = "macOS extended attribute call (D35)")]
pub(crate) fn set_attribute(file: &std::fs::File, name: &CStr, value: &[u8]) -> io::Result<()> {
    use std::os::fd::AsRawFd as _;
    // SAFETY: `file` is open for the call, `name` is NUL-terminated, and
    // `value` holds `value.len()` readable bytes; the call keeps none of
    // them. Position and options are 0, as for any plain attribute.
    let status = unsafe {
        libc::fsetxattr(
            file.as_raw_fd(),
            name.as_ptr(),
            value.as_ptr().cast(),
            value.len(),
            0,
            0,
        )
    };
    if status != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
