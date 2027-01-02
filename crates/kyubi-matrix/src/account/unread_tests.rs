// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests of where the account stopped reading, against matrix-sdk's
//! `MatrixMockServer`: the row the account's own receipt stands on, that
//! the place found stays once the receipt has moved on, and what is said
//! of a room with no receipt or no open timeline. Then that a receipt this
//! account just sent is answered with until the homeserver returns it, and
//! which row a receipt on an event without a message is given. Every
//! identifier is synthetic.

use matrix_sdk::ruma::api::client::receipt::create_receipt::v3::ReceiptType as Sent;
use matrix_sdk::ruma::events::receipt::{ReceiptThread, ReceiptType};
use matrix_sdk::ruma::{MilliSecondsSinceUnixEpoch, event_id, room_id, user_id};
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk_test::JoinedRoomBuilder;
use matrix_sdk_test::event_factory::EventFactory;
use matrix_sdk_ui::timeline::{TimelineBuilder, TimelineFocus, TimelineReadReceiptTracking};

use super::super::quiet::Shown;
use super::*;

const GENERATION: u64 = 3;

/// Room `!tea:hs.test` with three messages, and the account's receipt on
/// the first where `read` says so.
async fn timeline(read: bool) -> (MatrixMockServer, Arc<Timeline>, Keys, RoomKey) {
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    let id = room_id!("!tea:hs.test");
    let own = client.user_id().expect("signed in").to_owned();
    let f = EventFactory::new()
        .room(id)
        .sender(user_id!("@hana:hs.test"));
    let mut joined = JoinedRoomBuilder::new(id)
        .add_timeline_event(f.text_msg("one").event_id(event_id!("$1:hs.test")))
        .add_timeline_event(f.text_msg("two").event_id(event_id!("$2:hs.test")))
        .add_timeline_event(f.text_msg("three").event_id(event_id!("$3:hs.test")));
    if read {
        joined = joined.add_receipt(
            f.read_receipts()
                .add(
                    event_id!("$1:hs.test"),
                    &own,
                    ReceiptType::ReadPrivate,
                    ReceiptThread::Unthreaded,
                )
                .into_event(),
        );
    }
    let room = server.sync_room(&client, joined).await;
    let timeline = TimelineBuilder::new(&room)
        .track_read_marker_and_receipts(TimelineReadReceiptTracking::MessageLikeEvents)
        .build()
        .await
        .expect("a timeline");
    let keys = Keys::default();
    let key = keys.room(id);
    (server, Arc::new(timeline), keys, key)
}

/// The key of the row of event `id`.
async fn row(timeline: &Timeline, keys: &Keys, room: RoomKey, id: &str) -> RowKey {
    let items = timeline.items().await;
    let item = items
        .iter()
        .find(|i| {
            i.as_event()
                .and_then(|e| e.event_id())
                .is_some_and(|e| e.as_str() == id)
        })
        .expect("the timeline holds the event");
    keys.row(room, GENERATION, item)
}

#[tokio::test(flavor = "multi_thread")]
async fn the_place_stays_when_the_receipt_moves_on() {
    let (server, timeline, keys, room) = timeline(true).await;
    let mut links = Links::default();
    let live = |_| Some((Arc::clone(&timeline), GENERATION));
    let (done, answer) = receipt_reply();
    command(
        &keys,
        &mut links,
        live,
        |_| None,
        UnreadCommand::Receipt { room, done },
    )
    .await;
    let ReceiptAt::Event(read) = answer.await.expect("answered").at else {
        panic!("a receipt");
    };
    let first = row(&timeline, &keys, room, "$1:hs.test").await;
    assert_eq!(read.row, Some(first));

    server
        .mock_send_receipt(Sent::ReadPrivate)
        .ok()
        .mount()
        .await;
    let sent = timeline.mark_as_read(Sent::ReadPrivate).await;
    assert!(sent.expect("sent"), "the receipt moves to the newest");

    let (done, answer) = place_reply();
    let event = read.event;
    command(
        &keys,
        &mut links,
        live,
        |_| None,
        UnreadCommand::Place { room, event, done },
    )
    .await;
    let place = answer.await.expect("answered");
    assert!(matches!(place, Some(LinkedEvent::Row(at)) if at == first));

    // A number given for another room names nothing.
    let (done, answer) = place_reply();
    let room = RoomKey(room.0 + 1);
    command(
        &keys,
        &mut links,
        live,
        |_| None,
        UnreadCommand::Place { room, event, done },
    )
    .await;
    assert!(answer.await.expect("answered").is_none());

    // The mock server waits for a lock as it is dropped, which never ends in
    // a poll that has used tokio's budget up. This begins a new poll.
    tokio::task::yield_now().await;
}

