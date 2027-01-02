// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Message search in the account actor, for the search view
//! ([D360, D361](../../../docs/architecture.md#decision-records);
//! [ui-and-keyboard.md, Search](../../../../docs/ui-and-keyboard.md#search)).
//!
//! A search asks the account's message index (`super::message_index`, D890),
//! which holds the text of every message the account's event cache has held,
//! encrypted at rest as the rest of the account's store is. No query leaves
//! the machine. The UI
//! sends [`SearchCommand`]s inside `Command::Search` and drains
//! [`SearchEvent`]s from `AccountEvent::Search`. It names a message found by
//! a number made here, never by an event ID.
//!
//! Each open search has a task of its own, which takes the newest query and
//! drops those before it. A search of one room asks again soon after a
//! message of the room was added, edited or deleted, so that none stays as it
//! was. A room whose stored messages the index never read is read first; a
//! search of all the account's rooms shows what it finds as they are read,
//! and says that it goes on until they all are.
//!
//! This file is SDK glue and conversion (D18). Whether a query finds a
//! message, which edit of it is searched, which results are kept, what is
//! highlighted, which part of a long message is shown, whether the names of
//! senders are needed and whether one more page is asked for are the core's
//! answers (`kyubi_core::message_search`, MS-1 to MS-14), and so is what the
//! words on where and when to look mean (MS-15 to MS-18, D892). What the core
//! leaves to its caller is done here and in `message_index::content`: folding
//! case, turning every white space of Unicode into a space, joining the parts
//! of a message with a space, and the marks `from:`, `has:`, `account:` and
//! `in:` match. The window reads the days of a query in this computer's time
//! zone ([`Bounds::stretch`]).
//!
//! The window can ask several accounts at once. Each looks in its own index
//! and answers alone; a [`MessageRef`] lets the window see that two found the
//! same message.
//!
//! Only [`SearchCommand::Older`] asks a server for anything: the account's
//! own homeserver for older messages of the room, through the event cache
//! as scrolling up in the room's timeline does (egress row 1).
//!
//! The query and the messages are content: neither is in a log, a snapshot
//! or a `Debug` output.

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::ops::Range;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use kyubi_core::history::Cover;
use kyubi_core::message_search::{
    Narrowing, Place, Stretch, excerpt, loads_on, narrowing, place_wanted, reads_senders,
    text_spans,
};
use matrix_sdk::ruma::{OwnedEventId, OwnedRoomId, OwnedUserId, RoomId, UserId};
use matrix_sdk::{Client, Room, RoomDisplayName};
use matrix_sdk_base::event_cache::store::EventCacheStoreLockState;
use matrix_sdk_base::linked_chunk::{ChunkIdentifier, LinkedChunkId};
use tokio::sync::{broadcast, mpsc, oneshot};
use tokio::task::{AbortHandle, JoinSet};
use tracing::Instrument as _;

use super::actor::{AccountEvent, Busy, BusyGuard};
use super::encrypted_state::room_name;
use super::history::{Loads, ProfileIndexes, ignored};
use super::links::LinkedEvent;
use super::message_index::content::{fold, folded};
pub use super::message_index::lines::Reaches;
use super::message_index::table::{FoundRow, Looked, Query};
use super::message_index::{IndexError, MessageIndex, StopWhenGone};
use super::rows::{Keys, Person, RoomKey};
use super::waits::WaitsFor;
use crate::fault::{self, Fault};
use crate::log_events;
use crate::storage::AcctId;

mod others;

/// How many results a search shows at most; it counts the rest.
pub const RESULTS: usize = 200;

/// How many characters of a message a result shows at most.
const EXCERPT: usize = 180;

/// How many events a page of older messages asks for.
const OLDER_EVENTS: u16 = 100;

/// How many pages one request for older messages may ask the homeserver
/// for while they bring nothing to search.
const OLDER_PAGES: u32 = 10;

/// How long a search of every room waits for the next keystroke before it
/// starts reading.
const SETTLE: Duration = Duration::from_millis(150);

/// How long a search of every room waits after each look before it looks
/// again, while rooms are still being read into the index.
const PROGRESS: Duration = Duration::from_millis(500);

/// How often a search under way looks whether a newer query waits.
const NEWER: Duration = Duration::from_millis(20);

/// How long after a change of its room an open search looks again, so that
/// a busy room is not searched again for every message.
const CHANGED: Duration = Duration::from_secs(1);

/// Where a search looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SearchScope {
    /// One room.
    Room(RoomKey),
    /// Every room the account has joined.
    Account,
}

