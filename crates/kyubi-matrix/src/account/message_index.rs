// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The index of an account's messages
//! ([D890](../../../docs/architecture.md#decision-records);
//! [message-search-index.md](../../../../docs/plans/message-search-index.md)):
//! the text of every message the account's event cache has held, on disk
//! under the account's key, so that a search looks a word up instead of
//! reading every message.
//!
//! **What it holds.** Each message as its standing edit says, with what a
//! spoiler hides left out, and of a deleted message that it was deleted and
//! nothing else. The event cache lets go of messages; the index does not.
//!
//! **How it keeps up.** The event cache's store is wrapped ([`Watched`]), so
//! that the index hears of every event written, among them those decrypted
//! late and what is left of the deleted. A write is announced before it is
//! made and the room marked on disk; once the index holds what was written,
//! the mark goes. So a process that ends in between leaves the mark, and the
//! room's stored events are read again at the next start. What the index
//! makes of an event does not depend on the order or the number of its
//! sights (MI-1, MI-2), so reading a room and following it go on at once.
//!
//! **Who does the work.** One task of the account's actor
//! ([`MessageIndex::attend`]) takes in what is written, and reads the rooms
//! that were never read whole. Until it runs, and after it stopped, a write
//! has the room read again at the next start.
//!
//! **What is missing.** It also keeps, for each room, where events may be
//! missing (`lines`), from what the syncs bring (`syncs`). The old messages
//! are fetched by that record (`super::history`), straight into the index.
//!
//! What the index holds of an event, which edits may change a message and
//! which rooms are read again are the core's answers
//! (`kyubi_core::message_index`, MI-1 to MI-7); what is looked up for a
//! query is too (`kyubi_core::message_search`, MS-12 to MS-14), and what is
//! missing is `kyubi_core::history`'s (HF-1 to HF-18). Nothing here asks a
//! server for anything.

use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Duration;

use futures_util::StreamExt as _;
use futures_util::stream::BoxStream;
use kyubi_core::history::gathers;
use kyubi_core::message_index::{room_marked, write_begins, writes_applied};
use matrix_sdk::deserialized_responses::{TimelineEvent, TimelineEventKind};
use matrix_sdk::ruma::events::AnySyncTimelineEvent;
use matrix_sdk::ruma::room_version_rules::RedactionRules;
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{OwnedRoomId, OwnedUserId, RoomId};
use matrix_sdk::{Client, Room};
use matrix_sdk_base::event_cache::store::EventCacheStoreLockState;
use matrix_sdk_base::sync::{RoomUpdates, Timeline};
use rusqlite::Connection;
use tokio::sync::{broadcast, mpsc, oneshot, watch};
use tokio::task::JoinHandle;
use tracing::Instrument as _;

use super::AccountDirs;
use super::databases::Held as Databases;
use crate::fault::Fault;
use crate::key_pool;
use crate::log_events;
use crate::storage::AcctId;

pub(super) mod content;
pub(super) mod limits;
pub(super) mod lines;
mod store;
mod syncs;
pub(super) mod table;

use kyubi_core::history::limits::{Day, SpaceCut};
use limits::{Cut, Next};
use lines::{Missing, Page, Paged, Wanted, Wish};
pub use store::Watched;
pub(super) use syncs::{Asks, Following};
use table::{Change, Holding, Looked, Opened, Query};

/// How long after the account's start the rooms never read are read, unless
/// a search asks for them before: the start has enough to do.
const SETTLED: Duration = Duration::from_secs(10);

/// How many events are taken in at once, between which a search or a write
/// may use the index.
const AT_ONCE: usize = 500;

/// How many rooms' changes a search may fall behind.
const CHANGES: usize = 64;

/// How many sessions that events wait for are tried again at once, where
/// their keys may have come unheard.
const KEYS_AGAIN: usize = 500;

/// How long after the index failed to take in what a key opens every session
/// is asked about again.
const KEYS_REST: Duration = Duration::from_mins(10);

/// This computer's clock, in milliseconds since the Unix epoch.
pub(super) fn now_ms() -> u64 {
    super::notify::now_ms().unwrap_or(0)
}

/// How many bytes the index of `acct` takes, whose caches are under `cache`.
pub(super) fn size(cache: &Path, acct: AcctId) -> u64 {
    let dir = AccountDirs::new(cache, cache, acct).cache;
    table::files(&dir.join(table::FILE))
        .iter()
        .filter_map(|file| std::fs::metadata(file).ok())
        .fold(0, |sum, file| sum.saturating_add(file.len()))
}

/// The events of a page, decrypted where their keys are here.
pub(super) struct ReadPage {
    pub events: Vec<TimelineEvent>,
    /// The sessions that had no key when they were read.
    pub lacking: Vec<String>,
    /// The events that the key of their session, which was here, does not
    /// open: it is one for later events alone.
    pub early: Vec<String>,
}

/// The index could not do what it was asked.
#[derive(Debug, thiserror::Error)]
#[error("the message index failed")]
pub struct IndexError;

/// What the task that attends the index is told.
enum Told {
    /// One write of `room` ended, which brought these events.
    Wrote {
        room: OwnedRoomId,
        events: Vec<TimelineEvent>,
    },
    /// A sync brought this. Of the rooms in `beside` nobody knows whether it
    /// came by the room list's.
    Synced {
        update: Box<RoomUpdates>,
        beside: BTreeSet<OwnedRoomId>,
        /// When it came, by the clock.
        came_ms: u64,
    },
    /// Up to this moment the room list has heard of every room, in what was
    /// told before.
    Heard(u64),
    /// Something may have come that the index was not told of: of this room,
    /// or of any.
    Lost(Option<OwnedRoomId>),
    /// The keys of these sessions may have come before their events.
    Keys(Vec<(OwnedRoomId, String)>),
    /// A better key may have come before these events of a room, for which the
    /// one that was here was no good.
    Early(OwnedRoomId, Vec<String>),
    /// Read `room` before the others, if it was not read whole. Answers
    /// whether it is now.
    Read {
        room: OwnedRoomId,
        done: oneshot::Sender<bool>,
    },
    /// Read this one again: the index had let go of it.
    Anew(OwnedRoomId),
    /// Read the rooms never read now.
    ReadAll,
    /// Answer once all that was told before is done.
    Settle(oneshot::Sender<()>),
    /// End, and answer then.
    Stop(oneshot::Sender<()>),
}

