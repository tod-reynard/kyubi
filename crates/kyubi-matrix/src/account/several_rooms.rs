// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What several rooms and spaces are set to, for everyone in them, and the
//! changes of them that the user agreed to as one list
//! ([D1020, D1021](../../../../docs/architecture.md#decision-records)).
//!
//! What a change of several rooms does with one of them is the core's
//! (`kyubi_core::several_rooms`, component 175); whether this account may
//! make an edit, and what the user is warned of, is `moderation`'s there, as
//! for one room (`super::room_admin`). This module reads the rooms, asks
//! both, and sends what they let through.
//!
//! A room is read the same way for the page and again right before each
//! request ([`RoomRead`]): the first time from the account's store, which the
//! sync keeps up to date, the second time from the homeserver. A request
//! takes the core's `EditWrite` or `LevelsWrite`, for which the room must
//! still be as the list showed it and the edit be allowed now. The requests
//! are those of the view for one room (inventory row 56), one at a time.
//!
//! The core knows topics, permissions and sets of rooms by number. The page
//! and the requests share one table of them ([`Names`]), so that a number
//! means the same from the list to the last request.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use kyubi_core::membership::JoinRule as Joins;
use kyubi_core::moderation::{
    Edit, EditRefusal, EditStep, History, LevelRefusal, RoomNow, Warning, edit_step,
};
use kyubi_core::several_rooms::{
    Clear, EditWrite, Field, Held, LevelsWrite, Line, Next, RoomChanges, RoomFacts, Setting,
    Stop as Halted, Value, edit_write, levels_write,
};
use matrix_sdk::ruma::events::{AnySyncStateEvent, StateEventType};
use matrix_sdk::ruma::room::{AllowRule, JoinRule};
use matrix_sdk::ruma::{OwnedRoomId, RoomId};
use matrix_sdk::{Client, EncryptionState, Room, RoomState};
use serde_json::{Map, Value as Json};
use tokio::sync::mpsc;

use super::actor::{Busy, BusyGuard};
use super::encrypted_state::{known_on, room_topic};
use super::moderation::{
    Failure, ROOM_CHANGE, Sent, Standing, Stop, Tries, failure, newest, room_of, state, stopper,
    write_state,
};
use super::read_only::ReadOnly;
use super::room_admin::{
    ENCRYPT_WAITS, EditAnswer, EditKind, LevelChange, LevelName, Permissions, Question,
    default_known, held_history, held_rule, history, history_word, joins, joins_of, levels_judged,
    list, listed, named_rooms, spaces_of, write_join, write_level,
};
use super::rows::{Keys, RoomKey};
use super::state_writes::{Seals, encrypts_state};
use super::steer::Turns;
use super::topic;
use crate::log_events;

/// The number of a room without a topic.
const NO_TOPIC: u64 = 0;

/// The numbers the core knows topics, permissions and sets of rooms by. A
/// page makes one table and hands it on with what it asks for; it lasts as
/// long as the page does.
#[derive(Clone, Default)]
pub struct Names(Arc<Mutex<Table>>);

#[derive(Default)]
struct Table {
    /// The topics, each by its place after [`NO_TOPIC`].
    topics: Vec<String>,
    /// The same the other way round: a page may be about hundreds of rooms.
    topic_places: HashMap<String, u64>,
    levels: Vec<LevelName>,
    /// The sets of rooms, each in the order of the keys and without repeats.
    sets: Vec<Vec<RoomKey>>,
}

impl std::fmt::Debug for Names {
    /// Nothing of it: topics are text that people wrote.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Names").finish_non_exhaustive()
    }
}

fn number(place: usize) -> u64 {
    u64::try_from(place).unwrap_or(u64::MAX)
}

/// The number of `item` in a list whose places are the numbers.
fn numbered<T: PartialEq>(items: &mut Vec<T>, item: T) -> u64 {
    let place = items.iter().position(|known| *known == item);
    number(place.unwrap_or_else(|| {
        items.push(item);
        items.len() - 1
    }))
}

fn at<T: Clone>(items: &[T], number: u64) -> Option<T> {
    items.get(usize::try_from(number).ok()?).cloned()
}

impl Names {
    fn table(&self) -> MutexGuard<'_, Table> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The number of a topic; one of blanks alone is none.
    #[must_use]
    pub fn topic_number(&self, topic: &str) -> u64 {
        let topic = topic.trim();
        if topic.is_empty() {
            return NO_TOPIC;
        }
        let mut table = self.table();
        if let Some(known) = table.topic_places.get(topic) {
            return *known;
        }
        table.topics.push(topic.to_owned());
        let place = number(table.topics.len());
        table.topic_places.insert(topic.to_owned(), place);
        place
    }

    /// The topic of a number, empty for none.
    #[must_use]
    pub fn topic(&self, number: u64) -> String {
        let place = number.checked_sub(1);
        place
            .and_then(|place| at(&self.table().topics, place))
            .unwrap_or_default()
    }

    /// What the core calls a permission.
    #[must_use]
    pub fn level_setting(&self, name: &LevelName) -> Setting {
        if *name == LevelName::UsersDefault {
            return Setting::DefaultLevel;
        }
        Setting::Level(numbered(&mut self.table().levels, name.clone()))
    }

