// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The fonts of the interface, of messages and of code, as
//! `appearance.fonts` or the theme has them (D888). Messages have the
//! interface's until one is named for them (D1212). All are families that Kyubi brings or the system
//! has, or a font that a theme brings ([`super::brought`], D1006). Matrix
//! identifiers, addresses, keys and times are drawn in the font of code
//! (D1009).
//!
//! `system` is the font that the system uses itself (D1220): the one its
//! settings name, or else the first of a short list for each system that is
//! installed. Where none is, Kyubi's own stands in and nothing is said, since
//! nobody named a font that is missing.
//!
//! Like the shape, one choice serves the process (Q424).

use std::cell::RefCell;

use gpui::{App, SharedString};
use kyubi_core::system_looks::{Desktop, first_there};
use kyubi_core::theme_fonts::{FontPlaces, FontSource, which_font};
use kyubi_settings::groups::{AppearanceFonts, FontName};
use kyubi_settings::shape::Choice;
use kyubi_settings::theme::ThemeFont;

use super::brought::{self, Found, Work};
use super::library::Fault;
use crate::assets::{MONO, SANS};
use crate::os_window;

/// The name of the font that the system uses itself.
const SYSTEM: &str = "system";
/// What GPUI calls the font of macOS's own interface, which the system lists
/// under no name (`gpui` 0.3.0, `text_system.rs`).
const MAC_INTERFACE: &str = ".SystemUIFont";

/// What the families of the fonts that a theme brings begin with
/// (`kyubi_fonts::family`).
const THEME_FONT: &str = "Kyubi theme font ";

thread_local! {
    /// The families of the interface, of messages and of code.
    static FONTS: RefCell<[SharedString; 3]> = const {
        RefCell::new([
            SharedString::new_static(SANS),
            SharedString::new_static(SANS),
            SharedString::new_static(MONO),
        ])
    };
    /// The families the system has, once somebody asked.
    static INSTALLED: RefCell<Vec<SharedString>> = const { RefCell::new(Vec::new()) };
}

/// The family of everything that is no message, code or identifier.
pub(crate) fn interface() -> SharedString {
    FONTS.with_borrow(|[interface, ..]| interface.clone())
}

/// The family of messages and of the field they are written in.
pub(crate) fn messages() -> SharedString {
    FONTS.with_borrow(|[_, messages, _]| messages.clone())
}

