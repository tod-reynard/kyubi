// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Upgrading a room to a newer version, and what leads from the old room to
//! the new one
//! ([D1266](../../../../docs/architecture.md#decision-records)).
//!
//! The homeserver makes the new room and marks the old one as replaced with
//! one request, which can't be taken back. Whether it may go out, and what the
//! user has to have agreed to, is the core's answer
//! ([`kyubi_core::room_upgrade`]), asked anew from what the homeserver holds
//! right before. Then the new room takes the old one's place in the spaces the
//! user chose, and the others are invited, each as any other invitation is.
//! Without the request, in a room that somebody has replaced already, the same
//! brings the others along.

use std::collections::HashSet;
use std::time::Duration;

use kyubi_core::layout::AcctRef;
use kyubi_core::moderation::{Act, Own, Power};
use kyubi_core::room_list::{ParentAsk, space_add_permit, space_edit_permit};
use kyubi_core::room_upgrade::{
    self, CreatorsOffer, Facts, Line, Offers, Other, PlaceStep, Question, Refusal, UpgradePermit,
    UpgradeStep, Version, Wish, place_step, upgrade_step,
};
use matrix_sdk::config::RequestConfig;
use matrix_sdk::deserialized_responses::RawSyncOrStrippedState;
use matrix_sdk::ruma::api::client::discovery::get_capabilities::v3::{
    RoomVersionStability, RoomVersionsCapability,
};
use matrix_sdk::ruma::api::client::room::upgrade_room;
use matrix_sdk::ruma::events::room::create::RoomCreateEventContent;
use matrix_sdk::ruma::events::room::join_rules::JoinRule;
use matrix_sdk::ruma::events::room::tombstone::RoomTombstoneEventContent;
use matrix_sdk::ruma::events::space::parent::SpaceParentEventContent;
use matrix_sdk::ruma::events::{
    RedactContent, RedactedStateEventContent, StateEventType, StaticStateEventContent,
};
use matrix_sdk::ruma::{OwnedRoomId, OwnedServerName, OwnedUserId, RoomId, RoomVersionId, UserId};
use matrix_sdk::{Client, Room, RoomMemberships, RoomState};
use serde_json::{Map, Value};
use tokio::sync::mpsc;

use super::moderation::{
    Answer, Batch, Failure, Pair, ROOM_CHANGE, Sent, Standing, Stop, Tries, power, room_of,
    run_told, state,
};
use super::reach::Reaches;
use super::read_only::ReadOnly;
use super::resend_state::Invited;
use super::room_admin::{joins, spaces_of};
use super::rows::{Keys, RoomKey, UserKey};
use super::space_edits::{self, SpaceEdit, SpaceEditError};
use super::spaces::SpaceRef;
use super::steer::GRACE;
use crate::log_events;

/// How long the homeserver may take to make the new room. One with a long list
/// of bans copies each of them.
const MAKING_WAITS: Duration = Duration::from_mins(10);

/// How long the account's sync may take to bring the new room.
const COMING_WAITS: Duration = if cfg!(test) {
    Duration::from_secs(2)
} else {
    Duration::from_mins(2)
};

/// How long to wait before each look at the old room after an answer was lost:
/// the homeserver may still be at it.
const MARK_AFTER: [Duration; 5] = if cfg!(test) {
    [Duration::ZERO, MARK_TEST, MARK_TEST, MARK_TEST, MARK_TEST]
} else {
    [
        Duration::ZERO,
        Duration::from_secs(5),
        Duration::from_secs(15),
        Duration::from_secs(40),
        Duration::from_mins(1),
    ]
};
const MARK_TEST: Duration = Duration::from_millis(50);

/// How many people are offered as creators at most: each has a box in the
/// question, and where the level is 0 everybody would be one of them.
const MOST_LEADERS: usize = 100;

/// How long the change of a space's list may take.
const PLACE_WAITS: Duration = Duration::from_mins(3);

/// The account in the facts of the core's permits for spaces, which are made
/// and spent here, at one account.
fn here() -> AcctRef {
    AcctRef::new(1)
}

/// What "Manage room" shows of a room's version.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VersionLine {
    /// The version, where the account knows it.
    pub version: Option<String>,
    /// The one the homeserver recommends, where it said so.
    pub recommended: Option<String>,
    /// What can be done.
    pub line: Line,
    /// Where the room leads.
    pub linked: Linked,
}

/// A version that the room can be upgraded to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OfferedVersion {
    /// Its name.
    pub text: String,
    /// Whether the homeserver calls it finished.
    pub stable: bool,
}

/// Someone who could be a creator of the new room, or is to be invited.
#[derive(Clone, PartialEq, Eq)]
pub struct Somebody {
    /// Who.
    pub user: UserKey,
    /// Their display name in the room, if they set one.
    pub name: Option<String>,
    /// Their user ID. Text to draw only (D92).
    pub id: String,
}

impl std::fmt::Debug for Somebody {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Somebody")
            .field("user", &self.user)
            .finish_non_exhaustive()
    }
}

