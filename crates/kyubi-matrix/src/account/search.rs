// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Message search in the account actor, for the search view
//! ([D360, D361](../../../docs/architecture.md#decision-records);
//! [ui-and-keyboard.md, Search](../../../../docs/ui-and-keyboard.md#search)).
//!
//! A search reads the messages the account's own event cache holds, which
//! is encrypted at rest as the rest of the account's store is, and keeps no
//! index: nothing new is written, and no query leaves the machine. The UI
//! sends [`SearchCommand`]s inside `Command::Search` and drains
//! [`SearchEvent`]s from `AccountEvent::Search`. It names a message found by
//! a number made here, never by an event ID.
//!
//! Each open search has a task of its own, which takes the newest query and
//! drops those before it. A search of one room keeps the room's messages
//! while it is open, and reads and searches them again soon after the event
//! cache reports a change, so that a message deleted or edited meanwhile does
//! not stay as it was; a search of all the account's rooms reads them one room after
//! the other, the most recently active first, and sends what it has found
//! as it goes, so no more than one room's messages are held at once.
//!
//! This file is SDK glue and conversion (D18). Whether a query finds a
//! message, which edit of it is searched, which results are kept, what is
//! highlighted, which part of a long message is shown and whether one more
//! page is asked for are the core's answers
//! (`kyubi_core::message_search`, MS-1 to MS-11). What the core leaves to
//! its caller is done here: folding case, turning every white space of
//! Unicode into a space, joining the parts of a message with a space, and
//! the marks `from:` and `has:` match.
//!
//! Only [`SearchCommand::Older`] asks a server for anything: the account's
//! own homeserver for older messages of the room, through the event cache
//! as scrolling up in the room's timeline does (egress row 1).
//!
//! The query and the messages are content: neither is in a log, a snapshot
//! or a `Debug` output.

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use kyubi_core::message_search::{
    EditSeen, Hit, excerpt, hit_put, loads_on, message_found, standing_edit, text_spans,
};
use matrix_sdk::deserialized_responses::{TimelineEvent, TimelineEventKind};
use matrix_sdk::event_cache::RoomEventCacheGenericUpdate;
use matrix_sdk::ruma::events::poll::unstable_start::{
    UnstablePollStartContentBlock, UnstablePollStartEventContent,
};
use matrix_sdk::ruma::events::room::message::sanitize::remove_plain_reply_fallback;
use matrix_sdk::ruma::events::room::message::{MessageType, Relation};
use matrix_sdk::ruma::events::{
    AnyMessageLikeEventContent, AnySyncMessageLikeEvent, AnySyncTimelineEvent,
};
use matrix_sdk::ruma::{OwnedEventId, OwnedUserId, RoomId};
use matrix_sdk::{Client, Room};
use matrix_sdk_base::check_validity_of_replacement_events;
use matrix_sdk_base::event_cache::store::EventCacheStoreLockState;
use matrix_sdk_base::linked_chunk::{ChunkIdentifier, LinkedChunkId};
use tokio::sync::{broadcast, mpsc, oneshot};
use tokio::task::{AbortHandle, JoinSet};
use tracing::Instrument as _;

use super::actor::{AccountEvent, Busy, BusyGuard};
use super::links::LinkedEvent;
use super::notify::html_body;
use super::rows::{Keys, Person, RoomKey, SPOILER_TEXT, may_hold_spoiler};
use crate::fault::{self, Fault};
use crate::log_events;
use crate::markdown::without_spoilers;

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

/// How often a search of every room sends what it has found so far.
const PROGRESS: Duration = Duration::from_millis(100);

/// How long after a change of its room an open search looks again, so that
/// a busy room is not read again for every message.
const CHANGED: Duration = Duration::from_secs(1);

/// The event types a search reads. The store holds a decrypted event under
/// its own type, and one the account could not decrypt under
/// [`UNREADABLE`].
const SEARCHED: [&str; 3] = [
    "m.room.message",
    "m.sticker",
    "org.matrix.msc3381.poll.start",
];

/// The type of an event the account could not decrypt.
const UNREADABLE: &str = "m.room.encrypted";