/// Where the account's receipt stands, when it sent `sent` last.
async fn read(
    timeline: &Arc<Timeline>,
    keys: &Keys,
    links: &mut Links,
    room: RoomKey,
    sent: Option<SentReceipt>,
) -> ReadUpTo {
    let live = |_| Some((Arc::clone(timeline), GENERATION));
    let (done, answer) = receipt_reply();
    let asked = UnreadCommand::Receipt { room, done };
    command(keys, links, live, |_| sent.clone(), asked).await;
    match answer.await.expect("answered").at {
        ReceiptAt::Event(read) => read,
        other => panic!("a receipt, not {other:?}"),
    }
}

/// The SDK says nothing of a receipt it sent until the homeserver returns
/// it. Coming back to a room within that time must not find what was just
/// read to be new.
#[tokio::test(flavor = "multi_thread")]
async fn a_receipt_just_sent_is_the_one_answered_with() {
    let (_server, timeline, keys, room) = timeline(true).await;
    let mut links = Links::default();
    let sent = would_send(&timeline).await;
    let first = row(&timeline, &keys, room, "$1:hs.test").await;
    let newest = row(&timeline, &keys, room, "$3:hs.test").await;
    let before = read(&timeline, &keys, &mut links, room, None).await;
    assert_eq!(before.row, Some(first));
    let after = read(&timeline, &keys, &mut links, room, sent.clone()).await;
    assert_eq!(after.row, Some(newest));
    assert_ne!(after.event, before.event);

    // The SDK's has moved since, so it is the one to go by.
    let old = sent.map(|sent| SentReceipt {
        before: Some(event_id!("$0:hs.test").to_owned()),
        ..sent
    });
    assert_eq!(read(&timeline, &keys, &mut links, room, old).await, before);
    tokio::task::yield_now().await;
}

/// A receipt chosen before another one went out does not take its place
/// where the other is for a later event.
#[tokio::test(flavor = "multi_thread")]
async fn a_receipt_for_an_earlier_event_is_not_the_one_to_go_by() {
    let (_server, timeline, _keys, _room) = timeline(true).await;
    let room = timeline.room();
    let (second, third) = (event_id!("$2:hs.test"), event_id!("$3:hs.test"));
    let one = will_send(room, second, None).await.expect("nothing is out");
    assert_eq!(one.before.as_deref(), Some(event_id!("$1:hs.test")));
    let two = will_send(room, third, Some(one))
        .await
        .expect("a later one");
    assert_eq!(two.event, third);
    assert_eq!(will_send(room, second, Some(two.clone())).await, None);
    // The homeserver has returned a receipt since: the last one is over.
    let over = SentReceipt {
        before: Some(event_id!("$0:hs.test").to_owned()),
        ..two
    };
    assert!(will_send(room, second, Some(over)).await.is_some());
    tokio::task::yield_now().await;
}

