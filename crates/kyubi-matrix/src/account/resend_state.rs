// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Sending a room's encrypted state again, for those who came after its key
//! ([D1094](../../../../docs/architecture.md#decision-records);
//! [verification.md §185](../../../../docs/verification.md#185-encrypted-room-state)).
//!
//! A value goes out as it is, read from the homeserver just before, so that
//! an old one never takes the place of a newer. Which are sent is the core's
//! (`resending`, ST-6), and so is when it is done for somebody the user has
//! invited (`after_invite`, ST-7).

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use kyubi_core::encrypted_state::{
    AfterInvite, History, Plain, Resending, Sealed, after_invite, resending,
};
use kyubi_core::moderation::{Edit, EditStep, Own, edit_step};
use kyubi_core::room_list::Membership;
use matrix_sdk::ruma::api::client::state::get_state_events;
use matrix_sdk::ruma::events::room::history_visibility::HistoryVisibility;
use matrix_sdk::ruma::events::room::member::MembershipState;
use matrix_sdk::ruma::events::{AnySyncStateEvent, StateEventType};
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{
    MilliSecondsSinceUnixEpoch, OwnedRoomId, OwnedTransactionId, RoomId, TransactionId,
};
use matrix_sdk::send_queue::{LocalEchoContent, RoomSendQueueUpdate, SendQueueUpdate};
use matrix_sdk::{Client, Room, RoomState};
use serde::Deserialize;
use serde_json::{Map, Value};
use tokio::sync::broadcast::{self, error::RecvError};
use tokio::sync::mpsc;
use tokio::time::Instant;

use super::actor::AccountEvent;
use super::encrypted_state::{self, ENCRYPTED, Inside, inside, known_on, says_so};
use super::moderation::{
    ASK_WAITS, Failure, ModerationEvent, ROOM_CHANGE, Sent, Standing, Stop, Tries, failure,
    membership_of, once, patiently, room_of, stopper, unread, write_state_at,
};
use super::read_only::ReadOnly;
use super::room_admin;
use super::rows::{Keys, RoomKey, UserKey};
use super::state_writes::{Seals, encrypts_state};
use super::steer::Turns;
use crate::log_events;

/// How long what was read counts as the newest. After it all is read again
/// before anything else is sent.
const NEWEST_FOR: Duration = Duration::from_secs(10);

/// What came of sending a room's state again.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Resent {
    /// How many values were sent.
    pub sent: usize,
    /// Those that this device can't read.
    pub locked: usize,
    /// Those that the account may not change.
    pub not_allowed: usize,
    /// Those that the homeserver would not take.
    pub refused: usize,
    /// Whether the room's picture was left out, which is not encrypted.
    pub picture: bool,
    /// Why it ended before its end, if it did.
    pub ended: Option<Failure>,
}

impl Resent {
    /// Whether all was sent that can be: a picture can't.
    #[must_use]
    pub const fn whole(&self) -> bool {
        self.locked == 0 && self.not_allowed == 0 && self.refused == 0 && self.ended.is_none()
    }

    const fn refuses(&mut self, why: Failure) {
        match why {
            Failure::NotAllowed => self.not_allowed += 1,
            _ => self.refused += 1,
        }
    }

    /// What came of it as a written-out word, for the log outline and
    /// snapshots.
    #[must_use]
    pub const fn name(&self) -> &'static str {
        match self.ended {
            Some(failure) => failure.name(),
            None if self.whole() => "done",
            None => "in_part",
        }
    }
}

/// Why nothing was sent again.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ResendError {
    /// The room's state is not encrypted: whoever is in it can read it.
    #[error("the room's name and topic are not encrypted, so everybody in it can read them")]
    NotEncrypted,
    /// It failed before anything was sent.
    #[error(transparent)]
    Failed(#[from] Failure),
}

impl ResendError {
    /// The reason as a written-out word, for the log outline.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::NotEncrypted => "state_not_encrypted",
            Self::Failed(failure) => failure.name(),
        }
    }
}

