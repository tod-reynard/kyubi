// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The system's high-contrast setting (D401): Windows and macOS say whether
//! it is on, and elsewhere there is no call to ask.

#[test]
fn the_system_says_whether_it_wants_high_contrast() {
    let asked = cfg!(any(windows, target_os = "macos"));
    assert_eq!(kyubi_platform::high_contrast().is_some(), asked);
}
