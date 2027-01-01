// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! How a theme says a colour that isn't known until it is drawn (D1221): one
//! of the system's own, `system(accent, #0d6a6d)`, or two colours mixed,
//! `mix(system(accent, #0d6a6d), #ffffff, 16%)`.
//!
//! A theme may come from a stranger, so a recipe is only so deep
//! ([`MOST_DEEP`]), also after the names of the palette are filled in.

use std::fmt;
use std::str::FromStr;

use super::{Colour, ColourError};

/// How many forms can stand in one another.
const MOST_DEEP: usize = 8;

macro_rules! roles {
    ($($variant:ident $name:literal $about:literal,)*) => {
        /// What the system draws in one of its own colours (D1221).
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub enum Role {
            $(#[doc = $about] $variant,)*
        }

        impl Role {
            /// Every role.
            pub const ALL: &[Self] = &[$(Self::$variant,)*];

            /// Its name in a theme file.
            #[must_use]
            pub const fn name(self) -> &'static str {
                match self { $(Self::$variant => $name,)* }
            }

            /// What the system draws in it.
            #[must_use]
            pub const fn about(self) -> &'static str {
                match self { $(Self::$variant => $about,)* }
            }
        }
    };
}

roles! {
    Accent "accent" "The accent colour you chose.",
    AccentLight1 "accent-light-1" "The accent colour, a step lighter.",
    AccentLight2 "accent-light-2" "The accent colour, two steps lighter.",
    AccentLight3 "accent-light-3" "The accent colour, three steps lighter.",
    AccentDark1 "accent-dark-1" "The accent colour, a step darker.",
    AccentDark2 "accent-dark-2" "The accent colour, two steps darker.",
    AccentDark3 "accent-dark-3" "The accent colour, three steps darker.",
    Highlight "highlight" "Behind what is selected.",
    OnHighlight "on-highlight" "Text that is selected.",
    Window "window" "Behind everything in a window.",
    Surface "surface" "Behind text and lists.",
    Sidebar "sidebar" "Behind a side bar.",
    Header "header" "Behind a window's title and tool bar.",
    HeaderInactive "header-inactive" "The same in a window that isn't in use.",
    Button "button" "A button.",
    OnButton "on-button" "A button's text.",
    Text "text" "Text.",
    TextMuted "text-muted" "Secondary text.",
    TextDisabled "text-disabled" "The text of what is unavailable.",
    Link "link" "A link.",
    Border "border" "The outline of a control.",
    Divider "divider" "A hairline between two parts.",
    Danger "danger" "An error.",
    Warning "warning" "What needs care.",
    Success "success" "What went well.",
}

impl Role {
    /// The role of a name in a theme file.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|role| role.name() == name)
    }

    /// The role to look at where the system has no colour for this one: the
    /// shades of an accent colour are that colour then.
    #[must_use]
    pub const fn nearest(self) -> Option<Self> {
        match self {
            Self::AccentLight1
            | Self::AccentLight2
            | Self::AccentLight3
            | Self::AccentDark1
            | Self::AccentDark2
            | Self::AccentDark3 => Some(Self::Accent),
            Self::HeaderInactive => Some(Self::Header),
            _ => None,
        }
    }
}

/// How a colour is made.
#[derive(Clone, PartialEq, Eq)]
pub enum Recipe {
    /// It is written out.
    Colour(Colour),
    /// It is the system's for a role, or the other where the system has none.
    /// Without another the next theme gives the colour.
    System(Role, Option<Box<Self>>),
    /// So many percent of the first lie on the second.
    Mix(Box<Self>, Box<Self>, u8),
}

impl fmt::Display for Recipe {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Colour(colour) => colour.fmt(f),
            Self::System(role, None) => write!(f, "system({})", role.name()),
            Self::System(role, Some(other)) => write!(f, "system({}, {other})", role.name()),
            Self::Mix(over, under, percent) => write!(f, "mix({over}, {under}, {percent}%)"),
        }
    }
}

