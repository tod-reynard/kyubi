// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the files of messages give away
//! ([D580, D581, D582](../../../../docs/architecture.md#decision-records);
//! [verification.md §125](../../../../docs/verification.md#125-what-a-file-gives-away);
//! egress inventory row 3).
//!
//! The UI names the files of the rows it draws, and says of which the user
//! has the details open. `kyubi_core::exposure::look` says how each is looked
//! at, over the settings of the room, the account's power in it and what the
//! event declares. A file is read where this account's own media cache has it
//! whole, on a blocking thread, by `kyubi_media::traces`. Nothing of somebody
//! else's is ever fetched for this.
//!
//! The account's own pictures may be: each is downloaded once, one at a time,
//! after a random wait (`kyubi_core::exposure::Checks` and `check_wait_ms`),
//! and only if the rules still say so when the wait is over. A check of older
//! pictures that the user starts (`older`, D584) has a list and shorter waits
//! of its own; `may_fetch` holds both to one download at a time.
//!
//! What a file says is kept in memory while the account runs. A value that
//! may not be shown (`value_shown`) is left out of the answer, so it never
//! reaches the UI. No value and no kind goes into a log.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use kyubi_core::egress::MediaKind;
use kyubi_core::exposure::{
    Asker, CheckOwn, Checks, End, Look, LookFacts, OWN_FETCH_BYTES, TraceKind, Tried,
    check_own_counted, check_wait_ms, kept_after, look, may_fetch, older_wait_ms, value_shown,
};
use kyubi_media::{Trace, Traces};
use matrix_sdk::Client;
use matrix_sdk::media::{MediaFormat, MediaRequestParameters};
use matrix_sdk::ruma::OwnedEventId;
use matrix_sdk::ruma::events::room::MediaSource;
use serde_json::Value;
use tokio::sync::{Notify, Semaphore, SemaphorePermit, mpsc};
use tokio::task::JoinSet;
use tracing::Instrument as _;

use super::actor::{AccountEvent, Busy};
use super::avatars::is_content_of;
use super::downloads::{Downloads, FileKey, SentFile};
use super::edits::RedactRights;
use super::media_rules::{MediaGate, Rules};
use super::previews::{cached, keep, kept_as, len, locked, uri};
use super::room_settings::{self, RoomSettingsLookups};
use super::rows::{Keys, RoomKey};
use crate::log_events;
use crate::storage::AcctId;
use crate::storage::keys::random_seed;

mod older;

use older::Older;
pub use older::{OlderPhotos, OlderPhotosAsk};

/// Whether the account's own files are checked.
const CHECK_OWN: &str = "privacy.media.check_own";
/// Whether a moderator sees which messages give something away.
const MARK_EXPOSED: &str = "privacy.media.mark_exposed";
/// How long the download of one own picture may take, the SDK's retries
/// included.
const TIMEOUT: Duration = Duration::from_mins(2);

/// One file the UI draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FileWant {
    /// The file.
    pub file: FileKey,
    /// The room it is shown in.
    pub room: RoomKey,
    /// Whether the user has its details open.
    pub asked: bool,
}

/// One kind of thing a file holds, as the UI may show it.
#[derive(Clone, PartialEq, Eq)]
pub struct Found {
    /// The kind.
    pub kind: TraceKind,
    /// What it says; empty where that is held back, or where there is only
    /// the kind to name.
    pub values: Vec<String>,
    /// Whether kyubi holds back what it says, since the file is somebody
    /// else's.
    pub held: bool,
}

impl std::fmt::Debug for Found {
    /// Without the values.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Found")
            .field("kind", &self.kind)
            .field("held", &self.held)
            .finish_non_exhaustive()
    }
}

