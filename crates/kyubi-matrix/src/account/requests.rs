// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Requests to join, both ways
//! ([D741, D742](../../../../docs/architecture.md#decision-records)).
//!
//! **Those of others.** For each joined room that takes requests and where
//! this account may answer them, the people who ask are read from the
//! account's own homeserver (`GET /rooms/{roomId}/members?membership=knock`,
//! inventory row 64): once the room list is complete after a start, and
//! again after a change there that the sync tells of. How long a room waits
//! between two reads (`read_wait`), whom the account is told of
//! (`listing`), who is listed where many ask (`newest`) and what is drawn of
//! a reason (`shown_reason`) are the core's (`kyubi_core::knocking`). The
//! store is not asked for the list, since it can lack members' changes
//! (B410). The window gets [`RoomRequests`], and decides there with the
//! core's `Watch` whether to notify.
//!
//! **The account's own.** A room the account has asked to join is
//! remembered, and when a sync changes the account's membership of it, the
//! core's `outcome` says what that means and the window is told
//! ([`Answered`]). A sync can fail to bring that: a homeserver tells a new
//! connection nothing of a room the account is out of. So while a request
//! waits the homeserver is asked for the account's membership too, after a
//! start, a while after asking and once an hour (inventory row 62).
//!
//! Names, user IDs and reasons are other people's text and are in no log.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::time::Duration;

use kyubi_core::knocking::{
    Listing, MOST_SEEN, Outcome, listing, newest, outcome, read_wait, shown_reason,
};
use kyubi_core::moderation::{Act, Person as Asking, Power};
use kyubi_core::notify::NotifySettings;
use kyubi_core::quiet::QuietHours;
use kyubi_core::room_list::Membership;
use matrix_sdk::config::RequestConfig;
use matrix_sdk::event_handler::EventHandlerHandle;
use matrix_sdk::ruma::api::client::membership::get_member_events;
use matrix_sdk::ruma::events::room::join_rules::SyncRoomJoinRulesEvent;
use matrix_sdk::ruma::events::room::member::{
    MembershipState, RoomMemberEvent, SyncRoomMemberEvent,
};
use matrix_sdk::ruma::events::room::power_levels::SyncRoomPowerLevelsEvent;
use matrix_sdk::ruma::room::JoinRule;
use matrix_sdk::ruma::{OwnedMxcUri, OwnedRoomId, OwnedUserId};
use matrix_sdk::sync::RoomUpdates;
use matrix_sdk::{Client, Room, RoomState};
use tokio::sync::{broadcast, mpsc};
use tokio::task::JoinHandle;
use tokio::time::Instant;
use tracing::Instrument as _;

use super::actor::{AccountEvent, membership};
use super::knocking;
use super::membership::note_state;
use super::moderation::{Rights, Standing};
use super::notify::{ProfileIds, not_after_now, settings_of};
use super::read_only::ReadOnly;
use super::room_settings::{self, RoomSettingsLookups};
use super::rows::{Keys, Person, RoomKey};
use crate::fault::{self, Cause};
use crate::log_events;
use crate::storage::AcctId;

/// Somebody who asks to join a room.
#[derive(Clone, PartialEq, Eq)]
pub struct Request {
    /// Who.
    pub person: Person,
    /// The profile's number for them, the same for each of its accounts.
    pub shared: u64,
    /// Their reason, as far as it is shown; `None` where they gave none.
    /// Text a stranger wrote.
    pub reason: Option<String>,
    /// Whether the reason goes on after that.
    pub cut: bool,
    /// When they asked, in milliseconds since the Unix epoch, as their
    /// server says and never later than now.
    pub at: u64,
    /// Whether the account is notified of them, and not only shown them.
    pub told: bool,
    /// Whether the account may let them in.
    pub lets_in: bool,
    /// Whether it may turn them down.
    pub turns_down: bool,
    /// Whether it may ban them.
    pub bans: bool,
}

impl std::fmt::Debug for Request {
    /// Without who and why.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Request")
            .field("told", &self.told)
            .field("lets_in", &self.lets_in)
            .field("turns_down", &self.turns_down)
            .field("bans", &self.bans)
            .finish_non_exhaustive()
    }
}

