// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The history of a space's rooms, shared ahead with an invitation to the
//! space, and what is missing when the person joins (D1104 to D1106;
//! [accounts-and-crypto.md](../../../../../docs/accounts-and-crypto.md#sharing-ahead-with-a-space-invitation);
//! inventory row 89).
//!
//! The core decides all of it (`kyubi_core::history_ahead`): which rooms an
//! invitation lists, whether keys go and to which device, what is noted, and
//! whom a room's notice names. This file reads the facts, carries the
//! answers out and writes the notes down, sealed, in the account's own store.
//!
//! A task of the account hears what happens in the rooms and spaces the notes
//! are about. What is sent goes in tasks of its own, one room after the
//! other, in the account's turn ([`super::super::steer`]). The notes are
//! behind a lock that is never held over an `await`, so that a declined
//! invitation is seen by the very next question about a device.
//!
//! No room, person, address or session is logged.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use futures_util::StreamExt as _;
use kyubi_core::history_ahead::{
    AfterJoin, AheadAnswer, AheadFacts, AheadPermit, AheadRefusal, Door, Held, Invitation,
    ListedRoom, Note as Noted, Notes, NotesInput, Occasion, PersonNow, RoomFacts, RoomNote,
    RoomNow, RoomStage, SavedNotes, Settled, Went, invite_rooms,
};
use kyubi_core::history_share::{HeldSession, PersonIdentity, ShareYes, session_goes};
use kyubi_core::key_verification::PartyKind;
use kyubi_core::membership::JoinRule;
use kyubi_core::room_list::Membership;
use kyubi_core::wrong_account::Act;
use matrix_sdk::encryption::identities::Device;
use matrix_sdk::ruma::api::client::state::get_state_event_for_key;
use matrix_sdk::ruma::api::error::ErrorKind;
use matrix_sdk::ruma::events::StateEventType;
use matrix_sdk::ruma::events::room::EncryptedFile;
use matrix_sdk::ruma::events::room::member::OriginalSyncRoomMemberEvent;
use matrix_sdk::ruma::room::{AllowRule, JoinRule as RoomJoinRule};
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{OwnedRoomId, OwnedUserId, RoomId, UserId};
use matrix_sdk::send_queue::{RoomSendQueueUpdate, SendQueueUpdate};
use matrix_sdk::sync::{JoinedRoomUpdate, RoomUpdates, State as StateUpdate};
use matrix_sdk::{Client, Room, RoomState};
use serde::{Deserialize, Serialize};
use tokio::sync::{broadcast, mpsc, oneshot, watch};
use tokio::task::JoinSet;
use tokio::time::Instant;
use tracing::Instrument as _;

use super::{
    Reader, ShareError, Unread, UploadError, membership, membership_now, refusal_name,
    their_device, unless_missing, visibility,
};
use crate::account::actor::AccountEvent;
use crate::account::moderation::once;
use crate::account::notify::now_ms;
use crate::account::read_only::ReadOnly;
use crate::account::rows::{RoomKey, UserKey};
use crate::account::space_children::listed_children;
use crate::account::steer::{Stop, Stopper, Turns, stopper};
use crate::log_events;
use crate::storage::StoreKey;
use crate::storage::sealed::{Purpose, open, seal};

/// Where the notes lie in the account's state store.
const NOTES_KEY: &[u8] = b"rooms.history_ahead.v1";

/// How long one upload may take.
const UPLOAD_WAITS: Duration = Duration::from_secs(600);

/// How soon a room that could not go is judged again after something changed.
const AGAIN_AFTER: Duration = if cfg!(test) {
    Duration::from_millis(20)
} else {
    Duration::from_secs(60)
};

/// How soon it is tried again after a failure, at first; twice as long after
/// each further one.
const FAILED_WAITS: Duration = if cfg!(test) {
    Duration::from_millis(200)
} else {
    Duration::from_secs(300)
};

const DAY: Duration = Duration::from_hours(24);

/// Of how many people of one room the homeserver is asked one by one whether
/// they are in it. For more of them the room's list of members is read.
const ASKED_ALONE: usize = 8;

/// After how many questions in a row without an answer the rest waits.
const UNANSWERED: usize = 3;

/// What an invitation to a space can share ahead.
#[derive(Clone, PartialEq, Eq)]
pub struct AheadPlan {
    /// The space.
    pub space: RoomKey,
    /// The rooms, in the space's order (HA-1, HA-2).
    pub rooms: Vec<RoomKey>,
    /// How many more there are, which can't go along.
    pub left_out: usize,
    /// The people, each with the identity they have now. `None` where Kyubi
    /// knows none it could share with, and nothing goes to them.
    pub people: Vec<(UserKey, Option<u64>)>,
}

impl std::fmt::Debug for AheadPlan {
    /// Without the people.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AheadPlan")
            .field("rooms", &self.rooms.len())
            .field("left_out", &self.left_out)
            .finish_non_exhaustive()
    }
}

/// What the user chose of an [`AheadPlan`].
#[derive(Clone, PartialEq, Eq)]
pub struct AheadChoice {
    /// The space.
    pub space: RoomKey,
    /// The rooms of the list, and whether each is ticked.
    pub rooms: Vec<(RoomKey, bool)>,
    /// What happens to messages that come later.
    pub after_join: AfterJoin,
    /// The people the list was made for, each with the identity they had.
    pub people: Vec<(UserKey, u64)>,
}

impl std::fmt::Debug for AheadChoice {
    /// Without the people.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AheadChoice")
            .field("rooms", &self.rooms.len())
            .finish_non_exhaustive()
    }
}

/// A person who lacks keys of a room, as the room's notice shows them.
#[derive(Clone, PartialEq, Eq)]
pub struct LackingKeys {
    /// The person.
    pub user: UserKey,
    /// Their name in the room, if they have one. Text they wrote.
    pub name: Option<String>,
    /// Their user ID.
    pub user_id: String,
    /// The space the account invited them to.
    pub space: RoomKey,
    /// How many sessions this account did not give them that way. One that
    /// began after they joined counts too, though it reached them.
    pub sessions: usize,
    /// When keys of the room last went to them, in milliseconds since the
    /// Unix epoch; `None` where none ever did.
    pub last_ms: Option<u64>,
}

impl std::fmt::Debug for LackingKeys {
    /// Without the person.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LackingKeys")
            .field("sessions", &self.sessions)
            .field("ever", &self.last_ms.is_some())
            .finish_non_exhaustive()
    }
}

/// The rooms of an invitation being shared, for the background tasks.
#[derive(Debug)]
pub struct AheadRun {
    /// The space.
    pub space: RoomKey,
    /// How many people were invited to it.
    pub people: usize,
    /// The rooms, one step each.
    pub rooms: Vec<RoomKey>,
    /// Pauses and stops it. After a stop nothing of the invitation goes by
    /// itself any more (HA-9).
    pub stopper: Stopper,
    /// What came of each room, by its place in the list.
    pub steps: mpsc::UnboundedReceiver<(usize, AheadStep)>,
}

/// What came of one room of an [`AheadRun`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AheadStep {
    /// Its keys went to this many people.
    Shared(usize),
    /// Nothing went now. Kyubi tries again by itself, for seven days after
    /// the invitation.
    Later,
    /// It can't go along: the homeserver doesn't take the file, or there are
    /// too many keys.
    Never,
    /// The user stopped it.
    Stopped,
}

/// What the task is told.
pub(in crate::account) enum AheadNote {
    /// The homeserver took an invitation to a space.
    Invited {
        /// Tells the invitations of one command from another's.
        batch: u64,
        person: UserKey,
        choice: Arc<AheadChoice>,
    },
    /// All invitations of that command have their answer.
    BatchOver { batch: u64 },
    /// An invitation to a room is out, with which the SDK shared its history.
    RoomInvited { room: RoomKey, person: UserKey },
    /// The user doesn't want to share the room with these people now.
    NotNow { room: RoomKey, people: Vec<UserKey> },
    /// The room's keys went to a person in it, by hand.
    Shared { room: RoomKey, person: UserKey },
    /// A room's timeline opened.
    Opened(RoomKey),
    /// The homeserver was asked what a person's membership of a room or space
    /// is.
    Member {
        room: OwnedRoomId,
        person: OwnedUserId,
        /// Whether it was asked since nobody listened for a while.
        missed: bool,
        said: Said,
    },
    /// What was fetched for a room is there, or is not to be had now.
    Fetched {
        room: OwnedRoomId,
        what: Fetch,
        done: bool,
    },
    /// Something the task's own work did may have changed what the room says.
    Look(OwnedRoomId),
    /// Work on these notes and rooms ended; whether each has to be tried again
    /// after a failure.
    RunOver { rooms: Vec<((u64, u64), bool)> },
}

/// What the homeserver said of a person's membership.
pub(in crate::account) enum Said {
    /// It did not answer.
    Nothing,
    /// They never were in the room or invited to it.
    Never,
    /// Their member event as it is now.
    Event(Box<Raw<OriginalSyncRoomMemberEvent>>),
}

/// What the notes need of a room.
#[derive(Clone, Copy)]
pub(in crate::account) enum Fetch {
    /// Its list of members.
    Members,
    /// Its keys in the account's backup.
    Backup,
}

/// The rooms of which something is being fetched, and those where that failed,
/// with when it may be tried again.
#[derive(Default)]
struct Fetches(HashMap<OwnedRoomId, Option<Instant>>);

impl Fetches {
    /// Whether to fetch for `room` now, which counts as begun.
    fn begin(&mut self, room: &RoomId) -> bool {
        let waits = match self.0.get(room) {
            None => false,
            Some(None) => true,
            Some(Some(again)) => Instant::now() < *again,
        };
        if !waits {
            self.0.insert(room.to_owned(), None);
        }
        !waits
    }

    fn over(&mut self, room: &RoomId, done: bool) {
        if done {
            self.0.remove(room);
        } else {
            let again = Instant::now() + FAILED_WAITS;
            self.0.insert(room.to_owned(), Some(again));
        }
    }

    fn again(&self) -> impl Iterator<Item = Instant> {
        self.0.values().filter_map(|again| *again)
    }
}

/// Tells the account's notes about invitations.
#[derive(Clone)]
pub(in crate::account) struct AheadNotes(pub(super) mpsc::UnboundedSender<AheadNote>);

impl AheadNotes {
    pub(in crate::account) fn tell(&self, note: AheadNote) {
        let _ended = self.0.send(note);
    }
}

/// Numbers for texts, one for each and never one for two.
#[derive(Default)]
struct Numbers {
    of: HashMap<Arc<str>, u64>,
    texts: Vec<Arc<str>>,
}

impl Numbers {
    fn number(&mut self, text: &str) -> u64 {
        if let Some(number) = self.of.get(text) {
            return *number;
        }
        let number = self.texts.len() as u64;
        let text: Arc<str> = text.into();
        self.texts.push(Arc::clone(&text));
        self.of.insert(text, number);
        number
    }

