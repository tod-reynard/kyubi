// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests of requests to join, both ways (D741, D742), against
//! matrix-sdk's `MatrixMockServer`: which rooms' requests are read and for
//! whom, what of them reaches the window, and what the account is told of
//! its own request. Every identifier is synthetic.

use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use matrix_sdk::ruma::events::{AnyStrippedStateEvent, AnySyncStateEvent};
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{RoomId, room_id};
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk::test_utils::wiremock::matchers::{method, path_regex, query_param};
use matrix_sdk::test_utils::wiremock::{Mock, ResponseTemplate};
use matrix_sdk_test::{InvitedRoomBuilder, JoinedRoomBuilder, KnockedRoomBuilder, LeftRoomBuilder};
use serde_json::{Value, json};

use super::*;

/// A read that failed waits twice as long each time, up to a bound.
#[test]
fn failed_reads_wait_longer_each_time() {
    assert_eq!(retry_wait(1), 30_000);
    assert_eq!(retry_wait(2), 60_000);
    assert_eq!(retry_wait(5), 480_000);
    assert_eq!(retry_wait(6), LONGEST_WAIT_MS);
    assert_eq!(retry_wait(u32::MAX), LONGEST_WAIT_MS);
}

const HOST: &str = "@hana:hs.test";

fn tea() -> &'static RoomId {
    room_id!("!tea:hs.test")
}

struct Following {
    server: MatrixMockServer,
    client: Client,
    keys: Keys,
    requests: Requests,
    events: mpsc::UnboundedReceiver<AccountEvent>,
}

impl Drop for Following {
    fn drop(&mut self) {
        self.requests.stop();
    }
}

fn member(user: &str, sender: &str, content: &Value) -> Value {
    json!({
        "type": "m.room.member",
        "state_key": user,
        "sender": sender,
        "event_id": format!("$member-{}", user.len()),
        "origin_server_ts": 1_000,
        "content": content,
    })
}

fn state(kind: &str, content: &Value) -> Value {
    json!({
        "type": kind,
        "state_key": "",
        "sender": HOST,
        "event_id": format!("${kind}"),
        "origin_server_ts": 1_000,
        "content": content,
    })
}

impl Following {
    async fn new() -> Self {
        Self::with(None).await
    }

    async fn with(lookups: Option<RoomSettingsLookups>) -> Self {
        let server = MatrixMockServer::new().await;
        let client = server.client_builder().build().await;
        server.mock_room_state_encryption().plain().mount().await;
        let keys = Keys::default();
        let (events, rx) = mpsc::unbounded_channel();
        let acct = AcctId::new_random();
        let (requests, _handlers) = Requests::start(Parts {
            acct,
            client: client.clone(),
            keys: keys.clone(),
            ids: None,
            lookups: None,
            read_only: ReadOnly::new(client.clone(), keys.clone(), acct, lookups),
            events,
        });
        Self {
            server,
            client,
            keys,
            requests,
            events: rx,
        }
    }

    fn me(&self) -> String {
        self.client.user_id().expect("signed in").to_string()
    }

    /// The account is in the room, whose join rule is `rule`, with `power`.
    async fn joined(&self, rule: &str, power: i64) {
        let me = self.me();
        let mut room = JoinedRoomBuilder::new(tea());
        for event in [
            json!({
                "type": "m.room.create", "state_key": "", "sender": HOST,
                "event_id": "$create", "origin_server_ts": 1,
                "content": { "room_version": "10", "creator": HOST },
            }),
            member(&me, &me, &json!({ "membership": "join" })),
            state("m.room.join_rules", &json!({ "join_rule": rule })),
            state(
                "m.room.power_levels",
                &json!({ "users": { HOST: 100, &me: power }, "invite": 50, "kick": 50, "ban": 60 }),
            ),
        ] {
            let event: Raw<AnySyncStateEvent> =
                Raw::new(&event).expect("an event").cast_unchecked();
            room = room.add_state_event(event);
        }
        self.server.sync_room(&self.client, room).await;
    }

