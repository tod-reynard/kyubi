// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A room's member list in the account actor, for the members view
//! ([ui-and-keyboard.md, Views](../../../docs/ui-and-keyboard.md#views)).
//!
//! The UI sends [`MembersCommand`]s inside `Command::Members` and drains
//! [`MembersEvent`]s from `AccountEvent::Members`. It names a member by an
//! interned [`UserKey`], never by a user ID, which a [`Member`] holds only
//! as text to draw (D92): a report of a member (`reporting::Subject::Member`)
//! and a member's direct room ([`MembersCommand::OpenChat`],
//! [`MembersCommand::StartChat`]) are resolved here.
//!
//! This file is SDK glue and conversion (D18). The list is the room's
//! joined, invited, asking, left and banned members, each with the power level and
//! the role the SDK reads from the room's power levels (ruma's
//! `UserPowerLevel`, `Infinite` for a creator of a room whose version
//! privileges creators, MSC4289; matrix-sdk's
//! `RoomMemberRole::suggested_role_for_power_level`). Opening a list is
//! `Room::members`, which asks the account's own homeserver
//! for the room's members (`GET /rooms/{roomId}/members`, egress row 1)
//! when the store does not hold them all, as with lazy-loaded members
//! under sliding sync, and reads the store otherwise. Until the answer is
//! there, the members the store knows are sent ([`Rest::Coming`]). The SDK
//! gives a request of its own a minute for the whole answer, which that of a
//! very large room does not come in over a slow connection: of a room with
//! more than `MANY` members this file asks itself, with `WHOLE` to
//! answer in, and holds the answer beside the store (D972). `Refresh`, by the user
//! or after this account acted on members, asks the server always. An open list follows
//! the room: a member or power-levels event the account's sync delivers
//! for the room, which the SDK has written to the store before it calls
//! the room's event handlers, makes the list be read again from the store
//! alone (`Room::members_no_sync`), so a change asks nothing of the
//! server. The order is the SDK's; the view orders and filters through the
//! core's `member_order` (verification.md §38).

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::pin::Pin;
use std::time::{Duration, Instant};

use kyubi_core::egress::LinkOpens;
use kyubi_core::ids::{MatrixUri, UserId};
use matrix_sdk::Client;
use matrix_sdk::RoomMemberships;
use matrix_sdk::config::RequestConfig;
use matrix_sdk::event_handler::EventHandlerHandle;
use matrix_sdk::room::{RoomMember, RoomMemberRole};
use matrix_sdk::ruma::api::client::membership::get_member_events;
use matrix_sdk::ruma::events::StateEvent;
use matrix_sdk::ruma::events::room::member::{
    MembershipState, RoomMemberEvent, SyncRoomMemberEvent,
};
use matrix_sdk::ruma::events::room::power_levels::{
    RoomPowerLevels, SyncRoomPowerLevelsEvent, UserPowerLevel,
};
use matrix_sdk::ruma::{MxcUri, OwnedUserId, UserId as MatrixUserId};
use tokio::sync::{mpsc, oneshot};
use tokio::task::{JoinHandle, JoinSet};
use tracing::Instrument as _;

use super::actor::{AccountEvent, Busy, BusyGuard};
use super::avatars::Face;
use super::links;
use super::moderation::{self, Rights};
use super::reach::{OwnAsked, ReachStep, Reaches};
use super::rows::{Keys, RoomKey, UserKey};
use crate::fault::{self, Cause};
use crate::log_events;

/// A member's membership of the room, of those the view lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Membership {
    /// Joined the room.
    Joined,
    /// Invited and not yet joined.
    Invited,
    /// Asking to join (a knock).
    Asking,
    /// Left the room, or was removed from it.
    Left,
    /// Banned from the room.
    Banned,
}

impl Membership {
    /// Every membership the view lists, in the order of its tabs.
    pub const ALL: [Self; 5] = [
        Self::Joined,
        Self::Invited,
        Self::Asking,
        Self::Left,
        Self::Banned,
    ];

    /// The written-out name, for snapshots and accessibility IDs.
    pub fn name(self) -> &'static str {
        match self {
            Self::Joined => "joined",
            Self::Invited => "invited",
            Self::Asking => "asking",
            Self::Left => "left",
            Self::Banned => "banned",
        }
    }
}

/// A member's power level, as the SDK reads it from the room's power
/// levels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Power {
    /// A creator of a room whose version gives creators power above every
    /// number (MSC4289, room version 12).
    Creator,
    /// A power level: the one the power levels give the member, or their
    /// default.
    Level(i64),
}

/// A member's role, the SDK's reading of the power level
/// (`RoomMemberRole::suggested_role_for_power_level`: 100 and up an
/// administrator, 50 and up a moderator).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// A creator (MSC4289).
    Creator,
    /// An administrator.
    Administrator,
    /// A moderator.
    Moderator,
    /// Neither.
    User,
}

impl Role {
    /// The written-out name, for snapshots and labels.
    pub fn name(self) -> &'static str {
        match self {
            Self::Creator => "creator",
            Self::Administrator => "administrator",
            Self::Moderator => "moderator",
            Self::User => "user",
        }
    }
}

/// One member of a room.
#[derive(Clone, PartialEq, Eq)]
pub struct Member {
    /// The member, as the actor interns users.
    pub user: UserKey,
    /// The member's display name in the room, when they set one.
    pub display_name: Option<String>,
    /// The member's user ID, as text to draw only (D92): it is in no
    /// snapshot, label, accessibility ID or log.
    pub user_id: String,
    /// Whether the member is this account.
    pub own: bool,
    /// The member's membership.
    pub membership: Membership,
    /// The member's power level.
    pub power: Power,
    /// Whether the room's power levels name the member, rather than give
    /// them what everyone has.
    pub listed: bool,
    /// The member's role.
    pub role: Role,
    /// The reason that came with the membership: of a ban, a removal or a
    /// request to join. Text another person wrote.
    pub reason: Option<String>,
    /// The member's avatar and colour seed.
    pub face: Face,
}

