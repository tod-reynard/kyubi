// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Room-scope settings lookups through the account actor
//! ([D54](../../../docs/architecture.md#decision-records)).
//!
//! A setting whose max scope is `room` (a module's `labs.<id>` flag,
//! `messages.timeline.unsupported_events`) resolves for a room only with the room's
//! ID, its condition facts and the account's space graph. `kyubi-ui`
//! holds rooms as `RoomKey`s, so the actor reads those inputs here, sends
//! them as a [`RoomLookup`] to whoever serves [`RoomSettingsLookups`] (the
//! `kyubi` binary, on the GPUI main thread, against the one settings store),
//! and reports the answer to the UI as [`AccountEvent::RoomSettings`] by
//! `RoomKey`. The settings store and the core's resolver decide (the space
//! chain is `kyubi_core::settings::space_chain`); this file only converts
//! what the SDK holds into the core's plain facts (D15, D18).
//!
//! The room ID reaches the lookup's server and no further: the answer
//! carries the keys and their values only.
//!
//! The account's own values for a room are sealed in its `rooms.enc`
//! ([D146](../../../docs/architecture.md#decision-records)), whose key only
//! the actor holds. It gives the store the text when it starts, before any
//! lookup, and changes it by asking the store for the new text, sealing that
//! and giving it back (`SealedRooms`).
//!
//! [`AccountEvent::RoomSettings`]: super::actor::AccountEvent::RoomSettings

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use kyubi_core::send::PrivacyRead;
use kyubi_core::settings::{
    Facts, JoinRule, Membership, ParentEvent, RoomFacts, SpaceGraph, System,
};
use matrix_sdk::deserialized_responses::SyncOrStrippedState;
use matrix_sdk::ruma::events::room::join_rules::JoinRule as SdkJoinRule;
use matrix_sdk::ruma::events::room::member::MembershipState;
use matrix_sdk::ruma::events::room::power_levels::RoomPowerLevels;
use matrix_sdk::ruma::events::space::child::SpaceChildEventContent;
use matrix_sdk::ruma::events::space::parent::SpaceParentEventContent;
use matrix_sdk::ruma::events::{StateEventType, SyncStateEvent};
use matrix_sdk::ruma::{OwnedRoomId, OwnedUserId, RoomId, UserId};
use matrix_sdk::{Client, Room, RoomState};
use serde_json::Value;
use tokio::sync::{mpsc, oneshot};
use zeroize::Zeroizing;

use super::rows::RoomKey;
use crate::fault;
use crate::log_events;
use crate::storage::account_settings::Locked;
use crate::storage::rooms::RoomsRead;
use crate::storage::{self, AcctId, StoreKey};

/// What a room-scope lookup is for: the panel's own kind, which the
/// `[thread]` condition reads
/// ([configuration.md](../../../docs/configuration.md#the-initial-set)).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LookupFor {
    /// The room: its main timeline, or anything that is not a thread's.
    Room,
    /// A thread of the room.
    Thread,
}

impl LookupFor {
    /// The lookup for the thread `thread` of a room, or for the room
    /// itself for none.
    #[must_use]
    pub const fn of<T>(thread: Option<&T>) -> Self {
        match thread {
            Some(_) => Self::Thread,
            None => Self::Room,
        }
    }
}

/// One room-scope lookup: the room's inputs, the keys wanted and where the
/// values go. It carries a room ID, so it has no `Debug` that prints one,
/// and it is never logged.
pub struct RoomLookup {
    /// The account's `acct-id`, as the settings store names accounts.
    pub account: String,
    /// The room; `None` asks for the account's values outside any room,
    /// and the facts and the graph then say nothing.
    pub room_id: Option<OwnedRoomId>,
    /// Whether the room is asked about as a space: its own `spaces` table
    /// then applies, which a room's lookup never reads for the room itself.
    pub as_space: bool,
    /// Its condition facts.
    pub facts: Facts,
    /// The account's space facts; the store pins and the core selects the
    /// chain.
    pub graph: SpaceGraph,
    /// The keys wanted, each a setting the store's registry knows.
    pub keys: Vec<String>,
    /// The resolved value of each key, in `keys` order; `None` for a key
    /// that could not be resolved.
    pub reply: oneshot::Sender<Vec<Option<Value>>>,
}

impl std::fmt::Debug for RoomLookup {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RoomLookup")
            .field("keys", &self.keys)
            .finish_non_exhaustive()
    }
}

/// What an actor sends to the thread that holds the settings store, in the
/// order it is to be served.
#[derive(Debug)]
pub enum RoomRequest {
    /// Resolve settings in a room.
    Lookup(RoomLookup),
    /// Take the account's sealed room settings (D146), in the place of what
    /// it gave before. Sent before the account's first lookup, and after
    /// each write.
    Given(RoomsGiven),
    /// Say what the sealed text is with changes made to it.
    Edit(RoomEdit),
    /// Say what it is with changes made in several spaces.
    EditSpaces(SpacesEdit),
    /// Resolve one setting in each of the account's spaces.
    Spaces(SpacesLookup),
    /// Resolve one setting in many of the account's rooms.
    Rooms(RoomsLookup),
    /// Report where the values of a room's settings come from.
    Report(RoomReportRequest),
}

impl RoomRequest {
    /// The lookup in it, for a route that keeps no room settings, such as a
    /// test's: it answers that given ones were taken, and lets an edit go
    /// unanswered.
    #[must_use]
    pub fn into_lookup(self) -> Option<RoomLookup> {
        match self {
            Self::Lookup(lookup) => Some(lookup),
            Self::Given(given) => {
                let _gone = given.taken.send(None);
                None
            }
            Self::Edit(_)
            | Self::EditSpaces(_)
            | Self::Spaces(_)
            | Self::Rooms(_)
            | Self::Report(_) => None,
        }
    }
}

/// A lookup of one setting in every space the account has joined, for what
/// the interface shows of all of them at once, such as the order of each
/// space's rooms (D450). It carries room IDs, as [`RoomLookup`] does.
pub struct SpacesLookup {
    /// The account's `acct-id`.
    pub account: String,
    /// The spaces, each with its condition facts.
    pub spaces: Vec<(OwnedRoomId, Facts)>,
    /// The account's space facts.
    pub graph: SpaceGraph,
    /// The setting.
    pub key: String,
    /// What it is in each space, in their order.
    pub reply: oneshot::Sender<Vec<SpaceSetting>>,
}

impl std::fmt::Debug for SpacesLookup {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SpacesLookup")
            .field("key", &self.key)
            .finish_non_exhaustive()
    }
}

