// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The system's own colours in a theme that asks for them (D1221): which
//! count, and that what they are mixed with can still be read. The core
//! decides both (`kyubi_core::system_looks`, OW-7 to OW-9, and
//! `kyubi_core::theme_lookup::readable`, TV-6 to TV-9).
//!
//! The colours of a contrast theme stay exactly as they are: the user chose
//! them in Windows to be able to read at all. A colour the user chose in
//! Kyubi stays too. Any other is moved as far as it has to be, and where
//! nothing can be read on what the system gave, the look has none of its
//! colours.

use kyubi_core::appearance::ThemeMode;
use kyubi_core::rich_text::Rgb;
use kyubi_core::system_looks::{DrawnFor, SystemColour, SystemColours, takes};
use kyubi_core::theme_lookup::{Contrast, readable};
use kyubi_settings::groups;
use kyubi_settings::theme::{Colour, Recipe, Role, Token};

use super::Look;
use super::library::Colours;
use super::stronger::{Fill, Kind, kind};
use crate::os_window::SystemWindow;

/// What decides which of the system's colours count.
#[derive(Clone, Copy)]
pub struct Asking<'a> {
    /// What the system says.
    pub os: &'a SystemWindow,
    /// `appearance.colours.system`.
    pub setting: groups::SystemColours,
    /// `appearance.window.in_high_contrast`.
    pub accent_there_too: bool,
    /// `appearance.accessibility.contrast_theme_colours`.
    pub contrast_theme: bool,
}

/// Where a colour is from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Origin {
    /// The user chose it in Kyubi.
    Own,
    /// A theme has it.
    Theme,
    /// The system has it, or it is made from one the system has.
    System,
    /// It is one of a contrast theme, as it is.
    Contrast,
}

impl Origin {
    /// Whether the system has a part in it.
    pub(super) const fn is_systems(self) -> bool {
        matches!(self, Self::System | Self::Contrast)
    }

    /// Whether it stays as it is.
    const fn is_fixed(self) -> bool {
        matches!(self, Self::Own | Self::Contrast)
    }
}

/// The setting as the core has it.
pub(super) const fn of_setting(setting: groups::SystemColours) -> SystemColours {
    match setting {
        groups::SystemColours::Theme => SystemColours::Theme,
        groups::SystemColours::Accent => SystemColours::Accent,
        groups::SystemColours::Off => SystemColours::Off,
    }
}

impl Asking<'_> {
    /// What a look is drawn for.
    pub(super) const fn drawn_for(&self, look: Look) -> DrawnFor {
        DrawnFor {
            high_contrast: look.high_contrast,
            accent_there_too: self.accent_there_too,
            contrast_theme: self.contrast_theme,
        }
    }

    /// The system's colour for a role, or for the one nearest to it.
    fn given(&self, role: Role, look: Look) -> Option<SystemColour> {
        let [light, dark] = &self.os.colours;
        let colours = match look.mode {
            ThemeMode::Light => light,
            ThemeMode::Dark => dark,
        };
        let accent = || {
            let colour = self.os.accent.filter(|_| role == Role::Accent)?;
            Some(SystemColour {
                colour,
                of_contrast_theme: false,
            })
        };
        let found = colours.get(&role).copied().or_else(accent);
        found.or_else(|| self.given(role.nearest()?, look))
    }
}