    /// The permission a setting is, if it is one.
    #[must_use]
    pub fn level(&self, setting: Setting) -> Option<LevelName> {
        match setting {
            Setting::DefaultLevel => Some(LevelName::UsersDefault),
            Setting::Level(number) => at(&self.table().levels, number),
            _ => None,
        }
    }

    /// The number of a set of rooms; `None` for the empty one.
    fn set_number(&self, rooms: impl IntoIterator<Item = RoomKey>) -> Option<u64> {
        let rooms: BTreeSet<u64> = rooms.into_iter().map(|room| room.0).collect();
        let rooms: Vec<RoomKey> = rooms.into_iter().map(RoomKey).collect();
        (!rooms.is_empty()).then(|| numbered(&mut self.table().sets, rooms))
    }

    /// The rooms of a set.
    #[must_use]
    pub fn rooms(&self, set: u64) -> Vec<RoomKey> {
        at(&self.table().sets, set).unwrap_or_default()
    }
}

/// One room as it was read, for the page or right before a request. What
/// could not be read is `None`.
#[derive(Clone)]
pub struct RoomRead {
    /// The room.
    pub room: RoomKey,
    /// Whether it is a space.
    pub space: bool,
    /// Whether the account is in it.
    pub joined: bool,
    /// The rooms whose members could be let in, by [`RoomFacts::let_in`].
    pub let_in: Option<u64>,
    /// The number of its topic.
    pub topic: Option<u64>,
    /// Whether its messages are encrypted.
    pub encrypted: Option<bool>,
    /// Whether its topic is encrypted too, as far as was asked.
    pub sealed: bool,
    /// Who can join.
    pub join: Option<Joins>,
    /// Who can read earlier messages.
    pub history: Option<History>,
    /// Whether it is in the homeserver's public list.
    pub listed: Option<bool>,
    /// The join rules its version has.
    pub joins: Vec<Joins>,
    /// Its permissions.
    pub permissions: Option<Arc<Permissions>>,
}

impl std::fmt::Debug for RoomRead {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RoomRead")
            .field("space", &self.space)
            .field("joined", &self.joined)
            .finish_non_exhaustive()
    }
}

/// Which rooms a rule lets the members of in: those it names, or without
/// such a rule the joined spaces the room is in. A rule that names none
/// lets nobody in, and so has none.
async fn lets_in(
    client: &Client,
    keys: &Keys,
    names: &Names,
    room: &Room,
    rule: Option<&JoinRule>,
) -> Option<u64> {
    let rooms: Vec<RoomKey> = match rule {
        Some(JoinRule::Restricted(_) | JoinRule::KnockRestricted(_)) => named_rooms(rule)
            .into_iter()
            .map(|id| keys.room(id))
            .collect(),
        _ => spaces_of(client, room)
            .await
            .iter()
            .map(|space| keys.room(space.room_id()))
            .collect(),
    };
    names.set_number(rooms)
}

/// The core's join rule of ruma's; `None` for none, and for one that lets in
/// by something kyubi does not know, whom nobody could be told of.
fn known_joins(rule: Option<&JoinRule>) -> Option<Joins> {
    if let Some(JoinRule::Restricted(named) | JoinRule::KnockRestricted(named)) = rule
        && !named
            .allow
            .iter()
            .all(|allow| matches!(allow, AllowRule::RoomMembership(_)))
    {
        return None;
    }
    rule.map(|rule| joins(Some(rule)))
}

impl RoomRead {
    /// A room of which nothing is known.
    #[must_use]
    pub const fn unknown(room: RoomKey) -> Self {
        Self {
            room,
            space: false,
            joined: false,
            let_in: None,
            topic: None,
            encrypted: None,
            sealed: false,
            join: None,
            history: None,
            listed: None,
            joins: Vec::new(),
            permissions: None,
        }
    }

    /// From the account's store, for the page. Whether the room is in the
    /// public list is not there, and whether it is encrypted may not be.
    async fn held(client: &Client, keys: &Keys, names: &Names, key: RoomKey) -> Self {
        let Ok(room) = room_of(client, keys, key) else {
            return Self::unknown(key);
        };
        if room.state() != RoomState::Joined {
            // What was held of it is of the time it was joined.
            return Self {
                space: room.is_space(),
                ..Self::unknown(key)
            };
        }
        let rule = room.join_rule();
        Self {
            room: key,
            space: room.is_space(),
            joined: true,
            let_in: lets_in(client, keys, names, &room, rule.as_ref()).await,
            topic: Some(names.topic_number(&room_topic(keys, &room).unwrap_or_default())),
            encrypted: match room.encryption_state() {
                EncryptionState::Unknown => None,
                known => Some(known.is_encrypted()),
            },
            sealed: known_on(keys, &room),
            join: known_joins(rule.as_ref()),
            history: Some(history(&room.history_visibility_or_default())),
            listed: None,
            joins: joins_of(&room),
            permissions: Standing::held(&room)
                .await
                .ok()
                .map(|standing| Arc::new(Permissions::from(&standing))),
        }
    }

