// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The account's share of sending one message to several rooms
//! ([D132](../../../../docs/architecture.md#decision-records),
//! [D231](../../../../docs/architecture.md#decision-records)): what the
//! picker needs to know of the account's rooms, and one message at a time
//! to one room or thread, answered once the server has it or it failed.
//!
//! Which rooms are offered, whether to ask and what is sent next are the
//! core's (`kyubi_core::broadcast`); the run that asks each account for its
//! next send is `kyubi-ui`'s. An actor sees single sends and never learns
//! that they belong together, nor of the other accounts.
//!
//! **Ending.** The core's run waits for an outcome of every send, so every
//! path here ends in one: the queue's report, a queue that is stopped or
//! held up by an earlier message, reports missed by lagging, and a bound on
//! the wait. matrix-sdk 0.20.1 keeps a message whose send failed in the
//! room's queue, and sends it when the queue next runs; a failed send is
//! therefore taken out of the queue before it is answered, or a retry would
//! bring the room the message twice.

use std::time::Duration;

use kyubi_core::attachment::AttachmentPermit;
use kyubi_core::egress::NetworkPolicy;
use kyubi_core::gate::{
    CoreGate, RoomPredicate, SendLevel, ServerFacts, ServerRequirement, TransportNeeds, resolve,
};
use kyubi_core::send::SendPermit;
use kyubi_media::Prepared;
use matrix_sdk::ruma::events::room::message::RoomMessageEventContentWithoutRelation;
use matrix_sdk::ruma::{OwnedTransactionId, TransactionId};
use matrix_sdk::send_queue::{
    LocalEcho, LocalEchoContent, RoomSendQueue, RoomSendQueueUpdate, SendHandle,
};
use matrix_sdk::{Client, Room};
use tokio::sync::{broadcast, oneshot};

use super::actor::SendError;
use super::attachments::{self, ReviewedFile};
use super::facts::{SendType, room_facts_under};
use super::room_settings::LookupFor;
use super::rows::{Keys, RoomKey};
use super::send_as::SendAs;
use super::spaces::SpaceRef;
use super::threads::{ThreadError, ThreadKey};

/// How long a send may go without an outcome. The SDK gives up on a request
/// far sooner (its short retry); this ends a run whose report never comes,
/// such as one the SDK's store failed to note.
pub const SEND_WAIT: Duration = Duration::from_secs(300);

/// How long the send of a file of `len` bytes may go without an outcome. The
/// SDK gives one try of an upload five minutes, or a second for each 125 kB
/// where that is longer, and tries three times (matrix-sdk 0.20.1,
/// `Media::reasonable_upload_timeout`, `RequestConfig::short_retry`).
#[must_use]
pub fn file_wait(len: usize) -> Duration {
    let len = u64::try_from(len).unwrap_or(u64::MAX);
    let once = Duration::from_secs((len / 125_000).clamp(300, 86_400));
    once * 3 + SEND_WAIT
}

/// A command of a broadcast to one account.
#[derive(Debug)]
pub enum BroadcastCommand {
    /// The rooms the account has joined, with what decides whether each can
    /// receive. Read from the account's store; nothing is requested.
    Rooms {
        /// Answered with the rooms.
        done: oneshot::Sender<Vec<BroadcastRoom>>,
    },
    /// Which of `places` do not ask before a send from this account now
    /// (`composer.confirm_send`), as the send-as check itself answers for a
    /// send without a confirmation. Nothing is sent.
    Quiet {
        /// The rooms asked about, each for itself or for a thread of it,
        /// whose settings may differ.
        places: Vec<(RoomKey, LookupFor)>,
        /// Answered with those that do not ask.
        done: oneshot::Sender<Vec<(RoomKey, LookupFor)>>,
    },
    /// Send one message to one room or open thread, under the send-as
    /// check, and answer when the server has it or it failed.
    Send(BroadcastSend),
}