    /// The homeserver says that `people` ask, each with a reason and a time.
    async fn asking(&self, people: &[(&str, Option<&str>, u64)]) {
        let chunk: Vec<Value> = people
            .iter()
            .map(|(user, reason, at)| {
                let mut content = json!({ "membership": "knock", "displayname": "Guest" });
                if let Some(reason) = reason {
                    content["reason"] = json!(reason);
                }
                let mut event = member(user, user, &content);
                event["origin_server_ts"] = json!(at);
                event["room_id"] = json!(tea());
                event
            })
            .collect();
        self.answers(&json!({ "chunk": chunk })).await;
    }

    async fn answers(&self, body: &Value) {
        Mock::given(method("GET"))
            .and(path_regex("/members$"))
            .and(query_param("membership", "knock"))
            .respond_with(ResponseTemplate::new(200).set_body_json(body))
            .mount(self.server.server())
            .await;
    }

    /// How often the list was asked for.
    async fn reads(&self) -> usize {
        let all = self.server.server().received_requests().await;
        all.unwrap_or_default()
            .iter()
            .filter(|request| request.url.path().ends_with("/members"))
            .count()
    }

    async fn event(&mut self) -> AccountEvent {
        within(self.events.recv()).await.expect("the task runs")
    }

    async fn list(&mut self) -> RoomRequests {
        match self.event().await {
            AccountEvent::Requests(list) => list,
            other => panic!("a list of requests, not {other:?}"),
        }
    }

    async fn answered(&mut self) -> (&'static str, Option<String>) {
        match self.event().await {
            AccountEvent::Answered(answered) => {
                assert_eq!(answered.room, self.keys.room(tea()));
                (outcome_name(answered.outcome), answered.reason)
            }
            other => panic!("an answer, not {other:?}"),
        }
    }

    /// Nothing reaches the window for a while.
    async fn quiet(&mut self) {
        let next = tokio::time::timeout(Duration::from_millis(300), self.events.recv()).await;
        assert!(next.is_err(), "nothing is told");
    }

    /// The account asked to join.
    async fn knocked(&self) {
        let me = self.me();
        let own = member(
            &me,
            &me,
            &json!({ "membership": "knock", "reason": "mine" }),
        );
        let own: Raw<AnyStrippedStateEvent> = Raw::new(&own).expect("an event").cast_unchecked();
        let room = KnockedRoomBuilder::new(tea()).add_state_event(own);
        self.server.sync_room(&self.client, room).await;
    }

    /// The homeserver says that the account's membership is `membership`.
    async fn summary(&self, membership: &str) {
        Mock::given(method("GET"))
            .and(path_regex("summary"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "room_id": tea(), "guest_can_join": false, "num_joined_members": 1,
                "world_readable": false, "join_rule": "knock", "membership": membership,
            })))
            .mount(self.server.server())
            .await;
    }

    /// How often the homeserver was asked for the account's membership.
    async fn looks(&self) -> usize {
        let all = self.server.server().received_requests().await;
        let all = all.unwrap_or_default();
        let looks = all.iter().filter(|r| r.url.path().contains("summary"));
        looks.count()
    }

    /// The account is out of the room by a change `sender` made.
    async fn out(&self, membership: &str, sender: &str, reason: &str) {
        let me = self.me();
        let own = member(
            &me,
            sender,
            &json!({ "membership": membership, "reason": reason }),
        );
        let room = LeftRoomBuilder::new(tea())
            .add_timeline_event(Raw::new(&own).expect("an event").cast_unchecked());
        self.server.sync_room(&self.client, room).await;
    }
}

async fn within<T>(wait: impl Future<Output = T>) -> T {
    tokio::time::timeout(Duration::from_secs(20), wait)
        .await
        .expect("in time")
}

