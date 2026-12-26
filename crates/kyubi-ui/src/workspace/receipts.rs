// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Automatic read receipts and typing notices from the focused panel
//! ([D11, D61](../../../docs/architecture.md#decision-records);
//! [ui-and-keyboard.md, Focus rules](../../../docs/ui-and-keyboard.md#focus-rules)).
//!
//! After every change of focus, rows, window activation or draft the
//! workspace reports what the core's `FocusFacts` reads, as it is, with the
//! focused panel's newest row and whether its draft changed, and asks the
//! core's `ReceiptWatch::step` (`kyubi_core::send`, SA-13 and SA-14). The
//! core issues the permits (`receipt_permit`, SA-2), remembers what it
//! handed out, and says what to do: hand a read permit or a typing permit
//! to the actor of the account it names, which takes it by value
//! (`kyubi_matrix::account::receipts`), or tell an account's actor to end
//! its typing notice. Each names the account by its `acct-id` too, read from
//! the account's own handle, and the actor takes only what names itself
//! (SA-16, SA-17). This file decides nothing (D15). Only a timeline or a
//! thread panel has a context of one account and one room; every other
//! panel reports none, so it sends nothing. A preview without focus is
//! never asked about, as no unfocused panel is; one with focus is a panel
//! like any other (D99).
//!
//! What is reported:
//!
//! - `at_tail`: whether the panel draws its newest row. A timeline panel
//!   takes it from its reader (`reading.rs`, D520), which holds it back until
//!   the room has found its first unread message and then reads its list
//!   (`timeline_list.rs`), and a thread panel from its own list
//!   (`threads.rs`): the list follows its tail or is scrolled to its end;
//! - `window_active`: GPUI's window activation;
//! - `covered`: whether something lies over the messages, or asks the user
//!   something first ([`Workspace::messages_covered`]);
//! - `composer_focused` and `draft_nonempty`: the focused panel's composer.
//!
//! So a read receipt is asked once per (account, context, newest row): a
//! new row, a refocus or a reactivation asks again, and the SDK sends
//! nothing that would not move the receipt on. A typing notice is asked on
//! each change of the focused composer's draft while a permit is issued,
//! and ended as soon as none is. When an actor does not take a permit,
//! because it is gone, the watch is told, and the next step asks again.

use std::collections::HashMap;

use gpui::{App, Context, Entity, Focusable as _, Subscription, Window};
use gpui_base::input::{InputEvent, TextareaState};
use kyubi_core::key_pool::AcctId;
use kyubi_core::layout::AcctRef;
use kyubi_core::send::{FocusFacts, PanelContext, ReceiptPermit, ReceiptWatch, TypingStop};
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::receipts::ReceiptCommand;
use kyubi_matrix::account::rows::{RoomKey, RowKey};

use super::{PanelKind, Workspace};

/// What the workspace keeps for automatic receipts.
pub(super) struct ReceiptsUi {
    /// A subscription to each composer's events, by `PanelId`.
    watched: HashMap<u64, Subscription>,
    /// The window's activation, observed once the window is drawn.
    activation: Option<Subscription>,
    /// The core's record of the read receipt handed out last and of the
    /// typing notice that is on.
    watch: ReceiptWatch,
    /// The panel whose draft changed since the last evaluation.
    typed: Option<u64>,
    /// The (account, room)s that send no automatic receipt now, once for
    /// each reason: the user is on the way to a message further back (D435).
    held: Vec<(usize, RoomKey)>,
}

impl ReceiptsUi {
    /// Forgets every composer subscription and the panel last typed in,
    /// for a newly loaded workspace whose panel numbers mean other panels
    /// (`layouts.rs`).
    pub(super) fn forget_panels(&mut self) {
        self.watched.clear();
        self.typed = None;
    }
}

impl Default for ReceiptsUi {
    fn default() -> Self {
        Self {
            watched: HashMap::new(),
            activation: None,
            watch: ReceiptWatch::idle(),
            typed: None,
            held: Vec::new(),
        }
    }
}

