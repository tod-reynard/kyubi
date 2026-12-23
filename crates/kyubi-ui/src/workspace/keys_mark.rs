// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The mark of the row the keys are on
//! ([D495](../../../../docs/architecture.md#decision-records)): a small
//! wedge at the row's left edge that points at what is in it. Every bar in
//! the window says whose a thing is, in that thing's own colour; the wedge
//! is the one mark with a point, and always in the `focus_ring` colour.

use gpui::{Context, Div, ParentElement, PathBuilder, Styled, Window, canvas, div, point};

use kyubi_core::appearance::{LastInput, RowMark, field_outlined, row_mark};

use crate::theme::{Tokens, scaled};

/// How far from the row's edge the wedge stands where the bar of an open
/// room is at that edge (`navigator_view.rs`).
const PAST_BAR: f32 = 4.;
/// How wide the wedge is, from its back to its point.
const WIDE: f32 = 5.;
/// How high its back is.
const HIGH: f32 = 9.;

/// What was used last in the window: a key, or the mouse or a touch.
pub(super) fn last_input(window: &Window) -> LastInput {
    if window.last_input_was_keyboard() {
        LastInput::Key
    } else {
        LastInput::Pointer
    }
}

/// The wedge, for a row that is `relative()`: at its left edge, or past the
/// bar there where the row has one.
pub(super) fn wedge(t: &Tokens, bar: bool) -> Div {
    let colour = t.focus_ring;
    div()
        .absolute()
        .left(scaled(if bar { PAST_BAR } else { 0. }))
        .top_0()
        .bottom_0()
        .flex()
        .items_center()
        .child(
            canvas(
                |_, _, _| {},
                move |bounds, (), window, _| {
                    let mut path = PathBuilder::fill();
                    let tip = point(bounds.right(), bounds.center().y);
                    path.add_polygon(&[bounds.origin, tip, bounds.bottom_left()], true);
                    if let Ok(path) = path.build() {
                        window.paint_path(path, colour);
                    }
                },
            )
            .w(scaled(WIDE))
            .h(scaled(HIGH)),
        )
}

impl super::Workspace {
    /// How a row shows that the keys are on it: `list_focused` says whether
    /// its list's panel has the focus, `selected` whether the list's
    /// selection is on the row. While a dialog or the palette is over the
    /// panels, the keys are there.
    pub(super) fn row_mark(&self, list_focused: bool, selected: bool) -> RowMark {
        row_mark(
            list_focused && !self.holds_the_keys(),
            selected,
            self.frame_keys.last_input.unwrap_or(LastInput::Pointer),
            self.tokens.high_contrast,
        )
    }

    /// Lets the field that has the focus have an outline only where a key
    /// put the focus there, and always in a high-contrast theme: after a
    /// press of the mouse its caret says enough. What is typed then does
    /// not bring the outline back.
    ///
    /// Every field takes its outline from the theme's `ring`, which is read
    /// as the fields are drawn, after this.
    pub(super) fn outline_fields(&mut self, window: &Window, cx: &mut Context<'_, Self>) {
        let now = window.focused(cx).map(|handle| handle.downgrade());
        if now != self.focus_came.0 {
            self.focus_came = (now, last_input(window));
        }
        let t = &self.tokens;
        let ring = if field_outlined(self.focus_came.1, t.high_contrast) {
            t.focus_ring
        } else {
            t.border
        };
        if gpui_component::Theme::global(cx).colors.ring != ring {
            gpui_component::Theme::global_mut(cx).colors.ring = ring;
        }
    }
}
