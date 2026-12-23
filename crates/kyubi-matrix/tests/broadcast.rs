// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests of an account's share of a broadcast
//! (`kyubi_matrix::account::broadcast`, D132, D231) against matrix-sdk's
//! `MatrixMockServer`: every send ends in one outcome, a failed one is out
//! of the room's queue so that sending it again brings the room one message,
//! and what the picker is told of the rooms. Every identifier is synthetic.

use std::time::Duration;

use kyubi_core::attachment::{Unstrippable, Upload, UploadDest, attachment_permit};
use kyubi_core::egress::NetworkPolicy;
use kyubi_matrix::account::actor::{Halt, Halts};
use kyubi_matrix::account::attachments::{RoomAttachments, settings};
use kyubi_matrix::account::broadcast::{
    BroadcastError, BroadcastOutcome, Queued, SEND_WAIT, queue, queue_file, rooms,
};
use kyubi_matrix::account::room_settings::LookupFor;
use kyubi_matrix::account::rows::{Keys, RoomKey};
use kyubi_matrix::account::send_as::{SendAs, SendChecks};
use kyubi_matrix::storage::AcctId;
use kyubi_media::Prepared;
use matrix_sdk::ruma::events::AnyMessageLikeEventContent;
use matrix_sdk::ruma::events::room::message::{
    RoomMessageEventContent, RoomMessageEventContentWithoutRelation,
};
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{RoomId, event_id, mxc_uri, room_id};
use matrix_sdk::send_queue::RoomSendQueueUpdate;
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk::{Client, Room};
use matrix_sdk_test::JoinedRoomBuilder;
use serde_json::{Value, json};
use tokio::sync::broadcast::error::RecvError;

/// An account in one unencrypted room.
struct Account {
    server: MatrixMockServer,
    client: Client,
    keys: Keys,
    room: Room,
    acct: AcctId,
    checks: SendChecks,
    /// Given when the account is told to stop.
    stop: Halts,
}

fn here() -> &'static RoomId {
    room_id!("!den:hs.test")
}

async fn account() -> Account {
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    server.mock_room_state_encryption().plain().mount().await;
    let room = server.sync_joined_room(&client, here()).await;
    let acct = AcctId::new_random();
    Account {
        server,
        client,
        keys: Keys::default(),
        room,
        acct,
        checks: SendChecks::new(acct, None),
        stop: Halts::default(),
    }
}

impl Account {
    /// Sends `text` as a broadcast does, waiting `wait` at most.
    async fn send(&mut self, text: &str, again: bool, wait: Duration) -> BroadcastOutcome {
        let queued = self.queued(text, again).await?;
        queued.outcome(wait, &self.stop).await
    }

    /// Queues `text` as a broadcast does.
    async fn queued(&mut self, text: &str, again: bool) -> Result<Queued, BroadcastError> {
        let key = self.keys.room(here());
        let permit = self
            .checks
            .check(
                &self.client,
                &self.keys,
                SendAs::new(self.acct),
                key,
                LookupFor::Room,
                None,
            )
            .await
            .expect("a permit");
        let message = RoomMessageEventContentWithoutRelation::text_plain(text);
        queue(permit, &self.room, message, again).await
    }

    /// Sends a small text file as a broadcast does.
    async fn send_file(&mut self, again: bool, wait: Duration) -> BroadcastOutcome {
        let key = self.keys.room(here());
        let step = settings(RoomAttachments::DEFAULTS, None, NetworkPolicy::Direct);
        let item = Prepared::new(b"A note.\n".to_vec(), &step).expect("it needs no step");
        let wanted = Upload {
            acct: kyubi_core::key_pool::AcctId::new(self.acct.as_u128()),
            dest: UploadDest::Room(key.0),
            item: item.item(),
            sniffed: item.sniffed(),
            caption: None,
            keep_name: false,
            original: "",
        };
        let file = attachment_permit(&wanted, item.inventory(), &[], Unstrippable::Refuse)
            .expect("nothing was found");
        let send = self
            .checks
            .check(
                &self.client,
                &self.keys,
                SendAs::new(self.acct),
                key,
                LookupFor::Room,
                None,
            )
            .await
            .expect("a permit");
        queue_file(send, &self.room, file, &item, again)
            .await?
            .outcome(wait, &self.stop)
            .await
    }

