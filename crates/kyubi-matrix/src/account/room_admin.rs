// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a room or space is set to, for everyone in it, and the edits of it
//! ([D471, D472](../../../../docs/architecture.md#decision-records)): name,
//! topic, picture, encryption, who may join and read, the public list, permissions
//! and the server access list.
//!
//! These are the room's own settings, which its homeservers hold and every
//! member sees. Kyubi's private settings for a room are in
//! `super::room_settings`.
//!
//! A followed room is read from the account's store, which the sync keeps
//! up to date, except for two things no sync brings (matrix-sdk-ui 0.20.1,
//! `room_list_service`, `DEFAULT_REQUIRED_STATE`): the server access list
//! and the entry in the public list, which are asked of the account's own
//! homeserver.
//!
//! An edit reads what it changes from the homeserver just before it writes,
//! and writes that with only the change applied, so that what someone else
//! set meanwhile stays, and fields kyubi does not know stay too. Whether it
//! is allowed and what the user is warned of is the core's
//! (`kyubi_core::moderation`, MO-11 to MO-21).

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use kyubi_core::membership::JoinRule as Joins;
use kyubi_core::moderation::server_acl::{
    AclEdit, AclHalf, AclStep, EntryFault, Host, ServerAcl, ServersAgreed, acl_step, admits,
    edited, entry_fault,
};
use kyubi_core::moderation::{
    Edit, EditRefusal, EditStep, History, LevelEdit, LevelRefusal, LevelsAgreed, LevelsPermit,
    LevelsStep, Need, Own, RoomNow, Warning, edit_step, levels_step,
};
use matrix_sdk::deserialized_responses::SyncOrStrippedState;
use matrix_sdk::event_handler::EventHandlerHandle;
use matrix_sdk::ruma::events::room::encryption::RoomEncryptionEventContent;
use matrix_sdk::ruma::events::room::history_visibility::HistoryVisibility;
use matrix_sdk::ruma::events::room::join_rules::RoomJoinRulesEventContent;
use matrix_sdk::ruma::events::room::power_levels::RoomPowerLevels;
use matrix_sdk::ruma::events::room::server_acl::RoomServerAclEventContent;
use matrix_sdk::ruma::events::space::child::SpaceChildEventContent;
use matrix_sdk::ruma::events::{AnySyncStateEvent, StateEventType, SyncStateEvent};
use matrix_sdk::ruma::room::JoinRule;
use matrix_sdk::ruma::{OwnedMxcUri, OwnedRoomId, RoomId, ServerName};
use matrix_sdk::{Client, ROOM_VERSION_RULES_FALLBACK, Room, RoomMemberships, RoomState};
use serde_json::{Map, Value, json};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tracing::Instrument as _;

use super::actor::{AccountEvent, Busy, BusyGuard};
use super::attachments::{NotUploaded, PictureError};
use super::members::{Role, role};
use super::moderation::{
    Failure, ModerationEvent, ROOM_CHANGE, Sent, Standing, Stop, Tries, failure, newest, once,
    patiently, room_of, state, stopper, unread, write_state,
};
use super::read_only::ReadOnly;
use super::resend_state::{ResendOutcome, Why, resend};
use super::room_addresses::{self, AddressRefusal, Addresses, AddressesEdit, Unmade};
use super::room_picture::{self, NewPicture};
use super::room_upgrade::{self, VersionLine};
use super::rows::{Keys, RoomKey};
use super::state_writes::{Seals, StateError, encrypts_state, would_leave};
use super::topic::{self, Topic};
use crate::account::encrypted_state::{self, StateMarks, known_on, says_so, set_name};
use crate::log_events;

/// One of a room's permissions: a power level that something needs, or that
/// someone has.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum LevelName {
    /// What a member has who is given nothing else.
    UsersDefault,
    /// Sending messages.
    EventsDefault,
    /// Changing the room's settings.
    StateDefault,
    /// Inviting people.
    Invite,
    /// Removing people.
    Kick,
    /// Banning people.
    Ban,
    /// Deleting other people's messages.
    Redact,
    /// Notifying everyone with `@room`.
    NotifyRoom,
    /// Sending events of this Matrix type.
    Event(String),
}

impl LevelName {
    /// The permissions every room has.
    pub const FIXED: [Self; 8] = [
        Self::UsersDefault,
        Self::EventsDefault,
        Self::StateDefault,
        Self::Invite,
        Self::Kick,
        Self::Ban,
        Self::Redact,
        Self::NotifyRoom,
    ];

    /// Its name for the core, which tells one permission from another by it:
    /// its place in the event, so that no type can pass for a fixed one.
    fn id(&self) -> Vec<u8> {
        let (within, key) = self.path();
        format!("{}/{key}", within.unwrap_or_default()).into_bytes()
    }

    /// The permission whose level holds where this one has none of its own:
    /// for an event type the default of settings or of messages, and else
    /// itself.
    #[must_use]
    pub fn follows(&self) -> Self {
        match self {
            Self::Event(kind) if is_setting(kind) => Self::StateDefault,
            Self::Event(_) => Self::EventsDefault,
            fixed => fixed.clone(),
        }
    }

    /// Its place in the content of `m.room.power_levels`.
    fn path(&self) -> (Option<&'static str>, &str) {
        match self {
            Self::UsersDefault => (None, "users_default"),
            Self::EventsDefault => (None, "events_default"),
            Self::StateDefault => (None, "state_default"),
            Self::Invite => (None, "invite"),
            Self::Kick => (None, "kick"),
            Self::Ban => (None, "ban"),
            Self::Redact => (None, "redact"),
            Self::NotifyRoom => (Some("notifications"), "room"),
            Self::Event(kind) => (Some("events"), kind),
        }
    }
}

/// A room's permissions, with the Matrix defaults filled in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Levels {
    /// [`LevelName::UsersDefault`].
    pub users_default: i64,
    /// [`LevelName::EventsDefault`].
    pub events_default: i64,
    /// [`LevelName::StateDefault`].
    pub state_default: i64,
    /// [`LevelName::Invite`].
    pub invite: i64,
    /// [`LevelName::Kick`].
    pub kick: i64,
    /// [`LevelName::Ban`].
    pub ban: i64,
    /// [`LevelName::Redact`].
    pub redact: i64,
    /// [`LevelName::NotifyRoom`].
    pub notify_room: i64,
    /// The types with a level of their own.
    pub events: BTreeMap<String, i64>,
}

impl From<&RoomPowerLevels> for Levels {
    fn from(levels: &RoomPowerLevels) -> Self {
        Self {
            users_default: levels.users_default.into(),
            events_default: levels.events_default.into(),
            state_default: levels.state_default.into(),
            invite: levels.invite.into(),
            kick: levels.kick.into(),
            ban: levels.ban.into(),
            redact: levels.redact.into(),
            notify_room: levels.notifications.room.into(),
            events: levels
                .events
                .iter()
                .map(|(kind, level)| (kind.to_string(), i64::from(*level)))
                .collect(),
        }
    }
}

impl Levels {
    /// The level that holds for a permission. A type with none of its own
    /// has the default of settings or of messages.
    #[must_use]
    pub fn of(&self, name: &LevelName) -> i64 {
        match name {
            LevelName::UsersDefault => self.users_default,
            LevelName::EventsDefault => self.events_default,
            LevelName::StateDefault => self.state_default,
            LevelName::Invite => self.invite,
            LevelName::Kick => self.kick,
            LevelName::Ban => self.ban,
            LevelName::Redact => self.redact,
            LevelName::NotifyRoom => self.notify_room,
            LevelName::Event(kind) => self.events.get(kind).copied().unwrap_or_else(|| {
                if is_setting(kind) {
                    self.state_default
                } else {
                    self.events_default
                }
            }),
        }
    }

    /// What an edit of this kind needs, in a room whose state is encrypted
    /// where `sealed` says so: there the homeserver asks for the level of the
    /// encrypted event, and the room for that of what is inside.
    #[must_use]
    pub fn needed(&self, kind: EditKind, sealed: bool) -> i64 {
        let kind = kind.event_type().to_string();
        let own = self.of(&LevelName::Event(kind.clone()));
        if sealed && encrypted_state::is_sealed(&kind) {
            let outer = self.events.get(encrypted_state::ENCRYPTED);
            own.max(outer.copied().unwrap_or(self.state_default))
        } else {
            own
        }
    }

    /// Whether more people could change an encrypted name than a plain one:
    /// a homeserver asks only for the level of the encrypted event.
    #[must_use]
    pub fn sealed_name_is_looser(&self) -> bool {
        let name = self.of(&LevelName::Event(StateEventType::RoomName.to_string()));
        let outer = self.events.get(encrypted_state::ENCRYPTED);
        outer.copied().unwrap_or(self.state_default) < name
    }