/// Where a search looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SearchScope {
    /// One room.
    Room(RoomKey),
    /// Every room the account has joined.
    Account,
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

/// A message a search found.
#[derive(Clone, PartialEq, Eq)]
pub struct Found {
    /// The message's number, the same in every result list of the account.
    pub hit: u64,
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
    /// The start of the room is loaded.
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
    /// How many messages were looked through.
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
    Query { asked: u64, text: String },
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
    numbers: Arc<Mutex<Numbers>>,
    open: HashMap<u64, Open>,
    /// The tasks of the open searches, and of closed ones until they ended.
    tasks: JoinSet<()>,
}

impl Searches {
    /// None open.
    pub fn new(
        client: Client,
        keys: Keys,
        events: mpsc::UnboundedSender<AccountEvent>,
        busy: Busy,
    ) -> Self {
        Self {
            client,
            keys,
            events,
            busy,
            numbers: Arc::default(),
            open: HashMap::new(),
            tasks: JoinSet::new(),
        }
    }

    /// Goes on with the numbers of the account's last actor (D541).
    #[must_use]
    pub(super) fn with_numbers(mut self, numbers: Arc<Mutex<Numbers>>) -> Self {
        self.numbers = numbers;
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
            search,
            asked: 0,
            query: Arc::default(),
            older: match scope {
                SearchScope::Room(_) => Older::Can,
                SearchScope::Account => Older::Never,
            },
            // Before the first read, so no change is missed between the two.
            changes: self
                .client
                .event_cache()
                .map(matrix_sdk::event_cache::EventCache::subscribe_to_room_generic_updates),
            held: None,
        };
        let task = self.tasks.spawn(task.serve(scope, asked).in_current_span());
        self.open.insert(search, Open { asks, task });
    }

    /// Searches for `text` in an open search.
    pub fn query(&self, search: u64, asked: u64, text: String) {
        self.ask(search, Ask::Query { asked, text });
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

/// One message to search.
struct Message {
    event: OwnedEventId,
    time: u64,
    has: Option<Has>,
    /// Its text, the parts joined with a space and every white space a
    /// space.
    text: String,
    /// The code points of the text with its case folded.
    folded: Box<[u32]>,
    /// The words its filters find it by; shared among the messages of one
    /// sender that have the same.
    marks: Arc<Vec<Vec<u32>>>,
    /// Its sender's place in [`Corpus::senders`].
    sender: usize,
}

/// The messages of one room, oldest first.
struct Corpus {
    room: RoomKey,
    messages: Vec<Message>,
    senders: Vec<Person>,
    unreadable: usize,
}

/// Why a room's messages could not be read.
struct Unread;

/// The results of a run so far.
#[derive(Default)]
struct Run {
    hits: Vec<Hit>,
    /// What each kept hit shows, by the hit's number in this run.
    shown: HashMap<u64, Found>,
    next: u64,
    found: usize,
    looked: usize,
    oldest: Option<u64>,
    unreadable: usize,
    failed: bool,
}

impl Run {
    /// Searches one room more.
    fn room(&mut self, corpus: &Corpus, query: &[u32], numbers: &Mutex<Numbers>) {
        let first = self.next;
        for message in &corpus.messages {
            if message_found(query, &message.folded, &message.marks) {
                self.found += 1;
                hit_put(
                    &mut self.hits,
                    Hit {
                        time: message.time,
                        message: self.next,
                    },
                    RESULTS,
                );
            }
            self.next += 1;
        }
        self.looked += corpus.messages.len();
        self.unreadable += corpus.unreadable;
        // The messages of a corpus are in the order of their times.
        self.oldest = match (self.oldest, corpus.messages.first().map(|m| m.time)) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        let kept: HashSet<u64> = self.hits.iter().map(|hit| hit.message).collect();
        self.shown.retain(|message, _| kept.contains(message));
        for hit in &self.hits {
            let Some(message) = hit
                .message
                .checked_sub(first)
                .and_then(|at| corpus.messages.get(usize::try_from(at).ok()?))
            else {
                continue;
            };
            let Some(sender) = corpus.senders.get(message.sender) else {
                continue;
            };
            let number = numbers
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .number(corpus.room, &message.event);
            self.shown.insert(
                hit.message,
                show(message, corpus.room, sender, number, query),
            );
        }
    }
}

/// What a message found shows: the part of its text the core picks, and
/// where the query's words stand in it.
fn show(message: &Message, room: RoomKey, sender: &Person, hit: u64, query: &[u32]) -> Found {
    // Where in the text each code point of the folded text came from, and
    // where the character after it begins.
    let mut from: Vec<Range<usize>> = Vec::with_capacity(message.folded.len());
    for (at, c) in message.text.char_indices() {
        let place = at..at + c.len_utf8();
        from.extend(folded(c).map(|_| place.clone()));
    }
    let bytes = |start: usize, end: usize| -> Option<Range<usize>> {
        let first = from.get(start)?.start;
        let last = from.get(end.checked_sub(1)?)?.end;
        (first < last).then_some(first..last)
    };
    let spans = text_spans(query, &message.folded);
    let part = excerpt(message.folded.len(), spans.first().copied(), EXCERPT);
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
        room,
        sender: sender.clone(),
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

/// A character with its case folded: upper case first, so that `ß` and `ss`
/// are alike and so are the two small sigmas. A space stands for every
/// white space of Unicode.
fn folded(c: char) -> impl Iterator<Item = char> {
    let c = if c.is_whitespace() { ' ' } else { c };
    c.to_uppercase().flat_map(char::to_lowercase)
}

/// The code points of `text` with its case folded.
fn fold(text: &str) -> Vec<u32> {
    text.chars().flat_map(folded).map(u32::from).collect()
}

/// The words the `from:` filters find a sender by: each word of their
/// display name, the whole name without its spaces, and their user ID with
/// and without its `@`.
fn from_marks(name: Option<&str>, id: &str) -> Vec<Vec<u32>> {
    let mut words: Vec<String> = Vec::new();
    if let Some(name) = name {
        words.extend(name.split_whitespace().map(ToOwned::to_owned));
        words.push(name.split_whitespace().collect());
    }
    words.push(id.to_owned());
    words.push(id.trim_start_matches('@').to_owned());
    words
        .into_iter()
        .filter(|word| !word.is_empty())
        .map(|word| fold(&format!("from:{word}")))
        .collect()
}

/// What a message says and has: the parts of its text, and its kind.
struct Content {
    parts: Vec<String>,
    has: Option<Has>,
}

impl Content {
    /// The parts joined with a space, on one line.
    fn text(&self) -> String {
        self.parts
            .iter()
            .map(|part| part.trim())
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .map(|c| if c.is_whitespace() { ' ' } else { c })
            .collect()
    }
}

/// The most `<` a formatted body is read with here: the parser takes time
/// by the square of the nesting, and a room may hold many messages.
const MARKUP: usize = 1_000;

/// `body`, a message's text or its caption, with the spoilers of its
/// formatted body masked: `body` holds their text in the clear, and a
/// result has no way to reveal one. So what a spoiler hides is not found
/// either.
fn masked(message: &MessageType, body: &str) -> String {
    let Some(html) = html_body(message).filter(|html| may_hold_spoiler(html)) else {
        return body.to_owned();
    };
    if html.bytes().filter(|b| *b == b'<').count() > MARKUP {
        return SPOILER_TEXT.to_owned();
    }
    without_spoilers(&html).unwrap_or_else(|| SPOILER_TEXT.to_owned())
}

/// What a message of this type says; `None` for one that is no message to
/// read, such as a request to verify a device.
fn of_message(message: &MessageType) -> Option<Content> {
    let words = |text: &str| Content {
        parts: vec![masked(message, text)],
        has: None,
    };
    let file = |has: Has, name: &str, caption: Option<&str>| Content {
        parts: std::iter::once(name.to_owned())
            .chain(caption.map(|caption| masked(message, caption)))
            .collect(),
        has: Some(has),
    };
    Some(match message {
        MessageType::Text(m) => words(&m.body),
        MessageType::Notice(m) => words(&m.body),
        MessageType::Emote(m) => words(&m.body),
        MessageType::Location(m) => words(&m.body),
        MessageType::ServerNotice(m) => words(&m.body),
        MessageType::Image(m) => file(Has::Image, m.filename(), m.caption()),
        MessageType::Video(m) => file(Has::Video, m.filename(), m.caption()),
        MessageType::Audio(m) => file(Has::Audio, m.filename(), m.caption()),
        MessageType::File(m) => file(Has::File, m.filename(), m.caption()),
        MessageType::VerificationRequest(_) => return None,
        // A type the SDK does not know still has a body.
        other => words(other.body()),
    })
}

/// What a poll says: its question and its answers.
fn of_poll(poll: &UnstablePollStartContentBlock) -> Content {
    Content {
        parts: std::iter::once(&poll.question.text)
            .chain(poll.answers.iter().map(|answer| &answer.text))
            .cloned()
            .collect(),
        has: Some(Has::Poll),
    }
}

/// An event of a room as the search reads it.
enum Read {
    /// A message.
    Message(Content),
    /// An edit of `target`, whose new content is this one, if it can be
    /// read.
    Edit {
        target: OwnedEventId,
        content: Option<Content>,
    },
}

/// Reads an event; `None` for a deleted one and for one that is no message.
fn read(event: &TimelineEvent) -> Option<Read> {
    let AnySyncTimelineEvent::MessageLike(event) = event.raw().deserialize().ok()? else {
        return None;
    };
    if let AnySyncMessageLikeEvent::Sticker(sticker) = &event {
        return Some(Read::Message(Content {
            parts: vec![sticker.as_original()?.content.body.clone()],
            has: Some(Has::Sticker),
        }));
    }
    match event.original_content()? {
        AnyMessageLikeEventContent::RoomMessage(message) => Some(match &message.relates_to {
            Some(Relation::Replacement(edit)) => Read::Edit {
                target: edit.event_id.clone(),
                content: of_message(&edit.new_content.msgtype),
            },
            // A reply from an older client begins with a quotation of the
            // message it answers, which is not what its sender wrote.
            Some(Relation::Reply(_)) => {
                let mut content = of_message(&message.msgtype)?;
                if let [body] = content.parts.as_mut_slice() {
                    *body = remove_plain_reply_fallback(body).to_owned();
                }
                Read::Message(content)
            }
            _ => Read::Message(of_message(&message.msgtype)?),
        }),
        AnyMessageLikeEventContent::UnstablePollStart(poll) => match &poll {
            UnstablePollStartEventContent::New(poll) => {
                Some(Read::Message(of_poll(&poll.poll_start)))
            }
            UnstablePollStartEventContent::Replacement(edit) => Some(Read::Edit {
                target: edit.relates_to.event_id.clone(),
                content: Some(of_poll(&edit.relates_to.new_content.poll_start)),
            }),
            _ => None,
        },
        _ => None,
    }
}

/// Whether the edit `edit` is a valid edit of `message` by the spec's
/// rules.
fn valid_edit(message: &TimelineEvent, edit: &TimelineEvent) -> bool {
    check_validity_of_replacement_events(
        message.raw(),
        message.encryption_info().map(AsRef::as_ref),
        edit.raw(),
        edit.encryption_info().map(AsRef::as_ref),
    )
    .is_ok()
}

fn time_of(event: &TimelineEvent) -> u64 {
    event
        .timestamp_raw()
        .map_or(0, |time| u64::from(time.get()))
}

/// An edit: its event ID, the event, and its new content, if it can be read.
type Edit<'a> = (OwnedEventId, &'a TimelineEvent, Option<Content>);

/// What the marks of a message depend on: its sender's place, what it has,
/// and whether it has a link.
type MarkedBy = (usize, Option<Has>, bool);

/// Makes a room's messages of its events: each with its standing edit's
/// content (MS-9), what is deleted left out, in the order of their times.
fn corpus(
    room: RoomKey,
    events: &[TimelineEvent],
    unreadable: usize,
    people: Vec<(OwnedUserId, Person)>,
) -> Corpus {
    let mut messages: Vec<(OwnedEventId, &TimelineEvent, Content)> = Vec::new();
    let mut edits: HashMap<OwnedEventId, Vec<Edit<'_>>> = HashMap::new();
    for event in events {
        let Some(id) = event.event_id() else {
            continue;
        };
        match read(event) {
            Some(Read::Message(content)) => messages.push((id.to_owned(), event, content)),
            Some(Read::Edit { target, content }) => {
                edits
                    .entry(target)
                    .or_default()
                    .push((id.to_owned(), event, content));
            }
            None => {}
        }
    }
    let mut places: HashMap<OwnedUserId, usize> = HashMap::new();
    let mut names: Vec<Vec<Vec<u32>>> = Vec::new();
    let mut senders: Vec<Person> = Vec::new();
    for (id, person) in people {
        places.insert(id.clone(), senders.len());
        names.push(from_marks(person.display_name(), id.as_str()));
        senders.push(person);
    }
    let mut shared: HashMap<MarkedBy, Arc<Vec<Vec<u32>>>> = HashMap::new();
    let mut read: Vec<Message> = Vec::with_capacity(messages.len());
    for (id, event, mut content) in messages {
        let Some(sender) = event.sender().and_then(|s| places.get(&s).copied()) else {
            continue;
        };
        if let Some(mut edits) = edits.remove(&id) {
            // Of edits with one time the greatest event ID stands, which
            // is the spec's rule and the last listed here.
            edits.sort_by(|a, b| a.0.cmp(&b.0));
            let seen: Vec<EditSeen> = edits
                .iter()
                .map(|(_, edit, new)| EditSeen {
                    valid: new.is_some() && valid_edit(event, edit),
                    time: time_of(edit),
                })
                .collect();
            if let Some(new) = standing_edit(&seen)
                .and_then(|at| edits.get_mut(at))
                .and_then(|(_, _, new)| new.take())
            {
                content = new;
            }
        }
        let text = content.text();
        let link = text.contains("https://") || text.contains("http://");
        let marks = shared
            .entry((sender, content.has, link))
            .or_insert_with(|| {
                let has = content
                    .has
                    .map(Has::name)
                    .into_iter()
                    .chain(link.then_some(HAS_LINK))
                    .map(|has| fold(&format!("has:{has}")));
                Arc::new(
                    names
                        .get(sender)
                        .into_iter()
                        .flatten()
                        .cloned()
                        .chain(has)
                        .collect(),
                )
            });
        read.push(Message {
            event: id,
            time: time_of(event),
            has: content.has,
            folded: fold(&text).into(),
            text,
            marks: Arc::clone(marks),
            sender,
        });
    }
    // The core keeps hits of one time in the order it is given them.
    read.sort_by(|a, b| a.time.cmp(&b.time).then_with(|| a.event.cmp(&b.event)));
    Corpus {
        room,
        messages: read,
        senders,
        unreadable,
    }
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

/// Waits for the event cache to report a change of `room`, or that reports
/// were missed; for ever without a cache.
async fn change(
    changes: &mut Option<broadcast::Receiver<RoomEventCacheGenericUpdate>>,
    room: &RoomId,
) {
    if let Some(changes) = changes {
        loop {
            match changes.recv().await {
                Ok(update) if update.room_id != room => {}
                Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => return,
                Err(broadcast::error::RecvError::Closed) => break,
            }
        }
    }
    std::future::pending::<()>().await;
}

/// The task of one search.
struct Task {
    client: Client,
    keys: Keys,
    events: mpsc::UnboundedSender<AccountEvent>,
    busy: Busy,
    numbers: Arc<Mutex<Numbers>>,
    search: u64,
    asked: u64,
    query: Arc<[u32]>,
    older: Older,
    /// The event cache's reports; none for a client that keeps no cache.
    changes: Option<broadcast::Receiver<RoomEventCacheGenericUpdate>>,
    /// The messages of the room searched, once read.
    held: Option<Arc<Corpus>>,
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
                    tracing::warn!(name: log_events::ACCOUNT_SEARCH_FAILED, stage = "room");
                    let run = Run {
                        failed: true,
                        ..Run::default()
                    };
                    self.older = Older::Never;
                    let _gone = self.send(&run, false);
                    return;
                };
                {
                    let _busy = self.busy.raise();
                    self.search_room(key, &room).await;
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
                            self.search_room(key, &room).await;
                            if older {
                                self.load_older(key, &room, &mut asks).await;
                            }
                        }
                        () = tokio::time::sleep_until(due.into()), if again.is_some() => {
                            again = None;
                            let _busy = self.busy.raise();
                            self.search_room(key, &room).await;
                        }
                        () = change(&mut self.changes, room.room_id()) => {
                            self.held = None;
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
        let mut next = Some(ask);
        while let Some(ask) = next {
            match ask {
                Ask::Query { asked, text } => {
                    self.asked = asked;
                    self.query = fold(&text).into();
                }
                Ask::Older => older = true,
            }
            next = asks.try_recv().ok().map(|(ask, _busy)| ask);
        }
        older
    }

    /// Searches the room's messages, read again if they changed.
    async fn search_room(&mut self, key: RoomKey, room: &Room) {
        if self.changed(room.room_id()) {
            self.held = None;
        }
        let held = match self.held.take() {
            Some(held) => Ok(held),
            None => self.read(key, room).await.map(Arc::new),
        };
        let mut run = Run::default();
        match held {
            Ok(held) => {
                run = self.run(run, Arc::clone(&held)).await;
                self.held = Some(held);
            }
            Err(Unread) => run.failed = true,
        }
        if self.older != Older::Loading {
            log_run("room", &run);
        }
        let _gone = self.send(&run, false);
    }

    /// Searches every joined room of the account, the most recently active
    /// first, until a newer query waits.
    async fn search_account(&mut self, asks: &mpsc::UnboundedReceiver<Asked>) {
        let mut run = Run::default();
        // A query without a word finds nothing (MS-1), so no room is read
        // for it.
        if self.query.iter().all(|code| *code == u32::from(' ')) {
            let _gone = self.send(&run, false);
            return;
        }
        let mut rooms: Vec<Room> = self
            .client
            .joined_rooms()
            .into_iter()
            .filter(|room| !room.is_space())
            .collect();
        rooms.sort_by_key(|room| std::cmp::Reverse(room.latest_event_timestamp()));
        let mut sent = Instant::now();
        for room in &rooms {
            if !asks.is_empty() {
                return;
            }
            match self.read(self.keys.room(room.room_id()), room).await {
                Ok(corpus) => run = self.run(run, Arc::new(corpus)).await,
                Err(Unread) => run.failed = true,
            }
            if sent.elapsed() >= PROGRESS {
                sent = Instant::now();
                if !self.send(&run, true) {
                    return;
                }
            }
        }
        log_run("account", &run);
        let _gone = self.send(&run, false);
    }

    /// Loads older messages of the room until the core says to stop
    /// (MS-10), and searches them. A query typed meanwhile is answered
    /// while the page is on its way.
    async fn load_older(
        &mut self,
        key: RoomKey,
        room: &Room,
        asks: &mut mpsc::UnboundedReceiver<Asked>,
    ) {
        let opened = match self.client.event_cache() {
            Some(cache) => cache.room(room.room_id()).await.ok(),
            None => None,
        };
        let Some((cache, _drop_handles)) = opened else {
            self.older = Older::Failed;
            tracing::warn!(name: log_events::ACCOUNT_SEARCH_FAILED, stage = "older");
            self.search_room(key, room).await;
            return;
        };
        let before: HashSet<OwnedEventId> = self
            .held
            .iter()
            .flat_map(|held| held.messages.iter().map(|m| m.event.clone()))
            .collect();
        self.older = Older::Loading;
        self.search_room(key, room).await;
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
                        self.search_room(key, room).await;
                    }
                }
            };
            let outcome = match outcome {
                Ok(outcome) => outcome,
                Err(error) => {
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
                if let Ok(corpus) = self.read(key, room).await {
                    brought = corpus.messages.iter().any(|m| !before.contains(&m.event));
                    self.held = Some(Arc::new(corpus));
                }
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
        self.search_room(key, room).await;
    }

    /// Whether the event cache reported a change of `room` since it was
    /// asked last, or may have.
    fn changed(&mut self, room: &RoomId) -> bool {
        let mut changed = false;
        let Some(changes) = &mut self.changes else {
            return true;
        };
        loop {
            match changes.try_recv() {
                Ok(update) => changed |= update.room_id == room,
                Err(broadcast::error::TryRecvError::Lagged(_)) => changed = true,
                Err(
                    broadcast::error::TryRecvError::Empty | broadcast::error::TryRecvError::Closed,
                ) => return changed,
            }
        }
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

    /// The events of one type of `room` in the event cache's store.
    async fn room_events(&self, room: &RoomId, kind: &str) -> Result<Vec<TimelineEvent>, Unread> {
        let store = self
            .client
            .event_cache_store()
            .lock()
            .await
            .map_err(|_locked| Unread)?;
        let (EventCacheStoreLockState::Clean(store) | EventCacheStoreLockState::Dirty(store)) =
            store;
        store
            .get_room_events(room, Some(kind), None)
            .await
            .map_err(|_store| Unread)
    }

    /// Reads the messages the event cache holds of a room.
    async fn read(&self, key: RoomKey, room: &Room) -> Result<Corpus, Unread> {
        let corpus = self.try_read(key, room).await;
        if corpus.is_err() {
            tracing::warn!(name: log_events::ACCOUNT_SEARCH_FAILED, stage = "read");
        }
        corpus
    }

    async fn try_read(&self, key: RoomKey, room: &Room) -> Result<Corpus, Unread> {
        let mut events = Vec::new();
        for kind in SEARCHED {
            events.extend(self.room_events(room.room_id(), kind).await?);
        }
        let unreadable = self
            .room_events(room.room_id(), UNREADABLE)
            .await?
            .iter()
            .filter(|event| matches!(event.kind, TimelineEventKind::UnableToDecrypt { .. }))
            .count();
        let ids: HashSet<OwnedUserId> = events.iter().filter_map(TimelineEvent::sender).collect();
        let mut people = Vec::with_capacity(ids.len());
        for id in ids {
            // From the store alone; somebody it does not know goes by their
            // user ID.
            let member = room.get_member_no_sync(&id).await.ok().flatten();
            let person = Person::new(
                &self.keys,
                &id,
                member
                    .as_ref()
                    .and_then(|m| m.display_name().map(ToOwned::to_owned)),
                member.as_ref().and_then(|m| m.avatar_url()),
            );
            people.push((id, person));
        }
        tokio::task::spawn_blocking(move || corpus(key, &events, unreadable, people))
            .await
            .map_err(|_ended| Unread)
    }

    /// Searches one room's messages, off the runtime's own threads.
    async fn run(&self, mut run: Run, corpus: Arc<Corpus>) -> Run {
        let query = Arc::clone(&self.query);
        let numbers = Arc::clone(&self.numbers);
        tokio::task::spawn_blocking(move || {
            run.room(&corpus, &query, &numbers);
            run
        })
        .await
        .unwrap_or_else(|_ended| Run {
            failed: true,
            ..Run::default()
        })
    }

    /// Sends the results so far; `false` once nobody listens.
    fn send(&self, run: &Run, running: bool) -> bool {
        let results = SearchResults {
            search: self.search,
            asked: self.asked,
            hits: run
                .hits
                .iter()
                .filter_map(|hit| run.shown.get(&hit.message).cloned())
                .collect(),
            found: run.found,
            looked: run.looked,
            oldest: run.oldest,
            unreadable: run.unreadable,
            running,
            failed: run.failed,
            older: self.older,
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
        looked = run.looked,
        found = run.found,
        unreadable = run.unreadable
    );
}

#[cfg(test)]
#[path = "search_tests.rs"]
mod tests;