    /// Queues an ordinary message, as the room's composer does.
    async fn ordinary(&self, text: &str) {
        let content = RoomMessageEventContent::text_plain(text);
        let _handle = self
            .room
            .send_queue()
            .send(AnyMessageLikeEventContent::RoomMessage(content))
            .await
            .expect("queued");
    }

    /// The bodies the server was asked to send, in order.
    async fn asked(&self) -> Vec<String> {
        self.server
            .server()
            .received_requests()
            .await
            .expect("recorded")
            .iter()
            .filter(|r| r.url.path().contains("/send/m.room.message/"))
            .map(|r| {
                let content: Value = serde_json::from_slice(&r.body).expect("a content");
                content["body"].as_str().expect("a body").to_owned()
            })
            .collect()
    }

    /// How many messages wait in the room's queue.
    async fn waiting(&self) -> usize {
        let (waiting, _updates) = self.room.send_queue().subscribe().await.expect("the queue");
        waiting.len()
    }
}

/// A message goes out to a room whose timeline is not open, and the outcome
/// comes only once the server has it.
#[tokio::test(flavor = "multi_thread")]
async fn a_send_ends_when_the_server_has_it() {
    let mut a = account().await;
    a.server
        .mock_room_send()
        .ok(event_id!("$sent:hs.test"))
        .mount()
        .await;
    a.send("hello", false, SEND_WAIT).await.expect("sent");
    assert_eq!(a.asked().await, ["hello"]);
    assert_eq!(a.waiting().await, 0);
}

/// A homeserver that keeps answering "too many requests" fails the send
/// after the SDK's own retries. Nothing of it stays queued and the queue
/// runs on, so an ordinary message after it goes out, and sending it again
/// brings the room one message.
#[tokio::test(flavor = "multi_thread")]
async fn a_rate_limited_send_fails_and_leaves_nothing_behind() {
    let mut a = account().await;
    let limited = a
        .server
        .mock_room_send()
        .respond_with_code_and_json(
            429,
            json!({ "errcode": "M_LIMIT_EXCEEDED", "error": "slow", "retry_after_ms": 10 }),
        )
        .mount_as_scoped()
        .await;
    let failed = a.send("hello", false, SEND_WAIT).await;
    assert!(matches!(failed, Err(BroadcastError::NotSent)), "{failed:?}");
    assert_eq!(a.waiting().await, 0);
    assert!(a.room.send_queue().is_enabled());
    drop(limited);
    let before = a.asked().await.len();
    a.server
        .mock_room_send()
        .ok(event_id!("$sent:hs.test"))
        .mount()
        .await;
    a.send("hello", true, SEND_WAIT).await.expect("sent");
    assert_eq!(a.asked().await.len(), before + 1);
}

/// A message the server will never take fails at once and does not hold up
/// the room's queue afterwards.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_the_server_refuses_does_not_hold_up_the_room() {
    let mut a = account().await;
    let refusing = a
        .server
        .mock_room_send()
        .error_too_large()
        .mount_as_scoped()
        .await;
    let failed = a.send("hello", false, SEND_WAIT).await;
    assert!(matches!(failed, Err(BroadcastError::NotSent)), "{failed:?}");
    drop(refusing);
    a.server
        .mock_room_send()
        .ok(event_id!("$sent:hs.test"))
        .mount()
        .await;
    a.send("later", false, SEND_WAIT).await.expect("sent");
    assert_eq!(a.waiting().await, 0);
}