/// The writes that are out, by room, and whether anybody takes them in.
#[derive(Default)]
struct Out {
    attended: bool,
    rooms: HashMap<OwnedRoomId, OfRoom>,
}

/// The writes of one room that are out.
#[derive(Clone, Copy, Default)]
struct OfRoom {
    out: u64,
    /// Whether the room's mark is on disk.
    marked: bool,
}

/// What the index and those that write to it share.
pub(super) struct Inner {
    /// The one connection that writes; none for an index that could not be
    /// opened.
    writer: Mutex<Option<Connection>>,
    /// Connections that read, while none does.
    readers: Mutex<Vec<Connection>>,
    path: Option<PathBuf>,
    /// Where that is.
    dir: Option<PathBuf>,
    out: tokio::sync::Mutex<Out>,
    told: mpsc::UnboundedSender<Told>,
    /// Taken by the task that attends the index.
    heard: Mutex<Option<mpsc::UnboundedReceiver<Told>>>,
    /// The rooms whose messages changed, as they do.
    changes: broadcast::Sender<OwnedRoomId>,
    /// How many rooms are to be read.
    unread: watch::Sender<usize>,
    /// How many messages were added to each room since the index was opened.
    added: Mutex<HashMap<OwnedRoomId, u64>>,
    /// Until when the gaps wait that a sync began (HF-16), until a page of
    /// the room is asked for.
    gathering: Mutex<HashMap<OwnedRoomId, u64>>,
    /// The rooms the homeserver gives no more of ([`MessageIndex::give_up`]).
    given_up: Mutex<BTreeSet<OwnedRoomId>>,
    /// Counts up when more may be missing than before.
    gaps: watch::Sender<u64>,
    /// Whether something of a sync could not be taken in, nor put on record as
    /// missing.
    untaken: AtomicBool,
    /// Up to when the room list has heard of every room, with all of it taken
    /// in; 0 while it has not.
    heard_ms: AtomicU64,
    /// Without it no connection opens. Last, so that it goes last.
    _databases: Option<Databases>,
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn failed(stage: &'static str, error: &(dyn std::error::Error + 'static)) -> IndexError {
    failed_by(stage, Fault::of(error).why)
}

fn failed_by(stage: &'static str, why: &'static str) -> IndexError {
    tracing::warn!(name: log_events::MESSAGE_INDEX_FAILED, stage, why);
    IndexError
}

/// [`table::note_behind`], where a failure is logged: nothing else is left to
/// be done.
fn noted_behind(dir: &Path, anew: bool) {
    if let Err(error) = table::note_behind(dir, anew) {
        let _logged = failed("note", &error);
    }
}

/// How a write of the event cache is followed.
enum Followed {
    /// It is counted, and the task is told of it.
    Counted,
    /// Nobody attends the index.
    Missed,
}

impl Inner {
    /// Runs `write`, which stores `events` in `room`, and has the index take
    /// them in.
    async fn follow<E>(
        self: &Arc<Self>,
        room: &RoomId,
        events: Vec<TimelineEvent>,
        write: impl Future<Output = Result<(), E>> + Send,
    ) -> Result<(), E> {
        if events.is_empty() || self.path.is_none() {
            return write.await;
        }
        let followed = self.announce(room).await;
        // Dropped while it writes, it stays announced, and the room marked.
        let wrote = write.await;
        match followed {
            Followed::Counted => {
                let _ended = self.told.send(Told::Wrote {
                    room: room.to_owned(),
                    events: if wrote.is_ok() { events } else { Vec::new() },
                });
            }
            Followed::Missed => self.miss(room).await,
        }
        wrote
    }

    async fn announce(self: &Arc<Self>, room: &RoomId) -> Followed {
        let mut out = self.out.lock().await;
        // The task may have ended without being told to.
        if !out.attended || self.told.is_closed() {
            drop(out);
            self.miss(room).await;
            return Followed::Missed;
        }
        let mut of_room = out.rooms.get(room).copied().unwrap_or_default();
        of_room.out = write_begins(of_room.out);
        if room_marked(of_room.out) && !of_room.marked {
            // Under the lock, so that no other write of the room begins
            // before the mark is on disk, and no mark is taken away late.
            let named = room.to_owned();
            of_room.marked = self
                .write("mark", move |connection| table::mark(connection, &named))
                .await
                .is_ok();
            // The write goes on, and the next one tries again.
            if !of_room.marked {
                self.note_behind(false).await;
            }
        }
        out.rooms.insert(room.to_owned(), of_room);
        Followed::Counted
    }

    async fn miss(self: &Arc<Self>, room: &RoomId) {
        let named = room.to_owned();
        let missed = self
            .write("miss", move |connection| table::miss(connection, &named))
            .await;
        if missed.is_err() {
            self.note_behind(false).await;
        }
    }

    /// Notes beside the index, which cannot be written to, that it has to be
    /// read again, or made anew, at the next start.
    async fn note_behind(&self, anew: bool) {
        if let Some(dir) = self.dir.clone() {
            let noted = tokio::task::spawn_blocking(move || noted_behind(&dir, anew));
            let _logged = noted.await;
        }
    }

    /// What became of work on the index's database: damage is noted.
    fn worked<T>(&self, done: rusqlite::Result<T>, stage: &'static str) -> Result<T, IndexError> {
        done.map_err(|error| {
            if table::is_damage(&error)
                && let Some(dir) = &self.dir
            {
                noted_behind(dir, true);
            }
            failed(stage, &error)
        })
    }

