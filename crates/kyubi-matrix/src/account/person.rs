// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! One person in the account actor, for the person panel (D440 to D443;
//! [ui-and-keyboard.md, Views](../../../../docs/ui-and-keyboard.md#views);
//! egress inventory rows 53 to 55).
//!
//! The UI sends [`PersonCommand`]s inside `Command::Person` and drains
//! [`PersonEvent`]s from `AccountEvent::Person`. It names the person by an
//! interned [`UserKey`] and the room their name is shown in, and gets the
//! user ID, the device IDs and the profile's texts only to draw and copy
//! (D92): none is in a `Debug` output or a log.
//!
//! What may go out is `kyubi_core::person::person_asks`'s answer, from why
//! the panel asks. Everything else is read from the account's own store:
//! the room's member event, the devices and the identity as matrix-sdk
//! holds them, and the member events of the rooms the account is joined
//! to. Which of those rooms are mutual, whether a device can read what the
//! account sends and where a long text is cut are the core's answers too.
//! The profile is held here, in memory, until the person is closed.
//!
//! The panel is sent again when a member event of the person or of the
//! account arrives, when a device or an identity of either changes, and
//! when an answer comes.
//!
//! The other accounts of the panel's profile are looked through
//! ([`PersonCommand::Look`], D442): each says in [`Seen`] which rooms it is
//! in and in which of them the person is, and what the person's devices are
//! called. What one asks its homeserver is `kyubi_core::person::look_asks`'s
//! answer, when its turn has come. The names are read past its crypto store,
//! so that nothing of its trust goes with them.
//!
//! [`PersonCommand::Block`] blocks one device of a person for this account
//! (D444, `device_blocks.rs`), whether or not a panel is open. [`DeviceOf`] and
//! [`Seen`] say which devices the account blocks.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::hash::{Hash, Hasher};
use std::sync::Arc;
use std::time::Duration;

use futures_util::future::BoxFuture;
use futures_util::stream::{self, BoxStream, FuturesUnordered, SelectAll};
use futures_util::{FutureExt as _, StreamExt as _};
use kyubi_core::device_trust::{DeviceTrust, device_trust};
use kyubi_core::membership::JoinRule;
use kyubi_core::person::{
    self, BlockAct, Cause, DeviceReads, Field, LookAsk, LookFacts, OwnIdentity, OwnerIdentity,
    PersonAsk, PersonDevice, PersonFacts, RoomSeen,
};
use matrix_sdk::encryption::identities::{Device, UserIdentity};
use matrix_sdk::event_handler::EventHandlerHandle;
use matrix_sdk::room::RoomMemberRole;
use matrix_sdk::ruma::api::Metadata as _;
use matrix_sdk::ruma::api::client::keys::get_keys;
use matrix_sdk::ruma::api::client::membership::get_mutual_rooms;
use matrix_sdk::ruma::events::room::MediaSource;
use matrix_sdk::ruma::events::room::avatar::SyncRoomAvatarEvent;
use matrix_sdk::ruma::events::room::join_rules::SyncRoomJoinRulesEvent;
use matrix_sdk::ruma::events::room::member::{
    MembershipState, RoomMemberEventContent, SyncRoomMemberEvent,
};
use matrix_sdk::ruma::events::room::power_levels::SyncRoomPowerLevelsEvent;
use matrix_sdk::ruma::{OwnedMxcUri, OwnedRoomId, OwnedUserId, UserId};
use matrix_sdk::{Client, Room, RoomState};
use matrix_sdk_base::RoomInfoNotableUpdateReasons;
use serde_json::Value;
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::{mpsc, watch};
use tokio::task::{AbortHandle, JoinSet};
use tracing::Instrument as _;

use super::actor::{AccountEvent, Busy, BusyGuard};
use super::avatars::Face;
use super::device_blocks::{BlockOf, BlockSaid, Blocks, DeviceRef, trust};
use super::downloads::{FileKey, SentFile};
use super::encrypted_state::{room_avatar, room_name};
use super::identities::Identities;
use super::members::{self, Membership, Power, Role};
use super::previews::{PreviewFiles, PreviewKey};
use super::rows::{self, Keys, RoomKey, UserKey};
use super::spaces::SpaceRef;
use crate::account::SendTo;
use crate::fault;
use crate::log_events;

/// How long one request may take, the SDK's retries included.
const TIMEOUT: Duration = Duration::from_secs(60);
/// The most pages of mutual rooms one answer is read to.
const MOST_PAGES: usize = 20;
/// The most fields of a profile kyubi does not know that are listed.
const MOST_OTHERS: usize = 40;

/// A person, as one of a room's: the panel's subject.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PersonIn {
    /// The room they were met in.
    pub room: RoomKey,
    /// The person.
    pub user: UserKey,
}

/// A person, as the UI may name them to another account of the profile: an
/// opaque handle with equality. The user ID in it is private, and its
/// `Debug` prints none.
#[derive(Clone, PartialEq, Eq)]
pub struct PersonRef(pub(super) OwnedUserId);

impl Hash for PersonRef {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.0.as_str().hash(state);
    }
}

impl std::fmt::Debug for PersonRef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PersonRef(..)")
    }
}

impl PersonRef {
    /// The handle of the user ID `user`, for a test's answers; none where it
    /// is no user ID.
    #[must_use]
    pub fn of(user: &str) -> Option<Self> {
        UserId::parse(user).ok().map(Self)
    }

    /// Whether the person is the user `user`.
    #[must_use]
    pub fn is(&self, user: &str) -> bool {
        self.0.as_str() == user
    }

    /// Whether the user `user` is of the person's homeserver.
    #[must_use]
    pub fn same_server(&self, user: &str) -> bool {
        <&UserId>::try_from(user).is_ok_and(|user| user.server_name() == self.0.server_name())
    }
}

/// A person command from the UI.
#[derive(Clone, PartialEq, Eq)]
pub enum PersonCommand {
    /// Send what the account knows of the person as [`PersonEvent::Read`],
    /// and again whenever it changes, until [`PersonCommand::Close`]; and
    /// ask the homeserver what the cause lets out.
    Open {
        /// The person.
        person: PersonIn,
        /// Why: the user opened the panel, or it came back.
        cause: Cause,
    },
    /// Ask the homeserver what the cause lets out, for an open person.
    Ask {
        /// The person.
        person: PersonIn,
        /// Why: the user asked again, or asked for the devices.
        cause: Cause,
    },
    /// Stop following the person, and forget their profile.
    Close {
        /// The person.
        person: PersonIn,
    },
    /// Send what this account's own store has of the person as
    /// [`PersonEvent::Looked`], for a panel of another account of the
    /// profile, and again whenever it changes, until
    /// [`PersonCommand::EndLook`]. It asks the homeserver nothing.
    Look {
        /// The person.
        who: PersonRef,
    },
    /// Ask the homeserver what the core lets out, now that this account's
    /// turn has come.
    LookAsk {
        /// The person.
        who: PersonRef,
        /// What the user did.
        cause: Cause,
        /// How the panel looks through this account now.
        turn: Turn,
    },
    /// Stop following the person for other accounts' panels.
    EndLook {
        /// The person.
        who: PersonRef,
    },
    /// Block a device of the person for this account, or lift its block, and
    /// say in [`PersonEvent::Block`] what came of it. It takes the place of an
    /// earlier act on the device, and asks the homeserver nothing.
    Block {
        /// The device.
        of: BlockOf,
        /// Which way.
        act: BlockAct,
        /// The act's number, which its events carry.
        id: u64,
        /// The account is syncing.
        online: bool,
    },
    /// The turn has come that act `id` needs ([`BlockSaid::NeedsTurn`]): the
    /// account may ask its homeserver for the person's devices.
    BlockTurn {
        /// The device.
        of: BlockOf,
        /// The act's number.
        id: u64,
        /// The account is syncing.
        online: bool,
    },
    /// Do nothing more for the device: what waits or is asked for ends
    /// without a word.
    EndBlock {
        /// The device.
        of: BlockOf,
    },
}