/// The start reads the rooms that take requests, with who asks and why, the
/// newest first, and what the account may answer; a reason goes no further
/// than it is shown.
#[tokio::test]
async fn the_start_lists_who_asks() {
    let mut f = Following::new().await;
    f.joined("knock", 50).await;
    let long = "a".repeat(2_000);
    f.asking(&[
        ("@bo:hs.test", Some("We met\u{202e} at the fair"), 1_000),
        ("@cleo:hs.test", None, 3_000),
        ("@dan:hs.test", Some(&long), 2_000),
    ])
    .await;
    f.quiet().await;
    assert_eq!(f.reads().await, 0, "nothing is read before the list is in");
    f.requests.loaded();
    let list = f.list().await;
    assert_eq!(list.room, f.keys.room(tea()));
    assert!(list.start && list.notices.is_some());
    assert_eq!((list.total, list.told.len()), (3, 3));
    let ids: Vec<_> = list
        .people
        .iter()
        .map(|p| p.person.id.as_deref().unwrap_or_default())
        .collect();
    assert_eq!(ids, ["@cleo:hs.test", "@dan:hs.test", "@bo:hs.test"]);
    let [cleo, dan, bo] = &list.people[..] else {
        panic!("three ask");
    };
    assert_eq!((cleo.reason.as_deref(), cleo.cut), (None, false));
    assert!(dan.cut);
    assert!(dan.reason.as_ref().is_some_and(|r| r.len() < long.len()));
    assert!(bo.reason.as_ref().is_some_and(|r| !r.contains('\u{202e}')));
    // Power 50 invites and removes; a ban takes 60.
    assert!(cleo.lets_in && cleo.turns_down && !cleo.bans && cleo.told);
}

/// A room without requests by its rule, and one where the account may answer
/// nobody, are not read.
#[tokio::test]
async fn rooms_that_are_not_the_accounts_to_answer_are_not_read() {
    for (rule, power) in [("invite", 100), ("public", 100), ("knock", 0)] {
        let mut f = Following::new().await;
        f.joined(rule, power).await;
        f.asking(&[("@bo:hs.test", None, 1_000)]).await;
        f.requests.loaded();
        f.quiet().await;
        assert_eq!(f.reads().await, 0, "{rule} with power {power}");
    }
}

/// A request whose text a moderator deleted still waits; entries of another
/// membership, and what is no event, do not count.
#[tokio::test]
async fn a_deleted_reason_is_still_a_request() {
    let mut f = Following::new().await;
    f.joined("knock", 100).await;
    let mut deleted = member(
        "@bo:hs.test",
        "@bo:hs.test",
        &json!({ "membership": "knock" }),
    );
    deleted["room_id"] = json!(tea());
    deleted["unsigned"] = json!({
        "redacted_because": {
            "type": "m.room.redaction", "sender": HOST, "event_id": "$r",
            "room_id": tea(), "origin_server_ts": 5, "redacts": "$member-11",
            "content": { "redacts": "$member-11" },
        },
    });
    let mut left = member(
        "@cleo:hs.test",
        "@cleo:hs.test",
        &json!({ "membership": "leave" }),
    );
    left["room_id"] = json!(tea());
    f.answers(&json!({ "chunk": [deleted, left, { "type": 7 }] }))
        .await;
    f.requests.loaded();
    let list = f.list().await;
    assert_eq!((list.total, list.people.len()), (1, 1));
    assert_eq!(list.people[0].reason, None);
}

/// A failed read is not an empty list.
#[tokio::test]
async fn a_failed_read_tells_nothing() {
    let mut f = Following::new().await;
    f.joined("knock", 100).await;
    Mock::given(method("GET"))
        .and(path_regex("/members$"))
        .respond_with(ResponseTemplate::new(500))
        .mount(f.server.server())
        .await;
    f.requests.loaded();
    f.quiet().await;
    assert_eq!(f.reads().await, 1, "and it is not tried again at once");
}