    /// Counts off the writes that the index holds now, and takes the marks
    /// of the rooms with none left away.
    async fn applied(self: &Arc<Self>, writes: HashMap<OwnedRoomId, u64>) {
        let mut out = self.out.lock().await;
        let mut whole = Vec::new();
        for (room, count) in writes {
            let mut left = out.rooms.get(&room).copied().unwrap_or_default();
            left.out = writes_applied(left.out, count);
            if room_marked(left.out) {
                out.rooms.insert(room, left);
            } else {
                out.rooms.remove(&room);
                whole.push(room);
            }
        }
        if !whole.is_empty() {
            let _logged = self
                .write("unmark", move |connection| {
                    table::unmark(connection, &whole)
                })
                .await;
        }
    }

    fn tell(&self, room: &OwnedRoomId, change: Change) {
        if change.added > 0 {
            *locked(&self.added).entry(room.clone()).or_default() += change.added;
        }
        if change.any {
            let _nobody_searches = self.changes.send(room.clone());
        }
    }

    /// Wakes who fetches what is missing.
    fn more_missing(&self) {
        self.gaps
            .send_modify(|count| *count = count.wrapping_add(1));
    }

    /// Runs `work` on the connection that writes, off the runtime's threads.
    async fn write<T: Send + 'static>(
        self: &Arc<Self>,
        stage: &'static str,
        work: impl FnOnce(&mut Connection) -> rusqlite::Result<T> + Send + 'static,
    ) -> Result<T, IndexError> {
        let this = Arc::clone(self);
        tokio::task::spawn_blocking(move || {
            let mut writer = locked(&this.writer);
            let connection = writer.as_mut().ok_or(IndexError)?;
            this.worked(work(connection), stage)
        })
        .await
        .map_err(|_ended| failed_by(stage, "panicked"))?
    }
}

/// An account's message index. Clones are the same one.
#[derive(Clone)]
pub struct MessageIndex {
    inner: Arc<Inner>,
}

/// An index, for the other accounts of the profile: only as long as its own
/// account uses it, so that it closes when that one stops.
#[derive(Clone)]
pub(super) struct Lending(Weak<Inner>);

impl Lending {
    /// The index, if its account runs.
    pub(super) fn index(&self) -> Option<MessageIndex> {
        self.0.upgrade().map(|inner| MessageIndex { inner })
    }
}

impl fmt::Debug for MessageIndex {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MessageIndex").finish_non_exhaustive()
    }
}

impl MessageIndex {
    /// The index in `dir`, made there if there is none. One that cannot be
    /// opened holds nothing, and a search says so: an account runs without.
    pub async fn open(dir: &Path) -> Self {
        Self::open_held(dir, None).await
    }

    /// [`Self::open`] among the account's `databases`, whose key it needs.
    pub(super) async fn open_held(dir: &Path, databases: Option<Databases>) -> Self {
        let place = dir.to_owned();
        let opened = tokio::task::spawn_blocking(move || {
            let opened = table::open(&place);
            if opened.is_err() {
                // What is stored from now on is missed.
                noted_behind(&place, false);
            }
            opened
        })
        .await;
        let (connection, how) = match opened {
            Ok(Ok(opened)) => opened,
            Ok(Err(error)) => {
                let _logged = failed("open", &error);
                return Self::none();
            }
            Err(_ended) => {
                let _logged = failed_by("open", "panicked");
                return Self::none();
            }
        };
        tracing::info!(
            name: log_events::MESSAGE_INDEX_OPENED,
            outcome = match how {
                Opened::Kept => "kept",
                Opened::New => "new",
                Opened::Anew => "anew",
            }
        );
        Self::over(Some((connection, dir.join(table::FILE))), databases)
    }

    /// No index: it holds nothing and takes nothing in.
    #[must_use]
    pub fn none() -> Self {
        Self::over(None, None)
    }

    fn over(opened: Option<(Connection, PathBuf)>, databases: Option<Databases>) -> Self {
        let (writer, path) = opened.unzip();
        let (told, heard) = mpsc::unbounded_channel();
        Self {
            inner: Arc::new(Inner {
                writer: Mutex::new(writer),
                readers: Mutex::default(),
                // Nobody will ever hear what an index without a file is told.
                heard: Mutex::new(path.is_some().then_some(heard)),
                dir: path.as_deref().and_then(Path::parent).map(Path::to_owned),
                path,
                out: tokio::sync::Mutex::default(),
                told,
                changes: broadcast::channel(CHANGES).0,
                unread: watch::channel(0).0,
                added: Mutex::default(),
                gathering: Mutex::default(),
                given_up: Mutex::default(),
                gaps: watch::channel(0).0,
                untaken: AtomicBool::new(false),
                heard_ms: AtomicU64::new(0),
                _databases: databases,
            }),
        }
    }

    /// Wraps the store of an event cache, so that this index follows it.
    pub fn watch<S>(&self, store: S) -> Watched<S> {
        Watched::new(store, Arc::clone(&self.inner))
    }

    /// Starts the task that takes in what the event cache of `client`, whose
    /// store this index follows, writes and has written. It ends with
    /// [`Self::stop`]; an index is attended once.
    pub fn attend(&self, client: Client) {
        let since_ms = now_ms();
        let Some(heard) = locked(&self.inner.heard).take() else {
            return;
        };
        let ends = Ends(self.inner.unread.clone());
        let attendant = Attendant {
            index: Arc::clone(&self.inner),
            client,
            heard,
            since_ms,
            whole: HashSet::new(),
            unread: VecDeque::new(),
            behind: Behind::default(),
            keys_lost: true,
            keys_at: None,
            unasked: Vec::new(),
        };
        let serving = async move {
            let _ends = ends;
            attendant.serve().await;
        };
        let _ends_when_told: JoinHandle<()> = tokio::spawn(serving.in_current_span());
    }

