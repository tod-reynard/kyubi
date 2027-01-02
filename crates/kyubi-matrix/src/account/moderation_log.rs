// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What moderators did in a room, for "History" in "Manage room"
//! ([D1267](../../../../docs/architecture.md#decision-records)).
//!
//! [`read`] asks the homeserver for the events of the chosen types from the
//! newest back, one step at a time. What belongs in the list, when a step
//! ends, of which deleted messages it is asked who wrote them, and which
//! deletions are one entry is the core's answer
//! ([`kyubi_core::moderation_log`]). Nothing is changed here and nothing kept:
//! the [`Log`] goes with the view that holds it.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use kyubi_core::moderation_log::{
    self as rules, Author, Before, Choice, Deleted, Deletion, Entry, Happened, Next, PAGE_EVENTS,
    Prev, Types, after_page, group_of, shown, to_ask, types_asked,
};
use matrix_sdk::ruma::api::Direction;
use matrix_sdk::ruma::api::client::filter::RoomEventFilter;
use matrix_sdk::ruma::api::client::message::get_message_events;
use matrix_sdk::ruma::api::client::room::get_room_event;
use matrix_sdk::ruma::events::room::member::{MembershipState, RoomMemberEventContent};
use matrix_sdk::ruma::{EventId, OwnedEventId, OwnedMxcUri, OwnedUserId, UserId};
use matrix_sdk::{Client, Room};
use serde::Deserialize;
use serde_json::Value;

use super::changes::{Change, DELETION, Deed, MEMBER, event_link};
use super::deleting::{is_there, or_none};
use super::moderation::{Failure, Standing, once, patiently, room_of, unread};
use super::newcomers::names_replaced;
use super::rows::{Keys, Person, RoomKey};
use super::steer::Stop;
use crate::log_events;

/// An invitation by email, which is about a person like a membership.
const BY_MAIL: &str = "m.room.third_party_invite";

/// The types of state that somebody sets for all in the room (D1267). Others,
/// such as somebody's part in a call, are about their sender alone. Of one that
/// is not here nothing is asked and nothing said.
pub const STATE: [&str; 23] = [
    "im.ponies.room_emotes",
    "im.vector.modular.widgets",
    "m.bridge",
    "m.policy.rule.room",
    "m.policy.rule.server",
    "m.policy.rule.user",
    "m.room.avatar",
    "m.room.canonical_alias",
    "m.room.create",
    "m.room.encryption",
    "m.room.guest_access",
    "m.room.history_visibility",
    "m.room.image_pack",
    "m.room.join_rules",
    "m.room.name",
    "m.room.pinned_events",
    "m.room.power_levels",
    "m.room.server_acl",
    "m.room.tombstone",
    "m.room.topic",
    "m.space.child",
    "m.space.parent",
    "m.widget",
];

/// What somebody did.
#[derive(Clone, PartialEq, Eq)]
pub enum Did {
    /// They changed the room, or what somebody is in it.
    Change(Box<Change>),
    /// They deleted a message.
    Deleted {
        /// Whose, where that is known.
        of: Option<Person>,
        /// The reason given for it.
        reason: Option<Arc<str>>,
    },
}

/// One event of the list.
#[derive(Clone, PartialEq, Eq)]
pub struct Done {
    /// Who did it.
    pub by: Person,
    /// What.
    pub did: Did,
    /// When, as the sender's homeserver says it, in milliseconds since the
    /// Unix epoch.
    pub time: u64,
    /// A link to the event, or to the message that was deleted.
    pub href: Option<Arc<str>>,
}

impl Done {
    /// Whom it was done to.
    pub fn whom(&self) -> Option<&Person> {
        match &self.did {
            Did::Change(change) => match &change.what {
                super::changes::What::Member { who, .. } => Some(who),
                _ => None,
            },
            Did::Deleted { of, .. } => of.as_ref(),
        }
    }
}

/// Names nobody (D22).
impl std::fmt::Debug for Done {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Done").finish_non_exhaustive()
    }
}

