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
//! and only if the rules still say so when the wait is over.
//!
//! What a file says is kept in memory while the account runs. A value that
//! may not be shown (`value_shown`) is left out of the answer, so it never
//! reaches the UI. No value and no kind goes into a log.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use kyubi_core::egress::MediaKind;
use kyubi_core::exposure::{
    CheckOwn, Checks, Look, LookFacts, OWN_FETCH_BYTES, TraceKind, check_wait_ms, look, value_shown,
};
use kyubi_media::{Trace, Traces};
use matrix_sdk::Client;
use matrix_sdk::media::{MediaFormat, MediaRequestParameters};
use matrix_sdk::ruma::events::room::MediaSource;
use serde_json::Value;
use tokio::sync::{Notify, Semaphore, mpsc};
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
                queue: Arc::default(),
                more: Arc::default(),
                wait_ms: check_wait_ms,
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

    /// Ends every look and the check of the own pictures, and returns once
    /// none holds the client any more.
    pub async fn stop(&mut self) {
        self.tasks.shutdown().await;
    }
}

/// The own pictures that wait to be downloaded.
#[derive(Default)]
struct Queue {
    checks: Option<Checks>,
    /// Where each was last drawn, whose rules it is fetched under.
    rooms: HashMap<FileKey, FileWant>,
    /// Those a download was started for, so that the details do not promise
    /// another one.
    tried: HashSet<FileKey>,
}

impl Queue {
    fn checks(&mut self) -> &mut Checks {
        self.checks.get_or_insert_with(Checks::new)
    }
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
    queue: Arc<Mutex<Queue>>,
    /// Told when a picture was put into the queue.
    more: Arc<Notify>,
    /// How long a picture waits, in milliseconds, from a random number: the
    /// core's answer, but in a test.
    wait_ms: fn(u64) -> u64,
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

    /// What the core says of looking at `file`.
    fn how(&self, file: &SentFile, asked: bool, place: &Place) -> Look {
        look(&LookFacts {
            own: file.own,
            asked,
            check_own: place.check_own,
            mark: place.mark,
            may_delete: place.may_delete,
            image: file.picture,
            size: file.bytes,
            // Never as if clicked, also when the details are open: what the
            // user asked for is the details, not a download.
            loads: self
                .gate
                .allows(MediaKind::Media, uri(&file.source), &place.rules, false),
            pending: file.pending,
        })
    }

    /// The answer for one file. With `queue`, an own picture that is to be
    /// downloaded for this is put into the queue.
    async fn answer(&self, want: FileWant, place: &Place, queue: bool) -> FileAnswer {
        let Some(file) = self.keys.sent_file(want.file) else {
            return FileAnswer::NotLooked;
        };
        let how = self.how(&file, self.known.is_asked(want), place);
        self.known.set_wanted(want.file, how != Look::No);
        if how == Look::No {
            return FileAnswer::NotLooked;
        }
        if let Some(said) = self.said(want.file, &file).await {
            return facts(&said, &file, place);
        }
        let waits = queue && how == Look::Fetch && self.wait_for(want);
        FileAnswer::NotHere { waits }
    }

    /// What the file says, from memory or else from the account's own media
    /// cache; `None` when it is in neither.
    async fn said(&self, key: FileKey, file: &SentFile) -> Option<Said> {
        if let Some(said) = self.known.get(key) {
            return Some(said);
        }
        let _turn = self.turn.acquire().await.ok()?;
        let request = whole(file);
        let bytes = if file.pending {
            cached(&self.client, &request).await?
        } else {
            match cached(&self.client, &kept_as(&request)).await {
                Some(bytes) => bytes,
                None if file.own => self.sent_from_here(&request).await?,
                None => return None,
            }
        };
        Some(self.read(key, Arc::new(bytes)).await)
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

    /// Puts an own picture into the queue. Whether it is in it, or under way.
    fn wait_for(&self, want: FileWant) -> bool {
        let mut queue = locked(&self.queue);
        queue.rooms.insert(want.file, want);
        queue.checks().want(want.file.0);
        let waits = !queue.tried.contains(&want.file);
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
            let started = self.check(want).await;
            {
                let mut queue = locked(&self.queue);
                queue.checks().ended(want.file.0, started);
                if started {
                    queue.tried.insert(want.file);
                }
            }
            // What came of it, by the rules of now.
            let answer = match self.place(want.room).await {
                Some(place) => self.answer(want, &place, false).await,
                None => FileAnswer::NotLooked,
            };
            self.say(want, answer);
        }
    }

    /// Downloads one own picture and reads it, if the rules still say so.
    /// Whether a download was started.
    async fn check(&self, want: FileWant) -> bool {
        let Some(file) = self.keys.sent_file(want.file) else {
            return false;
        };
        let Some(place) = self.place(want.room).await else {
            return false;
        };
        if self.how(&file, false, &place) != Look::Fetch
            || self.is_deleted(want).await
            || self.said(want.file, &file).await.is_some()
        {
            return false;
        }
        let _busy = self.busy.raise();
        let request = whole(&file);
        let media = self.client.media();
        let fetched = tokio::time::timeout(TIMEOUT, media.get_media_content(&request, false));
        let outcome = match fetched.await {
            Ok(Ok(bytes)) if len(&bytes) <= OWN_FETCH_BYTES => {
                // Kept also where it is of a type kyubi does not read, so
                // that it is not fetched again after a restart.
                let bytes = Arc::new(bytes);
                self.read(want.file, Arc::clone(&bytes)).await;
                keep(&self.client, &kept_as(&request), &bytes).await;
                "fetched"
            }
            Ok(Ok(_)) => "too_large",
            Ok(Err(_)) | Err(_) => "failed",
        };
        tracing::debug!(name: log_events::ACCOUNT_OWN_PICTURE_FETCHED, outcome);
        true
    }

    /// Whether every message seen to hold the file of `want` was deleted
    /// since, by the account's own event cache. One that is not in it counts
    /// as there.
    async fn is_deleted(&self, want: FileWant) -> bool {
        let holders = self.keys.holders(want.file);
        let Some(room) = self.keys.room_id(want.room) else {
            return false;
        };
        let Some(caches) = self.client.event_cache().filter(|_| !holders.is_empty()) else {
            return false;
        };
        let Ok((cache, _handles)) = caches.room(&room).await else {
            return false;
        };
        for event in holders {
            let deleted = match cache.find_event(&event).await {
                Ok(Some(event)) => is_redacted(event.raw().json().get()),
                Ok(None) | Err(_) => false,
            };
            if !deleted {
                return false;
            }
        }
        true
    }
}

/// Whether the event `json` was deleted.
fn is_redacted(json: &str) -> bool {
    serde_json::from_str::<Value>(json)
        .is_ok_and(|event| event.pointer("/unsigned/redacted_because").is_some())
}

/// What a file's bytes say, read on a blocking thread. A parser that
/// panicked says nothing of the file, which is then not a clean one.
#[expect(
    clippy::disallowed_methods,
    reason = "TODO.md, \"Read what a received file gives away in the decoding process\""
)]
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
fn facts(said: &Said, file: &SentFile, place: &Place) -> FileAnswer {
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