/// A receipt on a change of the room's name has that event's number and
/// that event's row, though the SDK draws the receipt at the message before.
#[tokio::test(flavor = "multi_thread")]
async fn a_receipt_on_a_notice_has_its_own_row() {
    let (server, timeline, keys, room) = timeline(false).await;
    let own = timeline.room().own_user_id().to_owned();
    let id = room_id!("!tea:hs.test");
    let f = EventFactory::new()
        .room(id)
        .sender(user_id!("@hana:hs.test"));
    let mut seen = timeline.subscribe().await.1;
    let joined = JoinedRoomBuilder::new(id)
        .add_timeline_event(f.room_name("Tea").event_id(event_id!("$4:hs.test")))
        .add_receipt(
            f.read_receipts()
                .add(
                    event_id!("$4:hs.test"),
                    &own,
                    ReceiptType::ReadPrivate,
                    ReceiptThread::Unthreaded,
                )
                .into_event(),
        );
    let client = timeline.room().client();
    server.sync_room(&client, joined).await;
    let mut links = Links::default();
    let mut read_at = None;
    while read_at.is_none() {
        let _changed = futures_util::StreamExt::next(&mut seen).await;
        let live = |_| Some((Arc::clone(&timeline), GENERATION));
        let (done, answer) = receipt_reply();
        let asked = UnreadCommand::Receipt { room, done };
        command(&keys, &mut links, live, |_| None, asked).await;
        if let ReceiptAt::Event(read) = answer.await.expect("answered").at {
            read_at = Some(read.row);
        }
    }
    let notice = row(&timeline, &keys, room, "$4:hs.test").await;
    assert_eq!(read_at, Some(Some(notice)));
    tokio::task::yield_now().await;
}

/// Whoever answers a message has not read what stands between it and the
/// answer. The SDK counts one's own message as a receipt (B524).
#[tokio::test(flavor = "multi_thread")]
async fn an_own_message_is_no_receipt() {
    let (server, timeline, keys, room) = timeline(true).await;
    let own = timeline.room().own_user_id().to_owned();
    let id = room_id!("!tea:hs.test");
    let f = EventFactory::new().room(id).sender(&own);
    let mut seen = timeline.subscribe().await.1;
    let joined = JoinedRoomBuilder::new(id)
        .add_timeline_event(f.text_msg("mine").event_id(event_id!("$4:hs.test")));
    server.sync_room(&timeline.room().client(), joined).await;
    while timeline.latest_event_id().await.as_deref() != Some(event_id!("$4:hs.test")) {
        let _changed = futures_util::StreamExt::next(&mut seen).await;
    }
    let sdk = timeline.latest_user_read_receipt(&own).await;
    assert_eq!(sdk.expect("one").0, event_id!("$4:hs.test"));
    let mut links = Links::default();
    let first = row(&timeline, &keys, room, "$1:hs.test").await;
    let read = read(&timeline, &keys, &mut links, room, None).await;
    assert_eq!(read.row, Some(first));
    tokio::task::yield_now().await;
}

/// A receipt for all threads at once, as many clients send, counts in a
/// timeline without thread replies too, though the SDK does not find it
/// where its event is not loaded. The latest one held is the one.
#[tokio::test(flavor = "multi_thread")]
async fn a_receipt_for_all_threads_counts_for_the_room() {
    let (server, timeline, keys, key) = timeline(false).await;
    let room = timeline.room().clone();
    let own = room.own_user_id().to_owned();
    let bare = TimelineBuilder::new(&room)
        .with_focus(TimelineFocus::Live {
            hide_threaded_events: true,
        })
        .track_read_marker_and_receipts(TimelineReadReceiptTracking::MessageLikeEvents)
        .build()
        .await
        .expect("a timeline");
    let bare = Arc::new(bare);
    let f = EventFactory::new().room(room.room_id());
    let mut links = Links::default();
    for (id, at, thread) in [
        (
            event_id!("$old:hs.test"),
            1_000_u32,
            ReceiptThread::Unthreaded,
        ),
        (event_id!("$less:hs.test"), 500_u32, ReceiptThread::Main),
    ] {
        let receipt = f
            .read_receipts()
            .add_with_timestamp(
                id,
                &own,
                ReceiptType::ReadPrivate,
                thread,
                Some(MilliSecondsSinceUnixEpoch(at.into())),
            )
            .into_event();
        let word = JoinedRoomBuilder::new(room.room_id()).add_receipt(receipt);
        server.sync_room(&room.client(), word).await;
        let read = read(&bare, &keys, &mut links, key, None).await;
        assert_eq!(read.row, None);
        let event = links.event(read.event, key);
        assert_eq!(event.as_deref(), Some(event_id!("$old:hs.test")));
    }
    tokio::task::yield_now().await;
}

