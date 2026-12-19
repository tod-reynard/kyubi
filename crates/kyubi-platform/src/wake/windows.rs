// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The Windows registrations behind [`super::watch_wakes`], through the
//! `windows` crate 0.62.2 (D35). Signatures read in its registry source on
//! 2026-12-19 (`Win32/System/Power`, `Win32/NetworkManagement/IpHelper`,
//! `Win32/System/LibraryLoader`); behaviour from Microsoft's reference
//! pages, read the same day:
//!
//! - `RegisterSuspendResumeNotification` (user32, Windows 8 and later):
//!   with `DEVICE_NOTIFY_CALLBACK` its first argument is a
//!   `DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS`, and the callback's `Type` is
//!   `PBT_APMSUSPEND`, `PBT_APMRESUMESUSPEND` or `PBT_APMRESUMEAUTOMATIC`
//!   (<https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-registersuspendresumenotification>).
//! - `PBT_APMRESUMEAUTOMATIC` (18) "is delivered every time the system
//!   resumes"; `PBT_APMRESUMESUSPEND` follows it only when a user is seen
//!   (<https://learn.microsoft.com/en-us/windows/win32/power/pbt-apmresumeautomatic>).
//!   So the first alone is a resume, and one resume is one report.
//! - `NotifyNetworkConnectivityHintChange` (iphlpapi, Windows 10 version
//!   2004, build 19041, and later) calls back "when the aggregate network
//!   connectivity level and cost hints change", and
//!   `CancelMibChangeNotify2` ends it, never from inside the callback
//!   (<https://learn.microsoft.com/en-us/windows/win32/api/netioapi/nf-netioapi-notifynetworkconnectivityhintchange>,
//!   <https://learn.microsoft.com/en-us/windows/win32/api/netioapi/nf-netioapi-cancelmibchangenotify2>).
//!
//! The `windows` crate binds each function it declares when the process
//! loads (`raw-dylib`), so a process importing the hint call would not
//! start on a build before 19041, such as Windows 10 Enterprise LTSC 2019.
//! The call is therefore looked up in iphlpapi, which the static import of
//! `CancelMibChangeNotify2` has loaded, when the watch starts; without it
//! only resumes are reported.
//!
//! The pages do not say whether a callback may still run once its
//! unregistration returns, nor how long the subscription parameters must
//! live. So the sink and the parameters are leaked: one small allocation
//! per watch, which lives as long as the app.

use std::ffi::c_void;
use std::io;

use windows::Win32::Foundation::{HANDLE, NO_ERROR, WIN32_ERROR};
use windows::Win32::NetworkManagement::IpHelper::{
    CancelMibChangeNotify2, PNETWORK_CONNECTIVITY_HINT_CHANGE_CALLBACK,
};
use windows::Win32::Networking::WinSock::NL_NETWORK_CONNECTIVITY_HINT;
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::Power::{
    DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS, HPOWERNOTIFY, RegisterSuspendResumeNotification,
    UnregisterSuspendResumeNotification,
};
use windows::Win32::UI::WindowsAndMessaging::{DEVICE_NOTIFY_CALLBACK, PBT_APMRESUMEAUTOMATIC};
use windows::core::{s, w};

use super::{WakeCause, WakeSink};

/// `NotifyNetworkConnectivityHintChange`, as `windows` 0.62.2 declares it
/// (`Win32/NetworkManagement/IpHelper/mod.rs`): callback, caller context,
/// `InitialNotification` (a `BOOLEAN`, one byte, as `bool` is) and the
/// handle it fills.
type NotifyHintChange = unsafe extern "system" fn(
    PNETWORK_CONNECTIVITY_HINT_CHANGE_CALLBACK,
    *const c_void,
    bool,
    *mut HANDLE,
) -> WIN32_ERROR;

/// The registrations, ended on drop: always the power one, and the
/// network one where the system has the call.
#[derive(Debug)]
pub(super) struct Watch {
    power: HPOWERNOTIFY,
    network: Option<HANDLE>,
}

impl Watch {
    /// Whether network changes are reported.
    pub(super) fn reports_network(&self) -> bool {
        self.network.is_some()
    }
}

/// What a power event's `Type` reports: a resume for
/// `PBT_APMRESUMEAUTOMATIC`, nothing for any other.
fn power_cause(kind: u32) -> Option<WakeCause> {
    (kind == PBT_APMRESUMEAUTOMATIC).then_some(WakeCause::Resumed)
}

/// Calls `sink` with `cause`, and drops a panic of the sink's: the callers
/// are callbacks the operating system makes, which must not unwind.
fn report(sink: &WakeSink, cause: WakeCause) {
    let _caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| sink(cause)));
}