/// The colour that `recipe` makes, and where it is from if a colour of the
/// system's is in it. `None` leaves it to the next theme.
pub(super) fn made(
    recipe: &Recipe,
    asked: Option<(Asking<'_>, Look)>,
) -> Option<(Colour, Option<Origin>)> {
    let mut taken = None;
    let colour = recipe.made(&mut |role, other| {
        let Some((asking, look)) = asked else {
            return other;
        };
        let given = asking.given(role, look);
        let setting = of_setting(asking.setting);
        let for_look = asking.drawn_for(look);
        // Asked without the fallback, whether it is the system's.
        if let (Some(given), Some(colour)) = (given, takes(setting, for_look, given, None)) {
            let colour = Colour::from(colour);
            taken = Some((given.of_contrast_theme, colour));
            return Some(colour);
        }
        takes(setting, for_look, None, other.map(Rgb::from)).map(Colour::from)
    })?;
    // Only a contrast theme's very colour is one of its own.
    let origin = taken.map(|taken| match taken {
        (true, given) if given == colour => Origin::Contrast,
        _ => Origin::System,
    });
    Some((colour, origin))
}

/// `colours`, each token's from where `origins` says, so that all that is
/// read can be, or `plain` where that can't be.
pub(super) fn settled(
    colours: &Colours,
    origins: &[Origin],
    look: Look,
    plain: impl FnOnce() -> Colours,
) -> Colours {
    let of = |token: Token| {
        let at = Token::ALL.iter().position(|t| *t == token);
        at.and_then(|at| origins.get(at)).copied()
    };
    readable_ones(colours, &|token| of(token).unwrap_or(Origin::Theme), look).unwrap_or_else(plain)
}

/// The grounds a panel, a card or a sheet has, on which everything is read.
const GROUNDS: [Token; 4] = [
    Token::Surface,
    Token::Background,
    Token::SurfaceRaised,
    Token::Overlay,
];

fn readable_ones(colours: &Colours, of: &dyn Fn(Token) -> Origin, look: Look) -> Option<Colours> {
    let (text, line) = if look.high_contrast {
        (Contrast::Seven, Contrast::FourAndAHalf)
    } else {
        (Contrast::FourAndAHalf, Contrast::Three)
    };
    let mut made = colours.clone();
    let is_ground = |token: &Token| matches!(kind(*token), Kind::Ground | Kind::Row(_));
    let grounds = GROUNDS.map(|token| colours.of(token));
    // Text lies on rows and code too.
    let all: Vec<Rgb> = Token::ALL
        .iter()
        .filter(|token| is_ground(token))
        .filter(|token| !matches!(token, Token::UnreadBadge | Token::Spoiler))
        .map(|token| colours.of(*token))
        .collect();
    let moved = Token::ALL
        .iter()
        .any(|token| is_ground(token) && of(*token).is_systems());
    let wants = |token: Token| {
        let origin = of(token);
        !origin.is_fixed() && (moved || origin == Origin::System)
    };
    for token in Token::ALL.iter().copied().filter(|token| wants(*token)) {
        let colour = colours.of(token);
        let found = match (token, kind(token)) {
            (_, Kind::Text) => {
                readable(colour, &all, text).or_else(|| readable(colour, &grounds, text))
            }
            (Token::Border | Token::FocusRing | Token::Accent, _) => {
                readable(colour, &grounds, line)
            }
            (Token::Link, _) => readable(colour, &grounds, text),
            _ => continue,
        };
        made.set(token, found?);
    }
    for (ink, fill) in [
        (Token::OnAccent, Fill::Control),
        (Token::HintLabelText, Fill::Hint),
    ] {
        let fills: Vec<Token> = Token::ALL
            .iter()
            .copied()
            // A link is a ground only for the pills of a drag.
            .filter(|token| kind(*token) == Kind::Fill(fill) && *token != Token::Link)
            .collect();
        let touched = fills.iter().chain([&ink]).any(|token| {
            let origin = of(*token);
            origin.is_systems() || made.of(*token) != colours.of(*token)
        });
        if !touched || of(ink).is_fixed() {
            continue;
        }
        let under: Vec<Rgb> = fills.iter().map(|token| made.of(*token)).collect();
        let found = readable(made.of(ink), &under, text);
        let found = match found {
            None if fill == Fill::Control && !of(Token::HighlightBadge).is_fixed() => {
                // A theme's badge beside the system's accent: one colour of
                // text lies on both, so the badge has the accent's then.
                let accent = made.of(Token::Accent);
                made.set(Token::HighlightBadge, accent);
                readable(made.of(ink), &[accent], text)
            }
            found => found,
        };
        made.set(ink, found?);
    }
    if moved {
        for name in &mut made.identity {
            *name = readable((*name).into(), &grounds, text)?.into();
        }
    }
    Some(made)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use kyubi_core::theme::{Token as Checked, contrast_findings};

    use super::super::Tokens;
    use super::super::library::{KYUBI, Wish, bundled};
    use super::*;

    const LIGHT: Look = Look {
        mode: ThemeMode::Light,
        high_contrast: false,
    };
    const STRONG: Look = Look {
        high_contrast: true,
        ..LIGHT
    };
    const YELLOW: Rgb = Rgb {
        red: 255,
        green: 230,
        blue: 0,
    };

    fn recipe(text: &str) -> Recipe {
        text.parse().expect("a recipe")
    }

    fn asking(os: &SystemWindow) -> Asking<'_> {
        Asking {
            os,
            setting: groups::SystemColours::Theme,
            accent_there_too: false,
            contrast_theme: true,
        }
    }

    fn colour(asked: Asking<'_>, look: Look, text: &str) -> Option<(String, Option<Origin>)> {
        let (colour, origin) = made(&recipe(text), Some((asked, look)))?;
        Some((colour.to_string(), origin))
    }

    /// A role that the system lacks is the nearest it has, and then the
    /// theme's own; the setting turns all of them off.
    #[test]
    fn the_systems_colour_comes_first() {
        let os = SystemWindow {
            accent: Some(YELLOW),
            ..SystemWindow::default()
        };
        let asked = asking(&os);
        let yellow = Some(("#ffe600".to_owned(), Some(Origin::System)));
        assert_eq!(colour(asked, LIGHT, "system(accent, #000)"), yellow);
        assert_eq!(colour(asked, LIGHT, "system(accent-dark-2, #000)"), yellow);
        let black = Some(("#000000".to_owned(), None));
        assert_eq!(colour(asked, LIGHT, "system(text, #000)"), black);
        assert_eq!(colour(asked, LIGHT, "system(text)"), None);
        // High contrast has them only where that was asked for.
        assert_eq!(colour(asked, STRONG, "system(accent, #000)"), black);
        let off = Asking {
            setting: groups::SystemColours::Off,
            ..asked
        };
        assert_eq!(colour(off, LIGHT, "system(accent, #000)"), black);
        assert_eq!(made(&recipe("system(accent)"), None), None);
    }

    /// A contrast theme's colours count in high contrast alone, and a mix of
    /// one is no longer its own.
    #[test]
    fn a_contrast_themes_colours_are_its_own() {
        let of_contrast_theme = SystemColour {
            colour: YELLOW,
            of_contrast_theme: true,
        };
        let one: BTreeMap<_, _> = [(Role::Text, of_contrast_theme)].into_iter().collect();
        let os = SystemWindow {
            colours: [one.clone(), one],
            ..SystemWindow::default()
        };
        let asked = asking(&os);
        let text = "system(text, #000)";
        assert_eq!(
            colour(asked, STRONG, text),
            Some(("#ffe600".to_owned(), Some(Origin::Contrast)))
        );
        let black = Some(("#000000".to_owned(), None));
        assert_eq!(colour(asked, LIGHT, text), black);
        let not = Asking {
            contrast_theme: false,
            ..asked
        };
        assert_eq!(colour(not, STRONG, text), black);
        let mix = colour(asked, STRONG, "mix(system(text, #000), #fff, 50%)");
        assert_eq!(mix.expect("a colour").1, Some(Origin::System));
    }

    /// Whatever ground and accent a system has, what is drawn with them can
    /// be read, or none of them is used.
    #[test]
    fn any_system_can_be_read() {
        let (kyubis, _) = bundled().colours(&Wish::only(KYUBI), LIGHT);
        let steps = [0, 51, 102, 128, 153, 204, 255];
        for red in steps {
            for green in steps {
                for blue in [0, 90, 180, 255] {
                    let systems = Rgb { red, green, blue };
                    for tokens in [
                        &[Token::Accent, Token::Link, Token::FocusRing][..],
                        &[Token::Surface, Token::Overlay],
                        &[Token::Text, Token::OnAccent, Token::Border],
                    ] {
                        let mut colours = kyubis.clone();
                        for token in tokens {
                            colours.set(*token, systems);
                        }
                        let origins: Vec<Origin> = Token::ALL
                            .iter()
                            .map(|token| {
                                if tokens.contains(token) {
                                    Origin::System
                                } else {
                                    Origin::Theme
                                }
                            })
                            .collect();
                        let settled = settled(&colours, &origins, LIGHT, || kyubis.clone());
                        let drawn = Tokens::of(&settled, LIGHT, false);
                        let found = contrast_findings(&drawn.contrast_colours());
                        // What is unavailable needs no contrast.
                        let found = found.iter().filter(|f| f.fore != Checked::TextDisabled);
                        let places: Vec<_> = found.map(|f| (f.fore, f.back)).collect();
                        assert_eq!(places, [], "{tokens:?} {:?}", Colour::from(systems));
                    }
                }
            }
        }
    }

    /// What the user chose, in Kyubi or in a contrast theme, stays as it is.
    #[test]
    fn a_chosen_colour_is_not_moved() {
        let (kyubis, _) = bundled().colours(&Wish::only(KYUBI), STRONG);
        for origin in [Origin::Own, Origin::Contrast] {
            let mut colours = kyubis.clone();
            colours.set(Token::Text, YELLOW);
            let of = |token: &Token| match token {
                Token::Text => origin,
                Token::Surface => Origin::System,
                _ => Origin::Theme,
            };
            let origins: Vec<Origin> = Token::ALL.iter().map(of).collect();
            let settled = settled(&colours, &origins, STRONG, || {
                unreachable!("all can be read")
            });
            assert_eq!(settled.of(Token::Text), YELLOW);
        }
    }
}