impl std::fmt::Debug for Member {
    /// Without the name and the user ID.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Member")
            .field("user", &self.user)
            .field("membership", &self.membership)
            .field("power", &self.power)
            .field("role", &self.role)
            .finish_non_exhaustive()
    }
}

/// Why the member list could not be read. The messages name no identifier.
#[derive(Debug, thiserror::Error)]
pub enum MembersError {
    /// The room is not known to the account.
    #[error("the account knows no such room")]
    UnknownRoom,
    /// The homeserver did not give the members.
    #[error("the member list could not be read")]
    Request(#[source] Box<matrix_sdk::Error>),
}

impl MembersError {
    fn name(&self) -> &'static str {
        match self {
            Self::UnknownRoom => "unknown_room",
            Self::Request(_) => "request",
        }
    }
}

/// A read of a room's member list.
pub type MembersOutcome = Result<Vec<Member>, MembersError>;

/// Why a member's direct room does not open. The messages name no
/// identifier.
#[derive(Debug, thiserror::Error)]
pub enum ChatError {
    /// The actor made no such member key.
    #[error("no such member")]
    NoSuchMember,
    /// The account has no joined direct room with the member: the core
    /// answered `AskChat`. Nothing was created. It holds a question where
    /// the member is another of the user's accounts and the user has not
    /// agreed to that (D821).
    #[error("this account has no direct chat with this member")]
    NoChat(Option<OwnAsked>),
    /// The core's parser, or ruma's, refused the member's identifier.
    #[error("the member's identifier is not valid")]
    Identifier,
    /// The user agreed to a new direct chat, and the homeserver did not
    /// create it.
    #[error("the chat could not be started")]
    ChatFailed,
    /// The room, or the account, is read-only (D350), or whether it is could
    /// not be read; nothing was sent.
    #[error(transparent)]
    HeldBack(#[from] super::read_only::HeldBack),
}

impl ChatError {
    /// The written-out reason, for the log outline.
    fn reason(&self) -> &'static str {
        match self {
            Self::NoSuchMember => "no_such_member",
            Self::NoChat(None) => "no_chat",
            Self::NoChat(Some(_)) => "no_chat_own_account",
            Self::Identifier => "identifier",
            Self::ChatFailed => "chat_failed",
            Self::HeldBack(why) => why.name(),
        }
    }
}

/// Somebody a composer may mention (D410).
#[derive(Clone, PartialEq, Eq)]
pub struct Candidate {
    /// The person, interned per process.
    pub user: UserKey,
    /// Their display name in the room; `None` when they have none.
    pub display_name: Option<String>,
    /// The user ID, for the menu's second line.
    pub user_id: String,
    /// Their avatar and colour seed.
    pub face: Face,
}

impl std::fmt::Debug for Candidate {
    /// Without the user ID and the display name.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Candidate")
            .field("user", &self.user)
            .finish_non_exhaustive()
    }
}

/// Whom a room's composer may mention.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Mentionable {
    /// The joined and invited members, in the SDK's order, without the
    /// account itself.
    pub people: Vec<Candidate>,
    /// Whether the account may notify the whole room (`@room`).
    pub everyone: bool,
    /// The banned, whom a command that lifts bans names (D461); in the same
    /// order.
    pub banned: Vec<Candidate>,
    /// Whether these are all, or only those the store holds.
    pub whole: bool,
}

/// What [`MembersCommand::OpenChat`] answers: the direct room to open.
pub type ChatOutcome = Result<RoomKey, ChatError>;

/// A channel for [`MembersCommand::OpenChat`]'s answer, so a caller needs
/// no tokio of its own to make one.
pub fn chat_reply() -> (oneshot::Sender<ChatOutcome>, oneshot::Receiver<ChatOutcome>) {
    oneshot::channel()
}

/// A members command from the UI.
#[derive(Debug)]
pub enum MembersCommand {
    /// Read the room's member list, send it as [`MembersEvent::List`], and
    /// send it again whenever the room's members or power levels change,
    /// until [`MembersCommand::Close`]. A list open already is read again.
    Open {
        /// The room.
        room: RoomKey,
    },
    /// Read the room's member list again, from the homeserver whatever the
    /// store holds: a sync that skipped events of the room may have left out
    /// changes of members, and the SDK does not count them as missing then
    /// (B410).
    Refresh {
        /// The room.
        room: RoomKey,
    },
    /// Stop following the room's member list.
    Close {
        /// The room.
        room: RoomKey,
    },
    /// Whom a composer of the room may mention. With `full`, the account's
    /// homeserver is asked for the members where the store does not hold
    /// them all, as [`MembersCommand::Open`] does; without it only the store
    /// is read.
    Mentionable {
        /// The room.
        room: RoomKey,
        /// Whether to ask the homeserver.
        full: bool,
        /// Answered with them, or `None` when they could not be read.
        done: oneshot::Sender<Option<Mentionable>>,
    },
    /// Everybody who is in the room, is invited to it, asks to join it or is
    /// banned from it: whom a slash command's pattern is held against (D461).
    /// They are read from the homeserver, as [`MembersCommand::Refresh`] does:
    /// a pattern must not miss whom a sync left out (B410).
    Everybody {
        /// The room.
        room: RoomKey,
        /// Answered with them, or `None` when they could not be read.
        done: oneshot::Sender<Option<Vec<Member>>>,
    },
    /// The joined direct room this account shares with a member, for the
    /// members view to open: the core's `link_opens` over the client's
    /// direct rooms with the member (LA-8, LA-9), as a link to the member
    /// would open. Nothing is created: with no joined direct room the
    /// answer is [`ChatError::NoChat`].
    OpenChat {
        /// The member.
        member: UserKey,
        /// Answered with the room, or why there is none.
        done: oneshot::Sender<ChatOutcome>,
    },
    /// The user was asked whether to start a direct chat with a member, as
    /// [`ChatError::NoChat`] has the view ask (`room::StartDm`), and
    /// agreed. The core's `link_opens` is asked again, confirmed, over the
    /// client's direct rooms with the member then: a joined direct room that
    /// appeared meanwhile opens, and otherwise the core's `Chat` creates one
    /// (`Client::create_dm`, inventory row 47).
    StartChat {
        /// The member.
        member: UserKey,
        /// What the user agreed to with the chat, where
        /// [`ChatError::NoChat`] held it (D821).
        own: Option<OwnAsked>,
        /// Answered with the room, or why there is none.
        done: oneshot::Sender<ChatOutcome>,
    },
}

