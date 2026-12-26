// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The tag "Bot" beside the name of a bot (D922,
//! [features-and-mscs.md, Marks of bots](../../../../docs/features-and-mscs.md#marks-of-bots)).
//!
//! No released version of the specification says which accounts are bots, so
//! Kyubi goes by what it has: who describes commands in a room, and who wrote
//! a message with buttons there. Nothing is asked of the homeserver for it,
//! and nothing is kept after Kyubi quits.

use std::collections::{HashMap, HashSet};

use eyeball_im::VectorDiff;
use gpui::prelude::*;
use gpui::{Div, SharedString, Stateful, div};
use kyubi_matrix::account::actor::AccountEvent;
use kyubi_matrix::account::buttons::Buttons;
use kyubi_matrix::account::rows::{RoomKey, TimelineRow, UserKey};
use kyubi_matrix::account::threads::ThreadEvent;

use super::Workspace;
use super::announcer::carried;
use super::navigator_view::id_tip;
use crate::theme::{RADIUS_CONTROL, Tokens, scaled};

/// Why somebody has the tag.
const WHY: &str = "Taken for a bot: offers commands or buttons in this room";

/// Who wrote messages with buttons, by the account's index and the room.
#[derive(Default)]
pub(super) struct Writers(HashMap<(usize, RoomKey), HashSet<UserKey>>);

impl Writers {
    /// Forgets what a removed account was told.
    pub(super) fn forget_account(&mut self, account: usize) {
        self.0.retain(|(of, _), _| *of != account);
    }

    /// Notes who wrote the messages with buttons that `diffs` brings.
    fn note(&mut self, place: (usize, RoomKey), diffs: &[VectorDiff<TimelineRow>]) {
        for row in diffs.iter().flat_map(carried) {
            let source = row.source.as_deref();
            // Whom a button is for makes no difference here.
            if let Some(writer) = row.sender
                && source.is_some_and(|source| Buttons::of(source, "").is_some())
            {
                self.0.entry(place).or_default().insert(writer);
            }
        }
    }
}

/// The tag itself.
pub(super) fn tag(t: &Tokens) -> Div {
    div()
        .flex_none()
        .px(scaled(5.))
        .rounded(RADIUS_CONTROL)
        .border_1()
        .border_color(t.border)
        .text_size(scaled(10.))
        .text_color(t.text_muted)
        .child("Bot")
}

/// The tag with its reason in a tooltip. Its row's label says it too.
pub(super) fn told(t: &Tokens, id: String) -> Stateful<Div> {
    tag(t)
        .debug_selector(|| id.clone())
        .id(SharedString::from(id))
        .tooltip(id_tip(WHY, &[]))
}

impl Workspace {
    /// Notes the bots that `event` shows, before the event is applied.
    pub(super) fn note_bots(&mut self, account: usize, event: &AccountEvent) {
        let (room, diffs) = match event {
            AccountEvent::Timeline { room, diffs, .. }
            | AccountEvent::Threads(ThreadEvent::Timeline { room, diffs, .. }) => (room, diffs),
            _ => return,
        };
        self.bots.writers.note((account, *room), diffs);
    }

    /// Whether `user` is known to be a bot in `room`.
    pub(super) fn is_bot(&self, account: usize, room: RoomKey, user: UserKey) -> bool {
        let writers = self.bots.writers.0.get(&(account, room));
        self.bots_on(account, room)
            && (writers.is_some_and(|writers| writers.contains(&user))
                || self.offers_commands(account, room, user))
    }
}