/// What a file gives away, and what decides whether kyubi says so by itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileFacts {
    /// Whether the account itself sent it.
    pub own: bool,
    /// What it holds, what matters most first.
    pub found: Vec<Found>,
    /// Whether it may hold more than was read.
    pub unread: bool,
    /// `privacy.media.check_own` in the room; `None` when it cannot be read.
    pub check_own: Option<CheckOwn>,
    /// `privacy.media.mark_exposed` in the room; `None` when it cannot be
    /// read.
    pub mark: Option<bool>,
    /// Whether the account may delete other people's messages in the room.
    pub may_delete: bool,
    /// When the newest message seen to hold it was sent, in milliseconds
    /// since the Unix epoch.
    pub sent: Option<u64>,
}

impl FileFacts {
    /// The kinds alone.
    #[must_use]
    pub fn kinds(&self) -> Vec<TraceKind> {
        self.found.iter().map(|found| found.kind).collect()
    }
}

/// What came of looking at a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileAnswer {
    /// Nobody asked, and nothing makes kyubi look by itself.
    NotLooked,
    /// It is not on this computer whole. `waits` says that it is one of the
    /// account's own pictures and will be downloaded for this.
    NotHere {
        /// Whether it will be downloaded.
        waits: bool,
    },
    /// It is of a type kyubi does not read.
    NotRead,
    /// What it holds.
    Facts(FileFacts),
}

impl FileAnswer {
    const fn name(&self) -> &'static str {
        match self {
            Self::NotLooked => "not_looked",
            Self::NotHere { waits: true } => "waits",
            Self::NotHere { waits: false } => "not_here",
            Self::NotRead => "not_read",
            Self::Facts(_) => "read",
        }
    }
}

/// What the account's files were found to say since it started. Shared with
/// the downloads, so that a file saved while its details are open is read
/// though the account does not keep it.
#[derive(Clone, Default)]
pub(super) struct Known(Arc<Mutex<KnownFiles>>);

/// What a file was found to say.
#[derive(Clone)]
enum Said {
    /// It is of a type kyubi does not read.
    NotRead,
    /// What it holds.
    Holds(Arc<Traces>),
}

impl From<Option<Traces>> for Said {
    fn from(traces: Option<Traces>) -> Self {
        traces.map_or(Self::NotRead, |traces| Self::Holds(Arc::new(traces)))
    }
}

#[derive(Default)]
struct KnownFiles {
    said: HashMap<FileKey, Said>,
    /// The files whose details are open, by the last word on each: a look
    /// that was asked for earlier may end later.
    asked: HashSet<(RoomKey, FileKey)>,
    /// The files kyubi may look at (`look` did not say no).
    wanted: HashSet<FileKey>,
}

impl Known {
    fn get(&self, file: FileKey) -> Option<Said> {
        locked(&self.0).said.get(&file).cloned()
    }

    fn keep(&self, file: FileKey, traces: Option<Traces>) -> Said {
        let said = Said::from(traces);
        locked(&self.0).said.insert(file, said.clone());
        said
    }

    /// Whether the details of the file of `want` are open now.
    fn is_asked(&self, want: FileWant) -> bool {
        locked(&self.0).asked.contains(&(want.room, want.file))
    }

    fn set_asked(&self, want: FileWant) {
        let mut known = locked(&self.0);
        if want.asked {
            known.asked.insert((want.room, want.file));
        } else {
            known.asked.remove(&(want.room, want.file));
        }
    }

    fn set_wanted(&self, file: FileKey, wanted: bool) {
        let mut known = locked(&self.0);
        if wanted {
            known.wanted.insert(file);
        } else {
            known.wanted.remove(&file);
        }
    }

    /// Reads the bytes of a file that was fetched for something else, if
    /// kyubi may look at it and does not know it yet.
    pub(super) async fn passing_by(&self, file: FileKey, bytes: &Arc<Vec<u8>>) {
        let wanted = {
            let known = locked(&self.0);
            known.wanted.contains(&file) && !known.said.contains_key(&file)
        };
        if wanted {
            self.keep(file, read(Arc::clone(bytes)).await);
        }
    }
}

