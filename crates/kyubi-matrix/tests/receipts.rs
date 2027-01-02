// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests of the automatic read receipts and typing notices
//! (`kyubi_matrix::account::receipts`) against matrix-sdk's
//! `MatrixMockServer`. A receipt or notice reaches the SDK only under a
//! `ReceiptPermit` from the core's `receipt_permit` (SA-1, SA-2, SA-7): the
//! permits here are asked with the focus facts `kyubi-ui` reports. A room
//! timeline's receipt is unthreaded, or `main` where the timeline hides
//! thread replies, and a thread timeline's carries its root (D61). Every
//! identifier is synthetic.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use kyubi_core::layout::AcctRef;
use kyubi_core::send::{
    FocusFacts, PanelContext, ReceiptKind, ReceiptPermit, ReceiptWatch, TypingStop, receipt_permit,
};
use kyubi_matrix::account::own_reads::KeptNews;
use kyubi_matrix::account::read_only::READ_ONLY;
use kyubi_matrix::account::receipts::{Done, ReceiptCommand, ReceiptError, Receipts, Receiving};
use kyubi_matrix::account::room_settings::RoomSettingsLookups;
use kyubi_matrix::account::rows::{Keys, RoomKey};
use kyubi_matrix::account::threads::ThreadKey;
use kyubi_matrix::storage::AcctId;
use matrix_sdk::Client;
use matrix_sdk::ruma::api::client::receipt::create_receipt::v3::ReceiptType;
use matrix_sdk::ruma::events::AnySyncTimelineEvent;
use matrix_sdk::ruma::events::receipt::ReceiptThread;
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{owned_event_id, room_id};
use matrix_sdk::test_utils::mocks::RoomRelationsResponseTemplate;
use matrix_sdk::test_utils::wiremock::matchers::path_regex;
use matrix_sdk::test_utils::wiremock::{Mock, ResponseTemplate};
use matrix_sdk_test::JoinedRoomBuilder;
use matrix_sdk_test::event_factory::EventFactory;
use matrix_sdk_ui::timeline::{
    Timeline, TimelineBuilder, TimelineFocus, TimelineReadReceiptTracking,
};
use serde_json::{Value, json};

use crate::mock_server::Server;

/// The panel's account, as the layout interns it.
const PANEL_ACCOUNT: u32 = 1;

/// The `acct-id` of the layout's account `account`.
fn acct(account: u32) -> AcctId {
    AcctId::from_u128(u128::from(account))
}

/// The end of the typing notice of `panel`, as the watch gives it once the
/// draft typed there is emptied.
fn stop(panel: PanelContext) -> TypingStop {
    let mut watch = ReceiptWatch::idle();
    assert!(watch.step(focus(Some(panel)), None, true).typing.is_some());
    let emptied = FocusFacts {
        draft_nonempty: false,
        ..focus(Some(panel))
    };
    watch
        .step(emptied, None, true)
        .stop_typing
        .expect("the notice ends")
}

/// A message from another user, as sync delivers it.
fn message(id: &str, body: &str, thread: Option<&str>) -> Raw<AnySyncTimelineEvent> {
    let mut content = json!({ "msgtype": "m.text", "body": body });
    if let Some(root) = thread {
        content["m.relates_to"] = json!({ "rel_type": "m.thread", "event_id": root });
    }
    serde_json::from_value(json!({
        "type": "m.room.message",
        "event_id": id,
        "sender": "@other:hs.test",
        "origin_server_ts": 1_700_000_000_000_u64,
        "content": content,
    }))
    .expect("raw")
}

/// A settings route that answers each key from `values`, that no room is
/// read-only unless they say so, and nothing for any other key.
fn lookups(values: &[(&str, Value)]) -> RoomSettingsLookups {
    let values: HashMap<String, Value> = values
        .iter()
        .map(|(k, v)| ((*k).to_owned(), v.clone()))
        .chain(
            (!values.iter().any(|(k, _)| *k == READ_ONLY))
                .then(|| (READ_ONLY.to_owned(), json!(false))),
        )
        .collect();
    let (route, mut asked) = RoomSettingsLookups::channel();
    tokio::spawn(async move {
        while let Some(request) = asked.recv().await {
            let Some(lookup) = request.into_lookup() else {
                continue;
            };
            let answer = lookup.keys.iter().map(|k| values.get(k).cloned()).collect();
            let _answered = lookup.reply.send(answer);
        }
    });
    route
}

/// A settings route under which receipts are private, as they are unless the
/// user says otherwise.
fn private() -> RoomSettingsLookups {
    lookups(&[("privacy.activity.read_receipts", json!("private"))])
}

/// The focus facts of a window whose focused panel is `panel`.
pub(crate) fn focus(panel: Option<PanelContext>) -> FocusFacts {
    FocusFacts {
        panel,
        composer_focused: true,
        draft_nonempty: true,
        at_tail: true,
        window_active: true,
        covered: false,
    }
}