/// The settings a notification of a room's requests is decided with.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Notices {
    /// The room's notification settings (NT-12).
    pub settings: NotifySettings,
    /// Its quiet hours (D341).
    pub hours: QuietHours,
    /// `notifications.messages.requests` for the room (D1248).
    pub wanted: bool,
}

/// The requests to join one room that this account may answer.
#[derive(Clone, PartialEq, Eq)]
pub struct RoomRequests {
    /// The room.
    pub room: RoomKey,
    /// The profile's number for the room, the same for each of its
    /// accounts.
    pub shared: u64,
    /// Those listed, the newest first.
    pub people: Vec<Request>,
    /// The profile's numbers for those the account is notified of, the
    /// newest first: also those that are not listed, so that nobody the
    /// start found is taken for new when they come onto the list. At most
    /// as many as the core's `Watch` remembers.
    pub told: Vec<u64>,
    /// How many ask, those that are not listed included.
    pub total: usize,
    /// Whether this is the list the account's start found.
    pub start: bool,
    /// What a notification is decided with; `None` where a setting could
    /// not be read.
    pub notices: Option<Notices>,
}

impl std::fmt::Debug for RoomRequests {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RoomRequests")
            .field("room", &self.room)
            .field("listed", &self.people.len())
            .field("total", &self.total)
            .field("start", &self.start)
            .finish_non_exhaustive()
    }
}

/// What became of this account's own request to join a room.
#[derive(Clone, PartialEq, Eq)]
pub struct Answered {
    /// The room.
    pub room: RoomKey,
    /// What became of it.
    pub outcome: Outcome,
    /// The reason that came with a refusal or a ban, as far as it is shown.
    /// Text another person wrote.
    pub reason: Option<String>,
}

impl std::fmt::Debug for Answered {
    /// Without the reason.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Answered")
            .field("room", &self.room)
            .field("outcome", &outcome_name(self.outcome))
            .finish_non_exhaustive()
    }
}

/// An outcome as a written-out word, for the log outline and snapshots.
#[must_use]
pub const fn outcome_name(outcome: Outcome) -> &'static str {
    match outcome {
        Outcome::LetIn => "let_in",
        Outcome::Joined => "joined",
        Outcome::TurnedDown => "turned_down",
        Outcome::Banned => "banned",
        Outcome::Withdrawn => "withdrawn",
        Outcome::Ended => "ended",
    }
}

/// What reaches the task.
enum Heard {
    /// The room list is complete after the start.
    Loaded,
    /// Something changed in a room that may change its list. `asks` says
    /// that somebody asked to join, or that the room's rules or powers
    /// changed; otherwise the change matters only where a list was read.
    Changed { room: OwnedRoomId, asks: bool },
    /// This account asked to join a room.
    Asked(OwnedRoomId),
    /// This account withdrew its request.
    Withdrawn(OwnedRoomId),
    /// A setting changed: a room may be read-only now, or no more.
    Settings,
}

/// What the task needs.
pub(super) struct Parts {
    pub(super) acct: AcctId,
    pub(super) client: Client,
    pub(super) keys: Keys,
    /// The profile's numbers; `None` leaves the account's own.
    pub(super) ids: Option<ProfileIds>,
    pub(super) lookups: Option<RoomSettingsLookups>,
    pub(super) read_only: ReadOnly,
    pub(super) events: mpsc::UnboundedSender<AccountEvent>,
}

/// The way to the task that follows requests to join.
pub(super) struct Requests {
    heard: mpsc::UnboundedSender<Heard>,
    keys: Keys,
    task: JoinHandle<()>,
}

/// Tells the task of requests to join that this account made or took back.
#[derive(Clone)]
pub(super) struct Own {
    heard: mpsc::UnboundedSender<Heard>,
    keys: Keys,
}

impl Own {
    /// The account asked to join `room`.
    pub(super) fn asked(&self, room: RoomKey) {
        if let Some(id) = self.keys.room_id(room) {
            let _gone = self.heard.send(Heard::Asked(id));
        }
    }

