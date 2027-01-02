// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T1a, threads (features-and-mscs.md, Threads): kyubi's account, its
//! client built with threading support, against the throwaway tuwunel
//! `just e2e` starts. A scripted peer starts a thread in a fresh room and
//! replies in it, mentioning kyubi's account; kyubi's actor hides the reply
//! from the room timeline, shows the reply count on the root's row, lists the thread with its unread counts (MSC3773)
//! and the mention remembered, opens the thread's timeline, replies in it
//! with an `m.thread` relation (MSC3440), and sends a threaded read receipt
//! that the peer reads back with its thread (MSC3771).
//!
//! Thread subscriptions (MSC4306, MSC4308) are tested against the mock
//! server in `kyubi-matrix` (`tests/threads.rs`): the test below reads
//! whether the harness advertises `org.matrix.msc4306` and checks that
//! kyubi offers subscriptions exactly when it does.

use std::time::Duration;

use kyubi_core::levels::everyone::RoomMentions;
use kyubi_core::thread_rules::{self, Subscription};
use kyubi_e2e_peer::Peer;

use kyubi_matrix::account::Threading;
use kyubi_matrix::account::actor::{AccountHandle as _, Command};
use kyubi_matrix::account::rows::{RowContent, RowKey, RowThread};
use kyubi_matrix::account::send_as::{SendAs, Target};
use kyubi_matrix::account::threads::{
    ListUpdate, ThreadCommand, ThreadEntry, ThreadEvent, ThreadKey,
};

use matrix_sdk::ruma::events::receipt::{ReceiptThread, ReceiptType};
use matrix_sdk::ruma::{OwnedEventId, OwnedRoomId};
use serde_json::json;
use tokio::sync::oneshot;

use crate::real::{Kyubi, fixture, settings_route};

/// The thread list's entries, from every list event kyubi received so far.
fn entries(kyubi: &Kyubi) -> Vec<ThreadEntry> {
    let mut list = eyeball_im::Vector::new();
    for event in &kyubi.threads {
        if let ThreadEvent::List {
            update: ListUpdate::Entries(diffs),
            ..
        } = event
        {
            for diff in diffs.clone() {
                diff.apply(&mut list);
            }
        }
    }
    list.into_iter().collect()
}

/// The rows of a thread timeline, from every timeline event so far.
fn thread_rows(kyubi: &Kyubi, thread: ThreadKey) -> Vec<String> {
    let mut rows = eyeball_im::Vector::new();
    for event in &kyubi.threads {
        if let ThreadEvent::Timeline {
            thread: t, diffs, ..
        } = event
            && *t == thread
        {
            for diff in diffs.clone() {
                diff.apply(&mut rows);
            }
        }
    }
    rows.iter()
        .filter_map(|r| match &r.content {
            RowContent::Message { body, .. } => Some(body.clone()),
            _ => None,
        })
        .collect()
}

/// The latest facts the actor sent for an open thread.
fn thread_info(
    kyubi: &Kyubi,
    thread: ThreadKey,
) -> Option<kyubi_matrix::account::threads::ThreadInfo> {
    kyubi.threads.iter().rev().find_map(|e| match e {
        ThreadEvent::Info {
            thread: t, info, ..
        } if *t == thread => Some(*info),
        _ => None,
    })
}

/// Whether the harness advertises thread subscriptions, as the peer's
/// client reads `/versions`.
async fn advertises_subscriptions(peer: &Peer) -> bool {
    peer.client()
        .supported_versions()
        .await
        .expect("the harness answers /versions")
        .features
        .contains(&matrix_sdk::ruma::api::FeatureFlag::from(
            "org.matrix.msc4306",
        ))
}

