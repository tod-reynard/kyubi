// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Which servers a link to a room, or to a message of one, names
//! ([D1320](../../../../docs/architecture.md#decision-records)).
//!
//! matrix-sdk's `Room::route` picks them among the members its store holds.
//! Of a room whose members were loaded as they wrote, those are the user's
//! own accounts and a few others, so a link named the user's homeservers
//! (bug B1680). Here the room's servers are listed for
//! `kyubi_core::link_servers::choose` (component 221), which takes the room's
//! addresses first and leaves the user's own servers out. All of it is read
//! from the store, but for the member list, which the account's homeserver is
//! asked for where the core wants it and the link is not one in a message.
//!
//! Server names are identifiers: nothing here logs one.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use kyubi_core::link_servers::{Choice, OwnServer, Server, Whose, by_address, choose, in_message};
use matrix_sdk::deserialized_responses::SyncOrStrippedState;
use matrix_sdk::ruma::events::SyncStateEvent;
use matrix_sdk::ruma::events::room::server_acl::RoomServerAclEventContent;
use matrix_sdk::ruma::{OwnedServerName, RoomAliasId, ServerName, UserId};
use matrix_sdk::{Room, RoomMemberships, RoomState};

use super::members::{Power, power};
use super::own_users::ProfileUsers;
use super::room_settings::{self, RoomSettingsLookups};
use crate::fault;
use crate::storage::AcctId;

/// Whether a link may name a server of the user's own.
const OWN_SERVER: &str = "privacy.links.own_server";

/// How long a link that is copied waits for the member list.
const MEMBERS_LIMIT: Duration = Duration::from_secs(20);

/// What tells an account's links which servers are the user's, and whether
/// they may be named. Clones share it.
#[derive(Clone, Default)]
pub(super) struct LinkServers(Arc<Mutex<Told>>);

#[derive(Clone, Default)]
struct Told {
    acct: Option<AcctId>,
    settings: Option<RoomSettingsLookups>,
    users: Option<ProfileUsers>,
}

/// What the servers of a room are for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Purpose {
    /// A link that is copied, for which the user can be asked. The homeserver
    /// is asked who is in the room where the store knows too little.
    Copied,
    /// A message of this account. It doesn't wait for a homeserver.
    Sent,
    /// A message that any account may send (D236). Nor does this.
    SentByAny,
    /// The entry of a room in a space, or of a space in a room, which others
    /// join through for years. It names a server always, since Matrix takes
    /// one without for no entry, and the homeserver is asked as for a link that
    /// is copied.
    Listed,
}

/// The servers a link names.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Named {
    /// The servers, the best first.
    pub(super) servers: Vec<OwnedServerName>,
    /// Whether they are all the user's own, and the user has to agree.
    pub(super) asks: bool,
}

