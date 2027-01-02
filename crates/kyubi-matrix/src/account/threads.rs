// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Threads in the account actor: thread timelines, the thread list, thread
//! subscriptions, threaded read receipts and per-thread unread counts
//! ([features-and-mscs.md, Threads](../../../docs/features-and-mscs.md#threads)).
//!
//! The UI sends [`ThreadCommand`]s inside `Command::Threads` and drains
//! [`ThreadEvent`]s from `AccountEvent::Threads`. Every value it sees is
//! kyubi-owned: a thread is a [`ThreadKey`], interned here from the room
//! and the root's event ID, which never leave the actor. What a thread is
//! as plain data, [`ThreadInfo`], converts into the core's
//! `kyubi_core::thread_rules::ThreadFacts`; whether it counts, notifies or
//! is listed is the core's answer (D15, TH-1 to TH-12), asked by the UI.
//!
//! This file is SDK glue and conversion (D18): it awaits SDK calls and
//! converts what they return. The one thing it keeps of its own is the
//! account's *thread memory*: which threads the user took part in and
//! which mentioned the user. The SDK keeps unread counts only, and a
//! mention stops being unread once read, while TH-2 needs "mentioned at
//! any time" (D53). The memory is a custom value in the account's SDK
//! state store, under a key that names no identifier, sealed with the
//! account's store key, because matrix-sdk-sqlite keeps custom values as
//! given; it is never logged.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use eyeball_im::VectorDiff;
use futures_util::{FutureExt as _, StreamExt as _};
use kyubi_core::attachment::AttachmentPermit;
use kyubi_core::key_pool::{RowAction, needs_confirmation};
use kyubi_core::levels::everyone::{RoomMentions, own_mentions};
use kyubi_core::levels::quoted::less_quoted;
use kyubi_core::notify::SharedEvent;
use kyubi_core::send::{ReceiptGoes, SendPermit};
use kyubi_core::thread_rules::{Subscription, ThreadFacts, UnreadCounts};
use matrix_sdk::event_cache::ThreadEventCache;
use matrix_sdk::room::reply::{EnforceThread, Reply};
use matrix_sdk::ruma::events::Mentions;
use matrix_sdk::ruma::events::relation::RelationType;
use matrix_sdk::ruma::events::room::message::{
    AddMentions, ReplyWithinThread, RoomMessageEventContentWithoutRelation,
};
use matrix_sdk::ruma::events::sticker::StickerEventContent;
use matrix_sdk::ruma::{EventId, OwnedEventId, OwnedRoomId, OwnedUserId, RoomId, UserId};
use matrix_sdk::send_queue::SendHandle;
use matrix_sdk::{Client, Room};
use matrix_sdk_base::read_receipts::ReadReceipts;
use matrix_sdk_base::store::ThreadSubscriptionStatus;
use matrix_sdk_ui::timeline::thread_list_service::{
    ThreadListItem, ThreadListItemEvent, ThreadListPaginationState, ThreadListService,
};
use matrix_sdk_ui::timeline::{
    Profile, Timeline, TimelineBuilder, TimelineDetails, TimelineEventItemId, TimelineFocus,
    TimelineItem, TimelineReadReceiptTracking,
};
use serde::{Deserialize, Serialize};
use tokio::sync::{Mutex, mpsc, oneshot};
use tokio::task::{JoinHandle, JoinSet};
use tracing::Instrument as _;

use super::actor::{AccountEvent, Busy, BusyGuard, PAGE, PageAnswer, SendError, goes_first};
use super::attachments::{Reviewed, upload};
use super::bots::Invocation;
use super::edits::RightsWatch;
use super::everyone::{self, MentionMarks, Part};
use super::history::Loads;
use super::levels::Levels;
use super::long_messages::Composed;
use super::mentions::DraftText;
use super::own_reads;
use super::polls::PollWatch;
use super::quotes::{HeldReply, LatestReply};
use super::readers::{MemberChanges, ReadBy, next_members};
use super::receipts::{Receiving, of_thread};
use super::room_settings::{LookupFor, RoomSettingsLookups};
use super::rows::{
    self, Keys, Person, ReplyPreview, RoomKey, RootSummary, RowThread, TimelineRow, quoted,
};
use super::send_as::{SendAs, Target};
use super::waits::WaitsFor;
use crate::fault::{self, Cause, Fault};
use crate::key_pool::{self, Seat};
use crate::log_events;
use crate::storage::sealed::{Purpose, open, seal};
use crate::storage::{AcctId, StoreKey};

/// A thread, as the UI names it: an interned key for (room, root event),
/// never the root's event ID.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ThreadKey(pub u64);

/// The row keys of a thread timeline are made in a key space of their own:
/// matrix-sdk-ui numbers each timeline's items from 0, so a thread
/// timeline's items would otherwise share keys with its room's.
const THREAD_ROW_SPACE: u64 = 1 << 40;

/// How many of a thread's newest messages its opening loads.
const FIRST_PAGE: u16 = 30;

/// The generation the row keys of the `opened`th thread timeline are made
/// with, in the thread timelines' own key space. No two have the same, nor
/// has one that is built again (B614).
pub(super) const fn generation(opened: u64) -> u64 {
    THREAD_ROW_SPACE + opened
}

/// Whether `generation` is a thread timeline's.
pub(super) const fn is_thread(generation: u64) -> bool {
    generation & !(THREAD_ROW_SPACE - 1) == THREAD_ROW_SPACE
}

/// What is known of one thread, as plain data: the core's inputs
/// (`ThreadFacts`), and nothing that names it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ThreadInfo {
    /// The account's subscription to it (MSC4306), or `Unavailable` where
    /// the account does not use subscriptions.
    pub subscription: Subscription,
    /// Whether the user started the thread or replied in it.
    pub participated: bool,
    /// Whether someone mentioned the user in it, at any time (D53).
    pub mentioned: bool,
    /// Its unread counts (MSC3773).
    pub counts: Counts,
}

/// The unread counts of a room outside its threads, or of a thread.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Counts {
    /// As matrix-sdk has them, every mention of the room (`@room`) counted, but
    /// for the mentions that a message only quotes (D509).
    pub unread: UnreadCounts,
    /// How many of the mentions are to everyone in the room alone (D506).
    pub everyone: u64,
}

impl Counts {
    /// Nothing unread.
    pub const NONE: Self = Self {
        unread: UnreadCounts {
            messages: 0,
            notifications: 0,
            mentions: 0,
        },
        everyone: 0,
    };

    /// The counts where `@room` counts as `setting` (NL-11).
    #[must_use]
    pub fn by(self, setting: RoomMentions) -> UnreadCounts {
        UnreadCounts {
            mentions: own_mentions(setting, self.unread.mentions, self.everyone),
            ..self.unread
        }
    }
}

impl ThreadInfo {
    /// The core's facts of the thread, in a room where `@room` counts as
    /// `setting`.
    pub fn facts(&self, setting: RoomMentions) -> ThreadFacts {
        ThreadFacts {
            subscription: self.subscription,
            participated: self.participated,
            mentioned: self.mentioned,
            counts: self.counts.by(setting),
        }
    }
}

impl std::fmt::Debug for ThreadInfo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ThreadInfo")
            .field("subscription", &subscription_name(self.subscription))
            .field("participated", &self.participated)
            .field("mentioned", &self.mentioned)
            .field("unread", &self.counts.unread.messages)
            .field("notifications", &self.counts.unread.notifications)
            .field("mentions", &self.counts.unread.mentions)
            .field("everyone", &self.counts.everyone)
            .finish()
    }
}

/// The written-out name of a subscription state, for logs and snapshots.
pub fn subscription_name(subscription: Subscription) -> &'static str {
    match subscription {
        Subscription::Unavailable => "unavailable",
        Subscription::Unknown => "unknown",
        Subscription::Unsubscribed => "unsubscribed",
        Subscription::Subscribed => "subscribed",
    }
}

/// One thread of the thread list (glossary: *entry*).
#[derive(Clone, PartialEq, Eq)]
pub struct ThreadEntry {
    /// The thread.
    pub thread: ThreadKey,
    /// Who sent the root.
    pub root: Person,
    /// The root's text, or empty for an event without one.
    pub root_body: String,
    /// The latest reply on one line, as a quote shows a message (D1250), if
    /// the server summarised one.
    pub latest: Option<ReplyPreview>,
    /// How many replies the thread has.
    pub replies: u32,
    /// When the thread was last active: the latest reply's time, else the
    /// root's, in milliseconds since the Unix epoch.
    pub last_activity: u64,
    /// What is known of it.
    pub info: ThreadInfo,
}

impl std::fmt::Debug for ThreadEntry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ThreadEntry")
            .field("thread", &self.thread)
            .field("replies", &self.replies)
            .field("info", &self.info)
            .finish_non_exhaustive()
    }
}

/// How the thread list's paging stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Paging {
    /// A page is being loaded.
    Loading,
    /// No page is loading; `end` says whether the last page is loaded.
    Idle {
        /// Whether every thread is listed.
        end: bool,
    },
}

/// A change of a room's thread list.
#[derive(Debug)]
pub enum ListUpdate {
    /// The list was asked for, and is loaded from its first page: nothing
    /// sent of the room's list before holds any more.
    Opened,
    /// Its entries changed.
    Entries(Vec<VectorDiff<ThreadEntry>>),
    /// Its paging changed.
    Paging(Paging),
    /// The room's main timeline's unread counts, read again: the room
    /// badge's other input (TH-6).
    Main(Counts),
    /// A page could not be loaded.
    Failed,
}

/// What the actor tells the UI about threads.
#[derive(Debug)]
pub enum ThreadEvent {
    /// An open thread timeline changed.
    Timeline {
        /// The room.
        room: RoomKey,
        /// The thread.
        thread: ThreadKey,
        /// The changes, in order.
        diffs: Vec<VectorDiff<TimelineRow>>,
    },
    /// What is known of an open thread, when it opens and when it changes.
    Info {
        /// The room.
        room: RoomKey,
        /// The thread.
        thread: ThreadKey,
        /// Its root's sender and text, for the panel's header.
        root: Option<(Person, String)>,
        /// The facts.
        info: ThreadInfo,
    },
    /// A room's open thread list changed.
    List {
        /// The room.
        room: RoomKey,
        /// What changed.
        update: ListUpdate,
    },
}

/// Why a thread command failed. The messages name no identifier.
#[derive(Debug, thiserror::Error)]
pub enum ThreadError {
    /// The key names no thread, or no room, the account knows.
    #[error("the account knows no such thread")]
    Unknown,
    /// The thread's timeline is not open.
    #[error("the thread's timeline is not open")]
    NotOpen,
    /// The account does not use thread subscriptions (TH-11).
    #[error("thread subscriptions are not available on this account")]
    Unavailable,
    /// The SDK or the server refused.
    #[error("the request failed")]
    Request(#[source] Box<matrix_sdk::Error>),
    /// The send queue refused the message.
    #[error("the message could not be queued")]
    Queue(#[source] Box<matrix_sdk_ui::timeline::Error>),
    /// The send-as check gave no permit for the send
    /// ([`super::send_as`]): it was refused, or `writing.composer.confirm_send`
    /// asks the user first ([`SendError::ConfirmSend`]).
    #[error(transparent)]
    SendAs(SendError),
    /// The send reached the thread path without the send-as check's
    /// permit; only the actor asks for one.
    #[error("the send was not checked")]
    NoPermit,
    /// The thread's root was decrypted with another account's keys, and
    /// replying to it asks the user first: the core's `needs_confirmation`
    /// (KS-24, D46). The reply carried no confirmation.
    #[error(
        "replying to this thread asks first: its root was decrypted with another account's keys"
    )]
    NeedsConfirmation,

