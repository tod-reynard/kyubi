// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Being removed from a room, or banned from it (`account/put_out.rs`, D438),
//! against a mock homeserver: what is told of it while the account is
//! connected and of what happened before, what is asked of the homeserver,
//! and what is kept. The rules of the list have their own proofs; these
//! check what the shell hands the core and does with its answers.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use kyubi_core::inbox::removal::{How, rejoins};
use kyubi_core::notify::ListState;
use kyubi_matrix::account::actor::AccountEvent;
use kyubi_matrix::account::levels::Levels;
use kyubi_matrix::account::membership::{self, MembershipChange};
use kyubi_matrix::account::notify::{NotifyFacts, ProfileIds, ThreadsActive};
use kyubi_matrix::account::put_out::{OutOf, Parts, PutOut};
use kyubi_matrix::account::quiet::{self, Quiet};
use kyubi_matrix::account::room_settings::{RoomRequest, RoomSettingsLookups, RoomsOwn};
use kyubi_matrix::account::rows::Keys;
use kyubi_matrix::storage::{AcctId, StoreKey};
use matrix_sdk::ruma::api::client::sync::sync_events::msc4186 as sliding;
use matrix_sdk::ruma::events::direct::OwnedDirectUserIdentifier;
use matrix_sdk::ruma::events::{AnyStrippedStateEvent, AnySyncStateEvent, AnySyncTimelineEvent};
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{OwnedRoomId, RoomId, UserId, room_id};
use matrix_sdk::test_utils::wiremock::matchers::{method, path, path_regex, query_param};
use matrix_sdk::test_utils::wiremock::{Mock, ResponseTemplate};
use matrix_sdk::{Client, RoomState};
use matrix_sdk_base::RequestedRequiredStates;
use matrix_sdk_test::event_factory::EventFactory;
use matrix_sdk_test::{InvitedRoomBuilder, JoinedRoomBuilder, LeftRoomBuilder};
use serde_json::{Value, json};
use tokio::sync::{mpsc, oneshot};

use crate::mock_server::Server;
use crate::restore::MemoryStore;

const WARDEN: &str = "@warden:hs.test";
/// The mock client's own user, `MockClientBuilder`'s default.
const OWN: &str = "@example:localhost";

fn garden() -> &'static RoomId {
    room_id!("!garden:hs.test")
}

fn kitchen() -> &'static RoomId {
    room_id!("!kitchen:hs.test")
}

fn hall() -> &'static RoomId {
    room_id!("!hall:hs.test")
}

/// Now, as a homeserver would stamp an event.
fn now() -> u64 {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    u64::try_from(now.expect("after 1970").as_millis()).expect("fits")
}

/// The account's own membership, set by `sender`.
fn member(name: &str, sender: &str, membership: &str, reason: Option<&str>, at: u64) -> Value {
    let mut content = json!({ "membership": membership });
    if let Some(reason) = reason {
        content["reason"] = json!(reason);
    }
    json!({
        "type": "m.room.member",
        "state_key": OWN,
        "event_id": format!("${name}:hs.test"),
        "sender": sender,
        "origin_server_ts": at,
        "content": content,
    })
}

/// `room` as the first sync brings it, with the warden in it.
fn joined(room: &RoomId) -> JoinedRoomBuilder {
    let state = [
        member("own", OWN, "join", None, 0),
        json!({
            "type": "m.room.member",
            "state_key": WARDEN,
            "event_id": "$warden:hs.test",
            "sender": WARDEN,
            "origin_server_ts": 0,
            "content": { "membership": "join", "displayname": "Warden" },
        }),
        json!({
            "type": "m.room.name",
            "state_key": "",
            "event_id": "$name:hs.test",
            "sender": WARDEN,
            "origin_server_ts": 0,
            "content": { "name": "Garden club" },
        }),
    ];
    state
        .into_iter()
        .map(|event| serde_json::from_value::<Raw<AnySyncStateEvent>>(event).expect("raw"))
        .fold(JoinedRoomBuilder::new(room), |room, event| {
            room.add_state_event(event)
        })
}

