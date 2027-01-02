// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! How far the account's uploads are
//! ([D1365](../../../../docs/architecture.md#decision-records)).
//!
//! A file waits in its room's send queue, which uploads it and then sends
//! the message that shows it (matrix-sdk 0.21, `send_queue/upload.rs`). The
//! queue keeps it over a restart and tries it again. This follows the queue
//! of every room and says how much of each file is sent, whatever is open,
//! so that Tasks can list it. It steers nothing but a cancel: what goes out
//! when stays the queue's (D1360).
//!
//! How much is sent is told to those alone who listen to the room's own
//! queue, and everything else to the account's. So a room is listened to
//! while it has a file on its way.
//!
//! What an earlier run left is found once the queues were switched on
//! ([`Uploads::look`]), since reading a room's queue starts it (D320).

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use matrix_sdk::ruma::{OwnedTransactionId, RoomId};
use matrix_sdk::send_queue::{LocalEcho, LocalEchoContent, RoomSendQueueUpdate, SendHandle};
use matrix_sdk::{Client, Room};
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::{broadcast, mpsc, oneshot};
use tokio::task::{AbortHandle, JoinSet};
use tokio::time::{Instant, timeout};

use super::actor::AccountEvent;
use super::held;
use super::rows::{Keys, RoomKey, SendFailure};

/// How often a file on its way is told of at most, but for how it ends.
const TOLD_EVERY: Duration = Duration::from_millis(250);

/// How long a room's queue is waited for, which takes no request.
const READ: Duration = Duration::from_secs(1);

/// The number of the upload that was given one last, in all accounts: an
/// account that starts again gives none a second time.
static LAST: AtomicU64 = AtomicU64::new(0);

/// How an upload stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UploadStands {
    /// It is on its way, or waits for what its room sends before it.
    Going,
    /// It failed on the way and is tried again by itself (D320).
    Waits,
    /// The homeserver refused it, and it waits for the user in its room.
    Refused(SendFailure),
    /// The homeserver has the file. Its message follows.
    Done,
    /// It was taken back.
    Cancelled,
    /// It is over, and how was missed.
    Gone,
}

/// An upload, as it stands now.
#[derive(Clone, PartialEq, Eq)]
pub struct UploadNow {
    /// Its number in this run.
    pub id: u64,
    /// The room it goes to.
    pub room: RoomKey,
    /// The file's name as it is sent.
    pub name: String,
    /// How many bytes are sent.
    pub sent: u64,
    /// Of how many, a picture's small copy among them; 0 where that is not
    /// known.
    pub bytes: u64,
    /// How it stands.
    pub stands: UploadStands,
}

/// Without the file's name.
impl fmt::Debug for UploadNow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("UploadNow")
            .field("id", &self.id)
            .field("stands", &self.stands)
            .finish_non_exhaustive()
    }
}

/// What the follower is asked.
enum Ask {
    /// Look for what an earlier run left.
    Look,
    /// Take this one back.
    Cancel(u64),
    /// Say when no cancel is on its way any more.
    Settle(oneshot::Sender<()>),
}

/// What the actor asks the [`Follower`] with.
#[derive(Clone)]
pub(super) struct Uploads {
    asks: mpsc::UnboundedSender<Ask>,
}

impl Uploads {
    /// The queues were switched on: what an earlier run left goes on.
    pub(super) fn look(&self) {
        let _gone = self.asks.send(Ask::Look);
    }

    /// Takes upload `id` back. One that is over stays as it is.
    pub(super) fn cancel(&self, id: u64) {
        let _gone = self.asks.send(Ask::Cancel(id));
    }

    /// Waits until each cancel asked for so far is carried out: one that a
    /// stop cuts off would be lost, and its file go out at the next start.
    pub(super) async fn settle(&self) {
        let (done, settled) = oneshot::channel();
        if self.asks.send(Ask::Settle(done)).is_ok() {
            let _gone = settled.await;
        }
    }
}

/// An upload that is not over.
struct Upload {
    now: UploadNow,
    handle: SendHandle,
    /// Whether the user takes it back. What came of that says how it ends.
    cancels: bool,
    /// When it was last told of.
    told: Instant,
}

