// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What one account of a profile has read counts as read in the profile's
//! other accounts that are in the same room
//! ([D1249](../../../../docs/architecture.md#decision-records);
//! [verification.md §119](../../../../docs/verification.md#119-read-receipts-kept-here)).
//!
//! An account whose own receipt is heard, from this device or another one,
//! says which events it holds up to there ([`ReadThere`]). The window hands
//! that to the accounts of its profile, in memory alone. Each of them goes
//! through its own events after what it has read, asks the core how many of
//! them count (`kyubi_core::read_together`, RR-17, RR-18), and keeps the last
//! as read on this computer, as an account does that sends no receipts
//! (`super::own_reads`, D522). So nothing it stores names another account, and
//! no time and no order but its own is gone by.
//!
//! The same message can reach the second account later than the first one's
//! receipt. So what was handed over is kept for a while, and looked at again
//! whenever the account's event cache of the room changes.
//!
//! Nothing is sent, unless `notifications.messages.read_together` is `private`. Then the
//! account's homeserver is told by a private receipt, after the wait that the
//! window drew for it (D11), and only where the account sends receipts at all
//! (SA-9, WA-2).

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use kyubi_core::read_together::{After, Together, caught_up, follows};
use kyubi_core::send::ReceiptGoes;
use matrix_sdk::deserialized_responses::TimelineEvent;
use matrix_sdk::event_cache::{EventCache, RoomEventCacheGenericUpdate};
use matrix_sdk::ruma::api::client::receipt::create_receipt::{self, v3::ReceiptType as SentType};
use matrix_sdk::ruma::events::receipt::{ReceiptThread, ReceiptType};
use matrix_sdk::ruma::{EventId, OwnedEventId, OwnedRoomId, OwnedUserId};
use matrix_sdk::{Client, Room, RoomState};
use tokio::sync::{broadcast, mpsc};
use tokio::time::Instant;

use super::mark_read::thread_root;
use super::moderation::once;
use super::notify::ProfileIds;
use super::own_reads::{self, KeptNews};
use super::room_settings::{self, LookupFor, RoomSettingsLookups};
use crate::fault::{self, Cause};
use crate::log_events;

/// The setting that says what reading in one account does in the others.
const SETTING: &str = "notifications.messages.read_together";

/// At most as many events are named to the other accounts, the newest.
const EVENTS: usize = 1_000;

/// Of so many rooms and threads, the latest, an account keeps what the others
/// have read.
const PLACES: usize = 64;

/// The types of the account's receipts that its homeserver has.
const SENT: [ReceiptType; 2] = [ReceiptType::Read, ReceiptType::ReadPrivate];

/// A room without its threads, or one of its threads.
#[derive(Clone, PartialEq, Eq, Hash)]
pub(super) struct Part {
    room: OwnedRoomId,
    root: Option<OwnedEventId>,
}

/// What an account has read of a room or of a thread: the events it holds up to
/// there. It stays in memory, and prints nothing of itself.
#[derive(Clone)]
pub struct ReadThere(Arc<(Part, HashSet<OwnedEventId>)>);

impl ReadThere {
    /// What says nothing, for a test of who is handed it.
    #[doc(hidden)]
    #[must_use]
    pub fn of_nothing() -> Self {
        let part = Part {
            room: matrix_sdk::ruma::room_id!("!nothing:invalid").to_owned(),
            root: None,
        };
        Self(Arc::new((part, HashSet::new())))
    }

    /// Whether it is of the same room or thread as `other` and holds all that
    /// `other` does, which it then takes the place of.
    #[must_use]
    pub fn says_more(&self, other: &Self) -> bool {
        self.0.0 == other.0.0 && self.0.1.is_superset(&other.0.1)
    }
}

impl std::fmt::Debug for ReadThere {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ReadThere")
            .field("events", &self.0.1.len())
            .finish_non_exhaustive()
    }
}

