// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests of the local profile network-map collector
//! (`kyubi_matrix::account::network_map`, D1070) against `MatrixMockServer`:
//!
//! - `collect` issues **zero HTTP requests** (never calls `Room::members()`,
//!   `/hierarchy`, or `/messages`);
//! - reads joined spaces, joined rooms, `joined_members_count`, local
//!   `m.space.child` and canonical vs. non-canonical `m.space.parent` with
//!   sender power levels, and locally cached `Room::members_no_sync`;
//! - aggregates per-room and per-sender activity counts and observed local
//!   span from the account's encrypted `MessageIndex`;
//! - `Debug` formatting of all snapshot and pulse types leaks no room ID,
//!   MXID, or display name (D22, D92).

use std::path::PathBuf;
use std::time::Instant;

use futures_util::StreamExt as _;
use kyubi_core::network_map::{
    AccountObs, ActivityWindow, Filter, NodeKind, ParentClaim, PersonObs, RoomObs, SpaceEdgeKind,
    build_graph,
};
use kyubi_matrix::account::message_index::MessageIndex;
use kyubi_matrix::account::network_map::{
    Known, NetworkMapSnapshot, NetworkMembersSyncProgress, NetworkPulse, collect_at,
    sync_missing_members,
};
use kyubi_matrix::account::notify::ProfileIds;
use kyubi_matrix::account::rows::Keys;
use matrix_sdk::ruma::events::AnySyncStateEvent;
use matrix_sdk::ruma::events::room::member::MembershipState;
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{
    EventId, RoomId, RoomVersionId, UserId, device_id, event_id, room_id, user_id,
};
use matrix_sdk::store::StoreConfig;
use matrix_sdk::test_utils::client::MockClientBuilder;
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk::test_utils::wiremock::ResponseTemplate;
use matrix_sdk::{
    Client, RoomMemberships, SlidingSyncList, SlidingSyncMode, SqliteEventCacheStore,
    SqliteStateStore,
};
use matrix_sdk_base::cross_process_lock::CrossProcessLockConfig;
use matrix_sdk_test::JoinedRoomBuilder;
use matrix_sdk_test::event_factory::EventFactory;
use serde_json::json;

fn fox() -> &'static UserId {
    user_id!("@fox:hs.test")
}

fn mira() -> &'static UserId {
    user_id!("@mira:hs.test")
}

fn core_space() -> &'static RoomId {
    room_id!("!space-core:hs.test")
}

fn listed_space() -> &'static RoomId {
    room_id!("!space-extra:hs.test")
}

fn chat_room() -> &'static RoomId {
    room_id!("!room-chat:hs.test")
}

struct Indexed {
    index: MessageIndex,
    dir: PathBuf,
}

impl Drop for Indexed {
    fn drop(&mut self) {
        let _gone = std::fs::remove_dir_all(&self.dir);
    }
}

impl Indexed {
    async fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("kyubi-netmap-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("a temp dir");
        Self {
            index: MessageIndex::open(&dir).await,
            dir,
        }
    }

    async fn client(&self, builder: MockClientBuilder) -> Client {
        let events = SqliteEventCacheStore::open(self.dir.join("events"), None)
            .await
            .expect("an event cache store");
        let events = self.index.watch(events);
        let locks = CrossProcessLockConfig::multi_process("main");
        builder
            .on_builder(|b| b.store_config(StoreConfig::new(locks).event_cache_store(events)))
            .build()
            .await
    }
}

fn raw_state(value: &serde_json::Value) -> Raw<AnySyncStateEvent> {
    Raw::from_json_string(value.to_string()).expect("valid state json")
}