    /// The actor has stopped.
    #[error("the account is not connected")]
    Gone,
}

/// What is sent in a thread.
#[derive(Debug)]
pub enum ThreadMessage {
    /// A message, made of the text the user wrote.
    Text(Box<RoomMessageEventContentWithoutRelation>),
    /// A file the user reviewed, under its permit.
    File(AttachmentPermit, Reviewed, Mentions),
    /// A sticker.
    Sticker(Box<StickerEventContent>),
    /// A bot's command, as a message or without one.
    Command(Invocation),
}

impl ThreadMessage {
    /// What `composed` is sent to a thread of `room` as, a file under the
    /// core's permit for it.
    pub(crate) fn of(composed: Composed, acct: AcctId, room: RoomKey) -> Result<Self, SendError> {
        match composed {
            Composed::Message(message) => Ok(Self::Text(message)),
            Composed::File(file) => {
                let (permit, item, mentions) = file.permit(acct, room)?;
                Ok(Self::File(permit, item, mentions))
            }
        }
    }
}

impl From<RoomMessageEventContentWithoutRelation> for ThreadMessage {
    fn from(message: RoomMessageEventContentWithoutRelation) -> Self {
        Self::Text(Box::new(message))
    }
}

impl ThreadError {
    fn name(&self) -> &'static str {
        match self {
            Self::Unknown => "unknown",
            Self::NotOpen => "not_open",
            Self::Unavailable => "unavailable",
            Self::Request(_) => "request",
            Self::Queue(_) => "queue",
            Self::SendAs(_) => "send_as",
            Self::NoPermit => "no_permit",
            Self::NeedsConfirmation => "needs_confirmation",

            Self::Gone => "gone",
        }
    }
}

/// What a thread command is answered with.
pub type ThreadOutcome = Result<(), ThreadError>;

impl ThreadCommand {
    /// What the send-as check reads of a command that sends: its account,
    /// its room and its relation's context. `None` for every other.
    pub fn send_check(&self) -> Option<(SendAs, RoomKey, Option<Target>)> {
        match self {
            Self::Send {
                send_as,
                target,
                room,
                ..
            } => Some((*send_as, *room, Some(*target))),
            _ => None,
        }
    }

    /// The room and the text of a command that sends one.
    pub(crate) fn message(&self) -> Option<(RoomKey, &DraftText)> {
        match self {
            Self::Send { room, body, .. } => Some((*room, body)),
            _ => None,
        }
    }

    /// Answers a sending command the send-as check gave no permit.
    pub fn refuse(self, refusal: SendError) {
        self.refuse_with(ThreadError::SendAs(refusal));
    }

    /// Answers a sending command with why nothing was sent.
    pub(crate) fn refuse_with(self, error: ThreadError) {
        if let Self::Send { done, .. } = self {
            let _answered = done.send(logged("thread_send", Err(error)));
        }
    }
}

/// A thread command from the UI.
#[derive(Debug)]
pub enum ThreadCommand {
    /// Whether the room timelines hide thread replies
    /// (`TimelineFocus::Live { hide_threaded_events }`): the threads
    /// module's account-level resolution, which its hook sends. The actor
    /// builds a timeline that is open already again where this changes.
    HideThreaded {
        /// Hide them.
        hide: bool,
    },
    /// The threads module's room resolution for `room`, which its hook
    /// sends: whether the module is active there, or `None` once no panel
    /// shows the room and the gate holds no answer for it. The
    /// notification task reads it (`super::notify::ThreadsActive`, NT-13).
    RoomActive {
        /// The room.
        room: RoomKey,
        /// Whether the module is active there; `None` drops the answer.
        active: Option<bool>,
    },
    /// Open a thread's timeline and stream its rows, with its facts.
    Open {
        /// The room.
        room: RoomKey,
        /// The thread.
        thread: ThreadKey,
    },
    /// Close a thread's timeline.
    Close {
        /// The room.
        room: RoomKey,
        /// The thread.
        thread: ThreadKey,
    },
    /// Load one page of an open thread's older messages. The actor answers
    /// it through `Threads::page`, on a task of its own.
    Page {
        /// The room.
        room: RoomKey,
        /// The thread.
        thread: ThreadKey,
        /// Answered when the page is loaded, or could not be.
        done: oneshot::Sender<PageAnswer>,
    },
    /// Send a plain-text reply in an open thread: the SDK adds the
    /// `m.thread` relation and the fallback for unthreaded clients. The
    /// actor asks the send-as check first (`super::send_as`), with the
    /// thread panel's context as the relation's. A root the key pool
    /// decrypted with another account's keys is refused unless
    /// `confirmed`: the core's `needs_confirmation` (KS-24).
    Send {
        /// The thread panel's account, and the user's confirmation.
        send_as: SendAs,
        /// The thread panel's context, where the thread's root is.
        target: Target,
        /// The room.
        room: RoomKey,
        /// The thread.
        thread: ThreadKey,
        /// The text, and whom it mentions.
        body: DraftText,
        /// Whether the user confirmed replying to a root the key pool
        /// decrypted (D46).
        confirmed: bool,
        /// Answered when queued.
        done: oneshot::Sender<ThreadOutcome>,
    },
    /// Send a threaded read receipt on an open thread's latest event
    /// (MSC3771): the receipt's thread follows the timeline's focus. The
    /// actor reads `privacy.activity.read_receipts` for the thread's room, its
    /// `[thread]` blocks included, and the core says from that whether the
    /// receipt is public, private or kept here (SA-9, D522).
    MarkRead {
        /// The room.
        room: RoomKey,
        /// The thread.
        thread: ThreadKey,
        /// Answered when sent, or when there was nothing to mark.
        done: oneshot::Sender<ThreadOutcome>,
    },
    /// Subscribe to or unsubscribe from a thread by hand (MSC4306).
    SetSubscription {
        /// The room.
        room: RoomKey,
        /// The thread.
        thread: ThreadKey,
        /// Subscribe, or unsubscribe.
        subscribed: bool,
        /// Answered when the server took it.
        done: oneshot::Sender<ThreadOutcome>,
    },
    /// Open a room's thread list and load its first page.
    OpenList {
        /// The room.
        room: RoomKey,
    },
    /// Load the next page of an open thread list.
    Paginate {
        /// The room.
        room: RoomKey,
    },
    /// Close a room's thread list.
    CloseList {
        /// The room.
        room: RoomKey,
    },
    /// Find the thread a row of the room's open timeline belongs to, or
    /// would root.
    Resolve {
        /// The room.
        room: RoomKey,
        /// The row.
        row: rows::RowKey,
        /// Answered with the thread, or `None` for a row that is not a sent
        /// event in the open timeline.
        done: oneshot::Sender<Option<ThreadKey>>,
    },
    /// Find the thread of a root the profile's interner numbered, as a
    /// message of the inbox names it (D430).
    Find {
        /// The room.
        room: RoomKey,
        /// The root.
        root: SharedEvent,
        /// Answered with the thread, or `None` where the account does not
        /// know the root as an event of that room.
        done: oneshot::Sender<Option<ThreadKey>>,
    },
}

/// The per-process interner of threads.
#[derive(Clone, Default)]
pub(crate) struct ThreadKeys {
    inner: Arc<std::sync::Mutex<ThreadKeysInner>>,
}

#[derive(Default)]
struct ThreadKeysInner {
    keys: HashMap<(OwnedRoomId, OwnedEventId), ThreadKey>,
    ids: HashMap<ThreadKey, (OwnedRoomId, OwnedEventId)>,
    next: u64,
}

impl ThreadKeys {
    /// The key of the thread rooted at `root` in `room`, made on first
    /// sight.
    pub(crate) fn key(&self, room: &OwnedRoomId, root: &OwnedEventId) -> ThreadKey {
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let id = (room.clone(), root.clone());
        if let Some(key) = inner.keys.get(&id) {
            return *key;
        }
        inner.next += 1;
        let key = ThreadKey(inner.next);
        inner.keys.insert(id.clone(), key);
        inner.ids.insert(key, id);
        key
    }

    /// The root a key names, if it was made here.
    pub(crate) fn root(&self, key: ThreadKey) -> Option<(OwnedRoomId, OwnedEventId)> {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .ids
            .get(&key)
            .cloned()
    }
}

/// The state-store key of the thread memory. It names no identifier, and
/// not the client.
const MEMORY_KEY: &[u8] = b"threads.memory.v1";

/// What the account remembers of one thread.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Remembered {
    /// The user started the thread or replied in it.
    #[serde(default, rename = "p")]
    participated: bool,
    /// Someone mentioned the user in it.
    #[serde(default, rename = "m")]
    mentioned: bool,
}

/// The thread memory: per room, per root, what was seen. Kept sealed in
/// the account's SDK state store.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Memory {
    #[serde(default)]
    rooms: BTreeMap<String, BTreeMap<String, Remembered>>,
}

/// The thread memory, shared by the actor's thread tasks.
#[derive(Clone)]
pub(crate) struct ThreadMemory {
    client: Client,
    /// The account's store key, which seals the memory: the SDK keeps
    /// custom values unencrypted.
    key: Arc<StoreKey>,
    memory: Arc<Mutex<Option<Memory>>>,
    /// What `@room` counts as in each room (D506); `None` for a mention
    /// everywhere.
    levels: Option<Levels>,
    /// Whether the client counts threads apart from their room.
    threaded: bool,
}

impl ThreadMemory {
    pub(crate) fn new(client: Client, key: Arc<StoreKey>) -> Self {
        Self {
            client,
            key,
            memory: Arc::new(Mutex::new(None)),
            levels: None,
            threaded: true,
        }
    }

    /// The unread counts that `receipts` holds of a part of `room`, and how
    /// many of the mentions are to everyone alone (D506).
    async fn counts(&self, room: &Room, part: Part<'_>, receipts: &ReadReceipts) -> Counts {
        let not_own = everyone::count(room, part, receipts).await;
        Counts {
            unread: UnreadCounts {
                messages: receipts.num_unread,
                notifications: receipts.num_notifications,
                mentions: less_quoted(receipts.num_mentions, not_own.quoted),
            },
            everyone: not_own.everyone,
        }
    }

    /// Those of `room` outside its threads, but for encrypted state (D1096).
    async fn main_counts(&self, room: &Room) -> Counts {
        let part = Part::Room {
            threaded: self.threaded,
        };
        let not_own = everyone::count(room, part, &room.read_receipts()).await;
        let unread = own_reads::room_counts(room).await;
        Counts {
            unread: UnreadCounts {
                mentions: less_quoted(unread.mentions, not_own.quoted),
                ..unread
            },
            everyone: not_own.everyone,
        }
    }

    /// What `@room` counts as in `room`.
    async fn room_mentions(&self, room: &Room) -> RoomMentions {
        match &self.levels {
            Some(levels) => levels.mentions(room).await,
            None => RoomMentions::Mention,
        }
    }