/// What the window hands on to an account.
#[derive(Debug)]
pub struct ReadElsewhere {
    /// What another account of the profile has read.
    pub there: ReadThere,
    /// How long a receipt waits, if one is sent.
    pub wait: Duration,
}

/// What the account has read of `thread` of `room`, as its receipt names
/// `event`; `None` where the account does not hold that event.
///
/// A message it could not decrypt was not read, and neither was one of somebody
/// it ignores: both are left out. Where the user had the account read for
/// itself only, nothing up to there is named, be it loaded then or later:
/// what it had read before for all was told when it was read.
pub async fn read_there(
    room: &Room,
    threaded: bool,
    thread: &ReceiptThread,
    event: &EventId,
    ids: &ProfileIds,
) -> Option<ReadThere> {
    let part = Part::of(room, thread)?;
    let held = own_reads::held(room, thread).await?;
    let at = held
        .iter()
        .rposition(|held| held.event_id() == Some(event))?;
    let upto = held.get(..=at)?;
    let alone = ids.alone_to(room.own_user_id(), &part);
    let from = alone
        .and_then(|alone| {
            upto.iter()
                .rposition(|held| held.event_id() == Some(&*alone))
        })
        .map_or(0, |alone| alone + 1);
    let client = room.client();
    let mut ignored: HashMap<OwnedUserId, bool> = HashMap::new();
    let mut events = HashSet::new();
    for held in upto.iter().skip(from).rev().take(EVENTS) {
        let Some(id) = held.event_id() else {
            continue;
        };
        if !part.holds(held, threaded) || held.kind.is_utd() {
            continue;
        }
        if let Some(sender) = held.sender() {
            let skip = if let Some(skip) = ignored.get(&sender) {
                *skip
            } else {
                let skip = client.is_user_ignored(&sender).await;
                ignored.insert(sender, skip);
                skip
            };
            if skip {
                continue;
            }
        }
        events.insert(id.to_owned());
    }
    (!events.is_empty()).then(|| ReadThere(Arc::new((part, events))))
}

/// What an account follows the others with.
pub struct Parts {
    /// The account's client.
    pub client: Client,
    /// The account's `acct-id` and its room-scope settings route.
    pub settings: Option<(String, RoomSettingsLookups)>,
    /// Whether the client has threads apart from their rooms' timelines.
    pub threaded: bool,
    /// Where receipts that are kept here are told of.
    pub news: Option<KeptNews>,
}

/// A receipt that waits for its time.
struct Owed {
    at: Instant,
    event: OwnedEventId,
}

/// What the others have read of one part.
struct Known {
    there: ReadThere,
    wait: Duration,
}

/// Follows what the other accounts of the profile read until `heard` closes.
pub async fn run(parts: Parts, mut heard: mpsc::UnboundedReceiver<ReadElsewhere>) {
    let mut changed = parts
        .client
        .event_cache()
        .map(EventCache::subscribe_to_room_generic_updates);
    let mut known: Vec<Known> = Vec::new();
    let mut owed: HashMap<Part, Owed> = HashMap::new();
    loop {
        let due = owed.values().map(|owed| owed.at).min();
        let again = tokio::select! {
            read = heard.recv() => {
                let Some(ReadElsewhere { there, wait }) = read else {
                    return;
                };
                known.retain(|known| !there.says_more(&known.there));
                if known.len() >= PLACES {
                    known.remove(0);
                }
                let room = there.0.0.room.clone();
                known.push(Known { there, wait });
                Some(room)
            }
            room = change(&mut changed) => room,
            () = due_at(due) => {
                let now = Instant::now();
                let ready: Vec<Part> = owed
                    .iter()
                    .filter(|(_, owed)| owed.at <= now)
                    .map(|(part, _)| part.clone())
                    .collect();
                for part in ready {
                    if let Some(owed) = owed.remove(&part) {
                        parts.tell(&part, &owed.event).await;
                    }
                }
                continue;
            }
        };
        // What two accounts have read of a part is looked at together. The
        // latest stands last, and its wait holds.
        let mut of: HashMap<&Part, (Vec<&ReadThere>, Duration)> = HashMap::new();
        for known in &known {
            let part = &known.there.0.0;
            // Without a name, changes were missed.
            if again.as_ref().is_none_or(|room| *room == part.room) {
                let (there, wait) = of.entry(part).or_default();
                there.push(&known.there);
                *wait = known.wait;
            }
        }
        for (part, (there, wait)) in of {
            if let Some(event) = parts.catch_up(part, &there).await {
                // One that waits already goes at its own time, and says more.
                let at = owed
                    .get(part)
                    .map_or_else(|| Instant::now() + wait, |owed| owed.at);
                owed.insert(part.clone(), Owed { at, event });
            }
        }
    }
}

