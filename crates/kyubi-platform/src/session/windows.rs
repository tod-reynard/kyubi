// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The Windows half of [`super::watch_session`], through the `windows` crate
//! 0.62.2 (D35), whose signatures were read in its source on 2026-12-23.
//! From Microsoft's reference pages, read the same day:
//!
//! - `WTSRegisterSessionNotification` has the session's changes sent to a
//!   window as `WM_WTSSESSION_CHANGE`, whose `wParam` is `WTS_SESSION_LOCK`
//!   (7) for a lock
//!   (<https://learn.microsoft.com/en-us/windows/win32/api/wtsapi32/nf-wtsapi32-wtsregistersessionnotification>,
//!   <https://learn.microsoft.com/en-us/windows/win32/termserv/wm-wtssession-change>).
//!   A window gets messages on the thread that made it, so it has a thread of
//!   its own, and it is never shown.
//! - A program has about two seconds for `PBT_APMSUSPEND` (4)
//!   (<https://learn.microsoft.com/en-us/windows/win32/power/pbt-apmsuspend>).

use std::cell::OnceCell;
use std::ffi::c_void;
use std::io;
use std::sync::{Arc, mpsc};
use std::time::Duration;

use windows::Win32::Foundation::{HANDLE, HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Power::{
    DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS, RegisterSuspendResumeNotification,
};
use windows::Win32::System::RemoteDesktop::{
    NOTIFY_FOR_THIS_SESSION, WTSRegisterSessionNotification,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DEVICE_NOTIFY_CALLBACK, DefWindowProcW, DispatchMessageW, GetMessageW, MSG,
    PBT_APMSUSPEND, RegisterClassW, WINDOW_EX_STYLE, WM_WTSSESSION_CHANGE, WNDCLASSW,
    WS_OVERLAPPED, WTS_SESSION_LOCK,
};
use windows::core::w;

use super::{SessionEvent, SessionSink, SessionWatch, SleepHold, report};

/// How long the sleep callback waits at most. Windows itself goes on after
/// about two seconds.
const LONGEST: Duration = Duration::from_millis(1_900);

thread_local! {
    /// The sink of the thread that has the window.
    static SINK: OnceCell<Arc<SessionSink>> = const { OnceCell::new() };
}

/// Starts both reports.
pub(super) fn watch(sink: SessionSink) -> io::Result<SessionWatch> {
    let sink = Arc::new(sink);
    let sleep = watch_sleep(Arc::clone(&sink));
    let (ready, made) = mpsc::channel();
    let _thread = std::thread::Builder::new()
        .name("session".to_owned())
        .spawn(move || {
            SINK.with(|slot| {
                let _first = slot.set(sink);
            });
            let window = make_window();
            let _heard = ready.send(window.is_some());
            if window.is_some() {
                pump();
            }
        })?;
    Ok(SessionWatch {
        // A thread that ended without a word made none.
        lock: made.recv().unwrap_or(false),
        sleep,
    })
}

/// Registers for sleep, for the rest of the process's life.
#[expect(unsafe_code, reason = "Win32 power notification (D35)")]
fn watch_sleep(sink: Arc<SessionSink>) -> bool {
    let sink: &'static Arc<SessionSink> = Box::leak(Box::new(sink));
    let params: &'static mut DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS =
        Box::leak(Box::new(DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS {
            Callback: Some(on_power),
            Context: std::ptr::from_ref(sink).cast_mut().cast(),
        }));
    let recipient = HANDLE(std::ptr::from_mut(params).cast());
    // SAFETY: with `DEVICE_NOTIFY_CALLBACK` the recipient is read as a
    // `DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS`, which `params` is, leaked so it
    // outlives the registration; its callback has the routine's signature
    // and its context is the leaked sink `on_power` reads.
    unsafe { RegisterSuspendResumeNotification(recipient, DEVICE_NOTIFY_CALLBACK) }.is_ok()
}

/// The power callback: sleep is reported, and waited with until the hold is
/// dropped; every other event is dropped. It answers `ERROR_SUCCESS` (0).
#[expect(unsafe_code, reason = "Win32 power callback (D35)")]
unsafe extern "system" fn on_power(
    context: *const c_void,
    kind: u32,
    _setting: *const c_void,
) -> u32 {
    if kind == PBT_APMSUSPEND {
        // SAFETY: the context is the sink `watch_sleep` leaked, which lives
        // for the rest of the process.
        let sink = unsafe { &*context.cast::<Arc<SessionSink>>() };
        hold_while(sink);
    }
    0
}

/// Reports sleep and waits until the hold is dropped, for [`LONGEST`].
fn hold_while(sink: &SessionSink) {
    let (held, released) = mpsc::channel::<()>();
    report(sink, SessionEvent::Sleeping(SleepHold::new(held)));
    let _dropped_or_late = released.recv_timeout(LONGEST);
}

/// Makes the window that hears of the session's lock, and registers it.
#[expect(unsafe_code, reason = "Win32 session notification (D35)")]
fn make_window() -> Option<HWND> {
    // SAFETY: no name asks for the module of the process itself.
    let module: HINSTANCE = unsafe { GetModuleHandleW(None) }.ok()?.into();
    let class = WNDCLASSW {
        lpfnWndProc: Some(on_message),
        hInstance: module,
        lpszClassName: w!("SessionWatch"),
        ..WNDCLASSW::default()
    };
    // SAFETY: `class` is whole: its procedure has the signature Windows calls
    // and its name is a NUL-terminated constant.
    if unsafe { RegisterClassW(&raw const class) } == 0 {
        return None;
    }
    // SAFETY: the class was registered above under this name and module; no
    // parent, menu or parameter is given.
    let window = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            w!("SessionWatch"),
            None,
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(module),
            None,
        )
    }
    .ok()?;
    // SAFETY: `window` was made above, by this thread.
    unsafe { WTSRegisterSessionNotification(window, NOTIFY_FOR_THIS_SESSION) }.ok()?;
    Some(window)
}

