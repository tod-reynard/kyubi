// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests of the actor's message search (`kyubi_matrix::account::search`)
//! and of what it says of a room (`kyubi_matrix::account::room_info`)
//! against matrix-sdk's `MatrixMockServer`: a search reads the messages the
//! event cache holds, each as its latest edit by its own sender says, and
//! none that is deleted; `from:` and `has:` filter; a search of the whole
//! account looks in every joined room; typing asks the homeserver nothing;
//! older messages come from the homeserver only when asked for, are
//! searched then, and are asked for a bounded number of times; a message
//! deleted while a search is open goes from it; an encrypted room is searched
//! once its keys are here; a closed search sends nothing more; and a followed room is sent again when it changes. Every
//! identifier is synthetic.

use std::path::PathBuf;
use std::time::Duration;

use kyubi_core::message_search::Stretch;
use kyubi_matrix::account::actor::{AccountEvent, Busy};
use kyubi_matrix::account::message_index::MessageIndex;
use kyubi_matrix::account::room_info::{
    History, RoomDetails, RoomInfoCommand, RoomInfoEvent, RoomInfos,
};
use kyubi_matrix::account::rows::Keys;
use kyubi_matrix::account::search::{
    Bounds, Has, Older, SearchEvent, SearchResults, SearchScope, Searches,
};
use kyubi_matrix::account::spaces::JoinRule;
use matrix_sdk::ruma::events::AnySyncStateEvent;
use matrix_sdk::ruma::events::room::history_visibility::HistoryVisibility;
use matrix_sdk::ruma::events::room::join_rules::JoinRule as SdkJoinRule;
use matrix_sdk::ruma::events::room::message::{
    RoomMessageEventContent, RoomMessageEventContentWithoutRelation,
};
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{
    RoomVersionId, UserId, device_id, event_id, room_alias_id, room_id, user_id,
};
use matrix_sdk::store::StoreConfig;
use matrix_sdk::test_utils::client::MockClientBuilder;
use matrix_sdk::test_utils::mocks::{MatrixMockServer, RoomMessagesResponseTemplate};
use matrix_sdk::{Client, SqliteEventCacheStore};
use matrix_sdk_base::cross_process_lock::CrossProcessLockConfig;
use matrix_sdk_test::JoinedRoomBuilder;
use matrix_sdk_test::event_factory::EventFactory;
use tokio::sync::mpsc;

fn hana() -> &'static UserId {
    user_id!("@hana:hs.test")
}

fn ken() -> &'static UserId {
    user_id!("@ken:hs.test")
}

/// A message index in a directory of its own, which goes with it.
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
        let dir = std::env::temp_dir().join(format!("kyubi-index-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("a directory");
        Self {
            index: MessageIndex::open(&dir).await,
            dir,
        }
    }

    /// The client `builder` makes, with its event cache's store followed by
    /// the index, as `build_client` has it.
    async fn client(&self, builder: MockClientBuilder) -> Client {
        let events = SqliteEventCacheStore::open(self.dir.join("events"), None);
        let events = self.index.watch(events.await.expect("a store"));
        let locks = CrossProcessLockConfig::multi_process("main");
        builder
            .on_builder(|builder| {
                builder.store_config(StoreConfig::new(locks).event_cache_store(events))
            })
            .build()
            .await
    }

    /// Such a client, with the index attended, as an actor has it.
    async fn attended(&self, builder: MockClientBuilder) -> Client {
        let client = self.client(builder).await;
        self.index.attend(client.clone());
        client
    }
}

/// The account's searches, and what they send.
struct Rig {
    searches: Searches,
    received: mpsc::UnboundedReceiver<AccountEvent>,
}

impl Rig {
    fn new(client: &Client, keys: &Keys, indexed: &Indexed) -> Self {
        let (events, received) = mpsc::unbounded_channel();
        Self {
            searches: Searches::new(
                client.clone(),
                keys.clone(),
                events,
                Busy::default(),
                indexed.index.clone(),
            ),
            received,
        }
    }