/// A space the old room is in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    /// The space.
    pub space: RoomKey,
    /// Its name, if it has one.
    pub name: Option<String>,
    /// Whether this account may change its list.
    pub may: bool,
}

/// Everything the question about an upgrade is made of.
#[derive(Debug, PartialEq, Eq)]
pub struct Look {
    /// The room.
    pub room: RoomKey,
    /// What can be done.
    pub line: Line,
    /// The room that replaced it, where the account is in that.
    pub new_room: Option<RoomKey>,
    /// That room's name, if it has one.
    pub new_name: Option<String>,
    /// The versions to choose from, in the order they are shown.
    pub versions: Vec<OfferedVersion>,
    /// The one chosen at first, by its place in `versions`.
    pub chosen: Option<usize>,
    /// The others to invite: those in the old room and not in the new one.
    pub others: Vec<Somebody>,
    /// Whether to invite them, before the user chose.
    pub invite: bool,
    /// Everybody who can be named as a creator, for their names.
    pub leaders: Vec<Somebody>,
    /// The spaces the room is in.
    pub places: Vec<Place>,
    /// What the core is asked about.
    pub known: Known,
}

/// What the core decides from: [`Facts`] borrows it.
#[derive(Debug, PartialEq, Eq)]
pub struct Known {
    /// The account.
    pub me: UserKey,
    /// What it may do in the room.
    pub own: Own,
    /// The level an upgrade takes.
    pub needed: i64,
    /// Whether the room is replaced already.
    pub replaced: bool,
    /// The room's version, where ruma has its rules.
    pub version: Option<String>,
    /// Whether its creators have unlimited power.
    pub unlimited: bool,
    /// What the homeserver has, or `None` where it did not say.
    pub available: Option<Vec<Version>>,
    /// The version it recommends, or nothing.
    pub default: String,
    /// The others in the room, and its creators who left.
    pub people: Vec<Other>,
    /// How many others are in the room.
    pub others: u64,
    /// Who may join it.
    pub join: kyubi_core::membership::JoinRule,
    /// Whether its messages are encrypted, or may be.
    pub encrypted: bool,
}

impl Known {
    fn facts(&self) -> Facts<'_> {
        Facts {
            me: self.me.0,
            own: self.own,
            needed: self.needed,
            replaced: self.replaced,
            version: self.version.as_deref().unwrap_or_default().as_bytes(),
            unlimited: self.unlimited,
            available: self.available.as_deref().unwrap_or_default(),
            people: &self.people,
            others: self.others,
            join: self.join,
            encrypted: self.encrypted,
        }
    }

    /// The versions that are offered, where both the room's own and what the
    /// homeserver has are known.
    fn offers(&self) -> Option<Offers> {
        let now = self.version.as_ref()?;
        let available = self.available.as_ref()?;
        Some(room_upgrade::offers(
            now.as_bytes(),
            self.default.as_bytes(),
            available,
        ))
    }

    fn line(&self, in_new_room: bool) -> Line {
        let newer = self.offers().map(|offers| !offers.places.is_empty());
        room_upgrade::line(self.own, self.needed, self.replaced, in_new_room, newer)
    }
}

impl Look {
    /// Who can be a creator of the new room beside the account, if it gets the
    /// version at `place`, and whether they are to be before the user chose.
    #[must_use]
    pub fn creators(&self, place: usize) -> CreatorsOffer {
        let text = self.versions.get(place).map(|v| v.text.as_bytes());
        let unlimited = self
            .known
            .available
            .iter()
            .flatten()
            .any(|version| Some(version.text.as_slice()) == text && version.creators);
        room_upgrade::creators_offer(&self.known.facts(), unlimited)
    }

    /// What the user is asked before the room gets the version at `place` with
    /// `creators`, or why it can't.
    ///
    /// # Errors
    ///
    /// The core's refusal.
    pub fn asks(&self, place: usize, creators: Vec<u64>) -> Result<(Wish, Question), Refusal> {
        let version = self.versions.get(place).ok_or(Refusal::Version)?;
        let wish = Wish {
            version: version.text.clone().into_bytes(),
            creators,
        };
        match upgrade_step(self.room.0, &self.known.facts(), &wish, None) {
            UpgradeStep::Refuse(refusal) => Err(refusal),
            UpgradeStep::Ask(question) => Ok((wish, question)),
            // The core does nothing that nobody agreed to (UP-7).
            UpgradeStep::Do(_) => Err(Refusal::Version),
        }
    }
}

/// An upgrade the user agreed to.
#[derive(Debug)]
pub struct Agreed {
    /// What they want.
    pub wish: Wish,
    /// What they were asked.
    pub question: Question,
}

/// What to do for a room that is to be replaced, or is.
#[derive(Debug)]
pub struct Upgrade {
    /// The old room.
    pub room: RoomKey,
    /// The upgrade, or `None` where the room is replaced already.
    pub agreed: Option<Agreed>,
    /// The room that replaced it when the user was asked, where one had.
    pub new_room: Option<RoomKey>,
    /// The spaces in which the new room takes the old one's place.
    pub spaces: Vec<RoomKey>,
    /// Who is invited to the new room.
    pub people: Vec<UserKey>,
}

