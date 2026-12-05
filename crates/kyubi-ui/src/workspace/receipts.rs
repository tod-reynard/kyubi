// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Automatic read receipts and typing notices from the focused panel
//! ([D11, D61](../../../docs/architecture.md#decision-records);
//! [ui-and-keyboard.md, Focus rules](../../../docs/ui-and-keyboard.md#focus-rules)).
//!
//! After every change of focus, rows, window activation or draft the
//! workspace reports what the core's `FocusFacts` reads, as it is, and asks
//! `kyubi_core::send::receipt_permit`; the core holds the conjunctions
//! (SA-2). A permit goes to the actor of the account it names, which takes
//! it by value (`kyubi_matrix::account::receipts`). Only a timeline or a
//! thread panel has a context of one account and one room; every other
//! panel reports none, so it sends nothing. A preview never has focus
//! (ui-and-keyboard.md, Previews and unfocused panels), so the focused
//! panel is never one.
//!
//! What is reported:
//!
//! - `at_tail`: whether the panel draws its newest row. A timeline panel
//!   draws its newest rows and cannot scroll until the `ListState`
//!   timeline exists (TODO.md, the account actor's next steps), so it is
//!   always true today;
//! - `window_active`: GPUI's window activation;
//! - `composer_focused` and `draft_nonempty`: the focused panel's composer.
//!
//! A read receipt is asked once per (account, context, newest row): a new
//! row, a refocus or a reactivation asks again, and the SDK sends nothing
//! that would not move the receipt on. A typing notice is asked on each
//! change of the focused composer's draft while a permit is issued, and
//! ended as soon as none is.

use std::collections::HashMap;

use gpui::{Context, Entity, Focusable as _, Subscription, Window};
use gpui_base::input::{InputEvent, TextareaState};
use kyubi_core::layout::AcctRef;
use kyubi_core::send::{FocusFacts, PanelContext, ReceiptKind, ReceiptPermit, receipt_permit};
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::receipts::ReceiptCommand;
use kyubi_matrix::account::rows::{RoomKey, RowKey};

use super::{PanelKind, Workspace};

/// What the workspace keeps for automatic receipts.
#[derive(Default)]
pub(super) struct ReceiptsUi {
    /// A subscription to each composer's events, by `PanelId`.
    watched: HashMap<u64, Subscription>,
    /// The window's activation, observed once the window is drawn.
    activation: Option<Subscription>,
    /// The read receipt last asked: the account, the context and the
    /// newest row it was asked at.
    read: Option<(usize, PanelContext, Option<RowKey>)>,
    /// The panel whose draft changed since the last evaluation.
    typed: Option<u64>,
    /// The account and room whose typing notice is on.
    typing: Option<(usize, RoomKey)>,
}

/// The focused panel's part of the focus facts: its account (an index in
/// `Workspace::accounts`), its context, its composer and its newest row.
pub(super) struct Focused {
    pub(super) account: usize,
    pub(super) context: PanelContext,
    pub(super) composer: Option<Entity<TextareaState>>,
    pub(super) newest: Option<RowKey>,
}

/// The focus facts the core reads, put together from what the workspace
/// reports, combining nothing: a panel without a context reports none.
pub(super) fn facts(
    focused: Option<&Focused>,
    composer_focused: bool,
    draft_nonempty: bool,
    window_active: bool,
) -> FocusFacts {
    FocusFacts {
        panel: focused.map(|f| f.context),
        composer_focused,
        draft_nonempty,
        // A panel draws its newest rows and cannot scroll yet.
        at_tail: true,
        window_active,
    }
}

/// The account a permit names, as an index in `Workspace::accounts`.
fn account_of(permit: &ReceiptPermit) -> Option<usize> {
    usize::try_from(permit.account().raw()).ok()?.checked_sub(1)
}

impl Workspace {
    /// The focused panel's context, if it shows one room through one
    /// account: a timeline (the main timeline) or a thread panel.
    pub(super) fn focused_context(&self) -> Option<Focused> {
        let panel = self.layout.focused_panel();
        let (account, room, thread) = match self.panel_kind(panel) {
            PanelKind::Timeline(account, room) => (account, room, None),
            PanelKind::Thread(account, room, thread) => (account, room, Some(thread)),
            _ => return None,
        };
        let raw = u32::try_from(account.checked_add(1)?).ok()?;
        let context = PanelContext {
            account: AcctRef::new(raw),
            room: room.0,
            thread: thread.map(|t| t.0),
        };
        let (composer, newest) = match thread {
            None => (
                self.composers.get(&panel.raw()).cloned(),
                self.accounts
                    .get(account)
                    .and_then(|m| m.timelines.get(&room))
                    .and_then(|rows| rows.last())
                    .map(|row| row.key),
            ),
            Some(thread) => (
                self.thread_composer(panel),
                self.threads
                    .rows(account, room, thread)
                    .and_then(|rows| rows.last())
                    .map(|row| row.key),
            ),
        };
        Some(Focused {
            account,
            context,
            composer,
            newest,
        })
    }

    /// Asks the core for a read receipt and a typing notice for the
    /// focused panel, sends what it permits, and ends a typing notice it no
    /// longer permits. Runs after every frame's reconcile.
    pub(super) fn update_receipts(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.watch_composers(window, cx);
        let focused = self.focused_context();
        let (composer_focused, draft_nonempty) = focused
            .as_ref()
            .and_then(|f| f.composer.as_ref())
            .map_or((false, false), |composer| {
                let focused = composer
                    .read(cx)
                    .focus_handle(cx)
                    .contains_focused(window, cx);
                (focused, !composer.read(cx).value().is_empty())
            });
        let facts = facts(
            focused.as_ref(),
            composer_focused,
            draft_nonempty,
            window.is_window_active(),
        );
        self.update_read(focused.as_ref(), facts);
        self.update_typing(focused.as_ref(), facts);
    }

