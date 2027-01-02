// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The composer a slash command was typed in, for a command that waits for
//! an answer before it is done (D460).
//!
//! What such a command does later takes the keys: a question opens, or
//! another room does. By then the user may be writing the next message, and
//! a `y` of it would answer the question. So the command goes on only where
//! nothing was typed or opened since ([`Workspace::goes_on`]), and its draft
//! is taken away only once it was carried out ([`Workspace::take_command`]).
//!
//! A click or a key in a panel that waits in the same way is a [`Stand`],
//! taken when the user pressed it and not when a later answer leads to the
//! next step.

use gpui::{App, Context, FocusHandle, Focusable as _, Window};
use kyubi_core::layout::PanelId;
use kyubi_matrix::account::mentions::DraftText;

use super::Workspace;
use super::messages_at::MessagesAt;
use super::saved_layouts::AskedAt;

/// Where the user was when they pressed something in a panel whose answer
/// may open a question there.
#[derive(Clone, Debug)]
pub(super) struct Stand {
    /// The panel, with what it showed.
    pub(super) asked: AskedAt,
    /// What its composer held, and whether that had the keys.
    composer: Option<(DraftText, bool)>,
    /// What had the keys.
    keys: Option<FocusHandle>,
}

/// The composer of a command, as it stood when the command ran.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct TypedIn {
    /// Where it is.
    at: MessagesAt,
    /// The command.
    body: DraftText,
    /// What the composer held: the command, unless that was run by an
    /// action.
    held: DraftText,
    /// Whether the composer had the keys.
    keys: bool,
}

impl Workspace {
    /// The focused panel's composer, for the command `body` that runs now.
    pub(super) fn typed_in(&self, body: &DraftText, window: &Window, cx: &App) -> Option<TypedIn> {
        let at = self.messages_at(self.layout.focused_panel())?;
        let (held, keys) = self.in_composer(at, window, cx)?;
        Some(TypedIn {
            at,
            body: body.clone(),
            held,
            keys,
        })
    }

    /// What the composer of `at` holds, and whether it has the keys.
    fn in_composer(&self, at: MessagesAt, window: &Window, cx: &App) -> Option<(DraftText, bool)> {
        let composer = self.composer_at(at)?;
        let held = self.draft_in(&composer, at.account, cx);
        Some((held, composer.read(cx).focus_handle(cx).is_focused(window)))
    }

    /// Whether the composer of `typed` still holds what it held, wherever the
    /// user is.
    pub(super) fn holds(&self, typed: &TypedIn, window: &Window, cx: &App) -> bool {
        self.in_composer(typed.at, window, cx)
            .is_some_and(|(held, _)| held == typed.held)
    }

    /// Whether the user has done nothing since `typed` ran that a question,
    /// or another room, would now break into: the same panel shows the same
    /// room and is focused, its composer holds what it held, the keys go
    /// where they went, and nothing else waits for an answer.
    pub(super) fn goes_on(&self, typed: &TypedIn, window: &Window, cx: &App) -> bool {
        let panel = self.layout.focused_panel();
        self.has_the_window()
            && self.messages_at(panel) == Some(typed.at)
            && self.in_composer(typed.at, window, cx) == Some((typed.held.clone(), typed.keys))
            && !self.holds_the_keys()
            && !self.question_waits(panel.raw())
    }

    /// Where the user is, for something pressed in `panel` now.
    pub(super) fn stand(&self, panel: PanelId, window: &Window, cx: &App) -> Stand {
        Stand {
            asked: self.asked_at(panel),
            composer: self.composer_of(panel, window, cx),
            keys: window.focused(cx),
        }
    }

    fn composer_of(&self, panel: PanelId, window: &Window, cx: &App) -> Option<(DraftText, bool)> {
        self.in_composer(self.messages_at(panel)?, window, cx)
    }

    /// Whether a question may open where the user pressed something at
    /// `stand`: they are still there, nothing else waits for an answer, and
    /// they have not begun to type. The keys are where they were, or with
    /// the panel itself, which is no text field.
    pub(super) fn stands(&self, stand: &Stand, window: &Window, cx: &App) -> bool {
        let panel = stand.asked.at.panel;
        self.has_the_window()
            && self.still_asking(stand.asked)
            && self.composer_of(panel, window, cx) == stand.composer
            && (window.focused(cx) == stand.keys
                || self.read_list_keys(window) == Some(panel.raw()))
            && !self.question_waits(panel.raw())
    }

    /// Whether any question or dialog is open in `panel`.
    pub(super) fn question_waits(&self, panel: u64) -> bool {
        self.dialog_open(panel)
            || self.link_asking(panel)
            || self.edits.is_asking(panel)
            || self.thread_send_confirming(panel)
            || self
                .timeline_ui
                .get(&panel)
                .is_some_and(|ui| ui.confirm.is_some() || ui.send_confirm.is_some())
    }

    /// Takes the command `typed` out of its composer, if that still holds
    /// it, and gives what is left there.
    pub(super) fn take_command(
        &self,
        mut typed: TypedIn,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> TypedIn {
        let holds = |this: &Self, window: &Window, cx: &App| {
            this.messages_at(typed.at.panel) == Some(typed.at)
                && this
                    .in_composer(typed.at, window, cx)
                    .is_some_and(|(held, _)| held == typed.body)
        };
        if holds(self, window, cx)
            && let Some(composer) = self.composer_at(typed.at)
        {
            composer.update(cx, |state, cx| state.set_value("", window, cx));
            self.vim.refilled(composer.entity_id());
            typed.held = DraftText::default();
        }
        typed
    }

    /// Puts `answer` where the command `typed` stands, with the caret behind
    /// it, or in an empty composer where an action ran the command. `false`
    /// where the composer holds a draft of its own.
    pub(super) fn put_answer(
        &mut self,
        typed: &TypedIn,
        answer: String,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        let free = typed.held == typed.body || typed.held.text.is_empty();
        let Some(composer) = self.composer_at(typed.at).filter(|_| free) else {
            return false;
        };
        composer.update(cx, |state, cx| {
            let all = 0..state.value().len();
            state.set_selected_range(all, cx);
            state.replace(answer, window, cx);
        });
        self.keep_used(typed.at.panel.raw(), cx);
        self.data_revision += 1;
        cx.notify();
        true
    }

    /// A command's question in `panel` is about to close: the composer it
    /// was typed in gets the keys, if the question had them. Whatever else
    /// has them keeps them, such as the palette or another panel.
    pub(super) fn keys_to_composer(
        &mut self,
        panel: u64,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if !self.holds_focus(panel, window, cx) {
            return;
        }
        let focused = self.layout.focused_panel();
        if focused.raw() == panel
            && let Some(at) = self.messages_at(focused)
        {
            self.focus_composer_at(at, window, cx);
        }
    }
}
