// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests of the actor's thread path (`kyubi_matrix::account::threads`)
//! against matrix-sdk's `MatrixMockServer`: the thread list's conversion
//! into kyubi-owned entries, what the core's facts say of each thread, and
//! thread subscriptions (MSC4306), which go to the server only where the
//! account's client was built with them and the server advertises
//! `org.matrix.msc4306`, with the room list's sliding sync asking for the
//! MSC4308 extension in exactly that case; and what a room's main timeline
//! rows carry of their thread. Every identifier is synthetic.

use std::sync::Arc;
use std::time::Duration;

use kyubi_core::thread_rules::{Subscription, UnreadCounts};
use kyubi_matrix::account::actor::{AccountEvent, PageAnswer, page_reply};
use kyubi_matrix::account::read_only::READ_ONLY;
use kyubi_matrix::account::room_settings::{LookupFor, RoomSettingsLookups};
use kyubi_matrix::account::rows::{
    self, Keys, QuoteText, ReplyPreview, RoomKey, RowContent, RowThread, TimelineRow,
};
use kyubi_matrix::account::send_as::{SendAs, SendChecks, Target};
use kyubi_matrix::account::threads::{
    ListUpdate, Paging, Roots, ThreadCommand, ThreadEntry, ThreadError, ThreadEvent, ThreadKey,
    Threads,
};
use kyubi_matrix::storage::{AcctId, FileStore, StoreKey};
use matrix_sdk::ruma::api::client::receipt::create_receipt::v3::ReceiptType;
use matrix_sdk::ruma::events::room::message::RoomMessageEventContentWithoutRelation;
use matrix_sdk::ruma::events::{AnySyncTimelineEvent, AnyTimelineEvent};
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{RoomId, event_id, owned_event_id, room_id, user_id};
use matrix_sdk::test_utils::mocks::{
    MatrixMockServer, RoomMessagesResponseTemplate, RoomRelationsResponseTemplate,
};
use matrix_sdk::{Client, ThreadingSupport};
use matrix_sdk_test::JoinedRoomBuilder;
use matrix_sdk_test::event_factory::EventFactory;
use matrix_sdk_ui::timeline::{TimelineBuilder, TimelineFocus};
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
    /// How many lists were opened.
    opened: usize,
    /// The rooms whose list the actor said could not be loaded.
    failed: Vec<RoomKey>,
    infos: Vec<(ThreadKey, Subscription)>,
}