    fn set(&mut self, name: &LevelName, level: Option<i64>) {
        let place = match name {
            LevelName::Event(kind) => {
                match level {
                    Some(level) => self.events.insert(kind.clone(), level),
                    None => self.events.remove(kind),
                };
                return;
            }
            LevelName::UsersDefault => &mut self.users_default,
            LevelName::EventsDefault => &mut self.events_default,
            LevelName::StateDefault => &mut self.state_default,
            LevelName::Invite => &mut self.invite,
            LevelName::Kick => &mut self.kick,
            LevelName::Ban => &mut self.ban,
            LevelName::Redact => &mut self.redact,
            LevelName::NotifyRoom => &mut self.notify_room,
        };
        *place = level.unwrap_or(*place);
    }
}

/// Whether an event type is one of a room's settings (a state event) among
/// those kyubi names, so that its default is that of settings.
fn is_setting(kind: &str) -> bool {
    kind.starts_with("m.room.")
        && !matches!(
            kind,
            "m.room.message" | "m.room.encrypted" | "m.room.redaction"
        )
        || kind.starts_with("m.space.")
        || matches!(
            kind,
            "m.call.member" | "org.matrix.msc3401.call.member" | "im.vector.modular.widgets"
        )
}

/// Whether kyubi knows which default holds for an event type that a room
/// gives no level of its own: that of settings or that of messages.
pub(super) fn default_known(kind: &str) -> bool {
    is_setting(kind)
        || matches!(kind, "m.reaction" | "m.sticker")
        || kind.starts_with("m.room.")
        || kind.starts_with("org.matrix.msc3381.poll.")
}

/// What an edit is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EditKind {
    /// The name.
    Name,
    /// The topic.
    Topic,
    /// The picture.
    Picture,
    /// Encryption.
    Encrypt,
    /// Encryption of the name, the topic and the rest of the state.
    EncryptState,
    /// The addresses.
    Addresses,
    /// Who may join.
    Join,
    /// Who may read what was said before.
    History,
    /// The public list.
    Listed,
    /// The permissions.
    Levels,
    /// The server access list.
    Servers,
    /// The version. No edit changes it: another room takes this one's place
    /// (`room_upgrade.rs`).
    Upgrade,
}

impl EditKind {
    /// The kind as a written-out word, for the log outline and snapshots.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Name => "name",
            Self::Topic => "topic",
            Self::Picture => "picture",
            Self::Encrypt => "encrypt",
            Self::EncryptState => "encrypt_state",
            Self::Join => "join",
            Self::History => "history",
            Self::Addresses => "addresses",
            Self::Listed => "listed",
            Self::Levels => "levels",
            Self::Servers => "servers",
            Self::Upgrade => "upgrade",
        }
    }

    /// The state event it writes, whose level it needs. The public list is
    /// no event; a homeserver asks for the level of the room's main address
    /// (Synapse, `handlers/directory.py`, `edit_published_room_list`).
    pub(super) const fn event_type(self) -> StateEventType {
        match self {
            Self::Name => StateEventType::RoomName,
            Self::Topic => StateEventType::RoomTopic,
            Self::Picture => StateEventType::RoomAvatar,
            Self::Encrypt | Self::EncryptState => StateEventType::RoomEncryption,
            Self::Join => StateEventType::RoomJoinRules,
            Self::History => StateEventType::RoomHistoryVisibility,
            Self::Listed | Self::Addresses => StateEventType::RoomCanonicalAlias,
            Self::Levels => StateEventType::RoomPowerLevels,
            Self::Servers => StateEventType::RoomServerAcl,
            Self::Upgrade => StateEventType::RoomTombstone,
        }
    }
}

/// A server access list, as text.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct Servers {
    /// The servers let in, `*` and `?` standing for any text and any one
    /// character.
    pub allow: Vec<String>,
    /// The servers kept out, whatever `allow` says.
    pub deny: Vec<String>,
    /// Whether servers named by an IP address are let in at all.
    pub ip_literals: bool,
}

impl std::fmt::Debug for Servers {
    /// Counts only: the entries name homeservers.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Servers")
            .field("allow", &self.allow.len())
            .field("deny", &self.deny.len())
            .field("ip_literals", &self.ip_literals)
            .finish()
    }
}

impl From<RoomServerAclEventContent> for Servers {
    fn from(content: RoomServerAclEventContent) -> Self {
        Self {
            allow: content.allow,
            deny: content.deny,
            ip_literals: content.allow_ip_literals,
        }
    }
}

fn bytes(entries: &[String]) -> Vec<Vec<u8>> {
    entries
        .iter()
        .map(|entry| entry.as_bytes().to_vec())
        .collect()
}

fn texts(entries: &[Vec<u8>]) -> Vec<String> {
    entries
        .iter()
        .map(|entry| String::from_utf8_lossy(entry).into_owned())
        .collect()
}

impl Servers {
    fn core(&self) -> ServerAcl {
        ServerAcl {
            allow: bytes(&self.allow),
            deny: bytes(&self.deny),
            ip_literals: self.ip_literals,
        }
    }
}

impl Servers {
    /// What `current` becomes by `edit`, as the core edits it; `None` is a
    /// room without a list, which lets every server in.
    #[must_use]
    pub fn edited(current: Option<&Self>, edit: &ServersEdit) -> Self {
        let current = current.map(Self::core);
        let new = edited(current.as_ref(), &edit.core());
        Self {
            allow: texts(&new.allow),
            deny: texts(&new.deny),
            ip_literals: new.ip_literals,
        }
    }

    /// Whether the list lets each of the servers `names` in, in their
    /// order; a name that is none is kept out.
    #[must_use]
    pub fn lets_in<'a>(&self, names: impl IntoIterator<Item = &'a str>) -> Vec<bool> {
        let list = self.core();
        names
            .into_iter()
            .map(|name| {
                ServerName::parse(name).is_ok_and(|server| admits(Some(&list), &host(&server)))
            })
            .collect()
    }
}

/// The entry that names the server `name` and no other: the name without
/// its port, which a list does not compare.
#[must_use]
pub fn entry_of(name: &str) -> String {
    ServerName::parse(name).map_or_else(|_none| name.to_owned(), |s| s.host().to_owned())
}

/// Why `entry` can be no entry of a server access list, if it cannot.
#[must_use]
pub fn fault_of(entry: &str) -> Option<EntryFault> {
    entry_fault(entry.as_bytes())
}

/// A change of a server access list.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct ServersEdit {
    /// Entries to let in.
    pub allow_add: Vec<String>,
    /// Entries no longer let in.
    pub allow_remove: Vec<String>,
    /// Entries to keep out.
    pub deny_add: Vec<String>,
    /// Entries no longer kept out.
    pub deny_remove: Vec<String>,
    /// Whether servers named by an IP address are let in, if that changes.
    pub ip_literals: Option<bool>,
}

impl ServersEdit {
    fn core(&self) -> AclEdit {
        AclEdit {
            allow_add: bytes(&self.allow_add),
            allow_remove: bytes(&self.allow_remove),
            deny_add: bytes(&self.deny_add),
            deny_remove: bytes(&self.deny_remove),
            ip_literals: self.ip_literals,
        }
    }
}

impl std::fmt::Debug for ServersEdit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ServersEdit").finish_non_exhaustive()
    }
}

/// A server with people in the room.
#[derive(Clone, PartialEq, Eq)]
pub struct MemberServer {
    /// Its name, to draw only.
    pub name: String,
    /// How many of the room's members it has.
    pub members: u64,
    /// How many of them are creators of the room (MSC4289).
    pub creators: u64,
    /// How many are administrators, as the member list counts them
    /// ([`Role`]).
    pub admins: u64,
    /// How many are moderators, likewise.
    pub moderators: u64,
    /// Whether it is this account's own.
    pub own: bool,
}

impl std::fmt::Debug for MemberServer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MemberServer")
            .field("members", &self.members)
            .field("own", &self.own)
            .finish_non_exhaustive()
    }
}