/// What a setting is in a space.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct SpaceSetting {
    /// The space's own value, if it has one. A value it takes from a space
    /// above it is not its own.
    pub own: Option<Value>,
    /// The value that applies in a space with one of its own, or `None` where
    /// it did not resolve.
    pub applies: Option<Value>,
    /// What the space's own table holds beside a plain value: each value
    /// under a condition, whether or not it holds, and `None` for each part
    /// that could not be read, where a value may have stood.
    pub beside: Vec<Option<Value>>,
}

impl std::fmt::Debug for SpaceSetting {
    // Values are a user's settings.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SpaceSetting").finish_non_exhaustive()
    }
}

/// A lookup of one setting in many rooms, for what must be known of each of
/// them at once, such as its notification level (D500). It carries room IDs,
/// as [`RoomLookup`] does.
pub struct RoomsLookup {
    /// The account's `acct-id`.
    pub account: String,
    /// The rooms, each with its condition facts.
    pub rooms: Vec<(OwnedRoomId, Facts)>,
    /// What the account knows of the rooms and its spaces.
    pub graph: SpaceGraph,
    /// The setting.
    pub key: String,
    /// What it is in each room, in their order; `None` where it did not
    /// resolve.
    pub reply: oneshot::Sender<Vec<Option<RoomsOwn>>>,
}

impl std::fmt::Debug for RoomsLookup {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RoomsLookup")
            .field("key", &self.key)
            .finish_non_exhaustive()
    }
}

/// What a setting is in a room, and whether the room sets it.
#[derive(Clone, PartialEq, Eq)]
pub struct RoomsOwn {
    /// The value that applies in the room.
    pub value: Value,
    /// The room itself sets it.
    pub own: bool,
    /// A policy sets it.
    pub locked: bool,
    /// It is the value whatever the room's facts and spaces are, so that it
    /// holds also where those could not all be read.
    pub certain: bool,
}

impl RoomsOwn {
    /// Whether the room itself, or a policy, sets the value, so that no space
    /// is asked.
    pub(crate) const fn stands(&self) -> bool {
        self.own || self.locked
    }
}

impl std::fmt::Debug for RoomsOwn {
    // The value is a user's setting.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RoomsOwn")
            .field("own", &self.own)
            .field("locked", &self.locked)
            .finish_non_exhaustive()
    }
}

/// An account's sealed room settings, as read from its file.
#[derive(Debug)]
pub struct RoomsGiven {
    /// The account's `acct-id`.
    pub account: String,
    /// What the file holds.
    pub rooms: RoomsRead,
    /// Answered once the store has taken them: with a text to seal in their
    /// place, where the account's own settings still held tables of rooms
    /// from before those were sealed on their own (D621). Once that text is
    /// given in turn, the store takes the old tables away.
    pub taken: oneshot::Sender<Option<Zeroizing<String>>>,
}

/// One change to a room's or a space's own settings.
#[derive(Clone, PartialEq)]
pub struct RoomChange {
    /// The setting.
    pub key: String,
    /// Its new value; `None` takes the room's own value away.
    pub value: Option<Value>,
}

impl std::fmt::Debug for RoomChange {
    // Values are a user's settings: the outline gives the key only.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RoomChange")
            .field("key", &self.key)
            .finish_non_exhaustive()
    }
}

/// A room or a space that has settings of its own, as the settings store
/// names it. It carries a room ID, as [`RoomLookup`] does.
#[derive(Clone, PartialEq, Eq)]
pub struct OwnPlace {
    /// The room ID.
    pub id: String,
    /// Whether it is a space.
    pub space: bool,
}

impl std::fmt::Debug for OwnPlace {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OwnPlace")
            .field("space", &self.space)
            .finish_non_exhaustive()
    }
}

/// What becomes of a room's or a space's own settings.
#[derive(Clone, Debug, PartialEq)]
pub enum RoomEditKind {
    /// These changes are made to them, in order.
    Change(Vec<RoomChange>),
    /// They all go.
    Clear,
    /// A text the user edited outside kyubi takes their place (D622).
    Text(TypedText),
}

/// A text as the user typed it.
#[derive(Clone, PartialEq, Eq)]
pub struct TypedText {
    /// The text.
    pub typed: Zeroizing<String>,
    /// The text it started from, which it is to replace and no other; `None`
    /// replaces whatever is there.
    pub base: Option<Zeroizing<String>>,
}

impl std::fmt::Debug for TypedText {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TypedText").finish_non_exhaustive()
    }
}

/// A change to one room's or space's own settings, for the store to check
/// and to apply to the text it holds. It carries a room ID, as
/// [`RoomLookup`] does.
pub struct RoomEdit {
    /// The account's `acct-id`.
    pub account: String,
    /// The room or space.
    pub room_id: OwnedRoomId,
    /// Whether it is a space, whose settings its rooms take too.
    pub space: bool,
    /// What becomes of its settings.
    pub kind: RoomEditKind,
    /// The new text, or why the changes are refused.
    pub reply: oneshot::Sender<Result<Zeroizing<String>, RoomRefusal>>,
}

/// Why the store refused a change of a room's settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RoomRefusal {
    /// They are no longer what [`TypedText::base`] says.
    Changed,
    /// A message that names no room and no value.
    Because(String),
}

impl std::fmt::Debug for RoomEdit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RoomEdit")
            .field("space", &self.space)
            .field("kind", &self.kind)
            .finish_non_exhaustive()
    }
}

/// Changes to the own settings of several spaces, which the store applies
/// together or not at all. It carries room IDs, as [`RoomLookup`] does.
pub struct SpacesEdit {
    /// The account's `acct-id`.
    pub account: String,
    /// Each space, and what changes in its own settings.
    pub changes: Vec<(OwnedRoomId, Vec<RoomChange>)>,
    /// The new text, or why the changes are refused.
    pub reply: oneshot::Sender<Result<Zeroizing<String>, RoomRefusal>>,
}

impl std::fmt::Debug for SpacesEdit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SpacesEdit")
            .field("spaces", &self.changes.len())
            .finish_non_exhaustive()
    }
}

/// A request to report the settings of one room or space for the settings
/// editor, which knows the room by its key alone: whoever serves it gives
/// the editor the report under that key and the account. It carries a room
/// ID, as [`RoomLookup`] does.
pub struct RoomReportRequest {
    /// The account's `acct-id`.
    pub account: String,
    /// The room or space, as the interface names it.
    pub room: RoomKey,
    /// The room or space.
    pub room_id: OwnedRoomId,
    /// Whether it is a space.
    pub space: bool,
    /// Its condition facts.
    pub facts: Facts,
    /// The account's space facts.
    pub graph: SpaceGraph,
    /// Answered once the report is there.
    pub reported: oneshot::Sender<()>,
}

