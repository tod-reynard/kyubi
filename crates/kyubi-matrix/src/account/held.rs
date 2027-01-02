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
//! A request can also take long without failing (D794): the SDK repeats a
//! deletion for up to 15 minutes while the homeserver answers it with a fault
//! of its own (B208). So the account tells the core what it finds at each look,
//! which answers since when a room's first request is on its way and whether
//! that is said (ME-13). While the SDK redacts a message that was taken back on
//! its way, it keeps the room's queue locked, and whoever asks the queue
//! anything waits: nothing here or in the actor waits for it longer than `READ`
//! or `ANSWER`.
//!
//! Looking at a room's queue is not a plain read: the SDK makes the queue
//! then, and starts to send what an earlier run left in it, which waits for
//! the room list (D320). So a room is looked at only once this run sends
//! something there or opens it, which starts its queue anyway.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use kyubi_core::message_edit::{Holding, Look, SLOW_SECS, held_by, on_its_way, still_tried};
use matrix_sdk::ruma::events::AnyMessageLikeEventContent;
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{EventId, OwnedEventId, OwnedTransactionId, RoomId};
use matrix_sdk::send_queue::{LocalEcho, LocalEchoContent, RoomSendQueueUpdate, SendHandle};
use matrix_sdk::store::QueuedRequest;
use matrix_sdk::{Client, Room};
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::mpsc;
use tokio::time::{Instant, sleep_until, timeout};

use super::actor::{AccountEvent, SendError};
use super::rows::{Keys, RoomKey, SendFailure};

/// How long the watch waits for a room's queue to answer, which takes no
/// request to the homeserver: longer than a busy store, and short enough for
/// the account's other rooms, which wait meanwhile.
const READ: Duration = Duration::from_secs(1);

/// When the watch looks again at a queue that did not answer. The SDK says
/// nothing when it is done.
const AGAIN: Duration = Duration::from_secs(3);

/// How long a command waits for a room's queue before it is refused: a
/// deletion that goes well is done by then.
const ANSWER: Duration = Duration::from_secs(5);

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
    /// unheard, or the queue does not answer. It can be sent again and not
    /// given up, or something that never failed could be dropped.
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
    /// Why it was not sent; `None` where it has not failed and is still on
    /// its way after a long time (D794), so that it can be neither sent again
    /// nor given up.
    pub why: Option<SendFailure>,
    /// Whether the account, or the SDK, sends it again by itself (D320). One
    /// that was refused waits for the user.
    pub retried: bool,
}

/// A room's [`Held`] with what acts on it.
struct Entry {
    held: Held,
    /// The request; `None` where it is [`What::Unknown`] or has not failed.
    request: Option<(OwnedTransactionId, SendHandle)>,
}

/// The last request of a room that failed, and why.
pub(crate) struct Failure {
    txn: OwnedTransactionId,
    why: SendFailure,
}