/// The family of the code in messages and of text files.
pub(crate) fn code() -> SharedString {
    FONTS.with_borrow(|[.., code]| code.clone())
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
/// theme brings for each of them, with the theme's name.
pub(crate) fn set(
    wanted: &AppearanceFonts,
    brings: &[Option<(String, ThemeFont)>; 3],
    cx: &App,
) -> Set {
    let mut set = Set::default();
    let mut find = |name: &str, own: &'static str, brings: Option<&(String, ThemeFont)>| {
        let code = own == MONO;
        let own = SharedString::new_static(own);
        let Some((theme, font)) = brings else {
            if name.eq_ignore_ascii_case(SYSTEM) {
                return of_system(code, cx).unwrap_or(own);
            }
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
    let [for_interface, for_messages, for_code] = brings.each_ref().map(Option::as_ref);
    let interface = find(wanted.interface.as_str(), SANS, for_interface);
    let messages = if wanted.messages.is_interface() {
        interface.clone()
    } else {
        find(wanted.messages.as_str(), SANS, for_messages)
    };
    let code = find(wanted.code.as_str(), MONO, for_code);
    let families = [interface, messages, code];
    set.changed = FONTS.with_borrow(|now| *now != families);
    FONTS.set(families);
    set
}

/// The system's own font, for its interface or for `code`.
fn of_system(code: bool, cx: &App) -> Option<SharedString> {
    let system = os_window::now(cx);
    know_installed(cx);
    let mut names = Vec::new();
    if let Some(said) = &system.fonts[usize::from(code)] {
        names.extend(names_in(said));
    }
    names.extend(
        usual(os_window::desktop(), code)
            .iter()
            .map(|n| (*n).to_owned()),
    );
    INSTALLED.with_borrow(|installed| {
        let found: Vec<Option<SharedString>> = names
            .iter()
            .map(|name| {
                if name == MAC_INTERFACE {
                    return Some(SharedString::new_static(MAC_INTERFACE));
                }
                let same = |family: &&SharedString| family.to_lowercase() == name.to_lowercase();
                installed.iter().find(same).cloned()
            })
            .collect();
        let there: Vec<bool> = found.iter().map(Option::is_some).collect();
        first_there(&there).and_then(|at| found.get(at).cloned().flatten())
    })
}

/// The fonts that a desktop comes with, the newest first
/// ([the research](../../../../docs/research/2026-12-28-native-platform-design.md)).
const fn usual(desktop: Desktop, code: bool) -> &'static [&'static str] {
    match (desktop, code) {
        (Desktop::Windows, false) => &["Segoe UI Variable Text", "Segoe UI Variable", "Segoe UI"],
        (Desktop::Windows, true) => &["Cascadia Mono", "Consolas"],
        (Desktop::MacOs, false) => &[MAC_INTERFACE],
        (Desktop::MacOs, true) => &["SF Mono", "Menlo"],
        (Desktop::Kde, false) => &["Noto Sans"],
        (Desktop::Kde, true) => &["Hack", "Noto Sans Mono"],
        (Desktop::Gnome | Desktop::Linux, false) => {
            &["Adwaita Sans", "Cantarell", "Noto Sans", "DejaVu Sans"]
        }
        (Desktop::Gnome | Desktop::Linux, true) => {
            &["Adwaita Mono", "Noto Sans Mono", "DejaVu Sans Mono"]
        }
    }
}

/// The names that `said`, a desktop's setting for a font, may mean, the
/// longest first. KDE writes the name and then numbers after commas, GNOME
/// the name, a style and a size with spaces between them, where nothing tells
/// the style from the name.
fn names_in(said: &str) -> Vec<String> {
    let mut rest = said.split(',').next().unwrap_or_default().trim();
    let mut names = Vec::new();
    while !rest.is_empty() {
        names.push(rest.to_owned());
        rest = rest
            .rsplit_once(' ')
            .map_or("", |(name, _)| name.trim_end());
    }
    names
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
        "appearance.fonts.interface" | "appearance.fonts.messages" => SANS,
        "appearance.fonts.code" => MONO,
        _ => return None,
    };
    let choice = |family: &str, about: &str| Choice {
        value: family.to_owned(),
        label: family.to_owned(),
        description: about.to_owned(),
    };
    let own = choice(own, "Comes with Kyubi.");
    let system = Choice {
        value: SYSTEM.to_owned(),
        label: "The system's own".to_owned(),
        description: "The font that your desktop uses itself.".to_owned(),
    };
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
    let same = (key == "appearance.fonts.messages").then(|| Choice {
        value: FontName::INTERFACE.to_owned(),
        label: "The interface's".to_owned(),
        description: "The font of everything else.".to_owned(),
    });
    let first = same.into_iter().chain([own, system]).collect();
    Some([first, themes, installed].concat())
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
            let none = [None, None, None];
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

    /// Messages are in the interface's font, whichever that is, until they
    /// have one of their own (D1212).
    #[gpui::test]
    fn messages_follow_the_interface_until_told_otherwise(cx: &mut TestAppContext) {
        pretend_installed(&["Example Sans", "Example Serif"]);
        let none = [None, None, None];
        cx.update(|cx| {
            let mut fonts = wanted("Example Sans", MONO);
            set(&fonts, &none, cx);
            assert_eq!(
                (&*interface(), &*messages()),
                ("Example Sans", "Example Sans")
            );
            let name = |name: &str| name.to_owned().try_into().expect("a font's name");
            fonts.messages = name("Example Serif");
            assert!(set(&fonts, &none, cx).changed);
            assert_eq!(
                (&*interface(), &*messages()),
                ("Example Sans", "Example Serif")
            );
            fonts.messages = name("Interface");
            let Set { faults, .. } = set(&fonts, &none, cx);
            assert_eq!((&*messages(), faults), ("Example Sans", Vec::new()));
            fonts.messages = name("Nowhere Serif");
            let Set { faults, .. } = set(&fonts, &none, cx);
            assert_eq!((&*messages(), faults.len()), (SANS, 1));
            set(&AppearanceFonts::default(), &none, cx);
        });
        let offered = choices("appearance.fonts.messages", std::iter::empty());
        let offered = offered.expect("it has choices");
        assert_eq!(offered[0].value, FontName::INTERFACE);
    }

    /// `system` is what the desktop's settings name, and else the first
    /// usual one that is there. Without either it is Kyubi's own, and that
    /// is no fault.
    #[gpui::test]
    fn the_system_s_own_font_is_found(cx: &mut TestAppContext) {
        let asked = wanted("system", "System");
        let none = [None, None, None];
        cx.update(|cx| {
            os_window::pretend_desktop(Desktop::Gnome);
            let gnome = os_window::SystemWindow {
                fonts: [Some("Example Sans Bold 11".into()), None],
                ..Default::default()
            };
            os_window::report(gnome, cx);
            pretend_installed(&["Example Sans", "Cantarell", "DejaVu Sans Mono"]);
            assert_eq!(set(&asked, &none, cx).faults, []);
            assert_eq!(
                (&*interface(), &*code()),
                ("Example Sans", "DejaVu Sans Mono")
            );
            os_window::pretend_desktop(Desktop::Windows);
            os_window::report(os_window::SystemWindow::default(), cx);
            pretend_installed(&["Segoe UI", "Consolas", "Segoe UI Variable Text"]);
            assert_eq!(set(&asked, &none, cx).faults, []);
            assert_eq!(
                (&*interface(), &*code()),
                ("Segoe UI Variable Text", "Consolas")
            );
            pretend_installed(&["Something Else"]);
            assert_eq!(set(&asked, &none, cx).faults, []);
            assert_eq!((&*interface(), &*code()), (SANS, MONO));
        });
    }

    /// KDE's setting has numbers after the name.
    #[test]
    fn a_desktop_s_setting_has_more_than_the_name() {
        assert_eq!(
            names_in("Noto Sans,10,-1,5,50,0,0,0,0,0"),
            ["Noto Sans", "Noto"]
        );
        assert_eq!(names_in("Cantarell 11"), ["Cantarell 11", "Cantarell"]);
        assert_eq!(names_in(" "), Vec::<String>::new());
    }

    /// The settings' own defaults are the faces Kyubi brings.
    #[test]
    fn the_defaults_come_with_kyubi() {
        let fonts = AppearanceFonts::default();
        assert_eq!(fonts.interface.as_str(), SANS);
        assert_eq!(fonts.code.as_str(), MONO);
    }
}