/// What a room is set to. Text other people wrote: it is in no log.
#[derive(Clone, PartialEq, Eq)]
pub struct RoomAdmin {
    /// Whether it is a space.
    pub space: bool,
    /// Its name, where one is set.
    pub name: Option<String>,
    /// Its topic, where one is set.
    pub topic: Option<Topic>,
    /// Whether it was given a picture.
    pub picture: bool,
    /// Its addresses.
    pub addresses: Result<Addresses, Failure>,
    /// How it has them, if its state is encrypted and was read.
    pub sealed: Option<StateMarks>,
    /// Whether its state is encrypted.
    pub state_encrypted: bool,
    /// Its version, and whether it can be upgraded.
    pub version: VersionLine,
    /// What the core's edits compare with.
    pub now: RoomNow,
    /// Whether it is in the homeserver's public list; `None` where the
    /// homeserver did not say.
    pub listed: Option<bool>,
    /// The join rules its version has.
    pub joins: Vec<Joins>,
    /// The rooms whose members may join, or could be let in: those its rule
    /// names, or without one the joined spaces it is in.
    pub let_in: Vec<RoomKey>,
    /// Its permissions.
    pub levels: Levels,
    /// This account's own standing.
    pub own: Own,
    /// Its server access list, `None` where it has none.
    pub servers: Result<Option<Servers>, Failure>,
    /// The servers of its members, the most members first.
    pub present: Result<Vec<MemberServer>, Failure>,
}

impl std::fmt::Debug for RoomAdmin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RoomAdmin")
            .field("space", &self.space)
            .field("levels", &self.levels)
            .field("servers", &self.servers)
            .finish_non_exhaustive()
    }
}

impl RoomAdmin {
    /// Why the core refuses this account every edit of `kind` in `room`, if
    /// it does: for drawing which controls can be used. The edit itself is
    /// judged again when it is made.
    #[must_use]
    pub fn refuses(&self, room: RoomKey, kind: EditKind) -> Option<EditRefusal> {
        // The core asks the same of whoever makes an edit, whatever the edit
        // is: to be in the room, and to have the level its event takes. A
        // name is never refused for being the same.
        let needed = self.levels.needed(kind, self.state_encrypted);
        match edit_step(room.0, Edit::Name, self.own, needed, self.now, None) {
            EditStep::Refuse(refusal) => Some(refusal),
            EditStep::Ask(_) | EditStep::Do(_) => None,
        }
    }
}

/// A followed room was read, or could not be.
#[derive(Debug)]
pub struct RoomEvent {
    /// The room.
    pub room: RoomKey,
    /// What it is set to.
    pub outcome: Result<Box<RoomAdmin>, Failure>,
}

/// One level to set, or `None` to have the type follow the default again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LevelChange {
    /// The permission.
    pub name: LevelName,
    /// Its new level. Only [`LevelName::Event`] can have none.
    pub level: Option<i64>,
}

/// One change of what a room is set to.
#[derive(Clone, PartialEq, Eq)]
pub enum RoomEdit {
    /// Its name; empty for none.
    Name(String),
    /// Its topic, as Markdown (D950); empty for none.
    Topic(String),
    /// Its picture, cleaned; `None` for none.
    Picture(Option<NewPicture>),
    /// Encryption, which cannot be turned off again.
    Encrypt,
    /// Encryption of the name, the topic and the rest of the state (D1093),
    /// and of the messages with it where they are not encrypted yet. It
    /// cannot be turned off again either.
    EncryptState,
    /// Who may join, and the rooms whose members a restricted rule lets in:
    /// those the user was shown ([`RoomAdmin::let_in`]). Rooms that the
    /// restricted rule there is names already stay instead.
    Join(Joins, Vec<RoomKey>),
    /// Who may read what was said before.
    History(History),
    /// Its addresses.
    Addresses(AddressesEdit),
    /// Whether it is in the homeserver's public list.
    Listed(bool),
    /// Its permissions.
    Levels(Vec<LevelChange>),
    /// Its server access list.
    Servers(ServersEdit),
}

impl RoomEdit {
    /// What it is about.
    #[must_use]
    pub const fn kind(&self) -> EditKind {
        match self {
            Self::Name(_) => EditKind::Name,
            Self::Topic(_) => EditKind::Topic,
            Self::Picture(_) => EditKind::Picture,
            Self::Encrypt => EditKind::Encrypt,
            Self::EncryptState => EditKind::EncryptState,
            Self::Join(..) => EditKind::Join,
            Self::History(_) => EditKind::History,
            Self::Addresses(_) => EditKind::Addresses,
            Self::Listed(_) => EditKind::Listed,
            Self::Levels(_) => EditKind::Levels,
            Self::Servers(_) => EditKind::Servers,
        }
    }
}

impl std::fmt::Debug for RoomEdit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.kind().name())
    }
}

/// What the user is asked before a change.
#[derive(Clone, PartialEq, Eq)]
pub enum Question {
    /// The core's warning of a setting.
    Setting(Warning),
    /// What the new permissions do.
    Levels {
        /// The room asked about.
        room: RoomKey,
        /// What everyone could newly do.
        opens: Vec<LevelName>,
        /// Whether this account's own power would fall, which it could not
        /// take back itself.
        own_falls: bool,
    },
    /// Addresses would lead nowhere, and anybody of the account's homeserver
    /// could take them for another room.
    Addresses {
        /// The room asked about.
        room: RoomKey,
        /// The addresses.
        names: Vec<String>,
    },
    /// Servers with members here would newly be shut out.
    Servers {
        /// The room asked about.
        room: RoomKey,
        /// The servers.
        names: Vec<String>,
    },
}

impl Question {
    /// The question as a written-out word, for the log outline and
    /// snapshots.
    #[must_use]
    pub const fn name(&self) -> &'static str {
        match self {
            Self::Setting(Warning::CannotUndo) => "cannot_undo",
            Self::Setting(Warning::AnyoneJoins) => "anyone_joins",
            Self::Setting(Warning::AnyoneReads) => "anyone_reads",
            Self::Levels {
                own_falls: true, ..
            } => "own_level_falls",
            Self::Levels { .. } => "everyone_may",
            Self::Addresses { .. } => "frees_addresses",
            Self::Servers { .. } => "shuts_out",
        }
    }
}

impl std::fmt::Debug for Question {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

/// One change of one room.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoomChange {
    /// The room.
    pub room: RoomKey,
    /// The change.
    pub edit: RoomEdit,
    /// The question the user agreed to. One that names more by now is asked
    /// again.
    pub agreed: Option<Question>,
}

/// What came of one change.
#[derive(Clone, PartialEq, Eq)]
pub enum EditAnswer {
    /// A dry run: it would be sent.
    Ready,
    /// Nothing was sent: the user is asked first.
    Asks(Question),
    /// Nothing was sent, for this reason.
    Refused(EditRefusal),
    /// Nothing was sent: this account may not change this permission so.
    LevelRefused(LevelName, LevelRefusal),
    /// Nothing was sent: this is no entry of a server access list.
    Entry(String, EntryFault),
    /// Nothing was sent: the list would shut out the account's own server,
    /// and with it the account.
    ShutsOutOwn,
    /// Nothing was sent: there is no space whose members could be let in.
    NoSpace,
    /// Nothing was sent: the topic hides text and is too long to be sent
    /// formatted, and as it was typed it would show that text.
    SpoilerTooLong,
    /// The room is as it was: the new picture was not uploaded.
    Picture(PictureError),
    /// The homeserver did not take all of the addresses. What came before is
    /// done.
    Address(AddressRefusal),
    /// Done.
    Done,
    /// The state is encrypted from now on, but not all of what the room had
    /// was sent again, encrypted.
    StateLeft(ResendOutcome),
    /// Not done, or not known to be done.
    Failed(Failure),
}

impl EditAnswer {
    /// The answer as a written-out word, for the log outline and snapshots.
    #[must_use]
    pub const fn name(&self) -> &'static str {
        match self {
            Self::Ready => "ready",
            Self::Asks(question) => question.name(),
            Self::Refused(EditRefusal::NotInRoom) => "not_in_room",
            Self::Refused(EditRefusal::Level(_)) => "level",
            Self::Refused(EditRefusal::Unchanged) => "unchanged",
            Self::LevelRefused(_, LevelRefusal::HeldAbove) => "held_above",
            Self::LevelRefused(_, LevelRefusal::AboveOwn) => "above_own",
            Self::Entry(..) => "entry",
            Self::ShutsOutOwn => "shuts_out_own",
            Self::NoSpace => "no_space",
            Self::SpoilerTooLong => "spoiler_too_long",
            Self::Picture(_) => "picture",
            Self::Address(refusal) => refusal.name(),
            Self::Done => "done",
            Self::StateLeft(_) => "state_left",
            Self::Failed(failure) => failure.name(),
        }
    }

    /// Whether it was tried and failed: a question, a refusal known before
    /// anything was sent and the user's own stop are none of that.
    pub(super) const fn broke(&self) -> bool {
        match self {
            Self::StateLeft(_) | Self::Picture(_) | Self::Address(_) => true,
            Self::Failed(failure) => !matches!(failure, Failure::Stopped),
            _ => false,
        }
    }
}

impl std::fmt::Debug for EditAnswer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

