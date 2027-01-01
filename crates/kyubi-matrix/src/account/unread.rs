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

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use matrix_sdk::Room;
use matrix_sdk::ruma::events::receipt::ReceiptThread;
use matrix_sdk::ruma::{EventId, OwnedEventId};
use matrix_sdk_ui::timeline::{Timeline, TimelineItem};
use tokio::sync::oneshot;

use super::links::{LinkedEvent, Links, locate};
use super::own_reads;
use super::rows::{Keys, RoomKey, RowKey};

/// The event the account's own read receipt stands on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReadUpTo {
    /// The event's number, as the event panel and [`UnreadCommand::Place`]
    /// take it. It is the receipt's own event, whether a row draws it or
    /// not.
    pub event: u64,
    /// Its row in the room's live timeline, or, where none draws it, the
    /// nearest row before it; none where the timeline has loaded neither.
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
    /// The event the receipt held stood on when it was sent.
    pub(super) before: Option<OwnedEventId>,
    /// The event it was sent for.
    pub(super) event: OwnedEventId,
}

impl SentReceipt {
    /// Whether it is still ahead of `known`, where the receipt held stands
    /// now: once that has moved, from here or from another device, it is the
    /// one to go by.
    fn ahead_of(&self, known: Option<&EventId>) -> bool {
        self.before.as_deref() == known
    }
}

/// The receipts of one account that the homeserver has not returned yet, as
/// everything that sends them knows them.
#[derive(Clone, Default)]
pub struct SentReceipts(Arc<Mutex<HashMap<RoomKey, Sent>>>);

/// What was sent last for a room's main timeline.
#[derive(Default)]
struct Sent {
    /// The receipt the server took last.
    taken: Option<SentReceipt>,
    /// The one that is on its way and not answered.
    out: Option<SentReceipt>,
}

impl SentReceipts {
    fn change(&self, room: RoomKey, change: impl FnOnce(&mut Sent)) {
        change(self.held().entry(room).or_default());
    }

    fn held(&self) -> MutexGuard<'_, HashMap<RoomKey, Sent>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The one sent last for `room`, or on its way.
    #[must_use]
    pub fn of(&self, room: RoomKey) -> Option<SentReceipt> {
        let held = self.held();
        let last = held.get(&room)?;
        last.out.clone().or_else(|| last.taken.clone())
    }

    /// `sent` went out for `room`. It is for a later event than `last`, what
    /// [`Self::of`] gave before.
    pub(super) fn went_out(&self, room: RoomKey, sent: SentReceipt, last: Option<&SentReceipt>) {
        self.change(room, |held| {
            if held.out.as_ref() == last {
                held.out = None;
            }
            held.taken = Some(sent);
        });
    }

    /// `sent` is on its way for `room`, and is told of again when it
    /// [`ended`](Self::ended).
    pub(super) fn goes_out(&self, room: RoomKey, sent: Option<SentReceipt>) {
        self.change(room, |held| held.out = sent);
    }

    /// `sent`, which was on its way for `room`, is so no more: the
    /// homeserver has `taken` it, or it was not sent.
    pub(super) fn ended(&self, room: RoomKey, sent: SentReceipt, taken: bool) {
        self.change(room, |held| {
            // With none on its way, a later one went out meanwhile.
            let passed = held.out.is_none();
            if held.out.as_ref() == Some(&sent) {
                held.out = None;
            }
            if taken && !passed {
                held.taken = Some(sent);
            }
        });
    }
}

