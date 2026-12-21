// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The texts of a timeline row's head and the one baseline they share
//! (D125). GPUI gives the layout engine no text baseline, so a flex row
//! aligned by baseline lines up the bottoms of its items instead, and
//! texts of different sizes or faces then sit at different heights. Each
//! text here has the same line height, and is moved down by the distance
//! between its own baseline and the lowest one, measured from the text
//! system's metrics of its face and size.
//!
//! EX-1 (floating-point pixel geometry): the arithmetic is over pixel
//! lengths in floating point and decides nothing but where text is drawn.

use gpui::{FontWeight, Pixels, TextSystem, font, px};

use crate::assets::{MONO, SANS};

/// The line height of every text in a row's head, in design pixels: the
/// height a 13-pixel name needs (D125).
pub(crate) const LINE: f32 = 18.;

/// A text in a row's head, by the face and size it is drawn in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HeadText {
    /// The sender's display name.
    Name,
    /// The sender's user ID after the display name, muted and smaller.
    Id,
    /// The user ID of a sender without a display name, in the name's place.
    IdAlone,
    /// The time the message was sent.
    Time,
    /// A mark after the time: edited, pinned, the pool badge, the send
    /// state.
    Mark,
}

impl HeadText {
    /// Every text of a row's head.
    pub(crate) const ALL: [Self; 5] = [Self::Name, Self::Id, Self::IdAlone, Self::Time, Self::Mark];

    /// The face, weight and size, in design pixels, the text is drawn in.
    pub(crate) const fn face(self) -> (&'static str, FontWeight, f32) {
        match self {
            Self::Name => (SANS, FontWeight::SEMIBOLD, 13.),
            Self::Id => (MONO, FontWeight::NORMAL, 10.),
            Self::IdAlone => (MONO, FontWeight::SEMIBOLD, 12.),
            Self::Time => (MONO, FontWeight::NORMAL, 10.5),
            Self::Mark => (SANS, FontWeight::NORMAL, 11.),
        }
    }

    /// The text's place in [`HeadText::ALL`].
    const fn index(self) -> usize {
        match self {
            Self::Name => 0,
            Self::Id => 1,
            Self::IdAlone => 2,
            Self::Time => 3,
            Self::Mark => 4,
        }
    }
}

/// How far below the top of its line box GPUI draws a line's baseline:
/// half the line's leading, then the ascent. `descent` is the distance
/// below the baseline, so not negative; the text system's font metrics
/// give it negative, and the line it shapes positive, which is the one
/// GPUI paints with (gpui-pre 0.3.14, `text_system/line.rs`).
pub(crate) fn baseline(line: f32, ascent: f32, descent: f32) -> f32 {
    (line - ascent - descent) / 2. + ascent
}

/// The baseline of `text` below the top of its line box, in design
/// pixels, as `system` draws it.
pub(crate) fn baseline_of(system: &TextSystem, text: HeadText) -> f32 {
    let (family, weight, size) = text.face();
    let id = system.resolve_font(&gpui::Font {
        weight,
        ..font(family)
    });
    let size = px(size);
    let depth = |p: Pixels| f32::from(p).abs();
    baseline(
        LINE,
        f32::from(system.ascent(id, size)),
        depth(system.descent(id, size)),
    )
}

/// How far each text of a row's head is moved down, in design pixels, so
/// that all share the lowest baseline (D125).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct HeadBaselines([f32; 5]);

impl HeadBaselines {
    /// The offsets for the faces `system` holds.
    pub(crate) fn measure(system: &TextSystem) -> Self {
        let at = HeadText::ALL.map(|text| baseline_of(system, text));
        let lowest = at.iter().copied().fold(0., f32::max);
        Self(at.map(|b| lowest - b))
    }

    /// How far `text` is moved down, in design pixels.
    pub(crate) const fn offset(self, text: HeadText) -> f32 {
        self.0[text.index()]
    }
}