    /// The account withdrew its request to join `room`.
    pub(super) fn withdrew(&self, room: RoomKey) {
        if let Some(id) = self.keys.room_id(room) {
            let _gone = self.heard.send(Heard::Withdrawn(id));
        }
    }
}

impl Requests {
    /// Starts the task, before the account's sync starts, and gives the
    /// event handlers it registered.
    pub(super) fn start(parts: Parts) -> (Self, Vec<EventHandlerHandle>) {
        let (heard, rx) = mpsc::unbounded_channel();
        let handlers = hear(&parts.client, &heard);
        let updates = parts.client.subscribe_to_all_room_updates();
        let keys = parts.keys.clone();
        let task = tokio::spawn(follow(parts, rx, updates).in_current_span());
        (Self { heard, keys, task }, handlers)
    }

    /// The room list is complete for this run.
    pub(super) fn loaded(&self) {
        let _gone = self.heard.send(Heard::Loaded);
    }

    /// A setting of the account or of one of its rooms changed.
    pub(super) fn settings_changed(&self) {
        let _gone = self.heard.send(Heard::Settings);
    }

    /// The way to tell of the account's own requests.
    pub(super) fn own(&self) -> Own {
        Own {
            heard: self.heard.clone(),
            keys: self.keys.clone(),
        }
    }

    /// Ends the task.
    pub(super) fn stop(&self) {
        self.task.abort();
    }
}

/// Registers what the sync tells of a joined room's members, powers and join
/// rule.
fn hear(client: &Client, heard: &mpsc::UnboundedSender<Heard>) -> Vec<EventHandlerHandle> {
    let (members, powers, rules) = (heard.clone(), heard.clone(), heard.clone());
    let changed = |to: &mpsc::UnboundedSender<Heard>, room: &Room, asks: bool| {
        let _gone = to.send(Heard::Changed {
            room: room.room_id().to_owned(),
            asks,
        });
    };
    vec![
        client.add_event_handler(move |event: SyncRoomMemberEvent, room: Room| {
            let own = event.state_key() == room.own_user_id();
            let asks = own || *event.membership() == MembershipState::Knock;
            changed(&members, &room, asks);
            std::future::ready(())
        }),
        client.add_event_handler(move |_: SyncRoomPowerLevelsEvent, room: Room| {
            changed(&powers, &room, true);
            std::future::ready(())
        }),
        client.add_event_handler(move |_: SyncRoomJoinRulesEvent, room: Room| {
            changed(&rules, &room, true);
            std::future::ready(())
        }),
    ]
}

/// How a room's list stands.
#[derive(Clone, Copy, Default)]
struct Kept {
    /// When it was last read, on the task's clock.
    read: Option<u64>,
    /// When it is read next, if it is.
    due: Option<u64>,
    /// Whether the next read is the start's.
    start: bool,
    /// Whether the room's list was read from the homeserver: only then does
    /// any change of its members matter.
    followed: bool,
    /// Whether the window was given somebody.
    shown: bool,
    /// How many reads failed one after another.
    failed: u32,
}

/// What a read of a room gave.
enum Read {
    /// The room takes no requests, or the account may answer none.
    Nothing,
    /// The list.
    List(Box<RoomRequests>),
    /// The homeserver did not give it.
    Failed,
}

/// What somebody's request to join says, other people's text all of it.
#[derive(Default)]
struct Said {
    name: Option<String>,
    avatar: Option<OwnedMxcUri>,
    reason: Option<String>,
}

/// How long the homeserver has for one list.
const READ_WAITS: Duration = Duration::from_secs(60);

/// How long a read that failed waits for the next try, doubled for each
/// failure up to [`LONGEST_WAIT_MS`].
const RETRY_MS: u64 = 30_000;

/// The longest wait after failed reads.
const LONGEST_WAIT_MS: u64 = 900_000;

/// How long to wait after `failed` failures one after another.
fn retry_wait(failed: u32) -> u64 {
    RETRY_MS
        .saturating_mul(1 << failed.saturating_sub(1).min(10))
        .min(LONGEST_WAIT_MS)
}

