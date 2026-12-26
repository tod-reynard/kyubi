// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A check of the account's older pictures that the user starts (D584;
//! [verification.md §125](../../../../../docs/verification.md#125-what-a-file-gives-away)).
//!
//! It covers the account's own pictures in the messages the event cache's
//! store holds of the joined rooms, as they are when it starts, and asks the
//! server for no older message. Those that are on this computer are read at
//! once; the others wait their turn and `older_wait_ms`, newest first in each
//! room. `Looker::check` downloads them under the rules every such download
//! has. How many a check would download is counted by the same questions.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use kyubi_core::exposure::{Asker, Checks, Look, Tried, may_fetch};
use matrix_sdk::Room;
use matrix_sdk::deserialized_responses::TimelineEvent;
use matrix_sdk::ruma::events::room::message::Relation;
use matrix_sdk::ruma::events::{AnySyncMessageLikeEvent, AnySyncTimelineEvent};
use matrix_sdk::ruma::{OwnedEventId, UserId};
use matrix_sdk_base::event_cache::store::EventCacheStoreLockState;
use tokio::sync::Notify;
use tracing::Instrument as _;

use super::{FileAnswer, FileKey, FileLooks, FileWant, List, Looker, Place};
use crate::account::actor::AccountEvent;
use crate::account::downloads::SentFile;
use crate::account::previews::locked;
use crate::account::rows::{NamedFile, RoomKey};
use crate::log_events;
use crate::storage::keys::random_seed;

/// What the user asks of the account's older pictures.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OlderPhotosAsk {
    /// How many a check would download. Nothing is downloaded for it.
    Count,
    /// Check them, and download those that are not on this computer.
    Check,
    /// Start no further download of the check that runs.
    Stop,
}

/// What a check of the account's older pictures would do, or does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OlderPhotos {
    /// How many pictures a check would download, by the last count; those
    /// that a room's setting or their size leaves out, or that an earlier
    /// download showed to be too large, are not among them. `None` before
    /// the first count, while a check runs, and where the messages of a
    /// room could not be read.
    pub missing: Option<usize>,
    /// While a check runs, how many it has yet to download.
    pub left: usize,
    /// Whether a check runs. After a stop it does until its last download
    /// has ended and what is left was counted.
    pub running: bool,
}

/// The check that runs.
pub(super) struct Older {
    checks: Checks,
    /// The pictures it covers and has not done with, and every room it may
    /// download each for.
    rooms: HashMap<FileKey, Vec<FileWant>>,
    /// Those the UI was told of that they will be downloaded, by room.
    told: HashMap<FileKey, HashSet<RoomKey>>,
    /// Whether the user has not stopped it.
    runs: bool,
    /// Told when they do.
    stop: Arc<Notify>,
}

impl Older {
    fn new() -> Self {
        Self {
            checks: Checks::new(),
            rooms: HashMap::new(),
            told: HashMap::new(),
            runs: true,
            stop: Arc::default(),
        }
    }

    /// Whether it runs and still waits for `file`.
    pub(super) fn covers(&self, file: FileKey) -> bool {
        self.runs && self.rooms.contains_key(&file)
    }

    pub(super) const fn runs(&self) -> bool {
        self.runs
    }

    /// Notes that the UI was told, for the room of `want`, that its file will
    /// be downloaded.
    pub(super) fn tell(&mut self, want: FileWant) {
        self.told.entry(want.file).or_default().insert(want.room);
    }

    /// Is done with `file`. The rooms to say what came of it for: those it
    /// was covered in, and those the UI was told of.
    fn done(&mut self, file: FileKey) -> HashSet<RoomKey> {
        let mut rooms = self.told.remove(&file).unwrap_or_default();
        let covered = self.rooms.remove(&file).unwrap_or_default();
        rooms.extend(covered.iter().map(|want| want.room));
        rooms
    }
}

/// One of the account's own pictures in a message kyubi has.
struct OwnPicture {
    event: OwnedEventId,
    sent: u64,
    file: SentFile,
}

impl FileLooks {
    /// Does what the user asks of the account's older pictures, and answers
    /// with [`AccountEvent::OlderPhotos`], again whenever a number changes.
    pub fn older(&mut self, ask: OlderPhotosAsk) {
        while self.tasks.try_join_next().is_some() {}
        let looker = self.looker.clone();
        let mut queue = locked(&looker.queue);
        match ask {
            // One check at a time. A press while one runs, or winds down,
            // does nothing, and a count is made when it has ended.
            OlderPhotosAsk::Count | OlderPhotosAsk::Check if queue.older.is_some() => {}
            OlderPhotosAsk::Count if queue.counting => queue.count_again = true,
            OlderPhotosAsk::Count => {
                queue.counting = true;
                drop(queue);
                self.tasks.spawn(
                    async move { looker.count_older().await }.instrument(tracing::Span::current()),
                );
                return;
            }
            OlderPhotosAsk::Check => {
                queue.newest += 1;
                queue.older = Some(Older::new());
                drop(queue);
                self.tasks.spawn(
                    async move { looker.check_older().await }.instrument(tracing::Span::current()),
                );
                return;
            }
            OlderPhotosAsk::Stop => {
                if let Some(older) = &mut queue.older {
                    older.runs = false;
                    older.stop.notify_one();
                }
            }
        }
        drop(queue);
        looker.say_older();
    }
}