/// What was read so far of what moderators did in one room.
#[derive(Clone)]
pub struct Log {
    room: RoomKey,
    choice: Choice,
    done: Vec<Arc<Done>>,
    /// The entries, each with the place of its newest event in `done`.
    entries: Vec<Entry>,
    /// Each reason that was given once, whose place is its number.
    reasons: HashMap<Arc<str>, u64>,
    /// Where the homeserver goes on; `None` before the first page and after
    /// the last.
    from: Option<String>,
    more: bool,
    oldest: Option<u64>,
    /// Whether the homeserver is known to say what an event replaced.
    tells: bool,
    /// Why the last step ended early, if it did.
    broke: Option<Failure>,
}

/// Shows how much there is (D22).
impl std::fmt::Debug for Log {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Log")
            .field("done", &self.done.len())
            .field("more", &self.more)
            .finish_non_exhaustive()
    }
}

impl Log {
    /// Of `room`, where the user wants to see `choice`, before anything was
    /// read.
    pub fn of(room: RoomKey, choice: Choice) -> Self {
        Self {
            room,
            choice,
            done: Vec::new(),
            entries: Vec::new(),
            reasons: HashMap::new(),
            from: None,
            more: true,
            oldest: None,
            tells: false,
            broke: None,
        }
    }

    /// What it shows.
    pub const fn choice(&self) -> Choice {
        self.choice
    }

    /// The entries, the newest first: the newest event of each, and how many
    /// it stands for.
    pub fn entries(&self) -> impl ExactSizeIterator<Item = (&Arc<Done>, usize)> {
        self.entries
            .iter()
            .map(|entry| (&self.done[entry.at], entry.events))
    }

    /// The entry at `place`.
    pub fn entry(&self, place: usize) -> Option<(&Arc<Done>, usize)> {
        let entry = self.entries.get(place)?;
        Some((self.done.get(entry.at)?, entry.events))
    }

    /// Whether the homeserver has older events.
    pub const fn has_more(&self) -> bool {
        self.more
    }

    /// The time of the oldest event that was read, whether it is in the list
    /// or not.
    pub const fn oldest(&self) -> Option<u64> {
        self.oldest
    }

    /// Why the last step ended before its time, if it did.
    pub const fn broke(&self) -> Option<Failure> {
        self.broke
    }

    /// Adds `done`, which is older than all that it holds.
    pub fn add(&mut self, done: impl IntoIterator<Item = Done>) {
        for done in done {
            if let Did::Deleted {
                reason: Some(reason),
                ..
            } = &done.did
            {
                let next = u64::try_from(self.reasons.len()).unwrap_or(u64::MAX);
                self.reasons.entry(Arc::clone(reason)).or_insert(next);
            }
            self.done.push(Arc::new(done));
        }
        let rows: Vec<rules::Row> = self.done.iter().map(|done| self.row(done)).collect();
        self.entries = rules::entries(&rows);
    }

    /// Says how far back was read, and whether there is more.
    pub const fn reached(&mut self, oldest: Option<u64>, more: bool) {
        self.oldest = oldest;
        self.more = more;
    }

    fn row(&self, done: &Done) -> rules::Row {
        let Did::Deleted { of, reason } = &done.did else {
            return rules::Row::Other;
        };
        rules::Row::Deletion(Deleted {
            by: done.by.user.0,
            author: of.as_ref().map(|person| person.user.0),
            reason: reason
                .as_ref()
                .and_then(|reason| self.reasons.get(reason).copied()),
        })
    }
}

/// The types of events that are asked for.
fn types(asked: Types) -> Vec<String> {
    let people: &[&str] = if asked.members {
        &[MEMBER, BY_MAIL]
    } else {
        &[]
    };
    let deletions: &[&str] = if asked.deletions { &[DELETION] } else { &[] };
    let state: &[&str] = if asked.state { &STATE } else { &[] };
    let all = people.iter().chain(deletions).chain(state);
    all.map(|kind| (*kind).to_owned()).collect()
}