/// How long after the account asked to join the homeserver is asked what
/// became of it, since an answer that came before the sync told of the
/// request may never be told.
const SOON_MS: u64 = 10_000;

/// How long after the homeserver first says that a request is over it is
/// asked again. The sync says more, who ended it and why, but may be late:
/// tuwunel 2.1.0 holds such an answer back until the sync request it belongs
/// to runs out, 30 s (seen on 2026-12-23).
const DOUBT_MS: u64 = if cfg!(test) { 300 } else { 45_000 };

/// How long between two looks at all requests that wait.
const LATER_MS: u64 = 3_600_000;

/// The account's own requests to join, and when the homeserver is next
/// asked about them.
#[derive(Default)]
struct Mine {
    /// The rooms it asks to join, those of an earlier run too.
    rooms: HashSet<OwnedRoomId>,
    /// Those the homeserver said are over, which no sync has told of, and
    /// when it first said so.
    doubted: HashMap<OwnedRoomId, u64>,
    /// Those asked for here, which no sync has told of yet.
    untold: HashSet<OwnedRoomId>,
    /// Those to be asked about before the next look at all of them.
    soon: HashSet<OwnedRoomId>,
    /// When it is asked about those next.
    look: Option<u64>,
    /// When it is asked about all of them next.
    look_at_all: Option<u64>,
}

impl Mine {
    /// Has the homeserver asked about `room` `after` that time, or sooner
    /// where such a look is planned.
    fn look_at(&mut self, room: OwnedRoomId, now: u64, after: u64) {
        self.soon.insert(room);
        let then = now.saturating_add(after);
        self.look = Some(self.look.map_or(then, |look| look.min(then)));
    }

    /// The rooms to ask about now.
    fn due(&mut self, now: u64) -> Vec<OwnedRoomId> {
        self.look = None;
        let soon = std::mem::take(&mut self.soon);
        if self.look_at_all.is_some_and(|at| at <= now) {
            self.look_at_all = Some(now.saturating_add(LATER_MS));
            return self.rooms.iter().cloned().collect();
        }
        self.rooms.intersection(&soon).cloned().collect()
    }

    /// The homeserver says that the request to join `room` is over. Whether
    /// it said so [`DOUBT_MS`] ago already; until then it is asked again
    /// when that time is up, whatever looks come in between.
    fn is_over(&mut self, room: &OwnedRoomId, now: u64) -> bool {
        let since = *self.doubted.entry(room.clone()).or_insert(now);
        let left = DOUBT_MS.saturating_sub(now.saturating_sub(since));
        if left > 0 {
            self.look_at(room.clone(), now, left);
        }
        left == 0
    }

    fn done(&mut self, room: &OwnedRoomId) {
        self.rooms.remove(room);
        self.doubted.remove(room);
        self.untold.remove(room);
        self.soon.remove(room);
    }
}

/// Sleeps until `due`, by `clock`, or for ever.
async fn until(clock: Instant, due: Option<u64>) {
    match due {
        Some(at) => tokio::time::sleep_until(clock + Duration::from_millis(at)).await,
        None => std::future::pending().await,
    }
}