/// The settings where every room is at `level`.
fn settings_at(level: &'static str) -> RoomSettingsLookups {
    let values = HashMap::from([
        ("notifications.messages.enabled", json!(true)),
        ("notifications.messages.level", json!(level)),
        ("notifications.details.show_encrypted_text", json!(true)),
        ("notifications.details.show_room", json!(false)),
        ("notifications.details.content", json!("full")),
        ("notifications.details.images", json!(true)),
        ("notifications.details.show_account", json!(true)),
        ("notifications.messages.from_own_accounts", json!(false)),
        ("notifications.quiet.hours", json!(false)),
        ("notifications.quiet.from", json!("22:00")),
        ("notifications.quiet.to", json!("08:00")),
        ("notifications.quiet.days", json!(["monday"])),
        ("notifications.quiet.whole_days", json!([])),
        ("notifications.messages.direct_level", json!("same")),
    ]);
    let (route, mut asked) = RoomSettingsLookups::channel();
    tokio::spawn(async move {
        while let Some(request) = asked.recv().await {
            if let RoomRequest::Rooms(lookup) = request {
                let level = RoomsOwn {
                    value: json!(level),
                    own: false,
                    locked: false,
                    certain: true,
                };
                let _answered = lookup.reply.send(vec![Some(level); lookup.rooms.len()]);
            } else if let Some(lookup) = request.into_lookup() {
                let answer = lookup.keys.iter();
                let answer = answer.map(|key| values.get(key.as_str()).cloned());
                let _answered = lookup.reply.send(answer.collect());
            }
        }
    });
    route
}

/// One session of an account: what follows its rooms, and what that told.
struct Session {
    out: PutOut,
    states: mpsc::UnboundedSender<ListState>,
    whole: Option<oneshot::Sender<()>>,
    heard: mpsc::UnboundedReceiver<AccountEvent>,
}

impl Session {
    async fn start(client: &Client, key: &Arc<StoreKey>) -> Self {
        Self::at_level(client, key, "all").await
    }

    /// A session where every room notifies at `level`.
    async fn at_level(client: &Client, key: &Arc<StoreKey>, level: &'static str) -> Self {
        let (events, heard) = mpsc::unbounded_channel();
        let acct = AcctId::new_random();
        let keys = Keys::default();
        let ids = ProfileIds::default();
        let lookups = Some(settings_at(level));
        let levels = Levels::new(client.clone(), acct, lookups.clone());
        let quiet = Quiet::start(quiet::Parts {
            client: client.clone(),
            acct,
            keys: keys.clone(),
            ids: None,
            lookups: None,
            levels: levels.clone(),
            threads: ThreadsActive::default(),
            events: mpsc::unbounded_channel().0,
            key: Arc::clone(key),
        })
        .await;
        let out = PutOut::start(Parts {
            client: client.clone(),
            acct,
            keys,
            ids,
            own_users: None,
            lookups,
            levels,
            quiet,
            events,
            key: Arc::clone(key),
        })
        .await;
        let (states, mut listed) = mpsc::unbounded_channel();
        let stream = futures_util::stream::poll_fn(move |cx| listed.poll_recv(cx));
        let (whole, all) = oneshot::channel();
        tokio::spawn(out.clone().follow(stream, all));
        let whole = Some(whole);
        Self {
            out,
            states,
            whole,
            heard,
        }
    }

    /// The first sync of a connection is through.
    fn running(&self) {
        for state in [ListState::SettingUp, ListState::Running] {
            self.states.send(state).expect("the task listens");
        }
    }

    /// The next thing told, within a while.
    async fn next(&mut self) -> AccountEvent {
        let event = tokio::time::timeout(Duration::from_secs(20), self.heard.recv()).await;
        event.expect("something is told").expect("the task runs")
    }

    async fn list(&mut self) -> Vec<OutOf> {
        let told = match self.next().await {
            AccountEvent::PutOut(list) => Ok(list),
            other => Err(other),
        };
        told.expect("the list")
    }

    async fn notified(&mut self) -> NotifyFacts {
        let told = match self.next().await {
            AccountEvent::PutOutNotifies(facts) => Ok(*facts),
            other => Err(other),
        };
        told.expect("a notification")
    }

    /// Nothing more is told for a while.
    async fn silent(&mut self) {
        let event = tokio::time::timeout(Duration::from_millis(300), self.heard.recv()).await;
        assert!(event.is_err(), "{event:?}");
    }
}

/// A sync that brings the account's own membership of a room it is out of.
async fn leave(server: &Server, client: &Client, room: &RoomId, event: Value) {
    let event: Raw<AnySyncTimelineEvent> = serde_json::from_value(event).expect("raw");
    let room = LeftRoomBuilder::new(room).add_timeline_event(event);
    server.sync_room(client, room).await;
}

/// The homeserver names `rooms` as those the account is in, once.
async fn names(server: &Server, rooms: &[&RoomId]) {
    Mock::given(method("GET"))
        .and(path("/_matrix/client/v3/joined_rooms"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "joined_rooms": rooms })))
        .up_to_n_times(1)
        .expect(1)
        .mount(server.server())
        .await;
}

/// What the homeserver answers for the account's own membership of `room`.
async fn answers(server: &Server, room: &RoomId, answer: ResponseTemplate) {
    let place = format!(
        "^/_matrix/client/v3/rooms/{}/state/m.room.member/",
        room.as_str().replace(':', "(:|%3A)")
    );
    Mock::given(method("GET"))
        .and(path_regex(place))
        .and(query_param("format", "event"))
        .respond_with(answer)
        .expect(1)
        .mount(server.server())
        .await;
}