impl std::fmt::Debug for RoomReportRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RoomReportRequest")
            .field("space", &self.space)
            .finish_non_exhaustive()
    }
}

/// Why a room's own settings did not change, or could not be shown. No
/// message names the room.
#[derive(Debug, thiserror::Error)]
pub enum RoomSettingsError {
    /// The account does not hold the room any more.
    #[error("this account no longer has the room")]
    UnknownRoom,
    /// The account keeps no room settings: it was started without a route
    /// to a settings store, or the store is gone.
    #[error("the settings are not loaded")]
    NoStore,
    /// The store refused the change, with its reason.
    #[error("{0}")]
    Refused(String),
    /// They are no longer what the typed text started from.
    #[error("the settings were changed meanwhile")]
    Changed,
    /// The sealed file could not be written, or set aside.
    #[error("the room settings could not be saved")]
    NotSaved,
    /// Another program kept the sealed file for itself for too long.
    #[error("another program is changing the room settings")]
    InUse,
}

/// What `SealedRooms::discard` did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Discarded {
    /// The file was set aside; no room has settings of its own.
    SetAside,
    /// The file opened this time, so its settings are in force and nothing
    /// was set aside.
    ReadAgain,
}

/// An account's sealed room settings: the file, its key and the store that
/// reads its text. The actor's command loop makes one change at a time, and
/// each starts, under a lock, from what the file holds then, which another
/// program such as `kyubi config edit` may have written.
pub(crate) struct SealedRooms {
    lookups: Option<RoomSettingsLookups>,
    data: PathBuf,
    acct: AcctId,
    key: Arc<StoreKey>,
    /// What the store was given last.
    given: Mutex<Option<RoomsRead>>,
}

impl SealedRooms {
    pub(crate) fn new(
        lookups: Option<RoomSettingsLookups>,
        data: PathBuf,
        acct: AcctId,
        key: Arc<StoreKey>,
    ) -> Self {
        Self {
            lookups,
            data,
            acct,
            key,
            given: Mutex::new(None),
        }
    }

    async fn read(&self) -> RoomsRead {
        let (data, acct, key) = (self.data.clone(), self.acct, Arc::clone(&self.key));
        let rooms = tokio::task::spawn_blocking(move || storage::rooms::read(&data, acct, &key))
            .await
            .unwrap_or(RoomsRead::Unread);
        log_events::ended!(
            rooms != RoomsRead::Unread, debug | warn,
            name: log_events::ACCOUNT_ROOMS_READ,
            outcome = rooms.name()
        );
        rooms
    }

    /// Keeps other programs from changing the file until the answer is
    /// dropped.
    async fn lock(&self) -> Result<Option<std::fs::File>, RoomSettingsError> {
        let (data, acct) = (self.data.clone(), self.acct);
        tokio::task::spawn_blocking(move || {
            storage::account_settings::lock(&data, acct, Locked::Rooms)
        })
        .await
        .ok()
        .and_then(Result::ok)
        .ok_or(RoomSettingsError::InUse)
    }

    fn given(&self) -> MutexGuard<'_, Option<RoomsRead>> {
        self.given.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Gives the store `rooms`. The answer is a text to seal in their place,
    /// if the store has one.
    async fn give(&self, rooms: RoomsRead) -> Result<Option<Zeroizing<String>>, RoomSettingsError> {
        let lookups = self.lookups.as_ref().ok_or(RoomSettingsError::NoStore)?;
        let more = lookups
            .give(self.acct, rooms.clone())
            .await
            .ok_or(RoomSettingsError::NoStore)?;
        *self.given() = Some(rooms);
        Ok(more)
    }

    /// Reads the file and gives the store what it holds. Called before
    /// anything asks for a room's settings; until then the store resolves
    /// none. Old tables of rooms in the account's own settings are sealed
    /// here with the rest; until that works they apply from where they are.
    pub(crate) async fn load(&self) {
        if self.lookups.is_none() {
            return;
        }
        let lock = self.lock().await;
        let more = self.give(self.read().await).await;
        if let (Ok(_lock), Ok(Some(text))) = (lock, more)
            && self.write(&text).await.is_ok()
        {
            // The store takes the old tables away once it has this.
            let _taken = self.give(RoomsRead::Text(text)).await;
        }
    }

    /// Reads the file again and gives the store what it holds, if that is
    /// something else than before. Answers whether it was.
    pub(crate) async fn reload(&self) -> Result<bool, RoomSettingsError> {
        let rooms = self.read().await;
        if self.given().as_ref() == Some(&rooms) {
            return Ok(false);
        }
        self.give(rooms).await.map(|_more| true)
    }

    /// Edits the own settings of a room, or of a space: the store checks the
    /// edit and gives the new text, which is sealed and written before the
    /// store takes it.
    pub(crate) async fn edit(
        &self,
        room_id: OwnedRoomId,
        space: bool,
        kind: RoomEditKind,
    ) -> Result<(), RoomSettingsError> {
        let (reply, answer) = oneshot::channel();
        let account = self.acct.to_string();
        let edit = RoomEdit {
            account,
            room_id,
            space,
            kind,
            reply,
        };
        self.change(RoomRequest::Edit(edit), answer).await
    }

    /// Edits the own settings of several spaces together: all of it is
    /// written, or nothing.
    pub(crate) async fn edit_spaces(
        &self,
        changes: Vec<(OwnedRoomId, Vec<RoomChange>)>,
    ) -> Result<(), RoomSettingsError> {
        let (reply, answer) = oneshot::channel();
        let edit = SpacesEdit {
            account: self.acct.to_string(),
            changes,
            reply,
        };
        self.change(RoomRequest::EditSpaces(edit), answer).await
    }