/// Collecting a network map snapshot reads synced state and local
/// `MessageIndex` alone, issuing zero HTTP requests to the homeserver and
/// feeding cleanly into the verified `kyubi_core::network_map::build_graph`.
#[tokio::test(flavor = "multi_thread")]
async fn collect_makes_zero_http_requests_and_reads_canonical_vs_listed_hierarchy() {
    let server = MatrixMockServer::new().await;
    let indexed = Indexed::new().await;
    let client = indexed
        .client(server.client_builder_for_crypto_end_to_end(fox(), device_id!("DEV1")))
        .await;
    indexed.index.attend(client.clone());

    let day_ms: u64 = 86_400_000;
    let now_ms: u64 = 1_750_000_000_000;
    let two_days_ago = now_ms - 2 * day_ms;
    let ten_days_ago = now_ms - 10 * day_ms;

    let f_core = EventFactory::new().room(core_space()).sender(fox());
    let f_extra = EventFactory::new().room(listed_space()).sender(fox());
    let f_chat = EventFactory::new().room(chat_room()).sender(mira());

    let space_create = |tag: &str| {
        raw_state(&json!({
            "type": "m.room.create",
            "state_key": "",
            "event_id": format!("$create-{tag}"),
            "sender": fox().as_str(),
            "origin_server_ts": ten_days_ago,
            "content": { "room_version": "11", "type": "m.space" },
        }))
    };
    let space_child = |tag: &str, child: &RoomId| {
        raw_state(&json!({
            "type": "m.space.child",
            "state_key": child.as_str(),
            "event_id": format!("$child-{tag}"),
            "sender": fox().as_str(),
            "origin_server_ts": ten_days_ago,
            "content": { "via": ["hs.test"] },
        }))
    };
    let space_parent = |tag: &str, parent: &RoomId, canonical: bool| {
        raw_state(&json!({
            "type": "m.space.parent",
            "state_key": parent.as_str(),
            "event_id": format!("$parent-{tag}"),
            "sender": fox().as_str(),
            "origin_server_ts": ten_days_ago,
            "content": { "via": ["hs.test"], "canonical": canonical },
        }))
    };
    let power_levels = |tag: &str| {
        raw_state(&json!({
            "type": "m.room.power_levels",
            "state_key": "",
            "event_id": format!("$pl-{tag}"),
            "sender": fox().as_str(),
            "origin_server_ts": ten_days_ago,
            "content": {
                "users": { fox().as_str(): 100 },
                "events": { "m.space.child": 50 },
                "state_default": 50,
            },
        }))
    };

    server
        .sync_room(
            &client,
            JoinedRoomBuilder::new(core_space())
                .add_state_bulk([
                    space_create("core"),
                    power_levels("core"),
                    space_child("core-chat", chat_room()),
                    space_child("core-extra", listed_space()),
                ])
                .add_state_event(
                    f_core
                        .room_name("Core Space")
                        .event_id(event_id!("$name-core")),
                ),
        )
        .await;

    server
        .sync_room(
            &client,
            JoinedRoomBuilder::new(listed_space())
                .add_state_bulk([
                    space_create("extra"),
                    power_levels("extra"),
                    space_child("extra-chat", chat_room()),
                    space_child("extra-core", core_space()),
                ])
                .add_state_event(
                    f_extra
                        .room_name("Extra Space")
                        .event_id(event_id!("$name-extra")),
                ),
        )
        .await;

    // Seed room with two synced messages (one 10d ago, one 2d ago) and two members.
    server
        .sync_room(
            &client,
            JoinedRoomBuilder::new(chat_room())
                .add_state_bulk([
                    raw_state(&json!({
                        "type": "m.room.create",
                        "state_key": "",
                        "event_id": "$create-chat",
                        "sender": fox().as_str(),
                        "origin_server_ts": ten_days_ago,
                        "content": { "room_version": RoomVersionId::V11.as_str() },
                    })),
                    space_parent("chat-core", core_space(), true),
                ])
                .add_state_event(
                    f_chat
                        .room_name("General")
                        .event_id(event_id!("$name-chat")),
                )
                .add_state_event(
                    f_chat
                        .member(mira())
                        .sender(mira())
                        .display_name("Mira")
                        .event_id(event_id!("$mem-mira")),
                )
                .add_state_event(
                    f_chat
                        .member(fox())
                        .sender(fox())
                        .display_name("Fox")
                        .event_id(event_id!("$mem-fox")),
                )
                .add_timeline_event(
                    f_chat
                        .text_msg("older")
                        .event_id(event_id!("$m1"))
                        .server_ts(ten_days_ago),
                )
                .add_timeline_event(
                    f_chat
                        .text_msg("recent")
                        .event_id(event_id!("$m2"))
                        .server_ts(two_days_ago),
                ),
        )
        .await;

    // Give the attended MessageIndex a moment to ingest the synced timeline,
    // then count requests before `collect_at` so any HTTP request during
    // collection fails the test.
    tokio::time::sleep(std::time::Duration::from_millis(80)).await;

    let requests_before = server
        .server()
        .received_requests()
        .await
        .unwrap_or_default()
        .len();

    let ids = ProfileIds::default();
    let keys = Keys::default();
    let cutoff_7d = now_ms - 7 * day_ms;
    let snap = collect_at(
        &client,
        &indexed.index,
        &ids,
        &keys,
        &mut Known::default(),
        cutoff_7d,
        now_ms,
    )
    .await;

    let requests_after = server
        .server()
        .received_requests()
        .await
        .unwrap_or_default()
        .len();
    assert_eq!(
        requests_after, requests_before,
        "collect_at must issue zero HTTP requests"
    );

    assert_eq!(snap.rooms.len(), 3);
    let chat_info = snap
        .rooms
        .iter()
        .find(|r| r.shared_id == ids.room(chat_room()))
        .expect("chat room info");
    assert!(chat_info.members >= 2);
    assert!(!chat_info.is_space);
    assert!(!chat_info.members_synced);
    assert_eq!(chat_info.name, "General");

    // Feed snapshot straight into the verified core and verify canonical vs. listed edges.
    let active = vec![AccountObs {
        account: 1,
        user_id: snap.own_user_id,
    }];
    let core_rooms: Vec<RoomObs> = snap
        .rooms
        .iter()
        .map(|r| RoomObs {
            account: 1,
            room: r.shared_id,
            is_space: r.is_space,
            members: r.members,
            msgs_in_window: r.msgs_in_window,
            observed_span_days: r.observed_span_days,
            child_level: r.child_level,
            children: r.children.clone(),
            parents: r
                .parents
                .iter()
                .map(|&(space, canonical, sender_level)| ParentClaim {
                    space,
                    canonical,
                    sender_level,
                })
                .collect(),
        })
        .collect();
    let core_people: Vec<PersonObs> = snap
        .memberships
        .iter()
        .map(|p| PersonObs {
            account: 1,
            person: p.person,
            room: p.room,
            msgs_in_window: p.msgs_in_window,
        })
        .collect();
    let graph = build_graph(
        &active,
        &core_rooms,
        &core_people,
        &Filter {
            account: None,
            window: ActivityWindow::Days7,
            show_hierarchy: true,
            show_people: true,
            max_people_per_room: 12,
            max_people_total: 400,
        },
    );

    let core_id = ids.room(core_space());
    let extra_id = ids.room(listed_space());
    let chat_id = ids.room(chat_room());
    let canon = graph
        .space_edges
        .iter()
        .find(|e| e.parent == core_id && e.child == chat_id)
        .expect("core -> chat edge");
    assert_eq!(canon.kind, SpaceEdgeKind::Canonical);

    let listed = graph
        .space_edges
        .iter()
        .find(|e| e.parent == extra_id && e.child == chat_id)
        .expect("extra -> chat edge");
    assert_eq!(listed.kind, SpaceEdgeKind::Listed);

    let cycle_a = graph
        .space_edges
        .iter()
        .find(|e| e.parent == core_id && e.child == extra_id)
        .expect("core -> extra edge");
    assert!(cycle_a.has_opposite);

    // Local cached member Mira appears as a Person node; own user Fox folded into Account.
    assert!(
        graph
            .nodes
            .iter()
            .any(|n| n.kind == NodeKind::Person && n.id == ids.user(mira()))
    );
    assert!(
        !graph
            .nodes
            .iter()
            .any(|n| n.kind == NodeKind::Person && n.id == ids.user(fox()))
    );

    // D22/D92: Debug output of snapshot, room, person, and pulse holds no Matrix ID or name.
    let pulse = NetworkPulse {
        room_shared_id: chat_id,
        sender_shared_id: ids.user(mira()),
        sender_colour_seed: 42,
    };
    let debug_all = format!(
        "{snap:?} {:?} {:?} {:?} {pulse:?}",
        snap.rooms, snap.people, snap.memberships
    );
    for forbidden in [
        "hs.test",
        "@fox",
        "@mira",
        "!room-chat",
        "!space-core",
        "General",
        "Core Space",
        "Mira",
    ] {
        assert!(
            !debug_all.contains(forbidden),
            "Debug output leaked {forbidden:?}: {debug_all}"
        );
    }

    indexed.index.stop().await;
}