/// What the actor tells the UI about member lists.
#[derive(Debug)]
pub enum MembersEvent {
    /// A room's member list was read, in the SDK's order, or could not be.
    /// Sent when the list opens, on a refresh, and when it changes.
    List {
        /// The room.
        room: RoomKey,
        /// The members, or why they could not be read. A list sent before
        /// stands when they could not.
        outcome: MembersOutcome,
        /// Which members the list may lack.
        rest: Rest,
        /// What this account may do to them, read with the list; `None`
        /// where the room's power levels could not be read.
        rights: Option<Rights>,
    },
}

/// Which of a room's members a list may lack.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rest {
    /// None: every member is there.
    Nothing,
    /// Any: these are the members the store knows, and the account's
    /// homeserver is being asked for the rest. Another list, or why there is
    /// none, follows.
    Coming,
    /// Any: the homeserver was asked for them and did not give them.
    Unread,
    /// Some of those who left: a very large room's homeserver is not asked
    /// for them, and those the store knows are there.
    SomeWhoLeft,
}

impl Rest {
    /// The written-out name, for the log.
    fn name(self) -> &'static str {
        match self {
            Self::Nothing => "nothing",
            Self::Coming => "coming",
            Self::Unread => "unread",
            Self::SomeWhoLeft => "some_who_left",
        }
    }
}

/// More joined members than this, and the members are asked for by this file
/// rather than by the SDK, which waits a minute at most for the whole answer
/// (matrix-sdk 0.20.1, `Room::request_members`).
const MANY: u64 = 10_000;

/// How long the members of a room with more than [`MANY`] may take to
/// arrive. A server may think for minutes before it answers, and the answer
/// of a room of 150,000 is tens of megabytes. reqwest can limit the time
/// without any data only for every request of a client at once, those that
/// send something large with them, so this limit is for the whole answer.
const WHOLE: Duration = Duration::from_mins(10);

/// A read wanted of a followed list, and the busy count a command raised
/// for it, held until the list is sent so the idle signal waits for it.
type Wanted = (Read, Option<BusyGuard>);

/// How long a followed list waits after a change for more of them, before
/// it is read again. Four times as long as the last read took comes on top,
/// so that a very large room where people come and go all the time costs a
/// fifth of one processor at most.
const SETTLE: Duration = Duration::from_millis(500);

/// What makes a followed list be read again.
enum Read {
    /// A view opened the list: the server is asked when the store does not
    /// hold every member.
    Open,
    /// The server is asked whatever the store holds.
    Refresh {
        /// Whether the store held every member until now.
        held: bool,
    },
    /// A member event about this user: from the store alone.
    Member(OwnedUserId),
    /// A power-levels event: from the store alone.
    Levels,
}

/// A followed member list: the room's event handlers and the task that
/// reads the list.
struct Followed {
    reads: mpsc::UnboundedSender<Wanted>,
    handlers: Vec<EventHandlerHandle>,
    task: JoinHandle<()>,
}

/// The account's followed member lists.
pub struct Members {
    client: Client,
    keys: Keys,
    reaches: Reaches,
    events: mpsc::UnboundedSender<AccountEvent>,
    busy: Busy,
    open: HashMap<RoomKey, Followed>,
    /// The chats being started.
    chats: JoinSet<()>,
}

impl Members {
    /// No list followed.
    pub fn new(
        client: Client,
        keys: Keys,
        reaches: Reaches,
        events: mpsc::UnboundedSender<AccountEvent>,
        busy: Busy,
    ) -> Self {
        Self {
            client,
            keys,
            reaches,
            events,
            busy,
            open: HashMap::new(),
            chats: JoinSet::new(),
        }
    }