/// The core's join rule of ruma's.
pub(super) const fn joins(rule: Option<&JoinRule>) -> Joins {
    match rule {
        Some(JoinRule::Public) => Joins::Public,
        Some(JoinRule::Knock) => Joins::Knock,
        Some(JoinRule::Restricted(_)) => Joins::Restricted,
        Some(JoinRule::KnockRestricted(_)) => Joins::KnockRestricted,
        Some(JoinRule::Invite) => Joins::Invite,
        Some(JoinRule::Private) => Joins::Private,
        // A rule ruma does not know, or none held.
        _ => Joins::Other,
    }
}

/// The Matrix word of a join rule; `None` for one that cannot be set.
const fn joins_word(rule: Joins) -> Option<&'static str> {
    match rule {
        Joins::Public => Some("public"),
        Joins::Knock => Some("knock"),
        Joins::Restricted => Some("restricted"),
        Joins::KnockRestricted => Some("knock_restricted"),
        Joins::Invite => Some("invite"),
        Joins::Private | Joins::Other => None,
    }
}

pub(super) fn history(visibility: &HistoryVisibility) -> History {
    match visibility {
        HistoryVisibility::WorldReadable => History::World,
        HistoryVisibility::Shared => History::Shared,
        HistoryVisibility::Invited => History::Invited,
        HistoryVisibility::Joined => History::Joined,
        _ => History::Other,
    }
}

pub(super) const fn history_word(history: History) -> Option<&'static str> {
    match history {
        History::World => Some("world_readable"),
        History::Shared => Some("shared"),
        History::Invited => Some("invited"),
        History::Joined => Some("joined"),
        History::Other => None,
    }
}

/// A server as the core compares it: its name without the port.
fn host(server: &ServerName) -> Host {
    Host {
        name: server.host().as_bytes().to_vec(),
        ip: server.is_ip_literal(),
    }
}

/// The servers of a room's joined members, the most members first. Asks the
/// homeserver for the member list where the store does not hold it all, and
/// where it is read `anew`, since a sync can leave a member out (B410).
async fn present(room: &Room, anew: bool) -> Result<Vec<(MemberServer, Host)>, Failure> {
    if anew {
        room.mark_members_missing();
    }
    let members = room
        .members(RoomMemberships::JOIN)
        .await
        .map_err(|_unread| Failure::Unreadable)?;
    let people = members.iter().map(|member| {
        let role = role(&member.suggested_role_for_power_level());
        (member.user_id().server_name(), role)
    });
    Ok(by_server(people, room.own_user_id().server_name()))
}

/// The servers of `people`, the most people first, with how many of them
/// lead the room. `own` is this account's server.
fn by_server<'a>(
    people: impl Iterator<Item = (&'a ServerName, Role)>,
    own: &ServerName,
) -> Vec<(MemberServer, Host)> {
    let mut counted: BTreeMap<&ServerName, MemberServer> = BTreeMap::new();
    for (name, role) in people {
        let server = counted.entry(name).or_insert_with(|| MemberServer {
            name: name.to_string(),
            members: 0,
            creators: 0,
            admins: 0,
            moderators: 0,
            own: name == own,
        });
        server.members += 1;
        match role {
            Role::Creator => server.creators += 1,
            Role::Administrator => server.admins += 1,
            Role::Moderator => server.moderators += 1,
            Role::User => {}
        }
    }
    let mut servers: Vec<_> = counted
        .into_iter()
        .map(|(name, server)| (server, host(name)))
        .collect();
    servers.sort_by_key(|(server, _)| std::cmp::Reverse(server.members));
    servers
}

/// The joined spaces that list `room`, from the store.
pub(super) async fn spaces_of(client: &Client, room: &Room) -> Vec<Room> {
    let mut spaces = Vec::new();
    for space in client.joined_space_rooms() {
        let child = space
            .get_state_event_static_for_key::<SpaceChildEventContent, _>(room.room_id())
            .await
            .ok()
            .flatten()
            .and_then(|event| event.deserialize().ok());
        let lists = matches!(
            child,
            Some(SyncOrStrippedState::Sync(
                SyncStateEvent::Original(event)
            )) if !event.content.via.is_empty()
        );
        if lists {
            spaces.push(space);
        }
    }
    spaces
}

