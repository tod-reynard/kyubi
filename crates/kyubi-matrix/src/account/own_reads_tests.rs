// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests of what is read without a receipt (D522), against matrix-sdk's
//! `MatrixMockServer`: that a room and a thread count as read then, as they
//! would with a receipt from the homeserver, that the messages after count
//! again, and that all of it is there after a restart. Every identifier is
//! synthetic.

use std::time::Duration;

use kyubi_core::levels::Matched;
use kyubi_core::levels::everyone::RoomMentions;
use matrix_sdk::authentication::matrix::MatrixSession;
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{RoomId, event_id, owned_device_id, owned_user_id, room_id};
use matrix_sdk::store::RoomLoadSettings;
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk::{SessionMeta, SessionTokens, SqliteStoreConfig, ThreadingSupport};
use matrix_sdk_test::JoinedRoomBuilder;
use matrix_sdk_test::event_factory::EventFactory;
use serde_json::json;

use super::super::levels;
use super::super::look::Receipts;
use super::*;

const OWN: &str = "@example:localhost";

fn room_id() -> &'static RoomId {
    room_id!("!tea:hs.test")
}

/// An account that has joined a room; `threaded` where its client has
/// threads apart, and `dir` where its stores are kept.
async fn account(server: &MatrixMockServer, threaded: bool, dir: Option<&std::path::Path>) -> Room {
    let threading = if threaded {
        ThreadingSupport::Enabled {
            with_subscriptions: false,
        }
    } else {
        ThreadingSupport::Disabled
    };
    let store = dir.map(|dir| SqliteStoreConfig::new(dir).passphrase(Some("synthetic")));
    let client = server
        .client_builder()
        .unlogged()
        .on_builder(|builder| {
            let builder = builder.with_threading_support(threading);
            match store {
                Some(store) => builder.sqlite_store_with_config_and_cache_path(store, None::<&str>),
                None => builder,
            }
        })
        .build()
        .await;
    let session = MatrixSession {
        meta: SessionMeta {
            user_id: owned_user_id!("@example:localhost"),
            device_id: owned_device_id!("DEVICEID"),
        },
        tokens: SessionTokens {
            access_token: "1234".to_owned(),
            refresh_token: None,
        },
    };
    client
        .matrix_auth()
        .restore_session(session, RoomLoadSettings::default())
        .await
        .expect("the session is restored");
    client.event_cache().expect("an event cache");
    match client.get_room(room_id()) {
        Some(room) => room,
        None => {
            server
                .sync_room(&client, JoinedRoomBuilder::new(room_id()))
                .await
        }
    }
}

/// An event as a sync delivers it.
fn event(id: &str, sender: &str, kind: &str, content: &Value) -> Value {
    json!({
        "type": kind,
        "event_id": id,
        "sender": sender,
        "origin_server_ts": 1_000,
        "content": content,
    })
}

fn text(id: &str) -> Value {
    let content = json!({ "msgtype": "m.text", "body": "a message" });
    event(id, "@hana:hs.test", "m.room.message", &content)
}

fn reply(id: &str, root: &str) -> Value {
    let content = json!({
        "msgtype": "m.text",
        "body": "a reply",
        "m.relates_to": { "rel_type": "m.thread", "event_id": root },
    });
    event(id, "@hana:hs.test", "m.room.message", &content)
}

/// Syncs `joined`. The mock server waits for a lock without tokio when its
/// answer is taken down, which never ends in a poll that has used tokio's
/// budget up, so this has none.
async fn sync_room(server: &MatrixMockServer, room: &Room, joined: JoinedRoomBuilder) {
    let client = room.client();
    tokio::task::unconstrained(server.sync_room(&client, joined)).await;
}

/// Syncs `events` into the room, and waits until the cache holds them.
async fn sync(server: &MatrixMockServer, room: &Room, events: &[Value]) {
    let mut joined = JoinedRoomBuilder::new(room_id());
    for event in events {
        let raw = Raw::from_json_string(event.to_string()).expect("a raw event");
        joined = joined.add_timeline_event(raw);
    }
    sync_room(server, room, joined).await;
    let last = events.last().expect("an event")["event_id"].clone();
    until("the cache holds the events", async || {
        let held = held(room, &ReceiptThread::Unthreaded)
            .await
            .expect("a cache");
        held.iter()
            .any(|held| held.event_id().map(EventId::as_str) == last.as_str())
    })
    .await;
    // The counts are written after the events, under the same lock.
    held(room, &ReceiptThread::Unthreaded).await;
}