/// How much of the file of an event is sent.
struct Progress {
    of: OwnedTransactionId,
    sent: u64,
    bytes: u64,
}

/// Follows the send queue of one account's client.
pub(super) struct Follower {
    client: Client,
    keys: Keys,
    events: mpsc::UnboundedSender<AccountEvent>,
    asks: mpsc::UnboundedReceiver<Ask>,
    /// By the transaction of the event that shows it.
    uploads: HashMap<OwnedTransactionId, Upload>,
    /// The rooms that are listened to.
    rooms: HashMap<RoomKey, AbortHandle>,
    listeners: JoinSet<()>,
    /// Whether the queues were switched on.
    looked: bool,
    /// The cancels on their way: each answers whether its message is taken
    /// back, or nothing where the store failed.
    cancels: JoinSet<(OwnedTransactionId, Option<bool>)>,
    progress: (
        mpsc::UnboundedSender<Progress>,
        mpsc::UnboundedReceiver<Progress>,
    ),
}

/// The fields of a message with a file that are read here.
#[derive(serde::Deserialize)]
struct FileMessage {
    body: Option<String>,
    filename: Option<String>,
    info: Option<Info>,
}

#[derive(serde::Deserialize)]
struct Info {
    size: Option<u64>,
}

/// The name of the file that `echo` uploads and its size, and what takes it
/// back; `None` for anything that uploads nothing.
fn file_of(echo: &LocalEcho) -> Option<(String, u64, &SendHandle)> {
    let LocalEchoContent::Event {
        serialized_event,
        send_handle,
        ..
    } = &echo.content
    else {
        return None;
    };
    if !held::uploads(echo) {
        return None;
    }
    let (content, _) = serialized_event.raw();
    let message = content.deserialize_as_unchecked::<FileMessage>().ok()?;
    let name = message.filename.or(message.body).unwrap_or_default();
    let bytes = message.info.and_then(|info| info.size).unwrap_or_default();
    Some((name, bytes, send_handle))
}

/// Passes on how much of the files of a room is sent.
async fn listen(
    mut updates: broadcast::Receiver<RoomSendQueueUpdate>,
    told: mpsc::UnboundedSender<Progress>,
) {
    loop {
        match updates.recv().await {
            Ok(RoomSendQueueUpdate::MediaUpload {
                related_to,
                progress,
                ..
            }) => {
                let count = |bytes: usize| u64::try_from(bytes).unwrap_or(u64::MAX);
                let progress = Progress {
                    of: related_to,
                    sent: count(progress.current),
                    bytes: count(progress.total),
                };
                if told.send(progress).is_err() {
                    return;
                }
            }
            // The next one says all that the missed ones did.
            Ok(_) | Err(RecvError::Lagged(_)) => {}
            Err(RecvError::Closed) => return,
        }
    }
}

impl Follower {
    /// The follower of `client`, not started yet, and what asks it.
    pub(super) fn new(
        client: Client,
        keys: Keys,
        events: mpsc::UnboundedSender<AccountEvent>,
    ) -> (Self, Uploads) {
        let (asks, asked) = mpsc::unbounded_channel();
        let follower = Self {
            client,
            keys,
            events,
            asks: asked,
            uploads: HashMap::new(),
            rooms: HashMap::new(),
            listeners: JoinSet::new(),
            looked: false,
            cancels: JoinSet::new(),
            progress: mpsc::unbounded_channel(),
        };
        (follower, Uploads { asks })
    }

    /// Runs until the client or the actor is gone.
    pub(super) async fn run(mut self) {
        let queue = self.client.send_queue();
        queue.enable_upload_progress(true);
        let mut updates = queue.subscribe();
        loop {
            tokio::select! {
                // What a cancel is about is known by then.
                biased;
                update = updates.recv() => match update {
                    Ok(update) => self.heard(&update.room_id, update.update).await,
                    Err(RecvError::Lagged(_)) => self.look_again().await,
                    Err(RecvError::Closed) => return,
                },
                Some(ended) = self.cancels.join_next() => self.cancelled(ended.ok()).await,
                ask = self.asks.recv() => match ask {
                    Some(Ask::Look) => {
                        self.looked = true;
                        self.look().await;
                    }
                    Some(Ask::Cancel(id)) => self.cancel(id),
                    Some(Ask::Settle(done)) => {
                        while let Some(ended) = self.cancels.join_next().await {
                            self.cancelled(ended.ok()).await;
                        }
                        let _gone = done.send(());
                    }
                    None => return,
                },
                Some(progress) = self.progress.1.recv() => self.moved(&progress),
            }
        }
    }

