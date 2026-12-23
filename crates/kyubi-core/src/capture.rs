// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Screen-capture exclusion: whether a window is hidden from screen capture,
//! from what reading the `privacy.screen_capture.exclude` setting gave (D42),
//! and what the status line says once that was carried out.
//!
//! Component 23 of [verification.md](../../../docs/verification.md),
//! properties SC-1 to SC-8. The shell reads the setting for the window's
//! profile and passes the outcome as a [`CaptureRead`]: the value it read,
//! that the read failed, or that there are no settings to read, with the
//! default the setting is registered with. It calls [`capture_exclusion`] and
//! applies the answer to the window. Then it passes the same read, what the
//! platform call did ([`CaptureCall`]) and whether this process has shown the
//! first-hidden notice to [`capture_notices`], and shows what that answers.
//! The sentences are the shell's.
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

/// SC-5 to SC-7. What the status line says after a capture call: that the
/// read failed, when it did; about the window, only what the call did to it;
/// and the first-hidden notice for the first window that is hidden after a
/// read that did not fail.
pub closed spec fn spec_capture_notices(
    read: CaptureRead,
    call: CaptureCall,
    first_hidden_shown: bool,
) -> CaptureNotices {
    let window = match call {
        CaptureCall::Excluded => if read is Failed {
            Some(WindowNotice::StaysHidden)
        } else if first_hidden_shown {
            None
        } else {
            Some(WindowNotice::FirstHidden)
        },
        CaptureCall::Shown => None,
        CaptureCall::Unsupported => None,
        CaptureCall::Failed { hide } => if hide {
            Some(WindowNotice::HideFailed)
        } else {
            Some(WindowNotice::ShowFailed)
        },
    };
    CaptureNotices {
        read_failed: read is Failed,
        window,
        first_hidden_shown: first_hidden_shown || window == Some(WindowNotice::FirstHidden),
    }
}

/// What reading `privacy.screen_capture.exclude` for a window gave.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CaptureRead {
    /// The read succeeded: the setting's resolved value for the window's
    /// profile.
    Value(bool),
    /// There are settings and the read failed: the profile's layers could not
    /// be stacked, the setting's group could not be read from them, or the
    /// value in force only stands in for one that could not be read (D147).
    Failed,
    /// There are no settings to read: no settings store exists in the
    /// process.
    Absent {
        /// The default `privacy.screen_capture.exclude` is registered with,
        /// which D42 makes `true` on Windows and `false` elsewhere.
        default: bool,
    },
}

/// What the platform call did that hides a window from capture or shows it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CaptureCall {
    /// The window is now hidden from capture.
    Excluded,
    /// The window is now shown in captures.
    Shown,
    /// The platform does not hide windows from capture: nothing was done.
    Unsupported,
    /// The call failed, and the window is as it was before.
    Failed {
        /// Whether the call was to hide the window. If not, it was to show it.
        hide: bool,
    },
}

/// What the status line says about the window after a capture call.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum WindowNotice {
    /// The window stays hidden from capture, although the setting could not
    /// be read.
    StaysHidden,
    /// The window is hidden from capture, why, and which setting shows it:
    /// the notice D42 asks for the first time a window is hidden.
    FirstHidden,
    /// The window could not be hidden from capture, and may be open to it.
    HideFailed,
    /// The window could not be shown in captures, and may still be hidden
    /// from them.
    ShowFailed,
}

/// What the status line says after a capture call. Where both fields say
/// something, both are shown, the failed read first.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct CaptureNotices {
    /// The setting could not be read.
    pub read_failed: bool,
    /// What is said about the window, if anything.
    pub window: Option<WindowNotice>,
    /// Whether the first-hidden notice counts as shown from now on: the value
    /// to pass to the next call in this process.
    pub first_hidden_shown: bool,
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