/// What came of it, or why nothing was sent.
pub type ResendOutcome = Result<Resent, ResendError>;

/// Why a room's state is sent again, for the log outline.
#[derive(Clone, Copy, Debug)]
pub(super) enum Why {
    /// The user asked for it.
    Asked,
    /// It was just turned on.
    TurnedOn,
    /// The user has invited somebody.
    Invited,
}

impl Why {
    const fn name(self) -> &'static str {
        match self {
            Self::Asked => "asked",
            Self::TurnedOn => "turned_on",
            Self::Invited => "invited",
        }
    }
}

/// One of a room's states as the homeserver has it.
struct Held {
    kind: String,
    key: String,
    sealed: Sealed,
    /// What is inside the encrypted event, where this device can read it.
    inner: Option<Map<String, Value>>,
    /// The content of the plain event.
    plain: Option<Map<String, Value>>,
}

/// What names a state event.
#[derive(Deserialize)]
struct Head {
    #[serde(rename = "type")]
    kind: String,
    state_key: String,
    #[serde(default)]
    content: Map<String, Value>,
}

/// Whether a state key names a person: what they say of themselves is theirs
/// to send. A homeserver refuses it to others in the clear.
fn of_a_person(key: &str) -> bool {
    key.trim_start_matches('_').starts_with('@')
}

/// The states of `room` in what the homeserver sent, the name and the topic
/// first.
async fn held(room: &Room, events: &[Raw<AnySyncStateEvent>]) -> Vec<Held> {
    let mut all: BTreeMap<(String, String), Held> = BTreeMap::new();
    let place = |all: &mut BTreeMap<_, Held>, kind: &str, key: &str, put: &dyn Fn(&mut Held)| {
        let id = (kind.to_owned(), key.to_owned());
        put(all.entry(id).or_insert_with(|| Held {
            kind: kind.to_owned(),
            key: key.to_owned(),
            sealed: Sealed::Absent,
            inner: None,
            plain: None,
        }));
    };
    for raw in events {
        let Ok(head) = serde_json::from_str::<Head>(raw.json().get()) else {
            continue;
        };
        if head.kind == ENCRYPTED {
            let Some((kind, key)) = head.state_key.split_once(':') else {
                continue;
            };
            if of_a_person(key) {
                continue;
            }
            let (sealed, inner) = match inside(room, raw).await {
                Inside::Content(content) => (Sealed::Open, Some(content)),
                Inside::Locked => (Sealed::Locked, None),
                Inside::Nothing => (Sealed::Void, None),
            };
            place(&mut all, kind, key, &|held| {
                held.sealed = sealed;
                held.inner.clone_from(&inner);
            });
        } else if !head.content.is_empty() && !of_a_person(&head.state_key) {
            place(&mut all, &head.kind, &head.state_key, &|held| {
                held.plain = Some(head.content.clone());
            });
        }
    }
    let mut all: Vec<Held> = all.into_values().collect();
    all.sort_by_key(|held| match held.kind.as_str() {
        encrypted_state::NAME => 0,
        encrypted_state::TOPIC => 1,
        _ => 2,
    });
    all
}

/// All of a room's state as the homeserver has it now.
async fn read(
    client: &Client,
    room: &Room,
    stop: &mut Stop,
) -> Result<Vec<Raw<AnySyncStateEvent>>, Failure> {
    let request = get_state_events::v3::Request::new(room.room_id().to_owned());
    let answer = patiently(stop, || {
        let request = client.send(request.clone()).with_request_config(once());
        async move { request.await.map_err(Into::into) }
    })
    .await
    .map_err(unread)?;
    let all = answer.room_state.into_iter();
    Ok(all.map(Raw::cast_unchecked).collect())
}

/// Whether the account may write a state that takes the level `needed`: the
/// core's answer for a change that asks no question.
fn may_write(room: RoomKey, own: Own, needed: i64, now: &Room) -> bool {
    let now = room_admin::now(now, false);
    let step = edit_step(room.0, Edit::Name, own, needed, now, None);
    matches!(step, EditStep::Do(_))
}