/// Two accounts sharing a profile's `ProfileIds` produce identical `shared_id`
/// handles for shared rooms and people, and `collect_at` honours window cutoff
/// timestamps against the local `MessageIndex` with zero HTTP requests.
#[tokio::test(flavor = "multi_thread")]
async fn two_accounts_share_profile_ids_and_respect_window_cutoffs() {
    let s1 = MatrixMockServer::new().await;
    let s2 = MatrixMockServer::new().await;
    let idx1 = Indexed::new().await;
    let idx2 = Indexed::new().await;
    let c1 = idx1
        .client(s1.client_builder_for_crypto_end_to_end(fox(), device_id!("DEV1")))
        .await;
    let c2 = idx2
        .client(s2.client_builder_for_crypto_end_to_end(mira(), device_id!("DEV2")))
        .await;
    idx1.index.attend(c1.clone());
    idx2.index.attend(c2.clone());

    let day_ms: u64 = 86_400_000;
    let now_ms: u64 = 1_750_000_000_000;
    let five_days_ago = now_ms - 5 * day_ms;
    let one_hour_ago = now_ms - 3_600_000;
    let f = EventFactory::new().room(chat_room()).sender(mira());

    s1.sync_room(
        &c1,
        JoinedRoomBuilder::new(chat_room())
            .add_state_event(f.room_name("Shared Room").event_id(event_id!("$n1")))
            .add_state_event(
                f.member(mira())
                    .sender(mira())
                    .display_name("Mira")
                    .event_id(event_id!("$m-mira-1")),
            )
            .add_state_event(
                f.member(fox())
                    .sender(fox())
                    .display_name("Fox")
                    .event_id(event_id!("$m-fox-1")),
            )
            .add_timeline_event(
                f.text_msg("five days ago")
                    .event_id(event_id!("$old-1"))
                    .server_ts(five_days_ago),
            )
            .add_timeline_event(
                f.text_msg("just now")
                    .event_id(event_id!("$new-1"))
                    .server_ts(one_hour_ago),
            ),
    )
    .await;

    s2.sync_room(
        &c2,
        JoinedRoomBuilder::new(chat_room())
            .add_state_event(f.room_name("Shared Room").event_id(event_id!("$n2")))
            .add_state_event(
                f.member(fox())
                    .sender(fox())
                    .display_name("Fox")
                    .event_id(event_id!("$m-fox-2")),
            )
            .add_state_event(
                f.member(mira())
                    .sender(mira())
                    .display_name("Mira")
                    .event_id(event_id!("$m-mira-2")),
            ),
    )
    .await;

    let ids = ProfileIds::default();
    let k1 = Keys::default();
    let k2 = Keys::default();

    // Wait briefly for MessageIndex on c1 to index both timeline events.
    let mut known1 = Known::default();
    let mut snap1_30d = collect_at(
        &c1,
        &idx1.index,
        &ids,
        &k1,
        &mut known1,
        now_ms - 30 * day_ms,
        now_ms,
    )
    .await;
    for _ in 0..25 {
        if snap1_30d
            .rooms
            .first()
            .is_some_and(|r| r.msgs_in_window >= 2)
        {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        snap1_30d = collect_at(
            &c1,
            &idx1.index,
            &ids,
            &k1,
            &mut known1,
            now_ms - 30 * day_ms,
            now_ms,
        )
        .await;
    }

    let req1_before = s1
        .server()
        .received_requests()
        .await
        .unwrap_or_default()
        .len();
    let req2_before = s2
        .server()
        .received_requests()
        .await
        .unwrap_or_default()
        .len();

    let snap1_24h = collect_at(
        &c1,
        &idx1.index,
        &ids,
        &k1,
        &mut known1,
        now_ms - day_ms,
        now_ms,
    )
    .await;
    let snap2_24h = collect_at(
        &c2,
        &idx2.index,
        &ids,
        &k2,
        &mut Known::default(),
        now_ms - day_ms,
        now_ms,
    )
    .await;

    assert_eq!(
        s1.server()
            .received_requests()
            .await
            .unwrap_or_default()
            .len(),
        req1_before
    );
    assert_eq!(
        s2.server()
            .received_requests()
            .await
            .unwrap_or_default()
            .len(),
        req2_before
    );

    let r1_30d = snap1_30d.rooms.first().expect("c1 room 30d");
    let r1_24h = snap1_24h.rooms.first().expect("c1 room 24h");
    let r2_24h = snap2_24h.rooms.first().expect("c2 room 24h");
    assert_eq!(r1_24h.shared_id, r2_24h.shared_id);
    assert_eq!(r1_30d.msgs_in_window, 2);
    assert_eq!(r1_24h.msgs_in_window, 1);

    idx1.index.stop().await;
    idx2.index.stop().await;
}

/// Who answers whom comes with the snapshot, and somebody who left a direct
/// chat is not in it, though they wrote there (D1291, D1295).
#[tokio::test(flavor = "multi_thread")]
async fn who_speaks_with_whom_and_who_left_a_direct_chat() {
    let server = MatrixMockServer::new().await;
    let indexed = Indexed::new().await;
    let client = indexed
        .client(server.client_builder_for_crypto_end_to_end(fox(), device_id!("DEV1")))
        .await;
    indexed.index.attend(client.clone());
    let direct = room_id!("!direct:hs.test");
    let now: u64 = 1_750_000_000_000;
    let said = |room: &'static RoomId, hello: &'static EventId| {
        let f = EventFactory::new().room(room).server_ts(now - 1_000);
        JoinedRoomBuilder::new(room)
            .add_state_event(f.member(fox()).sender(fox()))
            .add_state_event(f.member(mira()).sender(mira()))
            .add_timeline_event(f.text_msg("hello").sender(mira()).event_id(hello))
    };
    let f = EventFactory::new().sender(fox()).server_ts(now - 500);
    let answer = f.text_msg("hello yourself").reply_to(event_id!("$there"));
    let left = EventFactory::new().sender(mira()).server_ts(now - 400);
    let left = left.member(mira()).membership(MembershipState::Leave);
    server
        .mock_sync()
        .ok_and_run(&client, |sync| {
            sync.add_global_account_data(f.direct().add_user(mira(), direct));
            sync.add_joined_room(
                said(chat_room(), event_id!("$there"))
                    .add_timeline_event(answer.event_id(event_id!("$answer"))),
            );
            sync.add_joined_room(said(direct, event_id!("$here")).add_timeline_event(left));
        })
        .await;

    let ids = ProfileIds::default();
    let keys = Keys::default();
    let mut known = Known::default();
    let mut snap = None;
    for _ in 0..40 {
        let read = collect_at(
            &client,
            &indexed.index,
            &ids,
            &keys,
            &mut known,
            now - 86_400_000,
            now,
        )
        .await;
        let whole = read.rooms.iter().all(|room| room.msgs_in_window > 0);
        if whole && !read.talk.is_empty() {
            snap = Some(read);
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    let snap = snap.expect("both rooms are indexed");
    let (one, two) = (ids.user(fox()), ids.user(mira()));
    let [talk] = snap.talk[..] else {
        panic!("one pair spoke");
    };
    assert_eq!(talk.room, ids.room(chat_room()));
    assert_eq!(talk.people, [one.min(two), one.max(two)]);
    assert_eq!(talk.messages, 1);
    let in_room = |room| {
        let there = snap.memberships.iter();
        there
            .filter(|m| m.room == ids.room(room) && m.person == two)
            .count()
    };
    assert_eq!((in_room(chat_room()), in_room(direct)), (1, 0));
    indexed.index.stop().await;
}

/// Opt-in `sync_missing_members` (D1071) honours `turn` gating and cancellation
/// (zero HTTP when cancelled before turn), fetches `/members` only for unsynced
/// rooms, and populates `are_members_synced()` + full member lists so a follow-up
/// `collect_at` sees cross-room members with zero HTTP requests.
#[tokio::test(flavor = "multi_thread")]
async fn sync_missing_members_respects_cancel_turn_and_populates_full_lists() {
    let server = MatrixMockServer::new().await;
    let indexed = Indexed::new().await;
    let client = indexed
        .client(server.client_builder_for_crypto_end_to_end(fox(), device_id!("DEV1")))
        .await;
    indexed.index.attend(client.clone());

    let now_ms: u64 = 1_750_000_000_000;
    let room_a = room_id!("!room-a:hs.test");
    let room_b = room_id!("!room-b:hs.test");
    let carol = user_id!("@carol:hs.test");
    let fa = EventFactory::new().room(room_a).sender(fox());
    let fb = EventFactory::new().room(room_b).sender(fox());

    server
        .sync_room(
            &client,
            JoinedRoomBuilder::new(room_a)
                .add_state_event(fa.room_name("Room A").event_id(event_id!("$name-a")))
                .add_state_event(
                    fa.member(fox())
                        .display_name("Fox")
                        .event_id(event_id!("$a-fox")),
                ),
        )
        .await;
    server
        .sync_room(
            &client,
            JoinedRoomBuilder::new(room_b)
                .add_state_event(fb.room_name("Room B").event_id(event_id!("$name-b")))
                .add_state_event(
                    fb.member(fox())
                        .display_name("Fox")
                        .event_id(event_id!("$b-fox")),
                ),
        )
        .await;

    let ids = ProfileIds::default();
    let keys = Keys::default();

    // Before fetching, both rooms are lazy-loaded and Carol is not cached yet.
    let mut known = Known::default();
    let before = collect_at(&client, &indexed.index, &ids, &keys, &mut known, 0, now_ms).await;
    assert_eq!(before.rooms.len(), 2);
    assert!(before.rooms.iter().all(|r| !r.members_synced));
    assert!(before.people.iter().all(|p| p.shared_id != ids.user(carol)));

    // Dropping the turn sender before granting the turn issues ZERO HTTP calls.
    let reqs_before_cancel = server
        .server()
        .received_requests()
        .await
        .unwrap_or_default()
        .len();
    {
        let (go_tx, turn_rx) = tokio::sync::oneshot::channel();
        drop(go_tx);
        let (_cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
        let (prog_tx, mut prog_rx) = tokio::sync::mpsc::unbounded_channel();
        sync_missing_members(&client, Some(turn_rx), cancel_rx, prog_tx).await;
        let last = prog_rx.recv().await.expect("done update");
        assert!(last.done);
        assert_eq!(last.synced, 0);
        assert_eq!(last.total, 0);
    }
    assert_eq!(
        server
            .server()
            .received_requests()
            .await
            .unwrap_or_default()
            .len(),
        reqs_before_cancel,
        "dropped turn must make zero HTTP requests"
    );

    // Mount /members responses returning Carol in BOTH rooms.
    server
        .mock_get_members()
        .ok(vec![
            fa.member(fox())
                .display_name("Fox")
                .event_id(event_id!("$ma-fox"))
                .into_raw(),
            fa.member(carol)
                .display_name("Carol")
                .event_id(event_id!("$ma-carol"))
                .into_raw(),
        ])
        .mock_once()
        .mount()
        .await;
    server
        .mock_get_members()
        .ok(vec![
            fb.member(fox())
                .display_name("Fox")
                .event_id(event_id!("$mb-fox"))
                .into_raw(),
            fb.member(carol)
                .display_name("Carol")
                .event_id(event_id!("$mb-carol"))
                .into_raw(),
        ])
        .mock_once()
        .mount()
        .await;

    let (go_tx, turn_rx) = tokio::sync::oneshot::channel();
    let (_cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
    let (prog_tx, mut prog_rx) = tokio::sync::mpsc::unbounded_channel();
    let _sent = go_tx.send(());
    sync_missing_members(&client, Some(turn_rx), cancel_rx, prog_tx).await;

    let mut updates: Vec<NetworkMembersSyncProgress> = Vec::new();
    while let Ok(u) = prog_rx.try_recv() {
        updates.push(u);
    }
    let last = updates.last().copied().expect("progress updates");
    assert!(last.done);
    assert_eq!(last.total, 2);
    assert_eq!(last.synced, 2);
    assert_eq!(last.failed, 0);

    // Follow-up collect_at makes ZERO HTTP requests and now sees Carol in BOTH rooms.
    let reqs_after_sync = server
        .server()
        .received_requests()
        .await
        .unwrap_or_default()
        .len();
    let after = collect_at(&client, &indexed.index, &ids, &keys, &mut known, 0, now_ms).await;
    assert_eq!(
        server
            .server()
            .received_requests()
            .await
            .unwrap_or_default()
            .len(),
        reqs_after_sync
    );
    assert!(after.rooms.iter().all(|r| r.members_synced));
    let carol_rooms: Vec<u64> = after
        .memberships
        .iter()
        .filter(|p| p.person == ids.user(carol))
        .map(|p| p.room)
        .collect();
    assert_eq!(carol_rooms.len(), 2);

    // A second sync_missing_members call is a zero-HTTP no-op because both are synced.
    let (_cancel_tx2, cancel_rx2) = tokio::sync::watch::channel(false);
    let (prog_tx2, mut prog_rx2) = tokio::sync::mpsc::unbounded_channel();
    sync_missing_members(&client, None, cancel_rx2, prog_tx2).await;
    let noop = prog_rx2.recv().await.expect("noop done");
    assert!(noop.done);
    assert_eq!(noop.total, 0);
    assert_eq!(
        server
            .server()
            .received_requests()
            .await
            .unwrap_or_default()
            .len(),
        reqs_after_sync
    );

    indexed.index.stop().await;
}

/// D1071: `sync_missing_members` skips non-joined (`Left`) rooms, continues
/// past an HTTP 500 error while reporting `failed: 1`, and stops mid-flight
/// during the inter-room pause when `cancel` fires so later rooms never hit
/// the server.
#[tokio::test(flavor = "multi_thread")]
async fn sync_missing_members_handles_errors_midflight_cancel_and_left_rooms() {
    let server = MatrixMockServer::new().await;
    let indexed = Indexed::new().await;
    let client = indexed
        .client(server.client_builder_for_crypto_end_to_end(fox(), device_id!("DEV1")))
        .await;
    indexed.index.attend(client.clone());

    let room_a = room_id!("!room-1-err:hs.test");
    let room_b = room_id!("!room-2-ok:hs.test");
    let room_c = room_id!("!room-3-cancel:hs.test");
    let room_left = room_id!("!room-4-left:hs.test");
    let fa = EventFactory::new().room(room_a).sender(fox());
    let fb = EventFactory::new().room(room_b).sender(fox());
    let fc = EventFactory::new().room(room_c).sender(fox());

    for (rid, name, f) in [
        (room_a, "Err Room", &fa),
        (room_b, "Ok Room", &fb),
        (room_c, "Cancel Room", &fc),
    ] {
        server
            .sync_room(
                &client,
                JoinedRoomBuilder::new(rid)
                    .add_state_event(f.room_name(name).event_id(event_id!("$nm")))
                    .add_state_event(
                        f.member(fox())
                            .display_name("Fox")
                            .event_id(event_id!("$mf")),
                    ),
            )
            .await;
    }
    server
        .sync_room(&client, matrix_sdk_test::LeftRoomBuilder::new(room_left))
        .await;

    // Room A returns 500; Room B succeeds; Room C is cancelled during the pause
    // after Room B so its `/members` endpoint must never be called.
    server
        .mock_get_members()
        .error500()
        .mock_once()
        .mount()
        .await;
    server
        .mock_get_members()
        .ok(vec![
            fb.member(fox())
                .display_name("Fox")
                .event_id(event_id!("$mb-fox"))
                .into_raw(),
            fb.member(mira())
                .display_name("Mira")
                .event_id(event_id!("$mb-mira"))
                .into_raw(),
        ])
        .mock_once()
        .mount()
        .await;

    let reqs_before = server
        .server()
        .received_requests()
        .await
        .unwrap_or_default()
        .len();

    let (cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
    let (prog_tx, mut prog_rx) = tokio::sync::mpsc::unbounded_channel();
    let sync_client = client.clone();
    let handle = tokio::spawn(async move {
        sync_missing_members(&sync_client, None, cancel_rx, prog_tx).await;
    });

    let mut final_update = None;
    while let Some(u) = prog_rx.recv().await {
        // Cancel immediately after Room B succeeds (during the 250ms pause before Room C).
        if u.synced == 1 && u.failed == 1 && !u.done {
            let _gone = cancel_tx.send(true);
        }
        if u.done {
            final_update = Some(u);
            break;
        }
    }
    handle.await.expect("sync task joins cleanly");

    let last = final_update.expect("final done update");
    assert_eq!(last.total, 3, "Left room must not be queued");
    assert_eq!(last.failed, 1, "Room A HTTP 500 counted as failed");
    assert_eq!(last.synced, 1, "Room B succeeded after Room A failed");

    let reqs_after = server
        .server()
        .received_requests()
        .await
        .unwrap_or_default();
    let paths: Vec<String> = reqs_after[reqs_before..]
        .iter()
        .map(|r| r.url.path().to_owned())
        .collect();
    assert!(
        paths.iter().any(|p| p.contains("room-1-err")),
        "Room A should have been requested: {paths:?}"
    );
    assert!(
        paths.iter().any(|p| p.contains("room-2-ok")),
        "Room B should have been requested: {paths:?}"
    );
    assert!(
        !paths.iter().any(|p| p.contains("room-3-cancel")),
        "Room C cancelled during pause must never hit /members: {paths:?}"
    );
    assert!(
        !paths.iter().any(|p| p.contains("room-4-left")),
        "Left room must never hit /members: {paths:?}"
    );

    indexed.index.stop().await;
}

/// One member event of a room, as a sync brings it.
fn member(user: &str, name: &str, membership: &str, number: usize) -> serde_json::Value {
    json!({
        "type": "m.room.member",
        "state_key": user,
        "event_id": format!("$member-{number}"),
        "sender": user,
        "origin_server_ts": 1_750_000_000_000_u64,
        "content": { "membership": membership, "displayname": name },
    })
}

/// Takes in one answer of sliding sync that holds `rooms`.
async fn slide(server: &MatrixMockServer, client: &Client, rooms: serde_json::Value) {
    let answer = json!({ "pos": "next", "lists": { "all": { "count": 2 } }, "rooms": rooms, "extensions": {} });
    let _answers = server
        .mock_sliding_sync()
        .respond_with(ResponseTemplate::new(200).set_body_json(answer))
        .mount_as_scoped()
        .await;
    let sync = client
        .sliding_sync("map")
        .expect("a name for the sync")
        .add_list(
            SlidingSyncList::builder("all")
                .sync_mode(SlidingSyncMode::new_selective().range(0..=10)),
        )
        .build()
        .await
        .expect("a sync");
    let mut answers = std::pin::pin!(sync.sync());
    answers
        .next()
        .await
        .expect("an answer")
        .expect("one that can be read");
}

/// What a map that is open knows of a room stays what a reading from nothing
/// finds, through people who join, leave and change their name (D1282).
/// Sliding sync says nothing of that to the SDK's own list of changes, so this
/// goes through it.
#[tokio::test(flavor = "multi_thread")]
async fn what_is_known_of_members_follows_every_sync() {
    let server = MatrixMockServer::new().await;
    let indexed = Indexed::new().await;
    let client = indexed.client(server.client_builder()).await;
    let create = json!({
        "type": "m.room.create",
        "state_key": "",
        "event_id": "$create",
        "sender": "@fox:hs.test",
        "origin_server_ts": 1_750_000_000_000_u64,
        "content": { "room_version": "11" },
    });
    slide(
        &server,
        &client,
        json!({
            "!one:hs.test": { "initial": true, "required_state": [
                create,
                member("@ada:hs.test", "Ada", "join", 1),
                member("@bea:hs.test", "Bea", "join", 2),
            ]},
            "!two:hs.test": { "initial": true, "required_state": [
                create,
                member("@bea:hs.test", "Bea", "join", 3),
            ]},
        }),
    )
    .await;

    let (ids, keys) = (ProfileIds::default(), Keys::default());
    let mut known = Known::default();
    // Who gets which number is the store's order, so the names are put in one.
    let named = |snap: &NetworkMapSnapshot, room: &str| -> Vec<String> {
        let room = ids.room(&RoomId::parse(room).expect("a room ID"));
        let mut names: Vec<String> = snap
            .memberships
            .iter()
            .filter(|m| m.room == room)
            .filter_map(|m| snap.people.iter().find(|p| p.shared_id == m.person))
            .map(|p| p.name.to_string())
            .collect();
        names.sort();
        names
    };
    let before = collect_at(&client, &indexed.index, &ids, &keys, &mut known, 0, 1).await;
    assert_eq!(named(&before, "!one:hs.test"), ["Ada", "Bea"]);
    assert_eq!(named(&before, "!two:hs.test"), ["Bea"]);
    assert_eq!(before.people.len(), 2, "each person is there once");

    slide(
        &server,
        &client,
        json!({
            "!one:hs.test": { "required_state": [
                member("@ada:hs.test", "Ada L", "join", 4),
                member("@bea:hs.test", "Bea", "leave", 5),
                member("@cat:hs.test", "Cat", "join", 6),
            ]},
        }),
    )
    .await;
    let after = collect_at(&client, &indexed.index, &ids, &keys, &mut known, 0, 1).await;
    assert_eq!(named(&after, "!one:hs.test"), ["Ada L", "Cat"]);
    assert_eq!(named(&after, "!two:hs.test"), ["Bea"]);
    let mut nothing = Known::default();
    let anew = collect_at(&client, &indexed.index, &ids, &keys, &mut nothing, 0, 1).await;
    assert_eq!(after, anew);
    assert!(!format!("{known:?}").contains("Ada"));
}

/// How long a large account takes to read, the first time and with one person
/// changed. Run in a release build, with `--ignored --nocapture`.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "a measurement, not a check"]
async fn a_large_account() {
    const ROOMS: usize = 350;
    const PEOPLE: usize = 60_000;
    let server = MatrixMockServer::new().await;
    let indexed = Indexed::new().await;
    let store = SqliteStateStore::open(indexed.dir.join("state"), None)
        .await
        .expect("a state store");
    let client = server
        .client_builder()
        .on_builder(|b| {
            let locks = CrossProcessLockConfig::multi_process("main");
            b.store_config(StoreConfig::new(locks).state_store(store))
        })
        .build()
        .await;
    let room = |number: usize| RoomId::parse(format!("!room-{number}:hs.test")).expect("a room ID");
    let mut given = 0;
    for number in 0..ROOMS {
        // Few rooms are large and most are small, as on a real account.
        let size = (21_000 / (number + 1)).max(2);
        let members = (0..size).map(|at| {
            let user = (at * 7919 + number * 31) % PEOPLE;
            raw_state(&member(
                &format!("@user-{user}:hs.test"),
                &format!("Person {user}"),
                "join",
                given + at,
            ))
        });
        let joined = JoinedRoomBuilder::new(room(number)).add_state_bulk(members);
        server.sync_room(&client, joined).await;
        given += size;
    }
    println!("== {ROOMS} rooms, {given} memberships");

    let at = Instant::now();
    for room in client.joined_rooms() {
        room.members_no_sync(RoomMemberships::JOIN)
            .await
            .expect("the members are in the store");
    }
    println!("   every member, as it was   {:?}", at.elapsed());

    let (ids, keys) = (ProfileIds::default(), Keys::default());
    let mut known = Known::default();
    for what in ["the first reading      ", "with nothing changed   "] {
        let at = Instant::now();
        let snap = collect_at(&client, &indexed.index, &ids, &keys, &mut known, 0, 1).await;
        println!("   {what}   {:?}", at.elapsed());
        assert_eq!(snap.rooms.len(), ROOMS);
    }
    let one = raw_state(&member("@user-1:hs.test", "Another name", "join", given));
    let joined = JoinedRoomBuilder::new(room(0)).add_state_bulk([one]);
    server.sync_room(&client, joined).await;
    let at = Instant::now();
    let snap = collect_at(&client, &indexed.index, &ids, &keys, &mut known, 0, 1).await;
    println!("   with one person changed   {:?}", at.elapsed());
    assert!(snap.people.iter().any(|p| &*p.name == "Another name"));
}