/// Decides what the status line says once the window's capture setting was
/// applied.
///
/// SC-5: a read that failed is always said, and never with the notice that
/// tells the user to change the setting. SC-6: what is said about the window
/// is what the call did, so it is called hidden only where the call hid it.
/// SC-7: the first-hidden notice is given once in a process, and one that a
/// failed read or a failed call held back is still owed. SC-8: the function
/// has no precondition, never panics, and its answer depends only on its
/// arguments. What a failed call should lead to is not decided here (Q390).
pub fn capture_notices(read: CaptureRead, call: CaptureCall, first_hidden_shown: bool) -> (notices:
    CaptureNotices)
    ensures
        notices == spec_capture_notices(read, call, first_hidden_shown),
        // SC-5. A failed read is said, whatever the call did.
        notices.read_failed <==> read is Failed,
        // SC-5. It is never said with the notice that names the setting.
        !(notices.read_failed && notices.window == Some(WindowNotice::FirstHidden)),
        // SC-6. "Stays hidden" exactly where a failed read left it hidden.
        notices.window == Some(WindowNotice::StaysHidden) <==> call is Excluded && read is Failed,
        // SC-6. "Could not be hidden" exactly for a failed call to hide.
        notices.window == Some(WindowNotice::HideFailed) <==> call == (CaptureCall::Failed {
            hide: true,
        }),
        // SC-6. "May still be hidden" exactly for a failed call to show.
        notices.window == Some(WindowNotice::ShowFailed) <==> call == (CaptureCall::Failed {
            hide: false,
        }),
        // SC-6. Nothing about a window that is shown, or that the platform
        // does not hide.
        call is Shown || call is Unsupported ==> notices.window is None,
        // SC-7. The first-hidden notice: a hidden window, a read that did not
        // fail, and not given before.
        notices.window == Some(WindowNotice::FirstHidden) <==> call is Excluded && !(read is Failed)
            && !first_hidden_shown,
        // SC-7. It counts as shown exactly when it is given now or was before.
        notices.first_hidden_shown <==> first_hidden_shown || notices.window == Some(
            WindowNotice::FirstHidden,
        ),
{
    let read_failed = matches!(read, CaptureRead::Failed);
    let first = !read_failed && !first_hidden_shown;
    let window = match call {
        CaptureCall::Excluded if read_failed => Some(WindowNotice::StaysHidden),
        CaptureCall::Excluded if first => Some(WindowNotice::FirstHidden),
        CaptureCall::Failed { hide: true } => Some(WindowNotice::HideFailed),
        CaptureCall::Failed { hide: false } => Some(WindowNotice::ShowFailed),
        CaptureCall::Excluded | CaptureCall::Shown | CaptureCall::Unsupported => None,
    };
    CaptureNotices {
        read_failed,
        window,
        first_hidden_shown: first_hidden_shown || matches!(window, Some(WindowNotice::FirstHidden)),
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

/// SC-5 and SC-6 in values: a failed read under each outcome of the call, at
/// the opening of the first window. On a platform that hides no window the
/// failure stands alone.
pub proof fn lemma_sc5_failed_read_in_values()
    ensures
        spec_capture_notices(CaptureRead::Failed, CaptureCall::Excluded, false) == (CaptureNotices {
            read_failed: true,
            window: Some(WindowNotice::StaysHidden),
            first_hidden_shown: false,
        }),
        spec_capture_notices(CaptureRead::Failed, CaptureCall::Unsupported, false) == (
        CaptureNotices { read_failed: true, window: None, first_hidden_shown: false }),
        spec_capture_notices(CaptureRead::Failed, CaptureCall::Failed { hide: true }, false) == (
        CaptureNotices {
            read_failed: true,
            window: Some(WindowNotice::HideFailed),
            first_hidden_shown: false,
        }),
        spec_capture_notices(CaptureRead::Failed, CaptureCall::Failed { hide: false }, false) == (
        CaptureNotices {
            read_failed: true,
            window: Some(WindowNotice::ShowFailed),
            first_hidden_shown: false,
        }),
        spec_capture_notices(CaptureRead::Failed, CaptureCall::Shown, false) == (CaptureNotices {
            read_failed: true,
            window: None,
            first_hidden_shown: false,
        }),
{
}

/// SC-6 in values: with a value that was read, a call that did what it was
/// asked to says nothing after the first-hidden notice was given, and a call
/// that failed says which of the two it was.
pub proof fn lemma_sc6_calls_in_values(value: bool)
    ensures
        ({
            let said = |call: CaptureCall|
                spec_capture_notices(CaptureRead::Value(value), call, true);
            let only = |window: Option<WindowNotice>|
                CaptureNotices { read_failed: false, window, first_hidden_shown: true };
            &&& said(CaptureCall::Excluded) == only(None)
            &&& said(CaptureCall::Shown) == only(None)
            &&& said(CaptureCall::Unsupported) == only(None)
            &&& said(CaptureCall::Failed { hide: true }) == only(Some(WindowNotice::HideFailed))
            &&& said(CaptureCall::Failed { hide: false }) == only(Some(WindowNotice::ShowFailed))
        }),
{
}

/// SC-7 over several calls of one process, each given what the one before
/// answered: a failed read (bug B60) or a failed call holds the first-hidden
/// notice back, the next window that is hidden after a good read gets it, and
/// no call after that does, whatever it reads and does.
pub proof fn lemma_sc7_given_once_and_owed_until_then(read: CaptureRead, call: CaptureCall)
    ensures
        ({
            let hidden = CaptureRead::Value(true);
            let held = spec_capture_notices(CaptureRead::Failed, CaptureCall::Excluded, false);
            let failed = spec_capture_notices(
                hidden,
                CaptureCall::Failed { hide: true },
                held.first_hidden_shown,
            );
            let given = spec_capture_notices(
                hidden,
                CaptureCall::Excluded,
                failed.first_hidden_shown,
            );
            let later = spec_capture_notices(read, call, given.first_hidden_shown);
            &&& held.window != Some(WindowNotice::FirstHidden)
            &&& failed.window != Some(WindowNotice::FirstHidden)
            &&& given.window == Some(WindowNotice::FirstHidden)
            &&& later.window != Some(WindowNotice::FirstHidden)
            &&& later.first_hidden_shown
        }),
{
}

} // verus!