/// The next room whose events changed; `None` where some were missed.
async fn change(
    updates: &mut Option<broadcast::Receiver<RoomEventCacheGenericUpdate>>,
) -> Option<OwnedRoomId> {
    use broadcast::error::RecvError;
    let Some(open) = updates else {
        return std::future::pending().await;
    };
    match open.recv().await {
        Ok(update) => Some(update.room_id),
        Err(RecvError::Lagged(_)) => None,
        Err(RecvError::Closed) => {
            *updates = None;
            std::future::pending().await
        }
    }
}

async fn due_at(at: Option<Instant>) {
    match at {
        Some(at) => tokio::time::sleep_until(at).await,
        None => std::future::pending().await,
    }
}

impl Part {
    /// What a receipt for `thread` of `room` is for; `None` for a kind of
    /// thread kyubi does not know.
    pub(super) fn of(room: &Room, thread: &ReceiptThread) -> Option<Self> {
        let root = match thread {
            ReceiptThread::Unthreaded | ReceiptThread::Main => None,
            ReceiptThread::Thread(root) => Some(root.clone()),
            _ => return None,
        };
        let room = room.room_id().to_owned();
        Some(Self { room, root })
    }

    /// Whether `event`, one of its room's or thread's cache, is read by its
    /// receipts: a reply is read by its thread's.
    fn holds(&self, event: &TimelineEvent, threaded: bool) -> bool {
        self.root.is_some() || !threaded || thread_root(event).is_none()
    }

    /// What a receipt for it is for.
    fn thread(&self, threaded: bool) -> ReceiptThread {
        match &self.root {
            Some(root) => ReceiptThread::Thread(root.clone()),
            None if threaded => ReceiptThread::Main,
            None => ReceiptThread::Unthreaded,
        }
    }
}

/// The place after the last of `events` that the account's receipts name, of
/// those types that `kinds` has: what follows is not read.
async fn after_read(
    room: &Room,
    part: &Part,
    events: &[TimelineEvent],
    kinds: &[ReceiptType],
) -> usize {
    let threads: &[ReceiptThread] = match &part.root {
        Some(root) => &[ReceiptThread::Thread(root.clone())],
        None => &[ReceiptThread::Unthreaded, ReceiptThread::Main],
    };
    let mut named = HashSet::new();
    for thread in threads {
        for kind in kinds {
            let own = room.own_user_id();
            let receipt = room.load_user_receipt(kind.clone(), thread, own).await;
            named.extend(receipt.ok().flatten().map(|(event, _)| event));
        }
    }
    let read = |event: &TimelineEvent| event.event_id().is_some_and(|id| named.contains(id));
    events.iter().rposition(read).map_or(0, |at| at + 1)
}

impl Parts {
    /// The room, while the account is in it and the user has not marked it
    /// unread by hand.
    fn room(&self, part: &Part) -> Option<Room> {
        let room = self.client.get_room(&part.room)?;
        let open = room.state() == RoomState::Joined
            && !(part.root.is_none() && room.is_marked_unread())
            // Without threads apart a reply is a message of the room.
            && (self.threaded || part.root.is_none());
        open.then_some(room)
    }

