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
//! path here ends in one. matrix-sdk 0.20.1 keeps a message whose send
//! failed in the room's queue, and sends it when the queue next runs; a
//! failed send is therefore taken out of the queue before it is answered, or
//! a retry would bring the room the message twice. Whether a queue takes a
//! message, and what each report comes to, is the core's
//! (`kyubi_core::broadcast_queue`, component 91 of
//! [verification.md](../../../../docs/verification.md)); this file waits,
//! converts and calls.

use std::time::Duration;

use kyubi_core::attachment::AttachmentPermit;
use kyubi_core::broadcast::{KeepsOut, keeps_out};
use kyubi_core::broadcast_queue::{
    Admission, End, Failure, Heard, Refusal, Step, Taken, Unsent, Waiting, admit, hear, look,
};
use kyubi_core::egress::NetworkPolicy;
use kyubi_core::gate::{
    CoreGate, RoomPredicate, SendLevel, ServerFacts, ServerRequirement, TransportNeeds, resolve,
};
use kyubi_core::send::{PrivacyRead, SendPermit};
use kyubi_media::Prepared;
use matrix_sdk::ruma::events::Mentions;
use matrix_sdk::ruma::events::room::message::RoomMessageEventContentWithoutRelation;
use matrix_sdk::ruma::{OwnedTransactionId, TransactionId};
use matrix_sdk::send_queue::{
    LocalEcho, LocalEchoContent, RoomSendQueue, RoomSendQueueUpdate, SendHandle,
};
use matrix_sdk::{Client, Room};
use tokio::sync::{broadcast, oneshot};

use super::actor::{Halts, SendError};
use super::attachments::{self, ReviewedFile};
use super::encrypted_state::room_name;
use super::facts::{SendType, room_facts_under};
use super::mentions::DraftText;
use super::room_settings::LookupFor;
use super::rows::{Keys, RoomKey};
use super::send_as::SendAs;
use super::spaces::SpaceRef;
use super::threads::{ThreadError, ThreadKey};
use crate::fault;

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
    /// (`writing.composer.confirm_send`), as the send-as check itself answers for a
    /// send without a confirmation. Nothing is sent.
    Quiet {
        /// The rooms asked about, each for itself or for a thread of it,
        /// whose settings may differ.
        places: Vec<(RoomKey, LookupFor)>,
        /// Answered with those that do not ask.
        done: oneshot::Sender<Vec<(RoomKey, LookupFor)>>,
    },
    /// The message as every account can send it: whom it mentions by this
    /// account's keys, as links (D236). Nothing is sent or requested.
    Carry {
        /// The message, as this account's composer holds it.
        draft: DraftText,
        /// Answered with it.
        done: oneshot::Sender<DraftText>,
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
    /// The text, which may say how it is read (D235); with a file, its
    /// caption, or empty for none.
    pub body: DraftText,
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
    /// The room is kept out of messages to several rooms (D237), or whether
    /// it is could not be read.
    #[error(transparent)]
    KeptOut(#[from] KeptOut),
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
    /// The message may still be in the queue, which may still send it: it
    /// failed and could not be taken out, or its account was told to stop.
    #[error("the message is still queued")]
    StillQueued,
}

/// The setting that keeps a room out of messages to several rooms (D237).
pub const KEEP_OUT: &str = "writing.several_rooms.keep_out";

/// Why the account sends none of a broadcast to a room. The messages name no
/// identifier.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum KeptOut {
    /// The setting is on.
    #[error("the room takes no message to several rooms (writing.several_rooms.keep_out)")]
    Set,
    /// The setting could not be read; nothing was sent.
    #[error("writing.several_rooms.keep_out could not be read")]
    Unread,
}

impl From<KeepsOut> for KeptOut {
    fn from(why: KeepsOut) -> Self {
        match why {
            KeepsOut::Set => Self::Set,
            KeepsOut::Unread => Self::Unread,
        }
    }
}

