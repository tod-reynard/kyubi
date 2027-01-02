// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The keyboard's way to a part of a message's text
//! ([D207](../../../../docs/architecture.md#decision-records)), as a drag
//! over it is the mouse's: `timeline::SelectText` opens the selected
//! message's text read-only under the panel's rows, in a text field with
//! the keys of every other one, `shift` and an arrow among them.
//!
//! `y` or `enter` copies what is selected, or all of the text while nothing
//! is, and closes it (`message_text::Copy`); `escape` closes it
//! (`message_text::Close`). `ctrl-c` copies and leaves it open. With Vim's
//! keys it is in Normal, where every motion and yank works (D563): `y` is
//! then one, and `escape` drops a command or a selection first.
//!
//! It holds the text as `timeline::CopyText` copies it, with its spoilers
//! masked, as it was when it opened. It is message content: it is never
//! logged, and no snapshot has it.

use std::collections::HashMap;

use gpui::{
    AnyElement, AppContext as _, Context, Entity, Focusable as _, InteractiveElement as _,
    IntoElement as _, KeyContext, ParentElement as _, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, div,
};
use gpui_base::input::{InputAccessibility, Textarea, TextareaState};
use kyubi_matrix::account::rows::RowContent;

use super::Workspace;
use super::messages_at::MessagesAt;
use crate::assets::Icon;
use crate::theme::{OUTLINE, RADIUS_CONTROL, scaled};

/// The open text's actions, bound in its field.
pub mod actions {
    gpui::actions!(
        message_text,
        [
            /// Copy the selected part of the open message text, or all of
            /// it, and close it.
            Copy,
            /// Close the open message text.
            Close,
        ]
    );
}

/// The most lines of the text drawn at once; a longer one scrolls.
const MAX_LINES: usize = 8;

/// The open message texts, by `PanelId`.
#[derive(Default)]
pub(super) struct TextDialogs {
    fields: HashMap<u64, Entity<TextareaState>>,
}

impl TextDialogs {
    pub(super) fn is_open(&self, panel: u64) -> bool {
        self.fields.contains_key(&panel)
    }

    /// The open text of `panel`.
    pub(super) fn field(&self, panel: u64) -> Option<&Entity<TextareaState>> {
        self.fields.get(&panel)
    }

    /// Closes the text of `panel`.
    pub(super) fn close(&mut self, panel: u64) {
        self.fields.remove(&panel);
    }

    /// Forgets the texts of panels that are gone. `live` lists the open
    /// panels' raw IDs.
    pub(super) fn keep(&mut self, live: &[u64]) {
        self.fields.retain(|raw, _| live.contains(raw));
    }

    /// The panels this keeps state for, by what it keeps, for the
    /// workspace walk's check that each names a live panel.
    #[cfg(test)]
    pub(super) fn panel_keys(&self) -> Vec<(&'static str, Vec<u64>)> {
        vec![("TextDialogs.fields", self.fields.keys().copied().collect())]
    }
}

impl Workspace {
    /// `timeline::SelectText`: opens the selected message's text for
    /// selecting by key, in place of one that is open.
    pub(super) fn open_message_text(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some((at, row)) = self.chosen_in_focus(cx) else {
            return;
        };
        let RowContent::Message { body, .. } = &row.content else {
            self.status = Some("Refused: the selected message has no text to select".into());
            cx.notify();
            return;
        };
        let text = self.masked_body(&row, body);
        let (panel, view) = (at.panel.raw(), at.view());
        let field = cx.new(|cx| {
            let mut state = TextareaState::new(window, cx).auto_grow(1, MAX_LINES);
            state.set_value(text, window, cx);
            state.set_readonly(true, cx);
            state.set_accessibility(
                InputAccessibility::new(Some(Role::MultilineTextInput))
                    .with_label(Some("Text of the message, read-only".into()))
                    .with_accessibility_id(Some(
                        format!("kyubi.panel.{view}.{panel}.text.field").into(),
                    )),
            );
            state
        });
        let handle = field.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
        self.text_dialogs.fields.insert(panel, field);
        self.data_revision += 1;
        cx.notify();
    }

    /// `message_text::Copy`.
    pub(super) fn copy_message_text(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let panel = self.layout.focused_panel().raw();
        let Some(field) = self.text_dialogs.fields.get(&panel) else {
            return;
        };
        let state = field.read(cx);
        let part = state.selected_value();
        let text = if part.is_empty() { state.value() } else { part };
        self.copied_selection(panel, &text.to_string().into(), cx);
        self.close_message_text(window, cx);
    }

    /// `message_text::Close`: gives the keys back to the panel's rows.
    pub(super) fn close_message_text(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let panel = self.layout.focused_panel();
        if self.text_dialogs.fields.remove(&panel.raw()).is_some() {
            let handle = self.handle_for(panel, cx);
            window.focus(&handle, cx);
            self.data_revision += 1;
            cx.notify();
        }
    }

    /// The panel's open message text.
    pub(super) fn render_message_text(&self, at: MessagesAt) -> Option<AnyElement> {
        let p = at.panel.raw();
        let field = self.text_dialogs.field(p)?;
        let mut context = KeyContext::default();
        context.add("MessageText");
        self.vim_context(field, &mut context);
        let t = &self.tokens;
        let base = format!("kyubi.panel.{}.{p}.text", at.view());
        Some(
            div()
                .id(SharedString::from(format!("message-text-{p}")))
                .role(Role::Dialog)
                .aria_label("Text of the message")
                .accessibility_id(base.clone())
                .key_context(context)
                .my(scaled(6.))
                .p(scaled(8.))
                .flex()
                .flex_col()
                .gap(scaled(6.))
                .rounded(RADIUS_CONTROL)
                .border(OUTLINE)
                .border_color(t.border)
                .bg(t.surface_raised)
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .text_size(scaled(12.))
                        .text_color(t.text_muted)
                        .child("Select a part of the message, then copy it")
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .gap(scaled(6.))
                                .child(self.text_button(
                                    p,
                                    format!("{base}.copy"),
                                    "Copy",
                                    true,
                                    Box::new(actions::Copy),
                                ))
                                .child(self.icon_button(
                                    format!("{base}.close"),
                                    Icon::Close,
                                    "Close",
                                    false,
                                    Some(p),
                                    Box::new(actions::Close),
                                )),
                        ),
                )
                .child(
                    div()
                        .relative()
                        .child(Textarea::new(field))
                        .children(self.vim_caret(field)),
                )
                .into_any_element(),
        )
    }
}