/// The account's looks at files. They end when this is stopped or dropped:
/// none outlives the actor.
pub struct FileLooks {
    looker: Looker,
    tasks: JoinSet<()>,
    /// Whether the task that checks the own pictures runs.
    checking: bool,
}

impl FileLooks {
    /// The looks of the account `acct`, whose client is `client`, with its
    /// room-scope settings route. It shares what it finds with `downloads`.
    #[must_use]
    pub fn new(
        client: Client,
        acct: AcctId,
        keys: Keys,
        events: mpsc::UnboundedSender<AccountEvent>,
        busy: Busy,
        settings: Option<RoomSettingsLookups>,
        downloads: &Downloads,
    ) -> Self {
        Self {
            looker: Looker {
                gate: MediaGate::new(client.clone(), acct, keys.clone(), settings.clone()),
                client,
                acct,
                keys,
                events,
                busy,
                settings,
                known: downloads.known(),
                turn: Arc::new(Semaphore::new(1)),
                line: Arc::new(Semaphore::new(1)),
                queue: Arc::default(),
                more: Arc::default(),
                wait_ms: check_wait_ms,
                older_wait_ms,
            },
            tasks: JoinSet::new(),
            checking: false,
        }
    }

    /// The same, with `wait_ms` in place of the core's random wait before an
    /// own picture is downloaded: for a test, which does not wait minutes.
    #[must_use]
    pub fn waiting(mut self, wait_ms: fn(u64) -> u64) -> Self {
        self.looker.wait_ms = wait_ms;
        self.looker.older_wait_ms = wait_ms;
        self
    }

    /// Looks at `wants`, and answers each with
    /// [`AccountEvent::FileFacts`]. The rules are read once for each room.
    pub fn look(&mut self, wants: Vec<FileWant>) {
        while self.tasks.try_join_next().is_some() {}
        if !self.checking {
            self.checking = true;
            let looker = self.looker.clone();
            self.tasks.spawn(
                async move { looker.check_own_pictures().await }
                    .instrument(tracing::Span::current()),
            );
        }
        let mut rooms: HashMap<RoomKey, Vec<FileWant>> = HashMap::new();
        for want in wants {
            self.looker.known.set_asked(want);
            rooms.entry(want.room).or_default().push(want);
        }
        for (room, wants) in rooms {
            let looker = self.looker.clone();
            self.tasks.spawn(
                async move {
                    let place = looker.place(room).await;
                    for want in wants {
                        let answer = match &place {
                            Some(place) => looker.answer(want, place, true).await,
                            None => FileAnswer::NotLooked,
                        };
                        looker.say(want, answer);
                    }
                }
                .instrument(tracing::Span::current()),
            );
        }
    }

    /// The newest message of `room` that holds `file` and was not deleted.
    pub(super) async fn message(&self, file: FileKey, room: RoomKey) -> Option<OwnedEventId> {
        let want = FileWant {
            file,
            room,
            asked: false,
        };
        let messages = self.looker.messages(want).await;
        let mut there = messages.into_iter().filter(|(_, deleted)| !deleted);
        there.next().map(|(id, _)| id)
    }

    /// Ends every look and the check of the own pictures, and returns once
    /// none holds the client any more.
    pub async fn stop(&mut self) {
        self.tasks.shutdown().await;
    }
}

/// The own pictures that wait to be downloaded, and what is kept of those a
/// download was started for.
#[derive(Default)]
struct Queue {
    checks: Option<Checks>,
    /// Where each was last drawn, whose rules it is fetched under.
    rooms: HashMap<FileKey, FileWant>,
    /// What became of the downloads, for drawn messages and checks alike. A
    /// file that is not in it was never tried.
    tried: HashMap<FileKey, Tried>,
    /// Whether one of them is under way.
    busy: bool,
    /// The number of the newest check the user started, from 1.
    newest: u64,
    /// That check, until it has ended.
    older: Option<Older>,
    /// How many pictures the next check would download, by the last count;
    /// `None` before the first, and where a room could not be read.
    missing: Option<usize>,
    /// Whether that is being counted, and whether to count once more then.
    counting: bool,
    count_again: bool,
}