    /// What is remembered of a thread. A store that cannot be read
    /// remembers nothing; the next write tries again.
    async fn get(&self, room: &OwnedRoomId, root: &OwnedEventId) -> Remembered {
        let mut guard = self.memory.lock().await;
        let memory = self.loaded(&mut guard).await;
        memory
            .rooms
            .get(room.as_str())
            .and_then(|r| r.get(root.as_str()))
            .copied()
            .unwrap_or_default()
    }

    /// Notes what was seen of a thread: a fact once true stays true. Writes
    /// the store only when something new was learnt.
    async fn note(&self, room: &OwnedRoomId, root: &OwnedEventId, seen: Remembered) -> Remembered {
        let mut guard = self.memory.lock().await;
        let memory = self.loaded(&mut guard).await;
        let held = memory
            .rooms
            .entry(room.as_str().to_owned())
            .or_default()
            .entry(root.as_str().to_owned())
            .or_default();
        let before = *held;
        held.participated |= seen.participated;
        held.mentioned |= seen.mentioned;
        let after = *held;
        if after != before {
            let sealed = serde_json::to_vec(&*memory)
                .ok()
                .and_then(|json| seal(self.key.as_bytes(), Purpose::ThreadMemory, &json).ok());
            let why = match sealed {
                Some(bytes) => {
                    let store = self.client.state_store();
                    let written = store.set_custom_value(MEMORY_KEY, bytes).await;
                    written.err().map(|error| Fault::of(&error).why)
                }
                None => Some("not_sealed"),
            };
            let written = why.is_none();
            log_events::ended!(
                written, debug | warn,
                name: log_events::ACCOUNT_THREAD_MEMORY,
                written,
                why
            );
        }
        after
    }

    async fn loaded<'a>(&self, guard: &'a mut Option<Memory>) -> &'a mut Memory {
        if guard.is_none() {
            let read = self
                .client
                .state_store()
                .get_custom_value(MEMORY_KEY)
                .await
                .ok()
                .flatten()
                .and_then(|bytes| open(self.key.as_bytes(), Purpose::ThreadMemory, &bytes).ok())
                .and_then(|json| serde_json::from_slice::<Memory>(&json).ok());
            *guard = Some(read.unwrap_or_default());
        }
        guard.get_or_insert_with(Memory::default)
    }
}

/// An open thread timeline.
struct OpenThread {
    timeline: Arc<Timeline>,
    /// What its rows' keys are made with.
    generation: u64,
    forward: JoinHandle<()>,
}

/// An open thread list.
struct OpenList {
    /// Its forwarder, the one writer of its entries and paging.
    task: JoinHandle<()>,
    /// Asks the forwarder for the next page.
    pages: mpsc::UnboundedSender<()>,
}

/// The actor's thread state. Public so tests can drive it against a mock
/// server without a running actor.
pub struct Threads {
    client: Client,
    keys: Keys,
    ids: ThreadKeys,
    memory: ThreadMemory,
    events: mpsc::UnboundedSender<AccountEvent>,
    hide: bool,
    /// `hide`, shared with the notification task (`super::notify`).
    active: super::notify::ThreadsActive,
    timelines: HashMap<(RoomKey, ThreadKey), OpenThread>,
    /// The pages of older messages being loaded, and the receipts the user
    /// asked for being sent: what the homeserver may be slow to answer.
    pages: JoinSet<()>,
    /// Noted in when the user loads messages here.
    loads: Loads,
    /// How many thread timelines were built.
    opened: u64,
    lists: HashMap<RoomKey, OpenList>,
    /// The poll relations a thread timeline's poll row carries, as the
    /// room timelines' rows carry them.
    polls: Option<PollWatch>,
    /// The account's seat in the key pool (D46), which a thread timeline's
    /// rows are marked from, as a room timeline's are.
    seat: Option<Seat>,
    /// The account's `acct-id` and its room-scope settings route (D54);
    /// `None` reads nothing, so no receipt is sent.
    settings: Option<(String, RoomSettingsLookups)>,
    /// The profile's interner, by which the UI names a thread's root.
    numbers: Option<super::notify::ProfileIds>,
    news: Option<own_reads::KeptNews>,
    /// The account's counter of what is under way.
    busy: Busy,
}

impl Threads {
    /// The thread state of the account whose client is `client`, its
    /// interner `keys`, its event sender `events` and its store key `key`,
    /// which seals the thread memory.
    pub fn new(
        client: Client,
        keys: Keys,
        events: mpsc::UnboundedSender<AccountEvent>,
        key: Arc<StoreKey>,
    ) -> Self {
        Self {
            memory: ThreadMemory::new(client.clone(), key),
            client,
            keys,
            ids: ThreadKeys::default(),
            events,
            hide: false,
            active: super::notify::ThreadsActive::default(),
            timelines: HashMap::new(),
            pages: JoinSet::new(),
            loads: Loads::default(),
            opened: 0,
            lists: HashMap::new(),
            polls: None,
            seat: None,
            settings: None,
            numbers: None,
            news: None,
            busy: Busy::default(),
        }
    }

    /// Notes in `loads` when the user loads messages here.
    #[must_use]
    pub(super) fn with_loads(mut self, loads: Loads) -> Self {
        self.loads = loads;
        self
    }

    /// Reads the settings a thread's receipt follows through `lookups`, for
    /// the account `acct`.
    #[must_use]
    pub fn with_settings(mut self, acct: AcctId, lookups: Option<RoomSettingsLookups>) -> Self {
        self.settings = lookups.map(|l| (acct.to_string(), l));
        self
    }

    /// Reads what `@room` counts as in each room from `levels` (D506).
    /// `threaded` says whether the client counts threads apart.
    #[must_use]
    pub(crate) fn with_levels(mut self, levels: Levels, threaded: bool) -> Self {
        self.memory.levels = Some(levels);
        self.memory.threaded = threaded;
        self
    }

    /// Marks the thread timelines' rows from the account's seat in the key
    /// pool, and tells it which rows its own client cannot decrypt.
    #[must_use]
    pub(crate) fn with_seat(mut self, seat: Option<Seat>) -> Self {
        self.seat = seat;
        self
    }

    /// Goes on with the thread interner of the account's last actor (D541).
    #[must_use]
    pub(crate) fn with_ids(mut self, ids: ThreadKeys) -> Self {
        self.ids = ids;
        self
    }

    /// The account's thread interner, which a saved layout's threads are
    /// named and found through (`super::saved`).
    pub(crate) fn ids(&self) -> &ThreadKeys {
        &self.ids
    }

    /// Tells `news` of what is read without a receipt.
    #[must_use]
    pub fn with_kept(mut self, news: Option<own_reads::KeptNews>) -> Self {
        self.news = news;
        self
    }

    /// Finds threads by the roots `numbers` numbered.
    #[must_use]
    pub fn with_numbers(mut self, numbers: Option<super::notify::ProfileIds>) -> Self {
        self.numbers = numbers;
        self
    }

    /// Gives the thread timelines' poll rows their relations from `polls`,
    /// the actor's poll store.
    #[must_use]
    pub fn with_polls(mut self, polls: PollWatch) -> Self {
        self.polls = Some(polls);
        self
    }

    /// Shares `active` with the account's notification task, which reads a
    /// reply in a thread as one only while the module is active
    /// (`super::notify`).
    #[must_use]
    pub fn with_active(mut self, active: super::notify::ThreadsActive) -> Self {
        active.set(self.hide);
        self.active = active;
        self
    }

    /// Counts what goes on beside the commands in `busy`, the account's own
    /// counter.
    #[must_use]
    pub(crate) fn with_busy(mut self, busy: Busy) -> Self {
        self.busy = busy;
        self
    }

    /// Whether room timelines opened now hide thread replies.
    pub fn hide_threaded(&self) -> bool {
        self.hide
    }

    /// The open timeline of a thread and the generation of its row keys. The
    /// automatic read receipt (`super::receipts`) is sent on it, so that the
    /// receipt's thread follows the timeline's focus.
    pub fn open_timeline(&self, room: RoomKey, thread: ThreadKey) -> Option<(Arc<Timeline>, u64)> {
        self.timelines
            .get(&(room, thread))
            .map(|open| (Arc::clone(&open.timeline), open.generation))
    }

    /// The open timeline of a thread of `room` that holds the sent message
    /// `row`, and the generation of its row keys.
    pub(crate) async fn timeline_with(
        &self,
        room: RoomKey,
        row: rows::RowKey,
    ) -> Option<(Arc<Timeline>, u64)> {
        let event = self.keys.threaded_event(room, row)?;
        for ((at, _), open) in &self.timelines {
            if *at == room && find_event(&open.timeline, &event).await.is_some() {
                return Some((Arc::clone(&open.timeline), open.generation));
            }
        }
        None
    }

    /// The same timeline, with the thread its receipts are for.
    pub fn receiving(&self, room: RoomKey, thread: ThreadKey) -> Option<Receiving> {
        let (timeline, _) = self.open_timeline(room, thread)?;
        let (_, root) = self.ids.root(thread)?;
        Some(Receiving {
            timeline,
            thread: of_thread(root),
        })
    }

    /// Carries out one command.
    /// `main` gives a room's open live timeline and its row-key generation.
    /// `send` is, for a command that sends, the send-as check's permit, which
    /// the send takes by value (SA-7), and the message its text is sent as
    /// (`SendChecks::outgoing`); a send without them is refused.
    pub async fn command(
        &mut self,
        command: ThreadCommand,
        main: impl Fn(RoomKey) -> Option<(Arc<Timeline>, u64)>,
        send: Option<(SendPermit, ThreadMessage)>,
    ) {
        match command {
            ThreadCommand::HideThreaded { hide } => {
                self.hide = hide;
                self.active.set(hide);
            }
            ThreadCommand::RoomActive { room, active } => self.active.set_room(room, active),
            ThreadCommand::Open { room, thread } => self.open(room, thread).await,
            ThreadCommand::Close { room, thread } => {
                if let Some(open) = self.timelines.remove(&(room, thread)) {
                    open.forward.abort();
                }
            }
            ThreadCommand::Page { room, thread, done } => self.page(room, thread, done, None),
            ThreadCommand::Send {
                thread,
                confirmed,
                done,
                ..
            } => {
                let result = match send {
                    Some((permit, message)) => {
                        let room = RoomKey(permit.room());
                        self.send(permit, thread, message, confirmed, main(room))
                            .await
                    }
                    None => Err(ThreadError::NoPermit),
                };
                let _answered = done.send(logged("thread_send", result));
            }
            ThreadCommand::MarkRead { room, thread, done } => {
                self.mark_read(room, thread, done);
            }
            ThreadCommand::SetSubscription {
                room,
                thread,
                subscribed,
                done,
            } => {
                let result = self.set_subscription(room, thread, subscribed).await;
                let _answered = done.send(logged("thread_subscription", result));
            }
            ThreadCommand::OpenList { room } => self.open_list(room),
            ThreadCommand::Paginate { room } => {
                if let Some(list) = self.lists.get(&room) {
                    let _asked = list.pages.send(());
                }
            }
            ThreadCommand::CloseList { room } => {
                if let Some(list) = self.lists.remove(&room) {
                    list.task.abort();
                }
            }
            ThreadCommand::Resolve { room, row, done } => {
                let thread = self.resolve(room, row, main(room)).await;
                let _answered = done.send(thread);
            }
            ThreadCommand::Find { room, root, done } => {
                let _answered = done.send(self.find(room, root));
            }
        }
    }

