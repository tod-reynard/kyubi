// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The rooms somebody removed the account from or banned it from, for the
//! inbox and the room's panel
//! ([D438, D439](../../../../docs/architecture.md#decision-records);
//! [verification.md §110](../../../../docs/verification.md#110-the-inbox),
//! IB-26 to IB-30; inventory row 61).
//!
//! `PutOut` follows the account's own membership in every room, each
//! change with what the client's store had before. What a change is, what
//! the lists hold after it and whether it notifies is
//! `kyubi_core::inbox::other_bans`'s and `kyubi_core::inbox::removal`'s;
//! this file reads the membership event, keeps who, why and when beside the
//! core's entry, and tells the UI.
//!
//! There are two lists: the rooms the account was put out of, and the bans
//! from rooms its client had never heard of, which are quiet (D439). Of
//! these the homeserver is asked nothing: Synapse sends them by itself, and
//! tuwunel does not.
//!
//! A homeserver need not say what happened while nobody was connected:
//! tuwunel does not. So once a connection's first sync is through, the
//! account's own homeserver is asked which rooms the account is in, and for
//! those its client has as joined and the answer does not name, for the
//! account's own membership event (`PutOut::question`). It is asked beside
//! the sync, whose changes are heard meanwhile. What it answers is noted in
//! the client's store, so that the room leaves the navigator, and in the list
//! before that: a session that ends in between asks again.
//!
//! Each list is a sealed custom value in the account's SDK state store
//! (`Purpose::PutOut`, `Purpose::OtherBans`), as the timed mutes are. No
//! room, user or reason is logged.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use futures_util::future::BoxFuture;
use futures_util::{FutureExt as _, Stream, StreamExt as _};
use kyubi_core::inbox::other_bans::hear;
use kyubi_core::inbox::removal::{
    self, Hand, Heard, How, MAX_ASKED, Removal, check_due, notice, to_ask,
};
use kyubi_core::levels::Level;
use kyubi_core::membership::Words;
use kyubi_core::notify::{ListState, SharedEvent};
use kyubi_core::room_list::Membership;
use matrix_sdk::config::RequestConfig;
use matrix_sdk::ruma::api::client::membership::joined_rooms;
use matrix_sdk::ruma::api::client::state::get_state_event_for_key;
use matrix_sdk::ruma::api::client::state::get_state_event_for_key::v3::StateEventFormat;
use matrix_sdk::ruma::api::error::ErrorKind;
use matrix_sdk::ruma::events::StateEventType;
use matrix_sdk::ruma::events::room::member::{MembershipState, RoomMemberEventContent};
use matrix_sdk::ruma::{EventId, OwnedEventId, OwnedRoomId, OwnedUserId, RoomId, UserId};
use matrix_sdk::sync::RoomUpdates;
use matrix_sdk::{Client, Room, RoomDisplayName, RoomState};
use matrix_sdk_base::RoomInfoNotableUpdateReasons;
use matrix_sdk_base::deserialized_responses::RawSyncOrStrippedState;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use tokio::sync::{Mutex, broadcast, mpsc, oneshot};

use super::actor::{self, AccountEvent};
use super::encrypted_state::set_name;
use super::invited;
use super::levels::Levels;
use super::membership::{shown, shown_name};
use super::notify::{NotifyFacts, ProfileIds, not_after_now, now_ms, settings_of};
use super::own_users::ProfileUsers;
use super::person::CutText;
use super::quiet::Quiet;
use super::readers::person_in;
use super::room_settings::RoomSettingsLookups;
use super::rows::{Keys, Person, RoomEntry, RoomKey, out_entry};
use crate::fault::{self, Fault};
use crate::log_events;
use crate::storage::sealed::{Purpose, open, seal};
use crate::storage::{AcctId, StoreKey};

/// The state store's key of the sealed list. It names no identifier, and not
/// the client.
const LIST_KEY: &[u8] = b"rooms.put_out.v1";

/// The same of the quiet list. A store without it is one that no version
/// with that list has followed yet.
const QUIET_KEY: &[u8] = b"rooms.other_bans.v1";

/// How long the homeserver has for each of the questions after a connection.
const ASK_WAITS: Duration = Duration::from_secs(30);

/// One room the account was put out of, as the UI shows it.
#[derive(Clone, PartialEq, Eq)]
pub struct OutOf {
    /// The core's entry. Its room is the [`RoomKey`]'s number, and its event
    /// that of [`Self::event`].
    pub removal: Removal,
    /// The membership event that ended it.
    pub event: SharedEvent,
    /// The room, as the navigator had it. One of a quiet ban has no avatar:
    /// nothing is fetched for a room the account has nothing to do with.
    pub room: RoomEntry,
    /// Whether the client knows a name of the room. Where it does not, the
    /// entry's address is there to draw (D92).
    pub named: bool,
    /// Whether it is a ban from a room the client had never heard of, which
    /// asks for nothing (D439).
    pub quiet: bool,
    /// Who did it, where somebody is named.
    pub by: Option<Person>,
    /// The reason they gave, cut where the core cuts one. Text somebody else
    /// wrote.
    pub reason: Option<CutText>,
}

