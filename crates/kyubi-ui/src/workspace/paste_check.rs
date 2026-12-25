// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The question before text copied as one account is pasted as another
//! (D351,
//! [accounts-and-crypto.md, Never sending from the wrong account](../../../../docs/accounts-and-crypto.md#never-sending-from-the-wrong-account)).
//!
//! A timeline and a thread panel see the text fields' own `Copy`, `Cut` and
//! `Paste` before the field does, whichever field in the panel has the
//! focus: the composer, a caption, a poll's question. A copy is noted as the
//! panel's account's ([`crate::paste_check`]). A paste the core asks about
//! stops there, and the panel asks, naming both accounts: `paste::Confirm`
//! (`enter`) gives the field its focus back and pastes again, which the note
//! now allows, and `paste::Cancel` (`escape`) gives the focus back alone.
//! The question holds no text, and a yes counts only while the clipboard
//! still holds the copy it was about.
//!
//! One question waits a window, in the panel the paste was made in: another
//! paste that asks takes its place.

use gpui::{AnyElement, App, Context, FocusHandle, Window};
use gpui_base::input;
use kyubi_core::layout::PanelId;
use kyubi_core::vim;
use kyubi_matrix::account::room_settings::LookupFor;

use super::questions::Answer;
use super::{PanelKind, Workspace};
use crate::accounts::{Reader, Text, paste};
use crate::paste_check::{self, Asked, Origin, PASTE_CHECK};

/// What the status line says when the clipboard changed under the question.
const CHANGED: &str = "Refused: the clipboard has changed since the question";

/// The paste that waits for the user.
struct Ask {
    /// The panel it was made in, and what the panel showed.
    panel: u64,
    kind: PanelKind,
    /// The copy it is of.
    asked: Asked,
    /// The field it was made in.
    field: Option<FocusHandle>,
    /// What puts the text, where Vim's keys do and not the field.
    command: Option<vim::Command>,
}

/// The window's one question.
#[derive(Default)]
pub(super) struct PasteUi(Option<Ask>);

/// The text on the clipboard, if it holds any.
pub(super) fn held(cx: &App) -> Option<String> {
    cx.read_from_clipboard().and_then(|item| item.text())
}

impl Workspace {
    /// Account `account` as a copy or a paste names it.
    pub(super) fn origin(&self, account: usize) -> Option<Origin> {
        self.accounts.get(account).map(|model| Origin {
            acct: model.acct,
            profile: model.profile.clone(),
        })
    }

    /// The focused panel's account, as [`Self::origin`] gives it: whom a
    /// copy made there is made as.
    pub(super) fn focused_origin(&self) -> Option<Origin> {
        self.panel_account(self.layout.focused_panel())
            .and_then(|account| self.origin(account))
    }

    /// A field of `panel` is about to copy or cut. The field writes the
    /// clipboard itself, so what it holds once the action is over is noted,
    /// unless nothing was selected and it holds what it did, or the window's
    /// text selection was copied instead, whose note says whose it is.
    pub(super) fn field_copies(&self, panel: PanelId, cx: &mut Context<'_, Self>) {
        let (before, noted) = (held(cx), paste_check::noted(cx));
        let from = self.panel_account(panel).and_then(|a| self.origin(a));
        // Runs once the field has handled the action.
        cx.defer(move |cx| {
            if paste_check::noted(cx) != noted {
                return;
            }
            if let Some(text) = held(cx).filter(|text| before.as_ref() != Some(text)) {
                paste_check::note(&text, from.as_ref(), cx);
            }
        });
    }

    /// A field of `panel` is about to paste: asks first where the core says
    /// so, and keeps the action from the field.
    pub(super) fn field_pastes(
        &mut self,
        panel: PanelId,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(text) = held(cx)
            && self.asks_paste(panel, &text, None, window, cx)
        {
            cx.stop_propagation();
        }
    }

    /// Asks before `text`, which the clipboard holds, is put in `panel`,
    /// where the core says so. Whether it asks. `command` is the one of
    /// Vim's keys that puts it, and none for a field's own paste.
    pub(super) fn asks_paste(
        &mut self,
        panel: PanelId,
        text: &str,
        command: Option<vim::Command>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        let kind = self.panel_kind(panel);
        let (account, room, target) = match kind {
            PanelKind::Timeline(account, room) => (account, room, LookupFor::Room),
            PanelKind::Thread(account, room, _) => (account, room, LookupFor::Thread),
            _ => return false,
        };
        let Some(into) = self.origin(account) else {
            return false;
        };
        let setting = self.features.room_value(account, room, target, PASTE_CHECK);
        let Some(asked) = paste_check::check(text, &into, setting, cx) else {
            return false;
        };
        self.pastes.0 = Some(Ask {
            panel: panel.raw(),
            kind,
            asked,
            field: window.focused(cx),
            command,
        });
        self.status = None;
        self.data_revision += 1;
        // The question takes the keys: focus leaves the field for the panel.
        self.sync_focus(window, cx);
        cx.notify();
        true
    }

