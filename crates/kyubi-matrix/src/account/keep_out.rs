// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What `broadcast.keep_out` comes to in an account's rooms, once the spaces
//! that hold them are counted
//! ([D237](../../../docs/architecture.md#decision-records);
//! [verification.md §49](../../../docs/verification.md#49-sending-to-several-rooms),
//! BR-21).
//!
//! A room's settings know only the space the room names as its parent. This
//! hands the core what each joined space lists and says, for the rooms a
//! message to several rooms may go to.

use std::collections::HashMap;

use kyubi_core::broadcast_spaces::{Listing, SpaceSays, WithSpaces, read_with_spaces};
use kyubi_core::send::PrivacyRead;
use matrix_sdk::ruma::{OwnedRoomId, RoomId};

use super::broadcast::KEEP_OUT;
use super::room_settings::{ManyInputs, RoomSettingsLookups, RoomsOwn, SpaceInputs, SpaceSetting};

/// What an account's spaces say, where at least one keeps its rooms out.
pub(super) struct Keeping {
    /// What each space with a value of its own says.
    says: Vec<(OwnedRoomId, bool)>,
}

impl Keeping {
    /// Asks what each of the account's spaces says. `Ok(None)` where none
    /// keeps its rooms out, so that the ordinary read of each room stands.
    ///
    /// # Errors
    ///
    /// Nothing answered, so a space may keep its rooms out unheard.
    pub(super) async fn ask(
        lookups: &RoomSettingsLookups,
        account: &str,
        spaces: &SpaceInputs,
    ) -> Result<Option<Self>, Unheard> {
        if spaces.spaces().next().is_none() {
            return Ok(None);
        }
        let found = lookups
            .ask_spaces(account, spaces, KEEP_OUT)
            .await
            .ok_or(Unheard)?;
        let says: Vec<_> = spaces
            .spaces()
            .zip(&found)
            .filter_map(|(space, setting)| Some((space.to_owned(), said(setting)?)))
            .collect();
        Ok(says.iter().any(|(_, out)| *out).then_some(Self { says }))
    }

    /// What `read`, the ordinary reads of the rooms of `inputs`, come to with
    /// the spaces. A room whose own value nothing told, or that may stand in
    /// a list that could not be read, reads as failed.
    pub(super) async fn count(
        &self,
        lookups: &RoomSettingsLookups,
        account: &str,
        inputs: &ManyInputs,
        read: impl Fn(&RoomId) -> PrivacyRead,
    ) -> HashMap<OwnedRoomId, WithSpaces> {
        let own = lookups
            .ask_rooms(account, inputs, KEEP_OUT)
            .await
            .unwrap_or_default();
        let mut numbers = Numbers::default();
        let says: Vec<_> = self
            .says
            .iter()
            .map(|(space, keep_out)| SpaceSays {
                space: numbers.of(space.as_str()),
                keep_out: *keep_out,
            })
            .collect();
        let listings: Vec<_> = inputs
            .listings()
            .map(|(space, child)| Listing {
                space: numbers.of(space),
                child: numbers.of(child),
            })
            .collect();
        let whole = inputs.whole();
        inputs
            .rooms()
            .enumerate()
            .map(|(at, (room, _))| {
                let own = own.get(at).and_then(Option::as_ref).map(stands);
                let read = match own {
                    Some(true) => read(room),
                    Some(false) if whole => read(room),
                    Some(false) | None => unsure(read(room)),
                };
                let number = numbers.of(room.as_str());
                let own = own.unwrap_or(false);
                let found = read_with_spaces(read, own, &listings, &says, number);
                (room.to_owned(), found)
            })
            .collect()
    }
}

/// Nothing serves the settings any more.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Unheard;

/// The ordinary `read` of a room, where a space that may hold it was not
/// heard: it may keep the room out, so a read that lets a message in is one
/// that failed.
pub(super) const fn unsure(read: PrivacyRead) -> PrivacyRead {
    match read {
        PrivacyRead::Value(false) => PrivacyRead::Failed,
        other => other,
    }
}

/// What a space itself says, if it says anything. A value of its own that is
/// none of the setting's reads as the safe one, as in a room's own table.
fn said(setting: &SpaceSetting) -> Option<bool> {
    match (&setting.own, &setting.applies) {
        (Some(own), _) => Some(own.as_bool().unwrap_or(true)),
        (None, Some(_)) => Some(true),
        (None, None) => None,
    }
}

/// Whether the room itself, or a policy, sets the value, so that no space is
/// asked.
const fn stands(room: &RoomsOwn) -> bool {
    room.own || room.locked
}

/// The core's numbers for rooms and spaces, for the time of one question.
#[derive(Default)]
struct Numbers(HashMap<String, u64>);

