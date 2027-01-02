// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Changes of a room: what a state event did, from what was there before to
//! what is there now (D1030, D1031).
//!
//! matrix-sdk-ui tells what a membership event did; for every other state
//! event the event's own JSON holds the content and, where the homeserver
//! sent it, the content before (`unsigned.prev_content`). This module reads
//! both, puts them in the form the core compares, and hands the UI what
//! differs. Which values differ is the core's
//! (`kyubi_core::changes::difference`), and the words are the UI's.
//!
//! A message that was deleted is a change too (D1033): the row stays where
//! the message stood, and says who deleted it.
//!
//! A homeserver may leave out what was before, also for an event that did
//! replace something, so a missing content is [`Was::NotSaid`] and never "it
//! was not set".

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use kyubi_core::changes::{Leaf, difference};
use matrix_sdk::ruma::events::{AnySyncStateEvent, StateEventType};
use matrix_sdk::ruma::{OwnedUserId, UserId};
use matrix_sdk_ui::timeline::{
    EventSendState, EventTimelineItem, MemberProfileChange, MembershipChange, MsgLikeKind,
    RoomMembershipChange, TimelineItem, TimelineItemContent,
};
use serde_json::Value;

use super::encrypted_state::ENCRYPTED;
use super::room_admin::LevelName;
use super::rows::{Keys, Person};

/// What a change was before it. Text to draw only (D92).
#[derive(Clone, PartialEq, Eq)]
pub enum Was {
    /// The homeserver did not send what was before.
    NotSaid,
    /// It was not set.
    Unset,
    /// This.
    Set(Arc<str>),
}

/// One value of the room that a change sets.
#[derive(Clone, PartialEq, Eq)]
pub struct Swap {
    /// What it was.
    pub before: Was,
    /// What it is, unless the change took it away.
    pub after: Option<Arc<str>>,
}

/// What a membership event did, as the SDK reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Deed {
    /// Joined, by themselves or after an invitation.
    Joined,
    /// Left.
    Left,
    /// Was invited.
    Invited,
    /// Declined an invitation.
    Declined,
    /// Had their invitation taken back.
    Uninvited,
    /// Was removed.
    Removed,
    /// Was banned, whether or not they were in the room.
    Banned,
    /// May come back.
    Unbanned,
    /// Asked to join.
    Knocked,
    /// Took back that they asked.
    Unknocked,
    /// Was let in: invited after they asked.
    LetIn,
    /// Was turned away after they asked.
    TurnedAway,
    /// Something the SDK gives no name: the event was deleted, or it changed
    /// nothing.
    Unclear,
}

impl Deed {
    const fn of(change: Option<MembershipChange>) -> Self {
        match change {
            Some(MembershipChange::Joined | MembershipChange::InvitationAccepted) => Self::Joined,
            Some(MembershipChange::Left) => Self::Left,
            Some(MembershipChange::Invited) => Self::Invited,
            Some(MembershipChange::InvitationRejected) => Self::Declined,
            Some(MembershipChange::InvitationRevoked) => Self::Uninvited,
            Some(MembershipChange::Kicked) => Self::Removed,
            Some(MembershipChange::Banned | MembershipChange::KickedAndBanned) => Self::Banned,
            Some(MembershipChange::Unbanned) => Self::Unbanned,
            Some(MembershipChange::Knocked) => Self::Knocked,
            Some(MembershipChange::KnockRetracted) => Self::Unknocked,
            Some(MembershipChange::KnockAccepted) => Self::LetIn,
            Some(MembershipChange::KnockDenied) => Self::TurnedAway,
            Some(
                MembershipChange::None | MembershipChange::Error | MembershipChange::NotImplemented,
            )
            | None => Self::Unclear,
        }
    }
}

/// A power level that a change sets: a person's, or what an action takes.
/// `None` is no level of its own, so that the room's default holds.
#[derive(Clone, PartialEq, Eq)]
pub struct LevelSwap<T> {
    /// Whose level, or which action's.
    pub of: T,
    /// What it was. Means nothing where [`Levels::said`] is false.
    pub before: Option<i64>,
    /// What it is.
    pub after: Option<i64>,
}

/// What an `m.room.power_levels` event changed.
#[derive(Clone, PartialEq, Eq)]
pub struct Levels {
    /// Whether the homeserver sent what was before. Where it did not, the
    /// lists hold every level that is set.
    pub said: bool,
    /// The people whose level is another one: what applied to them before
    /// and what applies now, the level of everyone where they had none.
    pub people: Vec<LevelSwap<Person>>,
    /// The actions that take another level.
    pub actions: Vec<LevelSwap<LevelName>>,
    /// The level of whoever has none of their own, before and after.
    pub everyone: (i64, i64),
}