    /// Carries out a command.
    pub fn command(&mut self, command: MembersCommand) {
        match command {
            MembersCommand::Open { room } => self.follow(room, Read::Open),
            MembersCommand::Refresh { room } => {
                let sdk_room = self.keys.room_id(room);
                let held = sdk_room
                    .and_then(|id| self.client.get_room(&id))
                    .is_some_and(|room| {
                        let held = room.are_members_synced();
                        room.mark_members_missing();
                        held
                    });
                self.follow(room, Read::Refresh { held });
            }
            MembersCommand::Close { room } => {
                if let Some(followed) = self.open.remove(&room) {
                    self.unfollow(followed);
                }
            }
            MembersCommand::Mentionable { room, full, done } => {
                let client = self.client.clone();
                let keys = self.keys.clone();
                let busy = self.busy.raise();
                drop(tokio::spawn(
                    async move {
                        let _busy = busy;
                        let answer = mentionable(&client, &keys, room, full).await;
                        log_events::ended!(
                            answer.is_some(), debug | warn,
                            name: log_events::ACCOUNT_MENTIONABLE_READ,
                            ok = answer.is_some(),
                            full
                        );
                        let _gone = done.send(answer);
                    }
                    .in_current_span(),
                ));
            }
            MembersCommand::Everybody { room, done } => {
                let client = self.client.clone();
                let keys = self.keys.clone();
                let busy = self.busy.raise();
                drop(tokio::spawn(
                    async move {
                        let _busy = busy;
                        let _gone = done.send(everybody(&client, &keys, room).await);
                    }
                    .in_current_span(),
                ));
            }
            MembersCommand::OpenChat { member, done } => {
                let answer = match chat(&self.client, &self.keys, member, false) {
                    Ok(ChatStep::Open(room)) => Ok(room),
                    // Never confirmed here, so the core answers a room or a
                    // question, never `Chat`.
                    Ok(ChatStep::Create(user) | ChatStep::Ask(user)) => {
                        let own =
                            self.reaches
                                .permit(&self.client, &user, ReachStep::DirectChat, None);
                        Err(ChatError::NoChat(own.err()))
                    }
                    Err(e) => Err(e),
                };
                log_chat(&answer);
                let _gone = done.send(answer);
            }
            MembersCommand::StartChat { member, own, done } => {
                let step = chat(&self.client, &self.keys, member, true);
                let reaches = self.reaches.clone();
                let client = self.client.clone();
                let keys = self.keys.clone();
                let busy = self.busy.raise();
                while self.chats.try_join_next().is_some() {}
                self.chats.spawn(
                    async move {
                        let _busy = busy;
                        // One of the user's own accounts is asked about
                        // first (D821). A confirmed step is never `Ask`.
                        let step = match step {
                            Ok(ChatStep::Create(user) | ChatStep::Ask(user)) => reaches
                                .permit(&client, &user, ReachStep::DirectChat, own)
                                .map(|()| ChatStep::Create(user))
                                .map_err(|asked| ChatError::NoChat(Some(asked))),
                            step => step,
                        };
                        let answer = match step {
                            Ok(ChatStep::Ask(_)) => Err(ChatError::NoChat(None)),
                            Ok(ChatStep::Create(user)) => {
                                let started = links::start_dm(&client, &user).await;
                                log_events::ended!(
                                    started.is_ok(), info | warn,
                                    name: log_events::ACCOUNT_MEMBER_CHAT_STARTED,
                                    ok = started.is_ok()
                                );
                                started
                                    .map(|room| keys.room(room.room_id()))
                                    .map_err(|error| {
                                        fault::failed("member_chat", &error);
                                        ChatError::ChatFailed
                                    })
                            }
                            // A joined direct room appeared meanwhile.
                            Ok(ChatStep::Open(room)) => {
                                let answer = Ok(room);
                                log_chat(&answer);
                                answer
                            }
                            Err(e) => {
                                let answer = Err(e);
                                log_chat(&answer);
                                answer
                            }
                        };
                        let _gone = done.send(answer);
                    }
                    .in_current_span(),
                );
            }
        }
    }

    /// Reads `room`'s list in full, as `read` says, following the room from now on if it
    /// is not followed yet. A room the client does not hold is answered
    /// with [`MembersError::UnknownRoom`] and not followed.
    fn follow(&mut self, room: RoomKey, read: Read) {
        let mut first = (read, Some(self.busy.raise()));
        if let Some(followed) = self.open.get(&room) {
            match followed.reads.send(first) {
                Ok(()) => return,
                Err(gone) => first = gone.0,
            }
        }
        if let Some(stale) = self.open.remove(&room) {
            self.unfollow(stale);
        }
        let Some(sdk_room) = self
            .keys
            .room_id(room)
            .and_then(|id| self.client.get_room(&id))
        else {
            let outcome = Err(MembersError::UnknownRoom);
            log_read(&outcome, Rest::Unread);
            let _gone = self.events.send(AccountEvent::Members(MembersEvent::List {
                room,
                outcome,
                rest: Rest::Unread,
                rights: None,
            }));
            return;
        };
        let (reads, wanted) = mpsc::unbounded_channel::<Wanted>();
        let on_member = reads.clone();
        let on_power = reads.clone();
        let handlers = vec![
            sdk_room.add_event_handler(move |event: SyncRoomMemberEvent| {
                let on_member = on_member.clone();
                async move {
                    let user = event.state_key().clone();
                    let _gone = on_member.send((Read::Member(user), None));
                }
            }),
            sdk_room.add_event_handler(move |_: SyncRoomPowerLevelsEvent| {
                let on_power = on_power.clone();
                async move {
                    let _gone = on_power.send((Read::Levels, None));
                }
            }),
        ];
        let _queued = reads.send(first);
        let list = List {
            client: self.client.clone(),
            keys: self.keys.clone(),
            room: sdk_room,
            answer: None,
            behind: BTreeSet::new(),
        };
        let events = self.events.clone();
        let busy = self.busy.clone();
        let task = tokio::spawn(followed(room, list, wanted, events, busy).in_current_span());
        self.open.insert(
            room,
            Followed {
                reads,
                handlers,
                task,
            },
        );
    }

    /// Stops following a list: its handlers and its task.
    fn unfollow(&self, followed: Followed) {
        for handle in followed.handlers {
            self.client.remove_event_handler(handle);
        }
        followed.task.abort();
    }

    /// Stops following every list.
    pub fn stop(&mut self) {
        self.chats.abort_all();
        let open: Vec<Followed> = self.open.drain().map(|(_, f)| f).collect();
        for followed in open {
            self.unfollow(followed);
        }
    }
}