/// A file's upload that the server refuses, for good or for now, fails the
/// send and leaves neither the upload nor the message behind. Sent again, it
/// brings the room one message.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_whose_upload_fails_leaves_nothing_behind() {
    let mut a = account().await;
    a.server
        .mock_authenticated_media_config()
        .ok_default()
        .mount()
        .await;
    a.server
        .mock_room_send()
        .ok(event_id!("$sent:hs.test"))
        .mount()
        .await;
    for (code, name) in [(413, "M_TOO_LARGE"), (429, "M_LIMIT_EXCEEDED")] {
        let refusing = a
            .server
            .mock_upload()
            .respond_with_code_and_json(
                code,
                json!({ "errcode": name, "error": "no", "retry_after_ms": 10 }),
            )
            .mount_as_scoped()
            .await;
        let failed = a.send_file(false, SEND_WAIT).await;
        assert!(matches!(failed, Err(BroadcastError::NotSent)), "{failed:?}");
        assert_eq!(a.waiting().await, 0);
        assert!(a.room.send_queue().is_enabled());
        assert_eq!(a.asked().await, Vec::<String>::new());
        drop(refusing);
    }
    a.server
        .mock_upload()
        .ok(mxc_uri!("mxc://hs.test/note"))
        .mount()
        .await;
    a.send_file(true, SEND_WAIT).await.expect("sent");
    assert_eq!(a.asked().await, ["file.txt"]);
    a.send("later", false, SEND_WAIT).await.expect("sent");
    assert_eq!(a.waiting().await, 0);
}

/// A file the server has, whose message it then refuses, and one whose
/// upload has no answer when the wait ends, are both reported as not sent,
/// and nothing of either goes out later.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_half_sent_is_taken_back() {
    let mut a = account().await;
    a.server
        .mock_authenticated_media_config()
        .ok_default()
        .mount()
        .await;
    let taken = a
        .server
        .mock_upload()
        .ok(mxc_uri!("mxc://hs.test/a"))
        .mount_as_scoped()
        .await;
    let refusing = a
        .server
        .mock_room_send()
        .error_too_large()
        .mount_as_scoped()
        .await;
    let failed = a.send_file(false, SEND_WAIT).await;
    assert!(matches!(failed, Err(BroadcastError::NotSent)), "{failed:?}");
    assert_eq!(a.asked().await, ["file.txt"]);
    assert_eq!(a.waiting().await, 0);
    drop((taken, refusing));

    a.server
        .mock_room_send()
        .ok(event_id!("$sent:hs.test"))
        .mount()
        .await;
    let slow = a
        .server
        .mock_upload()
        .with_delay(Duration::from_secs(60))
        .ok(mxc_uri!("mxc://hs.test/b"))
        .mount_as_scoped()
        .await;
    let ended = a.send_file(false, Duration::from_secs(2)).await;
    assert!(matches!(ended, Err(BroadcastError::NoAnswer)), "{ended:?}");
    assert_eq!(a.waiting().await, 0);
    drop(slow);
    // The queue goes on at once, and holds nothing of the two files.
    a.send("later", false, Duration::from_secs(20))
        .await
        .expect("sent");
    assert_eq!(a.asked().await, ["file.txt", "later"]);
}

/// A room whose queue an earlier failure stopped takes nothing until the
/// user asks again, which starts the queue: what waited goes first.
#[tokio::test(flavor = "multi_thread")]
async fn a_stopped_queue_waits_for_the_user_to_ask_again() {
    let mut a = account().await;
    a.server
        .mock_room_send()
        .ok(event_id!("$sent:hs.test"))
        .mount()
        .await;
    a.room.send_queue().set_enabled(false);
    a.ordinary("earlier").await;
    let refused = a.send("hello", false, SEND_WAIT).await;
    assert!(
        matches!(refused, Err(BroadcastError::Stopped)),
        "{refused:?}"
    );
    assert_eq!(a.waiting().await, 1, "only the earlier message waits");
    assert_eq!(a.asked().await, Vec::<String>::new());
    a.send("hello", true, SEND_WAIT).await.expect("sent");
    assert_eq!(a.asked().await, ["earlier", "hello"]);
}