impl Queue {
    fn checks(&mut self) -> &mut Checks {
        self.checks.get_or_insert_with(Checks::new)
    }

    fn tried(&self, file: FileKey) -> Tried {
        self.tried.get(&file).copied().unwrap_or(Tried::No)
    }

    /// Whether the check the user started runs and still waits for `file`.
    fn covers(&self, file: FileKey) -> bool {
        self.older.as_ref().is_some_and(|older| older.covers(file))
    }

    /// Who asks for a download now.
    fn asker(&self, list: List) -> Asker {
        match list {
            List::Drawn => Asker::Drawn {
                newest: self.newest,
            },
            List::Older => Asker::Older {
                check: self.newest,
                runs: self.older.as_ref().is_some_and(Older::runs),
            },
        }
    }
}

/// A download under way. Dropped, it keeps how that ended: as failed where a
/// panic ended it.
struct Ends<'a> {
    queue: &'a Mutex<Queue>,
    file: FileKey,
    asker: Asker,
    end: End,
}

impl Drop for Ends<'_> {
    fn drop(&mut self) {
        let mut queue = locked(self.queue);
        let kept = kept_after(self.asker, self.end);
        queue.tried.insert(self.file, kept);
        queue.busy = false;
    }
}

/// Which list a picture waits in.
#[derive(Clone, Copy, PartialEq, Eq)]
enum List {
    /// That of the messages that are drawn.
    Drawn,
    /// That of the check the user started.
    Older,
}

/// What a room's rules say of looking at files there.
struct Place {
    rules: Rules,
    check_own: Option<CheckOwn>,
    mark: Option<bool>,
    may_delete: bool,
}

/// What one look needs.
#[derive(Clone)]
struct Looker {
    client: Client,
    acct: AcctId,
    keys: Keys,
    events: mpsc::UnboundedSender<AccountEvent>,
    busy: Busy,
    settings: Option<RoomSettingsLookups>,
    gate: MediaGate,
    known: Known,
    /// One file is read at a time, so that few whole files are in memory.
    turn: Arc<Semaphore>,
    /// Held from the last questions before a download until it has ended.
    line: Arc<Semaphore>,
    queue: Arc<Mutex<Queue>>,
    /// Told when a picture was put into the queue.
    more: Arc<Notify>,
    /// How long a picture waits, in milliseconds, from a random number: the
    /// core's answer, but in a test.
    wait_ms: fn(u64) -> u64,
    /// The same, in a check the user started.
    older_wait_ms: fn(u64) -> u64,
}

impl Looker {
    fn say(&self, want: FileWant, answer: FileAnswer) {
        tracing::debug!(name: log_events::ACCOUNT_FILE_LOOKED_AT, outcome = answer.name());
        let _gone = self.events.send(AccountEvent::FileFacts {
            file: want.file,
            room: want.room,
            answer,
        });
    }

    /// The rules of `room` now, or `None` for a room the client does not
    /// know.
    async fn place(&self, room: RoomKey) -> Option<Place> {
        let sdk_room = self.client.get_room(&self.keys.room_id(room)?)?;
        let rules = self.gate.rules(Some(room)).await?;
        let values = match &self.settings {
            None => None,
            Some(lookups) => {
                let inputs = room_settings::read_inputs(&self.client, &sdk_room).await;
                let wanted = [CHECK_OWN.to_owned(), MARK_EXPOSED.to_owned()];
                lookups.ask(&self.acct.to_string(), &inputs, &wanted).await
            }
        };
        let (check_own, mark) = settings_of(values);
        Some(Place {
            rules,
            check_own,
            mark,
            may_delete: RedactRights::read(&sdk_room).await.others,
        })
    }

