// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The optional field for a reason in the questions before a room is left,
//! an invitation declined, rooms joined by a command, a space left, or
//! messages deleted
//! ([D463](../../../../docs/architecture.md#decision-records)).
//!
//! A question opens with the keys on its answers. `r` or `tab`
//! (`reason::Focus`) puts them in the field, and `enter`, `tab` or `escape`
//! (`reason::Leave`) brings them back, so that a letter typed as an answer
//! never lands in a reason and `enter` in the field never leaves a room. The
//! questions about people have the same field with keys of their own
//! (`acting.rs`), and so has the invite dialog, which is a form.
//!
//! What is typed is the user's text: the field publishes no value, a
//! snapshot gives its length, and it is in no log.

use gpui::{
    App, AppContext as _, Context, Div, Entity, Focusable as _, InteractiveElement, Role, Window,
};
use gpui_base::input::{InputAccessibility, InputState};
use kyubi_core::layout::PanelId;
use kyubi_matrix::reason::Reason;

use super::Workspace;

/// The actions of the field (D25).
pub mod actions {
    gpui::actions!(
        reason,
        [
            /// Put the keys in the open question's field for a reason.
            Focus,
            /// Go back from the field for a reason to the question's
            /// buttons.
            Leave,
        ]
    );
}

/// What stands above the field.
pub(super) const LABEL: &str = "Reason (optional; everyone in the room can read it)";

/// What stands above it where the account is about to remove or ban somebody
/// (D438).
pub(super) const REMOVAL_LABEL: &str = "Reason (optional). They can read it, though not every app \
     shows it to them, and so can everyone in the room.";

/// What the empty field says.
const PLACEHOLDER: &str = "Why, in a few words";

/// The key context of the field; `Input` is inside it.
const CONTEXT: &str = "ReasonField";

/// Listens to the actions above on the workspace's root.
pub(super) fn on_actions<E: InteractiveElement>(root: E, cx: &mut Context<'_, Workspace>) -> E {
    root.on_action(cx.listener(|this, _: &actions::Focus, window, cx| {
        this.focus_reason(window, cx);
    }))
    .on_action(cx.listener(|this, _: &actions::Leave, window, cx| {
        this.keys_from_reason(window, cx);
    }))
}

/// A one-line field of a question, which publishes no value.
pub(super) fn one_line(
    (label, placeholder): (&'static str, &'static str),
    id: String,
    value: &str,
    window: &mut Window,
    cx: &mut App,
) -> Entity<InputState> {
    let value = value.to_owned();
    cx.new(|cx| {
        let mut state = InputState::new(window, cx).placeholder(placeholder);
        state.set_value(value, window, cx);
        state.set_accessibility(
            InputAccessibility::new(Some(Role::TextInput))
                .with_label(Some(label.into()))
                .with_accessibility_id(Some(id.into()))
                .with_value_exposed(false),
        );
        state
    })
}

/// The field for a reason of the question `question`, by its accessibility
/// ID, starting with `value`.
pub(super) fn reason_field(
    question: &str,
    value: &str,
    window: &mut Window,
    cx: &mut App,
) -> Entity<InputState> {
    one_line(
        ("Reason", PLACEHOLDER),
        format!("{question}.reason"),
        value,
        window,
        cx,
    )
}

/// The reason `field` holds.
pub(super) fn typed(field: &Entity<InputState>, cx: &App) -> Option<Reason> {
    Reason::given(field.read(cx).value().as_ref())
}

/// How many characters `field` holds, for a snapshot.
pub(super) fn chars(field: &Entity<InputState>, cx: &App) -> usize {
    field.read(cx).value().chars().count()
}

impl Workspace {
    /// The field for a reason in the question that `panel` shows, where that
    /// has one and waits for the user.
    pub(super) fn shown_reason(&self, panel: PanelId) -> Option<&Entity<InputState>> {
        self.membership
            .question(panel.raw())
            .and_then(super::membership::Leaving::field)
            .or_else(|| self.room_commands.reason(panel.raw()))
            .or_else(|| self.deleting.reason(panel.raw()))
            .or_else(|| self.leaving_space_reason(panel))
            .or_else(|| self.edits.reason_field(panel.raw()))
    }

    /// `reason::Focus`.
    pub(super) fn focus_reason(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(field) = self.shown_reason(self.layout.focused_panel()) else {
            return self.refuse("Refused: no question here takes a reason", cx);
        };
        let handle = field.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
        cx.notify();
    }

    /// `reason::Leave`, and before the field goes: gives the keys back to the
    /// question if its field has them. Anywhere else they stay where they
    /// are (B481).
    pub(super) fn keys_from_reason(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let panel = self.layout.focused_panel();
        let has_them = self
            .shown_reason(panel)
            .is_some_and(|field| field.read(cx).focus_handle(cx).is_focused(window));
        if has_them {
            let handle = self.handle_for(panel, cx);
            window.focus(&handle, cx);
            cx.notify();
        }
    }

    /// Draws a question's field for a reason.
    pub(super) fn render_reason(&self, field: &Entity<InputState>) -> Div {
        self.add_field(LABEL, CONTEXT, field)
    }
}
