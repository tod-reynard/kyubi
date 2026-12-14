// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 test of [Q49](../../../docs/open-questions.md#settled-by-a-test-or-prototype):
//! whether matrix-sdk-ui 0.20.0 fills the reactions of an item of a custom
//! message-like type (`MsgLikeKind::Other`), the item a feature module's
//! event becomes, against matrix-sdk's `MatrixMockServer`. The timeline is
//! built with the actor's options and filter. Every identifier is
//! synthetic.

use std::time::Duration;

use kyubi_matrix::account::filter::{self, TimelineClaims};
use matrix_sdk::ruma::events::AnySyncTimelineEvent;
use matrix_sdk::ruma::room_id;
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk_test::JoinedRoomBuilder;
use matrix_sdk_ui::timeline::{
    EventTimelineItem, MsgLikeKind, Timeline, TimelineBuilder, TimelineFocus,
    TimelineReadReceiptTracking,
};
use serde_json::{Value, json};

const CARD: &str = "$card:hs.test";
const CARD_TYPE: &str = "org.example.card";

fn raw(value: Value) -> Raw<AnySyncTimelineEvent> {
    serde_json::from_value(value).expect("a raw event")
}

/// An event of a custom message-like type, as a module would send one.
fn card() -> Raw<AnySyncTimelineEvent> {
    raw(json!({
        "type": CARD_TYPE,
        "event_id": CARD,
        "sender": "@carol:hs.test",
        "origin_server_ts": 1_000,
        "content": { "title": "a card" },
    }))
}

/// `sender`'s reaction `key` to the card.
fn reaction(id: &str, sender: &str, key: &str, ts: u64) -> Raw<AnySyncTimelineEvent> {
    raw(json!({
        "type": "m.reaction",
        "event_id": id,
        "sender": sender,
        "origin_server_ts": ts,
        "content": {
            "m.relates_to": { "rel_type": "m.annotation", "event_id": CARD, "key": key },
        },
    }))
}

/// The card's item, once the timeline holds it.
async fn card_item(timeline: &Timeline) -> Option<EventTimelineItem> {
    timeline.items().await.iter().find_map(|i| {
        let event = i.as_event()?;
        (event.event_id()? == CARD).then(|| event.clone())
    })
}

/// The card's reactions as (key, senders), in the SDK's order.
fn reactions(item: &EventTimelineItem) -> Vec<(String, Vec<String>)> {
    item.reactions()
        .iter()
        .map(|(key, by_sender)| {
            (
                key.clone(),
                by_sender.keys().map(ToString::to_string).collect(),
            )
        })
        .collect()
}

/// Waits until the card's reactions are `wanted`, and answers its item.
async fn until_reactions(
    timeline: &Timeline,
    wanted: &[(&str, &[&str])],
) -> Option<EventTimelineItem> {
    let wanted: Vec<(String, Vec<String>)> = wanted
        .iter()
        .map(|(key, senders)| {
            (
                (*key).to_owned(),
                senders.iter().map(|s| (*s).to_owned()).collect(),
            )
        })
        .collect();
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if let Some(item) = card_item(timeline).await
                && reactions(&item) == wanted
            {
                return item;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .ok()
}

/// Q49, answered: matrix-sdk-ui 0.20.0 fills the reactions of a custom
/// item. A remote `m.reaction` to an event of a custom message-like type,
/// in the sync that brings the event and in a later one, is in the item's
/// reactions, grouped by key and then by sender, and its redaction takes
/// it out again. The item's kind is `MsgLikeKind::Other` with the custom
/// type throughout.
#[tokio::test(flavor = "multi_thread")]
async fn a_custom_item_carries_its_reactions() {
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    let room_id = room_id!("!cards:hs.test");
    let sdk_room = server
        .sync_room(
            &client,
            JoinedRoomBuilder::new(room_id)
                .add_timeline_event(card())
                .add_timeline_event(reaction("$r1:hs.test", "@bob:hs.test", "👍", 2_000)),
        )
        .await;
    // As the actor builds a room's live timeline (`open_timeline`), with no
    // module active.
    let timeline = TimelineBuilder::new(&sdk_room)
        .with_focus(TimelineFocus::Live {
            hide_threaded_events: false,
        })
        .track_read_marker_and_receipts(TimelineReadReceiptTracking::Disabled)
        .event_filter(filter::compose(TimelineClaims::none()))
        .build()
        .await
        .expect("a timeline");

    let item = until_reactions(&timeline, &[("👍", &["@bob:hs.test"])])
        .await
        .expect("the reaction synced with the card is on its item");
    let kind = item
        .content()
        .as_msglike()
        .map(|m| m.kind.clone())
        .expect("a message-like item");
    assert!(
        matches!(&kind, MsgLikeKind::Other(other) if other.event_type().to_string() == CARD_TYPE),
        "the card is an item of its custom type"
    );

    // Reactions in a later sync: another sender's on the same key, and a
    // new key.
    server
        .sync_room(
            &client,
            JoinedRoomBuilder::new(room_id)
                .add_timeline_event(reaction("$r2:hs.test", "@dave:hs.test", "👍", 3_000))
                .add_timeline_event(reaction("$r3:hs.test", "@dave:hs.test", "🎉", 4_000)),
        )
        .await;
    until_reactions(
        &timeline,
        &[
            ("👍", &["@bob:hs.test", "@dave:hs.test"]),
            ("🎉", &["@dave:hs.test"]),
        ],
    )
    .await
    .expect("later reactions are added to the item");

    // A redaction of a reaction takes it out.
    server
        .sync_room(
            &client,
            JoinedRoomBuilder::new(room_id).add_timeline_event(raw(json!({
                "type": "m.room.redaction",
                "event_id": "$x1:hs.test",
                "sender": "@bob:hs.test",
                "origin_server_ts": 5_000,
                "redacts": "$r1:hs.test",
                "content": { "redacts": "$r1:hs.test" },
            }))),
        )
        .await;
    let item = until_reactions(
        &timeline,
        &[("👍", &["@dave:hs.test"]), ("🎉", &["@dave:hs.test"])],
    )
    .await
    .expect("a redacted reaction leaves the item");
    assert!(
        matches!(
            item.content().as_msglike().map(|m| &m.kind),
            Some(MsgLikeKind::Other(_))
        ),
        "the card stays a custom item"
    );
}