/// Follows the requests until the window is gone.
async fn follow(
    parts: Parts,
    mut heard: mpsc::UnboundedReceiver<Heard>,
    mut updates: broadcast::Receiver<RoomUpdates>,
) {
    use broadcast::error::RecvError;
    let clock = Instant::now();
    let now = || u64::try_from(clock.elapsed().as_millis()).unwrap_or(u64::MAX);
    let mut rooms: HashMap<OwnedRoomId, Kept> = HashMap::new();
    let mut loaded = false;
    let mut mine = Mine {
        rooms: parts
            .client
            .rooms()
            .iter()
            .filter(|room| room.state() == RoomState::Knocked)
            .map(|room| room.room_id().to_owned())
            .collect(),
        ..Mine::default()
    };
    while !parts.events.is_closed() {
        let next = rooms
            .iter()
            .filter_map(|(room, kept)| Some((kept.due?, room.clone())))
            .min();
        let due = until(clock, next.as_ref().map(|(at, _)| *at));
        let look = mine.look.into_iter().chain(mine.look_at_all).min();
        tokio::select! {
            biased;
            update = updates.recv() => match update {
                Ok(update) => {
                    settle(&parts, &mut mine, &update).await;
                    for (room, joined) in &update.joined {
                        // Changes may be missing from such an answer.
                        if joined.timeline.limited {
                            change(&mut rooms, room, false, loaded, now());
                        }
                    }
                }
                Err(RecvError::Lagged(_)) => {
                    let all: Vec<_> = mine.rooms.iter().cloned().collect();
                    settle_these(&parts, &mut mine, all).await;
                    for room in rooms.keys().cloned().collect::<Vec<_>>() {
                        change(&mut rooms, &room, false, loaded, now());
                    }
                }
                Err(RecvError::Closed) => return,
            },
            next = heard.recv() => match next {
                None => return,
                Some(Heard::Loaded) => {
                    loaded = true;
                    mine.look_at_all = Some(now());
                    for room in parts.client.joined_rooms() {
                        let kept = rooms.entry(room.room_id().to_owned()).or_default();
                        kept.due = Some(now());
                        kept.start = true;
                    }
                }
                Some(Heard::Changed { room, asks }) => {
                    change(&mut rooms, &room, asks, loaded, now());
                }
                Some(Heard::Asked(room)) => {
                    mine.doubted.remove(&room);
                    // The sync can be faster than the answer to the request.
                    if mine.rooms.insert(room.clone()) {
                        mine.untold.insert(room.clone());
                    }
                    mine.look_at(room, now(), SOON_MS);
                }
                Some(Heard::Withdrawn(room)) => mine.done(&room),
                Some(Heard::Settings) if loaded => {
                    settings_changed(&parts, &mut rooms, now()).await;
                }
                Some(Heard::Settings) => {}
            },
            () = until(clock, look) => {
                look_after(&parts, &mut mine, &heard, &now).await;
            }
            () = due => {
                if let Some((_, room)) = next {
                    let mut kept = rooms.get(&room).copied().unwrap_or_default();
                    read_room(&parts, &room, &mut kept, &now).await;
                    if kept.followed || kept.shown || kept.due.is_some() {
                        rooms.insert(room, kept);
                    } else {
                        rooms.remove(&room);
                    }
                }
            }
        }
    }
}

/// Notes a change of `room`: its list is read once the core's gap since the
/// last read is over. Before the room list is complete nothing is noted,
/// since every room is read then.
fn change(
    rooms: &mut HashMap<OwnedRoomId, Kept>,
    room: &OwnedRoomId,
    asks: bool,
    loaded: bool,
    now: u64,
) {
    let followed = rooms.get(room).is_some_and(|kept| kept.followed);
    if !loaded || !(asks || followed) {
        return;
    }
    let kept = rooms.entry(room.clone()).or_default();
    if kept.due.is_none() {
        kept.due = Some(now.saturating_add(read_wait(kept.read, now)));
    }
}

/// Has those rooms read again that a changed setting made read-only, or no
/// longer so. No other room's list depends on a setting. Whoever is found
/// has asked before, so the user is not notified of them.
async fn settings_changed(parts: &Parts, rooms: &mut HashMap<OwnedRoomId, Kept>, now: u64) {
    for room in parts.client.joined_rooms() {
        let id = room.room_id().to_owned();
        let followed = rooms.get(&id).is_some_and(|kept| kept.followed);
        if (followed || takes_requests(&parts.client, &id))
            && parts.read_only.holds(&room).await == followed
        {
            let kept = rooms.entry(id).or_default();
            kept.due = Some(now);
            kept.start = true;
        }
    }
}