fn key() -> Arc<StoreKey> {
    Arc::new(StoreKey::create(&MemoryStore::default(), AcctId::new_random()).expect("a store key"))
}

/// A removal while the account is connected is told at once, with who, why
/// and when, and asks for a notification. Joining again leaves the entry as
/// one that was seen.
#[tokio::test(flavor = "multi_thread")]
async fn a_removal_is_told_with_its_reason() {
    let server = Server::new().await;
    let client = server.client_builder().build().await;
    server.sync_room(&client, joined(garden())).await;
    names(&server, &[garden()]).await;
    let mut session = Session::start(&client, &key()).await;
    session.running();
    session.silent().await;

    let at = now();
    let kick = member("kick", WARDEN, "leave", Some("Off topic"), at);
    leave(&server, &client, garden(), kick).await;
    let list = session.list().await;
    let [out] = list.as_slice() else {
        panic!("{list:?}");
    };
    assert_eq!(out.removal.how, How::Removed);
    assert!(!out.removal.seen && rejoins(&out.removal));
    assert_eq!(out.removal.at, at);
    assert_eq!(out.room.name, "Garden club");
    let by = out.by.as_ref().expect("somebody is named");
    assert_eq!(
        (by.name.as_str(), by.id.as_deref()),
        ("Warden", Some(WARDEN))
    );
    assert_eq!(
        out.reason.as_ref().map(|r| r.text.as_str()),
        Some("Off topic")
    );
    let facts = session.notified().await;
    assert_eq!(facts.event, out.event);
    assert!(facts.push_highlight && facts.body.is_empty());

    server.sync_room(&client, joined(garden())).await;
    let list = session.list().await;
    assert!(list[0].removal.seen, "{list:?}");
    session.silent().await;
}

/// A chat with a name that `m.direct` still names for one person is drawn as
/// a room once the account is put out of it: nobody says who else was there
/// (D1380).
#[tokio::test(flavor = "multi_thread")]
async fn a_chat_it_was_put_out_of_is_drawn_as_a_room() {
    let server = Server::new().await;
    let client = server.client_builder().build().await;
    let warden = UserId::parse(WARDEN).expect("a user ID");
    let direct = EventFactory::new()
        .direct()
        .add_user(OwnedDirectUserIdentifier::from(warden), garden());
    server
        .mock_sync()
        .ok_and_run(&client, |sync| {
            sync.add_joined_room(joined(garden()));
            sync.add_global_account_data(direct);
        })
        .await;
    names(&server, &[garden()]).await;
    let mut session = Session::start(&client, &key()).await;
    session.running();
    session.silent().await;

    let kick = member("kick", WARDEN, "leave", None, now());
    leave(&server, &client, garden(), kick).await;
    let list = session.list().await;
    assert!(list[0].room.direct, "{list:?}");
    assert!(!list[0].room.face.person && list[0].room.face.avatar.is_none());
}

/// The account's own leaving is told nobody, and takes an entry of the room
/// out of the list.
#[tokio::test(flavor = "multi_thread")]
async fn leaving_oneself_is_not_told() {
    let server = Server::new().await;
    let client = server.client_builder().build().await;
    server.sync_room(&client, joined(garden())).await;
    server.sync_room(&client, joined(kitchen())).await;
    names(&server, &[garden(), kitchen()]).await;
    let mut session = Session::start(&client, &key()).await;
    session.running();
    session.silent().await;
    let own = member("bye", OWN, "leave", None, now());
    leave(&server, &client, kitchen(), own).await;
    session.silent().await;

    let kick = member("kick", WARDEN, "leave", None, now());
    leave(&server, &client, garden(), kick).await;
    assert_eq!(session.list().await.len(), 1);
    session.notified().await;
    server.sync_room(&client, joined(garden())).await;
    assert_eq!(session.list().await.len(), 1);
    let own = member("bye", OWN, "leave", None, now());
    leave(&server, &client, garden(), own).await;
    assert_eq!(session.list().await, []);
    session.silent().await;
}