/// A message that failed for good earlier holds up everything behind it, so
/// a broadcast is refused there and queues nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_room_held_up_by_an_earlier_message_is_refused() {
    let mut a = account().await;
    a.server.mock_room_send().error_too_large().mount().await;
    let mut updates = a.room.send_queue().subscribe().await.expect("the queue").1;
    a.ordinary("too large").await;
    while !matches!(
        updates.recv().await.expect("an update"),
        RoomSendQueueUpdate::SendError { .. }
    ) {}
    for again in [false, true] {
        let refused = a.send("hello", again, SEND_WAIT).await;
        assert!(
            matches!(refused, Err(BroadcastError::HeldUp)),
            "{refused:?}"
        );
    }
    assert_eq!(a.waiting().await, 1, "only the earlier message waits");
}

/// A message still behind another one when that one fails is taken back: it
/// would go out at some later time, after the run reported it failed.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_behind_one_that_fails_is_taken_back() {
    let mut a = account().await;
    a.server.mock_room_send().error_too_large().mount().await;
    a.room.send_queue().set_enabled(false);
    a.ordinary("too large").await;
    let failed = a.send("hello", true, SEND_WAIT).await;
    assert!(matches!(failed, Err(BroadcastError::HeldUp)), "{failed:?}");
    assert_eq!(a.asked().await, ["too large"]);
    assert_eq!(a.waiting().await, 1, "only the earlier message waits");
}

/// A send nothing is heard of ends when the wait does: here before the
/// server can have answered.
#[tokio::test(flavor = "multi_thread")]
async fn a_send_without_an_answer_ends() {
    let mut a = account().await;
    a.server
        .mock_room_send()
        .with_delay(Duration::from_secs(60))
        .ok(event_id!("$late:hs.test"))
        .mount()
        .await;
    let ended = a.send("hello", false, Duration::ZERO).await;
    assert!(matches!(ended, Err(BroadcastError::NoAnswer)), "{ended:?}");
}

/// An account told to stop, by its own handle or with others, leaves the
/// message in its room's queue for the next start, and says that it may
/// still go (D232). That the queue is switched off then is no failure.
#[tokio::test(flavor = "multi_thread")]
async fn a_stopping_account_leaves_the_message_in_its_queue() {
    for shared in [false, true] {
        stopped_with_a_message(shared).await;
    }
}

async fn stopped_with_a_message(shared: bool) {
    let mut a = account().await;
    let stop = Halt::default();
    if shared {
        a.stop.shared = Some(stop.clone());
    } else {
        a.stop.own = stop.clone();
    }
    a.server
        .mock_room_send()
        .with_delay(Duration::from_secs(60))
        .ok(event_id!("$late:hs.test"))
        .mount()
        .await;
    let room = a.room.clone();
    let stopping = async {
        tokio::time::sleep(Duration::from_millis(300)).await;
        stop.give();
        room.send_queue().set_enabled(false);
    };
    let (ended, ()) = tokio::join!(a.send("hello", false, SEND_WAIT), stopping);
    assert!(
        matches!(ended, Err(BroadcastError::StillQueued)),
        "{ended:?}"
    );
    assert_eq!(a.waiting().await, 1, "the next start sends it");
    assert!(!room.send_queue().is_enabled(), "nothing starts the queue");
}

/// The reports that are left after some were missed are read before the
/// queue is looked at: here they hold the message's own failure, which a
/// look at the stopped queue would take for another's.
#[tokio::test(flavor = "multi_thread")]
async fn a_failure_after_missed_reports_is_the_messages_own() {
    let mut a = account().await;
    a.server
        .mock_room_send()
        .with_delay(Duration::from_millis(500))
        .respond_with_code_and_json(
            429,
            json!({ "errcode": "M_LIMIT_EXCEEDED", "error": "slow", "retry_after_ms": 10 }),
        )
        .mount()
        .await;
    let (_waiting, mut updates) = a.room.send_queue().subscribe().await.expect("the queue");
    let queued = a.queued("hello", false).await.expect("queued");
    for n in 0..40 {
        a.ordinary(&format!("later {n}")).await;
    }
    loop {
        match updates.recv().await {
            Ok(RoomSendQueueUpdate::SendError { .. }) => break,
            Ok(_) | Err(RecvError::Lagged(_)) => {}
            Err(RecvError::Closed) => panic!("the queue is gone"),
        }
    }
    assert!(!a.room.send_queue().is_enabled());
    let failed = queued.outcome(SEND_WAIT, &a.stop).await;
    assert!(matches!(failed, Err(BroadcastError::NotSent)), "{failed:?}");
    assert!(a.room.send_queue().is_enabled(), "the others go on");
    assert_eq!(a.waiting().await, 40);
}