    /// What the core is told of the room, with these permissions. This one
    /// way of reading serves the page and the check before each request.
    #[must_use]
    pub fn facts(&self, names: &Names, permissions: &[LevelName]) -> RoomFacts {
        let is = |value: Option<Value>| value.map_or(Held::Unread, Held::Is);
        let mut fields = vec![
            Field {
                setting: Setting::Topic,
                held: is(self.topic.map(Value::Other)),
            },
            Field {
                setting: Setting::Encryption,
                held: is(self.encrypted.map(Value::On)),
            },
            Field {
                setting: Setting::Join,
                held: is(self.join.map(Value::Join)),
            },
            Field {
                setting: Setting::History,
                held: is(self.history.map(Value::History)),
            },
            Field {
                setting: Setting::Listed,
                held: is(self.listed.map(Value::On)),
            },
        ];
        let levels = self.permissions.as_ref().map(|held| &held.levels);
        for name in permissions {
            let held = match (levels, name) {
                (None, _) => Held::Unread,
                (Some(levels), LevelName::Event(kind))
                    if kind == "m.space.child" && !self.space
                        // Which default it has nobody could say.
                        || !levels.events.contains_key(kind) && !default_known(kind) =>
                {
                    Held::Without
                }
                (Some(levels), name) => Held::Is(Value::Level(levels.of(name))),
            };
            fields.push(Field {
                setting: names.level_setting(name),
                held,
            });
        }
        RoomFacts {
            room: self.room.0,
            space: self.space,
            let_in: self.let_in,
            fields,
        }
    }

    /// Asks moderation about one of the room's settings. What was not read
    /// stands as something nothing can be the same as; the core has refused
    /// such a change by then.
    fn judged(&self, kind: EditKind, edit: Edit, agreed: Option<Warning>) -> Option<EditStep> {
        let held = self.permissions.as_ref()?;
        let now = RoomNow {
            encrypted: self.encrypted.unwrap_or(false),
            join: self.join.unwrap_or(Joins::Other),
            history: self.history.unwrap_or(History::Other),
            listed: self.listed.unwrap_or(false),
        };
        let needed = held.levels.needed(kind, self.sealed);
        Some(edit_step(self.room.0, edit, held.own, needed, now, agreed))
    }

    /// Why this account may make no edit of `kind` here, if so: for drawing
    /// which lines can be used.
    ///
    /// # Errors
    ///
    /// The reason.
    pub fn may(&self, kind: EditKind) -> Result<(), Forbidden> {
        // The core asks the same of whoever makes an edit, whatever the edit
        // is. A name is never refused for being the same.
        match self.judged(kind, Edit::Name, None) {
            _ if !self.joined => Err(Forbidden::NotInRoom),
            None => Err(Forbidden::Unread),
            Some(EditStep::Refuse(refusal)) => Err(refusal.into()),
            Some(_) => Ok(()),
        }
    }

    /// Why this account may not set `setting` to `new` here, if so. A
    /// warning is no reason, and neither is that the room has it already.
    ///
    /// # Errors
    ///
    /// The reason.
    pub fn allows(&self, names: &Names, setting: Setting, new: Value) -> Result<(), Forbidden> {
        if !self.joined {
            return Err(Forbidden::NotInRoom);
        }
        let Some(held) = &self.permissions else {
            return Err(Forbidden::Unread);
        };
        if let Some(change) = level_change(names, setting, new) {
            let changes = [change];
            return match levels_judged(self.room, held, &changes, None).permit(self.room) {
                // The same level is no reason: the list says that apart.
                Ok(_) | Err(EditAnswer::Refused(EditRefusal::Unchanged)) => Ok(()),
                Err(EditAnswer::Refused(refusal)) => Err(refusal.into()),
                Err(EditAnswer::LevelRefused(_, refusal)) => Err(Forbidden::Entry(refusal)),
                Err(_question) => Ok(()),
            };
        }
        let Some((edit, kind)) = edit_of(setting, new) else {
            return Err(Forbidden::Unread);
        };
        if let Edit::Join(rule) = edit
            && !self.joins.contains(&rule)
        {
            return Err(Forbidden::NoSuchRule);
        }
        match self.judged(kind, edit, None) {
            Some(EditStep::Refuse(EditRefusal::Unchanged)) => Ok(()),
            Some(EditStep::Refuse(refusal)) => Err(refusal.into()),
            _ => Ok(()),
        }
    }

    /// What the user is to be warned of before all of `changes` are made
    /// here. The permissions among them are judged together, as they go out:
    /// two can open to everyone what neither opens alone.
    #[must_use]
    pub fn warnings(&self, names: &Names, changes: &[(Setting, Value)]) -> Warnings {
        let mut warnings = Warnings::default();
        let mut levels = Vec::new();
        for (setting, new) in changes {
            if let Some(change) = level_change(names, *setting, *new) {
                levels.push(change);
                continue;
            }
            if let Some((edit, kind)) = edit_of(*setting, *new)
                && let Some(EditStep::Ask(warning)) = self.judged(kind, edit, None)
            {
                warnings.settings.push((*setting, warning));
            }
        }
        if let Some(held) = self.permissions.as_ref().filter(|_| !levels.is_empty()) {
            let judged = levels_judged(self.room, held, &levels, None);
            if let Err(EditAnswer::Asks(question)) = judged.permit(self.room) {
                warnings.levels = Some(question);
            }
        }
        warnings
    }
}