/// How a panel looks through an account when its turn to ask has come: the
/// facts of `kyubi_core::person::LookFacts` the window knows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Turn {
    /// The account is syncing.
    pub online: bool,
    /// Its shared rooms are listed.
    pub rooms: bool,
    /// The devices' names come through it.
    pub names: bool,
}

impl std::fmt::Debug for PersonCommand {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (name, person) = match self {
            Self::Open { person, .. } => ("Open", person),
            Self::Ask { person, .. } => ("Ask", person),
            Self::Close { person } => ("Close", person),
            Self::Look { .. } => return f.write_str("Look"),
            Self::LookAsk { .. } => return f.write_str("LookAsk"),
            Self::EndLook { .. } => return f.write_str("EndLook"),
            Self::Block { .. } => return f.write_str("Block"),
            Self::BlockTurn { .. } => return f.write_str("BlockTurn"),
            Self::EndBlock { .. } => return f.write_str("EndBlock"),
        };
        f.debug_struct(name)
            .field("person", person)
            .finish_non_exhaustive()
    }
}

/// How far a request of the panel got.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Asked {
    /// It did not go out.
    #[default]
    No,
    /// It is on its way.
    Running,
    /// It was answered.
    Answered,
    /// The server knows no such thing: a profile that does not exist, or
    /// that it does not give.
    Missing,
    /// It failed.
    Failed,
}

impl Asked {
    /// The written-out name, for snapshots and the log.
    pub const fn name(self) -> &'static str {
        match self {
            Self::No => "no",
            Self::Running => "running",
            Self::Answered => "answered",
            Self::Missing => "missing",
            Self::Failed => "failed",
        }
    }
}

/// Whether the account has verified the person.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verified {
    /// The store has no identity of theirs.
    Unknown,
    /// They have an identity the account has not verified.
    No,
    /// The account verified them.
    Yes,
    /// They were verified, and are no more: their identity changed, or the
    /// account's own did.
    Changed,
}

impl Verified {
    /// The written-out name, for snapshots.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Unknown => "unknown",
            Self::No => "no",
            Self::Yes => "yes",
            Self::Changed => "changed",
        }
    }
}

/// A text of a profile, cut where the core cuts it.
#[derive(Clone, PartialEq, Eq)]
pub struct CutText {
    /// What is shown.
    pub text: String,
    /// Whether more was left out.
    pub cut: bool,
}

/// A profile field kyubi does not know.
#[derive(Clone, PartialEq, Eq)]
pub struct OtherField {
    /// Its name.
    pub name: CutText,
    /// Its value: a text as it is, anything else as JSON.
    pub value: CutText,
}

/// What a profile says beyond the name and the avatar, all of it text the
/// person wrote.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct ProfileFields {
    /// The profile's own display name.
    pub name: Option<CutText>,
    /// The profile's own avatar.
    avatar: Option<OwnedMxcUri>,
    /// The banner (MSC4427).
    banner: Option<OwnedMxcUri>,
    /// The status' emoji (MSC4426).
    pub status_emoji: Option<CutText>,
    /// The status' text (MSC4426).
    pub status: Option<CutText>,
    /// The pronouns (MSC4247).
    pub pronouns: Option<CutText>,
    /// The biography, as plain text (MSC4440).
    pub bio: Option<CutText>,
    /// The name of the time zone (`m.tz`).
    pub time_zone: Option<CutText>,
    /// The fields kyubi does not know, by name.
    pub others: Vec<OtherField>,
}

impl std::fmt::Debug for ProfileFields {
    /// Without a word of it.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProfileFields").finish_non_exhaustive()
    }
}

/// One device of the person.
#[derive(Clone, PartialEq, Eq)]
pub struct DeviceOf {
    /// The name its owner gave it.
    pub name: Option<CutText>,
    /// Its ID. Text to draw and copy only (D92).
    pub id: String,
    /// Who vouches for it (D1300).
    pub trust: DeviceTrust,
    /// Whether it can read what the account sends.
    pub reads: DeviceReads,
    /// Whether it is the device kyubi runs as.
    pub this: bool,
    /// What the store has of it, the trust set by hand among it.
    pub facts: PersonDevice,
}

impl DeviceOf {
    /// The device, as another account is asked about it.
    #[must_use]
    pub fn handle(&self) -> DeviceRef {
        DeviceRef::of(&self.id)
    }
}

/// A room or a space an account is joined to, and what it knows of the
/// person there.
#[derive(Clone, PartialEq, Eq)]
pub struct SeenRoom {
    /// The room, the same through every account that is in it.
    pub handle: SpaceRef,
    /// The room, as this account's rows name it.
    pub room: RoomKey,
    /// Its display name as the SDK computed it for this account.
    pub name: String,
    /// Its avatar and colour seed.
    pub face: Face,
    /// Whether it is a space.
    pub space: bool,
    /// Who can join it.
    pub rule: JoinRule,
    /// Whether the person is in it, by this account's store or its
    /// homeserver's word (`kyubi_core::person::mutual_rooms`).
    pub person: bool,
    /// The name the person has there, where the store has it.
    pub nick: Option<CutText>,
    /// The person's role there, where the store has the room's power levels
    /// and the person is in it.
    pub role: Option<RoleThere>,
}

/// A person's role in one room.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RoleThere {
    /// The role their power level amounts to.
    pub role: Role,
    /// Their power level.
    pub power: Power,
    /// The level of whoever has none of their own there.
    pub everyone: i64,
}

/// What the account knows of a person.
#[derive(Clone, PartialEq, Eq)]
pub struct PersonDetails {
    /// The person, as another account is asked about them.
    pub who: PersonRef,
    /// The user ID. Text to draw and copy only (D92).
    pub user_id: String,
    /// Whether it is the account's own user.
    pub own: bool,
    /// The profile's own name once it was given, and until then, or where it
    /// has none, the one in the room the panel was opened from.
    pub name: Option<String>,
    /// The avatar, chosen as the name is, and the colour seed.
    pub face: Face,
    /// The avatar, large.
    pub picture: Option<PreviewKey>,
    /// The avatar whole, for the media viewer.
    pub whole: Option<FileKey>,
    /// The banner.
    pub banner: Option<PreviewKey>,
    /// The membership of the room the panel was opened from, if the store
    /// has it.
    pub membership: Option<Membership>,
    /// Whether the account verified them.
    pub verified: Verified,
    /// Whether the account blocks them with all their devices, those it
    /// learns of later too (D1301). `None` where that is not known.
    pub blocked: Option<bool>,
    /// Their devices, as the store has them, by name.
    pub devices: Vec<DeviceOf>,
    /// Whether the account keeps the device list up to date by itself.
    pub devices_followed: bool,
    /// Whether asking for the devices would ask anything (PV-4).
    pub devices_askable: bool,
    /// How far the key query got.
    pub devices_asked: Asked,
    /// The profile, once it was given.
    pub profile: Option<Arc<ProfileFields>>,
    /// How far the request for the profile got.
    pub profile_asked: Asked,
    /// The rooms and spaces the account is joined to, with what it knows of
    /// the person there; empty for the account's own user.
    pub rooms: Arc<Vec<SeenRoom>>,
    /// How far the request for the mutual rooms got.
    pub mutual_asked: Asked,
}

impl std::fmt::Debug for PersonDetails {
    /// Without what names the person or their devices.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PersonDetails")
            .field("own", &self.own)
            .field("verified", &self.verified)
            .field("blocked", &self.blocked)
            .field("devices", &self.devices.len())
            .field("devices_asked", &self.devices_asked)
            .field("profile_asked", &self.profile_asked)
            .field("rooms", &self.rooms.len())
            .field("mutual_asked", &self.mutual_asked)
            .finish_non_exhaustive()
    }
}