/// The rooms a restricted join rule names.
pub(super) fn named_rooms(rule: Option<&JoinRule>) -> Vec<&RoomId> {
    use matrix_sdk::ruma::room::AllowRule;
    match rule {
        Some(JoinRule::Restricted(rule) | JoinRule::KnockRestricted(rule)) => rule
            .allow
            .iter()
            .filter_map(|allow| match allow {
                AllowRule::RoomMembership(membership) => Some(&*membership.room_id),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// The join rules a room's version has, the most open first.
pub(super) fn joins_of(room: &Room) -> Vec<Joins> {
    let rules = room
        .version()
        .and_then(|version| version.rules())
        .unwrap_or(ROOM_VERSION_RULES_FALLBACK)
        .authorization;
    [
        (Joins::Public, true),
        (Joins::KnockRestricted, rules.knock_restricted_join_rule),
        (Joins::Restricted, rules.restricted_join_rule),
        (Joins::Knock, rules.knocking),
        (Joins::Invite, true),
    ]
    .into_iter()
    .filter_map(|(rule, has)| has.then_some(rule))
    .collect()
}

/// Whether the room is in the homeserver's public list, as it says.
pub(super) async fn listed(client: &Client, room: &Room, stop: &mut Stop) -> Result<bool, Failure> {
    use matrix_sdk::ruma::api::client::directory::get_room_visibility;
    use matrix_sdk::ruma::api::client::room::Visibility;
    let request = get_room_visibility::v3::Request::new(room.room_id().to_owned());
    patiently(stop, || {
        let request = client.send(request.clone()).with_request_config(once());
        async move {
            request
                .await
                .map(|answer| answer.visibility == Visibility::Public)
                .map_err(Into::into)
        }
    })
    .await
    .map_err(unread)
}

/// The room's server access list as the homeserver holds it.
async fn servers(
    client: &Client,
    room: &Room,
    stop: &mut Stop,
) -> Result<Option<(Servers, Map<String, Value>)>, Failure> {
    let content = state(client, room, StateEventType::RoomServerAcl, "", stop).await?;
    content
        .map(|content| {
            serde_json::from_value::<RoomServerAclEventContent>(Value::Object(content.clone()))
                .map(|read| (read.into(), content))
                .map_err(|_unread| Failure::Unreadable)
        })
        .transpose()
}

/// What a room is set to, from the store.
pub(super) fn now(room: &Room, listed: bool) -> RoomNow {
    RoomNow {
        encrypted: room.encryption_state().is_encrypted(),
        join: joins(room.join_rule().as_ref()),
        history: history(&room.history_visibility_or_default()),
        listed,
    }
}

/// Reads all of a room for the Manage view.
async fn read(client: &Client, keys: &Keys, room: &Room) -> Result<Box<RoomAdmin>, Failure> {
    let (_never, mut stop) = stopper();
    let standing = Standing::held(room).await?;
    let public = listed(client, room, &mut stop).await.ok();
    let rule = room.join_rule();
    let mut let_in: Vec<RoomKey> = named_rooms(rule.as_ref())
        .into_iter()
        .map(|id| keys.room(id))
        .collect();
    if let_in.is_empty() {
        let_in = spaces_of(client, room)
            .await
            .iter()
            .map(|space| keys.room(space.room_id()))
            .collect();
    }
    Ok(Box::new(RoomAdmin {
        space: room.is_space(),
        name: set_name(keys, room).filter(|name| !name.is_empty()),
        topic: topic::Held::default().read(keys, room).await,
        picture: encrypted_state::room_avatar(keys, room).is_some(),
        addresses: room_addresses::read(client, room, &mut stop)
            .await
            .map(|(addresses, _)| addresses),
        sealed: keys.sealed_state().marks(room.room_id()),
        state_encrypted: known_on(keys, room),
        version: room_upgrade::version_line(client, keys, room, &standing).await,
        now: now(room, public.unwrap_or(false)),
        listed: public,
        joins: joins_of(room),
        let_in,
        levels: Levels::from(&standing.levels),
        own: standing.own(),
        servers: servers(client, room, &mut stop)
            .await
            .map(|held| held.map(|(servers, _)| servers)),
        present: present(room, false)
            .await
            .map(|servers| servers.into_iter().map(|(server, _)| server).collect()),
    }))
}

/// A followed room: its event handler and the task that reads it.
pub(super) struct Followed {
    reads: Reader,
    handler: Option<EventHandlerHandle>,
    task: JoinHandle<()>,
}

/// Asks for a followed room to be read again.
#[derive(Clone)]
pub(super) struct Reader(mpsc::UnboundedSender<Option<BusyGuard>>);

impl Reader {
    /// Reads the room again. A room no longer followed is not read.
    pub(super) fn read_again(&self) {
        let _gone = self.0.send(None);
    }
}

impl Followed {
    /// Reads the room again; whether it is still followed. `busy` is held
    /// until the answer is sent.
    pub(super) fn read_again(&self, busy: Option<BusyGuard>) -> bool {
        self.reads.0.send(busy).is_ok()
    }

    /// What reads this room again, for a task.
    pub(super) fn reader(&self) -> Reader {
        self.reads.clone()
    }

    /// Stops following.
    pub(super) fn end(self, client: &Client) {
        if let Some(handler) = self.handler {
            client.remove_event_handler(handler);
        }
        self.task.abort();
    }
}

/// Reads a room and follows it: whenever a setting of it changes it is read
/// again, and where a setting came encrypted, once that has been read. A room the client does not hold is answered at once and not
/// followed.
pub(super) fn follow(
    client: &Client,
    keys: &Keys,
    events: &mpsc::UnboundedSender<AccountEvent>,
    busy: &Busy,
    room: RoomKey,
) -> Option<Followed> {
    let say = {
        let events = events.clone();
        move |outcome: Result<Box<RoomAdmin>, Failure>| {
            log_events::ended!(
                outcome.is_ok(), debug | warn,
                name: log_events::ACCOUNT_ROOM_ADMIN_READ,
                outcome = match &outcome {
                    Ok(_) => "read",
                    Err(failure) => failure.name(),
                }
            );
            events
                .send(AccountEvent::Moderation(ModerationEvent::Room(RoomEvent {
                    room,
                    outcome,
                })))
                .is_ok()
        }
    };
    let sdk_room = match room_of(client, keys, room) {
        Ok(sdk_room) => sdk_room,
        Err(failure) => {
            say(Err(failure));
            return None;
        }
    };
    let (reads, mut wanted) = mpsc::unbounded_channel::<Option<BusyGuard>>();
    let changed = reads.clone();
    let handler = sdk_room.add_event_handler(move |event: AnySyncStateEvent| {
        let changed = changed.clone();
        async move {
            // People come and go all the time; who is here is read with the
            // rest, when a setting changes or the view asks.
            if event.event_type() != StateEventType::RoomMember {
                let _gone = changed.send(None);
            }
        }
    });
    let _queued = reads.send(Some(busy.raise()));
    let (client, keys, busy) = (client.clone(), keys.clone(), busy.clone());
    let mut opened = keys.sealed_state().changes();
    let task = tokio::spawn(
        async move {
            let mut said = None;
            loop {
                let first = tokio::select! {
                    first = wanted.recv() => match first {
                        Some(first) => first,
                        None => break,
                    },
                    Ok(()) = opened.changed() => {
                        if keys.sealed_state().marks(sdk_room.room_id()) == said {
                            continue;
                        }
                        None
                    }
                };
                let mut held = vec![first];
                while let Ok(next) = wanted.try_recv() {
                    held.push(next);
                }
                let _busy = busy.raise();
                let outcome = read(&client, &keys, &sdk_room).await;
                if let Ok(admin) = &outcome {
                    said = admin.sealed;
                }
                if !say(outcome) {
                    break;
                }
                drop(held);
            }
        }
        .in_current_span(),
    );
    Some(Followed {
        reads: Reader(reads),
        handler: Some(handler),
        task,
    })
}

/// The level a permission has in the event's content, where it is written
/// there. Older room versions also hold levels as text.
fn written_level(content: &Map<String, Value>, name: &LevelName) -> Option<i64> {
    let (within, key) = name.path();
    let level = match within {
        Some(within) => content.get(within)?.get(key)?,
        None => content.get(key)?,
    };
    level
        .as_i64()
        .or_else(|| level.as_str().and_then(|text| text.trim().parse().ok()))
}

/// Writes one level into the event's content, or takes it out.
pub(super) fn write_level(content: &mut Map<String, Value>, name: &LevelName, level: Option<i64>) {
    let (within, key) = name.path();
    let place = match within {
        None => Some(content),
        Some(within) => content
            .entry(within)
            .or_insert_with(|| Value::Object(Map::new()))
            .as_object_mut(),
    };
    if let Some(place) = place {
        match level {
            Some(level) => place.insert(key.to_owned(), level.into()),
            None => place.remove(key),
        };
    }
}

/// A room's power levels and what they give this account, from one reading of
/// one event.
#[derive(Clone)]
pub struct Permissions {
    /// The levels that hold, the Matrix defaults filled in.
    pub levels: Levels,
    /// The event's content, with whatever else it holds.
    pub content: Map<String, Value>,
    /// This account's standing.
    pub own: Own,
    /// Whether the event names this account, rather than give it what
    /// everyone has.
    pub own_listed: bool,
}

impl From<&Standing> for Permissions {
    fn from(standing: &Standing) -> Self {
        Self {
            levels: Levels::from(&standing.levels),
            content: standing.content.clone(),
            own: standing.own(),
            own_listed: standing.own_listed(),
        }
    }
}

/// New permissions as the core judged them.
pub(super) struct LevelsJudged<'a> {
    pub(super) step: LevelsStep,
    /// The changes beside that of what everyone has, in their order.
    edits: Vec<&'a LevelChange>,
    /// The permissions the core was told of, in its order.
    names: Vec<LevelName>,
}

/// Judges new permissions. What everyone has is judged by itself, whatever
/// its place: the account's own power may hang on it.
pub(super) fn levels_judged<'a>(
    room: RoomKey,
    held: &Permissions,
    changes: &'a [LevelChange],
    agreed: Option<&Question>,
) -> LevelsJudged<'a> {
    let edit = |name: &LevelName, new| LevelEdit {
        old: written_level(&held.content, name),
        new,
    };
    let (defaults, edits): (Vec<_>, Vec<_>) = changes
        .iter()
        .filter(|change| change.level.is_some() || matches!(change.name, LevelName::Event(_)))
        .partition(|change| change.name == LevelName::UsersDefault);
    let now = written_level(&held.content, &LevelName::UsersDefault);
    let default = edit(
        &LevelName::UsersDefault,
        defaults.last().map_or(now, |change| change.level),
    );
    let before = held.levels.clone();
    let mut after = before.clone();
    for change in defaults.iter().chain(&edits) {
        after.set(&change.name, change.level);
    }
    // What everyone has is not a thing to be allowed; the rest is.
    let names: Vec<LevelName> = LevelName::FIXED
        .into_iter()
        .filter(|name| *name != LevelName::UsersDefault)
        .chain(
            before
                .events
                .keys()
                .chain(after.events.keys())
                .collect::<BTreeSet<_>>()
                .into_iter()
                .map(|kind| LevelName::Event(kind.clone())),
        )
        .collect();
    let needs: Vec<_> = names
        .iter()
        .map(|name| Need {
            name: name.id(),
            before: before.of(name),
            after: after.of(name),
        })
        .collect();
    let agreed = match agreed {
        Some(Question::Levels {
            room,
            opens,
            own_falls,
        }) => Some(LevelsAgreed {
            room: room.0,
            opens: opens.iter().map(LevelName::id).collect(),
            own_falls: *own_falls,
        }),
        _ => None,
    };
    let core: Vec<_> = edits
        .iter()
        .map(|change| edit(&change.name, change.level))
        .collect();
    let step = levels_step(
        room.0,
        held.own,
        before.needed(EditKind::Levels, false),
        held.own_listed,
        default,
        &core,
        &needs,
        agreed.as_ref(),
    );
    LevelsJudged { step, edits, names }
}

impl LevelsJudged<'_> {
    /// The permit, or the answer where there is none.
    pub(super) fn permit(self, room: RoomKey) -> Result<LevelsPermit, EditAnswer> {
        match self.step {
            LevelsStep::Refuse(refusal) => Err(EditAnswer::Refused(refusal)),
            LevelsStep::Entry(at, refusal) => Err(EditAnswer::LevelRefused(
                at.and_then(|at| self.edits.get(at))
                    .map_or(LevelName::UsersDefault, |change| change.name.clone()),
                refusal,
            )),
            LevelsStep::Ask(opens, own_falls) => Err(EditAnswer::Asks(Question::Levels {
                room,
                opens: opens
                    .into_iter()
                    .filter_map(|at| self.names.get(at).cloned())
                    .collect(),
                own_falls,
            })),
            LevelsStep::Do(permit) => Ok(permit),
        }
    }
}