    /// Asks the store for the text an edit makes of what the file holds now,
    /// seals and writes it, and gives it to the store. Other programs are kept
    /// from the file meanwhile.
    async fn change(
        &self,
        edit: RoomRequest,
        answer: oneshot::Receiver<Result<Zeroizing<String>, RoomRefusal>>,
    ) -> Result<(), RoomSettingsError> {
        let lookups = self.lookups.as_ref().ok_or(RoomSettingsError::NoStore)?;
        let _lock = self.lock().await?;
        self.reload().await?;
        lookups
            .0
            .send(edit)
            .map_err(|_closed| RoomSettingsError::NoStore)?;
        let text = answer
            .await
            .map_err(|_closed| RoomSettingsError::NoStore)?
            .map_err(|refusal| match refusal {
                RoomRefusal::Changed => RoomSettingsError::Changed,
                RoomRefusal::Because(why) => RoomSettingsError::Refused(why),
            })?;
        self.write(&text).await?;
        self.give(RoomsRead::Text(text)).await.map(|_more| ())
    }

    /// Seals `text` and writes it.
    async fn write(&self, text: &Zeroizing<String>) -> Result<(), RoomSettingsError> {
        let (data, acct, key) = (self.data.clone(), self.acct, Arc::clone(&self.key));
        let sealed = text.clone();
        let written =
            tokio::task::spawn_blocking(move || storage::rooms::write(&data, acct, &key, &sealed))
                .await;
        let why = fault::blocked(&written);
        let ok = why.is_none();
        log_events::ended!(
            ok, debug | warn,
            name: log_events::ACCOUNT_ROOMS_WRITTEN,
            ok, why
        );
        if !ok {
            return Err(RoomSettingsError::NotSaved);
        }
        Ok(())
    }

    /// Has the store report the settings of the room `inputs` describe,
    /// which the interface names `room`.
    pub(crate) async fn report(
        &self,
        room: RoomKey,
        space: bool,
        inputs: RoomInputs,
    ) -> Result<(), RoomSettingsError> {
        let lookups = self.lookups.as_ref().ok_or(RoomSettingsError::NoStore)?;
        let (reported, answer) = oneshot::channel();
        lookups
            .0
            .send(RoomRequest::Report(RoomReportRequest {
                account: self.acct.to_string(),
                room,
                space,
                facts: inputs.facts,
                graph: inputs.graph(),
                room_id: inputs.room_id,
                reported,
            }))
            .map_err(|_closed| RoomSettingsError::NoStore)?;
        answer.await.map_err(|_closed| RoomSettingsError::NoStore)
    }

    /// Sets the file aside and starts again with no room settings. A file
    /// that did not open is read once more first, since what stopped it may
    /// have passed, such as another program holding it.
    pub(crate) async fn discard(&self) -> Result<Discarded, RoomSettingsError> {
        if self.lookups.is_none() {
            return Err(RoomSettingsError::NoStore);
        }
        let _lock = self.lock().await?;
        let unopened = *self.given() == Some(RoomsRead::Unread);
        if unopened {
            let rooms = self.read().await;
            if matches!(rooms, RoomsRead::Text(_)) {
                return self.give(rooms).await.map(|_more| Discarded::ReadAgain);
            }
        }
        let (data, acct) = (self.data.clone(), self.acct);
        let set_aside =
            tokio::task::spawn_blocking(move || storage::rooms::discard(&data, acct)).await;
        if !matches!(set_aside, Ok(Ok(()))) {
            return Err(RoomSettingsError::NotSaved);
        }
        self.give(RoomsRead::Missing)
            .await
            .map(|_more| Discarded::SetAside)
    }
}

/// Where the actors send [`RoomRequest`]s. Cloned into every actor; the
/// receiving end is served on the thread that holds the settings store.
#[derive(Clone, Debug)]
pub struct RoomSettingsLookups(mpsc::UnboundedSender<RoomRequest>);

impl RoomSettingsLookups {
    /// A lookup route and its receiving end.
    #[must_use]
    pub fn channel() -> (Self, mpsc::UnboundedReceiver<RoomRequest>) {
        let (tx, rx) = mpsc::unbounded_channel();
        (Self(tx), rx)
    }

    /// Asks for `keys` in the room `inputs` describe. `None` when nothing
    /// serves the lookups any more.
    pub(crate) async fn ask(
        &self,
        account: &str,
        inputs: &RoomInputs,
        keys: &[String],
    ) -> Option<Vec<Option<Value>>> {
        self.send(account, Some(inputs), false, keys).await
    }

    /// Asks for `keys` in the space `inputs` describe, whose own `spaces`
    /// table counts. `None` when nothing serves the lookups any more.
    pub(crate) async fn ask_space(
        &self,
        account: &str,
        inputs: &RoomInputs,
        keys: &[String],
    ) -> Option<Vec<Option<Value>>> {
        self.send(account, Some(inputs), true, keys).await
    }

    /// Asks for `keys` as they stand for `account` outside any room.
    /// `None` when nothing serves the lookups any more.
    pub(crate) async fn ask_account(
        &self,
        account: &str,
        keys: &[String],
    ) -> Option<Vec<Option<Value>>> {
        self.send(account, None, false, keys).await
    }

    /// The facts of a lookup outside any room, and for one that the client
    /// does not know.
    const fn unknown() -> Facts {
        const NO_ROOM: Facts = Facts {
            os: SYSTEM,
            direct: false,
            encrypted: false,
            join_rule: JoinRule::Other,
            membership: Membership::Other,
            low_priority: false,
            favourite: false,
            thread: false,
        };
        NO_ROOM
    }

    async fn send(
        &self,
        account: &str,
        room: Option<&RoomInputs>,
        as_space: bool,
        keys: &[String],
    ) -> Option<Vec<Option<Value>>> {
        let (reply, answer) = oneshot::channel();
        self.0
            .send(RoomRequest::Lookup(RoomLookup {
                account: account.to_owned(),
                room_id: room.map(|r| r.room_id.clone()),
                as_space,
                facts: room.map_or(Self::unknown(), |r| r.facts),
                graph: room.map_or_else(|| SpaceGraph { rooms: Vec::new() }, RoomInputs::graph),
                keys: keys.to_vec(),
                reply,
            }))
            .ok()?;
        answer.await.ok()
    }

    /// Asks what `key` is in each of the account's spaces. `None` when
    /// nothing serves the lookups any more.
    pub(crate) async fn ask_spaces(
        &self,
        account: &str,
        inputs: &SpaceInputs,
        key: &str,
    ) -> Option<Vec<SpaceSetting>> {
        let (reply, answer) = oneshot::channel();
        self.0
            .send(RoomRequest::Spaces(SpacesLookup {
                account: account.to_owned(),
                spaces: inputs.spaces.clone(),
                graph: graph(&inputs.nodes),
                key: key.to_owned(),
                reply,
            }))
            .ok()?;
        answer.await.ok()
    }

