// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests of the actor's pins path (`kyubi_matrix::account::pins`)
//! against matrix-sdk's `MatrixMockServer`: a row of the live timeline is
//! pinned and unpinned through `m.room.pinned_events` over the list read
//! from the homeserver, a pin that changes nothing sends nothing, a failed
//! read sends no list, a row the timeline does not hold is refused without
//! a request, and the pinned-events list arrives as kyubi-owned rows. The
//! list a pin sends is checked apart from the core's specification (D77)
//! against a rule written here and against matrix-sdk's own
//! `Room::pin_event`. Every identifier is synthetic.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use kyubi_matrix::account::actor::AccountEvent;
use kyubi_matrix::account::pins::{
    PinChange, PinCommand, PinError, PinEvent, Pins, locate_reply, pin_reply,
};
use kyubi_matrix::account::rows::{self, Keys, RoomKey, RowContent, RowKey, TimelineRow};
use matrix_sdk::Room;
use matrix_sdk::ruma::events::{AnySyncStateEvent, AnySyncTimelineEvent};
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{OwnedEventId, owned_event_id, room_id};
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk::test_utils::wiremock::matchers::{method, path_regex};
use matrix_sdk::test_utils::wiremock::{Mock, MockGuard, Request, ResponseTemplate};
use matrix_sdk_test::JoinedRoomBuilder;
use matrix_sdk_ui::timeline::{Timeline, TimelineBuilder};
use serde_json::json;
use tokio::sync::mpsc;

const EVENT: &str = "$hello:hs.test";

fn message() -> Raw<AnySyncTimelineEvent> {
    message_of(EVENT, "hello", 0)
}

/// A text message with event ID `id` and body `body`, `n` milliseconds
/// after the first.
fn message_of(id: &str, body: &str, n: u64) -> Raw<AnySyncTimelineEvent> {
    serde_json::from_value(json!({
        "type": "m.room.message",
        "event_id": id,
        "sender": "@other:hs.test",
        "origin_server_ts": 1_700_000_000_000_u64 + n,
        "content": { "msgtype": "m.text", "body": body },
    }))
    .expect("raw event")
}

fn pinned(ids: &[&str]) -> Raw<AnySyncStateEvent> {
    serde_json::from_value(json!({
        "type": "m.room.pinned_events",
        "event_id": "$pins:hs.test",
        "sender": "@other:hs.test",
        "state_key": "",
        "origin_server_ts": 1_699_999_999_000_u64,
        "content": { "pinned": ids },
    }))
    .expect("raw state")
}

struct Account {
    server: MatrixMockServer,
    pins: Pins,
    events: mpsc::UnboundedReceiver<AccountEvent>,
    keys: Keys,
    room: RoomKey,
    sdk_room: Room,
    timeline: Arc<Timeline>,
}

/// An account with one joined room holding one message and the given
/// pinned list, and the room's live timeline at generation 0.
async fn account(pinned_ids: &[&str]) -> Account {
    account_with(Some(pinned_ids)).await
}

/// As [`account`], with the pinned list in the sync response only when
/// `pinned_ids` is given: without it the room's info holds none, as for a
/// room the account's sliding sync has not subscribed to.
async fn account_with(pinned_ids: Option<&[&str]>) -> Account {
    account_of(pinned_ids, &[message()]).await
}

/// As [`account_with`], with `messages` in the room's timeline.
async fn account_of(
    pinned_ids: Option<&[&str]>,
    messages: &[Raw<AnySyncTimelineEvent>],
) -> Account {
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    let room_id = room_id!("!room:hs.test");
    let mut joined = JoinedRoomBuilder::new(room_id);
    if let Some(ids) = pinned_ids {
        joined = joined.add_state_event(pinned(ids));
    }
    for message in messages {
        joined = joined.add_timeline_event(message.clone());
    }
    let sdk_room: Room = server.sync_room(&client, joined).await;
    // The room isn't encrypted, as a real homeserver says when it is asked.
    server.mock_room_state_encryption().plain().mount().await;
    let timeline = Arc::new(
        TimelineBuilder::new(&sdk_room)
            .build()
            .await
            .expect("a timeline"),
    );
    let keys = Keys::default();
    let room = keys.room(room_id);
    let (tx, events) = mpsc::unbounded_channel();
    let pins = Pins::new(client, keys.clone(), tx);
    Account {
        server,
        pins,
        events,
        keys,
        room,
        sdk_room,
        timeline,
    }
}