/// What came of one step. The steps are the upgrade where there is one, then
/// the spaces, then the people.
#[derive(Debug)]
pub enum UpgradeAnswer {
    /// The room was replaced by this one.
    Replaced(RoomKey),
    /// The room isn't any more what the user was asked about. Nothing was
    /// sent.
    Changed,
    /// The core refuses it. Nothing was sent.
    Refused(Refusal),
    /// It was not done, or that is not known.
    Failed(Failure),
    /// The new room is in the old one's place.
    Placed,
    /// This account may not change the space's list.
    NoPlace,
    /// What came of an invitation.
    Invited(Answer),
    /// Somebody who is not in the old room any more was not invited.
    Gone,
}

impl UpgradeAnswer {
    /// The answer as a written-out word, for the log outline and snapshots.
    #[must_use]
    pub const fn name(&self) -> &'static str {
        match self {
            Self::Replaced(_) => "replaced",
            Self::Changed => "changed",
            Self::Refused(Refusal::NotInRoom) => "not_in_room",
            Self::Refused(Refusal::Replaced) => "already_replaced",
            Self::Refused(Refusal::Level(_)) => "level",
            Self::Refused(Refusal::Version) => "version",
            Self::Refused(Refusal::Creator(_)) => "creator",
            Self::Failed(failure) => failure.name(),
            Self::Placed => "placed",
            Self::NoPlace => "no_place",
            Self::Invited(answer) => answer.name(),
            Self::Gone => "gone",
        }
    }
}

/// The room that replaced another, or the one it replaced.
#[derive(Clone, PartialEq, Eq)]
pub struct Leads {
    /// A link to it, over the server of whoever said so.
    pub href: String,
    /// It.
    pub room: RoomKey,
}

impl std::fmt::Debug for Leads {
    /// Without the link.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Leads")
            .field("room", &self.room)
            .finish_non_exhaustive()
    }
}

/// Where a room leads, for the bar over its composer and "About this room".
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Linked {
    /// Whether it is marked as replaced.
    pub replaced: bool,
    /// The room that replaced it, where the mark names one.
    pub new_room: Option<Leads>,
    /// The room it replaced.
    pub old_room: Option<Leads>,
}

/// What the room's state says of the one before it and the one after it, from
/// the account's store.
pub(super) async fn linked(keys: &Keys, room: &Room) -> Linked {
    let mut linked = Linked {
        replaced: room.is_tombstoned(),
        ..Linked::default()
    };
    if let Some(next) = room.successor_room() {
        let by = room
            .get_state_event_static::<RoomTombstoneEventContent>()
            .await;
        let via = by.ok().flatten().and_then(|event| sender_of(&event));
        linked.new_room = Some(leads(keys, &next.room_id, via));
    }
    if let Some(before) = room.predecessor_room() {
        let by = room
            .get_state_event_static::<RoomCreateEventContent>()
            .await;
        let via = by.ok().flatten().and_then(|event| sender_of(&event));
        linked.old_room = Some(leads(keys, &before.room_id, via));
    }
    linked
}

/// The server of whoever sent a state event.
fn sender_of<C>(event: &RawSyncOrStrippedState<C>) -> Option<OwnedServerName>
where
    C: StaticStateEventContent + RedactContent,
    C::Redacted: RedactedStateEventContent,
{
    let sender = match event {
        RawSyncOrStrippedState::Sync(raw) => raw.get_field::<String>("sender"),
        RawSyncOrStrippedState::Stripped(raw) => raw.get_field::<String>("sender"),
    };
    let sender = UserId::parse(sender.ok().flatten()?).ok()?;
    Some(sender.server_name().to_owned())
}

fn leads(keys: &Keys, room: &RoomId, via: Option<OwnedServerName>) -> Leads {
    Leads {
        href: room.matrix_uri_via(via, false).to_string(),
        room: keys.room(room),
    }
}

/// How long the homeserver may take to say which versions it has. The page
/// does not wait longer: it says then that this isn't known.
const VERSIONS_WAITS: Duration = Duration::from_secs(20);

/// The room versions the homeserver has and the one it recommends. They are
/// asked for once in a while (matrix-sdk 0.21.0,
/// `client/homeserver_capabilities.rs`).
async fn versions(client: &Client) -> Option<RoomVersionsCapability> {
    let asked = client.homeserver_capabilities();
    tokio::time::timeout(VERSIONS_WAITS, asked.room_versions())
        .await
        .ok()?
        .ok()
}

/// Whether the creators of a room have unlimited power by the rules of
/// `version`, or `None` where ruma has no rules for it.
fn unlimited_in(version: &RoomVersionId) -> Option<bool> {
    let rules = version.rules()?;
    Some(rules.authorization.explicitly_privilege_room_creators)
}