    /// The thread of the root `root` names.
    fn find(&self, room: RoomKey, root: SharedEvent) -> Option<ThreadKey> {
        let (id, root) = self.numbers.as_ref()?.event_id(root)?;
        (self.keys.room_id(room)? == id).then(|| self.ids.key(&id, &root))
    }

    /// The thread a row of a room's open timeline belongs to: the thread
    /// it replies in, or else the thread it roots or would root, so that
    /// `threads::Open` on any event opens, or starts, its thread. `None`
    /// for a row that is not a sent event. `timeline` is the room's open
    /// live timeline and the generation its row keys were made with.
    pub(crate) async fn resolve(
        &self,
        room: RoomKey,
        row: rows::RowKey,
        timeline: Option<(Arc<Timeline>, u64)>,
    ) -> Option<ThreadKey> {
        let (timeline, generation) = timeline?;
        let room_id = self.keys.room_id(room)?;
        let items = timeline.items().await;
        let event = items
            .iter()
            .find(|i| self.keys.row(room, generation, i) == row)?
            .as_event()?
            .clone();
        let root = match event.content().thread_root() {
            Some(root) => root,
            None => event.event_id()?.to_owned(),
        };
        Some(self.ids.key(&room_id, &root))
    }

    /// The room and root event of a thread the actor has interned, for an
    /// event-focused timeline on the root (D68).
    pub(crate) fn root_of(&self, thread: ThreadKey) -> Option<(OwnedRoomId, OwnedEventId)> {
        self.ids.root(thread)
    }

    /// Stops every thread task, when the actor stops.
    pub fn stop(&mut self) {
        self.pages.abort_all();
        for (_, open) in self.timelines.drain() {
            open.forward.abort();
        }
        for (_, list) in self.lists.drain() {
            list.task.abort();
        }
    }

    fn room(&self, room: RoomKey, thread: ThreadKey) -> Result<(Room, OwnedEventId), ThreadError> {
        let (room_id, root) = self.ids.root(thread).ok_or(ThreadError::Unknown)?;
        if self.keys.room_id(room).as_ref() != Some(&room_id) {
            return Err(ThreadError::Unknown);
        }
        let sdk_room = self.client.get_room(&room_id).ok_or(ThreadError::Unknown)?;
        Ok((sdk_room, root))
    }

    /// Opens a thread timeline once; a second open sends its facts and rows
    /// again as a reset, through a new forwarding task.
    async fn open(&mut self, room: RoomKey, thread: ThreadKey) {
        let Ok((sdk_room, root)) = self.room(room, thread) else {
            return;
        };
        if let Some(open) = self.timelines.remove(&(room, thread)) {
            open.forward.abort();
        }
        // Every option explicit (skill gotcha 10): other people's receipts
        // at the message-like events (D185). Opening a thread sends nothing;
        // `MarkRead` sends the receipt.
        let built = TimelineBuilder::new(&sdk_room)
            .with_focus(TimelineFocus::Thread {
                thread_id: root.clone(),
            })
            .track_read_marker_and_receipts(TimelineReadReceiptTracking::MessageLikeEvents)
            .build()
            .await;
        let timeline = match built {
            Ok(timeline) => timeline,
            Err(error) => {
                fault::failed_in("thread_open", room.0, Fault::of(&error));
                return;
            }
        };
        let timeline = Arc::new(timeline);
        let (items, stream) = timeline.subscribe().await;
        tracing::debug!(
            name: log_events::ACCOUNT_THREAD_OPENED,
            room = room.0,
            rows = items.len()
        );
        self.opened += 1;
        let generation = generation(self.opened);
        let forward = ForwardThread {
            room,
            thread,
            generation,
            root: root.clone(),
            room_id: sdk_room.room_id().to_owned(),
            polls: self.polls.clone(),
            seat: self.seat.clone(),
            sdk_room: sdk_room.clone(),
            keys: self.keys.clone(),
            memory: self.memory.clone(),
            events: self.events.clone(),
            read_by: ReadBy::new(self.keys.clone(), None),
            mention_marks: MentionMarks::default(),
        };
        let task = tokio::spawn(forward.run(items, stream).in_current_span());
        self.timelines.insert(
            (room, thread),
            OpenThread {
                timeline,
                generation,
                forward: task,
            },
        );
        // The newest messages; `page` loads the older ones.
        let (filled, fills) = oneshot::channel();
        let busy = self.busy.raise();
        while self.pages.try_join_next().is_some() {}
        let load = self.loads.begin(WaitsFor::Messages, room);
        self.pages.spawn(
            async move {
                let _load = load;
                let _loaded = load_older(room, &sdk_room, &root, Older::Fill(FIRST_PAGE)).await;
                drop(busy);
                let _heard = filled.send(());
            }
            .in_current_span(),
        );
        goes_first(fills).await;
    }

    /// Loads up to [`PAGE`] more of thread `thread`'s older messages on a task
    /// of its own, and answers how it went: a thread that is not open, and a
    /// failed request, answer [`PageAnswer::Failed`], logged by the command's
    /// name alone. `busy` is held until it ends.
    ///
    /// The page goes through the thread's event cache, as the first one does
    /// (`open`), and its rows reach the UI as the timeline's own diffs.
    pub fn page(
        &mut self,
        room: RoomKey,
        thread: ThreadKey,
        done: oneshot::Sender<PageAnswer>,
        busy: Option<BusyGuard>,
    ) {
        let found = self
            .timelines
            .contains_key(&(room, thread))
            .then(|| self.room(room, thread).ok())
            .flatten();
        let Some((sdk_room, root)) = found else {
            fault::failed_in("thread_page", room.0, Fault::plain("not_open"));
            let _answered = done.send(PageAnswer::Failed);
            return;
        };
        while self.pages.try_join_next().is_some() {}
        let load = self.loads.begin(WaitsFor::Messages, room);
        self.pages.spawn(
            async move {
                let _load = load;
                let loaded = load_older(room, &sdk_room, &root, Older::Round(PAGE)).await;
                let answer = loaded.map_or(PageAnswer::Failed, |reached_start| {
                    PageAnswer::Loaded { reached_start }
                });
                drop(busy);
                let _answered = done.send(answer);
            }
            .in_current_span(),
        );
    }

    /// Whether `command` is a reply whose root the pool decrypted and that
    /// carries no confirmation: the core's `needs_confirmation` (KS-24),
    /// which the actor asks before the send-as check, so that nobody is
    /// asked to confirm the account of a send that is then refused
    /// (accounts-and-crypto.md, Acting on a pooled message). `main` gives a
    /// room's open live timeline.
    pub(crate) async fn asks_first(
        &self,
        command: &ThreadCommand,
        main: impl Fn(RoomKey) -> Option<Arc<Timeline>>,
    ) -> bool {
        let ThreadCommand::Send {
            room,
            thread,
            confirmed: false,
            ..
        } = command
        else {
            return false;
        };
        self.asks_at(*room, *thread, main(*room)).await
    }

    /// Whether a reply in `thread` of `room` asks the user first, because
    /// the pool decrypted its root. `main` is the room's open live timeline.
    pub(crate) async fn asks_at(
        &self,
        room: RoomKey,
        thread: ThreadKey,
        main: Option<Arc<Timeline>>,
    ) -> bool {
        let open = self.timelines.get(&(room, thread));
        let open = open.map(|open| Arc::clone(&open.timeline));
        // A button of a message that stands in the room's timeline may write
        // in a thread that no panel shows.
        let Some(timeline) = open.or_else(|| main.clone()) else {
            return false;
        };
        let Some((_, root)) = self.ids.root(thread) else {
            return false;
        };
        let provenance = self.root_provenance(&timeline, main, &root).await;
        needs_confirmation(RowAction::Reply, provenance)
    }

    /// Sends a reply in `thread` of the room `permit` names, under the
    /// send-as check's permit, taken by value (SA-7): the only caller of
    /// a thread timeline's send. Whether replying to the thread's root
    /// needs the user's confirmation is the core's `needs_confirmation`
    /// (KS-24), with the root's provenance from the account's seat in the
    /// key pool (KS-33); an unconfirmed reply that needs it is refused.
    /// `main` is the room's open live timeline, where the root is looked
    /// for when the thread's own timeline does not hold it yet.
    async fn send(
        &self,
        permit: SendPermit,
        thread: ThreadKey,
        message: ThreadMessage,
        confirmed: bool,
        main: Option<(Arc<Timeline>, u64)>,
    ) -> ThreadOutcome {
        self.queue_reply(permit, thread, message, confirmed, main)
            .await
            .map(|_handle| ())
    }

    /// As [`Self::send`], with the handle of the queued reply, for a caller
    /// that waits for its outcome (`super::broadcast`).
    pub(crate) async fn queue_reply(
        &self,
        permit: SendPermit,
        thread: ThreadKey,
        message: impl Into<ThreadMessage>,
        confirmed: bool,
        main: Option<(Arc<Timeline>, u64)>,
    ) -> Result<SendHandle, ThreadError> {
        let room = RoomKey(permit.room());
        let open = self
            .timelines
            .get(&(room, thread))
            .ok_or(ThreadError::NotOpen)?;
        let (_, root) = self.ids.root(thread).ok_or(ThreadError::Unknown)?;
        let provenance = self
            .root_provenance(&open.timeline, main.map(|(t, _)| t), &root)
            .await;
        if needs_confirmation(RowAction::Reply, provenance) && !confirmed {
            return Err(ThreadError::NeedsConfirmation);
        }
        let handle = match message.into() {
            ThreadMessage::Text(message) => {
                Box::pin(open.timeline.send(message.with_relation(None).into()))
                    .await
                    .map_err(|e| ThreadError::Queue(Box::new(e)))?
            }
            // The SDK adds the thread's relation.
            ThreadMessage::Sticker(sticker) => Box::pin(open.timeline.send((*sticker).into()))
                .await
                .map_err(|e| ThreadError::Queue(Box::new(e)))?,
            // The SDK's relation would mention whom the newest message is by.
            ThreadMessage::Command(command) => {
                let newest = newest_in(&open.timeline).await;
                let newest = newest.as_deref().unwrap_or(&root);
                let raw = command.in_thread(&root, newest).into_raw();
                let (content, kind) = raw.map_err(|e| ThreadError::Queue(Box::new(e)))?;
                let queue = open.timeline.room().send_queue();
                queue
                    .send_raw(content, kind)
                    .await
                    .map_err(|e| ThreadError::Queue(Box::new(e.into())))?
            }
            ThreadMessage::File(file, item, mentions) => {
                let room = open.timeline.room();
                let newest = newest_in(&open.timeline).await;
                let reply = super::attachments::Answering {
                    reply: threaded(newest.unwrap_or_else(|| root.clone())),
                    root: Some(root.clone()),
                };
                let answer = super::attachments::FileRelation::to(room, reply)
                    .await
                    .map_err(|e| ThreadError::Queue(Box::new(e.into())))?;
                Box::pin(upload(
                    room,
                    Some(answer),
                    permit,
                    file,
                    item.item(),
                    mentions,
                ))
                .await
                .map_err(ThreadError::SendAs)?
            }
        };
        self.took_part(thread).await;
        Ok(handle)
    }