    /// Whether nobody takes anything in any more, or ever did.
    pub(super) fn is_over(&self) -> bool {
        self.inner.told.is_closed()
    }

    /// Ends the task, once it has taken in all it was told of. What is
    /// written after that is read at the next start.
    pub async fn stop(&self) {
        let (done, stopped) = oneshot::channel();
        // An index that nobody attended has nobody to stop.
        if locked(&self.inner.heard).take().is_none() {
            // What could not be told comes back with its question, which
            // nobody would ever answer.
            if self.inner.told.send(Told::Stop(done)).is_ok() {
                let _ended = stopped.await;
            }
        }
    }

    /// Has the stored events of `room` read now, if they never were, and
    /// answers whether the index holds the room whole.
    pub(super) async fn read(&self, room: &RoomId) -> bool {
        let (done, read) = oneshot::channel();
        let room = room.to_owned();
        self.inner.told.send(Told::Read { room, done }).is_ok() && read.await.unwrap_or(false)
    }

    /// Has every room that was never read read now, and counts those left.
    pub(super) fn read_all(&self) -> watch::Receiver<usize> {
        let _ended = self.inner.told.send(Told::ReadAll);
        self.inner.unread.subscribe()
    }

    /// Returns once the index holds all that was written before.
    pub(super) async fn settle(&self) {
        let (done, settled) = oneshot::channel();
        if self.inner.told.send(Told::Settle(done)).is_ok() {
            let _ended = settled.await;
        }
    }

    /// The rooms whose messages change, from now on.
    pub(super) fn changes(&self) -> broadcast::Receiver<OwnedRoomId> {
        self.inner.changes.subscribe()
    }

    /// How many messages were added to `room` since the index was opened.
    pub(super) fn added(&self, room: &RoomId) -> u64 {
        locked(&self.inner.added).get(room).copied().unwrap_or(0)
    }

    /// Looks for `query`; `None` when `stop` was raised meanwhile.
    pub(super) async fn look(
        &self,
        query: Query,
        stop: Arc<AtomicBool>,
    ) -> Result<Option<Looked>, IndexError> {
        let inner = Arc::clone(&self.inner);
        let given_up = locked(&inner.given_up).clone();
        self.reads(move |connection| {
            // Before the index is read: it has all of that by then.
            let heard_ms = inner.heard_ms.load(Ordering::Acquire);
            let looked = table::look(connection, &query, &given_up, &stop, &inner.untaken)?;
            Ok(looked.map(|looked| Looked { heard_ms, ..looked }))
        })
        .await
    }

    /// The room list has heard of every room up to `until_ms`, in what came
    /// before this.
    pub(super) fn heard(&self, until_ms: u64) {
        let _ended = self.inner.told.send(Told::Heard(until_ms));
    }

    /// Who sent the messages of each of `rooms`.
    pub(super) async fn senders(
        &self,
        rooms: Vec<OwnedRoomId>,
    ) -> Result<Vec<(OwnedRoomId, OwnedUserId)>, IndexError> {
        self.reads(move |connection| table::senders(connection, &rooms))
            .await
    }

    /// Counts up when more may be missing.
    pub(super) fn gaps(&self) -> watch::Receiver<u64> {
        self.inner.gaps.subscribe()
    }

    /// What may be missing of each room.
    pub(super) async fn missing(&self) -> Result<Vec<Missing>, IndexError> {
        self.reads(|connection| lines::missing(connection)).await
    }

    /// What is here of each of `events`.
    pub(super) async fn holdings(
        &self,
        events: Vec<(OwnedRoomId, String)>,
    ) -> Result<Vec<Holding>, IndexError> {
        self.reads(move |connection| table::holdings(connection, &events))
            .await
    }

    /// Puts on record that not every member can read all of `room` (D895).
    pub(super) async fn close(&self, room: OwnedRoomId) -> Result<(), IndexError> {
        let closed = self
            .inner
            .write("lines", move |connection| lines::close(connection, &room));
        closed.await
    }

    /// The index for as long as its account uses it.
    pub(super) fn lend(&self) -> Lending {
        Lending(Arc::downgrade(&self.inner))
    }

    /// The rooms the homeserver gives no more of in this run, in place of
    /// those told before.
    pub(super) fn give_up(&self, rooms: BTreeSet<OwnedRoomId>) {
        *locked(&self.inner.given_up) = rooms;
    }

    /// Until when the gaps of each room wait that a sync began.
    pub(super) fn gathering(&self) -> HashMap<OwnedRoomId, u64> {
        locked(&self.inner.gathering).clone()
    }

    /// A page of `room` is asked for: the next gap that a sync begins waits
    /// anew.
    pub(super) fn gathered(&self, room: &RoomId) {
        locked(&self.inner.gathering).remove(room);
    }

    /// What the user wants of the fetching.
    pub(super) async fn wanted(&self) -> Result<Wanted, IndexError> {
        self.reads(|connection| lines::wanted(connection)).await
    }

    pub(super) async fn want(&self, wanted: Wanted) -> Result<(), IndexError> {
        let kept = self
            .inner
            .write("lines", move |connection| lines::want(connection, &wanted));
        kept.await
    }

    /// Gives the gap below `line` of `room` another token, or none.
    pub(super) async fn token(
        &self,
        room: &RoomId,
        line: u64,
        token: Option<String>,
    ) -> Result<(), IndexError> {
        let room = room.to_owned();
        self.inner
            .write("lines", move |connection| {
                lines::token(connection, &room, line, token.as_deref())
            })
            .await
    }

