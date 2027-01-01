// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The browsers of the computer the test runs on (D901). GitHub's Windows
//! and Linux images hold several, a cloud container none, so what is checked
//! holds for every list. Nothing is started.

use std::collections::BTreeSet;

use kyubi_platform::{BrowserIcon, TorRunning, browser_at, find_browsers};

#[test]
fn what_is_found_is_whole() {
    let found = find_browsers();
    for browser in &found {
        let icon = browser.icon();
        // For a reader of a run's log: names of programs, no paths.
        println!(
            "{} ({}): system {}, private {}/{}, icon {}",
            browser.name,
            browser.id,
            browser.system,
            browser.always_private(),
            browser.takes_private(),
            icon.is_some(),
        );
        assert!(!browser.name.is_empty() && !browser.id.is_empty());
        assert!(!(browser.always_private() && browser.takes_private()));
        match icon {
            Some(BrowserIcon::Bgra {
                width,
                height,
                pixels,
            }) => assert_eq!(pixels.len(), (width * height * 4) as usize),
            Some(BrowserIcon::Encoded { bytes, .. }) => assert_ne!(bytes, []),
            None => {}
        }
        if !browser.is_tor() {
            assert_eq!(browser.running(None), TorRunning::Unknown);
        }
    }
    let ids: BTreeSet<_> = found.iter().map(|browser| &browser.id).collect();
    assert_eq!(ids.len(), found.len(), "each has a name of its own");
    assert!(found.iter().filter(|browser| browser.system).count() <= 1);
}

#[test]
fn a_path_without_a_program_is_no_browser() {
    let folder = std::env::temp_dir();
    assert_eq!(browser_at(&folder), None, "a folder");
    assert_eq!(browser_at(&folder.join("kyubi-no-such-browser")), None);
    assert_eq!(browser_at("firefox".as_ref()), None, "no path at all");
}