/// What another account of the profile knows of a person's devices, each by
/// its device ID.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct DeviceNotes {
    /// What they are called.
    pub called: BTreeMap<String, CutText>,
    /// Those it blocks (D444).
    pub blocked: BTreeSet<String>,
}

/// What another account of the profile knows of a person (D442).
#[derive(Clone, PartialEq, Eq)]
pub struct Seen {
    /// Whether the person is this account's own user.
    pub own: bool,
    /// The rooms and spaces it is joined to, with what it knows of the person
    /// there.
    pub rooms: Arc<Vec<SeenRoom>>,
    /// How far its request for the shared rooms got.
    pub rooms_asked: Asked,
    /// Whether it is known to keep the person's device list up to date by
    /// itself.
    pub follows: bool,
    /// The names of the person's devices, and which of them it blocks.
    pub names: Arc<DeviceNotes>,
    /// How far its request for the names got.
    pub names_asked: Asked,
}

impl std::fmt::Debug for Seen {
    /// Without what names the person, their rooms or their devices.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Seen")
            .field("own", &self.own)
            .field("rooms", &self.rooms.len())
            .field("rooms_asked", &self.rooms_asked)
            .field("follows", &self.follows)
            .field("names", &self.names.called.len())
            .field("names_asked", &self.names_asked)
            .field("blocks", &self.names.blocked.len())
            .finish()
    }
}

/// What the actor tells the UI about a followed person.
#[derive(Debug)]
pub enum PersonEvent {
    /// What the account knows of the person, or none for a person or a room
    /// it does not know.
    Read {
        /// The person.
        person: PersonIn,
        /// What it knows.
        details: Option<Box<PersonDetails>>,
    },
    /// What the account knows of a person another account's panel shows.
    Looked {
        /// The person.
        who: PersonRef,
        /// What it knows.
        seen: Box<Seen>,
    },
    /// What came of an act on a device.
    Block {
        /// The device.
        of: BlockOf,
        /// The act's number.
        id: u64,
        /// How it ended, or that it needs a turn.
        said: BlockSaid,
    },
}

/// A cause for asking, with the busy count its command raised.
type Wanted = (Cause, BusyGuard);

/// The same for another account's panel, with how it looks through this one.
type LookWanted = (Cause, Turn, BusyGuard);

/// A person the account's panels follow, or another account's do.
struct Followed<W> {
    causes: mpsc::UnboundedSender<W>,
    handlers: Vec<EventHandlerHandle>,
    task: AbortHandle,
}

/// The people the account's person panels follow.
pub struct People {
    client: Client,
    keys: Keys,
    events: mpsc::UnboundedSender<AccountEvent>,
    busy: Busy,
    send_to: SendTo,
    /// What the account remembers of people's identities.
    identities: Option<Identities>,
    open: HashMap<PersonIn, Followed<Wanted>>,
    /// Those other accounts' panels look at through this one.
    looks: HashMap<PersonRef, Followed<LookWanted>>,
    /// The acts on people's devices, followed or not.
    blocks: Blocks,
    /// The tasks of the people followed and of the acts, and of others until
    /// they ended.
    tasks: JoinSet<()>,
}

impl People {
    /// Nobody followed. `send_to` is the value `client` was built with.
    pub fn new(
        client: Client,
        keys: Keys,
        events: mpsc::UnboundedSender<AccountEvent>,
        busy: Busy,
        send_to: SendTo,
    ) -> Self {
        Self {
            blocks: Blocks::new(client.clone(), events.clone(), busy.clone()),
            client,
            keys,
            events,
            busy,
            send_to,
            identities: None,
            open: HashMap::new(),
            looks: HashMap::new(),
            tasks: JoinSet::new(),
        }
    }

    /// The same, for an account that follows its people's `identities`.
    #[must_use]
    pub fn with_identities(mut self, identities: Identities) -> Self {
        self.identities = Some(identities);
        self
    }

    /// Carries out a command.
    pub fn command(&mut self, command: PersonCommand) {
        match command {
            PersonCommand::Open { person, cause } => self.follow(person, cause),
            PersonCommand::Ask { person, cause } => {
                if let Some(followed) = self.open.get(&person) {
                    let _ended = followed.causes.send((cause, self.busy.raise()));
                }
            }
            PersonCommand::Close { person } => self.unfollow(person),
            PersonCommand::Look { who } => self.look(who),
            PersonCommand::LookAsk { who, cause, turn } => {
                if let Some(followed) = self.looks.get(&who) {
                    let _ended = followed.causes.send((cause, turn, self.busy.raise()));
                }
            }
            PersonCommand::EndLook { who } => {
                if let Some(followed) = self.looks.remove(&who) {
                    self.end(followed);
                }
            }
            PersonCommand::Block {
                of,
                act,
                id,
                online,
            } => self.blocks.start(of, act, id, online, &mut self.tasks),
            PersonCommand::BlockTurn { of, id, online } => {
                self.blocks.turn(of, id, online, &mut self.tasks);
            }
            PersonCommand::EndBlock { of } => self.blocks.end(&of),
        }
    }

    fn follow(&mut self, person: PersonIn, cause: Cause) {
        self.unfollow(person);
        while self.tasks.try_join_next().is_some() {}
        let room = self
            .keys
            .room_id(person.room)
            .and_then(|id| self.client.get_room(&id));
        let (Some(user), Some(room)) = (self.keys.user_id(person.user), room) else {
            let _gone = self.events.send(AccountEvent::Person(PersonEvent::Read {
                person,
                details: None,
            }));
            return;
        };
        let (causes, wanted) = mpsc::unbounded_channel();
        let _queued = causes.send((cause, self.busy.raise()));
        // Before the first read, so no change is missed.
        let (handlers, changes) = self.hear_of(&user, room.own_user_id());
        let follower = Follower {
            client: self.client.clone(),
            keys: self.keys.clone(),
            events: self.events.clone(),
            send_to: self.send_to,
            identities: self.identities.clone(),
            person,
            user,
            room,
            learnt: Learnt::default(),
            sent: None,
        };
        let task = self
            .tasks
            .spawn(follower.run(wanted, changes).in_current_span());
        self.open.insert(
            person,
            Followed {
                causes,
                handlers,
                task,
            },
        );
    }

    /// A beat for each member event of `user` or of the account, and for each
    /// change of a room's power levels, its avatar or who can join it.
    fn hear_of(
        &self,
        user: &UserId,
        own: &UserId,
    ) -> (Vec<EventHandlerHandle>, mpsc::UnboundedReceiver<()>) {
        let (changed, changes) = mpsc::unbounded_channel();
        let handlers = vec![
            self.client.add_event_handler({
                let changed = changed.clone();
                let whose = [user.to_owned(), own.to_owned()];
                move |event: SyncRoomMemberEvent| {
                    if whose.contains(event.state_key()) {
                        let _gone = changed.send(());
                    }
                    std::future::ready(())
                }
            }),
            self.client.add_event_handler({
                let changed = changed.clone();
                move |_: SyncRoomPowerLevelsEvent| {
                    let _gone = changed.send(());
                    std::future::ready(())
                }
            }),
            self.client.add_event_handler({
                let changed = changed.clone();
                move |_: SyncRoomJoinRulesEvent| {
                    let _gone = changed.send(());
                    std::future::ready(())
                }
            }),
            self.client
                .add_event_handler(move |_: SyncRoomAvatarEvent| {
                    let _gone = changed.send(());
                    std::future::ready(())
                }),
        ];
        (handlers, changes)
    }