/// Whether what reading [`KEEP_OUT`] gave lets a broadcast into the room, as
/// the core reads it (BR-19).
///
/// # Errors
///
/// Why it does not.
pub fn lets_in(read: PrivacyRead) -> Result<(), KeptOut> {
    keeps_out(read).map_or(Ok(()), |why| Err(why.into()))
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
    /// Whether the store says it is not, so that neither says that the store
    /// does not know.
    pub clear: bool,
    /// Whether the account may send `m.room.message`.
    pub may_send_message: bool,
    /// Whether the account may send `m.room.encrypted`.
    pub may_send_encrypted: bool,
    /// Whether the account may notify the whole room (`@room`).
    pub may_notify: bool,
    /// Whether the account sends nothing there now: `writing.composer.read_only` is
    /// on for the room, or cannot be read (D350). [`rooms`] leaves it off;
    /// the account's gate fills it in. A thread may have its own value.
    pub read_only: bool,
    /// What reading `writing.several_rooms.keep_out` for the room gave (D237), filled in
    /// with [`Self::read_only`]. What it means, and for which accounts, is
    /// the core's to say. A thread follows its room.
    pub keep_out: PrivacyRead,
    /// Whether it is a space the room is in that keeps it out, and not what
    /// the room's own settings come to (BR-21).
    pub out_by_space: bool,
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
            name: room_name(keys, &room).unwrap_or_default(),
            direct: room.direct_targets_length() != 0,
            space: room.is_space(),
            upgraded: room.is_tombstoned(),
            encrypted: state.is_encrypted(),
            clear: !state.is_encrypted() && !state.is_unknown(),
            may_send_message,
            may_send_encrypted,
            may_notify,
            read_only: false,
            keep_out: PrivacyRead::Absent,
            out_by_space: false,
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
        let (held, updates) = queue.subscribe().await.map_err(|error| {
            fault::failed("broadcast", &error);
            BroadcastError::Queue
        })?;
        match admit(&waiting(&held, None), queue.is_enabled(), again) {
            Admission::Take => {}
            Admission::StartAndTake => queue.set_enabled(true),
            Admission::Refused(Refusal::HeldUp) => return Err(BroadcastError::HeldUp),
            Admission::Refused(Refusal::Stopped) => return Err(BroadcastError::Stopped),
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
        .map_err(|error| {
            fault::failed("broadcast", &error);
            BroadcastError::Queue
        })?;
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
    let handle = attachments::upload(room, None, send, permit, item, Mentions::new()).await?;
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
    /// failed. A message that failed is taken out of the queue, which is
    /// started again where the message's own failure stopped it. Once `stop`
    /// is given, for an account told to stop, the message is left in its
    /// queue for the next start (D232).
    ///
    /// # Errors
    ///
    /// Why the message was not sent, or that it may still go.
    pub async fn outcome(mut self, wait: Duration, stop: &Halts) -> BroadcastOutcome {
        let unsent = match self.followed(wait, stop).await {
            Followed::Ended(end) => return told(&end),
            Followed::TakeOut(unsent) => unsent,
        };
        self.taken_out(unsent, stop).await
    }

    /// Takes the message out of its queue, and gives the outcome.
    async fn taken_out(self, unsent: Unsent, stop: &Halts) -> BroadcastOutcome {
        let taken = match self.handle.abort().await {
            Ok(true) => Taken::Out,
            Ok(false) => Taken::Gone,
            Err(_refused) => Taken::Refused,
        };
        let settled = unsent.settle(taken, !stop.given());
        if settled.restart {
            self.queue.set_enabled(true);
        }
        told(&settled.end)
    }

    /// Asks the core about each report of the queue, and about what the
    /// queue holds whenever a report may have been missed, until it says
    /// what follows. One may have been missed before the message was queued:
    /// the queue was read before it was listened to.
    async fn followed(&mut self, wait: Duration, stop: &Halts) -> Followed {
        let transaction = self.handle.transaction_id().to_owned();
        let mut elapsed = std::pin::pin!(tokio::time::sleep(wait));
        let mut owes_a_look = true;
        loop {
            let step = tokio::select! {
                biased;
                () = stop.wait() => hear(Heard::Stopping),
                step = self.met(&transaction, &mut owes_a_look) => step,
                () = &mut elapsed => hear(Heard::Elapsed),
            };
            // The signal is given before the account's queues are switched
            // off, so a queue found stopped by that is not a failure's.
            let step = if stop.given() {
                hear(Heard::Stopping)
            } else {
                step
            };
            match step {
                Step::Wait => {}
                Step::Ended(end) => return Followed::Ended(end),
                Step::TakeOut(unsent) => return Followed::TakeOut(unsent),
            }
        }
    }

    /// The next step: a look at the queue where one is owed and no report
    /// waits to be read, and else the next report. Cancel safe.
    async fn met(&mut self, transaction: &TransactionId, owes_a_look: &mut bool) -> Step {
        if *owes_a_look && self.updates.is_empty() {
            let (step, pending) = self.looked(transaction).await;
            *owes_a_look = pending;
            return step;
        }
        match self.updates.recv().await {
            Ok(update) => hear(heard(&update, transaction, self.queue.is_enabled())),
            Err(broadcast::error::RecvError::Lagged(_)) => {
                *owes_a_look = true;
                Step::Wait
            }
            Err(broadcast::error::RecvError::Closed) => hear(Heard::Lost),
        }
    }

    /// Reads the queue, then whether it runs, then whether a report came
    /// meanwhile, and asks the core. With whether one did: the look is then
    /// still owed.
    async fn looked(&self, transaction: &TransactionId) -> (Step, bool) {
        let Ok((held, _updates)) = self.queue.subscribe().await else {
            return (hear(Heard::Lost), false);
        };
        let held = waiting(&held, Some(transaction));
        let enabled = self.queue.is_enabled();
        let pending = !self.updates.is_empty();
        (look(&held, enabled, pending), pending)
    }
}

/// What ended the wait for a message: the core's [`Step`] without the wait.
enum Followed {
    Ended(End),
    TakeOut(Unsent),
}

/// The messages a queue holds, as the core reads them. `own` is the
/// transaction of the message asked about, or none before it is queued.
fn waiting(held: &[LocalEcho], own: Option<&TransactionId>) -> Vec<Waiting> {
    held.iter()
        .map(|echo| Waiting {
            own: own.is_some_and(|own| &*echo.transaction_id == own),
            failed: match &echo.content {
                LocalEchoContent::Event { send_error, .. }
                | LocalEchoContent::Redaction { send_error, .. } => send_error.is_some(),
                LocalEchoContent::React { .. } => false,
            },
        })
        .collect()
}

/// One report of the queue as the core reads it, for the message queued as
/// `transaction`. `enabled` is whether the queue runs now.
fn heard(update: &RoomSendQueueUpdate, transaction: &TransactionId, enabled: bool) -> Heard {
    let own = |id: &OwnedTransactionId| &**id == transaction;
    match update {
        RoomSendQueueUpdate::SentEvent { transaction_id, .. } => Heard::Sent {
            own: own(transaction_id),
        },
        RoomSendQueueUpdate::CancelledLocalEvent { transaction_id } => Heard::Cancelled {
            own: own(transaction_id),
        },
        RoomSendQueueUpdate::SendError { transaction_id, .. } => Heard::Failed {
            own: own(transaction_id),
            enabled,
        },
        RoomSendQueueUpdate::NewLocalEvent(_)
        | RoomSendQueueUpdate::ReplacedLocalEvent { .. }
        | RoomSendQueueUpdate::RetryEvent { .. }
        | RoomSendQueueUpdate::MediaUpload { .. } => Heard::Other,
    }
}

/// An end as a [`BroadcastSend`] is answered with it.
fn told(end: &End) -> BroadcastOutcome {
    match end {
        End::Sent => Ok(()),
        End::Cancelled => Err(BroadcastError::Cancelled),
        End::StillQueued => Err(BroadcastError::StillQueued),
        End::Failed(removed) => Err(match removed.why() {
            Failure::NotSent => BroadcastError::NotSent,
            Failure::HeldUp => BroadcastError::HeldUp,
            Failure::Stopped => BroadcastError::Stopped,
            Failure::Lost => BroadcastError::Queue,
            Failure::NoAnswer => BroadcastError::NoAnswer,
        }),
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

    use matrix_sdk::Room;
    use matrix_sdk::ruma::events::AnyMessageLikeEventContent;
    use matrix_sdk::ruma::events::room::message::RoomMessageEventContent;
    use matrix_sdk::ruma::{event_id, room_id};
    use matrix_sdk::test_utils::mocks::MatrixMockServer;
    use serde_json::json;

    use super::{BroadcastError, End, Followed, Halts, Queued, Ready, SEND_WAIT, Step, file_wait};

    fn text(body: &str) -> AnyMessageLikeEventContent {
        AnyMessageLikeEventContent::RoomMessage(RoomMessageEventContent::text_plain(body))
    }

    /// A joined room on `server`, which takes what it is sent if `takes`,
    /// and else answers "too many requests"; and a message in its queue.
    async fn queued(server: &MatrixMockServer, takes: bool) -> (Room, Queued) {
        let client = server.client_builder().build().await;
        server.mock_room_state_encryption().plain().mount().await;
        let send = server.mock_room_send();
        let mock = if takes {
            send.ok(event_id!("$sent:hs.test"))
        } else {
            send.respond_with_code_and_json(
                429,
                json!({ "errcode": "M_LIMIT_EXCEEDED", "error": "slow", "retry_after_ms": 10 }),
            )
        };
        mock.mount().await;
        let room = server
            .sync_joined_room(&client, room_id!("!den:hs.test"))
            .await;
        let ready = Ready::of(&room, false).await.expect("the queue runs");
        let handle = ready.queue.send(text("hello")).await.expect("queued");
        (room, ready.queued(handle))
    }

    /// Whether the account stops is read again when the message has been
    /// taken out: its queue, which its own failure stopped, is started
    /// again for a running account alone (BQ-5, B186).
    #[tokio::test(flavor = "multi_thread")]
    async fn a_stop_while_a_message_is_taken_out_starts_no_queue() {
        for stops in [false, true] {
            let server = MatrixMockServer::new().await;
            let (room, mut queued) = queued(&server, false).await;
            let stop = Halts::default();
            let Followed::TakeOut(unsent) = queued.followed(SEND_WAIT, &stop).await else {
                panic!("the send failed");
            };
            assert!(!room.send_queue().is_enabled(), "its failure stopped it");
            if stops {
                stop.own.give();
            }
            let told = queued.taken_out(unsent, &stop).await;
            assert!(matches!(told, Err(BroadcastError::NotSent)), "{told:?}");
            assert_eq!(room.send_queue().is_enabled(), !stops);
        }
    }

    /// Missed reports call for a look at the queue, and so does the moment
    /// before the message was queued: here nobody tells the wait that the
    /// message was sent, and the queue no longer holds it.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_look_finds_what_no_report_told() {
        let server = MatrixMockServer::new().await;
        let (room, mut queued) = queued(&server, true).await;
        let queue = room.send_queue();
        while !queue.subscribe().await.expect("the queue").0.is_empty() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        queue.set_enabled(false);
        for n in 0..40 {
            let _handle = queue.send(text(&format!("later {n}"))).await;
        }
        let transaction = queued.handle.transaction_id().to_owned();
        let mut owes_a_look = false;
        let step = queued.met(&transaction, &mut owes_a_look).await;
        assert!(matches!(step, Step::Wait));
        assert!(owes_a_look, "reports were missed");

        queued.updates = queued.updates.resubscribe();
        let ended = queued.followed(SEND_WAIT, &Halts::default()).await;
        assert!(matches!(ended, Followed::Ended(End::Sent)));
    }

    /// A file's wait is longer than all the tries the SDK gives its upload,
    /// whatever its size.
    #[test]
    fn a_large_file_has_longer_to_arrive() {
        let minutes = |n: u64| Duration::from_secs(n * 60);
        assert_eq!(file_wait(0), minutes(15) + SEND_WAIT);
        assert_eq!(file_wait(75_000_000), minutes(30) + SEND_WAIT);
        assert!(file_wait(usize::MAX) >= file_wait(75_000_000));
    }
}