    /// Notes that the user wrote in `thread`: they took part in it (TH-2).
    pub(crate) async fn took_part(&self, thread: ThreadKey) {
        if let Some((room_id, root)) = self.ids.root(thread) {
            let _held = self
                .memory
                .note(
                    &room_id,
                    &root,
                    Remembered {
                        participated: true,
                        mentioned: false,
                    },
                )
                .await;
        }
    }

    /// Whose keys decrypted the thread's root: the core's `row_provenance`
    /// (KS-33) through the account's seat, given whether the account's own
    /// client holds the root as undecryptable. The root is looked for in
    /// the thread's timeline, then in the room's. A thread timeline holds
    /// its root only once its cache reaches the thread's start, so a root
    /// in neither counts as undecryptable for this question: the core then
    /// answers `Pooled` exactly when the pool shows a result for it, which
    /// the account's own timeline reported as undecryptable, so a reply to
    /// a root the account decrypted itself is never held back.
    async fn root_provenance(
        &self,
        thread: &Timeline,
        main: Option<Arc<Timeline>>,
        root: &EventId,
    ) -> kyubi_core::key_pool::Provenance {
        let mut found = find_event(thread, root).await;
        if found.is_none()
            && let Some(main) = main
        {
            found = find_event(&main, root).await;
        }
        key_pool::provenance_of(self.seat.as_ref(), Some(root), found.unwrap_or(true))
    }

    fn mark_read(
        &mut self,
        room: RoomKey,
        thread: ThreadKey,
        done: oneshot::Sender<ThreadOutcome>,
    ) {
        let Some(on) = self.receiving(room, thread) else {
            let _answered = done.send(logged("thread_mark_read", Err(ThreadError::NotOpen)));
            return;
        };
        let client = self.client.clone();
        let settings = self.settings.clone();
        let news = self.news.clone();
        let info = self.info_of(room, thread);
        let busy = self.busy.raise();
        while self.pages.try_join_next().is_some() {}
        self.pages.spawn(
            async move {
                let result = read_up(&client, settings.as_ref(), &on, news.as_ref()).await;
                if result.is_ok() {
                    info.await;
                }
                drop(busy);
                let _answered = done.send(logged("thread_mark_read", result));
            }
            .in_current_span(),
        );
    }

    async fn set_subscription(
        &self,
        room: RoomKey,
        thread: ThreadKey,
        subscribed: bool,
    ) -> ThreadOutcome {
        let (sdk_room, root) = self.room(room, thread)?;
        if !uses_subscriptions(&self.client).await {
            return Err(ThreadError::Unavailable);
        }
        let result = if subscribed {
            sdk_room.subscribe_thread(root, None).await
        } else {
            sdk_room.unsubscribe_thread(root).await
        };
        result.map_err(|e| ThreadError::Request(Box::new(e)))?;
        tracing::info!(name: log_events::ACCOUNT_THREAD_SUBSCRIPTION, subscribed);
        self.send_info(room, thread).await;
        Ok(())
    }

    /// Sends an open thread's facts again.
    async fn send_info(&self, room: RoomKey, thread: ThreadKey) {
        self.info_of(room, thread).await;
    }

    /// The work of [`Threads::send_info`], which borrows nothing, so that a
    /// task can do it.
    fn info_of(&self, room: RoomKey, thread: ThreadKey) -> impl Future<Output = ()> + Send + use<> {
        let found = self.room(room, thread).ok();
        let client = self.client.clone();
        let memory = self.memory.clone();
        let events = self.events.clone();
        async move {
            let Some((sdk_room, root)) = found else {
                return;
            };
            let info = read_info(&client, &memory, &sdk_room, &root, false, false).await;
            let _sent = events.send(AccountEvent::Threads(ThreadEvent::Info {
                room,
                thread,
                root: None,
                info,
            }));
        }
    }

    fn open_list(&mut self, room: RoomKey) {
        if let Some(list) = self.lists.remove(&room) {
            list.task.abort();
        }
        let known = self.keys.room_id(room);
        let Some(sdk_room) = known.and_then(|id| self.client.get_room(&id)) else {
            // No page of it will ever start, so what waits for the list
            // hears that it could not be loaded.
            let _heard = self.events.send(AccountEvent::Threads(ThreadEvent::List {
                room,
                update: ListUpdate::Failed,
            }));
            return;
        };
        let service = Arc::new(ThreadListService::new(sdk_room.clone()));
        let list = ForwardList {
            room,
            sdk_room,
            client: self.client.clone(),
            keys: self.keys.clone(),
            ids: self.ids.clone(),
            memory: self.memory.clone(),
            events: self.events.clone(),
            service,
        };
        // The forwarder loads the first page itself, and every later one
        // it is asked for, so a page's entries go out before the `Idle`
        // that ends it.
        let (pages, asked) = mpsc::unbounded_channel();
        let task = tokio::spawn(list.run(asked).in_current_span());
        self.lists.insert(room, OpenList { task, pages });
    }
}

impl Threads {
    /// What a room timeline opened now needs of threads: the thread
    /// interner, and, while room timelines hide thread replies (the threads
    /// module is active for the account), what reads each root's facts.
    pub fn roots(&self) -> Roots {
        Roots {
            keys: self.keys.clone(),
            ids: self.ids.clone(),
            client: self.client.clone(),
            memory: self.hide.then(|| self.memory.clone()),
            facts: Arc::default(),
        }
    }
}

/// What a room's main-timeline forwarder needs of threads
/// ([features-and-mscs.md, Threads](../../../docs/features-and-mscs.md#threads)):
/// it fills each row's [`RowThread`] from matrix-sdk-ui's thread summary
/// and thread relation, naming a thread by the key the thread list and the
/// thread panel use, and keeps each root's facts, read here, until it reads
/// them again. Whether a root shows as unread is the core's `thread_badge`
/// over those facts, asked by the UI.
#[derive(Clone)]
pub struct Roots {
    keys: Keys,
    ids: ThreadKeys,
    client: Client,
    /// Reads the roots' facts; `None` in a timeline that shows thread
    /// replies inline, where no root carries any.
    memory: Option<ThreadMemory>,
    /// The roots' facts as last read, by root; `None` for a message that
    /// was looked at and roots no thread.
    facts: Arc<std::sync::Mutex<HashMap<OwnedEventId, Option<RootFacts>>>>,
}

/// What was read of a root besides its timeline item.
#[derive(Clone, PartialEq, Eq)]
struct RootFacts {
    info: ThreadInfo,
    held: HeldReplies,
}

/// The replies of a thread that the account's event cache holds. matrix-sdk
/// 0.20.1 counts them itself only when a synced reply or a reload touches the
/// thread; until then a thread it registered, by opening one or reading its
/// receipts, says 0 (B212). And a thread it was told of only with its root,
/// read back from the homeserver, is no thread to it once the root comes from
/// its store, which keeps nothing of it (B611).
#[derive(Clone, Default, PartialEq, Eq)]
struct HeldReplies {
    count: u32,
    latest: Option<HeldReply>,
}

impl Roots {
    /// Whether it reads the roots' facts: the timeline hides thread replies.
    pub fn reads_facts(&self) -> bool {
        self.memory.is_some()
    }

    fn facts(&self) -> std::sync::MutexGuard<'_, HashMap<OwnedEventId, Option<RootFacts>>> {
        self.facts
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Fills a converted row's [`TimelineRow::thread`] from its item in
    /// `room`'s main timeline: a root's summary with its facts as last
    /// read, or the thread an inline reply belongs to. A local echo of a
    /// root has no event ID yet and carries nothing.
    pub fn attach(&self, room: &RoomId, item: &TimelineItem, row: &mut TimelineRow) {
        let Some(event) = item.as_event() else {
            return;
        };
        let content = event.content();
        let room = room.to_owned();
        let facts = event
            .event_id()
            .and_then(|root| self.facts().get(root).cloned().flatten());
        let summary = content.thread_summary();
        if summary.is_some() || facts.is_some() {
            let Some(root) = event.event_id() else {
                return;
            };
            let told = summary.as_ref().map_or(0, |s| s.num_replies);
            let quotes = self.keys.quotes();
            let latest = match summary.map(|s| s.latest_event) {
                Some(TimelineDetails::Ready(latest)) => Some(quotes.latest_reply(
                    &self.keys,
                    LatestReply::Item {
                        event: match &latest.identifier {
                            TimelineEventItemId::EventId(event) => Some(event),
                            TimelineEventItemId::TransactionId(_) => None,
                        },
                        sender: &latest.sender,
                        profile: &latest.sender_profile,
                        content: Some(&latest.content),
                    },
                )),
                _ => facts
                    .as_ref()
                    .and_then(|f| f.held.latest.as_ref())
                    .map(|held| quotes.latest_reply(&self.keys, LatestReply::Event(held))),
            };
            row.thread = Some(RowThread::Root(Arc::new(RootSummary {
                thread: self.ids.key(&room, &root.to_owned()),
                replies: told.max(facts.as_ref().map_or(0, |f| f.held.count)),
                latest,
                info: facts.map(|f| f.info),
            })));
        } else if let Some(root) = content.thread_root() {
            row.thread = Some(RowThread::Reply {
                thread: self.ids.key(&room, &root),
            });
        }
    }

    /// Who wrote the latest reply in the thread `item` roots, as
    /// [`Self::attach`] shows it. matrix-sdk-ui 0.20.1 reads their profile
    /// once, with the root, and not again when the member list comes, as it
    /// does a row's own sender (B610).
    pub(super) fn latest_replier(&self, item: &TimelineItem) -> Option<OwnedUserId> {
        let event = item.as_event()?;
        let told = event.content().as_msglike()?.thread_summary.as_ref();
        if let Some(TimelineDetails::Ready(latest)) = told.map(|s| &s.latest_event) {
            return Some(latest.sender.clone());
        }
        let facts = self.facts();
        let held = &facts.get(event.event_id()?)?.as_ref()?.held;
        held.latest.as_ref().map(|reply| reply.sender.clone())
    }

    /// Reads the facts of the thread roots among `items`, `room`'s main
    /// timeline's items: every root when `all`, else the roots not read
    /// yet. A message the SDK knows no thread of is looked at once, for
    /// replies the account holds. Answers whether any root's facts changed, so the forwarder
    /// sends their rows again. Nothing is read in a timeline that shows
    /// thread replies inline.
    pub async fn refresh(
        &self,
        room: &Room,
        items: &eyeball_im::Vector<Arc<TimelineItem>>,
        all: bool,
    ) -> bool {
        let Some(memory) = &self.memory else {
            return false;
        };
        let own = self.client.user_id().map(ToOwned::to_owned);
        let wanted: Vec<(OwnedEventId, bool, bool, bool)> = {
            let facts = self.facts();
            items
                .iter()
                .filter_map(|item| {
                    let event = item.as_event()?;
                    let content = event.content().as_msglike()?;
                    let root = event.event_id()?;
                    let summary = content.thread_summary.as_ref();
                    if content.thread_root.is_some() && summary.is_none() {
                        return None;
                    }
                    let looked_at = facts.contains_key(root);
                    let read = matches!(facts.get(root), Some(Some(_)));
                    let known = read || summary.is_some();
                    let done = if known { read && !all } else { looked_at };
                    if done {
                        return None;
                    }
                    let own_reply = matches!(
                        summary.map(|s| &s.latest_event),
                        Some(TimelineDetails::Ready(latest)) if Some(&latest.sender) == own.as_ref()
                    );
                    Some((root.to_owned(), event.is_own(), own_reply, known))
                })
                .collect()
        };
        let mut changed = false;
        for (root, own_root, own_reply, known) in wanted {
            let held = held_replies(&self.keys, &self.client, room, &root).await;
            let facts = if known || held.count > 0 {
                let latest = held.latest.as_ref();
                let own_reply =
                    own_reply || latest.is_some_and(|reply| Some(&reply.sender) == own.as_ref());
                let info = read_info(&self.client, memory, room, &root, own_root, own_reply).await;
                Some(RootFacts { info, held })
            } else {
                None
            };
            let before = self.facts().insert(root, facts.clone());
            changed |= before.flatten() != facts;
        }
        changed
    }
}