    /// The next results that `wanted` holds of.
    async fn next(&mut self, wanted: impl Fn(&SearchResults) -> bool) -> SearchResults {
        tokio::time::timeout(Duration::from_secs(20), async {
            loop {
                match self.received.recv().await.expect("the search goes on") {
                    AccountEvent::Search(SearchEvent::Results(results)) if wanted(&results) => {
                        return *results;
                    }
                    _ => {}
                }
            }
        })
        .await
        .expect("results in time")
    }

    /// The whole results of `text` in open search 1.
    async fn found(&mut self, asked: u64, text: &str) -> SearchResults {
        self.searches
            .query(1, asked, text.to_owned(), Bounds::default());
        self.next(|r| r.asked == asked && !r.running).await
    }
}

fn texts(results: &SearchResults) -> Vec<&str> {
    results.hits.iter().map(|hit| hit.text.as_str()).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_room_is_searched_as_its_latest_edits_say() {
    let server = MatrixMockServer::new().await;
    let indexed = Indexed::new().await;
    let client = indexed.attended(server.client_builder()).await;
    let room_id = room_id!("!tea:hs.test");
    let f = EventFactory::new().room(room_id).sender(hana());
    let edited = |text: &str| RoomMessageEventContentWithoutRelation::text_plain(text);
    let _room = server
        .sync_room(
            &client,
            JoinedRoomBuilder::new(room_id)
                .add_state_event(
                    f.member(hana())
                        .display_name("Hana Mori")
                        .event_id(event_id!("$hana:hs.test")),
                )
                .add_timeline_event(
                    f.text_msg("Green tea at noon")
                        .server_ts(1_000)
                        .event_id(event_id!("$1:hs.test")),
                )
                .add_timeline_event(
                    f.text_msg("Coffee")
                        .server_ts(2_000)
                        .event_id(event_id!("$2:hs.test")),
                )
                .add_timeline_event(
                    f.text_msg("Black TEA, see https://tea.example")
                        .sender(ken())
                        .server_ts(3_000)
                        .event_id(event_id!("$3:hs.test")),
                )
                .add_timeline_event(
                    f.text_msg("* Oolong tea")
                        .edit(event_id!("$2:hs.test"), edited("Oolong tea"))
                        .server_ts(4_000)
                        .event_id(event_id!("$4:hs.test")),
                )
                // Another person's edit of it does not count.
                .add_timeline_event(
                    f.text_msg("* Water")
                        .sender(ken())
                        .edit(event_id!("$2:hs.test"), edited("Water"))
                        .server_ts(5_000)
                        .event_id(event_id!("$5:hs.test")),
                )
                .add_timeline_event(
                    f.text_msg("Tea that was deleted")
                        .server_ts(6_000)
                        .event_id(event_id!("$6:hs.test")),
                )
                .add_timeline_event(
                    f.redaction(event_id!("$6:hs.test"))
                        .server_ts(7_000)
                        .event_id(event_id!("$7:hs.test")),
                )
                .add_timeline_event(
                    f.image("teapot.png".to_owned(), "mxc://hs.test/pot".into())
                        .sender(ken())
                        .server_ts(8_000)
                        .event_id(event_id!("$8:hs.test")),
                ),
        )
        .await;
    let keys = Keys::default();
    let mut rig = Rig::new(&client, &keys, &indexed);
    rig.searches.open(1, SearchScope::Room(keys.room(room_id)));
    // The cache takes the sync's events in a task of its own.
    let opened = loop {
        let opened = rig.found(1, "").await;
        if opened.looked == 4 {
            break opened;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    };
    assert_eq!((opened.found, opened.hits.len()), (0, 0));
    assert_eq!(opened.oldest, Some(1_000));
    assert_eq!(opened.older, Older::Can);

    let tea = rig.found(2, "tea").await;
    assert_eq!(
        texts(&tea),
        [
            "teapot.png",
            "Black TEA, see https://tea.example",
            "Oolong tea",
            "Green tea at noon"
        ],
        "newest first, by when the message was sent, not its edit"
    );
    assert_eq!(tea.found, 4);
    assert_eq!(texts(&rig.found(3, "water").await), Vec::<&str>::new());
    assert_eq!(texts(&rig.found(4, "coffee").await), Vec::<&str>::new());
    assert_eq!(texts(&rig.found(5, "deleted").await), Vec::<&str>::new());
    assert_eq!(
        texts(&rig.found(6, "from:mori TEA").await),
        ["Oolong tea", "Green tea at noon"]
    );
    assert_eq!(
        texts(&rig.found(7, "from:ken has:link").await),
        ["Black TEA, see https://tea.example"]
    );
    let pot = rig.found(8, "has:image").await;
    assert_eq!(pot.hits.first().and_then(|hit| hit.has), Some(Has::Image));

    let asked = server
        .server()
        .received_requests()
        .await
        .unwrap_or_default();
    assert!(
        !asked.iter().any(|r| r.url.path().ends_with("/messages")),
        "a search asks the homeserver nothing"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn every_joined_room_of_the_account_is_searched() {
    let server = MatrixMockServer::new().await;
    let indexed = Indexed::new().await;
    let client = indexed.attended(server.client_builder()).await;
    let keys = Keys::default();
    for (room_id, id, at) in [
        (room_id!("!one:hs.test"), event_id!("$one:hs.test"), 1_000),
        (room_id!("!two:hs.test"), event_id!("$two:hs.test"), 2_000),
    ] {
        let f = EventFactory::new().room(room_id).sender(hana());
        server
            .sync_room(
                &client,
                JoinedRoomBuilder::new(room_id)
                    .add_timeline_event(f.text_msg("More tea").server_ts(at).event_id(id)),
            )
            .await;
    }
    let mut rig = Rig::new(&client, &keys, &indexed);
    rig.searches.open(1, SearchScope::Account);
    let mut asked = 0;
    let found = loop {
        asked += 1;
        let found = rig.found(asked, "tea").await;
        if found.looked == 2 {
            break found;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    };
    let rooms: Vec<_> = found.hits.iter().map(|hit| hit.room).collect();
    assert_eq!(
        rooms,
        [
            keys.room(room_id!("!two:hs.test")),
            keys.room(room_id!("!one:hs.test"))
        ]
    );
    assert_eq!(found.older, Older::Never);
}

/// Words on where and when to look narrow the rooms and the account that are
/// looked through, and find messages without a word of their text. Another
/// account that has the same message says so.
#[tokio::test(flavor = "multi_thread")]
async fn a_search_stays_where_the_query_says() {
    let server = MatrixMockServer::new().await;
    let indexed = Indexed::new().await;
    let client = indexed.attended(server.client_builder()).await;
    let keys = Keys::default();
    for (room_id, name, id, at) in [
        (
            room_id!("!one:hs.test"),
            "Tea Garden",
            event_id!("$one:hs.test"),
            1_000,
        ),
        (
            room_id!("!two:hs.test"),
            "Trains",
            event_id!("$two:hs.test"),
            2_000,
        ),
    ] {
        let f = EventFactory::new().room(room_id).sender(hana());
        server
            .sync_room(
                &client,
                JoinedRoomBuilder::new(room_id)
                    .add_state_event(f.room_name(name))
                    .add_timeline_event(f.text_msg("More tea").server_ts(at).event_id(id)),
            )
            .await;
        // The room list has it computed for each room it shows.
        let room = client.get_room(room_id).expect("joined");
        room.display_name().await.expect("a name");
    }
    let mut rig = Rig::new(&client, &keys, &indexed);
    rig.searches.open(1, SearchScope::Account);
    let mut asked = 0;
    while rig.found(asked, "tea").await.looked != 2 {
        asked += 1;
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let mut seen = async |text: &str, from: Option<u64>, until: Option<u64>| {
        asked += 1;
        let bounds = Bounds {
            names: vec!["Work".to_owned()],
            stretch: Some(Stretch { from, until }),
        };
        rig.searches.query(1, asked, text.to_owned(), bounds);
        let found = rig.next(|r| r.asked == asked && !r.running).await;
        let times: Vec<u64> = found.hits.iter().map(|hit| hit.time).collect();
        (times, found.looked)
    };
    for (query, from, until, times, looked) in [
        ("tea in:gard", None, None, &[1_000_u64][..], 1),
        ("in:teagarden", None, None, &[1_000], 1),
        ("in:tea in:trains", None, None, &[], 0),
        // Half typed, it narrows nothing.
        ("tea in:", None, None, &[2_000, 1_000], 2),
        ("in:", None, None, &[], 0),
        ("tea account:work", None, None, &[2_000, 1_000], 2),
        ("tea account:home", None, None, &[], 0),
        ("after:1969", Some(1_001), None, &[2_000], 1),
        ("tea before:2025", None, Some(2_000), &[1_000], 1),
        ("water before:2025", None, Some(2_000), &[], 1),
        ("before:soon", None, None, &[], 0),
    ] {
        let found = seen(query, from, until).await;
        assert_eq!(found, (times.to_vec(), looked), "{query}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn older_messages_are_loaded_when_asked_and_searched() {
    let server = MatrixMockServer::new().await;
    let indexed = Indexed::new().await;
    let client = indexed.attended(server.client_builder()).await;
    let room_id = room_id!("!old:hs.test");
    let f = EventFactory::new().room(room_id).sender(hana());
    server
        .mock_room_messages()
        .match_from("before")
        .ok(RoomMessagesResponseTemplate::default().events(vec![
            f.text_msg("The first tea")
                .server_ts(1_000)
                .event_id(event_id!("$old:hs.test")),
        ]))
        .mock_once()
        .mount()
        .await;
    server
        .sync_room(
            &client,
            JoinedRoomBuilder::new(room_id)
                .set_timeline_prev_batch("before".to_owned())
                .set_timeline_limited()
                .add_timeline_event(
                    f.text_msg("The latest tea")
                        .server_ts(2_000)
                        .event_id(event_id!("$new:hs.test")),
                ),
        )
        .await;
    let keys = Keys::default();
    let mut rig = Rig::new(&client, &keys, &indexed);
    rig.searches.open(1, SearchScope::Room(keys.room(room_id)));
    let mut asked = 0;
    while {
        asked += 1;
        rig.found(asked, "tea").await.looked != 1
    } {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    rig.searches.older(1);
    let loaded = rig
        .next(|r| !matches!(r.older, Older::Can | Older::Loading))
        .await;
    assert_eq!(texts(&loaded), ["The latest tea", "The first tea"]);
    assert_eq!(loaded.older, Older::Start);
}

/// The pages of messages the homeserver was asked for.
async fn pages(server: &MatrixMockServer) -> usize {
    server
        .server()
        .received_requests()
        .await
        .unwrap_or_default()
        .iter()
        .filter(|request| request.url.path().ends_with("/messages"))
        .count()
}

/// A homeserver that gives the same message, the account's own, in every
/// page and always promises more: a request for older messages ends after
/// ten pages, though the message is one the store holds.
#[tokio::test(flavor = "multi_thread")]
async fn a_request_for_older_messages_is_bounded() {
    let server = MatrixMockServer::new().await;
    let indexed = Indexed::new().await;
    let client = indexed.attended(server.client_builder()).await;
    let own = client.user_id().expect("signed in").to_owned();
    let room_id = room_id!("!notes:hs.test");
    let f = EventFactory::new().room(room_id).sender(&own);
    let note = || {
        f.text_msg("Buy tea")
            .server_ts(1_000)
            .event_id(event_id!("$note:hs.test"))
    };
    server
        .mock_room_messages()
        .ok(RoomMessagesResponseTemplate::default()
            .events(vec![note()])
            .end_token("more"))
        .mount()
        .await;
    server
        .sync_room(
            &client,
            JoinedRoomBuilder::new(room_id)
                .set_timeline_prev_batch("before".to_owned())
                .set_timeline_limited()
                .add_timeline_event(note()),
        )
        .await;
    let keys = Keys::default();
    let mut rig = Rig::new(&client, &keys, &indexed);
    rig.searches.open(1, SearchScope::Room(keys.room(room_id)));
    let mut asked = 0;
    while {
        asked += 1;
        rig.found(asked, "tea").await.looked != 1
    } {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    rig.searches.older(1);
    rig.next(|r| r.older == Older::Loading).await;
    let loaded = rig.next(|r| r.older != Older::Loading).await;
    assert_eq!(loaded.older, Older::Can);
    assert_eq!(texts(&loaded), ["Buy tea"]);
    assert_eq!(pages(&server).await, 10);
}

/// A page the homeserver refuses ends the request, which can be made again.
#[tokio::test(flavor = "multi_thread")]
async fn a_page_that_fails_ends_the_request() {
    let server = MatrixMockServer::new().await;
    let indexed = Indexed::new().await;
    let client = indexed.attended(server.client_builder()).await;
    let room_id = room_id!("!refused:hs.test");
    let f = EventFactory::new().room(room_id).sender(hana());
    server
        .sync_room(
            &client,
            JoinedRoomBuilder::new(room_id)
                .set_timeline_prev_batch("before".to_owned())
                .set_timeline_limited()
                .add_timeline_event(f.text_msg("Tea").event_id(event_id!("$tea:hs.test"))),
        )
        .await;
    let keys = Keys::default();
    let mut rig = Rig::new(&client, &keys, &indexed);
    rig.searches.open(1, SearchScope::Room(keys.room(room_id)));
    let mut asked = 0;
    while {
        asked += 1;
        rig.found(asked, "tea").await.looked != 1
    } {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    // Nothing answers `/messages`, so the mock server says 404.
    rig.searches.older(1);
    rig.next(|r| r.older == Older::Loading).await;
    let loaded = rig.next(|r| r.older != Older::Loading).await;
    assert_eq!(loaded.older, Older::Failed);
    assert_eq!(texts(&loaded), ["Tea"], "what was found stays");
}

/// A message deleted while the search shows it goes, with nothing typed.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_deleted_meanwhile_goes_from_an_open_search() {
    let server = MatrixMockServer::new().await;
    let indexed = Indexed::new().await;
    let client = indexed.attended(server.client_builder()).await;
    let room_id = room_id!("!gone:hs.test");
    let f = EventFactory::new().room(room_id).sender(hana());
    server
        .sync_room(
            &client,
            JoinedRoomBuilder::new(room_id)
                .add_timeline_event(f.text_msg("Secret tea").event_id(event_id!("$1:hs.test"))),
        )
        .await;
    let keys = Keys::default();
    let mut rig = Rig::new(&client, &keys, &indexed);
    rig.searches.open(1, SearchScope::Room(keys.room(room_id)));
    rig.searches
        .query(1, 1, "tea".to_owned(), Bounds::default());
    rig.next(|r| r.asked == 1 && r.found == 1).await;
    server
        .sync_room(
            &client,
            JoinedRoomBuilder::new(room_id).add_timeline_event(
                f.redaction(event_id!("$1:hs.test"))
                    .event_id(event_id!("$2:hs.test")),
            ),
        )
        .await;
    let after = rig.next(|r| r.asked == 1 && r.found == 0).await;
    assert_eq!(after.hits.len(), 0);
}

/// The event cache forgets every message when the account ignores somebody,
/// and so cannot tell what is deleted after that. The index can. It also
/// keeps what the person ignored had said, and searches none of it.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_deleted_after_somebody_was_ignored_is_gone() {
    let server = MatrixMockServer::new().await;
    let indexed = Indexed::new().await;
    let client = indexed.attended(server.client_builder()).await;
    let room_id = room_id!("!emptied:hs.test");
    let f = EventFactory::new().room(room_id).sender(hana());
    let (first, second) = (event_id!("$1:hs.test"), event_id!("$2:hs.test"));
    server
        .sync_room(
            &client,
            JoinedRoomBuilder::new(room_id)
                .add_timeline_event(f.text_msg("Secret tea").event_id(first))
                .add_timeline_event(f.text_msg("Tea with milk").event_id(second))
                .add_timeline_event(
                    f.text_msg("Tea with salt")
                        .sender(ken())
                        .event_id(event_id!("$3:hs.test")),
                ),
        )
        .await;
    let keys = Keys::default();
    let mut rig = Rig::new(&client, &keys, &indexed);
    rig.searches.open(1, SearchScope::Room(keys.room(room_id)));
    rig.searches
        .query(1, 1, "tea".to_owned(), Bounds::default());
    let before = rig.next(|r| r.asked == 1 && r.found == 3).await;
    assert_eq!(before.looked, 3);

    server
        .mock_sync()
        .ok_and_run(&client, |sync| {
            sync.add_global_account_data(f.ignored_user_list([ken().to_owned()]));
        })
        .await;
    let (cache, _tasks) = client
        .event_cache()
        .expect("followed")
        .room(room_id)
        .await
        .expect("followed");
    while cache.find_event(first).await.expect("asked").is_some() {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    rig.searches
        .query(1, 2, "tea".to_owned(), Bounds::default());
    let ignored = rig.next(|r| r.asked == 2).await;
    assert_eq!((ignored.found, ignored.looked), (2, 2));

    server
        .sync_room(
            &client,
            JoinedRoomBuilder::new(room_id)
                .add_timeline_event(f.redaction(first).event_id(event_id!("$4:hs.test"))),
        )
        .await;
    let after = rig.next(|r| r.asked == 2 && r.found == 1).await;
    assert_eq!(texts(&after), ["Tea with milk"]);

    server
        .mock_sync()
        .ok_and_run(&client, |sync| {
            sync.add_global_account_data(f.ignored_user_list([]));
        })
        .await;
    rig.searches
        .query(1, 3, "salt".to_owned(), Bounds::default());
    let heard = rig.next(|r| r.asked == 3).await;
    assert_eq!(texts(&heard), ["Tea with salt"]);
}

/// Closing a search ends it, and one opened under its number starts over.
#[tokio::test(flavor = "multi_thread")]
async fn a_closed_search_sends_nothing_more() {
    let server = MatrixMockServer::new().await;
    let indexed = Indexed::new().await;
    let client = indexed.attended(server.client_builder()).await;
    let room_id = room_id!("!closed:hs.test");
    let f = EventFactory::new().room(room_id).sender(hana());
    server
        .sync_room(
            &client,
            JoinedRoomBuilder::new(room_id)
                .add_timeline_event(f.text_msg("Tea").event_id(event_id!("$1:hs.test"))),
        )
        .await;
    let keys = Keys::default();
    let mut rig = Rig::new(&client, &keys, &indexed);
    let scope = SearchScope::Room(keys.room(room_id));
    rig.searches.open(1, scope);
    rig.found(7, "tea").await;
    rig.searches.close(1);
    rig.searches
        .query(1, 8, "tea".to_owned(), Bounds::default());
    rig.searches.open(1, scope);
    let first = rig.next(|r| r.asked != 7).await;
    assert_eq!(first.asked, 0, "the old search answered nothing more");
    rig.searches.stop().await;
    while rig.received.try_recv().is_ok() {}
    server
        .sync_room(
            &client,
            JoinedRoomBuilder::new(room_id)
                .add_timeline_event(f.text_msg("More tea").event_id(event_id!("$2:hs.test"))),
        )
        .await;
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert!(rig.received.try_recv().is_err(), "a stopped search is over");
}

/// In an encrypted room the search finds what the account could decrypt,
/// and counts what it could not until the key arrives.
#[tokio::test(flavor = "multi_thread")]
async fn an_encrypted_room_is_searched_once_its_key_is_here() {
    let server = MatrixMockServer::new().await;
    server.mock_crypto_endpoints_preset().await;
    let indexed = Indexed::new().await;
    let (alice, bob) = (user_id!("@alice:hs.test"), user_id!("@bob:hs.test"));
    let alice = server
        .client_builder_for_crypto_end_to_end(alice, device_id!("ALICE"))
        .build()
        .await;
    let bob = server.client_builder_for_crypto_end_to_end(bob, device_id!("BOB"));
    let bob = indexed.attended(bob).await;
    server.exchange_e2ee_identities(&alice, &bob).await;
    let room_id = room_id!("!sealed:hs.test");
    let alice_id = alice.user_id().expect("signed in").to_owned();
    let bob_id = bob.user_id().expect("signed in").to_owned();
    let f = EventFactory::new().room(room_id).sender(&alice_id);
    server
        .mock_room_state_encryption()
        .encrypted()
        .mount()
        .await;
    for client in [&alice, &bob] {
        server
            .sync_room(
                client,
                JoinedRoomBuilder::new(room_id)
                    .add_state_event(f.member(&alice_id).event_id(event_id!("$alice:hs.test")))
                    .add_state_event(
                        f.member(&bob_id)
                            .sender(&bob_id)
                            .event_id(event_id!("$bob:hs.test")),
                    )
                    .add_state_event(
                        f.room_encryption()
                            .event_id(event_id!("$encryption:hs.test")),
                    ),
            )
            .await;
    }
    server
        .mock_get_members()
        .ok(vec![
            f.member(&alice_id)
                .event_id(event_id!("$alice:hs.test"))
                .into_raw(),
            f.member(&bob_id)
                .sender(&bob_id)
                .event_id(event_id!("$bob:hs.test"))
                .into_raw(),
        ])
        .mount()
        .await;
    let (guard, room_key) = server.mock_capture_put_to_device(&alice_id).await;
    let (sent, sending) = server
        .mock_room_send()
        .ok_with_capture(event_id!("$sealed:hs.test"), &*alice_id);
    let sending = sending.mock_once().mount_as_scoped().await;
    alice
        .get_room(room_id)
        .expect("joined")
        .send(RoomMessageEventContent::text_plain("Sealed tea"))
        .await
        .expect("sent");
    let sealed = sent.await.expect("captured");
    let room_key = room_key.await;
    drop((guard, sending));

    server
        .sync_room(
            &bob,
            JoinedRoomBuilder::new(room_id).add_timeline_event(sealed),
        )
        .await;
    let keys = Keys::default();
    let mut rig = Rig::new(&bob, &keys, &indexed);
    rig.searches.open(1, SearchScope::Room(keys.room(room_id)));
    rig.searches
        .query(1, 1, "tea".to_owned(), Bounds::default());
    let before = rig.next(|r| r.asked == 1 && r.unreadable == 1).await;
    assert_eq!((before.found, before.looked), (0, 0));

    server
        .mock_sync()
        .ok_and_run(&bob, |sync| {
            sync.add_to_device_event(room_key.deserialize_as().expect("a to-device event"));
        })
        .await;
    let after = rig.next(|r| r.asked == 1 && r.found == 1).await;
    assert_eq!(texts(&after), ["Sealed tea"]);
    assert_eq!(after.unreadable, 0);
}

/// What the event cache stored before anybody attended the index is read
/// once it is, for a search of the room and for one of every room.
#[tokio::test(flavor = "multi_thread")]
async fn messages_stored_before_the_index_ran_are_found() {
    let server = MatrixMockServer::new().await;
    let indexed = Indexed::new().await;
    let client = indexed.client(server.client_builder()).await;
    let rooms = [
        (room_id!("!one:hs.test"), event_id!("$one:hs.test")),
        (room_id!("!two:hs.test"), event_id!("$two:hs.test")),
    ];
    for (room_id, id) in rooms {
        let f = EventFactory::new().room(room_id).sender(hana());
        let room = server
            .sync_room(
                &client,
                JoinedRoomBuilder::new(room_id)
                    .add_timeline_event(f.text_msg("Old tea").server_ts(1_000).event_id(id)),
            )
            .await;
        while room.load_or_fetch_event(id, None).await.is_err() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
    let keys = Keys::default();
    let mut rig = Rig::new(&client, &keys, &indexed);
    rig.searches
        .open(1, SearchScope::Room(keys.room(room_id!("!one:hs.test"))));
    rig.searches
        .query(1, 1, "tea".to_owned(), Bounds::default());
    indexed.index.attend(client.clone());
    let found = rig.next(|r| r.asked == 1).await;
    assert_eq!((found.found, found.failed), (1, false));
    rig.searches.open(2, SearchScope::Account);
    rig.searches
        .query(2, 2, "tea".to_owned(), Bounds::default());
    let found = rig.next(|r| r.asked == 2 && !r.running).await;
    assert_eq!((found.found, found.failed), (2, false));
    indexed.index.stop().await;
}

/// Without an index a search says that it could not look.
#[tokio::test(flavor = "multi_thread")]
async fn a_search_without_an_index_says_so() {
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    let indexed = Indexed {
        index: MessageIndex::none(),
        dir: std::env::temp_dir().join(format!("kyubi-index-{}", uuid::Uuid::new_v4())),
    };
    indexed.index.attend(client.clone());
    let keys = Keys::default();
    let mut rig = Rig::new(&client, &keys, &indexed);
    rig.searches.open(1, SearchScope::Account);
    assert!(rig.found(1, "tea").await.failed);
    indexed.index.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_followed_room_is_sent_again_when_it_changes() {
    async fn next(received: &mut mpsc::UnboundedReceiver<AccountEvent>) -> Option<RoomDetails> {
        tokio::time::timeout(Duration::from_secs(20), async {
            loop {
                if let AccountEvent::RoomInfo(RoomInfoEvent::Read { details, .. }) =
                    received.recv().await.expect("the room is followed")
                {
                    return details.map(|details| *details);
                }
            }
        })
        .await
        .expect("an answer in time")
    }
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    let room_id = room_id!("!info:hs.test");
    let f = EventFactory::new().room(room_id).sender(hana());
    server
        .sync_room(
            &client,
            JoinedRoomBuilder::new(room_id)
                .add_state_event(f.create(hana(), RoomVersionId::V11))
                .add_state_event(f.room_topic("Tea and trains"))
                .add_state_event(f.room_join_rules(SdkJoinRule::Invite))
                .add_state_event(f.room_history_visibility(HistoryVisibility::Joined))
                .add_state_event(
                    f.canonical_alias(Some(room_alias_id!("#tea:hs.test").to_owned()), vec![]),
                ),
        )
        .await;
    let keys = Keys::default();
    let (events, mut received) = mpsc::unbounded_channel();
    let mut infos = RoomInfos::new(client.clone(), keys.clone(), events, Busy::default());
    let room = keys.room(room_id);
    infos.command(RoomInfoCommand::Open { room });
    let read = next(&mut received).await.expect("the room is known");
    let topic = |read: &RoomDetails| {
        let topic = read.topic.clone()?;
        Some((topic.text.to_string(), topic.html.map(|h| h.to_string())))
    };
    assert_eq!(topic(&read), Some(("Tea and trains".to_owned(), None)));
    assert_eq!(read.address.as_deref(), Some("#tea:hs.test"));
    assert_eq!(read.id, "!info:hs.test");
    assert_eq!(read.join_rule, JoinRule::Invite);
    assert_eq!(read.history, History::Joined);
    assert_eq!(read.version.as_deref(), Some("11"));
    assert!(!read.direct);
    assert!(!format!("{read:?}").contains("hs.test"));

    server
        .sync_room(
            &client,
            JoinedRoomBuilder::new(room_id).add_state_event(
                Raw::new(&serde_json::json!({
                    "type": "m.room.topic", "state_key": "", "sender": hana(),
                    "event_id": "$topic", "origin_server_ts": 2,
                    "content": {
                        "topic": "**Tea** alone",
                        "m.topic": { "m.text": [
                            { "mimetype": "text/html", "body": "<b>Tea</b> alone" },
                        ] },
                    },
                }))
                .expect("an event")
                .cast_unchecked::<AnySyncStateEvent>(),
            ),
        )
        .await;
    let read = loop {
        let read = next(&mut received).await.expect("still known");
        if topic(&read) != Some(("Tea and trains".to_owned(), None)) {
            break read;
        }
    };
    assert_eq!(
        topic(&read),
        Some(("Tea alone".to_owned(), Some("<b>Tea</b> alone".to_owned())))
    );

    infos.command(RoomInfoCommand::Open {
        room: keys.room(room_id!("!elsewhere:hs.test")),
    });
    assert_eq!(next(&mut received).await, None);
    infos.stop().await;
}
