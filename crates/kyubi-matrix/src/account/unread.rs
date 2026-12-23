// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Where the account stopped reading a room, for the UI's jump to the
//! first unread message (`timeline::GoToUnread`, Q470).
//!
//! The UI asks for the account's own read receipt when a room comes into
//! focus, before it sends the receipt that moves on, and asks again where
//! that event is when the user wants to go there. Both answers come from
//! what the SDK holds: nothing is sent, and `m.fully_read` is neither read
//! nor written. This file decides nothing (D15): whether anything stands
//! after the row, and which row that is, is the core's
//! (`kyubi_core::timeline_list`, TL-5 and TL-7).

use std::sync::Arc;

use matrix_sdk_ui::timeline::Timeline;
use tokio::sync::oneshot;

use super::links::{LinkedEvent, Links, locate};
use super::rows::{Keys, RoomKey, RowKey};

/// The event the account's own read receipt stands on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReadUpTo {
    /// The event's number, as the event panel and [`UnreadCommand::Place`]
    /// take it.
    pub event: u64,
    /// Its row in the room's live timeline, where that has loaded it.
    pub row: Option<RowKey>,
}

/// What the UI asks about a room's unread messages.
#[derive(Debug)]
pub enum UnreadCommand {
    /// Where the account's own receipt stands in `room`'s live timeline.
    Receipt {
        /// The room.
        room: RoomKey,
        /// Answered with the event, or `None` where the room's timeline is
        /// not open or the account has no receipt in it.
        done: oneshot::Sender<Option<ReadUpTo>>,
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
    oneshot::Sender<Option<ReadUpTo>>,
    oneshot::Receiver<Option<ReadUpTo>>,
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
/// and the generation its rows' keys are made with.
pub(super) async fn command(
    keys: &Keys,
    links: &mut Links,
    live: impl Fn(RoomKey) -> Option<(Arc<Timeline>, u64)>,
    command: UnreadCommand,
) {
    match command {
        UnreadCommand::Receipt { room, done } => {
            let read = match live(room) {
                Some((timeline, _)) => read_up_to(keys, links, &live, room, &timeline).await,
                None => None,
            };
            let _answered = done.send(read);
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

/// The event the account's own receipt stands on: the one drawn for it
/// where the timeline holds it, and otherwise the receipt's own.
async fn read_up_to(
    keys: &Keys,
    links: &mut Links,
    live: &impl Fn(RoomKey) -> Option<(Arc<Timeline>, u64)>,
    room: RoomKey,
    timeline: &Timeline,
) -> Option<ReadUpTo> {
    let own = timeline.room().own_user_id();
    let event = match timeline
        .latest_user_read_receipt_timeline_event_id(own)
        .await
    {
        Some(event) => event,
        None => timeline.latest_user_read_receipt(own).await?.0,
    };
    let row = match locate(keys, links, live, room, event.clone()).await {
        LinkedEvent::Row(row) => Some(row),
        LinkedEvent::NotLoaded(_) => None,
    };
    Some(ReadUpTo {
        event: links.number(room, event),
        row,
    })
}

#[cfg(test)]
#[path = "unread_tests.rs"]
mod tests;