/// Sends the list of `room`, read anew, for every read wanted, until nobody
/// wants any more. What the homeserver is asked for arrives beside the
/// changes the sync brings: they are shown while it takes its time.
async fn followed(
    room: RoomKey,
    mut list: List,
    mut wanted: mpsc::UnboundedReceiver<Wanted>,
    events: mpsc::UnboundedSender<AccountEvent>,
    busy: Busy,
) {
    let mut changes = Changes::default();
    let mut asking: Option<Asking> = None;
    let mut sent = false;
    loop {
        let due = changes.due;
        tokio::select! {
            fetched = async {
                match &mut asking {
                    Some(asking) => asking.answer.as_mut().await,
                    None => std::future::pending().await,
                }
            } => {
                let Some(done) = asking.take() else { continue };
                if fetched.is_ok() {
                    // They are in the answer, or made to it now.
                    changes.shown();
                }
                let outcome = list.take(fetched, &done.users).await;
                if !tell(&events, room, &list, outcome, list.rest(false)).await {
                    break;
                }
                asking = done.again.map(|held| Asking::new(&list, held, busy.raise()));
            }
            next = wanted.recv() => {
                let Some((read, guard)) = next else { break };
                let held = match read {
                    Read::Member(user) => {
                        if let Some(asking) = &mut asking {
                            asking.users.insert(user.clone());
                        }
                        changes.add(Some(user), &busy);
                        continue;
                    }
                    Read::Levels => {
                        changes.add(None, &busy);
                        continue;
                    }
                    Read::Open => None,
                    Read::Refresh { held } => Some(held),
                };
                if let Some(asking) = &mut asking {
                    // What is being asked for may be from before what made
                    // the list be refreshed.
                    asking.again = held.or(asking.again);
                    asking.guards.extend(guard);
                    continue;
                }
                if !sent
                    && let Some(known) = list.known().await
                    && !tell(&events, room, &list, Ok(known), Rest::Coming).await
                {
                    break;
                }
                sent = true;
                let mut next = Asking::new(&list, held.unwrap_or(false), busy.raise());
                next.guards.extend(guard);
                asking = Some(next);
            }
            () = async {
                match due {
                    Some(due) => tokio::time::sleep_until(due).await,
                    None => std::future::pending().await,
                }
            } => {
                let begun = Instant::now();
                let outcome = list.changed(&changes.users).await;
                let rest = list.rest(asking.is_some());
                let told = tell(&events, room, &list, outcome, rest).await;
                changes.shown();
                changes.took = begun.elapsed();
                if !told {
                    break;
                }
            }
        }
    }
}

/// Sends a list to the views; whether anybody is there to take it.
async fn tell(
    events: &mpsc::UnboundedSender<AccountEvent>,
    room: RoomKey,
    list: &List,
    outcome: MembersOutcome,
    rest: Rest,
) -> bool {
    log_read(&outcome, rest);
    let rights = moderation::rights(&list.room).await;
    let event = MembersEvent::List {
        room,
        outcome,
        rest,
        rights,
    };
    events.send(AccountEvent::Members(event)).is_ok()
}

/// The changes of a followed room that are not shown yet. A burst of them is
/// shown at once, a while after its first.
#[derive(Default)]
struct Changes {
    /// Whose membership changed.
    users: BTreeSet<OwnedUserId>,
    /// When to show them; `None` while there are none.
    due: Option<tokio::time::Instant>,
    /// Held until they are shown, so the idle signal waits for them.
    busy: Option<BusyGuard>,
    /// How long it took to show the last ones.
    took: Duration,
}

impl Changes {
    /// A change came: of a user's membership, or of the power levels.
    fn add(&mut self, user: Option<OwnedUserId>, busy: &Busy) {
        self.users.extend(user);
        if self.due.is_none() {
            let wait = SETTLE.saturating_add(self.took * 4);
            self.due = Some(tokio::time::Instant::now() + wait);
            self.busy = Some(busy.raise());
        }
    }

    /// They are on their way to the views.
    fn shown(&mut self) {
        self.users.clear();
        self.due = None;
        self.busy = None;
    }
}

/// What the homeserver was asked for and has not answered yet.
struct Asking {
    answer: Pin<Box<dyn Future<Output = Fetched> + Send>>,
    /// Whose membership changed since it was asked.
    users: BTreeSet<OwnedUserId>,
    /// Whether to ask again after the answer, and whether the store held
    /// every member before that.
    again: Option<bool>,
    /// The busy counts of the commands that wait for the answer.
    guards: Vec<BusyGuard>,
}

impl Asking {
    fn new(list: &List, held: bool, guard: BusyGuard) -> Self {
        let (client, keys, room) = (list.client.clone(), list.keys.clone(), list.room.clone());
        let answer = async move {
            if asks_itself(&room, held) {
                answered(&client, &keys, &room).await.map(Whole::Answer)
            } else {
                read_members(&client, &keys, &room).await.map(Whole::Stored)
            }
        };
        Self {
            answer: Box::pin(answer),
            users: BTreeSet::new(),
            again: None,
            guards: vec![guard],
        }
    }
}

/// Every member of a room, or why they could not be read.
type Fetched = Result<Whole, MembersError>;

/// Every member of a room.
enum Whole {
    /// From the SDK, whose store holds them.
    Stored(Vec<Member>),
    /// The homeserver's answer to this file, without those who left.
    Answer(BTreeMap<OwnedUserId, Member>),
}

/// A followed room, and what is held of its members beside the SDK's store.
struct List {
    client: Client,
    keys: Keys,
    room: matrix_sdk::Room,
    /// The members of a room with more than [`MANY`], as its homeserver last
    /// answered, with the changes that came since. The SDK's store does not
    /// take an answer that it did not ask for itself.
    answer: Option<BTreeMap<OwnedUserId, Member>>,
    /// Whose change the store could not give, so that the answer lacks it.
    /// It is read again with the next change.
    behind: BTreeSet<OwnedUserId>,
}