/// Delivers the window's messages for the rest of the process's life.
#[expect(unsafe_code, reason = "Win32 message loop (D35)")]
fn pump() {
    let mut message = MSG::default();
    // SAFETY: `message` is writable; no window means any of this thread's.
    // The answer is 0 at `WM_QUIT` and -1 for an error.
    while unsafe { GetMessageW(&raw mut message, None, 0, 0) }.0 > 0 {
        // SAFETY: `message` is the one `GetMessageW` just filled.
        let _answer = unsafe { DispatchMessageW(&raw const message) };
    }
}

/// The window's procedure: a lock is reported, everything else is the
/// system's to answer.
#[expect(unsafe_code, reason = "Win32 window procedure (D35)")]
unsafe extern "system" fn on_message(
    window: HWND,
    message: u32,
    wide: WPARAM,
    long: LPARAM,
) -> LRESULT {
    if is_lock(message, wide) {
        SINK.with(|sink| {
            if let Some(sink) = sink.get() {
                report(sink, SessionEvent::ScreenLocked);
            }
        });
        return LRESULT(0);
    }
    // SAFETY: the arguments are the ones Windows called with.
    unsafe { DefWindowProcW(window, message, wide, long) }
}

/// Whether a message says that the session was locked.
fn is_lock(message: u32, wide: WPARAM) -> bool {
    message == WM_WTSSESSION_CHANGE && u32::try_from(wide.0) == Ok(WTS_SESSION_LOCK)
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;

    /// The literals of WinUser.h: the message is 0x02B1, a lock 7 and an
    /// unlock 8.
    #[test]
    fn only_a_lock_is_a_lock() {
        assert!(is_lock(0x02B1, WPARAM(7)));
        assert!(!is_lock(0x02B1, WPARAM(8)));
        assert!(!is_lock(0x02B0, WPARAM(7)));
    }

    /// The registrations succeed in a session with a desktop, which the CI
    /// runners have.
    #[test]
    fn both_are_reported() {
        let watch = watch(Box::new(|_event| {})).expect("a thread");
        assert!(watch.lock && watch.sleep, "{watch:?}");
    }

    /// Sleep waits for the hold's end, and goes on at once where the sink
    /// drops it or panics.
    #[expect(
        clippy::disallowed_methods,
        reason = "a test's thread, which has to let another one wait"
    )]
    #[test]
    fn sleep_waits_for_the_hold() {
        let begun = Instant::now();
        hold_while(&(Box::new(|_event| {}) as SessionSink));
        let fails: SessionSink = Box::new(|_event| {
            std::panic::resume_unwind(Box::new("the sink fails"));
        });
        hold_while(&fails);
        assert!(begun.elapsed() < Duration::from_secs(1));
        let (send, kept) = mpsc::channel();
        let sink: SessionSink = Box::new(move |event| {
            let _kept = send.send(event);
        });
        std::thread::scope(|scope| {
            let waiting = scope.spawn(|| {
                hold_while(&sink);
                Instant::now()
            });
            let event = kept.recv().expect("the report");
            std::thread::sleep(Duration::from_millis(50));
            let dropped = Instant::now();
            drop(event);
            assert!(waiting.join().expect("it returns") >= dropped);
        });
    }
}