    fn look(&mut self, who: PersonRef) {
        if let Some(followed) = self.looks.remove(&who) {
            self.end(followed);
        }
        while self.tasks.try_join_next().is_some() {}
        let Some(own) = self.client.user_id().map(ToOwned::to_owned) else {
            return;
        };
        let (causes, wanted) = mpsc::unbounded_channel();
        let (handlers, changes) = self.hear_of(&who.0, &own);
        let looker = Looker {
            client: self.client.clone(),
            keys: self.keys.clone(),
            events: self.events.clone(),
            who: who.clone(),
            own,
            learnt: LearntThrough::default(),
            sent: None,
        };
        let task = self
            .tasks
            .spawn(looker.run(wanted, changes).in_current_span());
        self.looks.insert(
            who,
            Followed {
                causes,
                handlers,
                task,
            },
        );
    }

    fn unfollow(&mut self, person: PersonIn) {
        if let Some(followed) = self.open.remove(&person) {
            self.end(followed);
        }
    }

    fn end<W>(&self, followed: Followed<W>) {
        for handler in followed.handlers {
            self.client.remove_event_handler(handler);
        }
        followed.task.abort();
    }

    /// Stops following everyone, and returns once no task holds the client
    /// any more.
    pub async fn stop(&mut self) {
        let open: Vec<PersonIn> = self.open.keys().copied().collect();
        for person in open {
            self.unfollow(person);
        }
        for followed in std::mem::take(&mut self.looks).into_values() {
            self.end(followed);
        }
        self.tasks.shutdown().await;
    }
}

/// What the homeserver answered for a followed person, and what it has not
/// answered yet.
#[derive(Default)]
struct Learnt {
    profile: Option<Arc<ProfileFields>>,
    profile_asked: Asked,
    /// The rooms the homeserver says both are in.
    said: HashSet<OwnedRoomId>,
    mutual_asked: Asked,
    devices_asked: Asked,
}

/// A homeserver's answer.
enum Answer {
    Profile(Result<ProfileFields, Asked>),
    Mutual(Result<HashSet<OwnedRoomId>, Asked>),
    Devices(Asked),
}

/// Marks a request as on its way, if it is wanted and is not on its way
/// already, which the answer says.
fn starts(wanted: bool, asked: &mut Asked) -> bool {
    let starts = wanted && *asked != Asked::Running;
    if starts {
        *asked = Asked::Running;
    }
    starts
}

impl Learnt {
    /// The part of `ask` that is not on its way already, which is marked as
    /// on its way.
    fn begin(&mut self, ask: PersonAsk) -> PersonAsk {
        PersonAsk {
            profile: starts(ask.profile, &mut self.profile_asked),
            mutual: starts(ask.mutual, &mut self.mutual_asked),
            devices: starts(ask.devices, &mut self.devices_asked),
        }
    }

    /// Takes an answer. A request that failed takes nothing away that an
    /// earlier one gave.
    fn take(&mut self, answer: Answer) {
        match answer {
            Answer::Profile(Ok(fields)) => {
                self.profile = Some(Arc::new(fields));
                self.profile_asked = Asked::Answered;
            }
            Answer::Profile(Err(asked)) => {
                if asked == Asked::Missing {
                    self.profile = None;
                }
                self.profile_asked = asked;
            }
            Answer::Mutual(Ok(said)) => {
                self.said = said;
                self.mutual_asked = Asked::Answered;
            }
            Answer::Mutual(Err(asked)) => self.mutual_asked = asked,
            Answer::Devices(asked) => self.devices_asked = asked,
        }
    }
}

/// The requests on their way, each with what keeps the account busy.
///
/// They go out and come back only while this is polled: a task that reads
/// its store does so in [`Self::while_out`], or its requests would leave
/// after a long read, at another account's turn (D332, D442).
struct Answers<A> {
    out: FuturesUnordered<BoxFuture<'static, (A, Arc<BusyGuard>)>>,
    /// Those that came while something else was waited for.
    come: VecDeque<(A, Arc<BusyGuard>)>,
}

impl<A: Send + 'static> Answers<A> {
    fn new() -> Self {
        Self {
            out: FuturesUnordered::new(),
            come: VecDeque::new(),
        }
    }

    /// Adds a request, which goes out when this is polled next.
    fn send(&mut self, answer: BoxFuture<'static, A>, busy: &Arc<BusyGuard>) {
        let busy = Arc::clone(busy);
        self.out.push(async move { (answer.await, busy) }.boxed());
    }

    /// The next answer; none while no request is on its way.
    async fn next(&mut self) -> Option<(A, Arc<BusyGuard>)> {
        if let Some(come) = self.come.pop_front() {
            return Some(come);
        }
        self.out.next().await
    }

    /// Waits for `reading`, with the requests going out before it starts.
    async fn while_out<T>(&mut self, reading: impl Future<Output = T>) -> T {
        let mut reading = std::pin::pin!(reading);
        loop {
            tokio::select! {
                biased;
                Some(answer) = self.out.next() => self.come.push_back(answer),
                read = &mut reading => return read,
            }
        }
    }
}

/// The task that follows one person.
struct Follower {
    client: Client,
    keys: Keys,
    events: mpsc::UnboundedSender<AccountEvent>,
    send_to: SendTo,
    identities: Option<Identities>,
    person: PersonIn,
    user: OwnedUserId,
    room: Room,
    learnt: Learnt,
    /// What was sent last.
    sent: Option<PersonDetails>,
}

impl Follower {
    async fn run(
        mut self,
        mut wanted: mpsc::UnboundedReceiver<Wanted>,
        mut changes: mpsc::UnboundedReceiver<()>,
    ) {
        let mut store_changed =
            store_changes(&self.client, [&self.user, self.room.own_user_id()]).await;
        if let Some(identities) = &self.identities {
            store_changed.push(beats(identities.owed_changes()));
        }
        // Held here, not in tasks of their own: they end with this one.
        let mut answers = Answers::new();
        loop {
            let mut held = None;
            tokio::select! {
                cause = wanted.recv() => {
                    let Some((cause, busy)) = cause else { return };
                    let ask = self.learnt.begin(person::person_asks(cause, self.facts().await));
                    tracing::debug!(
                        name: log_events::ACCOUNT_PERSON_ASKED,
                        profile = ask.profile,
                        mutual = ask.mutual,
                        devices = ask.devices
                    );
                    self.ask(ask, &mut answers, &Arc::new(busy));
                }
                Some((answer, busy)) = answers.next() => {
                    held = Some(busy);
                    self.learnt.take(answer);
                }
                change = changes.recv() => {
                    if change.is_none() {
                        return;
                    }
                }
                Some(()) = store_changed.next() => {}
            }
            // A burst of changes is read once.
            while changes.try_recv().is_ok() {}
            while store_changed.next().now_or_never().flatten().is_some() {}
            let details = answers.while_out(self.read()).await;
            if self.sent.as_ref() != Some(&details) {
                let sent = self.events.send(AccountEvent::Person(PersonEvent::Read {
                    person: self.person,
                    details: Some(Box::new(details.clone())),
                }));
                if sent.is_err() {
                    return;
                }
                self.sent = Some(details);
            }
            drop(held);
        }
    }

    fn own(&self) -> bool {
        self.user == self.room.own_user_id()
    }

    /// What the core decides an ask from. Nothing here asks the homeserver
    /// about anybody (see [`MutualPath::offered`]): one whose versions the store does not have is taken to offer no
    /// mutual rooms, and a device list whose state cannot be read is taken
    /// to be kept up to date, so that no key query goes out.
    async fn facts(&self) -> PersonFacts {
        PersonFacts {
            own: self.own(),
            mutual_offered: MutualPath::offered(&self.client).await.is_some(),
            devices_followed: follows(&self.client, &self.user).await.unwrap_or(true),
        }
    }