impl List {
    /// Which members the list may lack. `asking` says whether the homeserver
    /// is being asked.
    fn rest(&self, asking: bool) -> Rest {
        if self.room.are_members_synced() || super::membership::yet_to_join(&self.room) {
            Rest::Nothing
        } else if self.answer.is_some() && self.behind.is_empty() {
            Rest::SomeWhoLeft
        } else if asking {
            Rest::Coming
        } else {
            Rest::Unread
        }
    }

    /// The members the store knows, to show while the homeserver is asked
    /// for the rest; `None` when it is not going to be asked, or the store
    /// knows none.
    async fn known(&self) -> Option<Vec<Member>> {
        if self.room.are_members_synced() || super::membership::yet_to_join(&self.room) {
            return None;
        }
        let known = self.stored().await.ok()?;
        (!known.is_empty()).then_some(known)
    }

    /// The members the store knows.
    async fn stored(&self) -> MembersOutcome {
        let members = self
            .room
            .members_no_sync(listed())
            .await
            .map_err(|e| MembersError::Request(Box::new(e)))?;
        Ok(members_of(&self.client, &self.keys, &self.room, &members).await)
    }

    /// Takes what was asked for: the members to show. The membership of
    /// `users` changed since it was asked.
    async fn take(&mut self, fetched: Fetched, users: &BTreeSet<OwnedUserId>) -> MembersOutcome {
        match fetched? {
            Whole::Stored(members) => {
                self.answer = None;
                self.behind.clear();
                Ok(members)
            }
            Whole::Answer(mut answer) => {
                // Those who left are not in the answer.
                for member in self.stored().await? {
                    if member.membership == Membership::Left
                        && let Ok(user) = MatrixUserId::parse(&member.user_id)
                    {
                        answer.entry(user).or_insert(member);
                    }
                }
                self.answer = Some(answer);
                self.behind.clear();
                self.changed(users).await
            }
        }
    }

    /// The members after a change of the membership of `users` or of the
    /// power levels, which the SDK has written to its store: from the store,
    /// or from the answer held with those changes made to it.
    async fn changed(&mut self, users: &BTreeSet<OwnedUserId>) -> MembersOutcome {
        if self.room.are_members_synced() {
            // The SDK asked for them itself meanwhile, to send a message in
            // an encrypted room.
            self.answer = None;
            self.behind.clear();
        }
        let Some(answer) = &mut self.answer else {
            return self.stored().await;
        };
        let users = users.union(&self.behind).cloned().collect();
        self.behind = change(&self.client, &self.keys, &self.room, answer, users).await;
        Ok(answer.values().cloned().collect())
    }
}

/// Makes the changes to `answer` that the sync has brought since: of the
/// membership of `users`, and of the power levels. Whose change the store
/// could not give is answered.
async fn change(
    client: &Client,
    keys: &Keys,
    room: &matrix_sdk::Room,
    answer: &mut BTreeMap<OwnedUserId, Member>,
    users: BTreeSet<OwnedUserId>,
) -> BTreeSet<OwnedUserId> {
    let levels = room.power_levels_or_default().await;
    let mut behind = BTreeSet::new();
    for user in users {
        match room.get_member_no_sync(&user).await {
            Ok(Some(changed)) => {
                if let Some(changed) = member_of(client, keys, &levels, &changed) {
                    answer.insert(user, changed);
                }
            }
            Ok(None) => {}
            Err(_) => {
                behind.insert(user);
            }
        }
    }
    for (user, member) in answer.iter_mut() {
        member.stands_at(&levels, user);
    }
    behind
}

/// Logs a read's outcome by its count or its reason.
fn log_read(outcome: &MembersOutcome, rest: Rest) {
    match outcome {
        Ok(members) => {
            tracing::debug!(
                name: log_events::ACCOUNT_MEMBERS_LISTED,
                members = members.len(),
                rest = rest.name()
            );
        }
        Err(e) => {
            let Cause { why, status, code } = fault::cause(e);
            tracing::warn!(
                name: log_events::ACCOUNT_MEMBERS_FAILED,
                reason = e.name(),
                why,
                status,
                code
            );
        }
    }
}

/// The memberships the view lists.
fn listed() -> RoomMemberships {
    RoomMemberships::JOIN
        | RoomMemberships::INVITE
        | RoomMemberships::KNOCK
        | RoomMemberships::LEAVE
        | RoomMemberships::BAN
}

/// The room's joined, invited, asking, left and banned members of `room`, in the
/// SDK's order, read through `Room::members`: the store, or the account's
/// own homeserver when the store does not hold them all.
pub async fn list(client: &Client, keys: &Keys, room: RoomKey) -> MembersOutcome {
    let result = match keys.room_id(room).and_then(|id| client.get_room(&id)) {
        Some(sdk_room) => read_members(client, keys, &sdk_room).await,
        None => Err(MembersError::UnknownRoom),
    };
    log_read(&result, Rest::Nothing);
    result
}