impl Account {
    /// The live timeline's row of the message, once it is in it.
    async fn message_row(&self) -> RowKey {
        self.row_of("hello").await
    }

    /// The live timeline's row of the message whose body is `text`, once
    /// it is in it.
    #[expect(
        clippy::panic,
        reason = "a test helper that fails the test with what it waited for"
    )]
    async fn row_of(&self, text: &str) -> RowKey {
        for _ in 0..200 {
            let found = self
                .timeline
                .items()
                .await
                .iter()
                .map(|i| rows::row(&self.keys, self.room, 0, i, None))
                .find(|r| matches!(&r.content, RowContent::Message { body, .. } if body == text));
            if let Some(row) = found {
                return row.key;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        panic!("timed out waiting for the message row");
    }

    async fn change(&mut self, pin: bool, row: RowKey) -> Result<PinChange, PinError> {
        self.change_all(pin, vec![row]).await
    }

    async fn change_all(&mut self, pin: bool, rows: Vec<RowKey>) -> Result<PinChange, PinError> {
        let (done, answer) = pin_reply();
        let room = self.room;
        let command = if pin {
            PinCommand::Pin {
                room,
                rows,
                confirmed: false,
                done,
            }
        } else {
            PinCommand::Unpin {
                room,
                rows,
                confirmed: false,
                done,
            }
        };
        let timeline = Arc::clone(&self.timeline);
        self.pins
            .command(command, move |r| {
                (r == room).then(|| (Arc::clone(&timeline), 0))
            })
            .await;
        answer.await.expect("answered")
    }

    /// Has the homeserver answer a read of the room's pinned list with
    /// `ids`, or with `404` when there is none.
    async fn serve_list(&self, ids: Option<&[&str]>) {
        let response = match ids {
            Some(ids) => ResponseTemplate::new(200).set_body_json(json!({ "pinned": ids })),
            None => ResponseTemplate::new(404)
                .set_body_json(json!({ "errcode": "M_NOT_FOUND", "error": "no list" })),
        };
        Mock::given(method("GET"))
            .and(path_regex(r"/state/m\.room\.pinned_events"))
            .respond_with(response)
            .mount(self.server.server())
            .await;
    }

    /// Has the homeserver answer a read of the room's pinned list with
    /// `ids` for as long as the guard lives.
    async fn serve_list_while(&self, ids: &[&str]) -> MockGuard {
        Mock::given(method("GET"))
            .and(path_regex(r"/state/m\.room\.pinned_events"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "pinned": ids })))
            .mount_as_scoped(self.server.server())
            .await
    }

    /// The bodies of the `m.room.pinned_events` state events sent.
    async fn sent_lists(&self) -> Vec<serde_json::Value> {
        self.server
            .server()
            .received_requests()
            .await
            .unwrap_or_default()
            .iter()
            .filter(|r| {
                r.method.as_str() == "PUT" && r.url.path().contains("/state/m.room.pinned_events")
            })
            .map(|r| serde_json::from_slice(&r.body).expect("json body"))
            .collect()
    }
}

/// Pinning a live row sends the room's list with the event added.
#[tokio::test(flavor = "multi_thread")]
async fn pinning_a_row_sends_the_list_with_its_event() {
    let mut a = account(&[]).await;
    a.serve_list(Some(&[])).await;
    a.server
        .mock_set_room_pinned_events()
        .ok(owned_event_id!("$set:hs.test"))
        .mount()
        .await;
    let row = a.message_row().await;
    assert!(matches!(a.change(true, row).await, Ok(PinChange::Changed)));
    assert_eq!(a.sent_lists().await, [json!({ "pinned": [EVENT] })]);
}

