// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The interface's font and the font of code, as `appearance.fonts` or the
//! theme has them (D888). Both are families that Kyubi brings or the system
//! has, or a font that a theme brings ([`super::brought`], D1006). A Matrix identifier is always in Kyubi's own monospace face, which
//! tells look-alike characters apart (D123).
//!
//! Like the shape, one choice serves the process (Q424).

use std::cell::RefCell;

use gpui::{App, SharedString};
use kyubi_core::theme_fonts::{FontPlaces, FontSource, which_font};
use kyubi_settings::groups::AppearanceFonts;
use kyubi_settings::shape::Choice;
use kyubi_settings::theme::ThemeFont;

use super::brought::{self, Found, Work};
use super::library::Fault;
use crate::assets::{MONO, SANS};

/// What the families of the fonts that a theme brings begin with
/// (`kyubi_fonts::family`).
const THEME_FONT: &str = "Kyubi theme font ";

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

/// What drawing in other fonts takes.
#[derive(Default)]
pub(crate) struct Set {
    /// Whether one of the families is another than before.
    pub(crate) changed: bool,
    /// Those that can't be had. Kyubi's own stands in for each.
    pub(crate) faults: Vec<Fault>,
    /// The fonts of a theme that they name.
    pub(crate) brought: Vec<Brought>,
    /// What has to be done before a font of a theme can be drawn.
    pub(crate) work: Vec<Work>,
}

/// A font of a theme that the settings name, whose files were read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Brought {
    /// What the theme is called.
    pub(crate) theme: String,
    /// What the theme calls the font.
    pub(crate) font: String,
    /// What the user's answer for it is kept under.
    pub(crate) digest: String,
    /// The answer. Until there is one, Kyubi's own font is drawn.
    pub(crate) answer: Option<bool>,
}

/// Draws in the families `wanted` names from now on. `brings` has the font a
/// theme brings for each of the two, with the theme's name.
pub(crate) fn set(
    wanted: &AppearanceFonts,
    brings: &[Option<(String, ThemeFont)>; 2],
    cx: &App,
) -> Set {
    let mut set = Set::default();
    let mut find = |name: &str, own: &'static str, brings: Option<&(String, ThemeFont)>| {
        let own = SharedString::new_static(own);
        let Some((theme, font)) = brings else {
            return family(name, cx).unwrap_or_else(|| {
                let fault = format!("There is no font called {name}");
                set.faults.push(Fault(fault));
                own
            });
        };
        let (read, found) = brought::find(font, &wanted.files, cx);
        if let Some((digest, answer)) = read
            && set.brought.iter().all(|other| other.digest != digest)
        {
            set.brought.push(Brought {
                theme: theme.clone(),
                font: name.to_owned(),
                digest,
                answer,
            });
        }
        match found {
            Found::Drawn(family) => return family,
            Found::Own => {}
            Found::Work(work) => set.work.push(work),
            Found::Fault(why) => {
                let fault = format!("The font {name} of the theme {theme}: {why}");
                set.faults.push(Fault(fault));
            }
        }
        own
    };
    let [for_interface, for_code] = brings.each_ref().map(Option::as_ref);
    let families = [
        find(wanted.interface.as_str(), SANS, for_interface),
        find(wanted.code.as_str(), MONO, for_code),
    ];
    set.changed = FONTS.with_borrow(|now| *now != families);
    FONTS.set(families);
    set
}

/// The family called `name` that no theme brings, however its letters are
/// cased, as the system writes it.
fn family(name: &str, cx: &App) -> Option<SharedString> {
    let own = [SANS, MONO].into_iter().find(|own| *own == name);
    let mut places = FontPlaces {
        theme: false,
        kyubi: own.is_some(),
        system: false,
    };
    // An earlier place settles it, so the system is asked only without one.
    let mut installed = None;
    if which_font(places).is_none() {
        know_installed(cx);
        installed = INSTALLED.with_borrow(|installed| {
            let same = |family: &&SharedString| family.to_lowercase() == name.to_lowercase();
            installed.iter().find(same).cloned()
        });
        places.system = installed.is_some();
    }
    match which_font(places)? {
        FontSource::Kyubi => own.map(SharedString::new_static),
        FontSource::System => installed,
        // Its files are another matter ([`brought::find`]).
        FontSource::Theme => None,
    }
}

/// Asks the system for its families, the first time.
pub(crate) fn know_installed(cx: &App) {
    if INSTALLED.with_borrow(Vec::is_empty) {
        let mut names = cx.text_system().all_font_names();
        // Windows lists the faces of vertical writing with an `@`, macOS its
        // own hidden ones with a point. A theme's font is not the system's.
        names.retain(|name| {
            !name.starts_with(['@', '.'])
                && !name.trim().is_empty()
                && !name.starts_with(THEME_FONT)
        });
        names.sort_by_key(|name| name.to_lowercase());
        names.dedup();
        INSTALLED.set(names.into_iter().map(SharedString::from).collect());
    }
}

/// The families to choose from for the setting `key`: Kyubi's own first,
/// then those the themes bring, then the system's. `brought` has a theme's
/// name and what it calls its font, for each.
pub(super) fn choices<'a>(
    key: &str,
    brought: impl Iterator<Item = (&'a str, &'a str)>,
) -> Option<Vec<Choice>> {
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
    let mut themes: Vec<Choice> = Vec::new();
    for (theme, font) in brought {
        if themes.iter().all(|choice| choice.value != font) {
            themes.push(choice(font, &format!("Comes with the theme {theme}.")));
        }
    }
    let installed = INSTALLED.with_borrow(|installed| {
        let others = installed.iter().filter(|name| {
            **name != own.value && themes.iter().all(|theme| theme.value != name.as_ref())
        });
        others.map(|name| choice(name, "")).collect::<Vec<_>>()
    });
    Some([vec![own], themes, installed].concat())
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
            ..AppearanceFonts::default()
        }
    }

    /// A font the system has is used however its name is cased, and Kyubi's
    /// own stands in for one that is not there, which is said.
    #[gpui::test]
    fn a_font_that_is_not_there_is_named(cx: &mut TestAppContext) {
        pretend_installed(&["Example Sans", "Example Mono"]);
        cx.update(|cx| {
            let none = [None, None];
            let Set {
                changed, faults, ..
            } = set(&wanted("example sans", "Nowhere Mono"), &none, cx);
            assert!(changed);
            assert_eq!(
                faults,
                [Fault("There is no font called Nowhere Mono".to_owned())]
            );
            assert_eq!((&*interface(), &*code()), ("Example Sans", MONO));
            let Set {
                changed, faults, ..
            } = set(&AppearanceFonts::default(), &none, cx);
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