/// Outcomes stay right when so many reports come at once that the queue's
/// channel of 32 drops some.
#[tokio::test(flavor = "multi_thread")]
async fn missed_reports_do_not_lose_the_outcome() {
    let mut a = account().await;
    a.server
        .mock_room_send()
        .ok(event_id!("$sent:hs.test"))
        .mount()
        .await;
    a.room.send_queue().set_enabled(false);
    for n in 0..40 {
        a.ordinary(&format!("earlier {n}")).await;
    }
    a.send("hello", true, SEND_WAIT).await.expect("sent");
    let asked = a.asked().await;
    assert_eq!(asked.len(), 41);
    assert_eq!(asked.last().map(String::as_str), Some("hello"));
}

fn state(kind: &str, content: &Value) -> Value {
    json!({
        "type": kind,
        "event_id": format!("${}:hs.test", kind.replace('.', "-")),
        "sender": "@owner:hs.test",
        "origin_server_ts": 1,
        "state_key": "",
        "content": content,
    })
}

/// What the picker is told of each joined room comes from the store: whether
/// it is a space, has been replaced or is encrypted, and which of the two
/// message types and `@room` the account may send there. A room whose
/// encryption is not known gets the lower of the two levels.
#[tokio::test(flavor = "multi_thread")]
async fn the_picker_is_told_what_the_store_knows() {
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    let create = |kind: Option<&str>| {
        let mut content = json!({ "room_version": "10" });
        if let Some(kind) = kind {
            content["type"] = json!(kind);
        }
        state("m.room.create", &content)
    };
    let levels = |message: i64, sealed: i64, everyone: i64| {
        state(
            "m.room.power_levels",
            &json!({
                "events": { "m.room.message": message, "m.room.encrypted": sealed },
                "users_default": 10,
                "notifications": { "room": everyone },
            }),
        )
    };
    let sealed = state(
        "m.room.encryption",
        &json!({ "algorithm": "m.megolm.v1.aes-sha2" }),
    );
    let gone = state(
        "m.room.tombstone",
        &json!({ "body": "moved", "replacement_room": "!next:hs.test" }),
    );
    let cases = [
        ("!plain:hs.test", vec![create(None), levels(0, 50, 50)]),
        (
            "!sealed:hs.test",
            vec![create(None), levels(50, 0, 0), sealed],
        ),
        (
            "!space:hs.test",
            vec![create(Some("m.space")), levels(0, 0, 50)],
        ),
        ("!gone:hs.test", vec![create(None), levels(0, 0, 50), gone]),
    ];
    for (id, events) in cases {
        let id = <&RoomId>::try_from(id).expect("a room ID");
        let mut builder = JoinedRoomBuilder::new(id);
        for event in events {
            builder =
                builder.add_state_event(serde_json::from_value::<Raw<_>>(event).expect("raw"));
        }
        server.sync_room(&client, builder).await;
    }
    let keys = Keys::default();
    let found = rooms(&client, &keys).await;
    let of = |id: &RoomId| {
        let key: RoomKey = keys.room(id);
        found.iter().find(|r| r.room == key).expect("listed")
    };
    assert_eq!(found.len(), 4);

    let sealed = of(room_id!("!sealed:hs.test"));
    assert!(sealed.encrypted && sealed.may_send_encrypted);
    assert!(!sealed.may_send_message && sealed.may_notify);
    // `m.room.encrypted` needs more than the account has, and the store has
    // not said whether the room is encrypted.
    let plain = of(room_id!("!plain:hs.test"));
    assert!(!plain.encrypted && !plain.may_notify);
    assert!(!plain.may_send_message && !plain.may_send_encrypted);
    assert!(of(room_id!("!space:hs.test")).space);
    let gone = of(room_id!("!gone:hs.test"));
    assert!(gone.upgraded && !gone.space && gone.may_send_message);
}