/// The focused panel's part of the focus facts: its context, its composer
/// and its newest row.
pub(super) struct Focused {
    pub(super) context: PanelContext,
    pub(super) composer: Option<Entity<TextareaState>>,
    pub(super) newest: Option<RowKey>,
    /// Whether the panel draws its newest row.
    pub(super) at_tail: bool,
}

/// The focus facts the core reads, put together from what the workspace
/// reports, combining nothing: a panel without a context reports none.
/// Nothing lies over the panels, unless the caller says so.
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
        at_tail: focused.is_some_and(|f| f.at_tail),
        window_active,
        covered: false,
    }
}

/// An account of the layout as an index in `Workspace::accounts`.
fn index_of(account: AcctRef) -> Option<usize> {
    usize::try_from(account.raw()).ok()?.checked_sub(1)
}

/// The account a permit names, as an index in `Workspace::accounts`.
fn account_of(permit: &ReceiptPermit) -> Option<usize> {
    index_of(permit.account())
}

impl Workspace {
    /// Sends no automatic read receipt in (`account`, `room`) until each
    /// hold is released.
    pub(super) fn hold_receipt(&mut self, account: usize, room: RoomKey) {
        self.receipts.held.push((account, room));
    }

    /// Releases one hold. The next frame asks the core again.
    pub(super) fn release_receipt(&mut self, account: usize, room: RoomKey) {
        let mut held = self.receipts.held.iter();
        if let Some(at) = held.position(|held| *held == (account, room)) {
            self.receipts.held.swap_remove(at);
        }
    }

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
        let acct = self.accounts.get(account)?.handle.acct();
        let context = PanelContext {
            account: AcctRef::new(raw),
            acct: AcctId::new(acct.as_u128()),
            room: room.0,
            thread: thread.map(|t| t.0),
        };
        let (composer, newest, at_tail) = match thread {
            None => (
                self.composers.get(&panel.raw()).cloned(),
                self.accounts
                    .get(account)
                    .and_then(|m| m.timelines.get(&room))
                    .and_then(|rows| rows.last())
                    .map(|row| row.key),
                self.shows_newest(panel.raw()),
            ),
            Some(thread) => (
                self.thread_composer(panel),
                self.threads
                    .rows(account, room, thread)
                    .and_then(|rows| rows.last())
                    .map(|row| row.key),
                self.threads.at_tail(panel.raw()),
            ),
        };
        Some(Focused {
            context,
            composer,
            newest,
            // The newest row is no news while the user is on the way to
            // another.
            at_tail: at_tail && !self.receipts.held.contains(&(account, room)),
        })
    }

    /// Asks the core what to do about a read receipt and a typing notice
    /// for the focused panel, and does it: hands over the permits it
    /// issues, and ends a typing notice it no longer permits. Runs after
    /// every frame's reconcile.
    pub(super) fn update_receipts(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.watch_composers(window, cx);
        // Before the receipt goes out, which moves on.
        self.follow_readers(window.is_window_active(), cx);
        // A room the account is out of takes neither (D438).
        let focused = self
            .focused_context()
            .filter(|_| !self.is_out_of(self.layout.focused_panel()));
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
        let facts = FocusFacts {
            covered: self.messages_covered(cx),
            ..facts(
                focused.as_ref(),
                composer_focused,
                draft_nonempty,
                window.is_window_active(),
            )
        };
        let draft_changed = self.receipts.typed.take() == Some(self.layout.focused_panel().raw());
        let newest = focused.as_ref().and_then(|f| f.newest).map(|key| key.0);
        // Which permits go out, and which typing notice ends first, is the
        // core's (SA-13, SA-14).
        let asks = self.receipts.watch.step(facts, newest, draft_changed);
        if let Some(permit) = asks.read
            && !self.send_permit(permit)
        {
            self.receipts.watch.read_not_taken();
        }
        if let Some(stop) = asks.stop_typing {
            self.stop_typing(stop);
        }
        if let Some(permit) = asks.typing
            && !self.send_permit(permit)
        {
            self.receipts.watch.typing_not_taken();
        }
    }

    /// Whether something keeps the focused panel's messages from being read:
    /// the window's profile switcher, whatever over the panels or in the
    /// panel has the keys, a question under the messages, the panel's own
    /// list where it is drawn over them, or the hints of a key sequence.
    pub(super) fn messages_covered(&self, cx: &App) -> bool {
        let panel = self.layout.focused_panel().raw();
        self.covered
            || self.holds_the_keys()
            || self.asks_below_messages(panel)
            || self.sidebar_covers(panel)
            || self.which_key.read(cx).shown()
    }

    /// Reports that no panel has the focus, as when another workspace takes
    /// the window: a typing notice that is on ends, and the row in view is
    /// asked about again when the workspace comes back.
    pub(super) fn end_presence(&mut self) {
        self.receipts.typed = None;
        self.readers.end_reading();
        let asks = self
            .receipts
            .watch
            .step(facts(None, false, false, false), None, false);
        if let Some(account) = asks.stop_typing {
            self.stop_typing(account);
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

    /// Hands the end of a typing notice to the actor of the account it
    /// names.
    fn stop_typing(&self, stop: TypingStop) {
        if let Some(model) = index_of(stop.account()).and_then(|a| self.accounts.get(a)) {
            let _sent = model
                .handle
                .command(Command::Receipts(ReceiptCommand::StopTyping(stop)));
        }
    }

    /// Follows every composer's draft and focus, and the window's
    /// activation, so a change runs [`Self::update_receipts`] again.
    fn watch_composers(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.receipts.activation.is_none() {
            self.receipts.activation = Some(cx.observe_window_activation(window, |this, _, cx| {
                // A key let go in another window is not heard here.
                this.held_keys.borrow_mut().forget();
                cx.notify();
            }));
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
                    move |this: &mut Self, composer, event: &InputEvent, _, cx| {
                        if matches!(event, InputEvent::Change) {
                            this.receipts.typed = Some(raw);
                            // A draft in a preview keeps it (D99).
                            if !composer.read(cx).value().is_empty() {
                                this.keep_preview(raw, cx);
                            }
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
impl ReceiptsUi {
    /// The panels this keeps state for, by what it keeps, for the
    /// workspace walk's check that each names a live panel.
    pub(super) fn panel_keys(&self) -> Vec<(&'static str, Vec<u64>)> {
        vec![("ReceiptsUi.watched", self.watched.keys().copied().collect())]
    }
}

#[cfg(test)]
mod tests {
    use kyubi_core::send::{ReceiptKind, receipt_check, receipt_permit};

    use super::*;

    fn context(account: u32, room: u64, thread: Option<u64>) -> PanelContext {
        PanelContext {
            account: AcctRef::new(account),
            acct: AcctId::new(u128::from(account) + 0xa0),
            room,
            thread,
        }
    }

    fn focused(context: PanelContext) -> Focused {
        Focused {
            context,
            composer: None,
            newest: None,
            at_tail: true,
        }
    }

    /// The account whose typing notice `stop` ends, by its index.
    fn ended(stop: Option<TypingStop>) -> Option<usize> {
        stop.and_then(|stop| index_of(stop.account()))
    }

    fn typing(context: PanelContext, draft: bool, active: bool) -> FocusFacts {
        facts(Some(&focused(context)), draft, draft, active)
    }

    /// The watch through the facts the workspace reports: a read permit
    /// once for a context and its newest row, again after a new row, a
    /// refocus or a reactivation, and again when the actor did not take it.
    #[test]
    fn a_read_receipt_is_asked_once_for_a_row() {
        let timeline = context(1, 10, None);
        let other = context(2, 10, None);
        let active = typing(timeline, false, true);
        let mut watch = ReceiptWatch::idle();
        let first = watch.step(active, Some(7), false);
        assert_eq!(first.read.as_ref().map(account_of), Some(Some(0)));
        assert!(watch.step(active, Some(7), false).read.is_none());
        assert!(watch.step(active, Some(8), false).read.is_some());
        assert!(watch.step(active, Some(8), false).read.is_none());
        // The window loses and regains activation.
        assert!(
            watch
                .step(typing(timeline, false, false), Some(8), false)
                .read
                .is_none()
        );
        assert!(watch.step(active, Some(8), false).read.is_some());
        // Focus moves to the same room through another account, and back.
        let moved = watch.step(typing(other, false, true), Some(8), false);
        assert_eq!(moved.read.as_ref().map(account_of), Some(Some(1)));
        assert!(watch.step(active, Some(8), false).read.is_some());
        // A panel without a context, and an actor that did not take it.
        assert!(
            watch
                .step(facts(None, false, false, true), None, false)
                .read
                .is_none()
        );
        assert!(watch.step(active, Some(8), false).read.is_some());
        watch.read_not_taken();
        assert!(watch.step(active, Some(8), false).read.is_some());
    }

    /// A typing permit goes out on a change of the focused draft only, and
    /// the notice that is on is ended as soon as no typing permit is issued
    /// for its account and room: the draft is emptied, focus moves, or the
    /// panel changes to another room.
    #[test]
    fn a_typing_notice_ends_when_its_permit_does() {
        let timeline = context(1, 10, None);
        let elsewhere = context(2, 11, None);
        let mut watch = ReceiptWatch::idle();
        let unchanged = watch.step(typing(timeline, true, true), Some(1), false);
        assert!(unchanged.typing.is_none() && unchanged.stop_typing.is_none());
        let typed = watch.step(typing(timeline, true, true), Some(1), true);
        assert_eq!(typed.typing.as_ref().map(account_of), Some(Some(0)));
        assert!(typed.stop_typing.is_none());
        // Typing on: the notice stays, and another change asks again.
        let more = watch.step(typing(timeline, true, true), Some(1), true);
        assert!(more.typing.is_some() && more.stop_typing.is_none());
        // The draft is emptied: no permit, so the notice ends, once.
        let emptied = watch.step(typing(timeline, false, true), Some(1), true);
        assert!(emptied.typing.is_none());
        assert_eq!(ended(emptied.stop_typing), Some(0));
        assert!(
            watch
                .step(typing(timeline, false, true), Some(1), false)
                .stop_typing
                .is_none()
        );
        // Typing again, then focus moves to another account's room, where
        // a draft waits: the first notice ends, and none starts unchanged.
        assert!(
            watch
                .step(typing(timeline, true, true), Some(1), true)
                .typing
                .is_some()
        );
        let moved = watch.step(typing(elsewhere, true, true), Some(1), false);
        assert_eq!(ended(moved.stop_typing), Some(0));
        assert!(moved.typing.is_none());
        let there = watch.step(typing(elsewhere, true, true), Some(1), true);
        assert_eq!(there.typing.as_ref().map(account_of), Some(Some(1)));
        assert!(there.stop_typing.is_none());
        // An actor that did not take the permit has no notice to end.
        watch.typing_not_taken();
        assert!(
            watch
                .step(typing(timeline, true, true), Some(1), false)
                .stop_typing
                .is_none()
        );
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

        // Scrolled away from its newest row, the panel gets no read
        // permit; typing is not tied to the tail.
        let scrolled = Focused {
            at_tail: false,
            ..focused(timeline)
        };
        let up = facts(Some(&scrolled), true, true, true);
        assert!(receipt_permit(up, timeline, ReceiptKind::Read).is_none());
        assert!(receipt_permit(up, timeline, ReceiptKind::Typing).is_some());

        let navigator = facts(None, false, false, true);
        assert!(receipt_permit(navigator, timeline, ReceiptKind::Read).is_none());

        let inactive = facts(Some(&shown), true, true, false);
        assert!(receipt_permit(inactive, timeline, ReceiptKind::Read).is_none());
        assert!(receipt_permit(inactive, timeline, ReceiptKind::Typing).is_some());

        let thread = context(1, 10, Some(3));
        let in_thread = facts(Some(&focused(thread)), true, false, true);
        assert!(receipt_permit(in_thread, timeline, ReceiptKind::Read).is_none());
        let permit = receipt_permit(in_thread, thread, ReceiptKind::Read).expect("a permit");
        assert_eq!(account_of(&permit), Some(0));
        let own = receipt_check(permit, thread.acct).expect("its own account");
        assert_eq!(own.thread(), Some(3));
        assert!(receipt_permit(in_thread, thread, ReceiptKind::Typing).is_none());
    }
}
