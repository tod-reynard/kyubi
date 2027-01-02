// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a panel says over its composer while its account does not get
//! through to the homeserver
//! ([D1110](../../../../docs/architecture.md#decision-records)): that the
//! account is offline or gets errors, and that a message was not taken yet.
//!
//! Without it a press of Enter in such a room could look like nothing at
//! all: the draft stays in the composer until the account takes it. A send
//! that failed has a bar of its own (`unsent.rs`), which stands in the place
//! of this one. Both notes come after a while only, so that a short break
//! moves nothing on the screen.

use std::collections::HashMap;
use std::time::Duration;

use gpui::{
    AnyElement, Context, InteractiveElement as _, IntoElement as _, ParentElement as _, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, Task, div,
};
use kyubi_core::account_state::AccountState;
use kyubi_matrix::account::drafts::DraftPlace;
use kyubi_matrix::storage::AcctId;

use super::Workspace;
use super::messages_at::MessagesAt;
use crate::theme::{OUTLINE, RADIUS_CONTROL, scaled};

/// How long an account is without its homeserver before its panels say so.
pub(super) const AWAY_SHOWS: Duration = Duration::from_secs(4);

/// How long a message sent waits to be taken before its panel says so.
pub(super) const SEND_SHOWS: Duration = Duration::from_secs(2);

/// A note that is drawn once its wait is over.
struct Note {
    due: bool,
    _wait: Task<()>,
}

/// What the window knows of accounts that do not get through.
#[derive(Default)]
pub(super) struct Outages {
    /// The accounts that are without their homeserver.
    away: HashMap<AcctId, Note>,
    /// The sends of drafts and stickers, by the account's index and the draft's place.
    sends: HashMap<(usize, DraftPlace), Note>,
}

/// What is said of an account in `state`; `None` for one that gets through,
/// and for one that does not try, whose state says why.
const fn away_words(state: AccountState) -> Option<&'static str> {
    match state {
        AccountState::Offline => Some(
            "The homeserver can't be reached. Kyubi keeps trying, and what you send goes out by \
             itself once it answers.",
        ),
        AccountState::Error => Some(
            "The homeserver answers with errors. Kyubi keeps trying, and what you send may go out \
             late.",
        ),
        _ => None,
    }
}

/// What is said of a message or a sticker that was not taken yet.
const NOT_TAKEN: &str = "Your message waits for the account, which is still busy with the \
                         homeserver. It goes out by itself after that.";

/// What the status bar says to another press of Enter meanwhile.
pub(super) const STILL_SENDING: &str = "The last message of this room is still being sent";

impl Workspace {
    /// The account at `index` is in `state` now.
    pub(super) fn hear_outage(
        &mut self,
        index: usize,
        state: AccountState,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(acct) = self.accounts.get(index).map(|a| a.acct) else {
            return;
        };
        if away_words(state).is_none() {
            self.outages.away.remove(&acct);
            return;
        }
        if self.outages.away.contains_key(&acct) {
            return;
        }
        let wait = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(AWAY_SHOWS).await;
            let _gone = this.update(cx, |this, cx| {
                if let Some(note) = this.outages.away.get_mut(&acct) {
                    note.due = true;
                    cx.notify();
                }
            });
        });
        let note = Note {
            due: false,
            _wait: wait,
        };
        self.outages.away.insert(acct, note);
    }

    /// The draft of `place`, or a sticker there, was handed to the account at `index`, which has
    /// not answered.
    pub(super) fn watch_send(
        &mut self,
        index: usize,
        place: DraftPlace,
        cx: &mut Context<'_, Self>,
    ) {
        let drafts = &self.drafts;
        self.outages
            .sends
            .retain(|(a, p), _| drafts.sending(*a, *p));
        let of = (index, place);
        let wait = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SEND_SHOWS).await;
            let _gone = this.update(cx, |this, cx| {
                if let Some(note) = this.outages.sends.get_mut(&of) {
                    note.due = true;
                    cx.notify();
                }
            });
        });
        let note = Note {
            due: false,
            _wait: wait,
        };
        self.outages.sends.insert(of, note);
    }

    /// What is said over the composer of `at`, if anything.
    fn outage_words(&self, at: MessagesAt) -> Option<&'static str> {
        let send = self.outages.sends.get(&(at.account, at.place()));
        if self.sending_at(at) && send.is_some_and(|note| note.due) {
            return Some(NOT_TAKEN);
        }
        let account = self.accounts.get(at.account)?;
        let note = self.outages.away.get(&account.acct)?;
        away_words(account.state).filter(|_| note.due)
    }

    /// The bar over panel `p`'s composer that says why nothing goes out: what
    /// failed to be sent, or else that the account does not get through, or
    /// else what takes long.
    pub(super) fn render_held(&self, p: u64) -> Option<AnyElement> {
        if self.failed_in(p) {
            return self.render_unsent(p);
        }
        self.render_outage(p).or_else(|| self.render_unsent(p))
    }

    /// The note of an account that does not get through, over a composer
    /// there is.
    fn render_outage(&self, p: u64) -> Option<AnyElement> {
        let panel = self.panel_numbered(p)?;
        let at = self.messages_at(panel)?;
        if self.reads_only(panel) {
            return None;
        }
        let text = self.outage_words(at)?;
        Some(
            div()
                .id(SharedString::from(format!("outage-{p}")))
                .role(Role::Status)
                .aria_label(text)
                .accessibility_id(format!("kyubi.panel.{}.{p}.outage", at.view()))
                .my(scaled(5.))
                .px(scaled(11.))
                .py(scaled(6.))
                .rounded(RADIUS_CONTROL)
                .border(OUTLINE)
                .border_color(self.tokens.warning)
                .text_size(scaled(12.))
                .child(text)
                .into_any_element(),
        )
    }
}