/// Everybody of `room` but those who left, read anew from the account's own
/// homeserver, with the changes the sync brought while it answered.
pub async fn everybody(client: &Client, keys: &Keys, room: RoomKey) -> Option<Vec<Member>> {
    let sdk_room = client.get_room(&keys.room_id(room)?)?;
    let held = sdk_room.are_members_synced();
    sdk_room.mark_members_missing();
    if !asks_itself(&sdk_room, held) {
        let read = read_members(client, keys, &sdk_room).await;
        log_read(&read, Rest::Nothing);
        let mut members = read.ok()?;
        members.retain(|member| member.membership != Membership::Left);
        return Some(members);
    }
    let (changed, mut changes) = mpsc::unbounded_channel();
    let handler = sdk_room.add_event_handler(move |event: SyncRoomMemberEvent| {
        let changed = changed.clone();
        async move {
            let _gone = changed.send(event.state_key().clone());
        }
    });
    let _until_the_end = client.event_handler_drop_guard(handler);
    let mut answer = match answered(client, keys, &sdk_room).await {
        Ok(answer) => answer,
        Err(e) => {
            log_read(&Err(e), Rest::Unread);
            return None;
        }
    };
    let mut users = BTreeSet::new();
    while let Ok(user) = changes.try_recv() {
        users.insert(user);
    }
    let behind = change(client, keys, &sdk_room, &mut answer, users).await;
    let members: Vec<Member> = answer
        .into_values()
        .filter(|member| member.membership != Membership::Left)
        .collect();
    let read = Ok(members);
    // A pattern must not miss anybody.
    let whole = behind.is_empty();
    log_read(
        &read,
        if whole {
            Rest::SomeWhoLeft
        } else {
            Rest::Unread
        },
    );
    read.ok().filter(|_| whole)
}

/// Whether this file asks the homeserver for the members of `room`, rather
/// than the SDK: of a room with more than [`MANY`] whose members the store
/// does not all hold. Where it held them until a refresh (`held`), the SDK
/// asks: its store has to hold them again before a message is encrypted for
/// the room, and it could take in the answer before.
fn asks_itself(room: &matrix_sdk::Room, held: bool) -> bool {
    !held
        && !room.are_members_synced()
        && !super::membership::yet_to_join(room)
        && room.joined_members_count() > MANY
}

/// The members of `room` but those who left, as its homeserver answers them
/// within [`WHOLE`]. The SDK's store stays as it is: it counts the members as
/// missing, and asks for them itself where it needs every one, as before a
/// message in an encrypted room.
async fn answered(
    client: &Client,
    keys: &Keys,
    room: &matrix_sdk::Room,
) -> Result<BTreeMap<OwnedUserId, Member>, MembersError> {
    let mut request = get_member_events::v3::Request::new(room.room_id().to_owned());
    request.not_membership = Some(MembershipState::Leave);
    // The SDK counts the first try too: this is one more.
    let config = RequestConfig::new().timeout(WHOLE).retry_limit(2);
    let answer = client
        .send(request)
        .with_request_config(config)
        .await
        .map_err(|e| MembersError::Request(Box::new(e.into())))?;
    let levels = room.power_levels_or_default().await;
    let own = client.user_id();
    Ok(answer
        .chunk
        .iter()
        .filter_map(|event| {
            let event = event.deserialize().ok()?;
            let user = event.state_key().clone();
            let member = member(keys, &levels, own, &user, seen(&event))?;
            Some((user, member))
        })
        .collect())
}

/// What a member event says of the member.
#[derive(Clone, Copy)]
struct Seen<'a> {
    membership: &'a MembershipState,
    name: Option<&'a str>,
    avatar: Option<&'a MxcUri>,
    reason: Option<&'a str>,
}

/// What `event` says. A name and an avatar count only from the member, as for
/// the SDK: whoever bans or removes somebody could put any there.
fn seen(event: &RoomMemberEvent) -> Seen<'_> {
    match event {
        StateEvent::Original(event) => {
            let theirs = event.sender == event.state_key;
            Seen {
                membership: &event.content.membership,
                name: event.content.displayname.as_deref().filter(|_| theirs),
                avatar: event.content.avatar_url.as_deref().filter(|_| theirs),
                reason: event.content.reason.as_deref(),
            }
        }
        StateEvent::Redacted(event) => Seen {
            membership: &event.content.membership,
            name: None,
            avatar: None,
            reason: None,
        },
    }
}

/// The view's member of `user`; `None` for a membership it does not list.
fn member(
    keys: &Keys,
    levels: &RoomPowerLevels,
    own: Option<&MatrixUserId>,
    user: &MatrixUserId,
    seen: Seen<'_>,
) -> Option<Member> {
    let mut member = Member {
        user: keys.user(user),
        display_name: seen.name.map(ToOwned::to_owned),
        user_id: user.to_string(),
        own: own == Some(user),
        membership: membership(seen.membership)?,
        power: Power::Level(0),
        listed: false,
        role: Role::User,
        reason: seen
            .reason
            .map(str::trim)
            .filter(|reason| !reason.is_empty())
            .map(ToOwned::to_owned),
        face: keys.user_face(user, seen.avatar),
    };
    member.stands_at(levels, user);
    Some(member)
}

impl Member {
    /// Gives the member the power and the role `levels` give `user`.
    fn stands_at(&mut self, levels: &RoomPowerLevels, user: &MatrixUserId) {
        let level = levels.for_user(user);
        self.power = power_of(level);
        self.role = role(&RoomMemberRole::suggested_role_for_power_level(level));
        self.listed = levels.users.contains_key(user);
    }
}

/// The view's member of the SDK's.
fn member_of(
    client: &Client,
    keys: &Keys,
    levels: &RoomPowerLevels,
    m: &RoomMember,
) -> Option<Member> {
    let seen = Seen {
        membership: m.membership(),
        name: m.display_name(),
        avatar: m.avatar_url(),
        reason: m.event().reason(),
    };
    member(keys, levels, client.user_id(), m.user_id(), seen)
}

/// The view's members of the SDK's.
async fn members_of(
    client: &Client,
    keys: &Keys,
    room: &matrix_sdk::Room,
    members: &[RoomMember],
) -> Vec<Member> {
    let levels = room.power_levels_or_default().await;
    members
        .iter()
        .filter_map(|m| member_of(client, keys, &levels, m))
        .collect()
}