    fn text(&self, number: u64) -> Option<&Arc<str>> {
        self.texts.get(usize::try_from(number).ok()?)
    }
}

/// The notes and what goes with them.
struct Book {
    notes: Notes,
    /// Identity keys, by number.
    identities: Numbers,
    /// Sessions, by number.
    sessions: Numbers,
    /// Whether the notes changed since they were written down.
    changed: bool,
    /// The people and rooms that work is under way for: a person gets a room
    /// once, also where two invitations name it.
    in_hand: HashSet<(u64, u64)>,
    /// Whether a person is in a room, by room and person, where the homeserver
    /// said so after the store's last word.
    here: HashMap<(u64, u64), bool>,
    /// Files that are uploaded and whose key did not reach the person yet, by
    /// note and room.
    uploaded: HashMap<(u64, u64), Arc<Uploaded>>,
}

/// An uploaded file with the sessions in it.
struct Uploaded {
    file: EncryptedFile,
    sessions: Vec<String>,
}

/// What the task and its runs share.
struct Shared {
    reader: Reader,
    read_only: ReadOnly,
    turns: Turns,
    book: Mutex<Book>,
    /// Told after each change of the notes.
    turned: watch::Sender<()>,
}

impl Shared {
    fn book(&self) -> MutexGuard<'_, Book> {
        // Every change of the notes is one call of the core.
        self.book.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn note(&self, key: u64) -> Option<Noted> {
        let book = self.book();
        let notes = &book.notes.saved().notes;
        notes.iter().find(|note| note.key == key).copied()
    }

    fn change(&self, change: impl FnOnce(&mut Notes, u64)) {
        // Before the epoch nothing is noted: every note would be of a time
        // still to come.
        let Some(now) = now_ms() else { return };
        let mut book = self.book();
        change(&mut book.notes, now);
        book.changed = true;
        drop(book);
        self.turned.send_replace(());
    }

    /// Whether `user` is in `room`: by the homeserver, where it was asked
    /// since a sync last told of them, and otherwise by the store.
    async fn is_in(&self, room: &Room, user: &UserId) -> bool {
        let keys = &self.reader.keys;
        let pair = (keys.room(room.room_id()).0, keys.user(user).0);
        let said = self.book().here.get(&pair).copied();
        if let Some(said) = said {
            return said;
        }
        let member = room.get_member_no_sync(user).await.ok().flatten();
        let stored = member.and_then(|member| membership(member.membership()));
        stored == Some(Membership::Joined)
    }

    fn room(&self, room: u64) -> Option<Room> {
        let id = self.reader.keys.room_id(RoomKey(room))?;
        self.reader.client.get_room(&id)
    }

    /// The sessions of `room` that the account holds, `None` where they can't
    /// all be read, or the account's backup may have more.
    async fn held(&self, room: &Room) -> Option<Vec<(Held, String)>> {
        if self.reader.more_in_backup(room.room_id()).await {
            return None;
        }
        let store = &self.reader.parts.store;
        let held = store
            .get_inbound_group_sessions_by_room_id(room.room_id())
            .await
            .ok()?;
        let mut book = self.book();
        let sessions = held.into_iter().map(|session| {
            let of = HeldSession {
                room: self.reader.keys.room(session.room_id()).0,
                shareable: session.shared_history(),
            };
            let id = session.session_id().to_owned();
            let session = book.sessions.number(&id);
            (Held { session, of }, id)
        });
        Some(sessions.collect())
    }

    /// The person's identity key as the store has it, by its number.
    async fn identity(&self, user: &UserId) -> Option<u64> {
        let key = self.reader.identity_key(user).await?;
        Some(self.book().identities.number(&key))
    }

    /// Whether the keys of `room` may go to the person of `note` on
    /// `occasion`, with every fact read now. `missing` is how many sessions
    /// would go after a joining.
    async fn judge(
        &self,
        note: u64,
        room: &Room,
        occasion: Occasion,
        missing: Option<u64>,
    ) -> Result<AheadPermit, Refused> {
        let noted = self.note(note).ok_or(Refused::Core(AheadRefusal::NoNote))?;
        let reader = &self.reader;
        let user = reader.keys.user_id(UserKey(noted.person));
        let space = reader.keys.room_id(RoomKey(noted.space));
        let (Some(user), Some(space)) = (user, space) else {
            return Err(Refused::Core(AheadRefusal::NoNote));
        };
        let key = reader.keys.room(room.room_id());
        if self.read_only.check_room(Act::Invite, key).await.is_err() {
            return Err(Refused::Else);
        }
        if reader.ask_for_devices(&user).await.is_err() {
            return Err(Refused::Failed);
        }
        let more = reader.more_in_backup(room.room_id()).await;
        let facts = reader.share_facts(room, &user, ShareYes::NotAsked, more);
        let Ok((mut share, devices)) = facts.await else {
            return Err(Refused::Failed);
        };
        if let Some(missing) = missing {
            share.sessions = missing;
        }
        let (own_in_space, in_space, listed) = match reader.client.get_room(&space) {
            Some(space) => (
                Some(crate::account::actor::membership(space.state())),
                // By the homeserver: a declined invitation can be missing in
                // a sync (B410).
                match membership_now(&reader.client, &space, &user).await {
                    Ok(now) => now,
                    Err(Unread) => return Err(Refused::Failed),
                },
                listed_children(&space)
                    .await
                    .iter()
                    .any(|child| child == room.room_id()),
            ),
            None => (None, None, false),
        };
        let facts = AheadFacts {
            share,
            own_in_space,
            in_space,
            identity: self.identity(&user).await,
            ignored: reader.client.is_user_ignored(&user).await,
            listed,
        };
        let door = door(reader, room);
        let now = now_ms().ok_or(Refused::Else)?;
        let book = self.book();
        match book
            .notes
            .may_go(now, note, occasion, facts, &door, &devices)
        {
            AheadAnswer::Go(permit) => Ok(permit),
            AheadAnswer::Refused(why) => Err(Refused::Core(why)),
        }
    }

    /// Sends the key of `file` to the devices of the permit's person that may
    /// have it. The notes are asked for each device, and again after whatever
    /// changes while the request is under way.
    async fn send(
        &self,
        permit: AheadPermit,
        room: &Room,
        file: EncryptedFile,
        stop: &Stop,
        places: &[usize],
    ) -> Result<(), Refused> {
        let reader = &self.reader;
        let user = reader
            .keys
            .user_id(UserKey(permit.person()))
            .ok_or(Refused::Else)?;
        // Heard from here on, so that no change falls between.
        let mut people = reader.people_changes().await;
        let mut turned = self.turned.subscribe();
        let mut watched = stop.clone();
        let gets = |now: &Now, device: &Device| {
            let Some(at) = now_ms() else { return false };
            let (send_to, device) = (super::rule(reader.send_to), their_device(device));
            let notes = &self.book().notes;
            permit.device_gets(notes, at, now.key, now.identity, send_to, device)
        };
        let mut now = self.now(&user).await;
        let mut going = reader.devices(&user).await;
        going.retain(|device| gets(&now, device));
        if going.is_empty() {
            return Err(Refused::Else);
        }
        let refused = async {
            loop {
                tokio::select! {
                    biased;
                    () = watched.ended() => return,
                    Ok(()) = turned.changed() => {}
                    Some(_changed) = people.next() => {
                        now = self.now(&user).await;
                    }
                    else => std::future::pending().await,
                }
                if !going.iter().all(|device| gets(&now, device)) {
                    return;
                }
                let devices = reader.same_devices(&user, &going).await;
                if !devices.is_some_and(|now_of| now_of.iter().all(|device| gets(&now, device))) {
                    return;
                }
            }
        };
        if stop.send_out(places).is_err() {
            return Err(Refused::Stopped);
        }
        match reader.send_key(room, file, &going, refused).await {
            Ok(0) | Err(_) if stop.asked() => Err(Refused::Stopped),
            Ok(0) | Err(_) => Err(Refused::Failed),
            Ok(_) => Ok(()),
        }
    }

    async fn now(&self, user: &UserId) -> Now {
        Now {
            key: self.identity(user).await,
            identity: self.reader.identity(user).await,
        }
    }

    /// The sessions of `room` that would go into a file now: all that may, or
    /// those of `only`.
    async fn going(&self, room: &Room, only: Option<&HashSet<String>>) -> Option<HashSet<String>> {
        let key = self.reader.keys.room(room.room_id()).0;
        let held = self.held(room).await?;
        let going = held.into_iter().filter(|(held, id)| {
            session_goes(key, held.of) && only.is_none_or(|only| only.contains(id))
        });
        Some(going.map(|(_, id)| id).collect())
    }

    /// The file that was uploaded for all of `notes` and did not reach them,
    /// if it holds what would go now.
    async fn uploaded(
        &self,
        notes: &[u64],
        room: &Room,
        only: Option<&HashSet<String>>,
    ) -> Option<Arc<Uploaded>> {
        let key = self.reader.keys.room(room.room_id()).0;
        let file = {
            let book = self.book();
            let mut files = notes.iter().map(|note| book.uploaded.get(&(*note, key)));
            let first = files.next().flatten()?;
            let same = files.all(|file| file.is_some_and(|file| Arc::ptr_eq(file, first)));
            same.then(|| Arc::clone(first))?
        };
        let going = self.going(room, only).await?;
        let holds = file.sessions.len() == going.len()
            && file.sessions.iter().all(|session| going.contains(session));
        holds.then_some(file)
    }