/// An event, as far as all of them are read alike.
#[derive(Deserialize)]
struct Seen {
    #[serde(rename = "type")]
    kind: String,
    event_id: OwnedEventId,
    sender: OwnedUserId,
    #[serde(default)]
    origin_server_ts: u64,
    #[serde(default, deserialize_with = "or_none")]
    state_key: Option<String>,
    #[serde(default, deserialize_with = "or_none")]
    redacts: Option<OwnedEventId>,
    #[serde(default)]
    content: Value,
    #[serde(default)]
    unsigned: SeenUnsigned,
}

#[derive(Default, Deserialize)]
struct SeenUnsigned {
    #[serde(default, deserialize_with = "or_none")]
    prev_content: Option<Value>,
    #[serde(default, deserialize_with = "is_there")]
    replaces_state: bool,
    #[serde(default, deserialize_with = "is_there")]
    redacted_because: bool,
}

/// The time of an event that [`Seen`] could not read.
#[derive(Deserialize)]
struct SeenTime {
    #[serde(default)]
    origin_server_ts: u64,
}

/// A reason as it is given in a content.
fn reason(content: &Value) -> Option<Arc<str>> {
    let text = content.get("reason")?.as_str()?.trim();
    (!text.is_empty()).then(|| Arc::from(text))
}

/// What a content says of somebody's membership, without what of it can't be
/// read.
fn member(content: &Value) -> Option<RoomMemberEventContent> {
    let text = |key: &str| content.get(key).and_then(Value::as_str);
    let mut read = RoomMemberEventContent::new(MembershipState::from(text("membership")?));
    read.displayname = text("displayname")
        .filter(|name| !name.trim().is_empty())
        .map(ToOwned::to_owned);
    read.avatar_url = text("avatar_url").map(Into::into);
    Some(read)
}

/// A name and a picture.
type Face = (Option<String>, Option<OwnedMxcUri>);

/// An event of a step, before it is known whether it belongs in the list.
struct Item {
    happened: Happened,
    by: OwnedUserId,
    time: u64,
    what: ItemWhat,
}

enum ItemWhat {
    Member {
        who: OwnedUserId,
        deed: Deed,
        reason: Option<Arc<str>>,
        event: OwnedEventId,
    },
    Change(Box<Change>, OwnedEventId),
    Deleted {
        of: Option<OwnedUserId>,
        reason: Option<Arc<str>>,
        message: OwnedEventId,
    },
}

/// One step on its way.
struct Reading<'a> {
    client: &'a Client,
    keys: &'a Keys,
    room: Room,
    standing: Standing,
    log: Box<Log>,
    stop: Stop,
    items: Vec<Item>,
    /// What the events read say that people are called, the newest first.
    faces: HashMap<OwnedUserId, Face>,
    people: HashMap<OwnedUserId, Person>,
    read: usize,
}