/// Judges new permissions, and gives the content that sets them where they
/// are allowed.
fn judge_levels(
    room: RoomKey,
    standing: &Standing,
    changes: &[LevelChange],
    agreed: Option<&Question>,
) -> Result<Map<String, Value>, EditAnswer> {
    let judged = levels_judged(room, &Permissions::from(standing), changes, agreed);
    let edits = judged.edits.clone();
    let permit = judged.permit(room)?;
    let mut content = standing.content.clone();
    write_level(&mut content, &LevelName::UsersDefault, permit.default().new);
    for (change, edit) in edits.iter().zip(permit.edits()) {
        write_level(&mut content, &change.name, edit.new);
    }
    Ok(content)
}

/// Judges a change of a server access list, and gives the content of the
/// new one where it is allowed.
fn judge_servers(
    room: RoomKey,
    standing: &Standing,
    held: Option<(Servers, Map<String, Value>)>,
    edit: &ServersEdit,
    own: &Host,
    present: &[(MemberServer, Host)],
    agreed: Option<&Question>,
) -> Result<Map<String, Value>, EditAnswer> {
    let (acl, mut content) = match held {
        Some((servers, content)) => (Some(servers.core()), content),
        None => (None, Map::new()),
    };
    let hosts: Vec<Host> = present
        .iter()
        .map(|(_, host)| Host {
            name: host.name.clone(),
            ip: host.ip,
        })
        .collect();
    // The names agreed to, as the core compares them: without a port.
    let agreed = match agreed {
        Some(Question::Servers { room, names }) => Some(ServersAgreed {
            room: room.0,
            names: names
                .iter()
                .filter_map(|name| ServerName::parse(name).ok())
                .map(|name| host(&name).name)
                .collect(),
        }),
        _ => None,
    };
    let step = acl_step(
        room.0,
        standing.own(),
        Levels::from(&standing.levels).needed(EditKind::Servers, false),
        acl.as_ref(),
        &edit.core(),
        own,
        &hosts,
        agreed.as_ref(),
    );
    match step {
        AclStep::Refuse(refusal) => Err(EditAnswer::Refused(refusal)),
        AclStep::Entry(half, at, fault) => {
            let added = match half {
                AclHalf::Allow => &edit.allow_add,
                AclHalf::Deny => &edit.deny_add,
            };
            let entry = added.get(at).cloned().unwrap_or_default();
            Err(EditAnswer::Entry(entry, fault))
        }
        AclStep::ShutsOutOwn => Err(EditAnswer::ShutsOutOwn),
        AclStep::Ask(out) => Err(EditAnswer::Asks(Question::Servers {
            room,
            names: out
                .into_iter()
                .filter_map(|at| present.get(at).map(|(server, _)| server.name.clone()))
                .collect(),
        })),
        AclStep::Do(permit) => {
            let new = permit.list();
            content.insert("allow".to_owned(), texts(&new.allow).into());
            content.insert("deny".to_owned(), texts(&new.deny).into());
            content.insert("allow_ip_literals".to_owned(), new.ip_literals.into());
            Ok(content)
        }
    }
}

/// The join rule in an event's content.
pub(super) fn held_rule(content: Option<&Map<String, Value>>) -> Option<JoinRule> {
    let content = Value::Object(content?.clone());
    let read = serde_json::from_value::<RoomJoinRulesEventContent>(content).ok()?;
    Some(read.join_rule)
}

/// The join rule in an event's content, as the core has it.
fn held_joins(content: Option<&Map<String, Value>>) -> Joins {
    joins(held_rule(content).as_ref())
}

/// The history visibility in an event's content; without an event it is
/// `shared`, as the specification has it.
pub(super) fn held_history(content: Option<&Map<String, Value>>) -> History {
    let word = content
        .and_then(|content| content.get("history_visibility"))
        .and_then(Value::as_str)
        .unwrap_or("shared");
    history(&HistoryVisibility::from(word))
}

/// Writes a new join rule over `content`. The rooms a restricted rule names
/// already stay; otherwise it names `rooms`. Rooms left behind by a rule
/// that does not use them are not let in.
pub(super) fn write_join(
    content: &mut Map<String, Value>,
    rule: Joins,
    rooms: &[OwnedRoomId],
) -> Result<(), EditAnswer> {
    let Some(word) = joins_word(rule) else {
        return Err(EditAnswer::Failed(Failure::Refused));
    };
    let restricted = |rule| matches!(rule, Joins::Restricted | Joins::KnockRestricted);
    let held = restricted(held_joins(Some(content)));
    let named = content
        .remove("allow")
        .filter(|allow| held && allow.as_array().is_some_and(|allow| !allow.is_empty()));
    if restricted(rule) {
        let allow = match named {
            Some(allow) => allow,
            None if rooms.is_empty() => return Err(EditAnswer::NoSpace),
            None => rooms
                .iter()
                .map(|room| json!({ "type": "m.room_membership", "room_id": room }))
                .collect(),
        };
        content.insert("allow".to_owned(), allow);
    }
    content.insert("join_rule".to_owned(), word.into());
    Ok(())
}

/// Has `content`, of a room's `m.room.encryption`, say that the state is
/// encrypted too. What it says of the messages stays: a client may refuse
/// another algorithm or rotation.
fn write_encryption(content: &mut Map<String, Value>) -> Result<(), EditAnswer> {
    if !content.contains_key("algorithm") {
        let new = RoomEncryptionEventContent::with_recommended_defaults();
        let Ok(Value::Object(new)) = serde_json::to_value(new) else {
            return Err(EditAnswer::Failed(Failure::Refused));
        };
        *content = new;
    }
    content.insert(encrypted_state::UNSTABLE_FLAG.to_owned(), true.into());
    Ok(())
}

/// One change under way.
struct Change<'a> {
    client: &'a Client,
    keys: &'a Keys,
    read_only: &'a ReadOnly,
    room: &'a Room,
    key: RoomKey,
    standing: &'a Standing,
    agreed: Option<&'a Question>,
    /// The address of the new picture, once it is uploaded.
    picture: Option<&'a OwnedMxcUri>,
    dry: bool,
}