/// One go at sending a room's state again.
struct Resend<'a> {
    client: &'a Client,
    keys: &'a Keys,
    read_only: &'a ReadOnly,
    key: RoomKey,
    /// Counted over all passes, so that a homeserver that keeps putting it
    /// off ends it.
    tries: Tries,
    /// What was sent by now, by type and state key.
    sent: BTreeSet<(String, String)>,
    /// What the homeserver refused, and why.
    refused: BTreeMap<(String, String), Failure>,
    found: Resent,
}

impl Resend<'_> {
    /// Reads the room and sends what is left of it. Whether it is through;
    /// else it has to be read again first.
    async fn pass(&mut self) -> Result<bool, ResendError> {
        // Nothing else that Kyubi does with this account changes the room
        // between what is read and what is written. Others can: the time
        // between the two is kept short.
        let _kept = self.tries.stop.keep().await?;
        self.read_only
            .check_room(ROOM_CHANGE, self.key)
            .await
            .map_err(Failure::from)?;
        let room = room_of(self.client, self.keys, self.key)?;
        if room.state() != RoomState::Joined {
            return Err(Failure::UnknownRoom.into());
        }
        if !encrypts_state(self.keys, &room, &mut self.tries.stop).await? {
            return Err(ResendError::NotEncrypted);
        }
        // Whoever is in the room now gets the key, and nobody who has left.
        // The SDK would ask for the list only with the first value, which
        // could then be out of date.
        room.mark_members_missing();
        let members = async { room.sync_members().await };
        match self.tries.sdk(ASK_WAITS, Box::pin(members)).await? {
            Sent::Got(members) => members.map_err(|error| failure(&error))?,
            Sent::Paused => return Ok(false),
        }
        let standing = Standing::fresh(self.client, &room, &mut self.tries.stop).await?;
        let events = read(self.client, &room, &mut self.tries.stop).await?;
        let read_at = Instant::now();
        // The sync that says so may not have come yet.
        for raw in &events {
            if let Ok(head) = serde_json::from_str::<Head>(raw.json().get())
                && head.kind == StateEventType::RoomEncryption.to_string()
                && says_so(&head.content)
            {
                encrypted_state::tell_sdk(&room, head.content).await;
            }
        }
        let outer = standing.levels.for_state(ENCRYPTED.into());
        self.found = Resent::default();
        for held in held(&room, &events).await {
            let id = (held.kind.clone(), held.key.clone());
            if self.sent.contains(&id) {
                continue;
            }
            if let Some(why) = self.refused.get(&id) {
                self.found.refuses(*why);
                continue;
            }
            let own = standing.levels.for_state(held.kind.as_str().into());
            let may = may_write(self.key, standing.own(), own.max(outer).into(), &room);
            // Which of the two came first makes no difference here.
            let plain = held.plain.as_ref().map_or(Plain::Absent, |_| Plain::Older);
            let content = match resending(&held.kind, true, held.sealed, plain, may) {
                Resending::Again => held.inner.or(held.plain).unwrap_or_default(),
                Resending::NotEncrypted | Resending::Nothing => continue,
                Resending::Picture => {
                    self.found.picture = true;
                    continue;
                }
                Resending::NotAllowed => {
                    self.found.not_allowed += 1;
                    continue;
                }
                Resending::Locked => {
                    self.found.locked += 1;
                    continue;
                }
            };
            if read_at.elapsed() > NEWEST_FOR {
                return Ok(false);
            }
            let place = (&StateEventType::from(held.kind.as_str()), held.key.as_str());
            let seals = Some(Seals {
                on: true,
                gate: self.read_only,
            });
            match write_state_at(&room, place, &content, seals, &mut self.tries).await {
                Ok(Sent::Got(())) => {
                    self.tries.done();
                    self.sent.insert(id);
                }
                Ok(Sent::Paused) => return Ok(false),
                // The others may go all the same: one that is too large once
                // it is encrypted, say.
                Err(why @ (Failure::NotAllowed | Failure::Refused)) => {
                    self.found.refuses(why);
                    self.refused.insert(id, why);
                }
                Err(failure) => return Err(failure.into()),
            }
        }
        Ok(true)
    }

    async fn run(mut self) -> ResendOutcome {
        let ended = loop {
            match self.pass().await {
                Ok(true) => break None,
                Ok(false) => {}
                Err(ResendError::Failed(failure)) if !self.sent.is_empty() => break Some(failure),
                Err(error) => return Err(error),
            }
        };
        Ok(Resent {
            sent: self.sent.len(),
            ended,
            ..self.found
        })
    }
}