impl Looker {
    fn say_older(&self) {
        let older = {
            let queue = locked(&self.queue);
            OlderPhotos {
                missing: queue.missing.filter(|_| queue.older.is_none()),
                left: queue.older.as_ref().map_or(0, |older| older.checks.left()),
                running: queue.older.is_some(),
            }
        };
        let _gone = self.events.send(AccountEvent::OlderPhotos(older));
    }

    /// Whether the user has not stopped the check that runs.
    fn older_runs(&self) -> bool {
        locked(&self.queue).older.as_ref().is_some_and(Older::runs)
    }

    /// The account's own pictures in the messages kyubi has of `room`, the
    /// newest first; `None` where they cannot be read.
    async fn own_pictures(&self, room: &Room) -> Option<Vec<OwnPicture>> {
        let events = {
            let store = self.client.event_cache_store();
            let Ok(EventCacheStoreLockState::Clean(store) | EventCacheStoreLockState::Dirty(store)) =
                store.lock().await
            else {
                return None;
            };
            let events = store
                .get_room_events(room.room_id(), Some("m.room.message"), None)
                .await;
            events.ok()?
        };
        let own = room.own_user_id().to_owned();
        let read = tokio::task::spawn_blocking(move || {
            let mut pictures: Vec<_> = events
                .iter()
                .filter_map(|event| own_picture(event, &own))
                .collect();
            pictures.sort_by_key(|picture| std::cmp::Reverse(picture.sent));
            pictures
        });
        read.await.ok()
    }

    /// The account's own pictures in the messages kyubi has of `room`, as the
    /// UI names them, with the room's rules; `None` where either cannot be
    /// read.
    async fn covered_in(&self, room: &Room) -> Option<(Place, Vec<(FileWant, SentFile)>)> {
        let pictures = self.own_pictures(room).await?;
        let key = self.keys.room(room.room_id());
        let place = self.place(key).await?;
        let named = pictures.into_iter().map(|picture| {
            let file = self.keys.file(picture.file.clone());
            self.keys.holds(&picture.event, file, picture.sent);
            (at(file, key), picture.file)
        });
        Some((place, named.collect()))
    }

    /// Whether the check `asker` would download the picture of `want`, if
    /// it is not here.
    fn may_be_covered(&self, want: FileWant, file: &SentFile, place: &Place, asker: Asker) -> bool {
        let how = self.how(file, false, place, true);
        let tried = locked(&self.queue).tried(want.file);
        self.known.get(want.file).is_none() && may_fetch(how, tried, asker, false)
    }

    /// Counts for the user, once more if they asked again meanwhile.
    async fn count_older(&self) {
        loop {
            let missing = self.missing().await;
            let mut queue = locked(&self.queue);
            // What a check that was started since makes of it, it counts.
            if queue.older.is_none() {
                queue.missing = missing;
            }
            if !std::mem::take(&mut queue.count_again) {
                queue.counting = false;
                break;
            }
        }
        self.say_older();
    }

    /// How many pictures a check would download if it were started now;
    /// `None` where the messages of a room could not be read.
    async fn missing(&self) -> Option<usize> {
        let mut missing: HashSet<FileKey> = HashSet::new();
        let mut unread = false;
        for room in self.client.joined_rooms() {
            let Some((place, pictures)) = self.covered_in(&room).await else {
                unread = true;
                continue;
            };
            for (want, file) in pictures {
                let asker = Asker::Older {
                    check: locked(&self.queue).newest.saturating_add(1),
                    runs: true,
                };
                if self.may_be_covered(want, &file, &place, asker) {
                    let _turn = self.turn.acquire().await;
                    if self.here(&file).await.is_none() {
                        missing.insert(want.file);
                    }
                }
            }
        }
        (!unread).then_some(missing.len())
    }

