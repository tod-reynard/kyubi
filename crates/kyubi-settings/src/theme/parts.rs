// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The settings a theme can give (D886): its `[shape]`, `[fonts]`, `[icons]` and
//! `[window]` tables.
//! Each value there is one of an ordinary setting, with that setting's type
//! and bounds, and takes the place of the setting's default. What the user
//! sets wins, as over any default. A theme can give no other setting.
//!
//! Its `[from]` table names the themes it takes parts from (D1210), as the
//! settings `appearance.from.*` do for the user.

use crate::SettingMeta;
use crate::groups::{AppearanceFonts, AppearanceShape, AppearanceWindow, Icons, Panels};
use crate::registry::Setting as _;

use super::SchemeKind;
use super::picture::PICTURE;

/// A table of a theme file that gives settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Part {
    /// `[shape]`.
    Shape,
    /// `[fonts]`.
    Fonts,
    /// `[icons]`.
    Icons,
    /// `[window]`.
    Window,
}

/// A part of the look that a theme can take from another one, by its
/// `[from]` table (D1210).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Taken {
    /// The light colours, those of high contrast among them.
    LightColours,
    /// The dark ones.
    DarkColours,
    /// A table of settings.
    Of(Part),
}

/// The table of a theme file that names the themes it takes parts from.
pub(super) const FROM: &str = "from";

impl Taken {
    /// All of them, in the order a file has them.
    pub const ALL: [Self; 6] = [
        Self::LightColours,
        Self::DarkColours,
        Self::Of(Part::Shape),
        Self::Of(Part::Fonts),
        Self::Of(Part::Icons),
        Self::Of(Part::Window),
    ];

    /// What the colours of a scheme belong to.
    #[must_use]
    pub const fn of_scheme(kind: SchemeKind) -> Self {
        match kind {
            SchemeKind::Light | SchemeKind::LightHighContrast => Self::LightColours,
            SchemeKind::Dark | SchemeKind::DarkHighContrast => Self::DarkColours,
        }
    }

    /// Its key in the `[from]` table.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::LightColours => "light_colours",
            Self::DarkColours => "dark_colours",
            Self::Of(part) => part.name(),
        }
    }

    /// The user's setting that says the same and wins over it.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::LightColours => "appearance.from.light_colours",
            Self::DarkColours => "appearance.from.dark_colours",
            Self::Of(Part::Shape) => "appearance.from.shape",
            Self::Of(Part::Fonts) => "appearance.from.fonts",
            Self::Of(Part::Icons) => "appearance.from.icons",
            Self::Of(Part::Window) => "appearance.from.window",
        }
    }

    /// It in words, as in "takes the shape from".
    #[must_use]
    pub const fn words(self) -> &'static str {
        match self {
            Self::LightColours => "the light colours",
            Self::DarkColours => "the dark colours",
            Self::Of(Part::Shape) => "the shape",
            Self::Of(Part::Fonts) => "the fonts",
            Self::Of(Part::Icons) => "the icons",
            Self::Of(Part::Window) => "the window",
        }
    }
}

/// A setting a theme can give.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Given {
    /// The table it stands in.
    pub part: Part,
    /// Its key in that table.
    pub name: &'static str,
    /// The setting's key.
    pub key: &'static str,
}

const fn given(part: Part, name: &'static str, key: &'static str) -> Given {
    Given { part, name, key }
}

/// Keys of a theme file that were renamed, as (part, former name, name). A
/// file that still says the former one is read as if it said the new one, as
/// with `RENAMED` settings, and an edit of the value writes the new one.
pub(super) const RENAMED: [(Part, &str, &str); 1] = [(Part::Shape, "focus_border", "focus_mark")];

impl Part {
    /// The parts, in the order a file has them.
    pub const ALL: [Self; 4] = [Self::Shape, Self::Fonts, Self::Icons, Self::Window];

    /// Its table in a theme file.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Shape => "shape",
            Self::Fonts => "fonts",
            Self::Icons => "icons",
            Self::Window => "window",
        }
    }

    /// What the table holds.
    pub(super) const fn about(self) -> &'static str {
        match self {
            Self::Shape => "Corners, spacing, lines and shadows, where the user sets none.",
            Self::Fonts => {
                "Fonts by the names the system lists them under, where the user sets none."
            }
            Self::Icons => "How icons and emoji are drawn, where the user does not say.",
            Self::Window => {
                "What shows through the window, its grain, the picture behind it and the system's accent colour, where the user does not say."
            }
        }
    }
}