/// Sends the encrypted state of `room` again: every value that the account
/// can read and may change, as it is.
pub(super) async fn resend(
    client: &Client,
    keys: &Keys,
    read_only: &ReadOnly,
    (room, why): (RoomKey, Why),
    stop: &Stop,
) -> ResendOutcome {
    let run = Resend {
        client,
        keys,
        read_only,
        key: room,
        tries: Tries::new(stop, Vec::new()),
        sent: BTreeSet::new(),
        refused: BTreeMap::new(),
        found: Resent::default(),
    };
    let outcome = run.run().await;
    let (word, found) = match &outcome {
        Ok(resent) => (resent.name(), *resent),
        Err(error) => (error.name(), Resent::default()),
    };
    log_events::ended!(
        outcome.is_ok_and(|resent| resent.whole()), info | warn,
        name: log_events::ACCOUNT_STATE_RESENT,
        room = room.0,
        cause = why.name(),
        outcome = word,
        sent = found.sent,
        locked = found.locked,
        not_allowed = found.not_allowed,
        refused = found.refused
    );
    outcome
}

/// How sending again for somebody the user has invited ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Again {
    /// What can be sent was.
    Done,
    /// It ended before that.
    Failed,
    /// A member's changed identity holds it back (D1097), so there is nothing
    /// that trying less often would spare.
    HeldBack,
}

/// Somebody the user has just invited.
#[derive(Clone, Copy, Debug)]
pub(super) struct Invited {
    pub(super) room: RoomKey,
    pub(super) user: UserKey,
}

/// Whether the keys of a room's history are known to have gone with an
/// invitation, which would spare sending its state again. The SDK says that
/// an invitation went out, not with which keys, so they never are.
const KEYS_SENT: bool = false;

/// What sending again after an invitation needs of the account.
#[derive(Clone)]
pub(super) struct Parts {
    pub(super) client: Client,
    pub(super) keys: Keys,
    pub(super) read_only: ReadOnly,
    pub(super) turns: Turns,
    pub(super) events: mpsc::UnboundedSender<AccountEvent>,
}

/// From when on somebody gets the keys of `room`. A setting that Kyubi
/// doesn't know is taken for the strictest.
fn history(room: &Room) -> History {
    match room.history_visibility_or_default() {
        HistoryVisibility::WorldReadable | HistoryVisibility::Shared => History::Shared,
        HistoryVisibility::Invited => History::Invited,
        _ => History::Joined,
    }
}

impl Parts {
    /// Sends the state of `room` again because the user asked for it.
    pub(super) async fn asked(&self, room: RoomKey, stop: &Stop) -> ResendOutcome {
        let why = (room, Why::Asked);
        let outcome = resend(&self.client, &self.keys, &self.read_only, why, stop).await;
        if outcome.is_ok_and(|resent| resent.ended.is_none())
            && let Some(id) = self.keys.room_id(room)
        {
            self.joined_have_it(&id).await;
        }
        outcome
    }

