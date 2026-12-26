// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 test of the user's request for a message's key (D773), from the
//! command to the request that reaches the homeserver, over the started
//! actor of `actor_timelines.rs`. Every identifier is synthetic.

use std::sync::Mutex;
use std::time::Duration;

use eyeball_im::Vector;
use kyubi_matrix::account::actor::{AccountHandle as _, Command, Options, ShownIn};
use kyubi_matrix::account::filter::TimelineClaims;
use kyubi_matrix::account::focused::{FocusCommand, FocusTarget};
use kyubi_matrix::account::rows::{RowContent, RowKey, TimelineRow};
use kyubi_matrix::account::threads::ThreadCommand;
use kyubi_matrix::key_pool::{KeyLookup, KeyPool};
use matrix_sdk::test_utils::mocks::RoomRelationsResponseTemplate;
use matrix_sdk::test_utils::wiremock::matchers::{method, path_regex};
use matrix_sdk::test_utils::wiremock::{Mock, Request, ResponseTemplate};
use serde_json::json;
use tokio::sync::oneshot;

use crate::actor_timelines::{
    Account, ROOM, SENDER, STEP, Syncs, encryption, first_sync, percent_decode,
};

/// D773: the user's request for a message's key reaches the account's own
/// backup from each timeline that shows the message, the room's, a thread's
/// and an event panel's, and names the message's room and session; a row
/// that no timeline holds asks nothing. An account that stops meanwhile
/// waits for no answer.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_s_key_is_asked_of_the_backup_from_every_timeline() {
    const SESSION: &str = "64H7XKokIx0ASkYDHZKlT5zd/Zccz/cQspPNdvnNULA";
    const FOCUS: u64 = 7;
    let locked = json!({
        "type": "m.room.encrypted",
        "event_id": "$locked:hs.test",
        "room_id": ROOM,
        "sender": SENDER,
        "origin_server_ts": 1_031,
        "content": {
            "algorithm": "m.megolm.v1.aes-sha2",
            "ciphertext": "AwgAEhBzc3Nzc3Nzc3Nzc3Nzc3NzdHR0dHR0dHR0dHR0dHR0dHR0dHR0dHR0dHR0dHR0dHR0dHR0dHR0dHR0dHR0dHR0dHR0dHR0dHR0dHR0dHR0dHR0dHR0dHR0",
            "device_id": "DEV",
            "sender_key": "IlRMeOPX2e0MurIyfWEucYBRVOEEUMrOHqn/8mLqMjA",
            "session_id": SESSION,
        },
    });
    let mut first = first_sync(30, 20);
    let room = &mut first["rooms"][ROOM];
    let state = room["required_state"].as_array_mut().expect("the state");
    state.push(encryption());
    let timeline = room["timeline"].as_array_mut().expect("the timeline");
    timeline.push(locked.clone());
    let syncs = Syncs {
        first: Mutex::new(Some(first)),
    };
    let options = Options {
        pool: Some(KeyPool::new()),
        ..Options::default()
    };
    let mut account = Account::start_over("look-for-key", syncs, options, async |client| {
        let backups = client.encryption().backups();
        backups.create().await.expect("the backup is made");
    })
    .await;
    let server = &account.server;
    let relations = server.mock_room_relations().ignore_access_token();
    relations
        .ok(RoomRelationsResponseTemplate::default())
        .mount()
        .await;
    Mock::given(method("GET"))
        .and(path_regex(r"/rooms/[^/]+/(event|context)/[^/]+$"))
        .respond_with(move |request: &Request| {
            let body = if request.url.path().contains("/context/") {
                json!({ "event": locked, "events_before": [], "events_after": [], "state": [] })
            } else {
                locked.clone()
            };
            ResponseTemplate::new(200).set_body_json(body)
        })
        .mount(server.server())
        .await;
    let no_key = json!({ "errcode": "M_NOT_FOUND", "error": "No room_keys found" });
    Mock::given(method("GET"))
        .and(path_regex("/room_keys/keys/"))
        .respond_with(ResponseTemplate::new(404).set_body_json(no_key))
        .up_to_n_times(3)
        .mount(server.server())
        .await;
    // The request after those is not answered while the test runs.
    Mock::given(method("GET"))
        .and(path_regex("/room_keys/keys/"))
        .respond_with(ResponseTemplate::new(404).set_delay(STEP * 2))
        .mount(server.server())
        .await;

    let room = account.room;
    let look = |account: &Account, shown_in, row| {
        let (done, answer) = oneshot::channel();
        account.command(Command::LookForKey {
            room,
            shown_in,
            row,
            done,
        });
        answer
    };
    let is_locked = |row: &&TimelineRow| row.content == RowContent::Undecryptable;
    let key_of = move |rows: &Vector<TimelineRow>| rows.iter().find(is_locked).map(|row| row.key);

    account.open(TimelineClaims::none()).await;
    account.until(|a| key_of(&a.rows).is_some()).await;
    let in_room = key_of(&account.rows).expect("the locked row");
    let (done, resolved) = oneshot::channel();
    account.command(Command::Threads(ThreadCommand::Resolve {
        room,
        row: in_room,
        done,
    }));
    let thread = account.answer(resolved).await.expect("a thread's root");
    account.command(Command::Threads(ThreadCommand::Open { room, thread }));
    account.until(|a| key_of(&a.thread_rows).is_some()).await;
    let in_thread = key_of(&account.thread_rows).expect("the thread's root");
    account.command(Command::Focus(FocusCommand::Open {
        room,
        target: FocusTarget::Thread(thread),
        focus: FOCUS,
    }));
    account.until(|a| key_of(&a.focus_rows).is_some()).await;
    let in_panel = key_of(&account.focus_rows).expect("the event");

    let places = [
        (ShownIn::Room, in_room),
        (ShownIn::Thread(thread), in_thread),
        (ShownIn::Event(FOCUS), in_panel),
    ];
    for (nth, (shown_in, row)) in places.into_iter().enumerate() {
        let answer = look(&account, shown_in, row);
        assert_eq!(
            account.answer(answer).await,
            KeyLookup::NotInBackup,
            "{shown_in:?}"
        );
        let answer = look(&account, shown_in, RowKey(u64::MAX));
        assert_eq!(account.answer(answer).await, KeyLookup::NoSuchRow);
        assert_eq!(account.asked("/room_keys/keys/").await, nth + 1);
    }
    let requests = account.server.server().received_requests().await;
    let path = format!("/room_keys/keys/{ROOM}/{SESSION}");
    for request in requests.unwrap_or_default() {
        let asked = percent_decode(request.url.path());
        assert!(!asked.contains("/room_keys/keys/") || asked.ends_with(&path));
    }

    assert_eq!(account.handle.busy(), 0, "nothing is left of the answered");
    let unanswered = look(&account, ShownIn::Room, in_room);
    while account.asked("/room_keys/keys/").await < 4 {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(account.handle.busy(), 1);
    let handle = account.handle.clone();
    account.stop().await;
    let answer = tokio::time::timeout(STEP, unanswered).await;
    assert!(!matches!(answer.expect("an end"), Ok(KeyLookup::KeyCame)));
    assert_eq!(handle.busy(), 0);
}