impl Change<'_> {
    /// Judges a setting and makes the change (inventory row 56).
    async fn setting(&self, edit: &RoomEdit, core: Edit, tries: &mut Tries) -> Made {
        let mut now = now(self.room, false);
        // Asked only for what may have to leave encrypted.
        let sealed = match core {
            Edit::Name | Edit::Topic | Edit::Picture if self.standing.own().joined => {
                encrypts_state(self.keys, self.room, &mut tries.stop)
                    .await
                    .map_err(EditAnswer::Failed)?
            }
            _ => false,
        };
        // The content there is, to write the change on top of.
        let mut content = None;
        if let Edit::Listed(_) = core {
            now.listed = listed(self.client, self.room, &mut tries.stop)
                .await
                .map_err(EditAnswer::Failed)?;
        } else if self.standing.own().joined {
            let kind = edit.kind().event_type();
            let held = newest(self.room, sealed, kind, "", &mut tries.stop).await;
            content = match (held, core) {
                (Ok(held), _) => held,
                // Nothing in an old name, topic or picture has to be known to
                // give a new one, which is the way out where its key is lost.
                (Err(Failure::Unreadable), Edit::Name | Edit::Topic | Edit::Picture) if sealed => {
                    None
                }
                (Err(failure), _) => return Err(EditAnswer::Failed(failure)),
            };
            match core {
                Edit::Join(_) => now.join = held_joins(content.as_ref()),
                Edit::History(_) => now.history = held_history(content.as_ref()),
                Edit::Encrypt => {
                    now.encrypted = content.as_ref().is_some_and(|content| match edit {
                        RoomEdit::EncryptState => says_so(content),
                        _ => true,
                    });
                }
                Edit::Name | Edit::Topic | Edit::Picture | Edit::Addresses | Edit::Listed(_) => {}
            }
        }
        let agreed = match self.agreed {
            Some(Question::Setting(warning)) => Some(*warning),
            _ => None,
        };
        let step = edit_step(
            self.key.0,
            core,
            self.standing.own(),
            Levels::from(&self.standing.levels).needed(edit.kind(), sealed),
            now,
            agreed,
        );
        // The name and the topic go out again right after the flag, which can't
        // be taken back. Where they would be held back, nothing is changed, and
        // the user isn't asked first (D1144).
        if matches!(edit, RoomEdit::EncryptState) && !matches!(step, EditStep::Refuse(_)) {
            let held = self.read_only.check_sealed_state(self.room).await;
            held.map_err(|why| EditAnswer::Failed(why.into()))?;
        }
        let permit = match step {
            EditStep::Refuse(refusal) => return Err(EditAnswer::Refused(refusal)),
            EditStep::Ask(warning) => return Err(EditAnswer::Asks(Question::Setting(warning))),
            EditStep::Do(permit) => permit,
        };
        let mut content = content.unwrap_or_default();
        match edit {
            RoomEdit::Name(name) => {
                content.insert("name".to_owned(), name.trim().into());
            }
            RoomEdit::Topic(typed) => topic::write(&mut content, typed.trim())?,
            RoomEdit::Picture(_) => room_picture::write(&mut content, self.picture),
            RoomEdit::Join(rule, rooms) => {
                let rooms: Vec<_> = rooms
                    .iter()
                    .filter_map(|room| self.keys.room_id(*room))
                    .collect();
                write_join(&mut content, *rule, &rooms)?;
            }
            RoomEdit::History(history) => match history_word(*history) {
                Some(word) => {
                    content.insert("history_visibility".to_owned(), word.into());
                }
                None => return Err(EditAnswer::Failed(Failure::Refused)),
            },
            RoomEdit::EncryptState => write_encryption(&mut content)?,
            RoomEdit::Encrypt
            | RoomEdit::Addresses(_)
            | RoomEdit::Listed(_)
            | RoomEdit::Levels(_)
            | RoomEdit::Servers(_) => {}
        }
        if self.dry {
            // The upload that comes next can't be taken back.
            if matches!(edit, RoomEdit::Picture(Some(_))) {
                let (kind, gate) = (edit.kind().event_type(), self.read_only);
                let leaves = would_leave(self.room, &kind, Seals { on: sealed, gate }).await;
                leaves.map_err(|why| {
                    EditAnswer::Failed(match why {
                        StateError::HeldBack(why) => why.into(),
                        StateError::Sdk(_) => Failure::NotEncrypted,
                    })
                })?;
            }
            return Ok(Sent::Got(EditAnswer::Ready));
        }
        match permit.edit() {
            // The SDK's own does nothing where the messages are encrypted.
            Edit::Encrypt if matches!(edit, RoomEdit::EncryptState) => {
                let sent = self.write(edit.kind(), &content, None, tries).await?;
                if matches!(sent, Sent::Got(_)) {
                    // From here on nothing of it leaves in the clear, whether
                    // or not a sync has brought the change.
                    self.keys.sealed_state().turned_on(self.room.room_id());
                    encrypted_state::tell_sdk(self.room, content).await;
                }
                Ok(sent)
            }
            // The SDK's own, which also has the next message wait until the
            // account knows that the room is encrypted. It cannot be told to
            // try once.
            Edit::Encrypt => {
                let sent = tries
                    .sdk(ENCRYPT_WAITS, Box::pin(self.room.enable_encryption()))
                    .await
                    .map_err(EditAnswer::Failed)?;
                match sent {
                    Sent::Got(Ok(())) => Ok(Sent::Got(EditAnswer::Done)),
                    Sent::Got(Err(error)) => Err(EditAnswer::Failed(failure(&error))),
                    Sent::Paused => Ok(Sent::Paused),
                }
            }
            Edit::Listed(listed) => made(list(self.client, self.room, listed, tries).await),
            Edit::Name | Edit::Topic | Edit::Picture => {
                self.write(edit.kind(), &content, Some(sealed), tries).await
            }
            Edit::Join(_) | Edit::History(_) | Edit::Addresses => {
                self.write(edit.kind(), &content, None, tries).await
            }
        }
    }

    /// Writes a judged state event, unless this is a dry run. `on` is whether
    /// the room's state is encrypted, for those that then leave so.
    async fn write(
        &self,
        kind: EditKind,
        content: &Map<String, Value>,
        on: Option<bool>,
        tries: &mut Tries,
    ) -> Made {
        if self.dry {
            return Ok(Sent::Got(EditAnswer::Ready));
        }
        let gate = self.read_only;
        let seals = on.map(|on| Seals { on, gate });
        made(write_state(self.room, kind.event_type(), content, seals, tries).await)
    }

    /// Changes the addresses, in the directory and in the room (inventory row
    /// 56).
    async fn addresses(&self, edit: &AddressesEdit, tries: &mut Tries) -> Made {
        let step = edit_step(
            self.key.0,
            Edit::Addresses,
            self.standing.own(),
            Levels::from(&self.standing.levels).needed(EditKind::Addresses, false),
            now(self.room, false),
            None,
        );
        match step {
            EditStep::Refuse(refusal) => return Err(EditAnswer::Refused(refusal)),
            EditStep::Ask(warning) => return Err(EditAnswer::Asks(Question::Setting(warning))),
            EditStep::Do(_) => {}
        }
        let agreed = match self.agreed {
            Some(Question::Addresses { room, names }) if *room == self.key => names.as_slice(),
            _ => &[],
        };
        let (client, room) = (self.client, self.room);
        match room_addresses::change(client, room, edit, agreed, self.dry, tries).await {
            Ok(Sent::Got(())) if self.dry => Ok(Sent::Got(EditAnswer::Ready)),
            Ok(Sent::Got(())) => Ok(Sent::Got(EditAnswer::Done)),
            Ok(Sent::Paused) => Ok(Sent::Paused),
            Err(Unmade::Asks(names)) => Err(EditAnswer::Asks(Question::Addresses {
                room: self.key,
                names,
            })),
            Err(Unmade::Refused(refusal)) => Err(EditAnswer::Address(refusal)),
            Err(Unmade::Failed(failure)) if tries.acted() => {
                Err(EditAnswer::Address(AddressRefusal::Partly(failure)))
            }
            Err(Unmade::Failed(failure)) => Err(EditAnswer::Failed(failure)),
        }
    }

    async fn make(&self, edit: &RoomEdit, tries: &mut Tries) -> Made {
        let core = match edit {
            RoomEdit::Name(_) => Edit::Name,
            RoomEdit::Topic(_) => Edit::Topic,
            RoomEdit::Picture(_) => Edit::Picture,
            RoomEdit::Encrypt | RoomEdit::EncryptState => Edit::Encrypt,
            RoomEdit::Join(rule, _) => Edit::Join(*rule),
            RoomEdit::History(history) => Edit::History(*history),
            RoomEdit::Addresses(edit) => return self.addresses(edit, tries).await,
            RoomEdit::Listed(listed) => Edit::Listed(*listed),
            RoomEdit::Levels(changes) => {
                let content = judge_levels(self.key, self.standing, changes, self.agreed)?;
                return self.write(edit.kind(), &content, None, tries).await;
            }
            RoomEdit::Servers(change) => {
                // An agreement comes just after the question that read the
                // members anew. The list is read last, just before it is
                // written.
                let present = present(self.room, self.agreed.is_none())
                    .await
                    .map_err(EditAnswer::Failed)?;
                let held = servers(self.client, self.room, &mut tries.stop)
                    .await
                    .map_err(EditAnswer::Failed)?;
                let content = judge_servers(
                    self.key,
                    self.standing,
                    held,
                    change,
                    &host(self.room.own_user_id().server_name()),
                    &present,
                    self.agreed,
                )?;
                return self.write(edit.kind(), &content, None, tries).await;
            }
        };
        self.setting(edit, core, tries).await
    }
}

/// What came of a change; the error is an answer too, one by which nothing
/// was sent or is known to be.
type Made = Result<Sent<EditAnswer>, EditAnswer>;

/// What came of a change's one request.
fn made(sent: Result<Sent<()>, Failure>) -> Made {
    sent.map(|sent| match sent {
        Sent::Got(()) => Sent::Got(EditAnswer::Done),
        Sent::Paused => Sent::Paused,
    })
    .map_err(EditAnswer::Failed)
}

/// How long the SDK gets to turn encryption on: it sends the change again by
/// itself, and then waits for a sync.
pub(super) const ENCRYPT_WAITS: Duration = Duration::from_secs(120);

/// Puts the room in the homeserver's public list, or takes it out.
pub(super) async fn list(
    client: &Client,
    room: &Room,
    listed: bool,
    tries: &mut Tries,
) -> Result<Sent<()>, Failure> {
    use matrix_sdk::ruma::api::client::directory::set_room_visibility;
    use matrix_sdk::ruma::api::client::room::Visibility;
    let visibility = if listed {
        Visibility::Public
    } else {
        Visibility::Private
    };
    let request = set_room_visibility::v3::Request::new(room.room_id().to_owned(), visibility);
    let request = client.send(request).with_request_config(once());
    tries
        .act(async move { request.await.map(|_done| ()).map_err(Into::into) })
        .await
}