    /// Carries out what an update of the queue of `room` says of an upload.
    async fn heard(&mut self, room: &RoomId, update: RoomSendQueueUpdate) {
        match update {
            RoomSendQueueUpdate::NewLocalEvent(echo) => {
                if let Some(room) = self.client.get_room(room) {
                    self.begun(&room, &echo).await;
                }
            }
            RoomSendQueueUpdate::SendError {
                transaction_id,
                error,
                is_recoverable,
            } => {
                let stands = if is_recoverable {
                    UploadStands::Waits
                } else {
                    UploadStands::Refused(SendFailure::of(&error))
                };
                self.stands(&transaction_id, stands);
            }
            RoomSendQueueUpdate::RetryEvent { transaction_id } => {
                self.stands(&transaction_id, UploadStands::Going);
            }
            RoomSendQueueUpdate::CancelledLocalEvent { transaction_id } => {
                self.over(&transaction_id, UploadStands::Cancelled);
            }
            // The event names the file by the homeserver's address now.
            RoomSendQueueUpdate::ReplacedLocalEvent { transaction_id, .. }
            | RoomSendQueueUpdate::SentEvent { transaction_id, .. } => {
                // A cancel may still take its message back.
                if !self.uploads.get(&transaction_id).is_some_and(|u| u.cancels) {
                    self.over(&transaction_id, UploadStands::Done);
                }
            }
            RoomSendQueueUpdate::MediaUpload { .. } => {}
        }
    }

    /// Notes what `echo` uploads to `room`, if anything.
    async fn begun(&mut self, room: &Room, echo: &LocalEcho) {
        let Some((name, bytes, handle)) = file_of(echo) else {
            return;
        };
        let key = self.keys.room(room.room_id());
        let refused = held::refused(echo);
        if let Some(known) = self.uploads.get(&echo.transaction_id) {
            // That it was refused may have been missed.
            let was = matches!(known.now.stands, UploadStands::Refused(_));
            if let Some(why) = refused.filter(|_| !was) {
                self.stands(&echo.transaction_id, UploadStands::Refused(why));
            }
            return self.listens(room, key).await;
        }
        let now = UploadNow {
            id: LAST.fetch_add(1, Ordering::Relaxed) + 1,
            room: key,
            name,
            sent: 0,
            bytes,
            stands: refused.map_or(UploadStands::Going, UploadStands::Refused),
        };
        self.tell(&now);
        let upload = Upload {
            now,
            handle: handle.clone(),
            cancels: false,
            told: Instant::now(),
        };
        self.uploads.insert(echo.transaction_id.clone(), upload);
        self.listens(room, key).await;
    }

    /// Listens to `room`, `key` here, for how much is sent.
    async fn listens(&mut self, room: &Room, key: RoomKey) {
        if !self.rooms.contains_key(&key)
            && let Ok(Ok((_echoes, updates))) = timeout(READ, room.send_queue().subscribe()).await
        {
            let listener = listen(updates, self.progress.0.clone());
            self.rooms.insert(key, self.listeners.spawn(listener));
        }
    }

    /// Notes how much is sent. One that waited goes on with that.
    fn moved(&mut self, progress: &Progress) {
        let Some(upload) = self.uploads.get_mut(&progress.of) else {
            return;
        };
        let waited = upload.now.stands != UploadStands::Going;
        upload.now.stands = UploadStands::Going;
        upload.now.sent = progress.sent;
        if progress.bytes > 0 {
            upload.now.bytes = progress.bytes;
        }
        // The homeserver may take its time once it has all of it.
        let all = upload.now.sent >= upload.now.bytes;
        if waited || all || upload.told.elapsed() >= TOLD_EVERY {
            upload.told = Instant::now();
            let now = upload.now.clone();
            self.tell(&now);
        }
    }

