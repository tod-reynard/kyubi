// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Reading a room's last messages again when a room key comes after the
//! verification messages it opens (D395, bug B451, Q247;
//! [accounts-and-crypto.md](../../../../docs/accounts-and-crypto.md#verification)).
//!
//! matrix-sdk 0.20.1 hands a message in a room to its verification only
//! while it handles the sync response that brings the message. One that
//! comes before its key is decrypted later for the timeline alone: a flow
//! that runs stands still, and a request is never shown.
//!
//! `kyubi_core::key_verification::read_from` decides from which of the last
//! messages on the room is read again, if at all: a reading brings
//! everything after that message too, and an old request among it could
//! cancel a flow that runs. This file reads the facts it takes, keeps the
//! keys that came and carries the answer out (D15, D18).

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use futures_util::StreamExt as _;
use kyubi_core::key_verification::{FlowSeen, LateKind, LateMessage, read_from};
use matrix_sdk::Client;
use matrix_sdk::deserialized_responses::TimelineEvent;
use matrix_sdk::encryption::verification::VerificationRequest;
use matrix_sdk::ruma::events::room::message::MessageType;
use matrix_sdk::ruma::events::{AnySyncMessageLikeEvent, AnySyncTimelineEvent};
use matrix_sdk::ruma::{OwnedEventId, OwnedRoomId, RoomId, UserId};
use tokio::sync::mpsc;
use tokio::time::{Instant, sleep_until};

use super::actor::sync::AccountSync;

/// How many of a room's last messages are looked at. One that has as many
/// after it is not read again.
const LAST_MESSAGES: usize = 20;

/// When a room is looked at after a key came for it, counted from the look
/// before. The second finds a message that the room list's sync was handling
/// as the key came; the later ones one that the SDK took long to decrypt, a
/// request from a device whose keys the SDK had not fetched, and one that
/// had to wait for another flow. After ten minutes the SDK takes no request
/// (KV-18), and ends every flow.
const LOOKS: [Duration; 9] = [
    Duration::ZERO,
    Duration::from_secs(1),
    Duration::from_secs(4),
    Duration::from_secs(5),
    Duration::from_secs(10),
    Duration::from_secs(20),
    Duration::from_secs(60),
    Duration::from_secs(200),
    Duration::from_secs(300),
];

/// How many looks a room gets in which no message shows that waits for the
/// SDK or for a reading.
const LOOKS_IN_VAIN: usize = 2;

/// How long after a key came a message it opens still counts as one that
/// was there before it: long enough for the second look, and no longer,
/// since every later message of the same sender is opened by the same key.
const BEFORE_KEY: Duration = Duration::from_millis(1500);

/// The verification requests the account has seen since kyubi started. Each
/// says by itself whether it has ended, also once the SDK has forgotten it.
#[derive(Default)]
pub(super) struct Requests(Mutex<Vec<VerificationRequest>>);

impl Requests {
    /// Remembers a request the SDK holds, once.
    pub(super) fn add(&self, request: VerificationRequest) {
        let mut seen = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let known = seen.iter().any(|other| {
            other.flow_id() == request.flow_id() && other.other_user_id() == request.other_user_id()
        });
        if !known {
            seen.push(request);
        }
    }

    /// The rooms of those that run.
    fn rooms(&self) -> Vec<OwnedRoomId> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .filter(|request| !request.is_done() && !request.is_cancelled())
            .filter_map(|request| request.room_id().map(ToOwned::to_owned))
            .collect()
    }

    /// How the account stands to the flow `id` with `user`, and whether the
    /// SDK holds another with them that would make it cancel a new one.
    async fn stand(&self, client: &Client, user: &UserId, id: &str) -> (FlowSeen, bool) {
        let seen: Vec<_> = self
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .filter(|request| request.other_user_id() == user)
            .cloned()
            .collect();
        let encryption = client.encryption();
        // The SDK may have taken one that the actor has not been told of.
        let held = encryption.get_verification_request(user, id).await;
        let this = seen.iter().find(|request| request.flow_id() == id);
        let flow = match held.as_ref().or(this) {
            None => FlowSeen::Never,
            Some(request) if request.is_done() || request.is_cancelled() => FlowSeen::Ended,
            Some(_) => FlowSeen::Runs,
        };
        let mut beside = false;
        for other in seen.iter().filter(|request| request.flow_id() != id) {
            beside |= !other.is_cancelled()
                && encryption
                    .get_verification_request(user, other.flow_id())
                    .await
                    .is_some();
        }
        (flow, beside)
    }
}