    /// Adds the requests of `ask` to `answers`, which sends them.
    fn ask(&self, ask: PersonAsk, answers: &mut Answers<Answer>, busy: &Arc<BusyGuard>) {
        let mut send = |answer| answers.send(answer, busy);
        if ask.profile {
            send(profile(self.client.clone(), self.user.clone()).boxed());
        }
        if ask.mutual {
            let said = mutual(self.client.clone(), self.user.clone());
            send(said.map(Answer::Mutual).boxed());
        }
        if ask.devices {
            send(devices(self.client.clone(), self.user.clone()).boxed());
        }
    }

    /// What the account knows of the person, from its store and from what
    /// the homeserver answered.
    async fn read(&self) -> PersonDetails {
        let member = self
            .room
            .get_member_no_sync(&self.user)
            .await
            .ok()
            .flatten();
        let profile = self.learnt.profile.clone();
        let fields = profile.as_deref();
        // The panel is of no single room (D443): what the person's profile says
        // comes before what they are in the room it was opened from.
        let avatar = fields
            .and_then(|fields| fields.avatar.clone())
            .or_else(|| member.as_ref()?.avatar_url().map(ToOwned::to_owned));
        let facts = self.facts().await;
        let (verified, devices) = self.trust().await;
        let blocked = match &self.identities {
            Some(identities) if !facts.own => identities.blocks(&self.user).await,
            _ => None,
        };
        // The account's own user is in every one of its rooms, so none is
        // listed for it.
        let rooms = if facts.own {
            Vec::new()
        } else {
            seen_rooms(&self.client, &self.keys, &self.user, &self.learnt.said).await
        };
        PersonDetails {
            who: PersonRef(self.user.clone()),
            user_id: self.user.to_string(),
            own: facts.own,
            name: fields
                .and_then(|fields| fields.name.as_ref())
                .map(|name| name.text.clone())
                .or_else(|| member.as_ref()?.display_name().map(ToOwned::to_owned)),
            face: self.keys.user_face(&self.user, avatar.as_deref()),
            picture: avatar.clone().map(|uri| self.picture(uri)),
            whole: avatar.map(|uri| {
                self.keys.file(SentFile {
                    source: MediaSource::Plain(uri),
                    name: "avatar".to_owned(),
                    bytes: None,
                    pending: false,
                    own: false,
                    picture: false,
                })
            }),
            banner: fields
                .and_then(|fields| fields.banner.clone())
                .map(|uri| self.picture(uri)),
            membership: member
                .as_ref()
                .and_then(|member| members::membership(member.membership())),
            verified,
            blocked,
            devices,
            devices_followed: facts.devices_followed,
            devices_askable: person::person_asks(Cause::KeysAsked, facts).devices,
            devices_asked: self.learnt.devices_asked,
            profile,
            profile_asked: self.learnt.profile_asked,
            rooms: Arc::new(rooms),
            mutual_asked: self.learnt.mutual_asked,
        }
    }

    /// The preview of a picture a profile or a member event names.
    fn picture(&self, uri: OwnedMxcUri) -> PreviewKey {
        self.keys.preview(PreviewFiles {
            image: MediaSource::Plain(uri),
            bytes: None,
            thumbnail: None,
            thumbnail_bytes: None,
            pending: false,
            drawing: None,
            small: false,
        })
    }

    /// Whether the account verified the person, and their devices, from the
    /// store alone.
    async fn trust(&self) -> (Verified, Vec<DeviceOf>) {
        let encryption = self.client.encryption();
        // Before the identities, so that a device of an identity that comes
        // in between is not measured by the one before it.
        let devices = encryption.get_user_devices(&self.user).await;
        let owner = encryption
            .get_user_identity(&self.user)
            .await
            .ok()
            .flatten();
        let own = if self.own() {
            own_identity(owner.as_ref())
        } else {
            let own = encryption
                .get_user_identity(self.room.own_user_id())
                .await
                .ok()
                .flatten();
            own_identity(own.as_ref())
        };
        // Somebody whose verification was asked for again is no longer
        // verified as they were until it is through (D873). The SDK does not
        // say so any more, and nothing encrypted goes out meanwhile (D871).
        let owed = match &self.identities {
            Some(identities) if !self.own() => identities.owes(&self.user).await,
            _ => false,
        };
        let (known, owner) = if owed {
            (Verified::Changed, OwnerIdentity::Changed)
        } else {
            (verified(owner.as_ref()), owner_identity(owner.as_ref()))
        };
        let Ok(devices) = devices else {
            return (known, Vec::new());
        };
        let mut devices: Vec<DeviceOf> = devices
            .devices()
            .map(|device| {
                let this = self.own() && self.client.device_id() == Some(device.device_id());
                let facts = device_facts(&device, this, self.own());
                DeviceOf {
                    name: device.display_name().and_then(device_name),
                    id: device.device_id().to_string(),
                    trust: device_trust(own, owner, facts),
                    reads: person::device_reads(rule(self.send_to), own, owner, facts),
                    this,
                    facts,
                }
            })
            .collect();
        devices.sort_by_cached_key(|device| {
            let name = device.name.as_ref();
            (
                !device.this,
                name.is_none(),
                name.map(|name| name.text.to_lowercase()),
                device.id.clone(),
            )
        });
        (known, devices)
    }
}

/// What was learnt from the homeserver for other accounts' panels.
#[derive(Default)]
struct LearntThrough {
    /// The rooms the homeserver says the account shares with the person.
    said: HashSet<OwnedRoomId>,
    rooms_asked: Asked,
    names: BTreeMap<String, CutText>,
    names_asked: Asked,
}

/// A homeserver's answer to a [`Looker`].
enum AnswerThrough {
    Rooms(Result<HashSet<OwnedRoomId>, Asked>),
    Names(Result<BTreeMap<String, CutText>, Asked>),
}

impl LearntThrough {
    fn begin(&mut self, ask: LookAsk) -> LookAsk {
        LookAsk {
            mutual: starts(ask.mutual, &mut self.rooms_asked),
            names: starts(ask.names, &mut self.names_asked),
        }
    }

    /// Takes an answer. A request that failed takes nothing away that an
    /// earlier one gave.
    fn take(&mut self, answer: AnswerThrough) {
        match answer {
            AnswerThrough::Rooms(Ok(said)) => {
                self.said = said;
                self.rooms_asked = Asked::Answered;
            }
            AnswerThrough::Rooms(Err(asked)) => self.rooms_asked = asked,
            AnswerThrough::Names(Ok(names)) => {
                self.names = names;
                self.names_asked = Asked::Answered;
            }
            AnswerThrough::Names(Err(asked)) => self.names_asked = asked,
        }
    }
}

/// The task that looks at one person through this account, for the panels of
/// other accounts of its profile.
struct Looker {
    client: Client,
    keys: Keys,
    events: mpsc::UnboundedSender<AccountEvent>,
    who: PersonRef,
    /// The account's own user.
    own: OwnedUserId,
    learnt: LearntThrough,
    /// What was sent last.
    sent: Option<Seen>,
}

impl Looker {
    async fn run(
        mut self,
        mut wanted: mpsc::UnboundedReceiver<LookWanted>,
        mut changes: mpsc::UnboundedReceiver<()>,
    ) {
        let mut store_changed = store_changes(&self.client, [&self.who.0, &self.own]).await;
        // Held here, not in tasks of their own: they end with this one.
        let mut answers = Answers::new();
        // What keeps the account busy until an answer was told.
        let mut held = None;
        loop {
            // The first round reads the store, whether or not anything is asked.
            let seen = answers.while_out(self.read()).await;
            if self.sent.as_ref() != Some(&seen) {
                let sent = self.events.send(AccountEvent::Person(PersonEvent::Looked {
                    who: self.who.clone(),
                    seen: Box::new(seen.clone()),
                }));
                if sent.is_err() {
                    return;
                }
                self.sent = Some(seen);
            }
            drop(held.take());
            tokio::select! {
                asked = wanted.recv() => {
                    let Some((cause, turn, busy)) = asked else { return };
                    self.ask(cause, turn, &mut answers, &Arc::new(busy)).await;
                }
                Some((answer, busy)) = answers.next() => {
                    held = Some(busy);
                    self.learnt.take(answer);
                }
                change = changes.recv() => {
                    if change.is_none() {
                        return;
                    }
                }
                Some(()) = store_changed.next() => {}
            }
            // A burst of changes is read once.
            while changes.try_recv().is_ok() {}
            while store_changed.next().now_or_never().flatten().is_some() {}
        }
    }