/// Who deleted a message, as far as the homeserver has said it.
#[derive(Clone, PartialEq, Eq)]
pub enum Deleter<P> {
    /// Whoever wrote it.
    Author,
    /// Somebody else: this person.
    Other(P),
    /// The homeserver's copy of the event names nobody.
    Unsaid,
    /// The homeserver's copy is not there yet.
    Awaited,
    /// Nobody yet: the account's own deletion of it failed.
    Refused,
}

impl<P> Deleter<P> {
    fn map<Q>(self, of: impl FnOnce(P) -> Q) -> Deleter<Q> {
        match self {
            Self::Author => Deleter::Author,
            Self::Other(by) => Deleter::Other(of(by)),
            Self::Unsaid => Deleter::Unsaid,
            Self::Awaited => Deleter::Awaited,
            Self::Refused => Deleter::Refused,
        }
    }
}

/// What a change did.
#[derive(Clone, PartialEq, Eq)]
pub enum What {
    /// Somebody's membership.
    Member {
        /// Whose.
        who: Person,
        /// What happened.
        deed: Deed,
        /// The reason given for it.
        reason: Option<Arc<str>>,
    },
    /// Somebody's name or picture in the room.
    Profile {
        /// Whose.
        who: Person,
        /// The name, where it is another one.
        name: Option<Swap>,
        /// Whether they have a picture now, where it is another one.
        picture: Option<bool>,
    },
    /// One value: the name, the topic, who can join, who can read earlier
    /// messages, whether guests can join, the main address.
    Value(Swap),
    /// Whether the room has a picture now.
    Picture(bool),
    /// The power levels.
    Levels(Levels),
    /// The pinned messages: how many were pinned and how many unpinned,
    /// where the homeserver sent what was before.
    Pins(Option<(usize, usize)>),
    /// The servers: how many entries of the ban list came and went, where
    /// the homeserver sent what was before.
    Servers(Option<(usize, usize)>),
    /// A room of a space, or a space of a room: whether it is one now.
    Link(bool),
    /// An invitation by email: whom it is for, or nobody where it was taken
    /// back.
    Mail(Option<Arc<str>>),
    /// The event was deleted, and what it said with it.
    Deleted,
    /// It came encrypted, and this account can't read it: mostly for want of
    /// the key (D1098).
    Locked,
    /// A message was deleted: the row is where it stood (D1033).
    Message {
        /// Who deleted it.
        by: Deleter<Person>,
        /// The reason given for it.
        reason: Option<Arc<str>>,
    },
    /// Anything else: its difference says what.
    Other,
}

/// A state event of a timeline, or a message that was deleted.
#[derive(Clone, PartialEq, Eq)]
pub struct Change {
    /// The event type, from the wire.
    pub event_type: Arc<str>,
    /// Whether matrix-sdk-ui has a case for the type; a module's renderer
    /// is asked only for one that it has none for (D55).
    pub known: bool,
    /// What it did.
    pub what: What,
}

/// The type of the events that say who is in a room, and how they are
/// called there.
pub const MEMBER: &str = "m.room.member";

/// The type of the events that delete others, which a deleted message has
/// here in place of its own.
pub const DELETION: &str = "m.room.redaction";

/// The event types that hold what somebody wrote. A deleted event of
/// another type, such as a vote or a call's, was no message.
const MESSAGES: [&str; 5] = [
    "m.room.message",
    "m.room.encrypted",
    "m.sticker",
    "m.poll.start",
    "org.matrix.msc3381.poll.start",
];

impl Change {
    /// Whether it is a membership event, which `show_membership_events`
    /// governs.
    pub fn is_member(&self) -> bool {
        &*self.event_type == MEMBER
    }

    /// Whether it is a deleted message, which `show_deleted_messages`
    /// governs.
    pub fn is_deleted_message(&self) -> bool {
        matches!(self.what, What::Message { .. })
    }

    fn member(what: What) -> Self {
        Self {
            event_type: Arc::from(MEMBER),
            known: true,
            what,
        }
    }