/// Reads `room`'s list and hands it to the window.
async fn read_room(parts: &Parts, room: &OwnedRoomId, kept: &mut Kept, now: &impl Fn() -> u64) {
    kept.due = None;
    let list = match read(parts, room, kept.start, kept.followed).await {
        Read::Failed => {
            kept.failed = kept.failed.saturating_add(1);
            kept.read = Some(now());
            kept.due = Some(now().saturating_add(retry_wait(kept.failed)));
            return;
        }
        Read::Nothing => {
            kept.followed = false;
            None
        }
        Read::List(list) => {
            // Nobody is left who asked before the room stopped taking
            // requests: its members' changes matter no more.
            kept.followed = list.total > 0 || takes_requests(&parts.client, room);
            kept.read = Some(now());
            Some(*list)
        }
    };
    kept.failed = 0;
    kept.start = false;
    let shown = std::mem::replace(
        &mut kept.shown,
        list.as_ref().is_some_and(|list| list.total > 0),
    );
    let told = match list {
        // The window hears of an empty list only where it was given another.
        Some(list) if list.total > 0 || shown => list,
        None if shown => RoomRequests {
            room: parts.keys.room(room),
            shared: parts.shared_room(room),
            people: Vec::new(),
            told: Vec::new(),
            total: 0,
            start: false,
            notices: None,
        },
        _ => return,
    };
    let _gone = parts.events.send(AccountEvent::Requests(told));
}

impl Parts {
    fn shared_room(&self, room: &OwnedRoomId) -> u64 {
        self.ids
            .as_ref()
            .map_or_else(|| self.keys.room(room).0, |ids| ids.room(room))
    }

    fn shared_user(&self, user: &OwnedUserId) -> u64 {
        self.ids
            .as_ref()
            .map_or_else(|| self.keys.user(user).0, |ids| ids.user(user))
    }
}

/// Somebody anyone with any power is above: who may answer nobody like this
/// may answer no request of the room.
const LEAST: Asking = Asking {
    own: false,
    membership: Some(Membership::Knocked),
    power: Power::Level(i64::MIN),
    listed: false,
};

/// Whether the join rule of `room` takes requests.
fn takes_requests(client: &Client, room: &OwnedRoomId) -> bool {
    matches!(
        client.get_room(room).and_then(|room| room.join_rule()),
        Some(JoinRule::Knock | JoinRule::KnockRestricted(_))
    )
}

/// Whether the account may do `act` to `person`.
fn may(rights: &Rights, act: Act, person: Asking) -> bool {
    rights.judge(0, 0, act, person).is_none()
}

