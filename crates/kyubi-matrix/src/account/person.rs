// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! One person in the account actor, for the person panel (D440, D441;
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

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use futures_util::future::BoxFuture;
use futures_util::stream::{BoxStream, FuturesUnordered, SelectAll};
use futures_util::{FutureExt as _, StreamExt as _};
use kyubi_core::person::{
    self, Cause, DeviceReads, Field, OwnIdentity, OwnerIdentity, PersonAsk, PersonDevice,
    PersonFacts, RoomSeen, Trust,
};
use matrix_sdk::encryption::LocalTrust;
use matrix_sdk::encryption::identities::{Device, UserIdentity};
use matrix_sdk::event_handler::EventHandlerHandle;
use matrix_sdk::ruma::api::Metadata as _;
use matrix_sdk::ruma::api::client::membership::get_mutual_rooms;
use matrix_sdk::ruma::events::room::MediaSource;
use matrix_sdk::ruma::events::room::member::{
    MembershipState, RoomMemberEventContent, SyncRoomMemberEvent,
};
use matrix_sdk::ruma::events::room::power_levels::SyncRoomPowerLevelsEvent;
use matrix_sdk::ruma::{OwnedMxcUri, OwnedRoomId, OwnedUserId, UserId};
use matrix_sdk::{Client, Room, RoomState};
use serde_json::Value;
use tokio::sync::mpsc;
use tokio::task::{AbortHandle, JoinSet};
use tracing::Instrument as _;

use super::actor::{AccountEvent, Busy, BusyGuard};
use super::avatars::Face;
use super::downloads::{FileKey, SentFile};
use super::members::{self, Membership, Power, Role};
use super::previews::{PreviewFiles, PreviewKey};
use super::rows::{self, Keys, RoomKey, UserKey};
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

/// A person command from the UI.
#[derive(Clone, Copy, PartialEq, Eq)]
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
}

