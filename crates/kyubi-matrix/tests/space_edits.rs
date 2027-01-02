// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests of space edits (`kyubi_matrix::account::space_edits`) against
//! matrix-sdk's `MatrixMockServer`: what an account reports of a space
//! from its local state; that an `m.space.child` event is sent only under
//! the core's permit (RL-7, RL-15, RL-22), which an account whose power
//! level is too low never gets; that the child room's `m.space.parent` is
//! sent only where the permit names it (D81, bug B320); and that a removal
//! is made only when the account's state holds the child event. Every
//! identifier is synthetic.

use kyubi_core::layout::AcctRef;
use kyubi_core::room_list::{
    AddRefusal, ParentAsk, SpaceAddPermit, parent_offered, space_add_permit, space_edit_permit,
    space_editors,
};
use kyubi_matrix::account::rows::Keys;
use kyubi_matrix::account::space_edits::{self, EditorLocal, SpaceEdit, SpaceEditError};
use kyubi_matrix::account::spaces::SpaceRef;
use matrix_sdk::Client;
use matrix_sdk::ruma::events::AnySyncStateEvent;
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{RoomId, room_id};
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk_test::JoinedRoomBuilder;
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
    space_with(own_level, own_level).await
}

/// As [`space`], with the account's level in the child room apart.
async fn space_with(own_level: i64, in_child: i64) -> Space {
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    let space_id = room_id!("!space:hs.test");
    let child_id = room_id!("!child:hs.test");
    server
        .sync_room(&client, room(space_id, true, own_level))
        .await;
    server
        .sync_room(&client, room(child_id, false, in_child))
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
    /// How many events of `kind` the server was sent. Most tests end with
    /// it, and it begins a new poll: the server blocks the thread on its own
    /// locks when it is dropped, and with tokio's budget for one poll used
    /// up they never give way, so the test span for good about once in a
    /// hundred runs (2026-12-22, `docs/check-ledger.md`).
    async fn sent(&self, kind: &str) -> usize {
        tokio::task::yield_now().await;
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

/// The core's permit for `s`'s account to add the child, with what it
/// reports of both rooms.
async fn add_permit(s: &Space, ask: ParentAsk) -> Result<SpaceAddPermit, AddRefusal> {
    let account = AcctRef::new(1);
    let candidates = [space_edits::editor(&s.client, &s.space)
        .await
        .facts(account)];
    let in_child = space_edits::parent_editor(&s.client, &s.child)
        .await
        .facts(account);
    space_add_permit(7, &candidates, account, 8, Some(in_child), ask)
}

/// An account whose level reaches the one `m.space.child` requires is
/// offered and gets a permit, and its edit sends the child event; the
/// reports come from local state alone, with no request. The account may
/// also write the room's `m.space.parent`, and nothing is sent of it, since
/// the user did not ask for it.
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
    let account = AcctRef::new(1);
    let in_child = space_edits::parent_editor(&s.client, &s.child).await;
    assert!(
        parent_offered(Some(in_child.facts(account)), account),
        "the account may make the space the room's home space"
    );
    assert_eq!(
        s.server
            .server()
            .received_requests()
            .await
            .unwrap_or_default()
            .len(),
        before,
        "the reports request nothing"
    );
    let candidates = [local.facts(account)];
    assert_eq!(space_editors(&candidates), vec![0]);
    let permit = add_permit(&s, ParentAsk::ChildOnly)
        .await
        .expect("a permit");
    space_edits::edit(
        &s.client,
        &Keys::default(),
        &s.space,
        &s.child,
        SpaceEdit::Add(permit),
    )
    .await
    .expect("the child is added");
    assert_eq!(s.sent("/m.space.child/").await, 1);
    assert_eq!(s.sent("/m.space.parent/").await, 0, "not asked for");
}

/// Where the user asked for it and the account may, the room's
/// `m.space.parent` follows the space's `m.space.child`, names the space
/// and is canonical. When only that second event fails, the answer says
/// that the room was added.
#[tokio::test(flavor = "multi_thread")]
async fn a_home_space_is_written_only_when_asked_for() {
    let s = space(50).await;
    s.server
        .mock_set_space_child()
        .ok(matrix_sdk::ruma::owned_event_id!("$child:hs.test"))
        .mount()
        .await;
    let permit = add_permit(&s, ParentAsk::Canonical)
        .await
        .expect("a permit");
    let refused = space_edits::edit(
        &s.client,
        &Keys::default(),
        &s.space,
        &s.child,
        SpaceEdit::Add(permit),
    )
    .await;
    assert!(
        matches!(refused, Err(SpaceEditError::Parent(_))),
        "{refused:?}"
    );
    assert_eq!(s.sent("/m.space.child/").await, 1);

    s.server
        .mock_set_space_parent()
        .ok(matrix_sdk::ruma::owned_event_id!("$parent:hs.test"))
        .mount()
        .await;
    let before = s.sent("/m.space.parent/").await;
    let permit = add_permit(&s, ParentAsk::Canonical)
        .await
        .expect("a permit");
    space_edits::edit(
        &s.client,
        &Keys::default(),
        &s.space,
        &s.child,
        SpaceEdit::Add(permit),
    )
    .await
    .expect("the child is added, with its home space");
    assert_eq!(s.sent("/m.space.parent/").await, before + 1);
    let requests = s
        .server
        .server()
        .received_requests()
        .await
        .unwrap_or_default();
    let parent = requests
        .iter()
        .rev()
        .find(|r| r.url.path().contains("/m.space.parent/"))
        .expect("the parent event");
    let path = parent.url.path().replace("%21", "!").replace("%3A", ":");
    assert!(
        path.ends_with("/rooms/!child:hs.test/state/m.space.parent/!space:hs.test"),
        "{path}"
    );
    let content: serde_json::Value = serde_json::from_slice(&parent.body).expect("JSON");
    assert_eq!(content["canonical"], true);
}

/// The account's level in a room as a later sync brings it.
async fn level_becomes(s: &Space, id: &RoomId, own_level: i64) {
    s.server
        .sync_room(
            &s.client,
            room(id, id.as_str().contains("space"), own_level),
        )
        .await;
}

/// A level that drops between the permit and the edit is seen by the actor,
/// which asks the core again with its reports as they are then: neither
/// event is sent, whichever of the two the account may not send any more
/// (RL-15, RL-22).
#[tokio::test(flavor = "multi_thread")]
async fn a_level_that_dropped_since_the_permit_sends_nothing() {
    let s = space(50).await;
    let account = AcctRef::new(1);
    let permit = add_permit(&s, ParentAsk::Canonical)
        .await
        .expect("a permit");
    level_becomes(&s, room_id!("!child:hs.test"), 10).await;
    let refused = space_edits::edit(
        &s.client,
        &Keys::default(),
        &s.space,
        &s.child,
        SpaceEdit::Add(permit),
    )
    .await;
    assert!(
        matches!(refused, Err(SpaceEditError::ParentNotAllowed)),
        "{refused:?}"
    );
    let candidates = [space_edits::editor(&s.client, &s.space)
        .await
        .facts(account)];
    let add = add_permit(&s, ParentAsk::ChildOnly)
        .await
        .expect("a permit");
    let remove = space_edit_permit(7, &candidates, account).expect("a permit");
    level_becomes(&s, room_id!("!space:hs.test"), 10).await;
    for edit in [SpaceEdit::Add(add), SpaceEdit::Remove(remove)] {
        let refused =
            space_edits::edit(&s.client, &Keys::default(), &s.space, &s.child, edit).await;
        assert!(
            matches!(refused, Err(SpaceEditError::NotAllowed)),
            "{refused:?}"
        );
    }
    assert_eq!(s.sent("/m.space.").await, 0);
}

/// A room the space lists already keeps its place and its suggestion there
/// when it is added again, to make the space its home space for example.
#[tokio::test(flavor = "multi_thread")]
async fn a_room_added_again_keeps_its_place_in_the_space() {
    let s = space(50).await;
    s.server
        .mock_set_space_child()
        .ok(matrix_sdk::ruma::owned_event_id!("$child:hs.test"))
        .mount()
        .await;
    let held = json!({ "via": ["hs.test"], "order": "aaa", "suggested": true });
    s.server
        .sync_room(
            &s.client,
            JoinedRoomBuilder::new(room_id!("!space:hs.test")).add_state_bulk([state(
                "m.space.child",
                "!child:hs.test",
                &held,
            )]),
        )
        .await;
    let permit = add_permit(&s, ParentAsk::ChildOnly)
        .await
        .expect("a permit");
    space_edits::edit(
        &s.client,
        &Keys::default(),
        &s.space,
        &s.child,
        SpaceEdit::Add(permit),
    )
    .await
    .expect("the child is added");
    let requests = s
        .server
        .server()
        .received_requests()
        .await
        .unwrap_or_default();
    let sent = requests
        .iter()
        .find(|r| r.url.path().contains("/m.space.child/"))
        .expect("the child event");
    let sent: serde_json::Value = serde_json::from_slice(&sent.body).expect("JSON");
    assert_eq!(
        (&sent["order"], &sent["suggested"]),
        (&held["order"], &held["suggested"])
    );
}

/// An account that may change the space's children and not the room's
/// parent is not offered the home space; asked for all the same, the add
/// is refused whole.
#[tokio::test(flavor = "multi_thread")]
async fn a_home_space_is_not_offered_below_the_rooms_level() {
    let s = space_with(50, 10).await;
    let account = AcctRef::new(1);
    let in_child = space_edits::parent_editor(&s.client, &s.child).await;
    assert_eq!(in_child.power, 10);
    assert!(!parent_offered(Some(in_child.facts(account)), account));
    assert!(matches!(
        add_permit(&s, ParentAsk::Canonical).await,
        Err(AddRefusal::Parent)
    ));
    let _permit = add_permit(&s, ParentAsk::ChildOnly)
        .await
        .expect("a permit for the child alone");
}

/// A space whose power levels the account does not hold asks for the
/// highest level there is, so it is not offered for editing on Matrix's
/// default levels, which the homeserver would refuse (RL-18, bug B322).
#[tokio::test(flavor = "multi_thread")]
async fn unread_power_levels_offer_no_edit() {
    let s = space(100).await;
    let bare = room_id!("!bare:hs.test");
    let keys = Keys::default();
    s.server
        .sync_room(
            &s.client,
            JoinedRoomBuilder::new(bare).add_state_bulk([
                state(
                    "m.room.create",
                    "",
                    &json!({ "creator": "@admin:hs.test", "room_version": "11" }),
                ),
                state("m.room.member", OWN, &json!({ "membership": "join" })),
            ]),
        )
        .await;
    let bare = SpaceRef::of(&keys, keys.room(bare)).expect("interned");
    let local = space_edits::editor(&s.client, &bare).await;
    assert!(local.joined);
    assert_eq!(local.required, i64::MAX);
    let candidates = [local.facts(AcctRef::new(1))];
    assert_eq!(space_editors(&candidates), Vec::<usize>::new());
}

/// A removal is refused, and sends nothing, while the account's own state
/// holds no `m.space.child` event for the room, as before its sync brings
/// back an addition made a moment ago: matrix-sdk-ui would answer success
/// without sending anything. Once the event is in the account's state the
/// removal sends an emptied child event, and nothing in the room itself,
/// though the room names the space as its parent and the account may change
/// that (D81).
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
    let permit = space_edit_permit(7, &candidates, account).expect("a permit");
    let refused = space_edits::edit(
        &s.client,
        &Keys::default(),
        &s.space,
        &s.child,
        SpaceEdit::Remove(permit),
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
    let parent = state(
        "m.space.parent",
        "!space:hs.test",
        &json!({ "via": ["hs.test"], "canonical": true }),
    );
    s.server
        .sync_room(
            &s.client,
            JoinedRoomBuilder::new(room_id!("!child:hs.test")).add_state_bulk([parent]),
        )
        .await;
    let permit = space_edit_permit(7, &candidates, account).expect("a permit");
    space_edits::edit(
        &s.client,
        &Keys::default(),
        &s.space,
        &s.child,
        SpaceEdit::Remove(permit),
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
    assert_eq!(
        s.sent("/m.space.parent/").await,
        0,
        "the room is not touched"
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
