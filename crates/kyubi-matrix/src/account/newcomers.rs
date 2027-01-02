// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Who came into a room in the last minutes, for `/kick` and `/ban` with
//! `--joined` ([D1262](../../../../docs/architecture.md#decision-records)).
//!
//! [`run`] reads a room's member events from the newest back and hands each
//! to the core's `kyubi_core::cleanup::Arrivals` as what the event itself
//! says. The core says who came in, of whom that is not known, who is
//! spared, and when enough was read. Nothing is changed here, and what comes
//! of it is a list for the question about the act.

use kyubi_core::cleanup::{self, Before, Change};
use kyubi_core::command::matches_pattern;
use kyubi_core::moderation::Act;
use kyubi_core::sweep::Range;
use matrix_sdk::Client;
use matrix_sdk::ruma::api::client::filter::RoomEventFilter;
use matrix_sdk::ruma::api::client::message::get_message_events;
use matrix_sdk::ruma::api::{Direction, MatrixVersion};
use matrix_sdk::ruma::{OwnedUserId, UserId};
use serde::Deserialize;

use super::deleting::{PAGE, Who, is_there, or_none};
use super::moderation::{Failure, Standing, once, patiently, room_of, unread};
use super::rows::{Keys, RoomKey, UserKey};
use super::steer::Stop;
use crate::log_events;

/// The type of the events that are read.
const MEMBER: &str = "m.room.member";

/// Who is looked for.
#[derive(Clone, PartialEq, Eq)]
pub struct Search {
    /// The rooms, in this order.
    pub rooms: Vec<RoomKey>,
    /// How far back.
    pub range: Range,
    /// What is to be done to them: a ban takes those who left again too.
    pub act: Act,
    /// Of these people alone; empty for everybody.
    pub who: Vec<Who>,
}

/// Shows how many there are and nobody (D22).
impl std::fmt::Debug for Search {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Search")
            .field("rooms", &self.rooms.len())
            .field("who", &self.who.len())
            .finish_non_exhaustive()
    }
}

/// Somebody who came into a room in the span.
#[derive(Clone, PartialEq, Eq)]
pub struct Newcomer {
    /// The room they came into.
    pub room: RoomKey,
    /// Who it is.
    pub user: UserKey,
    /// Their display name there, if they have one.
    pub name: Option<String>,
    /// Their user ID. Text to draw only (D92).
    pub id: String,
}

/// Names nobody (D22).
impl std::fmt::Debug for Newcomer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Newcomer").finish_non_exhaustive()
    }
}

/// What a search came to.
#[derive(Debug, Default)]
pub struct Arrived {
    /// Who came in, by room, the last to come first.
    pub people: Vec<Newcomer>,
    /// Of how many, over all rooms, it is not known whether they came in or
    /// were there before: the homeserver does not say.
    pub unclear: usize,
    /// The rooms that could not be read to the end of the span, and why.
    /// Nobody of theirs is among the people.
    pub missed: Vec<(RoomKey, Failure)>,
}

/// A member event, as far as it is read.
#[derive(Deserialize)]
struct Seen {
    #[serde(rename = "type")]
    kind: String,
    state_key: OwnedUserId,
    #[serde(default)]
    origin_server_ts: u64,
    #[serde(default)]
    content: SeenContent,
    #[serde(default)]
    unsigned: SeenUnsigned,
}

#[derive(Default, Deserialize)]
struct SeenContent {
    /// Its sender writes this: of the wrong shape it is not there.
    #[serde(default, deserialize_with = "or_none")]
    membership: Option<String>,
}

#[derive(Default, Deserialize)]
struct SeenUnsigned {
    #[serde(default, deserialize_with = "before")]
    prev_content: Option<Before>,
    #[serde(default, deserialize_with = "is_there")]
    replaces_state: bool,
}

/// What a `prev_content` says, whatever shape it has.
fn before<'de, D: serde::Deserializer<'de>>(from: D) -> Result<Option<Before>, D::Error> {
    let content = serde_json::Value::deserialize(from)?;
    if content.is_null() {
        return Ok(None);
    }
    let membership = content.get("membership").and_then(|value| value.as_str());
    Ok(Some(match membership {
        Some("join") => Before::In,
        Some(_) => Before::NotIn,
        None => Before::Unreadable,
    }))
}