/// What happened while the account was not connected is asked for once its
/// sync runs, of the rooms alone that the homeserver no longer names. It is
/// told, and is no notification; the client's store has the room as left. It
/// is kept for the next session, with what the user has seen.
#[tokio::test(flavor = "multi_thread")]
async fn a_removal_while_closed_is_asked_for() {
    let server = Server::new().await;
    let client = server.client_builder().build().await;
    server.sync_room(&client, joined(garden())).await;
    server.sync_room(&client, joined(kitchen())).await;
    names(&server, &[kitchen()]).await;
    let kick = member("kick", WARDEN, "leave", Some("The club is closing"), 5_000);
    answers(
        &server,
        garden(),
        ResponseTemplate::new(200).set_body_json(kick),
    )
    .await;
    let key = key();
    let mut session = Session::start(&client, &key).await;
    session.running();
    let list = session.list().await;
    assert_eq!(list.len(), 1);
    assert_eq!(
        (list[0].removal.how, list[0].removal.at),
        (How::Removed, 5_000)
    );
    let reason = list[0].reason.as_ref().map(|r| r.text.as_str());
    assert_eq!(reason, Some("The club is closing"));
    session.silent().await;
    let room = client.get_room(garden()).expect("the room is known");
    assert_eq!(room.state(), RoomState::Left);

    session.out.seen(&[list[0].room.room]).await;
    assert!(session.list().await[0].removal.seen);

    // Within the same minute it is not asked again, whatever the sync does.
    session.running();
    session.silent().await;

    let mut next = Session::start(&client, &key).await;
    let kept = next.list().await;
    assert_eq!(kept.len(), 1);
    assert!(kept[0].removal.seen);
    let by = kept[0].by.as_ref().map(|by| by.name.as_str());
    assert_eq!(by, Some("Warden"));
}

/// A ban offers no way back until it is lifted, which tells that alone and is
/// no notification. The sync that brings it is one of sync v2, which has
/// every room one is out of as left, so the ban itself is asked for here.
#[tokio::test(flavor = "multi_thread")]
async fn a_ban_that_is_lifted_is_no_news() {
    let server = Server::new().await;
    let client = server.client_builder().build().await;
    server.sync_room(&client, joined(garden())).await;
    names(&server, &[]).await;
    let ban = member("ban", WARDEN, "ban", None, 5_000);
    let answer = ResponseTemplate::new(200).set_body_json(ban);
    answers(&server, garden(), answer).await;
    let mut session = Session::start(&client, &key()).await;
    session.running();
    let list = session.list().await;
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].removal.how, How::Banned);
    assert!(list[0].reason.is_none() && !rejoins(&list[0].removal));

    let mut lifted = member("unban", WARDEN, "leave", None, now());
    lifted["unsigned"] = json!({ "prev_content": { "membership": "ban" } });
    leave(&server, &client, garden(), lifted).await;
    let list = session.list().await;
    assert_eq!(list[0].removal.how, How::Banned);
    assert!(list[0].removal.lifted && rejoins(&list[0].removal));
    session.silent().await;
}

/// A muted room is told of like any other and asks for no notification,
/// though it is no longer among the rooms whose levels are kept.
#[tokio::test(flavor = "multi_thread")]
async fn a_muted_room_raises_no_notification() {
    let server = Server::new().await;
    let client = server.client_builder().build().await;
    server.sync_room(&client, joined(garden())).await;
    names(&server, &[garden()]).await;
    let mut session = Session::at_level(&client, &key(), "mute").await;
    session.running();
    session.silent().await;
    let kick = member("kick", WARDEN, "leave", None, now());
    leave(&server, &client, garden(), kick).await;
    assert_eq!(session.list().await.len(), 1);
    session.silent().await;
}

/// A join and the removal after it can come with one sync. The client's
/// store never had the account in the room, and the event says that it was.
/// The same event is told once, and one from before the session never.
#[tokio::test(flavor = "multi_thread")]
async fn a_short_stay_is_told_too() {
    let server = Server::new().await;
    let client = server.client_builder().build().await;
    let mut session = Session::start(&client, &key()).await;
    session.running();
    session.silent().await;
    let was_in = |mut event: Value| {
        event["unsigned"] = json!({ "prev_content": { "membership": "join" } });
        event
    };
    let old = was_in(member("old", WARDEN, "leave", None, 5_000));
    leave(&server, &client, kitchen(), old).await;
    session.silent().await;
    let kick = was_in(member("kick", WARDEN, "leave", None, now()));
    for _ in 0..2 {
        leave(&server, &client, garden(), kick.clone()).await;
    }
    let list = session.list().await;
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].removal.how, How::Removed);
    session.notified().await;
    session.silent().await;
}

/// An answer that took so long that the account was back in the room by then
/// changes nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_late_answer_does_not_undo_a_join() {
    let server = Server::new().await;
    let client = server.client_builder().build().await;
    server.sync_room(&client, joined(garden())).await;
    names(&server, &[]).await;
    let kick = member("kick", WARDEN, "leave", None, 5_000);
    let answer = ResponseTemplate::new(200).set_body_json(kick);
    let answer = answer.set_delay(Duration::from_secs(1));
    answers(&server, garden(), answer).await;
    let mut session = Session::start(&client, &key()).await;
    session.running();
    session.silent().await;
    server.sync_room(&client, joined(garden())).await;
    let event = tokio::time::timeout(Duration::from_secs(2), session.heard.recv()).await;
    assert!(event.is_err(), "{event:?}");
    let room = client.get_room(garden()).expect("the room is known");
    assert_eq!(room.state(), RoomState::Joined);
}