impl fmt::Debug for Recipe {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

/// Why a text is no recipe.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RecipeError {
    /// It has the form of a colour, and isn't one.
    #[error(transparent)]
    Colour(#[from] ColourError),
    /// It is neither a form nor a colour that is known.
    #[error("{0} is neither a colour nor in the palette")]
    Unknown(String),
    /// `system(…)` with more than two parts or none.
    #[error("system wants a role and a colour for systems without one: system(accent, #0d6a6d)")]
    System,
    /// A role that isn't there.
    #[error("system has no colour called {0}")]
    Role(String),
    /// `mix(…)` without its three parts.
    #[error("mix wants two colours and how much of the first: mix(#000000, #ffffff, 6%)")]
    Mix,
    /// More than [`MOST_DEEP`].
    #[error("there are more than {MOST_DEEP} forms in one another")]
    Deep,
}

impl FromStr for Recipe {
    type Err = RecipeError;

    /// Reads a recipe that names nothing of a palette.
    fn from_str(text: &str) -> Result<Self, RecipeError> {
        Self::read(text, &|_| None)
    }
}

impl Recipe {
    /// Reads a recipe. `named` gives what a name of the palette stands for.
    pub(super) fn read(
        text: &str,
        named: &dyn Fn(&str) -> Option<Self>,
    ) -> Result<Self, RecipeError> {
        let read = Self::part(text, named, MOST_DEEP)?;
        // The palette's are as deep as they are wherever they stand.
        if read.depth() > MOST_DEEP {
            return Err(RecipeError::Deep);
        }
        Ok(read)
    }

    fn part(
        text: &str,
        named: &dyn Fn(&str) -> Option<Self>,
        deep: usize,
    ) -> Result<Self, RecipeError> {
        let text = text.trim();
        // A name comes first, as it did before there were forms.
        if let Some(recipe) = named(text) {
            return Ok(recipe);
        }
        let inside = |form: &str| text.strip_prefix(form)?.trim_start().strip_prefix('(');
        let Some((is_mix, inside)) = inside("system")
            .map(|inside| (false, inside))
            .or_else(|| inside("mix").map(|inside| (true, inside)))
        else {
            return text.parse().map(Self::Colour).map_err(|e| match e {
                ColourError::NotAColour => RecipeError::Unknown(super::quoted(text)),
                e => e.into(),
            });
        };
        let wrong = if is_mix {
            RecipeError::Mix
        } else {
            RecipeError::System
        };
        let deep = deep.checked_sub(1).ok_or(RecipeError::Deep)?;
        let inside = inside.strip_suffix(')').ok_or_else(|| wrong.clone())?;
        let parts = split(inside).ok_or_else(|| wrong.clone())?;
        match (is_mix, parts.as_slice()) {
            (false, [role, rest @ ..]) if rest.len() <= 1 => {
                let role = role.trim();
                let role =
                    Role::from_name(role).ok_or_else(|| RecipeError::Role(super::quoted(role)))?;
                let other = rest.first().map(|other| Self::part(other, named, deep));
                Ok(Self::System(role, other.transpose()?.map(Box::new)))
            }
            (true, [over, under, percent]) => {
                let percent = percent.trim().strip_suffix('%');
                let percent = percent.and_then(|n| n.trim_end().parse::<u8>().ok());
                let percent = percent.filter(|n| *n <= 100).ok_or(wrong)?;
                let over = Self::part(over, named, deep)?;
                let under = Self::part(under, named, deep)?;
                Ok(match (&over, &under) {
                    (Self::Colour(over), Self::Colour(under)) => {
                        Self::Colour(mixed(*over, *under, percent))
                    }
                    _ => Self::Mix(Box::new(over), Box::new(under), percent),
                })
            }
            _ => Err(wrong),
        }
    }

    /// How many forms stand in one another.
    fn depth(&self) -> usize {
        match self {
            Self::Colour(_) => 0,
            Self::System(_, other) => 1 + other.as_ref().map_or(0, |other| other.depth()),
            Self::Mix(over, under, _) => 1 + over.depth().max(under.depth()),
        }
    }