/// Reads who asks to join `id`, where the account may answer them.
async fn read(parts: &Parts, id: &OwnedRoomId, start: bool, followed: bool) -> Read {
    let Some(room) = parts.client.get_room(id) else {
        return Read::Nothing;
    };
    let takes = takes_requests(&parts.client, id);
    // Requests made before the rule changed still wait for an answer.
    if room.state() != RoomState::Joined || !(takes || followed) {
        return Read::Nothing;
    }
    let Ok(standing) = Standing::held(&room).await else {
        return Read::Failed;
    };
    let rights = standing.rights();
    let read_only = parts.read_only.holds(&room).await;
    let judged = |person| listing(rights.own, rights.needs, person, read_only);
    if matches!(judged(LEAST), Listing::Hidden) {
        return Read::Nothing;
    }
    let mut request = get_member_events::v3::Request::new(id.clone());
    request.membership = Some(MembershipState::Knock);
    let answer = parts
        .client
        .send(request)
        .with_request_config(RequestConfig::new().disable_retry().timeout(READ_WAITS))
        .await;
    let room_key = parts.keys.room(id);
    let answer = match answer {
        Ok(answer) => answer,
        Err(error) => {
            let Cause { why, status, code } = fault::cause(&error);
            tracing::warn!(
                name: log_events::ACCOUNT_REQUESTS_READ,
                room = room_key.0,
                ok = false,
                total = 0,
                listed = 0,
                why,
                status,
                code
            );
            return Read::Failed;
        }
    };
    // One entry a person: the answer is a list of state events, whose keys
    // differ, but nothing makes a homeserver keep to that.
    let mut asking = BTreeMap::new();
    for raw in answer.chunk {
        let Ok(event) = raw.deserialize() else {
            continue;
        };
        if *event.membership() != MembershipState::Knock {
            continue;
        }
        let person = standing.person(event.state_key(), Some(Membership::Knocked));
        let listing = judged(person);
        if !matches!(listing, Listing::Hidden) {
            let at = not_after_now(event.origin_server_ts().0.into());
            // A request whose text a moderator deleted still waits.
            let said = match &event {
                RoomMemberEvent::Original(event) => Said {
                    name: event.content.displayname.clone(),
                    avatar: event.content.avatar_url.clone(),
                    reason: event.content.reason.clone(),
                },
                RoomMemberEvent::Redacted(_) => Said::default(),
            };
            asking.insert(event.state_key().clone(), (at, person, listing, said));
        }
    }
    let mut asking: Vec<_> = asking.into_iter().map(Some).collect();
    let times: Vec<u64> = asking.iter().flatten().map(|(_, (at, ..))| *at).collect();
    let mut told: Vec<(u64, &OwnedUserId)> = asking
        .iter()
        .flatten()
        .filter(|(_, (_, _, listing, _))| matches!(listing, Listing::Told))
        .map(|(user, (at, ..))| (*at, user))
        .collect();
    told.sort_unstable_by(|a, b| b.cmp(a));
    told.truncate(MOST_SEEN);
    // Only those get a number, which the profile keeps while it runs.
    let told: Vec<u64> = told
        .into_iter()
        .map(|(_, user)| parts.shared_user(user))
        .collect();
    let people: Vec<Request> = newest(&times)
        .into_iter()
        .filter_map(|n| asking.get_mut(n)?.take())
        .map(|(user, (at, person, listing, said))| {
            let reason = said.reason.as_deref().and_then(shown_reason);
            Request {
                shared: parts.shared_user(&user),
                person: Person::new(&parts.keys, &user, said.name, said.avatar.as_deref()),
                cut: reason.as_ref().is_some_and(|reason| reason.cut),
                reason: reason.map(|reason| reason.text),
                at,
                told: matches!(listing, Listing::Told),
                lets_in: may(&rights, Act::Invite, person),
                turns_down: may(&rights, Act::Remove, person),
                bans: may(&rights, Act::Ban, person),
            }
        })
        .collect();
    tracing::debug!(
        name: log_events::ACCOUNT_REQUESTS_READ,
        room = room_key.0,
        ok = true,
        total = times.len(),
        listed = people.len(),
        why = None::<&'static str>,
        status = None::<u16>,
        code = None::<&'static str>
    );
    let notices = settings_of(&parts.client, parts.acct, parts.lookups.as_ref(), &room)
        .await
        .ok()
        .zip(wanted(parts, &room).await)
        .map(|(read, wanted)| Notices {
            settings: read.as_read.settings,
            hours: read.hours,
            wanted,
        });
    Read::List(Box::new(RoomRequests {
        room: parts.keys.room(id),
        shared: parts.shared_room(id),
        people,
        told,
        total: times.len(),
        start,
        notices,
    }))
}

/// `notifications.messages.requests` for `room`; `None` where it could not be read.
async fn wanted(parts: &Parts, room: &Room) -> Option<bool> {
    let Some(lookups) = &parts.lookups else {
        return Some(true);
    };
    let inputs = room_settings::read_inputs(&parts.client, room).await;
    let keys = ["notifications.messages.requests".to_owned()];
    let answer = lookups.ask(&parts.acct.to_string(), &inputs, &keys).await?;
    answer.first()?.as_ref()?.as_bool()
}

/// Says what became of this account's requests in the rooms `update`
/// changes, and notes those it made on another device.
async fn settle(parts: &Parts, mine: &mut Mine, update: &RoomUpdates) {
    for room in update.knocked.keys() {
        mine.untold.remove(room);
        mine.rooms.insert(room.clone());
    }
    let changed = update
        .left
        .keys()
        .chain(update.invited.keys())
        .chain(update.joined.keys())
        .filter(|room| mine.rooms.contains(*room))
        .cloned()
        .collect();
    settle_these(parts, mine, changed).await;
}

/// The client's word for a membership.
const fn state_of(membership: Membership) -> RoomState {
    match membership {
        Membership::Joined => RoomState::Joined,
        Membership::Invited => RoomState::Invited,
        Membership::Knocked => RoomState::Knocked,
        Membership::Left => RoomState::Left,
        Membership::Banned => RoomState::Banned,
    }
}