    /// What the state event `event` did, or who deleted the message it was;
    /// `None` for any other event.
    pub(super) fn of(keys: &Keys, event: &EventTimelineItem) -> Option<Self> {
        use matrix_sdk_ui::timeline::AnyOtherStateEventContentChange as Any;
        match event.content() {
            TimelineItemContent::MembershipChange(change) => {
                Some(Self::member(membership(keys, change)))
            }
            TimelineItemContent::ProfileChange(change) => {
                Some(Self::member(profile(keys, event, change)))
            }
            TimelineItemContent::OtherState(state)
                if state.content().event_type() == StateEventType::RoomEncrypted =>
            {
                Some(Self::closed(state.state_key(), event))
            }
            TimelineItemContent::OtherState(state) => Some(Self {
                event_type: Arc::from(state.content().event_type().to_string()),
                known: !matches!(state.content(), Any::_Custom { .. }),
                what: said(keys, &state.content().event_type().to_string(), event),
            }),
            TimelineItemContent::FailedToParseState { event_type, .. } => Some(Self {
                event_type: Arc::from(event_type.to_string()),
                known: true,
                what: What::Other,
            }),
            TimelineItemContent::MsgLike(msg) if matches!(msg.kind, MsgLikeKind::Redacted) => {
                let by = deleter(event)?.map(|by| Person::new(keys, &by, None, None));
                Some(Self {
                    event_type: Arc::from(DELETION),
                    known: true,
                    what: What::Message {
                        by,
                        reason: event
                            .redaction_reason()
                            .map(str::trim)
                            .filter(|reason| !reason.is_empty())
                            .map(Arc::from),
                    },
                })
            }
            _ => None,
        }
    }

    /// What a change of the room did that is still encrypted: its packed state
    /// key names the type.
    fn closed(packed: &str, event: &EventTimelineItem) -> Self {
        let there = |contents: &Contents| !contents.deleted && is_ciphertext(&contents.after);
        let (event_type, _) = packed.split_once(':').unwrap_or((ENCRYPTED, ""));
        Self {
            event_type: Arc::from(event_type),
            // No module's renderer can read it.
            known: true,
            what: if Contents::of(event).as_ref().is_some_and(there) {
                What::Locked
            } else {
                What::Deleted
            },
        }
    }

    /// What the state event `event` did, which came encrypted, by its `json`.
    pub(super) fn inside(keys: &Keys, event: &Value, json: &str) -> Option<Self> {
        let event_type = event.get("type")?.as_str()?;
        let readable = serde_json::from_str::<AnySyncStateEvent>(json).is_ok();
        Some(Self {
            event_type: Arc::from(event_type),
            known: !readable
                || !matches!(StateEventType::from(event_type), StateEventType::_Custom(_)),
            what: Contents::read(json)
                .filter(|_| readable)
                .map_or(What::Other, |contents| read(keys, event_type, &contents)),
        })
    }

    /// Puts the people that `known` names in place of those that only their
    /// user ID stands for.
    pub(super) fn name(&mut self, known: impl Fn(&str) -> Option<Person>) {
        let name = |person: &mut Person| {
            if person.id.is_none()
                && let Some(named) = known(&person.name)
            {
                *person = named;
            }
        };
        match &mut self.what {
            What::Member { who, .. } | What::Profile { who, .. } => name(who),
            What::Levels(levels) => levels.people.iter_mut().for_each(|p| name(&mut p.of)),
            What::Message {
                by: Deleter::Other(by),
                ..
            } => name(by),
            _ => {}
        }
    }
}

/// Who deleted `event`, which the SDK shows as deleted; `None` for one that
/// was no message. The SDK lets go of the JSON of a message it sees deleted
/// until the homeserver's copy comes; it had shown it as a message.
fn deleter(event: &EventTimelineItem) -> Option<Deleter<OwnedUserId>> {
    if let Some(copy) = event.original_json() {
        return signed(copy.json().get(), event.sender());
    }
    Some(match event.redaction_send_state() {
        Some(EventSendState::SendingFailed { .. }) => Deleter::Refused,
        Some(_) if event.is_own() => Deleter::Author,
        _ => Deleter::Awaited,
    })
}

/// What `json`, the homeserver's copy of a deleted event that `sender` sent,
/// says of who deleted it.
fn signed(json: &str, sender: &UserId) -> Option<Deleter<OwnedUserId>> {
    let event: Value = serde_json::from_str(json).ok()?;
    let event_type = event.get("type")?.as_str()?;
    MESSAGES.contains(&event_type).then(|| {
        event
            .pointer("/unsigned/redacted_because/sender")
            .and_then(Value::as_str)
            .and_then(|by| UserId::parse(by).ok())
            .map_or(Deleter::Unsaid, |by| {
                if by == sender {
                    Deleter::Author
                } else {
                    Deleter::Other(by)
                }
            })
    })
}