impl Numbers {
    fn of(&mut self, room: &str) -> u64 {
        let next = self.0.len() as u64;
        *self.0.entry(room.to_owned()).or_insert(next)
    }
}

#[cfg(test)]
mod tests {
    use matrix_sdk::Client;
    use matrix_sdk::ruma::events::AnySyncStateEvent;
    use matrix_sdk::ruma::serde::Raw;
    use matrix_sdk::test_utils::mocks::MatrixMockServer;
    use matrix_sdk_test::JoinedRoomBuilder;
    use serde_json::{Value, json};

    use super::super::broadcast::{KeptOut, rooms};
    use super::super::read_only::{READ_ONLY, ReadOnly};
    use super::super::room_settings::RoomRequest;
    use super::super::rows::Keys;
    use super::*;
    use crate::storage::AcctId;

    const TEAM: &str = "!team:hs.test";
    const SUB: &str = "!sub:hs.test";
    /// Listed by [`TEAM`].
    const PLAN: &str = "!plan:hs.test";
    /// Listed by [`SUB`], which [`TEAM`] lists.
    const DEEP: &str = "!deep:hs.test";
    /// Names [`TEAM`] as its parent, not as the canonical one, and is not
    /// listed.
    const NAMED: &str = "!named:hs.test";
    /// Listed by [`TEAM`], with a value of its own, which is off.
    const FREE: &str = "!free:hs.test";
    /// Listed by [`TEAM`], and kept out by its ordinary value.
    const SHUT: &str = "!shut:hs.test";
    /// In no space.
    const APART: &str = "!apart:hs.test";

    fn state(kind: &str, key: &str, content: &Value) -> Raw<AnySyncStateEvent> {
        serde_json::from_value(json!({
            "type": kind,
            "state_key": key,
            "event_id": format!("${kind}{}:hs.test", key.len()),
            "sender": "@admin:hs.test",
            "origin_server_ts": 0,
            "content": content,
        }))
        .expect("raw")
    }

    /// An account in all of these rooms and spaces.
    async fn joined(server: &MatrixMockServer) -> Client {
        let client = server.client_builder().build().await;
        let via = json!({ "via": ["hs.test"] });
        let lists = |children: &[&str]| -> Vec<_> {
            children
                .iter()
                .map(|child| state("m.space.child", child, &via))
                .collect()
        };
        let all = [
            (TEAM, true, lists(&[PLAN, SUB, FREE, SHUT])),
            (SUB, true, lists(&[DEEP])),
            (NAMED, false, vec![state("m.space.parent", TEAM, &via)]),
            (PLAN, false, Vec::new()),
            (DEEP, false, Vec::new()),
            (FREE, false, Vec::new()),
            (SHUT, false, Vec::new()),
            (APART, false, Vec::new()),
        ];
        for (id, space, more) in all {
            let mut create = json!({ "room_version": "11", "creator": "@admin:hs.test" });
            if space {
                create["type"] = json!("m.space");
            }
            let id = RoomId::parse(id).expect("a room ID");
            let room = JoinedRoomBuilder::new(&id)
                .add_state_event(state("m.room.create", "", &create))
                .add_state_bulk(more);
            server.sync_room(&client, room).await;
        }
        client
    }

    /// What the settings say: of each space with a value of its own, that
    /// value and the one that applies.
    #[derive(Clone, Default)]
    struct Says {
        spaces: Vec<(&'static str, Option<Value>, Value)>,
        /// Whether a question about all spaces, or about many rooms, is left
        /// without an answer.
        no_spaces: bool,
        no_rooms: bool,
    }