async fn until(what: &str, done: impl AsyncFn() -> bool) {
    for _ in 0..400 {
        if done().await {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(done().await, "{what}");
}

/// What the room's record says is unread: messages, notifications and
/// mentions.
fn unread(room: &Room) -> [u64; 3] {
    let read = room.read_receipts();
    [read.num_unread, read.num_notifications, read.num_mentions]
}

fn latest(room: &Room) -> Option<OwnedEventId> {
    room.read_receipts().latest_active.map(|read| read.event_id)
}

/// The homeserver returns the account's private receipt.
async fn returned(server: &MatrixMockServer, room: &Room, event: &EventId, on: ReceiptThread) {
    let receipt = EventFactory::new()
        .read_receipts()
        .add(event, room.own_user_id(), ReceiptType::ReadPrivate, on)
        .into_event();
    let joined = JoinedRoomBuilder::new(room_id()).add_receipt(receipt);
    sync_room(server, room, joined).await;
}

/// Lets the mock server be dropped: it waits for a lock then, which never
/// ends in a poll that has used tokio's budget up. This begins a new poll.
async fn end() {
    tokio::task::yield_now().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_room_is_read_and_later_messages_count_again() {
    let server = MatrixMockServer::new().await;
    let room = account(&server, false, None).await;
    let on = ReceiptThread::Main;
    sync(&server, &room, &[text("$1"), text("$2"), text("$3")]).await;
    assert_eq!(unread(&room)[0], 3);
    assert!(
        keep(&room, false, &on, event_id!("$2"), None)
            .await
            .expect("kept")
    );
    assert_eq!(unread(&room)[0], 1);
    assert!(
        keep(&room, false, &on, event_id!("$3"), None)
            .await
            .expect("kept")
    );
    assert_eq!(unread(&room), [0; 3]);
    assert!(
        !keep(&room, false, &on, event_id!("$3"), None)
            .await
            .expect("kept")
    );

    // Not back, neither by hand nor by an older receipt that comes late.
    assert!(
        !keep(&room, false, &on, event_id!("$1"), None)
            .await
            .expect("kept")
    );
    let last = kept(&room, &on).await.expect("the store answers");
    assert_eq!(last.as_deref(), Some(event_id!("$3")));
    returned(&server, &room, event_id!("$1"), ReceiptThread::Unthreaded).await;
    sync(&server, &room, &[text("$4")]).await;
    assert_eq!(unread(&room)[0], 1);
    assert_eq!(latest(&room).as_deref(), Some(event_id!("$3")));

    // A later receipt from another client counts.
    returned(&server, &room, event_id!("$4"), ReceiptThread::Unthreaded).await;
    until("the later receipt counts", async || unread(&room)[0] == 0).await;
    end().await;
}

/// For each event of a room with one of everything, what is unread once it
/// is kept as read is what matrix-sdk counts once the homeserver returns a
/// receipt for it, with threads apart and without.
#[tokio::test(flavor = "multi_thread")]
async fn it_counts_as_a_receipt_from_the_homeserver_does() {
    let hana = "@hana:hs.test";
    let message = |body: &str| json!({ "msgtype": "m.text", "body": body });
    let edit = json!({
        "msgtype": "m.text", "body": "* edited",
        "m.new_content": { "msgtype": "m.text", "body": "edited" },
        "m.relates_to": { "rel_type": "m.replace", "event_id": "$a" },
    });
    let mention = json!({
        "msgtype": "m.text", "body": "you", "m.mentions": { "user_ids": [OWN] },
    });
    let reaction = json!({
        "m.relates_to": { "rel_type": "m.annotation", "event_id": "$a", "key": "+" },
    });
    let sticker = json!({ "body": "a cat", "url": "mxc://hs.test/cat", "info": {} });
    let poll = json!({
        "org.matrix.msc1767.text": "tea?",
        "org.matrix.msc3381.poll.start": {
            "question": { "org.matrix.msc1767.text": "tea?" },
            "kind": "org.matrix.msc3381.poll.disclosed",
            "max_selections": 1,
            "answers": [{ "id": "y", "org.matrix.msc1767.text": "yes" }],
        },
    });
    let mut deleted = event("$g", hana, "m.room.message", &json!({}));
    deleted["unsigned"] = json!({ "redacted_because":
        event("$gone", hana, "m.room.redaction", &json!({ "redacts": "$g" })) });
    let mut topic = event("$h", hana, "m.room.topic", &json!({ "topic": "tea" }));
    topic["state_key"] = json!("");
    let events = [
        event("$a", hana, "m.room.message", &message("first")),
        event("$own", OWN, "m.room.message", &message("mine")),
        event("$b", hana, "m.room.message", &message("second")),
        event("$c", hana, "m.room.message", &edit),
        event("$d", hana, "m.room.message", &mention),
        event("$e", hana, "m.reaction", &reaction),
        reply("$t1", "$b"),
        event("$f", hana, "m.sticker", &sticker),
        deleted,
        topic,
        event("$i", hana, "org.matrix.msc3381.poll.start", &poll),
        reply("$t2", "$b"),
        event("$j", hana, "m.room.message", &message("last")),
    ];
    for threaded in [false, true] {
        for read in &events {
            let id = read["event_id"].as_str().expect("an ID");
            // The SDK looks for no receipt on a reply with threads apart.
            if threaded && id.starts_with("$t") {
                continue;
            }
            let id = <&EventId>::try_from(id).expect("an event ID");
            let server = MatrixMockServer::new().await;
            let (theirs, ours) = (
                account(&server, threaded, None).await,
                account(&server, threaded, None).await,
            );
            for room in [&theirs, &ours] {
                sync(&server, room, &events).await;
            }
            assert_eq!(unread(&theirs), unread(&ours));
            returned(&server, &theirs, id, ReceiptThread::Unthreaded).await;
            keep(&ours, threaded, &ReceiptThread::Unthreaded, id, None)
                .await
                .expect("kept");
            let named = latest(&ours);
            until("both count alike", async || {
                unread(&theirs) == unread(&ours) && latest(&theirs) == named
            })
            .await;
            end().await;
        }
    }
}

/// With threads apart, a reply that is kept as read reads the messages
/// before it that stand outside threads.
#[tokio::test(flavor = "multi_thread")]
async fn a_reply_stands_for_the_message_before_it() {
    let server = MatrixMockServer::new().await;
    let room = account(&server, true, None).await;
    let events = [text("$1"), text("$2"), reply("$3", "$1"), text("$4")];
    sync(&server, &room, &events).await;
    let whole = ReceiptThread::Unthreaded;
    keep(&room, true, &whole, event_id!("$3"), None)
        .await
        .expect("kept");
    assert_eq!(unread(&room)[0], 1);
    assert_eq!(latest(&room).as_deref(), Some(event_id!("$2")));
    end().await;
}

/// The inbox asks at a start how far the account has read (D434).
#[tokio::test(flavor = "multi_thread")]
async fn the_inbox_goes_by_it_after_a_start() {
    let server = MatrixMockServer::new().await;
    let room = account(&server, true, None).await;
    sync(&server, &room, &[text("$a:hs.test"), text("$b:hs.test")]).await;
    let read = event_id!("$b:hs.test");
    keep(&room, true, &ReceiptThread::Main, read, None)
        .await
        .expect("it is kept");
    let held = Receipts::load(&room, None).await;
    assert_eq!((held.whole, held.main), (vec![], vec![read.to_owned()]));
    end().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_thread_is_read_by_itself() {
    let server = MatrixMockServer::new().await;
    let room = account(&server, true, None).await;
    let root = event_id!("$1");
    let on = ReceiptThread::Thread(root.to_owned());
    let events = [text("$1"), reply("$2", "$1"), reply("$3", "$1"), text("$4")];
    sync(&server, &room, &events).await;
    assert!(thread_counts(&room, root, None).await.is_none());
    let before = unread(&room);
    assert!(
        keep(&room, true, &on, event_id!("$2"), None)
            .await
            .expect("kept")
    );
    let messages = async || thread_counts(&room, root, None).await.map(|c| c.messages);
    assert_eq!(messages().await, Some(1));
    assert!(
        keep(&room, true, &on, event_id!("$3"), None)
            .await
            .expect("kept")
    );
    assert_eq!(messages().await, Some(0));
    assert_eq!(unread(&room), before, "the room stays as it was");
    sync(&server, &room, &[reply("$5", "$1")]).await;
    until("the new reply counts", async || messages().await == Some(1)).await;
    // The SDK's own counts hold where it knows of a later receipt.
    assert!(
        thread_counts(&room, root, Some(event_id!("$5")))
            .await
            .is_none()
    );
    end().await;
}

/// A sync that is taken in while the room is read writes the counts it
/// began with. What was read stays read.
#[tokio::test(flavor = "multi_thread")]
async fn a_sync_at_the_same_time_does_not_undo_it() {
    let server = MatrixMockServer::new().await;
    let room = account(&server, false, None).await;
    let on = ReceiptThread::Unthreaded;
    sync(&server, &room, &[text("$0")]).await;
    for round in 0..40 {
        let read = format!("${}", 2 * round);
        let read = <&EventId>::try_from(read.as_str()).expect("an event ID");
        let [next, last] = [1, 2].map(|more| [text(&format!("${}", 2 * round + more))]);
        let ((), kept) = tokio::join!(
            sync(&server, &room, &next),
            keep(&room, false, &on, read, None)
        );
        kept.expect("kept");
        held(&room, &on).await;
        assert_eq!(latest(&room).as_deref(), Some(read), "round {round}");
        assert_eq!(unread(&room)[0], 1, "round {round}");
        sync(&server, &room, &last).await;
    }
    end().await;
}

/// A receipt that another client sent for a later message, and that comes
/// while the room is read, is not written over by the earlier one.
#[tokio::test(flavor = "multi_thread")]
async fn a_later_receipt_at_the_same_time_stays() {
    let server = MatrixMockServer::new().await;
    let room = account(&server, false, None).await;
    let on = ReceiptThread::Unthreaded;
    sync(&server, &room, &[text("$0")]).await;
    for round in 0..40 {
        let ids = [0, 1, 2].map(|more| format!("${}", 2 * round + more));
        let [read, next, last] = [0, 1, 2].map(|at: usize| {
            let id = ids.get(at).expect("one of three").as_str();
            <&EventId>::try_from(id).expect("an event ID")
        });
        let events = [text(next.as_str()), text(last.as_str())];
        let told = async {
            sync(&server, &room, &events).await;
            returned(&server, &room, last, ReceiptThread::Unthreaded).await;
        };
        let ((), kept) = tokio::join!(told, keep(&room, false, &on, read, None));
        kept.expect("kept");
        held(&room, &on).await;
        until("the later receipt counts", async || unread(&room)[0] == 0).await;
        assert_eq!(latest(&room).as_deref(), Some(last), "round {round}");
    }
    end().await;
}

/// A panel and "mark read" keep receipts at the same time: the later one
/// stays, whichever comes first.
#[tokio::test(flavor = "multi_thread")]
async fn of_two_kept_at_once_the_later_stays() {
    let server = MatrixMockServer::new().await;
    let room = account(&server, false, None).await;
    let on = ReceiptThread::Unthreaded;
    let (news, _told) = KeptNews::new();
    for round in 0..40 {
        let ids = [0, 1].map(|more| format!("${}", 2 * round + more));
        sync(&server, &room, &[text(&ids[0]), text(&ids[1])]).await;
        let [first, last] = ids
            .each_ref()
            .map(|id| <&EventId>::try_from(id.as_str()).expect("an event ID"));
        let told = Some(&news);
        let (one, other) = tokio::join!(
            keep(&room, false, &on, last, told),
            keep(&room, false, &on, first, told)
        );
        one.and(other).expect("kept");
        let stays = kept(&room, &on).await.expect("the store answers");
        assert_eq!(stays.as_deref(), Some(last), "round {round}");
        assert_eq!(unread(&room)[0], 0, "round {round}");
    }
    end().await;
}

/// Where the event read is not held, all that is held counts at once, and the
/// record waits for the event. Counts from before the room's events were cut
/// down do not stay until the next sync.
#[tokio::test(flavor = "multi_thread")]
async fn an_event_that_is_not_held_is_before_all_that_are() {
    let server = MatrixMockServer::new().await;
    let room = account(&server, false, None).await;
    sync(&server, &room, &[text("$1"), text("$2")]).await;
    let events = held(&room, &ReceiptThread::Unthreaded).await;
    let events = events.expect("the events held");
    let mut before = room.read_receipts();
    before.num_unread = 9;
    let gone = event_id!("$gone");
    let after = counted(&events, false, room.own_user_id(), gone, before);
    assert_eq!(after.num_unread, 2);
    assert!(after.pending.iter().any(|waits| waits == gone));
    assert_eq!(
        counted(&events, false, room.own_user_id(), gone, after.clone()),
        after
    );
    end().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn it_is_still_read_after_a_restart() {
    let mut raw = [0u8; 8];
    getrandom::fill(&mut raw).expect("randomness");
    let name = format!("kyubi-own-reads-{:016x}", u64::from_le_bytes(raw));
    let dir = std::env::temp_dir().join(name);
    let server = MatrixMockServer::new().await;
    let root = event_id!("$1");
    let thread = ReceiptThread::Thread(root.to_owned());
    {
        let room = account(&server, true, Some(&dir)).await;
        let events = [text("$1"), reply("$2", "$1"), text("$3")];
        sync(&server, &room, &events).await;
        keep(&room, true, &ReceiptThread::Main, event_id!("$3"), None)
            .await
            .expect("kept");
        keep(&room, true, &thread, event_id!("$2"), None)
            .await
            .expect("kept");
        room.client().pause().await.expect("the stores close");
    }
    let room = account(&server, true, Some(&dir)).await;
    assert_eq!(unread(&room), [0; 3]);
    let main = kept(&room, &ReceiptThread::Main)
        .await
        .expect("the store answers");
    assert_eq!(main.as_deref(), Some(event_id!("$3")));
    let messages = async || thread_counts(&room, root, None).await.map(|c| c.messages);
    assert_eq!(messages().await, Some(0));
    sync(&server, &room, &[reply("$4", "$1"), text("$5")]).await;
    assert_eq!(unread(&room)[0], 1);
    until("the new reply counts", async || messages().await == Some(1)).await;
    room.client().pause().await.expect("the stores close");
    let _removed = std::fs::remove_dir_all(&dir);
    end().await;
}

/// matrix-sdk counts a room's encrypted name as a message, and the default
/// push rules let it notify: both go by its type, `m.room.encrypted`. The room
/// list and the room's thread list take it out of the counts, and no rule
/// matches it (D1096, B1281).
#[tokio::test(flavor = "multi_thread")]
async fn encrypted_state_is_no_unread_message_and_does_not_notify() {
    let server = MatrixMockServer::new().await;
    let room = account(&server, false, None).await;
    let hana = "@hana:hs.test";
    let state = |id: &str, sender: &str, kind: &str, key: &str, content: &Value| {
        let mut state = event(id, sender, kind, content);
        state["state_key"] = key.into();
        state
    };
    let on = json!({
        "algorithm": "m.megolm.v1.aes-sha2",
        "io.element.msc4362.encrypt_state_events": true,
    });
    let sealed = json!({
        "algorithm": "m.megolm.v1.aes-sha2",
        "ciphertext": "AwgA",
        "session_id": "a session",
    });
    let name =
        |id: &str, sender: &str| state(id, sender, "m.room.encrypted", "m.room.name:", &sealed);
    let events = [
        state(
            "$joined",
            OWN,
            "m.room.member",
            OWN,
            &json!({ "membership": "join" }),
        ),
        state("$on", hana, "m.room.encryption", "", &on),
        name("$name1", hana),
        text("$1"),
        name("$name2", hana),
        text("$2"),
        name("$name3", hana),
    ];
    sync(&server, &room, &events).await;
    let shown = async || {
        let shown = room_counts(&room).await;
        [shown.messages, shown.notifications, shown.mentions]
    };
    assert_eq!(unread(&room)[0], 5, "matrix-sdk counts the names");
    assert_eq!(unread(&room)[1], 5, "and lets them notify");
    assert_eq!(shown().await, [2, 2, 0]);

    let main = ReceiptThread::Main;
    let kept = keep(&room, false, &main, event_id!("$1"), None).await;
    assert!(kept.expect("kept"));
    assert_eq!(unread(&room)[0], 3);
    assert_eq!(shown().await, [1, 1, 0]);
    let kept = keep(&room, false, &main, event_id!("$2"), None).await;
    assert!(kept.expect("kept"));
    assert_eq!(unread(&room)[0], 1);
    assert_eq!(shown().await, [0; 3]);
    // What the account sent itself is read, and counts nowhere.
    sync(&server, &room, &[name("$own", OWN), text("$3")]).await;
    assert_eq!(shown().await[0], 1);

    let matched = async |event: &Value| {
        let raw = Raw::from_json_string(event.to_string()).expect("a raw event");
        let matches = levels::matches(&room, &raw).await?;
        Some(matches.weighed(RoomMentions::Mention).0.matched())
    };
    assert_eq!(matched(&name("$name4", hana)).await, Some(Matched::Nothing));
    let mut message = name("$message", hana);
    message
        .as_object_mut()
        .expect("an event")
        .remove("state_key");
    assert_eq!(matched(&message).await, Some(Matched::Ordinary));
    end().await;
}
