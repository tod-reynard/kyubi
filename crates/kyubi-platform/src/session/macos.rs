// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The macOS half of [`super::watch_session`], through `objc2-app-kit` and
//! `objc2-foundation` 0.3.2, whose signatures were read in their source on
//! 2026-12-23. `NSWorkspaceWillSleepNotification` goes to the workspace's own
//! centre
//! (<https://developer.apple.com/documentation/appkit/nsworkspace/willsleepnotification>);
//! `com.apple.screenIsLocked` is a distributed notification that Apple does
//! not document, so a macOS that no longer sends it locks nothing. Nobody has
//! tried either on a Mac yet.

use std::ptr::NonNull;
use std::sync::Arc;

use block2::RcBlock;
use objc2_app_kit::{NSWorkspace, NSWorkspaceWillSleepNotification};
use objc2_foundation::{
    NSDistributedNotificationCenter, NSNotification, NSNotificationCenter, NSNotificationName,
    NSString,
};

use super::{SessionEvent, SessionSink, SessionWatch, SleepHold, report};

/// Starts both reports.
#[expect(unsafe_code, reason = "AppKit's constants are extern statics (D35)")]
pub(super) fn watch(sink: SessionSink) -> SessionWatch {
    let sink = Arc::new(sink);
    let workspace = NSWorkspace::sharedWorkspace().notificationCenter();
    // SAFETY: AppKit, which this crate links, defines the constant for the
    // life of the process.
    let sleeping = unsafe { NSWorkspaceWillSleepNotification };
    observe(&workspace, sleeping, Arc::clone(&sink), || {
        SessionEvent::Sleeping(SleepHold::none())
    });
    let everywhere = NSDistributedNotificationCenter::defaultCenter();
    let locked = NSString::from_str("com.apple.screenIsLocked");
    observe(&everywhere, &locked, sink, || SessionEvent::ScreenLocked);
    SessionWatch {
        lock: true,
        sleep: true,
    }
}

/// Reports `event` at each notification called `name`, for the rest of the
/// process's life.
#[expect(unsafe_code, reason = "an observer block of Foundation's (D35)")]
fn observe(
    centre: &NSNotificationCenter,
    name: &NSNotificationName,
    sink: Arc<SessionSink>,
    event: fn() -> SessionEvent,
) {
    let block = RcBlock::new(move |_: NonNull<NSNotification>| report(&sink, event()));
    // SAFETY: no object and no queue are given, so the block runs on the
    // thread that posts; it may be sent there, since all it holds is the
    // `Send + Sync` sink and a function.
    let observer = unsafe {
        centre.addObserverForName_object_queue_usingBlock(Some(name), None, None, &block)
    };
    // The centre keeps the observer until it is removed, which nothing does.
    drop(observer);
}
