// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The messages that waited before the session started, for the inbox
//! ([D434](../../../docs/architecture.md#decision-records);
//! [verification.md §110](../../../docs/verification.md#110-the-inbox)).
//!
//! The first sync of a session brings each room's newest event and its
//! counts, not the messages counted. So `Looks` goes from the newest event
//! of the rooms that may hold one back through the account's event cache,
//! and asks the homeserver for older events where the cache ends: the
//! request that scrolling up makes, by the account's own client. Which rooms,
//! what is unread and when a look ends is the core's (`kyubi_core::inbox`,
//! IB-15 to IB-18). It shares the one lane of requests with what a cut sync
//! left out (`super::missed::ask`), which goes first.
//!
//! How far the account has read is here too, for whatever asks: `Receipts`
//! holds its receipts in a room, and `Walk` sets them, and the account's
//! own messages, against the room's events. No event ID, room ID or text is
//! logged.

use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;
use std::time::Duration;

use kyubi_core::inbox::listed;
use kyubi_core::inbox::look::{
    LOOK_FURTHER, LOOK_REQUESTS, Look, LookNext, LookRoom, RoomCount, Walked, look_on, to_look,
    trusted_count, unread_events,
};
use kyubi_core::layout::AcctRef;
use kyubi_core::levels::everyone::RoomMentions;
use kyubi_core::levels::quoted::Counted;
use kyubi_core::notify::{EventFacts, RoomEncryption, counts_as_encrypted, thread_rules_apply};
use matrix_sdk::deserialized_responses::TimelineEvent;
use matrix_sdk::event_cache::RoomEventCache;
use matrix_sdk::ruma::events::AnySyncTimelineEvent;
use matrix_sdk::ruma::events::receipt::ReceiptThread;
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{EventId, OwnedEventId, OwnedRoomId, UserId};
use matrix_sdk::{EncryptionState, Room};
use serde_json::Value;
use tokio::sync::{mpsc, oneshot};
use tokio::time::Instant;

use super::Threading;
use super::actor::AccountEvent;
use super::counts::{self, Rules};
use super::everyone::Matches;
use super::late_keys::is_encrypted;
use super::levels;
use super::mark_read::thread_root;
use super::missed::{deletes, flagged};
use super::notify::{self, NotifyFacts, ReadPart, Told, Watch, event_time};
use super::own_reads;
use super::rows::RoomKey;
use crate::fault::{self, Cause};
use crate::log_events;

/// How many events one request asks for.
const PAGE: u16 = 30;

/// How long the event cache may take to hold what the first sync brought,
/// all rooms together, and then each room that is looked through. It hears of
/// a sync when the account's other tasks do.
const SETTLE: Duration = Duration::from_secs(3);

/// How long it may take to hold an event that a notification or what the
/// account sent waits for.
const SETTLE_LIVE: Duration = Duration::from_millis(500);

/// How often it is looked at meanwhile.
const LOOK_AGAIN: Duration = Duration::from_millis(50);

/// The types of the events that say, when the account sent one, that it had
/// read the room up to there. A change of its own profile or a deletion says
/// nothing of it; that it joined does too ([`joins`]).
const SAID: [&str; 8] = [
    "m.room.message",
    "m.room.encrypted",
    "m.sticker",
    "m.reaction",
    "m.poll.start",
    "m.poll.response",
    "org.matrix.msc3381.poll.start",
    "org.matrix.msc3381.poll.response",
];

/// What the inbox is told of the looks through an account's rooms.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LookEvent {
    /// How many rooms are still to be looked through; 0 once none is.
    Waiting(usize),
    /// A room was looked through as far as it is for now.
    Looked {
        /// The room.
        room: RoomKey,
        /// Where older messages of it may still be unread: the time of the
        /// oldest event the look went over, in milliseconds since the Unix
        /// epoch. `None` where none waits.
        further: Option<u64>,
    },
}

/// How a look that somebody waited for ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LookEnd {
    /// Whether older messages of the room may still be unread.
    pub further: bool,
    /// Whether it ended since the last request failed.
    pub failed: bool,
}

/// Asks to look further back in one room, for the user.
#[derive(Debug)]
pub struct LookFurther {
    /// The room.
    pub room: RoomKey,
    /// Who waits for the end of the look, where somebody does. Nothing is
    /// answered where the account stops before it. Once nobody listens any
    /// more, the look asks for nothing further.
    pub done: Option<oneshot::Sender<LookEnd>>,
}