    /// Runs the check that was just started, to its end or until it is
    /// stopped.
    async fn check_older(self) {
        self.say_older();
        self.gather_older().await;
        self.say_older();
        let stop = locked(&self.queue)
            .older
            .as_ref()
            .map(|older| Arc::clone(&older.stop));
        while let (Some(stop), Some((file, wants))) = (&stop, self.next_older()) {
            // Without randomness, the longest wait.
            let wait = random_seed().unwrap_or(8_000);
            let wait = Duration::from_millis((self.older_wait_ms)(wait));
            let line = async {
                tokio::time::sleep(wait).await;
                self.line.acquire().await
            };
            let line = tokio::select! {
                line = line => line,
                () = stop.notified() => break,
            };
            let Ok(line) = line else {
                break;
            };
            // For the first of its rooms whose rules still allow it.
            for want in &wants {
                if self.check(*want, List::Older, &line).await {
                    break;
                }
            }
            drop(line);
            let rooms = {
                let mut queue = locked(&self.queue);
                let started = !matches!(queue.tried(file), Tried::No);
                let done = queue.older.as_mut().map(|older| {
                    older.checks.ended(file.0, started);
                    older.done(file)
                });
                done.unwrap_or_default()
            };
            for room in rooms {
                self.say_again(at(file, room)).await;
            }
            self.say_older();
        }
        self.end_older().await;
    }

    /// Reads the pictures that are here, and puts the others into the list.
    async fn gather_older(&self) {
        for room in self.client.joined_rooms() {
            let Some((place, pictures)) = self.covered_in(&room).await else {
                continue;
            };
            for (want, file) in pictures {
                if !self.older_runs() {
                    return;
                }
                self.gather(want, &file, &place).await;
            }
        }
    }

    /// Reads one picture where it is here, or else puts it into the list, as
    /// the rules say.
    async fn gather(&self, want: FileWant, file: &SentFile, place: &Place) {
        if self.known.get(want.file).is_some() || self.how(file, false, place, true) == Look::No {
            return;
        }
        if self.said(want.file, file).await.is_some() {
            self.say(want, self.answer(want, place, false).await);
            return;
        }
        let asker = locked(&self.queue).asker(List::Older);
        if self.may_be_covered(want, file, place, asker) {
            self.known.set_wanted(want.file, true);
            if let Some(older) = &mut locked(&self.queue).older {
                older.checks.want(want.file.0);
                older.rooms.entry(want.file).or_default().push(want);
            }
        }
    }

    /// The picture whose turn it is, and the rooms it is covered in, unless
    /// the check was stopped or is through.
    fn next_older(&self) -> Option<(FileKey, Vec<FileWant>)> {
        let mut queue = locked(&self.queue);
        let older = queue.older.as_mut().filter(|older| older.runs)?;
        let file = FileKey(older.checks.next()?);
        Some((file, older.rooms.get(&file).cloned().unwrap_or_default()))
    }

    /// Ends the check: puts the messages drawn meanwhile that it did not come
    /// to where the rules have them without it, and counts what is left.
    async fn end_older(&self) {
        let told = {
            let mut queue = locked(&self.queue);
            let Some(older) = &mut queue.older else {
                return;
            };
            tracing::info!(
                name: log_events::ACCOUNT_OLDER_PICTURES_CHECKED,
                left = older.checks.left(),
                stopped = !older.runs
            );
            // From here on it covers nothing.
            older.runs = false;
            std::mem::take(&mut older.told)
        };
        for (file, rooms) in told {
            for room in rooms {
                let want = at(file, room);
                let answer = match self.place(room).await {
                    Some(place) => self.answer(want, &place, true).await,
                    None => FileAnswer::NotLooked,
                };
                self.say(want, answer);
            }
        }
        let missing = self.missing().await;
        {
            let mut queue = locked(&self.queue);
            queue.missing = missing;
            queue.older = None;
        }
        self.say_older();
    }
}

/// The file `file` in `room`. Whether its details are open is asked of what
/// is known then.
const fn at(file: FileKey, room: RoomKey) -> FileWant {
    FileWant {
        file,
        room,
        asked: false,
    }
}

/// The picture of a message `own` sent, if it is one. An edit is none: it
/// names the file of the message it replaces.
fn own_picture(event: &TimelineEvent, own: &UserId) -> Option<OwnPicture> {
    if event.sender().is_none_or(|sender| sender != own) {
        return None;
    }
    let AnySyncTimelineEvent::MessageLike(AnySyncMessageLikeEvent::RoomMessage(message)) =
        event.raw().deserialize().ok()?
    else {
        return None;
    };
    let message = message.as_original()?;
    if matches!(message.content.relates_to, Some(Relation::Replacement(_))) {
        return None;
    }
    let file = NamedFile::of(&message.content.msgtype)?.sent(true, false);
    file.picture.then(|| OwnPicture {
        event: message.event_id.clone(),
        sent: message.origin_server_ts.0.into(),
        file,
    })
}