    /// Asks what `key` is in each room of `inputs`. `None` when nothing
    /// serves the lookups any more.
    pub(crate) async fn ask_rooms(
        &self,
        account: &str,
        inputs: &ManyInputs,
        key: &str,
    ) -> Option<Vec<Option<RoomsOwn>>> {
        let (reply, answer) = oneshot::channel();
        let nodes: Vec<Node> = inputs
            .rooms
            .values()
            .map(|(_, node)| node.clone())
            .chain(inputs.spaces.0.iter().map(|(_, node)| node.clone()))
            .collect();
        self.0
            .send(RoomRequest::Rooms(RoomsLookup {
                account: account.to_owned(),
                rooms: inputs
                    .rooms
                    .iter()
                    .map(|(room, (facts, _))| (room.clone(), *facts))
                    .collect(),
                graph: graph(&nodes),
                key: key.to_owned(),
                reply,
            }))
            .ok()?;
        answer.await.ok()
    }

    /// Those `answers` of [`Self::ask_rooms`] about `inputs` and `key` that hold
    /// although the store failed to give some list: all of them where no space
    /// sets anything, and else what [`ManyInputs::sure`] leaves.
    pub(crate) async fn sure(
        &self,
        client: &Client,
        (account, key): (&str, &str),
        inputs: &ManyInputs,
        answers: Vec<Option<RoomsOwn>>,
    ) -> Vec<Option<RoomsOwn>> {
        if inputs.whole() {
            return answers;
        }
        let spaces = read_space_inputs(client).await;
        let says = self.ask_spaces(account, &spaces, key).await;
        let silent = |says: Vec<SpaceSetting>| says.iter().all(|s| *s == SpaceSetting::default());
        if says.is_some_and(silent) {
            return answers;
        }
        inputs.sure(answers)
    }

    /// Gives the store an account's room settings, and waits until it has
    /// taken them. The answer is a text to seal in their place, if there is
    /// one; `None` when nothing serves the route any more.
    async fn give(&self, acct: AcctId, rooms: RoomsRead) -> Option<Option<Zeroizing<String>>> {
        let (taken, answer) = oneshot::channel();
        self.0
            .send(RoomRequest::Given(RoomsGiven {
                account: acct.to_string(),
                rooms,
                taken,
            }))
            .ok()?;
        answer.await.ok()
    }
}

/// What reading the room-scope setting `key` for `room` gave: its value,
/// or none when nothing answers; and nothing at all without a `route`, the
/// account's `acct-id` and its settings route.
pub(crate) async fn value(
    client: &Client,
    route: Option<&(String, RoomSettingsLookups)>,
    room: &Room,
    target: LookupFor,
    key: &str,
) -> Option<Option<Value>> {
    let (account, lookups) = route?;
    let inputs = read_inputs_for(client, room, target).await;
    let values = lookups.ask(account, &inputs, &[key.to_owned()]).await;
    Some(values.and_then(|values| values.into_iter().next().flatten()))
}

/// What reading the boolean room-scope setting `key` for `room` gave: its
/// value; a read that failed, when nothing answers or the value is no
/// boolean; or no settings to read, when `route`, the account's `acct-id`
/// and its settings route, is none.
pub(crate) async fn privacy(
    client: &Client,
    route: Option<&(String, RoomSettingsLookups)>,
    room: &Room,
    target: LookupFor,
    key: &str,
) -> PrivacyRead {
    let Some(value) = value(client, route, room, target, key).await else {
        return PrivacyRead::Absent;
    };
    let value = value.and_then(|value| value.as_bool());
    value.map_or(PrivacyRead::Failed, PrivacyRead::Value)
}

/// The resolved values of a watched room's room-scope settings, as the UI
/// receives them: each key with its value, `None` where the lookup could
/// not resolve it. The keys are setting names kyubi declares.
#[derive(Clone, PartialEq, Eq)]
pub struct RoomSettingValues(pub Vec<(String, Option<Value>)>);

impl RoomSettingValues {
    /// The value of `key`, if the lookup resolved it.
    #[must_use]
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.0
            .iter()
            .find(|(k, _)| k == key)
            .and_then(|(_, v)| v.as_ref())
    }
}

impl std::fmt::Debug for RoomSettingValues {
    // Values are a user's settings: the outline gives keys only.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list()
            .entries(self.0.iter().map(|(k, _)| k))
            .finish()
    }
}

/// One room or space of the graph, as read; compared to tell whether the
/// inputs changed.
#[derive(Clone, Default, PartialEq, Eq)]
struct Node {
    id: String,
    joined_space: bool,
    children: Vec<String>,
    child_level: i64,
    /// Each `m.space.parent` event: the parent, its `canonical` flag and
    /// its sender's level in the parent.
    parents: Vec<(String, bool, i64)>,
    /// What is listed, and named as a parent, with no server to join
    /// through. It counts for nothing in the settings chain, while the room
    /// tree shows it all the same.
    bare_children: Vec<String>,
    bare_parents: Vec<String>,
    /// Whether the store gave both lists, and the levels that say what they
    /// count for. A list it could not give is empty, and levels it could not
    /// give are the default ones.
    whole: bool,
}

/// What a room-scope lookup of one room needs: the room's ID, its
/// condition facts and the account's space graph. Compared, so a watch
/// asks again only when one of them changed.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct RoomInputs {
    room_id: OwnedRoomId,
    facts: Facts,
    nodes: Vec<Node>,
}

impl RoomInputs {
    /// The room's own facts, without the spaces they were read with.
    pub(crate) fn into_own(self) -> OwnInputs {
        let node = self.nodes.into_iter().next();
        OwnInputs(node.map(|node| (self.room_id, (self.facts, node))))
    }

    /// The same inputs, for a thread of the room.
    pub(crate) fn in_thread(&self) -> Self {
        let mut inputs = self.clone();
        inputs.facts.thread = true;
        inputs
    }

    fn graph(&self) -> SpaceGraph {
        graph(&self.nodes)
    }
}

/// What a lookup in every joined space needs, compared as [`RoomInputs`] is.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct SpaceInputs {
    spaces: Vec<(OwnedRoomId, Facts)>,
    nodes: Vec<Node>,
}

impl SpaceInputs {
    /// The spaces, in the order an answer gives them.
    pub(crate) fn spaces(&self) -> impl Iterator<Item = &RoomId> {
        self.spaces.iter().map(|(id, _)| &**id)
    }
}