/// The people a state event names beside its sender whose names the event
/// does not hold, and who deleted a message: the account's store has them.
pub(super) fn unnamed(item: &TimelineItem) -> Vec<OwnedUserId> {
    let Some(event) = item.as_event() else {
        return Vec::new();
    };
    match event.content() {
        TimelineItemContent::MembershipChange(change) if change.display_name().is_none() => {
            vec![change.user_id().to_owned()]
        }
        TimelineItemContent::OtherState(state)
            if state.content().event_type().to_string() == "m.room.power_levels" =>
        {
            let Some(contents) = Contents::of(event) else {
                return Vec::new();
            };
            levels(&contents)
                .people
                .into_iter()
                .filter_map(|p| UserId::parse(p.of).ok())
                .collect()
        }
        TimelineItemContent::MsgLike(msg) if matches!(msg.kind, MsgLikeKind::Redacted) => {
            match deleter(event) {
                Some(Deleter::Other(by)) => vec![by],
                _ => Vec::new(),
            }
        }
        _ => Vec::new(),
    }
}

fn membership(keys: &Keys, change: &RoomMembershipChange) -> What {
    use matrix_sdk::ruma::events::StateEventContentChange as Content;
    use matrix_sdk::ruma::events::room::member::RoomMemberEventContent;
    let name = change.display_name();
    let avatar = change.avatar_url();
    let reason = match change.content() {
        Content::Original {
            content: RoomMemberEventContent { reason, .. },
            ..
        } => reason.as_deref().map(str::trim).filter(|r| !r.is_empty()),
        Content::Redacted(_) => None,
    };
    What::Member {
        who: Person::new(keys, change.user_id(), name, avatar.as_deref()),
        deed: Deed::of(change.change()),
        reason: reason.map(Arc::from),
    }
}

fn profile(keys: &Keys, event: &EventTimelineItem, change: &MemberProfileChange) -> What {
    let name = change.displayname_change();
    let picture = change.avatar_url_change();
    let contents = Contents::of(event);
    let now = |key: &str| contents.as_ref().and_then(|c| text(&c.after, key));
    let avatar = now("avatar_url");
    let who = Person::new(
        keys,
        change.user_id(),
        now("displayname").map(|name| name.to_string()),
        avatar.as_deref().map(Into::into),
    );
    What::Profile {
        who,
        name: name.map(|name| Swap {
            before: name
                .old
                .as_deref()
                .map_or(Was::Unset, |n| Was::Set(n.into())),
            after: name.new.as_deref().map(Into::into),
        }),
        picture: picture.map(|picture| picture.new.is_some()),
    }
}

/// The contents of a state event's JSON.
struct Contents {
    after: Value,
    /// `None` where the homeserver did not send it.
    before: Option<Value>,
    /// Whether the event was deleted since.
    deleted: bool,
}

impl Contents {
    fn of(event: &EventTimelineItem) -> Option<Self> {
        Self::read(event.original_json()?.json().get())
    }

    fn read(json: &str) -> Option<Self> {
        let mut event: Value = serde_json::from_str(json).ok()?;
        let after = event.get_mut("content")?.take();
        let before = event
            .get_mut("unsigned")
            .and_then(|unsigned| unsigned.get_mut("prev_content"))
            .map(Value::take)
            // Of an encrypted change it is encrypted too, and says nothing
            // until it is opened.
            .filter(|before| before.is_object() && !is_ciphertext(before));
        let deleted = event.pointer("/unsigned/redacted_because").is_some();
        Some(Self {
            after,
            before,
            deleted,
        })
    }

    /// The value `key` names, before and after.
    fn swap(&self, key: &str) -> Swap {
        Swap {
            before: match &self.before {
                None => Was::NotSaid,
                Some(before) => text(before, key).map_or(Was::Unset, Was::Set),
            },
            after: text(&self.after, key),
        }
    }

    /// How many entries of the list `key` names came and went.
    fn came_and_went(&self, key: &str) -> Option<(usize, usize)> {
        let entries = |content: &Value| -> HashSet<String> {
            let list = content.get(key).and_then(Value::as_array);
            let texts = list.into_iter().flatten().filter_map(Value::as_str);
            texts.map(str::to_owned).collect()
        };
        let (before, after) = (entries(self.before.as_ref()?), entries(&self.after));
        Some((
            after.difference(&before).count(),
            before.difference(&after).count(),
        ))
    }
}

/// Whether `content` is that of an encrypted event.
pub(super) fn is_ciphertext(content: &Value) -> bool {
    content.get("algorithm").is_some() && content.get("ciphertext").is_some()
}

/// The text at `key`; an empty one says nothing.
fn text(content: &Value, key: &str) -> Option<Arc<str>> {
    let text = content.get(key)?.as_str()?;
    (!text.is_empty()).then(|| Arc::from(text))
}