    /// Takes in a page of old events of `room`, the newest first, that was
    /// asked for with the token `asked` for the gap below `line`.
    pub(super) async fn page(
        &self,
        room: &Room,
        line: u64,
        read: ReadPage,
        asked: Option<String>,
        next: Option<String>,
        at_ms: u64,
    ) -> Result<Paged, IndexError> {
        let ReadPage {
            events,
            lacking,
            early,
        } = read;
        let rules = rules_of(room);
        let id = room.room_id().to_owned();
        let named = id.clone();
        let (change, paged) = self
            .inner
            .write("page", move |connection| {
                let page = Page {
                    part: content::part(&events, &rules),
                    asked,
                    next,
                    at_ms,
                };
                lines::paged(connection, &named, line, &page)
            })
            .await?;
        self.inner.tell(&id, change);
        if !lacking.is_empty() {
            // Their keys may have come while the page was read.
            let sessions = lacking.into_iter().map(|session| (id.clone(), session));
            let _ended = self.inner.told.send(Told::Keys(sessions.collect()));
        }
        if !early.is_empty() {
            // So may a better one. Only the page's own events are tried: what
            // waited before is when the key is heard of.
            let _ended = self.inner.told.send(Told::Early(id, early));
        }
        Ok(paged)
    }

    /// The rooms that something may be kept of, with their cuts, and the cut
    /// that keeps the index to its space.
    pub(super) async fn cuts(&self) -> Result<(Vec<(OwnedRoomId, u64)>, SpaceCut), IndexError> {
        self.reads(|connection| Ok((limits::cuts(connection)?, limits::space(connection)?)))
            .await
    }

    /// The days that it has messages of, the oldest first and none after
    /// `now_ms`.
    pub(super) async fn days(&self, now_ms: u64) -> Result<Vec<Day>, IndexError> {
        self.reads(move |connection| limits::days(connection, now_ms))
            .await
    }

    /// Puts the cuts where they are to be. What is older is gone once
    /// [`Self::let_go`] says so.
    pub(super) async fn cut(&self, space: SpaceCut, cuts: Vec<Cut>) -> Result<(), IndexError> {
        let anew = cuts.iter().any(|cut| cut.anew);
        self.inner
            .write("cut", move |connection| {
                limits::cut(connection, space, &cuts, now_ms())
            })
            .await?;
        if anew {
            self.inner.more_missing();
        }
        Ok(())
    }

    /// Does a part of deleting what is older than the cut of its room. Answers
    /// what is next.
    pub(super) async fn let_go(&self, next: Next) -> Result<Option<Next>, IndexError> {
        let (rooms, next) = self
            .inner
            .write("let_go", move |connection| limits::go_on(connection, next))
            .await?;
        for room in rooms {
            let _nobody_searches = self.inner.changes.send(room);
        }
        Ok(next)
    }

    /// The rooms that something may be kept of.
    pub(super) async fn held(&self) -> Result<BTreeSet<OwnedRoomId>, IndexError> {
        self.reads(|connection| lines::held(connection)).await
    }

    /// Has the index hold nothing of the rooms that are not to be kept, and
    /// follow the others. Answers for which of them that is new.
    pub(super) async fn keep(&self, wishes: Vec<Wish>) -> Vec<OwnedRoomId> {
        let switched = self.inner.write("keep", move |connection| {
            let off = lines::switched_off(connection)?;
            let mut switched = Vec::new();
            for Wish { room, kept, .. } in &wishes {
                if off.contains(room) == *kept && lines::switch(connection, room, !kept)? {
                    switched.push((room.clone(), *kept));
                }
            }
            let on: Vec<OwnedRoomId> = switched
                .iter()
                .filter(|(_, kept)| *kept)
                .map(|(room, _)| room.clone())
                .collect();
            let now = now_ms();
            let _all_of_them = lines::follow(connection, &on, now)?;
            let work = connection.transaction()?;
            for wish in wishes.iter().filter(|wish| wish.kept) {
                lines::arrive(&work, &wish.room, wish.arriving, now)?;
            }
            work.commit()?;
            Ok(switched)
        });
        let switched = switched.await.unwrap_or_default();
        for (room, kept) in &switched {
            let _nobody_searches = self.inner.changes.send(room.clone());
            if *kept {
                // What the event cache has of it.
                let _ended = self.inner.told.send(Told::Anew(room.clone()));
            }
        }
        if !switched.is_empty() {
            self.inner.more_missing();
        }
        switched.into_iter().map(|(room, _)| room).collect()
    }

    /// Aggregates local per-room and per-sender message counts since
    /// `cutoff_ms` for the profile network map (D1070). Reads the encrypted
    /// local index alone and asks no server for anything.
    pub(super) async fn network_activity(
        &self,
        cutoff_ms: u64,
        now_ms: u64,
    ) -> Result<table::NetworkActivity, IndexError> {
        self.reads(move |connection| table::network_activity(connection, cutoff_ms, now_ms))
            .await
    }

    /// Runs `work` on a connection that reads, off the runtime's threads.
    async fn reads<T: Send + 'static>(
        &self,
        work: impl FnOnce(&mut Connection) -> rusqlite::Result<T> + Send + 'static,
    ) -> Result<T, IndexError> {
        let this = Arc::clone(&self.inner);
        tokio::task::spawn_blocking(move || {
            let path = this.path.as_ref().ok_or(IndexError)?;
            let kept = locked(&this.readers).pop();
            let mut connection = match kept {
                Some(connection) => connection,
                None => table::connect(path).map_err(|e| failed("read", &e))?,
            };
            let read = this.worked(work(&mut connection), "read")?;
            locked(&this.readers).push(connection);
            Ok(read)
        })
        .await
        .map_err(|_ended| failed_by("read", "panicked"))?
    }
}

/// Raises its flag when it goes, so that a search nobody waits for any more
/// ends.
#[derive(Default)]
pub(super) struct StopWhenGone(pub Arc<AtomicBool>);

