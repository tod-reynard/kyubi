// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What holds back a room's sends
//! ([D251](../../../../docs/architecture.md#decision-records)).
//!
//! matrix-sdk sends a room's requests one after another (0.20.1,
//! `send_queue/mod.rs`). One the homeserver refuses for good stays at the
//! head until the user decides, and one that fails on the way switches the
//! room's queue off until the account switches it on again (D320,
//! `super::actor`'s `resend`); nothing after either goes out meanwhile. The request may be of a message no
//! timeline shows: of a thread, of an older message, or a reaction, whose
//! failure the SDK's timeline does not say. So the account follows its whole
//! send queue here, whatever is open, and says for each room what holds it
//! back. Which request that is, is the core's
//! (`kyubi_core::message_edit::held_by`, ME-10).
//!
//! Looking at a room's queue is not a plain read: the SDK makes the queue
//! then, and starts to send what an earlier run left in it, which waits for
//! the room list (D320). So a room is looked at only once this run sends
//! something there or opens it, which starts its queue anyway.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use kyubi_core::message_edit::{Holding, held_by};
use matrix_sdk::ruma::events::AnyMessageLikeEventContent;
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{EventId, OwnedEventId, OwnedTransactionId, RoomId};
use matrix_sdk::send_queue::{LocalEcho, LocalEchoContent, RoomSendQueueUpdate, SendHandle};
use matrix_sdk::store::QueuedRequest;
use matrix_sdk::{Client, Room};
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::mpsc;

use super::actor::{AccountEvent, SendError};
use super::rows::{Keys, RoomKey, SendFailure};

/// What a request in the send queue does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    /// It sends a message, or anything else that is none of the others.
    Message,
    /// It edits one.
    Edit,
    /// It deletes one.
    Deletion,
    /// It reacts to one.
    Reaction,
    /// It answers a poll.
    Vote,
    /// Not known: the room's queue is off, and which request failed went
    /// unheard. It can be sent again and not given up, or something that
    /// never failed could be dropped.
    Unknown,
}

impl What {
    /// Its name in a snapshot.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Message => "message",
            Self::Edit => "edit",
            Self::Deletion => "deletion",
            Self::Reaction => "reaction",
            Self::Vote => "vote",
            Self::Unknown => "unknown",
        }
    }
}

/// The number of the request that was given one last, in all accounts: an
/// account that starts again gives none a second time.
static LAST: AtomicU64 = AtomicU64::new(0);

/// The request that holds back a room's sends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Held {
    /// Its number in this run, which an answer names, so that it never acts
    /// on another request that failed meanwhile.
    pub id: u64,
    /// What it does.
    pub what: What,
    /// Why it was not sent.
    pub why: SendFailure,
    /// Whether it failed on the way, so that the account sends it again by
    /// itself (D320). One that was refused waits for the user.
    pub retried: bool,
}

/// A room's [`Held`] with what acts on it.
struct Entry {
    held: Held,
    /// The request; `None` where it is [`What::Unknown`].
    request: Option<(OwnedTransactionId, SendHandle)>,
}

/// The last request of a room that failed, and why.
pub(crate) struct Failure {
    txn: OwnedTransactionId,
    why: SendFailure,
}

/// What holds back each room of the account.
#[derive(Clone)]
pub(crate) struct HeldSends {
    rooms: Arc<Mutex<HashMap<RoomKey, Entry>>>,
    /// The rooms to look at again.
    look: mpsc::UnboundedSender<Room>,
}

/// The relation of an event in the send queue, as far as it is read.
#[derive(serde::Deserialize)]
struct Relation {
    rel_type: Option<String>,
    event_id: Option<OwnedEventId>,
}

/// The event that `content` replaces, if it is an edit.
fn replaced(content: &Raw<AnyMessageLikeEventContent>) -> Option<OwnedEventId> {
    let relation = content.get_field::<Relation>("m.relates_to").ok()??;
    (relation.rel_type.as_deref() == Some("m.replace"))
        .then_some(relation.event_id)
        .flatten()
}