/// A room that starts to take requests is read when the sync says so.
#[tokio::test]
async fn a_change_of_the_rule_reads_the_room() {
    let mut f = Following::new().await;
    f.joined("invite", 100).await;
    f.asking(&[("@bo:hs.test", None, 1_000)]).await;
    f.requests.loaded();
    f.quiet().await;
    f.joined("knock", 100).await;
    let list = f.list().await;
    assert_eq!((list.total, list.start), (1, false));
}

/// Somebody who let the account in, turned it down or banned it is told
/// apart, with the reason they gave.
#[tokio::test]
async fn the_account_hears_what_became_of_its_request() {
    let mut f = Following::new().await;
    f.knocked().await;
    f.out("leave", HOST, "Full").await;
    assert_eq!(f.answered().await, ("turned_down", Some("Full".to_owned())));

    f.knocked().await;
    f.out("ban", HOST, "Spam").await;
    assert_eq!(f.answered().await, ("banned", Some("Spam".to_owned())));

    f.knocked().await;
    f.server
        .sync_room(&f.client, InvitedRoomBuilder::new(tea()))
        .await;
    assert_eq!(f.answered().await, ("let_in", None));

    f.knocked().await;
    f.server
        .sync_room(&f.client, JoinedRoomBuilder::new(tea()))
        .await;
    assert_eq!(f.answered().await.0, "joined");
    f.server
        .sync_room(&f.client, LeftRoomBuilder::new(tea()))
        .await;
    f.quiet().await;
}

/// A request that ended while no sync could tell of it does not wait for
/// ever: the homeserver is asked after the start. Who ended it is not
/// known, and the reason of an earlier refusal is not given for it.
#[tokio::test]
async fn a_request_that_ended_unseen_is_noticed() {
    for (says, told) in [("leave", "ended"), ("ban", "banned")] {
        let mut f = Following::new().await;
        f.knocked().await;
        f.out("leave", HOST, "Full").await;
        assert_eq!(f.answered().await.0, "turned_down");
        f.knocked().await;
        f.summary(says).await;
        f.requests.loaded();
        assert_eq!(f.answered().await, (told, None));
        let state = f.client.get_room(tea()).expect("known").state();
        assert_ne!(state, RoomState::Knocked);
    }
}

/// A look at all requests that comes in between does not put off the second
/// question about one that ended.
#[test]
fn looks_in_between_put_nothing_off() {
    let room = tea().to_owned();
    let mut mine = Mine::default();
    mine.rooms.insert(room.clone());
    assert!(!mine.is_over(&room, 1_000));
    assert_eq!(mine.look, Some(1_000 + DOUBT_MS));
    mine.look_at_all = Some(1_100);
    assert_eq!(mine.due(1_100), std::slice::from_ref(&room));
    assert!(!mine.is_over(&room, 1_100));
    assert_eq!(mine.look, Some(1_000 + DOUBT_MS));
    assert_eq!(mine.due(1_000 + DOUBT_MS), std::slice::from_ref(&room));
    assert!(mine.is_over(&room, 1_000 + DOUBT_MS));
}

/// One that still waits, or of which the homeserver says nothing, is left
/// as it is.
#[tokio::test]
async fn a_request_that_waits_is_left_alone() {
    for says in [Some("knock"), None] {
        let mut f = Following::new().await;
        f.knocked().await;
        if let Some(says) = says {
            f.summary(says).await;
        }
        f.requests.loaded();
        f.quiet().await;
        let state = f.client.get_room(tea()).expect("known").state();
        assert_eq!(state, RoomState::Knocked);
    }
}