/// What `text`, as somebody typed it, says of where and when to look (MS-15,
/// MS-17).
pub fn narrowed(text: &str) -> Narrowing {
    narrowing(&fold(text))
}

/// What the window knows of a query and the account does not.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Bounds {
    /// What the window calls the account, which `account:` finds it by
    /// beside its user ID.
    pub names: Vec<String>,
    /// The moments of the days the query wants ([`narrowed`]); none for all.
    pub stretch: Option<Stretch>,
}

/// A search command from the UI, which numbers its searches (`search`).
pub enum SearchCommand {
    /// Start a search. A search of a room reads the room's messages at once
    /// and sends how many there are.
    Open {
        /// The search's number.
        search: u64,
        /// Where it looks. A second open of the same number starts over.
        scope: SearchScope,
    },
    /// Search for `text`, in place of the search's query before it.
    Query {
        /// The search's number.
        search: u64,
        /// The query's number, which its results carry.
        asked: u64,
        /// What the user typed.
        text: String,
        /// Where and when to look, as the window reads the query.
        bounds: Bounds,
    },
    /// Load older messages of the search's room, until one comes that the
    /// search did not hold (MS-10), and search them too. Does nothing in a
    /// search of every room.
    Older {
        /// The search's number.
        search: u64,
    },
    /// Say where a message found is: its row, when its room's live timeline
    /// has loaded it, or else a number the event panel asks for it with.
    Locate {
        /// The message's number, [`Found::hit`].
        hit: u64,
        /// Answered with its room and place, or `None` for a number never
        /// given.
        done: oneshot::Sender<Option<(RoomKey, LinkedEvent)>>,
    },
    /// End a search.
    Close {
        /// The search's number.
        search: u64,
    },
}

impl std::fmt::Debug for SearchCommand {
    /// Without the query.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Open { search, scope } => f
                .debug_struct("Open")
                .field("search", search)
                .field("scope", scope)
                .finish(),
            Self::Query { search, asked, .. } => f
                .debug_struct("Query")
                .field("search", search)
                .field("asked", asked)
                .finish_non_exhaustive(),
            Self::Older { search } => f.debug_struct("Older").field("search", search).finish(),
            Self::Locate { hit, .. } => f
                .debug_struct("Locate")
                .field("hit", hit)
                .finish_non_exhaustive(),
            Self::Close { search } => f.debug_struct("Close").field("search", search).finish(),
        }
    }
}

/// A channel for [`SearchCommand::Locate`]'s answer.
#[expect(clippy::type_complexity, reason = "the two ends of one channel")]
pub fn locate_reply() -> (
    oneshot::Sender<Option<(RoomKey, LinkedEvent)>>,
    oneshot::Receiver<Option<(RoomKey, LinkedEvent)>>,
) {
    oneshot::channel()
}

/// What a message has besides words, which a `has:` filter finds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Has {
    /// An image.
    Image,
    /// A video.
    Video,
    /// A voice message or other audio.
    Audio,
    /// Any other file.
    File,
    /// A poll.
    Poll,
    /// A sticker.
    Sticker,
}

impl Has {
    /// The word after `has:`.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Image => "image",
            Self::Video => "video",
            Self::Audio => "audio",
            Self::File => "file",
            Self::Poll => "poll",
            Self::Sticker => "sticker",
        }
    }
}

/// The word after `has:` that finds a message with a web link.
pub const HAS_LINK: &str = "link";

/// A message, as the UI may compare it with what another account of the
/// profile found: an opaque handle with equality. Two are equal where the
/// accounts hold the message alike: the same room, event, sender, time, text
/// and attachment (D892). What is in it is private, and its `Debug` prints
/// none.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct MessageRef {
    room: OwnedRoomId,
    event: OwnedEventId,
    sender: OwnedUserId,
    time: u64,
    has: Option<Has>,
    /// The whole text, not only the part shown.
    text: String,
}

impl std::fmt::Debug for MessageRef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("MessageRef(..)")
    }
}

impl MessageRef {
    /// The handle of an event of a room, for a test's answers; none where
    /// either ID is none.
    #[must_use]
    pub fn of(room: &str, event: &str, text: &str) -> Option<Self> {
        Some(Self {
            room: room.try_into().ok()?,
            event: event.try_into().ok()?,
            sender: "@sender:example.org".try_into().ok()?,
            time: 0,
            has: None,
            text: text.to_owned(),
        })
    }
}