/// What moderation calls the change of `setting` to `new`.
fn edit_of(setting: Setting, new: Value) -> Option<(Edit, EditKind)> {
    let line = Line {
        room: 0,
        setting,
        old: new,
        new,
        let_in: None,
    };
    Some((line.edit()?, kind_of(setting)?))
}

/// Why this account may not make a change in a room.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Forbidden {
    /// It is not in it.
    NotInRoom,
    /// What it may do there could not be read.
    Unread,
    /// It takes this level.
    Level(i64),
    /// The entry is above its own power, or would be.
    Entry(LevelRefusal),
    /// The room's version has no such join rule.
    NoSuchRule,
}

impl From<EditRefusal> for Forbidden {
    fn from(refusal: EditRefusal) -> Self {
        match refusal {
            EditRefusal::Level(level) => Self::Level(level),
            // The list has no change to what a room has already.
            EditRefusal::NotInRoom | EditRefusal::Unchanged => Self::NotInRoom,
        }
    }
}

/// What the list of changes warns of in one room, and with that what the
/// user agrees to.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Warnings {
    /// The core's warnings of settings.
    pub settings: Vec<(Setting, Warning)>,
    /// What the permissions do, all changes of them together
    /// ([`Question::Levels`]).
    pub levels: Option<Question>,
}

impl Warnings {
    /// Whether there is nothing to warn of.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.settings.is_empty() && self.levels.is_none()
    }
}

/// The change of a permission that `setting` and `new` are.
fn level_change(names: &Names, setting: Setting, new: Value) -> Option<LevelChange> {
    let Value::Level(level) = new else {
        return None;
    };
    Some(LevelChange {
        name: names.level(setting)?,
        level: Some(level),
    })
}

/// What an edit of `setting` is called in the log and beside its answer.
#[must_use]
pub const fn kind_of(setting: Setting) -> Option<EditKind> {
    Some(match setting {
        Setting::Topic => EditKind::Topic,
        Setting::Encryption => EditKind::Encrypt,
        Setting::Join => EditKind::Join,
        Setting::History => EditKind::History,
        Setting::Listed => EditKind::Listed,
        Setting::DefaultLevel | Setting::Level(_) => EditKind::Levels,
        Setting::Own(_) => return None,
    })
}

/// Rooms as they were read for a page.
#[derive(Debug)]
pub struct SeveralRead {
    /// Each of these replaces what was read of the room before.
    pub rooms: Vec<RoomRead>,
    /// Whether the homeserver is still asked for what the store has not.
    pub asking: bool,
}

/// What has a room of a page read again.
pub(super) enum Again {
    /// Something of it changed, by the sync.
    Changed(RoomKey),
    /// The homeserver is to be asked again too: whether a room is in the
    /// public list comes with no event.
    Asked(RoomKey),
}

/// How long changes are collected before the rooms are read again.
const SETTLE: Duration = Duration::from_millis(200);

/// How many rooms the homeserver is asked about between two answers to the
/// page.
const AT_ONCE: usize = 20;

/// What a page follows its rooms with.
pub(super) struct Page {
    pub(super) client: Client,
    pub(super) keys: Keys,
    pub(super) names: Names,
    pub(super) rooms: Vec<RoomKey>,
    pub(super) busy: Busy,
    pub(super) turns: Turns,
    pub(super) answers: mpsc::UnboundedSender<SeveralRead>,
}

/// What the homeserver said of a room that the store does not hold.
#[derive(Clone, Copy, Default)]
struct Told {
    listed: Option<bool>,
    encrypted: Option<bool>,
}

impl Page {
    /// Reads the rooms and goes on doing so whenever one of them changes,
    /// until the page lets go of its end. `first` is held until the first
    /// answer.
    pub(super) async fn follow(
        self,
        first: BusyGuard,
        again: mpsc::UnboundedSender<Again>,
        mut wanted: mpsc::UnboundedReceiver<Again>,
    ) {
        let ids: HashSet<OwnedRoomId> = self
            .rooms
            .iter()
            .filter_map(|room| self.keys.room_id(*room))
            .collect();
        let (ids, keys) = (Arc::new(ids), self.keys.clone());
        let own = self.client.user_id().map(ToOwned::to_owned);
        let handler = self
            .client
            .add_event_handler(move |event: AnySyncStateEvent, room: Room| {
                let (ids, keys, again) = (Arc::clone(&ids), keys.clone(), again.clone());
                let own = own.clone();
                async move {
                    let kind = event.event_type();
                    // People come and go all the time, and of those here only
                    // the account itself counts.
                    let own = own.is_some_and(|own| own.as_str() == event.state_key());
                    let here = kind != StateEventType::RoomMember || own;
                    // Another space for a room, which need not be on the page.
                    let child = (kind == StateEventType::SpaceChild)
                        .then(|| RoomId::parse(event.state_key()).ok());
                    let here = here.then(|| room.room_id().to_owned());
                    for room in here.into_iter().chain(child.flatten()) {
                        if ids.contains(&room) {
                            let _gone = again.send(Again::Changed(keys.room(&room)));
                        }
                    }
                }
            });
        let _dropped = self.client.event_handler_drop_guard(handler);
        let mut told = HashMap::new();
        let all: BTreeSet<u64> = self.rooms.iter().map(|room| room.0).collect();
        if !self.read(&all, &all, &mut told).await {
            return;
        }
        drop(first);
        loop {
            let next = tokio::select! {
                next = wanted.recv() => next,
                () = self.answers.closed() => return,
            };
            let Some(next) = next else {
                return;
            };
            let _busy = self.busy.raise();
            tokio::time::sleep(SETTLE).await;
            let (mut read, mut ask) = (BTreeSet::new(), BTreeSet::new());
            let mut note = |again| match again {
                Again::Changed(room) => read.insert(room.0),
                Again::Asked(room) => ask.insert(room.0) | read.insert(room.0),
            };
            note(next);
            while let Ok(more) = wanted.try_recv() {
                note(more);
            }
            read.retain(|room| all.contains(room));
            ask.retain(|room| all.contains(room));
            if !read.is_empty() && !self.read(&read, &ask, &mut told).await {
                return;
            }
        }
    }