/// What `echo` does, and what acts on it.
fn read(echo: &LocalEcho) -> (What, &SendHandle) {
    match &echo.content {
        LocalEchoContent::Event {
            serialized_event,
            send_handle,
            ..
        } => {
            let (content, kind) = serialized_event.raw();
            let what = match kind {
                "m.reaction" => What::Reaction,
                "m.poll.response" | "org.matrix.msc3381.poll.response" => What::Vote,
                _ if replaced(content).is_some() => What::Edit,
                _ => What::Message,
            };
            (what, send_handle)
        }
        LocalEchoContent::React { send_handle, .. } => (What::Reaction, send_handle),
        LocalEchoContent::Redaction { send_handle, .. } => (What::Deletion, send_handle),
    }
}

/// Why `echo` was refused for good, if it was.
pub(super) fn refused(echo: &LocalEcho) -> Option<SendFailure> {
    match &echo.content {
        LocalEchoContent::Event { send_error, .. }
        | LocalEchoContent::Redaction { send_error, .. } => {
            send_error.as_ref().map(SendFailure::of_wedge)
        }
        LocalEchoContent::React { .. } => None,
    }
}

/// The requests of `room` that wait: events, reactions to sent ones and
/// redactions in the order they go out, and after them what depends on
/// another request, such as a picture whose bytes are still being uploaded,
/// which may go out before them (`local_echoes` in the SDK).
async fn waiting(room: &Room) -> Result<Vec<LocalEcho>, SendError> {
    let queue = room.send_queue();
    let (echoes, _updates) = queue
        .subscribe()
        .await
        .map_err(|e| SendError::Queue(Box::new(matrix_sdk_ui::timeline::Error::from(e))))?;
    Ok(echoes)
}

/// How many requests of the account go out by themselves, now or once it is
/// connected, in all its rooms. In a room where one was refused for good
/// nothing does until the user decides. What cannot be read counts as none,
/// since nothing is lost by it.
///
/// The requests are read from the store and never through the SDK's send
/// queue (`SendQueue::local_echoes`): that makes the queue of each room it
/// looks at, which starts to send what an earlier run left there (D320).
pub(crate) async fn count(client: &Client) -> usize {
    let store = client.state_store();
    let mut waiting = 0;
    for room in store
        .load_rooms_with_unsent_requests()
        .await
        .unwrap_or_default()
    {
        let requests = store.load_send_queue_requests(&room).await;
        let refused: Vec<bool> = requests
            .unwrap_or_default()
            .iter()
            .map(QueuedRequest::is_wedged)
            .collect();
        if held_by(&refused, None, true) == Holding::Nothing {
            waiting += refused.len();
        }
    }
    waiting
}

/// Aborts every edit of `event` that has not reached the homeserver. Its
/// deletion makes them pointless, and one that is refused would hold the
/// deletion back.
pub(crate) async fn drop_edits(room: &Room, event: &EventId) -> Result<(), SendError> {
    // The last first: the first may be what holds the others back, and they
    // would go out once it is gone.
    for echo in waiting(room).await?.iter().rev() {
        if let LocalEchoContent::Event {
            serialized_event,
            send_handle,
            ..
        } = &echo.content
            && replaced(serialized_event.raw().0).is_some_and(|id| id == event)
        {
            // False where it went out meanwhile, which changes nothing. One
            // that is on its way is deleted by the SDK once it has arrived.
            let _dropped = send_handle.abort().await.map_err(queue_error)?;
        }
    }
    Ok(())
}

fn queue_error(error: matrix_sdk::send_queue::RoomSendQueueStorageError) -> SendError {
    let error = matrix_sdk::send_queue::RoomSendQueueError::StorageError(error);
    SendError::Queue(Box::new(matrix_sdk_ui::timeline::Error::from(error)))
}

impl HeldSends {
    /// None held, and the rooms its [`watch`] is to look at again.
    pub(crate) fn new() -> (Self, mpsc::UnboundedReceiver<Room>) {
        let (look, looks) = mpsc::unbounded_channel();
        let held = Self {
            rooms: Arc::default(),
            look,
        };
        (held, looks)
    }

