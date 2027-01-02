// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests of finding who came into a room lately
//! (`kyubi_matrix::account::newcomers`, D1262) against a homeserver that
//! holds a room's member events: what it is asked for, how what an event
//! says reaches the core, who is left out, and where the reading ends.

use std::sync::{Arc, Mutex};

use kyubi_core::moderation::Act;
use kyubi_core::sweep::range;
use kyubi_matrix::account::deleting::Who;
use kyubi_matrix::account::moderation::{Failure, Stopper, stopper};
use kyubi_matrix::account::newcomers::{Arrived, Search, run};
use kyubi_matrix::account::rows::{Keys, RoomKey};
use matrix_sdk::Client;
use matrix_sdk::ruma::api::MatrixVersion;
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{RoomId, UserId};
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk::test_utils::wiremock::matchers::path_regex;
use matrix_sdk::test_utils::wiremock::{Mock, Request, Respond, ResponseTemplate};
use matrix_sdk_test::JoinedRoomBuilder;
use serde_json::{Value, json};

const ROOM: &str = "!room:a.example";
const ADA: &str = "@ada:a.example";
const BEN: &str = "@ben:spam.example";
const CLEO: &str = "@cleo:spam.example";
const DORA: &str = "@dora:b.example";
/// The clock of these tests: every event is so many minutes before it.
const NOW: u64 = 1_000_000_000_000;
const MINUTE: u64 = 60_000;
/// How many events a page of this homeserver has.
const PAGE: usize = 3;

/// A room's events, the newest first, and what was asked of it.
#[derive(Clone, Default)]
struct Room {
    /// What stops the search once the first page was asked for.
    stops: Arc<Mutex<Option<Stopper>>>,
    events: Arc<Mutex<Vec<Value>>>,
    pages: Arc<Mutex<Vec<Value>>>,
    unreadable: Arc<Mutex<bool>>,
}

impl Respond for Room {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        if *self.unreadable.lock().expect("lock") {
            return ResponseTemplate::new(403)
                .set_body_json(json!({ "errcode": "M_FORBIDDEN", "error": "no" }));
        }
        let query = |name: &str| {
            let mut pairs = request.url.query_pairs();
            pairs.find(|(key, _)| key == name).map(|(_, value)| value)
        };
        assert_eq!(query("dir").as_deref(), Some("b"));
        let filter = query("filter").and_then(|filter| serde_json::from_str(&filter).ok());
        let filter: Value = filter.unwrap_or_default();
        self.pages.lock().expect("lock").push(filter);
        if let Some(stopper) = self.stops.lock().expect("lock").take() {
            stopper.stop();
        }
        let from: usize = query("from").map_or(0, |from| from.parse().expect("a token"));
        let events = self.events.lock().expect("lock").clone();
        let chunk: Vec<&Value> = events.iter().skip(from).take(PAGE).collect();
        let mut body = json!({ "start": "0", "chunk": chunk });
        if events.len() > from + PAGE {
            body["end"] = json!((from + PAGE).to_string());
        }
        ResponseTemplate::new(200).set_body_json(body)
    }
}

/// `who` has `membership` since `ago` minutes, by an event whose `unsigned`
/// is `unsigned`.
fn member(who: &str, membership: &str, ago: u64, unsigned: impl Into<Value>) -> Value {
    json!({
        "event_id": format!("${ago}"), "sender": who, "state_key": who,
        "type": "m.room.member", "content": { "membership": membership },
        "origin_server_ts": NOW - ago * MINUTE, "room_id": ROOM,
        "unsigned": unsigned.into(),
    })
}

/// What an event says that replaced one of `membership`.
fn after(membership: &str) -> Value {
    json!({ "prev_content": { "membership": membership }, "replaces_state": "$before" })
}

struct Fixture {
    server: MatrixMockServer,
    client: Client,
    keys: Keys,
    room: Room,
}

/// A room with these member events, the newest first, where Ada and this
/// account have power, on a homeserver of `version`.
async fn fixture(version: MatrixVersion, events: Vec<Value>) -> Fixture {
    let server = MatrixMockServer::new().await;
    let builder = server.client_builder().server_versions(vec![version]);
    let client = builder.build().await;
    let room = Room::default();
    *room.events.lock().expect("lock") = events;
    serve(&server, ROOM, &room).await;
    join(&server, &client, id()).await;
    Fixture {
        server,
        client,
        keys: Keys::default(),
        room,
    }
}

/// The account is in `room`, where Ada and it have power.
async fn join(server: &MatrixMockServer, client: &Client, room: &RoomId) {
    let me = client.user_id().expect("logged in").to_string();
    let state = |kind: &str, content: Value| {
        Raw::new(&json!({
            "type": kind, "state_key": "", "content": content, "sender": ADA,
            "event_id": format!("${kind}"), "origin_server_ts": 1,
        }))
        .expect("an event")
        .cast_unchecked()
    };
    let builder = JoinedRoomBuilder::new(room)
        .add_state_event(state(
            "m.room.create",
            json!({ "creator": ADA, "room_version": "10" }),
        ))
        .add_state_event(state(
            "m.room.power_levels",
            json!({ "users": { ADA: 50, me.as_str(): 50 } }),
        ));
    server.sync_room(client, builder).await;
}