impl Drop for StopWhenGone {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// Has nobody wait for rooms to be read once the task that reads them has
/// ended, in whatever way.
struct Ends(watch::Sender<usize>);

impl Drop for Ends {
    fn drop(&mut self) {
        self.0.send_replace(0);
    }
}

/// The task that attends an index.
struct Attendant {
    index: Arc<Inner>,
    client: Client,
    heard: mpsc::UnboundedReceiver<Told>,
    /// When it was told to attend: from then on a room is followed.
    since_ms: u64,
    /// The rooms the index holds whole.
    whole: HashSet<OwnedRoomId>,
    /// The rooms still to be read, the next first.
    unread: VecDeque<OwnedRoomId>,
    /// What is still to be put on record as missing.
    behind: Behind,
    /// A key may have come unheard: every session that events wait for is to
    /// be asked about. So at each start, since a key can come after the last
    /// run stopped listening and before this one began to.
    keys_lost: bool,
    /// When every session is asked about again, since the index could not be
    /// read or written when a key came.
    keys_at: Option<tokio::time::Instant>,
    /// Those that are still to be asked about, the next last.
    unasked: Vec<(OwnedRoomId, String)>,
}

/// What was lost of the syncs and is not on record, since the index could not
/// be written to.
#[derive(Debug, Default)]
struct Behind {
    /// Something of any room.
    all: bool,
    rooms: BTreeSet<OwnedRoomId>,
}

impl Behind {
    fn is_none(&self) -> bool {
        !self.all && self.rooms.is_empty()
    }

    fn of(&self, room: &RoomId) -> bool {
        self.all || self.rooms.contains(room)
    }
}

impl Attendant {
    async fn serve(mut self) {
        {
            // From here on the writes are counted. One that began before
            // has its room read again at the next start.
            let mut out = self.index.out.lock().await;
            let whole = self.index.write("rooms", table::whole_rooms).await;
            self.whole = whole.unwrap_or_default();
            out.attended = true;
        }
        let mut keys = self.keys().await;
        let mut rooms: Vec<Room> = self.client.joined_rooms();
        rooms.retain(|room| !room.is_space());
        self.follow(&rooms).await;
        rooms.retain(|room| !self.whole.contains(room.room_id()));
        rooms.sort_by_key(|room| std::cmp::Reverse(room.latest_event_timestamp()));
        self.unread = rooms.iter().map(|room| room.room_id().to_owned()).collect();
        drop(rooms);
        self.count_unread();
        let reads = tokio::time::sleep(SETTLED);
        tokio::pin!(reads);
        let mut reading = false;
        let stopped = loop {
            // What is written goes first, so that it does not pile up.
            tokio::select! {
                biased;
                told = self.heard.recv() => match told {
                    Some(told) => {
                        let mut next = Some(told);
                        let mut stopped = None;
                        while let Some(told) = next.take() {
                            match told {
                                Told::Wrote { room, events } => {
                                    next = self.take_written(room, events).await;
                                }
                                Told::Synced {
                                    update,
                                    beside,
                                    came_ms,
                                } => {
                                    self.take_synced(*update, &beside, came_ms).await;
                                }
                                Told::Heard(until_ms) => {
                                    self.index.heard_ms.fetch_max(until_ms, Ordering::AcqRel);
                                }
                                Told::Lost(room) => self.lost(room).await,
                                Told::Keys(sessions) => self.keys_heard(sessions).await,
                                Told::Early(room, events) => {
                                    let opened = self.open(&room, events).await;
                                    self.keys_taken(opened.is_ok());
                                }
                                Told::Read { room, done } => {
                                    let read = self.read(&room).await;
                                    let _gone = done.send(read);
                                }
                                Told::Anew(room) => {
                                    self.whole.remove(&room);
                                    let _read = self.read(&room).await;
                                }
                                Told::ReadAll => reading = true,
                                Told::Settle(done) => {
                                    let _gone = done.send(());
                                }
                                Told::Stop(done) => stopped = Some(done),
                            }
                        }
                        if stopped.is_some() {
                            break stopped;
                        }
                    }
                    None => break None,
                },
                Some(came) = keys.next() => match came {
                    Some(sessions) => self.keys_heard(sessions).await,
                    None => self.keys_lost = true,
                },
                () = &mut reads, if !reading => reading = true,
                () = until(self.keys_at) => {
                    self.keys_at = None;
                    self.keys_lost = true;
                }
                () = std::future::ready(()), if self.keys_lost || !self.unasked.is_empty() => {
                    self.keys_again().await;
                }
                () = std::future::ready(()), if reading && !self.unread.is_empty() => {
                    if let Some(room) = self.unread.front().cloned() {
                        let _read = self.read(&room).await;
                    }
                }
            }
        };
        self.index.out.lock().await.attended = false;
        // Those that were announced before that, and have ended, and what the
        // syncs had brought. Nothing is told any more from here on.
        self.heard.close();
        let mut next = self.heard.recv().await;
        while let Some(told) = next.take() {
            match told {
                Told::Wrote { room, events } => next = self.take_written(room, events).await,
                Told::Synced {
                    update,
                    beside,
                    came_ms,
                } => self.take_synced(*update, &beside, came_ms).await,
                Told::Lost(room) => self.lost(room).await,
                _ => {}
            }
            if next.is_none() {
                next = self.heard.recv().await;
            }
        }
        let _the_next_start_asks = self.catch_up().await;
        drop(keys);
        let Self { index, client, .. } = self;
        drop((index, client));
        if let Some(stopped) = stopped {
            let _gone = stopped.send(());
        }
    }

    fn count_unread(&self) {
        self.index.unread.send_replace(self.unread.len());
    }

