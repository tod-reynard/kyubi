// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a room is, for the room info view
//! ([D362](../../../docs/architecture.md#decision-records);
//! [ui-and-keyboard.md, Room info](../../../../docs/ui-and-keyboard.md#room-info)).
//!
//! The UI sends [`RoomInfoCommand`]s inside `Command::RoomInfo` and drains
//! [`RoomInfoEvent`]s from `AccountEvent::RoomInfo`. This file is SDK glue
//! and conversion (D18). Everything is read from the account's own store,
//! so opening the view asks no server for anything, and a followed room is
//! read again whenever the account's sync changes what the SDK holds of it.
//! Where its keys go is read again when the settings or the key backup change
//! (D1421).
//!
//! The room's address and its ID go to the UI as text to draw and copy
//! only: they are in no label, snapshot, accessibility ID or log (D92).

use std::collections::HashMap;
use std::pin::pin;
use std::time::Duration;

use futures_util::StreamExt as _;
use kyubi_core::key_backup::Told;
use matrix_sdk::ruma::events::StateEventType;
use matrix_sdk::ruma::events::room::history_visibility::HistoryVisibility;
use matrix_sdk::ruma::events::room::join_rules::JoinRule as SdkJoinRule;
use matrix_sdk::{Client, Room, RoomState};
use tokio::sync::{mpsc, watch};
use tokio::task::{AbortHandle, JoinSet};
use tracing::Instrument as _;

use super::actor::{AccountEvent, Busy};
use super::avatars::Face;
use super::backup_rooms::BackupParts;
use super::encrypted_state::{ENCRYPTED, StateMarks, known_on, room_name};
use super::faces;
use super::members::{self, Power, Role};
use super::room_upgrade::{self, Linked};
use super::rows::{Keys, RoomKey};
use super::spaces::JoinRule;
use super::topic::{self, Topic};

/// A room info command from the UI.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoomInfoCommand {
    /// Send what the room is as [`RoomInfoEvent::Read`], and again whenever
    /// it changes, until [`RoomInfoCommand::Close`].
    Open {
        /// The room.
        room: RoomKey,
    },
    /// Stop following the room.
    Close {
        /// The room.
        room: RoomKey,
    },
}

/// Who can read a room's messages, and from when.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum History {
    /// Anyone, without joining.
    World,
    /// Its members, from the beginning.
    Shared,
    /// Its members, from when they were invited.
    Invited,
    /// Its members, from when they joined.
    Joined,
    /// A rule ruma does not know.
    Other,
}

impl History {
    /// The written-out name, for snapshots.
    pub const fn name(self) -> &'static str {
        match self {
            Self::World => "world_readable",
            Self::Shared => "shared",
            Self::Invited => "invited",
            Self::Joined => "joined",
            Self::Other => "other",
        }
    }
}

/// What a room is, as the account's store has it.
#[derive(Clone, PartialEq, Eq)]
pub struct RoomDetails {
    /// Its display name as the SDK computed it.
    pub name: String,
    /// Its topic, if it has one.
    pub topic: Option<Topic>,
    /// Whether the account may change the topic.
    pub may_set_topic: bool,
    /// Its avatar and colour seed.
    pub face: Face,
    /// Its main address, if it has one. Text to draw and copy only (D92).
    pub address: Option<String>,
    /// Its ID. Text to draw and copy only (D92).
    pub id: String,
    /// Whether it is a direct chat.
    pub direct: bool,
    /// How many members have joined it.
    pub joined: u64,
    /// How many are invited to it.
    pub invited: u64,
    /// Whether it is encrypted; none while the account does not know.
    pub encrypted: Option<bool>,
    /// Who can join it.
    pub join_rule: JoinRule,
    /// Who can read its messages, and from when.
    pub history: History,
    /// The account's own role and power level, once its store has them.
    pub own: Option<(Role, Power)>,
    /// Its room version.
    pub version: Option<String>,
    /// How it has its name, topic and picture, if its state is encrypted.
    pub sealed: Option<StateMarks>,
    /// Where its keys go from this device.
    pub room_keys: Told,
    /// The room that replaced it, and the one it replaced (D1266).
    pub linked: Linked,
}

