// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests of the actor's thread path (`kyubi_matrix::account::threads`)
//! against matrix-sdk's `MatrixMockServer`: the thread list's conversion
//! into kyubi-owned entries, what the core's facts say of each thread, and
//! thread subscriptions (MSC4306), which go to the server only where the
//! account's client was built with them and the server advertises
//! `org.matrix.msc4306`. Every identifier is synthetic.

use std::sync::Arc;
use std::time::Duration;

use kyubi_core::thread_rules::Subscription;
use kyubi_matrix::account::actor::AccountEvent;
use kyubi_matrix::account::rows::{Keys, RoomKey};
use kyubi_matrix::account::threads::{
    ListUpdate, Paging, ThreadCommand, ThreadEntry, ThreadError, ThreadEvent, ThreadKey, Threads,
};
use kyubi_matrix::storage::{AcctId, FileStore, StoreKey};
use matrix_sdk::ruma::{event_id, owned_event_id, room_id};
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk::{Client, ThreadingSupport};
use serde_json::json;
use tokio::sync::{mpsc, oneshot};

/// The mock client's own user, `MockClientBuilder`'s default.
const OWN: &str = "@example:localhost";

/// A client on `server` with this threading support, which reads the
/// server's `/versions` (with `flags`) rather than a preset.
async fn client(
    server: &MatrixMockServer,
    threading: ThreadingSupport,
    flags: &[&'static str],
) -> Client {
    let mut versions = server.mock_versions();
    for flag in flags {
        versions = versions.with_feature(flag, true);
    }
    versions.ok().mount().await;
    server
        .client_builder()
        .no_server_versions()
        .on_builder(move |b| b.with_threading_support(threading))
        .build()
        .await
}

/// A thread root as `/threads` returns it, with its bundled summary.
fn root(id: &str, sender: &str, body: &str, replies: u64) -> serde_json::Value {
    json!({
        "type": "m.room.message",
        "event_id": id,
        "room_id": "!room:hs.test",
        "sender": sender,
        "origin_server_ts": 1_700_000_000_000_u64,
        "content": { "msgtype": "m.text", "body": body },
        "unsigned": {
            "m.relations": {
                "m.thread": {
                    "count": replies,
                    "current_user_participated": false,
                    "latest_event": {
                        "type": "m.room.message",
                        "event_id": "$reply:hs.test",
                        "room_id": "!room:hs.test",
                        "sender": "@other:hs.test",
                        "origin_server_ts": 1_700_000_100_000_u64,
                        "content": {
                            "msgtype": "m.text",
                            "body": "a reply",
                            "m.relates_to": { "rel_type": "m.thread", "event_id": id },
                        },
                    },
                },
            },
        },
    })
}

/// What the thread state sent, drained.
#[derive(Default)]
struct Seen {
    entries: eyeball_im::Vector<ThreadEntry>,
    paging: Option<Paging>,
    infos: Vec<(ThreadKey, Subscription)>,
}

impl Seen {
    fn drain(&mut self, rx: &mut mpsc::UnboundedReceiver<AccountEvent>) {
        while let Ok(event) = rx.try_recv() {
            match event {
                AccountEvent::Threads(ThreadEvent::List { update, .. }) => match update {
                    ListUpdate::Entries(diffs) => {
                        for diff in diffs {
                            diff.apply(&mut self.entries);
                        }
                    }
                    ListUpdate::Paging(paging) => self.paging = Some(paging),
                    ListUpdate::Main(_) | ListUpdate::Failed => {}
                },
                AccountEvent::Threads(ThreadEvent::Info { thread, info, .. }) => {
                    self.infos.push((thread, info.subscription));
                }
                _ => {}
            }
        }
    }

    /// Drains until `done` holds, or fails after a while.
    #[expect(
        clippy::panic,
        reason = "a test helper that fails the test with what it waited for"
    )]
    async fn until(
        &mut self,
        rx: &mut mpsc::UnboundedReceiver<AccountEvent>,
        what: &str,
        done: impl Fn(&Self) -> bool,
    ) {
        for _ in 0..200 {
            self.drain(rx);
            if done(self) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        panic!("timed out waiting for {what}");
    }
}

