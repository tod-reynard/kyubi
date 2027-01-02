// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the syncs bring, on its way to the index's record of what is missing
//! (D893; section 187 of verification.md, points 2, 4, 9 and 10).
//!
//! matrix-sdk 0.20.1 hands every sync's rooms to a channel that holds 32 of
//! them. One task does nothing but move them on, so that a slow disk costs no
//! update; one that was lost all the same is put on record.
//!
//! **Beside the room list.** [`AccountSync::read_again`] asks for a room's
//! last events over a connection of its own, and the channel does not say
//! which connection an update came by. While it asks, what comes of the room
//! goes into the index and into no line ([`Following::beside`]).
//!
//! **The end of a run.** matrix-sdk handles an answer in a task that no stop
//! ends, and stores how far it is after the update went out. So a run has
//! ended in order once the channel is closed, which is when the last clone of
//! the client is gone, and all that it held was taken in.
//!
//! [`AccountSync::read_again`]: super::super::actor::sync::AccountSync::read_again

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use matrix_sdk::Client;
use matrix_sdk::ruma::{OwnedRoomId, RoomId};
use matrix_sdk_base::sync::RoomUpdates;
use tokio::runtime::Handle;
use tokio::sync::broadcast::{self, error::RecvError};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tracing::Instrument as _;

use super::{Inner, MessageIndex, Told, lines, locked, now_ms};
use crate::log_events;

/// How long the end of a run waits for the client's last clone to go. One
/// that takes longer costs a request for each room at the next start.
const LAST_ANSWER: Duration = Duration::from_secs(2);

/// How long after a question beside the room list's syncs was given up its
/// answer may still be handled: a request that is dropped is not sent on, so
/// it is one that had come by then, and matrix-sdk takes it in at once.
const LATE_ANSWER: Duration = Duration::from_secs(30);

/// How many questions beside the room list's syncs are out for each room.
type Beside = Arc<Mutex<BTreeMap<OwnedRoomId, usize>>>;

/// The index's hold on the syncs of one run.
#[derive(Debug)]
pub(in crate::account) struct Following {
    index: MessageIndex,
    beside: Beside,
    over: mpsc::UnboundedSender<OwnedRoomId>,
    /// Answers whether nothing came that nobody took.
    moving: JoinHandle<bool>,
}

impl MessageIndex {
    /// Follows the syncs of `client`, which must not have begun. What the run
    /// before left untaken is put on record first.
    pub(in crate::account) async fn follow(&self, client: &Client) -> Following {
        // Before anything is asked of the disk: no update is missed.
        let updates = client.subscribe_to_all_room_updates();
        let orderly = self.inner.write("lines", |index| lines::begin_run(index));
        let orderly = orderly.await;
        if orderly.is_err() {
            // The note of the run before may still stand. It is not true of
            // this one.
            self.inner.note_behind(false).await;
        }
        if !matches!(orderly, Ok(true)) {
            let _ended = self.inner.told.send(Told::Lost(None));
            let _ended = self.inner.told.send(Told::KeysLost);
        }
        let beside = Beside::default();
        let (over, overs) = mpsc::unbounded_channel();
        let moving = tokio::spawn(
            move_on(updates, overs, Arc::clone(&beside), Arc::clone(&self.inner)).in_current_span(),
        );
        Following {
            index: self.clone(),
            beside,
            over,
            moving,
        }
    }
}

impl Following {
    /// What a question beside the room list's syncs has to go through.
    pub(in crate::account) fn asks(&self) -> Asks {
        Asks {
            beside: Arc::clone(&self.beside),
            over: self.over.clone(),
            late: LATE_ANSWER,
        }
    }