/// What a receipt for `event`, about to be sent for the main timeline of
/// `room`, is ahead of; `None` where one for a later event has gone out,
/// which stays the one to go by.
pub(super) async fn will_send(
    room: &Room,
    event: &EventId,
    last: Option<SentReceipt>,
) -> Option<SentReceipt> {
    let loaded = loaded(room).await;
    let before = held(room, &loaded).await;
    let place = |event: &EventId| loaded.iter().rposition(|id| id == event);
    if let Some(last) = last.filter(|last| last.ahead_of(before.as_deref()))
        && place(&last.event) > place(event)
    {
        return None;
    }
    Some(SentReceipt {
        before,
        event: event.to_owned(),
    })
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

/// Where the account's own receipt stands: the one the SDK holds, or `sent`
/// while that is ahead of it.
async fn read_up_to(
    keys: &Keys,
    links: &mut Links,
    live: &impl Fn(RoomKey) -> Option<(Arc<Timeline>, u64)>,
    room: RoomKey,
    timeline: &Timeline,
    sent: Option<SentReceipt>,
) -> ReceiptAt {
    let loaded = loaded(timeline.room()).await;
    let known = held(timeline.room(), &loaded).await;
    let event = match sent.filter(|s| s.ahead_of(known.as_deref())) {
        Some(sent) => sent.event,
        None => match known {
            Some(known) => known,
            None => return ReceiptAt::Never,
        },
    };
    let at = loaded.iter().rposition(|id| *id == event);
    let before = at.and_then(|at| loaded.get(..at)).unwrap_or_default();
    let drawn: HashSet<OwnedEventId> = timeline
        .items()
        .await
        .iter()
        .filter_map(|item| Some(item.as_event()?.event_id()?.to_owned()))
        .collect();
    let mut row = None;
    if let Some(drawn_at) = std::iter::once(&event)
        .chain(before.iter().rev())
        .find(|id| drawn.contains(*id))
        && let LinkedEvent::Row(at) = locate(keys, links, live, room, drawn_at.clone()).await
    {
        row = Some(at);
    }
    ReceiptAt::Event(ReadUpTo {
        event: links.number(room, event),
        row,
    })
}

/// The events of `room` that are loaded, oldest first, those no row draws
/// too: the live timeline's rows are made from them.
async fn loaded(room: &Room) -> Vec<OwnedEventId> {
    let client = room.client();
    let Some(caches) = client.event_cache() else {
        return Vec::new();
    };
    let Ok((cache, _keep)) = caches.room(room.room_id()).await else {
        return Vec::new();
    };
    let events = cache.events().await.unwrap_or_default();
    let ids = events.iter().filter_map(|event| event.event_id());
    ids.map(ToOwned::to_owned).collect()
}

/// The event of the latest receipt that a client of the account sent for
/// the main timeline of `room`, or for all its threads at once, or that was
/// kept here instead (D522): of two on
/// `loaded` events the one on the later, one on such an event before one on
/// another, and of two on others the one sent later.
///
/// The SDK's timeline has an answer of its own, which is not this one
/// (matrix-sdk-ui 0.20.1, `controller/read_receipts.rs`). It counts the
/// account's own messages as receipts, and whoever answers a message with a
/// hundred more below it has not read those. And it does not find an
/// unthreaded receipt on an event that a timeline without thread replies
/// has not loaded.
async fn held(room: &Room, loaded: &[OwnedEventId]) -> Option<OwnedEventId> {
    let own = room.own_user_id();
    let mut held = Vec::new();
    for kind in own_reads::kinds() {
        for thread in [ReceiptThread::Unthreaded, ReceiptThread::Main] {
            let receipt = room.load_user_receipt(kind.clone(), &thread, own).await;
            held.extend(receipt.ok().flatten());
        }
    }
    let latest = held.into_iter().max_by_key(|(event, receipt)| {
        let at = loaded.iter().rposition(|id| id == event);
        (at, receipt.ts)
    });
    latest.map(|(event, _)| event)
}

/// The receipt that marking `timeline` read sends now: for its newest
/// event, as `Timeline::mark_as_read` takes it.
pub(super) async fn would_send(timeline: &Timeline) -> Option<SentReceipt> {
    let room = timeline.room();
    let before = held(room, &loaded(room).await).await;
    let event = timeline.latest_event_id().await?;
    Some(SentReceipt { before, event })
}

/// The timeline's newest item that is an event.
async fn newest_row(timeline: &Timeline) -> Option<Arc<TimelineItem>> {
    let items = timeline.items().await;
    let newest = items.iter().rfind(|item| item.as_event().is_some());
    newest.cloned()
}

#[cfg(test)]
#[path = "unread_tests.rs"]
mod tests;
