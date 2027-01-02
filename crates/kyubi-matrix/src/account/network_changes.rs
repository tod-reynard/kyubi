// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Says when what the network map reads of an account may have changed, while
//! one is open (D1272).
//!
//! Two things are listened to, and nothing is asked of the homeserver: the
//! updates of the rooms, which come once the client's store has them, and the
//! message index, which takes messages in later, those among them that were
//! decrypted or fetched late. It says only *that* something changed, and not
//! what: the map reads the account anew (D1274).

use std::time::Duration;

use matrix_sdk::Client;
use matrix_sdk::sync::{RoomUpdates, State};
use tokio::sync::broadcast::Receiver;
use tokio::sync::broadcast::error::{RecvError, TryRecvError};
use tokio::sync::mpsc;
use tokio::task::JoinSet;
use tokio::time::{sleep, timeout};
use tracing::Instrument;

use super::actor::AccountEvent;
use super::message_index::MessageIndex;

/// How long changes are gathered before they are told as one: a sync's
/// updates and the messages that the index takes in of it.
const GATHERS: Duration = Duration::from_millis(200);

/// After how long without a change it is said all the same: messages grow too
/// old for the days that the map counts.
const AGES: Duration = Duration::from_mins(10);

/// Listens until it is dropped.
pub struct Watch {
    /// The one task that listens; dropped with the set.
    _listens: JoinSet<()>,
}

impl Watch {
    /// Listens from now on: whoever reads the account after this misses no
    /// change.
    #[must_use]
    pub fn start(
        client: &Client,
        index: &MessageIndex,
        events: mpsc::UnboundedSender<AccountEvent>,
    ) -> Self {
        let rooms = client.subscribe_to_all_room_updates();
        let messages = index.changes();
        let mut listens = JoinSet::new();
        listens.spawn(listen(rooms, messages, events).in_current_span());
        Self { _listens: listens }
    }
}

async fn listen<M: Clone>(
    mut rooms: Receiver<RoomUpdates>,
    mut messages: Receiver<M>,
    events: mpsc::UnboundedSender<AccountEvent>,
) {
    loop {
        let changed = async {
            tokio::select! {
                update = rooms.recv() => match update {
                    Ok(update) => Some(counts(&update)),
                    Err(RecvError::Lagged(_)) => Some(true),
                    Err(RecvError::Closed) => None,
                },
                message = messages.recv() => match message {
                    Ok(_) | Err(RecvError::Lagged(_)) => Some(true),
                    Err(RecvError::Closed) => None,
                },
            }
        };
        match timeout(AGES, changed).await {
            Ok(None) => return,
            Ok(Some(false)) => continue,
            Ok(Some(true)) | Err(_) => {}
        }
        sleep(GATHERS).await;
        // All of this was written before the map reads.
        pass_over(&mut rooms);
        pass_over(&mut messages);
        if events.send(AccountEvent::NetworkChanged).is_err() {
            return;
        }
    }
}

/// Takes what waits in `of`.
fn pass_over<T: Clone>(of: &mut Receiver<T>) {
    while matches!(of.try_recv(), Ok(_) | Err(TryRecvError::Lagged(_))) {}
}

/// Whether an update holds something that the map shows: a room that was left,
/// or messages or state of a joined one. What people type and read isn't.
fn counts(update: &RoomUpdates) -> bool {
    !update.left.is_empty()
        || update.joined.values().any(|room| {
            let (State::Before(state) | State::After(state)) = &room.state;
            !state.is_empty() || !room.timeline.events.is_empty()
        })
}