    /// The handle of request `id` of `room`; `None` where it is not known
    /// which request it is.
    fn handle(&self, room: RoomKey, id: u64) -> Result<Option<SendHandle>, SendError> {
        self.rooms
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&room)
            .filter(|entry| entry.held.id == id)
            .map(|entry| entry.request.as_ref().map(|(_, handle)| handle.clone()))
            .ok_or(SendError::NothingFailed)
    }

    /// Lets the queue of `room` go on, which a failure on the way switched
    /// off.
    pub(crate) fn go_on(&self, room: &Room) {
        let queue = room.send_queue();
        if !queue.is_enabled() {
            queue.set_enabled(true);
        }
        // That is no update of the queue's own.
        self.look(room);
    }

    /// Has the [`Watch`] look at `room`, which was just opened: what an
    /// earlier run left there may hold it back.
    pub(crate) fn look(&self, room: &Room) {
        let _asked = self.look.send(room.clone());
    }

    /// Sends request `id` of `room` again.
    ///
    /// # Errors
    ///
    /// [`SendError::NothingFailed`] when it no longer holds the room back,
    /// and [`SendError::Queue`] when the SDK does not take it.
    pub(crate) async fn send_again(
        &self,
        key: RoomKey,
        room: &Room,
        id: u64,
    ) -> Result<(), SendError> {
        if let Some(handle) = self.handle(key, id)? {
            handle
                .unwedge()
                .await
                .map_err(|e| SendError::Queue(Box::new(matrix_sdk_ui::timeline::Error::from(e))))?;
        }
        self.go_on(room);
        Ok(())
    }

    /// Drops request `id` of `room`.
    ///
    /// # Errors
    ///
    /// As [`Self::send_again`].
    pub(crate) async fn give_up(
        &self,
        key: RoomKey,
        room: &Room,
        id: u64,
    ) -> Result<(), SendError> {
        let handle = self.handle(key, id)?.ok_or(SendError::NothingFailed)?;
        let dropped = handle.abort().await.map_err(queue_error)?;
        self.go_on(room);
        dropped.then_some(()).ok_or(SendError::NothingFailed)
    }
}

/// Follows the client's send queue and says what holds back each room.
pub(crate) struct Watch {
    pub(crate) client: Client,
    pub(crate) keys: Keys,
    pub(crate) events: mpsc::UnboundedSender<AccountEvent>,
    pub(crate) held: HeldSends,
    pub(crate) looks: mpsc::UnboundedReceiver<Room>,
    /// The last request of each room that failed.
    pub(crate) failures: HashMap<RoomKey, Failure>,
    /// The rooms whose queue this run has made.
    pub(crate) made: HashSet<RoomKey>,
}

/// What an update of a room's queue asks for.
#[derive(Default)]
struct Heard {
    /// What holds the room back may have changed.
    look: bool,
    /// Its queue is switched on again.
    go_on: bool,
}

impl Watch {
    /// Runs until the client or the account's listener is gone.
    pub(crate) async fn run(mut self) {
        let mut updates = self.client.send_queue().subscribe();
        loop {
            let listens = tokio::select! {
                update = updates.recv() => match update {
                    Ok(update) => self.heard(&update.room_id, &update.update).await,
                    Err(RecvError::Lagged(_)) => self.look_at_all().await,
                    Err(RecvError::Closed) => false,
                },
                Some(room) = self.looks.recv() => self.look_at(&room).await,
            };
            if !listens {
                return;
            }
        }
    }

    /// Carries out what an update of the queue of `room` asks for.
    async fn heard(&mut self, room: &RoomId, update: &RoomSendQueueUpdate) -> bool {
        let key = self.keys.room(room);
        self.made.insert(key);
        let Heard { look, go_on } = self.take(key, update);
        let Some(room) = self.client.get_room(room) else {
            return true;
        };
        if go_on {
            room.send_queue().set_enabled(true);
        }
        !look || self.look_at(&room).await
    }