/// The keys that came for one room, and when to look at it next.
#[derive(Default)]
struct Room {
    /// When the key of each session came last.
    sessions: HashMap<String, Instant>,
    /// When some were missed, so that any session may be one of them.
    missed: Option<Instant>,
    /// The messages that were there before the key that opens them.
    late: HashSet<OwnedEventId>,
    /// Those of them that a reading has brought since, when the account had
    /// their key: the SDK has had them with it.
    brought: HashSet<OwnedEventId>,
    /// How many looks it has had since the last key came.
    looks: usize,
    /// When the next is.
    at: Option<Instant>,
}

impl Room {
    /// Takes in that keys came at `at`, those of `sessions` or, if some were
    /// missed, any.
    fn keys_came(&mut self, sessions: Option<Vec<String>>, at: Instant) {
        match sessions {
            Some(sessions) => self
                .sessions
                .extend(sessions.into_iter().map(|session| (session, at))),
            None => self.missed = Some(at),
        }
        self.looks = 0;
        self.at = Some(at);
    }

    /// Notes which of `last` were there before their key: those that show
    /// right after it came, and those that are not decrypted although it is
    /// here. Whether one of the latter waits for the SDK still.
    fn note_late(&mut self, last: &[TimelineEvent], now: Instant) -> bool {
        let mut waits = false;
        for event in last {
            let (Some(session), Some(id)) = (event.kind.session_id(), event.event_id()) else {
                continue;
            };
            let came = self.sessions.get(session).copied().max(self.missed);
            let Some(came) = came else { continue };
            let encrypted = event.kind.is_utd();
            if encrypted || now.saturating_duration_since(came) <= BEFORE_KEY {
                self.late.insert(id.to_owned());
            }
            waits |= encrypted && self.sessions.contains_key(session);
        }
        waits
    }

    /// Notes what a reading of `count` messages brought: those of `before`,
    /// the last messages as they were when it was asked for, that the
    /// account could decrypt then and that are among the last `count` of
    /// `after`. A message that came meanwhile may have pushed the first ones
    /// out of the answer; they stay late, and the next look asks for them.
    fn note_brought(&mut self, before: &[TimelineEvent], after: &[TimelineEvent], count: usize) {
        let opened: HashSet<_> = before
            .iter()
            .filter(|event| !event.kind.is_utd())
            .filter_map(TimelineEvent::event_id)
            .collect();
        for id in after
            .iter()
            .rev()
            .take(count)
            .filter_map(TimelineEvent::event_id)
        {
            if opened.contains(id) {
                self.brought.insert(id.to_owned());
            }
        }
    }

    /// Counts a look and sets the next, or none when it has had them all.
    fn looked(&mut self, allowed: usize) {
        self.looks += 1;
        let next = LOOKS.get(self.looks).filter(|_| self.looks < allowed);
        self.at = next.map(|wait| Instant::now() + *wait);
    }
}

/// The keys of one room that came together: their sessions, or `None` when
/// some were missed.
type Came = (OwnedRoomId, Option<Vec<String>>, Instant);

/// Watches the room keys that come, and reads a room again when the core
/// says so, for as long as the account runs.
pub(super) async fn watch(client: Client, sync: Arc<AccountSync>, requests: Arc<Requests>) {
    // The SDK keeps the last ten arrivals for a reader, and a look can wait
    // for the network, so the keys are taken in beside the looks.
    let (came, coming) = mpsc::unbounded_channel();
    tokio::join!(
        take_in(&client, &requests, came),
        look_at_rooms(&client, &sync, &requests, coming),
    );
}