/// Every member of `room` through the SDK, which asks the homeserver when its
/// store does not hold them all. Nothing is asked about a room the account is
/// yet to join.
async fn read_members(client: &Client, keys: &Keys, room: &matrix_sdk::Room) -> MembersOutcome {
    let members = if super::membership::yet_to_join(room) {
        room.members_no_sync(listed()).await
    } else {
        room.members(listed()).await
    }
    .map_err(|e| MembersError::Request(Box::new(e)))?;
    Ok(members_of(client, keys, room, &members).await)
}

/// Whom the account may mention in `room`: from the store, and with `full`
/// from its homeserver where the store does not hold every member.
pub async fn mentionable(
    client: &Client,
    keys: &Keys,
    room: RoomKey,
    full: bool,
) -> Option<Mentionable> {
    let sdk_room = client.get_room(&keys.room_id(room)?)?;
    let present = RoomMemberships::JOIN | RoomMemberships::INVITE | RoomMemberships::BAN;
    let members = if full && !super::membership::yet_to_join(&sdk_room) {
        sdk_room.members(present).await
    } else {
        sdk_room.members_no_sync(present).await
    }
    .ok()?;
    let own = sdk_room.own_user_id();
    let everyone = sdk_room
        .power_levels()
        .await
        .is_ok_and(|levels| levels.user_can_trigger_room_notification(own));
    let (banned, people): (Vec<_>, Vec<_>) = members
        .iter()
        .filter(|m| m.user_id() != own)
        .partition(|m| *m.membership() == MembershipState::Ban);
    let candidates = |members: Vec<&RoomMember>| {
        members
            .into_iter()
            .map(|m| Candidate {
                user: keys.user(m.user_id()),
                display_name: m.display_name().map(ToOwned::to_owned),
                user_id: m.user_id().to_string(),
                face: keys.user_face(m.user_id(), m.avatar_url()),
            })
            .collect()
    };
    Some(Mentionable {
        people: candidates(people),
        banned: candidates(banned),
        everyone,
        whole: sdk_room.are_members_synced(),
    })
}

/// The view's membership of an SDK membership; `None` for one it does not
/// list (one ruma does not know).
pub(super) fn membership(state: &MembershipState) -> Option<Membership> {
    match state {
        MembershipState::Join => Some(Membership::Joined),
        MembershipState::Invite => Some(Membership::Invited),
        MembershipState::Knock => Some(Membership::Asking),
        MembershipState::Leave => Some(Membership::Left),
        MembershipState::Ban => Some(Membership::Banned),
        _ => None,
    }
}

/// A member's power level as the SDK reads it. ruma's `Int` is the
/// canonical JSON range, which fits an `i64`.
pub(super) fn power(member: &RoomMember) -> Power {
    power_of(member.power_level())
}

/// The view's power level of ruma's.
pub(super) fn power_of(level: UserPowerLevel) -> Power {
    match level {
        UserPowerLevel::Int(level) => Power::Level(i64::from(level)),
        // `Infinite`, and any variant a later ruma adds, which is above
        // every number as `Infinite` is.
        _ => Power::Creator,
    }
}

/// The view's role of the SDK's.
pub(super) fn role(role: &RoomMemberRole) -> Role {
    match role {
        RoomMemberRole::Creator => Role::Creator,
        RoomMemberRole::Administrator => Role::Administrator,
        RoomMemberRole::Moderator => Role::Moderator,
        RoomMemberRole::User => Role::User,
    }
}

/// What the core's answer has the actor do about a member's direct room.
enum ChatStep {
    /// Open this joined direct room.
    Open(RoomKey),
    /// Create a direct room with this user: the core answered `Chat`.
    Create(OwnedUserId),
    /// Ask first whether to: the core answered `AskChat`.
    Ask(OwnedUserId),
}

/// What opens for `member`: the core's `link_opens` over the client's
/// direct rooms with them, as a link to the member opens one
/// (`super::links`), with `confirmed` saying whether the user agreed to a
/// new chat. Without it the answer is a joined direct room or a question.
fn chat(
    client: &Client,
    keys: &Keys,
    member: UserKey,
    confirmed: bool,
) -> Result<ChatStep, ChatError> {
    let user = keys.user_id(member).ok_or(ChatError::NoSuchMember)?;
    // The core's parser reads the ruma identifier; a refusal there is an
    // error, never a panic (TODO.md, Matrix links in the shell).
    let parsed = UserId::parse(user.as_str()).map_err(|_refused| ChatError::Identifier)?;
    let uri = MatrixUri::of_user(&parsed);
    let rooms: Vec<matrix_sdk::Room> = client.get_dm_rooms(&user).collect();
    match links::opens(&uri, &rooms, keys, confirmed) {
        LinkOpens::Room { room, .. } => Ok(ChatStep::Open(RoomKey(room))),
        LinkOpens::Chat => Ok(ChatStep::Create(user)),
        LinkOpens::AskChat => Ok(ChatStep::Ask(user)),
        // Never the answer for a user (LA-9).
        LinkOpens::AskJoin | LinkOpens::Join => Err(ChatError::NoChat(None)),
    }
}

/// Logs a member's direct-room answer, without what it named.
fn log_chat(answer: &ChatOutcome) {
    match answer {
        Ok(room) => {
            tracing::debug!(name: log_events::ACCOUNT_MEMBER_CHAT_FOUND, room = room.0);
        }
        Err(e) => tracing::info!(
            name: log_events::ACCOUNT_MEMBER_CHAT_REFUSED,
            reason = e.reason()
        ),
    }
}