/// One message to one room or thread.
#[derive(Debug)]
pub struct BroadcastSend {
    /// The account, and the user's confirmation where one was given.
    pub send_as: SendAs,
    /// The room. Its timeline need not be open.
    pub room: RoomKey,
    /// The thread the message replies in; its timeline must be open.
    pub thread: Option<ThreadKey>,
    /// The text; with a file, its caption, or empty for none.
    pub body: String,
    /// The file the user reviewed, if one is sent (D232).
    pub file: Option<ReviewedFile>,
    /// Whether the user asked for this send again after it failed, which
    /// also starts a queue that an earlier failure stopped.
    pub again: bool,
    /// Answered when the server has the message or it failed.
    pub done: oneshot::Sender<BroadcastOutcome>,
}

/// What a [`BroadcastSend`] is answered with.
pub type BroadcastOutcome = Result<(), BroadcastError>;

/// Why a message of a broadcast did not go out.
#[derive(Debug, thiserror::Error)]
pub enum BroadcastError {
    /// The send-as check or the room's settings refused it.
    #[error(transparent)]
    Refused(#[from] SendError),
    /// The thread refused it.
    #[error(transparent)]
    Thread(#[from] ThreadError),
    /// An earlier failure stopped the room's queue.
    #[error("the room's queue is stopped")]
    Stopped,
    /// An earlier message of the room could not be sent and holds up the
    /// ones after it.
    #[error("an earlier message holds up the room's queue")]
    HeldUp,
    /// The room's queue did not take the message.
    #[error("the message could not be queued")]
    Queue,
    /// The server did not take the message, or could not be reached.
    #[error("the message was not sent")]
    NotSent,
    /// The message was taken back before it was sent.
    #[error("the message was cancelled")]
    Cancelled,
    /// Nothing was heard of the message in [`SEND_WAIT`].
    #[error("no answer came")]
    NoAnswer,
    /// The message failed and could not be taken out of the queue, which
    /// may still send it.
    #[error("the message failed and is still queued")]
    StillQueued,
}

/// A joined room as the picker is told of it. `Debug` prints no name.
#[derive(Clone)]
pub struct BroadcastRoom {
    /// The room's handle, equal across the accounts that know the room.
    pub handle: SpaceRef,
    /// The room's key in this account's interner.
    pub room: RoomKey,
    /// Its display name, as the room list shows it.
    pub name: String,
    /// Whether it is a direct message.
    pub direct: bool,
    /// Whether it is a space.
    pub space: bool,
    /// Whether it has been replaced by another room.
    pub upgraded: bool,
    /// Whether the store says it is encrypted.
    pub encrypted: bool,
    /// Whether the account may send `m.room.message`.
    pub may_send_message: bool,
    /// Whether the account may send `m.room.encrypted`.
    pub may_send_encrypted: bool,
    /// Whether the account may notify the whole room (`@room`).
    pub may_notify: bool,
    /// Whether the account sends nothing there now: `composer.read_only` is
    /// on for the room, or cannot be read (D350). [`rooms`] leaves it off;
    /// the account's gate fills it in. A thread may have its own value.
    pub read_only: bool,
}

impl std::fmt::Debug for BroadcastRoom {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BroadcastRoom")
            .field("room", &self.room)
            .field("space", &self.space)
            .finish_non_exhaustive()
    }
}

/// The name `@room`'s level stands under among a room's send levels. It is
/// no event type.
const NOTIFY_ROOM: &str = "@room";

/// The gate that asks one thing: whether the account may send `event_type`
/// in a room (GT-6).
fn may_send(event_type: &str) -> CoreGate {
    CoreGate {
        server: ServerRequirement::ClientOnly { stable_since: None },
        capability: None,
        transport: TransportNeeds::HttpOnly,
        room: Some(RoomPredicate::CanSend(event_type.to_owned())),
    }
}

/// The rooms this account has joined, from its store alone. Whether it may
/// send in one is the core's to say, from the room's levels (GT-6); so is
/// whether it may notify the room, whose level the same rule compares.
///
/// A room whose encryption the store does not know yet is given the lower
/// of its two send levels, since either type may be what the server sees.
pub async fn rooms(client: &Client, keys: &Keys) -> Vec<BroadcastRoom> {
    let server = ServerFacts {
        versions: Vec::new(),
        unstable_features: Vec::new(),
        capabilities: Vec::new(),
        policy: NetworkPolicy::Direct,
    };
    let types = ["m.room.message", "m.room.encrypted"];
    let gates = [types[0], types[1], NOTIFY_ROOM].map(may_send);
    let types = types.map(|event_type| SendType {
        event_type: event_type.to_owned(),
        state: false,
    });
    let mut found = Vec::new();
    for room in client.joined_rooms() {
        let key = keys.room(room.room_id());
        let Some(handle) = SpaceRef::of(keys, key) else {
            continue;
        };
        let levels = room.power_levels_or_default().await;
        let mut facts = room_facts_under(&room, &types, &levels).to_core();
        facts.levels.push(SendLevel {
            event_type: NOTIFY_ROOM.to_owned(),
            state: false,
            level: i64::from(levels.notifications.room),
        });
        let [message, sealed, may_notify] = gates
            .each_ref()
            .map(|gate| resolve(gate, true, &server, Some(&facts)).active);
        let state = room.encryption_state();
        let (may_send_message, may_send_encrypted) = if state.is_unknown() {
            (message && sealed, message && sealed)
        } else {
            (message, sealed)
        };
        found.push(BroadcastRoom {
            handle,
            room: key,
            name: room
                .cached_display_name()
                .map_or_else(String::new, |name| name.to_string()),
            direct: room.direct_targets_length() != 0,
            space: room.is_space(),
            upgraded: room.is_tombstoned(),
            encrypted: state.is_encrypted(),
            may_send_message,
            may_send_encrypted,
            may_notify,
            read_only: false,
        });
    }
    found
}

/// A room's queue, ready for one message of a broadcast, with its reports
/// from here on.
#[derive(Debug)]
pub(crate) struct Ready {
    queue: RoomSendQueue,
    updates: broadcast::Receiver<RoomSendQueueUpdate>,
}

impl Ready {
    /// Listens to `room`'s queue, before anything is queued, so no report
    /// is missed. A queue that is stopped, or held up by a message that
    /// failed, would never report on a new one: it is refused, unless
    /// `again` starts a stopped one.
    pub(crate) async fn of(room: &Room, again: bool) -> Result<Self, BroadcastError> {
        let queue = room.send_queue();
        let (waiting, updates) = queue
            .subscribe()
            .await
            .map_err(|_refused| BroadcastError::Queue)?;
        if admitted(waiting.iter().any(failed), queue.is_enabled(), again)? {
            queue.set_enabled(true);
        }
        Ok(Self { queue, updates })
    }