    impl Says {
        fn of(spaces: &[(&'static str, bool)]) -> Self {
            let own = |(space, on): &(_, bool)| (*space, Some(json!(on)), json!(on));
            Self {
                spaces: spaces.iter().map(own).collect(),
                ..Self::default()
            }
        }
    }

    fn route(says: Says) -> RoomSettingsLookups {
        let (route, mut asked) = RoomSettingsLookups::channel();
        let ordinary = |room: Option<&str>| json!(room == Some(SHUT));
        tokio::spawn(async move {
            while let Some(request) = asked.recv().await {
                match request {
                    RoomRequest::Spaces(asked) if !says.no_spaces => {
                        assert_eq!(asked.key, KEEP_OUT);
                        let found = |space: &str| {
                            let own = says.spaces.iter().find(|(id, ..)| *id == space);
                            own.map_or_else(SpaceSetting::default, |(_, own, applies)| {
                                SpaceSetting {
                                    own: own.clone(),
                                    applies: Some(applies.clone()),
                                }
                            })
                        };
                        let found = asked.spaces.iter().map(|(id, _)| found(id.as_str()));
                        let _gone = asked.reply.send(found.collect());
                    }
                    RoomRequest::Rooms(asked) if !says.no_rooms => {
                        let found = asked.rooms.iter().map(|(id, _)| {
                            Some(RoomsOwn {
                                value: ordinary(Some(id.as_str())),
                                own: id == FREE,
                                locked: false,
                            })
                        });
                        let _gone = asked.reply.send(found.collect());
                    }
                    RoomRequest::Lookup(asked) => {
                        let room = asked.room_id.as_ref().map(|id| id.as_str());
                        let answer = asked.keys.iter().map(|key| match key.as_str() {
                            KEEP_OUT => Some(ordinary(room)),
                            READ_ONLY => Some(json!(false)),
                            _ => None,
                        });
                        let _gone = asked.reply.send(answer.collect());
                    }
                    _ => {}
                }
            }
        });
        route
    }

    /// The rooms a message to several rooms does not go to, each with why
    /// and whether it is a space's doing: once as the picker is told, and
    /// once as the account answers before a message, which must agree.
    async fn kept_out(client: &Client, says: Says) -> Vec<(String, KeptOut, bool)> {
        let keys = Keys::default();
        let gate = ReadOnly::new(
            client.clone(),
            keys.clone(),
            AcctId::new_random(),
            Some(route(says)),
        );
        let mut listed = rooms(client, &keys).await;
        gate.note(&mut listed).await;
        let mut found = Vec::new();
        for room in listed.iter().filter(|room| !room.space) {
            let told = super::super::broadcast::lets_in(room.keep_out);
            assert_eq!(gate.lets_broadcast_in(room.room).await, told);
            if let Err(why) = told {
                let id = keys.room_id(room.room).expect("a joined room");
                found.push((id.to_string(), why, room.out_by_space));
            }
        }
        found.sort_by(|a, b| a.0.cmp(&b.0));
        found
    }

    fn set(rooms: &[(&str, bool)]) -> Vec<(String, KeptOut, bool)> {
        rooms
            .iter()
            .map(|(room, by_space)| ((*room).to_owned(), KeptOut::Set, *by_space))
            .collect()
    }

    /// D237, BR-21: a space keeps out what it lists, what the spaces in it
    /// list, and a room that names it as its parent; a room's own value and
    /// a nearer space decide first.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_space_keeps_out_the_rooms_it_holds() {
        let server = MatrixMockServer::new().await;
        let client = joined(&server).await;

        let none = set(&[(SHUT, false)]);
        assert_eq!(kept_out(&client, Says::default()).await, none);
        let off = Says::of(&[(TEAM, false)]);
        assert_eq!(kept_out(&client, off).await, none);

        let all = set(&[(DEEP, true), (NAMED, true), (PLAN, true), (SHUT, false)]);
        let on = Says::of(&[(TEAM, true)]);
        assert_eq!(kept_out(&client, on).await, all);
        let no_boolean = Says {
            spaces: vec![(TEAM, None, json!(true))],
            ..Says::default()
        };
        assert_eq!(kept_out(&client, no_boolean).await, all);

        let nearer_off = Says::of(&[(TEAM, true), (SUB, false)]);
        let but_deep = set(&[(NAMED, true), (PLAN, true), (SHUT, false)]);
        assert_eq!(kept_out(&client, nearer_off).await, but_deep);
        let nearer_on = Says::of(&[(SUB, true)]);
        let deep = set(&[(DEEP, true), (SHUT, false)]);
        assert_eq!(kept_out(&client, nearer_on).await, deep);
    }

    /// Unread fails closed (D237): where nothing says what the spaces say,
    /// or which rooms have a value of their own, no room is let in, and one
    /// that is kept out for sure still says so.
    #[tokio::test(flavor = "multi_thread")]
    async fn spaces_that_are_not_heard_let_no_room_in() {
        let server = MatrixMockServer::new().await;
        let client = joined(&server).await;
        let no_spaces = Says {
            no_spaces: true,
            ..Says::default()
        };
        let no_rooms = Says {
            no_rooms: true,
            ..Says::of(&[(TEAM, true)])
        };
        let expected: Vec<_> = [APART, DEEP, FREE, NAMED, PLAN, SHUT]
            .map(|room| {
                let why = if room == SHUT {
                    KeptOut::Set
                } else {
                    KeptOut::Unread
                };
                (room.to_owned(), why, false)
            })
            .into();
        assert_eq!(kept_out(&client, no_spaces).await, expected);
        assert_eq!(kept_out(&client, no_rooms).await, expected);
    }
}