/// A message a search found.
#[derive(Clone, PartialEq, Eq)]
pub struct Found {
    /// The message's number, the same in every result list of the account.
    pub hit: u64,
    /// The message itself, to tell whether another account found it too.
    pub message: MessageRef,
    /// The room it is in.
    pub room: RoomKey,
    /// Who sent it.
    pub sender: Person,
    /// When the sender's server says it was sent, in milliseconds since the
    /// Unix epoch.
    pub time: u64,
    /// What it has besides words.
    pub has: Option<Has>,
    /// The part of its text to show, on one line.
    pub text: String,
    /// The byte ranges of `text` the query's words stand at, in order and
    /// apart.
    pub marks: Vec<Range<usize>>,
    /// Whether the message goes on before and after `text`.
    pub cut: (bool, bool),
}

impl std::fmt::Debug for Found {
    /// Without the text and the sender's name.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Found")
            .field("hit", &self.hit)
            .field("room", &self.room)
            .field("has", &self.has)
            .finish_non_exhaustive()
    }
}

/// Whether a search can load older messages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Older {
    /// It searches every room, and loads nothing.
    Never,
    /// It can.
    Can,
    /// It is doing so.
    Loading,
    /// The last request failed; it can be made again.
    Failed,
    /// All of the room is here, back to its start.
    Start,
}

/// What a search holds so far.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchResults {
    /// The search's number.
    pub search: u64,
    /// The number of the query these are the results of; 0 before the
    /// first.
    pub asked: u64,
    /// The newest messages found, newest first, [`RESULTS`] at most.
    pub hits: Vec<Found>,
    /// How many messages were found in all.
    pub found: usize,
    /// How many messages were looked through: those of the rooms and days
    /// the query leaves in.
    pub looked: usize,
    /// When the oldest of those was sent, in milliseconds since the Unix
    /// epoch.
    pub oldest: Option<u64>,
    /// How many messages there are that the account could not decrypt, and
    /// so did not look through.
    pub unreadable: usize,
    /// Whether rooms are left to look through.
    pub running: bool,
    /// Whether the messages of a room could not be read.
    pub failed: bool,
    /// Whether older messages can be loaded.
    pub older: Older,
    /// How much of the rooms looked through is here; `None` where nothing
    /// was looked through.
    pub reaches: Option<Reaches>,
}

/// What the actor tells the UI about searches.
#[derive(Debug)]
pub enum SearchEvent {
    /// A search's results, whole, in place of those before.
    Results(Box<SearchResults>),
}

/// The messages found so far, each by the number the UI has for it.
#[derive(Default)]
pub(super) struct Numbers {
    next: u64,
    events: HashMap<u64, (RoomKey, OwnedEventId)>,
    numbers: HashMap<(RoomKey, OwnedEventId), u64>,
}

impl Numbers {
    /// The number of `event` in `room`, made on first sight.
    fn number(&mut self, room: RoomKey, event: &OwnedEventId) -> u64 {
        let named = (room, event.clone());
        if let Some(number) = self.numbers.get(&named) {
            return *number;
        }
        self.next += 1;
        self.events.insert(self.next, named.clone());
        self.numbers.insert(named, self.next);
        self.next
    }
}

/// What a search's task is asked, and the busy count raised for it until
/// it is answered or a newer one takes its place.
type Asked = (Ask, BusyGuard);

/// What a search's task can be asked.
enum Ask {
    Query {
        asked: u64,
        text: String,
        bounds: Bounds,
    },
    Older,
}

/// An open search.
struct Open {
    asks: mpsc::UnboundedSender<Asked>,
    task: AbortHandle,
}

/// The account's open searches.
pub struct Searches {
    client: Client,
    keys: Keys,
    events: mpsc::UnboundedSender<AccountEvent>,
    busy: Busy,
    index: MessageIndex,
    /// Which account this is, and what it shares with the others of its
    /// profile.
    shares: Option<(AcctId, ProfileIndexes)>,
    numbers: Arc<Mutex<Numbers>>,
    /// Noted in when the user loads messages here.
    loads: Loads,
    open: HashMap<u64, Open>,
    /// The tasks of the open searches, and of closed ones until they ended.
    tasks: JoinSet<()>,
}

impl Searches {
    /// None open. They look in `index`, which follows the event cache of
    /// `client`.
    pub fn new(
        client: Client,
        keys: Keys,
        events: mpsc::UnboundedSender<AccountEvent>,
        busy: Busy,
        index: MessageIndex,
    ) -> Self {
        Self {
            client,
            keys,
            events,
            busy,
            index,
            shares: None,
            numbers: Arc::default(),
            loads: Loads::default(),
            open: HashMap::new(),
            tasks: JoinSet::new(),
        }
    }