    /// What the core says of looking at `file`. `covered` says that the
    /// question is of the list of a check the user started, which runs and
    /// covers it: starting it was the click that its media may wait for.
    fn how(&self, file: &SentFile, asked: bool, place: &Place, covered: bool) -> Look {
        look(&LookFacts {
            own: file.own,
            asked,
            check_own: check_own_counted(place.check_own, covered),
            mark: place.mark,
            may_delete: place.may_delete,
            image: file.picture,
            size: file.bytes,
            // Not as if clicked because the details are open: what the user
            // asked for is the details, not a download.
            loads: self
                .gate
                .allows(MediaKind::Media, uri(&file.source), &place.rules, covered),
            pending: file.pending,
        })
    }

    /// The answer for one file. With `queue`, an own picture that is to be
    /// downloaded for this is put into the queue.
    async fn answer(&self, want: FileWant, place: &Place, queue: bool) -> FileAnswer {
        let Some(file) = self.keys.sent_file(want.file) else {
            return FileAnswer::NotLooked;
        };
        let how = self.how(&file, self.known.is_asked(want), place, false);
        self.known.set_wanted(want.file, how != Look::No);
        if how == Look::No {
            return FileAnswer::NotLooked;
        }
        if let Some(said) = self.said(want.file, &file).await {
            let sent = self.keys.holders(want.file).first().map(|(sent, _)| *sent);
            return facts(&said, &file, place, sent);
        }
        let waits = queue && self.waits(want, how);
        FileAnswer::NotHere { waits }
    }

    /// What the file says, from memory or else from the account's own media
    /// cache; `None` when it is in neither.
    async fn said(&self, key: FileKey, file: &SentFile) -> Option<Said> {
        if let Some(said) = self.known.get(key) {
            return Some(said);
        }
        let _turn = self.turn.acquire().await.ok()?;
        let bytes = self.here(file).await?;
        Some(self.read(key, Arc::new(bytes)).await)
    }

    /// The bytes of the file, where the account's own media cache has them
    /// whole.
    async fn here(&self, file: &SentFile) -> Option<Vec<u8>> {
        let request = whole(file);
        if file.pending {
            return cached(&self.client, &request).await;
        }
        match cached(&self.client, &kept_as(&request)).await {
            Some(bytes) => Some(bytes),
            None if file.own => self.sent_from_here(&request).await,
            None => None,
        }
    }

    /// The encrypted file `request` names, where this device sent it: the
    /// SDK then keeps it by its URI. A server chooses that, so what is kept
    /// there counts only when it has the hash the event gives
    /// ([`kept_as`]).
    async fn sent_from_here(&self, request: &MediaRequestParameters) -> Option<Vec<u8>> {
        let MediaSource::Encrypted(file) = &request.source else {
            return None;
        };
        let bytes = cached(&self.client, request).await?;
        let file = file.clone();
        let checked =
            tokio::task::spawn_blocking(move || is_content_of(&bytes, &file).then_some(bytes));
        checked.await.ok().flatten()
    }

    /// Reads a file's bytes, and remembers what they say.
    async fn read(&self, key: FileKey, bytes: Arc<Vec<u8>>) -> Said {
        self.known.keep(key, read(bytes).await)
    }

    /// Whether a picture that is not here will be downloaded for this: it
    /// waits in the check the user started, or goes into the list of drawn
    /// messages, where the rules say so.
    fn waits(&self, want: FileWant, how: Look) -> bool {
        let mut queue = locked(&self.queue);
        if queue.covers(want.file) {
            if let Some(older) = &mut queue.older {
                older.tell(want);
            }
            return true;
        }
        if how != Look::Fetch {
            return false;
        }
        queue.rooms.insert(want.file, want);
        queue.checks().want(want.file.0);
        let waits = matches!(queue.tried(want.file), Tried::No | Tried::Running);
        drop(queue);
        self.more.notify_one();
        waits
    }