/// The context of the panel of `account` that shows `room`'s main
/// timeline, or `thread`'s.
fn context(account: u32, room: RoomKey, thread: Option<ThreadKey>) -> PanelContext {
    PanelContext {
        account: AcctRef::new(account),
        acct: kyubi_core::key_pool::AcctId::new(acct(account).as_u128()),
        room: room.0,
        thread: thread.map(|t| t.0),
    }
}

struct Room {
    server: Server,
    client: Client,
    room: RoomKey,
}

/// A client with one joined room holding a thread root, a reply in its
/// thread and a later message, all from another user.
async fn room() -> Room {
    let server = Server::new().await;
    let client = server.client_builder().build().await;
    let room_id = room_id!("!room:hs.test");
    server
        .sync_room(
            &client,
            JoinedRoomBuilder::new(room_id)
                .add_timeline_event(message("$root:hs.test", "a question", None))
                .add_timeline_event(message(
                    "$reply:hs.test",
                    "an answer",
                    Some("$root:hs.test"),
                ))
                .add_timeline_event(message("$later:hs.test", "later", None)),
        )
        .await;
    server
        .mock_send_receipt(ReceiptType::ReadPrivate)
        .ok()
        .mount()
        .await;
    server
        .mock_send_receipt(ReceiptType::Read)
        .ok()
        .mount()
        .await;
    server.mock_update_typing().ok().mount().await;
    server
        .mock_room_relations()
        .ok(RoomRelationsResponseTemplate::default())
        .mount()
        .await;
    let keys = Keys::default();
    let room = keys.room(room_id);
    Room {
        server,
        client,
        room,
    }
}

