// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The three lights at the top of a window on macOS, which close, minimize
//! and zoom it. Kyubi hides them where it draws buttons of its own, or none
//! (D1223). `AppKit` allows these calls on the main thread alone; on any
//! other they do nothing.

use objc2_app_kit::{NSApplication, NSWindowButton};
use objc2_foundation::MainThreadMarker;

/// Shows or hides the lights of every window Kyubi has.
pub fn show(shown: bool) {
    let Some(main) = MainThreadMarker::new() else {
        return;
    };
    for window in NSApplication::sharedApplication(main).windows() {
        for which in [
            NSWindowButton::CloseButton,
            NSWindowButton::MiniaturizeButton,
            NSWindowButton::ZoomButton,
        ] {
            if let Some(button) = window.standardWindowButton(which) {
                button.setHidden(!shown);
            }
        }
    }
}