    /// What the account does now with what another one read (RR-19, RR-20).
    async fn follows(&self, room: &Room, part: &Part) -> (bool, bool) {
        let target = LookupFor::of(part.root.as_ref());
        let settings = self.settings.as_ref();
        let set = room_settings::value(&self.client, settings, room, target, SETTING).await;
        let together = match set
            .as_ref()
            .map(|set| set.as_ref().and_then(|v| v.as_str()))
        {
            // Without a route the registered default holds.
            None | Some(Some("local")) => Together::Local,
            Some(Some("private")) => Together::Private,
            _ => Together::Off,
        };
        let goes = match together {
            Together::Private => own_reads::goes(&self.client, settings, room, target).await,
            Together::Off | Together::Local => ReceiptGoes::Nowhere,
        };
        let then = follows(together, goes != ReceiptGoes::Nowhere);
        (then.counts, then.tells)
    }

    /// Counts as read here what `there` says others have read of `part`. Gives
    /// the event up to which the account's homeserver is to be told so: it is
    /// asked what it knows and not what is news here, so that a receipt that
    /// failed, or waited when the account stopped, is still owed.
    async fn catch_up(&self, part: &Part, there: &[&ReadThere]) -> Option<OwnedEventId> {
        let room = self.room(part)?;
        let thread = part.thread(self.threaded);
        let events = own_reads::held(&room, &thread).await?;
        let own = room.own_user_id();
        let facts: Vec<After> = events
            .iter()
            .map(|event| After {
                read: event
                    .event_id()
                    .is_some_and(|id| there.iter().any(|there| there.0.1.contains(id))),
                counts: own_reads::counts_as_message(event, own)
                    && part.holds(event, self.threaded),
            })
            .collect();
        let upto = |from: usize| {
            let more = caught_up(facts.get(from..)?).checked_sub(1)?;
            let event = events.get(from.checked_add(more)?)?;
            event.event_id().map(ToOwned::to_owned)
        };
        let here = upto(after_read(&room, part, &events, &own_reads::kinds()).await);
        let owed = upto(after_read(&room, part, &events, &SENT).await);
        if here.is_none() && owed.is_none() {
            return None;
        }
        let (counts, tells) = self.follows(&room, part).await;
        if !counts {
            return None;
        }
        let owed = owed.filter(|_| tells);
        let Some(event) = here else {
            return owed;
        };
        let told = self.news.as_ref();
        match own_reads::keep(&room, self.threaded, &thread, &event, told).await {
            Ok(_news) => owed,
            Err(error) => {
                let Cause { why, status, code } = fault::cause(&error);
                tracing::warn!(
                    name: log_events::ACCOUNT_READ_TOGETHER_FAILED,
                    reason = "store",
                    why,
                    status,
                    code
                );
                None
            }
        }
    }

    /// Tells the homeserver privately that `part` is read up to `event`, unless
    /// it was told as much meanwhile, or the user has changed their mind.
    async fn tell(&self, part: &Part, event: &EventId) {
        let Some(room) = self.room(part) else {
            return;
        };
        let (_, tells) = self.follows(&room, part).await;
        let thread = part.thread(self.threaded);
        let Some(events) = own_reads::held(&room, &thread).await else {
            return;
        };
        let from = after_read(&room, part, &events, &SENT).await;
        let at = events
            .iter()
            .rposition(|held| held.event_id() == Some(event));
        if !tells || at.is_none_or(|at| at < from) {
            return;
        }
        // The SDK's own call would send it again by itself, without a look at
        // the settings. One that fails is owed until the room changes.
        let id = room.room_id().to_owned();
        let mut request =
            create_receipt::v3::Request::new(id, SentType::ReadPrivate, event.to_owned());
        request.thread = thread;
        if let Err(error) = self.client.send(request).with_request_config(once()).await {
            let Cause { why, status, code } = fault::cause(&matrix_sdk::Error::from(error));
            tracing::warn!(
                name: log_events::ACCOUNT_READ_TOGETHER_FAILED,
                reason = "request",
                why,
                status,
                code
            );
        }
    }
}
