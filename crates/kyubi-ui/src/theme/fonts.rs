// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The interface's font and the font of code, as `appearance.fonts` or the
//! theme has them (D888). Both are families that Kyubi brings or the system
//! has. A Matrix identifier is always in Kyubi's own monospace face, which
//! tells look-alike characters apart (D123).
//!
//! Like the shape, one choice serves the process (Q424).

use std::cell::RefCell;

use gpui::{App, SharedString};
use kyubi_settings::groups::AppearanceFonts;
use kyubi_settings::shape::Choice;

use super::library::Fault;
use crate::assets::{MONO, SANS};

thread_local! {
    /// The interface's family and that of code.
    static FONTS: RefCell<[SharedString; 2]> =
        const { RefCell::new([SharedString::new_static(SANS), SharedString::new_static(MONO)]) };
    /// The families the system has, once somebody asked.
    static INSTALLED: RefCell<Vec<SharedString>> = const { RefCell::new(Vec::new()) };
}

/// The family of everything that is not code or an identifier.
pub(crate) fn interface() -> SharedString {
    FONTS.with_borrow(|[interface, _]| interface.clone())
}

/// The family of the code in messages and of text files.
pub(crate) fn code() -> SharedString {
    FONTS.with_borrow(|[_, code]| code.clone())
}

/// Draws in the families `wanted` names from now on. Says whether one of
/// them is another than before, and which are not there: Kyubi's own stands
/// in for such a one.
pub(crate) fn set(wanted: &AppearanceFonts, cx: &App) -> (bool, Vec<Fault>) {
    let mut faults = Vec::new();
    let mut find = |name: &str, own: &'static str| {
        family(name, cx).unwrap_or_else(|| {
            faults.push(Fault(format!("There is no font called {name}")));
            SharedString::new_static(own)
        })
    };
    let wanted = [
        find(wanted.interface.as_str(), SANS),
        find(wanted.code.as_str(), MONO),
    ];
    let changed = FONTS.with_borrow(|now| *now != wanted);
    FONTS.set(wanted);
    (changed, faults)
}

/// The family called `name`, however its letters are cased, as the system
/// writes it.
fn family(name: &str, cx: &App) -> Option<SharedString> {
    if let Some(own) = [SANS, MONO].into_iter().find(|own| *own == name) {
        return Some(SharedString::new_static(own));
    }
    know_installed(cx);
    INSTALLED.with_borrow(|installed| {
        let same = |family: &&SharedString| family.to_lowercase() == name.to_lowercase();
        installed.iter().find(same).cloned()
    })
}

/// Asks the system for its families, the first time.
pub(crate) fn know_installed(cx: &App) {
    if INSTALLED.with_borrow(Vec::is_empty) {
        let mut names = cx.text_system().all_font_names();
        // Windows lists the faces of vertical writing with an `@`, macOS its
        // own hidden ones with a point.
        names.retain(|name| !name.starts_with(['@', '.']) && !name.trim().is_empty());
        names.sort_by_key(|name| name.to_lowercase());
        names.dedup();
        INSTALLED.set(names.into_iter().map(SharedString::from).collect());
    }
}

/// The families to choose from for the setting `key`: Kyubi's own first,
/// then the system's.
pub(super) fn choices(key: &str) -> Option<Vec<Choice>> {
    let own = match key {
        "appearance.fonts.interface" => SANS,
        "appearance.fonts.code" => MONO,
        _ => return None,
    };
    let choice = |family: &str, about: &str| Choice {
        value: family.to_owned(),
        label: family.to_owned(),
        description: about.to_owned(),
    };
    let own = choice(own, "Comes with Kyubi.");
    let installed = INSTALLED.with_borrow(|installed| {
        let others = installed.iter().filter(|name| **name != own.value);
        others.map(|name| choice(name, "")).collect::<Vec<_>>()
    });
    Some(std::iter::once(own).chain(installed).collect())
}

/// Stands in for the system's list in the tests, which have no fonts.
#[cfg(test)]
pub(crate) fn pretend_installed(names: &[&str]) {
    let names = names
        .iter()
        .map(|name| SharedString::from((*name).to_owned()));
    INSTALLED.set(names.collect());
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;

    use super::*;

    fn wanted(interface: &str, code: &str) -> AppearanceFonts {
        let name = |name: &str| name.to_owned().try_into().expect("a font's name");
        AppearanceFonts {
            interface: name(interface),
            code: name(code),
        }
    }

    /// A font the system has is used however its name is cased, and Kyubi's
    /// own stands in for one that is not there, which is said.
    #[gpui::test]
    fn a_font_that_is_not_there_is_named(cx: &mut TestAppContext) {
        pretend_installed(&["Example Sans", "Example Mono"]);
        cx.update(|cx| {
            let (changed, faults) = set(&wanted("example sans", "Nowhere Mono"), cx);
            assert!(changed);
            assert_eq!(
                faults,
                [Fault("There is no font called Nowhere Mono".to_owned())]
            );
            assert_eq!((&*interface(), &*code()), ("Example Sans", MONO));
            let (changed, faults) = set(&AppearanceFonts::default(), cx);
            assert_eq!((changed, faults), (true, Vec::new()));
            assert_eq!((&*interface(), &*code()), (SANS, MONO));
        });
    }

    /// The settings' own defaults are the faces Kyubi brings.
    #[test]
    fn the_defaults_come_with_kyubi() {
        let fonts = AppearanceFonts::default();
        assert_eq!(fonts.interface.as_str(), SANS);
        assert_eq!(fonts.code.as_str(), MONO);
    }
}
