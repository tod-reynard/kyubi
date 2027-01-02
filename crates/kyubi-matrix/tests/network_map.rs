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
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures_util::StreamExt as _;
use kyubi_core::member_lists::Coverage;
use kyubi_core::network_map::{
    AccountObs, ActivityWindow, Filter, NodeKind, ParentClaim, PersonObs, RoomObs, SpaceEdgeKind,
    build_graph,
};
use kyubi_matrix::account::actor::AccountEvent;
use kyubi_matrix::account::message_index::MessageIndex;
use kyubi_matrix::account::moderation::stopper;
use kyubi_matrix::account::network_changes::Watch;
use kyubi_matrix::account::network_map::{Known, NetworkMapSnapshot, NetworkPulse, collect_at};
use kyubi_matrix::account::network_members::{FetchMembers, FetchedLists, fetch};
use kyubi_matrix::account::notify::ProfileIds;
use kyubi_matrix::account::rows::Keys;
use kyubi_matrix::storage::{AcctId, StoreKey};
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
use matrix_sdk_test::event_factory::EventFactory;
use matrix_sdk_test::{JoinedRoomBuilder, LeftRoomBuilder};
use serde_json::json;
use tokio::sync::mpsc;

use crate::restore::MemoryStore;

/// Long enough for a change to be told.
const SOON: Duration = Duration::from_secs(10);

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

fn store_key() -> Arc<StoreKey> {
    let made = StoreKey::create(&MemoryStore::default(), AcctId::new_random());
    Arc::new(made.expect("a store key"))
}