/// What a state event other than a membership did, by its JSON.
fn said(keys: &Keys, event_type: &str, event: &EventTimelineItem) -> What {
    // The SDK lets go of the JSON of an event it saw deleted, and one that
    // comes deleted says so.
    let Some(contents) = Contents::of(event).filter(|contents| !contents.deleted) else {
        return What::Deleted;
    };
    read(keys, event_type, &contents)
}

fn read(keys: &Keys, event_type: &str, contents: &Contents) -> What {
    match event_type {
        "m.room.name" => What::Value(contents.swap("name")),
        "m.room.topic" => What::Value(contents.swap("topic")),
        "m.room.join_rules" => What::Value(contents.swap("join_rule")),
        "m.room.history_visibility" => What::Value(contents.swap("history_visibility")),
        "m.room.guest_access" => What::Value(contents.swap("guest_access")),
        "m.room.canonical_alias" => What::Value(contents.swap("alias")),
        "m.room.avatar" => What::Picture(text(&contents.after, "url").is_some()),
        "m.room.pinned_events" => What::Pins(contents.came_and_went("pinned")),
        "m.room.server_acl" => What::Servers(contents.came_and_went("deny")),
        // A link without a server to join through is none (spec, m.space.child).
        "m.space.child" | "m.space.parent" => What::Link(
            contents
                .after
                .get("via")
                .and_then(Value::as_array)
                .is_some_and(|via| !via.is_empty()),
        ),
        "m.room.third_party_invite" => What::Mail(text(&contents.after, "display_name")),
        "m.room.power_levels" => {
            let found = levels(contents);
            What::Levels(Levels {
                said: found.said,
                people: found
                    .people
                    .into_iter()
                    .filter_map(|p| {
                        let user = UserId::parse(p.of).ok()?;
                        Some(LevelSwap {
                            of: Person::new(keys, &user, None, None),
                            before: p.before,
                            after: p.after,
                        })
                    })
                    .collect(),
                actions: found.actions,
                everyone: found.everyone,
            })
        }
        _ => What::Other,
    }
}

/// A power level, which old rooms may hold as a text.
fn level(value: &Value) -> Option<i64> {
    value
        .as_i64()
        .or_else(|| value.as_str().and_then(|text| text.trim().parse().ok()))
}

/// [`Levels`], with user IDs for the people.
struct LevelsFound {
    said: bool,
    people: Vec<LevelSwap<String>>,
    actions: Vec<LevelSwap<LevelName>>,
    everyone: (i64, i64),
}

fn levels(contents: &Contents) -> LevelsFound {
    let everyone = |content: &Value| content.get("users_default").and_then(level).unwrap_or(0);
    let users = |content: &Value| -> BTreeMap<String, i64> {
        let users = content.get("users").and_then(Value::as_object);
        users
            .into_iter()
            .flatten()
            .filter_map(|(user, value)| Some((user.clone(), level(value)?)))
            .collect()
    };
    let (after_all, before_all) = (
        everyone(&contents.after),
        contents.before.as_ref().map(everyone),
    );
    let after = users(&contents.after);
    let before = contents.before.as_ref().map(users);
    // Everybody with a level of their own, before or after, by the level
    // that applied and the one that applies.
    let named: BTreeSet<&String> = after
        .keys()
        .chain(before.iter().flat_map(|b| b.keys()))
        .collect();
    let applies = |users: &BTreeMap<String, i64>, all: i64| -> BTreeMap<String, i64> {
        let of = |user: &&String| ((*user).clone(), users.get(*user).copied().unwrap_or(all));
        named.iter().map(of).collect()
    };
    let people = differ(
        before.as_ref().map(|b| applies(b, before_all.unwrap_or(0))),
        applies(&after, after_all),
    );
    let actions = differ(
        contents.before.as_ref().map(actions),
        actions(&contents.after),
    );
    LevelsFound {
        said: contents.before.is_some(),
        people,
        actions: actions
            .into_iter()
            .map(|swap| LevelSwap {
                of: LEVEL_NAMES
                    .iter()
                    .find(|(key, _)| *key == swap.of)
                    .map_or_else(
                        || LevelName::Event(swap.of.trim_start_matches("events ").to_owned()),
                        |(_, name)| name.clone(),
                    ),
                before: swap.before,
                after: swap.after,
            })
            .collect(),
        everyone: (before_all.unwrap_or(after_all), after_all),
    }
}

/// The levels every room has, by where they stand in the content.
const LEVEL_NAMES: [(&str, LevelName); 8] = [
    ("users_default", LevelName::UsersDefault),
    ("events_default", LevelName::EventsDefault),
    ("state_default", LevelName::StateDefault),
    ("invite", LevelName::Invite),
    ("kick", LevelName::Kick),
    ("ban", LevelName::Ban),
    ("redact", LevelName::Redact),
    ("notifications room", LevelName::NotifyRoom),
];