    /// Gives the keys of `room` to the people of `notes`, with one upload for
    /// all of them. After a joining only those go that are missing, and to one
    /// person.
    async fn give(
        &self,
        room: u64,
        notes: &[u64],
        occasion: Occasion,
        stop: &mut Stop,
        news: &mut News,
        places: &[usize],
    ) -> Given {
        let Some(known) = self.room(room) else {
            return Given::Nobody(Refused::Else);
        };
        let mut put_off = 0;
        loop {
            let Ok(_kept) = stop.keep().await else {
                return Given::Stopped;
            };
            // Read for a share the user wants: the keys stay here.
            if self.reader.more_in_backup(known.room_id()).await
                && !self.reader.read_backup(known.room_id()).await
            {
                return Given::Nobody(Refused::Failed);
            }
            let only = match (occasion, notes) {
                (Occasion::Ahead, _) => None,
                (_, [note]) => match self.missing(*note, &known).await {
                    Some(missing) if !missing.is_empty() => Some(missing),
                    _ => return Given::Nobody(Refused::Core(AheadRefusal::Done)),
                },
                _ => return Given::Nobody(Refused::Else),
            };
            let count = only.as_ref().map(|only| only.len() as u64);
            let mut going = Vec::new();
            let mut why = Refused::Else;
            for note in notes {
                match self.judge(*note, &known, occasion, count).await {
                    // Only the one asked for after the upload lets a key go.
                    Ok(_spares_the_work) => going.push(*note),
                    Err(refused) => why = refused.or(why),
                }
            }
            if going.is_empty() {
                return Given::Nobody(why);
            }
            // Before anything goes, so that the user can stop it.
            news.tell();
            let kept = self.uploaded(&going, &known, only.as_ref()).await;
            let uploaded = if let Some(uploaded) = kept {
                uploaded
            } else {
                let upload = self
                    .reader
                    .upload(room, &known, only.as_ref(), Some(once()));
                match stop.within(UPLOAD_WAITS, upload).await {
                    Ok(Ok((file, sessions))) => Arc::new(Uploaded { file, sessions }),
                    Ok(Err(why)) => match Self::not_uploaded(why, stop, &mut put_off) {
                        Some(end) => return end,
                        None => continue,
                    },
                    Err(_late) if stop.asked() => return Given::Stopped,
                    Err(_late) => return Given::Nobody(Refused::Failed),
                }
            };
            {
                let mut book = self.book();
                for note in &going {
                    let file = Arc::clone(&uploaded);
                    book.uploaded.insert((*note, room), file);
                }
            }
            let mut went = Vec::new();
            for note in going {
                // Held to the end of this person's message: after a pause the
                // room's own turn is gone (B1720).
                let Ok((_turn, _paused)) = stop.turn().await else {
                    break;
                };
                let sent = match self.judge(note, &known, occasion, count).await {
                    Ok(permit) => {
                        let file = uploaded.file.clone();
                        self.send(permit, &known, file, stop, places).await
                    }
                    Err(why) => Err(why),
                };
                match sent {
                    Ok(()) => went.push(note),
                    Err(Refused::Stopped) => break,
                    Err(refused) => why = refused.or(why),
                }
            }
            if went.is_empty() {
                return if stop.asked() {
                    Given::Stopped
                } else {
                    Given::Nobody(why)
                };
            }
            self.note_gone(room, &went, occasion, &uploaded.sessions);
            return Given::To {
                people: went.len(),
                failed: why.failed(),
            };
        }
    }

    /// Notes to whom keys went. A person has them now whichever invitation they
    /// went along with, so each of their notes hears of it.
    fn note_gone(&self, room: u64, went: &[u64], occasion: Occasion, sessions: &[String]) {
        {
            let mut book = self.book();
            for note in went {
                book.uploaded.remove(&(*note, room));
            }
        }
        if occasion == Occasion::Ahead {
            let (all, numbers): (Vec<u64>, Vec<u64>) = {
                let mut book = self.book();
                let notes = &book.notes.saved().notes;
                let people: HashSet<u64> = (notes.iter())
                    .filter(|note| went.contains(&note.key))
                    .map(|note| note.person)
                    .collect();
                let of_them = notes.iter().filter(|note| people.contains(&note.person));
                let all = of_them.map(|note| note.key).collect();
                let ids = sessions.iter();
                (all, ids.map(|id| book.sessions.number(id)).collect())
            };
            self.change(|notes, now| notes.sent_ahead(now, room, &all, &numbers));
            return;
        }
        for note in went {
            if let Some(person) = self.note(*note).map(|note| note.person) {
                self.change(|notes, now| notes.step(now, NotesInput::Shared { person, room }));
            }
        }
    }

    /// What a failed upload means: `None` to try again once the homeserver
    /// allows it.
    fn not_uploaded(why: UploadError, stop: &Stop, put_off: &mut u32) -> Option<Given> {
        if let UploadError::Sdk(why) = &why
            && let Some(ErrorKind::LimitExceeded(limit)) = why.client_api_error_kind()
        {
            let again = stop.put_off(limit.retry_after.as_ref(), *put_off);
            *put_off = put_off.saturating_add(1);
            return (!again).then_some(Given::Nobody(Refused::Failed));
        }
        Some(match ShareError::from(why) {
            ShareError::TooMuch => Given::Never,
            ShareError::Refused(why) => Given::Nobody(Refused::Core(AheadRefusal::Share(why))),
            _ => Given::Nobody(Refused::Failed),
        })
    }

    /// The sessions of `room` that did not go to the person of `note`, by ID,
    /// `None` where the keys can't be read.
    async fn missing(&self, note: u64, room: &Room) -> Option<HashSet<String>> {
        let person = self.note(note)?.person;
        let held = self.held(room).await?;
        let key = self.reader.keys.room(room.room_id()).0;
        let sessions: Vec<Held> = held.iter().map(|(held, _)| *held).collect();
        let places = self.book().notes.missing(person, key, &sessions);
        let ids = places.into_iter().filter_map(|at| held.get(at));
        Some(ids.map(|(_, id)| id.clone()).collect())
    }

    /// The notes of one person and space, each with whether they joined it.
    fn standing_notes(&self, (space, person): (u64, u64)) -> Vec<(u64, bool)> {
        let book = self.book();
        let notes = book.notes.saved().notes.iter();
        notes
            .filter(|note| note.space == space && note.person == person)
            .map(|note| (note.key, note.joined))
            .collect()
    }

    /// Notes of each of `people` who is in `room` what they have of it now.
    async fn in_room(&self, room: &Room, people: &[OwnedUserId]) {
        let mut here = Vec::new();
        for user in people {
            if self.is_in(room, user).await {
                here.push(self.reader.keys.user(user).0);
            }
        }
        if here.is_empty() {
            return;
        }
        let held = self.held(room).await;
        let held: Option<Vec<Held>> = held.map(|held| held.iter().map(|(held, _)| *held).collect());
        let key = self.reader.keys.room(room.room_id()).0;
        for person in here {
            self.change(|notes, now| notes.joined_room(now, person, key, held.as_deref()));
        }
    }
}

/// What the store has of a person now.
struct Now {
    /// Their identity key, by number.
    key: Option<u64>,
    identity: PersonIdentity,
}

/// Tells the window of a run before the first of it goes out, once.
struct News {
    events: mpsc::UnboundedSender<AccountEvent>,
    run: Option<AheadRun>,
}

impl News {
    fn tell(&mut self) {
        if let Some(run) = self.run.take() {
            let _gone = self.events.send(AccountEvent::SharingAhead(run));
        }
    }
}

/// Why keys did not go to a person.
#[derive(Clone, Copy)]
enum Refused {
    /// The core refused.
    Core(AheadRefusal),
    /// A request failed, and may do so no more later.
    Failed,
    /// The user stopped it.
    Stopped,
    /// Anything else.
    Else,
}

impl Refused {
    const fn failed(self) -> bool {
        matches!(self, Self::Failed)
    }

    /// The more telling of two reasons: a failure is tried again.
    const fn or(self, other: Self) -> Self {
        match other {
            Self::Failed => other,
            _ => self,
        }
    }

    /// The reason as a written-out word, for the log outline.
    const fn name(self) -> &'static str {
        match self {
            Self::Failed => "failed",
            Self::Stopped => "stopped",
            Self::Else => "not_now",
            Self::Core(why) => match why {
                AheadRefusal::NoNote => "no_note",
                AheadRefusal::NotTicked => "not_ticked",
                AheadRefusal::Done => "done",
                AheadRefusal::Missed => "missed",
                AheadRefusal::NotChosen => "not_chosen",
                AheadRefusal::ClockBehind => "clock_behind",
                AheadRefusal::NotInSpace => "not_in_space",
                AheadRefusal::NotOfSpace => "not_of_space",
                AheadRefusal::Banned => "banned",
                AheadRefusal::Ignored => "ignored",
                AheadRefusal::OtherIdentity => "other_identity",
                AheadRefusal::AsksFirst => "asks_first",
                AheadRefusal::Share(why) => refusal_name(why),
            },
        }
    }
}

/// What came of giving one room's keys.
enum Given {
    /// They went to so many people; `failed` says that somebody was left out
    /// over a failure.
    To { people: usize, failed: bool },
    /// They went to nobody.
    Nobody(Refused),
    /// They never can.
    Never,
    /// The user stopped it.
    Stopped,
}

impl Given {
    const fn failed(&self) -> bool {
        match self {
            Self::To { failed, .. } => *failed,
            Self::Nobody(why) => why.failed(),
            Self::Never | Self::Stopped => false,
        }
    }

    const fn step(&self) -> AheadStep {
        match self {
            Self::To { people, .. } => AheadStep::Shared(*people),
            Self::Nobody(_) => AheadStep::Later,
            Self::Never => AheadStep::Never,
            Self::Stopped => AheadStep::Stopped,
        }
    }

    /// The outcome as a written-out word, for the log outline.
    const fn name(&self) -> &'static str {
        match self {
            Self::To { .. } => "sent",
            Self::Nobody(why) => why.name(),
            Self::Never => "never",
            Self::Stopped => "stopped",
        }
    }
}