impl std::fmt::Debug for RoomDetails {
    /// Without what names the room.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RoomDetails")
            .field("joined", &self.joined)
            .field("invited", &self.invited)
            .field("encrypted", &self.encrypted)
            .field("join_rule", &self.join_rule)
            .field("history", &self.history)
            .field("own", &self.own)
            .field("room_keys", &self.room_keys)
            .finish_non_exhaustive()
    }
}

/// What the actor tells the UI about a followed room.
#[derive(Debug)]
pub enum RoomInfoEvent {
    /// What the room is, or none for a room the account does not know.
    Read {
        /// The room.
        room: RoomKey,
        /// What it is.
        details: Option<Box<RoomDetails>>,
    },
}

/// The rooms the account's room info views follow.
pub struct RoomInfos {
    client: Client,
    keys: Keys,
    events: mpsc::UnboundedSender<AccountEvent>,
    busy: Busy,
    backup: Option<BackupParts>,
    open: HashMap<RoomKey, AbortHandle>,
    /// The tasks of the rooms followed, and of others until they ended.
    tasks: JoinSet<()>,
}

impl RoomInfos {
    /// None followed.
    pub fn new(
        client: Client,
        keys: Keys,
        events: mpsc::UnboundedSender<AccountEvent>,
        busy: Busy,
    ) -> Self {
        Self {
            client,
            keys,
            events,
            busy,
            backup: None,
            open: HashMap::new(),
            tasks: JoinSet::new(),
        }
    }

    /// With what says where a room's keys go.
    #[must_use]
    pub fn with_backup(self, backup: Option<BackupParts>) -> Self {
        Self { backup, ..self }
    }

    /// Carries out a command.
    pub fn command(&mut self, command: RoomInfoCommand) {
        match command {
            RoomInfoCommand::Open { room } => self.follow(room),
            RoomInfoCommand::Close { room } => {
                if let Some(task) = self.open.remove(&room) {
                    task.abort();
                }
            }
        }
    }

    fn follow(&mut self, key: RoomKey) {
        if let Some(stale) = self.open.remove(&key) {
            stale.abort();
        }
        while self.tasks.try_join_next().is_some() {}
        let room = self
            .keys
            .room_id(key)
            .and_then(|id| self.client.get_room(&id));
        let events = self.events.clone();
        let send = move |details: Option<RoomDetails>| {
            let details = details.map(Box::new);
            events
                .send(AccountEvent::RoomInfo(RoomInfoEvent::Read {
                    room: key,
                    details,
                }))
                .is_ok()
        };
        let Some(room) = room else {
            let _gone = send(None);
            return;
        };
        let keys = self.keys.clone();
        let backup = self.backup.clone();
        let mut first = Some(self.busy.raise());
        let task = self.tasks.spawn(
            async move {
                // Subscribed before the first read, so no change is missed.
                let mut changes = room.subscribe_info();
                let mut backups = pin!(room.client().encryption().backups().state_stream());
                let mut settings = backup.as_ref().map(|b| b.rooms().watch_settings());
                let mut sent: Option<RoomDetails> = None;
                let mut topic = topic::Held::default();
                let mut keys_moved = true;
                loop {
                    let mut details = read(&keys, &room, &mut topic).await;
                    details.room_keys = match (&backup, &sent) {
                        (None, _) => Told::Unknown,
                        (Some(_), Some(sent))
                            if !keys_moved && sent.encrypted == details.encrypted =>
                        {
                            sent.room_keys
                        }
                        (Some(backup), _) => backup.told(&room).await,
                    };
                    // Most changes of what the SDK holds are of a room's
                    // counts, which this view does not show.
                    if sent.as_ref() != Some(&details) && !send(Some(details.clone())) {
                        return;
                    }
                    sent = Some(details);
                    drop(first.take());
                    keys_moved = tokio::select! {
                        change = changes.next() => match change {
                            Some(_) => false,
                            None => return,
                        },
                        Some(_) = backups.next() => true,
                        () = changed(settings.as_mut()) => true,
                        // Nothing tells when a room leaves a space, whose
                        // setting it had.
                        () = tokio::time::sleep(ASK_AGAIN) => true,
                    };
                }
            }
            .in_current_span(),
        );
        self.open.insert(key, task);
    }