impl std::fmt::Debug for OutOf {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OutOf")
            .field("room", &self.room.room)
            .field("how", &self.removal.how)
            .field("seen", &self.removal.seen)
            .field("quiet", &self.quiet)
            .finish_non_exhaustive()
    }
}

/// The core's [`How`], as the sealed value holds it.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum StoredHow {
    Removed,
    Banned,
    Ended,
}

/// An entry, as the sealed value holds it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Stored {
    room: OwnedRoomId,
    event: OwnedEventId,
    at: u64,
    how: StoredHow,
    #[serde(default)]
    seen: bool,
    #[serde(default)]
    lifted: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    by: Option<OwnedUserId>,
    /// The name they had in the room then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    reason: Option<String>,
}

/// The fields of a membership event that are read, from a sync or from the
/// homeserver's answer. A field that is no such value counts as missing:
/// whoever sent the event could otherwise hide a removal with a reason that
/// is no text.
#[derive(Deserialize)]
struct Said {
    #[serde(default, deserialize_with = "if_fit")]
    event_id: Option<OwnedEventId>,
    #[serde(default, deserialize_with = "if_fit")]
    sender: Option<OwnedUserId>,
    #[serde(default, deserialize_with = "if_fit")]
    origin_server_ts: Option<u64>,
    content: SaidContent,
    #[serde(default, deserialize_with = "if_fit")]
    unsigned: Option<SaidBefore>,
}

#[derive(Deserialize)]
struct SaidContent {
    membership: MembershipState,
    #[serde(default, deserialize_with = "if_fit")]
    reason: Option<String>,
}

#[derive(Deserialize)]
struct SaidBefore {
    prev_content: Option<SaidContent>,
}

impl Said {
    /// The membership the event took the place of, where it says so.
    fn before(&self) -> Option<&MembershipState> {
        let before = self.unsigned.as_ref()?.prev_content.as_ref()?;
        Some(&before.membership)
    }

    /// Whether the event lifts a ban and does nothing else.
    fn lifts(&self) -> bool {
        self.content.membership == MembershipState::Leave
            && self.before() == Some(&MembershipState::Ban)
    }
}

/// The value as a `T`, or `None` where it is none.
pub(super) fn if_fit<'de, D: Deserializer<'de>, T: DeserializeOwned>(
    json: D,
) -> Result<Option<T>, D::Error> {
    Value::deserialize(json).map(|value| serde_json::from_value(value).ok())
}

/// What a homeserver answers about the account's own membership of a room.
enum Answer {
    /// The event.
    Said(Box<Said>),
    /// It does not say: the room is closed to the account, or gone.
    Refused,
    /// No answer, or one that says nothing of the room.
    Nothing,
}

/// What the question about the account's rooms brings, one after another.
enum Found {
    /// What became of a room that the homeserver did not name.
    Room(Room, Answer),
    /// That was all. `more` says that it has to be asked again: there was no
    /// answer, or more rooms than are asked for at once.
    All {
        /// Whether to ask again.
        more: bool,
    },
}

/// One change of the account's own membership in a room.
struct Change {
    /// What the client's store had before.
    before: Option<Membership>,
    /// What it is now.
    now: Membership,
    /// The event that says so.
    said: Option<Said>,
    /// Whether it happened, as far as is known, while the session ran.
    live: bool,
}

/// The account's lists, as the sealed values hold them.
#[derive(Clone, Default, PartialEq, Eq)]
struct Lists {
    /// The rooms it was put out of.
    told: Vec<Stored>,
    /// The bans from rooms its client had never heard of (D439).
    quiet: Vec<Stored>,
}

/// The account's lists, and what is told with them.
#[derive(Clone)]
pub struct PutOut {
    parts: Arc<Parts>,
    stored: Arc<Mutex<Lists>>,
    /// Whether the client's store had no quiet list yet, so that the bans it
    /// knows of are taken into one.
    first: bool,
    /// The rooms the account was out of at the start only since a ban was
    /// lifted (`Session::freed`).
    freed: Arc<HashSet<OwnedRoomId>>,
}

/// What a [`PutOut`] is made with.
pub struct Parts {
    /// The account's client.
    pub client: Client,
    /// The account.
    pub acct: AcctId,
    /// The account's interner.
    pub keys: Keys,
    /// The profile's interner of events and users.
    pub ids: ProfileIds,
    /// The users of the profile's accounts.
    pub own_users: Option<ProfileUsers>,
    /// Where settings lookups go.
    pub lookups: Option<RoomSettingsLookups>,
    /// The levels of the account's rooms.
    pub levels: Levels,
    /// The account's timed mutes.
    pub quiet: Quiet,
    /// Where events for the UI go.
    pub events: mpsc::UnboundedSender<AccountEvent>,
    /// The account's store key, which seals the list.
    pub key: Arc<StoreKey>,
}