/// What a lookup in every joined room needs, spaces left out, compared as
/// [`RoomInputs`] is.
#[derive(Clone, Default, PartialEq, Eq)]
pub(crate) struct ManyInputs {
    rooms: BTreeMap<OwnedRoomId, (Facts, Node)>,
    spaces: Spaces,
}

/// What [`ManyInputs`] holds of one room.
pub(crate) struct OwnInputs(Option<(OwnedRoomId, (Facts, Node))>);

impl ManyInputs {
    /// Those of rooms that were read before, with `spaces`.
    pub(crate) fn of(rooms: Vec<OwnInputs>, spaces: Spaces) -> Self {
        Self {
            rooms: rooms.into_iter().filter_map(|own| own.0).collect(),
            spaces,
        }
    }

    /// Makes the lists of `id`, a room or a space, ones that the store could
    /// not give.
    #[cfg(test)]
    pub(crate) fn lose_lists(&mut self, id: &RoomId) {
        let rooms = self.rooms.iter_mut().map(|(room, (_, node))| (room, node));
        let spaces = self
            .spaces
            .0
            .iter_mut()
            .map(|(space, node)| (&*space, node));
        for (_, node) in rooms.chain(spaces).filter(|(of, _)| *of == id) {
            *node = Node {
                id: std::mem::take(&mut node.id),
                joined_space: node.joined_space,
                ..Node::default()
            };
        }
    }

    /// Reads them from the client's local state: nothing is sent.
    pub(crate) async fn read(client: &Client) -> Self {
        let mut inputs = Self {
            rooms: BTreeMap::new(),
            spaces: Spaces::read(client).await,
        };
        for room in client.joined_rooms() {
            inputs.read_room(client, &room).await;
        }
        inputs
    }

    /// Reads what a setting depends on in these rooms, whether the account is
    /// in them or was.
    pub(crate) async fn read_of(client: &Client, rooms: Vec<Room>) -> Self {
        let mut inputs = Self {
            rooms: BTreeMap::new(),
            spaces: Spaces::read(client).await,
        };
        for room in rooms {
            let read = (
                facts(&room, LookupFor::Room).await,
                node(client, &room).await,
            );
            inputs.rooms.insert(room.room_id().to_owned(), read);
        }
        inputs
    }

    /// Reads them for `rooms`, which may be any the account has a message key
    /// of, and says which of them can be relied on: of those the client knows
    /// the room and its state has come, as have those of every space, and the
    /// store gave all of it. They are taken for encrypted ones. Nothing is
    /// sent.
    pub(crate) async fn read_for_keys(
        client: &Client,
        rooms: &[OwnedRoomId],
    ) -> (Self, BTreeSet<OwnedRoomId>) {
        let mut spaces_came = true;
        for space in client.joined_space_rooms() {
            spaces_came &= state_came(&space).await;
        }
        let mut inputs = Self {
            rooms: BTreeMap::new(),
            spaces: Spaces::read(client).await,
        };
        let spaces_known = spaces_came && inputs.spaces_whole();
        let mut known = BTreeSet::new();
        for id in rooms {
            let (mut facts, node) = match client.get_room(id) {
                Some(room) => {
                    let read = (
                        facts(&room, LookupFor::Room).await,
                        node(client, &room).await,
                    );
                    let direct = room.is_direct().await.is_ok();
                    if spaces_known && direct && read.1.whole && state_came(&room).await {
                        known.insert(id.clone());
                    }
                    read
                }
                None => (RoomSettingsLookups::unknown(), stranger(id)),
            };
            facts.encrypted = true;
            inputs.rooms.insert(id.clone(), (facts, node));
        }
        (inputs, known)
    }

    /// Reads one room again, or drops it where the account is not in it or it
    /// is a space.
    async fn read_room(&mut self, client: &Client, room: &Room) {
        let id = room.room_id().to_owned();
        if room.state() == RoomState::Joined && !room.is_space() {
            let read = (facts(room, LookupFor::Room).await, node(client, room).await);
            self.rooms.insert(id, read);
        } else {
            self.rooms.remove(&id);
        }
    }

    /// Reads what a sync touched again: these rooms, those that name one of
    /// them as their parent, since what the parent says of the sender decides
    /// whether that holds (SR-6), and the spaces where one of them is or was
    /// one.
    pub(crate) async fn update(&mut self, client: &Client, touched: &[OwnedRoomId]) {
        let mut a_space = false;
        for id in touched {
            a_space |= self.spaces.0.iter().any(|(space, _)| space == id);
            match client.get_room(id) {
                Some(room) => {
                    a_space |= room.is_space();
                    self.read_room(client, &room).await;
                }
                None => {
                    self.rooms.remove(id);
                }
            }
        }
        let below: Vec<OwnedRoomId> = self
            .rooms
            .iter()
            .filter(|(id, (_, node))| {
                let named = |parent: &str| touched.iter().any(|room| room.as_str() == parent);
                !touched.contains(id) && node.parents.iter().any(|(parent, ..)| named(parent))
            })
            .map(|(id, _)| id.clone())
            .collect();
        for room in below.iter().filter_map(|id| client.get_room(id)) {
            self.read_room(client, &room).await;
        }
        if a_space {
            self.spaces = Spaces::read(client).await;
        }
    }

    /// Each joined space with each room or space it lists, and with each
    /// that names it as its parent, whoever said so (BR-21).
    pub(crate) fn listings(&self) -> impl Iterator<Item = (&str, &str)> {
        let spaces = || self.spaces.0.iter().map(|(_, node)| node);
        let lists = spaces().flat_map(|space| {
            let children = space.children.iter().chain(&space.bare_children);
            children.map(move |child| (space.id.as_str(), child.as_str()))
        });
        let named = spaces()
            .chain(self.rooms.values().map(|(_, node)| node))
            .flat_map(|node| {
                let parents = node.parents.iter().map(|(parent, ..)| parent);
                let parents = parents.chain(&node.bare_parents);
                parents.map(move |parent| (parent.as_str(), node.id.as_str()))
            })
            .filter(move |(parent, _)| spaces().any(|space| space.id == *parent));
        lists.chain(named)
    }

    /// Whether the store gave every list of children and parents.
    pub(crate) fn whole(&self) -> bool {
        self.spaces_whole() && self.rooms.values().all(|(_, node)| node.whole)
    }

    fn spaces_whole(&self) -> bool {
        self.spaces.0.iter().all(|(_, node)| node.whole)
    }

