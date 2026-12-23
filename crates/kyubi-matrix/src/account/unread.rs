// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Where the account stopped reading a room, for the UI, which opens the
//! room there ([D520](../../../../docs/architecture.md#decision-records)).
//!
//! The UI asks for the account's own read receipt when a room opens or
//! comes into focus, before it sends the receipt that moves on, and asks
//! again where that event is while the timeline has not loaded it. Both
//! answers come from what the SDK holds, and from the receipt this account
//! sent last while the homeserver has not returned it: nothing is sent, and
//! `m.fully_read` is neither read nor written. This file decides nothing
//! (D15): whether anything new stands after the row, and where the view
//! goes, is the core's (`kyubi_core::reading`).

use std::sync::Arc;

use matrix_sdk::Room;
use matrix_sdk::ruma::events::receipt::{Receipt, ReceiptThread, ReceiptType};
use matrix_sdk::ruma::{EventId, OwnedEventId};
use matrix_sdk_ui::timeline::Timeline;
use tokio::sync::oneshot;

use super::links::{LinkedEvent, Links, locate};
use super::rows::{Keys, RoomKey, RowKey};

/// The event the account's own read receipt stands on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReadUpTo {
    /// The event's number, as the event panel and [`UnreadCommand::Place`]
    /// take it. It is the receipt's own event, whether a row draws it or
    /// not.
    pub event: u64,
    /// Its row in the room's live timeline, or, where none draws it, the
    /// row the SDK draws the receipt at; none where the timeline has loaded
    /// neither. The SDK draws the account's own receipt at message-like
    /// events alone (matrix-sdk-ui 0.20.1, `controller/read_receipts.rs`),
    /// so that row may stand before the event.
    pub row: Option<RowKey>,
}

/// Where the account's own read receipt stands in a room.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReceiptAt {
    /// The room's timeline is not open, so nothing is known.
    NotOpen,
    /// The account has no receipt in the room.
    Never,
    /// On this event.
    Event(ReadUpTo),
}

/// The answer to [`UnreadCommand::Receipt`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReceiptAnswer {
    /// Where the receipt stands.
    pub at: ReceiptAt,
    /// The newest event row of the timeline it was answered from. What
    /// stands after it came later, and without it the asker lacks rows that
    /// may be new.
    pub newest: Option<RowKey>,
}

/// A receipt this account sent for a room's main timeline, kept until the
/// homeserver returns it: matrix-sdk 0.20.1 keeps none of its own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SentReceipt {
    /// The event the SDK's own receipt stood on when it was sent.
    pub(super) before: Option<OwnedEventId>,
    /// The event it was sent for.
    pub(super) event: OwnedEventId,
    /// The event of the newest row then.
    pub(super) row: Option<OwnedEventId>,
}

impl SentReceipt {
    /// Whether it is still ahead of `known`, where the SDK has the receipt
    /// now: once that has moved, from here or from another device, the
    /// SDK's is the one to go by.
    fn ahead_of(&self, known: Option<&EventId>) -> bool {
        self.before.as_deref() == known
    }
}

/// What the UI asks about a room's unread messages.
#[derive(Debug)]
pub enum UnreadCommand {
    /// Where the account's own receipt stands in `room`'s live timeline.
    Receipt {
        /// The room.
        room: RoomKey,
        /// Answered with where it stands.
        done: oneshot::Sender<ReceiptAnswer>,
    },
    /// Where the event a [`ReadUpTo`] of `room` names is now.
    Place {
        /// The room.
        room: RoomKey,
        /// The event's number.
        event: u64,
        /// Answered with its row, or its number where the timeline has not
        /// loaded it; `None` for a number not given for the room.
        done: oneshot::Sender<Option<LinkedEvent>>,
    },
}

/// A channel for the answer to [`UnreadCommand::Receipt`].
#[must_use]
pub fn receipt_reply() -> (
    oneshot::Sender<ReceiptAnswer>,
    oneshot::Receiver<ReceiptAnswer>,
) {
    oneshot::channel()
}

/// A channel for the answer to [`UnreadCommand::Place`].
#[must_use]
pub fn place_reply() -> (
    oneshot::Sender<Option<LinkedEvent>>,
    oneshot::Receiver<Option<LinkedEvent>>,
) {
    oneshot::channel()
}