/// What the session knows while it follows the account's rooms.
struct Session {
    /// The membership of each room, as the client's store had it last.
    known: HashMap<OwnedRoomId, Membership>,
    /// The event that last put the account out of a room, by the room.
    last: HashMap<OwnedRoomId, OwnedEventId>,
    /// The rooms the account is out of only since a ban was lifted. A new
    /// ban does not say so of the one before, which the core asks for
    /// (IB-30).
    freed: HashSet<OwnedRoomId>,
    /// When the session started.
    started: Option<u64>,
    /// What the list of rooms said last.
    list: ListState,
    /// Whether its first sync is through.
    settled: bool,
    /// Whether an invitation that comes is a new one: the client knew of a
    /// room before the session, or has the whole list since. The first syncs
    /// of a new login bring every old invitation, some rooms at a time.
    invites: bool,
    /// Whether the homeserver has to be asked which rooms the account is in:
    /// since a connection's first sync, until it answered.
    owed: bool,
    /// Whether it answered in this session, for every room.
    answered: bool,
    /// When it was asked last.
    asked: Option<u64>,
    /// The rooms a sync brought since. What they are, the sync tells.
    touched: HashSet<OwnedRoomId>,
}

impl Session {
    /// Whether the homeserver is asked now that the list of rooms is in
    /// `state`: once for each connection, when its first sync is through, and
    /// again while an answer is owed. The list says that it is running after
    /// every answer of the sync.
    fn asks(&mut self, state: ListState, now: u64, asking: bool) -> bool {
        let running = state == ListState::Running;
        self.owed |= running && self.list != state;
        self.settled |= running;
        self.list = state;
        let asks = running && self.owed && !asking && check_due(self.asked, now);
        if asks {
            self.owed = false;
            self.asked = Some(now);
            self.touched.clear();
        }
        asks
    }

    /// The membership `room` had before the event `said` ended it.
    ///
    /// A join or an invitation and what ended it can come with one sync, and
    /// then the client's store never had it. The event itself says so.
    fn before(&self, room: &RoomId, said: Option<&Said>) -> Option<Membership> {
        let news = said.filter(|said| {
            said.event_id.is_some()
                && said.event_id.as_ref() != self.last.get(room)
                && said.origin_server_ts >= self.started
        });
        let known = self.known.get(room).copied();
        // An invitation that was taken back, or a request turned down, ends
        // no stay; one that followed a stay unseen doesn't hide its end.
        let stayed = known == Some(Membership::Joined);
        match news.and_then(Said::before) {
            Some(MembershipState::Join) => Some(Membership::Joined),
            Some(MembershipState::Invite) if !stayed => Some(Membership::Invited),
            Some(MembershipState::Knock) if !stayed => Some(Membership::Knocked),
            _ => known,
        }
    }
}

impl PutOut {
    /// Opens the account's lists and tells the UI of them, if they hold any.
    pub async fn start(parts: Parts) -> Self {
        let told = read(&parts, LIST_KEY, Purpose::PutOut).await;
        let quiet = read(&parts, QUIET_KEY, Purpose::OtherBans).await;
        let first = quiet.is_none();
        let stored = Lists {
            told: told.unwrap_or_default(),
            quiet: quiet.unwrap_or_default(),
        };
        let mut freed = HashSet::new();
        for room in parts.client.rooms() {
            if room.state() == RoomState::Left
                && own_event(&room).await.is_some_and(|said| said.lifts())
            {
                freed.insert(room.room_id().to_owned());
            }
        }
        let any = stored != Lists::default();
        let this = Self {
            parts: Arc::new(parts),
            stored: Arc::new(Mutex::new(stored)),
            first,
            freed: Arc::new(freed),
        };
        if any {
            this.tell(&*this.stored.lock().await).await;
        }
        this
    }