/// The lists of an account that has fetched none.
fn lists() -> FetchedLists {
    FetchedLists::new(store_key())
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
    tokio::time::sleep(Duration::from_millis(80)).await;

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
        &lists(),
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
    assert_eq!(chat_info.coverage, Coverage::Partial);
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
            kept: Vec::new(),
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
        &lists(),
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
        tokio::time::sleep(Duration::from_millis(25)).await;
        snap1_30d = collect_at(
            &c1,
            &idx1.index,
            &ids,
            &k1,
            &mut known1,
            &lists(),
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
        &lists(),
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
        &lists(),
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
            &lists(),
            now - 86_400_000,
            now,
        )
        .await;
        let whole = read.rooms.iter().all(|room| room.msgs_in_window > 0);
        if whole && !read.talk.is_empty() {
            snap = Some(read);
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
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

/// A list that was fetched still counts as fetched after the SDK took its
/// mark back, in the next start too, and as whole again once the account
/// knows as many members as the homeserver counts (D1271).
#[tokio::test(flavor = "multi_thread")]
async fn a_fetched_list_is_not_forgotten() {
    let server = MatrixMockServer::new().await;
    let indexed = Indexed::new().await;
    let client = indexed
        .client(server.client_builder_for_crypto_end_to_end(fox(), device_id!("DEV1")))
        .await;
    let room = chat_room();
    let events = EventFactory::new().room(room).sender(fox());
    let own = || events.member(fox()).event_id(event_id!("$own"));
    let count =
        |joined: u64| json!({ "m.joined_member_count": joined, "m.invited_member_count": 0 });
    let joined = JoinedRoomBuilder::new(room).add_state_event(own());
    server
        .sync_room(&client, joined.set_room_summary(count(3)))
        .await;
    let (ids, keys) = (ProfileIds::default(), Keys::default());
    let key = store_key();
    let lists = FetchedLists::new(Arc::clone(&key));
    let held = async |lists: &FetchedLists| {
        let read = collect_at(
            &client,
            &indexed.index,
            &ids,
            &keys,
            &mut Known::default(),
            lists,
            0,
            1,
        )
        .await;
        read.rooms[0].coverage
    };
    assert_eq!(held(&lists).await, Coverage::Partial);

    let two = vec![
        own().into_raw(),
        events
            .member(mira())
            .event_id(event_id!("$mira"))
            .into_raw(),
    ];
    server.mock_get_members().ok(two).mount().await;
    let (_stopper, stop) = stopper();
    let (done, mut told) = mpsc::unbounded_channel();
    let asks = FetchMembers {
        rooms: vec![keys.room(room)],
        turn: None,
        stop,
        done,
    };
    fetch(&client, &keys, &lists, asks).await;
    assert_eq!(told.recv().await.map(|one| one.list), Some(Ok(())));

    // A sync that left something out takes the mark, here before anything
    // has looked at it.
    let joined = client.get_room(room).expect("joined");
    joined.mark_members_missing();
    assert_eq!(held(&lists).await, Coverage::Outdated);
    let next_start = FetchedLists::new(Arc::clone(&key));
    assert_eq!(held(&next_start).await, Coverage::Outdated);
    assert_eq!(
        held(&FetchedLists::new(store_key())).await,
        Coverage::Partial
    );

    let counted = JoinedRoomBuilder::new(room).set_room_summary(count(2));
    server.sync_room(&client, counted).await;
    assert_eq!(held(&next_start).await, Coverage::Full);
    indexed.index.stop().await;
}

/// While the map is open the account says when messages come, members join or
/// leave and the account leaves a room, each once the map can read it, and
/// says nothing of typing, nor of anything once the map closed (D1272).
#[tokio::test(flavor = "multi_thread")]
async fn what_the_map_reads_is_followed() {
    let server = MatrixMockServer::new().await;
    let indexed = Indexed::new().await;
    let client = indexed
        .client(server.client_builder_for_crypto_end_to_end(fox(), device_id!("DEV1")))
        .await;
    let room = chat_room();
    let events = EventFactory::new().room(room).sender(fox());
    let own = events.member(fox()).event_id(event_id!("$own"));
    server
        .sync_room(&client, JoinedRoomBuilder::new(room).add_state_event(own))
        .await;
    let (ids, keys, lists) = (ProfileIds::default(), Keys::default(), lists());
    let mut known = Known::default();
    let mut people = async || {
        let read = collect_at(
            &client,
            &indexed.index,
            &ids,
            &keys,
            &mut known,
            &lists,
            0,
            1,
        )
        .await;
        (read.rooms.len(), read.people.len())
    };
    assert_eq!(people().await, (1, 1), "the account itself");

    let (tell, mut told) = mpsc::unbounded_channel();
    let watch = Watch::start(&client, &indexed.index, tell);
    let mut changed = async |within: Duration| {
        let told = tokio::time::timeout(within, told.recv()).await;
        matches!(told, Ok(Some(AccountEvent::NetworkChanged)))
    };
    let joins = events
        .member(mira())
        .event_id(event_id!("$mira"))
        .into_raw_sync_state();
    let joined = JoinedRoomBuilder::new(room).add_state_bulk([joins]);
    server.sync_room(&client, joined).await;
    assert!(changed(SOON).await, "somebody joined");
    assert_eq!(people().await, (1, 2));

    let typed = JoinedRoomBuilder::new(room).add_typing(events.typing(vec![mira()]));
    server.sync_room(&client, typed).await;
    assert!(!changed(Duration::from_millis(600)).await, "somebody types");

    server.sync_room(&client, LeftRoomBuilder::new(room)).await;
    assert!(changed(SOON).await, "the account left");
    assert_eq!(people().await, (0, 0));

    drop(watch);
    let again = JoinedRoomBuilder::new(room);
    let again = again.add_timeline_event(events.text_msg("back").event_id(event_id!("$back")));
    server.sync_room(&client, again).await;
    assert!(!changed(Duration::from_millis(600)).await, "the map closed");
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
    let before = collect_at(
        &client,
        &indexed.index,
        &ids,
        &keys,
        &mut known,
        &lists(),
        0,
        1,
    )
    .await;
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
    let after = collect_at(
        &client,
        &indexed.index,
        &ids,
        &keys,
        &mut known,
        &lists(),
        0,
        1,
    )
    .await;
    assert_eq!(named(&after, "!one:hs.test"), ["Ada L", "Cat"]);
    assert_eq!(named(&after, "!two:hs.test"), ["Bea"]);
    let mut nothing = Known::default();
    let anew = collect_at(
        &client,
        &indexed.index,
        &ids,
        &keys,
        &mut nothing,
        &lists(),
        0,
        1,
    )
    .await;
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
        let snap = collect_at(
            &client,
            &indexed.index,
            &ids,
            &keys,
            &mut known,
            &lists(),
            0,
            1,
        )
        .await;
        println!("   {what}   {:?}", at.elapsed());
        assert_eq!(snap.rooms.len(), ROOMS);
    }
    let one = raw_state(&member("@user-1:hs.test", "Another name", "join", given));
    let joined = JoinedRoomBuilder::new(room(0)).add_state_bulk([one]);
    server.sync_room(&client, joined).await;
    let at = Instant::now();
    let snap = collect_at(
        &client,
        &indexed.index,
        &ids,
        &keys,
        &mut known,
        &lists(),
        0,
        1,
    )
    .await;
    println!("   with one person changed   {:?}", at.elapsed());
    assert!(snap.people.iter().any(|p| &*p.name == "Another name"));
}