/// Judges one change against what the homeserver holds now and, unless this
/// is a dry run, makes it: one try.
async fn once_made(
    client: &Client,
    keys: &Keys,
    read_only: &ReadOnly,
    change: &RoomChange,
    picture: Option<&OwnedMxcUri>,
    dry: bool,
    tries: &mut Tries,
) -> Made {
    // What is read and what is written go in one turn, so that no other
    // change of this account's is written over.
    let _kept = if dry {
        None
    } else {
        Some(tries.stop.keep().await.map_err(EditAnswer::Failed)?)
    };
    read_only
        .check_room(ROOM_CHANGE, change.room)
        .await
        .map_err(|why| EditAnswer::Failed(why.into()))?;
    let room = room_of(client, keys, change.room).map_err(EditAnswer::Failed)?;
    // A room the account is not in answers no question about its settings,
    // so its power is not asked for; the core refuses it first (MO-11).
    let standing = if room.state() == RoomState::Joined {
        Standing::fresh(client, &room, &mut tries.stop).await
    } else {
        Standing::held(&room).await
    }
    .map_err(EditAnswer::Failed)?;
    Change {
        client,
        keys,
        read_only,
        room: &room,
        key: change.room,
        standing: &standing,
        agreed: change.agreed.as_ref(),
        picture,
        dry,
    }
    .make(&change.edit, tries)
    .await
}

/// Makes one change. After a pause the homeserver wanted, the room is read
/// and the change judged again: what somebody else set meanwhile stays.
async fn one(
    client: &Client,
    keys: &Keys,
    read_only: &ReadOnly,
    change: &RoomChange,
    dry: bool,
    (stop, at): (&Stop, usize),
) -> EditAnswer {
    let mut tries = Tries::new(stop, vec![at]);
    let new = match &change.edit {
        RoomEdit::Picture(new) if !dry => new.as_ref(),
        _ => None,
    };
    loop {
        // An uploaded picture stays, so first whether the room would take one.
        let picture = new.and_then(|new| new.uploaded(change.room));
        let look = new.is_some() && picture.is_none();
        let dry = dry || look;
        match once_made(
            client,
            keys,
            read_only,
            change,
            picture.as_ref(),
            dry,
            &mut tries,
        )
        .await
        {
            Ok(Sent::Got(EditAnswer::Ready)) if look => {
                let Some(new) = new else {
                    return EditAnswer::Ready;
                };
                // After a pause the room is looked at again.
                match new.upload(client, change.room, &mut tries).await {
                    Ok(()) => {}
                    Err(NotUploaded::Picture(why)) => return EditAnswer::Picture(why),
                    Err(NotUploaded::Failed(failure)) => return EditAnswer::Failed(failure),
                }
            }
            Ok(Sent::Got(EditAnswer::Done)) if change.edit == RoomEdit::EncryptState => {
                let why = (change.room, Why::TurnedOn);
                let outcome = resend(client, keys, read_only, why, stop).await;
                return if outcome.is_ok_and(|resent| resent.whole()) {
                    EditAnswer::Done
                } else {
                    EditAnswer::StateLeft(outcome)
                };
            }
            Ok(Sent::Got(answer)) | Err(answer) => return answer,
            Ok(Sent::Paused) => {}
        }
    }
}

/// The order changes are made in: as given, but the encryption of a room's
/// state first, so that a new name of the same room leaves encrypted, and a
/// room's permissions last, so that an account that takes a permission from
/// itself makes its other changes first.
fn order(changes: &[RoomChange]) -> Vec<(usize, &RoomChange)> {
    let mut ordered: Vec<_> = changes.iter().enumerate().collect();
    ordered.sort_by_key(|(_, change)| match change.edit {
        RoomEdit::EncryptState => 0,
        RoomEdit::Levels(_) => 2,
        _ => 1,
    });
    ordered
}

/// Makes the changes one after the other and answers each once. A dry run
/// changes nothing.
pub async fn run_edits(
    client: &Client,
    keys: &Keys,
    read_only: &ReadOnly,
    changes: &[RoomChange],
    dry: bool,
    stop: Stop,
    answers: &mpsc::UnboundedSender<(usize, EditAnswer)>,
) {
    // The rooms whose state was to be encrypted and is not.
    let mut open = BTreeSet::new();
    // Those whose state is not to be encrypted now, and why. The user agreed to
    // the changes together, and may have meant to open the room only encrypted.
    let mut held = BTreeMap::new();
    for (at, change) in order(changes) {
        let sealed = matches!(
            change.edit,
            RoomEdit::Name(_) | RoomEdit::Topic(_) | RoomEdit::Picture(_)
        );
        let answer = if stop.asked() {
            EditAnswer::Failed(Failure::Stopped)
        } else if let Some(why) = held.get(&change.room) {
            EditAnswer::Failed(Failure::HeldBack(*why))
        } else if sealed && open.contains(&change.room) {
            // The user meant it to be encrypted.
            EditAnswer::Failed(Failure::NotEncrypted)
        } else {
            one(client, keys, read_only, change, dry, (&stop, at)).await
        };
        if !dry
            && change.edit == RoomEdit::EncryptState
            && !matches!(
                answer,
                EditAnswer::Done
                    | EditAnswer::StateLeft(_)
                    | EditAnswer::Refused(EditRefusal::Unchanged)
            )
        {
            open.insert(change.room);
            if let EditAnswer::Failed(Failure::HeldBack(why)) = answer {
                held.insert(change.room, why);
            }
        }
        if !dry {
            log_events::ended!(
                !answer.broke(), info | warn,
                name: log_events::ACCOUNT_ROOM_EDITED,
                edit = change.edit.kind().name(),
                outcome = answer.name()
            );
        }
        let _gone = answers.send((at, answer));
    }
}

#[cfg(test)]
mod tests {
    use super::{Role, ServerName, Servers, ServersEdit, by_server, entry_of, fault_of};

    fn strings(entries: &[&str]) -> Vec<String> {
        entries.iter().map(|&entry| entry.to_owned()).collect()
    }

    /// A state event without a level of its own takes the one for settings,
    /// and any other the one for messages.
    #[test]
    fn a_right_follows_its_default() {
        let follows = |kind: &str| super::LevelName::Event(kind.to_owned()).follows();
        for kind in ["m.room.topic", "m.space.child", "im.vector.modular.widgets"] {
            assert_eq!(follows(kind), super::LevelName::StateDefault, "{kind}");
        }
        for kind in ["m.room.message", "m.reaction", "m.sticker"] {
            assert_eq!(follows(kind), super::LevelName::EventsDefault, "{kind}");
        }
    }

    #[test]
    fn a_room_without_a_list_gets_one_that_lets_the_others_in() {
        let edit = ServersEdit {
            deny_add: strings(&["bad.example.org"]),
            ..ServersEdit::default()
        };
        let list = Servers::edited(None, &edit);
        assert_eq!(list.allow, ["*"]);
        assert_eq!(list.deny, ["bad.example.org"]);
        assert_eq!(
            list.lets_in(["example.org", "bad.example.org:8448", "not a name"]),
            [true, false, false]
        );
    }

    #[test]
    fn an_edit_is_made_to_the_list_there_is() {
        let list = Servers {
            allow: strings(&["*"]),
            deny: strings(&["*.example.org"]),
            ip_literals: true,
        };
        let edit = ServersEdit {
            deny_remove: strings(&["*.example.org"]),
            ip_literals: Some(false),
            ..ServersEdit::default()
        };
        assert_eq!(list.lets_in(["a.example.org", "192.0.2.1"]), [false, true]);
        let list = Servers::edited(Some(&list), &edit);
        assert_eq!(list.lets_in(["a.example.org", "192.0.2.1"]), [true, false]);
    }

    #[test]
    fn an_entry_names_a_server_without_its_port() {
        assert_eq!(entry_of("example.org:8448"), "example.org");
        assert_eq!(entry_of("example.org"), "example.org");
        assert!(fault_of("*.example.org").is_none());
        assert!(fault_of("").is_some());
        assert!(fault_of("example.org:8448").is_some());
    }

    /// Each person who leads the room counts, not only the highest.
    #[test]
    fn a_server_counts_everyone_who_leads_the_room() {
        let [here, there] = ["a.example", "b.example"].map(|s| ServerName::parse(s).expect("name"));
        let people = [
            (&here, Role::Moderator),
            (&there, Role::Administrator),
            (&there, Role::User),
            (&there, Role::Administrator),
            (&there, Role::Creator),
        ];
        let servers = by_server(people.into_iter().map(|(s, r)| (&**s, r)), &here);
        let counts: Vec<_> = servers
            .iter()
            .map(|(s, _)| {
                (
                    s.name.as_str(),
                    s.members,
                    s.creators,
                    s.admins,
                    s.moderators,
                    s.own,
                )
            })
            .collect();
        assert_eq!(
            counts,
            [
                ("b.example", 4, 1, 2, 0, false),
                ("a.example", 1, 0, 0, 1, true)
            ]
        );
    }
}