/// What each action takes: the fixed ones with their defaults (spec,
/// `m.room.power_levels`), and the event types with a level of their own.
fn actions(content: &Value) -> BTreeMap<String, i64> {
    let default = |key: &str| match key {
        "users_default" | "events_default" | "invite" => 0,
        _ => 50,
    };
    let at = |key: &str| match key.split_once(' ') {
        Some((group, key)) => content.get(group).and_then(|group| group.get(key)),
        None => content.get(key),
    };
    let fixed = LEVEL_NAMES.iter().map(|(key, _)| {
        (
            (*key).to_owned(),
            at(key).and_then(level).unwrap_or(default(key)),
        )
    });
    let events = content.get("events").and_then(Value::as_object);
    let events = events
        .into_iter()
        .flatten()
        .filter_map(|(kind, value)| Some((format!("events {kind}"), level(value)?)));
    fixed.chain(events).collect()
}

/// The entries of two maps that differ, in the order of their names: all of
/// `after` where nothing is known of what was before.
fn differ(
    before: Option<BTreeMap<String, i64>>,
    after: BTreeMap<String, i64>,
) -> Vec<LevelSwap<String>> {
    let flat = |levels: BTreeMap<String, i64>| -> Vec<Flat> {
        let scalar = |(of, level): (String, i64)| Flat {
            path: vec![Arc::from(of)],
            item: false,
            value: level.to_string(),
        };
        levels.into_iter().map(scalar).collect()
    };
    let number = |text: Option<Arc<str>>| text.and_then(|text| text.parse().ok());
    lines(before.map(flat).as_deref(), &flat(after))
        .into_iter()
        .filter_map(|line| {
            Some(LevelSwap {
                of: line.path.first()?.to_string(),
                before: number(line.before),
                after: number(line.after),
            })
        })
        .collect()
}

/// One value of a content, flattened.
struct Flat {
    /// The keys to it.
    path: Vec<Arc<str>>,
    /// Whether it is an entry of the list there.
    item: bool,
    /// Its JSON.
    value: String,
}

/// One value that a change set, added or took away. Text to draw only
/// (D92).
#[derive(Clone, PartialEq, Eq)]
pub struct Line {
    /// The keys to it in the content.
    pub path: Vec<Arc<str>>,
    /// Its JSON before; `None` for one that was not there.
    pub before: Option<Arc<str>>,
    /// Its JSON now; `None` for one that is gone.
    pub after: Option<Arc<str>>,
}

/// What differs between a state event's content and the one before it.
#[derive(Clone, PartialEq, Eq)]
pub struct Difference {
    /// Whether the homeserver sent the content before. Where it did not,
    /// `lines` holds every value there is now.
    pub said: bool,
    /// The values, by where they stand.
    pub lines: Vec<Line>,
}

impl Difference {
    /// Of a state event, by its JSON as [`super::rows::RowSource`] holds it.
    pub fn read(json: &str) -> Option<Self> {
        let contents = Contents::read(json)?;
        Some(Self {
            said: contents.before.is_some(),
            lines: lines(
                contents.before.as_ref().map(flattened).as_deref(),
                &flattened(&contents.after),
            ),
        })
    }
}

/// The values of `content`, each with the keys to it. An empty object or
/// list inside it is a value of its own, so that one that comes or goes is
/// seen; the content itself is none.
fn flattened(content: &Value) -> Vec<Flat> {
    fn walk(path: &mut Vec<Arc<str>>, value: &Value, out: &mut Vec<Flat>) {
        match value {
            Value::Object(fields) if !fields.is_empty() => {
                // By name, whatever order whoever sent it wrote them in.
                let fields: BTreeMap<&String, &Value> = fields.iter().collect();
                for (key, value) in fields {
                    path.push(Arc::from(key.as_str()));
                    walk(path, value, out);
                    path.pop();
                }
            }
            Value::Array(entries) if !entries.is_empty() => {
                out.extend(entries.iter().map(|entry| Flat {
                    path: path.clone(),
                    item: true,
                    value: canonical(entry),
                }));
            }
            value => out.push(Flat {
                path: path.clone(),
                item: false,
                value: canonical(value),
            }),
        }
    }
    let mut out = Vec::new();
    if content.as_object().is_none_or(|fields| !fields.is_empty()) {
        walk(&mut Vec::new(), content, &mut out);
    }
    out
}

