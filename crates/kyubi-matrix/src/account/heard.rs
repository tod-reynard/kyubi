// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the account's first sync answers brought, so that a question where
//! its receipt stands waits for them
//! ([D520](../../../../docs/architecture.md#decision-records)).
//!
//! Until then the SDK holds the rooms as this device last saw them. A
//! window that comes back with a room open would find nothing new in it,
//! and show the messages of the night as if they had just arrived. So a
//! question asked early is held ([`Heard::hold`]) until what an answer says
//! of its room is in the room's timeline.
//!
//! The very first answer need not speak of the room. It is asked for as sync
//! starts, for the first twenty rooms of the list, and the next one for the
//! first hundred (matrix-sdk-ui 0.20.1, `room_list_service/state.rs`). The
//! list has the rooms with the newest messages first, so a room neither of
//! these speaks of has nothing new, unless a hundred others have. A
//! homeserver answers both at once, and keeps any later answer back until
//! there is news, so no question waits for a third. One that cannot be
//! reached does not answer, so the wait has an end. This is waiting and
//! carrying on (EX-4), and decides nothing.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use futures_util::{Stream, StreamExt as _};
use matrix_sdk::Client;
use matrix_sdk::ruma::{OwnedEventId, OwnedRoomId, RoomId};
use matrix_sdk::sync::RoomUpdates;
use matrix_sdk_ui::room_list_service::State;
use matrix_sdk_ui::timeline::Timeline;
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;
use tokio::time::Instant;

use super::unread::UnreadCommand;

/// How long questions wait, over Tor too, from the first that has to, and
/// at the most as long after the first answer. The room is shown at its
/// newest message meanwhile, and sends no receipt.
const EARLY: Duration = Duration::from_secs(10);

/// How long a timeline may take to show what an answer brought.
const SHOWN: Duration = Duration::from_millis(500);

/// What the answers brought so far.
#[derive(Default)]
struct News {
    /// Whether one for the first hundred rooms came, so that a room they did
    /// not speak of has nothing new.
    all: bool,
    /// The newest event of each room they spoke of.
    newest: HashMap<OwnedRoomId, OwnedEventId>,
}

/// The account's first sync answers, and the questions that wait for them.
pub(super) struct Heard {
    /// Closed once it is no longer early.
    news: watch::Receiver<News>,
    held: mpsc::UnboundedSender<(OwnedRoomId, UnreadCommand)>,
    /// The questions whose wait is over, for the actor to answer, each with
    /// its room, for [`Self::settle`].
    pub(super) due: mpsc::UnboundedReceiver<(OwnedRoomId, UnreadCommand)>,
    /// The rooms that a question has waited for.
    settled: HashSet<OwnedRoomId>,
    /// When no question waits any more, from the first that did.
    until: Option<Instant>,
}

impl Heard {
    /// Listens for the first sync answers of `client`, on the task it gives
    /// back. `states` are its room list's: any that follows an answer says
    /// that it is in the store. To be called before sync starts.
    pub(super) fn listen(
        client: &Client,
        states: impl Stream<Item = State> + Send + 'static,
    ) -> (Self, impl Future<Output = ()> + Send + 'static) {
        let mut updates = client.subscribe_to_all_room_updates();
        let (tell, news) = watch::channel(News::default());
        let (held, due) = mpsc::unbounded_channel();
        let listens = async move {
            let mut states = std::pin::pin!(states);
            // False once there are no more states.
            let mut hear = async || {
                while let Some(state) = states.next().await {
                    if matches!(state, State::SettingUp | State::Recovering | State::Running) {
                        tell.send_modify(|news| {
                            while let Ok(update) = updates.try_recv() {
                                news.newest.extend(newest_of(update));
                            }
                            // The other states follow an answer for the
                            // first twenty rooms.
                            news.all |= matches!(state, State::Running);
                        });
                        return true;
                    }
                }
                false
            };
            if hear().await {
                let more = async { while hear().await {} };
                let _over = tokio::time::timeout(EARLY, more).await;
            }
        };
        let heard = Self {
            news,
            held,
            due,
            settled: HashSet::new(),
            until: None,
        };
        (heard, listens)
    }

    /// Whether a question about `room` has to wait.
    pub(super) fn waits(&self, room: &RoomId) -> bool {
        !self.settled.contains(room)
            && self.until.is_none_or(|until| Instant::now() < until)
            && self.news.has_changed().is_ok()
    }

    /// No question about `room` waits any more: one has come out of
    /// [`Self::due`].
    pub(super) fn settle(&mut self, room: OwnedRoomId) {
        self.settled.insert(room);
    }

    /// Keeps `command`, a question about the room of `timeline`, back until
    /// what an answer says of the room is in that timeline, or the answers say
    /// that it has nothing new. It then comes out of [`Self::due`].
    pub(super) fn hold(
        &mut self,
        command: UnreadCommand,
        timeline: Arc<Timeline>,
    ) -> JoinHandle<()> {
        let until = *self.until.get_or_insert_with(|| Instant::now() + EARLY);
        let held = self.held.clone();
        let mut news = self.news.clone();
        tokio::spawn(async move {
            let room = timeline.room().room_id().to_owned();
            let spoken = news.wait_for(|n| n.all || n.newest.contains_key(&room));
            let _spoken = tokio::time::timeout_at(until, spoken).await.is_ok();
            let shown = async {
                loop {
                    let newest = news.borrow().newest.get(&room).cloned();
                    if newest.is_none() || timeline.latest_event_id().await == newest {
                        return;
                    }
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            };
            let _shown = tokio::time::timeout(SHOWN, shown).await;
            let _due = held.send((room, command));
        })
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