    /// Sends the state of the rooms again that somebody was invited to, or
    /// notes who waits for it.
    pub(super) async fn invited(&self, invited: &[Invited]) {
        let mut now = BTreeMap::new();
        for Invited { room: key, user } in invited {
            let Ok(room) = room_of(&self.client, &self.keys, *key) else {
                continue;
            };
            let on = known_on(&self.keys, &room);
            let when = after_invite(on, KEYS_SENT, history(&room), false, true, false);
            if when == AfterInvite::Never {
                continue;
            }
            let Some(user) = self.keys.user_id(*user) else {
                continue;
            };
            // Also who gets it now: if that fails, the next message has it
            // tried again.
            let sealed = self.keys.sealed_state();
            sealed.wait_for(room.room_id(), user.clone());
            if when == AfterInvite::Now {
                let (_, users) = now
                    .entry(*key)
                    .or_insert_with(|| (room.room_id().to_owned(), BTreeSet::new()));
                users.insert(user);
            }
        }
        for (room, (id, users)) in now {
            if self.again(room).await == Again::Done {
                self.keys.sealed_state().waited(&id, &users);
            }
        }
    }

    /// Sends the state of `room` again for somebody the user has invited, and
    /// tells the user where not all of it went.
    async fn again(&self, room: RoomKey) -> Again {
        // Nobody can pause it or call it off.
        let (_stopper, stop) = stopper();
        let stop = stop.at(&self.turns);
        let why = (room, Why::Invited);
        let outcome = resend(&self.client, &self.keys, &self.read_only, why, &stop).await;
        if !outcome.is_ok_and(|resent| resent.whole()) {
            let event = ModerationEvent::StateResent { room, outcome };
            let _gone = self.events.send(AccountEvent::Moderation(event));
        }
        let why = match outcome {
            Ok(resent) => resent.ended,
            Err(ResendError::NotEncrypted) => None,
            Err(ResendError::Failed(failure)) => Some(failure),
        };
        match why {
            None => Again::Done,
            Some(Failure::HeldBack(_)) => Again::HeldBack,
            Some(_) => Again::Failed,
        }
    }

    /// Looks at each message the user sends whether somebody they invited to
    /// that room has joined since, and then sends its state again (ST-7).
    pub(super) async fn follow(self, mut sent: broadcast::Receiver<SendQueueUpdate>) {
        let mut written = Written::default();
        let mut failed: BTreeMap<OwnedRoomId, u8> = BTreeMap::new();
        loop {
            let (room, update) = match sent.recv().await {
                Ok(SendQueueUpdate { room_id, update }) => (room_id, update),
                // The next message comes.
                Err(RecvError::Lagged(_)) => continue,
                Err(RecvError::Closed) => return,
            };
            match update {
                RoomSendQueueUpdate::NewLocalEvent(echo) => {
                    let LocalEchoContent::Event { send_handle, .. } = echo.content else {
                        continue;
                    };
                    written.add(echo.transaction_id, send_handle.created_at);
                }
                RoomSendQueueUpdate::SendError { transaction_id, .. } => {
                    written.take(&transaction_id);
                }
                RoomSendQueueUpdate::SentEvent { transaction_id, .. } => {
                    let now = MilliSecondsSinceUnixEpoch::now();
                    if written
                        .take(&transaction_id)
                        .is_some_and(|at| just_now(at, now))
                    {
                        let tries = failed.entry(room.clone()).or_default();
                        self.catch_up(&room, tries).await;
                    }
                }
                _ => {}
            }
        }
    }

    /// Whoever has joined `id` by now has its state, and waits no longer.
    async fn joined_have_it(&self, id: &RoomId) {
        let sealed = self.keys.sealed_state();
        let (Some(room), mut waiting) = (self.client.get_room(id), sealed.waiting(id)) else {
            return;
        };
        let mut have = BTreeSet::new();
        while let Some(user) = waiting.pop_first() {
            let member = room.get_member_no_sync(&user).await.ok().flatten();
            if member.is_some_and(|member| *member.membership() == MembershipState::Join) {
                have.insert(user);
            }
        }
        sealed.waited(id, &have);
    }