    /// Follows the account's rooms until its sync ends. It is called before
    /// the sync starts, so that what the client's store has is what was
    /// known before; the task it returns then runs beside the sync. `whole`
    /// says that the client has every room of the list now.
    pub fn follow(
        self,
        states: impl Stream<Item = ListState> + Send + 'static,
        whole: oneshot::Receiver<()>,
    ) -> impl Future<Output = ()> + Send + 'static {
        let mut updates = self.parts.client.subscribe_to_all_room_updates();
        let mut session = Session {
            known: self
                .parts
                .client
                .rooms()
                .into_iter()
                .map(|room| (room.room_id().to_owned(), actor::membership(room.state())))
                .collect(),
            last: HashMap::new(),
            freed: (*self.freed).clone(),
            started: now_ms(),
            list: ListState::Init,
            settled: false,
            invites: false,
            owed: false,
            answered: false,
            asked: None,
            touched: HashSet::new(),
        };
        session.invites = !session.known.is_empty();
        async move {
            let mut states = std::pin::pin!(states);
            let mut whole = Some(whole);
            let (bring, mut found) = mpsc::unbounded_channel();
            let mut asking = None;
            if self.first {
                self.take_in(&mut session).await;
            }
            loop {
                tokio::select! {
                    // What a sync brought is gone through before the state
                    // that says it is done.
                    biased;
                    update = updates.recv() => match update {
                        Ok(update) => self.changed(&mut session, touched(&update)).await,
                        // The updates lost are looked for in the store.
                        Err(broadcast::error::RecvError::Lagged(_)) => {
                            let rooms = self.parts.client.rooms();
                            let rooms = rooms.iter().map(|room| room.room_id().to_owned());
                            self.changed(&mut session, rooms.collect()).await;
                        }
                        Err(broadcast::error::RecvError::Closed) => break,
                    },
                    said = async { whole.as_mut()?.await.ok() }, if whole.is_some() => {
                        session.invites |= said.is_some();
                        whole = None;
                    }
                    Some(what) = found.recv() => self.found(&mut session, what).await,
                    () = async {
                        if let Some(asking) = asking.as_mut() {
                            let asking: &mut BoxFuture<'static, ()> = asking;
                            asking.await;
                        }
                    }, if asking.is_some() => asking = None,
                    Some(state) = states.next() => {
                        let now = super::quiet::wall_clock();
                        if session.asks(state, now, asking.is_some()) {
                            asking = Some(self.clone().question(bring.clone()).boxed());
                        }
                    }
                }
            }
        }
    }

    /// Takes the bans the client's store has from before there was a quiet
    /// list into it, once: a ban of a room that is in no list counts as one
    /// from a room never heard of (D439).
    async fn take_in(&self, session: &mut Session) {
        let mut stored = self.stored.lock().await;
        let mut bans = Vec::new();
        for room in self.parts.client.rooms() {
            let id = room.room_id();
            // What changed since, the sync tells.
            let banned = session.known.get(id) == Some(&Membership::Banned)
                && room.state() == RoomState::Banned;
            if banned && !stored.told.iter().any(|entry| entry.room == *id) {
                let said = own_event(&room).await;
                bans.push((room, said));
            }
        }
        // The latest is heard last, to stand first.
        bans.sort_by_key(|(_, said)| said.as_ref().and_then(|said| said.origin_server_ts));
        let before = stored.clone();
        for (room, said) in bans {
            let change = Change {
                before: None,
                now: Membership::Banned,
                said,
                live: false,
            };
            self.heard(session, &mut stored, &room, change).await;
        }
        // An empty list says that this was done.
        self.write(QUIET_KEY, Purpose::OtherBans, &stored.quiet)
            .await;
        self.told(&before, &stored).await;
    }

    /// Hears of the rooms a sync brought, where the account's own membership
    /// is another than it was.
    async fn changed(&self, session: &mut Session, rooms: Vec<OwnedRoomId>) {
        let mut stored = self.stored.lock().await;
        let before = stored.clone();
        let mut brought = Vec::new();
        let mut misreads = Vec::new();
        for id in rooms {
            let Some(room) = self.parts.client.get_room(&id) else {
                continue;
            };
            let state = room.state();
            let (state, said) = match state {
                RoomState::Left | RoomState::Banned => (state, own_event(&room).await),
                RoomState::Joined => match misread(&room).await {
                    Some((out, said)) => {
                        misreads.push((room.clone(), out));
                        (out, Some(said))
                    }
                    None => (state, None),
                },
                RoomState::Invited | RoomState::Knocked => (state, None),
            };
            brought.push((room, state, said));
        }
        // The latest is heard last, to stand first.
        brought.sort_by_key(|(_, _, said)| said.as_ref().and_then(|said| said.origin_server_ts));
        let mut notifies = Vec::new();
        let mut invited = Vec::new();
        for (room, state, said) in brought {
            let id = room.room_id();
            let now = actor::membership(state);
            session.touched.insert(id.to_owned());
            let was = session.before(id, said.as_ref());
            if was == Some(now) {
                continue;
            }
            if now == Membership::Invited && session.invites {
                invited.push(room.clone());
            }
            let change = Change {
                before: was,
                now,
                said,
                live: session.settled,
            };
            if self.heard(session, &mut stored, &room, change).await {
                notifies.push(room);
            }
        }
        // A sync can bring many rooms, whose lists are kept and told once.
        self.keep(&before, &stored).await;
        for (room, state) in misreads {
            note(&room, state).await;
        }
        self.told(&before, &stored).await;
        let list = self.entries(&stored.told);
        drop(stored);
        for room in notifies {
            self.notify(&room, &list).await;
        }
        for room in invited {
            self.invited(&room).await;
        }
    }

    /// Asks the account's own homeserver which rooms the account is in, and
    /// of those its client has as joined and the answer does not name, what
    /// became of it there (IB-29).
    async fn question(self, bring: mpsc::UnboundedSender<Found>) {
        let held: Vec<Room> = self.parts.client.joined_rooms();
        if held.is_empty() {
            let _sent = bring.send(Found::All { more: false });
            return;
        }
        let request = self
            .parts
            .client
            .send(joined_rooms::v3::Request::new())
            .with_request_config(config());
        let answer = match request.await {
            Ok(answer) => answer,
            Err(error) => {
                fault::failed("rooms_check", &error);
                tracing::warn!(name: log_events::ACCOUNT_ROOMS_CHECKED, answered = false, missing = 0);
                let _sent = bring.send(Found::All { more: true });
                return;
            }
        };
        let keys = &self.parts.keys;
        let number = |room: &RoomId| keys.room(room).0;
        let named: Vec<u64> = answer.joined_rooms.iter().map(|r| number(r)).collect();
        let numbers: Vec<u64> = held.iter().map(|room| number(room.room_id())).collect();
        let places = to_ask(&numbers, &named);
        let missing = places.len();
        tracing::debug!(name: log_events::ACCOUNT_ROOMS_CHECKED, answered = true, missing);
        let mut settled = false;
        for room in places.into_iter().filter_map(|at| held.get(at)) {
            let answer = self.ask(room.room_id()).await;
            settled |= !matches!(answer, Answer::Nothing);
            let _sent = bring.send(Found::Room(room.clone(), answer));
        }
        // Where every one of them went unanswered the next would too.
        let more = settled && missing >= MAX_ASKED;
        let _sent = bring.send(Found::All { more });
    }

    /// Takes in what the question brought.
    async fn found(&self, session: &mut Session, found: Found) {
        let (room, answer) = match found {
            Found::Room(room, answer) => (room, answer),
            Found::All { more } => {
                session.owed |= more;
                session.answered |= !more;
                return;
            }
        };
        let (state, said) = match answer {
            Answer::Nothing => return,
            Answer::Refused => (RoomState::Left, None),
            Answer::Said(said) => match said.content.membership {
                MembershipState::Leave => (RoomState::Left, Some(*said)),
                MembershipState::Ban => (RoomState::Banned, Some(*said)),
                // In the room after all, or on the way back into it, which
                // the sync tells.
                _ => return,
            },
        };
        // A sync that brought the room meanwhile knows better: the account
        // can be in it again. If that is not so, the next question finds it.
        if session.touched.contains(room.room_id()) {
            session.owed = true;
            return;
        }
        if room.state() != RoomState::Joined {
            return;
        }
        let change = Change {
            before: session.known.get(room.room_id()).copied(),
            now: actor::membership(state),
            said,
            live: session.answered,
        };
        let mut stored = self.stored.lock().await;
        let before = stored.clone();
        let notifies = self.heard(session, &mut stored, &room, change).await;
        self.keep(&before, &stored).await;
        // Where the store does not take it the next question finds the room
        // again, and by its event the core knows it was told.
        note(&room, state).await;
        self.told(&before, &stored).await;
        let list = self.entries(&stored.told);
        drop(stored);
        if notifies {
            self.notify(&room, &list).await;
        }
    }

    /// The account's own membership event in `room`, as its homeserver has
    /// it: for a room the account is out of, the one that ended it
    /// ([specification](https://spec.matrix.org/v1.18/client-server-api/#get_matrixclientv3roomsroomidstateeventtypestatekey)).
    async fn ask(&self, room: &RoomId) -> Answer {
        let client = &self.parts.client;
        let Some(own) = client.user_id() else {
            return Answer::Nothing;
        };
        let mut request = get_state_event_for_key::v3::Request::new(
            room.to_owned(),
            StateEventType::RoomMember,
            own.to_string(),
        );
        request.format = StateEventFormat::Event;
        match client.send(request).with_request_config(config()).await {
            Ok(answer) => {
                let json = answer.event_or_content.get();
                // A homeserver that does not know the format answers the
                // content alone.
                let said = serde_json::from_str::<Said>(json).ok().or_else(|| {
                    let content = serde_json::from_str::<SaidContent>(json).ok()?;
                    Some(Said {
                        event_id: None,
                        sender: None,
                        origin_server_ts: None,
                        content,
                        unsigned: None,
                    })
                });
                said.map_or(Answer::Nothing, |said| Answer::Said(Box::new(said)))
            }
            Err(error) => match error.client_api_error_kind() {
                Some(ErrorKind::Forbidden | ErrorKind::NotFound) => Answer::Refused,
                _ => Answer::Nothing,
            },
        }
    }

    /// Puts one change to the core, and has `stored` hold what follows.
    /// Whether a desktop notification is asked for.
    async fn heard(
        &self,
        session: &mut Session,
        stored: &mut Lists,
        room: &Room,
        change: Change,
    ) -> bool {
        let parts = &*self.parts;
        let id = room.room_id();
        let Change {
            before,
            now,
            said,
            live,
        } = change;
        session.known.insert(id.to_owned(), now);
        if let Some(event) = said.as_ref().and_then(|said| said.event_id.clone()) {
            session.last.insert(id.to_owned(), event);
        }
        let by = said.as_ref().and_then(|said| said.sender.clone());
        let lifted = said.as_ref().is_some_and(Said::lifts);
        let freed = session.freed.remove(id);
        // What the store had can be older than what the event says it ended.
        let unsaid = said.as_ref().is_none_or(|said| said.before().is_none());
        let banned = unsaid && before == Some(Membership::Banned);
        if now == Membership::Left && (lifted || banned) {
            session.freed.insert(id.to_owned());
        }
        let hand = match &by {
            // Who lifts a ban did not remove the account.
            _ if lifted => Hand::Unknown,
            None => Hand::Unknown,
            Some(by) if parts.client.user_id() == Some(by) => Hand::Own,
            Some(by) if self.is_own(by) => Hand::Profile,
            Some(_) => Hand::Other,
        };
        let sent = said.as_ref().and_then(|said| said.origin_server_ts);
        let at = not_after_now(sent.or_else(now_ms).unwrap_or(0));
        let event = said
            .as_ref()
            .and_then(|said| said.event_id.clone())
            .or_else(|| made_up(at));
        let Some(event) = event else { return false };
        let answer = hear(
            self.entries(&stored.told),
            self.entries(&stored.quiet),
            Heard {
                room: parts.keys.room(id).0,
                event: self.number(id, &event),
                at,
                before,
                now,
                by: hand,
                recent: live && session.started.is_none_or(|started| at >= started),
            },
            freed,
        );
        let named = hand == Hand::Other;
        let new = Stored {
            room: id.to_owned(),
            event,
            at,
            how: StoredHow::Ended,
            seen: false,
            lifted: false,
            name: match &by {
                Some(by) if named => match room.get_member_no_sync(by).await {
                    Ok(Some(member)) => member.display_name().and_then(shown_name),
                    _ => None,
                },
                _ => None,
            },
            by: by.filter(|_| named),
            reason: said
                .and_then(|said| said.content.reason)
                .filter(|reason| named && !reason.trim().is_empty()),
        };
        let Lists { mut told, quiet } = std::mem::take(stored);
        told.extend(quiet);
        told.push(new);
        *stored = Lists {
            told: self.records(&answer.told, &told),
            quiet: self.records(&answer.quiet, &told),
        };
        answer.notifies
    }

    /// The user has seen the entries of `rooms` (IB-27).
    pub async fn seen(&self, rooms: &[RoomKey]) {
        let mut stored = self.stored.lock().await;
        let before = stored.clone();
        let after = |list: &[Stored]| {
            let seen = |list, room: &RoomKey| removal::seen(list, room.0);
            let after = rooms.iter().fold(self.entries(list), seen);
            self.records(&after, list)
        };
        *stored = Lists {
            told: after(&before.told),
            quiet: after(&before.quiet),
        };
        self.keep(&before, &stored).await;
        if *stored != before {
            self.tell(&stored).await;
        }
    }

    /// Whether `room` is one of the quiet list, which the account was never
    /// in as far as its client knows, so that nothing is asked about it
    /// (D439).
    pub async fn never_in(&self, room: &RoomId) -> bool {
        let stored = self.stored.lock().await;
        stored.quiet.iter().any(|entry| entry.room == *room)
    }

    /// Whether `user` is another account of the profile.
    fn is_own(&self, user: &UserId) -> bool {
        match &self.parts.own_users {
            Some(own) => own.read().iter().any(|own| own == user),
            None => self.parts.ids.own().contains(&self.parts.ids.user(user)),
        }
    }

    /// The number of `event` for the core and the UI.
    fn number(&self, room: &RoomId, event: &EventId) -> u64 {
        self.parts.ids.event(room, event).id
    }

    /// The core's form of an entry.
    fn entry(&self, stored: &Stored) -> Removal {
        Removal {
            room: self.parts.keys.room(&stored.room).0,
            event: self.number(&stored.room, &stored.event),
            at: stored.at,
            how: match stored.how {
                StoredHow::Removed => How::Removed,
                StoredHow::Banned => How::Banned,
                StoredHow::Ended => How::Ended,
            },
            seen: stored.seen,
            lifted: stored.lifted,
        }
    }

    /// The core's form of a list.
    fn entries(&self, list: &[Stored]) -> Vec<Removal> {
        list.iter().map(|entry| self.entry(entry)).collect()
    }

    /// The core's list with what `held` has beside each entry.
    fn records(&self, list: &[Removal], held: &[Stored]) -> Vec<Stored> {
        let of = |entry: &Removal| {
            let mut held = held.iter().rev();
            let stored = held.find(|stored| {
                let held = self.entry(stored);
                held.room == entry.room && held.event == entry.event
            })?;
            Some(Stored {
                how: match entry.how {
                    How::Removed => StoredHow::Removed,
                    How::Banned => StoredHow::Banned,
                    How::Ended => StoredHow::Ended,
                },
                seen: entry.seen,
                lifted: entry.lifted,
                ..stored.clone()
            })
        };
        list.iter().filter_map(of).collect()
    }

    /// Writes the lists that are not as they were `before`.
    async fn keep(&self, before: &Lists, stored: &Lists) {
        if stored.told != before.told {
            self.write(LIST_KEY, Purpose::PutOut, &stored.told).await;
        }
        if stored.quiet != before.quiet {
            self.write(QUIET_KEY, Purpose::OtherBans, &stored.quiet)
                .await;
        }
    }

    /// Writes one list. One the store does not take is lost with the
    /// session.
    async fn write(&self, key: &[u8], purpose: Purpose, list: &[Stored]) {
        let sealed = serde_json::to_vec(list)
            .ok()
            .and_then(|json| seal(self.parts.key.as_bytes(), purpose, &json).ok());
        let failure = match sealed {
            Some(bytes) => {
                let store = self.parts.client.state_store();
                let written = store.set_custom_value(key, bytes).await;
                written.err().map(|error| Fault::of(&error).why)
            }
            None => Some("not_sealed"),
        };
        if let Some(why) = failure {
            tracing::warn!(name: log_events::ACCOUNT_PUT_OUT_UNWRITTEN, why);
        }
    }

    /// Tells the UI the lists where changes made them others than `before`.
    async fn told(&self, before: &Lists, stored: &Lists) {
        if stored == before {
            return;
        }
        let known = |new: &Stored| {
            let mut held = before.told.iter();
            held.any(|old| old.room == new.room && old.event == new.event)
        };
        let told = !stored.told.iter().all(known);
        tracing::info!(name: log_events::ACCOUNT_PUT_OUT, told);
        self.tell(stored).await;
    }

    /// Tells the UI the lists, the quiet one last. A room the client's store
    /// does not know has no name to show and is left out.
    async fn tell(&self, stored: &Lists) {
        let parts = &*self.parts;
        let told = stored.told.iter().map(|entry| (entry, false));
        let quiet = stored.quiet.iter().map(|entry| (entry, true));
        let mut list = Vec::with_capacity(stored.told.len() + stored.quiet.len());
        for (entry, quiet) in told.chain(quiet) {
            let Some(room) = parts.client.get_room(&entry.room) else {
                continue;
            };
            let by = match &entry.by {
                Some(by) => {
                    let mut person = person_in(&room, &parts.keys, by).await;
                    if let Some(name) = &entry.name {
                        person.name.clone_from(name);
                        person.id = Some(by.to_string());
                    } else if person.id.is_some() {
                        person.name = shown_name(&person.name).unwrap_or(person.name);
                    }
                    Some(person)
                }
                None => None,
            };
            let named = !matches!(
                room.cached_display_name(),
                None | Some(RoomDisplayName::Empty | RoomDisplayName::EmptyWas(_))
            );
            let mut shown_as = out_entry(&parts.keys, room).await;
            let mut named = named;
            if quiet {
                shown_as.face = parts.keys.room_face(&entry.room, None);
                // Whoever bans strangers chose the name for them to read.
                let name = shown_name(&shown_as.name).filter(|_| named);
                named = name.is_some();
                shown_as.name = name.unwrap_or_default();
            }
            list.push(OutOf {
                removal: self.entry(entry),
                event: parts.ids.event(&entry.room, &entry.event),
                room: shown_as,
                named,
                quiet,
                by,
                reason: entry.reason.as_deref().map(|r| shown(r, Words::Reason)),
            });
        }
        let _sent = parts.events.send(AccountEvent::PutOut(list));
    }

    /// Tells the UI of a new invitation (D1248).
    async fn invited(&self, room: &Room) {
        let parts = &*self.parts;
        let (client, lookups) = (&parts.client, parts.lookups.as_ref());
        let names = (&parts.keys, parts.own_users.as_ref());
        if let Some(read) = invited::read(client, parts.acct, lookups, names, room).await {
            let _sent = parts.events.send(AccountEvent::Invited(Box::new(read)));
        }
    }

    /// Asks for a desktop notification of the room's entry, as for a
    /// mention, with the settings of the room. A room that is muted, for a
    /// while or by its level, gets none.
    async fn notify(&self, room: &Room, list: &[Removal]) {
        let parts = &*self.parts;
        let id = room.room_id();
        let key = parts.keys.room(id);
        let Some(entry) =
            notice(list, key.0, Some(actor::membership(room.state()))).and_then(|at| list.get(at))
        else {
            return;
        };
        // The room has left the levels that are kept for the joined ones, so
        // the settings are asked for it.
        let Some(level) = parts.levels.of(room).await else {
            tracing::warn!(
                name: log_events::ACCOUNT_NOTIFICATION_SKIPPED,
                reason = "level_unread",
            );
            return;
        };
        if level.level == Level::Mute || parts.quiet.holds(id).await {
            return;
        }
        let read = settings_of(&parts.client, parts.acct, parts.lookups.as_ref(), room).await;
        let Ok(read) = read else {
            tracing::warn!(
                name: log_events::ACCOUNT_NOTIFICATION_SKIPPED,
                reason = "setting_unread",
            );
            return;
        };
        let stored = self.stored.lock().await;
        let Some(who) = stored.told.iter().find(|stored| stored.room == *id) else {
            return;
        };
        let facts = NotifyFacts {
            room: key,
            event: parts.ids.event(id, &who.event),
            at: entry.at,
            root: None,
            in_thread: None,
            read: false,
            sender: who.by.as_ref().map_or(u64::MAX, |by| parts.ids.user(by)),
            // Membership events are never encrypted.
            encrypted: false,
            push_notify: true,
            loud: true,
            push_highlight: true,
            everyone: false,
            thread: None,
            sender_named: who.name.is_some(),
            sender_name: who
                .name
                .clone()
                .or_else(|| who.by.as_ref().map(ToString::to_string))
                .unwrap_or_default(),
            room_name: set_name(&parts.keys, room).unwrap_or_default(),
            body: String::new(),
            html: None,
            settings: read.as_read.settings,
            hours: read.hours,
            own: parts.own_users.as_ref().map_or_else(
                || parts.ids.own(),
                |own| own.read().iter().map(|u| parts.ids.user(u)).collect(),
            ),
        };
        let _sent = parts
            .events
            .send(AccountEvent::PutOutNotifies(Box::new(facts)));
    }
}