    /// Takes in one write and those that wait behind it, and answers what
    /// was heard after them.
    async fn take_written(
        &mut self,
        room: OwnedRoomId,
        events: Vec<TimelineEvent>,
    ) -> Option<Told> {
        let mut writes: HashMap<OwnedRoomId, (u64, Vec<TimelineEvent>)> = HashMap::new();
        let mut many = events.len();
        writes.insert(room, (1, events));
        let mut next = None;
        while many < AT_ONCE {
            match self.heard.try_recv() {
                Ok(Told::Wrote { room, events }) => {
                    many += events.len();
                    let of_room = writes.entry(room).or_default();
                    of_room.0 += 1;
                    of_room.1.extend(events);
                }
                Ok(other) => {
                    next = Some(other);
                    break;
                }
                Err(_none) => break,
            }
        }
        let mut applied = HashMap::new();
        for (room, (count, events)) in writes {
            // What could not be taken in stays announced, so that the room is
            // read again at the next start.
            if let Ok(change) = self.take_in(&room, events).await {
                self.index.tell(&room, change);
                applied.insert(room.clone(), count);
            }
            // Its first events of all, or of this kind: what was stored
            // before is not known.
            if !self.whole.contains(&room) && !self.unread.contains(&room) {
                self.unread.push_back(room);
                self.count_unread();
            }
        }
        self.index.applied(applied).await;
        next
    }

    /// Begins to follow those of `rooms` that are not followed. Their gaps
    /// wait as those that a sync leaves: one that is on its way here may say
    /// where they begin.
    async fn follow(&self, rooms: &[Room]) {
        let since_ms = self.since_ms;
        let rooms: Vec<OwnedRoomId> = rooms.iter().map(|room| room.room_id().to_owned()).collect();
        let followed = self.index.write("lines", move |connection| {
            lines::follow(connection, &rooms, since_ms)
        });
        if let Ok(began) = followed.await {
            let now = now_ms();
            let mut gathering = locked(&self.index.gathering);
            for room in began {
                let held = gathering.get(&room).copied();
                gathering.insert(room, gathers(held, now));
            }
            drop(gathering);
            self.index.more_missing();
        }
    }

    /// Takes in what a sync brought of each room.
    async fn take_synced(
        &mut self,
        update: RoomUpdates,
        beside: &BTreeSet<OwnedRoomId>,
        came_ms: u64,
    ) {
        // What was lost comes before this, and its line must not go on.
        let _some_may_be_left = self.catch_up().await;
        let joined = update
            .joined
            .into_iter()
            .map(|(room, update)| (room, update.timeline));
        let left = update
            .left
            .into_iter()
            .map(|(room, update)| (room, update.timeline));
        for (room, timeline) in joined.chain(left) {
            if timeline.events.is_empty() && !timeline.limited {
                continue;
            }
            let Some(known) = self.client.get_room(&room).filter(|room| !room.is_space()) else {
                continue;
            };
            let in_line = !beside.contains(&room) && !self.behind.of(&room);
            let taken = self.take_timeline(&known, timeline, in_line, came_ms).await;
            let Ok((change, begins)) = taken else {
                // What it brought is missing now.
                self.behind.rooms.insert(room);
                self.index.untaken.store(true, Ordering::Release);
                continue;
            };
            self.index.tell(&room, change);
            if begins {
                let mut gathering = locked(&self.index.gathering);
                let held = gathering.get(&room).copied();
                gathering.insert(room, gathers(held, now_ms()));
                drop(gathering);
                self.index.more_missing();
            }
        }
    }

    async fn take_timeline(
        &self,
        room: &Room,
        timeline: Timeline,
        in_line: bool,
        came_ms: u64,
    ) -> Result<(Change, bool), IndexError> {
        let rules = rules_of(room);
        let room = room.room_id().to_owned();
        self.index
            .write("synced", move |connection| {
                let part = content::part(&timeline.events, &rules);
                if !in_line {
                    return Ok((lines::beside(connection, &room, &part)?, false));
                }
                let came = lines::Synced {
                    came_ms,
                    part,
                    limited: timeline.limited,
                    token: timeline.prev_batch,
                };
                lines::synced(connection, &room, &came, now_ms())
            })
            .await
    }

    /// Puts on record that something may have come unheard.
    async fn lost(&mut self, room: Option<OwnedRoomId>) {
        if let Some(room) = room {
            self.behind.rooms.insert(room);
        } else {
            self.behind.all = true;
        }
        let _the_next_sync_tries_again = self.catch_up().await;
    }

    /// Puts on record what is not yet (point 4). One that cannot be written
    /// is tried again before the next sync is taken in.
    async fn catch_up(&mut self) -> Result<(), IndexError> {
        if self.behind.is_none() {
            return Ok(());
        }
        self.index.untaken.store(true, Ordering::Release);
        let rooms = (!self.behind.all).then(|| self.behind.rooms.clone());
        let noted = self.index.write("lines", move |connection| match rooms {
            None => lines::lost(connection, None, now_ms()),
            Some(rooms) => rooms
                .iter()
                .try_for_each(|room| lines::lost(connection, Some(room), now_ms())),
        });
        noted.await?;
        self.behind = Behind::default();
        self.index.untaken.store(false, Ordering::Release);
        self.index.more_missing();
        Ok(())
    }

    /// The sessions whose keys come; `None` where some may have been missed.
    async fn keys(&self) -> BoxStream<'static, Option<Vec<(OwnedRoomId, String)>>> {
        let Some(keys) = self.client.encryption().room_keys_received_stream().await else {
            return futures_util::stream::pending().boxed();
        };
        keys.map(|came| {
            came.ok().map(|keys| {
                keys.into_iter()
                    .map(|key| (key.room_id, key.session_id))
                    .collect()
            })
        })
        .boxed()
    }

    /// Asks about some more of the sessions whose key may have come unheard.
    async fn keys_again(&mut self) {
        if std::mem::take(&mut self.keys_lost) {
            match self
                .index
                .write("keys", |index| lines::waiting(index))
                .await
            {
                Ok(waiting) => self.unasked = waiting,
                Err(_logged) => self.keys_taken(false),
            }
        }
        let rest = self.unasked.len().saturating_sub(KEYS_AGAIN);
        let sessions = self.unasked.split_off(rest);
        self.keys_heard(sessions).await;
    }

