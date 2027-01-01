// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a room's part of a sync answer left out, for the notification task
//! ([D432](../../../docs/architecture.md#decision-records);
//! [accounts-and-crypto.md, Notifications and unread counts](../../../docs/accounts-and-crypto.md#notifications-and-unread-counts)).
//!
//! The room list asks for each room's newest event only, so of several
//! messages that arrive at once the push rules see the last. Where the
//! server says that a room's part was cut short (`limited`), a task of the
//! account's own ([`ask`]) asks for the room's older messages through the
//! event cache: the request that scrolling up makes, by the account's own
//! client. Whether to ask, whether to ask again and which events were missed
//! is the core's (NT-27 to NT-29).
//!
//! Meanwhile the report loop goes on. [`Gaps`] holds back the events of the
//! rooms that wait, so that what was missed is reported first, and
//! lets them go after [`HOLD`].
//!
//! [`Known`] keeps which events the session heard of, as hashes under a key
//! of the process. No event ID, room ID or text is logged here.

use std::collections::{HashMap, VecDeque};
use std::hash::{BuildHasher as _, RandomState};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use kyubi_core::levels::Level;
use kyubi_core::notify::{FetchedEvent, GAP_EVENTS, GapFacts, NotifySession, missed_events};
use matrix_sdk::deserialized_responses::TimelineEvent;
use matrix_sdk::ruma::events::AnySyncTimelineEvent;
use matrix_sdk::ruma::events::receipt::ReceiptThread;
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{EventId, OwnedEventId, OwnedRoomId, RoomId};
use matrix_sdk::sync::RoomUpdates;
use matrix_sdk::{Client, Room};
use serde_json::Value;
use tokio::sync::mpsc;
use tokio::sync::mpsc::error::TryRecvError;
use tokio::time::Instant;

use super::late_keys::id_of;
use super::levels;
use super::look::{LookAsk, Looks, said_by};
use super::mark_read::thread_root;
use super::notify::Arrived;
use super::own_reads;
use crate::fault::{self, Cause};
use crate::log_events;

/// How long a room's newest messages wait for what was missed before them,
/// over Tor too. Then they are reported, and what was missed after them.
const HOLD: Duration = Duration::from_secs(10);

/// How many events of a room are remembered: more than the requests for one
/// gap bring, so that what was heard before is met again as known.
const REMEMBERED: usize = 256;

/// A joined room's part of a sync answer.
pub(super) struct Part {
    pub(super) room: OwnedRoomId,
    /// Whether the server left events out before these.
    cut: bool,
    /// The events, oldest first.
    events: Vec<OwnedEventId>,
    /// The `origin_server_ts` of the newest.
    newest_sent: Option<u64>,
    /// Those that the account sent and that say what it had read.
    pub(super) own: Vec<TimelineEvent>,
}

impl Part {
    /// The newest of the events.
    pub(super) fn newest(&self) -> Option<&OwnedEventId> {
        self.events.last()
    }
}

/// The parts of a sync answer that hold events. `own` is the account's user.
pub(super) fn parts(updates: RoomUpdates, own: Option<&ruma::UserId>) -> Vec<Part> {
    let joined = updates.joined.into_iter();
    joined
        .filter_map(|(room, update)| {
            let timeline = update.timeline;
            let newest_sent = sent(timeline.events.last()?);
            let said = |event: &&TimelineEvent| own.is_some_and(|own| said_by(event, own));
            let own = timeline.events.iter().filter(said).cloned().collect();
            Some(Part {
                room,
                cut: timeline.limited,
                events: timeline
                    .events
                    .iter()
                    .filter_map(TimelineEvent::event_id)
                    .map(ToOwned::to_owned)
                    .collect(),
                newest_sent,
                own,
            })
        })
        .collect()
}

/// An event's `origin_server_ts` in milliseconds since the Unix epoch.
fn sent(event: &TimelineEvent) -> Option<u64> {
    event
        .raw()
        .get_field::<u64>("origin_server_ts")
        .ok()
        .flatten()
}

/// The events the session heard of.
#[derive(Default)]
pub(super) struct Known {
    rooms: HashMap<OwnedRoomId, KnownRoom>,
    key: RandomState,
}

/// Those of one room, by their hashes.
struct KnownRoom {
    /// The first event a sync of the session brought. What lies before it is
    /// history, not something missed: the user may have joined with it.
    first: u64,
    /// The last [`REMEMBERED`], in the order the syncs brought them, with
    /// what they left out in front.
    events: VecDeque<u64>,
}

impl Known {
    fn holds(&self, room: &RoomId, event: &EventId) -> bool {
        let hash = self.key.hash_one(event);
        let room = self.rooms.get(room);
        room.is_some_and(|room| room.events.contains(&hash))
    }