/// Unpinning a pinned row sends the list without it; unpinning a row that
/// is not pinned changes nothing and sends nothing.
#[tokio::test(flavor = "multi_thread")]
async fn unpinning_sends_the_list_without_the_event() {
    let mut a = account(&[EVENT, "$older:hs.test"]).await;
    a.serve_list(Some(&[EVENT, "$older:hs.test"])).await;
    a.server
        .mock_set_room_pinned_events()
        .ok(owned_event_id!("$set:hs.test"))
        .mount()
        .await;
    let row = a.message_row().await;
    assert!(matches!(a.change(false, row).await, Ok(PinChange::Changed)));
    assert_eq!(
        a.sent_lists().await,
        [json!({ "pinned": ["$older:hs.test"] })]
    );

    let mut b = account(&["$older:hs.test"]).await;
    b.serve_list(Some(&["$older:hs.test"])).await;
    let row = b.message_row().await;
    assert!(matches!(
        b.change(false, row).await,
        Ok(PinChange::Unchanged)
    ));
    assert_eq!(b.sent_lists().await, [] as [serde_json::Value; 0]);
}

/// With no pinned list in the room's info, pinning reads the list from the
/// homeserver, so a pin someone else set survives; a room with no list at
/// all (`404`) gets one with the event alone.
#[tokio::test(flavor = "multi_thread")]
async fn pinning_without_a_synced_list_keeps_the_servers_list() {
    for (answer, want) in [
        (
            Some(&["$foreign:hs.test"][..]),
            json!({ "pinned": ["$foreign:hs.test", EVENT] }),
        ),
        (None, json!({ "pinned": [EVENT] })),
    ] {
        let mut a = account_with(None).await;
        a.serve_list(answer).await;
        a.server
            .mock_set_room_pinned_events()
            .ok(owned_event_id!("$set:hs.test"))
            .mount()
            .await;
        let row = a.message_row().await;
        assert!(matches!(a.change(true, row).await, Ok(PinChange::Changed)));
        assert_eq!(a.sent_lists().await, [want]);
    }
}

/// The list is read from the homeserver before every change, even where
/// the room's info holds one: a list the store kept, older than the
/// homeserver's, is not written back over a pin set elsewhere, and an
/// unpin the homeserver's list makes needless sends nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_change_reads_the_homeservers_list_over_the_stores() {
    let mut a = account(&["$a:hs.test"]).await;
    a.serve_list(Some(&["$a:hs.test", "$b:hs.test"])).await;
    a.server
        .mock_set_room_pinned_events()
        .ok(owned_event_id!("$set:hs.test"))
        .mount()
        .await;
    let row = a.message_row().await;
    assert!(matches!(a.change(true, row).await, Ok(PinChange::Changed)));
    assert_eq!(
        a.sent_lists().await,
        [json!({ "pinned": ["$a:hs.test", "$b:hs.test", EVENT] })]
    );

    // The store says the event is pinned, the homeserver that it no longer
    // is: the unpin changes nothing.
    let mut b = account(&[EVENT]).await;
    b.serve_list(Some(&[])).await;
    let row = b.message_row().await;
    assert!(matches!(
        b.change(false, row).await,
        Ok(PinChange::Unchanged)
    ));
    assert_eq!(b.sent_lists().await, [] as [serde_json::Value; 0]);
}

/// The three events of [`a_pin_sends_what_the_rule_and_the_sdk_send`],
/// each with its message's body.
const THREE: [(&str, &str); 3] = [(EVENT, "hello"), ("$a:hs.test", "a"), ("$b:hs.test", "b")];