    /// The `answers` to a question about these rooms without those that were
    /// worked out from a list the store could not give: the room's own, or
    /// that of any space, which may hold the room. What the room sets itself
    /// depends on no list.
    pub(crate) fn sure(&self, answers: Vec<Option<RoomsOwn>>) -> Vec<Option<RoomsOwn>> {
        let spaces = self.spaces_whole();
        let rooms = self.rooms.values().map(|(_, node)| spaces && node.whole);
        answers
            .into_iter()
            .zip(rooms)
            .map(|(answer, whole)| answer.filter(|answer| whole || answer.stands()))
            .collect()
    }

    /// How many rooms there are.
    pub(crate) fn len(&self) -> usize {
        self.rooms.len()
    }

    /// The rooms and whether each is direct, in the order an answer gives
    /// them.
    pub(crate) fn rooms(&self) -> impl Iterator<Item = (&RoomId, bool)> {
        self.rooms
            .iter()
            .map(|(id, (facts, _))| (&**id, facts.direct))
    }
}

impl From<RoomInputs> for ManyInputs {
    /// The inputs of one room, whose own facts come first in its nodes.
    fn from(inputs: RoomInputs) -> Self {
        let mut nodes = inputs.nodes.into_iter();
        let own = nodes.next().map(|own| (inputs.facts, own));
        let spaces = nodes.filter_map(|node| Some((OwnedRoomId::try_from(&*node.id).ok()?, node)));
        Self {
            rooms: own.map(|own| (inputs.room_id, own)).into_iter().collect(),
            spaces: Spaces(spaces.collect()),
        }
    }
}

/// The graph in the core's types. `settings_parent` is the store's to fill
/// from the account file.
fn graph(nodes: &[Node]) -> SpaceGraph {
    SpaceGraph {
        rooms: nodes
            .iter()
            .map(|n| RoomFacts {
                id: n.id.as_bytes().to_vec(),
                joined_space: n.joined_space,
                children: n.children.iter().map(|c| c.as_bytes().to_vec()).collect(),
                child_level: n.child_level,
                parents: n
                    .parents
                    .iter()
                    .map(|(parent, canonical, sender_level)| ParentEvent {
                        parent: parent.as_bytes().to_vec(),
                        canonical: *canonical,
                        sender_level: *sender_level,
                    })
                    .collect(),
                settings_parent: None,
            })
            .collect(),
    }
}

/// Reads the inputs of a lookup for `room` itself, where no thread can be
/// meant; see [`read_inputs_for`].
pub(crate) async fn read_inputs(client: &Client, room: &Room) -> RoomInputs {
    read_inputs_for(client, room, LookupFor::Room).await
}

/// Reads the inputs of a lookup for `room`, or for a thread of it, from the
/// client's local state: nothing is sent.
pub(crate) async fn read_inputs_for(client: &Client, room: &Room, target: LookupFor) -> RoomInputs {
    read_inputs_beside(client, room, target, &Spaces::read(client).await).await
}

/// The facts of the spaces an account has joined, read once for the lookups
/// of many rooms.
#[derive(Clone, Default, PartialEq, Eq)]
pub(crate) struct Spaces(Vec<(OwnedRoomId, Node)>);

impl Spaces {
    /// Reads them from the client's local state: nothing is sent.
    pub(crate) async fn read(client: &Client) -> Self {
        let mut spaces = Vec::new();
        let mut rooms = client.joined_space_rooms();
        // The client's order is a map's: one order, so that equal facts are.
        rooms.sort_by(|a, b| a.room_id().cmp(b.room_id()));
        for space in rooms {
            spaces.push((space.room_id().to_owned(), node(client, &space).await));
        }
        Self(spaces)
    }
}

impl From<&SpaceInputs> for Spaces {
    fn from(inputs: &SpaceInputs) -> Self {
        let ids = inputs.spaces.iter().map(|(id, _)| id.clone());
        Self(ids.zip(inputs.nodes.iter().cloned()).collect())
    }
}

/// [`read_inputs_for`] with the account's spaces read before.
pub(crate) async fn read_inputs_beside(
    client: &Client,
    room: &Room,
    target: LookupFor,
    spaces: &Spaces,
) -> RoomInputs {
    let facts = facts(room, target).await;
    let mut nodes = vec![node(client, room).await];
    let beside = spaces.0.iter().filter(|(id, _)| id != room.room_id());
    nodes.extend(beside.map(|(_, space)| space.clone()));
    RoomInputs {
        room_id: room.room_id().to_owned(),
        facts,
        nodes,
    }
}

/// The inputs of a lookup for `room`, which the client does not know: the
/// account reads it without being in it (D730). Its join rule is not known,
/// which the `[public]` condition takes for public, and it stands in the
/// joined spaces that list it. Nothing is sent.
pub(crate) async fn stranger_inputs(client: &Client, room: &RoomId) -> RoomInputs {
    let mut nodes = vec![stranger(room)];
    let spaces = Spaces::read(client).await;
    nodes.extend(spaces.0.into_iter().map(|(_, space)| space));
    RoomInputs {
        room_id: room.to_owned(),
        facts: RoomSettingsLookups::unknown(),
        nodes,
    }
}

/// What is known of a room that the client does not know.
fn stranger(room: &RoomId) -> Node {
    Node {
        id: room.to_string(),
        child_level: i64::MAX,
        ..Node::default()
    }
}

/// Whether the store has the state of `room` that came with the account's
/// membership as it is. Of a room that was joined a moment ago the SDK knows
/// that much before a sync brings its state, the spaces it is in among it: the
/// account's own membership comes with the rest. A room it has left keeps the
/// state it had.
async fn state_came(room: &Room) -> bool {
    let joined = room.state() == RoomState::Joined;
    if !joined {
        return matches!(room.state(), RoomState::Left | RoomState::Banned);
    }
    let own = room.get_member_no_sync(room.own_user_id()).await;
    matches!(own, Ok(Some(own)) if *own.membership() == MembershipState::Join)
}

/// Reads the inputs of every space the account has joined, from the client's
/// local state: nothing is sent.
pub(crate) async fn read_space_inputs(client: &Client) -> SpaceInputs {
    let mut rooms = client.joined_space_rooms();
    // The client's order is a map's: one order, so that equal inputs are.
    rooms.sort_by(|a, b| a.room_id().cmp(b.room_id()));
    let mut inputs = SpaceInputs {
        spaces: Vec::with_capacity(rooms.len()),
        nodes: Vec::with_capacity(rooms.len()),
    };
    for space in &rooms {
        inputs.spaces.push((
            space.room_id().to_owned(),
            facts(space, LookupFor::Room).await,
        ));
        inputs.nodes.push(node(client, space).await);
    }
    inputs
}