    /// The upload of `of` stands so now, and is not over.
    fn stands(&mut self, of: &OwnedTransactionId, stands: UploadStands) {
        if let Some(upload) = self.uploads.get_mut(of) {
            upload.now.stands = stands;
            let now = upload.now.clone();
            self.tell(&now);
        }
    }

    /// The upload of `of` has ended so.
    fn over(&mut self, of: &OwnedTransactionId, stands: UploadStands) {
        let Some(Upload { mut now, .. }) = self.uploads.remove(of) else {
            return;
        };
        now.stands = stands;
        self.tell(&now);
        if !self
            .uploads
            .values()
            .any(|other| other.now.room == now.room)
            && let Some(listener) = self.rooms.remove(&now.room)
        {
            listener.abort();
            while self.listeners.try_join_next().is_some() {}
        }
    }

    /// Looks for the uploads that an earlier run left.
    async fn look(&mut self) {
        let store = self.client.state_store();
        let rooms = store.load_rooms_with_unsent_requests().await;
        for id in rooms.unwrap_or_default() {
            let Some(room) = self.client.get_room(&id) else {
                continue;
            };
            let read = timeout(READ, room.send_queue().subscribe()).await;
            let Ok(Ok((echoes, _updates))) = read else {
                continue;
            };
            for echo in &echoes {
                self.begun(&room, echo).await;
            }
        }
    }

    /// Updates were missed: what no queue uploads any more is over. Before
    /// the queues were switched on only those are read that have a file on
    /// its way, and so run already.
    async fn look_again(&mut self) {
        if self.looked {
            self.look().await;
        }
        let rooms: HashSet<RoomKey> = self.uploads.values().map(|u| u.now.room).collect();
        for key in rooms {
            let room = self.keys.room_id(key);
            let Some(room) = room.and_then(|id| self.client.get_room(&id)) else {
                continue;
            };
            let read = timeout(READ, room.send_queue().subscribe()).await;
            let Ok(Ok((echoes, _updates))) = read else {
                continue;
            };
            for echo in &echoes {
                self.begun(&room, echo).await;
            }
            let gone: Vec<OwnedTransactionId> = self
                .uploads
                .iter()
                .filter(|(of, upload)| {
                    upload.now.room == key
                        && !upload.cancels
                        && !echoes
                            .iter()
                            .any(|echo| echo.transaction_id == **of && file_of(echo).is_some())
                })
                .map(|(of, _)| of.clone())
                .collect();
            for of in gone {
                self.over(&of, UploadStands::Gone);
            }
        }
    }

    /// Takes upload `id` back, which may wait for what its queue is at
    /// (D794). A message that is on its way by then is deleted once it is
    /// sent.
    fn cancel(&mut self, id: u64) {
        let upload = self
            .uploads
            .iter_mut()
            .find(|(_, upload)| upload.now.id == id && !upload.cancels);
        if let Some((of, upload)) = upload {
            upload.cancels = true;
            let (of, handle) = (of.clone(), upload.handle.clone());
            self.cancels.spawn(async move {
                let taken = handle.abort().await.ok();
                (of, taken)
            });
        }
    }

    /// A cancel ended so; `None` is one that was cut off.
    async fn cancelled(&mut self, ended: Option<(OwnedTransactionId, Option<bool>)>) {
        let Some((of, taken)) = ended else {
            return;
        };
        match taken {
            Some(true) => self.over(&of, UploadStands::Cancelled),
            // Its message was sent before.
            Some(false) => self.over(&of, UploadStands::Done),
            // The SDK takes it from the queue before it cleans up, so what the
            // queue has now says what came of it.
            None => {
                if let Some(upload) = self.uploads.get_mut(&of) {
                    upload.cancels = false;
                    self.look_again().await;
                }
            }
        }
    }

    fn tell(&self, now: &UploadNow) {
        let _gone = self.events.send(AccountEvent::Upload(now.clone()));
    }
}