/// What the remover calls themselves is cut like every name a stranger chose,
/// and so is their reason.
#[tokio::test(flavor = "multi_thread")]
async fn long_words_are_cut() {
    let server = Server::new().await;
    let client = server.client_builder().build().await;
    let long = json!({
        "type": "m.room.member",
        "state_key": WARDEN,
        "event_id": "$long:hs.test",
        "sender": WARDEN,
        "origin_server_ts": 0,
        "content": { "membership": "join", "displayname": "W".repeat(20_000) },
    });
    let long: Raw<AnySyncStateEvent> = serde_json::from_value(long).expect("raw");
    let room = joined(garden()).add_state_event(long);
    server.sync_room(&client, room).await;
    names(&server, &[garden()]).await;
    let mut session = Session::start(&client, &key()).await;
    session.running();
    session.silent().await;
    let kick = member("kick", WARDEN, "leave", Some(&"r".repeat(20_000)), now());
    leave(&server, &client, garden(), kick).await;
    let list = session.list().await;
    let name = &list[0].by.as_ref().expect("somebody is named").name;
    assert_eq!(name.chars().count(), 101, "a hundred and the mark");
    let reason = list[0].reason.as_ref().expect("a reason");
    assert!(reason.cut && reason.text.len() < 5_000);
    assert_eq!(&session.notified().await.sender_name, name);
}

/// "Join again" asks the account's own homeserver, over a server that a
/// member of the room is on.
#[tokio::test(flavor = "multi_thread")]
async fn joining_again_goes_over_a_members_server() {
    let server = Server::new().await;
    let client = server.client_builder().build().await;
    server.sync_room(&client, joined(garden())).await;
    let kick = member("kick", WARDEN, "leave", None, now());
    leave(&server, &client, garden(), kick).await;
    Mock::given(method("POST"))
        .and(path_regex("^/_matrix/client/v3/join/"))
        .and(query_param("via", "hs.test"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "room_id": garden() })))
        .expect(1)
        .mount(server.server())
        .await;
    let keys = Keys::default();
    let (done, answer) = oneshot::channel();
    membership::rejoin(&client, &keys, keys.room(garden()), done).await;
    let answer = answer.await.expect("an answer");
    assert!(matches!(
        answer,
        Ok(MembershipChange::Joined { space: false })
    ));
}

/// A homeserver that refuses to say leaves the room with nobody named, and
/// one that fails leaves everything as it was.
#[tokio::test(flavor = "multi_thread")]
async fn no_answer_is_no_removal() {
    let server = Server::new().await;
    let client = server.client_builder().build().await;
    server.sync_room(&client, joined(garden())).await;
    server.sync_room(&client, joined(kitchen())).await;
    names(&server, &[]).await;
    let refused = json!({ "errcode": "M_FORBIDDEN", "error": "no" });
    let refused = ResponseTemplate::new(403).set_body_json(refused);
    answers(&server, garden(), refused).await;
    let failed = json!({ "errcode": "M_LIMIT_EXCEEDED", "error": "later" });
    let failed = ResponseTemplate::new(400).set_body_json(failed);
    answers(&server, kitchen(), failed).await;
    let mut session = Session::start(&client, &key()).await;
    session.running();
    let list = session.list().await;
    let [out] = list.as_slice() else {
        panic!("{list:?}");
    };
    assert_eq!(out.removal.how, How::Ended);
    assert!(out.by.is_none() && out.reason.is_none());
    session.silent().await;
    let state = |room| client.get_room(room).map(|room| room.state());
    assert_eq!(state(garden()), Some(RoomState::Left));
    assert_eq!(state(kitchen()), Some(RoomState::Joined));
}

/// A sliding sync that brings `state` of a room, as Synapse sends one that
/// the account was banned from (tried with 1.167.1 on 2026-12-26).
async fn slides(client: &Client, room: &RoomId, state: Vec<Value>) {
    slide_all(client, vec![(room.to_owned(), state)]).await;
}

/// The same of several rooms at once.
async fn slide_all(client: &Client, rooms: Vec<(OwnedRoomId, Vec<Value>)>) {
    let mut answer = sliding::Response::new("1".to_owned());
    for (room, state) in rooms {
        let mut brought = sliding::response::Room::new();
        brought.initial = Some(true);
        brought.required_state = state
            .into_iter()
            .map(|event| serde_json::from_value(event).expect("raw"))
            .collect();
        answer.rooms.insert(room, brought);
    }
    let asked = RequestedRequiredStates::default();
    let taken = client.process_sliding_sync_test_helper(&answer, &asked);
    taken.await.expect("the sync is taken in");
}