impl Room {
    /// A timeline of the room with this focus, once it shows an event.
    async fn timeline(&self, focus: TimelineFocus) -> Arc<Timeline> {
        let sdk_room = self
            .client
            .get_room(room_id!("!room:hs.test"))
            .expect("joined");
        let timeline = TimelineBuilder::new(&sdk_room)
            .with_focus(focus)
            .track_read_marker_and_receipts(TimelineReadReceiptTracking::MessageLikeEvents)
            .build()
            .await
            .expect("a timeline");
        for _ in 0..200 {
            if timeline
                .items()
                .await
                .iter()
                .any(|i| i.as_event().is_some())
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        Arc::new(timeline)
    }

    /// Waits until `count` requests whose path holds `part` have come.
    async fn until(&self, part: &str, count: usize) {
        let mut tries = 0..200;
        while self.requests(part).await.len() < count {
            assert!(tries.next().is_some(), "fewer than {count} for {part}");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    /// The bodies of the requests whose path holds `part`.
    async fn requests(&self, part: &str) -> Vec<(String, Value)> {
        self.server
            .server()
            .received_requests()
            .await
            .unwrap_or_default()
            .iter()
            .filter(|r| r.url.path().contains(part))
            .map(|r| {
                (
                    r.url.path().to_owned(),
                    serde_json::from_slice(&r.body).unwrap_or(Value::Null),
                )
            })
            .collect()
    }
}

/// Sends `permit` with `main` as the room's only open timeline.
async fn send(
    receipts: &Receipts,
    permit: ReceiptPermit,
    main: Option<&Arc<Timeline>>,
    thread: Option<&Arc<Timeline>>,
) -> Result<Done, ReceiptError> {
    receipts
        .command(
            ReceiptCommand::Permitted(permit),
            &|_| main.map(on_room),
            &|_, _| thread.map(on_thread),
        )
        .await
        .await
}

/// No permit is issued for an unfocused panel, another account's panel of
/// the same room, a timeline scrolled up or an inactive window (SA-1,
/// SA-2), so none of them can send. The focused panel's permit sends one
/// private receipt, unthreaded on a timeline that shows thread replies.
#[tokio::test(flavor = "multi_thread")]
async fn a_read_receipt_goes_only_under_the_focused_panels_permit() {
    let r = room().await;
    let ours = context(PANEL_ACCOUNT, r.room, None);
    let theirs = context(PANEL_ACCOUNT + 1, r.room, None);
    let scrolled = FocusFacts {
        at_tail: false,
        ..focus(Some(ours))
    };
    let inactive = FocusFacts {
        window_active: false,
        ..focus(Some(ours))
    };
    assert!(receipt_permit(focus(None), ours, ReceiptKind::Read).is_none());
    assert!(receipt_permit(focus(Some(ours)), theirs, ReceiptKind::Read).is_none());
    assert!(receipt_permit(scrolled, ours, ReceiptKind::Read).is_none());
    assert!(receipt_permit(inactive, ours, ReceiptKind::Read).is_none());
    assert_eq!(r.requests("/receipt/").await.len(), 0);

    let timeline = r
        .timeline(TimelineFocus::Live {
            hide_threaded_events: false,
        })
        .await;
    let receipts = Receipts::new(r.client.clone(), acct(PANEL_ACCOUNT), Some(private()));
    let permit = receipt_permit(focus(Some(ours)), ours, ReceiptKind::Read).expect("a permit");
    let done = send(&receipts, permit, Some(&timeline), None).await;
    assert!(matches!(
        done,
        Ok(Done::Read {
            sent: true,
            public: false
        })
    ));
    let sent = r.requests("/receipt/").await;
    assert_eq!(sent.len(), 1, "one receipt");
    let (path, body) = &sent[0];
    assert!(
        path.contains("/receipt/m.read.private/"),
        "private as the setting says"
    );
    assert!(body.get("thread_id").is_none(), "unthreaded: {body}");
}

/// A room timeline that hides thread replies (the threads module is on)
/// marks the main thread read; `privacy.activity.read_receipts` makes it public.
#[tokio::test(flavor = "multi_thread")]
async fn a_timeline_without_thread_replies_marks_the_main_thread() {
    let r = room().await;
    let ours = context(PANEL_ACCOUNT, r.room, None);
    let timeline = r
        .timeline(TimelineFocus::Live {
            hide_threaded_events: true,
        })
        .await;
    let route = lookups(&[("privacy.activity.read_receipts", json!("public"))]);
    let receipts = Receipts::new(r.client.clone(), acct(PANEL_ACCOUNT), Some(route));
    let permit = receipt_permit(focus(Some(ours)), ours, ReceiptKind::Read).expect("a permit");
    let done = send(&receipts, permit, Some(&timeline), None).await;
    assert!(matches!(done, Ok(Done::Read { public: true, .. })));
    let sent = r.requests("/receipt/").await;
    assert_eq!(sent.len(), 1, "one receipt");
    assert!(sent[0].0.contains("/receipt/m.read/"), "public");
    assert_eq!(sent[0].1.get("thread_id"), Some(&json!("main")));
}

/// A thread panel's permit names its thread, and the receipt goes to that
/// thread's timeline, carrying its root (D61); the main timeline gets none.
#[tokio::test(flavor = "multi_thread")]
async fn a_thread_panels_receipt_carries_its_root() {
    let r = room().await;
    let thread = ThreadKey(7);
    let panel = context(PANEL_ACCOUNT, r.room, Some(thread));
    let main = r
        .timeline(TimelineFocus::Live {
            hide_threaded_events: true,
        })
        .await;
    let in_thread = r
        .timeline(TimelineFocus::Thread {
            thread_id: owned_event_id!("$root:hs.test"),
        })
        .await;
    // The main timeline's context gets no permit while the thread panel
    // has focus.
    let room_context = context(PANEL_ACCOUNT, r.room, None);
    assert!(receipt_permit(focus(Some(panel)), room_context, ReceiptKind::Read).is_none());
    let receipts = Receipts::new(r.client.clone(), acct(PANEL_ACCOUNT), Some(private()));
    let permit = receipt_permit(focus(Some(panel)), panel, ReceiptKind::Read).expect("a permit");
    let done = send(&receipts, permit, Some(&main), Some(&in_thread)).await;
    assert!(
        matches!(done, Ok(Done::Read { sent: true, .. })),
        "{done:?}"
    );
    let sent = r.requests("/receipt/").await;
    assert_eq!(sent.len(), 1, "one receipt");
    assert_eq!(sent[0].1.get("thread_id"), Some(&json!("$root:hs.test")));
}

/// A permit whose timeline is not open in the account sends nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_permit_without_an_open_timeline_sends_nothing() {
    let r = room().await;
    let ours = context(PANEL_ACCOUNT, r.room, None);
    let receipts = Receipts::new(r.client.clone(), acct(PANEL_ACCOUNT), None);
    let read = receipt_permit(focus(Some(ours)), ours, ReceiptKind::Read).expect("a permit");
    assert!(matches!(
        send(&receipts, read, None, None).await,
        Err(ReceiptError::NotOpen)
    ));
    let typing = receipt_permit(focus(Some(ours)), ours, ReceiptKind::Typing).expect("a permit");
    assert!(matches!(
        send(&receipts, typing, None, None).await,
        Err(ReceiptError::NotOpen)
    ));
    assert_eq!(r.requests("/receipt/").await.len(), 0);
    assert_eq!(r.requests("/typing/").await.len(), 0);
}

/// Typing goes only while `privacy.activity.typing_notices` is on for the room: with
/// no settings route it takes its safe end and sends nothing. With it on, a
/// permit turns the notice on, and `StopTyping`, which carries no permit,
/// only ends the notice this account started.
#[tokio::test(flavor = "multi_thread")]
async fn typing_follows_the_setting_and_stops_only_what_it_started() {
    let r = room().await;
    let ours = context(PANEL_ACCOUNT, r.room, None);
    let timeline = r
        .timeline(TimelineFocus::Live {
            hide_threaded_events: false,
        })
        .await;
    let empty = FocusFacts {
        draft_nonempty: false,
        ..focus(Some(ours))
    };
    assert!(receipt_permit(empty, ours, ReceiptKind::Typing).is_none());

    let off = Receipts::new(r.client.clone(), acct(PANEL_ACCOUNT), Some(private()));
    let permit = receipt_permit(focus(Some(ours)), ours, ReceiptKind::Typing).expect("a permit");
    assert!(matches!(
        send(&off, permit, Some(&timeline), None).await,
        Ok(Done::TypingOff { ended: false })
    ));
    let stopped = off
        .command(
            ReceiptCommand::StopTyping(stop(ours)),
            &|_| None,
            &|_, _| None,
        )
        .await
        .await;
    assert!(matches!(stopped, Ok(Done::Stopped { ended: false })));
    assert_eq!(r.requests("/typing/").await.len(), 0, "nothing while off");

    let route = lookups(&[("privacy.activity.typing_notices", json!(true))]);
    let on = Receipts::new(r.client.clone(), acct(PANEL_ACCOUNT), Some(route));
    let permit = receipt_permit(focus(Some(ours)), ours, ReceiptKind::Typing).expect("a permit");
    assert!(matches!(
        send(&on, permit, Some(&timeline), None).await,
        Ok(Done::Typing)
    ));
    for was_on in [true, false] {
        let stopped = on
            .command(
                ReceiptCommand::StopTyping(stop(ours)),
                &|_| None,
                &|_, _| None,
            )
            .await
            .await;
        assert!(matches!(stopped, Ok(Done::Stopped { ended }) if ended == was_on));
    }
    let sent: Vec<Value> = r
        .requests("/typing/")
        .await
        .into_iter()
        .map(|(_, body)| body)
        .collect();
    assert_eq!(sent.len(), 2, "on once, then off once: {sent:?}");
    assert_eq!(sent[0].get("typing"), Some(&json!(true)));
    assert_eq!(sent[1].get("typing"), Some(&json!(false)));
}

/// A read-only room's receipt is private and its typing notice withheld,
/// whatever their own settings say; so are both while whether the room is
/// read-only cannot be read (WA-2, WA-3).
#[tokio::test(flavor = "multi_thread")]
async fn a_read_only_room_shows_others_neither_receipt_nor_typing() {
    let r = room().await;
    let ours = context(PANEL_ACCOUNT, r.room, None);
    let timeline = r
        .timeline(TimelineFocus::Live {
            hide_threaded_events: false,
        })
        .await;
    for read_only in [json!(true), Value::Null] {
        let route = lookups(&[
            ("privacy.activity.read_receipts", json!("public")),
            ("privacy.activity.typing_notices", json!(true)),
            (READ_ONLY, read_only),
        ]);
        let receipts = Receipts::new(
            r.client.clone(),
            AcctId::from_u128(PANEL_ACCOUNT.into()),
            Some(route),
        );
        let read = receipt_permit(focus(Some(ours)), ours, ReceiptKind::Read).expect("a permit");
        assert!(matches!(
            send(&receipts, read, Some(&timeline), None).await,
            Ok(Done::Read { public: false, .. })
        ));
        let typing =
            receipt_permit(focus(Some(ours)), ours, ReceiptKind::Typing).expect("a permit");
        assert!(matches!(
            send(&receipts, typing, Some(&timeline), None).await,
            Ok(Done::TypingOff { ended: false })
        ));
    }
    assert_eq!(r.requests("/typing/").await.len(), 0);
    assert_eq!(r.requests("/receipt/m.read/").await.len(), 0);
}

/// A room that becomes read-only while the user types there: the next
/// typing notice is withheld and the one that is on is ended (WA-2).
#[tokio::test(flavor = "multi_thread")]
async fn a_typing_notice_ends_when_the_room_becomes_read_only() {
    let r = room().await;
    let ours = context(PANEL_ACCOUNT, r.room, None);
    let timeline = r
        .timeline(TimelineFocus::Live {
            hide_threaded_events: false,
        })
        .await;
    let read_only = Arc::new(AtomicBool::new(false));
    let (route, mut asked) = RoomSettingsLookups::channel();
    let now = Arc::clone(&read_only);
    tokio::spawn(async move {
        while let Some(request) = asked.recv().await {
            let Some(lookup) = request.into_lookup() else {
                continue;
            };
            let read_only = now.load(Ordering::SeqCst);
            let value = |k: &String| Some(json!(if k == READ_ONLY { read_only } else { true }));
            let _answered = lookup.reply.send(lookup.keys.iter().map(value).collect());
        }
    });
    let receipts = Receipts::new(
        r.client.clone(),
        AcctId::from_u128(PANEL_ACCOUNT.into()),
        Some(route),
    );
    let permit = || receipt_permit(focus(Some(ours)), ours, ReceiptKind::Typing).expect("a permit");
    assert!(matches!(
        send(&receipts, permit(), Some(&timeline), None).await,
        Ok(Done::Typing)
    ));
    read_only.store(true, Ordering::SeqCst);
    assert!(matches!(
        send(&receipts, permit(), Some(&timeline), None).await,
        Ok(Done::TypingOff { ended: true })
    ));
    let sent: Vec<Value> = r
        .requests("/typing/")
        .await
        .into_iter()
        .filter_map(|(_, body)| body.get("typing").cloned())
        .collect();
    assert_eq!(sent, [json!(true), json!(false)]);
}

/// Two accounts that share a room: for one focus state only the focused
/// panel's account gets a permit (SA-3), so of the two accounts' receipts
/// exactly one request goes out.
#[tokio::test(flavor = "multi_thread")]
async fn two_accounts_in_one_room_never_both_send() {
    let r = room().await;
    let timeline = r
        .timeline(TimelineFocus::Live {
            hide_threaded_events: false,
        })
        .await;
    let first = context(PANEL_ACCOUNT, r.room, None);
    let second = context(PANEL_ACCOUNT + 1, r.room, None);
    let state = focus(Some(second));
    let accounts = [
        (
            first,
            Receipts::new(r.client.clone(), acct(PANEL_ACCOUNT), Some(private())),
        ),
        (
            second,
            Receipts::new(r.client.clone(), acct(PANEL_ACCOUNT + 1), Some(private())),
        ),
    ];
    let mut permitted = 0;
    for (asked, receipts) in &accounts {
        if let Some(permit) = receipt_permit(state, *asked, ReceiptKind::Read) {
            permitted += 1;
            let done = send(receipts, permit, Some(&timeline), None).await;
            assert!(done.is_ok(), "{done:?}");
        }
    }
    assert_eq!(permitted, 1, "one account's permit");
    assert_eq!(r.requests("/receipt/").await.len(), 1);
}

/// The automatic receipt and typing notice of a thread panel are looked up
/// for a thread, and those of a room's panel are not, so a `[thread]` block
/// decides for the first alone (audit finding S-2, bug B261).
#[tokio::test(flavor = "multi_thread")]
async fn a_thread_panels_settings_are_looked_up_for_a_thread() {
    let r = room().await;
    let thread = ThreadKey(7);
    let (route, mut asked) = RoomSettingsLookups::channel();
    tokio::spawn(async move {
        while let Some(request) = asked.recv().await {
            let Some(lookup) = request.into_lookup() else {
                continue;
            };
            // On everywhere, and off in a `[thread]` block; no room is
            // read-only.
            let public = !lookup.facts.thread;
            let value = |k: &String| {
                Some(match k.as_str() {
                    "privacy.activity.read_receipts" => {
                        json!(if public { "public" } else { "private" })
                    }
                    READ_ONLY => json!(false),
                    _ => json!(public),
                })
            };
            let answer = lookup.keys.iter().map(value).collect();
            let _answered = lookup.reply.send(answer);
        }
    });
    let acct = AcctId::from_u128(u128::from(PANEL_ACCOUNT));
    let receipts = Receipts::new(r.client.clone(), acct, Some(route));
    let main = r
        .timeline(TimelineFocus::Live {
            hide_threaded_events: true,
        })
        .await;
    let in_thread = r
        .timeline(TimelineFocus::Thread {
            thread_id: owned_event_id!("$root:hs.test"),
        })
        .await;
    for (panel, public) in [(Some(thread), false), (None, true)] {
        let ours = context(PANEL_ACCOUNT, r.room, panel);
        let read = receipt_permit(focus(Some(ours)), ours, ReceiptKind::Read).expect("a permit");
        let done = send(&receipts, read, Some(&main), Some(&in_thread)).await;
        assert!(
            matches!(done, Ok(Done::Read { public: p, .. }) if p == public),
            "{done:?}"
        );
        let typing =
            receipt_permit(focus(Some(ours)), ours, ReceiptKind::Typing).expect("a permit");
        let done = send(&receipts, typing, Some(&main), Some(&in_thread)).await;
        assert!(
            matches!(
                (&done, public),
                (Ok(Done::Typing), true) | (Ok(Done::TypingOff { ended: false }), false)
            ),
            "{done:?}"
        );
    }
}

/// An account's actor takes only what names its own `acct-id` (SA-16,
/// SA-17): a permit of the other account sends nothing, though its timeline
/// is open, and the end of the other account's typing notice leaves this
/// one's on.
#[tokio::test(flavor = "multi_thread")]
async fn what_names_another_account_sends_nothing() {
    let r = room().await;
    let timeline = r
        .timeline(TimelineFocus::Live {
            hide_threaded_events: false,
        })
        .await;
    let ours = context(PANEL_ACCOUNT, r.room, None);
    let theirs = context(PANEL_ACCOUNT + 1, r.room, None);
    let route = lookups(&[("privacy.activity.typing_notices", json!(true))]);
    let receipts = Receipts::new(r.client.clone(), acct(PANEL_ACCOUNT), Some(route));
    for kind in [ReceiptKind::Read, ReceiptKind::Typing] {
        let permit = receipt_permit(focus(Some(theirs)), theirs, kind).expect("a permit");
        assert!(matches!(
            send(&receipts, permit, Some(&timeline), None).await,
            Err(ReceiptError::NotOwnAccount)
        ));
    }
    assert_eq!(r.requests("/receipt/").await.len(), 0);
    assert_eq!(r.requests("/typing/").await.len(), 0);

    let permit = receipt_permit(focus(Some(ours)), ours, ReceiptKind::Typing).expect("a permit");
    assert!(matches!(
        send(&receipts, permit, Some(&timeline), None).await,
        Ok(Done::Typing)
    ));
    let refused = receipts
        .command(
            ReceiptCommand::StopTyping(stop(theirs)),
            &|_| None,
            &|_, _| None,
        )
        .await
        .await;
    assert!(matches!(refused, Err(ReceiptError::NotOwnAccount)));
    assert_eq!(r.requests("/typing/").await.len(), 1, "the notice stays on");
    let stopped = receipts
        .command(
            ReceiptCommand::StopTyping(stop(ours)),
            &|_| None,
            &|_, _| None,
        )
        .await
        .await;
    assert!(matches!(stopped, Ok(Done::Stopped { ended: true })));
    assert_eq!(r.requests("/typing/").await.len(), 2, "its own end ends it");
}

/// "Sent" is said of a command exactly when its request went out (B109):
/// not of a second receipt for the same message, of a typing notice where
/// they are off, or of the end of none.
#[tokio::test(flavor = "multi_thread")]
async fn sent_is_said_of_requests_alone() {
    let r = room().await;
    let ours = context(PANEL_ACCOUNT, r.room, None);
    let timeline = r
        .timeline(TimelineFocus::Live {
            hide_threaded_events: false,
        })
        .await;
    let asked =
        async |r: &Room| r.requests("/receipt/").await.len() + r.requests("/typing/").await.len();
    for typing in [false, true] {
        let route = lookups(&[("privacy.activity.typing_notices", json!(typing))]);
        let receipts = Receipts::new(r.client.clone(), acct(PANEL_ACCOUNT), Some(route));
        let permitted = |kind| {
            let permit = receipt_permit(focus(Some(ours)), ours, kind).expect("a permit");
            ReceiptCommand::Permitted(permit)
        };
        let commands = [
            permitted(ReceiptKind::Read),
            permitted(ReceiptKind::Typing),
            ReceiptCommand::StopTyping(stop(ours)),
            ReceiptCommand::StopTyping(stop(ours)),
        ];
        let mut said = Vec::new();
        for command in commands {
            let before = asked(&r).await;
            let done = receipts
                .command(
                    command,
                    &|_| {
                        Some(Receiving {
                            timeline: Arc::clone(&timeline),
                            thread: ReceiptThread::Unthreaded,
                        })
                    },
                    &|_, _| None,
                )
                .await
                .await
                .expect("carried out");
            let requests = asked(&r).await - before;
            assert_eq!(done.sent(), requests == 1, "{done:?}: {requests}");
            said.push(done.sent());
        }
        assert_eq!(said[1..], [typing, typing, false]);
    }
}

/// With `none`, and where the setting cannot be read, a receipt of the room
/// or of a thread sends nothing, in a read-only room too, not even about the
/// flag that marks a room unread. The room is read all the same, and the
/// inbox is told of it once (D522).
#[tokio::test(flavor = "multi_thread")]
async fn without_receipts_nothing_is_sent_and_the_room_is_read() {
    let none = json!("none");
    let routes = [
        Some(vec![("privacy.activity.read_receipts", none.clone())]),
        Some(vec![
            ("privacy.activity.read_receipts", none),
            (READ_ONLY, json!(true)),
        ]),
        Some(vec![("privacy.activity.read_receipts", json!(true))]),
        Some(Vec::new()),
        None,
    ];
    for values in routes {
        // Without a budget: `sync_room` drops a mock in this very poll
        // (see `mock_server`).
        tokio::task::unconstrained(Box::pin(kept_and_not_sent(values))).await;
    }
}

/// Reads the room of [`room`] and its thread under `values`: both become
/// read here, and the server is told nothing.
async fn kept_and_not_sent(values: Option<Vec<(&'static str, Value)>>) {
    let r = room().await;
    let main = r
        .timeline(TimelineFocus::Live {
            hide_threaded_events: true,
        })
        .await;
    let in_thread = r
        .timeline(TimelineFocus::Thread {
            thread_id: owned_event_id!("$root:hs.test"),
        })
        .await;
    let sdk_room = main.room().clone();
    let marked = EventFactory::new().marked_unread(true);
    let joined = JoinedRoomBuilder::new(sdk_room.room_id()).add_account_data(marked);
    r.server.sync_room(&r.client, joined).await;
    assert!(sdk_room.is_marked_unread());
    assert!(sdk_room.num_unread_messages() > 0);
    let (news, mut heard) = KeptNews::new();
    let receipts = Receipts::new(
        r.client.clone(),
        acct(PANEL_ACCOUNT),
        values.map(|values| lookups(&values)),
    )
    .with_kept(false, Some(news));
    for (panel, first) in [(None, true), (None, false), (Some(ThreadKey(7)), true)] {
        let ours = context(PANEL_ACCOUNT, r.room, panel);
        let permit = receipt_permit(focus(Some(ours)), ours, ReceiptKind::Read);
        let permit = permit.expect("a permit");
        let done = send(&receipts, permit, Some(&main), Some(&in_thread)).await;
        assert!(
            matches!(done, Ok(Done::Kept { news }) if news == first),
            "{done:?}"
        );
    }
    assert_eq!(sdk_room.num_unread_messages(), 0);
    let told: Vec<ReceiptThread> = std::iter::from_fn(|| heard.try_recv().ok())
        .map(|(_, _, thread)| thread)
        .collect();
    assert!(
        matches!(told[..], [ReceiptThread::Main, ReceiptThread::Thread(_)]),
        "{told:?}"
    );
    for about in ["/receipt/", "/read_markers", "marked_unread"] {
        assert_eq!(r.requests(about).await.len(), 0, "{about}");
    }
}

/// Has the server answer a request whose path holds `part` after `delay`.
async fn slow(r: &Room, part: &str, delay: Duration) {
    let answer = ResponseTemplate::new(200)
        .set_body_json(json!({}))
        .set_delay(delay);
    let mock = Mock::given(path_regex(part)).respond_with(answer);
    mock.with_priority(1).mount(r.server.server()).await;
}

/// `timeline` as the receipts of its room are sent on it.
fn on_room(timeline: &Arc<Timeline>) -> Receiving {
    Receiving {
        timeline: Arc::clone(timeline),
        thread: ReceiptThread::Main,
    }
}

/// `timeline` as those of the thread are.
fn on_thread(timeline: &Arc<Timeline>) -> Receiving {
    Receiving {
        timeline: Arc::clone(timeline),
        thread: ReceiptThread::Thread(owned_event_id!("$root:hs.test")),
    }
}

/// Hands `command` to `receipts`, where the open timelines are `main` and
/// `thread`, and gives what carries it out.
async fn take(
    receipts: &Receipts,
    command: ReceiptCommand,
    main: &Arc<Timeline>,
    thread: Option<&Arc<Timeline>>,
) -> impl Future<Output = Result<Done, ReceiptError>> + Send + use<> {
    receipts
        .command(command, &|_| Some(on_room(main)), &|_, _| {
            thread.map(on_thread)
        })
        .await
}

/// The bodies' `typing`, with the room each request was for.
fn notices(requests: Vec<(String, Value)>) -> Vec<(bool, bool)> {
    let said = |(path, body): (String, Value)| {
        let on = body["typing"].as_bool().expect("a typing notice");
        (path.contains("other"), on)
    };
    requests.into_iter().map(said).collect()
}

/// B1260: a timeline's read receipts go out one after another. Of those
/// asked for while one is out only the newest goes, for the event that was
/// the newest when it was asked for and not for what came after. Another
/// timeline's waits for none of them.
#[tokio::test(flavor = "multi_thread")]
async fn read_receipts_take_turns_and_the_newest_is_enough() {
    let r = room().await;
    let ours = context(PANEL_ACCOUNT, r.room, None);
    let theirs = context(PANEL_ACCOUNT, r.room, Some(ThreadKey(7)));
    slow(&r, "/receipt/", Duration::from_secs(3)).await;
    let timeline = r
        .timeline(TimelineFocus::Live {
            hide_threaded_events: false,
        })
        .await;
    let replies = r
        .timeline(TimelineFocus::Thread {
            thread_id: owned_event_id!("$root:hs.test"),
        })
        .await;
    let receipts = Receipts::new(r.client.clone(), acct(PANEL_ACCOUNT), Some(private()));
    let ask = |of: PanelContext| {
        let permit = receipt_permit(focus(Some(of)), of, ReceiptKind::Read);
        let command = ReceiptCommand::Permitted(permit.expect("a permit"));
        take(&receipts, command, &timeline, Some(&replies))
    };
    let hear = async |id: &str| {
        let room = JoinedRoomBuilder::new(room_id!("!room:hs.test"))
            .add_timeline_event(message(id, "more", None));
        r.server.sync_room(&r.client, room).await;
        let mut tries = 0..200;
        while timeline.latest_event_id().await.is_none_or(|e| e != id) {
            assert!(tries.next().is_some(), "{id} is not shown");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    let first = tokio::spawn(ask(ours).await);
    r.until("/receipt/", 1).await;
    let thread = tokio::spawn(ask(theirs).await);
    r.until("/receipt/", 2).await;
    let covered = tokio::spawn(ask(ours).await);
    hear("$seen:hs.test").await;
    let newest = tokio::spawn(ask(ours).await);
    hear("$unseen:hs.test").await;
    for (waited, goes) in [
        (first, true),
        (thread, true),
        (covered, false),
        (newest, true),
    ] {
        let done = waited.await.expect("no panic").expect("carried out");
        assert!(matches!(done, Done::Read { sent, .. } if sent == goes));
    }
    let sent = r.requests("/receipt/").await;
    assert_eq!(sent.len(), 3);
    let named = |id: &str| sent.iter().filter(|(path, _)| path.contains(id)).count();
    assert_eq!((named("unseen"), named("seen:")), (0, 1), "{sent:?}");
}

/// B1260: typing notices go out in the order they were asked for, whichever
/// task runs first. One that was ended before its turn came is never turned
/// on, and the end does not wait for one the server does not answer.
#[tokio::test(flavor = "multi_thread")]
async fn typing_notices_keep_their_order() {
    let r = room().await;
    let other = room_id!("!other:hs.test");
    let joined = JoinedRoomBuilder::new(other).add_timeline_event(message("$o:hs.test", "o", None));
    r.server.sync_room(&r.client, joined).await;
    let live = TimelineFocus::Live {
        hide_threaded_events: false,
    };
    let here = r.timeline(live.clone()).await;
    let there = TimelineBuilder::new(&r.client.get_room(other).expect("joined"))
        .with_focus(live)
        .build()
        .await;
    let there = Arc::new(there.expect("a timeline"));
    let in_here = context(PANEL_ACCOUNT, r.room, None);
    let in_there = context(PANEL_ACCOUNT, RoomKey(r.room.0 + 1), None);
    let route = lookups(&[("privacy.activity.typing_notices", json!(true))]);
    let receipts = Receipts::new(r.client.clone(), acct(PANEL_ACCOUNT), Some(route));
    let types = |of: PanelContext| {
        let permit = receipt_permit(focus(Some(of)), of, ReceiptKind::Typing);
        ReceiptCommand::Permitted(permit.expect("a permit"))
    };
    let ends = || ReceiptCommand::StopTyping(stop(in_here));

    assert_eq!(
        take(&receipts, types(in_here), &here, None)
            .await
            .await
            .ok(),
        Some(Done::Typing)
    );
    let ended = take(&receipts, ends(), &here, None).await;
    let typed = tokio::spawn(take(&receipts, types(in_there), &there, None).await);
    // The later one has every chance to go first.
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(ended.await.ok(), Some(Done::Stopped { ended: true }));
    let typed = typed.await.expect("no panic");
    assert_eq!(typed.ok(), Some(Done::Typing));
    let mut said = vec![(false, true), (false, false), (true, true)];
    assert_eq!(notices(r.requests("/typing/").await), said);

    let _ended = take(&receipts, ends(), &here, None).await.await;
    said.push((true, false));
    slow(&r, "/typing/", Duration::from_secs(5)).await;
    let asked = tokio::time::Instant::now();
    let typed = tokio::spawn(take(&receipts, types(in_here), &here, None).await);
    r.until("/typing/", said.len() + 1).await;
    let outdated = tokio::spawn(take(&receipts, types(in_here), &here, None).await);
    let ended = tokio::spawn(take(&receipts, ends(), &here, None).await);
    let cut = typed.await.expect("no panic");
    assert_eq!(cut.ok(), Some(Done::TypingOff { ended: false }));
    r.until("/typing/", said.len() + 2).await;
    assert!(asked.elapsed() < Duration::from_secs(4), "the end waited");
    assert_eq!(
        ended.await.expect("no panic").ok(),
        Some(Done::Stopped { ended: true })
    );
    let outdated = outdated.await.expect("no panic");
    assert_eq!(outdated.ok(), Some(Done::TypingOff { ended: false }));
    said.extend([(false, true), (false, false)]);
    assert_eq!(notices(r.requests("/typing/").await), said);
}