    /// Whether `event` is the first the session heard of in `room`.
    fn is_first(&self, room: &RoomId, event: &EventId) -> bool {
        let hash = self.key.hash_one(event);
        self.rooms.get(room).is_some_and(|room| room.first == hash)
    }

    /// Notes an event that a sync brought, and says whether it is new.
    pub(super) fn add(&mut self, room: &RoomId, event: &EventId) -> bool {
        if self.holds(room, event) {
            return false;
        }
        let hash = self.key.hash_one(event);
        let room = self
            .rooms
            .entry(room.to_owned())
            .or_insert_with(|| KnownRoom {
                first: hash,
                events: VecDeque::new(),
            });
        if room.events.len() == REMEMBERED {
            room.events.pop_front();
        }
        room.events.push_back(hash);
        true
    }

    /// Notes an event that a sync left out.
    fn add_missed(&mut self, room: &RoomId, event: &EventId) {
        let hash = self.key.hash_one(event);
        if let Some(room) = self.rooms.get_mut(room)
            && room.events.len() < REMEMBERED
            && !room.events.contains(&hash)
        {
            room.events.push_front(hash);
        }
    }

    /// Whether a sync brought `event` with `since` or after it.
    fn is_since(&self, room: &RoomId, event: &EventId, since: &EventId) -> bool {
        let (event, since) = (self.key.hash_one(event), self.key.hash_one(since));
        self.rooms.get(room).is_some_and(|room| {
            let from = room.events.iter().skip_while(|held| **held != since);
            from.into_iter().any(|held| *held == event)
        })
    }
}

/// An event of a sync with its room, as the client's handler was given it.
pub(super) type Flagged = Box<(Arrived, Room)>;

/// A room to ask about, with what the core needs to say so when its turn
/// comes.
pub(super) struct Gap {
    room: Room,
    session: NotifySession,
    facts: GapFacts,
    /// The newest event of the part that was cut short.
    newest: OwnedEventId,
    heard: Instant,
}

/// What the task that asks found for one [`Gap`].
pub(super) struct Found {
    pub(super) room: Room,
    /// The missed events the push rules do not leave out, oldest first.
    pub(super) flagged: Vec<Arrived>,
    /// The events whose deletion was missed.
    pub(super) deleted: Vec<OwnedEventId>,
    /// The deletions that no sync brought, oldest first, those too that a
    /// receipt covers: another app that shows none sends receipts all the
    /// same (D1081).
    pub(super) deletions: Vec<Raw<AnySyncTimelineEvent>>,
    /// The missed events that the account sent itself and that say what it
    /// had read, oldest first.
    pub(super) own: Vec<TimelineEvent>,
}

/// What the report loop keeps of the gaps it asked about.
#[derive(Clone, Default)]
pub(super) struct Gaps {
    known: Arc<Mutex<Known>>,
    /// The rooms that wait for an answer, each with until when its flagged
    /// events are held back, and those events.
    waiting: HashMap<OwnedRoomId, (Instant, Vec<Flagged>)>,
}

impl Gaps {
    /// Hears a room's part of a sync answer, and gives the gap to ask about
    /// where the core says so (NT-27). `level` is the room's notification
    /// level, where it is known. Its events are known from now on.
    pub(super) fn hear(
        &mut self,
        part: &Part,
        room: Option<Room>,
        level: Option<Level>,
        session: NotifySession,
    ) -> Option<Gap> {
        let mut known = lock(&self.known);
        let facts = GapFacts {
            cut: part.cut,
            newest_sent: part.newest_sent,
            newest_known: part
                .events
                .last()
                .is_some_and(|event| known.holds(&part.room, event)),
            room_known: known.rooms.contains_key(&part.room),
            muted: level.map(|level| level == Level::Mute),
            failed_since: false,
        };
        for event in &part.events {
            known.add(&part.room, event);
        }
        drop(known);
        let room = room.filter(|_| session.asks_for_missed(facts))?;
        let newest = part.events.last()?.clone();
        let heard = Instant::now();
        self.waiting
            .entry(part.room.clone())
            .or_insert_with(|| (heard + HOLD, Vec::new()));
        Some(Gap {
            room,
            session,
            facts,
            newest,
            heard,
        })
    }

    /// Holds an event back where its room waits for an answer, or
    /// gives it back.
    pub(super) fn hold(&mut self, flagged: Flagged) -> Option<Flagged> {
        match self.waiting.get_mut(flagged.1.room_id()) {
            Some((_, held)) => {
                held.push(flagged);
                None
            }
            None => Some(flagged),
        }
    }