/// Sends a reply in a thread as the peer, mentioning `mention`.
async fn reply_in_thread(
    peer: &Peer,
    room: &OwnedRoomId,
    root: &OwnedEventId,
    body: &str,
    mention: &str,
) -> OwnedEventId {
    let content = json!({
        "msgtype": "m.text",
        "body": format!("{mention} {body}"),
        "m.mentions": { "user_ids": [mention] },
        "m.relates_to": {
            "rel_type": "m.thread",
            "event_id": root,
            "is_falling_back": true,
            "m.in_reply_to": { "event_id": root },
        },
    });
    peer.client()
        .get_room(room)
        .expect("the peer is in the room")
        .send_raw("m.room.message", content)
        .await
        .expect("the reply is sent")
        .response
        .event_id
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the T1a homeserver; run it through `just e2e`"]
async fn a_thread_is_listed_read_replied_to_and_marked_read() {
    let fixture = fixture();
    let peer_user = fixture.user("peer-a").expect("peer-a");
    let kyubi_user = fixture.user("kyubi-a").expect("kyubi-a");
    let kyubi_id = kyubi_user.user_id.clone();
    let peer = Peer::login(
        &fixture.homeserver,
        &peer_user.localpart,
        &peer_user.password,
        None,
    )
    .await
    .expect("peer-a logs in");
    let name = format!("threads-{}", fixture.run_id);
    let room_id = peer
        .create_room(&name, std::slice::from_ref(&kyubi_id))
        .await
        .expect("peer-a creates the room");
    peer.sync_once().await.expect("peer-a syncs");
    let root_body = format!("a question {}", fixture.run_id);
    let root = peer
        .send_text(&room_id, &root_body)
        .await
        .expect("peer-a starts the thread");
    let mut kyubi = Kyubi::login_full(
        &fixture,
        "kyubi-a",
        "threads",
        Threading::On {
            subscriptions: true,
        },
        Some(settings_route(vec![
            ("privacy.activity.read_receipts", json!("public")),
            ("writing.composer.confirm_send", json!("never")),
            ("writing.composer.markdown", json!(true)),
        ])),
    )
    .await;
    // The threads module's hook tells the actor the module is active.
    kyubi
        .handle
        .command(Command::Threads(ThreadCommand::HideThreaded { hide: true }))
        .expect("the actor takes commands");
    kyubi
        .until("the invite in the room list", |k| {
            k.rooms.iter().any(|e| e.name == name)
        })
        .await;
    let room = kyubi
        .rooms
        .iter()
        .find(|e| e.name == name)
        .map(|e| e.room)
        .expect("the room is listed");
    let (done, joined) = oneshot::channel();
    kyubi
        .handle
        .command(Command::Join { room, done })
        .expect("the actor takes commands");
    joined
        .await
        .expect("the actor answers")
        .expect("kyubi-a joins the room");
    let opened = kyubi.open(&name).await;
    assert_eq!(opened, room);
    kyubi
        .until("the root in the room timeline", |k| {
            k.rows.iter().any(
                |r| matches!(&r.content, RowContent::Message { body, .. } if *body == root_body),
            )
        })
        .await;
    // The peer replies in the thread, mentioning kyubi-a, once kyubi-a
    // follows the room: an unread reply and an unread mention (MSC3773).
    let reply_body = format!("a reply {}", fixture.run_id);
    let _reply = reply_in_thread(&peer, &room_id, &root, &reply_body, kyubi_id.as_str()).await;
    let ping = format!("after the reply {}", fixture.run_id);
    peer.send_text(&room_id, &ping)
        .await
        .expect("peer-a sends to the room");
    kyubi
        .until("the message after the reply", |k| {
            k.rows
                .iter()
                .any(|r| matches!(&r.content, RowContent::Message { body, .. } if *body == ping))
        })
        .await;
    // The reply left the main timeline (hide_threaded_events).
    let main_bodies: Vec<String> = kyubi
        .rows
        .iter()
        .filter_map(|r| match &r.content {
            RowContent::Message { body, .. } => Some(body.clone()),
            _ => None,
        })
        .collect();
    assert!(
        !main_bodies.iter().any(|b| b.contains(&reply_body)),
        "the thread reply is hidden from the room timeline"
    );
    // The root's row carries its thread: the reply count from
    // matrix-sdk-ui's thread summary and, the module being active, the
    // facts the core's `thread_badge` reads for its unread mark.
    kyubi
        .until("the root's reply count and facts", |k| {
            k.rows.iter().any(|r| {
                matches!(&r.content, RowContent::Message { body, .. } if *body == root_body)
                    && matches!(
                        &r.thread,
                        Some(RowThread::Root(s)) if s.replies >= 1 && s.info.is_some()
                    )
            })
        })
        .await;

    // The thread list (MSC3440's /threads), with the thread's facts.
    kyubi
        .handle
        .command(Command::Threads(ThreadCommand::OpenList { room }))
        .expect("the actor takes commands");
    kyubi
        .until("the thread in the thread list", |k| {
            entries(k)
                .iter()
                .any(|e| e.root_body == root_body && e.replies >= 1)
        })
        .await;
    let subscriptions = advertises_subscriptions(&peer).await;
    let entry = entries(&kyubi)
        .into_iter()
        .find(|e| e.root_body == root_body)
        .expect("the thread is listed");
    assert!(!entry.info.participated, "peer-a started it");
    if subscriptions {
        assert!(!matches!(
            entry.info.subscription,
            Subscription::Unavailable
        ));
    } else {
        assert!(
            matches!(entry.info.subscription, Subscription::Unavailable),
            "without org.matrix.msc4306 subscriptions are not offered (TH-11)"
        );
    }

    // Open the thread from the root's row in the room timeline.
    let root_row: RowKey = kyubi
        .rows
        .iter()
        .find(|r| matches!(&r.content, RowContent::Message { body, .. } if *body == root_body))
        .map(|r| r.key)
        .expect("the root's row");
    let (done, resolved) = oneshot::channel();
    kyubi
        .handle
        .command(Command::Threads(ThreadCommand::Resolve {
            room,
            row: root_row,
            done,
        }))
        .expect("the actor takes commands");
    let thread = resolved
        .await
        .expect("the actor answers")
        .expect("the root row has a thread");
    assert_eq!(thread, entry.thread, "the list and the row name one thread");
    let root_thread = kyubi.rows.iter().find_map(|r| match &r.thread {
        Some(RowThread::Root(s)) if r.key == root_row => Some(s.thread),
        _ => None,
    });
    assert_eq!(
        root_thread,
        Some(thread),
        "the root's row names the same thread"
    );
    kyubi
        .handle
        .command(Command::Threads(ThreadCommand::Open { room, thread }))
        .expect("the actor takes commands");
    kyubi
        .until("the reply in the thread timeline", |k| {
            thread_rows(k, thread)
                .iter()
                .any(|b| b.contains(&reply_body))
        })
        .await;
    // MSC3773: the thread has something unread, and the mention is
    // remembered once seen (D53), so it counts in the badge.
    kyubi
        .until("the thread's unread facts", |k| {
            thread_info(k, thread).is_some_and(|i| i.counts.unread.messages > 0 && i.mentioned)
        })
        .await;
    let info = thread_info(&kyubi, thread).expect("facts");
    let badge = thread_rules::thread_badge(info.facts(RoomMentions::Mention));
    assert!(badge.count >= info.counts.unread.mentions);

    // Reply in the thread: the SDK adds the `m.thread` relation.
    let own_body = format!("kyubi's reply {}", fixture.run_id);
    let (done, sent) = oneshot::channel();
    kyubi
        .handle
        .command(Command::Threads(ThreadCommand::Send {
            send_as: SendAs::new(kyubi.handle.acct()),
            target: Target {
                acct: kyubi.handle.acct(),
                room,
            },
            room,
            thread,
            body: own_body.clone().into(),
            confirmed: false,
            done,
        }))
        .expect("the actor takes commands");
    sent.await.expect("the actor answers").expect("queued");
    let (own_event, _) = peer
        .wait_for_text(&room_id, &own_body, Duration::from_secs(30))
        .await
        .expect("peer-a reads kyubi's thread reply");
    let raw = peer
        .client()
        .get_room(&room_id)
        .expect("room")
        .load_or_fetch_event(&own_event, None)
        .await
        .expect("the reply's event");
    let relates: serde_json::Value = raw
        .raw()
        .get_field("content")
        .ok()
        .flatten()
        .expect("content");
    assert_eq!(relates["m.relates_to"]["rel_type"], "m.thread");
    assert_eq!(relates["m.relates_to"]["event_id"], root.as_str());

    // MSC3771: a threaded receipt, public by the account's settings here, so
    // peer-a sees it with its thread.
    let (done, marked) = oneshot::channel();
    kyubi
        .handle
        .command(Command::Threads(ThreadCommand::MarkRead {
            room,
            thread,
            done,
        }))
        .expect("the actor takes commands");
    marked.await.expect("the actor answers").expect("marked");
    let peer_room = peer.client().get_room(&room_id).expect("room");
    let mut found = None;
    for _ in 0..40 {
        peer.sync_once().await.expect("peer-a syncs");
        found = peer_room
            .load_user_receipt(
                ReceiptType::Read,
                &ReceiptThread::Thread(root.clone()),
                &kyubi_id,
            )
            .await
            .expect("the receipt store reads");
        if found.is_some() {
            break;
        }
    }
    assert!(found.is_some(), "kyubi-a's receipt carries the thread's ID");
    kyubi
        .until("the thread read", |k| {
            thread_info(k, thread).is_some_and(|i| i.counts.unread.messages == 0)
        })
        .await;

    // Subscriptions: offered exactly when the harness advertises them.
    let (done, set) = oneshot::channel();
    kyubi
        .handle
        .command(Command::Threads(ThreadCommand::SetSubscription {
            room,
            thread,
            subscribed: true,
            done,
        }))
        .expect("the actor takes commands");
    let set = set.await.expect("the actor answers");
    assert_eq!(set.is_ok(), subscriptions);
}