    /// Sends what the core lets out. Nothing the decision rests on asks the
    /// homeserver about anybody, and nothing at all for an account that is
    /// not online: see [`Follower::facts`].
    async fn ask(
        &mut self,
        cause: Cause,
        turn: Turn,
        answers: &mut Answers<AnswerThrough>,
        busy: &Arc<BusyGuard>,
    ) {
        let facts = LookFacts {
            online: turn.online,
            own: self.who.0 == self.own,
            mutual_offered: turn.online && MutualPath::offered(&self.client).await.is_some(),
            follows: follows(&self.client, &self.who.0).await.unwrap_or(true),
            names: turn.names,
            rooms: turn.rooms,
        };
        let ask = self.learnt.begin(person::look_asks(cause, facts));
        tracing::debug!(
            name: log_events::ACCOUNT_PERSON_LOOKED,
            rooms = ask.mutual,
            names = ask.names
        );
        if ask.mutual {
            let said = mutual(self.client.clone(), self.who.0.clone());
            answers.send(said.map(AnswerThrough::Rooms).boxed(), busy);
        }
        if ask.names {
            let names = names(self.client.clone(), self.who.0.clone());
            answers.send(names.map(AnswerThrough::Names).boxed(), busy);
        }
    }

    /// What the account knows, from its store and from what its homeserver
    /// answered.
    async fn read(&self) -> Seen {
        let mut called = self.learnt.names.clone();
        let mut blocked = BTreeSet::new();
        if let Ok(devices) = self.client.encryption().get_user_devices(&self.who.0).await {
            for device in devices.devices() {
                if let Some(name) = device.display_name().and_then(device_name) {
                    called.entry(device.device_id().to_string()).or_insert(name);
                }
                if device.is_blacklisted() {
                    blocked.insert(device.device_id().to_string());
                }
            }
        }
        Seen {
            own: self.own == self.who.0,
            rooms: Arc::new(
                seen_rooms(&self.client, &self.keys, &self.who.0, &self.learnt.said).await,
            ),
            rooms_asked: self.learnt.rooms_asked,
            follows: follows(&self.client, &self.who.0).await.unwrap_or(false),
            names: Arc::new(DeviceNotes { called, blocked }),
            names_asked: self.learnt.names_asked,
        }
    }
}

/// Whether the account keeps the device list of `user` up to date by itself;
/// none where its store does not say.
async fn follows(client: &Client, user: &UserId) -> Option<bool> {
    let encryption = client.encryption();
    encryption.ed25519_key().await?;
    let tracked = encryption.tracked_users().await.ok()?;
    Some(tracked.contains(user))
}

/// A beat for each change of `told`.
pub(super) fn beats(told: watch::Receiver<()>) -> BoxStream<'static, ()> {
    stream::unfold(told, async |mut told| {
        told.changed().await.ok().map(|()| ((), told))
    })
    .boxed()
}

/// A beat for each room that got another name or that the account joined or
/// left.
fn room_changes(client: &Client) -> BoxStream<'static, ()> {
    let updates = client.room_info_notable_update_receiver();
    stream::unfold(updates, async |mut updates| {
        let told =
            RoomInfoNotableUpdateReasons::DISPLAY_NAME | RoomInfoNotableUpdateReasons::MEMBERSHIP;
        loop {
            match updates.recv().await {
                Ok(update) if !update.reasons.intersects(told) => {}
                // One that was missed may have been such a change.
                Ok(_) | Err(RecvError::Lagged(_)) => return Some(((), updates)),
                Err(RecvError::Closed) => return None,
            }
        }
    })
    .boxed()
}

/// A beat for each change of a device or an identity of one of `whose`, and
/// for each of [`room_changes`].
async fn store_changes(client: &Client, whose: [&UserId; 2]) -> SelectAll<BoxStream<'static, ()>> {
    let encryption = client.encryption();
    let whose = whose.map(ToOwned::to_owned);
    let mut changes = SelectAll::new();
    changes.push(room_changes(client));
    if let Ok(devices) = encryption.devices_stream().await {
        let whose = whose.clone();
        changes.push(
            devices
                .filter_map(move |updates| {
                    let of_them = whose.iter().any(|user| {
                        updates.new.contains_key(user) || updates.changed.contains_key(user)
                    });
                    std::future::ready(of_them.then_some(()))
                })
                .boxed(),
        );
    }
    if let Ok(identities) = encryption.user_identities_stream().await {
        changes.push(
            identities
                .filter_map(move |updates| {
                    let of_them = whose.iter().any(|user| {
                        updates.new.contains_key(user) || updates.changed.contains_key(user)
                    });
                    std::future::ready(of_them.then_some(()))
                })
                .boxed(),
        );
    }
    changes
}

/// The rooms and spaces the account is joined to, with what it knows of
/// `user` there: from the member events the store has, and from what the
/// homeserver `said`.
async fn seen_rooms(
    client: &Client,
    keys: &Keys,
    user: &UserId,
    said: &HashSet<OwnedRoomId>,
) -> Vec<SeenRoom> {
    let rooms = client.joined_rooms();
    let mut seen = Vec::with_capacity(rooms.len());
    let mut nicks = Vec::with_capacity(rooms.len());
    for room in &rooms {
        let there = member_there(room, user).await;
        seen.push(RoomSeen {
            joined: room.state() == RoomState::Joined,
            here: there.is_some(),
            said: said.contains(room.room_id()),
        });
        nicks.push(there.flatten());
    }
    let shared: HashSet<usize> = person::mutual_rooms(&seen).into_iter().collect();
    let mut listed = Vec::with_capacity(rooms.len());
    for (at, (room, nick)) in rooms.iter().zip(nicks).enumerate() {
        let person = shared.contains(&at);
        let role = if person {
            room.power_levels().await.ok().map(|levels| {
                let power = levels.for_user(user);
                RoleThere {
                    role: members::role(&RoomMemberRole::suggested_role_for_power_level(power)),
                    power: members::power_of(power),
                    everyone: levels.users_default.into(),
                }
            })
        } else {
            None
        };
        let avatar = room_avatar(keys, room).or_else(|| {
            rows::others_avatar(room.direct_targets_length(), room.clone_info().heroes())
        });
        listed.push(SeenRoom {
            handle: SpaceRef::to(room.room_id()),
            room: keys.room(room.room_id()),
            name: room_name(keys, room).unwrap_or_default(),
            face: keys.room_face(room.room_id(), avatar.as_deref()),
            space: room.is_space(),
            rule: super::membership::rule(room.join_rule().as_ref()),
            person,
            nick: nick.filter(|_| person),
            role,
        });
    }
    listed
}

/// Whether the store says `user` is joined to `room`.
pub(super) async fn joined(room: &Room, user: &UserId) -> bool {
    member_there(room, user).await.is_some()
}

/// The name `user` has in `room`, if they set one, where the store says they
/// are joined to it; none where it does not.
async fn member_there(room: &Room, user: &UserId) -> Option<Option<CutText>> {
    let event = room
        .get_state_event_static_for_key::<RoomMemberEventContent, _>(user)
        .await
        .ok()??;
    let event = event.deserialize().ok()?;
    if *event.membership() != MembershipState::Join {
        return None;
    }
    let content = event.as_sync()?.as_original().map(|event| &event.content);
    let name = content.and_then(|content| content.displayname.as_deref());
    Some(name.map(line).filter(|name| !name.text.is_empty()))
}