/// Who may join `room` by themselves, as the store has it.
pub(super) fn door(reader: &Reader, room: &Room) -> Door {
    let rule = room.join_rule();
    let spaces = match &rule {
        Some(RoomJoinRule::Restricted(rule) | RoomJoinRule::KnockRestricted(rule)) => rule
            .allow
            .iter()
            .filter_map(|allow| match allow {
                AllowRule::RoomMembership(of) => Some(reader.keys.room(&of.room_id).0),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    };
    let rule = rule.map(|rule| match rule {
        RoomJoinRule::Public => JoinRule::Public,
        RoomJoinRule::Knock => JoinRule::Knock,
        RoomJoinRule::Restricted(_) => JoinRule::Restricted,
        RoomJoinRule::KnockRestricted(_) => JoinRule::KnockRestricted,
        RoomJoinRule::Invite => JoinRule::Invite,
        RoomJoinRule::Private => JoinRule::Private,
        _ => JoinRule::Other,
    });
    Door { rule, spaces }
}

async fn encrypted(room: &Room) -> Option<bool> {
    use matrix_sdk::EncryptionState;
    match room.latest_encryption_state().await {
        Ok(EncryptionState::NotEncrypted) => Some(false),
        Ok(state) => state.is_encrypted().then_some(true),
        Err(_store) => None,
    }
}

impl Reader {
    /// The person's master key as the store has it, as text.
    pub(super) async fn identity_key(&self, user: &UserId) -> Option<String> {
        let identity = self.client.encryption().get_user_identity(user).await;
        let key = identity.ok()??.master_key().get_first_key()?;
        Some(key.to_base64())
    }

    /// What an invitation of `people` to `space` can share ahead. Asks the
    /// homeserver for each person's identity.
    async fn plan(&self, shared: &Shared, space: RoomKey, people: Vec<UserKey>) -> AheadPlan {
        let mut plan = AheadPlan {
            space,
            rooms: Vec::new(),
            left_out: 0,
            people: Vec::new(),
        };
        let known = self.keys.room_id(space);
        let Some(room) = known.and_then(|id| self.client.get_room(&id)) else {
            return plan;
        };
        let mut facts = Vec::new();
        for child in listed_children(&room).await {
            let Some(child) = self.client.get_room(&child) else {
                continue;
            };
            facts.push(self.room_facts(&child).await);
        }
        let list = invite_rooms(space.0, &facts);
        plan.left_out = list.left_out;
        plan.rooms = list.rooms.iter().map(|room| RoomKey(room.room)).collect();
        if plan.rooms.is_empty() {
            return plan;
        }
        for person in people {
            let identity = match self.keys.user_id(person) {
                Some(user) => self.shares_with(shared, &user).await,
                None => None,
            };
            plan.people.push((person, identity));
        }
        plan
    }

    /// The identity `user` has now, if Kyubi would share anything with it.
    async fn shares_with(&self, shared: &Shared, user: &UserId) -> Option<u64> {
        // Without an answer what the store has counts, and it is asked again
        // before anything goes.
        let _asked = self.ask_for_devices(user).await;
        if self.whose(user).await != PartyKind::Other {
            return None;
        }
        match self.identity(user).await {
            PersonIdentity::Verified | PersonIdentity::NotVerified => shared.identity(user).await,
            _ => None,
        }
    }

    async fn room_facts(&self, room: &Room) -> RoomFacts {
        let key = self.keys.room(room.room_id()).0;
        let joined = room.state() == RoomState::Joined;
        RoomFacts {
            room: key,
            membership: Some(crate::account::actor::membership(room.state())),
            encrypted: encrypted(room).await,
            visibility: visibility(&room.history_visibility_or_default()),
            door: door(self, room),
            listed: true,
            // What only the backup has is got once the user has said yes.
            shareable_key: joined
                && (self.holds_shareable(key, room.room_id()).await
                    || self.more_in_backup(room.room_id()).await),
        }
    }

    async fn holds_shareable(&self, key: u64, room: &RoomId) -> bool {
        let held = self
            .parts
            .store
            .get_inbound_group_sessions_by_room_id(room)
            .await
            .unwrap_or_default();
        held.iter()
            .any(|session| self.goes(key, session.room_id(), session.shared_history()))
    }
}

/// The rooms of notes that go together: people one command invited to one
/// space.
struct Group {
    space: u64,
    notes: Vec<u64>,
}

/// The task that keeps an account's notes of what it shared ahead.
pub(in crate::account) struct Ahead {
    shared: Arc<Shared>,
    events: mpsc::UnboundedSender<AccountEvent>,
    /// The account's store key, which seals the notes.
    key: Arc<StoreKey>,
    notes: mpsc::UnboundedReceiver<AheadNote>,
    notify: mpsc::UnboundedSender<AheadNote>,
    /// How many sessions of each upload are written down.
    written: HashMap<u64, usize>,
    /// The notes of commands whose invitations are not all out.
    open_batches: HashMap<u64, Vec<Group>>,
    /// What each room's notice was told to say.
    told: HashMap<RoomKey, Vec<LackingKeys>>,
    /// The rooms whose backup is being read.
    backups: Fetches,
    /// The rooms whose members are being read.
    members: Fetches,
    /// The rooms that were opened, and whose members could not be read yet.
    to_open: HashSet<RoomKey>,
    /// The memberships that are being asked for since nobody listened for a
    /// while, by room and person.
    asking: HashSet<(u64, u64)>,
    /// Those to which there was no answer.
    unanswered: HashSet<(u64, u64)>,
    /// The spaces and people where the last invitation a sync told of was not
    /// this account's.
    not_ours: HashSet<(u64, u64)>,
    /// The rooms of notes that were tried since something last changed, and
    /// did not go along.
    refused: HashSet<(u64, u64)>,
    /// The same for what was to go once the person joined.
    refused_after: HashSet<(u64, u64)>,
    /// When those are judged again.
    again: Option<Instant>,
    /// How often in a row each room of a note failed, and when it may be tried
    /// again.
    waits: HashMap<(u64, u64), (u32, Instant)>,
    work: JoinSet<()>,
}

/// The parts [`Ahead::new`] takes beside the reader.
pub(super) struct AheadParts {
    pub(super) events: mpsc::UnboundedSender<AccountEvent>,
    pub(super) key: Arc<StoreKey>,
    pub(super) read_only: ReadOnly,
    pub(super) turns: Turns,
}

impl Ahead {
    pub(super) fn new(
        reader: Reader,
        parts: AheadParts,
        (notify, notes): (
            mpsc::UnboundedSender<AheadNote>,
            mpsc::UnboundedReceiver<AheadNote>,
        ),
    ) -> Self {
        let book = Book {
            notes: Notes::none(),
            identities: Numbers::default(),
            sessions: Numbers::default(),
            changed: false,
            in_hand: HashSet::new(),
            here: HashMap::new(),
            uploaded: HashMap::new(),
        };
        Self {
            shared: Arc::new(Shared {
                reader,
                read_only: parts.read_only,
                turns: parts.turns,
                book: Mutex::new(book),
                turned: watch::Sender::new(()),
            }),
            events: parts.events,
            key: parts.key,
            notes,
            notify,
            written: HashMap::new(),
            open_batches: HashMap::new(),
            told: HashMap::new(),
            backups: Fetches::default(),
            members: Fetches::default(),
            to_open: HashSet::new(),
            asking: HashSet::new(),
            unanswered: HashSet::new(),
            not_ours: HashSet::new(),
            refused: HashSet::new(),
            refused_after: HashSet::new(),
            again: None,
            waits: HashMap::new(),
            work: JoinSet::new(),
        }
    }

    /// Answers [`super::HistoryCommand::AheadRooms`].
    pub(super) fn planner(&self) -> Planner {
        Planner(Arc::clone(&self.shared))
    }

    /// Runs for as long as the account does.
    pub(in crate::account) async fn run(mut self) {
        let client = self.shared.reader.client.clone();
        let mut updates = client.subscribe_to_all_room_updates();
        let mut sends = client.send_queue().subscribe();
        let mut people = self.shared.reader.people_changes().await;
        self.read().await;
        self.shared
            .change(|notes, now| notes.step(now, NotesInput::Passed));
        self.ask_what_was_missed().await;
        self.look_everywhere().await;
        let mut daily = tokio::time::interval_at(Instant::now() + DAY, DAY);
        loop {
            self.settle().await;
            let again = self.again;
            tokio::select! {
                biased;
                update = updates.recv() => match update {
                    Ok(update) => self.rooms_changed(&update).await,
                    Err(broadcast::error::RecvError::Lagged(_)) => {
                        self.ask_what_was_missed().await;
                        self.look_everywhere().await;
                    }
                    Err(broadcast::error::RecvError::Closed) => return,
                },
                Some(changed) = people.next() => self.people_changed(changed).await,
                note = self.notes.recv() => {
                    let Some(note) = note else { return };
                    self.take_note(note).await;
                }
                sent = sends.recv() => match sent {
                    Ok(sent) => self.sent(&sent).await,
                    Err(broadcast::error::RecvError::Lagged(_)) => {}
                    Err(broadcast::error::RecvError::Closed) => return,
                },
                _ = daily.tick() => {
                    self.shared.change(|notes, now| notes.step(now, NotesInput::Passed));
                    self.judge_all().await;
                }
                () = until(again) => self.judge_all().await,
            }
        }
    }

    async fn take_note(&mut self, note: AheadNote) {
        match note {
            AheadNote::Invited {
                batch,
                person,
                choice,
            } => self.invited(batch, person, &choice).await,
            AheadNote::BatchOver { batch } => {
                for group in self.open_batches.remove(&batch).unwrap_or_default() {
                    self.start_run(&group, true);
                }
            }
            AheadNote::RoomInvited { room, person } => self.room_invited(room, person).await,
            AheadNote::NotNow { room, people } => {
                for person in people {
                    let input = NotesInput::NotNow {
                        person: person.0,
                        room: room.0,
                    };
                    self.shared.change(|notes, now| notes.step(now, input));
                }
                self.look_key(room).await;
            }
            AheadNote::Shared { room, person } => {
                let input = NotesInput::Shared {
                    person: person.0,
                    room: room.0,
                };
                self.shared.change(|notes, now| notes.step(now, input));
                self.look_key(room).await;
            }
            AheadNote::Opened(room) => self.opened(room),
            AheadNote::Member {
                room,
                person,
                missed,
                said,
            } => self.member_said(&room, &person, missed, &said).await,
            AheadNote::Fetched { room, what, done } => self.fetched(&room, what, done).await,
            AheadNote::Look(room) => self.look(&room).await,
            AheadNote::RunOver { rooms } => self.run_over(&rooms),
        }
    }

    /// What failed is tried again after a while, a longer one each time.
    fn run_over(&mut self, rooms: &[((u64, u64), bool)]) {
        for (pair, failed) in rooms {
            if *failed {
                let had = self.waits.get(pair).map_or(0, |(had, _)| *had);
                let waits = FAILED_WAITS.saturating_mul(1 << had.min(8)).min(DAY);
                let again = Instant::now() + waits;
                self.waits.insert(*pair, (had.saturating_add(1), again));
                self.judge_at(again);
            } else {
                self.waits.remove(pair);
            }
        }
    }

    /// Whether a room of a note still waits after a failure.
    fn waits(&self, pair: (u64, u64)) -> bool {
        let again = self.waits.get(&pair).map(|(_, again)| *again);
        again.is_some_and(|again| Instant::now() < again)
    }

    async fn fetched(&mut self, room: &RoomId, what: Fetch, done: bool) {
        let fetches = match what {
            Fetch::Members => &mut self.members,
            Fetch::Backup => &mut self.backups,
        };
        fetches.over(room, done);
        if !done {
            self.judge_again(FAILED_WAITS);
            return;
        }
        if let Fetch::Members = what {
            let key = self.shared.reader.keys.room(room).0;
            // The store has the newer list now.
            self.shared.book().here.retain(|(of, _), _| *of != key);
        }
        self.look(room).await;
    }

    /// Judges everything again that was refused, and asks again what had no
    /// answer.
    async fn judge_all(&mut self) {
        self.again = None;
        self.refused.clear();
        self.refused_after.clear();
        let unanswered: Vec<(u64, u64)> = self.unanswered.drain().collect();
        self.ask_about(unanswered, true);
        for room in std::mem::take(&mut self.to_open) {
            self.opened(room);
        }
        self.look_everywhere().await;
        let now = Instant::now();
        let waits = self.waits.values().map(|(_, again)| *again);
        let fetches = self.members.again().chain(self.backups.again());
        let next = waits.chain(fetches).filter(|again| *again > now).min();
        if let Some(next) = next {
            self.judge_at(next);
        }
    }

    /// Something changed that may let a room go that was refused.
    fn changed(&mut self) {
        if !self.refused.is_empty() || !self.refused_after.is_empty() {
            self.judge_again(AGAIN_AFTER);
        }
    }

    /// Has what was refused judged again after `waits`, or sooner where that
    /// is planned.
    fn judge_again(&mut self, waits: Duration) {
        self.judge_at(Instant::now() + waits);
    }

    fn judge_at(&mut self, at: Instant) {
        self.again = Some(self.again.map_or(at, |planned| planned.min(at)));
    }

    /// The homeserver took an invitation to a space: it is noted before any
    /// key goes.
    async fn invited(&mut self, batch: u64, person: UserKey, choice: &AheadChoice) {
        let Some((_, identity)) = choice.people.iter().find(|(user, _)| *user == person) else {
            return;
        };
        let Some(user) = self.shared.reader.keys.user_id(person) else {
            return;
        };
        let new = Invitation {
            person: person.0,
            space: choice.space.0,
            identity: *identity,
            after_join: choice.after_join,
        };
        let rooms: Vec<ListedRoom> = choice
            .rooms
            .iter()
            .map(|(room, ticked)| ListedRoom {
                room: room.0,
                ticked: *ticked,
            })
            .collect();
        let mut already_in = Vec::new();
        for room in self.shared.reader.client.joined_rooms() {
            if self.shared.is_in(&room, &user).await {
                already_in.push(self.shared.reader.keys.room(room.room_id()).0);
            }
        }
        self.not_ours.remove(&(new.space, new.person));
        let mut noted = None;
        self.shared.change(|notes, now| {
            noted = notes.invited(now, new, &rooms, &already_in).ok();
        });
        log_events::ended!(
            noted.is_some(), info | warn,
            name: log_events::ACCOUNT_HISTORY_NOTED,
            rooms = rooms.len(),
            ok = noted.is_some()
        );
        let Some(note) = noted else {
            let _gone = self.events.send(AccountEvent::AheadNotNoted {
                space: choice.space,
            });
            return;
        };
        // They can have joined before the invitation was noted, and no sync
        // tells of it again.
        if already_in.contains(&new.space) {
            self.ask_about(vec![(new.space, new.person)], false);
        }
        let groups = self.open_batches.entry(batch).or_default();
        match groups.iter_mut().find(|group| group.space == new.space) {
            Some(group) => group.notes.push(note),
            None => groups.push(Group {
                space: new.space,
                notes: vec![note],
            }),
        }
    }

    /// An invitation to a room is out. Where it shared the history, what the
    /// account holds now went, for a person the notes name (Q1345).
    async fn room_invited(&mut self, room: RoomKey, person: UserKey) {
        let notes: Vec<u64> = {
            let book = self.shared.book();
            let notes = book.notes.saved().notes.iter();
            let of = notes.filter(|note| note.person == person.0);
            of.map(|note| note.key).collect()
        };
        if notes.is_empty() {
            return;
        }
        let known = self.shared.room(room.0);
        let (Some(known), Some(user)) = (known, self.shared.reader.keys.user_id(person)) else {
            return;
        };
        let held = self.shared.held(&known).await;
        let any = held.as_ref().is_none_or(|held| {
            let mut held = held.iter();
            held.any(|(held, _)| session_goes(room.0, held.of))
        });
        if !any || !self.shared.reader.invitation_shared(&known, &user).await {
            return;
        }
        let to_send = {
            let book = self.shared.book();
            let rooms = &book.notes.saved().rooms;
            rooms.iter().any(|noted| {
                noted.room == room.0
                    && notes.contains(&noted.note)
                    && noted.stage == RoomStage::ToSend
            })
        };
        let held = held.filter(|_| to_send);
        // Where the notes can't take the sessions in, nothing more is said of
        // this room and person.
        if let Some(held) = held {
            let went: Vec<u64> = held
                .iter()
                .filter(|(held, _)| session_goes(room.0, held.of))
                .map(|(held, _)| held.session)
                .collect();
            self.shared
                .change(|book, now| book.sent_ahead(now, room.0, &notes, &went));
        } else {
            let input = NotesInput::Shared {
                person: person.0,
                room: room.0,
            };
            self.shared.change(|notes, now| notes.step(now, input));
        }
        self.look(known.room_id()).await;
    }

    /// The user opened a room: whether the people of its notes are in it is
    /// known only with its members read.
    fn opened(&mut self, room: RoomKey) {
        let Some(known) = self.shared.room(room.0) else {
            return;
        };
        if !known.are_members_synced() && self.concerns(&known) {
            // For as long as that fails.
            self.to_open.insert(room);
            self.fetch_members(known);
        }
    }

    fn fetch_members(&mut self, room: Room) {
        if !self.members.begin(room.room_id()) {
            return;
        }
        let notify = self.notify.clone();
        self.start(async move {
            let _ended = notify.send(AheadNote::Fetched {
                done: room.sync_members().await.is_ok(),
                room: room.room_id().to_owned(),
                what: Fetch::Members,
            });
        });
    }

    /// Whether the notes speak of `room`: an invitation lists it, or it lets
    /// in the members of a space somebody was invited to.
    fn concerns(&self, room: &Room) -> bool {
        let reader = &self.shared.reader;
        let key = reader.keys.room(room.room_id()).0;
        let door = door(reader, room);
        let book = self.shared.book();
        let saved = book.notes.saved();
        saved.rooms.iter().any(|noted| noted.room == key)
            || (saved.notes.iter()).any(|note| door.spaces.contains(&note.space))
    }

    fn start(&mut self, work: impl Future<Output = ()> + Send + 'static) {
        while self.work.try_join_next().is_some() {}
        self.work.spawn(work.in_current_span());
    }

    /// Asks the homeserver for what may have happened while nobody listened:
    /// whether those who had not joined their space have, and whether the
    /// others are in the rooms of the notes.
    async fn ask_what_was_missed(&mut self) {
        let waiting: Vec<(u64, u64)> = {
            let book = self.shared.book();
            let notes = book.notes.saved().notes.iter().rev();
            let waiting = notes.filter(|note| !note.joined);
            waiting.map(|note| (note.space, note.person)).collect()
        };
        self.ask_about(waiting, true);
        let rooms = self.shared.reader.client.joined_rooms();
        self.ask_who_is_in(rooms, None).await;
    }

    /// Asks the homeserver who of the notes' people came into `rooms`, or
    /// whether `person` alone did, where the store doesn't have them in it. A
    /// joining that is noted late looks like a gap: what came after it reached
    /// them by itself.
    async fn ask_who_is_in(&mut self, rooms: Vec<Room>, person: Option<u64>) {
        for room in rooms {
            let key = self.shared.reader.keys.room(room.room_id()).0;
            let door = door(&self.shared.reader, &room);
            let people: BTreeSet<u64> = {
                let book = self.shared.book();
                let saved = book.notes.saved();
                let notes = saved.notes.iter().filter(|note| {
                    note.joined
                        && note.after_join != AfterJoin::Never
                        && person.is_none_or(|person| person == note.person)
                        && (door.spaces.contains(&note.space)
                            || (saved.rooms.iter()).any(|of| of.note == note.key && of.room == key))
                });
                let people = notes.map(|note| note.person);
                people
                    .filter(|person| {
                        let person = *person;
                        !saved.settled.contains(&Settled { person, room: key })
                    })
                    .collect()
            };
            let mut unknown = Vec::new();
            for person in people {
                let user = self.shared.reader.keys.user_id(UserKey(person));
                let Some(user) = user else { continue };
                if !self.shared.is_in(&room, &user).await {
                    unknown.push((key, person));
                }
            }
            if unknown.len() > ASKED_ALONE {
                room.mark_members_missing();
                self.fetch_members(room);
            } else {
                self.ask_about(unknown, true);
            }
        }
    }

    /// Asks the homeserver for people's membership of spaces and rooms, one
    /// after the other: a sync can hand over an older change after a newer one
    /// was made.
    fn ask_about(&mut self, mut pairs: Vec<(u64, u64)>, missed: bool) {
        if missed {
            pairs.retain(|pair| self.asking.insert(*pair));
        }
        if pairs.is_empty() {
            return;
        }
        let keys = &self.shared.reader.keys;
        let pairs: Vec<_> = pairs
            .into_iter()
            .filter_map(|(room, person)| {
                Some((keys.room_id(RoomKey(room))?, keys.user_id(UserKey(person))?))
            })
            .collect();
        let client = self.shared.reader.client.clone();
        let notify = self.notify.clone();
        self.start(async move {
            let mut silent = 0;
            for (room, person) in pairs {
                let said = if silent < UNANSWERED {
                    member_event(&client, &room, &person).await
                } else {
                    Said::Nothing
                };
                silent = match said {
                    Said::Nothing => silent + 1,
                    _ => 0,
                };
                let note = AheadNote::Member {
                    room,
                    person,
                    missed,
                    said,
                };
                if notify.send(note).is_err() {
                    return;
                }
            }
        });
    }

    /// The homeserver's word on a person of a space or a room.
    async fn member_said(&mut self, room: &RoomId, person: &UserId, missed: bool, said: &Said) {
        let own = self.shared.reader.client.user_id();
        let pair = {
            let keys = &self.shared.reader.keys;
            (keys.room(room).0, keys.user(person).0)
        };
        self.asking.remove(&pair);
        let event = match said {
            Said::Nothing => {
                self.unanswered.insert(pair);
                self.judge_again(FAILED_WAITS);
                return;
            }
            Said::Never => None,
            Said::Event(event) => event.deserialize().ok(),
        };
        let not_ours = self.not_ours.contains(&pair);
        let stands = event.and_then(|event| standing(&event, own, not_ours));
        let is_in = stands.is_some_and(|(now, _)| now == Membership::Joined);
        let of_space = {
            let mut book = self.shared.book();
            book.here.insert(pair, is_in);
            let mut notes = book.notes.saved().notes.iter();
            notes.any(|note| note.space == pair.0 && note.person == pair.1)
        };
        if !of_space {
            if is_in {
                self.look(room).await;
            }
            return;
        }
        let Some((membership, ours)) = stands else {
            return;
        };
        let (space, person) = pair;
        let input = NotesInput::SpaceChanged {
            person,
            space,
            membership,
            ours,
        };
        let before = self.shared.standing_notes(pair);
        self.shared.change(|notes, now| notes.step(now, input));
        if before == self.shared.standing_notes(pair) {
            return;
        }
        self.changed();
        if missed {
            // They may have joined rooms since then too.
            let rooms = self.shared.reader.client.joined_rooms();
            self.ask_who_is_in(rooms, Some(person)).await;
        }
        // They may have joined rooms before.
        self.look_everywhere().await;
    }

    /// A sync told of a member event of a space: whose invitation it was is
    /// in it, and not always in what the homeserver says later.
    fn heard(&mut self, pair: (u64, u64), event: &OriginalSyncRoomMemberEvent) {
        let own = self.shared.reader.client.user_id();
        match invited_by_us(event, own) {
            Some(true) => {
                self.not_ours.remove(&pair);
            }
            Some(false) => {
                self.not_ours.insert(pair);
            }
            None => {}
        }
    }

    /// Something changed in rooms and spaces.
    async fn rooms_changed(&mut self, update: &RoomUpdates) {
        let (people, spaces, listed) = {
            let book = self.shared.book();
            let saved = book.notes.saved();
            if saved.notes.is_empty() {
                return;
            }
            let mut spaces: HashMap<u64, Vec<u64>> = HashMap::new();
            for note in &saved.notes {
                spaces.entry(note.space).or_default().push(note.person);
            }
            let people: HashSet<u64> = saved.notes.iter().map(|note| note.person).collect();
            let listed: HashSet<u64> = saved.rooms.iter().map(|room| room.room).collect();
            (people, spaces, listed)
        };
        let (mut ask, mut ask_missed) = (Vec::new(), Vec::new());
        let (mut look, mut limited) = (Vec::new(), Vec::new());
        for (id, joined) in &update.joined {
            let changed = changed_state(joined);
            let key = self.shared.reader.keys.room(id).0;
            let mut named = HashSet::new();
            for person in &people {
                let user = self.shared.reader.keys.user_id(UserKey(*person));
                if user.is_some_and(|user| changed.members.contains(user.as_str())) {
                    named.insert(*person);
                    // The store is newer now.
                    self.shared.book().here.remove(&(key, *person));
                }
            }
            if let Some(invited) = spaces.get(&key) {
                for event in &changed.events {
                    let person = self.shared.reader.keys.user(&event.state_key).0;
                    if invited.contains(&person) {
                        self.heard((key, person), event);
                    }
                }
                for person in invited {
                    if named.contains(person) {
                        ask.push((key, *person));
                    } else if joined.timeline.limited {
                        ask_missed.push((key, *person));
                    }
                }
                if changed.other {
                    self.changed();
                }
                continue;
            }
            if joined.timeline.limited {
                limited.extend(self.shared.reader.client.get_room(id));
            }
            if changed.other && listed.contains(&key) {
                self.changed();
            }
            if changed.other || !named.is_empty() {
                look.push(id.clone());
            }
        }
        for id in update.left.keys() {
            look.push(id.clone());
        }
        self.ask_about(ask, false);
        self.ask_about(ask_missed, true);
        self.ask_who_is_in(limited, None).await;
        for room in look {
            self.look(&room).await;
        }
    }

    /// Something changed about people: whom the user ignores, or somebody's
    /// identity or devices, the account's own among them.
    async fn people_changed(&mut self, changed: Option<Vec<OwnedUserId>>) {
        let own = self.shared.reader.client.user_id();
        let (of_them, own_too) = {
            let keys = &self.shared.reader.keys;
            let book = self.shared.book();
            let notes = &book.notes.saved().notes;
            match changed {
                None => (notes.iter().map(|note| note.key).collect(), false),
                Some(changed) => {
                    let own_too = changed.iter().any(|user| Some(&**user) == own);
                    let changed: HashSet<u64> =
                        changed.iter().map(|user| keys.user(user).0).collect();
                    let of_them: HashSet<u64> = (notes.iter())
                        .filter(|note| own_too || changed.contains(&note.person))
                        .map(|note| note.key)
                        .collect();
                    (of_them, own_too)
                }
            }
        };
        if of_them.is_empty() {
            return;
        }
        if !own_too {
            // A new device may be what the last try lacked.
            self.waits.retain(|(note, _), _| !of_them.contains(note));
        }
        self.changed();
        self.look_everywhere().await;
    }

    /// The user wrote something in a room: what was to go with that goes now,
    /// to those who are in it.
    async fn sent(&mut self, sent: &SendQueueUpdate) {
        if !matches!(sent.update, RoomSendQueueUpdate::SentEvent { .. }) {
            return;
        }
        let shared = Arc::clone(&self.shared);
        let keys = &shared.reader.keys;
        let Some(room) = shared.reader.client.get_room(&sent.room_id) else {
            return;
        };
        let people: BTreeSet<u64> = {
            let book = shared.book();
            let notes = book.notes.saved().notes.iter();
            let chosen =
                notes.filter(|note| note.joined && note.after_join == AfterJoin::WithMyNextMessage);
            chosen.map(|note| note.person).collect()
        };
        let mut here = Vec::new();
        for person in people {
            if let Some(user) = keys.user_id(UserKey(person))
                && shared.is_in(&room, &user).await
            {
                here.push(person);
            }
        }
        let room = keys.room(&sent.room_id).0;
        self.after_joining(room, &here, Occasion::UserWrites);
    }

    /// Starts giving `room`'s missing keys to those for whom the user chose
    /// this occasion, among `people`.
    fn after_joining(&mut self, room: u64, people: &[u64], occasion: Occasion) {
        let choice = match occasion {
            Occasion::Ahead => return,
            Occasion::TheyJoined => AfterJoin::WhenTheyJoin,
            Occasion::UserWrites => AfterJoin::WithMyNextMessage,
        };
        let due: Vec<(u64, u64)> = {
            let mut book = self.shared.book();
            let saved = book.notes.saved();
            let due: Vec<(u64, u64)> = saved
                .notes
                .iter()
                .filter(|note| note.joined && note.after_join == choice)
                .filter(|note| people.contains(&note.person))
                .filter(|note| {
                    let settled = Settled {
                        person: note.person,
                        room,
                    };
                    !saved.settled.contains(&settled)
                        && (saved.rooms.iter())
                            .any(|noted| noted.note == note.key && noted.room == room)
                })
                .map(|note| (note.key, note.person))
                .collect();
            due.into_iter()
                .filter(|(note, person)| {
                    let pair = (*note, room);
                    let tried = occasion == Occasion::TheyJoined
                        && (self.refused_after.contains(&pair) || self.waits(pair));
                    !tried && book.in_hand.insert((*person, room))
                })
                .collect()
        };
        for (note, person) in due {
            // A failure is tried again with the next message, or as every
            // room that did not go.
            if occasion == Occasion::TheyJoined {
                self.refused_after.insert((note, room));
            }
            let shared = Arc::clone(&self.shared);
            let notify = self.notify.clone();
            let events = self.events.clone();
            self.start(async move {
                let (_controls, stop) = stopper();
                let mut stop = stop.at(&shared.turns);
                // The user chose it for each joining.
                let mut news = News { events, run: None };
                let given = shared
                    .give(room, &[note], occasion, &mut stop, &mut news, &[0])
                    .await;
                shared.book().in_hand.remove(&(person, room));
                let failed = given.failed();
                log_events::ended!(
                    !failed, info | warn,
                    name: log_events::ACCOUNT_HISTORY_AHEAD,
                    after = true,
                    outcome = given.name()
                );
                if let Some(id) = shared.reader.keys.room_id(RoomKey(room)) {
                    let _ended = notify.send(AheadNote::Look(id));
                }
                if occasion == Occasion::TheyJoined {
                    let rooms = vec![((note, room), failed)];
                    let _ended = notify.send(AheadNote::RunOver { rooms });
                }
            });
        }
    }

    /// Starts what is due of the invitations whose rooms are still to go,
    /// after a restart, a refusal or a failure.
    fn start_due(&mut self) {
        let waiting: HashSet<u64> = (self.open_batches.values().flatten())
            .flat_map(|group| group.notes.iter().copied())
            .collect();
        let due: Vec<Group> = {
            let book = self.shared.book();
            let saved = book.notes.saved();
            let notes = saved.notes.iter().filter(|note| {
                !waiting.contains(&note.key)
                    && saved.rooms.iter().any(|room| {
                        let pair = (note.key, room.room);
                        room.note == note.key
                            && room.stage == RoomStage::ToSend
                            && !self.refused.contains(&pair)
                            && !self.waits(pair)
                            && !book.in_hand.contains(&(note.person, room.room))
                    })
            });
            // Each by itself: which were invited together is not written
            // down, and two invitations never share a file (D1104).
            notes
                .map(|note| Group {
                    space: note.space,
                    notes: vec![note.key],
                })
                .collect()
        };
        for group in due {
            self.start_run(&group, false);
        }
    }

    /// Shares the rooms of `group` one after the other. What is new is told
    /// to the window at once, anything else before the first file goes.
    fn start_run(&mut self, group: &Group, new: bool) {
        let mut rooms: Vec<(u64, Vec<u64>)> = Vec::new();
        {
            let mut book = self.shared.book();
            let saved = book.notes.saved();
            let people: HashMap<u64, u64> = (saved.notes.iter())
                .map(|note| (note.key, note.person))
                .collect();
            let due: Vec<RoomNote> = (saved.rooms.iter())
                .filter(|room| group.notes.contains(&room.note) && room.stage == RoomStage::ToSend)
                .copied()
                .collect();
            for room in due {
                let pair = (room.note, room.room);
                let Some(person) = people.get(&room.note) else {
                    continue;
                };
                if self.refused.contains(&pair)
                    || self.waits(pair)
                    || !book.in_hand.insert((*person, room.room))
                {
                    continue;
                }
                match rooms.iter_mut().find(|(of, _)| *of == room.room) {
                    Some((_, notes)) => notes.push(room.note),
                    None => rooms.push((room.room, vec![room.note])),
                }
            }
        }
        if rooms.is_empty() {
            return;
        }
        // Until something changes: a run that goes through takes them out by
        // what the notes say then.
        let people = (group.notes.iter())
            .filter_map(|note| Some((*note, self.shared.note(*note)?.person)))
            .collect();
        for (room, notes) in &rooms {
            self.refused.extend(notes.iter().map(|note| (*note, *room)));
        }
        let run = Run {
            shared: Arc::clone(&self.shared),
            events: self.events.clone(),
            notify: self.notify.clone(),
            space: RoomKey(group.space),
            people,
            rooms,
        };
        self.start(run.run(new));
    }

    async fn look_key(&mut self, room: RoomKey) {
        if let Some(id) = self.shared.reader.keys.room_id(room) {
            self.look(&id).await;
        }
    }

    /// Looks at every room the notes speak of.
    async fn look_everywhere(&mut self) {
        if self.shared.book().notes.saved().notes.is_empty() && self.told.is_empty() {
            return;
        }
        let client = &self.shared.reader.client;
        let mut rooms: BTreeSet<OwnedRoomId> = (client.joined_rooms().iter())
            .filter(|room| self.concerns(room))
            .map(|room| room.room_id().to_owned())
            .collect();
        let keys = &self.shared.reader.keys;
        rooms.extend(self.told.keys().filter_map(|room| keys.room_id(*room)));
        for room in rooms {
            self.look(&room).await;
        }
    }

    /// Looks at one room: who of the people the notes name is in it, what of
    /// its keys they were not given, what goes to them by itself, and what the
    /// notice says.
    async fn look(&mut self, id: &RoomId) {
        let room = self.shared.reader.keys.room(id);
        let lacking = self.lacking(id).await;
        let before = self.told.get(&room);
        if before.map_or(lacking.is_empty(), |before| *before == lacking) {
            return;
        }
        if lacking.is_empty() {
            self.told.remove(&room);
        } else {
            self.told.insert(room, lacking.clone());
        }
        let people = lacking;
        let _gone = self.events.send(AccountEvent::LackingKeys { room, people });
    }

    async fn lacking(&mut self, id: &RoomId) -> Vec<LackingKeys> {
        let shared = Arc::clone(&self.shared);
        let reader = &shared.reader;
        let Some(room) = reader.client.get_room(id) else {
            return Vec::new();
        };
        if room.state() != RoomState::Joined || !self.concerns(&room) {
            return Vec::new();
        }
        let key = reader.keys.room(id).0;
        let people: BTreeSet<u64> = {
            let book = shared.book();
            let notes = book.notes.saved().notes.iter();
            notes
                .filter(|note| note.joined)
                .map(|note| note.person)
                .collect()
        };
        let mut here = Vec::new();
        for person in people {
            if let Some(user) = reader.keys.user_id(UserKey(person))
                && shared.is_in(&room, &user).await
            {
                here.push((person, user));
            }
        }
        if here.is_empty() {
            return Vec::new();
        }
        let Some(held) = shared.held(&room).await else {
            self.fetch_backup(&room);
            return Vec::new();
        };
        let held: Vec<Held> = held.into_iter().map(|(held, _)| held).collect();
        let persons: Vec<u64> = here.iter().map(|(person, _)| *person).collect();
        for person in &persons {
            shared.change(|notes, now| notes.joined_room(now, *person, key, Some(&held)));
        }
        self.after_joining(key, &persons, Occasion::TheyJoined);
        let mut now_of = Vec::new();
        for (person, user) in &here {
            now_of.extend(self.person_now(*person, user).await);
        }
        let now = RoomNow {
            room: key,
            membership: Some(crate::account::actor::membership(room.state())),
            encrypted: encrypted(&room).await,
            visibility: visibility(&room.history_visibility_or_default()),
            door: door(reader, &room),
        };
        let shown = match now_ms() {
            Some(at) => shared.book().notes.shown(at, &now, &now_of, &held),
            None => Vec::new(),
        };
        let mut lacking = Vec::with_capacity(shown.len());
        for one in shown {
            let Some((_, user)) = here.iter().find(|(person, _)| *person == one.person) else {
                continue;
            };
            let member = room.get_member_no_sync(user).await.ok().flatten();
            lacking.push(LackingKeys {
                user: UserKey(one.person),
                name: member.and_then(|member| member.display_name().map(ToOwned::to_owned)),
                user_id: user.to_string(),
                space: RoomKey(one.space),
                sessions: one.sessions,
                last_ms: one.last_ms,
            });
        }
        lacking
    }

    /// What is known of a person in a room now, for each of their notes.
    async fn person_now(&self, person: u64, user: &UserId) -> Vec<PersonNow> {
        let shared = &self.shared;
        let reader = &shared.reader;
        let notes: Vec<Noted> = {
            let book = shared.book();
            let notes = book.notes.saved().notes.iter();
            notes
                .filter(|note| note.person == person)
                .copied()
                .collect()
        };
        let whose = reader.whose(user).await;
        let ignored = reader.client.is_user_ignored(user).await;
        let key = shared.identity(user).await;
        let identity = reader.identity(user).await;
        let mut now = Vec::with_capacity(notes.len());
        for note in notes {
            let space = shared.room(note.space);
            let in_space = match &space {
                // The note knows from the homeserver that they joined; the
                // store learns it with a sync.
                Some(space) => {
                    let member = space.get_member_no_sync(user).await.ok().flatten();
                    let stored = member.and_then(|member| membership(member.membership()));
                    match stored {
                        Some(Membership::Left | Membership::Banned) => stored,
                        _ if note.joined => Some(Membership::Joined),
                        _ => stored,
                    }
                }
                None => None,
            };
            now.push(PersonNow {
                note: note.key,
                whose,
                ignored,
                own_in_space: space.map(|space| crate::account::actor::membership(space.state())),
                in_space,
                in_room: Some(Membership::Joined),
                key,
                identity,
            });
        }
        now
    }

    /// Gets the keys of a room out of the account's backup: what is missing is
    /// not known without them.
    fn fetch_backup(&mut self, room: &Room) {
        let id = room.room_id().to_owned();
        if !self.backups.begin(&id) {
            return;
        }
        let shared = Arc::clone(&self.shared);
        let notify = self.notify.clone();
        self.start(async move {
            let _ended = notify.send(AheadNote::Fetched {
                done: shared.reader.read_backup(&id).await,
                room: id,
                what: Fetch::Backup,
            });
        });
    }

    /// Writes the notes down where they changed, and starts what is due.
    async fn settle(&mut self) {
        self.start_due();
        let changed = std::mem::take(&mut self.shared.book().changed);
        if !changed {
            return;
        }
        {
            let mut book = self.shared.book();
            let Book {
                notes, uploaded, ..
            } = &mut *book;
            uploaded.retain(|pair, _| {
                let mut rooms = notes.saved().rooms.iter();
                rooms.any(|of| (of.note, of.room) == *pair && of.stage != RoomStage::NotTicked)
            });
        }
        if !self.write().await {
            self.shared.book().changed = true;
        }
    }
}

/// Lists what an invitation can share, beside the task.
#[derive(Clone)]
pub(super) struct Planner(Arc<Shared>);

impl Planner {
    pub(super) async fn plan(self, spaces: Vec<RoomKey>, people: Vec<UserKey>) -> Vec<AheadPlan> {
        let mut plans = Vec::with_capacity(spaces.len());
        for space in spaces {
            let reader = &self.0.reader;
            plans.push(reader.plan(&self.0, space, people.clone()).await);
        }
        plans
    }
}

async fn until(at: Option<Instant>) {
    match at {
        Some(at) => tokio::time::sleep_until(at).await,
        None => std::future::pending().await,
    }
}

/// One pass over the rooms of people who were invited together.
struct Run {
    shared: Arc<Shared>,
    events: mpsc::UnboundedSender<AccountEvent>,
    notify: mpsc::UnboundedSender<AheadNote>,
    space: RoomKey,
    /// The notes, each with its person.
    people: Vec<(u64, u64)>,
    /// Each room with the notes it goes along with.
    rooms: Vec<(u64, Vec<u64>)>,
}

impl Run {
    async fn run(self, new: bool) {
        let (controls, stop) = stopper();
        let mut stop = stop.at(&self.shared.turns);
        let (tell, steps) = mpsc::unbounded_channel();
        let run = AheadRun {
            space: self.space,
            people: self.people.len(),
            rooms: self.rooms.iter().map(|(room, _)| RoomKey(*room)).collect(),
            stopper: controls,
            steps,
        };
        let mut news = News {
            events: self.events.clone(),
            run: Some(run),
        };
        if new {
            news.tell();
        }
        let mut over = Vec::new();
        for (at, (room, notes)) in self.rooms.iter().enumerate() {
            let given = if stop.asked() {
                Given::Stopped
            } else {
                (self.shared)
                    .give(*room, notes, Occasion::Ahead, &mut stop, &mut news, &[at])
                    .await
            };
            if matches!(given, Given::Never) {
                for note in notes {
                    let input = NotesInput::CannotGo {
                        note: *note,
                        room: *room,
                    };
                    self.shared.change(|notes, now| notes.step(now, input));
                }
            }
            let people: Vec<u64> = (self.people.iter())
                .filter(|(note, _)| notes.contains(note))
                .map(|(_, person)| *person)
                .collect();
            {
                let mut book = self.shared.book();
                for person in &people {
                    book.in_hand.remove(&(*person, *room));
                }
                let saved = book.notes.saved();
                for note in notes {
                    // Of several, those to whom it went are done.
                    let left = saved.rooms.iter().any(|of| {
                        of.note == *note && of.room == *room && of.stage == RoomStage::ToSend
                    });
                    over.push(((*note, *room), given.failed() && left));
                }
            }
            let step = given.step();
            log_events::ended!(
                !given.failed() && step != AheadStep::Never, info | warn,
                name: log_events::ACCOUNT_HISTORY_AHEAD,
                after = false,
                outcome = given.name()
            );
            let _gone = tell.send((at, step));
            // Those who are in the room already lack nothing now.
            if let Some(known) = self.shared.room(*room) {
                let keys = &self.shared.reader.keys;
                let people = people.iter();
                let people: Vec<OwnedUserId> = people
                    .filter_map(|person| keys.user_id(UserKey(*person)))
                    .collect();
                self.shared.in_room(&known, &people).await;
                let _ended = (self.notify).send(AheadNote::Look(known.room_id().to_owned()));
            }
        }
        // Not where the window closed while it was paused: that goes on at the
        // next start.
        if stop.cancelled() {
            for (note, _) in &self.people {
                let input = NotesInput::Stopped { note: *note };
                self.shared.change(|notes, now| notes.step(now, input));
            }
        }
        let _ended = self.notify.send(AheadNote::RunOver { rooms: over });
    }
}

/// The member event of `person` in `room` as the homeserver has it now.
async fn member_event(client: &Client, room: &RoomId, person: &UserId) -> Said {
    let mut request = get_state_event_for_key::v3::Request::new(
        room.to_owned(),
        StateEventType::RoomMember,
        person.to_string(),
    );
    request.format = get_state_event_for_key::v3::StateEventFormat::Event;
    match unless_missing(client.send(request).await) {
        Ok(Some(answer)) => Said::Event(Box::new(Raw::from_json(answer.event_or_content))),
        Ok(None) => Said::Never,
        Err(Unread) => Said::Nothing,
    }
}

/// Whether the invitation that a member event is, or that a joining answered,
/// is this account's. `None` where the event is or answers none, or doesn't
/// say whose it was.
fn invited_by_us(event: &OriginalSyncRoomMemberEvent, own: Option<&UserId>) -> Option<bool> {
    match membership(&event.content.membership)? {
        Membership::Invited => Some(Some(&*event.sender) == own),
        Membership::Joined => match membership(&event.prev_content()?.membership)? {
            Membership::Invited => Some(Some(event.prev_sender()?) == own),
            Membership::Joined => None,
            // Nobody's was answered.
            _ => Some(false),
        },
        _ => None,
    }
}

/// What a member event of a space says of the person, and whether the
/// invitation that stands, or that a joining answered, is this account's.
/// Where the event of a joining does not tell, that is so unless the last
/// invitation a sync told of was somebody else's, `not_ours`: a note stands
/// only as long as nobody else's was seen (the callers of component 189).
fn standing(
    event: &OriginalSyncRoomMemberEvent,
    own: Option<&UserId>,
    not_ours: bool,
) -> Option<(Membership, bool)> {
    let now = membership(&event.content.membership)?;
    let ours = match now {
        Membership::Invited | Membership::Joined => invited_by_us(event, own).unwrap_or(!not_ours),
        _ => false,
    };
    Some((now, ours))
}

/// The state that changed in a room, as an update tells it.
#[derive(Default)]
struct ChangedState {
    /// The people whose member event is new.
    members: HashSet<String>,
    /// Those of these events that can be read, the older first.
    events: Vec<OriginalSyncRoomMemberEvent>,
    /// Whether anything else changed.
    other: bool,
}

impl ChangedState {
    fn add<T>(&mut self, event: &Raw<T>) {
        let Some(key) = event.get_field::<String>("state_key").ok().flatten() else {
            return;
        };
        let kind = event.get_field::<String>("type").ok().flatten();
        if kind.as_deref() != Some("m.room.member") {
            self.other = true;
            return;
        }
        self.members.insert(key);
        let read = event.deserialize_as_unchecked::<OriginalSyncRoomMemberEvent>();
        self.events.extend(read.ok());
    }
}

fn changed_state(update: &JoinedRoomUpdate) -> ChangedState {
    let mut changed = ChangedState::default();
    if let StateUpdate::Before(state) = &update.state {
        for event in state {
            changed.add(event);
        }
    }
    for event in &update.timeline.events {
        changed.add(event.raw());
    }
    if let StateUpdate::After(state) = &update.state {
        for event in state {
            changed.add(event);
        }
    }
    changed
}

/// The notes as they are written down.
#[derive(Serialize, Deserialize)]
struct Written {
    next: u64,
    notes: Vec<WrittenNote>,
    rooms: Vec<WrittenRoom>,
    settled: Vec<(OwnedUserId, OwnedRoomId)>,
    /// The uploads whose sessions lie beside the notes, those that are not
    /// used any more among them.
    uploads: Vec<u64>,
}

#[derive(Serialize, Deserialize)]
struct WrittenNote {
    key: u64,
    person: OwnedUserId,
    space: OwnedRoomId,
    identity: String,
    after_join: WrittenChoice,
    invited_ms: u64,
    joined: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum WrittenChoice {
    WhenTheyJoin,
    WithMyNextMessage,
    Ask,
    Never,
}

#[derive(Serialize, Deserialize)]
struct WrittenRoom {
    note: u64,
    room: OwnedRoomId,
    stage: WrittenStage,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum WrittenStage {
    NotTicked,
    ToSend,
    Sent { upload: Option<u64>, at_ms: u64 },
    Missed,
}

/// The sessions of one upload, in a value of their own: they never change,
/// and there can be many.
#[derive(Serialize, Deserialize)]
struct WrittenUpload {
    upload: u64,
    sessions: Vec<String>,
}

fn upload_key(upload: u64) -> Vec<u8> {
    format!("rooms.history_ahead.upload.{upload}").into_bytes()
}

impl Ahead {
    async fn value<T: serde::de::DeserializeOwned>(&self, key: &[u8]) -> Option<T> {
        let store = self.shared.reader.client.state_store();
        let sealed = store.get_custom_value(key).await.ok()??;
        let json = open(self.key.as_bytes(), Purpose::HistoryAhead, &sealed).ok()?;
        serde_json::from_slice(&json).ok()
    }

    async fn put<T: Serialize>(&self, key: &[u8], value: &T) -> bool {
        let sealed = serde_json::to_vec(value)
            .ok()
            .and_then(|json| seal(self.key.as_bytes(), Purpose::HistoryAhead, &json).ok());
        let Some(sealed) = sealed else { return false };
        let store = self.shared.reader.client.state_store();
        store.set_custom_value(key, sealed).await.is_ok()
    }

    /// Reads the notes the last run wrote. Without them nothing more goes and
    /// nothing is asked.
    async fn read(&mut self) {
        let Some(written) = self.value::<Written>(NOTES_KEY).await else {
            return;
        };
        let mut uploads = Vec::new();
        for upload in &written.uploads {
            let kept: Option<WrittenUpload> = self.value(&upload_key(*upload)).await;
            uploads.extend(kept.filter(|kept| kept.upload == *upload));
        }
        let keys = self.shared.reader.keys.clone();
        let mut book = self.shared.book();
        let used: HashSet<u64> = written
            .rooms
            .iter()
            .filter_map(|room| match room.stage {
                WrittenStage::Sent { upload, .. } => upload,
                _ => None,
            })
            .collect();
        for upload in &uploads {
            self.written.insert(upload.upload, upload.sessions.len());
        }
        let mut went = Vec::new();
        for kept in uploads.iter().filter(|kept| used.contains(&kept.upload)) {
            for session in &kept.sessions {
                went.push(Went {
                    upload: kept.upload,
                    session: book.sessions.number(session),
                });
            }
        }
        let notes = written
            .notes
            .iter()
            .map(|note| Noted {
                key: note.key,
                person: keys.user(&note.person).0,
                space: keys.room(&note.space).0,
                identity: book.identities.number(&note.identity),
                after_join: match note.after_join {
                    WrittenChoice::WhenTheyJoin => AfterJoin::WhenTheyJoin,
                    WrittenChoice::WithMyNextMessage => AfterJoin::WithMyNextMessage,
                    WrittenChoice::Ask => AfterJoin::Ask,
                    WrittenChoice::Never => AfterJoin::Never,
                },
                invited_ms: note.invited_ms,
                joined: note.joined,
            })
            .collect();
        let rooms = written
            .rooms
            .iter()
            .map(|room| RoomNote {
                note: room.note,
                room: keys.room(&room.room).0,
                stage: match room.stage {
                    WrittenStage::NotTicked => RoomStage::NotTicked,
                    WrittenStage::ToSend => RoomStage::ToSend,
                    WrittenStage::Missed => RoomStage::Missed,
                    // Sessions that can't be read are as if there had been no
                    // place for them: nothing is said to be missing.
                    WrittenStage::Sent { upload, at_ms } => RoomStage::Sent {
                        upload: upload.filter(|upload| self.written.contains_key(upload)),
                        at_ms,
                    },
                },
            })
            .collect();
        let settled = written
            .settled
            .iter()
            .map(|(person, room)| Settled {
                person: keys.user(person).0,
                room: keys.room(room).0,
            })
            .collect();
        let saved = SavedNotes {
            next: written.next,
            notes,
            rooms,
            settled,
            went,
        };
        if let Some(notes) = Notes::restored(saved) {
            book.notes = notes;
        }
    }

    /// The notes as they are written down, and the sessions of the uploads
    /// that are not yet.
    fn as_written(&self) -> (Written, Vec<WrittenUpload>) {
        let keys = &self.shared.reader.keys;
        let book = self.shared.book();
        let saved = book.notes.saved();
        let mut uploads: Vec<WrittenUpload> = Vec::new();
        let mut counts: HashMap<u64, usize> = HashMap::new();
        for went in &saved.went {
            *counts.entry(went.upload).or_default() += 1;
        }
        for went in &saved.went {
            if self.written.get(&went.upload) == counts.get(&went.upload) {
                continue;
            }
            let session = book.sessions.text(went.session);
            let session = session.map_or_default(ToString::to_string);
            match uploads.last_mut() {
                Some(last) if last.upload == went.upload => last.sessions.push(session),
                _ => uploads.push(WrittenUpload {
                    upload: went.upload,
                    sessions: vec![session],
                }),
            }
        }
        let notes = saved.notes.iter().filter_map(|note| {
            Some(WrittenNote {
                key: note.key,
                person: keys.user_id(UserKey(note.person))?,
                space: keys.room_id(RoomKey(note.space))?,
                identity: book.identities.text(note.identity)?.to_string(),
                after_join: match note.after_join {
                    AfterJoin::WhenTheyJoin => WrittenChoice::WhenTheyJoin,
                    AfterJoin::WithMyNextMessage => WrittenChoice::WithMyNextMessage,
                    AfterJoin::Ask => WrittenChoice::Ask,
                    AfterJoin::Never => WrittenChoice::Never,
                },
                invited_ms: note.invited_ms,
                joined: note.joined,
            })
        });
        let rooms = saved.rooms.iter().filter_map(|room| {
            Some(WrittenRoom {
                note: room.note,
                room: keys.room_id(RoomKey(room.room))?,
                stage: match room.stage {
                    RoomStage::NotTicked => WrittenStage::NotTicked,
                    RoomStage::ToSend => WrittenStage::ToSend,
                    RoomStage::Missed => WrittenStage::Missed,
                    RoomStage::Sent { upload, at_ms } => WrittenStage::Sent { upload, at_ms },
                },
            })
        });
        let settled = saved.settled.iter().filter_map(|settled| {
            Some((
                keys.user_id(UserKey(settled.person))?,
                keys.room_id(RoomKey(settled.room))?,
            ))
        });
        let mut kept: BTreeSet<u64> = self.written.keys().copied().collect();
        kept.extend(counts.keys());
        let written = Written {
            next: saved.next,
            notes: notes.collect(),
            rooms: rooms.collect(),
            settled: settled.collect(),
            uploads: kept.into_iter().collect(),
        };
        (written, uploads)
    }

    /// Writes the sessions first and the notes that name them after, so that
    /// a stop between the two leaves nothing that is wrong.
    async fn write(&mut self) -> bool {
        let (written, uploads) = self.as_written();
        for upload in uploads {
            if !self.put(&upload_key(upload.upload), &upload).await {
                return false;
            }
            self.written.insert(upload.upload, upload.sessions.len());
        }
        if !self.put(NOTES_KEY, &written).await {
            return false;
        }
        let used: HashSet<u64> = {
            let book = self.shared.book();
            let went = book.notes.saved().went.iter();
            went.map(|went| went.upload).collect()
        };
        let gone: Vec<u64> = (self.written.keys())
            .filter(|upload| !used.contains(upload))
            .copied()
            .collect();
        for upload in gone {
            let store = self.shared.reader.client.state_store();
            if store.remove_custom_value(&upload_key(upload)).await.is_ok() {
                self.written.remove(&upload);
            }
        }
        true
    }
}

/// A channel for the answer to [`super::HistoryCommand::AheadRooms`].
pub fn plan_reply() -> (
    oneshot::Sender<Vec<AheadPlan>>,
    oneshot::Receiver<Vec<AheadPlan>>,
) {
    oneshot::channel()
}

#[cfg(test)]
#[path = "../history_ahead_tests.rs"]
mod tests;