impl Reading<'_> {
    /// Asks for the next page and takes in what is on it.
    async fn page(&mut self) -> Result<(), Failure> {
        let mut request = get_message_events::v3::Request::new(
            self.room.room_id().to_owned(),
            Direction::Backward,
        );
        request.from.clone_from(&self.log.from);
        request.limit = PAGE_EVENTS.into();
        let mut filter = RoomEventFilter::default();
        filter.types = Some(types(types_asked(self.log.choice)));
        request.filter = filter;
        let page = patiently(&mut self.stop, || {
            let request = self
                .client
                .send(request.clone())
                .with_request_config(once());
            async move { request.await.map_err(Into::into) }
        })
        .await
        .map_err(unread)?;
        let events: Vec<(Option<Seen>, &str)> = page
            .chunk
            .iter()
            .map(|raw| (raw.deserialize_as_unchecked().ok(), raw.json().get()))
            .collect();
        for (seen, json) in &events {
            self.read += 1;
            let time = match seen {
                Some(seen) => Some(seen.origin_server_ts),
                None => serde_json::from_str::<SeenTime>(json)
                    .ok()
                    .map(|seen| seen.origin_server_ts),
            };
            // A sender's clock can be anywhere, so the oldest event is the
            // last one, whatever its time.
            self.log.oldest = time.or(self.log.oldest);
            self.log.tells |= seen.as_ref().is_some_and(|seen| {
                seen.unsigned.prev_content.is_some() || seen.unsigned.replaces_state
            });
        }
        for (seen, json) in events {
            if let Some(item) = match seen {
                Some(seen) => self.item(seen, json).await,
                None => None,
            } {
                self.items.push(item);
            }
        }
        self.log.more = page.end.is_some();
        self.log.from = page.end;
        Ok(())
    }

    /// What `seen` is; `None` for what nobody asked for.
    async fn item(&mut self, seen: Seen, json: &str) -> Option<Item> {
        let time = seen.origin_server_ts;
        let (happened, what) = match seen.kind.as_str() {
            MEMBER => self.member(&seen)?,
            BY_MAIL => {
                let deed = if seen.content.get("display_name").is_some() {
                    rules::Deed::Invited
                } else {
                    rules::Deed::Uninvited
                };
                let happened = Happened::Member {
                    deed,
                    own: false,
                    // Its content alone says what it did.
                    before: Before {
                        prev: Prev::Readable,
                        replaces: false,
                        tells: true,
                    },
                };
                let change = Change::read(self.keys, self.log.room, json)?;
                (happened, ItemWhat::Change(Box::new(change), seen.event_id))
            }
            DELETION => {
                let named = seen.content.get("redacts").and_then(Value::as_str);
                let named = named.and_then(|id| EventId::parse(id).ok());
                let message = named.or(seen.redacts)?;
                let of = self.held_author(&message).await;
                let happened = self.deletion(&seen.sender, of.as_deref());
                let what = ItemWhat::Deleted {
                    of,
                    reason: reason(&seen.content),
                    message,
                };
                (happened, what)
            }
            kind if STATE.contains(&kind) => {
                let change = Change::read(self.keys, self.log.room, json)?;
                let what = ItemWhat::Change(Box::new(change), seen.event_id);
                (Happened::State, what)
            }
            _ => return None,
        };
        Some(Item {
            happened,
            by: seen.sender,
            time,
            what,
        })
    }

    fn member(&mut self, seen: &Seen) -> Option<(Happened, ItemWhat)> {
        let who = UserId::parse(seen.state_key.as_deref()?).ok()?;
        let after = member(&seen.content)?;
        let before = seen.unsigned.prev_content.as_ref().map(member);
        let held = before.as_ref().and_then(Option::as_ref);
        let step = after.membership_change(
            held.map(RoomMemberEventContent::details),
            &seen.sender,
            &who,
        );
        let invite = MembershipState::Invite;
        let again =
            after.membership == invite && held.is_some_and(|before| before.membership == invite);
        let deed = Deed::told(&step, again);
        // A removal names nobody, and the event before it did.
        for content in std::iter::once(&after).chain(held) {
            if content.displayname.is_some() && !self.faces.contains_key(&who) {
                let face = (content.displayname.clone(), content.avatar_url.clone());
                self.faces.insert(who.clone(), face);
            }
        }
        let happened = Happened::Member {
            deed: deed_of(deed),
            own: who == seen.sender,
            before: Before {
                prev: match &before {
                    None => Prev::Absent,
                    Some(None) => Prev::Unreadable,
                    Some(Some(_)) => Prev::Readable,
                },
                replaces: seen.unsigned.replaces_state,
                tells: self.log.tells,
            },
        };
        let what = ItemWhat::Member {
            who,
            deed,
            reason: reason(&seen.content).filter(|_| !seen.unsigned.redacted_because),
            event: seen.event_id.clone(),
        };
        Some((happened, what))
    }

    fn deletion(&self, by: &UserId, of: Option<&UserId>) -> Happened {
        Happened::Deletion(Deletion {
            author: match of {
                None => Author::Unknown,
                Some(of) if of == by => Author::Deleter,
                Some(_) => Author::Other,
            },
            may_others: self.standing.deletes_others(by),
        })
    }

    /// Who wrote `message`, where the account's store has it.
    async fn held_author(&self, message: &EventId) -> Option<OwnedUserId> {
        let caches = self.client.event_cache()?;
        let (cache, _keep) = caches.room(self.room.room_id()).await.ok()?;
        cache.find_event(message).await.ok().flatten()?.sender()
    }

    /// Who wrote `message`, as the homeserver says. That it does not say so
    /// ends nothing.
    async fn asked_author(&mut self, message: &EventId) -> Option<OwnedUserId> {
        let request =
            get_room_event::v3::Request::new(self.room.room_id().to_owned(), message.to_owned());
        let answer = patiently(&mut self.stop, || {
            let request = self
                .client
                .send(request.clone())
                .with_request_config(once());
            async move { request.await.map_err(Into::into) }
        });
        let event = answer.await.ok()?.event;
        event.get_field::<OwnedUserId>("sender").ok().flatten()
    }

    /// Finds out whose the deleted messages were that the core asks about.
    /// Returns how many that were.
    async fn ask(&mut self) -> usize {
        let deletions: Vec<(usize, Deletion)> = self
            .items
            .iter()
            .enumerate()
            .filter_map(|(at, item)| match item.happened {
                Happened::Deletion(deletion) => Some((at, deletion)),
                _ => None,
            })
            .collect();
        let known: Vec<Deletion> = deletions.iter().map(|(_, deletion)| *deletion).collect();
        let places = to_ask(&known, 0);
        let mut asked = 0;
        for place in places {
            if self.stop.asked() {
                break;
            }
            let Some(at) = deletions.get(place).map(|(at, _)| *at) else {
                continue;
            };
            let Some(ItemWhat::Deleted { message, .. }) = self.items.get(at).map(|item| &item.what)
            else {
                continue;
            };
            let message = message.clone();
            asked += 1;
            let Some(author) = self.asked_author(&message).await else {
                continue;
            };
            let Some(by) = self.items.get(at).map(|item| item.by.clone()) else {
                continue;
            };
            let happened = self.deletion(&by, Some(&author));
            if let Some(item) = self.items.get_mut(at) {
                item.happened = happened;
                if let ItemWhat::Deleted { of, .. } = &mut item.what {
                    *of = Some(author);
                }
            }
        }
        asked
    }

    /// Whether `item` is in the list.
    fn belongs(&self, item: &Item) -> bool {
        group_of(item.happened).is_some_and(|group| shown(self.log.choice, group))
    }

    /// How many entries the list would have with what this step found.
    fn found(&self) -> usize {
        // The people need no names to be told apart.
        let plain = |user: &UserId| Person::new(self.keys, user, None, None);
        let mut log = (*self.log).clone();
        let before = log.entries.len();
        let belong = self.items.iter().filter(|item| self.belongs(item));
        log.add(belong.map(|item| Done {
            by: plain(&item.by),
            time: item.time,
            href: None,
            did: match &item.what {
                ItemWhat::Deleted { of, reason, .. } => Did::Deleted {
                    of: of.as_deref().map(plain),
                    reason: reason.clone(),
                },
                ItemWhat::Change(change, _) => Did::Change(change.clone()),
                ItemWhat::Member {
                    who, deed, reason, ..
                } => Did::Change(Box::new(Change::of_person(
                    plain(who),
                    *deed,
                    reason.clone(),
                ))),
            },
        }));
        log.entries.len().saturating_sub(before)
    }

    /// Somebody as the room knows them, or as the events read call them.
    async fn person(&mut self, user: &UserId) -> Person {
        if let Some(person) = self.people.get(user) {
            return person.clone();
        }
        let member = self.room.get_member_no_sync(user).await.ok().flatten();
        let held = member.as_ref().and_then(|member| {
            let name = member.display_name()?.to_owned();
            Some((Some(name), member.avatar_url().map(ToOwned::to_owned)))
        });
        let (name, avatar) = held
            .or_else(|| self.faces.get(user).cloned())
            .unwrap_or_default();
        let person = Person::new(self.keys, user, name, avatar.as_deref());
        self.people.insert(user.to_owned(), person.clone());
        person
    }

    /// The step's events that belong in the list, with everybody's name.
    async fn done(&mut self) -> Vec<Done> {
        let items = std::mem::take(&mut self.items);
        let mut all = Vec::new();
        for item in items {
            if !self.belongs(&item) {
                continue;
            }
            let (did, event) = match item.what {
                ItemWhat::Member {
                    who,
                    deed,
                    reason,
                    event,
                } => {
                    let who = self.person(&who).await;
                    let change = Change::of_person(who, deed, reason);
                    (Did::Change(Box::new(change)), event)
                }
                ItemWhat::Change(mut change, event) => {
                    let named = RefCell::new(Vec::new());
                    change.name(|id| {
                        named.borrow_mut().extend(UserId::parse(id));
                        None
                    });
                    for user in named.into_inner() {
                        self.person(&user).await;
                    }
                    let people = &self.people;
                    change.name(|id| people.get(<&UserId>::try_from(id).ok()?).cloned());
                    (Did::Change(change), event)
                }
                ItemWhat::Deleted {
                    of,
                    reason,
                    message,
                } => {
                    let of = match of {
                        Some(of) => Some(self.person(&of).await),
                        None => None,
                    };
                    (Did::Deleted { of, reason }, message)
                }
            };
            all.push(Done {
                by: self.person(&item.by).await,
                did,
                time: item.time,
                href: event_link(self.keys, self.log.room, event.as_str()),
            });
        }
        all
    }
}