/// The request a room sends first.
struct First {
    /// Which it is; `None` while the queue does not answer.
    txn: Option<OwnedTransactionId>,
    /// Since when it is on its way, in seconds after the watch began: the
    /// core's answer after the last look.
    since: Option<u64>,
    /// When to look at the room again, unless something is heard before.
    look: Option<Instant>,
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

/// Whether the file of `echo` is still being uploaded. Until then the SDK
/// names it by an address of its own (`media.rs`, `LOCAL_MXC_SERVER_NAME`).
pub(super) fn uploads(echo: &LocalEcho) -> bool {
    let LocalEchoContent::Event {
        serialized_event, ..
    } = &echo.content
    else {
        return false;
    };
    let (content, _) = serialized_event.raw();
    let url = |of: &str| -> Option<String> {
        #[derive(serde::Deserialize)]
        struct Encrypted {
            url: String,
        }
        match of {
            "url" => content.get_field::<String>(of).ok().flatten(),
            _ => content
                .get_field::<Encrypted>(of)
                .ok()
                .flatten()
                .map(|file| file.url),
        }
    };
    ["url", "file"]
        .into_iter()
        .filter_map(url)
        .any(|url| url.starts_with("mxc://send-queue.localhost/"))
}

/// Waits for the queue of `room` to answer, so that a command that asks it
/// something does not hold up the account (D794).
///
/// # Errors
///
/// [`SendError::Busy`] where it does not answer within [`ANSWER`].
pub(crate) async fn answers(room: &Room) -> Result<(), SendError> {
    match timeout(ANSWER, waiting(room)).await {
        // A store that cannot be read is the command's own to say.
        Ok(_read) => Ok(()),
        Err(_elapsed) => Err(SendError::Busy),
    }
}

/// Whether the queue of `room` answers at once.
pub(crate) async fn is_free(room: &Room) -> bool {
    timeout(READ, waiting(room)).await.is_ok()
}

/// Waits until the queue of `room` answers, however long that takes.
pub(crate) async fn freed(room: &Room) {
    let _read = waiting(room).await;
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
            .filter(|entry| entry.held.id == id && entry.held.why.is_some())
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
    client: Client,
    keys: Keys,
    events: mpsc::UnboundedSender<AccountEvent>,
    held: HeldSends,
    looks: mpsc::UnboundedReceiver<Room>,
    /// When the watch began.
    begun: Instant,
    /// The last request of each room that failed.
    failures: HashMap<RoomKey, Failure>,
    /// The rooms whose queue this run has made.
    made: HashSet<RoomKey>,
    /// What each room sends first, where anything waits.
    firsts: HashMap<RoomKey, First>,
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
    /// Follows the send queue of `client` for `held`, and the rooms of
    /// `looks`.
    pub(crate) fn new(
        client: Client,
        keys: Keys,
        events: mpsc::UnboundedSender<AccountEvent>,
        (held, looks): (HeldSends, mpsc::UnboundedReceiver<Room>),
    ) -> Self {
        Self {
            client,
            keys,
            events,
            held,
            looks,
            begun: Instant::now(),
            failures: HashMap::new(),
            made: HashSet::new(),
            firsts: HashMap::new(),
        }
    }

    /// Waits until a room is due to be looked at again, and says which.
    async fn due(firsts: &HashMap<RoomKey, First>) -> RoomKey {
        let next = firsts
            .iter()
            .filter_map(|(room, first)| Some((first.look?, *room)))
            .min_by_key(|(at, _)| *at);
        match next {
            Some((at, room)) => {
                sleep_until(at).await;
                room
            }
            None => std::future::pending().await,
        }
    }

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
                key = Self::due(&self.firsts) => {
                    if let Some(first) = self.firsts.get_mut(&key) {
                        first.look = None;
                    }
                    self.look_at_key(key).await
                }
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
                look: self.holds(room) || self.firsts.contains_key(&room),
                go_on: false,
            },
            // The queue may have been switched off with nothing left in it.
            RoomSendQueueUpdate::NewLocalEvent(_) => Heard {
                look: !self.holds(room),
                go_on: false,
            },
            // An upload that is done is said this way (`upload.rs`).
            RoomSendQueueUpdate::ReplacedLocalEvent { .. } => Heard {
                look: self.firsts.contains_key(&room),
                go_on: false,
            },
            RoomSendQueueUpdate::MediaUpload { .. } => Heard::default(),
        }
    }

    fn holds(&self, room: RoomKey) -> bool {
        self.said(room).is_some()
    }

    /// Looks at every room whose queue this run has made.
    async fn look_at_all(&mut self) -> bool {
        for key in self.made.clone() {
            if !self.look_at_key(key).await {
                return false;
            }
        }
        true
    }

    /// [`Self::look_at`] the room of `key`.
    async fn look_at_key(&mut self, key: RoomKey) -> bool {
        let id = self.keys.room_id(key);
        match id.and_then(|id| self.client.get_room(&id)) {
            Some(room) => self.look_at(&room).await,
            None => true,
        }
    }

    /// Notes that `txn` is what `room` sends first, or that its queue does not
    /// answer. Says whether it is told that this takes long.
    fn first(
        &mut self,
        room: RoomKey,
        txn: Option<OwnedTransactionId>,
        held: Holding,
        uploads: bool,
    ) -> bool {
        let at = Instant::now();
        let now = at.duration_since(self.begun).as_secs();
        let before = self.firsts.get(&room);
        let since = on_its_way(
            before.and_then(|first| first.since),
            Look {
                now,
                held,
                waits: true,
                same: before.is_some_and(|first| first.txn == txn),
                uploads,
            },
        );
        let said = still_tried(since, now);
        let look = match (&txn, since) {
            (None, _) => Some(at + AGAIN),
            (Some(_), Some(since)) if !said => {
                Some(self.begun + Duration::from_secs(since + SLOW_SECS))
            }
            (Some(_), _) => None,
        };
        self.firsts.insert(room, First { txn, since, look });
        said
    }

    /// Says of `room`, whose queue does not answer, that something is still on
    /// its way there, once that has taken long. What was said before stays.
    fn unanswered(&mut self, room: RoomKey) -> bool {
        let long = self.first(room, None, Holding::Nothing, false);
        if self.holds(room) || !long {
            return true;
        }
        self.say(room, Some(takes_long(What::Unknown)))
    }

    /// Has the account say that `entry` holds back `room`, where that is new.
    /// False once nobody listens.
    fn say(&self, room: RoomKey, entry: Option<Entry>) -> bool {
        let held = entry.as_ref().map(|entry| entry.held);
        let before = {
            let mut rooms = self
                .held
                .rooms
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            let before = rooms.remove(&room);
            rooms.extend(entry.map(|entry| (room, entry)));
            before.map(|before| before.held)
        };
        held == before || self.events.send(AccountEvent::Held { room, held }).is_ok()
    }

    /// Reads what holds back `room` and says it where it changed. False
    /// once nobody listens.
    async fn look_at(&mut self, room: &Room) -> bool {
        let key = self.keys.room(room.room_id());
        self.made.insert(key);
        let echoes = match timeout(READ, waiting(room)).await {
            Ok(Ok(echoes)) => echoes,
            // A store that cannot be read says nothing new.
            Ok(Err(_unread)) => return true,
            Err(_elapsed) => return self.unanswered(key),
        };
        let failed = self.failures.get(&key);
        let place = failed.and_then(|f| echoes.iter().position(|e| e.transaction_id == f.txn));
        let refusals: Vec<bool> = echoes.iter().map(|echo| refused(echo).is_some()).collect();
        let on = room.send_queue().is_enabled();
        let holding = held_by(&refusals, place, on);
        let next = echoes.first().map(|echo| echo.transaction_id.clone());
        let long = if let Some(txn) = next {
            self.first(key, Some(txn), holding, echoes.iter().any(uploads))
        } else {
            self.firsts.remove(&key);
            false
        };
        if long {
            let what = echoes.first().map_or(What::Unknown, |echo| read(echo).0);
            let same = self.said(key).filter(|held| held.why.is_none());
            let mut entry = takes_long(what);
            if let Some(same) = same.filter(|same| same.what == what) {
                entry.held.id = same.id;
            }
            return self.say(key, Some(entry));
        }
        let failure = self.failures.get(&key);
        let now = match holding {
            Holding::Nothing => None,
            Holding::Request(i) => echoes.get(i).map(Some),
            Holding::Unknown => Some(None),
        };
        let before = {
            let rooms = &self.held.rooms;
            let rooms = rooms.lock().unwrap_or_else(PoisonError::into_inner);
            rooms.get(&key).map(|entry| {
                let txn = entry.request.as_ref().map(|(txn, _)| txn.clone());
                (entry.held, txn)
            })
        };
        let entry = now.map(|echo| {
            let txn = echo.map(|echo| &echo.transaction_id);
            let id = match &before {
                Some((held, before)) if held.why.is_some() && before.as_ref() == txn => held.id,
                _ => number(),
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
                    why: Some(why),
                    retried,
                },
                request,
            }
        });
        self.say(key, entry)
    }

    /// What the account says holds back `room`.
    fn said(&self, room: RoomKey) -> Option<Held> {
        let rooms = &self.held.rooms;
        let rooms = rooms.lock().unwrap_or_else(PoisonError::into_inner);
        rooms.get(&room).map(|entry| entry.held)
    }
}

/// The next number of a request.
fn number() -> u64 {
    LAST.fetch_add(1, Ordering::Relaxed) + 1
}

/// A request that does `what`, has not failed and takes long.
fn takes_long(what: What) -> Entry {
    Entry {
        held: Held {
            id: number(),
            what,
            why: None,
            retried: true,
        },
        request: None,
    }
}