/// Passes on each room key that comes; ends when the SDK's stream does.
async fn take_in(client: &Client, requests: &Requests, came: mpsc::UnboundedSender<Came>) {
    let Some(keys) = client.encryption().room_keys_received_stream().await else {
        return;
    };
    let mut keys = std::pin::pin!(keys);
    while let Some(keys) = keys.next().await {
        let now = Instant::now();
        match keys {
            Ok(keys) => {
                let mut rooms: HashMap<OwnedRoomId, Vec<String>> = HashMap::new();
                for key in keys {
                    rooms.entry(key.room_id).or_default().push(key.session_id);
                }
                for (room, sessions) in rooms {
                    let _sent = came.send((room, Some(sessions), now));
                }
            }
            // This reader fell behind. A verification is mostly in a direct
            // room.
            Err(_lagged) => {
                let mut rooms: HashSet<_> = requests.rooms().into_iter().collect();
                let joined = client.joined_rooms().into_iter();
                let direct = joined.filter(|room| room.direct_targets_length() > 0);
                rooms.extend(direct.map(|room| room.room_id().to_owned()));
                for room in rooms {
                    let _sent = came.send((room, None, now));
                }
            }
        }
    }
}

/// Looks at each room for which a key came, as often as [`LOOKS`] says.
async fn look_at_rooms(
    client: &Client,
    sync: &AccountSync,
    requests: &Requests,
    mut coming: mpsc::UnboundedReceiver<Came>,
) {
    let mut rooms: HashMap<OwnedRoomId, Room> = HashMap::new();
    loop {
        let next = rooms
            .iter()
            .filter_map(|(id, room)| room.at.map(|at| (at, id)))
            .min();
        let next = next.map(|(at, id)| (at, id.clone()));
        let at = next.as_ref().map_or_else(Instant::now, |(at, _)| *at);
        tokio::select! {
            // Every key that has come first, so that a look knows them all.
            biased;
            came = coming.recv() => match came {
                Some((id, sessions, at)) => rooms.entry(id).or_default().keys_came(sessions, at),
                None => return,
            },
            () = sleep_until(at), if next.is_some() => {
                if let Some((_, id)) = next
                    && let Some(room) = rooms.get_mut(&id)
                {
                    look(&id, room, client, sync, requests).await;
                    if room.at.is_none() {
                        rooms.remove(&id);
                    }
                }
            }
        }
    }
}

/// Looks at a room once, and reads it again if the core says so.
async fn look(
    id: &RoomId,
    room: &mut Room,
    client: &Client,
    sync: &AccountSync,
    requests: &Requests,
) {
    let Some(last) = last_messages(client, id).await else {
        room.looked(LOOKS_IN_VAIN);
        return;
    };
    let mut waits = room.note_late(&last, Instant::now());
    let over = ended_here(&last, client.user_id());
    let mut messages = Vec::with_capacity(last.len());
    for event in &last {
        let message = facts(event, room, &over, client, requests).await;
        waits |= message.opened && message.kind != LateKind::Other;
        messages.push(message);
    }
    room.looked(if waits { LOOKS.len() } else { LOOKS_IN_VAIN });
    let Some(now_ms) = super::notify::now_ms() else {
        return;
    };
    let Some(from) = read_from(&messages, now_ms) else {
        return;
    };
    let count = last.len().saturating_sub(from);
    if sync.read_again(client, id, count).await
        && let Some(after) = last_messages(client, id).await
    {
        room.note_brought(&last, &after, count);
    }
}

/// The room's last messages as the account has them, the oldest first: only
/// events the server has given, as the answer to a reading counts them.
async fn last_messages(client: &Client, room: &RoomId) -> Option<Vec<TimelineEvent>> {
    let (cache, _handles) = client.event_cache()?.room(room).await.ok()?;
    let mut events = cache.events().await.ok()?;
    Some(events.split_off(events.len().saturating_sub(LAST_MESSAGES)))
}