/// What is asked of the looks.
pub(super) enum LookAsk {
    /// The account's first sync is through: look through its rooms. With the
    /// newest event that the session's syncs brought of each.
    Start(HashMap<OwnedRoomId, OwnedEventId>),
    /// The user asks for older messages of one room.
    Further(LookFurther),
}

/// The account's own receipts in a room, by the events they name.
#[derive(Default)]
pub(super) struct Receipts {
    /// Those for the room with its threads.
    pub(super) whole: Vec<OwnedEventId>,
    /// Those for the room without its threads.
    pub(super) main: Vec<OwnedEventId>,
    /// Those for a thread, by its root.
    threads: HashMap<OwnedEventId, Vec<OwnedEventId>>,
}

impl Receipts {
    /// What the account's store holds, public and private, from any device,
    /// with those for the threads of `roots`.
    pub(super) async fn load(room: &Room, roots: impl IntoIterator<Item = OwnedEventId>) -> Self {
        let mut held = Self {
            whole: named(room, &ReceiptThread::Unthreaded).await,
            main: named(room, &ReceiptThread::Main).await,
            threads: HashMap::new(),
        };
        for root in roots {
            if let Entry::Vacant(place) = held.threads.entry(root) {
                let thread = ReceiptThread::Thread(place.key().clone());
                place.insert(named(room, &thread).await);
            }
        }
        held
    }

    /// The events that those outside threads name.
    fn outside_threads(&self) -> HashSet<OwnedEventId> {
        self.whole.iter().chain(&self.main).cloned().collect()
    }
}

/// The events that the account's receipts for one part of a room name.
async fn named(room: &Room, thread: &ReceiptThread) -> Vec<OwnedEventId> {
    let own = room.own_user_id();
    let mut events = Vec::new();
    for kind in own_reads::kinds() {
        let held = room.load_user_receipt(kind, thread, own).await;
        events.extend(held.ok().flatten().map(|(event, _)| event));
    }
    events
}

/// Whether `event` says that `own` had read the room up to there: it is one
/// of [`SAID`] that they sent, or the one they joined with. A deleted one says
/// nothing: which thread it stood in went with its content.
pub(super) fn said_by(event: &TimelineEvent, own: &UserId) -> bool {
    if event.sender().is_none_or(|sender| sender != own) {
        return false;
    }
    let raw = event.raw();
    let kind = raw.get_field::<String>("type").ok().flatten();
    match raw.get_field::<Value>("state_key").ok().flatten() {
        Some(whose) => {
            kind.as_deref() == Some("m.room.member") && whose == own.as_str() && joins(event)
        }
        None => kind.is_some_and(|kind| SAID.contains(&kind.as_str())) && !emptied(event),
    }
}

/// Whether nothing is in an event any more.
fn emptied(event: &TimelineEvent) -> bool {
    let content = event.raw().get_field::<Value>("content").ok().flatten();
    content
        .as_ref()
        .and_then(Value::as_object)
        .is_none_or(serde_json::Map::is_empty)
}

/// Whether a member event is a join, and no change of the profile of somebody
/// who is in the room already. What was said in a room before the account
/// came, its invitation too, does not wait for it.
fn joins(event: &TimelineEvent) -> bool {
    let joined = |content: Option<&Value>| {
        content.and_then(|content| content.get("membership")) == Some(&Value::from("join"))
    };
    let raw = event.raw();
    let content = raw.get_field::<Value>("content").ok().flatten();
    let unsigned = raw.get_field::<Value>("unsigned").ok().flatten();
    let before = unsigned
        .as_ref()
        .and_then(|unsigned| unsigned.get("prev_content"));
    joined(content.as_ref()) && !joined(before)
}

/// What a walk knows of one event.
struct Met {
    id: OwnedEventId,
    at: u64,
    own: bool,
    root: Option<OwnedEventId>,
    /// The event, until the walk has judged whether the inbox lists it.
    event: Option<TimelineEvent>,
    /// Whether it does.
    listed: bool,
    /// Whether the push rules highlight it.
    highlight: bool,
    /// Whether it is a message to everyone that the homeserver counts as a
    /// mention though it is an ordinary one here (D506).
    called: bool,
}