/// The core's name for `deed`.
const fn deed_of(deed: Deed) -> rules::Deed {
    match deed {
        Deed::Joined => rules::Deed::Joined,
        Deed::Left => rules::Deed::Left,
        Deed::Invited => rules::Deed::Invited,
        Deed::Declined => rules::Deed::Declined,
        Deed::Uninvited => rules::Deed::Uninvited,
        Deed::Removed => rules::Deed::Removed,
        Deed::Banned => rules::Deed::Banned,
        Deed::Unbanned => rules::Deed::Unbanned,
        Deed::Knocked => rules::Deed::Knocked,
        Deed::Unknocked => rules::Deed::Unknocked,
        Deed::LetIn => rules::Deed::LetIn,
        Deed::TurnedAway => rules::Deed::TurnedAway,
        Deed::Unclear => rules::Deed::Unclear,
    }
}

/// Reads one step further back than `log` and adds what it finds. Every request
/// only reads (inventory row 56). A step that is stopped, or whose request
/// fails after the first page, keeps what it found.
pub async fn read(
    client: &Client,
    keys: &Keys,
    mut log: Box<Log>,
    mut stop: Stop,
) -> Result<Box<Log>, Failure> {
    let room = room_of(client, keys, log.room)?;
    let standing = Standing::held(&room).await?;
    log.broke = None;
    if log.from.is_none() {
        log.tells = names_replaced(client, &mut stop).await;
    }
    let mut reading = Reading {
        client,
        keys,
        room,
        standing,
        log,
        stop,
        items: Vec::new(),
        faces: HashMap::new(),
        people: HashMap::new(),
        read: 0,
    };
    let mut pages = 0;
    loop {
        let stopped = reading.log.broke.is_some() || reading.stop.asked();
        match after_page(pages, reading.found(), reading.log.more, stopped) {
            Next::Page => {}
            Next::End { .. } => break,
        }
        match reading.page().await {
            Ok(()) => pages += 1,
            Err(failure) if pages == 0 => return Err(failure),
            Err(failure) => reading.log.broke = Some(failure),
        }
    }
    let asked = reading.ask().await;
    let done = reading.done().await;
    let before = reading.log.entries.len();
    let mut log = reading.log;
    log.add(done);
    tracing::info!(
        name: log_events::ACCOUNT_MODERATION_READ,
        pages,
        read = reading.read,
        found = log.entries.len().saturating_sub(before),
        asked
    );
    Ok(log)
}

#[cfg(test)]
#[path = "moderation_log_tests.rs"]
mod tests;
