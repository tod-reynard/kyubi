// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! "Your dictionary": the words the user added for spell checking, one a
//! line, to add to and to take from
//! ([D1385](../../../../docs/architecture.md#decision-records)). It opens
//! above the composer it was asked for in (`composer::OpenDictionary`).
//!
//! The list is the profile's. It is private text: no log and no snapshot has
//! any of it, and it is saved sealed (`session_file.rs`).

use std::collections::HashMap;

use gpui::{
    AnyElement, AppContext as _, Context, Entity, Focusable as _, InteractiveElement as _,
    IntoElement as _, ParentElement as _, Role, SharedString, StatefulInteractiveElement as _,
    Styled as _, Window, div,
};
use gpui_base::input::{InputAccessibility, Textarea, TextareaState};
use kyubi_core::layout::PanelId;

use super::Workspace;
use super::session_file::OwnWords;
use crate::theme::{OUTLINE, RADIUS_CONTROL, scaled};

/// The dialog's actions, bound in its field.
pub mod actions {
    gpui::actions!(
        dictionary,
        [
            /// Keep the words as they stand in your dictionary's dialog, and
            /// close it.
            Save,
            /// Close your dictionary and keep the words that it had.
            Close,
        ]
    );
}

/// The most lines drawn at once; more scroll.
const MAX_LINES: usize = 8;

/// The open dialogs, by `PanelId`.
#[derive(Default)]
pub(super) struct OwnWordsDialogs {
    fields: HashMap<u64, Entity<TextareaState>>,
}

impl OwnWordsDialogs {
    pub(super) fn is_open(&self, panel: u64) -> bool {
        self.fields.contains_key(&panel)
    }

    /// Forgets the dialogs of panels that are gone. `live` lists the open
    /// panels' raw IDs.
    pub(super) fn keep(&mut self, live: &[u64]) {
        self.fields.retain(|raw, _| live.contains(raw));
    }

    /// The panels this keeps state for, by what it keeps, for the
    /// workspace walk's check that each names a live panel.
    #[cfg(test)]
    pub(super) fn panel_keys(&self) -> Vec<(&'static str, Vec<u64>)> {
        let panels = self.fields.keys().copied().collect();
        vec![("OwnWordsDialogs.fields", panels)]
    }

    /// The open dialog's field of `panel`.
    #[cfg(test)]
    pub(super) fn field(&self, panel: u64) -> Option<&Entity<TextareaState>> {
        self.fields.get(&panel)
    }
}

impl Workspace {
    /// `composer::OpenDictionary`: lists the user's own words above the
    /// composer of `panel`. One that is open there has the keys again.
    pub(super) fn open_own_words(
        &mut self,
        panel: PanelId,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let raw = panel.raw();
        let field = self.own_words_dialogs.fields.get(&raw).cloned();
        let field = field.unwrap_or_else(|| {
            let words = self.spelling.own.lines();
            cx.new(|cx| {
                let mut state = TextareaState::new(window, cx)
                    .auto_grow(3, MAX_LINES)
                    .placeholder("One word a line");
                state.set_value(words, window, cx);
                state.set_accessibility(
                    InputAccessibility::new(Some(Role::MultilineTextInput))
                        .with_label(Some("Words that are spelled right, one a line".into()))
                        .with_accessibility_id(Some(
                            format!("kyubi.panel.timeline.{raw}.dictionary.field").into(),
                        )),
                );
                state
            })
        });
        let handle = field.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
        self.own_words_dialogs.fields.insert(raw, field);
        self.data_revision += 1;
        cx.notify();
    }

    /// `dictionary::Save`.
    pub(super) fn save_own_words(
        &mut self,
        panel: PanelId,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(field) = self.own_words_dialogs.fields.get(&panel.raw()) else {
            return;
        };
        let text = field.read(cx).value();
        let words = OwnWords::of(text.lines());
        let said = if words.len() < text.split_whitespace().count() {
            // Two that are the same, or one too many or too long.
            "Your dictionary is saved, each word once"
        } else {
            "Your dictionary is saved"
        };
        self.spelling.own = words;
        self.own_words_changed(said, cx);
        self.close_own_words(panel, window, cx);
    }

    /// `dictionary::Close`: gives the keys back to the composer.
    pub(super) fn close_own_words(
        &mut self,
        panel: PanelId,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.own_words_dialogs.fields.remove(&panel.raw()).is_some() {
            self.focus_composer_of(panel.raw(), window, cx);
            self.data_revision += 1;
            cx.notify();
        }
    }

    /// The list open above the composer of panel `p`.
    pub(super) fn render_own_words(&self, p: u64, cx: &Context<'_, Self>) -> Option<AnyElement> {
        let field = self.own_words_dialogs.fields.get(&p)?;
        let t = &self.tokens;
        let base = format!("kyubi.panel.timeline.{p}.dictionary");
        let places = || vec![field.read(cx).focus_handle(cx)];
        let button = |name: &str, label: &'static str, strong, action| {
            self.text_button_in(p, places(), format!("{base}.{name}"), label, strong, action)
        };
        Some(
            div()
                .id(SharedString::from(format!("dictionary-{p}")))
                .role(Role::Dialog)
                .aria_label("Your dictionary")
                .accessibility_id(base.clone())
                .key_context("Dictionary")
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
                        .text_size(scaled(12.))
                        .text_color(t.text_muted)
                        .child("Your dictionary: words that are not marked as misspelled"),
                )
                .child(Textarea::new(field))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .justify_end()
                        .gap(scaled(6.))
                        .child(button(
                            "close",
                            "Cancel",
                            false,
                            vec![Box::new(actions::Close)],
                        ))
                        .child(button("save", "Save", true, vec![Box::new(actions::Save)])),
                )
                .into_any_element(),
        )
    }
}
