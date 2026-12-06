// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests of space edits (`kyubi_matrix::account::space_edits`) against
//! matrix-sdk's `MatrixMockServer`: what an account reports of a space
//! from its local state, and that an `m.space.child` event is sent only
//! under the core's `SpaceEditPermit` (RL-7, RL-15), which an account
//! whose power level is too low never gets, and that a removal is made only
//! when the account's state holds the child event. Every identifier is
//! synthetic.

use kyubi_core::layout::AcctRef;
use kyubi_core::room_list::{space_edit_permit, space_editors};
use kyubi_matrix::account::rows::Keys;
use kyubi_matrix::account::space_edits::{self, EditorLocal, SpaceEdit, SpaceEditError};
use kyubi_matrix::account::spaces::SpaceRef;
use matrix_sdk::Client;
use matrix_sdk::ruma::events::AnySyncStateEvent;
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{RoomId, room_id};
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk_test::JoinedRoomBuilder;
use matrix_sdk_ui::spaces::SpaceService;
use serde_json::json;

/// The mock client's own user, `MockClientBuilder`'s default.
const OWN: &str = "@example:localhost";

fn state(kind: &str, key: &str, content: &serde_json::Value) -> Raw<AnySyncStateEvent> {
    // A state key with a colon (a user ID) would end up in the event ID's
    // server name, which the store refuses when it reads the event again.
    let id = key.replace(':', "-");
    serde_json::from_value(json!({
        "type": kind,
        "state_key": key,
        "event_id": format!("${kind}-{id}:hs.test"),
        "sender": "@admin:hs.test",
        "origin_server_ts": 1_700_000_000_000_u64,
        "content": content,
    }))
    .expect("raw")
}

/// A joined room whose power levels give the account `own_level` and
/// require 50 for `m.space.child`; a space when `space`.
fn room(id: &RoomId, space: bool, own_level: i64) -> JoinedRoomBuilder {
    let mut create = json!({ "room_version": "11", "creator": "@admin:hs.test" });
    if space {
        create["type"] = json!("m.space");
    }
    JoinedRoomBuilder::new(id).add_state_bulk([
        state("m.room.create", "", &create),
        state(
            "m.room.power_levels",
            "",
            &json!({
                "users": { "@admin:hs.test": 100, OWN: own_level },
                "users_default": 0,
                "events": { "m.space.child": 50, "m.space.parent": 50 },
                "state_default": 50,
            }),
        ),
        state("m.room.member", OWN, &json!({ "membership": "join" })),
    ])
}

struct Space {
    server: MatrixMockServer,
    client: Client,
    space: SpaceRef,
    child: SpaceRef,
}

async fn space(own_level: i64) -> Space {
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    let space_id = room_id!("!space:hs.test");
    let child_id = room_id!("!child:hs.test");
    server
        .sync_room(&client, room(space_id, true, own_level))
        .await;
    server
        .sync_room(&client, room(child_id, false, own_level))
        .await;
    let keys = Keys::default();
    let space = SpaceRef::of(&keys, keys.room(space_id)).expect("interned");
    let child = SpaceRef::of(&keys, keys.room(child_id)).expect("interned");
    Space {
        server,
        client,
        space,
        child,
    }
}

impl Space {
    async fn sent(&self, kind: &str) -> usize {
        self.server
            .server()
            .received_requests()
            .await
            .unwrap_or_default()
            .iter()
            .filter(|r| r.method.as_str() == "PUT" && r.url.path().contains(kind))
            .count()
    }
}