impl std::fmt::Debug for PersonCommand {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (name, person) = match self {
            Self::Open { person, .. } => ("Open", person),
            Self::Ask { person, .. } => ("Ask", person),
            Self::Close { person } => ("Close", person),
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
    /// Whether it can read what the account sends.
    pub reads: DeviceReads,
    /// Whether it is the device kyubi runs as.
    pub this: bool,
}

/// A room both are in.
#[derive(Clone, PartialEq, Eq)]
pub struct MutualRoom {
    /// The room.
    pub room: RoomKey,
    /// Its display name as the SDK computed it.
    pub name: String,
    /// Its avatar and colour seed.
    pub face: Face,
}

/// What the account knows of a person.
#[derive(Clone, PartialEq, Eq)]
pub struct PersonDetails {
    /// The user ID. Text to draw and copy only (D92).
    pub user_id: String,
    /// Whether it is the account's own user.
    pub own: bool,
    /// The name in the room, or the profile's where the room has none.
    pub name: Option<String>,
    /// The avatar and the colour seed.
    pub face: Face,
    /// The avatar, large.
    pub picture: Option<PreviewKey>,
    /// The avatar whole, for the media viewer.
    pub whole: Option<FileKey>,
    /// The banner.
    pub banner: Option<PreviewKey>,
    /// The membership of the room, if the store has it.
    pub membership: Option<Membership>,
    /// The role and the power level in the room, for a member of it.
    pub role: Option<(Role, Power)>,
    /// Whether the account verified them.
    pub verified: Verified,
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
    /// The rooms both are in, by name; empty for the account's own user.
    pub mutual: Vec<MutualRoom>,
    /// How far the request for the mutual rooms got.
    pub mutual_asked: Asked,
}

impl std::fmt::Debug for PersonDetails {
    /// Without what names the person or their devices.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PersonDetails")
            .field("own", &self.own)
            .field("role", &self.role)
            .field("verified", &self.verified)
            .field("devices", &self.devices.len())
            .field("devices_asked", &self.devices_asked)
            .field("profile_asked", &self.profile_asked)
            .field("mutual", &self.mutual.len())
            .field("mutual_asked", &self.mutual_asked)
            .finish_non_exhaustive()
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
}

/// A cause for asking, with the busy count its command raised.
type Wanted = (Cause, BusyGuard);

/// A person the account's panels follow.
struct Followed {
    causes: mpsc::UnboundedSender<Wanted>,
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
    open: HashMap<PersonIn, Followed>,
    /// The tasks of the people followed, and of others until they ended.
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
            client,
            keys,
            events,
            busy,
            send_to,
            open: HashMap::new(),
            tasks: JoinSet::new(),
        }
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
        let (changed, changes) = mpsc::unbounded_channel();
        let handlers = vec![
            self.client.add_event_handler({
                let changed = changed.clone();
                let user = user.clone();
                let own = room.own_user_id().to_owned();
                move |event: SyncRoomMemberEvent| {
                    if *event.state_key() == user || *event.state_key() == own {
                        let _gone = changed.send(());
                    }
                    std::future::ready(())
                }
            }),
            room.add_event_handler(move |_: SyncRoomPowerLevelsEvent| {
                let _gone = changed.send(());
                std::future::ready(())
            }),
        ];
        let follower = Follower {
            client: self.client.clone(),
            keys: self.keys.clone(),
            events: self.events.clone(),
            send_to: self.send_to,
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

    fn unfollow(&mut self, person: PersonIn) {
        if let Some(followed) = self.open.remove(&person) {
            for handler in followed.handlers {
                self.client.remove_event_handler(handler);
            }
            followed.task.abort();
        }
    }

    /// Stops following everyone, and returns once no task holds the client
    /// any more.
    pub async fn stop(&mut self) {
        let open: Vec<PersonIn> = self.open.keys().copied().collect();
        for person in open {
            self.unfollow(person);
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

impl Learnt {
    /// The part of `ask` that is not on its way already, which is marked as
    /// on its way.
    fn begin(&mut self, ask: PersonAsk) -> PersonAsk {
        let start = |wanted: bool, asked: &mut Asked| {
            let starts = wanted && *asked != Asked::Running;
            if starts {
                *asked = Asked::Running;
            }
            starts
        };
        PersonAsk {
            profile: start(ask.profile, &mut self.profile_asked),
            mutual: start(ask.mutual, &mut self.mutual_asked),
            devices: start(ask.devices, &mut self.devices_asked),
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
type Answers = FuturesUnordered<BoxFuture<'static, (Answer, Arc<BusyGuard>)>>;

/// The task that follows one person.
struct Follower {
    client: Client,
    keys: Keys,
    events: mpsc::UnboundedSender<AccountEvent>,
    send_to: SendTo,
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
        let mut keys_changed = self.key_changes().await;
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
                Some(()) = keys_changed.next() => {}
            }
            // A burst of changes is read once.
            while changes.try_recv().is_ok() {}
            while keys_changed.next().now_or_never().flatten().is_some() {}
            let details = self.read().await;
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

    /// A beat for each change of a device or an identity of the person or of
    /// the account.
    async fn key_changes(&self) -> SelectAll<BoxStream<'static, ()>> {
        let encryption = self.client.encryption();
        let mut changes = SelectAll::new();
        let whose = [self.user.clone(), self.room.own_user_id().to_owned()];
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

    fn own(&self) -> bool {
        self.user == self.room.own_user_id()
    }

    /// What the core decides an ask from. Nothing here asks the homeserver:
    /// one whose versions the store does not have is taken to offer no
    /// mutual rooms, and a device list whose state cannot be read is taken
    /// to be kept up to date, so that no key query goes out.
    async fn facts(&self) -> PersonFacts {
        PersonFacts {
            own: self.own(),
            mutual_offered: MutualPath::offered(&self.client).await.is_some(),
            devices_followed: self.devices_followed().await,
        }
    }

    async fn devices_followed(&self) -> bool {
        let encryption = self.client.encryption();
        if encryption.ed25519_key().await.is_none() {
            return true;
        }
        encryption
            .tracked_users()
            .await
            .map_or(true, |tracked| tracked.contains(&self.user))
    }

    /// Adds the requests of `ask` to `answers`, which sends them.
    fn ask(&self, ask: PersonAsk, answers: &mut Answers, busy: &Arc<BusyGuard>) {
        let send = |answer: BoxFuture<'static, Answer>| {
            let busy = Arc::clone(busy);
            answers.push(async move { (answer.await, busy) }.boxed());
        };
        if ask.profile {
            send(profile(self.client.clone(), self.user.clone()).boxed());
        }
        if ask.mutual {
            send(mutual(self.client.clone(), self.user.clone()).boxed());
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
        let avatar = member
            .as_ref()
            .and_then(|member| member.avatar_url().map(ToOwned::to_owned))
            .or_else(|| fields.and_then(|fields| fields.avatar.clone()));
        let facts = self.facts().await;
        let (verified, devices) = self.trust().await;
        PersonDetails {
            user_id: self.user.to_string(),
            own: facts.own,
            name: member
                .as_ref()
                .and_then(|member| member.display_name().map(ToOwned::to_owned))
                .or_else(|| fields?.name.as_ref().map(|name| name.text.clone())),
            face: self.keys.user_face(&self.user, avatar.as_deref()),
            picture: avatar.clone().map(|uri| self.picture(uri)),
            whole: avatar.map(|uri| {
                self.keys.file(SentFile {
                    source: MediaSource::Plain(uri),
                    name: "avatar".to_owned(),
                    bytes: None,
                    pending: false,
                })
            }),
            banner: fields
                .and_then(|fields| fields.banner.clone())
                .map(|uri| self.picture(uri)),
            membership: member
                .as_ref()
                .and_then(|member| members::membership(member.membership())),
            role: member
                .as_ref()
                .filter(|member| *member.membership() == MembershipState::Join)
                .map(|member| {
                    (
                        members::role(&member.suggested_role_for_power_level()),
                        members::power(member),
                    )
                }),
            verified,
            devices,
            devices_followed: facts.devices_followed,
            devices_askable: person::person_asks(Cause::KeysAsked, facts).devices,
            devices_asked: self.learnt.devices_asked,
            profile,
            profile_asked: self.learnt.profile_asked,
            mutual: self.mutual().await,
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
            small: false,
        })
    }

    /// Whether the account verified the person, and their devices, from the
    /// store alone.
    async fn trust(&self) -> (Verified, Vec<DeviceOf>) {
        let encryption = self.client.encryption();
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
        let Ok(devices) = encryption.get_user_devices(&self.user).await else {
            return (verified(owner.as_ref()), Vec::new());
        };
        let mut devices: Vec<DeviceOf> = devices
            .devices()
            .map(|device| {
                let this = self.own() && self.client.device_id() == Some(device.device_id());
                DeviceOf {
                    name: device
                        .display_name()
                        .filter(|name| !name.trim().is_empty())
                        .map(line),
                    id: device.device_id().to_string(),
                    reads: person::device_reads(
                        rule(self.send_to),
                        own,
                        owner_identity(owner.as_ref()),
                        device_facts(&device, this, self.own()),
                    ),
                    this,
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
        (verified(owner.as_ref()), devices)
    }

    /// The rooms both are in, by name, from the member events the store has
    /// and from what the homeserver said. The account's own user is in every
    /// one of its rooms, so none is listed for it.
    async fn mutual(&self) -> Vec<MutualRoom> {
        if self.own() {
            return Vec::new();
        }
        let mut rooms: Vec<(String, Room)> = self
            .client
            .joined_rooms()
            .into_iter()
            .map(|room| {
                let name = room
                    .cached_display_name()
                    .map_or_else(String::new, |name| name.to_string());
                (name, room)
            })
            .collect();
        rooms.sort_by_cached_key(|(name, room)| (name.to_lowercase(), room.room_id().to_owned()));
        let mut seen = Vec::with_capacity(rooms.len());
        for (_, room) in &rooms {
            seen.push(RoomSeen {
                joined: room.state() == RoomState::Joined,
                space: room.is_space(),
                here: joined(room, &self.user).await,
                said: self.learnt.said.contains(room.room_id()),
            });
        }
        person::mutual_rooms(&seen)
            .into_iter()
            .filter_map(|at| rooms.get(at))
            .map(|(name, room)| {
                let avatar = room.avatar_url().or_else(|| {
                    rows::others_avatar(room.direct_targets_length(), room.clone_info().heroes())
                });
                MutualRoom {
                    room: self.keys.room(room.room_id()),
                    name: name.clone(),
                    face: self.keys.room_face(room.room_id(), avatar.as_deref()),
                }
            })
            .collect()
    }
}

/// Whether the store says `user` is joined to `room`.
async fn joined(room: &Room, user: &UserId) -> bool {
    room.get_state_event_static_for_key::<RoomMemberEventContent, _>(user)
        .await
        .ok()
        .flatten()
        .and_then(|event| event.deserialize().ok())
        .is_some_and(|event| *event.membership() == MembershipState::Join)
}

const fn rule(send_to: SendTo) -> person::SendTo {
    match send_to {
        SendTo::AllDevices => person::SendTo::All,
        SendTo::CrossSignedDevices => person::SendTo::CrossSigned,
        SendTo::VerifiedDevices => person::SendTo::Verified,
    }
}

fn own_identity(identity: Option<&UserIdentity>) -> OwnIdentity {
    match identity {
        None => OwnIdentity::Missing,
        Some(identity) if identity.is_verified() => OwnIdentity::Verified,
        Some(_) => OwnIdentity::Unverified,
    }
}

fn owner_identity(identity: Option<&UserIdentity>) -> OwnerIdentity {
    match identity {
        None => OwnerIdentity::Missing,
        Some(identity) if identity.has_verification_violation() => OwnerIdentity::Changed,
        Some(_) => OwnerIdentity::Current,
    }
}

fn verified(identity: Option<&UserIdentity>) -> Verified {
    match identity {
        None => Verified::Unknown,
        Some(identity) if identity.has_verification_violation() => Verified::Changed,
        Some(identity) if identity.is_verified() => Verified::Yes,
        Some(_) => Verified::No,
    }
}

fn device_facts(device: &Device, this: bool, own_user: bool) -> PersonDevice {
    PersonDevice {
        own_user,
        this,
        signed: device.is_cross_signed_by_owner(),
        verified: device.is_verified_with_cross_signing(),
        trust: match device.local_trust_state() {
            LocalTrust::Unset => Trust::Unset,
            LocalTrust::Verified => Trust::Verified,
            LocalTrust::Ignored => Trust::Ignored,
            LocalTrust::BlackListed => Trust::Blocked,
        },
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
    /// From the versions the store has; it asks nothing.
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
async fn mutual(client: Client, user: OwnedUserId) -> Answer {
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
    Answer::Mutual(answered("mutual_rooms", asking, |_| false).await)
}

/// Fetches the person's devices and identity into the store
/// (`POST /keys/query`).
async fn devices(client: Client, user: OwnedUserId) -> Answer {
    let encryption = client.encryption();
    let answer = answered("devices", encryption.request_user_identity(&user), |_| {
        false
    })
    .await;
    Answer::Devices(answer.map_or_else(|asked| asked, |_| Asked::Answered))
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
fn breaks(text: &str, to: char) -> String {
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