/// Whether the homeserver promises to name what an event replaced, as v1.19
/// of the specification does (CU-11). One whose versions can't be read
/// promises nothing.
async fn names_replaced(client: &Client, stop: &mut Stop) -> bool {
    let held = client.supported_versions_cached().await.ok().flatten();
    let supported = match held {
        Some(held) => held,
        None => {
            let asked = patiently(stop, || async {
                let asked = client.fetch_server_versions(Some(once())).await;
                asked.map_err(Into::into)
            });
            let Ok(answer) = asked.await else {
                return false;
            };
            answer.as_supported_versions()
        }
    };
    let promises = |version: &MatrixVersion| *version >= MatrixVersion::V1_19;
    supported.versions.iter().any(promises)
}

/// A search on its way.
struct Reading<'a> {
    client: &'a Client,
    keys: &'a Keys,
    search: &'a Search,
    stop: Stop,
    names_replaced: bool,
    events: usize,
    arrived: Arrived,
}

impl Reading<'_> {
    fn named(&self, person: &UserId) -> bool {
        self.search.who.is_empty()
            || self.search.who.iter().any(|who| match who {
                Who::User(user) => self.keys.user_id(*user).is_some_and(|id| id == person),
                Who::Pattern(pattern) => {
                    matches_pattern(pattern.as_bytes(), person.as_str().as_bytes())
                }
            })
    }

    /// Reads the member events of one room back until the core has enough.
    async fn room(&mut self, key: RoomKey) -> Result<(), Failure> {
        let room = room_of(self.client, self.keys, key)?;
        let standing = Standing::held(&room).await?;
        let everybody = standing.rights().users_default;
        let mut arrivals =
            cleanup::Arrivals::begin(self.search.range, everybody, self.names_replaced);
        let mut from = None;
        while !arrivals.over() {
            let mut request = get_message_events::v3::Request::new(
                room.room_id().to_owned(),
                Direction::Backward,
            );
            request.from = from.take();
            request.limit = PAGE.into();
            let mut filter = RoomEventFilter::default();
            filter.types = Some(vec![MEMBER.to_owned()]);
            request.filter = filter;
            let page = patiently(&mut self.stop, || {
                let request = self
                    .client
                    .send(request.clone())
                    .with_request_config(once());
                async move { request.await.map_err(Into::into) }
            })
            .await
            .map_err(unread)?;
            for raw in &page.chunk {
                self.events += 1;
                // One about nobody who can be named says nothing here.
                let Ok(seen) = raw.deserialize_as_unchecked::<Seen>() else {
                    continue;
                };
                if seen.kind != MEMBER {
                    continue;
                }
                let person = standing.person(&seen.state_key, None);
                arrivals.read(Change {
                    user: self.keys.user(&seen.state_key).0,
                    at_ms: seen.origin_server_ts,
                    in_now: seen.content.membership.as_deref() == Some("join"),
                    before: seen.unsigned.prev_content.unwrap_or(Before::Absent),
                    replaces: seen.unsigned.replaces_state,
                    own: person.own,
                    power: person.power,
                    named: self.named(&seen.state_key),
                });
            }
            from = page.end;
            if from.is_none() {
                break;
            }
        }
        let newcomers = arrivals.newcomers(self.search.act);
        self.arrived.unclear += newcomers.unclear.len();
        for user in newcomers.entered.into_iter().map(UserKey) {
            let Some(id) = self.keys.user_id(user) else {
                continue;
            };
            let member = room.get_member_no_sync(&id).await.ok().flatten();
            self.arrived.people.push(Newcomer {
                room: key,
                user,
                name: member.and_then(|member| member.display_name().map(ToOwned::to_owned)),
                id: id.to_string(),
            });
        }
        Ok(())
    }
}

/// Finds who came into the rooms of `search` in its span. Every request only
/// reads (inventory row 68). `None` once it is stopped.
pub async fn run(client: &Client, keys: &Keys, search: &Search, mut stop: Stop) -> Option<Arrived> {
    let names_replaced = names_replaced(client, &mut stop).await;
    let mut reading = Reading {
        client,
        keys,
        search,
        stop,
        names_replaced,
        events: 0,
        arrived: Arrived::default(),
    };
    for room in &search.rooms {
        match reading.room(*room).await {
            Ok(()) => {}
            Err(Failure::Stopped) => return None,
            Err(failure) => reading.arrived.missed.push((*room, failure)),
        }
    }
    let arrived = reading.arrived;
    tracing::info!(
        name: log_events::ACCOUNT_ARRIVALS_READ,
        rooms = search.rooms.len(),
        read = reading.events,
        found = arrived.people.len(),
        unclear = arrived.unclear,
        missed = arrived.missed.len()
    );
    Some(arrived)
}