    /// Whether `panel` asks about a paste.
    pub(super) fn paste_asking(&self, panel: PanelId) -> bool {
        self.pastes
            .0
            .as_ref()
            .is_some_and(|ask| ask.panel == panel.raw() && ask.kind == self.panel_kind(panel))
    }

    /// Drops a question whose panel is gone or shows something else.
    pub(super) fn keep_paste(&mut self, live: &[PanelId]) {
        if let Some(ask) = &self.pastes.0
            && !live
                .iter()
                .any(|p| p.raw() == ask.panel && self.panel_kind(*p) == ask.kind)
        {
            self.pastes.0 = None;
        }
    }

    /// The focused panel's question, taken from it.
    fn take_paste(&mut self, cx: &mut Context<'_, Self>) -> Option<Ask> {
        if !self.paste_asking(self.layout.focused_panel()) {
            return None;
        }
        self.data_revision += 1;
        cx.notify();
        self.pastes.0.take()
    }

    /// `paste::Confirm`: pastes in the field the question came from, and the
    /// core asks no more about this copy for this account.
    pub(super) fn paste_confirm(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(ask) = self.take_paste(cx) else {
            return;
        };
        let into = match ask.kind {
            PanelKind::Timeline(account, _) | PanelKind::Thread(account, ..) => {
                self.origin(account)
            }
            _ => None,
        };
        let allowed = held(cx)
            .zip(into)
            .is_some_and(|(text, into)| paste_check::allow(&text, ask.asked, &into, cx));
        if let Some(field) = &ask.field {
            window.focus(field, cx);
        }
        if allowed {
            match ask.command {
                Some(command) => self.vim_put(ask.panel, command, window, cx),
                None => window.dispatch_action(Box::new(input::Paste), cx),
            }
        } else {
            self.refuse(CHANGED, cx);
        }
    }

    /// `paste::Cancel`: pastes nothing.
    pub(super) fn paste_cancel(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if let Some(field) = self.take_paste(cx).and_then(|ask| ask.field) {
            window.focus(&field, cx);
        }
    }

    /// The question in `panel`, for `reader`: it names the account the paste
    /// goes out as and the one the text was copied as.
    pub(super) fn paste_question(&self, reader: Reader, panel: PanelId) -> Option<String> {
        let ask = self
            .pastes
            .0
            .as_ref()
            .filter(|_| self.paste_asking(panel))?;
        let into = self.accounts.get(self.panel_account(panel)?)?;
        let mut here = self.accounts.iter().filter(|m| !m.removed);
        let from = here.find(|m| ask.asked.is_from(m.acct));
        let from = from.map_or("an account that is not in this window", |m| m.name(reader));
        Some(format!(
            "Paste as {}? This text was copied as {from}.",
            into.name(reader)
        ))
    }

    /// Draws `panel`'s question, `view` naming the panel's kind in the
    /// accessibility IDs.
    pub(super) fn render_paste_ask(&self, view: &str, panel: PanelId) -> Option<AnyElement> {
        let p = panel.raw();
        let ask = self.pastes.0.as_ref()?;
        let text = Text {
            label: self.paste_question(Reader::Tree, panel)?,
            drawn: self.paste_question(Reader::Eye, panel)?,
        };
        let ids: Vec<&str> = self
            .accounts
            .iter()
            .enumerate()
            .filter(|(a, m)| Some(*a) == self.panel_account(panel) || ask.asked.is_from(m.acct))
            .filter_map(|(_, m)| m.drawn_id())
            .collect();
        let answers = vec![
            Answer::strong("confirm", "Paste".to_owned(), paste::Confirm),
            Answer::cancel(paste::Cancel),
        ];
        let id = format!("kyubi.panel.{view}.{p}.paste");
        Some(self.ask(p, &id, text, answers, &ids))
    }
}

#[cfg(test)]
impl PasteUi {
    /// The panel that asks, for the workspace walk's check that it is live.
    pub(super) fn panel_keys(&self) -> Vec<(&'static str, Vec<u64>)> {
        vec![("PasteUi", self.0.iter().map(|ask| ask.panel).collect())]
    }
}