    /// Asks the indexes of the other accounts in `indexes` too, for the rooms
    /// that one of them fetches for `acct` (D895).
    #[must_use]
    pub(super) fn with_shares(mut self, acct: AcctId, indexes: Option<ProfileIndexes>) -> Self {
        self.shares = indexes.map(|indexes| (acct, indexes));
        self
    }

    /// Goes on with the numbers of the account's last actor (D541).
    #[must_use]
    pub(super) fn with_numbers(mut self, numbers: Arc<Mutex<Numbers>>) -> Self {
        self.numbers = numbers;
        self
    }

    /// Notes in `loads` when the user loads messages here.
    #[must_use]
    pub(super) fn with_loads(mut self, loads: Loads) -> Self {
        self.loads = loads;
        self
    }

    /// Starts the search numbered `search`, in place of one open under the
    /// number.
    pub fn open(&mut self, search: u64, scope: SearchScope) {
        self.close(search);
        while self.tasks.try_join_next().is_some() {}
        let (asks, asked) = mpsc::unbounded_channel();
        let task = Task {
            client: self.client.clone(),
            keys: self.keys.clone(),
            events: self.events.clone(),
            busy: self.busy.clone(),
            numbers: Arc::clone(&self.numbers),
            loads: self.loads.clone(),
            search,
            asked: 0,
            query: Vec::new(),
            narrowing: narrowing(&[]),
            bounds: Bounds::default(),
            older: match scope {
                SearchScope::Room(_) => Older::Can,
                SearchScope::Account => Older::Never,
            },
            // Before the first look, so no change is missed between the two.
            changes: self.index.changes(),
            index: self.index.clone(),
            shares: self.shares.clone(),
            people: HashMap::new(),
            unread: false,
        };
        let task = self.tasks.spawn(task.serve(scope, asked).in_current_span());
        self.open.insert(search, Open { asks, task });
    }

    /// Searches for `text` in an open search, within `bounds`.
    pub fn query(&self, search: u64, asked: u64, text: String, bounds: Bounds) {
        self.ask(
            search,
            Ask::Query {
                asked,
                text,
                bounds,
            },
        );
    }

    /// Loads older messages of an open search's room.
    pub fn older(&self, search: u64) {
        self.ask(search, Ask::Older);
    }

    fn ask(&self, search: u64, ask: Ask) {
        if let Some(open) = self.open.get(&search) {
            let _ended = open.asks.send((ask, self.busy.raise()));
        }
    }

    /// The room and the event of a message found.
    pub(super) fn event(&self, hit: u64) -> Option<(RoomKey, OwnedEventId)> {
        let numbers = self.numbers.lock().unwrap_or_else(PoisonError::into_inner);
        numbers.events.get(&hit).cloned()
    }

    /// Ends a search, if it is open.
    pub fn close(&mut self, search: u64) {
        if let Some(open) = self.open.remove(&search) {
            open.task.abort();
        }
    }

    /// Ends every search, and returns once none holds the client any more.
    pub async fn stop(&mut self) {
        self.open.clear();
        self.tasks.shutdown().await;
    }
}

/// The results of a run.
#[derive(Default)]
struct Run {
    hits: Vec<Found>,
    looked: Looked,
    failed: bool,
    reaches: Option<Reaches>,
}

/// A sender of a room, and the words the `from:` filters find them by.
type Sender = (Person, Vec<Vec<u32>>);

/// What a message found shows: the part of its text the core picks, and
/// where the query's words stand in it.
fn show(message: &FoundRow, room: RoomKey, sender: Person, hit: u64, query: &[u32]) -> Found {
    let folded_text = fold(&message.text);
    // Where in the text each code point of the folded text came from, and
    // where the character after it begins.
    let mut from: Vec<Range<usize>> = Vec::with_capacity(folded_text.len());
    for (at, c) in message.text.char_indices() {
        let place = at..at + c.len_utf8();
        from.extend(folded(c).map(|_| place.clone()));
    }
    let bytes = |start: usize, end: usize| -> Option<Range<usize>> {
        let first = from.get(start)?.start;
        let last = from.get(end.checked_sub(1)?)?.end;
        (first < last).then_some(first..last)
    };
    let spans = text_spans(query, &folded_text);
    let part = excerpt(folded_text.len(), spans.first().copied(), EXCERPT);
    let shown = bytes(part.start, part.end).unwrap_or(0..0);
    let mut marks: Vec<Range<usize>> = Vec::new();
    for span in &spans {
        let Some(place) = bytes(span.start, span.end) else {
            continue;
        };
        let start = place.start.max(shown.start);
        let end = place.end.min(shown.end);
        if start >= end {
            continue;
        }
        let (start, end) = (start - shown.start, end - shown.start);
        // Two spans can come from one character that folds to several.
        match marks.last_mut() {
            Some(last) if last.end >= start => last.end = last.end.max(end),
            _ => marks.push(start..end),
        }
    }
    Found {
        hit,
        message: MessageRef {
            room: message.room.clone(),
            event: message.event.clone(),
            sender: message.sender.clone(),
            time: message.time,
            has: message.has,
            text: message.text.clone(),
        },
        room,
        sender,
        time: message.time,
        has: message.has,
        cut: (shown.start > 0, shown.end < message.text.len()),
        text: message
            .text
            .get(shown)
            .map_or_else(String::new, ToOwned::to_owned),
        marks,
    }
}

