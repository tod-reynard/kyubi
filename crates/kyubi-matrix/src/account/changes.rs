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
//! What an event names elsewhere, such as the space a room was put in, is
//! handed on by its ID, with the link that leads there (D1406). Nothing is
//! asked for it: what it is called is the UI's to know from the account's
//! rooms.
//!
//! A homeserver may leave out what was before, also for an event that did
//! replace something, so a missing content is [`Was::NotSaid`] and never "it
//! was not set".

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use kyubi_core::changes::{Leaf, difference};
use kyubi_core::event_lines::{LinkDeed, SpaceLink, link_deed};
use kyubi_core::ids as core_ids;
use kyubi_core::ids::MatrixUri;
use matrix_sdk::ruma::events::room::member::MembershipChange as Step;
use matrix_sdk::ruma::events::{AnySyncStateEvent, StateEventType};
use matrix_sdk::ruma::{OwnedUserId, RoomId, UserId};
use matrix_sdk_ui::timeline::{
    EventSendState, EventTimelineItem, MemberProfileChange, MembershipChange, MsgLikeKind,
    RoomMembershipChange, TimelineItem, TimelineItemContent,
};
use serde_json::Value;

use super::avatars::seed;
use super::encrypted_state::{self, ENCRYPTED};
use super::room_admin::LevelName;
use super::rows::{Keys, Person, RoomKey};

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

impl Deed {
    /// What the step from one membership to another did, as ruma tells it. To
    /// invite somebody who is invited is an invitation.
    pub(super) fn told(step: &Step<'_>, again: bool) -> Self {
        match step {
            Step::Joined | Step::InvitationAccepted => Self::Joined,
            Step::Left => Self::Left,
            Step::Banned | Step::KickedAndBanned => Self::Banned,
            Step::Unbanned => Self::Unbanned,
            Step::Kicked => Self::Removed,
            Step::Invited => Self::Invited,
            Step::None if again => Self::Invited,
            Step::InvitationRejected => Self::Declined,
            Step::InvitationRevoked => Self::Uninvited,
            Step::Knocked => Self::Knocked,
            Step::KnockAccepted => Self::LetIn,
            Step::KnockRetracted => Self::Unknocked,
            Step::KnockDenied => Self::TurnedAway,
            _ => Self::Unclear,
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

/// What came into a list, and what went out of it.
pub type CameWent<T> = (Vec<T>, Vec<T>);

/// A room or a space that a change names. Its ID and its link are to draw and
/// to follow only (D92).
#[derive(Clone, PartialEq, Eq)]
pub struct RoomNamed {
    /// Its key for the account.
    pub room: RoomKey,
    /// Its ID.
    pub id: Arc<str>,
    /// The link to it, through the servers the event names.
    pub href: Arc<str>,
    /// The seed of its colour.
    pub seed: u64,
}

/// A message that was pinned or unpinned. Its ID and its link are to draw and
/// to follow only (D92).
#[derive(Clone, PartialEq, Eq)]
pub struct PinNamed {
    /// Its event ID.
    pub id: Arc<str>,
    /// The link to it, unless it has no valid ID.
    pub href: Option<Arc<str>>,
}

/// What became of something a room holds one or several of: an entry of a ban
/// list, a widget, somebody's part in a call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Entry {
    /// It is there, and was not, or nobody said whether it was.
    Added,
    /// It was there and still is.
    Changed,
    /// It is there no more.
    Removed,
}

/// What an entry of a ban list is about.
#[derive(Clone, PartialEq, Eq)]
pub enum Listed {
    /// This person.
    Person(Person),
    /// What matches this: a server, a room, or a pattern of any kind.
    Pattern(Arc<str>),
    /// It doesn't say.
    Unsaid,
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
    /// One value: the name, the topic, who can read earlier messages, whether
    /// guests can join.
    Value(Swap),
    /// Who can join.
    Access {
        /// The rule.
        rule: Swap,
        /// The rooms whose members can join, where the rule lets any.
        rooms: Vec<RoomNamed>,
        /// Those of them that are new, and those that are none any more, where
        /// the homeserver sent what was before.
        differ: Option<CameWent<RoomNamed>>,
    },
    /// The addresses.
    Addresses {
        /// The main one.
        main: Swap,
        /// The others that came and went, where the homeserver sent what was
        /// before.
        others: Option<CameWent<Arc<str>>>,
    },
    /// Whether the room has a picture now.
    Picture(bool),
    /// The power levels.
    Levels(Levels),
    /// The pinned messages: those that were pinned and those unpinned, where
    /// the homeserver sent what was before.
    Pins(Option<CameWent<PinNamed>>),
    /// The servers: which entries of the ban list came and went, where the
    /// homeserver sent what was before.
    Servers(Option<CameWent<Arc<str>>>),
    /// A room of a space, or a space of a room.
    Link {
        /// Which one; `None` where the event names no valid room.
        room: Option<RoomNamed>,
        /// What became of it.
        deed: LinkDeed,
    },
    /// The room was made.
    Created {
        /// The room that it goes on from.
        from: Option<RoomNamed>,
        /// Whether it is a space.
        space: bool,
    },
    /// The room was replaced: by this one.
    Replaced(Option<RoomNamed>),
    /// Encryption: whether it is known to have been on before.
    Encryption {
        /// So.
        already: bool,
    },
    /// An entry of a ban list.
    Rule {
        /// What it is about.
        about: Listed,
        /// What became of it.
        entry: Entry,
        /// The reason given for it.
        reason: Option<Arc<str>>,
    },
    /// Something with a title of its own: a widget, a bridge, a pack of
    /// pictures.
    Titled {
        /// What it is called, or was, where it is gone.
        title: Option<Arc<str>>,
        /// What became of it.
        entry: Entry,
    },
    /// The sender's part in a call.
    Call(Entry),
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
    /// Whether it came encrypted, or is of a type that is encrypted in this
    /// room, whose state is (D1409). Its line has the mark of the row's
    /// shield then, and no other does: that an event is not encrypted says
    /// nothing where none of its kind is.
    pub guarded: bool,
}

/// Whether a state of type `event_type` is encrypted in `room`.
fn guarded(keys: &Keys, room: RoomKey, event_type: &str) -> bool {
    keys.room_id(room)
        .is_some_and(|room| encrypted_state::sealed_in(keys, &room, event_type))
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
            // A homeserver has to read who is in a room (D1092).
            guarded: false,
        }
    }