    /// Sends the state of `id` again if somebody waits for it and has joined.
    /// `failed` is how often that ended before its end.
    pub(super) async fn catch_up(&self, id: &RoomId, failed: &mut u8) {
        let sealed = self.keys.sealed_state();
        let waiting = sealed.waiting(id);
        if waiting.is_empty() {
            return;
        }
        let Some(room) = self.client.get_room(id) else {
            return;
        };
        let (on, history) = (known_on(&self.keys, &room), history(&room));
        let (_stopper, stop) = stopper();
        let mut stop = stop.at(&self.turns);
        let (mut over, mut due) = (BTreeSet::new(), BTreeSet::new());
        for user in waiting {
            // The homeserver's word: a sync can be behind, and can leave a
            // member's change out (B410).
            let member = membership_of(&self.client, &room, &user, true, &mut stop).await;
            let joined = match member {
                Ok(Some(Membership::Invited)) => false,
                Ok(Some(Membership::Joined)) => true,
                Ok(_) => {
                    over.insert(user);
                    continue;
                }
                Err(_unread) => continue,
            };
            match after_invite(on, KEYS_SENT, history, joined, true, false) {
                AfterInvite::Never => {
                    over.insert(user);
                }
                AfterInvite::Now => {
                    due.insert(user);
                }
                AfterInvite::Later => {}
            }
        }
        if !due.is_empty() {
            // Not with every message for ever: the user was told each time.
            // What is held back goes once the user has settled that, however
            // many reactions they send until then.
            *failed = match self.again(self.keys.room(id)).await {
                Again::Done => TRIES,
                Again::Failed => failed.saturating_add(1),
                Again::HeldBack => *failed,
            };
            if *failed >= TRIES {
                over.append(&mut due);
                *failed = 0;
            }
        }
        sealed.waited(id, &over);
    }
}

/// How often sending again for somebody is tried, with one of the user's
/// messages each time.
const TRIES: u8 = 3;

/// How long after it was written a message still says that the user is here.
const HERE_FOR: Duration = Duration::from_secs(60);

/// The messages the user has written since the account started and that have
/// not left yet. One that failed first, or that is left from an earlier
/// start, leaves by itself once there is a connection: it doesn't say that
/// the user does anything now, and nothing may be sent for it (D1094).
#[derive(Debug, Default)]
struct Written(BTreeMap<OwnedTransactionId, MilliSecondsSinceUnixEpoch>);

impl Written {
    fn add(&mut self, id: OwnedTransactionId, at: MilliSecondsSinceUnixEpoch) {
        self.0.retain(|_, before| just_now(*before, at));
        self.0.insert(id, at);
    }

    /// When the message was written, once.
    fn take(&mut self, id: &TransactionId) -> Option<MilliSecondsSinceUnixEpoch> {
        self.0.remove(id)
    }
}

/// Whether what was written `at` was written a moment before `now`.
fn just_now(at: MilliSecondsSinceUnixEpoch, now: MilliSecondsSinceUnixEpoch) -> bool {
    let passed = u64::from(now.get()).checked_sub(at.get().into());
    passed.is_some_and(|ms| Duration::from_millis(ms) < HERE_FOR)
}

#[cfg(test)]
mod tests {
    use matrix_sdk::ruma::{TransactionId, UInt};

    use super::*;

    fn at(second: u32) -> MilliSecondsSinceUnixEpoch {
        MilliSecondsSinceUnixEpoch(UInt::from(second) * UInt::from(1000_u32))
    }

    /// Only a message that was written a moment ago says that the user is
    /// here, and only once.
    #[test]
    fn a_message_left_over_does_not_count() {
        let (one, two) = (TransactionId::new(), TransactionId::new());
        let mut written = Written::default();
        assert_eq!(written.take(&one), None, "from an earlier start");
        written.add(one.clone(), at(100));
        assert_eq!(written.take(&one), Some(at(100)));
        assert_eq!(written.take(&one), None);
        written.add(one.clone(), at(100));
        written.add(two, at(200));
        assert_eq!(written.take(&one), None, "it waited too long");
        assert!(just_now(at(100), at(159)));
        assert!(!just_now(at(100), at(160)));
        assert!(!just_now(at(100), at(99)), "the clock was set back");
    }
}