/// Has `room` answer for the events of the room `id`.
async fn serve(server: &MatrixMockServer, id: &str, room: &Room) {
    // However the ID is escaped in the path.
    let name = id
        .trim_start_matches('!')
        .split(':')
        .next()
        .expect("a name");
    let path = format!("/rooms/[^/]*{name}[^/]*/messages$");
    Mock::given(path_regex(path))
        .respond_with(room.clone())
        .mount(server.server())
        .await;
}

fn id() -> &'static RoomId {
    <&RoomId>::try_from(ROOM).expect("room ID")
}

/// Who came into `rooms` in the last ten minutes.
fn search(rooms: Vec<RoomKey>, act: Act, who: Vec<Who>) -> Search {
    Search {
        rooms,
        range: range(Some("10m"), None, false, NOW).expect("a span"),
        act,
        who,
    }
}

impl Fixture {
    /// The account is in `room` too, whose events are those of `served`.
    async fn join(&self, room: &str, served: &Room) {
        let id = <&RoomId>::try_from(room).expect("room ID");
        join(&self.server, &self.client, id).await;
        serve(&self.server, room, served).await;
    }

    async fn found(&self, act: Act, who: Vec<Who>) -> Arrived {
        let search = search(vec![self.keys.room(id())], act, who);
        let (_stopper, stop) = stopper();
        let found = run(&self.client, &self.keys, &search, stop).await;
        found.expect("it was not stopped")
    }

    /// The user IDs found, and of how many it is not known.
    async fn taken(&self, act: Act, who: Vec<Who>) -> (Vec<String>, usize) {
        let found = self.found(act, who).await;
        assert_eq!(found.missed, [], "every room was read");
        let mut people: Vec<_> = found.people.into_iter().map(|p| p.id).collect();
        people.sort();
        (people, found.unclear)
    }
}

/// Who joined in the span is found, over several pages and by the member
/// events alone; whoever changed their name, was there before, has power or
/// is the account itself is not. A ban takes those who left again too.
#[tokio::test]
async fn who_came_in_lately_is_found() {
    let me = "@example:localhost";
    let events = vec![
        member(ADA, "join", 1, after("leave")),
        member(me, "join", 2, after("leave")),
        member(DORA, "join", 3, after("join")),
        member(CLEO, "leave", 4, after("join")),
        member(CLEO, "join", 5, after("leave")),
        member(BEN, "join", 6, after("invite")),
        member("@old:b.example", "join", 60, json!({})),
    ];
    let fixture = fixture(MatrixVersion::V1_19, events).await;
    assert_eq!(fixture.client.user_id().map(UserId::as_str), Some(me));
    assert_eq!(
        fixture.taken(Act::Remove, Vec::new()).await,
        (vec![BEN.to_owned()], 0)
    );
    assert_eq!(
        fixture.taken(Act::Ban, Vec::new()).await,
        (vec![BEN.to_owned(), CLEO.to_owned()], 0)
    );
    let pages = fixture.room.pages.lock().expect("lock").clone();
    assert_eq!(pages.len(), 6, "three for each");
    let filter = json!({ "types": ["m.room.member"] });
    assert!(pages.iter().all(|page| *page == filter), "{pages:?}");
}

/// Names and patterns leave out everybody else.
#[tokio::test]
async fn only_those_the_command_names_are_taken() {
    let events = vec![
        member(DORA, "join", 1, json!({})),
        member(CLEO, "join", 2, json!({})),
        member(BEN, "join", 3, json!({})),
    ];
    let fixture = fixture(MatrixVersion::V1_19, events).await;
    let pattern = Who::Pattern("@*:spam.example".to_owned());
    assert_eq!(
        fixture.taken(Act::Ban, vec![pattern]).await,
        (vec![BEN.to_owned(), CLEO.to_owned()], 0)
    );
    let dora = fixture.keys.user(&UserId::parse(DORA).expect("user ID"));
    assert_eq!(
        fixture.taken(Act::Ban, vec![Who::User(dora)]).await,
        (vec![DORA.to_owned()], 0)
    );
}