fn version_of(version: &RoomVersionId, stability: &RoomVersionStability) -> Version {
    let creators = unlimited_in(version);
    Version {
        text: version.as_str().as_bytes().to_vec(),
        stable: *stability == RoomVersionStability::Stable,
        known: creators.is_some(),
        creators: creators.unwrap_or(false),
    }
}

/// The room that replaced `room`, where the account is in it and it says so
/// too: whoever may mark a room as replaced could name any other.
fn new_room(client: &Client, room: &Room) -> Option<Room> {
    let next = client.get_room(&room.successor_room()?.room_id)?;
    let before = next.predecessor_room()?.room_id;
    (next.state() == RoomState::Joined && before == room.room_id()).then_some(next)
}

/// What is known of the room without its people.
async fn known(client: &Client, keys: &Keys, room: &Room, standing: &Standing) -> Known {
    let versions = versions(client).await;
    let version = room
        .version()
        .and_then(|version| Some((unlimited_in(&version)?, version)));
    let encryption = room.encryption_state();
    Known {
        me: keys.user(room.own_user_id()),
        own: standing.own(),
        needed: standing
            .levels
            .for_state(StateEventType::RoomTombstone)
            .into(),
        replaced: room.is_tombstoned(),
        unlimited: version.as_ref().is_some_and(|(unlimited, _)| *unlimited),
        version: version.map(|(_, version)| version.to_string()),
        default: versions
            .as_ref()
            .map_or_default(|versions| versions.default.to_string()),
        available: versions.map(|versions| {
            let all = versions.available.iter();
            all.map(|(version, stability)| version_of(version, stability))
                .collect()
        }),
        people: Vec::new(),
        others: 0,
        join: joins(room.join_rule().as_ref()),
        encrypted: encryption.is_encrypted() || encryption.is_unknown(),
    }
}

/// What "Manage room" shows of the room's version.
pub(super) async fn version_line(
    client: &Client,
    keys: &Keys,
    room: &Room,
    standing: &Standing,
) -> VersionLine {
    let known = known(client, keys, room, standing).await;
    VersionLine {
        line: known.line(new_room(client, room).is_some()),
        recommended: known
            .available
            .as_ref()
            .map(|_| known.default.clone())
            .filter(|default| !default.is_empty()),
        // One that ruma has no rules for is shown as it is.
        version: room.version().map(|version| version.to_string()),
        linked: linked(keys, room).await,
    }
}

/// A member as read.
struct Member {
    user: OwnedUserId,
    name: Option<String>,
}

/// The members of a room, from the homeserver, since a sync can leave one out
/// (B410).
async fn members_of(room: &Room, which: RoomMemberships) -> Result<Vec<Member>, Failure> {
    room.mark_members_missing();
    let members = room
        .members(which)
        .await
        .map_err(|_unread| Failure::Unreadable)?;
    Ok(members
        .iter()
        .map(|member| Member {
            user: member.user_id().to_owned(),
            name: member.display_name().map(ToOwned::to_owned),
        })
        .collect())
}

/// Adds the people to what is known of the room.
fn with_people(
    keys: &Keys,
    room: &Room,
    standing: &Standing,
    known: &mut Known,
    members: &[Member],
) {
    let me = room.own_user_id();
    let mut people: Vec<Other> = members
        .iter()
        .filter(|member| member.user != me)
        .map(|member| Other {
            user: keys.user(&member.user).0,
            joined: true,
            power: power(standing.levels.for_user(&member.user)),
        })
        .collect();
    known.others = u64::try_from(people.len()).unwrap_or(u64::MAX);
    if known.unlimited {
        // A creator stays one after they left.
        for creator in room.creators().into_iter().flatten() {
            let user = keys.user(&creator).0;
            if creator != me && people.iter().all(|other| other.user != user) {
                people.push(Other {
                    user,
                    joined: false,
                    power: Power::Creator,
                });
            }
        }
    }
    // Those with a power that counts, in an order that stays. The core asks
    // for no others, and nobody reads hundreds of names.
    people.retain(|other| match other.power {
        Power::Creator => true,
        Power::Level(level) => level >= known.needed,
    });
    people.sort_unstable_by_key(|other| (other.power != Power::Creator, other.user));
    people.truncate(MOST_LEADERS);
    known.people = people;
}