/// The words the filter `filter` finds somebody or something by: each word of
/// its names, each whole name without its spaces, and its ID with and without
/// the `@` or `#` in front.
fn marks_of<'a>(
    filter: &str,
    names: impl IntoIterator<Item = &'a str>,
    id: Option<&str>,
) -> Vec<Vec<u32>> {
    let mut words: Vec<String> = Vec::new();
    for name in names {
        words.extend(name.split_whitespace().map(ToOwned::to_owned));
        words.push(name.split_whitespace().collect());
    }
    if let Some(id) = id {
        words.push(id.to_owned());
        words.push(id.trim_start_matches(['@', '#']).to_owned());
    }
    words
        .into_iter()
        .filter(|word| !word.is_empty())
        .map(|word| fold(&format!("{filter}:{word}")))
        .collect()
}

/// The words `in:` finds `room` by: those of its name, as the navigator has
/// it, and its main address.
fn room_marks(keys: &Keys, room: &Room) -> Vec<Vec<u32>> {
    let empty = matches!(room.cached_display_name(), Some(RoomDisplayName::Empty));
    let name = room_name(keys, room).filter(|_| !empty);
    let address = room.canonical_alias();
    marks_of(
        "in",
        name.as_deref(),
        address.as_ref().map(|address| address.as_str()),
    )
}

/// A chunk of a room's events in the event cache's store: its number and
/// how many events it holds. A gap, which stands for events not asked for
/// yet, holds none.
type Chunk = (ChunkIdentifier, usize);

/// Whether a page the event cache gave came from its own store, by the
/// chunks the store kept before and after it. Reading one changes nothing
/// there, and a page of the homeserver's takes the place of a gap or
/// changes which gap is left (matrix-sdk 0.20.1,
/// `event_cache/caches/room/pagination.rs`). Chunks that could not be read
/// say nothing, so the page counts as the homeserver's.
fn read_from_store(before: Option<&[Chunk]>, after: Option<&[Chunk]>) -> bool {
    before.is_some() && before == after
}

/// Waits for a message of `room` to change, or for changes to be missed; for
/// ever once the index is gone.
async fn change(changes: &mut broadcast::Receiver<OwnedRoomId>, room: &RoomId) {
    loop {
        match changes.recv().await {
            Ok(changed) if changed != room => {}
            Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => return,
            Err(broadcast::error::RecvError::Closed) => break,
        }
    }
    std::future::pending::<()>().await;
}

/// Looks for `query` in `index`; `None` when something newer is asked
/// meanwhile.
async fn look_in(
    index: &MessageIndex,
    query: Query,
    asks: &mpsc::UnboundedReceiver<Asked>,
) -> Result<Option<Looked>, IndexError> {
    let stop = StopWhenGone::default();
    let mut looking = std::pin::pin!(index.look(query, Arc::clone(&stop.0)));
    loop {
        tokio::select! {
            biased;
            looked = &mut looking => return looked,
            () = tokio::time::sleep(NEWER) => {
                if !asks.is_empty() {
                    stop.0.store(true, Ordering::Relaxed);
                }
            }
        }
    }
}

/// The task of one search.
struct Task {
    client: Client,
    keys: Keys,
    events: mpsc::UnboundedSender<AccountEvent>,
    busy: Busy,
    index: MessageIndex,
    shares: Option<(AcctId, ProfileIndexes)>,
    numbers: Arc<Mutex<Numbers>>,
    loads: Loads,
    search: u64,
    asked: u64,
    /// The query, with its case folded.
    query: Vec<u32>,
    /// What it says of where and when to look, and what is left to look for.
    narrowing: Narrowing,
    /// What the window says of it.
    bounds: Bounds,
    older: Older,
    /// The rooms whose messages changed.
    changes: broadcast::Receiver<OwnedRoomId>,
    /// The senders looked up for the query so far.
    people: HashMap<(OwnedRoomId, OwnedUserId), Sender>,
    /// Whether the stored messages of the room searched could not be read.
    unread: bool,
}