/// What a row replies to is found by the row, loaded or not, and a row that
/// is no reply answers nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_reply_leads_to_its_message() {
    let (server, timeline, keys, room) = timeline(false).await;
    let id = room_id!("!tea:hs.test");
    let f = EventFactory::new()
        .room(id)
        .sender(user_id!("@hana:hs.test"));
    let mut seen = timeline.subscribe().await.1;
    let joined = JoinedRoomBuilder::new(id)
        .add_timeline_event(
            f.text_msg("yes")
                .reply_to(event_id!("$2:hs.test"))
                .event_id(event_id!("$4:hs.test")),
        )
        .add_timeline_event(
            f.text_msg("no")
                .reply_to(event_id!("$0:hs.test"))
                .event_id(event_id!("$5:hs.test")),
        );
    let client = timeline.room().client();
    server.sync_room(&client, joined).await;
    let held = async || {
        let items = timeline.items().await;
        let mut ids = items.iter().filter_map(|i| i.as_event()?.event_id());
        ids.any(|id| id == event_id!("$5:hs.test"))
    };
    while !held().await {
        let _changed = futures_util::StreamExt::next(&mut seen).await;
    }
    let mut links = Links::default();
    let open = |_, shown| {
        let room = matches!(shown, Shown::Room);
        room.then(|| (Arc::clone(&timeline), GENERATION))
    };
    let acct = crate::storage::AcctId::parse("acct-00000000-0000-4000-8000-000000000001")
        .expect("an account");
    let read_only =
        super::super::read_only::ReadOnly::new(client.clone(), keys.clone(), acct, None);
    let reaches = super::super::reach::Reaches::new(acct, None, keys.clone());
    let guards = (&read_only, &reaches);
    let mut answers = Vec::new();
    for (id, shown) in [
        ("$1:hs.test", Shown::Room),
        ("$4:hs.test", Shown::Room),
        ("$5:hs.test", Shown::Room),
        ("$4:hs.test", Shown::Event(1)),
    ] {
        let row = row(&timeline, &keys, room, id).await;
        let (done, answer) = place_reply();
        let asked = super::super::links::LinkCommand::Replied {
            room,
            shown,
            row,
            done,
        };
        let links = &mut links;
        super::super::links::command(&client, &keys, None, links, guards, open, asked).await;
        answers.push(answer.await.expect("answered"));
    }
    let to = row(&timeline, &keys, room, "$2:hs.test").await;
    assert!(answers[0].is_none(), "no reply");
    assert!(matches!(answers[1], Some(LinkedEvent::Row(at)) if at == to));
    assert!(matches!(answers[2], Some(LinkedEvent::NotLoaded(_))));
    assert!(answers[3].is_none(), "looked for where the row is shown");
    // What a draft answers is found by the row the draft has for it.
    let held = |id| keys.quotes().drafted(&keys, room, id).map(|of| of.row);
    let rows = [held(event_id!("$2:hs.test")), held(event_id!("$9:hs.test"))];
    let mut answers = Vec::new();
    for row in [rows[0], rows[1], Some(to)] {
        let (done, answer) = place_reply();
        let row = row.expect("the room is known");
        let asked = super::super::links::LinkCommand::Answered { room, row, done };
        let links = &mut links;
        super::super::links::command(&client, &keys, None, links, guards, open, asked).await;
        answers.push(answer.await.expect("answered"));
    }
    assert!(matches!(answers[0], Some(LinkedEvent::Row(at)) if at == to));
    assert!(matches!(answers[1], Some(LinkedEvent::NotLoaded(_))));
    assert!(answers[2].is_none(), "a loaded row is none of these");
    tokio::task::yield_now().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn no_receipt_or_no_timeline_is_said() {
    let (_server, timeline, keys, room) = timeline(false).await;
    let mut links = Links::default();
    for open in [true, false] {
        let live = |_| open.then(|| (Arc::clone(&timeline), GENERATION));
        let (done, answer) = receipt_reply();
        let asked = UnreadCommand::Receipt { room, done };
        command(&keys, &mut links, live, |_| None, asked).await;
        let want = if open {
            ReceiptAt::Never
        } else {
            ReceiptAt::NotOpen
        };
        assert_eq!(answer.await.expect("answered").at, want, "open: {open}");
    }
}