    /// The message `handle` names, which this queue has taken.
    pub(crate) fn queued(self, handle: SendHandle) -> Queued {
        Queued {
            queue: self.queue,
            updates: self.updates,
            handle,
        }
    }
}

/// Queues `message` in the room of `permit`, taken by value (SA-7), and
/// gives what to wait on for its outcome.
///
/// # Errors
///
/// [`BroadcastError`], with nothing queued.
pub async fn queue(
    _permit: SendPermit,
    room: &Room,
    message: RoomMessageEventContentWithoutRelation,
    again: bool,
) -> Result<Queued, BroadcastError> {
    let ready = Ready::of(room, again).await?;
    let handle = ready
        .queue
        .send(message.with_relation(None).into())
        .await
        .map_err(|_refused| BroadcastError::Queue)?;
    Ok(ready.queued(handle))
}

/// Queues the upload of `item` and its message in the room of `send`, under
/// `permit`, as [`queue`] does a text.
///
/// # Errors
///
/// [`BroadcastError`], with nothing queued.
pub async fn queue_file(
    send: SendPermit,
    room: &Room,
    permit: AttachmentPermit,
    item: &Prepared,
    again: bool,
) -> Result<Queued, BroadcastError> {
    let ready = Ready::of(room, again).await?;
    let handle = attachments::upload(room, None, send, permit, item).await?;
    Ok(ready.queued(handle))
}

/// A message of a broadcast in its room's queue.
#[derive(Debug)]
pub struct Queued {
    queue: RoomSendQueue,
    updates: broadcast::Receiver<RoomSendQueueUpdate>,
    handle: SendHandle,
}

impl Queued {
    /// Waits, `wait` at most, until the server has the message or it
    /// failed. A message that failed is taken out of the queue. Where its
    /// own failure stopped the queue, the queue is started again: nothing
    /// that failed is left in it, and later messages of the room would
    /// otherwise wait behind a stop the user never saw.
    ///
    /// # Errors
    ///
    /// Why the message was not sent.
    pub async fn outcome(mut self, wait: Duration) -> BroadcastOutcome {
        let transaction = self.handle.transaction_id().to_owned();
        let heard = tokio::time::timeout(wait, self.heard(&transaction)).await;
        let failure = match heard {
            Ok(Ok(())) => return Ok(()),
            // It is no longer in the queue.
            Ok(Err(BroadcastError::Cancelled)) => return Err(BroadcastError::Cancelled),
            Ok(Err(failure)) => failure,
            Err(_elapsed) => BroadcastError::NoAnswer,
        };
        let taken = self.handle.abort().await.ok();
        let (outcome, restart) = ended(failure, taken, self.queue.is_enabled());
        if restart {
            self.queue.set_enabled(true);
        }
        outcome
    }