impl Task {
    async fn serve(mut self, scope: SearchScope, mut asks: mpsc::UnboundedReceiver<Asked>) {
        match scope {
            SearchScope::Room(key) => {
                let room = self
                    .keys
                    .room_id(key)
                    .and_then(|id| self.client.get_room(&id));
                let Some(room) = room else {
                    tracing::warn!(name: log_events::ACCOUNT_SEARCH_FAILED, stage = "room", why = "unknown_room");
                    let run = Run {
                        failed: true,
                        ..Run::default()
                    };
                    self.older = Older::Never;
                    let _gone = self.send(run, false);
                    return;
                };
                {
                    let _busy = self.busy.raise();
                    self.unread = !self.index.read(room.room_id()).await;
                    self.search_room(&room, &asks).await;
                }
                // When to look again after a change.
                let mut again: Option<Instant> = None;
                loop {
                    let due = again.unwrap_or_else(Instant::now);
                    tokio::select! {
                        biased;
                        ask = asks.recv() => {
                            let Some((ask, _busy)) = ask else { return };
                            let older = self.take(ask, &mut asks);
                            self.search_room(&room, &asks).await;
                            if older {
                                self.load_older(&room, &mut asks).await;
                            }
                        }
                        () = tokio::time::sleep_until(due.into()), if again.is_some() => {
                            again = None;
                            let _busy = self.busy.raise();
                            self.people.clear();
                            self.search_room(&room, &asks).await;
                        }
                        () = change(&mut self.changes, room.room_id()) => {
                            again.get_or_insert_with(|| Instant::now() + CHANGED);
                        }
                    }
                }
            }
            SearchScope::Account => {
                while let Some((ask, _busy)) = asks.recv().await {
                    tokio::time::sleep(SETTLE).await;
                    let _never = self.take(ask, &mut asks);
                    self.search_account(&asks).await;
                }
            }
        }
    }

    /// Takes `ask` and every ask that waits behind it: the newest query
    /// stands. Answers whether one of them asked for older messages.
    fn take(&mut self, ask: Ask, asks: &mut mpsc::UnboundedReceiver<Asked>) -> bool {
        let mut older = false;
        // Names change; those of one query are looked up once.
        self.people.clear();
        let mut next = Some(ask);
        while let Some(ask) = next {
            match ask {
                Ask::Query {
                    asked,
                    text,
                    bounds,
                } => {
                    self.asked = asked;
                    self.query = fold(&text);
                    self.narrowing = narrowing(&self.query);
                    self.bounds = bounds;
                }
                Ask::Older => older = true,
            }
            next = asks.try_recv().ok().map(|(ask, _busy)| ask);
        }
        older
    }

    /// Searches the room, unless something newer is asked meanwhile.
    async fn search_room(&mut self, room: &Room, asks: &mpsc::UnboundedReceiver<Asked>) {
        let Some(mut run) = self.look(vec![room.room_id().to_owned()], asks).await else {
            return;
        };
        run.failed |= self.unread;
        if self.older != Older::Loading {
            log_run("room", &run);
        }
        let _gone = self.send(run, false);
    }

    /// Searches every joined room of the account, and again while rooms are
    /// read into the index, until something newer is asked.
    async fn search_account(&mut self, asks: &mpsc::UnboundedReceiver<Asked>) {
        // A query without a word that narrows nothing finds nothing (MS-18),
        // and an account the query leaves out is not looked through.
        let empty = self.narrowing.rest.iter().all(|c| *c == u32::from(' '));
        if (empty && !self.narrowing.narrows) || !self.wants_account() {
            let _gone = self.send(Run::default(), false);
            return;
        }
        let mut unread = self.index.read_all();
        self.index.settle().await;
        loop {
            let running = *unread.borrow_and_update() > 0;
            let rooms = self
                .client
                .joined_rooms()
                .iter()
                .filter(|room| !room.is_space())
                .map(|room| room.room_id().to_owned())
                .collect();
            let Some(run) = self.look(rooms, asks).await else {
                return;
            };
            if !running {
                log_run("account", &run);
            }
            if !self.send(run, running) || !running {
                return;
            }
            let next = Instant::now() + PROGRESS;
            while Instant::now() < next || !unread.has_changed().unwrap_or(true) {
                if !asks.is_empty() {
                    return;
                }
                tokio::time::sleep(NEWER).await;
            }
        }
    }