pub(super) const fn rule(send_to: SendTo) -> person::SendTo {
    match send_to {
        SendTo::AllDevices => person::SendTo::All,
        SendTo::CrossSignedDevices => person::SendTo::CrossSigned,
        SendTo::VerifiedDevices => person::SendTo::Verified,
    }
}

pub(super) fn own_identity(identity: Option<&UserIdentity>) -> OwnIdentity {
    match identity {
        None => OwnIdentity::Missing,
        Some(identity) if identity.is_verified() => OwnIdentity::Verified,
        Some(_) => OwnIdentity::Unverified,
    }
}

pub(super) fn owner_identity(identity: Option<&UserIdentity>) -> OwnerIdentity {
    match identity {
        None => OwnerIdentity::Missing,
        Some(identity) if identity.has_verification_violation() => OwnerIdentity::Changed,
        Some(_) => OwnerIdentity::Current,
    }
}

pub(super) fn verified(identity: Option<&UserIdentity>) -> Verified {
    match identity {
        None => Verified::Unknown,
        Some(identity) if identity.has_verification_violation() => Verified::Changed,
        Some(identity) if identity.is_verified() => Verified::Yes,
        Some(_) => Verified::No,
    }
}

pub(super) fn device_facts(device: &Device, this: bool, own_user: bool) -> PersonDevice {
    PersonDevice {
        own_user,
        this,
        signed: device.is_cross_signed_by_owner(),
        verified: device.is_verified_with_cross_signing(),
        trust: trust(device),
        dehydrated: device.is_dehydrated(),
    }
}

/// Which mutual-rooms request the homeserver offers.
#[derive(Clone, Copy)]
enum MutualPath {
    /// Matrix 1.19's, or its flag.
    Stable,
    /// MSC2666's.
    Msc2666,
}

impl MutualPath {
    /// From the versions the store has. It waits for nothing the homeserver
    /// says, but where those are out of date the SDK fetches `/versions`
    /// beside it, as it does at any other request; that names nobody.
    async fn offered(client: &Client) -> Option<Self> {
        let versions = client.supported_versions_cached().await.ok()??;
        if get_mutual_rooms::v1::Request::PATH_BUILDER.is_supported(&versions) {
            Some(Self::Stable)
        } else if get_mutual_rooms::msc2666::Request::PATH_BUILDER.is_supported(&versions) {
            Some(Self::Msc2666)
        } else {
            None
        }
    }
}

/// `sent`'s answer, or how it failed.
async fn answered<T, E: std::error::Error + 'static>(
    what: &'static str,
    sent: impl Future<Output = Result<T, E>>,
    missing: impl Fn(&E) -> bool,
) -> Result<T, Asked> {
    let mut beneath = fault::Cause::default();
    let answer = match tokio::time::timeout(TIMEOUT, sent).await {
        Ok(Ok(answer)) => Ok(answer),
        Ok(Err(error)) if missing(&error) => Err(Asked::Missing),
        Ok(Err(error)) => {
            beneath = fault::cause(&error);
            Err(Asked::Failed)
        }
        Err(_) => {
            beneath.why = Some("timeout");
            Err(Asked::Failed)
        }
    };
    let fault::Cause { why, status, code } = beneath;
    let outcome = answer
        .as_ref()
        .map_or_else(|asked| *asked, |_| Asked::Answered);
    log_events::ended!(
        !matches!(outcome, Asked::Failed), debug | warn,
        name: log_events::ACCOUNT_PERSON_ANSWERED,
        what, outcome = outcome.name(), why, status, code
    );
    answer
}

/// The person's profile (`GET /profile/{userId}`).
async fn profile(client: Client, user: OwnedUserId) -> Answer {
    let account = client.account();
    let answer = answered("profile", account.fetch_user_profile_of(&user), |error| {
        // 404: there is none; 403: the server gives it to nobody here.
        error
            .as_client_api_error()
            .is_some_and(|error| matches!(error.status_code.as_u16(), 403 | 404))
    });
    Answer::Profile(
        answer
            .await
            .map(|answer| fields(answer.iter().map(|(name, value)| (name.as_str(), value)))),
    )
}

/// The rooms the homeserver says both are in.
async fn mutual(client: Client, user: OwnedUserId) -> Result<HashSet<OwnedRoomId>, Asked> {
    let asking = async {
        let mut said = HashSet::new();
        let Some(path) = MutualPath::offered(&client).await else {
            return Ok(said);
        };
        let mut from = None;
        for _ in 0..MOST_PAGES {
            let (rooms, next) = match path {
                MutualPath::Stable => {
                    let mut request = get_mutual_rooms::v1::Request::new(user.clone());
                    request.from = from.take();
                    let answer = client.send(request).await?;
                    (answer.joined, answer.next_batch)
                }
                MutualPath::Msc2666 => {
                    let mut request = get_mutual_rooms::msc2666::Request::new(user.clone());
                    request.from = from.take();
                    let answer = client.send(request).await?;
                    (answer.joined, answer.next_batch)
                }
            };
            said.extend(rooms);
            from = next;
            if from.is_none() {
                break;
            }
        }
        Ok::<_, matrix_sdk::HttpError>(said)
    };
    answered("mutual_rooms", asking, |_| false).await
}

/// What the homeserver says the person's devices are called
/// (`POST /keys/query`). The answer goes past the account's crypto store, and
/// only the names are read of it: it adds no device and says nothing of one
/// (D442).
async fn names(client: Client, user: OwnedUserId) -> Result<BTreeMap<String, CutText>, Asked> {
    let mut request = get_keys::v3::Request::new();
    request.device_keys.insert(user.clone(), Vec::new());
    let answer = answered("device_names", client.send(request).into_future(), |_| {
        false
    })
    .await?;
    let devices = answer.device_keys.get(&user);
    Ok(devices
        .into_iter()
        .flatten()
        .filter_map(|(id, keys)| {
            let name = keys.deserialize().ok()?.unsigned.device_display_name?;
            Some((id.to_string(), device_name(&name)?))
        })
        .collect())
}

/// The name of a device, if it says anything.
fn device_name(name: &str) -> Option<CutText> {
    Some(line(name)).filter(|name| !name.text.is_empty())
}

/// Fetches the person's devices and identity into the store
/// (`POST /keys/query`).
async fn devices(client: Client, user: OwnedUserId) -> Answer {
    Answer::Devices(if request_devices(&client, &user).await {
        Asked::Answered
    } else {
        Asked::Failed
    })
}

/// The request itself: whether it was answered.
pub(super) async fn request_devices(client: &Client, user: &UserId) -> bool {
    let encryption = client.encryption();
    let answer = answered("devices", encryption.request_user_identity(user), |_| false);
    answer.await.is_ok()
}

/// The stable and the unstable name of the fields kyubi shows.
const BIO: [&str; 2] = ["m.biography", "gay.fomx.biography"];
const PRONOUNS: [&str; 2] = ["m.pronouns", "io.fsky.nyx.pronouns"];
const STATUS: [&str; 2] = ["m.status", "org.matrix.msc4426.status"];
const BANNER: [&str; 2] = ["m.banner_url", "chat.commet.profile_banner"];
const TIME_ZONE: [&str; 2] = ["m.tz", "us.cloke.msc4175.tz"];

/// The language the interface is written in, for a field that comes in
/// several.
const LANGUAGE: &str = "en";