impl Seen {
    fn drain(&mut self, rx: &mut mpsc::UnboundedReceiver<AccountEvent>) {
        while let Ok(event) = rx.try_recv() {
            match event {
                AccountEvent::Threads(ThreadEvent::List { room, update }) => match update {
                    ListUpdate::Entries(diffs) => {
                        for diff in diffs {
                            diff.apply(&mut self.entries);
                        }
                    }
                    ListUpdate::Paging(paging) => self.paging = Some(paging),
                    ListUpdate::Failed => self.failed.push(room),
                    ListUpdate::Opened => {
                        self.opened += 1;
                        self.paging = None;
                    }
                    ListUpdate::Main(_) => {}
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
    client: Client,
    keys: Keys,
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
    let threads = Threads::new(client.clone(), keys.clone(), tx, key);
    Account {
        server,
        threads,
        events,
        room,
        client,
        keys,
    }
}

impl Account {
    async fn command(&mut self, command: ThreadCommand) {
        self.threads.command(command, |_| None, None).await;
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
    assert_eq!(said(own.latest.as_ref()), Some("a reply"));
    assert!(own.info.participated, "the user started it (TH-2)");
    assert!(!theirs.info.participated);
    assert!(!own.info.mentioned);
    for e in &seen.entries {
        assert!(matches!(e.info.subscription, Subscription::Unavailable));
        assert_eq!(e.info.counts.unread.mentions, 0);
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
    let acct = AcctId::new_random();
    let send = |done| ThreadCommand::Send {
        send_as: SendAs::new(acct),
        target: Target { acct, room },
        room,
        thread: ThreadKey(999),
        body: "hello".into(),
        confirmed: false,
        done,
    };

    // Without the send-as check's permit nothing is sent (SA-7).
    let (done, answer) = oneshot::channel();
    a.command(send(done)).await;
    assert!(matches!(answer.await, Ok(Err(ThreadError::NoPermit))));
    // With it, a thread whose timeline is not open is refused.
    let (done, answer) = oneshot::channel();
    let command = send(done);
    let (send_as, checked, target) = command.send_check().expect("a send");
    let permit = SendChecks::new(acct, None)
        .check(
            &a.client,
            &a.keys,
            send_as,
            checked,
            LookupFor::Thread,
            target,
        )
        .await
        .expect("the account's own send in its joined room");
    let send = Some((
        permit,
        RoomMessageEventContentWithoutRelation::text_plain("hello").into(),
    ));
    a.threads.command(command, |_| None, send).await;
    assert!(matches!(answer.await, Ok(Err(ThreadError::NotOpen))));
    a.threads.stop();
}

/// A thread reply as sync delivers it.
fn reply(id: &str, root: &str, sender: &str, body: &str) -> serde_json::Value {
    json!({
        "type": "m.room.message",
        "event_id": id,
        "sender": sender,
        "origin_server_ts": 1_700_000_100_000_u64,
        "content": {
            "msgtype": "m.text",
            "body": body,
            "m.relates_to": { "rel_type": "m.thread", "event_id": root },
        },
    })
}

/// The rows of a timeline's items, as the main timeline's forwarder
/// converts them: `rows::row`, then the thread part from `roots`.
async fn main_rows(
    keys: &Keys,
    room: RoomKey,
    room_id: &RoomId,
    timeline: &matrix_sdk_ui::timeline::Timeline,
    roots: &Roots,
) -> Vec<TimelineRow> {
    timeline
        .items()
        .await
        .iter()
        .map(|item| {
            let mut row = rows::row(keys, room, 0, item, None);
            roots.attach(room_id, item, &mut row);
            row
        })
        .collect()
}

/// What a thread's latest reply says, as plain text.
fn said(latest: Option<&ReplyPreview>) -> Option<&str> {
    match latest?.text.as_ref()? {
        QuoteText::Said(text) => Some(text),
        _ => None,
    }
}

fn body_of(row: &TimelineRow) -> Option<&str> {
    match &row.content {
        RowContent::Message { body, .. } => Some(body),
        _ => None,
    }
}

/// In a room's main timeline a thread root's row carries matrix-sdk-ui's
/// thread summary (reply count, latest reply) and, where the timeline
/// hides thread replies, the thread's facts for the core's `thread_badge`;
/// an inline reply carries its thread. Both name the thread by the key the
/// thread list gives it. Where the timeline shows replies inline (the
/// module is off) no facts are read.
#[tokio::test(flavor = "multi_thread")]
async fn main_timeline_rows_carry_their_thread() {
    let server = MatrixMockServer::new().await;
    let client = client(
        &server,
        ThreadingSupport::Enabled {
            with_subscriptions: false,
        },
        &[],
    )
    .await;
    let room_id = room_id!("!room:hs.test");
    let root_event = root("$root:hs.test", "@other:hs.test", "their question", 1);
    let reply_event = reply(
        "$reply:hs.test",
        "$root:hs.test",
        "@other:hs.test",
        "a reply",
    );
    let sdk_room = server
        .sync_room(
            &client,
            JoinedRoomBuilder::new(room_id)
                .add_timeline_event(
                    serde_json::from_value::<Raw<AnySyncTimelineEvent>>(root_event.clone())
                        .expect("raw"),
                )
                .add_timeline_event(
                    serde_json::from_value::<Raw<AnySyncTimelineEvent>>(reply_event).expect("raw"),
                ),
        )
        .await;
    server
        .mock_room_threads()
        .ok(vec![serde_json::from_value(root_event).expect("raw")], None)
        .mount()
        .await;
    let keys = Keys::default();
    let room = keys.room(room_id);
    let (tx, mut events) = mpsc::unbounded_channel();
    let dir = std::env::temp_dir().join(format!("kyubi-roots-{}", AcctId::new_random()));
    let store = FileStore::new(&dir).expect("a fixture store");
    let key = Arc::new(StoreKey::create(&store, AcctId::new_random()).expect("a store key"));
    let mut threads = Threads::new(client, keys.clone(), tx, key);
    // Replies inline: the module is off, so roots carry no facts.
    let inline = threads.roots();
    assert!(!inline.reads_facts());
    threads
        .command(ThreadCommand::HideThreaded { hide: true }, |_| None, None)
        .await;
    let roots = threads.roots();
    assert!(roots.reads_facts());
    // Inline, so the reply has a row of its own to carry its thread.
    let timeline = TimelineBuilder::new(&sdk_room)
        .with_focus(TimelineFocus::Live {
            hide_threaded_events: false,
        })
        .build()
        .await
        .expect("a timeline");
    let mut summarised = false;
    for _ in 0..200 {
        summarised = timeline.items().await.iter().any(|i| {
            i.as_event()
                .is_some_and(|e| e.content().thread_summary().is_some())
        });
        if summarised {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(summarised, "the root carries a thread summary");
    let items = timeline.items().await;
    assert!(!inline.refresh(&sdk_room, &items, true).await);
    assert!(roots.refresh(&sdk_room, &items, true).await, "facts read");
    assert!(
        !roots.refresh(&sdk_room, &items, false).await,
        "read roots are not read again"
    );

    let shown = main_rows(&keys, room, room_id, &timeline, &roots).await;
    let root_row = shown
        .iter()
        .find(|r| body_of(r) == Some("their question"))
        .expect("the root's row");
    let summary = match &root_row.thread {
        Some(RowThread::Root(s)) => Some(Arc::clone(s)),
        _ => None,
    }
    .expect("the root's row carries its summary");
    assert!(summary.replies >= 1);
    if summary.latest.is_some() {
        assert_eq!(said(summary.latest.as_ref()), Some("a reply"));
    }
    let info = summary.info.expect("the facts were read");
    assert!(matches!(info.subscription, Subscription::Unavailable));
    assert!(!info.participated, "someone else started it");
    let reply_row = shown
        .iter()
        .find(|r| body_of(r) == Some("a reply"))
        .expect("the inline reply's row");
    assert_eq!(
        reply_row.thread,
        Some(RowThread::Reply {
            thread: summary.thread
        })
    );
    assert!(
        shown
            .iter()
            .filter(|r| body_of(r).is_some_and(|b| b != "their question" && b != "a reply"))
            .all(|r| r.thread.is_none())
    );
    // Without facts the same root still carries its summary.
    let plain = main_rows(&keys, room, room_id, &timeline, &inline).await;
    let plain_root = plain
        .iter()
        .find(|r| body_of(r) == Some("their question"))
        .expect("the root's row");
    assert!(matches!(&plain_root.thread, Some(RowThread::Root(s)) if s.info.is_none()));

    // The thread list names the same thread.
    threads
        .command(ThreadCommand::OpenList { room }, |_| None, None)
        .await;
    let mut seen = Seen::default();
    seen.until(&mut events, "the thread list", |s| s.entries.len() == 1)
        .await;
    assert_eq!(seen.entries[0].thread, summary.thread);
    threads.stop();
    let _removed = std::fs::remove_dir_all(dir);
}

/// The list of a room the account does not have is answered: it could not
/// be loaded, and nothing is asked of the server, so a move that waits for
/// it ends (bug B324).
#[tokio::test(flavor = "multi_thread")]
async fn an_unknown_rooms_list_fails() {
    let mut a = account(
        ThreadingSupport::Enabled {
            with_subscriptions: false,
        },
        &[],
        Vec::new(),
    )
    .await;
    let gone = a.keys.room(room_id!("!gone:hs.test"));
    a.command(ThreadCommand::OpenList { room: gone }).await;
    let mut seen = Seen::default();
    seen.until(&mut a.events, "the failure", |s| s.failed == [gone])
        .await;
    assert_eq!(seen.paging, None, "no page started");
}

/// A root shows how many replies the account holds, also where the SDK's
/// own count is 0: opening a thread registers it in the event cache with
/// no replies counted, and replies that come by reading back in the room
/// leave that count as it is (B212).
#[tokio::test(flavor = "multi_thread")]
async fn a_root_counts_the_replies_read_back_after_its_thread_was_opened() {
    let server = MatrixMockServer::new().await;
    let client = client(
        &server,
        ThreadingSupport::Enabled {
            with_subscriptions: false,
        },
        &[],
    )
    .await;
    let room_id = room_id!("!room:hs.test");
    let raw = |event: serde_json::Value| serde_json::from_value(event).expect("raw");
    let sdk_room = server
        .sync_room(
            &client,
            JoinedRoomBuilder::new(room_id)
                .set_timeline_limited()
                .set_timeline_prev_batch("before")
                .add_timeline_event(
                    EventFactory::new()
                        .sender(user_id!("@other:hs.test"))
                        .text_msg("the newest"),
                ),
        )
        .await;
    let replies = ["$reply:hs.test", "$second:hs.test", "$first:hs.test"]
        .map(|id| reply(id, "$root:hs.test", "@other:hs.test", "a reply"));
    let question = root("$root:hs.test", "@other:hs.test", "their question", 3);
    server
        .mock_room_messages()
        .ok(RoomMessagesResponseTemplate::default().events(
            replies
                .into_iter()
                .chain([question])
                .map(raw)
                .collect::<Vec<Raw<AnyTimelineEvent>>>(),
        ))
        .mount()
        .await;
    let opened = TimelineBuilder::new(&sdk_room)
        .with_focus(TimelineFocus::Thread {
            thread_id: owned_event_id!("$root:hs.test"),
        })
        .build()
        .await
        .expect("the thread's timeline");
    drop(opened);
    let keys = Keys::default();
    let room = keys.room(room_id);
    let (tx, _events) = mpsc::unbounded_channel();
    let dir = std::env::temp_dir().join(format!("kyubi-reply-count-{}", AcctId::new_random()));
    let store = FileStore::new(&dir).expect("a fixture store");
    let key = Arc::new(StoreKey::create(&store, AcctId::new_random()).expect("a store key"));
    let mut threads = Threads::new(client, keys.clone(), tx, key);
    threads
        .command(ThreadCommand::HideThreaded { hide: true }, |_| None, None)
        .await;
    let roots = threads.roots();
    let timeline = TimelineBuilder::new(&sdk_room)
        .with_focus(TimelineFocus::Live {
            hide_threaded_events: true,
        })
        .build()
        .await
        .expect("a timeline");
    timeline.paginate_backwards(20).await.expect("read back");
    let mut shown_root = false;
    for _ in 0..200 {
        let items = timeline.items().await;
        roots.refresh(&sdk_room, &items, true).await;
        shown_root = items.iter().any(|i| {
            i.as_event()
                .is_some_and(|e| e.content().thread_summary().is_some())
        });
        if shown_root {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(shown_root, "the root is read back");
    let shown = main_rows(&keys, room, room_id, &timeline, &roots).await;
    let replies = shown.iter().find_map(|r| match &r.thread {
        Some(RowThread::Root(summary)) => Some(summary.replies),
        _ => None,
    });
    assert_eq!(replies, Some(3));
    threads.stop();
    let _removed = std::fs::remove_dir_all(dir);
}

/// A root that comes from the account's store, which keeps nothing of what
/// the homeserver said of its thread, still shows the thread, from the
/// replies the account holds (B611); a message without one shows none.
#[tokio::test(flavor = "multi_thread")]
async fn a_root_without_its_summary_shows_the_replies_held() {
    let server = MatrixMockServer::new().await;
    let client = client(
        &server,
        ThreadingSupport::Enabled {
            with_subscriptions: false,
        },
        &[],
    )
    .await;
    let room_id = room_id!("!room:hs.test");
    let other = user_id!("@other:hs.test");
    let sdk_room = server
        .sync_room(
            &client,
            JoinedRoomBuilder::new(room_id)
                .set_timeline_limited()
                .set_timeline_prev_batch("before")
                .add_timeline_event(EventFactory::new().sender(other).text_msg("the newest")),
        )
        .await;
    let mut question = root("$root:hs.test", "@other:hs.test", "their question", 2);
    question
        .as_object_mut()
        .expect("an event")
        .remove("unsigned");
    let mut newest = reply("$second:hs.test", "$root:hs.test", OWN, "the last word");
    newest["content"]["format"] = serde_json::json!("org.matrix.custom.html");
    newest["content"]["formatted_body"] = serde_json::json!("<p>the <b>last</b></p>\n<p>word</p>");
    newest["origin_server_ts"] = serde_json::json!(1_900_000_000_000_u64);
    let first = reply(
        "$first:hs.test",
        "$root:hs.test",
        "@other:hs.test",
        "a word",
    );
    server
        .mock_room_messages()
        .ok(RoomMessagesResponseTemplate::default().events(
            [newest, first, question]
                .map(|event| serde_json::from_value(event).expect("raw"))
                .into_iter()
                .collect::<Vec<Raw<AnyTimelineEvent>>>(),
        ))
        .mount()
        .await;
    let keys = Keys::default();
    let room = keys.room(room_id);
    let (tx, _events) = mpsc::unbounded_channel();
    let dir = std::env::temp_dir().join(format!("kyubi-held-{}", AcctId::new_random()));
    let store = FileStore::new(&dir).expect("a fixture store");
    let key = Arc::new(StoreKey::create(&store, AcctId::new_random()).expect("a store key"));
    let mut threads = Threads::new(client, keys.clone(), tx, key);
    threads
        .command(ThreadCommand::HideThreaded { hide: true }, |_| None, None)
        .await;
    let roots = threads.roots();
    let timeline = TimelineBuilder::new(&sdk_room)
        .with_focus(TimelineFocus::Live {
            hide_threaded_events: true,
        })
        .build()
        .await
        .expect("a timeline");
    timeline.paginate_backwards(20).await.expect("read back");
    let mut told = None;
    for _ in 0..200 {
        let items = timeline.items().await;
        roots.refresh(&sdk_room, &items, false).await;
        let root = items.iter().find_map(|i| {
            i.as_event()
                .filter(|e| e.event_id().is_some_and(|id| id == "$root:hs.test"))
        });
        if let Some(root) = root {
            told = Some(root.content().thread_summary().is_some());
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert_eq!(told, Some(false), "the SDK knows of no thread");
    let shown = main_rows(&keys, room, room_id, &timeline, &roots).await;
    let of = |text: &str| {
        shown
            .iter()
            .find(|r| body_of(r) == Some(text))
            .and_then(|r| r.thread.clone())
    };
    let Some(RowThread::Root(summary)) = of("their question") else {
        panic!("the root shows its thread");
    };
    assert_eq!(summary.replies, 2);
    let latest = summary.latest.as_ref();
    assert!(latest.is_some_and(|latest| latest.sender_name == OWN && latest.named_by_id));
    let Some(QuoteText::Line(runs)) = latest.and_then(|latest| latest.text.as_ref()) else {
        panic!("a formatted reply is a formatted line");
    };
    let line: String = runs.iter().map(|run| &*run.text).collect();
    assert_eq!(line, "the last word");
    assert!(summary.info.expect("its facts").participated);
    assert_eq!(of("the newest"), None);
    threads.stop();
    let _removed = std::fs::remove_dir_all(dir);
}

/// A poll that roots a thread is a row a module's renderer draws
/// (`RowContent::Typed`), and it carries its thread summary as a message
/// root does, so the timeline panel draws its thread part under it.
#[tokio::test(flavor = "multi_thread")]
async fn a_poll_that_roots_a_thread_carries_its_summary() {
    let server = MatrixMockServer::new().await;
    let client = client(
        &server,
        ThreadingSupport::Enabled {
            with_subscriptions: false,
        },
        &[],
    )
    .await;
    let room_id = room_id!("!room:hs.test");
    let mut poll = root("$poll:hs.test", "@other:hs.test", "unused", 1);
    poll["type"] = json!("org.matrix.msc3381.poll.start");
    poll["content"] = json!({
        "org.matrix.msc3381.poll.start": {
            "question": { "org.matrix.msc1767.text": "Lunch?" },
            "kind": "org.matrix.msc3381.poll.disclosed",
            "max_selections": 1,
            "answers": [
                { "id": "a", "org.matrix.msc1767.text": "Pizza" },
                { "id": "b", "org.matrix.msc1767.text": "Soup" },
            ],
        },
    });
    let reply_event = reply(
        "$reply:hs.test",
        "$poll:hs.test",
        "@other:hs.test",
        "a reply",
    );
    let sdk_room = server
        .sync_room(
            &client,
            JoinedRoomBuilder::new(room_id)
                .add_timeline_event(
                    serde_json::from_value::<Raw<AnySyncTimelineEvent>>(poll).expect("raw"),
                )
                .add_timeline_event(
                    serde_json::from_value::<Raw<AnySyncTimelineEvent>>(reply_event).expect("raw"),
                ),
        )
        .await;
    let keys = Keys::default();
    let room = keys.room(room_id);
    let (tx, _events) = mpsc::unbounded_channel();
    let dir = std::env::temp_dir().join(format!("kyubi-poll-root-{}", AcctId::new_random()));
    let store = FileStore::new(&dir).expect("a fixture store");
    let key = Arc::new(StoreKey::create(&store, AcctId::new_random()).expect("a store key"));
    let mut threads = Threads::new(client, keys.clone(), tx, key);
    let roots = threads.roots();
    let timeline = TimelineBuilder::new(&sdk_room)
        .with_focus(TimelineFocus::Live {
            hide_threaded_events: false,
        })
        .build()
        .await
        .expect("a timeline");
    let mut summarised = false;
    for _ in 0..200 {
        summarised = timeline.items().await.iter().any(|i| {
            i.as_event()
                .is_some_and(|e| e.content().thread_summary().is_some())
        });
        if summarised {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(summarised, "the poll carries a thread summary");
    let shown = main_rows(&keys, room, room_id, &timeline, &roots).await;
    let poll_row = shown
        .iter()
        .find(|r| matches!(r.content, RowContent::Typed { .. }))
        .expect("the poll's row");
    assert!(
        poll_row.content.is_dispatched(),
        "a module's renderer draws it"
    );
    assert!(
        matches!(&poll_row.thread, Some(RowThread::Root(summary)) if summary.replies >= 1),
        "the poll's row carries its thread summary: {:?}",
        poll_row.thread
    );
    threads.stop();
    let _removed = std::fs::remove_dir_all(dir);
}

/// With threads off (a client without threading support) a root that
/// arrived with no bundled thread relation still gets its summary when a
/// reply arrives later, so the inline reply's "in thread" link finds its
/// root among the rows: matrix-sdk 0.20.0's event cache keeps thread
/// summaries whatever the threading support, which feeds its read-receipt
/// counting alone.
#[tokio::test(flavor = "multi_thread")]
async fn without_threading_support_a_later_reply_summarises_its_root() {
    let server = MatrixMockServer::new().await;
    let client = client(&server, ThreadingSupport::Disabled, &[]).await;
    let room_id = room_id!("!room:hs.test");
    let plain_root = json!({
        "type": "m.room.message",
        "event_id": "$root:hs.test",
        "sender": "@other:hs.test",
        "origin_server_ts": 1_700_000_000_000_u64,
        "content": { "msgtype": "m.text", "body": "their question" },
    });
    let sdk_room = server
        .sync_room(
            &client,
            JoinedRoomBuilder::new(room_id).add_timeline_event(
                serde_json::from_value::<Raw<AnySyncTimelineEvent>>(plain_root).expect("raw"),
            ),
        )
        .await;
    let keys = Keys::default();
    let room = keys.room(room_id);
    let (tx, _events) = mpsc::unbounded_channel();
    let dir = std::env::temp_dir().join(format!("kyubi-roots-{}", AcctId::new_random()));
    let store = FileStore::new(&dir).expect("a fixture store");
    let key = Arc::new(StoreKey::create(&store, AcctId::new_random()).expect("a store key"));
    let threads = Threads::new(client.clone(), keys.clone(), tx, key);
    let roots = threads.roots();
    assert!(!roots.reads_facts(), "the module is off");
    let timeline = TimelineBuilder::new(&sdk_room)
        .with_focus(TimelineFocus::Live {
            hide_threaded_events: false,
        })
        .build()
        .await
        .expect("a timeline");
    server
        .sync_room(
            &client,
            JoinedRoomBuilder::new(room_id).add_timeline_event(
                serde_json::from_value::<Raw<AnySyncTimelineEvent>>(reply(
                    "$reply:hs.test",
                    "$root:hs.test",
                    "@other:hs.test",
                    "a reply",
                ))
                .expect("raw"),
            ),
        )
        .await;
    let mut shown = Vec::new();
    for _ in 0..200 {
        shown = main_rows(&keys, room, room_id, &timeline, &roots).await;
        if shown
            .iter()
            .any(|r| matches!(&r.thread, Some(RowThread::Root(s)) if s.replies >= 1))
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    let root = shown
        .iter()
        .find(|r| body_of(r) == Some("their question"))
        .and_then(|r| match &r.thread {
            Some(RowThread::Root(s)) => Some(Arc::clone(s)),
            _ => None,
        })
        .expect("the root's row carries its summary once the reply arrives");
    assert!(root.replies >= 1);
    assert!(root.info.is_none(), "no facts with the module off");
    let reply_row = shown
        .iter()
        .find(|r| body_of(r) == Some("a reply"))
        .expect("the inline reply's row");
    assert_eq!(
        reply_row.thread,
        Some(RowThread::Reply {
            thread: root.thread
        })
    );
    let _removed = std::fs::remove_dir_all(dir);
}

/// The JSON body of the first sliding-sync request `server` received.
async fn first_sliding_sync(server: &MatrixMockServer) -> Option<serde_json::Value> {
    server
        .server()
        .received_requests()
        .await
        .unwrap_or_default()
        .iter()
        .find(|r| r.url.path().ends_with("simplified_msc3575/sync"))
        .and_then(|r| serde_json::from_slice(&r.body).ok())
}

/// MSC4308 through the SDK path the actor's sync uses: the room list's
/// sliding sync asks for the thread subscriptions extension where the
/// account's client was built with subscriptions and the server
/// advertises `org.matrix.msc4306`, and in no other case.
#[tokio::test(flavor = "multi_thread")]
async fn the_sync_asks_for_thread_subscriptions_exactly_where_they_are_on() {
    let on = ThreadingSupport::Enabled {
        with_subscriptions: true,
    };
    let off = ThreadingSupport::Enabled {
        with_subscriptions: false,
    };
    let cases: [(ThreadingSupport, &[&'static str], bool); 4] = [
        (on, &["org.matrix.msc4306"], true),
        (off, &["org.matrix.msc4306"], false),
        (on, &[], false),
        (ThreadingSupport::Disabled, &["org.matrix.msc4306"], false),
    ];
    for (threading, flags, asked) in cases {
        let server = MatrixMockServer::new().await;
        let client = client(&server, threading, flags).await;
        server
            .mock_sliding_sync()
            .ok_json(json!({ "pos": "0" }))
            .mount()
            .await;
        let service = matrix_sdk_ui::room_list_service::RoomListService::new(client)
            .await
            .expect("the room list service");
        let sync = service.sync();
        let mut sync = std::pin::pin!(sync);
        let _first = tokio::time::timeout(
            Duration::from_secs(10),
            futures_util::StreamExt::next(&mut sync),
        )
        .await;
        let body = first_sliding_sync(&server)
            .await
            .expect("a sliding-sync request");
        let extension = body["extensions"]["io.element.msc4308.thread_subscriptions"]["enabled"]
            .as_bool()
            == Some(true);
        assert_eq!(
            extension, asked,
            "threading {threading:?} with flags {flags:?}"
        );
    }
}

/// The root an open thread's `ThreadEvent::Info` names, once one does,
/// or `None` when none came within ten seconds. The other events are
/// dropped.
async fn info_root(
    events: &mut mpsc::UnboundedReceiver<AccountEvent>,
    thread: ThreadKey,
) -> Option<(String, String)> {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    loop {
        let event = tokio::time::timeout_at(deadline, events.recv())
            .await
            .ok()??;
        if let AccountEvent::Threads(ThreadEvent::Info {
            thread: t,
            root: Some(root),
            ..
        }) = event
            && t == thread
        {
            return Some((root.0.name, root.1));
        }
    }
}

/// The unread counts of `thread` as the actor said them last.
fn info_counts(
    events: &mut mpsc::UnboundedReceiver<AccountEvent>,
    thread: ThreadKey,
) -> Option<UnreadCounts> {
    let mut last = None;
    while let Ok(event) = events.try_recv() {
        if let AccountEvent::Threads(ThreadEvent::Info {
            thread: t, info, ..
        }) = event
            && t == thread
        {
            last = Some(info.counts.unread);
        }
    }
    last
}

/// A thread opened, closed and opened again names its root both times
/// (TODO.md, "Threads: the rest of the module": a thread panel that the
/// unread move filled, for a thread that had been open before, showed no
/// root). The root comes from the thread timeline's items: the first open
/// pages back through `/relations` to the thread's start, where the SDK
/// fetches the root (`/event`) into the thread's cache; the second starts
/// from that cache.
#[tokio::test(flavor = "multi_thread")]
async fn a_reopened_thread_names_its_root_again() {
    Box::pin(reopened_root(None)).await;
}

/// As above, with a reply to the thread coming by sync while it is closed,
/// as `peer-a`'s reply comes in the GUI test the TODO item names: the
/// reply joins the thread's cache, which the second open starts from.
#[tokio::test(flavor = "multi_thread")]
async fn a_thread_reopened_after_a_synced_reply_names_its_root_again() {
    Box::pin(reopened_root(Some(
        JoinedRoomBuilder::new(room_id!("!room:hs.test")).add_timeline_event(later_reply()),
    )))
    .await;
}

/// As above, with the sync that brings the reply reporting a gap (a
/// limited timeline), after which the SDK may hold the thread's cache
/// anew.
#[tokio::test(flavor = "multi_thread")]
async fn a_thread_reopened_after_a_sync_gap_names_its_root_again() {
    Box::pin(reopened_root(Some(
        JoinedRoomBuilder::new(room_id!("!room:hs.test"))
            .add_timeline_event(later_reply())
            .set_timeline_limited()
            .set_timeline_prev_batch("gap"),
    )))
    .await;
}

/// As above, with the sync carrying a previous-batch token but no gap: the
/// thread's cache records a gap before the reply whenever a token comes,
/// and only a limited timeline unloads all but its last chunk.
#[tokio::test(flavor = "multi_thread")]
async fn a_thread_reopened_after_a_sync_with_a_token_names_its_root_again() {
    Box::pin(reopened_root(Some(
        JoinedRoomBuilder::new(room_id!("!room:hs.test"))
            .add_timeline_event(later_reply())
            .set_timeline_prev_batch("token"),
    )))
    .await;
}

/// A second reply to `$root:hs.test`, for a sync.
fn later_reply() -> Raw<AnySyncTimelineEvent> {
    serde_json::from_value(reply(
        "$later:hs.test",
        "$root:hs.test",
        "@other:hs.test",
        "a later reply",
    ))
    .expect("a raw reply")
}

/// The texts of thread `thread`'s rows, oldest first, once `done` holds for
/// them, by applying the diffs `events` brings to `rows`; what they were
/// after ten seconds when it never does.
async fn thread_rows(
    events: &mut mpsc::UnboundedReceiver<AccountEvent>,
    rows: &mut eyeball_im::Vector<TimelineRow>,
    thread: ThreadKey,
    done: impl Fn(&[&str]) -> bool,
) -> Vec<String> {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    loop {
        let texts: Vec<&str> = rows.iter().filter_map(body_of).collect();
        if done(&texts) {
            return texts.into_iter().map(str::to_owned).collect();
        }
        match tokio::time::timeout_at(deadline, events.recv()).await {
            Ok(Some(AccountEvent::Threads(ThreadEvent::Timeline {
                thread: t, diffs, ..
            }))) if t == thread => {
                for diff in diffs {
                    diff.apply(rows);
                }
            }
            Ok(Some(_)) => {}
            Ok(None) | Err(_) => return texts.into_iter().map(str::to_owned).collect(),
        }
    }
}

/// Asks for one more page of `thread`, and gives the answer.
async fn page(account: &mut Account, thread: ThreadKey) -> PageAnswer {
    let (done, answer) = page_reply();
    let room = account.room;
    account
        .command(ThreadCommand::Page { room, thread, done })
        .await;
    answer.await.expect("answered")
}

/// A thread of 45 replies opens with its 30 newest, and a page brings the
/// other 15 and the root, in their order, and says that it reached the
/// thread's start (B616: nothing loaded them). At the start another page
/// asks the server for nothing. A thread that is not open answers that it
/// failed.
#[tokio::test(flavor = "multi_thread")]
async fn a_long_threads_older_replies_load_by_the_page() {
    Box::pin(tokio::task::unconstrained(long_thread())).await;
}

/// The body of [`a_long_threads_older_replies_load_by_the_page`].
async fn long_thread() {
    let (mut account, thread) = listed_thread(45).await;
    assert_eq!(page(&mut account, thread).await, PageAnswer::Failed);

    // The server gives the replies newest first, 30 and then 15.
    account
        .server
        .mock_room_relations()
        .match_target_event(owned_event_id!("$root:hs.test"))
        .match_from("older")
        .ok(RoomRelationsResponseTemplate::default().events(numbered(1..=15)))
        .mount()
        .await;
    account
        .server
        .mock_room_relations()
        .match_target_event(owned_event_id!("$root:hs.test"))
        .match_limit(30)
        .ok(RoomRelationsResponseTemplate::default()
            .events(numbered(16..=45))
            .next_batch("older"))
        .mount()
        .await;

    let texts = |from: u32| -> Vec<String> { (from..=45).map(|n| format!("reply {n}")).collect() };
    let mut rows = eyeball_im::Vector::new();
    let room = account.room;
    account.command(ThreadCommand::Open { room, thread }).await;
    let first = thread_rows(&mut account.events, &mut rows, thread, |t| t.len() >= 30).await;
    assert_eq!(first, texts(16), "the 30 newest");

    assert_eq!(
        page(&mut account, thread).await,
        PageAnswer::Loaded {
            reached_start: true
        }
    );
    let all = thread_rows(&mut account.events, &mut rows, thread, |t| t.len() >= 46).await;
    assert_eq!(all[0], "the start");
    assert_eq!(all[1..], texts(1), "every reply, oldest first");

    let asked = account.requests("GET", "/relations/").await;
    assert_eq!(asked, 2, "one request a page");
    assert_eq!(
        page(&mut account, thread).await,
        PageAnswer::Loaded {
            reached_start: true
        }
    );
    assert_eq!(account.requests("GET", "/relations/").await, asked);
}

/// The replies `numbers` to `$root:hs.test`, newest first, as the server
/// gives them.
fn numbered(numbers: std::ops::RangeInclusive<u32>) -> Vec<Raw<AnyTimelineEvent>> {
    numbers
        .rev()
        .map(|n| {
            let mut event = numbered_reply(n);
            event["room_id"] = json!("!room:hs.test");
            serde_json::from_value(event).expect("a raw reply")
        })
        .collect()
}

/// Reply `n` to `$root:hs.test`.
fn numbered_reply(n: u32) -> serde_json::Value {
    reply(
        &format!("$reply{n}:hs.test"),
        "$root:hs.test",
        "@other:hs.test",
        &format!("reply {n}"),
    )
}

/// Reply `n` as a sync brings it.
fn synced(n: u32) -> Raw<AnySyncTimelineEvent> {
    serde_json::from_value(numbered_reply(n)).expect("a raw reply")
}

/// An account whose room's list holds the thread of `$root:hs.test`, which
/// the server gives when asked for it, and that thread.
async fn listed_thread(replies: u64) -> (Account, ThreadKey) {
    let mut account = account(
        ThreadingSupport::Enabled {
            with_subscriptions: false,
        },
        &[],
        vec![root(
            "$root:hs.test",
            "@other:hs.test",
            "the start",
            replies,
        )],
    )
    .await;
    let mut seen = Seen::default();
    account.open_list(&mut seen, 1).await;
    account
        .server
        .mock_room_event()
        .match_event_id()
        .ok(EventFactory::new()
            .room(room_id!("!room:hs.test"))
            .sender(user_id!("@other:hs.test"))
            .text_msg("the start")
            .event_id(event_id!("$root:hs.test"))
            .into())
        .mount()
        .await;
    (account, seen.entries[0].thread)
}

/// The replies that came by sync, each with a token before it, leave a gap
/// each in the thread's cache. One page is one request, not one for each
/// of them in a row, and says that the start is not reached.
#[tokio::test(flavor = "multi_thread")]
async fn one_page_is_one_request() {
    Box::pin(tokio::task::unconstrained(gaps())).await;
}

/// The body of [`one_page_is_one_request`].
async fn gaps() {
    let (mut account, thread) = listed_thread(50).await;
    account
        .server
        .mock_room_relations()
        .match_target_event(owned_event_id!("$root:hs.test"))
        .match_limit(30)
        .ok(RoomRelationsResponseTemplate::default()
            .events(numbered(11..=40))
            .next_batch("older"))
        .mount()
        .await;
    // Whatever token a page starts from, the server has these before it.
    account
        .server
        .mock_room_relations()
        .match_target_event(owned_event_id!("$root:hs.test"))
        .match_limit(20)
        .ok(RoomRelationsResponseTemplate::default()
            .events(numbered(21..=40))
            .next_batch("older still"))
        .mount()
        .await;
    let mut rows = eyeball_im::Vector::new();
    let room = account.room;
    account.command(ThreadCommand::Open { room, thread }).await;
    for n in 41..=50 {
        let sync = JoinedRoomBuilder::new(room_id!("!room:hs.test"))
            .add_timeline_event(synced(n))
            .set_timeline_prev_batch(format!("before {n}"));
        account.server.sync_room(&account.client, sync).await;
    }
    let held = thread_rows(&mut account.events, &mut rows, thread, |t| t.len() >= 40).await;
    assert_eq!(held.len(), 40, "thirty at the start and ten by sync");

    let before = account.requests("GET", "/relations/").await;
    assert_eq!(
        page(&mut account, thread).await,
        PageAnswer::Loaded {
            reached_start: false
        }
    );
    assert_eq!(account.requests("GET", "/relations/").await, before + 1);
}

/// The 35 newest of a thread's 50 replies came by sync without a token,
/// so the thread's cache holds neither a gap nor the root. The server's 30
/// newest add nothing, which the SDK takes for the start: the first
/// messages are loaded all the same.
#[tokio::test(flavor = "multi_thread")]
async fn replies_held_from_syncs_do_not_hide_the_older_ones() {
    Box::pin(tokio::task::unconstrained(all_held())).await;
}

/// The body of [`replies_held_from_syncs_do_not_hide_the_older_ones`].
async fn all_held() {
    let (mut account, thread) = listed_thread(50).await;
    let mut sync = JoinedRoomBuilder::new(room_id!("!room:hs.test"));
    for n in 16..=50 {
        sync = sync.add_timeline_event(synced(n));
    }
    account.server.sync_room(&account.client, sync).await;
    account
        .server
        .mock_room_relations()
        .match_target_event(owned_event_id!("$root:hs.test"))
        .match_limit(30)
        .ok(RoomRelationsResponseTemplate::default()
            .events(numbered(21..=50))
            .next_batch("older"))
        .mount()
        .await;
    account
        .server
        .mock_room_relations()
        .match_target_event(owned_event_id!("$root:hs.test"))
        .match_limit(65)
        .ok(RoomRelationsResponseTemplate::default().events(numbered(1..=50)))
        .mount()
        .await;
    let mut rows = eyeball_im::Vector::new();
    let room = account.room;
    account.command(ThreadCommand::Open { room, thread }).await;
    let all = thread_rows(&mut account.events, &mut rows, thread, |t| t.len() >= 51).await;
    let mut want = vec!["the start".to_owned()];
    want.extend((1..=50).map(|n| format!("reply {n}")));
    assert_eq!(all, want);
    assert_eq!(
        page(&mut account, thread).await,
        PageAnswer::Loaded {
            reached_start: true
        }
    );
}

/// Opens the one listed thread, closes it, syncs `between` if given, opens
/// it again, and asks that both opens name the root.
///
/// Unconstrained, or a mock dropped by `sync_room` can wait for ever: its
/// lock is not served in a poll that has used tokio's budget up.
async fn reopened_root(between: Option<JoinedRoomBuilder>) {
    Box::pin(tokio::task::unconstrained(reopen(between))).await;
}

/// The body of [`reopened_root`].
async fn reopen(between: Option<JoinedRoomBuilder>) {
    let mut account = account(
        ThreadingSupport::Enabled {
            with_subscriptions: false,
        },
        &[],
        vec![root("$root:hs.test", "@other:hs.test", "their question", 1)],
    )
    .await;
    let mut seen = Seen::default();
    account.open_list(&mut seen, 1).await;
    let thread = seen.entries[0].thread;
    let mut reply_event = reply(
        "$reply:hs.test",
        "$root:hs.test",
        "@other:hs.test",
        "a reply",
    );
    reply_event["room_id"] = json!("!room:hs.test");
    let reply_raw =
        serde_json::from_value::<Raw<AnyTimelineEvent>>(reply_event).expect("a raw reply");
    account
        .server
        .mock_room_relations()
        .match_target_event(owned_event_id!("$root:hs.test"))
        .ok(RoomRelationsResponseTemplate::default().events(vec![reply_raw]))
        .mount()
        .await;
    account
        .server
        .mock_room_event()
        .match_event_id()
        .ok(EventFactory::new()
            .room(room_id!("!room:hs.test"))
            .sender(user_id!("@other:hs.test"))
            .text_msg("their question")
            .event_id(event_id!("$root:hs.test"))
            .into())
        .mount()
        .await;
    let room = account.room;

    account.command(ThreadCommand::Open { room, thread }).await;
    let first = info_root(&mut account.events, thread).await;
    assert_eq!(
        first.map(|(_, text)| text).as_deref(),
        Some("their question"),
        "the first open names the root"
    );

    account.command(ThreadCommand::Close { room, thread }).await;
    if let Some(sync) = between {
        account.server.sync_room(&account.client, sync).await;
    }
    account.command(ThreadCommand::Open { room, thread }).await;
    let again = info_root(&mut account.events, thread).await;
    let fetched = account.requests("GET", "/event/").await;
    let pages = account.requests("GET", "/relations/").await;
    assert_eq!(
        again.map(|(_, text)| text).as_deref(),
        Some("their question"),
        "the second open names the root too ({fetched} root fetches, {pages} relations pages)"
    );
    account.threads.stop();
}

/// What a thread's receipt is under a settings route that answers
/// `privacy.activity.read_receipts` as `public` says from the lookup's room and
/// whether it is for a thread: the receipt's type and the thread it names.
async fn thread_receipt(
    public: impl Fn(Option<&RoomId>, bool) -> bool + Send + 'static,
) -> (String, serde_json::Value) {
    let mut account = account(
        ThreadingSupport::Enabled {
            with_subscriptions: false,
        },
        &[],
        vec![root("$root:hs.test", "@other:hs.test", "their question", 1)],
    )
    .await;
    let mut reply_event = reply(
        "$reply:hs.test",
        "$root:hs.test",
        "@other:hs.test",
        "a reply",
    );
    reply_event["room_id"] = json!("!room:hs.test");
    let reply_raw =
        serde_json::from_value::<Raw<AnyTimelineEvent>>(reply_event).expect("a raw reply");
    account
        .server
        .mock_room_relations()
        .ok(RoomRelationsResponseTemplate::default().events(vec![reply_raw]))
        .mount()
        .await;
    account
        .server
        .mock_room_event()
        .match_event_id()
        .ok(EventFactory::new()
            .room(room_id!("!room:hs.test"))
            .sender(user_id!("@other:hs.test"))
            .text_msg("their question")
            .event_id(event_id!("$root:hs.test"))
            .into())
        .mount()
        .await;
    for kind in [ReceiptType::Read, ReceiptType::ReadPrivate] {
        account.server.mock_send_receipt(kind).ok().mount().await;
    }
    let (route, mut asked) = RoomSettingsLookups::channel();
    tokio::spawn(async move {
        while let Some(request) = asked.recv().await {
            let Some(lookup) = request.into_lookup() else {
                continue;
            };
            let value = public(lookup.room_id.as_deref(), lookup.facts.thread);
            let answer = lookup
                .keys
                .iter()
                .map(|k| match k.as_str() {
                    READ_ONLY => Some(json!(false)),
                    "privacy.activity.read_receipts" => {
                        Some(json!(if value { "public" } else { "private" }))
                    }
                    _ => None,
                })
                .collect();
            let _answered = lookup.reply.send(answer);
        }
    });
    account.threads = account
        .threads
        .with_settings(AcctId::new_random(), Some(route));
    let mut seen = Seen::default();
    account.open_list(&mut seen, 1).await;
    let thread = seen.entries[0].thread;
    let room = account.room;
    account.command(ThreadCommand::Open { room, thread }).await;
    // Its rows are there once it names its root, read back to its start.
    assert!(info_root(&mut account.events, thread).await.is_some());
    let (done, answer) = oneshot::channel();
    account
        .command(ThreadCommand::MarkRead { room, thread, done })
        .await;
    answer.await.expect("answered").expect("marked");
    let requests = account
        .server
        .server()
        .received_requests()
        .await
        .unwrap_or_default();
    let mut sent = requests.iter().filter_map(|r| {
        let kind = r.url.path().split("/receipt/").nth(1)?.split('/').next()?;
        let body: serde_json::Value = serde_json::from_slice(&r.body).ok()?;
        Some((kind.to_owned(), body["thread_id"].clone()))
    });
    let one = sent.next().expect("a receipt");
    assert!(sent.next().is_none(), "one receipt");
    account.threads.stop();
    one
}

/// A thread marked read follows `privacy.activity.read_receipts` as it resolves
/// for the thread's own room (D54; audit finding S-1, bug B260): a room set
/// to private receipts gets a private one where the account's value is
/// public, and the other way round.
#[tokio::test(flavor = "multi_thread")]
async fn marking_a_thread_read_follows_the_rooms_own_setting() {
    let own = room_id!("!room:hs.test");
    let (kind, thread) = thread_receipt(move |room, _| room != Some(own)).await;
    assert_eq!(kind, "m.read.private");
    assert_eq!(thread, json!("$root:hs.test"));
    let (kind, _) = thread_receipt(move |room, _| room == Some(own)).await;
    assert_eq!(kind, "m.read");
}

/// The lookup says that it is for a thread, so a `[thread]` block holds
/// (audit finding S-2, bug B261).
#[tokio::test(flavor = "multi_thread")]
async fn marking_a_thread_read_follows_a_thread_block() {
    let (kind, _) = thread_receipt(|_, thread| !thread).await;
    assert_eq!(kind, "m.read.private");
}

/// B98: a receipt for a thread is public, private or not sent as the room's
/// own `privacy.activity.read_receipts` says, and not sent when it cannot be read
/// (D522). In a read-only room, or one that cannot be told, it is private
/// at most (WA-2, WA-3).
#[tokio::test(flavor = "multi_thread")]
async fn a_threads_receipt_follows_the_rooms_setting() {
    let off = Some(json!(false));
    for (value, read_only, kind) in [
        (Some(json!("public")), off.clone(), Some("m.read")),
        (
            Some(json!("public")),
            Some(json!(true)),
            Some("m.read.private"),
        ),
        (Some(json!("public")), None, Some("m.read.private")),
        (Some(json!("private")), off.clone(), Some("m.read.private")),
        (Some(json!("none")), off.clone(), None),
        (Some(json!("none")), Some(json!(true)), None),
        (Some(json!(true)), off.clone(), None),
        (None, off, None),
    ] {
        let mut account = account(
            ThreadingSupport::Enabled {
                with_subscriptions: false,
            },
            &[],
            vec![root("$root:hs.test", "@other:hs.test", "their question", 1)],
        )
        .await;
        let mut seen = Seen::default();
        account.open_list(&mut seen, 1).await;
        let thread = seen.entries[0].thread;
        let mut reply_event = reply(
            "$reply:hs.test",
            "$root:hs.test",
            "@other:hs.test",
            "a reply",
        );
        reply_event["room_id"] = json!("!room:hs.test");
        let reply_raw =
            serde_json::from_value::<Raw<AnyTimelineEvent>>(reply_event).expect("a raw reply");
        account
            .server
            .mock_room_relations()
            .match_target_event(owned_event_id!("$root:hs.test"))
            .ok(RoomRelationsResponseTemplate::default().events(vec![reply_raw]))
            .mount()
            .await;
        account
            .server
            .mock_room_event()
            .match_event_id()
            .ok(EventFactory::new()
                .room(room_id!("!room:hs.test"))
                .sender(user_id!("@other:hs.test"))
                .text_msg("their question")
                .event_id(event_id!("$root:hs.test"))
                .into())
            .mount()
            .await;
        for kind in [ReceiptType::Read, ReceiptType::ReadPrivate] {
            account.server.mock_send_receipt(kind).ok().mount().await;
        }
        let (route, mut asked) = RoomSettingsLookups::channel();
        let answer = value.clone();
        tokio::spawn(async move {
            while let Some(request) = asked.recv().await {
                if let Some(lookup) = request.into_lookup() {
                    assert!(lookup.room_id.is_some(), "asked for the room");
                    let answers = lookup.keys.iter().map(|key| match key.as_str() {
                        READ_ONLY => read_only.clone(),
                        "privacy.activity.read_receipts" => answer.clone(),
                        _ => None,
                    });
                    let _gone = lookup.reply.send(answers.collect());
                }
            }
        });
        account.threads = account
            .threads
            .with_settings(AcctId::new_random(), Some(route));
        let room = account.room;
        account.command(ThreadCommand::Open { room, thread }).await;
        info_root(&mut account.events, thread).await.expect("open");
        let (done, answer) = oneshot::channel();
        account
            .command(ThreadCommand::MarkRead { room, thread, done })
            .await;
        answer.await.expect("answered").expect("marked");
        let sent = account.requests("POST", "/receipt/").await;
        assert_eq!(sent, usize::from(kind.is_some()), "{value:?}");
        if let Some(kind) = kind {
            let path = format!("/receipt/{kind}/");
            assert_eq!(account.requests("POST", &path).await, 1, "{value:?}");
        }
        assert_eq!(account.requests("PUT", "marked_unread").await, 0);
        // Either way the thread is read here, once the receipt is back.
        if kind.is_none() {
            let counts = info_counts(&mut account.events, thread);
            assert_eq!(counts.map(|c| c.messages), Some(0), "{value:?}");
        }
        account.threads.stop();
    }
}