    /// Loads older messages of the room until the core says to stop
    /// (MS-10), and searches them. A query typed meanwhile is answered
    /// while the page is on its way.
    async fn load_older(&mut self, room: &Room, asks: &mut mpsc::UnboundedReceiver<Asked>) {
        let opened = match self.client.event_cache() {
            Some(cache) => cache
                .room(room.room_id())
                .await
                .map_err(|error| Fault::of(&error).why),
            None => Err("event_cache"),
        };
        let (cache, _drop_handles) = match opened {
            Ok(opened) => opened,
            Err(why) => {
                self.older = Older::Failed;
                tracing::warn!(name: log_events::ACCOUNT_SEARCH_FAILED, stage = "older", why);
                self.search_room(room, asks).await;
                return;
            }
        };
        let _load = self
            .loads
            .begin(WaitsFor::Search, self.keys.room(room.room_id()));
        self.index.settle().await;
        let before = self.index.added(room.room_id());
        self.older = Older::Loading;
        self.search_room(room, asks).await;
        let pages = cache.pagination();
        let mut left = OLDER_PAGES;
        // The pages the event cache reads from its own store come first.
        // They ask the homeserver nothing and bring nothing new, and there
        // are only so many, so they do not count.
        let mut kept = self.chunks(room.room_id()).await;
        let (mut brought, mut reached_start, mut failed) = (false, false, false);
        while loads_on(brought, reached_start, failed, left) {
            let mut page = std::pin::pin!(pages.run_backwards_once(OLDER_EVENTS));
            let outcome = loop {
                tokio::select! {
                    biased;
                    outcome = &mut page => break outcome,
                    ask = asks.recv() => {
                        let Some((ask, _busy)) = ask else { return };
                        let _already = self.take(ask, asks);
                        self.search_room(room, asks).await;
                    }
                }
            };
            let outcome = match outcome {
                Ok(outcome) => outcome,
                Err(error) => {
                    let key = self.keys.room(room.room_id());
                    fault::failed_in("search_older", key.0, Fault::of(&error));
                    failed = true;
                    continue;
                }
            };
            reached_start = outcome.reached_start;
            let now = self.chunks(room.room_id()).await;
            // The event cache gives an empty page, too, when it could ask
            // nobody.
            if outcome.events.is_empty() || !read_from_store(kept.as_deref(), now.as_deref()) {
                kept = now;
                left -= 1;
                self.index.settle().await;
                brought = self.index.added(room.room_id()) > before;
            }
        }
        log_events::ended!(
            !failed, debug | warn,
            name: log_events::ACCOUNT_SEARCH_OLDER,
            pages = OLDER_PAGES - left,
            brought,
            ok = !failed
        );
        self.older = if failed {
            Older::Failed
        } else if reached_start {
            Older::Start
        } else {
            Older::Can
        };
        self.search_room(room, asks).await;
    }

    /// The chunks the event cache's store keeps of `room`, sorted; `None` if
    /// they cannot be read.
    async fn chunks(&self, room: &RoomId) -> Option<Vec<Chunk>> {
        let store = self.client.event_cache_store().lock().await.ok()?;
        let (EventCacheStoreLockState::Clean(store) | EventCacheStoreLockState::Dirty(store)) =
            store;
        let mut chunks: Vec<Chunk> = store
            .load_all_chunks_metadata(LinkedChunkId::Room(room))
            .await
            .ok()?
            .iter()
            .map(|chunk| (chunk.identifier, chunk.num_items))
            .collect();
        chunks.sort_unstable();
        Some(chunks)
    }

    /// Looks for the query in `rooms`; `None` when something newer was asked
    /// meanwhile.
    async fn look(
        &mut self,
        rooms: Vec<OwnedRoomId>,
        asks: &mpsc::UnboundedReceiver<Asked>,
    ) -> Option<Run> {
        let looked = self.try_look(rooms, asks).await;
        if looked.is_err() {
            tracing::warn!(name: log_events::ACCOUNT_SEARCH_FAILED, stage = "read", why = "index");
        }
        looked.unwrap_or_else(|IndexError| {
            Some(Run {
                failed: true,
                ..Run::default()
            })
        })
    }

    /// Whether the query leaves the account in (MS-16).
    fn wants_account(&self) -> bool {
        let id = self.client.user_id().map(UserId::as_str);
        let names = self.bounds.names.iter().map(String::as_str);
        place_wanted(&self.query, Place::Account, &marks_of("account", names, id))
    }

    /// Takes the rooms out of `rooms` that the query does not leave in
    /// (MS-16).
    fn keep_wanted(&self, rooms: &mut Vec<OwnedRoomId>) {
        if !self.wants_account() {
            rooms.clear();
        }
        // Without an `in:` even a room without a name is wanted.
        if place_wanted(&self.query, Place::Room, &[]) {
            return;
        }
        rooms.retain(|room| {
            self.client.get_room(room).is_some_and(|room| {
                place_wanted(&self.query, Place::Room, &room_marks(&self.keys, &room))
            })
        });
    }

