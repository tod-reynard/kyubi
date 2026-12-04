// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests of how an open timeline survives a limited sync, against
//! matrix-sdk's `MatrixMockServer`. matrix-sdk 0.20.0's event cache keeps
//! only the room's last chunk after a limited sync with a gap, so the live
//! timeline is reset to the newest events alone; the actor's forwarding
//! task sees the reset (`resets_list`) and fills the first screen again
//! (`FIRST_SCREEN`), which brings the earlier rows back (found 2026-12-04,
//! when the polls T1a test lost its poll row after a burst of events).

use std::time::Duration;

use eyeball_im::VectorDiff;
use futures_util::StreamExt as _;
use kyubi_matrix::account::actor::{FIRST_SCREEN, resets_list};
use kyubi_matrix::account::filter::{self, TimelineClaims};
use matrix_sdk::ruma::events::{AnySyncStateEvent, AnySyncTimelineEvent};
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{OwnedEventId, room_id};
use matrix_sdk::test_utils::mocks::{MatrixMockServer, RoomMessagesResponseTemplate};
use matrix_sdk_test::JoinedRoomBuilder;
use matrix_sdk_ui::timeline::{Timeline, TimelineBuilder, TimelineFocus};
use serde_json::{Value, json};

const SENDER: &str = "@carol:hs.test";

fn create() -> Raw<AnySyncStateEvent> {
    serde_json::from_value(json!({
        "type": "m.room.create",
        "state_key": "",
        "event_id": "$create:hs.test",
        "sender": SENDER,
        "origin_server_ts": 0,
        "content": { "room_version": "11", "creator": SENDER },
    }))
    .expect("raw state")
}

fn message(n: u64) -> Value {
    json!({
        "type": "m.room.message",
        "event_id": format!("$m{n}:hs.test"),
        "sender": SENDER,
        "origin_server_ts": 1_000 + n,
        "content": { "msgtype": "m.text", "body": format!("message {n}") },
    })
}

fn sync_event(n: u64) -> Raw<AnySyncTimelineEvent> {
    serde_json::from_value(message(n)).expect("a raw event")
}

async fn event_ids(timeline: &Timeline) -> Vec<OwnedEventId> {
    timeline
        .items()
        .await
        .iter()
        .filter_map(|i| i.as_event()?.event_id().map(ToOwned::to_owned))
        .collect()
}

fn ids(range: std::ops::RangeInclusive<u64>) -> Vec<OwnedEventId> {
    range
        .map(|n| OwnedEventId::try_from(format!("$m{n}:hs.test")).expect("an event ID"))
        .collect()
}

/// A limited sync resets the timeline to its newest events, and filling
/// the first screen again, as the forwarding task does on that reset,
/// brings the earlier rows back.
#[tokio::test(flavor = "multi_thread")]
async fn a_limited_sync_resets_the_list_and_a_refill_restores_it() {
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    let room_id = room_id!("!limited:hs.test");
    let mut first = JoinedRoomBuilder::new(room_id).add_state_event(create());
    for n in 1..=5 {
        first = first.add_timeline_event(sync_event(n));
    }
    let sdk_room = server.sync_room(&client, first).await;
    // As the actor builds it.
    let timeline = TimelineBuilder::new(&sdk_room)
        .with_focus(TimelineFocus::Live {
            hide_threaded_events: false,
        })
        .event_filter(filter::compose(TimelineClaims::none()))
        .build()
        .await
        .expect("a timeline");
    let (_, mut stream) = timeline.subscribe().await;
    assert_eq!(event_ids(&timeline).await, ids(1..=5));

    // The gap the limited sync leaves holds nothing more.
    server
        .mock_room_messages()
        .ok(RoomMessagesResponseTemplate::default())
        .mount()
        .await;
    server
        .sync_room(
            &client,
            JoinedRoomBuilder::new(room_id)
                .set_timeline_limited()
                .set_timeline_prev_batch("gap")
                .add_timeline_event(sync_event(6))
                .add_timeline_event(sync_event(7)),
        )
        .await;

    // The SDK resets the list to the last chunk.
    let mut reset = false;
    let waited = tokio::time::timeout(Duration::from_secs(5), async {
        while let Some(diffs) = stream.next().await {
            reset |= resets_list::<_>(&diffs);
            if event_ids(&timeline).await == ids(6..=7) {
                break;
            }
        }
    })
    .await;
    assert!(
        waited.is_ok(),
        "the timeline should shrink to the newest events"
    );
    assert!(reset, "the shrink should come as a reset of the list");

    // The refill the forwarding task starts on a reset.
    let _filled = timeline.paginate_backwards(FIRST_SCREEN).await;
    // The refill brings its rows as ordinary diffs: none resets the list
    // again, so a refill never starts another.
    let mut refill_reset = false;
    let restored = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if event_ids(&timeline).await == ids(1..=7) {
                return;
            }
            if let Ok(Some(diffs)) =
                tokio::time::timeout(Duration::from_millis(100), stream.next()).await
            {
                refill_reset |= resets_list::<_>(&diffs);
            }
        }
    })
    .await;
    assert!(
        restored.is_ok(),
        "the earlier rows should be back: {:?}",
        event_ids(&timeline).await
    );
    while let Ok(Some(diffs)) =
        tokio::time::timeout(Duration::from_millis(200), stream.next()).await
    {
        refill_reset |= resets_list::<_>(&diffs);
    }
    assert!(!refill_reset, "the refill should not reset the list");
}

/// A batch that only adds or changes rows is not a reset.
#[test]
fn only_a_clear_or_reset_resets_the_list() {
    assert!(!resets_list::<u8>(&[VectorDiff::PushBack { value: 1 }]));
    assert!(!resets_list::<u8>(&[VectorDiff::Set {
        index: 0,
        value: 1
    }]));
    assert!(resets_list::<u8>(&[
        VectorDiff::PushBack { value: 1 },
        VectorDiff::Clear
    ]));
    assert!(resets_list::<u8>(&[VectorDiff::Reset {
        values: [1].into_iter().collect()
    }]));
}
