// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a room's header leaves out in a narrow panel, so that the room's
//! name and the button that closes the panel always have their place.
//! What is left out is in the menu of the button that then stands there,
//! which a right click on the header opens too.

use gpui::{AnyElement, Pixels, Rems, Window};

use crate::theme::scaled;

/// The width from which the badge says in words whether the room is
/// encrypted. Below it, it is the lock alone.
const BADGE_WORDS: Rems = scaled(540.);

/// A button of the header, by when it gives way: the first to go is the
/// last here.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Rank {
    /// Never: it closes the panel, or hides its dock.
    Always,
    /// Search and members.
    Often,
    /// Keeping a preview.
    Keep,
    /// The room's pins and threads.
    Lists,
    /// What the room is.
    Info,
    /// The splits.
    Split,
}

impl Rank {
    /// The width of the header from which a button of this rank is drawn:
    /// what it needs with every button before it, the lock, the avatar and
    /// some hundred units of the room's name.
    const fn from(self) -> Rems {
        match self {
            Self::Always => scaled(0.),
            Self::Often => scaled(325.),
            Self::Keep => scaled(355.),
            Self::Lists => scaled(410.),
            Self::Info => scaled(440.),
            Self::Split => scaled(470.),
        }
    }
}

/// A header's buttons, in the order they stand.
#[derive(Default)]
pub(super) struct Buttons(Vec<(Rank, AnyElement)>);

impl Buttons {
    /// The next button.
    pub(super) fn push(&mut self, rank: Rank, button: impl gpui::IntoElement) {
        self.0.push((rank, button.into_any_element()));
    }

    /// Those a header of `width` draws. `more` stands before those that
    /// always do when one is left out.
    pub(super) fn fitting(
        self,
        width: Pixels,
        more: AnyElement,
        window: &Window,
    ) -> Vec<AnyElement> {
        let rem = window.rem_size();
        let mut drawn = Vec::with_capacity(self.0.len());
        let mut last = Vec::new();
        let mut left_out = false;
        for (rank, button) in self.0 {
            if rank == Rank::Always {
                last.push(button);
            } else if width >= rank.from().to_pixels(rem) {
                drawn.push(button);
            } else {
                left_out = true;
            }
        }
        if left_out {
            drawn.push(more);
        }
        drawn.append(&mut last);
        drawn
    }
}

/// Whether a header of `width` has room for the badge's words.
pub(super) fn badge_words(width: Pixels, window: &Window) -> bool {
    width >= BADGE_WORDS.to_pixels(window.rem_size())
}
