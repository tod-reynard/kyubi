// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Screen-capture exclusion: whether a window is hidden from screen capture,
//! from what reading the `privacy.screen_capture.exclude` setting gave (D42).
//!
//! Component 23 of [verification.md](../../../docs/verification.md),
//! properties SC-1 to SC-4. The shell reads the setting for the window's
//! profile and passes the outcome as a [`CaptureRead`]: the value it read,
//! that the read failed, or that there are no settings to read, with the
//! default the setting is registered with. It calls [`capture_exclusion`] and
//! applies the answer to the window.
//!
//! Hiding the window is the safe answer: a hidden window stays out of Windows
//! Recall, screen shares and screenshots. So a read that failed hides it, and
//! the window is left open to capture only where a value said so.
use vstd::prelude::*;

verus! {

/// SC-1 to SC-3. Whether the window is hidden from capture: the value that
/// was read; hidden when the read failed; the registered default when there
/// are no settings to read.
pub closed spec fn spec_capture_exclusion(read: CaptureRead) -> bool {
    match read {
        CaptureRead::Value(exclude) => exclude,
        CaptureRead::Failed => true,
        CaptureRead::Absent { default } => default,
    }
}

/// What reading `privacy.screen_capture.exclude` for a window gave.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CaptureRead {
    /// The read succeeded: the setting's resolved value for the window's
    /// profile.
    Value(bool),
    /// There are settings and the read failed: the profile's layers could not
    /// be stacked, or the setting's group could not be read from them.
    Failed,
    /// There are no settings to read: no settings store exists in the
    /// process.
    Absent {
        /// The default `privacy.screen_capture.exclude` is registered with,
        /// which D42 makes `true` on Windows and `false` elsewhere.
        default: bool,
    },
}

/// Decides whether a window is hidden from screen capture.
///
/// SC-1: a read that failed hides the window. SC-2: a read that succeeded
/// gives exactly the value read. SC-3: with no settings to read, the answer
/// is the default passed. SC-4: the function has no precondition, never
/// panics, and its answer depends only on its argument. So the window is left
/// open to capture only when a value, read or registered, says so.
pub fn capture_exclusion(read: CaptureRead) -> (exclude: bool)
    ensures
        exclude == spec_capture_exclusion(read),
        // SC-1. A failed read hides the window.
        read is Failed ==> exclude,
        // SC-2. A value that was read decides.
        read matches CaptureRead::Value(value) ==> exclude == value,
        // SC-3. With no settings, the registered default decides.
        read matches CaptureRead::Absent { default } ==> exclude == default,
        // SC-1. Open to capture only where a value says so.
        !exclude ==> read == CaptureRead::Value(false) || read == (CaptureRead::Absent {
            default: false,
        }),
{
    match read {
        CaptureRead::Value(exclude) => exclude,
        CaptureRead::Failed => true,
        CaptureRead::Absent { default } => default,
    }
}

/// SC-1. A failed read hides the window. Of all the outcomes of a read, only
/// two leave the window open to capture: the value `false`, and no settings
/// with a default of `false`.
pub proof fn lemma_sc1_failed_read_hides_the_window(read: CaptureRead)
    ensures
        spec_capture_exclusion(CaptureRead::Failed),
        !spec_capture_exclusion(read) <==> read == CaptureRead::Value(false) || read == (
        CaptureRead::Absent { default: false }),
{
}

/// SC-2. A value that was read decides: the answer is exactly that value, so
/// a user who turned the setting off is not overruled.
pub proof fn lemma_sc2_read_value_decides(value: bool)
    ensures
        spec_capture_exclusion(CaptureRead::Value(value)) == value,
{
}

/// SC-3. With no settings to read, the answer is the default passed.
pub proof fn lemma_sc3_no_settings_give_the_default(default: bool)
    ensures
        spec_capture_exclusion(CaptureRead::Absent { default }) == default,
{
}

} // verus!