/// The JSON of `value` with the keys of its objects in order, so that equal
/// values are equal texts.
fn canonical(value: &Value) -> String {
    fn sorted(value: &Value) -> Value {
        match value {
            Value::Object(fields) => {
                let fields: BTreeMap<&String, &Value> = fields.iter().collect();
                fields
                    .into_iter()
                    .map(|(key, value)| (key.clone(), sorted(value)))
                    .collect()
            }
            Value::Array(entries) => entries.iter().map(sorted).collect(),
            value => value.clone(),
        }
    }
    sorted(value).to_string()
}

/// What differs between two flattened contents, as the core says (CG-11 to
/// CG-13): every value of `after` where `before` is not known.
fn lines(before: Option<&[Flat]>, after: &[Flat]) -> Vec<Line> {
    let line = |before: Option<&Flat>, after: Option<&Flat>| {
        let path = after.or(before).map(|flat| flat.path.clone());
        let value = |flat: &Flat| Arc::from(flat.value.as_str());
        Line {
            path: path.unwrap_or_default(),
            before: before.map(value),
            after: after.map(value),
        }
    };
    let Some(before) = before else {
        return after.iter().map(|flat| line(None, Some(flat))).collect();
    };
    // The numbers the core compares: a path's by its place in the order of
    // paths, a value's by when it is first met.
    let paths: BTreeSet<&[Arc<str>]> = before.iter().chain(after).map(|f| &*f.path).collect();
    let paths: HashMap<&[Arc<str>], u64> = paths.into_iter().zip(0..).collect();
    let mut values: HashMap<&str, u64> = HashMap::new();
    for flat in before.iter().chain(after) {
        let next = u64::try_from(values.len()).unwrap_or(u64::MAX);
        values.entry(&flat.value).or_insert(next);
    }
    let sorted = |flats: &[Flat]| -> (Vec<Leaf>, Vec<usize>) {
        let mut leaves: Vec<(Leaf, usize)> = flats
            .iter()
            .enumerate()
            .filter_map(|(at, flat)| {
                let leaf = Leaf {
                    path: *paths.get(&*flat.path)?,
                    item: flat.item,
                    value: *values.get(&*flat.value)?,
                };
                Some((leaf, at))
            })
            .collect();
        leaves.sort_by_key(|(leaf, _)| (leaf.path, leaf.item, leaf.value));
        leaves.into_iter().unzip()
    };
    let (old, old_at) = sorted(before);
    let (new, new_at) = sorted(after);
    // In order as sorted, so the core always answers.
    difference(&old, &new)
        .unwrap_or_default()
        .into_iter()
        .map(|differs| {
            line(
                differs.before.and_then(|at| before.get(*old_at.get(at)?)),
                differs.after.and_then(|at| after.get(*new_at.get(at)?)),
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// What a state event of `event_type` with this content did, where
    /// `before` was there; nobody says what was for `null`.
    fn done(event_type: &str, before: &Value, after: &Value) -> What {
        let contents = Contents::read(&event(before, after)).expect("a state event");
        read(&Keys::default(), event_type, &contents)
    }

    fn event(before: &Value, after: &Value) -> String {
        json!({"content": after, "unsigned": {"prev_content": before}}).to_string()
    }

    /// Each line of the difference as `path: old -> new`, with `-` for a side
    /// that has nothing.
    fn differs(before: &Value, after: &Value) -> Vec<String> {
        let difference = Difference::read(&event(before, after)).expect("a state event");
        assert_eq!(difference.said, !before.is_null());
        let side =
            |value: Option<Arc<str>>| value.map_or_else(|| "-".to_owned(), |v| v.to_string());
        difference
            .lines
            .into_iter()
            .map(|line| {
                let path: Vec<&str> = line.path.iter().map(|key| &**key).collect();
                let path = path.join(".");
                format!("{path}: {} -> {}", side(line.before), side(line.after))
            })
            .collect()
    }

    #[test]
    fn a_value_says_what_it_was_or_that_nobody_said() {
        let name = |before, after| match done("m.room.name", &before, &after) {
            What::Value(swap) => (
                match swap.before {
                    Was::NotSaid => "not said".to_owned(),
                    Was::Unset => "unset".to_owned(),
                    Was::Set(text) => text.to_string(),
                },
                swap.after.map(|text| text.to_string()),
            ),
            _ => panic!("a value"),
        };
        let one = |before: &str, after: Option<&str>| (before.to_owned(), after.map(str::to_owned));
        let named = |name: &str| json!({"name": name});
        assert_eq!(name(named("Tea"), named("Cup")), one("Tea", Some("Cup")));
        assert_eq!(name(json!({}), named("Cup")), one("unset", Some("Cup")));
        assert_eq!(name(named(""), named("Cup")), one("unset", Some("Cup")));
        assert_eq!(name(named("Tea"), json!({})), one("Tea", None));
        assert_eq!(
            name(Value::Null, named("Cup")),
            one("not said", Some("Cup"))
        );
    }

    #[test]
    fn lists_are_counted_only_against_what_was_said() {
        let pinned = |list: &[&str]| json!({"pinned": list});
        let pins = |before: &Value, after: &Value| match done("m.room.pinned_events", before, after)
        {
            What::Pins(pins) => pins,
            _ => panic!("pins"),
        };
        let after = pinned(&["$b", "$c", "$d"]);
        assert_eq!(pins(&pinned(&["$a", "$b"]), &after), Some((2, 1)));
        assert_eq!(pins(&json!({}), &after), Some((3, 0)));
        assert_eq!(pins(&Value::Null, &after), None);
    }

    #[test]
    fn a_link_without_a_server_is_none() {
        for (after, linked) in [
            (json!({"via": ["example.org"]}), true),
            (json!({"via": []}), false),
            (json!({}), false),
        ] {
            let what = done("m.space.child", &Value::Null, &after);
            assert!(what == What::Link(linked), "{after}");
        }
    }

    /// The people and the actions whose level is another one, with the
    /// defaults that hold where nothing is set, and texts read as numbers.
    #[test]
    fn levels_are_told_by_what_applies() {
        let found = |before: &Value, after: &Value| {
            let contents = Contents::read(&event(before, after)).expect("a state event");
            let found = levels(&contents);
            let people: Vec<_> = found
                .people
                .into_iter()
                .map(|p| (p.of, p.before, p.after))
                .collect();
            let actions: Vec<_> = found
                .actions
                .into_iter()
                .map(|a| (a.of, a.before, a.after))
                .collect();
            (found.said, people, actions)
        };
        let (ann, ben) = ("@ann:example.org", "@ben:example.org");
        let before = json!({"users": {ann: 100, ben: "50"}, "events": {"m.room.topic": 50}});
        let after = json!({
            "users": {ann: 100}, "invite": 50, "kick": 50, "events": {"m.room.topic": 0},
        });
        assert_eq!(
            found(&before, &after),
            (
                true,
                vec![(ben.to_owned(), Some(50), Some(0))],
                vec![
                    (
                        LevelName::Event("m.room.topic".to_owned()),
                        Some(50),
                        Some(0)
                    ),
                    (LevelName::Invite, Some(0), Some(50)),
                ]
            )
        );
        // Written out or not, the default is the same level.
        assert_eq!(
            found(&json!({}), &json!({"ban": 50, "users_default": 0})),
            (true, vec![], vec![])
        );
        let (said, people, _) = found(&Value::Null, &before);
        assert!(!said);
        assert_eq!(
            people,
            [
                (ann.to_owned(), None, Some(100)),
                (ben.to_owned(), None, Some(50))
            ]
        );
    }

    #[test]
    fn a_difference_goes_into_objects_and_through_lists() {
        assert_eq!(
            differs(
                &json!({"a": {"b": 1, "c": true}, "l": ["x", "y", "y"], "same": "s", "o": {}}),
                &json!({"a": {"b": 2}, "l": ["y", "z"], "same": "s", "n": null}),
            ),
            [
                "a.b: 1 -> 2",
                "a.c: true -> -",
                "l: \"x\" -> -",
                "l: \"y\" -> -",
                "l: - -> \"z\"",
                "n: - -> null",
                "o: {} -> -",
            ]
        );
        // The order of keys, and of a list, is no difference.
        let one = json!([{"a": 1, "b": 2}, 3]);
        let other: Value = serde_json::from_str(r#"[3, {"b": 2, "a": 1}]"#).expect("JSON");
        let none = Vec::<String>::new();
        assert_eq!(differs(&json!({"l": one}), &json!({"l": other})), none);
        assert_eq!(differs(&json!({}), &json!({})), none);
        // Nobody said what was there: everything there is now.
        assert_eq!(
            differs(&Value::Null, &json!({"b": 1, "a": "x"})),
            ["a: - -> \"x\"", "b: - -> 1"]
        );
    }

    #[test]
    fn what_is_no_event_has_no_difference() {
        assert!(Difference::read("{").is_none());
        assert!(Difference::read("{}").is_none());
        // What was there before is an object or it is not said.
        let odd = r#"{"content": {"a": 1}, "unsigned": {"prev_content": 5}}"#;
        assert!(Difference::read(odd).is_some_and(|d| !d.said && d.lines.len() == 1));
    }
}