/// Reads all that the question about an upgrade is made of. Sends no act.
///
/// # Errors
///
/// [`Failure::UnknownRoom`], and [`Failure::Unreadable`] where the members or
/// the power levels can't be read.
pub(super) async fn look(
    client: &Client,
    keys: &Keys,
    room: RoomKey,
    stop: &mut Stop,
) -> Result<Box<Look>, Failure> {
    let key = room;
    let room = room_of(client, keys, key)?;
    let standing = Standing::held(&room).await?;
    let mut known = known(client, keys, &room, &standing).await;
    let members = stop
        .within(COMING_WAITS, members_of(&room, RoomMemberships::JOIN))
        .await??;
    with_people(keys, &room, &standing, &mut known, &members);
    let next = new_room(client, &room);
    let there = match &next {
        Some(next) => {
            stop.within(
                COMING_WAITS,
                members_of(next, RoomMemberships::JOIN | RoomMemberships::INVITE),
            )
            .await??
        }
        None => Vec::new(),
    };
    let there: HashSet<OwnedUserId> = there.into_iter().map(|member| member.user).collect();
    let named = |user: &UserId, name: Option<String>| Somebody {
        user: keys.user(user),
        name,
        id: user.to_string(),
    };
    let others: Vec<Somebody> = members
        .iter()
        .filter(|member| member.user != room.own_user_id())
        .filter(|member| !there.contains(&member.user))
        .map(|member| named(&member.user, member.name.clone()))
        .collect();
    let mut leaders = Vec::new();
    for unlimited in [true, false] {
        for user in room_upgrade::creators_offer(&known.facts(), unlimited).people {
            let user = UserKey(user);
            let Some(id) = keys.user_id(user) else {
                continue;
            };
            if leaders.iter().all(|known: &Somebody| known.user != user) {
                let member = members.iter().find(|member| member.user == id);
                leaders.push(named(&id, member.and_then(|member| member.name.clone())));
            }
        }
    }
    let mut places = Vec::new();
    for space in spaces_of(client, &room).await {
        let at = keys.room(space.room_id());
        places.push(Place {
            space: at,
            name: space.cached_display_name().map(|name| name.to_string()),
            may: may_list(client, keys, at).await,
        });
    }
    // A replaced room is offered no version, also where the core has some.
    let line = known.line(next.is_some());
    let offers = known.offers().filter(|_| line != Line::BringAlong);
    let available = known.available.as_deref().unwrap_or_default();
    let offered = offers.iter().flat_map(|offers| &offers.places);
    let versions = offered
        .filter_map(|place| available.get(*place))
        .map(|version| OfferedVersion {
            text: String::from_utf8_lossy(&version.text).into_owned(),
            stable: version.stable,
        })
        .collect();
    let chosen = offers.as_ref().and_then(|offers| {
        let chosen = offers.chosen?;
        offers.places.iter().position(|place| *place == chosen)
    });
    let waiting = u64::try_from(others.len()).unwrap_or(u64::MAX);
    Ok(Box::new(Look {
        room: key,
        line,
        new_name: next
            .as_ref()
            .and_then(|next| next.cached_display_name())
            .map(|name| name.to_string()),
        new_room: next.map(|next| keys.room(next.room_id())),
        versions,
        chosen,
        invite: room_upgrade::invite_at_first(known.join, waiting),
        others,
        leaders,
        places,
        known,
    }))
}

/// Whether this account may change the list of `space`.
async fn may_list(client: &Client, keys: &Keys, space: RoomKey) -> bool {
    let Some(at) = SpaceRef::of(keys, space) else {
        return false;
    };
    let editor = space_edits::editor(client, &at).await.facts(here());
    space_edit_permit(space.0, &[editor], here()).is_some()
}

/// What the steps of an upgrade are carried out with.
#[derive(Clone, Copy)]
pub(super) struct With<'a> {
    pub(super) client: &'a Client,
    pub(super) keys: &'a Keys,
    pub(super) read_only: &'a ReadOnly,
    pub(super) reaches: &'a Reaches,
}