    /// Takes in what the keys of `sessions` open, or notes that it is still to
    /// be done.
    async fn keys_heard(&mut self, sessions: Vec<(OwnedRoomId, String)>) {
        let taken = self.keys_came(sessions).await;
        self.keys_taken(taken);
    }

    /// Notes whether the index took in what some keys open. If not, every
    /// session is asked about again in a while.
    fn keys_taken(&mut self, taken: bool) {
        if !taken && self.keys_at.is_none() {
            self.keys_at = Some(tokio::time::Instant::now() + KEYS_REST);
        }
    }

    /// Takes in what the keys of `sessions` open. Those that no event waits for
    /// are left out, and so are those whose key is not here: none of their
    /// events is tried (D1432). Whether the index did all that it was asked.
    async fn keys_came(&self, sessions: Vec<(OwnedRoomId, String)>) -> bool {
        if sessions.is_empty() {
            return true;
        }
        let waiting = self.index.write("keys", move |connection| {
            let mut waiting = Vec::new();
            for (room, session) in sessions {
                if let Some(event) = lines::one_locked(connection, &room, &session)? {
                    waiting.push((room, session, event));
                }
            }
            Ok(waiting)
        });
        let Ok(waiting) = waiting.await else {
            return false;
        };
        let mut all = true;
        for (room, session, event) in waiting {
            let Some(known) = self.client.get_room(&room) else {
                continue;
            };
            let Some(sender) = sender_of(event) else {
                continue;
            };
            if !key_pool::holds_key(&known, &session, &sender).await {
                continue;
            }
            let named = room.clone();
            let events = self.index.write("keys", move |connection| {
                lines::locked(connection, &named, &session)
            });
            all &= match events.await {
                Ok(events) => self.open(&room, events).await.is_ok(),
                Err(_logged) => false,
            };
        }
        all
    }

    /// Takes in those of `events`, which waited in `room`, that a key opens.
    async fn open(&self, room: &OwnedRoomId, events: Vec<String>) -> Result<(), IndexError> {
        let Some(known) = self.client.get_room(room) else {
            return Ok(());
        };
        let mut opened = Vec::new();
        for event in events {
            opened.extend(open_event(&known, event).await);
        }
        if !opened.is_empty() {
            let change = self.take_in(room, opened).await?;
            self.index.tell(room, change);
        }
        Ok(())
    }

    async fn take_in(
        &self,
        room: &RoomId,
        events: Vec<TimelineEvent>,
    ) -> Result<Change, IndexError> {
        // What a deletion names is in another place in rooms of older
        // versions. A room whose events are stored is one the account knows.
        let rules = rules_of(
            &self
                .client
                .get_room(room)
                .ok_or_else(|| failed_by("write", "unknown_room"))?,
        );
        let room = room.to_owned();
        self.index
            .write("write", move |connection| {
                let entries: Vec<_> = events
                    .iter()
                    .filter_map(|event| content::entry(event, &rules))
                    .collect();
                table::take_in(connection, &room, &entries)
            })
            .await
    }

    /// Reads the stored events of `room`, unless they were all read before.
    async fn read(&mut self, room: &RoomId) -> bool {
        let read = self.whole.contains(room) || self.try_read(room).await.is_ok();
        if read {
            self.whole.insert(room.to_owned());
        }
        // One that failed is tried again when it is searched, or at the next
        // start.
        self.unread.retain(|unread| unread != room);
        self.count_unread();
        read
    }

    async fn try_read(&self, room: &RoomId) -> Result<(), IndexError> {
        let named = room.to_owned();
        let missed = self
            .index
            .write("rooms", move |connection| table::missed(connection, &named))
            .await?;
        let mut change = Change::default();
        for kind in content::TYPES {
            let mut events = self.stored(room, kind).await?.into_iter();
            loop {
                let some: Vec<TimelineEvent> = events.by_ref().take(AT_ONCE).collect();
                if some.is_empty() {
                    break;
                }
                let more = self.take_in(room, some).await?;
                change.any |= more.any;
                change.added += more.added;
            }
        }
        self.index.tell(&room.to_owned(), change);
        let named = room.to_owned();
        let whole = self
            .index
            .write("rooms", move |connection| {
                table::read_whole(connection, &named, missed)
            })
            .await?;
        if whole { Ok(()) } else { Err(IndexError) }
    }

    /// The events of one type of `room` in the event cache's store.
    async fn stored(&self, room: &RoomId, kind: &str) -> Result<Vec<TimelineEvent>, IndexError> {
        let store = self.client.event_cache_store().lock().await;
        let (EventCacheStoreLockState::Clean(store) | EventCacheStoreLockState::Dirty(store)) =
            store.map_err(|_locked| failed_by("stored", "store_lock"))?;
        store
            .get_room_events(room, Some(kind), None)
            .await
            .map_err(|_store| failed_by("stored", "store"))
    }
}

/// What a deletion names is in another place in rooms of older versions.
pub(super) fn rules_of(room: &Room) -> RedactionRules {
    room.clone_info().room_version_rules_or_default().redaction
}

/// Returns at `at`, and never without one.
async fn until(at: Option<tokio::time::Instant>) {
    match at {
        Some(at) => tokio::time::sleep_until(at).await,
        None => std::future::pending().await,
    }
}

/// Who sent an event that waits for its key.
fn sender_of(event: String) -> Option<OwnedUserId> {
    let event = Raw::<AnySyncTimelineEvent>::from_json_string(event).ok()?;
    event.get_field("sender").ok().flatten()
}

/// Decrypts an event that waited for its key; `None` where it still does.
async fn open_event(room: &Room, event: String) -> Option<TimelineEvent> {
    let event = Raw::from_json_string(event).ok()?;
    let opened = key_pool::read_indexed(room, &event).await?;
    matches!(opened.kind, TimelineEventKind::Decrypted(_)).then_some(opened)
}

#[cfg(test)]
#[path = "message_index_tests.rs"]
mod tests;