/// The flows that `last` itself shows to be over for this account: one that
/// is done or cancelled, and one that another of the user's devices took on.
/// The account may not have seen them, for instance before it was started.
fn ended_here(last: &[TimelineEvent], own: Option<&UserId>) -> HashSet<OwnedEventId> {
    last.iter()
        .filter_map(|event| event.raw().deserialize().ok())
        .filter_map(|event| match event {
            AnySyncTimelineEvent::MessageLike(event) => {
                let ends = matches!(
                    event,
                    AnySyncMessageLikeEvent::KeyVerificationDone(_)
                        | AnySyncMessageLikeEvent::KeyVerificationCancel(_)
                );
                (ends || own == Some(event.sender())).then(|| flow_of(&event))?
            }
            AnySyncTimelineEvent::State(_) => None,
        })
        .collect()
}

/// One message as the core takes it. `over` holds the flows the room's
/// messages show to have ended, for those the account has not seen itself.
async fn facts(
    event: &TimelineEvent,
    room: &Room,
    over: &HashSet<OwnedEventId>,
    client: &Client,
    requests: &Requests,
) -> LateMessage {
    let Ok(message) = event.raw().deserialize() else {
        return LateMessage {
            opened: false,
            own: false,
            kind: LateKind::Other,
            sent_ms: 0,
        };
    };
    let id = message.event_id();
    let kind = kind(&message, over, client, requests).await;
    // A step is handed over once. A request the SDK did not take, for want
    // of its device's keys, is worth another reading.
    let brought = matches!(kind, LateKind::Step { .. }) && room.brought.contains(id);
    LateMessage {
        opened: room.late.contains(id) && !brought,
        own: client.user_id() == Some(message.sender()),
        kind,
        sent_ms: message.origin_server_ts().0.into(),
    }
}

/// What a message is to a verification.
async fn kind(
    event: &AnySyncTimelineEvent,
    over: &HashSet<OwnedEventId>,
    client: &Client,
    requests: &Requests,
) -> LateKind {
    let AnySyncTimelineEvent::MessageLike(event) = event else {
        return LateKind::Other;
    };
    let AnySyncMessageLikeEvent::RoomMessage(message) = event else {
        return match flow_of(event) {
            Some(id) => LateKind::Step {
                flow: requests.stand(client, event.sender(), id.as_str()).await.0,
            },
            None => LateKind::Other,
        };
    };
    match message
        .as_original()
        .map(|message| &message.content.msgtype)
    {
        Some(MessageType::VerificationRequest(request)) => {
            let id = event.event_id();
            let (flow, beside) = requests.stand(client, event.sender(), id.as_str()).await;
            let ended = flow == FlowSeen::Never && over.contains(id);
            LateKind::Request {
                to_me: client.user_id() == Some(&*request.to),
                flow: if ended { FlowSeen::Ended } else { flow },
                beside,
            }
        }
        _ => LateKind::Other,
    }
}

/// The flow a step of a verification names: the event of its request.
fn flow_of(event: &AnySyncMessageLikeEvent) -> Option<OwnedEventId> {
    use AnySyncMessageLikeEvent as Event;
    macro_rules! flow {
        ($event:expr) => {
            $event
                .as_original()
                .map(|step| step.content.relates_to.event_id.clone())
        };
    }
    match event {
        Event::KeyVerificationReady(step) => flow!(step),
        Event::KeyVerificationStart(step) => flow!(step),
        Event::KeyVerificationAccept(step) => flow!(step),
        Event::KeyVerificationKey(step) => flow!(step),
        Event::KeyVerificationMac(step) => flow!(step),
        Event::KeyVerificationDone(step) => flow!(step),
        Event::KeyVerificationCancel(step) => flow!(step),
        _ => None,
    }
}

#[cfg(test)]
#[path = "late_tests.rs"]
mod tests;