/// An event that says nothing of what was before it is a first joining only
/// on a homeserver known to say so (CU-11); one that hides what it replaced
/// never is, nor one whose earlier content has no membership.
#[tokio::test]
async fn what_is_not_known_is_counted_and_not_taken() {
    let hidden = json!({ "replaces_state": "$before" });
    let odd = json!({ "prev_content": { "membership": 7 }, "replaces_state": "$before" });
    let silent = || vec![member(BEN, "join", 1, json!({}))];
    for (version, events, taken, unclear) in [
        (MatrixVersion::V1_19, silent(), 1, 0),
        (MatrixVersion::V1_18, silent(), 0, 1),
        // One that names what it replaced shows that this server does.
        (
            MatrixVersion::V1_18,
            vec![
                member(BEN, "join", 1, json!({})),
                member(DORA, "join", 2, after("join")),
            ],
            1,
            0,
        ),
        (
            MatrixVersion::V1_19,
            vec![member(BEN, "join", 1, hidden)],
            0,
            1,
        ),
        (
            MatrixVersion::V1_19,
            vec![member(BEN, "join", 1, odd)],
            0,
            1,
        ),
    ] {
        let fixture = fixture(version, events).await;
        let (people, not_known) = fixture.taken(Act::Ban, Vec::new()).await;
        assert_eq!((people.len(), not_known), (taken, unclear));
    }
}

/// The reading ends after 200 events in a row that are older than the span,
/// and an event of a shape that says nothing keeps none from being read.
#[tokio::test]
async fn the_reading_ends_behind_the_span() {
    let mut events = vec![
        json!({ "type": "m.room.member", "state_key": 3 }),
        member(BEN, "join", 1, json!({ "prev_content": null })),
    ];
    for at in 0..300 {
        events.push(member(DORA, "join", 1000 + at, after("join")));
    }
    let fixture = fixture(MatrixVersion::V1_19, events).await;
    assert_eq!(
        fixture.taken(Act::Ban, Vec::new()).await,
        (vec![BEN.to_owned()], 0)
    );
    let pages = fixture.room.pages.lock().expect("lock").len();
    assert_eq!(pages, 202_usize.div_ceil(PAGE));
}

/// A room that cannot be read is named as such, and a search that is stopped
/// finds nobody.
#[tokio::test]
async fn a_room_that_cannot_be_read_is_said() {
    let fixture = fixture(
        MatrixVersion::V1_19,
        vec![member(BEN, "join", 1, json!({}))],
    )
    .await;
    *fixture.room.unreadable.lock().expect("lock") = true;
    let found = fixture.found(Act::Ban, Vec::new()).await;
    assert_eq!(found.people, [], "nobody came in");
    assert_eq!(
        found.missed,
        [(fixture.keys.room(id()), Failure::Unreadable)]
    );
    *fixture.room.unreadable.lock().expect("lock") = false;
    let search = search(vec![fixture.keys.room(id())], Act::Ban, Vec::new());
    let (stopper, stop) = stopper();
    stopper.stop();
    let found = run(&fixture.client, &fixture.keys, &search, stop).await;
    assert!(found.is_none());
}

/// Each room is judged by itself: who is new in one and was in the other
/// before is found in the first alone, and a room that cannot be read takes
/// nothing from what the others say.
#[tokio::test]
async fn each_room_is_read_by_itself() {
    let (other, lost) = ("!other:a.example", "!lost:a.example");
    let events = vec![member(BEN, "join", 1, json!({}))];
    let fixture = fixture(MatrixVersion::V1_19, events).await;
    for (room, events, unreadable) in [
        (other, vec![member(BEN, "join", 2, after("join"))], false),
        (lost, vec![member(CLEO, "join", 2, json!({}))], true),
    ] {
        let served = Room::default();
        *served.events.lock().expect("lock") = events;
        *served.unreadable.lock().expect("lock") = unreadable;
        fixture.join(room, &served).await;
    }
    let key = |room| {
        fixture
            .keys
            .room(<&RoomId>::try_from(room).expect("room ID"))
    };
    let rooms = vec![key(ROOM), key(other), key(lost)];
    let (_stopper, stop) = stopper();
    let search = search(rooms, Act::Ban, Vec::new());
    let found = run(&fixture.client, &fixture.keys, &search, stop).await;
    let found = found.expect("it was not stopped");
    let people: Vec<_> = found
        .people
        .iter()
        .map(|p| (p.room, p.id.as_str()))
        .collect();
    assert_eq!(people, [(key(ROOM), BEN)]);
    assert_eq!(found.missed, [(key(lost), Failure::Unreadable)]);
}

/// A search that is stopped while a page is on its way asks for no other.
#[tokio::test]
async fn a_stop_ends_the_reading_between_two_pages() {
    let events = (0..9).map(|ago| member(DORA, "join", ago, after("join")));
    let fixture = fixture(MatrixVersion::V1_19, events.collect()).await;
    let (stopper, stop) = stopper();
    *fixture.room.stops.lock().expect("lock") = Some(stopper);
    let search = search(vec![fixture.keys.room(id())], Act::Ban, Vec::new());
    let found = run(&fixture.client, &fixture.keys, &search, stop).await;
    assert!(found.is_none());
    assert_eq!(fixture.room.pages.lock().expect("lock").len(), 1);
}