    /// Ends with the run, once the account's own clones of the client are
    /// gone and the index is stopped: notes that nothing was left untaken, if
    /// that is so.
    pub(in crate::account) async fn end(self) {
        let Self {
            index,
            beside,
            over,
            mut moving,
        } = self;
        drop(over);
        let taken = tokio::time::timeout(LAST_ANSWER, &mut moving).await;
        moving.abort();
        // One that was cut short may still have had an answer handled.
        let asked = !locked(&beside).is_empty();
        let orderly = matches!(taken, Ok(Ok(true))) && !asked;
        if orderly && !index.inner.untaken.load(Ordering::Acquire) {
            let _logged = index
                .inner
                .write("lines", |index| lines::end_run(index))
                .await;
        }
        tracing::debug!(name: log_events::MESSAGE_INDEX_ENDED, orderly);
    }
}

/// Who asks for a room's events beside the room list's syncs.
#[derive(Clone, Debug)]
pub(in crate::account) struct Asks {
    beside: Beside,
    over: mpsc::UnboundedSender<OwnedRoomId>,
    /// [`LATE_ANSWER`]; a test's is shorter.
    late: Duration,
}

impl Asks {
    /// Begins to ask about `room`. What comes of the room is in no line until
    /// [`BesideSync::ended`] and what had come by then is off the channel.
    pub(in crate::account) fn begin(&self, room: &RoomId) -> BesideSync<'_> {
        *locked(&self.beside).entry(room.to_owned()).or_default() += 1;
        BesideSync {
            asks: self,
            room: Some(room.to_owned()),
        }
    }
}

/// One such question. Dropped before it [`ended`](Self::ended), its room is
/// in no line for [`LATE_ANSWER`] more: matrix-sdk may handle the answer
/// until then.
pub(in crate::account) struct BesideSync<'a> {
    asks: &'a Asks,
    /// None once it ended.
    room: Option<OwnedRoomId>,
}

impl BesideSync<'_> {
    /// The question's own future ran to its end.
    pub(in crate::account) fn ended(mut self) {
        if let Some(room) = self.room.take() {
            let _run_over = self.asks.over.send(room);
        }
    }
}

impl Drop for BesideSync<'_> {
    fn drop(&mut self) {
        // Without a runtime the run is over, and the next start asks.
        if let Some(room) = self.room.take()
            && let Ok(runtime) = Handle::try_current()
        {
            let (over, late) = (self.asks.over.clone(), self.asks.late);
            let _by_itself = runtime.spawn(async move {
                tokio::time::sleep(late).await;
                let _run_over = over.send(room);
            });
        }
    }
}

/// Moves what the syncs bring on to the index's task, until the client is
/// gone. Answers whether the task took all of it.
async fn move_on(
    mut updates: broadcast::Receiver<RoomUpdates>,
    mut overs: mpsc::UnboundedReceiver<OwnedRoomId>,
    beside: Beside,
    index: Arc<Inner>,
) -> bool {
    let mut taken = true;
    loop {
        let told = tokio::select! {
            // A question that ended is over once the channel is empty.
            biased;
            update = updates.recv() => match update {
                Ok(update) if brings_nothing(&update) => continue,
                Ok(update) => {
                    let beside = locked(&beside).keys().cloned().collect::<BTreeSet<_>>();
                    Told::Synced { update: Box::new(update), beside, came_ms: now_ms() }
                }
                Err(RecvError::Lagged(_)) => Told::Lost(None),
                Err(RecvError::Closed) => return taken,
            },
            Some(room) = overs.recv() => {
                let mut asked = locked(&beside);
                if let Some(left) = asked.get_mut(&room) {
                    *left = left.saturating_sub(1);
                    if *left > 0 {
                        continue;
                    }
                }
                asked.remove(&room);
                Told::Lost(Some(room))
            }
        };
        taken &= index.told.send(told).is_ok();
    }
}

/// Whether an update has no event of a room and says of none that events were
/// left out.
fn brings_nothing(update: &RoomUpdates) -> bool {
    let joined = update.joined.values().map(|room| &room.timeline);
    let left = update.left.values().map(|room| &room.timeline);
    joined
        .chain(left)
        .all(|timeline| timeline.events.is_empty() && !timeline.limited)
}

#[cfg(test)]
#[path = "syncs_tests.rs"]
mod tests;
