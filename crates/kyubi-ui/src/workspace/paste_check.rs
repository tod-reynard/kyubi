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

use gpui::{
    AnyElement, App, Context, FocusHandle, InteractiveElement as _, IntoElement as _,
    ParentElement as _, Role, SharedString, StatefulInteractiveElement as _, Styled as _, Window,
    div,
};
use gpui_base::input;
use kyubi_core::layout::PanelId;
use kyubi_matrix::account::room_settings::LookupFor;

use super::key_tip::Words;
use super::navigator_view::id_wrap;
use super::timeline_view::click_all;
use super::{PanelKind, Workspace};
use crate::a11y::Pressable as _;
use crate::accounts::{Reader, paste};
use crate::paste_check::{self, Asked, Origin, PASTE_CHECK};
use crate::theme::{RADIUS_CONTROL, scaled};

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

/// The window's one question.
#[derive(Default)]
pub(super) struct PasteUi(Option<Ask>);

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
        self.pastes.0 = Some(Ask {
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
        let said = self.paste_question(Reader::Tree, panel)?;
        let drawn = self.paste_question(Reader::Eye, panel)?;
        let ids: Vec<&str> = self
            .accounts
            .iter()
            .enumerate()
            .filter(|(a, m)| Some(*a) == self.panel_account(panel) || ask.asked.is_from(m.acct))
            .filter_map(|(_, m)| m.drawn_id())
            .collect();
        let t = &self.tokens;
        let button = |name: &str, label: &'static str, action: Box<dyn gpui::Action>| {
            div()
                .id(SharedString::from(format!("paste-{name}-{p}")))
                .role(Role::Button)
                .aria_label(label)
                .tooltip(self.key_tip(Words::OnButton(label.into()), Some(p), action.boxed_clone()))
                .pressable(
                    format!("kyubi.panel.{view}.{p}.paste.{name}"),
                    click_all(p, vec![action]),
                )
                .debug_selector(|| format!("paste-{name}-{p}"))
                .cursor_pointer()
                .px(scaled(10.))
                .py(scaled(4.))
                .rounded(RADIUS_CONTROL)
                .border_1()
                .border_color(t.border)
                .hover(|d| d.bg(t.hover))
                .child(label)
        };
        Some(
            div()
                .id(SharedString::from(format!("paste-ask-{p}")))
                .role(Role::AlertDialog)
                .aria_label(said)
                .accessibility_id(format!("kyubi.panel.{view}.{p}.paste"))
                .debug_selector(|| format!("paste-ask-{p}"))
                .my(scaled(5.))
                .px(scaled(11.))
                .py(scaled(8.))
                .rounded(RADIUS_CONTROL)
                .border_1()
                .border_color(t.border)
                .bg(t.overlay)
                .flex()
                .flex_col()
                .gap(scaled(8.))
                .child(id_wrap(&drawn, &ids, &format!("paste-ask-{p}-text")))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap(scaled(8.))
                        .text_size(scaled(12.))
                        .child(button("confirm", "Paste", Box::new(paste::Confirm)))
                        .child(button("cancel", "Cancel", Box::new(paste::Cancel))),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
impl PasteUi {
    /// The panel that asks, for the workspace walk's check that it is live.
    pub(super) fn panel_keys(&self) -> Vec<(&'static str, Vec<u64>)> {
        vec![("PasteUi", self.0.iter().map(|ask| ask.panel).collect())]
    }
}
