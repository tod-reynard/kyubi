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
}

/// The window's one question, and whether its fields take the copies.
#[derive(Default)]
pub(super) struct PasteUi {
    ask: Option<Ask>,
    /// Whether the last `Copy` came to the workspace, which it does only
    /// where no field had something selected.
    untaken: bool,
}

/// The text on the clipboard, if it holds any.
fn held(cx: &App) -> Option<String> {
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
    /// also where it held the same text before: it is a new copy. Not so
    /// where nothing was selected and the field passed the action on
    /// ([`Self::copy_untaken`]), or where the window's text selection was
    /// copied instead, whose note says whose it is.
    pub(super) fn field_copies(&mut self, panel: PanelId, cx: &mut Context<'_, Self>) {
        self.pastes.untaken = false;
        let noted = paste_check::noted(cx);
        let workspace = cx.weak_entity();
        let from = self.panel_account(panel).and_then(|a| self.origin(a));
        // Runs once the field has handled the action.
        cx.defer(move |cx| {
            let untaken = workspace.read_with(cx, |ws, _| ws.pastes.untaken);
            if paste_check::noted(cx) != noted || untaken.unwrap_or(true) {
                return;
            }
            if let Some(text) = held(cx) {
                paste_check::note(&text, from.as_ref(), cx);
            }
        });
    }

    /// A `Copy` reached the workspace, so no field took it.
    pub(super) fn copy_untaken(&mut self) {
        self.pastes.untaken = true;
    }

    /// A field of `panel` is about to paste: asks first where the core says
    /// so, and keeps the action from the field.
    pub(super) fn field_pastes(
        &mut self,
        panel: PanelId,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let kind = self.panel_kind(panel);
        let (account, room, target) = match kind {
            PanelKind::Timeline(account, room) => (account, room, LookupFor::Room),
            PanelKind::Thread(account, room, _) => (account, room, LookupFor::Thread),
            _ => return,
        };
        let (Some(text), Some(into)) = (held(cx), self.origin(account)) else {
            return;
        };
        let setting = self.features.room_value(account, room, target, PASTE_CHECK);
        let Some(asked) = paste_check::check(&text, &into, setting, cx) else {
            return;
        };
        cx.stop_propagation();
        self.pastes.ask = Some(Ask {
            panel: panel.raw(),
            kind,
            asked,
            field: window.focused(cx),
        });
        self.status = None;
        self.data_revision += 1;
        // The question takes the keys: focus leaves the field for the panel.
        self.sync_focus(window, cx);
        cx.notify();
    }

    /// Whether `panel` asks about a paste.
    pub(super) fn paste_asking(&self, panel: PanelId) -> bool {
        self.pastes
            .ask
            .as_ref()
            .is_some_and(|ask| ask.panel == panel.raw() && ask.kind == self.panel_kind(panel))
    }

    /// Drops a question whose panel is gone or shows something else.
    pub(super) fn keep_paste(&mut self, live: &[PanelId]) {
        if let Some(ask) = &self.pastes.ask
            && !live
                .iter()
                .any(|p| p.raw() == ask.panel && self.panel_kind(*p) == ask.kind)
        {
            self.pastes.ask = None;
        }
    }

    /// The focused panel's question, taken from it.
    fn take_paste(&mut self, cx: &mut Context<'_, Self>) -> Option<Ask> {
        if !self.paste_asking(self.layout.focused_panel()) {
            return None;
        }
        self.data_revision += 1;
        cx.notify();
        self.pastes.ask.take()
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
            window.dispatch_action(Box::new(input::Paste), cx);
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
            .ask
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
        let ask = self.pastes.ask.as_ref()?;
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
        vec![("PasteUi", self.ask.iter().map(|ask| ask.panel).collect())]
    }
}