/// Every list of up to four entries over [`THREE`]'s events, repeats
/// included: 121 lists.
fn lists_up_to_four() -> Vec<Vec<&'static str>> {
    let mut lists: Vec<Vec<&'static str>> = vec![Vec::new()];
    let mut longest: Vec<Vec<&'static str>> = vec![Vec::new()];
    for _ in 0..4 {
        longest = longest
            .iter()
            .flat_map(|list| {
                THREE.iter().map(move |(id, _)| {
                    let mut list = list.clone();
                    list.push(*id);
                    list
                })
            })
            .collect();
        lists.extend(longest.iter().cloned());
    }
    lists
}

/// A pin sends the list the core's `pin_edit` gives (PN-1, PN-2), checked
/// apart from the core's specification (D77). For every list of up to
/// four entries over three events, repeats included, as the homeserver's,
/// and a pin of each of the three, what the actor sends is compared with
/// two things. First, a rule written with the standard library from
/// features-and-mscs.md's Pinned events and the specification's
/// `m.room.pinned_events` ("An ordered list of event IDs to pin"): a
/// listed event sends nothing, and any other is sent with the list read,
/// every entry where it was and repeats kept, and the event after its last
/// entry. Second, what matrix-sdk 0.20.0's own `Room::pin_event` sends for
/// the same list from the same homeserver (the room's info holds no list,
/// so the SDK reads the homeserver's too).
#[tokio::test(flavor = "multi_thread")]
async fn a_pin_sends_what_the_rule_and_the_sdk_send() {
    // Unconstrained, or a dropped `MockGuard` can spin for ever: it waits
    // for its lock inside this poll, which tokio stops serving once the
    // poll has used its budget up.
    tokio::task::unconstrained(pin_every_list()).await;
}

/// The body of [`a_pin_sends_what_the_rule_and_the_sdk_send`].
#[expect(
    clippy::disallowed_methods,
    reason = "what kyubi sends is held against the SDK's own"
)]
async fn pin_every_list() {
    let messages: Vec<Raw<AnySyncTimelineEvent>> = THREE
        .iter()
        .zip(0u64..)
        .map(|((id, body), n)| message_of(id, body, n))
        .collect();
    let mut a = account_of(None, &messages).await;
    a.server
        .mock_set_room_pinned_events()
        .ok(owned_event_id!("$set:hs.test"))
        .mount()
        .await;
    let mut rows = Vec::new();
    for (_, body) in THREE {
        rows.push(a.row_of(body).await);
    }
    let lists = lists_up_to_four();
    assert_eq!(lists.len(), 121);
    for list in &lists {
        for ((id, _), row) in THREE.iter().zip(&rows) {
            let want: Option<Vec<&str>> = if list.contains(id) {
                None
            } else {
                let mut sent = list.clone();
                sent.push(*id);
                Some(sent)
            };
            let want_sent: Vec<serde_json::Value> =
                want.iter().map(|l| json!({ "pinned": l })).collect();
            let _served = a.serve_list_while(list).await;

            let before = a.sent_lists().await.len();
            let event = OwnedEventId::try_from(*id).expect("an event ID");
            let sdk_changed = a.sdk_room.pin_event(&event).await.expect("the SDK's pin");
            let sdk_sent = a.sent_lists().await.split_off(before);

            let before = before + sdk_sent.len();
            let changed = a.change(true, *row).await.expect("kyubi's pin");
            let sent = a.sent_lists().await.split_off(before);

            assert_eq!(sent, want_sent, "the rule, list {list:?}, pin {id}");
            assert_eq!(
                changed == PinChange::Changed,
                want.is_some(),
                "the answer, list {list:?}, pin {id}"
            );
            assert_eq!(sent, sdk_sent, "the SDK, list {list:?}, pin {id}");
            assert_eq!(sdk_changed, want.is_some(), "the SDK's answer");
        }
    }
}