/// A sealed list of the account's store: `None` where it has none, and an
/// empty one where it can't be read.
async fn read(parts: &Parts, key: &[u8], purpose: Purpose) -> Option<Vec<Stored>> {
    let unreadable = |reason| {
        tracing::warn!(name: log_events::ACCOUNT_PUT_OUT_UNREADABLE, reason);
        Vec::new()
    };
    match parts.client.state_store().get_custom_value(key).await {
        Ok(None) => None,
        Ok(Some(bytes)) => Some(
            open(parts.key.as_bytes(), purpose, &bytes)
                .ok()
                .and_then(|json| serde_json::from_slice(&json).ok())
                .unwrap_or_else(|| unreadable("not_opened")),
        ),
        Err(_) => Some(unreadable("not_read")),
    }
}

/// The rooms a sync brought.
fn touched(updates: &RoomUpdates) -> Vec<OwnedRoomId> {
    let rooms = updates.left.keys().chain(updates.joined.keys());
    let rooms = rooms.chain(updates.invited.keys());
    rooms.chain(updates.knocked.keys()).cloned().collect()
}

/// The account's own membership event in `room`, as its client's store has
/// it.
async fn own_raw(room: &Room) -> Option<RawSyncOrStrippedState<RoomMemberEventContent>> {
    let event = room.get_state_event_static_for_key(room.own_user_id());
    event.await.ok()?
}