    /// Lets go of an event that is held back and was deleted.
    pub(super) fn deleted(&mut self, room: &RoomId, event: &EventId) {
        if let Some((_, held)) = self.waiting.get_mut(room) {
            held.retain(|held| id_of(&held.0.event).is_none_or(|id| id != *event));
        }
    }

    /// Ends the wait of a room, and gives the events that were held back.
    pub(super) fn release(&mut self, room: &RoomId) -> Vec<Flagged> {
        self.waiting
            .remove(room)
            .map_or_else(Vec::new, |(_, held)| held)
    }

    /// Whether a sync brought `event` with `since` or after it.
    pub(super) fn is_since(&self, room: &RoomId, event: &EventId, since: &EventId) -> bool {
        lock(&self.known).is_since(room, event, since)
    }

    /// Waits until a room has waited long enough, and names it. Never ends
    /// where none waits.
    pub(super) async fn overdue(&self) -> OwnedRoomId {
        let first = self.waiting.iter().min_by_key(|(_, (until, _))| *until);
        match first {
            Some((room, (until, _))) => {
                tokio::time::sleep_until(*until).await;
                room.clone()
            }
            None => std::future::pending().await,
        }
    }
}

fn lock(known: &Mutex<Known>) -> MutexGuard<'_, Known> {
    known.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Asks about the gaps, one after another in the order heard, and answers
/// each. While none waits it looks through rooms for what waited before the
/// session started, one request at a time (D434). A request that fails gives up its gap and those that waited then
/// (NT-27). There is no limit of time here: matrix-sdk 0.20.1 goes on with
/// a request that nobody waits for any more, and a second one beside it
/// would only add to it.
pub(super) async fn ask(
    client: Client,
    gaps: Gaps,
    mut asked: mpsc::UnboundedReceiver<Gap>,
    found: mpsc::UnboundedSender<Found>,
    mut looks: Looks,
    mut to_look: mpsc::UnboundedReceiver<LookAsk>,
) {
    let mut failed_at: Option<Instant> = None;
    loop {
        while let Ok(ask) = to_look.try_recv() {
            looks.hear(ask).await;
        }
        let gap = if looks.idle() {
            tokio::select! {
                biased;
                gap = asked.recv() => gap,
                Some(ask) = to_look.recv() => {
                    looks.hear(ask).await;
                    continue;
                }
            }
        } else {
            match asked.try_recv() {
                Ok(gap) => Some(gap),
                Err(TryRecvError::Empty) => {
                    looks.step().await;
                    continue;
                }
                Err(TryRecvError::Disconnected) => None,
            }
        };
        let Some(gap) = gap else { break };
        let facts = GapFacts {
            failed_since: failed_at.is_some_and(|at| at >= gap.heard),
            ..gap.facts
        };
        let mut answer = Found {
            room: gap.room,
            flagged: Vec::new(),
            deleted: Vec::new(),
            deletions: Vec::new(),
            own: Vec::new(),
        };
        if gap.session.asks_for_missed(facts) {
            let ended = search(&client, &gap.session, &gaps.known, &gap.newest, &mut answer).await;
            if ended.is_err() {
                failed_at = Some(Instant::now());
            }
            let failed = ended.is_err();
            let Cause { why, status, code } = ended.err().unwrap_or_default();
            log_events::ended!(
                !failed, debug | warn,
                name: log_events::ACCOUNT_MISSED_ASKED,
                flagged = answer.flagged.len(),
                failed,
                why,
                status,
                code
            );
        }
        if found.send(answer).is_err() {
            break;
        }
    }
}

/// Asks for what the room of `answer` missed, one request after another as
/// the core's `asks_again` says, and puts what its `missed_events` picks
/// into `answer`, also where a later request fails, which gives `None`.
async fn search(
    client: &Client,
    session: &NotifySession,
    known: &Mutex<Known>,
    newest: &EventId,
    answer: &mut Found,
) -> Result<(), Cause> {
    let caches = client.event_cache().ok_or_else(Cause::default)?;
    let (cache, _keep) = caches
        .room(answer.room.room_id())
        .await
        .map_err(|error| fault::cause(&error))?;
    let pages = cache.pagination();
    let mut covered = Covered::load(&answer.room, known, newest).await;
    let mut fetched: Vec<TimelineEvent> = Vec::new();
    let mut facts: Vec<FetchedEvent> = Vec::new();
    let mut requests = 0;
    let ended = loop {
        let page = match pages.run_backwards_once(GAP_EVENTS).await {
            Ok(page) => page,
            Err(error) => break Err(fault::cause(&error)),
        };
        requests += 1;
        let from = facts.len();
        fetched.extend(page.events);
        for event in fetched.get(from..).unwrap_or_default() {
            let known = lock(known);
            if !covered.heard_of(&known, answer.room.room_id(), event)
                && deletes(&answer.room, event.raw()).is_some()
            {
                answer.deletions.push(event.raw().clone());
            }
            facts.push(FetchedEvent {
                known: covered.covers(&known, answer.room.room_id(), event),
                sent: sent(event),
            });
        }
        let batch = facts.get(from..).unwrap_or_default();
        if !session.asks_again(batch, requests, page.reached_start) {
            break Ok(());
        }
    };
    answer.deletions.reverse();
    for at in missed_events(&facts) {
        let Some(event) = fetched.get(at) else {
            continue;
        };
        if let Some(id) = event.event_id() {
            lock(known).add_missed(answer.room.room_id(), id);
        }
        if let Some(gone) = deletes(&answer.room, event.raw()) {
            answer.deleted.push(gone);
        }
        if said_by(event, answer.room.own_user_id()) {
            answer.own.push(event.clone());
        }
        answer.flagged.extend(flagged(&answer.room, event).await);
    }
    ended
}