/// An unpin sends the list the core's `pin_edit` gives (PN-1, PN-3),
/// checked apart from the core's specification (D77), over the same lists
/// as the pin. First, against a rule written with the standard library
/// from D380: a list without the event sends nothing, and any other is
/// sent without every entry of it, the others kept in their order with
/// their repeats. Second, against matrix-sdk's own `Room::unpin_event`,
/// asked again until it changes nothing: it takes out one entry at a time,
/// so its last list is the one kyubi sends at once, and where the list
/// holds the event once the two send the same.
#[tokio::test(flavor = "multi_thread")]
async fn an_unpin_sends_what_the_rule_and_the_sdk_send_in_the_end() {
    // Unconstrained, or a dropped `MockGuard` can spin for ever: it waits
    // for its lock inside this poll, which tokio stops serving once the
    // poll has used its budget up.
    tokio::task::unconstrained(unpin_every_list()).await;
}

/// The body of [`an_unpin_sends_what_the_rule_and_the_sdk_send_in_the_end`].
#[expect(
    clippy::disallowed_methods,
    reason = "what kyubi sends is held against the SDK's own"
)]
async fn unpin_every_list() {
    let messages: Vec<Raw<AnySyncTimelineEvent>> = THREE
        .iter()
        .zip(0u64..)
        .map(|((id, body), n)| message_of(id, body, n))
        .collect();
    let mut a = account_of(None, &messages).await;
    a.server
        .mock_set_room_pinned_events()
        .ok(owned_event_id!("$set:hs.test"))
        .mount()
        .await;
    let mut rows = Vec::new();
    for (_, body) in THREE {
        rows.push(a.row_of(body).await);
    }
    for list in &lists_up_to_four() {
        for ((id, _), row) in THREE.iter().zip(&rows) {
            let left: Vec<&str> = list.iter().copied().filter(|e| e != id).collect();
            let want = (left.len() != list.len()).then_some(&left);
            let want_sent: Vec<serde_json::Value> =
                want.iter().map(|l| json!({ "pinned": l })).collect();

            let event = OwnedEventId::try_from(*id).expect("an event ID");
            let mut sdk_last = Vec::new();
            let mut held = list.clone();
            loop {
                let _served = a.serve_list_while(&held).await;
                let before = a.sent_lists().await.len();
                let changed = a.sdk_room.unpin_event(&event).await.expect("the SDK's");
                if !changed {
                    break;
                }
                sdk_last = a.sent_lists().await.split_off(before);
                let at = held.iter().position(|e| e == id).expect("listed");
                held.remove(at);
            }

            let _served = a.serve_list_while(list).await;
            let before = a.sent_lists().await.len();
            let changed = a.change(false, *row).await.expect("kyubi's unpin");
            let sent = a.sent_lists().await.split_off(before);

            assert_eq!(sent, want_sent, "the rule, list {list:?}, unpin {id}");
            assert_eq!(
                changed == PinChange::Changed,
                want.is_some(),
                "the answer, list {list:?}, unpin {id}"
            );
            assert_eq!(sent, sdk_last, "the SDK, list {list:?}, unpin {id}");
        }
    }
}

/// A failed read of the homeserver's list changes nothing: the pin is
/// answered with a request error and no list is sent, the store's
/// included.
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_read_sends_no_list() {
    let mut a = account(&["$a:hs.test"]).await;
    Mock::given(method("GET"))
        .and(path_regex(r"/state/m\.room\.pinned_events"))
        .respond_with(
            ResponseTemplate::new(500)
                .set_body_json(json!({ "errcode": "M_UNKNOWN", "error": "down" })),
        )
        .mount(a.server.server())
        .await;
    a.server
        .mock_set_room_pinned_events()
        .ok(owned_event_id!("$set:hs.test"))
        .mount()
        .await;
    let row = a.message_row().await;
    assert!(matches!(
        a.change(true, row).await,
        Err(PinError::Request(_))
    ));
    assert_eq!(a.sent_lists().await, [] as [serde_json::Value; 0]);
}