impl Met {
    /// Reads an event of the room of `cache`. `None` for one without an ID,
    /// which nothing can name. With `threaded` the account's client keeps
    /// threads apart.
    async fn of(
        room: &Room,
        cache: &RoomEventCache,
        event: TimelineEvent,
        threaded: bool,
    ) -> Option<Self> {
        let id = event.event_id()?.to_owned();
        let mut own = said_by(&event, room.own_user_id());
        let mut root = None;
        if threaded {
            root = thread_root(&event);
            if root.is_none()
                && let Some(target) = refers_to(&event)
            {
                match cache.find_event(&target).await.ok().flatten() {
                    Some(target) => root = thread_root(&target),
                    // Which part of the room it stands in is not known, so
                    // it says nothing of what was read.
                    None => own = false,
                }
            }
        }
        Some(Self {
            id,
            at: event_time(event.raw()).unwrap_or(0),
            own,
            root,
            event: Some(event),
            listed: false,
            highlight: false,
            called: false,
        })
    }
}

/// The event that a reaction, an edit or a vote in a poll refers to, in whose
/// thread it stands.
fn refers_to(event: &TimelineEvent) -> Option<OwnedEventId> {
    let content = event.raw().get_field::<Value>("content").ok().flatten()?;
    let relates = content.get("m.relates_to")?;
    let kind = relates.get("rel_type").and_then(Value::as_str)?;
    if !matches!(kind, "m.annotation" | "m.replace" | "m.reference") {
        return None;
    }
    let target = relates.get("event_id").and_then(Value::as_str)?;
    target.try_into().ok()
}

/// The events met, the newest first, as the core reads them.
fn walked(met: &[Met], receipts: &Receipts) -> Vec<Walked> {
    let mut roots: Vec<&OwnedEventId> = Vec::new();
    let mut number = |root| {
        let at = roots.iter().position(|held| *held == root);
        at.unwrap_or_else(|| {
            roots.push(root);
            roots.len() - 1
        }) as u64
    };
    let read = met.iter().map(|met| Walked {
        whole: receipts.whole.contains(&met.id),
        main: receipts.main.contains(&met.id),
        thread_read: met
            .root
            .as_ref()
            .and_then(|root| receipts.threads.get(root))
            .is_some_and(|named| named.contains(&met.id)),
        own: met.own,
        thread: met.root.as_ref().map(&mut number),
    });
    read.collect()
}

/// The part of its room that the account has read up to `event` by sending
/// it, and the event's time, if it is one that says so.
pub(super) async fn read_by_sending(
    watch: &Watch,
    room: &Room,
    event: TimelineEvent,
) -> Option<AccountEvent> {
    let (cache, _keep) = watch
        .client
        .event_cache()?
        .room(room.room_id())
        .await
        .ok()?;
    // What it refers to may have come in the same sync, which the cache takes
    // in as a whole.
    if refers_to(&event).is_some()
        && let Some(id) = event.event_id()
    {
        settled(&cache, id, Instant::now() + SETTLE_LIVE).await;
    }
    let met = Met::of(room, &cache, event, threaded(watch)).await?;
    met.own.then(|| AccountEvent::ReadUpTo {
        room: watch.keys.room(room.room_id()),
        part: met.root.map_or(ReadPart::Main, |root| {
            ReadPart::Thread(watch.ids.event(room.room_id(), &root))
        }),
        at: met.at,
    })
}

/// Whether the account's client keeps threads apart from their rooms.
const fn threaded(watch: &Watch) -> bool {
    matches!(watch.threading, Threading::On { .. })
}

/// Whether the account had read `event` of `room` when it was heard of: by a
/// receipt or a message of its own that stands at it or after it. Where the
/// event cache does not hold the event, it had not.
pub(super) async fn is_read(watch: &Watch, room: &Room, event: &EventId) -> bool {
    let Some(cache) = watch.client.event_cache() else {
        return false;
    };
    let Ok((cache, _keep)) = cache.room(room.room_id()).await else {
        return false;
    };
    let until = Instant::now() + SETTLE_LIVE;
    if !settled(&cache, event, until).await {
        return false;
    }
    let mut met = Vec::new();
    for held in cache.events().await.unwrap_or_default().into_iter().rev() {
        let last = held.event_id() == Some(event);
        met.extend(Met::of(room, &cache, held, threaded(watch)).await);
        if last {
            break;
        }
    }
    let Some(at) = met.iter().position(|met| met.id == event) else {
        return false;
    };
    let receipts = Receipts::load(room, roots(&met)).await;
    !unread_events(&walked(&met, &receipts)).events.contains(&at)
}

/// The threads that the events met are in.
fn roots(met: &[Met]) -> HashSet<OwnedEventId> {
    met.iter().filter_map(|met| met.root.clone()).collect()
}