    /// Downloads the own pictures that wait, one after the other.
    async fn check_own_pictures(self) {
        loop {
            let next = {
                let mut queue = locked(&self.queue);
                let next = queue.checks().next().map(FileKey);
                next.and_then(|file| queue.rooms.get(&file).copied())
            };
            let Some(want) = next else {
                self.more.notified().await;
                continue;
            };
            // Without randomness, the longest wait.
            let wait = random_seed().unwrap_or(270_000);
            tokio::time::sleep(Duration::from_millis((self.wait_ms)(wait))).await;
            if let Ok(line) = self.line.acquire().await {
                self.fetch(want, List::Drawn, &line).await;
            }
            {
                let mut queue = locked(&self.queue);
                let started = !matches!(queue.tried(want.file), Tried::No);
                queue.checks().ended(want.file.0, started);
            }
            self.say_again(want).await;
        }
    }

    /// Says what came of a file, by the rules of now.
    async fn say_again(&self, want: FileWant) {
        let answer = match self.place(want.room).await {
            Some(place) => self.answer(want, &place, false).await,
            None => FileAnswer::NotLooked,
        };
        self.say(want, answer);
    }

    /// Downloads one own picture and reads it, if the rules still say so.
    /// `_line` is held until it has ended, so that no other is under way.
    async fn fetch(&self, want: FileWant, list: List, _line: &SemaphorePermit<'_>) {
        let Some(file) = self.keys.sent_file(want.file) else {
            return;
        };
        let Some(place) = self.place(want.room).await else {
            return;
        };
        if self.is_deleted(want).await {
            return;
        }
        let covered = list == List::Older && locked(&self.queue).covers(want.file);
        let how = self.how(&file, false, &place, covered);
        if how == Look::No || self.said(want.file, &file).await.is_some() {
            return;
        }
        let asker = {
            let mut queue = locked(&self.queue);
            let asker = queue.asker(list);
            if self.known.get(want.file).is_some()
                || !may_fetch(how, queue.tried(want.file), asker, queue.busy)
            {
                return;
            }
            queue.tried.insert(want.file, Tried::Running);
            queue.busy = true;
            asker
        };
        let mut ends = Ends {
            queue: &self.queue,
            file: want.file,
            asker,
            end: End::Failed,
        };
        ends.end = self.download(want.file, &file).await;
    }

    /// Downloads `file` and reads it. How the download ended.
    async fn download(&self, key: FileKey, file: &SentFile) -> End {
        let _busy = self.busy.raise();
        let request = whole(file);
        let media = self.client.media();
        let fetched = tokio::time::timeout(TIMEOUT, media.get_media_content(&request, false));
        let (end, outcome) = match fetched.await {
            Ok(Ok(bytes)) if len(&bytes) <= OWN_FETCH_BYTES => {
                // Kept also where it is of a type kyubi does not read, so
                // that it is not fetched again after a restart.
                let bytes = Arc::new(bytes);
                self.read(key, Arc::clone(&bytes)).await;
                keep(&self.client, &kept_as(&request), &bytes).await;
                (End::Arrived, "fetched")
            }
            Ok(Ok(_)) => (End::TooLarge, "too_large"),
            Ok(Err(_)) | Err(_) => (End::Failed, "failed"),
        };
        tracing::debug!(name: log_events::ACCOUNT_OWN_PICTURE_FETCHED, outcome);
        end
    }