    /// What the state event `event` of `room` did, or who deleted the message
    /// it was; `None` for any other event.
    pub(super) fn of(keys: &Keys, room: RoomKey, event: &EventTimelineItem) -> Option<Self> {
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
                guarded: guarded(keys, room, &state.content().event_type().to_string()),
                event_type: Arc::from(state.content().event_type().to_string()),
                known: !matches!(state.content(), Any::_Custom { .. }),
                what: said(
                    (keys, room),
                    &state.content().event_type().to_string(),
                    event,
                ),
            }),
            TimelineItemContent::FailedToParseState { event_type, .. } => Some(Self {
                guarded: guarded(keys, room, &event_type.to_string()),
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
                    guarded: false,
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
            guarded: true,
        }
    }

    /// What the state event `event` of `room` did, which came encrypted, by
    /// its `json`.
    pub(super) fn inside(keys: &Keys, room: RoomKey, event: &Value, json: &str) -> Option<Self> {
        let event_type = event.get("type")?.as_str()?;
        let readable = serde_json::from_str::<AnySyncStateEvent>(json).is_ok();
        Some(Self {
            event_type: Arc::from(event_type),
            known: !readable
                || !matches!(StateEventType::from(event_type), StateEventType::_Custom(_)),
            what: Contents::read(json)
                .filter(|_| readable)
                .map_or(What::Other, |contents| {
                    read((keys, room), event_type, &contents)
                }),
            guarded: true,
        })
    }

    /// What the state event with this `json` did in `room`, other than one that
    /// sets a membership; `None` for what is no state event.
    pub(super) fn read(keys: &Keys, room: RoomKey, json: &str) -> Option<Self> {
        let event: Value = serde_json::from_str(json).ok()?;
        event.get("state_key")?.as_str()?;
        let event_type = event.get("type")?.as_str()?;
        let contents = Contents::read(json)?;
        Some(Self {
            event_type: Arc::from(event_type),
            known: !matches!(StateEventType::from(event_type), StateEventType::_Custom(_)),
            guarded: guarded(keys, room, event_type),
            what: if contents.deleted {
                What::Deleted
            } else {
                read((keys, room), event_type, &contents)
            },
        })
    }

    /// What was done to `who`.
    pub(super) fn of_person(who: Person, deed: Deed, reason: Option<Arc<str>>) -> Self {
        Self::member(What::Member { who, deed, reason })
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
            What::Member { who, .. }
            | What::Profile { who, .. }
            | What::Rule {
                about: Listed::Person(who),
                ..
            } => name(who),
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
        TimelineItemContent::OtherState(state)
            if state.content().event_type().to_string() == RULE_USER =>
        {
            let contents = Contents::of(event);
            let entity = contents.as_ref().and_then(Contents::entity);
            entity
                .and_then(|entity| person_listed(&entity))
                .into_iter()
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
    /// The event's state key, and who sent it.
    key: String,
    sender: String,
}

impl Contents {
    fn of(event: &EventTimelineItem) -> Option<Self> {
        Self::read(event.original_json()?.json().get())
    }

    fn read(json: &str) -> Option<Self> {
        let mut event: Value = serde_json::from_str(json).ok()?;
        let field = |event: &Value, name: &str| {
            let text = event.get(name).and_then(Value::as_str);
            text.unwrap_or_default().to_owned()
        };
        let (key, sender) = (field(&event, "state_key"), field(&event, "sender"));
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
            key,
            sender,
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

    /// The entries of the list `key` names that came and that went, each in
    /// its order there; nothing where nobody said what was before.
    fn came_and_went(&self, key: &str) -> Option<CameWent<Arc<str>>> {
        let of = |content: &Value| texts(content.get(key));
        Some(apart(&of(self.before.as_ref()?), &of(&self.after)))
    }

    /// What became of something that is there where `there` says so of a
    /// content.
    fn entry(&self, there: impl Fn(&Value) -> bool) -> Entry {
        match (self.before.as_ref().is_some_and(&there), there(&self.after)) {
            (_, false) => Entry::Removed,
            (true, true) => Entry::Changed,
            (false, true) => Entry::Added,
        }
    }

    /// The content that says what the change is about: what is there now, or
    /// what was, where it took everything away.
    fn told(&self) -> &Value {
        match &self.before {
            Some(before) if is_empty(&self.after) => before,
            _ => &self.after,
        }
    }

    /// What an entry of a ban list is about.
    fn entity(&self) -> Option<Arc<str>> {
        text(self.told(), "entity")
    }
}

/// Whether `content` says nothing, as that of something taken away.
fn is_empty(content: &Value) -> bool {
    content.as_object().is_none_or(serde_json::Map::is_empty)
}

/// The texts of a list, each once, without what is no text or an empty one.
fn texts(list: Option<&Value>) -> Vec<Arc<str>> {
    let mut seen = HashSet::new();
    let entries = list.and_then(Value::as_array).into_iter().flatten();
    entries
        .filter_map(Value::as_str)
        .filter(|text| !text.is_empty() && seen.insert(*text))
        .map(Arc::from)
        .collect()
}

/// What is in `after` and not in `before`, and the other way round.
fn apart(before: &[Arc<str>], after: &[Arc<str>]) -> (Vec<Arc<str>>, Vec<Arc<str>>) {
    let without = |these: &[Arc<str>], others: &[Arc<str>]| {
        let others: HashSet<&Arc<str>> = others.iter().collect();
        let left = these.iter().filter(|one| !others.contains(one));
        left.cloned().collect()
    };
    (without(after, before), without(before, after))
}

/// The room with this `id`, with a link to it through `via`; `None` where it
/// is no valid ID.
fn room_named<'v>(
    keys: &Keys,
    id: &str,
    via: impl IntoIterator<Item = &'v str>,
) -> Option<RoomNamed> {
    let known = <&RoomId>::try_from(id).ok()?;
    let read = core_ids::RoomId::parse(id).ok()?;
    let via: Vec<_> = via
        .into_iter()
        .filter_map(|server| core_ids::ServerName::parse(server).ok())
        .take(MOST_SERVERS)
        .collect();
    Some(RoomNamed {
        room: keys.room(known),
        id: Arc::from(id),
        href: MatrixUri::of_room(&read, &via).format_matrix_to().into(),
        seed: seed(id),
    })
}

/// How many servers a link to a room that a change names goes through. An
/// event may list any number.
const MOST_SERVERS: usize = 3;

/// The server of whoever has this user ID.
fn server_of(user: &str) -> Option<&str> {
    user.split_once(':').map(|(_, server)| server)
}

/// Each of `pins`, messages of `room`.
fn pins_named(keys: &Keys, room: RoomKey, pins: Vec<Arc<str>>) -> Vec<PinNamed> {
    let room = keys
        .room_id(room)
        .and_then(|id| core_ids::RoomId::parse(id.as_str()).ok());
    pins.into_iter()
        .map(|id| {
            let event = core_ids::EventId::parse(&id).ok();
            let href = room.as_ref().zip(event).map(|(room, event)| {
                MatrixUri::of_event(room, &event, &[])
                    .format_matrix_to()
                    .into()
            });
            PinNamed { id, href }
        })
        .collect()
}

/// A link to the event `id` of `room`.
pub(super) fn event_link(keys: &Keys, room: RoomKey, id: &str) -> Option<Arc<str>> {
    pins_named(keys, room, vec![Arc::from(id)]).pop()?.href
}

/// The somebody that an entry of a ban list names, unless it is a pattern.
fn person_listed(entity: &str) -> Option<OwnedUserId> {
    let pattern = entity.contains(['*', '?']);
    (!pattern).then(|| UserId::parse(entity).ok())?
}

/// What a content says of the link between a space and a room. `orders`
/// holds the texts of the order met so far, and a text's number is its place
/// there, from 1.
fn space_link<'v>(event_type: &str, content: &'v Value, orders: &mut Vec<&'v str>) -> SpaceLink {
    let is = |key: &str| content.get(key).and_then(Value::as_bool) == Some(true);
    let child = event_type == CHILD;
    // What is no valid order is none (spec, m.space.child).
    let order = content.get("order").and_then(Value::as_str);
    let order = order.filter(|order| {
        child && order.len() <= 50 && order.bytes().all(|b| (0x20..=0x7E).contains(&b))
    });
    SpaceLink {
        // A link without a server to join through is none (spec,
        // m.space.child).
        linked: !texts(content.get("via")).is_empty(),
        suggested: child && is("suggested"),
        main: !child && is("canonical"),
        order: order.map_or(0, |order| {
            let at = orders.iter().position(|known| *known == order);
            let at = at.unwrap_or_else(|| {
                orders.push(order);
                orders.len() - 1
            });
            u64::try_from(at + 1).unwrap_or(u64::MAX)
        }),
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

/// The type of the events by which a space lists its rooms.
const CHILD: &str = "m.space.child";
/// The type of a ban list's entries about people.
const RULE_USER: &str = "m.policy.rule.user";

/// What a state event other than a membership did in a room, by its JSON.
fn said(at: (&Keys, RoomKey), event_type: &str, event: &EventTimelineItem) -> What {
    // The SDK lets go of the JSON of an event it saw deleted, and one that
    // comes deleted says so.
    let Some(contents) = Contents::of(event).filter(|contents| !contents.deleted) else {
        return What::Deleted;
    };
    read(at, event_type, &contents)
}

/// The rooms whose members can join, as `content` of `m.room.join_rules`
/// says; none where the rule lets in no members of others.
fn allowed(content: &Value) -> Vec<Arc<str>> {
    let rule = content.get("join_rule").and_then(Value::as_str);
    if !matches!(rule, Some("restricted" | "knock_restricted")) {
        return Vec::new();
    }
    let entries = content.get("allow").and_then(Value::as_array);
    let rooms = entries
        .into_iter()
        .flatten()
        .filter(|entry| entry.get("type").and_then(Value::as_str) == Some("m.room_membership"));
    let rooms: Vec<Value> = rooms
        .filter_map(|entry| entry.get("room_id").cloned())
        .collect();
    texts(Some(&Value::Array(rooms)))
}

/// What the title of a widget, a bridge or a pack of pictures is in `content`.
fn title(content: &Value) -> Option<Arc<str>> {
    const PLACES: [&str; 5] = [
        "/name",
        "/data/title",
        "/pack/display_name",
        "/protocol/displayname",
        "/channel/displayname",
    ];
    let mut found = PLACES
        .iter()
        .filter_map(|at| content.pointer(at)?.as_str())
        .filter(|title| !title.trim().is_empty());
    found.next().map(Arc::from)
}

fn read((keys, here): (&Keys, RoomKey), event_type: &str, contents: &Contents) -> What {
    let after = &contents.after;
    let rooms = |ids: Vec<Arc<str>>| -> Vec<RoomNamed> {
        // Whoever may join that way is in a room they know. The sender's
        // server is a guess at one that is in it.
        let via = server_of(&contents.sender);
        ids.iter()
            .filter_map(|id| room_named(keys, id, via))
            .collect()
    };
    match event_type {
        "m.room.name" => What::Value(contents.swap("name")),
        "m.room.topic" => What::Value(contents.swap("topic")),
        "m.room.join_rules" => What::Access {
            rule: contents.swap("join_rule"),
            rooms: rooms(allowed(after)),
            differ: contents.before.as_ref().map(|before| {
                let (came, went) = apart(&allowed(before), &allowed(after));
                (rooms(came), rooms(went))
            }),
        },
        "m.room.history_visibility" => What::Value(contents.swap("history_visibility")),
        "m.room.guest_access" => What::Value(contents.swap("guest_access")),
        "m.room.canonical_alias" => What::Addresses {
            main: contents.swap("alias"),
            others: contents.came_and_went("alt_aliases"),
        },
        "m.room.avatar" => What::Picture(text(after, "url").is_some()),
        "m.room.pinned_events" => What::Pins(
            contents
                .came_and_went("pinned")
                .map(|(came, went)| (pins_named(keys, here, came), pins_named(keys, here, went))),
        ),
        "m.room.server_acl" => What::Servers(contents.came_and_went("deny")),
        CHILD | "m.space.parent" => {
            let mut orders = Vec::new();
            let before = contents.before.as_ref();
            let before = before.map(|content| space_link(event_type, content, &mut orders));
            let now = space_link(event_type, after, &mut orders);
            // Of a link taken away, what led to the room before.
            let content = contents.before.as_ref().filter(|_| !now.linked);
            let via = texts(content.unwrap_or(after).get("via"));
            What::Link {
                room: room_named(keys, &contents.key, via.iter().map(|server| &**server)),
                deed: link_deed(before, now),
            }
        }
        "m.room.create" => {
            let from = after
                .pointer("/predecessor/room_id")
                .and_then(Value::as_str);
            What::Created {
                from: from.and_then(|id| room_named(keys, id, server_of(&contents.sender))),
                space: after.get("type").and_then(Value::as_str) == Some("m.space"),
            }
        }
        "m.room.tombstone" => {
            let by = after.get("replacement_room").and_then(Value::as_str);
            What::Replaced(by.and_then(|id| room_named(keys, id, server_of(&contents.sender))))
        }
        "m.room.encryption" => What::Encryption {
            already: contents
                .before
                .as_ref()
                .is_some_and(|before| text(before, "algorithm").is_some()),
        },
        RULE_USER | "m.policy.rule.room" | "m.policy.rule.server" => {
            let entity = contents.entity();
            let person = entity.as_deref().filter(|_| event_type == RULE_USER);
            What::Rule {
                about: match (person.and_then(person_listed), entity) {
                    (Some(user), _) => Listed::Person(Person::new(keys, &user, None, None)),
                    (None, Some(pattern)) => Listed::Pattern(pattern),
                    (None, None) => Listed::Unsaid,
                },
                entry: contents.entry(|content| text(content, "entity").is_some()),
                reason: text(after, "reason"),
            }
        }
        "m.widget"
        | "im.vector.modular.widgets"
        | "m.bridge"
        | "uk.half-shot.bridge"
        | "m.room.image_pack"
        | "im.ponies.room_emotes" => What::Titled {
            title: title(contents.told()),
            entry: contents.entry(|content| !is_empty(content)),
        },
        "m.call.member" | "org.matrix.msc3401.call.member" => {
            // The older form lists the calls somebody is in.
            What::Call(contents.entry(|content| match content.get("memberships") {
                Some(Value::Array(calls)) => !calls.is_empty(),
                _ => !is_empty(content),
            }))
        }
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
    use matrix_sdk::ruma::room_id;
    use serde_json::json;

    use super::*;

    /// What a state event of `event_type` with this content did, where
    /// `before` was there; nobody says what was for `null`.
    fn done(event_type: &str, before: &Value, after: &Value) -> What {
        let contents = Contents::read(&event(before, after)).expect("a state event");
        let keys = Keys::default();
        let here = keys.room(room_id!("!here:example.org"));
        read((&keys, here), event_type, &contents)
    }

    /// An event by Ann whose state key is a room's ID.
    fn event(before: &Value, after: &Value) -> String {
        json!({
            "content": after,
            "state_key": "!there:example.org",
            "sender": "@ann:example.org",
            "unsigned": {"prev_content": before},
        })
        .to_string()
    }

    fn hrefs(rooms: &[RoomNamed]) -> Vec<&str> {
        rooms.iter().map(|room| &*room.href).collect()
    }

    fn plain(texts: &[Arc<str>]) -> Vec<&str> {
        texts.iter().map(|text| &**text).collect()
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
    fn a_list_says_what_came_and_went_only_against_what_was_said() {
        let pinned = |list: &[&str]| json!({"pinned": list});
        let pins = |before: &Value, after: &Value| match done("m.room.pinned_events", before, after)
        {
            What::Pins(pins) => pins.map(|(came, went)| {
                let ids = |pins: Vec<PinNamed>| -> Vec<String> {
                    pins.iter().map(|pin| pin.id.to_string()).collect()
                };
                assert!(came.iter().chain(&went).all(|pin| pin.href.is_some()));
                (ids(came), ids(went))
            }),
            _ => panic!("pins"),
        };
        let ids = |ids: &[&str]| -> Vec<String> { ids.iter().map(|id| (*id).into()).collect() };
        let after = pinned(&["$b", "$c", "$d", "$c"]);
        assert_eq!(
            pins(&pinned(&["$a", "$b"]), &after),
            Some((ids(&["$c", "$d"]), ids(&["$a"])))
        );
        assert_eq!(
            pins(&json!({}), &after),
            Some((ids(&["$b", "$c", "$d"]), ids(&[])))
        );
        assert_eq!(pins(&Value::Null, &after), None);
        let What::Pins(Some((came, _))) = done("m.room.pinned_events", &json!({}), &after) else {
            panic!("pins");
        };
        assert_eq!(
            came[0].href.as_deref(),
            Some("https://matrix.to/#/!here:example.org/$b")
        );
        let servers = done(
            "m.room.server_acl",
            &json!({"deny": ["a.example"]}),
            &json!({"deny": ["b.example", 5]}),
        );
        let What::Servers(Some((banned, unbanned))) = servers else {
            panic!("servers");
        };
        assert_eq!(
            (plain(&banned), plain(&unbanned)),
            (vec!["b.example"], vec!["a.example"])
        );
    }

    /// B1785: a room of a space that was recommended or moved was told as one
    /// that was put in it.
    #[test]
    fn a_space_link_says_which_room_and_what_became_of_it() {
        let via = json!([
            "example.org",
            "b.example",
            "no server",
            "c.example",
            "d.example"
        ]);
        let child = |more: Value| {
            let mut content = json!({ "via": via });
            for (key, value) in more.as_object().into_iter().flatten() {
                content[key] = value.clone();
            }
            content
        };
        let plain = || child(json!({}));
        for (kind, before, after, expected) in [
            (CHILD, Value::Null, plain(), LinkDeed::Added),
            (CHILD, json!({}), plain(), LinkDeed::Added),
            (CHILD, json!({"via": []}), plain(), LinkDeed::Added),
            (CHILD, plain(), json!({"via": []}), LinkDeed::Removed),
            (CHILD, plain(), json!({}), LinkDeed::Removed),
            (CHILD, json!({}), json!({}), LinkDeed::StillNone),
            (
                CHILD,
                plain(),
                child(json!({"suggested": true})),
                LinkDeed::Suggested,
            ),
            (
                CHILD,
                plain(),
                child(json!({"order": "b"})),
                LinkDeed::Moved,
            ),
            // No valid order is none.
            (
                CHILD,
                plain(),
                child(json!({"order": "\u{e9}"})),
                LinkDeed::Changed,
            ),
            (
                CHILD,
                plain(),
                child(json!({"canonical": true})),
                LinkDeed::Changed,
            ),
            (
                "m.space.parent",
                plain(),
                child(json!({"canonical": true})),
                LinkDeed::MadeMain,
            ),
            (
                "m.space.parent",
                plain(),
                child(json!({"order": "b"})),
                LinkDeed::Changed,
            ),
        ] {
            let What::Link { room, deed } = done(kind, &before, &after) else {
                panic!("a link");
            };
            assert_eq!(deed, expected, "{before} {after}");
            let room = room.expect("a room");
            assert_eq!(&*room.id, "!there:example.org");
            assert_eq!(room.seed, seed(&room.id));
            // The link goes through the first servers that are any.
            let through = room.href.split_once('?').map(|(_, query)| query);
            assert_eq!(
                through,
                (deed != LinkDeed::StillNone)
                    .then_some("via=example.org&via=b.example&via=c.example"),
                "{before} {after}"
            );
        }
    }

    #[test]
    fn who_can_join_names_the_rooms_that_came_and_went() {
        let rule = |rule: &str, rooms: &[&str]| {
            let allow: Vec<Value> = rooms
                .iter()
                .map(|id| json!({"type": "m.room_membership", "room_id": id}))
                .chain([json!({"type": "org.example.other"})])
                .collect();
            json!({"join_rule": rule, "allow": allow})
        };
        let done = |before: &Value, after: &Value| match done("m.room.join_rules", before, after) {
            What::Access { rooms, differ, .. } => {
                let of = |rooms: &[RoomNamed]| -> Vec<String> {
                    rooms.iter().map(|room| room.id.to_string()).collect()
                };
                (
                    of(&rooms),
                    differ.map(|(came, went)| (of(&came), of(&went))),
                )
            }
            _ => panic!("who can join"),
        };
        let (tea, cup) = ("!tea:example.org", "!cup:example.org");
        let ids = |ids: &[&str]| -> Vec<String> { ids.iter().map(|id| (*id).into()).collect() };
        assert_eq!(
            done(
                &rule("restricted", &[tea]),
                &rule("knock_restricted", &[cup, "no room"])
            ),
            (ids(&[cup]), Some((ids(&[cup]), ids(&[tea]))))
        );
        // A list that the rule doesn't use lets nobody in.
        assert_eq!(
            done(&rule("invite", &[tea]), &rule("restricted", &[tea])),
            (ids(&[tea]), Some((ids(&[tea]), ids(&[]))))
        );
        assert_eq!(
            done(&Value::Null, &rule("restricted", &[tea])),
            (ids(&[tea]), None)
        );
    }

    #[test]
    fn a_room_says_where_it_came_from_and_went() {
        let by = |id: &str| json!({"replacement_room": id});
        let What::Replaced(Some(room)) =
            done("m.room.tombstone", &Value::Null, &by("!new:example.org"))
        else {
            panic!("a new room");
        };
        assert_eq!(
            hrefs(&[room]),
            ["https://matrix.to/#/!new:example.org?via=example.org"]
        );
        assert!(done("m.room.tombstone", &Value::Null, &by("nowhere")) == What::Replaced(None));
        let created = json!({"type": "m.space", "predecessor": {"room_id": "!old:example.org"}});
        let What::Created {
            from: Some(from),
            space: true,
        } = done("m.room.create", &Value::Null, &created)
        else {
            panic!("a space with a former one");
        };
        assert_eq!(&*from.id, "!old:example.org");
        for (before, already) in [
            (Value::Null, false),
            (json!({}), false),
            (json!({"algorithm": "m.megolm.v1.aes-sha2"}), true),
        ] {
            let what = done(
                "m.room.encryption",
                &before,
                &json!({"algorithm": "m.megolm.v1.aes-sha2"}),
            );
            assert!(what == What::Encryption { already });
        }
    }

    /// An entry of a ban list, a widget and a call say what they are about,
    /// also once they are gone.
    #[test]
    fn what_is_gone_is_named_by_what_it_was() {
        let rule = |entity: &str| json!({"entity": entity, "reason": "spam"});
        let listed = |kind: &str, before: &Value, after: &Value| match done(kind, before, after) {
            What::Rule { about, entry, .. } => {
                let about = match about {
                    Listed::Person(who) => format!("person {}", who.user_id()),
                    Listed::Pattern(pattern) => format!("pattern {pattern}"),
                    Listed::Unsaid => "unsaid".to_owned(),
                };
                (about, entry)
            }
            _ => panic!("an entry"),
        };
        let ben = rule("@ben:example.org");
        let of = |about: &str, entry| (about.to_owned(), entry);
        assert_eq!(
            listed(RULE_USER, &json!({}), &ben),
            of("person @ben:example.org", Entry::Added)
        );
        assert_eq!(
            listed(RULE_USER, &ben, &json!({})),
            of("person @ben:example.org", Entry::Removed)
        );
        assert_eq!(
            listed(RULE_USER, &ben, &rule("@b*:example.org")),
            of("pattern @b*:example.org", Entry::Changed)
        );
        assert_eq!(
            listed("m.policy.rule.server", &Value::Null, &json!({})),
            of("unsaid", Entry::Removed)
        );
        let titled = |kind: &str, before: &Value, after: &Value| match done(kind, before, after) {
            What::Titled { title, entry } => (title.map(|title| title.to_string()), entry),
            _ => panic!("something with a title"),
        };
        let widget = json!({"type": "m.custom", "data": {"title": "Board"}});
        let kind = "im.vector.modular.widgets";
        let board = || Some("Board".to_owned());
        assert_eq!(titled(kind, &json!({}), &widget), (board(), Entry::Added));
        assert_eq!(titled(kind, &widget, &json!({})), (board(), Entry::Removed));
        assert_eq!(
            titled(kind, &Value::Null, &json!({})),
            (None, Entry::Removed)
        );
        let call = "org.matrix.msc3401.call.member";
        let inside = json!({"application": "m.call"});
        assert!(done(call, &json!({}), &inside) == What::Call(Entry::Added));
        assert!(done(call, &inside, &inside) == What::Call(Entry::Changed));
        assert!(done(call, &inside, &json!({"memberships": []})) == What::Call(Entry::Removed));
    }

    #[test]
    fn addresses_say_which_others_came_and_went() {
        let What::Addresses {
            main,
            others: Some((came, went)),
        } = done(
            "m.room.canonical_alias",
            &json!({"alias": "#tea:example.org", "alt_aliases": ["#cup:example.org"]}),
            &json!({"alias": "#tea:example.org", "alt_aliases": ["#pot:example.org"]}),
        )
        else {
            panic!("addresses");
        };
        assert!(main.before == Was::Set("#tea:example.org".into()));
        assert_eq!(
            (plain(&came), plain(&went)),
            (vec!["#pot:example.org"], vec!["#cup:example.org"])
        );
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