/// Registers for resumes and, where the system has the call, for
/// connectivity hints, both reported to `sink`; `initial` asks for a hint
/// at once.
#[expect(unsafe_code, reason = "Win32 power and network notifications (D35)")]
pub(super) fn watch(sink: WakeSink, initial: bool) -> io::Result<Watch> {
    let sink: &'static WakeSink = Box::leak(Box::new(sink));
    let context: *const c_void = std::ptr::from_ref(sink).cast();
    let params: &'static mut DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS =
        Box::leak(Box::new(DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS {
            Callback: Some(on_power),
            Context: context.cast_mut(),
        }));
    let recipient = HANDLE(std::ptr::from_mut(params).cast());
    // SAFETY: with `DEVICE_NOTIFY_CALLBACK` the recipient is read as a
    // `DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS`, which `params` is, leaked so it
    // outlives the registration; its callback has the routine's signature
    // and its context is the leaked sink `on_power` reads.
    let power = unsafe { RegisterSuspendResumeNotification(recipient, DEVICE_NOTIFY_CALLBACK) }
        .map_err(|e| io::Error::from_raw_os_error(e.code().0))?;
    let Some(notify) = hint_call() else {
        return Ok(Watch {
            power,
            network: None,
        });
    };
    let mut network = HANDLE::default();
    // SAFETY: `notify` is the system's `NotifyNetworkConnectivityHintChange`,
    // of the declared type; `on_network` has the callback's signature, its
    // context is the leaked sink, and `network` is a writable handle the
    // call fills.
    let status = unsafe { notify(Some(on_network), context, initial, &raw mut network) };
    if status != NO_ERROR {
        // SAFETY: `power` is the registration made above, ended once here.
        let _ended = unsafe { UnregisterSuspendResumeNotification(power) };
        return Err(io::Error::from_raw_os_error(
            i32::try_from(status.0).unwrap_or(i32::MAX),
        ));
    }
    Ok(Watch {
        power,
        network: Some(network),
    })
}

/// `NotifyNetworkConnectivityHintChange` from the loaded iphlpapi, or none
/// on a build without it.
#[expect(unsafe_code, reason = "Win32 run-time function lookup (D35)")]
fn hint_call() -> Option<NotifyHintChange> {
    // SAFETY: the name is a NUL-terminated constant; the call only looks
    // for a module already loaded and takes no reference on it.
    let module = unsafe { GetModuleHandleW(w!("iphlpapi.dll")) }.ok()?;
    // SAFETY: `module` is a loaded module, which stays loaded for the
    // process's life because the process imports from it; the name is a
    // NUL-terminated constant.
    let found = unsafe { GetProcAddress(module, s!("NotifyNetworkConnectivityHintChange")) }?;
    // SAFETY: the export of that name has the signature `NotifyHintChange`
    // declares (netioapi.h, as `windows` 0.62.2 declares it); both are
    // `extern "system"` function pointers of one size.
    Some(unsafe {
        std::mem::transmute::<unsafe extern "system" fn() -> isize, NotifyHintChange>(found)
    })
}

impl Drop for Watch {
    #[expect(unsafe_code, reason = "Win32 notification unregistration (D35)")]
    fn drop(&mut self) {
        if let Some(network) = self.network {
            // SAFETY: `network` is the registration `watch` made, ended
            // once, and never from inside its callback (the drop runs on
            // the app's thread).
            let _network = unsafe { CancelMibChangeNotify2(network) };
        }
        // SAFETY: `power` is the registration `watch` made, ended once.
        let _power = unsafe { UnregisterSuspendResumeNotification(self.power) };
    }
}

/// The power callback: a resume is reported, every other event dropped.
/// It answers `ERROR_SUCCESS` (0).
#[expect(unsafe_code, reason = "Win32 power callback (D35)")]
unsafe extern "system" fn on_power(
    context: *const c_void,
    kind: u32,
    _setting: *const c_void,
) -> u32 {
    if let Some(cause) = power_cause(kind) {
        // SAFETY: the context is the sink `watch` leaked, which lives for
        // the rest of the process.
        let sink = unsafe { &*context.cast::<WakeSink>() };
        report(sink, cause);
    }
    0
}

/// The connectivity callback: every hint is a network change; the hint
/// itself is not read.
#[expect(unsafe_code, reason = "Win32 network callback (D35)")]
unsafe extern "system" fn on_network(context: *const c_void, _hint: NL_NETWORK_CONNECTIVITY_HINT) {
    // SAFETY: the context is the sink `watch` leaked, which lives for the
    // rest of the process.
    let sink = unsafe { &*context.cast::<WakeSink>() };
    report(sink, WakeCause::NetworkChanged);
}

#[cfg(test)]
mod tests {
    use super::{WakeCause, WakeSink, hint_call, power_cause, report};

    /// The literal the resume is told by, pinned: `PBT_APMRESUMEAUTOMATIC`
    /// is 18 (WinUser.h), and the suspend (4) and the resume a user is seen
    /// at (7, which always follows an 18) report nothing.
    #[test]
    fn only_the_automatic_resume_is_a_resume() {
        assert_eq!(power_cause(18), Some(WakeCause::Resumed));
        assert_eq!(power_cause(4), None);
        assert_eq!(power_cause(7), None);
        assert_eq!(power_cause(10), None);
        assert_eq!(power_cause(32787), None);
    }

    /// The runners are newer than build 19041, so the lookup finds the
    /// call.
    #[test]
    fn the_hint_call_is_found() {
        assert!(hint_call().is_some());
    }

    #[test]
    fn a_panicking_sink_is_contained() {
        let sink: WakeSink = Box::new(|_cause| panic!("the sink fails"));
        report(&sink, WakeCause::Resumed);
    }
}