    /// Reads the rooms `read` from the store and tells the page of them, and
    /// then asks the homeserver about `ask`. Whether anybody still listens.
    async fn read(
        &self,
        read: &BTreeSet<u64>,
        ask: &BTreeSet<u64>,
        told: &mut HashMap<u64, Told>,
    ) -> bool {
        let asked = |room: &&RoomKey| ask.contains(&room.0);
        let mut rooms = Vec::new();
        for room in self.rooms.iter().filter(|room| read.contains(&room.0)) {
            let told = told.get(&room.0).copied().unwrap_or_default();
            rooms.push(self.of_store(*room, told).await);
        }
        let (count, unread) = (rooms.len(), rooms.iter().filter(|r| !r.joined).count());
        log_events::ended!(
            unread == 0, debug | warn,
            name: log_events::ACCOUNT_SEVERAL_ROOMS_READ,
            rooms = count,
            unread = unread
        );
        let asking = !ask.is_empty();
        if self.answers.send(SeveralRead { rooms, asking }).is_err() {
            return false;
        }
        let (_never, stop) = stopper();
        let mut stop = stop.at(&self.turns);
        let mut left = ask.len();
        let mut rooms = Vec::new();
        for room in self.rooms.iter().filter(asked) {
            let said = tokio::select! {
                said = self.of_homeserver(*room, &mut stop) => said,
                () = self.answers.closed() => return false,
            };
            told.insert(room.0, said);
            rooms.push(self.of_store(*room, said).await);
            left -= 1;
            if (left == 0 || rooms.len() == AT_ONCE)
                && self
                    .answers
                    .send(SeveralRead {
                        rooms: std::mem::take(&mut rooms),
                        asking: left > 0,
                    })
                    .is_err()
            {
                return false;
            }
        }
        true
    }

    async fn of_store(&self, room: RoomKey, told: Told) -> RoomRead {
        let mut read = RoomRead::held(&self.client, &self.keys, &self.names, room).await;
        read.listed = told.listed.filter(|_| read.joined);
        read.encrypted = read
            .encrypted
            .or_else(|| told.encrypted.filter(|_| read.joined));
        read
    }

    async fn of_homeserver(&self, key: RoomKey, stop: &mut Stop) -> Told {
        let room = match room_of(&self.client, &self.keys, key) {
            Ok(room) if room.state() == RoomState::Joined => room,
            _ => return Told::default(),
        };
        let encrypted = if room.encryption_state().is_unknown() && !room.is_space() {
            let kind = StateEventType::RoomEncryption;
            let content = state(&self.client, &room, kind, "", stop).await;
            content.ok().map(|content| content.is_some())
        } else {
            None
        };
        Told {
            listed: listed(&self.client, &room, stop).await.ok(),
            encrypted,
        }
    }
}

/// What was agreed to for one room.
pub struct RoomRun {
    /// The changes.
    pub changes: RoomChanges,
    /// What the list warned of there.
    pub warnings: Warnings,
}

impl std::fmt::Debug for RoomRun {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RoomRun")
            .field("changes", &self.changes.lines().len())
            .finish_non_exhaustive()
    }
}

/// What came of one line of the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LineAnswer {
    /// The room was left alone: something agreed to there is not as it was
    /// shown.
    Left(LeftWhy),
    /// What the edit came to.
    Edit(EditAnswer),
}

/// Why a room was left alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LeftWhy {
    /// It has neither the value that was shown nor the new one.
    Another,
    /// What it has now could not be read.
    Unread,
    /// The members of other spaces than were shown would be let in.
    Spaces,
}

impl From<Halted> for LeftWhy {
    fn from(why: Halted) -> Self {
        match why {
            Halted::Another => Self::Another,
            Halted::Unread => Self::Unread,
            Halted::Spaces => Self::Spaces,
        }
    }
}

impl LineAnswer {
    /// The answer as a written-out word, for the log outline.
    #[must_use]
    pub const fn name(&self) -> &'static str {
        match self {
            Self::Left(LeftWhy::Another) => "changed_since",
            Self::Left(LeftWhy::Unread) => "unreadable",
            Self::Left(LeftWhy::Spaces) => "other_spaces",
            Self::Edit(answer) => answer.name(),
        }
    }
}