    async fn try_look(
        &mut self,
        mut rooms: Vec<OwnedRoomId>,
        asks: &mpsc::UnboundedReceiver<Asked>,
    ) -> Result<Option<Run>, IndexError> {
        self.keep_wanted(&mut rooms);
        let mut senders = HashMap::new();
        if reads_senders(&self.narrowing.rest) {
            for (room, user) in self.index.senders(rooms.clone()).await? {
                let (_, marks) = self.sender(&room, &user).await;
                senders.insert((room, user), marks.clone());
            }
        }
        // The index still holds what they said before the account ignored
        // them, for when it no longer does.
        let ignored = ignored(&self.client).await?;
        // Before the look, which says what their indexes are asked for.
        let keepers = self.keepers(&rooms).await;
        let query = |rooms, senders| Query {
            rooms,
            asks: keepers.asks(),
            words: self.narrowing.rest.clone(),
            narrows: self.narrowing.narrows,
            stretch: self.bounds.stretch.unwrap_or(Stretch {
                from: None,
                until: None,
            }),
            senders,
            ignored: ignored.clone(),
        };
        let asked = query(rooms.clone(), senders);
        let elsewhere = query(Vec::new(), HashMap::new());
        let Some(mut looked) = look_in(&self.index, asked, asks).await? else {
            return Ok(None);
        };
        if !self
            .look_elsewhere(&keepers, &rooms, &elsewhere, &mut looked, asks)
            .await?
        {
            return Ok(None);
        }
        let reaches = (!rooms.is_empty()).then(|| {
            let mut reaches = Reaches::of(std::mem::take(&mut looked.holds));
            if looked.lacks {
                // Something is missing that no line says so of.
                reaches.cover = None;
            }
            reaches
        });
        let mut hits = Vec::with_capacity(looked.rows.len());
        for row in std::mem::take(&mut looked.rows) {
            let (person, _) = self.sender(&row.room, &row.sender).await;
            let person = person.clone();
            let room = self.keys.room(&row.room);
            let number = self
                .numbers
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .number(room, &row.event);
            hits.push(show(&row, room, person, number, &self.narrowing.rest));
        }
        Ok(Some(Run {
            hits,
            looked,
            // Nobody takes in what is written any more.
            failed: self.index.is_over(),
            reaches,
        }))
    }

    /// Who `user` is in `room`, from the store alone; somebody it does not
    /// know goes by their user ID.
    async fn sender(&mut self, room: &OwnedRoomId, user: &OwnedUserId) -> &Sender {
        let place = match self.people.entry((room.clone(), user.clone())) {
            Entry::Occupied(known) => return known.into_mut(),
            Entry::Vacant(place) => place,
        };
        let member = match self.client.get_room(room) {
            Some(room) => room.get_member_no_sync(user).await.ok().flatten(),
            None => None,
        };
        let person = Person::new(
            &self.keys,
            user,
            member
                .as_ref()
                .and_then(|m| m.display_name().map(ToOwned::to_owned)),
            member.as_ref().and_then(|m| m.avatar_url()),
        );
        let marks = marks_of("from", person.display_name(), Some(user.as_str()));
        place.insert((person, marks))
    }

    /// Sends the results of a run; `false` once nobody listens.
    fn send(&self, run: Run, running: bool) -> bool {
        let results = SearchResults {
            search: self.search,
            asked: self.asked,
            hits: run.hits,
            found: run.looked.found,
            looked: run.looked.looked,
            oldest: run.looked.oldest,
            unreadable: run.looked.unreadable,
            running,
            failed: run.failed,
            older: match (self.older, run.reaches) {
                // All of the room is in the index, fetched for it (D893).
                (Older::Can | Older::Failed, Some(reaches))
                    if reaches.rooms == 1 && reaches.cover == Some(Cover::Whole) =>
                {
                    Older::Start
                }
                (older, _) => older,
            },
            reaches: run.reaches,
        };
        self.events
            .send(AccountEvent::Search(SearchEvent::Results(Box::new(
                results,
            ))))
            .is_ok()
    }
}

/// Logs a finished run by its counts.
fn log_run(scope: &'static str, run: &Run) {
    tracing::debug!(
        name: log_events::ACCOUNT_SEARCH_RUN,
        scope,
        looked = run.looked.looked,
        found = run.looked.found,
        unreadable = run.looked.unreadable
    );
}

#[cfg(test)]
#[path = "search_tests.rs"]
mod tests;