/// Answers `command`. `live` gives a room's live timeline, if it is open,
/// and the generation its rows' keys are made with, and `sent` the receipt
/// this account sent last for a room.
pub(super) async fn command(
    keys: &Keys,
    links: &mut Links,
    live: impl Fn(RoomKey) -> Option<(Arc<Timeline>, u64)>,
    sent: impl Fn(RoomKey) -> Option<SentReceipt>,
    command: UnreadCommand,
) {
    match command {
        UnreadCommand::Receipt { room, done } => {
            let answer = match live(room) {
                Some((timeline, generation)) => {
                    let sent = sent(room);
                    ReceiptAnswer {
                        at: read_up_to(keys, links, &live, room, &timeline, sent).await,
                        newest: newest_row(&timeline)
                            .await
                            .map(|row| keys.row(room, generation, &row)),
                    }
                }
                None => ReceiptAnswer {
                    at: ReceiptAt::NotOpen,
                    newest: None,
                },
            };
            let _answered = done.send(answer);
        }
        UnreadCommand::Place { room, event, done } => {
            let place = match links.event(event, room) {
                Some(id) => Some(locate(keys, links, &live, room, id).await),
                None => None,
            };
            let _answered = done.send(place);
        }
    }
}

/// Where the account's own receipt stands: the SDK's, or `sent` while that
/// is ahead of it.
async fn read_up_to(
    keys: &Keys,
    links: &mut Links,
    live: &impl Fn(RoomKey) -> Option<(Arc<Timeline>, u64)>,
    room: RoomKey,
    timeline: &Timeline,
    sent: Option<SentReceipt>,
) -> ReceiptAt {
    let own = timeline.room().own_user_id();
    let known = timeline.latest_user_read_receipt(own).await;
    let sent = sent.filter(|s| s.ahead_of(known.as_ref().map(|(event, _)| &**event)));
    let (event, drawn_at) = if let Some(sent) = sent {
        (sent.event, sent.row)
    } else {
        let drawn_at = timeline
            .latest_user_read_receipt_timeline_event_id(own)
            .await;
        let held = match (&drawn_at, known) {
            (Some(_), Some((event, _))) => Some(event),
            (_, known) => latest_held(timeline.room(), known).await,
        };
        match held {
            Some(event) => (event, drawn_at),
            None => return ReceiptAt::Never,
        }
    };
    let mut row = None;
    for event in std::iter::once(event.clone()).chain(drawn_at) {
        if let LinkedEvent::Row(at) = locate(keys, links, live, room, event).await {
            row = Some(at);
            break;
        }
    }
    ReceiptAt::Event(ReadUpTo {
        event: links.number(room, event),
        row,
    })
}

/// The event of the newest receipt the SDK's store holds for the account's
/// main timeline of `room`, or of `known`, by their times.
///
/// For a receipt on an event that a timeline without thread replies has not
/// loaded, matrix-sdk-ui 0.20.1 looks for one given for the main timeline
/// alone (`controller/read_receipts.rs`, `user_receipt`) and misses the
/// unthreaded ones many clients send, which count for it as well. Such
/// events have no order here, so their receipts' times stand for it, as in
/// the SDK.
async fn latest_held(room: &Room, known: Option<(OwnedEventId, Receipt)>) -> Option<OwnedEventId> {
    let own = room.own_user_id();
    let mut held = Vec::from_iter(known);
    for kind in [ReceiptType::Read, ReceiptType::ReadPrivate] {
        for thread in [ReceiptThread::Unthreaded, ReceiptThread::Main] {
            let receipt = room.load_user_receipt(kind.clone(), &thread, own).await;
            held.extend(receipt.ok().flatten());
        }
    }
    let latest = held.into_iter().max_by_key(|(_, receipt)| receipt.ts);
    latest.map(|(event, _)| event)
}

/// The SDK's ID of the timeline's newest item that is an event.
async fn newest_row(timeline: &Timeline) -> Option<String> {
    let items = timeline.items().await;
    let newest = items.iter().rfind(|item| item.as_event().is_some());
    newest.map(|item| item.unique_id().0.clone())
}

#[cfg(test)]
#[path = "unread_tests.rs"]
mod tests;
