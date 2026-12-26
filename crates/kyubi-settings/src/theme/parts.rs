// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The settings a theme can give (D886): its `[shape]`, `[fonts]` and `[icons]` tables.
//! Each value there is one of an ordinary setting, with that setting's type
//! and bounds, and takes the place of the setting's default. What the user
//! sets wins, as over any default. A theme can give no other setting.

use crate::SettingMeta;
use crate::groups::{Appearance, AppearanceFonts, AppearanceShape};
use crate::registry::Setting as _;

/// A table of a theme file that gives settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Part {
    /// `[shape]`.
    Shape,
    /// `[fonts]`.
    Fonts,
    /// `[icons]`.
    Icons,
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

impl Part {
    /// The parts, in the order a file has them.
    pub const ALL: [Self; 3] = [Self::Shape, Self::Fonts, Self::Icons];

    /// Its table in a theme file.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Shape => "shape",
            Self::Fonts => "fonts",
            Self::Icons => "icons",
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
        }
    }
}

impl Given {
    /// Every setting a theme can give, part by part.
    pub const ALL: &[Self] = &[
        given(Part::Shape, "corners", "appearance.shape.corners"),
        given(Part::Shape, "spacing", "appearance.shape.spacing"),
        given(Part::Shape, "gaps", "appearance.shape.gaps"),
        given(Part::Shape, "lines", "appearance.shape.lines"),
        given(Part::Shape, "shadows", "appearance.shape.shadows"),
        given(Part::Shape, "raised", "appearance.shape.raised"),
        given(Part::Shape, "focus_border", "appearance.focus_border"),
        given(Part::Fonts, "interface", "appearance.fonts.interface"),
        given(Part::Fonts, "code", "appearance.fonts.code"),
        given(Part::Icons, "lines", "appearance.icon_stroke"),
        given(Part::Icons, "emoji", "appearance.emoji"),
    ];

    /// The settings of one part.
    pub fn of(part: Part) -> impl Iterator<Item = &'static Self> {
        Self::ALL.iter().filter(move |g| g.part == part)
    }

    /// The setting itself. A test holds that every one is there.
    #[must_use]
    pub fn setting(&self) -> Option<&'static SettingMeta> {
        [
            Appearance::GROUP,
            AppearanceShape::GROUP,
            AppearanceFonts::GROUP,
        ]
        .into_iter()
        .flat_map(|group| group.metas)
        .find(|meta| meta.key == self.key)
    }
}