/// What is read of `event`.
fn said_by(event: &RawSyncOrStrippedState<RoomMemberEventContent>) -> Option<Said> {
    let json = match event {
        RawSyncOrStrippedState::Sync(raw) => raw.json().get(),
        RawSyncOrStrippedState::Stripped(raw) => raw.json().get(),
    };
    serde_json::from_str(json).ok()
}

/// What the account's own membership event in `room` says, as its client's
/// store has it.
async fn own_event(room: &Room) -> Option<Said> {
    said_by(&own_raw(room).await?)
}

/// What `room`, which the SDK has as joined, is by an event that the SDK
/// could not read: it takes a new room for joined where the event that bans
/// the account has a field of the wrong kind, and whoever sends it chooses
/// its fields. An event it could read it went by itself.
async fn misread(room: &Room) -> Option<(RoomState, Said)> {
    let event = own_raw(room).await?;
    if event.deserialize().is_ok() {
        return None;
    }
    let said = said_by(&event)?;
    match said.content.membership {
        MembershipState::Leave => Some((RoomState::Left, said)),
        MembershipState::Ban => Some((RoomState::Banned, said)),
        _ => None,
    }
}

/// Notes in the client's store that the account is out of `room`.
async fn note(room: &Room, state: RoomState) {
    let noted = room.update_and_save_room_info(|mut info| {
        info.set_state(state);
        info.mark_state_partially_synced();
        info.mark_members_missing();
        (info, RoomInfoNotableUpdateReasons::MEMBERSHIP)
    });
    let _unsaved = noted.await;
}