/// A run of agreed changes.
pub(super) struct Run {
    pub(super) client: Client,
    pub(super) keys: Keys,
    pub(super) read_only: ReadOnly,
    pub(super) names: Names,
    pub(super) stop: Stop,
    pub(super) answers: mpsc::UnboundedSender<(usize, LineAnswer)>,
}

/// A room as the homeserver holds it right now.
struct Fresh {
    read: RoomRead,
    /// The contents of the events that a change is written on top of.
    contents: HashMap<EditKind, Map<String, Json>>,
}

/// How often a room's changes and permits may fail to fit before the room is
/// left alone: they always do unless this module is wrong.
const MISFITS: usize = 1;

/// What came of the next request in a room: what is left to do there, and
/// whether the request had its answer.
enum After {
    Over(RoomChanges),
    Again(RoomChanges),
}

/// Makes the changes of [`RoomRun`]s, one request after another, and answers
/// each line once, by its place among all the lines in their order.
///
/// Before each request the room is read again, and whatever is left to do
/// there has to be as the list showed it; else nothing more goes to it.
pub async fn run_several(
    client: &Client,
    keys: &Keys,
    read_only: &ReadOnly,
    names: &Names,
    rooms: Vec<RoomRun>,
    stop: Stop,
    answers: mpsc::UnboundedSender<(usize, LineAnswer)>,
) {
    let run = Run {
        client: client.clone(),
        keys: keys.clone(),
        read_only: read_only.clone(),
        names: names.clone(),
        stop,
        answers,
    };
    let mut first = 0;
    for room in rooms {
        let count = room.changes.lines().len();
        run.room(room, first).await;
        first += count;
    }
}

/// The lines of one room and where the first stands among all.
struct Places {
    first: usize,
    settings: Vec<Setting>,
}

impl Places {
    fn of(&self, lines: &[Line]) -> Vec<usize> {
        lines
            .iter()
            .filter_map(|line| self.settings.iter().position(|s| *s == line.setting))
            .map(|place| self.first + place)
            .collect()
    }
}

impl Run {
    async fn room(&self, room: RoomRun, first: usize) {
        let RoomRun { changes, warnings } = room;
        let places = Places {
            first,
            settings: changes.lines().iter().map(|line| line.setting).collect(),
        };
        let mut tries = Tries::new(&self.stop, Vec::new());
        let mut misfits = 0;
        let mut left = changes;
        loop {
            match self
                .step(left, &warnings, &places, &mut tries, &mut misfits)
                .await
            {
                Some(After::Over(changes)) => {
                    left = changes;
                    tries = Tries::new(&self.stop, Vec::new());
                }
                Some(After::Again(changes)) => left = changes,
                None => return,
            }
        }
    }

    /// Tells what became of `lines`.
    fn tell(&self, places: &Places, lines: &[Line], answer: &LineAnswer) {
        for (line, place) in lines.iter().zip(places.of(lines)) {
            let broke = match answer {
                LineAnswer::Left(why) => *why == LeftWhy::Unread,
                LineAnswer::Edit(answer) => answer.broke(),
            };
            log_events::ended!(
                !broke, info | warn,
                name: log_events::ACCOUNT_ROOM_EDITED,
                edit = kind_of(line.setting).map_or("own", EditKind::name),
                outcome = answer.name()
            );
            let _gone = self.answers.send((place, answer.clone()));
        }
    }

    /// The next request in a room, from reading it to the answer. `None`
    /// once every line of it was told of.
    async fn step(
        &self,
        changes: RoomChanges,
        warnings: &Warnings,
        places: &Places,
        tries: &mut Tries,
        misfits: &mut usize,
    ) -> Option<After> {
        let key = RoomKey(changes.room());
        // What is read and what is written go in one turn, so that no other
        // change of this account's comes between them.
        let ready = async {
            if self.stop.asked() {
                return Err(EditAnswer::Failed(Failure::Stopped));
            }
            let kept = tries.stop.keep().await.map_err(EditAnswer::Failed)?;
            self.read_only
                .check_room(ROOM_CHANGE, key)
                .await
                .map_err(|why| EditAnswer::Failed(why.into()))?;
            let room = room_of(&self.client, &self.keys, key).map_err(EditAnswer::Failed)?;
            if room.state() != RoomState::Joined {
                return Err(EditAnswer::Refused(EditRefusal::NotInRoom));
            }
            let fresh = self
                .fresh(&room, key, changes.lines(), &mut tries.stop)
                .await
                .map_err(EditAnswer::Failed)?;
            Ok((kept, room, fresh))
        };
        let (_kept, room, fresh) = match ready.await {
            Ok(ready) => ready,
            Err(answer) => {
                self.tell(places, changes.lines(), &LineAnswer::Edit(answer));
                return None;
            }
        };
        let permissions: Vec<LevelName> = changes
            .lines()
            .iter()
            .filter_map(|line| self.names.level(line.setting))
            .chain([LevelName::UsersDefault])
            .collect();
        let facts = fresh.read.facts(&self.names, &permissions);
        let checked = changes.check(&facts);
        self.tell(places, &checked.done, &LineAnswer::Edit(EditAnswer::Done));
        let clear = match checked.next {
            Next::Over => return None,
            Next::Stop(halt) => {
                self.tell(places, &halt.left, &LineAnswer::Left(halt.why.into()));
                return None;
            }
            Next::Go(clear) => clear,
        };
        let lines = clear.lines().to_vec();
        tries.places = places.of(&lines);
        let write = match self.permitted(clear, &fresh, warnings) {
            Permitted::Write(write) => write,
            Permitted::Not(clear, answer) => {
                self.tell(places, &lines, &LineAnswer::Edit(answer));
                return Some(After::Over(clear.over()));
            }
            Permitted::Misfit(changes) => {
                log_events::ended!(
                    false, info | warn,
                    name: log_events::ACCOUNT_ROOM_EDITED,
                    edit = lines
                        .first()
                        .and_then(|line| kind_of(line.setting))
                        .map_or("own", EditKind::name),
                    outcome = "misfit"
                );
                *misfits += 1;
                if *misfits <= MISFITS {
                    return Some(After::Again(changes));
                }
                let answer = LineAnswer::Edit(EditAnswer::Failed(Failure::Refused));
                self.tell(places, changes.lines(), &answer);
                return None;
            }
        };
        let sent = match &write {
            Write::Edit(write) => self.send_edit(&room, &fresh, write, tries).await,
            Write::Levels(write) => self.send_levels(&room, &fresh, write, tries).await,
        };
        let answer = match sent {
            Ok(Sent::Paused) => {
                return Some(After::Again(match write {
                    Write::Edit(write) => write.again(),
                    Write::Levels(write) => write.again(),
                }));
            }
            Ok(Sent::Got(())) => EditAnswer::Done,
            Err(answer) => answer,
        };
        self.tell(places, &lines, &LineAnswer::Edit(answer));
        Some(After::Over(match write {
            Write::Edit(write) => write.over(),
            Write::Levels(write) => write.over(),
        }))
    }