/// Waits until the cache holds `event`, no longer than `until`. Says whether
/// it does.
pub(super) async fn settled(cache: &RoomEventCache, event: &EventId, until: Instant) -> bool {
    loop {
        if matches!(cache.find_event(event).await, Ok(Some(_))) {
            return true;
        }
        if Instant::now() >= until {
            return false;
        }
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// Whether `event` is a message that the homeserver counts as a mention and
/// kyubi does not: one to everyone that is an ordinary one in `room` (D506),
/// or one that only quotes the user's name (D509).
async fn called(watch: &Watch, room: &Room, event: &Raw<AnySyncTimelineEvent>) -> bool {
    let matches = levels::matches(room, event).await;
    match matches.map(Matches::counted_by_the_server) {
        Some(Counted::Quote) => true,
        Some(Counted::Everyone) => watch.levels.mentions(room).await == RoomMentions::Ordinary,
        Some(Counted::Own | Counted::Not) | None => false,
    }
}

/// Whether the inbox lists a message (IB-1). Which account it is does not
/// matter to that.
fn lists(facts: &NotifyFacts) -> bool {
    let event = EventFacts {
        account: AcctRef::new(1),
        room: facts.room.0,
        event: facts.event,
        sender: facts.sender,
        encrypted: facts.encrypted,
        push_notify: facts.push_notify,
        push_highlight: facts.push_highlight,
        thread: facts.thread,
        sender_name: &facts.sender_name,
        body: &facts.body,
        room_name: "",
    };
    listed(&event, facts.settings, &facts.own)
}

/// A room when it was chosen for a look.
#[derive(Clone, Default)]
struct Chosen {
    /// Its newest event then.
    newest: Option<OwnedEventId>,
    /// The events that the account's receipts outside threads named.
    named: HashSet<OwnedEventId>,
    /// What the homeserver counted, where that can be trusted.
    counted: Option<RoomCount>,
}

/// A look through one room, from its newest event back.
struct Walk {
    room: Room,
    chosen: Chosen,
    /// Whether the events the cache holds were gone over.
    begun: bool,
    /// The events met, the newest first, without a gap.
    met: Vec<Met>,
    /// Which those are.
    ids: HashSet<OwnedEventId>,
    /// The deletions met that were not handed on yet.
    deletions: Vec<Raw<AnySyncTimelineEvent>>,
    /// What is known of how far it got. Its counts of what is read and found
    /// are those after the last step.
    look: Look,
    /// Why the last request failed, where one did.
    failure: Cause,
    /// Who waits for its end.
    waiting: Vec<oneshot::Sender<LookEnd>>,
    /// Whether it goes on though nobody waits for it: it began by itself, or
    /// from the room's own row.
    stays: bool,
    /// How many requests it had before somebody who waits wanted more.
    budget: u32,
}

impl Walk {
    fn new(room: Room, chosen: Chosen, budget: u32, threads_apart: bool) -> Self {
        Self {
            room,
            begun: false,
            met: Vec::new(),
            ids: HashSet::new(),
            deletions: Vec::new(),
            look: Look {
                requests: 0,
                budget,
                failed: false,
                start_reached: false,
                whole_read: false,
                main_read: false,
                threads_apart,
                counted: chosen.counted,
                found: 0,
                mentions: 0,
            },
            chosen,
            failure: Cause::default(),
            waiting: Vec::new(),
            stays: false,
            budget,
        }
    }

    /// The user asks for more of it; `done` is who waits for that, if anybody
    /// does.
    fn wanted(&mut self, done: Option<oneshot::Sender<LookEnd>>) {
        self.look.budget = LOOK_FURTHER;
        match done {
            Some(done) => self.waiting.push(done),
            None => {
                self.stays = true;
                self.budget = LOOK_FURTHER;
            }
        }
    }

    /// What comes next once all who waited for it have given up: one that began
    /// by itself goes as far as it would have, and another ends. `None` while
    /// somebody waits, or nobody did.
    fn given_up(&mut self) -> Option<LookNext> {
        let waited = !self.waiting.is_empty();
        self.waiting.retain(|done| !done.is_closed());
        if !waited || !self.waiting.is_empty() {
            return None;
        }
        self.look.budget = self.budget;
        Some(match (self.stays, self.begun) {
            (false, _) => LookNext::Further,
            (true, false) => LookNext::Ask,
            (true, true) => look_on(self.look),
        })
    }

    /// Goes over the events that the cache holds, or over those that one more
    /// request brings, and hands on what waits among them.
    async fn step(&mut self, watch: &Watch, late: &mpsc::UnboundedSender<Waits>) {
        let caches = watch.client.event_cache();
        let cache = match caches {
            Some(caches) => caches.room(self.room.room_id()).await.ok(),
            None => None,
        };
        let Some((cache, _keep)) = cache else {
            self.look.failed = true;
            self.begun = true;
            return;
        };
        let mut start_reached = false;
        if self.begun {
            // One that brings nothing new, from the disk after the cache let
            // go of what it held, counts as well: a look always ends.
            self.look.requests += 1;
            match cache.pagination().run_backwards_once(PAGE).await {
                Ok(page) => {
                    self.look.failed = false;
                    self.failure = Cause::default();
                    start_reached = page.reached_start;
                }
                Err(error) => {
                    self.look.failed = true;
                    self.failure = fault::cause(&error);
                }
            }
        } else {
            self.begun = true;
            if let Some(newest) = &self.chosen.newest {
                settled(&cache, newest, Instant::now() + SETTLE).await;
            }
        }
        let oldest = self.judge(watch, &cache, late).await;
        self.look.start_reached = start_reached && oldest;
    }

    /// Takes in the events that the cache holds now. An open timeline loads
    /// older ones into the same cache, so what is there is asked of it each
    /// time and not of the request. Where none of those met is among them, a
    /// cut sync has left something out in between, and the walk starts again
    /// from the newest. Says whether the oldest it holds is the oldest met.
    async fn take_in(&mut self, cache: &RoomEventCache) -> bool {
        let mut held = cache.events().await.unwrap_or_default();
        held.reverse();
        let place = |id: Option<&EventId>| {
            let id = id?;
            held.iter().position(|event| event.event_id() == Some(id))
        };
        let known =
            |event: &TimelineEvent| event.event_id().is_some_and(|id| self.ids.contains(id));
        let first = held.iter().position(known);
        let last = place(self.met.last().map(|met| &*met.id));
        let older = match (first, last) {
            (None, _) if !held.is_empty() => {
                self.met.clear();
                self.ids.clear();
                held
            }
            (Some(first), last) => {
                let older = last.map_or_else(Vec::new, |last| held.split_off(last + 1));
                held.truncate(first);
                let newer = self.meet(cache, held).await;
                self.met.splice(0..0, newer);
                older
            }
            (None, _) => held,
        };
        let reaches = last.is_some() || first.is_none();
        let older = self.meet(cache, older).await;
        self.met.extend(older);
        reaches
    }

    /// Reads events that were not met yet.
    async fn meet(&mut self, cache: &RoomEventCache, events: Vec<TimelineEvent>) -> Vec<Met> {
        let mut read = Vec::with_capacity(events.len());
        for event in events {
            let threaded = self.look.threads_apart;
            let deletion = deletes(&self.room, event.raw()).map(|_| event.raw().clone());
            if let Some(met) = Met::of(&self.room, cache, event, threaded).await
                && self.ids.insert(met.id.clone())
            {
                self.deletions.extend(deletion);
                read.push(met);
            }
        }
        read
    }

    /// How many of the events met came after the room was chosen. They are
    /// heard of as every new message is, and the homeserver had not counted
    /// them.
    fn since(&self) -> usize {
        let newest = self.chosen.newest.as_ref();
        newest
            .and_then(|newest| self.met.iter().position(|met| met.id == *newest))
            .unwrap_or(0)
    }

    /// Hands on the messages met that wait, and notes how far the look got.
    /// Says whether the oldest event met is the oldest one the cache holds.
    async fn judge(
        &mut self,
        watch: &Watch,
        cache: &RoomEventCache,
        late: &mpsc::UnboundedSender<Waits>,
    ) -> bool {
        let mut heard = Vec::new();
        let mut sealed = Vec::new();
        let (reaches, unread, receipts) = loop {
            // The user may have read on meanwhile, and the inbox was told of
            // it before it hears of these.
            let reaches = self.take_in(cache).await;
            let deletions = std::mem::take(&mut self.deletions);
            if let Some(hears) = &watch.deletions {
                // The oldest first, as a sync would bring them.
                for event in deletions.iter().rev() {
                    hears.hear(&self.room, event);
                }
            }
            let receipts = Receipts::load(&self.room, roots(&self.met)).await;
            let unread = unread_events(&walked(&self.met, &receipts));
            let since = self.since();
            let mut asked = false;
            for at in unread.events.iter().filter(|at| **at >= since) {
                // Of what is read already nothing is asked: a receipt never
                // moves back.
                let Some(met) = self.met.get_mut(*at) else {
                    continue;
                };
                let Some(event) = met.event.take() else {
                    continue;
                };
                asked = true;
                let Some(arrived) = flagged(&self.room, &event).await else {
                    continue;
                };
                met.called = called(watch, &self.room, &arrived.event).await;
                let sent = event_time(&arrived.event);
                let facts = notify::facts(watch, &arrived, &self.room, sent).await;
                if is_encrypted(&arrived.event) && !matches!(facts, Err(Told::Done)) {
                    sealed.push((met.id.clone(), arrived.event.clone()));
                }
                if let Ok(facts) = facts
                    && lists(&facts)
                {
                    met.listed = true;
                    met.highlight = facts.push_highlight;
                    heard.push((met.id.clone(), facts));
                }
            }
            if !asked {
                break (reaches, unread, receipts);
            }
        };
        let waits: HashSet<&OwnedEventId> = unread
            .events
            .iter()
            .filter_map(|at| Some(&self.met.get(*at)?.id))
            .collect();
        // The oldest first.
        let place = |id: &OwnedEventId| self.met.iter().position(|met| met.id == *id);
        heard.sort_by_cached_key(|(id, _)| std::cmp::Reverse(place(id)));
        for (id, facts) in heard {
            if waits.contains(&id) {
                let _sent = watch.events.send(AccountEvent::Unread(Box::new(facts)));
            }
        }
        for (id, event) in sealed {
            if waits.contains(&id) {
                let _sent = late.send(Waits {
                    room: self.room.clone(),
                    event,
                });
            }
        }
        let since = self.since();
        let found = |counts: fn(&Met) -> bool| {
            let later = unread.events.iter().filter(|at| **at >= since);
            let met = later.filter_map(|at| self.met.get(*at));
            met.filter(|met| counts(met)).count() as u64
        };
        self.look.found = found(|met| met.listed);
        // The homeserver's count of mentions holds those to everyone too, and
        // those that only quote the user's name.
        self.look.mentions = found(|met| met.listed && met.highlight || met.called);
        self.look.main_read = unread.main_read;
        self.look.whole_read = unread.whole_read;
        // The homeserver counted before the user read on: what they read
        // since is no message the walk has still to find.
        if receipts.outside_threads() != self.chosen.named {
            self.look.counted = None;
        }
        reaches
    }

    /// The time of the oldest event met.
    fn from(&self) -> u64 {
        self.met.last().map_or(0, |met| met.at)
    }
}

/// A message that waits and is encrypted still, for want of its key.
pub(super) struct Waits {
    pub(super) room: Room,
    pub(super) event: Raw<AnySyncTimelineEvent>,
}

/// The looks through an account's rooms, one step at a time.
pub(super) struct Looks {
    watch: Arc<Watch>,
    /// Where the messages go whose keys are not here.
    late: mpsc::UnboundedSender<Waits>,
    /// Those under way or to come, in order.
    queue: VecDeque<Walk>,
    /// Those that ended early, for the user to go on with.
    ended: HashMap<OwnedRoomId, Walk>,
}

/// The newest event of a room, as far as it is known.
#[derive(Default)]
struct Last {
    /// Which it is.
    id: Option<OwnedEventId>,
    /// Its time, or that of the newest one the cache has; 0 for none.
    at: u64,
    /// What it says of what waits. `None` where the cache does not hold it
    /// yet: an older one says nothing of it.
    walked: Option<Walked>,
}

/// The account's joined rooms, each at one place of the three lists.
#[derive(Default)]
struct Rooms {
    rooms: Vec<(Room, Chosen)>,
    facts: Vec<LookRoom>,
    /// The time of the newest event.
    from: Vec<u64>,
}

impl Rooms {
    fn at(&self, at: usize) -> Option<(Room, Chosen)> {
        let (room, chosen) = self.rooms.get(at)?.clone();
        let counted = trusted_count(&self.facts, at);
        Some((room, Chosen { counted, ..chosen }))
    }
}

/// A room's encryption as the core names it.
fn encryption(state: &EncryptionState) -> RoomEncryption {
    if state.is_unknown() {
        RoomEncryption::Unknown
    } else if state.is_encrypted() {
        RoomEncryption::Encrypted
    } else {
        RoomEncryption::NotEncrypted
    }
}

impl Looks {
    pub(super) fn new(watch: Arc<Watch>, late: mpsc::UnboundedSender<Waits>) -> Self {
        Self {
            watch,
            late,
            queue: VecDeque::new(),
            ended: HashMap::new(),
        }
    }

    /// Whether no room is left to look through.
    pub(super) fn idle(&self) -> bool {
        self.queue.is_empty()
    }

    fn tell(&self, event: LookEvent) {
        let _sent = self.watch.events.send(AccountEvent::Looks(event));
    }

    /// Takes in what is asked.
    pub(super) async fn hear(&mut self, ask: LookAsk) {
        match ask {
            LookAsk::Start(newest) => self.start(&newest).await,
            LookAsk::Further(ask) => self.further(ask).await,
        }
        self.tell(LookEvent::Waiting(self.queue.len()));
    }

    /// Chooses the rooms to look through after a start (IB-15).
    async fn start(&mut self, newest: &HashMap<OwnedRoomId, OwnedEventId>) {
        let rooms = self.rooms(newest).await;
        let answer = to_look(&rooms.facts);
        for at in answer.now {
            if let Some((room, chosen)) = rooms.at(at) {
                let mut walk = Walk::new(room, chosen, LOOK_REQUESTS, threaded(&self.watch));
                walk.stays = true;
                self.queue.push_back(walk);
            }
        }
        for at in answer.left {
            if let Some((room, _)) = rooms.at(at) {
                self.tell(LookEvent::Looked {
                    room: self.watch.keys.room(room.room_id()),
                    further: Some(rooms.from.get(at).copied().unwrap_or(0)),
                });
            }
        }
    }

    /// Goes on with a room's look, or starts one, for the user.
    async fn further(&mut self, ask: LookFurther) {
        let LookFurther { room, done } = ask;
        // It was cancelled before the account could take it up.
        if done.as_ref().is_some_and(oneshot::Sender::is_closed) {
            return;
        }
        let id = self.watch.keys.room_id(room);
        let Some(room) = id.and_then(|id| self.watch.client.get_room(&id)) else {
            return;
        };
        let of_room = |walk: &Walk| walk.room.room_id() == room.room_id();
        let queued = self.queue.iter().position(of_room);
        let queued = queued.and_then(|at| self.queue.remove(at));
        let mut walk = if let Some(walk) = queued {
            walk
        } else if let Some(mut walk) = self.ended.remove(room.room_id()) {
            walk.look.requests = 0;
            walk.stays = false;
            walk.budget = LOOK_FURTHER;
            walk
        } else {
            let rooms = self.alone(&room).await;
            let chosen = rooms
                .at(0)
                .map_or_else(Chosen::default, |(_, chosen)| chosen);
            Walk::new(room, chosen, LOOK_FURTHER, threaded(&self.watch))
        };
        walk.wanted(done);
        // The user waits for this one.
        self.queue.push_front(walk);
    }

    /// The account's joined rooms, the latest first, with what the core
    /// reads of each.
    async fn rooms(&self, newest: &HashMap<OwnedRoomId, OwnedEventId>) -> Rooms {
        let mut rooms = self.joined();
        rooms.sort_by_cached_key(|room| std::cmp::Reverse(room.latest_event_timestamp()));
        let rules = self.rules().await;
        let until = Instant::now() + SETTLE;
        let mut read = Rooms::default();
        for room in rooms {
            let expected = newest.get(room.room_id());
            self.read(&mut read, room, rules.as_ref(), expected, until)
                .await;
        }
        read
    }

    /// One room, with what the core reads of it, and after it one place for
    /// all others. Of those the core asks only whether the homeserver counts
    /// anything in any ([`trusted_count`]), so that looking through many rooms
    /// one after another does not read all of them for each.
    async fn alone(&self, room: &Room) -> Rooms {
        let rules = self.rules().await;
        let mut read = Rooms::default();
        self.read(
            &mut read,
            room.clone(),
            rules.as_ref(),
            None,
            Instant::now(),
        )
        .await;
        let (mut counted, mut mentions) = (0_u64, 0_u64);
        for other in self.joined() {
            let counts = other.unread_notification_counts();
            counted = counted.max(counts.notification_count);
            mentions = mentions.max(counts.highlight_count);
        }
        read.facts.push(LookRoom {
            muted: false,
            level: None,
            homeserver: None,
            beyond_mentions: false,
            encrypted: false,
            newest: None,
            counted,
            mentions,
        });
        read
    }

    /// The rooms the account is in that hold messages.
    fn joined(&self) -> Vec<Room> {
        let mut rooms = self.watch.client.joined_rooms();
        rooms.retain(|room| !room.is_space());
        rooms
    }

    /// The account's push rules, where they can be read.
    async fn rules(&self) -> Option<Rules> {
        let rules = self.watch.client.account().push_rules().await.ok();
        rules.map(Rules::new)
    }

    /// Adds `room` to those read.
    async fn read(
        &self,
        read: &mut Rooms,
        room: Room,
        rules: Option<&Rules>,
        expected: Option<&OwnedEventId>,
        until: Instant,
    ) {
        let watch = &self.watch;
        let level = watch.levels.of(&room).await.map(|room| room.level);
        let settings =
            notify::settings_of(&watch.client, watch.acct, watch.lookups.as_ref(), &room);
        let settings = settings.await.ok();
        let key = watch.keys.room(room.room_id());
        let threads = thread_rules_apply(true, watch.threads.room(key), watch.threads.get());
        // Settings that cannot be read say too little of the threads.
        let how = match (rules, &settings) {
            (Some(rules), Some(read)) => rules.counted(
                room.room_id(),
                room.joined_members_count(),
                threads.then_some(read.as_read.threads_notify),
            ),
            _ => counts::UNREADABLE,
        };
        let held = match &watch.quiet {
            Some(quiet) => quiet.holds(room.room_id()).await,
            None => false,
        };
        let state = room.encryption_state();
        // The counts last: a receipt or a message that comes meanwhile
        // then makes the look go on, not stop.
        let named = Receipts::load(&room, None).await.outside_threads();
        let last = self.newest(&room, expected, until).await;
        let counts = room.unread_notification_counts();
        read.from.push(last.at);
        let chosen = Chosen {
            newest: last.id,
            named,
            counted: None,
        };
        read.rooms.push((room, chosen));
        read.facts.push(LookRoom {
            muted: held,
            level,
            homeserver: how.homeserver,
            beyond_mentions: how.beyond_mentions,
            encrypted: counts_as_encrypted(encryption(&state), false),
            newest: last.walked,
            counted: counts.notification_count,
            mentions: counts.highlight_count,
        });
    }

    /// The newest event of a room, once the cache holds the one `expected`.
    async fn newest(&self, room: &Room, expected: Option<&OwnedEventId>, until: Instant) -> Last {
        let mut last = Last {
            id: expected.cloned(),
            ..Last::default()
        };
        let Some(caches) = self.watch.client.event_cache() else {
            return last;
        };
        let Ok((cache, _keep)) = caches.room(room.room_id()).await else {
            return last;
        };
        let here = match expected {
            Some(event) => settled(&cache, event, until).await,
            None => true,
        };
        let held = cache.events().await.ok().and_then(|mut held| held.pop());
        let Some(held) = held else { return last };
        if let Some(met) = Met::of(room, &cache, held, threaded(&self.watch)).await {
            last.at = met.at;
            if here {
                last.id = Some(met.id.clone());
                let receipts = Receipts::load(room, met.root.clone()).await;
                last.walked = walked(&[met], &receipts).pop();
            }
        }
        last
    }

    /// One step of the first look: what the cache holds, or one request. Then
    /// what comes next is the core's answer (IB-18).
    pub(super) async fn step(&mut self) {
        let Some(mut walk) = self.queue.pop_front() else {
            return;
        };
        // A cancel lets the request under way finish, and asks nothing more.
        let next = match walk.given_up() {
            Some(next) => next,
            None => {
                walk.step(&self.watch, &self.late).await;
                look_on(walk.look)
            }
        };
        if next == LookNext::Ask {
            self.queue.push_front(walk);
            return;
        }
        let further = next == LookNext::Further;
        let room = self.watch.keys.room(walk.room.room_id());
        let failed = walk.look.failed;
        let Cause { why, status, code } = walk.failure;
        log_events::ended!(
            !failed, debug | warn,
            name: log_events::ACCOUNT_LOOKED,
            room = room.0,
            found = walk.look.found,
            requests = walk.look.requests,
            failed,
            further,
            why,
            status,
            code
        );
        self.tell(LookEvent::Looked {
            room,
            further: further.then(|| walk.from()),
        });
        for done in walk.waiting.drain(..) {
            // A failed request is no matter where nothing was left to ask for.
            let failed = failed && further;
            let _gone = done.send(LookEnd { further, failed });
        }
        if further {
            self.ended.insert(walk.room.room_id().to_owned(), walk);
        }
        self.tell(LookEvent::Waiting(self.queue.len()));
    }
}