/// An event ID for a change the homeserver names no event for. It holds the
/// time, so that a second one of a room is another event (IB-27), and never
/// leaves this machine.
fn made_up(at: u64) -> Option<OwnedEventId> {
    EventId::parse(format!("$unnamed-{at}")).ok()
}

/// How the questions are sent: to be answered in a while, or not at all.
fn config() -> RequestConfig {
    RequestConfig::short_retry().timeout(ASK_WAITS)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session() -> Session {
        Session {
            known: HashMap::new(),
            last: HashMap::new(),
            freed: HashSet::new(),
            started: Some(1_000),
            list: ListState::Init,
            settled: false,
            invites: false,
            owed: false,
            answered: false,
            asked: None,
            touched: HashSet::new(),
        }
    }

    /// One question for each connection, however long it lasts, and one that
    /// comes within the minute waits for it to pass.
    #[test]
    fn a_connection_is_asked_about_once() {
        use ListState::{Error, Recovering, Running, SettingUp};
        const MINUTE: u64 = 60_000;
        let mut session = session();
        assert!(!session.asks(SettingUp, 0, false));
        assert!(session.asks(Running, 0, false));
        for minutes in 1..100 {
            assert!(!session.asks(Running, minutes * MINUTE, false));
        }
        assert!(!session.asks(Error, 100 * MINUTE, false));
        assert!(!session.asks(Recovering, 100 * MINUTE, false));
        assert!(session.asks(Running, 100 * MINUTE, false));
        assert!(!session.asks(Recovering, 100 * MINUTE + 1, false));
        assert!(!session.asks(Running, 100 * MINUTE + 2, false));
        assert!(!session.asks(Running, 101 * MINUTE, true), "one is out");
        assert!(session.asks(Running, 101 * MINUTE, false));
        // It had no answer.
        session.owed = true;
        assert!(session.asks(Running, 102 * MINUTE, false));
    }

    /// An event with fields of the wrong kind still says what happened.
    #[test]
    fn a_field_that_does_not_fit_hides_nothing() {
        let said: Said = serde_json::from_str(
            r#"{ "event_id": "$kick:hs.test", "sender": 3, "origin_server_ts": "soon",
                "content": { "membership": "leave", "reason": 0 },
                "unsigned": { "prev_content": [] } }"#,
        )
        .expect("it is read");
        assert_eq!(said.content.membership, MembershipState::Leave);
        assert!(said.event_id.is_some() && said.sender.is_none());
        assert!(said.content.reason.is_none() && said.before().is_none());
    }
}