/// An account whose level reaches the one `m.space.child` requires is
/// offered and gets a permit, and its edit sends the child event; the
/// report comes from local state alone, with no request.
#[tokio::test(flavor = "multi_thread")]
async fn an_account_with_the_level_adds_a_child_under_its_permit() {
    let s = space(50).await;
    s.server
        .mock_set_space_child()
        .ok(matrix_sdk::ruma::owned_event_id!("$child:hs.test"))
        .mount()
        .await;
    s.server
        .mock_set_space_parent()
        .ok(matrix_sdk::ruma::owned_event_id!("$parent:hs.test"))
        .mount()
        .await;
    let before = s
        .server
        .server()
        .received_requests()
        .await
        .unwrap_or_default()
        .len();
    let local = space_edits::editor(&s.client, &s.space).await;
    assert_eq!(
        local,
        EditorLocal {
            joined: true,
            power: 50,
            required: 50,
            creators_unlimited: false,
            is_creator: false,
        }
    );
    assert_eq!(
        s.server
            .server()
            .received_requests()
            .await
            .unwrap_or_default()
            .len(),
        before,
        "the report requests nothing"
    );
    let account = AcctRef::new(1);
    let candidates = [local.facts(account)];
    assert_eq!(space_editors(&candidates), vec![0]);
    let permit = space_edit_permit(7, &candidates, account).expect("a permit");
    let spaces = SpaceService::new(s.client.clone()).await;
    space_edits::edit(
        &s.client,
        &spaces,
        permit,
        &s.space,
        &s.child,
        SpaceEdit::Add,
    )
    .await
    .expect("the child is added");
    assert_eq!(s.sent("/m.space.child/").await, 1);
}

/// A removal is refused, and sends nothing, while the account's own state
/// holds no `m.space.child` event for the room, as before its sync brings
/// back an addition made a moment ago: matrix-sdk-ui would answer success
/// without sending anything. Once the event is in the account's state the
/// removal sends an emptied child event.
#[tokio::test(flavor = "multi_thread")]
async fn a_removal_is_refused_until_the_child_event_is_in_the_accounts_state() {
    let s = space(50).await;
    s.server
        .mock_set_space_child()
        .ok(matrix_sdk::ruma::owned_event_id!("$removed:hs.test"))
        .mount()
        .await;
    let account = AcctRef::new(1);
    let candidates = [space_edits::editor(&s.client, &s.space)
        .await
        .facts(account)];
    let spaces = SpaceService::new(s.client.clone()).await;
    let permit = space_edit_permit(7, &candidates, account).expect("a permit");
    let refused = space_edits::edit(
        &s.client,
        &spaces,
        permit,
        &s.space,
        &s.child,
        SpaceEdit::Remove,
    )
    .await;
    assert!(
        matches!(refused, Err(SpaceEditError::NotAChild)),
        "{refused:?}"
    );
    assert_eq!(s.sent("/m.space.child/").await, 0);

    let child_event: Raw<AnySyncStateEvent> = serde_json::from_value(json!({
        "type": "m.space.child",
        "state_key": "!child:hs.test",
        "event_id": "$added:hs.test",
        "sender": OWN,
        "origin_server_ts": 1_700_000_000_001_u64,
        "content": { "via": ["hs.test"] },
    }))
    .expect("raw");
    s.server
        .sync_room(
            &s.client,
            JoinedRoomBuilder::new(room_id!("!space:hs.test")).add_state_bulk([child_event]),
        )
        .await;
    let permit = space_edit_permit(7, &candidates, account).expect("a permit");
    space_edits::edit(
        &s.client,
        &spaces,
        permit,
        &s.space,
        &s.child,
        SpaceEdit::Remove,
    )
    .await
    .expect("the child is removed");
    let requests = s
        .server
        .server()
        .received_requests()
        .await
        .unwrap_or_default();
    let removals: Vec<_> = requests
        .iter()
        .filter(|r| r.method.as_str() == "PUT" && r.url.path().contains("/m.space.child/"))
        .collect();
    assert_eq!(removals.len(), 1);
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&removals[0].body).expect("JSON"),
        json!({}),
        "the child event is emptied"
    );
}

/// An account below the level is not offered and gets no permit, so no
/// `m.space.child` event can be sent through it.
#[tokio::test(flavor = "multi_thread")]
async fn an_account_below_the_level_gets_no_permit() {
    let s = space(10).await;
    let local = space_edits::editor(&s.client, &s.space).await;
    assert_eq!(local.power, 10);
    let account = AcctRef::new(1);
    let candidates = [local.facts(account)];
    assert_eq!(space_editors(&candidates), Vec::<usize>::new());
    assert!(space_edit_permit(7, &candidates, account).is_none());
    assert_eq!(s.sent("/m.space.child/").await, 0);
}