    /// Follows the queue's reports until one settles the message.
    async fn heard(&mut self, transaction: &TransactionId) -> BroadcastOutcome {
        // Stopped since it was looked at, by a message before this one
        // whose report came before this queue was listened to.
        if !self.queue.is_enabled() && self.updates.is_empty() {
            return Err(BroadcastError::Stopped);
        }
        loop {
            let settled = match self.updates.recv().await {
                Ok(update) => settled(&update, transaction),
                Err(broadcast::error::RecvError::Lagged(_)) => self.missed(transaction).await?,
                Err(broadcast::error::RecvError::Closed) => Some(Err(BroadcastError::Queue)),
            };
            if let Some(outcome) = settled {
                return outcome;
            }
        }
    }

    /// After missed reports, what the queue itself says of the message, and
    /// a new place in its reports.
    async fn missed(
        &mut self,
        transaction: &TransactionId,
    ) -> Result<Option<BroadcastOutcome>, BroadcastError> {
        let (waiting, updates) = self
            .queue
            .subscribe()
            .await
            .map_err(|_refused| BroadcastError::Queue)?;
        self.updates = updates;
        Ok(standing(&waiting, self.queue.is_enabled(), transaction))
    }
}

/// Whether a room's queue takes a message of a broadcast, and if it does,
/// whether it is started first. `held` is whether a message in it failed
/// for good, and `again` whether the user asked for the send once more.
fn admitted(held: bool, enabled: bool, again: bool) -> Result<bool, BroadcastError> {
    if held {
        Err(BroadcastError::HeldUp)
    } else if enabled {
        Ok(false)
    } else if again {
        Ok(true)
    } else {
        Err(BroadcastError::Stopped)
    }
}

/// What a send that failed with `failure` comes to, and whether the queue
/// is started again. `taken` is whether the message was still in the queue
/// and was taken out of it, or none where the store refused.
fn ended(failure: BroadcastError, taken: Option<bool>, enabled: bool) -> (BroadcastOutcome, bool) {
    match taken {
        // The queue no longer has it: the server took it after all.
        Some(false) => (Ok(()), false),
        Some(true) => {
            let restart = matches!(failure, BroadcastError::NotSent) && !enabled;
            (Err(failure), restart)
        }
        None => (Err(BroadcastError::StillQueued), false),
    }
}

/// Whether a message in the queue failed for good and holds up the queue.
fn failed(echo: &LocalEcho) -> bool {
    match &echo.content {
        LocalEchoContent::Event { send_error, .. }
        | LocalEchoContent::Redaction { send_error, .. } => send_error.is_some(),
        LocalEchoContent::React { .. } => false,
    }
}

/// What one report of the room's queue settles about the message queued as
/// `transaction`; `None` while it says nothing about it. A failure of
/// another message stops the queue or holds it up, so this one would wait
/// for as long as that lasts.
fn settled(update: &RoomSendQueueUpdate, transaction: &TransactionId) -> Option<BroadcastOutcome> {
    let ours = |id: &OwnedTransactionId| &**id == transaction;
    match update {
        RoomSendQueueUpdate::SentEvent { transaction_id, .. } if ours(transaction_id) => {
            Some(Ok(()))
        }
        RoomSendQueueUpdate::CancelledLocalEvent { transaction_id } if ours(transaction_id) => {
            Some(Err(BroadcastError::Cancelled))
        }
        RoomSendQueueUpdate::SendError { transaction_id, .. } if ours(transaction_id) => {
            Some(Err(BroadcastError::NotSent))
        }
        RoomSendQueueUpdate::SendError { .. } => Some(Err(BroadcastError::HeldUp)),
        _ => None,
    }
}

/// What the queue's contents settle about the message queued as
/// `transaction`, where reports were missed. One the queue no longer holds
/// has been sent.
fn standing(
    waiting: &[LocalEcho],
    enabled: bool,
    transaction: &TransactionId,
) -> Option<BroadcastOutcome> {
    let Some(own) = waiting
        .iter()
        .find(|echo| &*echo.transaction_id == transaction)
    else {
        return Some(Ok(()));
    };
    if failed(own) {
        Some(Err(BroadcastError::NotSent))
    } else if waiting.iter().any(failed) {
        Some(Err(BroadcastError::HeldUp))
    } else if enabled {
        None
    } else {
        Some(Err(BroadcastError::Stopped))
    }
}

/// The channel a [`BroadcastSend`] is answered on, so a caller needs no
/// tokio of its own to make one; also for the other two commands.
pub fn reply<T>() -> (oneshot::Sender<T>, oneshot::Receiver<T>) {
    oneshot::channel()
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{BroadcastError, SEND_WAIT, admitted, ended, file_wait};

    /// A file's wait is longer than all the tries the SDK gives its upload,
    /// whatever its size.
    #[test]
    fn a_large_file_has_longer_to_arrive() {
        let minutes = |n: u64| Duration::from_secs(n * 60);
        assert_eq!(file_wait(0), minutes(15) + SEND_WAIT);
        assert_eq!(file_wait(75_000_000), minutes(30) + SEND_WAIT);
        assert!(file_wait(usize::MAX) >= file_wait(75_000_000));
    }

    /// A held-up queue is refused even when the user asks again, and a
    /// stopped one is started only then.
    #[test]
    fn a_queue_is_started_only_by_the_user() {
        for (enabled, again) in [(false, false), (false, true), (true, false), (true, true)] {
            let held = admitted(true, enabled, again);
            assert!(matches!(held, Err(BroadcastError::HeldUp)));
        }
        assert!(matches!(admitted(false, true, false), Ok(false)));
        assert!(matches!(admitted(false, true, true), Ok(false)));
        assert!(matches!(admitted(false, false, true), Ok(true)));
        let stopped = admitted(false, false, false);
        assert!(matches!(stopped, Err(BroadcastError::Stopped)));
    }

    /// A message the store would not give back is reported as still queued,
    /// and its queue is left as it is. A queue is started again only after
    /// its own message stopped it.
    #[test]
    fn a_failed_send_says_what_became_of_its_message() {
        let stuck = ended(BroadcastError::NotSent, None, false);
        assert!(matches!(stuck, (Err(BroadcastError::StillQueued), false)));
        let late = ended(BroadcastError::NoAnswer, None, true);
        assert!(matches!(late, (Err(BroadcastError::StillQueued), false)));
        assert!(matches!(
            ended(BroadcastError::NoAnswer, Some(false), true),
            (Ok(()), false)
        ));
        assert!(matches!(
            ended(BroadcastError::NotSent, Some(true), false),
            (Err(BroadcastError::NotSent), true)
        ));
        assert!(matches!(
            ended(BroadcastError::HeldUp, Some(true), false),
            (Err(BroadcastError::HeldUp), false)
        ));
    }
}