struct Account {
    server: MatrixMockServer,
    threads: Threads,
    events: mpsc::UnboundedReceiver<AccountEvent>,
    room: RoomKey,
}

/// An account with one joined room and its thread state, the room's
/// thread list holding `roots`.
async fn account(
    threading: ThreadingSupport,
    flags: &[&'static str],
    roots: Vec<serde_json::Value>,
) -> Account {
    let server = MatrixMockServer::new().await;
    let client = client(&server, threading, flags).await;
    let room_id = room_id!("!room:hs.test");
    server.sync_joined_room(&client, room_id).await;
    server
        .mock_room_threads()
        .ok(
            roots
                .into_iter()
                .map(|r| serde_json::from_value(r).expect("raw"))
                .collect(),
            None,
        )
        .mount()
        .await;
    let keys = Keys::default();
    let room = keys.room(room_id);
    let (tx, events) = mpsc::unbounded_channel();
    let dir = std::env::temp_dir().join(format!("kyubi-threads-{}", AcctId::new_random()));
    let store = FileStore::new(&dir).expect("a fixture store");
    let key = Arc::new(StoreKey::create(&store, AcctId::new_random()).expect("a store key"));
    let threads = Threads::new(client, keys, tx, key);
    Account {
        server,
        threads,
        events,
        room,
    }
}

impl Account {
    async fn command(&mut self, command: ThreadCommand) {
        self.threads.command(command, |_| None).await;
    }

    async fn open_list(&mut self, seen: &mut Seen, want: usize) {
        let room = self.room;
        self.command(ThreadCommand::OpenList { room }).await;
        seen.until(&mut self.events, "the thread list's first page", |s| {
            s.entries.len() == want && matches!(s.paging, Some(Paging::Idle { .. }))
        })
        .await;
    }

    async fn set(&mut self, thread: ThreadKey, subscribed: bool) -> Result<(), ThreadError> {
        let (done, answer) = oneshot::channel();
        let room = self.room;
        self.command(ThreadCommand::SetSubscription {
            room,
            thread,
            subscribed,
            done,
        })
        .await;
        answer.await.expect("answered")
    }

    async fn requests(&self, method: &str, path_part: &str) -> usize {
        self.server
            .server()
            .received_requests()
            .await
            .unwrap_or_default()
            .iter()
            .filter(|r| r.method.as_str() == method && r.url.path().contains(path_part))
            .count()
    }
}

/// The thread list's first page becomes kyubi-owned entries: the root's
/// sender and text, the reply count and latest reply from the bundled
/// summary, and the facts the core reads. A root the user sent counts as
/// taking part (TH-2); without subscriptions every thread is `Unavailable`
/// and subscribing is refused without a request (TH-11).
#[tokio::test(flavor = "multi_thread")]
async fn the_thread_list_converts_and_subscriptions_wait_for_the_server() {
    let mut a = account(
        ThreadingSupport::Enabled {
            with_subscriptions: true,
        },
        &[],
        vec![
            root("$own:hs.test", OWN, "my question", 2),
            root("$theirs:hs.test", "@other:hs.test", "their question", 1),
        ],
    )
    .await;
    let mut seen = Seen::default();
    a.open_list(&mut seen, 2).await;
    assert_eq!(seen.paging, Some(Paging::Idle { end: true }));
    let own = seen
        .entries
        .iter()
        .find(|e| e.root_body == "my question")
        .expect("own root");
    let theirs = seen
        .entries
        .iter()
        .find(|e| e.root_body == "their question")
        .expect("their root");
    assert_eq!(own.replies, 2);
    assert_eq!(own.latest_body.as_deref(), Some("a reply"));
    assert!(own.info.participated, "the user started it (TH-2)");
    assert!(!theirs.info.participated);
    assert!(!own.info.mentioned);
    for e in &seen.entries {
        assert!(matches!(e.info.subscription, Subscription::Unavailable));
        assert_eq!(e.info.counts.mentions, 0);
    }
    assert_ne!(own.thread, theirs.thread, "each thread its own key");
    let thread = theirs.thread;
    assert!(matches!(
        a.set(thread, true).await,
        Err(ThreadError::Unavailable)
    ));
    assert_eq!(
        a.requests("PUT", "/subscription").await,
        0,
        "nothing was sent"
    );
    a.threads.stop();
}

/// A client built without subscriptions never uses them, whatever the
/// server advertises: the setting is read when the account starts.
#[tokio::test(flavor = "multi_thread")]
async fn a_client_without_subscriptions_ignores_the_servers_flag() {
    let mut a = account(
        ThreadingSupport::Enabled {
            with_subscriptions: false,
        },
        &["org.matrix.msc4306"],
        vec![root(
            "$theirs:hs.test",
            "@other:hs.test",
            "their question",
            1,
        )],
    )
    .await;
    let mut seen = Seen::default();
    a.open_list(&mut seen, 1).await;
    let thread = seen.entries.iter().next().expect("one entry").thread;
    assert!(matches!(
        seen.entries.iter().next().map(|e| e.info.subscription),
        Some(Subscription::Unavailable)
    ));
    assert!(matches!(
        a.set(thread, true).await,
        Err(ThreadError::Unavailable)
    ));
    a.threads.stop();
}

/// Where the client uses subscriptions and the server advertises
/// `org.matrix.msc4306`, a thread's state starts `Unknown` (nothing stored
/// yet), subscribing and unsubscribing by hand reach the MSC4306
/// endpoint for that thread, and the new state comes back as facts.
#[tokio::test(flavor = "multi_thread")]
async fn subscribing_by_hand_reaches_the_msc4306_endpoint() {
    let mut a = account(
        ThreadingSupport::Enabled {
            with_subscriptions: true,
        },
        &["org.matrix.msc4306"],
        vec![root(
            "$theirs:hs.test",
            "@other:hs.test",
            "their question",
            1,
        )],
    )
    .await;
    a.server
        .mock_room_put_thread_subscription()
        .match_room_id(room_id!("!room:hs.test").to_owned())
        .match_thread_id(owned_event_id!("$theirs:hs.test"))
        .ok()
        .expect(1)
        .mount()
        .await;
    a.server
        .mock_room_delete_thread_subscription()
        .match_room_id(room_id!("!room:hs.test").to_owned())
        .match_thread_id(event_id!("$theirs:hs.test").to_owned())
        .ok()
        .expect(1)
        .mount()
        .await;
    let mut seen = Seen::default();
    a.open_list(&mut seen, 1).await;
    let entry = seen.entries.iter().next().expect("one entry").clone();
    assert!(matches!(entry.info.subscription, Subscription::Unknown));
    a.set(entry.thread, true).await.expect("subscribed");
    seen.until(&mut a.events, "the subscribed state", |s| {
        s.infos
            .iter()
            .any(|(t, sub)| *t == entry.thread && matches!(sub, Subscription::Subscribed))
    })
    .await;
    a.set(entry.thread, false).await.expect("unsubscribed");
    seen.until(
        &mut a.events,
        "the unsubscribed state",
        |s| matches!(s.infos.last(), Some((t, Subscription::Unsubscribed)) if *t == entry.thread),
    )
    .await;
    a.threads.stop();
}

/// The open-time command for a thread the account never listed is a no-op
/// and a key no thread has is refused, never a panic.
#[tokio::test(flavor = "multi_thread")]
async fn an_unknown_thread_is_refused() {
    let mut a = account(
        ThreadingSupport::Enabled {
            with_subscriptions: true,
        },
        &["org.matrix.msc4306"],
        Vec::new(),
    )
    .await;
    assert!(matches!(
        a.set(ThreadKey(999), true).await,
        Err(ThreadError::Unknown)
    ));
    let room = a.room;
    let (done, answer) = oneshot::channel();
    a.command(ThreadCommand::Send {
        room,
        thread: ThreadKey(999),
        body: "hello".to_owned(),
        done,
    })
    .await;
    assert!(matches!(answer.await, Ok(Err(ThreadError::NotOpen))));
    a.threads.stop();
}