impl LinkServers {
    /// Has the links of `acct` read their setting by `settings`, and the
    /// user's accounts from `users`.
    pub(super) fn tell(
        &self,
        acct: AcctId,
        settings: Option<RoomSettingsLookups>,
        users: Option<ProfileUsers>,
    ) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Told {
            acct: Some(acct),
            settings,
            users,
        };
    }

    fn told(&self) -> Told {
        let told = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        told.clone()
    }

    /// The servers that a link to `room` names.
    ///
    /// # Errors
    ///
    /// The store could not give the room's members or its server ACL.
    pub(super) async fn of_room(&self, room: &Room, purpose: Purpose) -> matrix_sdk::Result<Named> {
        let own = match purpose {
            Purpose::Listed => OwnServer::Ask,
            Purpose::Copied | Purpose::Sent | Purpose::SentByAny => self.own_server(room).await,
        };
        let (names, mut choice) = self.choose(room, own).await?;
        match purpose {
            Purpose::Sent | Purpose::SentByAny => {
                let servers = in_message(choice, purpose == Purpose::SentByAny);
                return Ok(Named {
                    servers: picked(&names, &servers),
                    asks: false,
                });
            }
            Purpose::Copied | Purpose::Listed if !choice.unsure => {
                return Ok(named(&names, &choice));
            }
            Purpose::Copied | Purpose::Listed => {}
        }
        match tokio::time::timeout(MEMBERS_LIMIT, room.sync_members()).await {
            Ok(Ok(())) => {
                let names;
                (names, choice) = self.choose(room, own).await?;
                Ok(named(&names, &choice))
            }
            // The core's answer over what is known stands.
            Ok(Err(error)) => {
                fault::failed("link_members", &error);
                Ok(named(&names, &choice))
            }
            Err(_late) => Ok(named(&names, &choice)),
        }
    }

    /// Whether a link in a message may name `room` by its address `alias`.
    pub(super) async fn by_address(&self, room: &Room, alias: &RoomAliasId) -> bool {
        let whose = self.whose(room.own_user_id(), alias.server_name());
        by_address(whose, self.own_server(room).await)
    }

    /// Whose the server `name` is, where `asked` is the account that is asked.
    fn whose(&self, asked: &UserId, name: &ServerName) -> Whose {
        if name == asked.server_name() {
            return Whose::Asked;
        }
        let users = self.told().users;
        let users = users.map_or_else(Vec::new, |users| users.read_every());
        if users.iter().any(|user| user.server_name() == name) {
            Whose::User
        } else {
            Whose::Others
        }
    }

    /// `privacy.links.own_server` for `room`; `ask` where it can't be read.
    async fn own_server(&self, room: &Room) -> OwnServer {
        let told = self.told();
        let (Some(acct), Some(settings)) = (told.acct, told.settings) else {
            return OwnServer::Ask;
        };
        let inputs = room_settings::read_inputs(&room.client(), room).await;
        let wanted = [OWN_SERVER.to_owned()];
        let values = settings.ask(&acct.to_string(), &inputs, &wanted).await;
        let value = values.and_then(|values| values.into_iter().next().flatten());
        match value.as_ref().and_then(serde_json::Value::as_str) {
            Some("never") => OwnServer::Never,
            Some("allow") => OwnServer::Allow,
            _ => OwnServer::Ask,
        }
    }

    /// The servers the store knows of in `room`, in the order of their names,
    /// and the core's choice of them.
    async fn choose(
        &self,
        room: &Room,
        own: OwnServer,
    ) -> matrix_sdk::Result<(Vec<OwnedServerName>, Choice)> {
        // Read before the members: a list that is whole now stays whole.
        let complete = room.are_members_synced();
        let acl = acl(room).await?;
        let asked = room.own_user_id();
        let mut servers: BTreeMap<OwnedServerName, Server> = BTreeMap::new();
        let aliases = room.canonical_alias().into_iter().chain(room.alt_aliases());
        for (place, alias) in (0..).zip(aliases) {
            let server = at(&mut servers, alias.server_name());
            server.address.get_or_insert(place);
        }
        // The account itself is in the room, whatever the store holds.
        let mut met = false;
        for member in room.members_no_sync(RoomMemberships::JOIN).await? {
            met |= member.user_id() == asked;
            let level = match power(&member) {
                Power::Level(level) => level,
                Power::Creator => i64::MAX,
            };
            let server = at(&mut servers, member.user_id().server_name());
            server.people = server.people.saturating_add(1);
            server.power = server.power.max(level);
        }
        if !met && room.state() == RoomState::Joined {
            let server = at(&mut servers, asked.server_name());
            server.people = server.people.saturating_add(1);
        }
        for (name, server) in &mut servers {
            server.whose = self.whose(asked, name);
            server.open =
                !name.is_ip_literal() && acl.as_ref().is_none_or(|acl| acl.is_allowed(name));
        }
        let (names, facts): (Vec<_>, Vec<_>) = servers.into_iter().unzip();
        let choice = choose(&facts, complete, own);
        Ok((names, choice))
    }
}

/// The entry of the server `name`, made where there is none.
fn at<'a>(servers: &'a mut BTreeMap<OwnedServerName, Server>, name: &ServerName) -> &'a mut Server {
    servers.entry(name.to_owned()).or_insert(Server {
        address: None,
        power: i64::MIN,
        people: 0,
        whose: Whose::Others,
        open: false,
    })
}

/// What `choice` picked of `names`.
fn named(names: &[OwnedServerName], choice: &Choice) -> Named {
    Named {
        servers: picked(names, &choice.servers),
        asks: choice.asks,
    }
}

/// The names at `places`.
fn picked(names: &[OwnedServerName], places: &[usize]) -> Vec<OwnedServerName> {
    let places = places.iter();
    places.filter_map(|&at| names.get(at).cloned()).collect()
}

/// The room's server ACL, if it has one that can be read, as matrix-sdk's
/// `Room::route` reads it.
async fn acl(room: &Room) -> matrix_sdk::Result<Option<RoomServerAclEventContent>> {
    let event = room
        .get_state_event_static::<RoomServerAclEventContent>()
        .await?;
    Ok(event
        .and_then(|event| event.deserialize().ok())
        .and_then(|event| match event {
            SyncOrStrippedState::Sync(SyncStateEvent::Original(event)) => Some(event.content),
            SyncOrStrippedState::Sync(SyncStateEvent::Redacted(_)) => None,
            SyncOrStrippedState::Stripped(event) => Some(event.content),
        }))
}

#[cfg(test)]
#[path = "link_servers_tests.rs"]
mod tests;