/// A row the timeline does not hold, and a room with no open timeline, are
/// refused without a request; a refusal from the homeserver comes back as
/// a request error.
#[tokio::test(flavor = "multi_thread")]
async fn refusals_send_nothing_or_report_the_server() {
    let mut a = account(&[]).await;
    let row = a.message_row().await;
    assert!(matches!(
        a.change(true, RowKey(u64::MAX)).await,
        Err(PinError::NoSuchRow)
    ));
    let (done, answer) = pin_reply();
    a.pins
        .command(
            PinCommand::Pin {
                room: a.room,
                rows: vec![row],
                confirmed: false,
                done,
            },
            |_| None,
        )
        .await;
    assert!(matches!(
        answer.await.expect("answered"),
        Err(PinError::NotOpen)
    ));
    assert_eq!(a.sent_lists().await, [] as [serde_json::Value; 0]);

    a.serve_list(Some(&[])).await;
    a.server
        .mock_set_room_pinned_events()
        .unauthorized()
        .mount()
        .await;
    assert!(matches!(
        a.change(true, row).await,
        Err(PinError::Request(_))
    ));
}

/// The pinned-events list arrives as rows of kyubi's own, keyed apart from
/// the live timeline's rows, and an entry of it can be unpinned.
#[tokio::test(flavor = "multi_thread")]
async fn the_pinned_list_arrives_as_rows_and_unpins() {
    let mut a = account(&[EVENT]).await;
    a.serve_list(Some(&[EVENT])).await;
    a.server
        .mock_room_event()
        .match_event_id()
        .ok(matrix_sdk_test::event_factory::EventFactory::new()
            .text_msg("hello")
            .sender(matrix_sdk::ruma::user_id!("@other:hs.test"))
            .event_id(matrix_sdk::ruma::event_id!("$hello:hs.test"))
            .room(room_id!("!room:hs.test"))
            .into_event())
        .mount()
        .await;
    a.server
        .mock_set_room_pinned_events()
        .ok(owned_event_id!("$set:hs.test"))
        .mount()
        .await;
    let live = a.message_row().await;
    let room = a.room;
    a.pins
        .command(PinCommand::OpenList { room }, |_| None)
        .await;
    let mut list: Vec<TimelineRow> = Vec::new();
    for _ in 0..200 {
        while let Ok(event) = a.events.try_recv() {
            if let AccountEvent::Pins(PinEvent::List { room: r, rows }) = event {
                assert_eq!(r, room);
                list = rows;
            }
        }
        if !list.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert_eq!(list.len(), 1, "the one pinned event");
    let entry = list.first().expect("one row");
    assert!(matches!(&entry.content, RowContent::Message { body, .. } if body == "hello"));
    assert_ne!(entry.key, live, "the list's rows are keyed apart");
    // The entry's event is found in the live timeline by its event, and
    // not without a live timeline.
    let timeline = Arc::clone(&a.timeline);
    let (done, found) = locate_reply();
    a.pins
        .command(
            PinCommand::Locate {
                room,
                entry: entry.key,
                done,
            },
            move |r| (r == room).then(|| (Arc::clone(&timeline), 0)),
        )
        .await;
    assert_eq!(found.await.expect("answered"), Some(live));
    let (done, found) = locate_reply();
    a.pins
        .command(
            PinCommand::Locate {
                room,
                entry: entry.key,
                done,
            },
            |_| None,
        )
        .await;
    assert_eq!(found.await.expect("answered"), None);
    // Unpinned from the list, with no live timeline at hand.
    let (done, answer) = pin_reply();
    a.pins
        .command(
            PinCommand::Unpin {
                room,
                rows: vec![entry.key],
                confirmed: false,
                done,
            },
            |_| None,
        )
        .await;
    assert!(matches!(
        answer.await.expect("answered"),
        Ok(PinChange::Changed)
    ));
    assert_eq!(a.sent_lists().await, [json!({ "pinned": [] })]);
    a.pins
        .command(PinCommand::CloseList { room }, |_| None)
        .await;
    a.pins.stop();
}

/// In a room whose state is encrypted the list leaves encrypted (D1092), and
/// the next change is made to the encrypted list, not to an older plain one.
/// A list that this account can't read is left alone.
#[tokio::test(flavor = "multi_thread")]
async fn a_pinned_list_leaves_encrypted_where_the_rooms_state_is() {
    const SECOND: &str = "$second:hs.test";
    let messages = [message(), message_of(SECOND, "again", 1)];
    let mut a = account_of(None, &messages).await;
    let encryption: Raw<AnySyncStateEvent> = serde_json::from_value(json!({
        "type": "m.room.encryption",
        "event_id": "$encryption:hs.test",
        "sender": "@other:hs.test",
        "state_key": "",
        "origin_server_ts": 1_699_999_999_000_u64,
        "content": {
            "algorithm": "m.megolm.v1.aes-sha2",
            "io.element.msc4362.encrypt_state_events": true,
        },
    }))
    .expect("raw state");
    let room = JoinedRoomBuilder::new(a.sdk_room.room_id()).add_state_event(encryption);
    let client = a.sdk_room.client();
    a.server.sync_room(&client, room).await;
    a.server.mock_crypto_endpoints_preset().await;
    a.server.mock_get_members().ok(Vec::new()).mount().await;
    a.serve_list(Some(&["$old:hs.test"])).await;

    // The homeserver keeps the encrypted list, and says so.
    let kept: Arc<Mutex<Option<serde_json::Value>>> = Arc::default();
    let own = client.user_id().expect("logged in").to_owned();
    let has = Arc::clone(&kept);
    Mock::given(path_regex(
        r"/state/m\.room\.encrypted/m\.room\.pinned_events(:|%3A)$",
    ))
    .respond_with(move |request: &Request| {
        let mut kept = has.lock().expect("no test panicked");
        if request.method.as_str() == "PUT" {
            *kept = serde_json::from_slice(&request.body).ok();
            return ResponseTemplate::new(200).set_body_json(json!({ "event_id": "$sent" }));
        }
        assert_eq!(request.url.query(), Some("format=event"));
        match &*kept {
            Some(content) => ResponseTemplate::new(200).set_body_json(json!({
                "type": "m.room.encrypted",
                "event_id": "$sent",
                "sender": own,
                "state_key": "m.room.pinned_events:",
                "origin_server_ts": 1_700_000_000_000_u64,
                "content": content,
            })),
            None => ResponseTemplate::new(404)
                .set_body_json(json!({ "errcode": "M_NOT_FOUND", "error": "none" })),
        }
    })
    .mount(a.server.server())
    .await;

    let (first, second) = (a.message_row().await, a.row_of("again").await);
    assert!(matches!(
        a.change(true, first).await,
        Ok(PinChange::Changed)
    ));
    let sent = kept.lock().expect("no test panicked").clone();
    let sent = sent.expect("an encrypted list").to_string();
    assert!(
        sent.contains("ciphertext") && !sent.contains("hello"),
        "{sent}"
    );
    // It holds the first one now, and not the second.
    assert!(matches!(
        a.change(true, first).await,
        Ok(PinChange::Unchanged)
    ));
    assert!(matches!(
        a.change(true, second).await,
        Ok(PinChange::Changed)
    ));
    assert!(matches!(
        a.change(false, first).await,
        Ok(PinChange::Changed)
    ));
    assert!(matches!(
        a.change(false, first).await,
        Ok(PinChange::Unchanged)
    ));

    if let Some(content) = &mut *kept.lock().expect("no test panicked") {
        content["session_id"] = json!("another");
    }
    assert!(matches!(
        a.change(true, first).await,
        Err(PinError::Unreadable)
    ));
    assert_eq!(a.sent_lists().await, [] as [serde_json::Value; 0]);
}