    /// Stops following every room, and returns once no task holds the client
    /// any more.
    pub async fn stop(&mut self) {
        self.open.clear();
        self.tasks.shutdown().await;
    }
}

/// How often an open view asks again where a room's keys go.
const ASK_AGAIN: Duration = Duration::from_secs(60);

/// Ends once what `settings` counts has changed, and never without them.
async fn changed(settings: Option<&mut watch::Receiver<u64>>) {
    if let Some(settings) = settings
        && settings.changed().await.is_ok()
    {
        return;
    }
    std::future::pending::<()>().await;
}

/// What `room` is, from the account's store alone, but for where its keys go.
async fn read(keys: &Keys, room: &Room, topic: &mut topic::Held) -> RoomDetails {
    let own = room
        .get_member_no_sync(room.own_user_id())
        .await
        .ok()
        .flatten();
    let joined = room.state() == RoomState::Joined;
    let may_set_topic = joined
        && own.as_ref().is_some_and(|member| {
            // An encrypted one needs the level of the encrypted event too.
            member.can_send_state(StateEventType::RoomTopic)
                && (!known_on(keys, room) || member.can_send_state(StateEventType::from(ENCRYPTED)))
        });
    let own = own.map(|member| {
        (
            members::role(&member.suggested_role_for_power_level()),
            members::power(&member),
        )
    });
    let direct = room.direct_targets_length();
    let encryption = room.encryption_state();
    RoomDetails {
        name: room_name(keys, room).unwrap_or_default(),
        topic: topic.read(keys, room).await,
        may_set_topic,
        face: faces::room_face(keys, room).await,
        address: room.canonical_alias().map(|alias| alias.to_string()),
        id: room.room_id().to_string(),
        direct: direct != 0,
        joined: room.joined_members_count(),
        invited: room.invited_members_count(),
        encrypted: (!encryption.is_unknown()).then(|| encryption.is_encrypted()),
        join_rule: join_rule(room.join_rule().as_ref()),
        history: history(&room.history_visibility_or_default()),
        own,
        version: room.version().map(|version| version.to_string()),
        sealed: keys.sealed_state().marks(room.room_id()),
        room_keys: Told::Unknown,
        linked: room_upgrade::linked(keys, room).await,
    }
}

fn join_rule(rule: Option<&SdkJoinRule>) -> JoinRule {
    match rule {
        Some(SdkJoinRule::Public) => JoinRule::Public,
        Some(SdkJoinRule::Invite) => JoinRule::Invite,
        Some(SdkJoinRule::Knock) => JoinRule::Knock,
        Some(SdkJoinRule::Restricted(_)) => JoinRule::Restricted,
        Some(SdkJoinRule::KnockRestricted(_)) => JoinRule::KnockRestricted,
        Some(SdkJoinRule::Private) => JoinRule::Private,
        _ => JoinRule::Other,
    }
}

fn history(visibility: &HistoryVisibility) -> History {
    match visibility {
        HistoryVisibility::WorldReadable => History::World,
        HistoryVisibility::Shared => History::Shared,
        HistoryVisibility::Invited => History::Invited,
        HistoryVisibility::Joined => History::Joined,
        _ => History::Other,
    }
}