impl Given {
    /// Every setting a theme can give, part by part.
    pub const ALL: &[Self] = &[
        given(Part::Shape, "corners", "appearance.shape.corners"),
        given(
            Part::Shape,
            "panel_corners",
            "appearance.shape.panel_corners",
        ),
        given(Part::Shape, "round_people", "appearance.shape.round_people"),
        given(Part::Shape, "spacing", "appearance.shape.spacing"),
        given(Part::Shape, "gaps", "appearance.shape.gaps"),
        given(
            Part::Shape,
            "message_cards",
            "appearance.shape.message_cards",
        ),
        given(Part::Shape, "message_gaps", "appearance.shape.message_gaps"),
        given(Part::Shape, "lines", "appearance.shape.lines"),
        given(Part::Shape, "focus_line", "appearance.shape.focus_line"),
        given(Part::Shape, "shadows", "appearance.shape.shadows"),
        given(
            Part::Shape,
            "panel_shadows",
            "appearance.shape.panel_shadows",
        ),
        given(Part::Shape, "raised", "appearance.shape.raised"),
        given(
            Part::Shape,
            "panel_borders",
            "appearance.shape.panel_borders",
        ),
        given(Part::Shape, "card_borders", "appearance.shape.card_borders"),
        given(Part::Shape, "card_padding", "appearance.shape.card_padding"),
        given(
            Part::Shape,
            "navigator_style",
            "appearance.shape.navigator_style",
        ),
        given(
            Part::Shape,
            "selection_style",
            "appearance.shape.selection_style",
        ),
        given(
            Part::Shape,
            "focus_line_double",
            "appearance.shape.focus_line_double",
        ),
        given(
            Part::Shape,
            "window_bar_line",
            "appearance.shape.window_bar_line",
        ),
        given(Part::Shape, "tab_style", "appearance.shape.tab_style"),
        given(
            Part::Shape,
            "tab_close_side",
            "appearance.shape.tab_close_side",
        ),
        given(Part::Shape, "dim_style", "appearance.shape.dim_style"),
        given(Part::Shape, "dim_strength", "appearance.shape.dim_strength"),
        given(Part::Shape, "dialog_shade", "appearance.shape.dialog_shade"),
        given(Part::Shape, "focus_mark", "interface.panels.focus_mark"),
        given(Part::Fonts, "interface", "appearance.fonts.interface"),
        given(Part::Fonts, "messages", "appearance.fonts.messages"),
        given(Part::Fonts, "code", "appearance.fonts.code"),
        given(Part::Icons, "lines", "appearance.icons.stroke"),
        given(Part::Icons, "emoji", "appearance.icons.emoji"),
        given(Part::Window, "effect", "appearance.window.effect"),
        given(Part::Window, "opacity", "appearance.window.opacity"),
        given(
            Part::Window,
            "navigator_opacity",
            "appearance.window.navigator_opacity",
        ),
        given(
            Part::Window,
            "messages_opacity",
            "appearance.window.messages_opacity",
        ),
        given(
            Part::Window,
            "cards_opacity",
            "appearance.window.cards_opacity",
        ),
        given(
            Part::Window,
            "overlays_opacity",
            "appearance.window.overlays_opacity",
        ),
        given(
            Part::Window,
            "keep_readable",
            "appearance.window.keep_readable",
        ),
        given(
            Part::Window,
            "in_high_contrast",
            "appearance.window.in_high_contrast",
        ),
        given(Part::Window, "grain", "appearance.window.grain"),
        given(Part::Window, "picture", PICTURE),
        given(Part::Window, "picture_fit", "appearance.window.picture_fit"),
        given(
            Part::Window,
            "controls_style",
            "appearance.window.controls_style",
        ),
        given(
            Part::Window,
            "controls_placement",
            "appearance.window.controls_placement",
        ),
        given(
            Part::Window,
            "header_merge",
            "appearance.window.header_merge",
        ),
        given(
            Part::Window,
            "show_app_name",
            "appearance.window.show_app_name",
        ),
    ];

    /// The settings of one part.
    pub fn of(part: Part) -> impl Iterator<Item = &'static Self> {
        Self::ALL.iter().filter(move |g| g.part == part)
    }

    /// The setting that `name` stands for in the table of `part`, also by a
    /// name it had before.
    #[must_use]
    pub fn named(part: Part, name: &str) -> Option<&'static Self> {
        let former = RENAMED
            .iter()
            .find(|(of, old, _)| (*of, *old) == (part, name));
        let name = former.map_or(name, |(_, _, new)| new);
        Self::of(part).find(|given| given.name == name)
    }

    /// The names it had before in its table.
    pub(super) fn former_names(&self) -> impl Iterator<Item = &'static str> {
        let (part, name) = (self.part, self.name);
        let of_it = RENAMED
            .iter()
            .filter(move |(of, _, new)| (*of, *new) == (part, name));
        of_it.map(|(_, old, _)| *old)
    }

    /// The setting itself. A test holds that every one is there.
    #[must_use]
    pub fn setting(&self) -> Option<&'static SettingMeta> {
        [
            AppearanceShape::GROUP,
            Panels::GROUP,
            AppearanceFonts::GROUP,
            Icons::GROUP,
            AppearanceWindow::GROUP,
        ]
        .into_iter()
        .flat_map(|group| group.metas)
        .find(|meta| meta.key == self.key)
    }
}