fn name(name: &str) -> Value {
    json!({
        "type": "m.room.name",
        "state_key": "",
        "event_id": "$name:hs.test",
        "sender": WARDEN,
        "origin_server_ts": 0,
        "content": { "name": name },
    })
}

/// A ban from a room the client had never heard of is listed as quiet, with
/// who and why, and asks for no notification. A room without a name is
/// marked as such. That the ban was lifted is said, and a new ban of the
/// room is as quiet; all of it is kept for the next session.
#[tokio::test(flavor = "multi_thread")]
async fn a_ban_from_a_room_never_heard_of_is_quiet() {
    let server = Server::new().await;
    let client = server.client_builder().build().await;
    let key = key();
    let mut session = Session::start(&client, &key).await;
    session.running();
    session.silent().await;

    let ban = member("ban", WARDEN, "ban", Some("Spam"), now());
    slides(&client, garden(), vec![ban, name("Garden club")]).await;
    let list = session.list().await;
    let [out] = list.as_slice() else {
        panic!("{list:?}");
    };
    assert!(out.quiet && out.named && !out.removal.seen);
    assert_eq!(out.removal.how, How::Banned);
    assert_eq!(out.room.name, "Garden club");
    // Nobody sent a name of theirs along.
    let by = out.by.as_ref().map(|by| by.name.as_str());
    assert_eq!(by, Some(WARDEN));
    let reason = out.reason.as_ref().map(|r| r.text.as_str());
    assert_eq!(reason, Some("Spam"));
    session.silent().await;

    let ban = member("other", WARDEN, "ban", None, now());
    slides(&client, kitchen(), vec![ban]).await;
    let list = session.list().await;
    assert_eq!(list.len(), 2);
    assert!(list[0].quiet && !list[0].named);
    assert_eq!(list[0].room.address, kitchen().as_str());

    session.out.seen(&[list[1].room.room]).await;
    assert!(session.list().await[1].removal.seen);
    let mut lifted = member("unban", WARDEN, "leave", None, now());
    lifted["unsigned"] = json!({ "prev_content": { "membership": "ban" } });
    slides(&client, garden(), vec![lifted]).await;
    let list = session.list().await;
    assert!(list[1].removal.lifted && list[1].removal.seen, "{list:?}");
    let again = member("again", WARDEN, "ban", None, now());
    slides(&client, garden(), vec![again]).await;
    let list = session.list().await;
    assert_eq!(list.len(), 2);
    let first = &list[0];
    assert!(first.named && first.quiet && !first.removal.lifted && !first.removal.seen);
    session.silent().await;

    let kept = Session::start(&client, &key).await.list().await;
    let of = |list: &[OutOf]| -> Vec<_> {
        list.iter()
            .map(|out| (out.room.address.clone(), out.removal.at, out.removal.seen))
            .collect()
    };
    assert_eq!(of(&kept), of(&list));
    assert!(kept.iter().all(|out| out.quiet));
}

/// A ban from a room the account is in is told as before, beside the quiet
/// ones, and those give way to it in nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_ban_from_ones_own_room_is_not_quiet() {
    let server = Server::new().await;
    let client = server.client_builder().build().await;
    server.sync_room(&client, joined(garden())).await;
    names(&server, &[garden()]).await;
    let mut session = Session::start(&client, &key()).await;
    session.running();
    session.silent().await;
    let ban = member("other", WARDEN, "ban", None, now());
    slides(&client, kitchen(), vec![ban]).await;
    assert!(session.list().await[0].quiet);
    let ban = member("ban", WARDEN, "ban", None, now());
    slides(&client, garden(), vec![ban]).await;
    let list = session.list().await;
    let quiet: Vec<bool> = list.iter().map(|out| out.quiet).collect();
    assert_eq!(quiet, [false, true], "{list:?}");
    assert_eq!(session.notified().await.event, list[0].event);
    session.silent().await;
}

/// The bans the client's store has from before there was a quiet list are
/// taken in at the first start, once, the latest first.
#[tokio::test(flavor = "multi_thread")]
async fn older_bans_are_taken_in_once() {
    let server = Server::new().await;
    let client = server.client_builder().build().await;
    let ban = member("late", WARDEN, "ban", None, 9_000);
    slides(&client, garden(), vec![ban]).await;
    let ban = member("early", WARDEN, "ban", None, 5_000);
    slides(&client, kitchen(), vec![ban]).await;
    let own = member("own", OWN, "ban", None, 6_000);
    slides(&client, room_id!("!attic:hs.test"), vec![own]).await;
    let key = key();
    let mut session = Session::start(&client, &key).await;
    let list = session.list().await;
    let times: Vec<u64> = list.iter().map(|out| out.removal.at).collect();
    assert_eq!(times, [9_000, 5_000]);
    assert!(list.iter().all(|out| out.quiet && !out.removal.seen));
    session.out.seen(&[list[0].room.room]).await;
    session.list().await;
    session.running();
    session.silent().await;

    let mut next = Session::start(&client, &key).await;
    let kept = next.list().await;
    assert_eq!(kept.len(), 2);
    assert!(kept[0].removal.seen && !kept[1].removal.seen);
    next.silent().await;
}