    /// The messages of the room of `want` that hold its file, the newest
    /// first, and whether each was deleted, by the account's own event
    /// cache. Those it does not have in that room are left out.
    async fn messages(&self, want: FileWant) -> Vec<(OwnedEventId, bool)> {
        let holders = self.keys.holders(want.file);
        let Some(room) = self.keys.room_id(want.room) else {
            return Vec::new();
        };
        let Some(caches) = self.client.event_cache().filter(|_| !holders.is_empty()) else {
            return Vec::new();
        };
        let Ok((cache, _handles)) = caches.room(&room).await else {
            return Vec::new();
        };
        let mut found = Vec::new();
        for (_, id) in holders {
            if let Ok(Some(event)) = cache.find_event(&id).await {
                found.push((id, is_redacted(event.raw().json().get())));
            }
        }
        found
    }

    /// Whether every message of the room of `want` that holds its file was
    /// deleted since. Where the event cache has none of them, none was.
    async fn is_deleted(&self, want: FileWant) -> bool {
        let messages = self.messages(want).await;
        !messages.is_empty() && messages.iter().all(|(_, deleted)| *deleted)
    }
}

/// Whether the event `json` was deleted.
fn is_redacted(json: &str) -> bool {
    serde_json::from_str::<Value>(json)
        .is_ok_and(|event| event.pointer("/unsigned/redacted_because").is_some())
}

/// What a file's bytes say, read on a blocking thread. A parser that
/// panicked says nothing of the file, which is then not a clean one.
async fn read(bytes: Arc<Vec<u8>>) -> Option<Traces> {
    tokio::task::spawn_blocking(move || kyubi_media::traces(&bytes))
        .await
        .unwrap_or_else(|_panicked| Some(unreadable()))
}

/// The request for the whole of `file`.
fn whole(file: &SentFile) -> MediaRequestParameters {
    MediaRequestParameters {
        source: file.source.clone(),
        format: MediaFormat::File,
    }
}

/// What is said of a file whose reader failed altogether.
fn unreadable() -> Traces {
    Traces {
        found: vec![Trace {
            kind: TraceKind::Other,
            values: Vec::new(),
        }],
        unread: true,
    }
}

/// The answer for a file that says `said`, without the values that may not
/// be shown.
fn facts(said: &Said, file: &SentFile, place: &Place, sent: Option<u64>) -> FileAnswer {
    let Said::Holds(traces) = said else {
        return FileAnswer::NotRead;
    };
    let found = traces
        .found
        .iter()
        .map(|trace| {
            let shown = value_shown(trace.kind, file.own);
            Found {
                kind: trace.kind,
                values: if shown {
                    trace.values.clone()
                } else {
                    Vec::new()
                },
                held: !shown,
            }
        })
        .collect();
    FileAnswer::Facts(FileFacts {
        own: file.own,
        found,
        unread: traces.unread,
        check_own: place.check_own,
        mark: place.mark,
        may_delete: place.may_delete,
        sent,
    })
}

/// What a lookup's answer says of the two settings; `None` for one that
/// cannot be read.
fn settings_of(values: Option<Vec<Option<Value>>>) -> (Option<CheckOwn>, Option<bool>) {
    let mut values = values.unwrap_or_default().into_iter();
    let check_own = values.next().flatten();
    let mark = values.next().flatten();
    (
        match check_own.as_ref().and_then(Value::as_str) {
            Some("never") => Some(CheckOwn::Never),
            Some("downloaded") => Some(CheckOwn::Downloaded),
            Some("fetch") => Some(CheckOwn::Fetch),
            _ => None,
        },
        mark.as_ref().and_then(Value::as_bool),
    )
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{CheckOwn, settings_of};

    #[test]
    fn a_setting_that_cannot_be_read_is_not_taken_for_a_value() {
        assert_eq!(settings_of(None), (None, None));
        assert_eq!(
            settings_of(Some(vec![Some(json!("fetch")), Some(json!(true))])),
            (Some(CheckOwn::Fetch), Some(true))
        );
        assert_eq!(
            settings_of(Some(vec![Some(json!("never")), None])),
            (Some(CheckOwn::Never), None)
        );
        assert_eq!(
            settings_of(Some(vec![Some(json!("often")), Some(json!("yes"))])),
            (None, None)
        );
    }
}