/// The newest message that the thread's `timeline` holds and the server has.
async fn newest_in(timeline: &Timeline) -> Option<OwnedEventId> {
    timeline
        .items()
        .await
        .iter()
        .rev()
        .filter_map(|item| item.as_event())
        .find_map(|event| event.event_id().map(ToOwned::to_owned))
}

/// How much [`load_older`] loads.
#[derive(Clone, Copy, Debug)]
enum Older {
    /// So many messages, over as many rounds as that takes, for a thread
    /// that is being opened: after a limited sync the cache holds only its
    /// last chunk, and a round that fills the gap before it with events the
    /// store holds already adds none, so the root stayed out of a reopened
    /// thread (TODO.md, "Threads: the rest of the module").
    Fill(u16),
    /// One round of so many messages, for one turn of the account's: each
    /// reply that a sync brought with a token leaves a gap in the thread's
    /// cache, and filling them all under one turn would ask the server once
    /// for each of them in a row (D11). A round that adds nothing answers
    /// that the start is not reached, and the panel asks for another turn.
    Round(u16),
}

/// Loads messages before the oldest loaded one of the thread of `root`,
/// through the thread's event cache, which the thread's timeline reads.
/// Says whether the thread's root is reached, or `None` for a failure,
/// which is logged with the room's number, `key`.
async fn load_older(key: RoomKey, room: &Room, root: &EventId, older: Older) -> Option<bool> {
    older_loaded(room, root, older)
        .await
        .map_err(|fault| fault::failed_in("thread_page", key.0, fault))
        .ok()
}

/// The work of [`load_older`], without its log line.
async fn older_loaded(room: &Room, root: &EventId, older: Older) -> Result<bool, Fault> {
    let client = room.client();
    let (cache, _handles) = client
        .event_cache()
        .ok_or(Fault::plain("event_cache"))?
        .thread(room.room_id(), root)
        .await
        .map_err(|error| Fault::of(&error))?;
    let pages = cache.pagination();
    let (count, page) = match older {
        Older::Fill(count) => (count, pages.run_backwards_until(count).await),
        Older::Round(count) => (count, pages.run_backwards_once(count).await),
    };
    if !page.map_err(|error| Fault::of(&error))?.reached_start {
        return Ok(false);
    }
    // The SDK takes a thread for complete when the server's answer held
    // nothing new and no gap is left (matrix-sdk 0.20.1,
    // `push_backwards_pagination_events`). So it does where the newest
    // replies all came by sync, without a token, and the older ones were
    // never loaded. The root is what a complete thread starts with, so
    // without it one more request goes past the replies that are held.
    let Some(held) = held_without_root(&cache, root).await? else {
        return Ok(true);
    };
    let past = u16::try_from(held).unwrap_or(u16::MAX);
    // A pagination of its own: `pages` has noted that start and would ask
    // nothing more.
    let page = cache
        .pagination()
        .run_backwards_once(past.saturating_add(count))
        .await;
    if !page.map_err(|error| Fault::of(&error))?.reached_start {
        return Ok(false);
    }
    // A server that gives fewer than it was asked for may have added
    // nothing again. That is a failure, which no step repeats by itself.
    match held_without_root(&cache, root).await? {
        None => Ok(true),
        Some(_held) => Err(Fault::plain("no_root")),
    }
}

/// How many messages the thread's cache holds in memory, where the thread's
/// `root` is not among them, and `None` where it is.
///
/// The cache is shrunk when its last subscriber goes, so this is for a
/// thread whose timeline is open.
async fn held_without_root(
    cache: &ThreadEventCache,
    root: &EventId,
) -> Result<Option<usize>, Fault> {
    let subscribed = cache.subscribe().await;
    let (events, _updates) = subscribed.map_err(|error| Fault::of(&error))?;
    let has_root = events.iter().any(|event| event.event_id() == Some(root));
    Ok((!has_root).then_some(events.len()))
}

/// The relation of a file sent in a thread: what the thread's timeline gives
/// a text it sends itself (`Timeline::infer_reply`, matrix-sdk-ui 0.20.1).
/// `event_id` is the message that clients without threads show a reply to.
const fn threaded(event_id: OwnedEventId) -> Reply {
    Reply {
        event_id,
        enforce_thread: EnforceThread::Threaded(ReplyWithinThread::No),
        add_mentions: AddMentions::Yes,
    }
}

/// Whether `timeline` holds `event` as an item, and if so whether the
/// account's own client could not decrypt it.
async fn find_event(timeline: &Timeline, event: &EventId) -> Option<bool> {
    timeline
        .items()
        .await
        .iter()
        .filter_map(|i| i.as_event())
        .find(|e| e.event_id() == Some(event))
        .map(|e| e.content().is_unable_to_decrypt())
}

/// Logs a failed thread command by its name, its reason and what was
/// beneath it.
fn logged(command: &'static str, result: ThreadOutcome) -> ThreadOutcome {
    if let Err(e) = &result {
        let Cause { why, status, code } = fault::cause(e);
        tracing::warn!(
            name: log_events::ACCOUNT_THREAD_FAILED,
            command,
            reason = e.name(),
            why,
            status,
            code
        );
    }
    result
}

/// Whether the account uses thread subscriptions: built with them, and the
/// server advertises `org.matrix.msc4306` (the SDK's own check). A failed
/// check counts as no.
async fn uses_subscriptions(client: &Client) -> bool {
    client.enabled_thread_subscriptions().await.unwrap_or(false)
}

/// What the local store says of the account's subscription to the thread
/// `root` of `room_id`, with no request: `Unavailable` where the account
/// does not use thread subscriptions.
pub(crate) async fn subscription_of(
    client: &Client,
    room_id: &RoomId,
    root: &EventId,
) -> Subscription {
    if !uses_subscriptions(client).await {
        return Subscription::Unavailable;
    }
    match client
        .state_store()
        .load_thread_subscription(room_id, root)
        .await
    {
        Ok(Some(stored)) => match stored.status {
            ThreadSubscriptionStatus::Subscribed { .. } => Subscription::Subscribed,
            ThreadSubscriptionStatus::Unsubscribed => Subscription::Unsubscribed,
        },
        Ok(None) | Err(_) => Subscription::Unknown,
    }
}

/// Says that the thread `on` is read up to its newest event: to the
/// homeserver, or only here, as `privacy.activity.read_receipts` has it (D522).
async fn read_up(
    client: &Client,
    settings: Option<&(String, RoomSettingsLookups)>,
    on: &Receiving,
    told: Option<&own_reads::KeptNews>,
) -> ThreadOutcome {
    let failed = |e| ThreadError::Request(Box::new(e));
    let room = on.timeline.room();
    let goes = own_reads::goes(client, settings, room, LookupFor::Thread).await;
    let Some(receipt) = own_reads::sent_as(goes) else {
        if let Some(event) = on.timeline.latest_event_id().await {
            // Whether threads are apart matters to a room's counts alone.
            let _news = own_reads::keep(room, true, &on.thread, &event, told)
                .await
                .map_err(failed)?;
        }
        return Ok(());
    };
    let public = goes == ReceiptGoes::Public;
    let sent = on.timeline.mark_as_read(receipt).await.map_err(failed)?;
    tracing::debug!(name: log_events::ACCOUNT_THREAD_READ, public, sent);
    Ok(())
}

/// Reads a thread's facts: its subscription from the local store, its
/// unread counts from the event cache's store, or from what was read
/// without a receipt since (D522), and the memory, noting
/// what was seen now (an unread mention, the user's own root or reply).
async fn read_info(
    client: &Client,
    memory: &ThreadMemory,
    room: &Room,
    root: &OwnedEventId,
    own_root: bool,
    own_reply: bool,
) -> ThreadInfo {
    let room_id = room.room_id().to_owned();
    let subscription = subscription_of(client, &room_id, root).await;
    let counts = match client.event_cache() {
        Some(cache) => match cache.thread_info(&room_id, root).await {
            Ok(Some(info)) => {
                let read = own_reads::thread_record(room, root, info.read_receipts).await;
                memory.counts(room, Part::Thread(root), &read).await
            }
            Ok(None) | Err(_) => Counts::NONE,
        },
        None => Counts::NONE,
    };
    let seen = Remembered {
        participated: own_root || own_reply,
        mentioned: counts.by(memory.room_mentions(room).await).mentions > 0,
    };
    let held = if seen == Remembered::default() {
        memory.get(&room_id, root).await
    } else {
        memory.note(&room_id, root, seen).await
    };
    ThreadInfo {
        subscription,
        participated: held.participated,
        mentioned: held.mentioned,
        counts,
    }
}

/// The replies of the thread `root` the event cache of `room` holds, with no
/// request; none when it cannot be read.
async fn held_replies(keys: &Keys, client: &Client, room: &Room, root: &EventId) -> HeldReplies {
    let Some(caches) = client.event_cache() else {
        return HeldReplies::default();
    };
    let Ok((cache, _tasks)) = caches.room(room.room_id()).await else {
        return HeldReplies::default();
    };
    match cache
        .find_event_relations(root, Some(vec![RelationType::Thread]))
        .await
    {
        Ok(replies) => HeldReplies {
            count: u32::try_from(replies.len()).unwrap_or(u32::MAX),
            latest: replies
                .iter()
                .filter_map(|reply| HeldReply::of(keys, reply))
                .max_by_key(|(sent, _)| *sent)
                .map(|(_, reply)| reply),
        },
        Err(_) => HeldReplies::default(),
    }
}

/// A person of a room, by the profile the SDK has of them there.
fn person(keys: &Keys, user: &UserId, profile: &TimelineDetails<Profile>) -> Person {
    let (name, avatar) = match profile {
        TimelineDetails::Ready(profile) => {
            (profile.display_name.clone(), profile.avatar_url.as_deref())
        }
        _ => (None, None),
    };
    Person::new(keys, user, name, avatar)
}

/// An event's text, if it is a message.
fn body(event: &ThreadListItemEvent) -> String {
    event.content.as_ref().and_then(quoted).unwrap_or_default()
}

/// The one writer of a thread list's entries and paging.
struct ForwardList {
    room: RoomKey,
    sdk_room: Room,
    client: Client,
    keys: Keys,
    ids: ThreadKeys,
    memory: ThreadMemory,
    events: mpsc::UnboundedSender<AccountEvent>,
    service: Arc<ThreadListService>,
}