/// Converts a profile. A field of a known name whose value has another shape
/// than its proposal gives it is listed among the unknown ones, and one
/// under both its names is read by the stable one.
fn fields<'a>(profile: impl Iterator<Item = (&'a str, &'a Value)>) -> ProfileFields {
    let mut left: BTreeMap<&str, &Value> = profile.collect();
    let (status_emoji, status) = take(&mut left, &STATUS, status).unwrap_or_default();
    ProfileFields {
        name: take(&mut left, &["displayname"], text),
        avatar: take(&mut left, &["avatar_url"], picture),
        banner: take(&mut left, &BANNER, picture),
        status_emoji,
        status,
        pronouns: take(&mut left, &PRONOUNS, pronouns),
        bio: take(&mut left, &BIO, bio),
        time_zone: take(&mut left, &TIME_ZONE, text),
        others: left
            .into_iter()
            .map(|(name, value)| OtherField {
                name: line(name),
                value: value
                    .as_str()
                    .map_or_else(|| line(&value.to_string()), line),
            })
            .filter(|field| !field.value.text.is_empty())
            .take(MOST_OTHERS)
            .collect(),
    }
}

/// Takes the first field of `names` that `read` can read out of `left`, and
/// its other names with it.
fn take<'a, T>(
    left: &mut BTreeMap<&'a str, &'a Value>,
    names: &[&'a str],
    read: impl Fn(&Value) -> Option<T>,
) -> Option<T> {
    let found = names.iter().find_map(|name| read(left.get(name)?))?;
    for name in names {
        left.remove(name);
    }
    Some(found)
}

/// A text of one line that is not empty.
fn text(value: &Value) -> Option<CutText> {
    Some(line(value.as_str()?)).filter(|line| !line.text.is_empty())
}

fn picture(value: &Value) -> Option<OwnedMxcUri> {
    Some(OwnedMxcUri::from(value.as_str()?)).filter(|uri| uri.is_valid())
}

/// A status' emoji and text (MSC4426), if it has either.
fn status(value: &Value) -> Option<(Option<CutText>, Option<CutText>)> {
    let part = |name| value.get(name).and_then(text);
    let status = (part("emoji"), part("text"));
    (status.0.is_some() || status.1.is_some()).then_some(status)
}

/// The pronouns (MSC4247) in the interface's language, or the first the
/// profile gives.
fn pronouns(value: &Value) -> Option<CutText> {
    let sets = value.as_array()?;
    let in_ours = sets.iter().find(|set| {
        set.get("language")
            .and_then(Value::as_str)
            .and_then(|language| language.split('-').next())
            .is_some_and(|language| language.eq_ignore_ascii_case(LANGUAGE))
    });
    in_ours
        .into_iter()
        .chain(sets)
        .find_map(|set| text(set.get("summary")?))
}

/// The biography's plain text (MSC4440). Its HTML, which may name remote
/// pictures, is not read.
fn bio(value: &Value) -> Option<CutText> {
    let plain = value.get("m.text")?.as_array()?.iter().find_map(|text| {
        match text.get("mimetype").and_then(Value::as_str) {
            None | Some("text/plain") => text.get("body")?.as_str(),
            Some(_) => None,
        }
    })?;
    Some(cut(
        breaks(plain, '\n').trim_end().trim_start_matches('\n'),
        Field::Bio,
    ))
    .filter(|bio| !bio.text.is_empty())
}

/// `text` on one line, cut as every field but the biography is.
fn line(text: &str) -> CutText {
    cut(breaks(text, ' ').trim(), Field::Other)
}

/// `text` with each of Unicode's mandatory line breaks (UAX #14) as `to`:
/// the core counts `\n` alone.
pub(super) fn breaks(text: &str, to: char) -> String {
    text.replace("\r\n", "\n")
        .chars()
        .map(|c| match c {
            '\n' | '\r' | '\u{b}' | '\u{c}' | '\u{85}' | '\u{2028}' | '\u{2029}' => to,
            c => c,
        })
        .collect()
}

/// `text`, cut where the core cuts it.
fn cut(text: &str, field: Field) -> CutText {
    let chars: Vec<char> = text.chars().collect();
    let shown = person::field_cut(&chars, field);
    CutText {
        text: chars.iter().take(shown).collect(),
        cut: shown < chars.len(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(profile: &Value) -> ProfileFields {
        let profile = profile.as_object().expect("an object");
        fields(profile.iter().map(|(name, value)| (name.as_str(), value)))
    }

    fn shown(text: Option<&CutText>) -> Option<&str> {
        text.map(|text| text.text.as_str())
    }

    /// A request goes out before a read of the store ends, however long that
    /// takes, and its answer is kept until it is asked for: here the read ends
    /// only once the request went out and came back.
    #[tokio::test]
    async fn a_request_does_not_wait_for_the_store() {
        let busy = Busy::default();
        let mut answers = Answers::new();
        let (went, gone) = tokio::sync::oneshot::channel();
        let request = async move {
            went.send(()).expect("the read waits for it");
            "answer"
        };
        answers.send(request.boxed(), &Arc::new(busy.raise()));
        let read = answers.while_out(gone).await;
        assert_eq!(read, Ok(()));
        assert_eq!(busy.get(), 1, "until the answer was told");
        let answer = answers.next().await.map(|(answer, _)| answer);
        assert_eq!(answer, Some("answer"));
        assert_eq!(busy.get(), 0);
        assert!(answers.next().await.is_none());
    }

    #[test]
    fn a_profile_is_read_under_stable_and_unstable_names() {
        let fields = read(&serde_json::json!({
            "displayname": "Hana\nMori",
            "avatar_url": "mxc://hs.test/face",
            "chat.commet.profile_banner": "mxc://hs.test/wide",
            "org.matrix.msc4426.status": { "text": "At the tea house", "emoji": "\u{1f375}" },
            "io.fsky.nyx.pronouns": [
                { "language": "ja", "summary": "kanojo" },
                { "language": "en-GB", "summary": "she/her" }
            ],
            "gay.fomx.biography": { "m.text": [
                { "body": "<b>Tea</b>", "mimetype": "text/html" },
                { "body": "\r\nTea.\r\nMore tea.\n\n" }
            ] },
            "m.tz": "Asia/Tokyo",
            "us.cloke.msc4175.tz": "Asia/Seoul",
            "test.hs.tea": { "cups": 3 },
            "test.hs.none": ""
        }));
        assert_eq!(shown(fields.name.as_ref()), Some("Hana Mori"));
        assert!(fields.avatar.is_some() && fields.banner.is_some());
        assert_eq!(shown(fields.status.as_ref()), Some("At the tea house"));
        assert_eq!(shown(fields.status_emoji.as_ref()), Some("\u{1f375}"));
        assert_eq!(shown(fields.pronouns.as_ref()), Some("she/her"));
        assert_eq!(shown(fields.bio.as_ref()), Some("Tea.\nMore tea."));
        assert_eq!(shown(fields.time_zone.as_ref()), Some("Asia/Tokyo"));
        let others: Vec<_> = fields
            .others
            .iter()
            .map(|field| (field.name.text.as_str(), field.value.text.as_str()))
            .collect();
        assert_eq!(others, [("test.hs.tea", r#"{"cups":3}"#)]);
    }

    #[test]
    fn a_known_field_of_another_shape_is_listed_as_it_is() {
        let fields = read(&serde_json::json!({
            "avatar_url": "https://hs.test/face.png",
            "m.biography": "Tea.",
            "m.status": 4
        }));
        assert!(fields.avatar.is_none() && fields.bio.is_none() && fields.status.is_none());
        assert_eq!(fields.others.len(), 3);
    }

    #[test]
    fn long_texts_are_cut() {
        let bio = "tea\u{2028}".repeat(61);
        let fields = read(&serde_json::json!({
            "displayname": "x".repeat(300),
            "m.biography": { "m.text": [{ "body": bio }] }
        }));
        let name = fields.name.expect("a name");
        assert_eq!((name.text.len(), name.cut), (256, true));
        let bio = fields.bio.expect("a bio");
        assert_eq!((bio.text.lines().count(), bio.cut), (60, true));
    }

    #[test]
    fn nothing_printed_names_the_person() {
        let fields = read(&serde_json::json!({ "displayname": "Hana Mori" }));
        assert!(!format!("{fields:?}").contains("Hana"));
    }
}