    /// Reads from the homeserver what `lines` are about and what this
    /// account may do. Only a cancel ends it: what could not be read is not
    /// known, and the core leaves the room alone then.
    async fn fresh(
        &self,
        room: &Room,
        key: RoomKey,
        lines: &[Line],
        stop: &mut Stop,
    ) -> Result<Fresh, Failure> {
        let unstopped = |failure| match failure {
            Failure::Stopped => Err(Failure::Stopped),
            _ => Ok(()),
        };
        let mut read = RoomRead {
            space: room.is_space(),
            joined: true,
            joins: joins_of(room),
            ..RoomRead::unknown(key)
        };
        match Standing::fresh(&self.client, room, stop).await {
            Ok(standing) => read.permissions = Some(Arc::new(Permissions::from(&standing))),
            Err(failure) => unstopped(failure)?,
        }
        let kinds: BTreeMap<&str, EditKind> = lines
            .iter()
            .filter_map(|line| kind_of(line.setting))
            .map(|kind| (kind.name(), kind))
            .collect();
        let mut contents = HashMap::new();
        for kind in kinds.into_values() {
            if kind == EditKind::Levels {
                continue;
            }
            if kind == EditKind::Listed {
                match listed(&self.client, room, stop).await {
                    Ok(listed) => read.listed = Some(listed),
                    Err(failure) => unstopped(failure)?,
                }
                continue;
            }
            if kind == EditKind::Topic {
                match encrypts_state(&self.keys, room, stop).await {
                    Ok(sealed) => read.sealed = sealed,
                    Err(failure) => {
                        unstopped(failure)?;
                        continue;
                    }
                }
            }
            let sealed = read.sealed && kind == EditKind::Topic;
            let held = match newest(room, sealed, kind.event_type(), "", stop).await {
                Ok(held) => held,
                Err(failure) => {
                    unstopped(failure)?;
                    continue;
                }
            };
            match kind {
                EditKind::Topic => {
                    let topic = held.as_ref().and_then(|content| content.get("topic"));
                    let topic = topic.and_then(Json::as_str).unwrap_or_default();
                    read.topic = Some(self.names.topic_number(topic));
                }
                EditKind::Encrypt => read.encrypted = Some(held.is_some()),
                EditKind::Join => {
                    let rule = held_rule(held.as_ref());
                    read.join = known_joins(rule.as_ref());
                    read.let_in =
                        lets_in(&self.client, &self.keys, &self.names, room, rule.as_ref()).await;
                }
                EditKind::History => read.history = Some(held_history(held.as_ref())),
                EditKind::Name
                | EditKind::Picture
                | EditKind::EncryptState
                | EditKind::Listed
                | EditKind::Levels
                | EditKind::Addresses
                | EditKind::Servers
                | EditKind::Upgrade => {}
            }
            contents.insert(kind, held.unwrap_or_default());
        }
        Ok(Fresh { read, contents })
    }