/// A bot bans the account from more rooms than the quiet list keeps, lifts
/// it all and does it again: every ban is still quiet, also of the rooms
/// whose first entry the list has lost, in this session and in the next.
#[tokio::test(flavor = "multi_thread")]
async fn bans_from_many_rooms_stay_quiet_a_second_time() {
    let server = Server::new().await;
    let client = server.client_builder().build().await;
    let key = key();
    let mut session = Session::start(&client, &key).await;
    session.running();
    session.silent().await;
    let started = now();
    let room = |n: u64| RoomId::parse(format!("!r{n}:hs.test")).expect("a room ID");
    let round = async |turn: u64, membership: &str| {
        let events = (0..103).map(|n| {
            let name = format!("e{turn}-{n}");
            let at = started + turn * 1_000 + n;
            let mut event = member(&name, WARDEN, membership, None, at);
            if membership == "leave" {
                event["unsigned"] = json!({ "prev_content": { "membership": "ban" } });
            }
            (room(n), vec![event])
        });
        slide_all(&client, events.collect()).await;
    };
    round(0, "ban").await;
    let first = session.list().await;
    assert_eq!(first.len(), 100);
    assert!(first.iter().all(|out| out.quiet));
    let oldest = first.last().map(|out| out.room.address.clone());
    assert_eq!(oldest.as_deref(), Some("!r3:hs.test"), "the latest stay");
    round(1, "leave").await;
    assert!(session.list().await.iter().all(|out| out.removal.lifted));
    round(2, "ban").await;
    let again = session.list().await;
    assert!(again.len() == 100 && again.iter().all(|out| out.quiet && !out.removal.lifted));
    session.silent().await;

    round(3, "leave").await;
    session.list().await;
    let mut next = Session::start(&client, &key).await;
    next.list().await;
    next.running();
    round(4, "ban").await;
    let list = next.list().await;
    assert!(list.len() == 100 && list.iter().all(|out| out.quiet));
    next.silent().await;
}

/// Whoever bans the account chooses the fields of the event. The SDK takes a
/// new room for joined where one of them is of the wrong kind; the ban is as
/// quiet as another, and the room leaves the lists.
#[tokio::test(flavor = "multi_thread")]
async fn a_ban_that_the_sdk_cannot_read_is_quiet() {
    let server = Server::new().await;
    let client = server.client_builder().build().await;
    let key = key();
    let mut session = Session::start(&client, &key).await;
    session.running();
    session.silent().await;
    let mut event = member("ban", WARDEN, "ban", None, now());
    event["content"]["reason"] = json!(0);
    slides(&client, garden(), vec![event]).await;
    let list = session.list().await;
    assert!(list.len() == 1 && list[0].quiet && list[0].reason.is_none());
    session.silent().await;
    let room = client.get_room(garden()).expect("the room");
    assert_eq!(room.state(), RoomState::Banned);
    assert!(session.out.never_in(garden()).await);
    assert!(!session.out.never_in(kitchen()).await);
}

/// An invitation or a request to join and the ban that ended it can come
/// with one sync, of which only the ban's event tells: it is not quiet. One
/// that was taken back after a stay doesn't hide that the stay had ended.
#[tokio::test(flavor = "multi_thread")]
async fn what_an_event_ended_is_read_from_it() {
    let server = Server::new().await;
    let client = server.client_builder().build().await;
    let key = key();
    server.sync_room(&client, joined(garden())).await;
    let mut session = Session::start(&client, &key).await;
    session.running();
    session.silent().await;
    let after = |name: &str, membership: &str, before: &str| {
        let mut event = member(name, WARDEN, membership, None, now());
        event["unsigned"] = json!({ "prev_content": { "membership": before } });
        event
    };
    for (n, before) in ["invite", "knock"].into_iter().enumerate() {
        let room = RoomId::parse(format!("!{before}:hs.test")).expect("a room ID");
        slides(&client, &room, vec![after(before, "ban", before)]).await;
        let list = session.list().await;
        assert!(list.len() == n + 1 && !list[0].quiet, "{before}");
        session.notified().await;
    }
    slides(&client, garden(), vec![after("gone", "leave", "invite")]).await;
    let list = session.list().await;
    assert!(list.len() == 3 && !list[0].quiet);
    assert_eq!(list[0].removal.how, How::Removed);
}