/// Asks the homeserver about the requests whose turn it is, and settles
/// those that it says are over and no sync has told of. That can be a
/// refusal of which it tells no connection, or an answer that a sync brought
/// before the reply to the request itself, which then put the request in the
/// answer's place in the store. Leaves a room alone where something came
/// meanwhile, so that no answer to an earlier request is taken for one to
/// the next.
async fn look_after(
    parts: &Parts,
    mine: &mut Mine,
    heard: &mpsc::UnboundedReceiver<Heard>,
    now: &impl Fn() -> u64,
) {
    for id in mine.due(now()) {
        let Some(room) = parts.client.get_room(&id) else {
            continue;
        };
        let held = room.state();
        // A sync brought what it is now, but for what it told of the time
        // before the request.
        if held != RoomState::Knocked && !mine.untold.contains(&id) {
            mine.doubted.remove(&id);
            continue;
        }
        let says = match knocking::now_in(&parts.client, &room).await {
            Some(Membership::Knocked) | None => {
                mine.doubted.remove(&id);
                continue;
            }
            Some(says) => says,
        };
        if !heard.is_empty() || room.state() != held {
            mine.look_at(id, now(), DOUBT_MS);
            continue;
        }
        // At first the sync may only be late.
        if !mine.is_over(&id, now()) {
            continue;
        }
        let noted = note_state(&room, |state| state == held, state_of(says)).await;
        if noted.is_ok() && room.state() == state_of(says) {
            // The event the client holds of the account is of an earlier
            // change: nothing says who ended this one.
            mine.done(&id);
            tell(parts, &id, says, (None, None));
        }
    }
}

async fn settle_these(parts: &Parts, mine: &mut Mine, changed: Vec<OwnedRoomId>) {
    for id in changed {
        let Some(room) = parts.client.get_room(&id) else {
            continue;
        };
        let now = membership(room.state());
        if now == Membership::Knocked {
            continue;
        }
        let (now, by_self, reason) = who_ended(&room, now).await;
        // A sync that knows nothing of the request yet tells of what the
        // account did before it, such as declining an invitation.
        if by_self == Some(true) && mine.untold.contains(&id) {
            continue;
        }
        mine.done(&id);
        tell(parts, &id, now, (by_self, reason));
    }
}

/// Tells the window what became of the request to join `id`, where the core
/// says that the account's membership `now`, and who changed it, are an
/// answer.
fn tell(
    parts: &Parts,
    id: &OwnedRoomId,
    now: Membership,
    (by_self, reason): (Option<bool>, Option<String>),
) {
    let Some(outcome) = outcome(Some(Membership::Knocked), Some(now), by_self) else {
        return;
    };
    let room = parts.keys.room(id);
    tracing::info!(
        name: log_events::ACCOUNT_REQUEST_ANSWERED,
        room = room.0,
        outcome = outcome_name(outcome)
    );
    let _gone = parts.events.send(AccountEvent::Answered(Answered {
        room,
        outcome,
        reason,
    }));
}

/// The account's membership after a request ended, whether this account
/// itself made the change, and the reason that came with it, from its own
/// member event. A room the client holds as left is one the account was
/// banned from where that event says so: a plain sync tells the two apart by
/// nothing else. No word on who made it where the client holds no event of
/// that change: the last it holds may be the request itself, whose sender is
/// the account.
async fn who_ended(room: &Room, now: Membership) -> (Membership, Option<bool>, Option<String>) {
    let own = room.own_user_id();
    let Ok(Some(member)) = room.get_member_no_sync(own).await else {
        return (now, None, None);
    };
    let now = match (now, member.membership()) {
        (Membership::Left | Membership::Banned, MembershipState::Ban) => Membership::Banned,
        (Membership::Left, MembershipState::Leave) => Membership::Left,
        _ => return (now, None, None),
    };
    let reason = member
        .event()
        .reason()
        .and_then(shown_reason)
        .map(|reason| reason.text);
    (now, Some(member.event().sender() == own), reason)
}

#[cfg(test)]
#[path = "requests_tests.rs"]
mod tests;