/// The event that `event` deletes, if it is a deletion.
pub(super) fn deletes(room: &Room, event: &Raw<AnySyncTimelineEvent>) -> Option<OwnedEventId> {
    let kind = event.get_field::<String>("type").ok().flatten()?;
    if kind != "m.room.redaction" {
        return None;
    }
    let outer = event.get_field::<OwnedEventId>("redacts").ok().flatten();
    let content = event.get_field::<Value>("content").ok().flatten();
    let inner = content
        .as_ref()
        .and_then(|content| content.get("redacts"))
        .and_then(Value::as_str)
        .and_then(|id| EventId::parse(id).ok());
    let rules = room.clone_info().room_version_rules_or_default().redaction;
    if rules.content_field_redacts {
        inner.or(outer)
    } else {
        outer.or(inner)
    }
}

/// A fetched event, if the push rules do not leave it out. matrix-sdk 0.20.1
/// does not run them on a fetched event that it could not decrypt, as it does
/// in a sync; [`levels::matches`] does.
pub(super) async fn flagged(room: &Room, event: &TimelineEvent) -> Option<Arrived> {
    let raw = event.raw();
    let matches = levels::matches(room, raw).await?;
    let decrypted = event.encryption_info().is_some();
    (!matches.left_out()).then(|| Arrived::new(raw.clone(), decrypted))
}

/// What of a room's history, read from its newest event back, was not missed:
/// what the session heard of, all that lies before the first event it heard
/// of, and what the account's own receipts cover, from any device, as its
/// store holds them.
struct Covered {
    /// Whether everything from here back was there before the first event the
    /// session heard of.
    before: bool,
    /// The events that receipts for the room with its threads name.
    whole: Vec<OwnedEventId>,
    /// Those that receipts for the room without its threads name.
    main: Vec<OwnedEventId>,
    /// Whether everything from here back is covered.
    all: bool,
    /// Whether everything is but the replies in threads.
    outside_threads: bool,
}

impl Covered {
    /// For a gap before `newest`: a receipt for it or for a later event
    /// covers the gap from its start.
    async fn load(room: &Room, known: &Mutex<Known>, newest: &EventId) -> Self {
        let mut to = [Vec::new(), Vec::new()];
        for kind in own_reads::kinds() {
            for (thread, to) in [ReceiptThread::Unthreaded, ReceiptThread::Main]
                .iter()
                .zip(&mut to)
            {
                let own = room.own_user_id();
                let held = room.load_user_receipt(kind.clone(), thread, own).await;
                to.extend(held.ok().flatten().map(|(event, _)| event));
            }
        }
        let [whole, main] = to;
        let known = lock(known);
        let later = |to: &[OwnedEventId]| {
            to.iter()
                .any(|event| known.is_since(room.room_id(), event, newest))
        };
        Self {
            before: false,
            all: later(&whole),
            outside_threads: later(&main),
            whole,
            main,
        }
    }

    /// Whether the session heard of `event`, the next one back, or the event
    /// was there before all it heard of.
    fn heard_of(&mut self, known: &Known, room: &RoomId, event: &TimelineEvent) -> bool {
        let Some(id) = event.event_id() else {
            return true;
        };
        self.before |= known.is_first(room, id);
        self.before || known.holds(room, id)
    }

    /// Whether `event`, the next one back, was not missed. An event without
    /// an ID cannot be told from another, and is not reported.
    fn covers(&mut self, known: &Known, room: &RoomId, event: &TimelineEvent) -> bool {
        let Some(id) = event.event_id() else {
            return true;
        };
        self.all |= known.is_first(room, id) || self.whole.iter().any(|read| read == id);
        self.outside_threads |= self.main.iter().any(|read| read == id);
        self.all || (self.outside_threads && thread_root(event).is_none()) || known.holds(room, id)
    }
}