/// What the account did before it asked, told by a sync that comes after,
/// is no answer to the request.
#[tokio::test]
async fn a_late_word_of_an_earlier_leave_is_no_answer() {
    let mut f = Following::new().await;
    let me = f.me();
    f.out("leave", &me, "").await;
    // As the SDK does once its request to join is answered.
    let room = f.client.get_room(tea()).expect("known");
    let noted = note_state(&room, |_| true, RoomState::Knocked).await;
    assert!(noted.expect("a store"));
    f.requests.own().asked(f.keys.room(tea()));
    tokio::task::yield_now().await;
    f.out("leave", &me, "").await;
    f.quiet().await;

    f.knocked().await;
    f.out("leave", HOST, "Full").await;
    assert_eq!(f.answered().await.0, "turned_down");
}

/// A request the account took back on this computer ends without a word;
/// one it took back elsewhere is told as withdrawn, not as turned down.
#[tokio::test]
async fn a_request_taken_back_is_no_refusal() {
    let mut f = Following::new().await;
    f.knocked().await;
    let me = f.me();
    f.out("leave", &me, "").await;
    assert_eq!(f.answered().await.0, "withdrawn");

    f.knocked().await;
    f.requests.own().withdrew(f.keys.room(tea()));
    tokio::task::yield_now().await;
    f.quiet().await;
    f.out("leave", &me, "").await;
    f.quiet().await;
}

/// An answer can come by the sync before the reply to the request itself,
/// which then stands in the store in its place. The homeserver's word
/// settles it, after the time in which the sync may only be late.
#[tokio::test]
async fn an_answer_faster_than_the_reply_is_noticed() {
    for (says, told, state) in [
        ("invite", "let_in", RoomState::Invited),
        ("join", "joined", RoomState::Joined),
    ] {
        let mut f = Following::new().await;
        f.knocked().await;
        f.summary(says).await;
        f.requests.loaded();
        assert_eq!(f.answered().await, (told, None));
        assert_eq!(f.client.get_room(tea()).expect("known").state(), state);
        assert_eq!(f.looks().await, 2, "asked again before it is told");
        f.quiet().await;
        assert_eq!(f.looks().await, 2, "and not after");
    }
}

/// The sync told of the request before the task heard that it went out: an
/// end that the account made elsewhere is told, and not taken for the word
/// of a sync that is behind.
#[tokio::test]
async fn a_request_the_sync_told_first_ends_as_any_other() {
    let mut f = Following::new().await;
    f.knocked().await;
    f.quiet().await;
    f.requests.own().asked(f.keys.room(tea()));
    f.quiet().await;
    let me = f.me();
    f.out("leave", &me, "").await;
    assert_eq!(f.answered().await.0, "withdrawn");
}

/// A room that a setting makes read-only has no list any more, and has one
/// again, which is no news, when the setting goes. Nothing is asked of the
/// homeserver for a setting that changes nothing here.
#[tokio::test]
async fn a_changed_setting_takes_the_list_away_and_back() {
    let read_only = Arc::new(AtomicBool::new(false));
    let now = Arc::clone(&read_only);
    let (route, mut asked) = RoomSettingsLookups::channel();
    tokio::spawn(async move {
        while let Some(request) = asked.recv().await {
            if let Some(lookup) = request.into_lookup() {
                let value = json!(now.load(Ordering::Relaxed));
                let answer = lookup.keys.iter().map(|_| Some(value.clone())).collect();
                let _gone = lookup.reply.send(answer);
            }
        }
    });
    let mut f = Following::with(Some(route)).await;
    f.joined("knock", 50).await;
    f.asking(&[("@bo:hs.test", None, 1_000)]).await;
    f.requests.loaded();
    assert_eq!(f.list().await.total, 1);
    f.requests.settings_changed();
    f.quiet().await;
    assert_eq!(f.reads().await, 1);

    read_only.store(true, Ordering::Relaxed);
    f.requests.settings_changed();
    assert_eq!(f.list().await.total, 0);
    assert_eq!(f.reads().await, 1, "it is not asked who asks");

    read_only.store(false, Ordering::Relaxed);
    f.requests.settings_changed();
    let list = f.list().await;
    assert_eq!((list.total, list.start), (1, true));
}
