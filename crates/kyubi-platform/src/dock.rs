// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Kyubi's icon in the macOS Dock: its label and its bouncing (D832). What
//! it says and when it bounces the caller has decided. `AppKit` allows these
//! calls on the main thread alone; on any other they do nothing.

use objc2_app_kit::{NSApplication, NSRequestUserAttentionType};
use objc2_foundation::{MainThreadMarker, NSString};

/// Puts `label` on the icon, or takes it away.
pub fn set_label(label: Option<&str>) {
    let Some(main) = MainThreadMarker::new() else {
        return;
    };
    let label = label.map(NSString::from_str);
    NSApplication::sharedApplication(main)
        .dockTile()
        .setBadgeLabel(label.as_deref());
}

/// A bounce that was asked for, to be ended by [`stop_bounce`].
#[derive(Debug)]
pub struct Bounce(isize);

/// Bounces the icon once, or `until_opened`. While kyubi is the active
/// application `AppKit` does nothing.
#[must_use]
pub fn bounce(until_opened: bool) -> Option<Bounce> {
    let main = MainThreadMarker::new()?;
    let kind = if until_opened {
        NSRequestUserAttentionType::CriticalRequest
    } else {
        NSRequestUserAttentionType::InformationalRequest
    };
    Some(Bounce(
        NSApplication::sharedApplication(main).requestUserAttention(kind),
    ))
}

/// Ends `bounce`, if it has not ended.
#[expect(clippy::needless_pass_by_value, reason = "it is over afterwards")]
pub fn stop_bounce(bounce: Bounce) {
    if let Some(main) = MainThreadMarker::new() {
        NSApplication::sharedApplication(main).cancelUserAttentionRequest(bounce.0);
    }
}
