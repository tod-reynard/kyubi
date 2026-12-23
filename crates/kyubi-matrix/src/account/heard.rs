// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the account's first sync answer brought, so that a question where
//! its receipt stands waits for it
//! ([D520](../../../../docs/architecture.md#decision-records)).
//!
//! Until then the SDK holds the rooms as this device last saw them. A
//! window that comes back with a room open would find nothing new in it,
//! and show the messages of the night as if they had just arrived. So a
//! question asked before that answer is held ([`Heard::hold`]) until the
//! answer is in the room's timeline. A homeserver that cannot be reached
//! does not answer, so the wait has an end. This is waiting and carrying on
//! (EX-4), and decides nothing.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use futures_util::{Stream, StreamExt as _};
use matrix_sdk::Client;
use matrix_sdk::ruma::{OwnedEventId, OwnedRoomId};
use matrix_sdk::sync::RoomUpdates;
use matrix_sdk_ui::room_list_service::State;
use matrix_sdk_ui::timeline::Timeline;
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;

use super::unread::UnreadCommand;

/// How long the first answer is waited for, over Tor too. The room is shown
/// at its newest message meanwhile, and sends no receipt.
const FIRST: Duration = Duration::from_secs(10);

/// How long a timeline may take to show what the answer brought.
const SHOWN: Duration = Duration::from_millis(500);

/// The newest event of each room the first answer spoke of.
type Newest = Arc<HashMap<OwnedRoomId, OwnedEventId>>;

/// The account's first sync answer, and the questions that wait for it.
pub(super) struct Heard {
    /// Nothing until it has come.
    first: watch::Receiver<Option<Newest>>,
    held: mpsc::UnboundedSender<UnreadCommand>,
    /// The questions whose wait is over, for the actor to answer.
    pub(super) due: mpsc::UnboundedReceiver<UnreadCommand>,
    /// Whether one of them waited to the end, so that no other does.
    over: bool,
}

impl Heard {
    /// Listens for the first sync answer of `client`, on the task it gives
    /// back. `states` are its room list's: any that follows an answer says
    /// that it is in the store. To be called before sync starts.
    pub(super) fn listen(
        client: &Client,
        states: impl Stream<Item = State> + Send + 'static,
    ) -> (Self, impl Future<Output = ()> + Send + 'static) {
        let mut updates = client.subscribe_to_all_room_updates();
        let (tell, first) = watch::channel(None);
        let (held, due) = mpsc::unbounded_channel();
        let listens = async move {
            let mut states = std::pin::pin!(states);
            while let Some(state) = states.next().await {
                if !matches!(state, State::SettingUp | State::Recovering | State::Running) {
                    continue;
                }
                let mut newest = HashMap::new();
                while let Ok(update) = updates.try_recv() {
                    newest.extend(newest_of(update));
                }
                tell.send_replace(Some(Arc::new(newest)));
                return;
            }
        };
        let heard = Self {
            first,
            held,
            due,
            over: false,
        };
        (heard, listens)
    }

    /// Whether a question has to wait.
    pub(super) fn waits(&self) -> bool {
        !self.over && self.first.borrow().is_none()
    }

    /// Nothing waits any more: a question has come out of [`Self::due`].
    pub(super) fn over(&mut self) {
        self.over = true;
    }

    /// Keeps `command`, a question about the room of `timeline`, back until
    /// the first answer is in that timeline, for `limit` at the most. It
    /// then comes out of [`Self::due`].
    fn hold_for(
        &self,
        command: UnreadCommand,
        timeline: Arc<Timeline>,
        limit: Duration,
    ) -> JoinHandle<()> {
        let held = self.held.clone();
        let mut first = self.first.clone();
        tokio::spawn(async move {
            let newest = tokio::time::timeout(limit, first.wait_for(Option::is_some)).await;
            let newest = newest.ok().and_then(|answer| {
                let answer = answer.ok()?;
                answer.as_ref()?.get(timeline.room().room_id()).cloned()
            });
            if let Some(newest) = newest {
                let shown = async {
                    while timeline.latest_event_id().await.as_ref() != Some(&newest) {
                        tokio::time::sleep(Duration::from_millis(10)).await;
                    }
                };
                let _shown = tokio::time::timeout(SHOWN, shown).await;
            }
            let _due = held.send(command);
        })
    }

    /// [`Self::hold_for`] as long as the first answer is waited for.
    pub(super) fn hold(&self, command: UnreadCommand, timeline: Arc<Timeline>) -> JoinHandle<()> {
        self.hold_for(command, timeline, FIRST)
    }
}

/// The newest event of each joined room in `updates`.
fn newest_of(updates: RoomUpdates) -> impl Iterator<Item = (OwnedRoomId, OwnedEventId)> {
    updates.joined.into_iter().filter_map(|(room, update)| {
        let newest = update.timeline.events.last()?.event_id()?.to_owned();
        Some((room, newest))
    })
}

#[cfg(test)]
#[path = "heard_tests.rs"]
mod tests;