/// The system in the facts this file gathers, which are a room's. The settings
/// store that answers a lookup puts in the one it answers for (D530).
const SYSTEM: System = System::Linux;

/// A room's condition facts, for a lookup for itself or for a thread of it.
async fn facts(room: &Room, target: LookupFor) -> Facts {
    Facts {
        os: SYSTEM,
        // An unreadable store reads as "not direct": a condition that does
        // not hold applies nothing.
        direct: room.is_direct().await.unwrap_or(false),
        encrypted: room.encryption_state().is_encrypted(),
        join_rule: join_rule(room.join_rule().as_ref()),
        membership: match room.state() {
            RoomState::Joined => Membership::Join,
            RoomState::Invited => Membership::Invite,
            _ => Membership::Other,
        },
        low_priority: room.is_low_priority(),
        favourite: room.is_favourite(),
        thread: target == LookupFor::Thread,
    }
}

pub(super) fn join_rule(rule: Option<&SdkJoinRule>) -> JoinRule {
    match rule {
        Some(SdkJoinRule::Public) => JoinRule::Public,
        Some(SdkJoinRule::Invite) => JoinRule::Invite,
        Some(SdkJoinRule::Knock) => JoinRule::Knock,
        Some(SdkJoinRule::Restricted(_)) => JoinRule::Restricted,
        Some(SdkJoinRule::KnockRestricted(_)) => JoinRule::KnockRestricted,
        _ => JoinRule::Other,
    }
}

/// The children an `m.space.child` event names in the room's state, each
/// with whether it has a `via`: one without is a removed edge (spec v1.19,
/// spaces). A redacted event names nothing. `None` when the store could not
/// give them.
pub(super) async fn children(room: &Room) -> Option<Vec<(String, bool)>> {
    let events = room
        .get_state_events_static::<SpaceChildEventContent>()
        .await
        .ok()?;
    let children = events
        .iter()
        .filter_map(|raw| match raw.deserialize().ok()? {
            SyncOrStrippedState::Sync(SyncStateEvent::Original(ev)) => {
                Some((ev.state_key.to_string(), !ev.content.via.is_empty()))
            }
            _ => None,
        })
        .collect();
    Some(children)
}

/// The room's `m.space.parent` events: each parent, its `canonical` flag
/// and its sender, which is left out where the event has no `via` and so
/// makes no parent. A redacted event names nothing. `None` when the store
/// could not give them.
pub(super) async fn parent_events(room: &Room) -> Option<Vec<(String, bool, Option<OwnedUserId>)>> {
    let events = room
        .get_state_events_static::<SpaceParentEventContent>()
        .await
        .ok()?;
    let parents = events
        .iter()
        .filter_map(|raw| match raw.deserialize().ok()? {
            SyncOrStrippedState::Sync(SyncStateEvent::Original(ev)) => {
                let sender = (!ev.content.via.is_empty()).then_some(ev.sender);
                Some((ev.state_key.to_string(), ev.content.canonical, sender))
            }
            _ => None,
        })
        .collect();
    Some(parents)
}

/// A user's power level in a room, with a room creator's unlimited power
/// (room version 12, MSC4289) as `i64::MAX`.
pub(super) async fn level_in(room: &Room, user: &UserId) -> i64 {
    level_read(room, user).await.0
}

/// [`level_in`], and whether the store gave what it depends on.
async fn level_read(room: &Room, user: &UserId) -> (i64, bool) {
    let rules = room.clone_info().room_version_rules_or_default();
    if rules.authorization.explicitly_privilege_room_creators
        && room
            .creators()
            .is_some_and(|creators| creators.iter().any(|c| c == user))
    {
        return (i64::MAX, true);
    }
    let (levels, read) = levels(room).await;
    let level = levels.users.get(user).copied();
    (i64::from(level.unwrap_or(levels.users_default)), read)
}

/// Whether the store gave the levels, or could say that there are none that
/// can be used.
const fn given(found: &Result<RoomPowerLevels, matrix_sdk_base::Error>) -> bool {
    !matches!(found, Err(matrix_sdk_base::Error::StateStore(_)))
}

/// A room's power levels, the default ones where it has none that can be
/// used, and whether the store gave what there is.
async fn levels(room: &Room) -> (RoomPowerLevels, bool) {
    let found = room.power_levels().await;
    let read = given(&found);
    match found {
        Ok(levels) => (levels, read),
        Err(_) => (room.power_levels_or_default().await, read),
    }
}

/// One room's or space's facts. A parent's sender level is read in the
/// parent, which the account must have joined to see it; otherwise it is
/// the lowest level, which proves nothing.
async fn node(client: &Client, room: &Room) -> Node {
    let (own, own_read) = levels(room).await;
    let child_level = i64::from(own.for_state(StateEventType::SpaceChild));
    let mut parents = Vec::new();
    let (named, children) = (parent_events(room).await, children(room).await);
    let mut whole = own_read && named.is_some() && children.is_some();
    let (children, bare): (Vec<_>, Vec<_>) = children
        .unwrap_or_default()
        .into_iter()
        .partition(|(_, has_via)| *has_via);
    let ids = |of: Vec<(String, bool)>| of.into_iter().map(|(id, _)| id).collect();
    let mut bare_parents = Vec::new();
    for (parent, canonical, sender) in named.unwrap_or_default() {
        let Some(sender) = sender else {
            bare_parents.push(parent);
            continue;
        };
        let joined = RoomId::parse(&parent)
            .ok()
            .and_then(|id| client.get_room(&id))
            .filter(|p| p.state() == RoomState::Joined);
        let sender_level = match joined {
            Some(p) => {
                let (level, read) = level_read(&p, &sender).await;
                whole &= read;
                level
            }
            None => i64::MIN,
        };
        parents.push((parent, canonical, sender_level));
    }
    Node {
        id: room.room_id().to_string(),
        joined_space: room.is_space() && room.state() == RoomState::Joined,
        children: ids(children),
        child_level,
        parents,
        bare_children: ids(bare),
        bare_parents,
        whole,
    }
}

#[cfg(test)]
mod tests {
    use matrix_sdk_base::{Error, StoreError};

    use super::given;

    /// A room without levels has the default ones; a store that fails says
    /// nothing of them.
    #[test]
    fn levels_that_the_store_failed_to_give_are_not_read() {
        assert!(given(&Err(Error::InsufficientData)));
        assert!(!given(&Err(Error::StateStore(StoreError::StoreLocked))));
    }
}