    /// The colour it makes, or `None` where it is left to the next theme.
    /// `system` answers for a role, with what stands there otherwise.
    pub fn made(
        &self,
        system: &mut dyn FnMut(Role, Option<Colour>) -> Option<Colour>,
    ) -> Option<Colour> {
        match self {
            Self::Colour(colour) => Some(*colour),
            Self::System(role, other) => {
                let other = other.as_ref().and_then(|other| other.made(system));
                system(*role, other)
            }
            Self::Mix(over, under, percent) => {
                let over = over.made(system)?;
                Some(mixed(over, under.made(system)?, *percent))
            }
        }
    }
}

fn mixed(over: Colour, under: Colour, percent: u8) -> Colour {
    kyubi_core::system_looks::mixed(over.into(), under.into(), percent).into()
}

/// The parts between the commas that stand in no brackets, or `None` where
/// the brackets don't match.
fn split(text: &str) -> Option<Vec<&str>> {
    let mut parts = Vec::new();
    let (mut open, mut from) = (0_usize, 0);
    for (at, c) in text.char_indices() {
        match c {
            '(' => open += 1,
            ')' => open = open.checked_sub(1)?,
            ',' if open == 0 => {
                parts.push(text.get(from..at)?);
                from = at + 1;
            }
            _ => {}
        }
    }
    parts.push(text.get(from..)?);
    (open == 0).then_some(parts)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Result<String, RecipeError> {
        text.parse::<Recipe>().map(|r| r.to_string())
    }

    /// A recipe reads as it is written, and a mix of two colours that are
    /// known is one.
    #[test]
    fn recipes_are_read_and_written() {
        let same = [
            "#0d6a6d",
            "system(accent)",
            "system(accent-dark-1, #005fb8)",
            "mix(system(accent, #005fb8), #ffffff, 16%)",
            "system(link, mix(system(text), #ffffff, 50%))",
        ];
        for text in same {
            assert_eq!(read(text), Ok(text.to_owned()));
        }
        assert_eq!(read("mix(#000, #fff, 6%)"), Ok("#f0f0f0".to_owned()));
        assert_eq!(
            read(" system ( text , oklch(1 0 0) ) "),
            Ok("system(text, #ffffff)".to_owned())
        );
    }

    /// What isn't one is refused with its reason.
    #[test]
    fn other_texts_are_refused() {
        use RecipeError as E;
        for (text, why) in [
            ("system()", E::Role("\"\"".to_owned())),
            ("system(red)", E::Role("\"red\"".to_owned())),
            ("system(accent, #fff, #000)", E::System),
            ("system(accent", E::System),
            ("mix(#fff, #000)", E::Mix),
            ("mix(#fff, #000, 101%)", E::Mix),
            ("mix(#fff, #000, 6)", E::Mix),
            ("mix(#fff, #000), 6%)", E::Mix),
            ("teal", E::Unknown("\"teal\"".to_owned())),
            ("system(accent, #ff)", E::Colour(ColourError::Hex)),
        ] {
            assert_eq!(read(text), Err(why), "{text}");
        }
    }

    /// Neither the text nor the palette makes one deeper than it may be.
    #[test]
    fn a_recipe_is_only_so_deep() {
        let nested = |deep: usize| {
            let fold = |inner: String, _| format!("system(accent, {inner})");
            (0..deep).fold("#fff".to_owned(), fold)
        };
        read(&nested(MOST_DEEP)).expect("as deep as it may be");
        assert_eq!(read(&nested(MOST_DEEP + 1)), Err(RecipeError::Deep));
        let deep: Recipe = nested(MOST_DEEP).parse().expect("as deep as it may be");
        let named = |name: &str| (name == "deep").then(|| deep.clone());
        Recipe::read("deep", &named).expect("no deeper by its name");
        let more = Recipe::read("system(text, deep)", &named);
        assert_eq!(more, Err(RecipeError::Deep));
    }

    /// The system's colour counts where it has one, then the one behind it,
    /// and a mix without one of its colours is none.
    #[test]
    fn a_recipe_makes_a_colour() {
        let made = |text: &str, accent: Option<Colour>| {
            let recipe: Recipe = text.parse().expect("a recipe");
            recipe
                .made(&mut |role, other| accent.filter(|_| role == Role::Accent).or(other))
                .map(|c| c.to_string())
        };
        let red = Some(Colour([255, 0, 0]));
        let text = "mix(system(accent, #0000ff), #ffffff, 50%)";
        assert_eq!(made(text, red), Some("#ff8080".to_owned()));
        assert_eq!(made(text, None), Some("#8080ff".to_owned()));
        assert_eq!(
            made("system(link, system(accent))", red),
            Some("#ff0000".into())
        );
        assert_eq!(made("mix(system(accent), #ffffff, 50%)", None), None);
    }

    /// Each role has a name of its own.
    #[test]
    fn roles_are_known_by_their_names() {
        for role in Role::ALL {
            assert_eq!(Role::from_name(role.name()), Some(*role));
        }
    }
}