    fn update_read(&mut self, focused: Option<&Focused>, facts: FocusFacts) {
        let permitted = focused
            .and_then(|f| receipt_permit(facts, f.context, ReceiptKind::Read).map(|p| (f, p)));
        let Some((focused, permit)) = permitted else {
            self.receipts.read = None;
            return;
        };
        let asked = (focused.account, focused.context, focused.newest);
        if self.receipts.read == Some(asked) {
            return;
        }
        if self.send_permit(permit) {
            self.receipts.read = Some(asked);
        }
    }

    fn update_typing(&mut self, focused: Option<&Focused>, facts: FocusFacts) {
        let typed = self.receipts.typed.take();
        let permitted = focused
            .and_then(|f| receipt_permit(facts, f.context, ReceiptKind::Typing).map(|p| (f, p)));
        let here = permitted
            .as_ref()
            .map(|(f, _)| (f.account, RoomKey(f.context.room)));
        // A notice on elsewhere ends first: focus moved, or the permit is
        // no longer issued.
        if let Some(on) = self.receipts.typing
            && Some(on) != here
        {
            self.stop_typing(on.0);
        }
        let Some((focused, permit)) = permitted else {
            return;
        };
        if typed == Some(self.layout.focused_panel().raw()) && self.send_permit(permit) {
            self.receipts.typing = Some((focused.account, RoomKey(focused.context.room)));
        }
    }

    /// Hands a permit to the actor of the account it names. Says whether
    /// the actor took it.
    fn send_permit(&self, permit: ReceiptPermit) -> bool {
        let Some(model) = account_of(&permit).and_then(|a| self.accounts.get(a)) else {
            return false;
        };
        model
            .handle
            .command(Command::Receipts(ReceiptCommand::Permitted(permit)))
            .is_ok()
    }

    /// Tells `account`'s actor to end the typing notice it started.
    fn stop_typing(&mut self, account: usize) {
        self.receipts.typing = None;
        if let Some(model) = self.accounts.get(account) {
            let _sent = model
                .handle
                .command(Command::Receipts(ReceiptCommand::StopTyping));
        }
    }

    /// Follows every composer's draft and focus, and the window's
    /// activation, so a change runs [`Self::update_receipts`] again.
    fn watch_composers(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.receipts.activation.is_none() {
            self.receipts.activation =
                Some(cx.observe_window_activation(window, |_, _, cx| cx.notify()));
        }
        let live: Vec<u64> = self
            .layout
            .panels()
            .iter()
            .map(kyubi_core::layout::PanelId::raw)
            .collect();
        self.receipts.watched.retain(|raw, _| live.contains(raw));
        for panel in self.layout.panels() {
            let raw = panel.raw();
            if self.receipts.watched.contains_key(&raw) {
                continue;
            }
            let composer = match self.panel_kind(panel) {
                PanelKind::Timeline(..) => self.composers.get(&raw).cloned(),
                PanelKind::Thread(..) => self.thread_composer(panel),
                _ => None,
            };
            if let Some(composer) = composer {
                let watch = cx.subscribe_in(
                    &composer,
                    window,
                    move |this: &mut Self, _, event: &InputEvent, _, cx| {
                        if matches!(event, InputEvent::Change) {
                            this.receipts.typed = Some(raw);
                        }
                        cx.notify();
                    },
                );
                self.receipts.watched.insert(raw, watch);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn context(account: u32, room: u64, thread: Option<u64>) -> PanelContext {
        PanelContext {
            account: AcctRef::new(account),
            room,
            thread,
        }
    }

    fn focused(context: PanelContext) -> Focused {
        Focused {
            account: 0,
            context,
            composer: None,
            newest: None,
        }
    }

    /// The focus scenarios of ui-and-keyboard.md's focus rules, through the
    /// facts the workspace reports: a focused timeline at its tail in an
    /// active window gets a read permit for its own context alone; an
    /// unfocused panel of the same room through another account, a panel
    /// without a context (a navigator, a settings editor), an inactive
    /// window, and a thread panel's room timeline get none. A typing permit
    /// needs the composer focused with a draft.
    #[test]
    fn only_the_focused_panel_gets_a_permit() {
        let timeline = context(1, 10, None);
        let other_account = context(2, 10, None);
        let shown = focused(timeline);
        let active = facts(Some(&shown), false, false, true);
        assert!(receipt_permit(active, timeline, ReceiptKind::Read).is_some());
        assert!(receipt_permit(active, other_account, ReceiptKind::Read).is_none());
        assert!(receipt_permit(active, timeline, ReceiptKind::Typing).is_none());

        let navigator = facts(None, false, false, true);
        assert!(receipt_permit(navigator, timeline, ReceiptKind::Read).is_none());

        let inactive = facts(Some(&shown), true, true, false);
        assert!(receipt_permit(inactive, timeline, ReceiptKind::Read).is_none());
        assert!(receipt_permit(inactive, timeline, ReceiptKind::Typing).is_some());

        let thread = context(1, 10, Some(3));
        let in_thread = facts(Some(&focused(thread)), true, false, true);
        assert!(receipt_permit(in_thread, timeline, ReceiptKind::Read).is_none());
        let permit = receipt_permit(in_thread, thread, ReceiptKind::Read).expect("a permit");
        assert_eq!(permit.thread(), Some(3));
        assert_eq!(account_of(&permit), Some(0));
        assert!(receipt_permit(in_thread, thread, ReceiptKind::Typing).is_none());
    }
}