impl ForwardList {
    async fn convert(&self, item: &ThreadListItem) -> ThreadEntry {
        let room_id = self.sdk_room.room_id().to_owned();
        let root = &item.root_event;
        let thread = self.ids.key(&room_id, &root.event_id);
        let info = read_info(
            &self.client,
            &self.memory,
            &self.sdk_room,
            &root.event_id,
            root.is_own,
            item.latest_event.as_ref().is_some_and(|e| e.is_own),
        )
        .await;
        let latest = item.latest_event.as_ref();
        ThreadEntry {
            thread,
            root: person(&self.keys, &root.sender, &root.sender_profile),
            root_body: body(root),
            latest: latest.map(|e| {
                let reply = LatestReply::Item {
                    event: Some(&e.event_id),
                    sender: &e.sender,
                    profile: &e.sender_profile,
                    content: e.content.as_ref(),
                };
                self.keys.quotes().latest_reply(&self.keys, reply)
            }),
            replies: item.num_replies,
            last_activity: latest.map_or(root.timestamp, |e| e.timestamp).get().into(),
            info,
        }
    }

    fn send(&self, update: ListUpdate) -> bool {
        self.events
            .send(AccountEvent::Threads(ThreadEvent::List {
                room: self.room,
                update,
            }))
            .is_ok()
    }

    /// Converts a batch of the list's diffs, applies it to the mirror and
    /// to what was sent, and sends it. Says whether the UI still listens.
    async fn forward(
        &self,
        diffs: Vec<VectorDiff<ThreadListItem>>,
        mirror: &mut eyeball_im::Vector<ThreadListItem>,
        shown: &mut eyeball_im::Vector<ThreadEntry>,
    ) -> bool {
        let mut out = Vec::with_capacity(diffs.len());
        for diff in diffs {
            let converted = convert_diff(self, diff.clone()).await;
            diff.apply(mirror);
            converted.clone().apply(shown);
            out.push(converted);
        }
        self.send(ListUpdate::Entries(out))
    }

    /// Loads the next page and reports it in order: `Loading`, the page's
    /// entries, `Failed` if it could not be loaded, then `Idle`. The
    /// service appends a page before its `paginate` returns, so the page's
    /// diffs wait in `stream` by then and go out before the `Idle` that
    /// ends the page: an empty list at `Idle` is a list with no thread,
    /// which `kyubi-ui`'s waiting thread move reads it as. Says whether
    /// the UI still listens.
    async fn page<S>(
        &self,
        stream: &mut S,
        mirror: &mut eyeball_im::Vector<ThreadListItem>,
        shown: &mut eyeball_im::Vector<ThreadEntry>,
    ) -> bool
    where
        S: futures_util::Stream<Item = Vec<VectorDiff<ThreadListItem>>> + Unpin,
    {
        if !self.send(ListUpdate::Paging(Paging::Loading)) {
            return false;
        }
        let ok = self.service.paginate().await.is_ok();
        let end = matches!(
            self.service.pagination_state(),
            ThreadListPaginationState::Idle { end_reached: true }
        );
        log_events::ended!(
            ok, debug | warn,
            name: log_events::ACCOUNT_THREADS_PAGED,
            ok, end
        );
        // What is queued is ready at once; unconstrained, so tokio's
        // co-operative budget cannot report it as not ready.
        while let Some(Some(diffs)) = tokio::task::unconstrained(stream.next()).now_or_never() {
            if !self.forward(diffs, mirror, shown).await {
                return false;
            }
        }
        if !ok && !self.send(ListUpdate::Failed) {
            return false;
        }
        self.send(ListUpdate::Paging(Paging::Idle { end }))
    }

    /// Forwards the list: that it is new, what it holds, the first page, then its changes,
    /// the room's counts, and every page `asked` asks for.
    async fn run(self, mut asked: mpsc::UnboundedReceiver<()>) {
        if !self.send(ListUpdate::Opened) {
            return;
        }
        let (items, stream) = self.service.subscribe_to_items_updates();
        let mut mirror = items;
        let mut shown = eyeball_im::Vector::new();
        for item in &mirror {
            shown.push_back(self.convert(item).await);
        }
        if !self.send(ListUpdate::Entries(vec![VectorDiff::Reset {
            values: shown.clone(),
        }])) || !self.send(ListUpdate::Main(
            self.memory.main_counts(&self.sdk_room).await,
        )) {
            return;
        }
        let mut stream = std::pin::pin!(stream);
        if !self.page(&mut stream, &mut mirror, &mut shown).await {
            return;
        }
        let mut generic = self
            .client
            .event_cache()
            .map(matrix_sdk::event_cache::EventCache::subscribe_to_room_generic_updates);
        let mut info = self.sdk_room.subscribe_info();
        loop {
            let refresh = tokio::select! {
                diffs = stream.next() => {
                    let Some(diffs) = diffs else { break };
                    if !self.forward(diffs, &mut mirror, &mut shown).await {
                        break;
                    }
                    false
                }
                more = asked.recv() => {
                    if more.is_none() || !self.page(&mut stream, &mut mirror, &mut shown).await {
                        break;
                    }
                    false
                }
                update = next_generic(&mut generic) => {
                    if let Some(room_id) = update {
                        room_id == self.sdk_room.room_id()
                    } else {
                        generic = None;
                        false
                    }
                }
                changed = info.next() => {
                    if changed.is_none() {
                        break;
                    }
                    true
                }
            };
            if refresh {
                // Counts, subscriptions or the room's own counts may have
                // moved: every entry is read again, and changed ones sent.
                let mut out = Vec::new();
                for (index, item) in mirror.iter().enumerate() {
                    let entry = self.convert(item).await;
                    if shown.get(index) != Some(&entry) {
                        shown.set(index, entry.clone());
                        out.push(VectorDiff::Set {
                            index,
                            value: entry,
                        });
                    }
                }
                if !out.is_empty() && !self.send(ListUpdate::Entries(out)) {
                    break;
                }
                if !self.send(ListUpdate::Main(
                    self.memory.main_counts(&self.sdk_room).await,
                )) {
                    break;
                }
            }
        }
    }
}

/// The next room a generic event-cache update names; `None` once the
/// channel closed, and never without one.
pub(super) async fn next_generic(
    rx: &mut Option<
        tokio::sync::broadcast::Receiver<matrix_sdk::event_cache::RoomEventCacheGenericUpdate>,
    >,
) -> Option<OwnedRoomId> {
    let Some(rx) = rx else {
        return std::future::pending().await;
    };
    loop {
        match rx.recv().await {
            Ok(update) => return Some(update.room_id),
            // A lagged receiver lost updates; any room may have changed.
            Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
            Err(tokio::sync::broadcast::error::RecvError::Closed) => return None,
        }
    }
}

/// Converts the items a diff brings in.
async fn convert_diff(
    list: &ForwardList,
    diff: VectorDiff<ThreadListItem>,
) -> VectorDiff<ThreadEntry> {
    match diff {
        VectorDiff::Append { values } => {
            let mut out = eyeball_im::Vector::new();
            for v in &values {
                out.push_back(list.convert(v).await);
            }
            VectorDiff::Append { values: out }
        }
        VectorDiff::Reset { values } => {
            let mut out = eyeball_im::Vector::new();
            for v in &values {
                out.push_back(list.convert(v).await);
            }
            VectorDiff::Reset { values: out }
        }
        VectorDiff::PushFront { value } => VectorDiff::PushFront {
            value: list.convert(&value).await,
        },
        VectorDiff::PushBack { value } => VectorDiff::PushBack {
            value: list.convert(&value).await,
        },
        VectorDiff::Insert { index, value } => VectorDiff::Insert {
            index,
            value: list.convert(&value).await,
        },
        VectorDiff::Set { index, value } => VectorDiff::Set {
            index,
            value: list.convert(&value).await,
        },
        VectorDiff::Clear => VectorDiff::Clear,
        VectorDiff::PopFront => VectorDiff::PopFront,
        VectorDiff::PopBack => VectorDiff::PopBack,
        VectorDiff::Remove { index } => VectorDiff::Remove { index },
        VectorDiff::Truncate { length } => VectorDiff::Truncate { length },
    }
}

/// The one writer of an open thread timeline's rows and facts.
struct ForwardThread {
    room: RoomKey,
    thread: ThreadKey,
    generation: u64,
    root: OwnedEventId,
    room_id: OwnedRoomId,
    /// The actor's poll store, so a poll row carries its relations.
    polls: Option<PollWatch>,
    /// The account's seat in the key pool (D46).
    seat: Option<Seat>,
    sdk_room: Room,
    keys: Keys,
    memory: ThreadMemory,
    events: mpsc::UnboundedSender<AccountEvent>,
    /// The rows' readers (D185).
    read_by: ReadBy,
    /// Which rows are to everyone in the room (D506).
    mention_marks: MentionMarks,
}

impl ForwardThread {
    /// Converts an item with what the key pool holds for it (D46), as the
    /// room timeline's forwarder does; whether the item is undecryptable is
    /// read from it now (KS-33).
    fn convert(&self, item: &Arc<TimelineItem>) -> TimelineRow {
        let pool = self
            .seat
            .as_ref()
            .and_then(|seat| seat.entry(item.as_event()?.event_id()?));
        let mut row = rows::row(&self.keys, self.room, self.generation, item, pool);
        if let Some(polls) = &self.polls {
            polls.attach(&self.room_id, item, &mut row);
        }
        self.read_by.attach(item, &mut row);
        self.mention_marks.attach(item, &mut row);
        row
    }

    /// Converts every item again and sends the rows that changed.
    fn resend(
        &self,
        mirror: &eyeball_im::Vector<Arc<TimelineItem>>,
        shown: &mut eyeball_im::Vector<TimelineRow>,
    ) -> bool {
        let diffs = self.reconvert(mirror, shown);
        diffs.is_empty()
            || self.send(ThreadEvent::Timeline {
                room: self.room,
                thread: self.thread,
                diffs,
            })
    }

    /// Converts every item again and returns a `Set` for each row that
    /// changed: after a poll's relations changed.
    fn reconvert(
        &self,
        mirror: &eyeball_im::Vector<Arc<TimelineItem>>,
        shown: &mut eyeball_im::Vector<TimelineRow>,
    ) -> Vec<VectorDiff<TimelineRow>> {
        let mut out = Vec::new();
        for (index, item) in mirror.iter().enumerate() {
            let row = self.convert(item);
            if shown.get(index) != Some(&row) {
                shown.set(index, row.clone());
                out.push(VectorDiff::Set { index, value: row });
            }
        }
        out
    }

    fn send(&self, event: ThreadEvent) -> bool {
        self.events.send(AccountEvent::Threads(event)).is_ok()
    }

    /// Tells the pool's asker how an event stands in the account's own
    /// client, as the room timeline's forwarder does ([`Seat::report`]).
    /// The asker asks the core which undecryptable events the pool takes.
    fn report(&self, item: &Arc<TimelineItem>) {
        if let Some(seat) = &self.seat {
            seat.report(&self.room_id, item);
        }
    }