impl With<'_> {
    /// Carries out `upgrade`, and says what came of each step. Once the
    /// upgrade itself does not go through, nothing else is done. Returns who
    /// was invited, for what follows an invitation.
    pub(super) async fn run(
        self,
        upgrade: Upgrade,
        stop: Stop,
        answers: &mpsc::UnboundedSender<(usize, UpgradeAnswer)>,
    ) -> Vec<Invited> {
        let upgrades = upgrade.agreed.is_some();
        let say = |at: usize, answer: UpgradeAnswer| {
            let good = matches!(
                answer,
                UpgradeAnswer::Replaced(_)
                    | UpgradeAnswer::Placed
                    | UpgradeAnswer::Invited(Answer::Done)
            );
            if !matches!(answer, UpgradeAnswer::Invited(_) | UpgradeAnswer::Gone) {
                log_events::ended!(
                    good, info | warn,
                    name: log_events::ACCOUNT_ROOM_UPGRADED,
                    step = if at == 0 && upgrades { "upgrade" } else { "space" },
                    outcome = answer.name()
                );
            }
            let _gone = answers.send((at, answer));
        };
        let Upgrade {
            room,
            agreed,
            new_room: asked_about,
            spaces,
            people,
        } = upgrade;
        let mut next = 0;
        let new = if let Some(agreed) = &agreed {
            next = 1;
            match self.replace(room, agreed, &stop).await {
                Ok(new) => {
                    say(0, UpgradeAnswer::Replaced(self.keys.room(&new)));
                    new
                }
                Err(answer) => {
                    say(0, answer);
                    return Vec::new();
                }
            }
        } else {
            let old = room_of(self.client, self.keys, room).ok();
            let new = old.and_then(|old| new_room(self.client, &old));
            let same = |new: &Room| Some(self.keys.room(new.room_id())) == asked_about;
            let Some(new) = new.filter(same) else {
                // The yes was to another room, or to one that is none now.
                say(0, UpgradeAnswer::Changed);
                return Vec::new();
            };
            new.room_id().to_owned()
        };
        if spaces.is_empty() && people.is_empty() {
            return Vec::new();
        }
        let mut waiting = stop.clone();
        let came = waiting
            .within(COMING_WAITS, self.client.await_room_remote_echo(&new))
            .await;
        if came.is_err() {
            let why = if stop.asked() {
                Failure::Stopped
            } else {
                Failure::UnknownRoom
            };
            for at in next..next + spaces.len() {
                say(at, UpgradeAnswer::Failed(why));
            }
            let first = next + spaces.len();
            for at in first..first + people.len() {
                say(at, UpgradeAnswer::Invited(Answer::Failed(why)));
            }
            return Vec::new();
        }
        for space in spaces {
            let answer = if stop.asked() {
                UpgradeAnswer::Failed(Failure::Stopped)
            } else {
                self.place(space, (room, &new), Tries::new(&stop, vec![next]))
                    .await
                    .unwrap_or_else(UpgradeAnswer::Failed)
            };
            say(next, answer);
            next += 1;
        }
        if people.is_empty() {
            return Vec::new();
        }
        // Somebody may have left, or been put out, since the user was asked.
        let here = self.still_here(room, &stop).await;
        let mut invited = Vec::new();
        for (at, user) in people.into_iter().enumerate() {
            match &here {
                Ok(here) if here.contains(&user) => invited.push((next + at, user)),
                Ok(_) => say(next + at, UpgradeAnswer::Gone),
                Err(why) => say(next + at, UpgradeAnswer::Invited(Answer::Failed(*why))),
            }
        }
        let (places, people): (Vec<usize>, Vec<UserKey>) = invited.into_iter().unzip();
        self.invite(&new, people, &stop.step(next), |at, answer| {
            if let Some(place) = places.get(at) {
                say(*place, UpgradeAnswer::Invited(answer));
            }
        })
        .await
    }

    /// Who is in the old room now, as the homeserver has it.
    async fn still_here(self, room: RoomKey, stop: &Stop) -> Result<HashSet<UserKey>, Failure> {
        let old = room_of(self.client, self.keys, room)?;
        let mut stop = stop.clone();
        let members = stop
            .within(COMING_WAITS, members_of(&old, RoomMemberships::JOIN))
            .await;
        let members = members.and_then(|members| members).map_err(|_unread| {
            if stop.asked() {
                Failure::Stopped
            } else {
                Failure::Unreadable
            }
        })?;
        let here = members.iter().map(|member| self.keys.user(&member.user));
        Ok(here.collect())
    }

    /// Has the homeserver make the new room, once the core has given its
    /// permit for it from what the homeserver holds now.
    async fn replace(
        self,
        room: RoomKey,
        agreed: &Agreed,
        stop: &Stop,
    ) -> Result<OwnedRoomId, UpgradeAnswer> {
        let mut tries = Tries::new(stop, vec![0]);
        let old = room_of(self.client, self.keys, room).map_err(UpgradeAnswer::Failed)?;
        loop {
            match self.once_replaced(&old, room, agreed, &mut tries).await {
                Ok(Sent::Got(new)) => return Ok(new),
                Ok(Sent::Paused) => {}
                // It may have been done. The old room says so then.
                Err(UpgradeAnswer::Failed(Failure::Unclear)) => {
                    return match self.was_done(&old, &mut tries.stop).await {
                        Ok(new) => Ok(new),
                        Err(_unknown) => Err(UpgradeAnswer::Failed(Failure::Unclear)),
                    };
                }
                Err(answer) => return Err(answer),
            }
        }
    }

    async fn once_replaced(
        self,
        old: &Room,
        room: RoomKey,
        agreed: &Agreed,
        tries: &mut Tries,
    ) -> Result<Sent<OwnedRoomId>, UpgradeAnswer> {
        let failed = UpgradeAnswer::Failed;
        let _kept = tries.stop.keep().await.map_err(failed)?;
        self.read_only
            .check_room(ROOM_CHANGE, room)
            .await
            .map_err(|why| failed(why.into()))?;
        let standing = Standing::fresh(self.client, old, &mut tries.stop)
            .await
            .map_err(failed)?;
        let mut known = known(self.client, self.keys, old, &standing).await;
        // No sync may have brought yet what somebody else just changed.
        let stop = &mut tries.stop;
        let rules = state(self.client, old, StateEventType::RoomJoinRules, "", stop)
            .await
            .map_err(failed)?
            .and_then(|rules| serde_json::from_value::<JoinRule>(Value::Object(rules)).ok());
        known.join = joins(rules.as_ref());
        known.encrypted |= state(self.client, old, StateEventType::RoomEncryption, "", stop)
            .await
            .map_err(failed)?
            .is_some();
        known.replaced |= self
            .mark(old, &mut tries.stop)
            .await
            .map_err(failed)?
            .is_some();
        let members = tries
            .stop
            .within(COMING_WAITS, members_of(old, RoomMemberships::JOIN))
            .await
            .and_then(|members| members)
            .map_err(|_unread| failed(Failure::Unreadable))?;
        with_people(self.keys, old, &standing, &mut known, &members);
        match upgrade_step(room.0, &known.facts(), &agreed.wish, Some(&agreed.question)) {
            UpgradeStep::Refuse(refusal) => Err(UpgradeAnswer::Refused(refusal)),
            UpgradeStep::Ask(_) => Err(UpgradeAnswer::Changed),
            UpgradeStep::Do(permit) => self.send(old, room, permit, tries).await,
        }
    }

    /// Sends the request the permit is for, once.
    async fn send(
        self,
        old: &Room,
        room: RoomKey,
        permit: UpgradePermit,
        tries: &mut Tries,
    ) -> Result<Sent<OwnedRoomId>, UpgradeAnswer> {
        let version = str::from_utf8(permit.version())
            .ok()
            .and_then(|version| RoomVersionId::try_from(version).ok())
            .filter(|_| permit.room() == room.0)
            .ok_or(UpgradeAnswer::Refused(Refusal::Version))?;
        let mut request = upgrade_room::v3::Request::new(old.room_id().to_owned(), version);
        request.additional_creators = permit
            .creators()
            .iter()
            .map(|creator| {
                let id = self.keys.user_id(UserKey(*creator));
                id.ok_or(UpgradeAnswer::Failed(Failure::UnknownPerson))
            })
            .collect::<Result<_, _>>()?;
        let once = RequestConfig::new().disable_retry().timeout(MAKING_WAITS);
        let sending = self.client.send(request).with_request_config(once);
        let sent = tries
            .sdk(MAKING_WAITS, async { sending.await })
            .await
            .map_err(UpgradeAnswer::Failed)?;
        let Sent::Got(answer) = sent else {
            return Ok(Sent::Paused);
        };
        let answer = answer.map(|made| made.replacement_room);
        tries
            .answered(answer.map_err(Into::into))
            .map_err(UpgradeAnswer::Failed)
    }

    /// The content of the mark that the room is replaced, as the homeserver
    /// holds it.
    async fn mark(
        self,
        old: &Room,
        stop: &mut Stop,
    ) -> Result<Option<Map<String, Value>>, Failure> {
        state(self.client, old, StateEventType::RoomTombstone, "", stop).await
    }

    /// The room that this account's request made, whose answer was lost:
    /// the old room names it, and it names the old one and this account as
    /// its creator. Somebody else can have marked the room meanwhile.
    async fn was_done(self, old: &Room, stop: &mut Stop) -> Result<OwnedRoomId, Failure> {
        for wait in MARK_AFTER {
            stop.within(wait + GRACE, tokio::time::sleep(wait)).await?;
            let Ok(Some(new)) = self.replaced_by(old, stop).await else {
                continue;
            };
            let room = stop
                .within(COMING_WAITS, self.client.await_room_remote_echo(&new))
                .await?;
            let before = room.predecessor_room().map(|before| before.room_id);
            let creator = room.create_content().map(|create| create.creator);
            let ours = before.as_deref() == Some(old.room_id())
                && creator.as_deref() == Some(old.own_user_id());
            return ours.then_some(new).ok_or(Failure::Unclear);
        }
        Err(Failure::Unclear)
    }

    /// The room that the homeserver says replaced `old`.
    async fn replaced_by(
        self,
        old: &Room,
        stop: &mut Stop,
    ) -> Result<Option<OwnedRoomId>, Failure> {
        let mark = self.mark(old, stop).await?;
        let named = mark.as_ref().and_then(|mark| mark.get("replacement_room"));
        Ok(named
            .and_then(Value::as_str)
            .and_then(|id| RoomId::parse(id).ok()))
    }

    /// Puts the new room into the old one's place in `space`: in first, and
    /// then the old one out.
    async fn place(
        self,
        space: RoomKey,
        (old, new): (RoomKey, &OwnedRoomId),
        mut tries: Tries,
    ) -> Result<UpgradeAnswer, Failure> {
        let at = SpaceRef::of(self.keys, space).ok_or(Failure::UnknownRoom)?;
        let new_key = self.keys.room(new);
        let child = SpaceRef::of(self.keys, new_key).ok_or(Failure::UnknownRoom)?;
        let gone = SpaceRef::of(self.keys, old).ok_or(Failure::UnknownRoom)?;
        let list = room_of(self.client, self.keys, space)?;
        let mut last = None;
        loop {
            let _kept = tries.stop.keep().await?;
            self.read_only.check_room(ROOM_CHANGE, space).await?;
            let held = self.lists(&list, gone.room_id(), &mut tries.stop).await?;
            let holds = self.lists(&list, new, &mut tries.stop).await?;
            let may = may_list(self.client, self.keys, space).await;
            let step = place_step(held, holds, may);
            let edit = match step {
                PlaceStep::Done => return Ok(UpgradeAnswer::Placed),
                PlaceStep::Refuse => return Ok(UpgradeAnswer::NoPlace),
                // It was done and has not come about.
                _ if last == Some(step) => return Err(Failure::Unclear),
                PlaceStep::Put => self.put(&at, space, (&child, new_key), &gone).await?,
                PlaceStep::TakeOut => {
                    let editor = space_edits::editor(self.client, &at).await.facts(here());
                    let permit = space_edit_permit(space.0, &[editor], here());
                    SpaceEdit::Remove(permit.ok_or(Failure::NotAllowed)?)
                }
            };
            let of = if step == PlaceStep::Put {
                &child
            } else {
                &gone
            };
            let edited = space_edits::edit(self.client, self.keys, &at, of, edit);
            let Sent::Got(edited) = tries.sdk(PLACE_WAITS, edited).await? else {
                continue;
            };
            let sent = match edited {
                // The room is in the list, whatever it says itself.
                Ok(()) | Err(SpaceEditError::Parent(_)) => Ok(()),
                Err(SpaceEditError::Edit(error)) => Err(*error),
                Err(SpaceEditError::HeldBack(why)) => return Err(why.into()),
                Err(SpaceEditError::NotAllowed | SpaceEditError::ParentNotAllowed) => {
                    return Err(Failure::NotAllowed);
                }
                Err(SpaceEditError::Unknown | SpaceEditError::NotAChild) => {
                    return Err(Failure::UnknownRoom);
                }
            };
            if let Sent::Got(()) = tries.answered(sent)? {
                tries.done();
                last = Some(step);
            }
        }
    }

    /// The edit that puts the new room into the space as the old one is there,
    /// which the new room says too where the old one does.
    async fn put(
        self,
        at: &SpaceRef,
        space: RoomKey,
        (child, key): (&SpaceRef, RoomKey),
        gone: &SpaceRef,
    ) -> Result<SpaceEdit, Failure> {
        let editor = space_edits::editor(self.client, at).await.facts(here());
        let in_child = space_edits::parent_editor(self.client, child).await;
        let ask = if self.names_parent(gone, at).await {
            ParentAsk::Canonical
        } else {
            ParentAsk::ChildOnly
        };
        let in_child = Some(in_child.facts(here()));
        let permit = |ask| space_add_permit(space.0, &[editor], here(), key.0, in_child, ask);
        // Without the power in the new room it is in the list all the same.
        let permit = permit(ask)
            .or_else(|_refused| permit(ParentAsk::ChildOnly))
            .map_err(|_refused| Failure::NotAllowed)?;
        Ok(SpaceEdit::AddLike(permit, gone.clone()))
    }

    /// Whether `room` says that `space` is the space it belongs to.
    async fn names_parent(self, room: &SpaceRef, space: &SpaceRef) -> bool {
        let Some(room) = self.client.get_room(room.room_id()) else {
            return false;
        };
        let held = room
            .get_state_event_static_for_key::<SpaceParentEventContent, _>(space.room_id())
            .await;
        held.ok()
            .flatten()
            .and_then(|event| event.deserialize().ok())
            .and_then(|event| event.as_sync().and_then(|e| e.as_original().cloned()))
            .is_some_and(|event| event.content.canonical && !event.content.via.is_empty())
    }

    /// Whether the homeserver has `room` in the list of `space`. An entry
    /// without a server to join by is how a room is taken out.
    async fn lists(self, space: &Room, room: &RoomId, stop: &mut Stop) -> Result<bool, Failure> {
        let kind = StateEventType::SpaceChild;
        let entry = state(self.client, space, kind, room.as_str(), stop).await?;
        let via = entry.as_ref().and_then(|entry| entry.get("via"));
        Ok(via
            .and_then(Value::as_array)
            .is_some_and(|via| !via.is_empty()))
    }

    /// Invites `people` to the new room, as any other list of people is.
    async fn invite(
        self,
        new: &RoomId,
        people: Vec<UserKey>,
        stop: &Stop,
        mut say: impl FnMut(usize, Answer),
    ) -> Vec<Invited> {
        if people.is_empty() {
            return Vec::new();
        }
        let room = self.keys.room(new);
        let batch = Batch {
            act: Act::Invite,
            pairs: people
                .into_iter()
                .map(|user| Pair {
                    room,
                    user,
                    agreed: None,
                    own: None,
                })
                .collect(),
            reason: None,
            answers: false,
            pattern: false,
            // The user was asked about these people together with the upgrade.
            // One of their own accounts is still not invited unasked (D821).
            yes: true,
            // Nothing was written there yet.
            unshared: true,
            ahead: Vec::new(),
        };
        let (told, mut come) = mpsc::unbounded_channel();
        let inviting = async {
            let told = told;
            let of = (self.client, self.keys, self.read_only, self.reaches);
            run_told(of, &batch, false, stop.clone(), &told, None).await
        };
        let telling = async {
            while let Some((at, answer)) = come.recv().await {
                say(at, answer);
            }
        };
        tokio::join!(inviting, telling).0
    }
}

#[cfg(test)]
#[path = "room_upgrade_tests.rs"]
mod tests;