    /// Notes what an update of the queue of `room` says of a failure, and
    /// what it asks for.
    fn take(&mut self, room: RoomKey, update: &RoomSendQueueUpdate) -> Heard {
        match update {
            // For an upload this names the event that shows it.
            RoomSendQueueUpdate::SendError {
                transaction_id,
                error,
                ..
            } => {
                let failure = Failure {
                    txn: transaction_id.clone(),
                    why: SendFailure::of(error),
                };
                self.failures.insert(room, failure);
                Heard {
                    look: true,
                    go_on: false,
                }
            }
            // What failed is gone, by whatever way it was taken back: its
            // message deleted, or its reaction pressed again. Only that one
            // switches the queue on, so that nothing else that failed is
            // sent again by the way.
            RoomSendQueueUpdate::CancelledLocalEvent { transaction_id }
                if self
                    .failures
                    .get(&room)
                    .is_some_and(|failure| failure.txn == *transaction_id) =>
            {
                self.failures.remove(&room);
                Heard {
                    look: true,
                    go_on: true,
                }
            }
            RoomSendQueueUpdate::SentEvent { .. }
            | RoomSendQueueUpdate::CancelledLocalEvent { .. }
            | RoomSendQueueUpdate::RetryEvent { .. } => Heard {
                look: self.holds(room),
                go_on: false,
            },
            // The queue may have been switched off with nothing left in it.
            RoomSendQueueUpdate::NewLocalEvent(_) => Heard {
                look: !self.holds(room),
                go_on: false,
            },
            RoomSendQueueUpdate::ReplacedLocalEvent { .. }
            | RoomSendQueueUpdate::MediaUpload { .. } => Heard::default(),
        }
    }

    fn holds(&self, room: RoomKey) -> bool {
        let rooms = &self.held.rooms;
        let rooms = rooms.lock().unwrap_or_else(PoisonError::into_inner);
        rooms.contains_key(&room)
    }

    /// Looks at every room whose queue this run has made.
    async fn look_at_all(&mut self) -> bool {
        for key in self.made.clone() {
            let id = self.keys.room_id(key);
            if let Some(room) = id.and_then(|id| self.client.get_room(&id))
                && !self.look_at(&room).await
            {
                return false;
            }
        }
        true
    }

    /// Reads what holds back `room` and says it where it changed. False
    /// once nobody listens.
    async fn look_at(&mut self, room: &Room) -> bool {
        let key = self.keys.room(room.room_id());
        self.made.insert(key);
        // A store that cannot be read says nothing new.
        let Ok(echoes) = waiting(room).await else {
            return true;
        };
        let failure = self.failures.get(&key);
        let place = failure.and_then(|f| echoes.iter().position(|e| e.transaction_id == f.txn));
        let refusals: Vec<bool> = echoes.iter().map(|echo| refused(echo).is_some()).collect();
        let on = room.send_queue().is_enabled();
        let now = match held_by(&refusals, place, on) {
            Holding::Nothing => None,
            Holding::Request(i) => echoes.get(i).map(Some),
            Holding::Unknown => Some(None),
        };
        let said = {
            let mut rooms = self
                .held
                .rooms
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            let before = rooms.remove(&key);
            let entry = now.map(|echo| {
                let txn = echo.map(|echo| &echo.transaction_id);
                let id = match &before {
                    Some(before) if before.request.as_ref().map(|(txn, _)| txn) == txn => {
                        before.held.id
                    }
                    _ => LAST.fetch_add(1, Ordering::Relaxed) + 1,
                };
                let why = echo
                    .and_then(refused)
                    .or_else(|| place.and(failure).map(|failure| failure.why))
                    .unwrap_or(SendFailure::Other);
                let retried = echo.and_then(refused).is_none();
                let (what, request) = match echo {
                    Some(echo) => {
                        let (what, handle) = read(echo);
                        (what, Some((echo.transaction_id.clone(), handle.clone())))
                    }
                    None => (What::Unknown, None),
                };
                Entry {
                    held: Held {
                        id,
                        what,
                        why,
                        retried,
                    },
                    request,
                }
            });
            let held = entry.as_ref().map(|entry| entry.held);
            rooms.extend(entry.map(|entry| (key, entry)));
            (held != before.map(|before| before.held)).then_some(held)
        };
        match said {
            Some(held) => self
                .events
                .send(AccountEvent::Held { room: key, held })
                .is_ok(),
            None => true,
        }
    }
}