    /// Asks moderation about the next request, from the same reading, and
    /// joins its permit with the core's word that the room is as shown.
    fn permitted(&self, clear: Clear, fresh: &Fresh, warnings: &Warnings) -> Permitted {
        let read = &fresh.read;
        let lines = clear.lines();
        let levels: Vec<LevelChange> = lines
            .iter()
            .filter_map(|line| level_change(&self.names, line.setting, line.new))
            .collect();
        if !levels.is_empty() {
            let Some(held) = &read.permissions else {
                return Permitted::Not(clear, EditAnswer::Failed(Failure::Unreadable));
            };
            let agreed = warnings.levels.as_ref();
            return match levels_judged(read.room, held, &levels, agreed).permit(read.room) {
                Ok(permit) => match levels_write(clear, permit) {
                    Ok(write) => Permitted::Write(Write::Levels(write)),
                    Err(left) => Permitted::Misfit(left),
                },
                Err(answer) => Permitted::Not(clear, answer),
            };
        }
        let line = lines.first().copied();
        let asked = line.and_then(|line| Some((line, edit_of(line.setting, line.new)?)));
        let Some((line, (edit, kind))) = asked else {
            return Permitted::Misfit(clear.again());
        };
        let agreed = warnings
            .settings
            .iter()
            .find(|(setting, _)| *setting == line.setting)
            .map(|(_, warning)| *warning);
        match read.judged(kind, edit, agreed) {
            Some(EditStep::Do(permit)) => match edit_write(clear, permit) {
                Ok(write) => Permitted::Write(Write::Edit(write)),
                Err(left) => Permitted::Misfit(left),
            },
            Some(EditStep::Refuse(refusal)) => Permitted::Not(clear, EditAnswer::Refused(refusal)),
            Some(EditStep::Ask(warning)) => {
                Permitted::Not(clear, EditAnswer::Asks(Question::Setting(warning)))
            }
            None => Permitted::Not(clear, EditAnswer::Failed(Failure::Unreadable)),
        }
    }

    /// Makes the change of one setting, over the event as it was just read
    /// (inventory row 56).
    async fn send_edit(
        &self,
        room: &Room,
        fresh: &Fresh,
        write: &EditWrite,
        tries: &mut Tries,
    ) -> Result<Sent<()>, EditAnswer> {
        let line = write.line();
        let edit = write.permit().edit();
        let content = |kind| fresh.contents.get(&kind).cloned().unwrap_or_default();
        let (kind, content) = match edit {
            // The SDK's own, which also has the next message wait until the
            // account knows that the room is encrypted.
            Edit::Encrypt => {
                let sent = tries
                    .sdk(ENCRYPT_WAITS, Box::pin(room.enable_encryption()))
                    .await
                    .map_err(EditAnswer::Failed)?;
                return match sent {
                    Sent::Got(Ok(())) => Ok(Sent::Got(())),
                    Sent::Got(Err(error)) => Err(EditAnswer::Failed(failure(&error))),
                    Sent::Paused => Ok(Sent::Paused),
                };
            }
            Edit::Listed(listed) => {
                return list(&self.client, room, listed, tries)
                    .await
                    .map_err(EditAnswer::Failed);
            }
            Edit::Topic => {
                let mut content = content(EditKind::Topic);
                let Value::Other(topic) = line.new else {
                    return Err(EditAnswer::Failed(Failure::Refused));
                };
                topic::write(&mut content, &self.names.topic(topic))?;
                (EditKind::Topic, content)
            }
            Edit::Join(rule) => {
                let mut content = content(EditKind::Join);
                let rooms: Vec<OwnedRoomId> = line
                    .let_in
                    .map_or_else(Vec::new, |set| self.names.rooms(set))
                    .into_iter()
                    .filter_map(|room| self.keys.room_id(room))
                    .collect();
                write_join(&mut content, rule, &rooms)?;
                (EditKind::Join, content)
            }
            Edit::History(history) => {
                let mut content = content(EditKind::History);
                let word = history_word(history).ok_or(EditAnswer::Failed(Failure::Refused))?;
                content.insert("history_visibility".to_owned(), word.into());
                (EditKind::History, content)
            }
            Edit::Name | Edit::Picture | Edit::Addresses => {
                return Err(EditAnswer::Failed(Failure::Refused));
            }
        };
        // As on the page of one room: a topic leaves encrypted where the
        // room's state is, and is held back then like a message (D1097).
        let seals = (kind == EditKind::Topic).then_some(Seals {
            on: fresh.read.sealed,
            gate: &self.read_only,
        });
        write_state(room, kind.event_type(), &content, seals, tries)
            .await
            .map_err(EditAnswer::Failed)
    }

    /// Writes these permissions and no other, over the event as it was just
    /// read.
    async fn send_levels(
        &self,
        room: &Room,
        fresh: &Fresh,
        write: &LevelsWrite,
        tries: &mut Tries,
    ) -> Result<Sent<()>, EditAnswer> {
        let Some(held) = &fresh.read.permissions else {
            return Err(EditAnswer::Failed(Failure::Unreadable));
        };
        let mut content = held.content.clone();
        for line in write.lines() {
            match level_change(&self.names, line.setting, line.new) {
                Some(change) => write_level(&mut content, &change.name, change.level),
                None => return Err(EditAnswer::Failed(Failure::Refused)),
            }
        }
        let kind = StateEventType::RoomPowerLevels;
        write_state(room, kind, &content, None, tries)
            .await
            .map_err(EditAnswer::Failed)
    }
}

/// A request that may go: the core's token for it.
enum Write {
    Edit(EditWrite),
    Levels(LevelsWrite),
}

/// What moderation made of the next request.
enum Permitted {
    Write(Write),
    /// It may not go, and the lines are told why.
    Not(Clear, EditAnswer),
    /// The permit is not for this change.
    Misfit(RoomChanges),
}