    /// The root's sender and text, and whether the user sent the root or a
    /// reply, from the thread timeline's items.
    fn read_items(
        &self,
        items: &eyeball_im::Vector<Arc<TimelineItem>>,
    ) -> (Option<(Person, String)>, bool, bool) {
        let mut root = None;
        let mut own_root = false;
        let mut own_reply = false;
        for item in items {
            let Some(event) = item.as_event() else {
                continue;
            };
            let own = event.is_own();
            if event.event_id() == Some(&*self.root) {
                own_root = own;
                let sender = person(&self.keys, event.sender(), event.sender_profile());
                let text = quoted(event.content()).unwrap_or_default();
                root = Some((sender, text));
            } else if own {
                own_reply = true;
            }
        }
        (root, own_root, own_reply)
    }

    async fn info(&self, mirror: &eyeball_im::Vector<Arc<TimelineItem>>) -> ThreadEvent {
        let (root, own_root, own_reply) = self.read_items(mirror);
        let client = self.sdk_room.client();
        let info = read_info(
            &client,
            &self.memory,
            &self.sdk_room,
            &self.root,
            own_root,
            own_reply,
        )
        .await;
        ThreadEvent::Info {
            room: self.room,
            thread: self.thread,
            root,
            info,
        }
    }

    async fn run(
        self,
        items: eyeball_im::Vector<Arc<TimelineItem>>,
        stream: impl futures_util::Stream<Item = Vec<VectorDiff<Arc<TimelineItem>>>>,
    ) {
        // What the key pool shows for the thread's rows changes when another
        // account of the profile decrypts one (D46).
        // Subscribed before the first item is reported: a request to
        // report again sent after that report and before a later
        // subscription would be lost, and a change to what the pool holds
        // sent after a row is converted would leave it stale.
        let mut pool_changes = self.seat.as_ref().map(Seat::changes);
        let mut reports = self.seat.as_ref().map(Seat::reports);
        // And a change to a message that a row answers (D690).
        let mut quotes = Some(self.keys.quotes().changes());
        // So is a change to the members, before any reader's profile is
        // read.
        let mut members = Some(MemberChanges::of(&self.sdk_room));
        // What the account may redact, which the room's own timeline may
        // not be open to say.
        let mut rights = RightsWatch::new(self.sdk_room.clone(), self.room, self.events.clone());
        // Where the account uses subscriptions, the thread's answer is
        // fetched once when it opens (MSC4306): the local store may not
        // hold it.
        let client = self.sdk_room.client();
        if uses_subscriptions(&client).await {
            let _fetched = self
                .sdk_room
                .fetch_thread_subscription(self.root.clone())
                .await;
        }
        let mut mirror = items;
        self.mention_marks
            .learn(&self.sdk_room, mirror.iter())
            .await;
        let mut shown: eyeball_im::Vector<TimelineRow> =
            mirror.iter().map(|i| self.convert(i)).collect();
        for item in &mirror {
            self.report(item);
        }
        if !self.send(ThreadEvent::Timeline {
            room: self.room,
            thread: self.thread,
            diffs: vec![VectorDiff::Reset {
                values: shown.clone(),
            }],
        }) {
            return;
        }
        if self.read_by.learn(&self.sdk_room, &mirror).await && !self.resend(&mirror, &mut shown) {
            return;
        }
        let first = self.info(&mirror).await;
        if !self.send(first) || !rights.say().await {
            return;
        }
        let mut stream = std::pin::pin!(stream);
        let mut info = self.sdk_room.subscribe_info();
        let mut poll_changes = self.polls.as_ref().map(PollWatch::changes);
        loop {
            tokio::select! {
                diffs = stream.next() => {
                    let Some(diffs) = diffs else { break };
                    let items = diffs.iter().flat_map(|diff| super::actor::diff_values(diff));
                    self.mention_marks.learn(&self.sdk_room, items).await;
                    let mut out = Vec::with_capacity(diffs.len());
                    for diff in diffs {
                        for item in super::actor::diff_values(&diff) {
                            self.report(item);
                        }
                        let rows = diff.clone().map(|item| self.convert(&item));
                        diff.apply(&mut mirror);
                        rows.clone().apply(&mut shown);
                        out.push(rows);
                    }
                    if !self.send(ThreadEvent::Timeline { room: self.room, thread: self.thread, diffs: out }) {
                        break;
                    }
                    if self.read_by.learn(&self.sdk_room, &mirror).await
                        && !self.resend(&mirror, &mut shown)
                    {
                        break;
                    }
                }
                changed = next_members(&mut members) => {
                    let Some(changed) = changed else {
                        members = None;
                        continue;
                    };
                    if self.read_by.relearn(&self.sdk_room, &mirror, &changed).await
                        && !self.resend(&mirror, &mut shown)
                    {
                        break;
                    }
                    continue;
                }
                () = rights.changed() => {
                    if !rights.say().await {
                        break;
                    }
                    continue;
                }
                changed = info.next() => {
                    if changed.is_none() {
                        break;
                    }
                }
                changed = super::actor::quoted_in(&mut quotes, &self.room_id) => {
                    if changed && !self.resend(&mirror, &mut shown) {
                        break;
                    }
                    continue;
                }
                change = super::actor::next_change(&mut pool_changes) => {
                    match change {
                        Ok(room) if room != self.room_id => continue,
                        Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => {
                            pool_changes = None;
                            continue;
                        }
                    }
                    if !self.resend(&mirror, &mut shown) {
                        break;
                    }
                    continue;
                }
                again = key_pool::report_again(&mut reports) => {
                    // The account's own client may be read again (KS-45):
                    // every item is reported afresh.
                    if again {
                        for item in &mirror {
                            self.report(item);
                        }
                    }
                    continue;
                }
                change = super::actor::next_change(&mut poll_changes) => {
                    match change {
                        Ok(room) if room != self.room_id => continue,
                        // A lagged signal lost changes: every row is checked.
                        Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => {
                            poll_changes = None;
                            continue;
                        }
                    }
                    if !self.resend(&mirror, &mut shown) {
                        break;
                    }
                    continue;
                }
            }
            let facts = self.info(&mirror).await;
            if !self.send(facts) {
                break;
            }
        }
    }
}

/// The channel a thread command is answered on, so a caller needs no tokio
/// of its own to make one.
pub fn reply<T>() -> (oneshot::Sender<T>, oneshot::Receiver<T>) {
    oneshot::channel()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use eyeball_im::VectorDiff;
    use matrix_sdk::ruma::{owned_event_id, owned_room_id};
    use matrix_sdk::test_utils::mocks::MatrixMockServer;
    use matrix_sdk_ui::timeline::TimelineItem;
    use tokio::sync::mpsc;

    use super::{ForwardThread, MEMORY_KEY, Remembered, ThreadKey, ThreadMemory};
    use crate::account::ReceiveFrom;
    use crate::account::readers::ReadBy;
    use crate::account::rows::Keys;
    use crate::key_pool::KeyPool;
    use crate::key_pool::live_tests::{QUIET, first_sight, sights, undecryptable};
    use crate::storage::AcctId;

    /// KS-45 (review answer): when the pool asks the account's open
    /// timelines to report every undecryptable item again, a thread
    /// timeline's forwarder reports its undecryptable row again. Its items
    /// are those of a live room timeline of the mock holding an
    /// undecryptable event, given to it as a thread's; the test reads the
    /// account's asks in place of its asker.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_thread_timeline_reports_its_rows_again_when_asked() {
        let fixture = undecryptable().await;
        let pool = KeyPool::new();
        let acct = AcctId::new_random();
        pool.register(acct, "p", 0);
        let (seat, tasks) = pool
            .attach(acct, ReceiveFrom::CrossSignedOrLegacy, false)
            .expect("a seat");
        let mut asks = tasks.asks;

        let dir =
            std::env::temp_dir().join(format!("kyubi-forward-thread-{}", AcctId::new_random()));
        let store = crate::storage::FileStore::new(&dir).expect("a fixture store");
        let key = Arc::new(
            crate::storage::StoreKey::create(&store, AcctId::new_random()).expect("a store key"),
        );
        let keys = Keys::default();
        let (events, _rows) = mpsc::unbounded_channel();
        let forward = ForwardThread {
            room: keys.room(fixture.room.room_id()),
            thread: ThreadKey(1),
            generation: super::generation(1),
            root: fixture.event.clone(),
            room_id: fixture.room.room_id().to_owned(),
            polls: None,
            seat: Some(seat.clone()),
            sdk_room: fixture.room.clone(),
            read_by: ReadBy::new(keys.clone(), None),
            mention_marks: crate::account::everyone::MentionMarks::default(),
            keys,
            memory: ThreadMemory::new(fixture.client.clone(), key),
            events,
        };
        let task = tokio::spawn(forward.run(
            fixture.items.clone(),
            futures_util::stream::pending::<Vec<VectorDiff<Arc<TimelineItem>>>>(),
        ));
        first_sight(&mut asks, &fixture.event).await;

        seat.report_again_now();
        assert!(
            sights(&mut asks, &fixture.event, QUIET).await >= 1,
            "reported again when asked"
        );
        task.abort();
        let _removed = std::fs::remove_dir_all(dir);
    }

    /// What the memory learns stays learnt, in the account's store: a
    /// fresh memory on the same client reads it back, a fact once true is
    /// never unlearnt, and threads are kept apart.
    #[tokio::test]
    async fn the_thread_memory_keeps_what_it_learnt() {
        let server = MatrixMockServer::new().await;
        let client = server.client_builder().build().await;
        let room = owned_room_id!("!room:hs.test");
        let one = owned_event_id!("$one:hs.test");
        let two = owned_event_id!("$two:hs.test");
        let dir =
            std::env::temp_dir().join(format!("kyubi-thread-memory-{}", AcctId::new_random()));
        let store = crate::storage::FileStore::new(&dir).expect("a fixture store");
        let key = Arc::new(
            crate::storage::StoreKey::create(&store, AcctId::new_random()).expect("a store key"),
        );
        let memory = ThreadMemory::new(client.clone(), Arc::clone(&key));
        assert_eq!(memory.get(&room, &one).await, Remembered::default());
        let mention = Remembered {
            participated: false,
            mentioned: true,
        };
        assert_eq!(memory.note(&room, &one, mention).await, mention);
        let reply = Remembered {
            participated: true,
            mentioned: false,
        };
        let both = Remembered {
            participated: true,
            mentioned: true,
        };
        assert_eq!(memory.note(&room, &one, reply).await, both);
        // What the store holds is sealed: it is not the JSON.
        let held = client
            .state_store()
            .get_custom_value(MEMORY_KEY)
            .await
            .expect("the store reads")
            .expect("the memory was written");
        assert!(!String::from_utf8_lossy(&held).contains("hs.test"));
        let fresh = ThreadMemory::new(client, key);
        assert_eq!(fresh.get(&room, &one).await, both);
        assert_eq!(fresh.get(&room, &two).await, Remembered::default());
        assert_eq!(fresh.note(&room, &one, Remembered::default()).await, both);
        let _removed = std::fs::remove_dir_all(dir);
    }

    /// The store key names no identifier and not the client (D23).
    #[test]
    fn the_memory_key_names_nothing() {
        let key = std::str::from_utf8(MEMORY_KEY).expect("ASCII");
        assert!(!key.contains('!') && !key.contains('$') && !key.contains('@'));
        assert!(!key.contains("kyubi"));
    }
}