/// The name of a room one was never in is another's text: it stands on one
/// line, and one of blanks alone is none.
#[tokio::test(flavor = "multi_thread")]
async fn the_name_of_an_unknown_room_is_cleaned() {
    let server = Server::new().await;
    let client = server.client_builder().build().await;
    let mut session = Session::start(&client, &key()).await;
    session.running();
    session.silent().await;
    let ban = |event: &str| member(event, WARDEN, "ban", None, now());
    slides(&client, garden(), vec![name("Free\nmoney"), ban("one")]).await;
    let list = session.list().await;
    assert!(list[0].named);
    assert_eq!(list[0].room.name, "Free money");
    slides(&client, kitchen(), vec![name(" \n "), ban("two")]).await;
    let list = session.list().await;
    assert!(
        !list[0].named && list[0].room.name.is_empty(),
        "{:?}",
        list[0].room.name
    );
}

/// The warden's invitation of the account to `room`.
fn invites(room: &RoomId) -> InvitedRoomBuilder {
    let mut own = member("invite", WARDEN, "invite", None, now());
    own["content"]["is_direct"] = json!(false);
    let name = json!({
        "type": "m.room.name",
        "state_key": "",
        "sender": WARDEN,
        "content": { "name": "Garden club" },
    });
    let who = json!({
        "type": "m.room.member",
        "state_key": WARDEN,
        "sender": WARDEN,
        "content": { "membership": "join", "displayname": "Warden" },
    });
    [own, name, who]
        .into_iter()
        .map(|event| serde_json::from_value::<Raw<AnyStrippedStateEvent>>(event).expect("raw"))
        .fold(InvitedRoomBuilder::new(room), |room, event| {
            room.add_state_event(event)
        })
}

/// An invitation that comes is told once, with who sends it and whether the
/// account is in a direct chat with them (D1248). It asks the homeserver
/// nothing.
#[tokio::test(flavor = "multi_thread")]
async fn an_invitation_is_told_once() {
    let server = Server::new().await;
    let client = server.client_builder().build().await;
    server.sync_room(&client, joined(kitchen())).await;
    names(&server, &[kitchen()]).await;
    let mut session = Session::start(&client, &key()).await;
    session.running();
    session.silent().await;
    server.sync_room(&client, invites(garden())).await;
    let told = match session.next().await {
        AccountEvent::Invited(invitation) => Ok(*invitation),
        other => Err(other),
    };
    let told = told.expect("an invitation");
    assert_eq!(
        (told.sender_name.as_str(), told.room_name.as_str()),
        ("Warden", "Garden club")
    );
    assert!(!told.known && !told.own && told.settings.enabled);
    server.sync_room(&client, invites(garden())).await;
    session.silent().await;
}

/// Somebody the account has a direct chat with is known.
#[tokio::test(flavor = "multi_thread")]
async fn an_invitation_says_whether_its_sender_is_known() {
    let server = Server::new().await;
    let client = server.client_builder().build().await;
    let warden: &UserId = WARDEN.try_into().expect("a user ID");
    let direct = EventFactory::new().direct().add_user(warden, kitchen());
    server
        .mock_sync()
        .ok_and_run(&client, |sync| {
            sync.add_global_account_data(direct)
                .add_joined_room(joined(kitchen()));
        })
        .await;
    names(&server, &[kitchen()]).await;
    let mut session = Session::start(&client, &key()).await;
    session.running();
    session.silent().await;
    server.sync_room(&client, invites(garden())).await;
    let told = session.next().await;
    assert!(
        matches!(&told, AccountEvent::Invited(invitation) if invitation.known),
        "{told:?}"
    );
}

/// The first syncs of a new login bring old invitations, a hundred rooms at a
/// time, and tell of none until the list is whole.
/// An account that knew rooms is told of those that came while it was away.
#[tokio::test(flavor = "multi_thread")]
async fn a_first_sync_tells_of_no_invitation() {
    let server = Server::new().await;
    let client = server.client_builder().build().await;
    let mut session = Session::start(&client, &key()).await;
    server.sync_room(&client, joined(kitchen())).await;
    session.running();
    server.sync_room(&client, invites(garden())).await;
    session.silent().await;
    let whole = session.whole.take().expect("once");
    whole.send(()).expect("the task listens");
    session.silent().await;
    server.sync_room(&client, invites(hall())).await;
    let told = session.next().await;
    assert!(matches!(told, AccountEvent::Invited(_)), "{told:?}");

    let server = Server::new().await;
    let client = server.client_builder().build().await;
    server.sync_room(&client, joined(kitchen())).await;
    let mut session = Session::start(&client, &key()).await;
    server.sync_room(&client, invites(garden())).await;
    let told = session.next().await;
    assert!(matches!(told, AccountEvent::Invited(_)), "{told:?}");
}
