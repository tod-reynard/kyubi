// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests of what a space browser lists before, while and after its
//! homeserver answers (`kyubi_matrix::account::spaces`, D1440), against
//! matrix-sdk's `MatrixMockServer`: what the account holds is there at once
//! and asks for nothing, pages fill in the rest where it belongs, the last
//! answer is kept sealed for the next time, and a page that takes long holds
//! nothing else up. Every identifier is synthetic.

use std::sync::Arc;
use std::time::Duration;

use kyubi_core::layout::AcctRef;
use kyubi_core::space::{BrowserContext, HierarchyPermit, hierarchy_permit};
use kyubi_matrix::account::actor::AccountEvent;
use kyubi_matrix::account::rows::Keys;
use kyubi_matrix::account::spaces::{
    Hierarchies, HierarchyError, HierarchyUpdate, Membership, Paging, SpaceChild, SpaceTarget,
};
use kyubi_matrix::storage::{AcctId, StoreKey};
use matrix_sdk::Client;
use matrix_sdk::ruma::events::AnySyncStateEvent;
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{RoomId, RoomVersionId};
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk::test_utils::wiremock::ResponseTemplate;
use matrix_sdk_test::event_factory::EventFactory;
use matrix_sdk_test::{JoinedRoomBuilder, LeftRoomBuilder};
use serde_json::{Value, json};
use tokio::sync::mpsc;

use crate::restore::MemoryStore;

const SPACE: &str = "!space:a.example";
const MINE: &str = "!mine:b.example";
const FIRST: &str = "!first:c.example";
const LAST: &str = "!last:d.example";
const OTHER: &str = "!other:e.example";

fn id(room: &str) -> &RoomId {
    <&RoomId>::try_from(room).expect("a room ID")
}

/// The browser's account and space.
fn context() -> BrowserContext {
    BrowserContext {
        account: AcctRef::new(1),
        space: 7,
    }
}

/// What lets the browser ask for a page.
fn permit() -> HierarchyPermit {
    hierarchy_permit(Some(context()), context().account, context().space)
        .expect("the browser's own account")
}

/// A page that lists `rooms`, and has another one after it if `more`.
fn page(rooms: &[&str], more: bool) -> Value {
    let summary = |id: &str, kind: Option<&str>, children: Vec<Value>| {
        let mut room = json!({
            "room_id": id,
            "name": format!("{id} by the server"),
            "num_joined_members": 3,
            "world_readable": false,
            "guest_can_join": false,
            "join_rule": "public",
            "children_state": children,
        });
        if let Some(kind) = kind {
            room["room_type"] = kind.into();
        }
        room
    };
    let children = rooms.iter().enumerate().map(|(at, room)| child(room, at));
    let space = summary(SPACE, Some("m.space"), children.collect());
    let listed = rooms.iter().map(|room| summary(room, None, Vec::new()));
    let mut page = json!({ "rooms": std::iter::once(space).chain(listed).collect::<Vec<_>>() });
    if more {
        page["next_batch"] = "more".into();
    }
    page
}

/// The space names `room`, as its `at`th.
fn child(room: &str, at: usize) -> Value {
    json!({
        "type": "m.space.child",
        "state_key": room,
        "content": { "via": ["via.example"] },
        "sender": "@admin:a.example",
        "origin_server_ts": 1_000 + at,
    })
}

/// An account's client and its one browser.
struct Browser {
    server: MatrixMockServer,
    client: Client,
    keys: Keys,
    hierarchies: Hierarchies,
    tx: mpsc::UnboundedSender<AccountEvent>,
    rx: mpsc::UnboundedReceiver<AccountEvent>,
    rows: eyeball_im::Vector<SpaceChild>,
    waiting: usize,
    paging: Option<Paging>,
}

impl Browser {
    /// An account in [`MINE`], and in [`SPACE`] if `in_space`.
    async fn new(in_space: bool) -> Self {
        let server = MatrixMockServer::new().await;
        let client = server.client_builder().build().await;
        server.mock_room_state_encryption().plain().mount().await;
        let user = client.user_id().expect("logged in").to_owned();
        let factory = EventFactory::new().sender(&user);
        let mine = JoinedRoomBuilder::new(id(MINE))
            .add_state_event(factory.create(&user, RoomVersionId::V11))
            .add_state_event(factory.room_name("mine"))
            .add_state_event(factory.member(&user));
        server.sync_room(&client, mine).await;
        if in_space {
            let space = JoinedRoomBuilder::new(id(SPACE))
                .add_state_event(factory.create(&user, RoomVersionId::V11).with_space_type())
                .add_state_event(factory.room_name("space"))
                .add_state_event(factory.member(&user));
            server.sync_room(&client, space).await;
        }
        let (tx, rx) = mpsc::unbounded_channel();
        let key = StoreKey::create(&MemoryStore::default(), AcctId::new_random());
        Self {
            server,
            client,
            keys: Keys::default(),
            hierarchies: Hierarchies::keeping(Arc::new(key.expect("a store key"))),
            tx,
            rx,
            rows: eyeball_im::Vector::new(),
            waiting: 0,
            paging: None,
        }
    }

    /// The space's state names `rooms`, in that order; one without a server
    /// was taken away.
    async fn names(&self, rooms: &[(&str, &[&str])]) {
        let user = self.client.user_id().expect("logged in").to_owned();
        let factory = EventFactory::new().sender(&user);
        let mut space = JoinedRoomBuilder::new(id(SPACE));
        for (at, (room, via)) in rooms.iter().enumerate() {
            let mut event = factory.space_child(id(SPACE).to_owned(), id(room).to_owned());
            event = event.server_ts(1_000 + u64::try_from(at).expect("few rooms"));
            let mut event: Value =
                serde_json::from_str(event.into_raw_sync_state().json().get()).expect("JSON");
            event["content"]["via"] = json!(via);
            let raw = serde_json::value::to_raw_value(&event).expect("JSON");
            space = space.add_state_event(Raw::<AnySyncStateEvent>::from_json(raw));
        }
        self.server.sync_room(&self.client, space).await;
    }

    /// The server answers the next request for a page with `body`.
    async fn answers(&self, body: Value) {
        let mock = self.server.mock_get_hierarchy().ok_json(body);
        mock.mock_once().mount().await;
    }

    /// Opens the browser, a second time too.
    async fn open(&mut self) {
        self.rows.clear();
        let space = SpaceTarget::Room(self.keys.room(id(SPACE)));
        self.hierarchies
            .open(&self.client, &self.keys, &self.tx, 1, space, context())
            .await
            .expect("opened");
        self.take();
    }

    async fn page(&mut self) -> Result<(), HierarchyError> {
        let result = self.hierarchies.page(&self.tx, 1, permit()).await;
        self.take();
        result
    }

    fn take(&mut self) {
        while let Ok(event) = self.rx.try_recv() {
            let AccountEvent::Hierarchy { update, .. } = event else {
                continue;
            };
            match update {
                HierarchyUpdate::Rooms(diffs) => {
                    for diff in diffs {
                        diff.apply(&mut self.rows);
                    }
                }
                HierarchyUpdate::Waiting(waiting) => self.waiting = waiting,
                HierarchyUpdate::Paging(paging) => self.paging = Some(paging),
                _ => {}
            }
        }
    }

    /// The rooms with a row, and how many are waited for.
    fn shown(&self) -> (Vec<String>, usize) {
        let id = |row: &SpaceChild| self.keys.room_id(row.room).expect("a room").to_string();
        (self.rows.iter().map(id).collect(), self.waiting)
    }

    async fn until(&mut self, rooms: &[&str], waiting: usize) {
        let wanted = (rooms.iter().map(|r| (*r).to_owned()).collect(), waiting);
        for _ in 0..100 {
            self.take();
            if self.shown() == wanted {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert_eq!(self.shown(), wanted);
    }

    /// Waits until the first row has this name.
    async fn names_first(&mut self, name: &str) {
        for _ in 0..100 {
            self.take();
            if self.rows[0].name == name {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert_eq!(self.rows[0].name, name);
    }

    /// Joins the first row, which is `room`.
    async fn join_first(&self, room: &str) {
        let mock = self.server.mock_room_join_by_id_or_alias(id(room));
        mock.ok(id(room)).mount().await;
        let first = self.rows[0].room;
        let join = self.hierarchies.join(&self.client, &self.keys, 1, first);
        join.await.expect("joined");
    }

    /// Whether a join named `server`.
    async fn joined_over(&self, server: &str) -> bool {
        let requests = self.server.server().received_requests().await;
        let requests = requests.expect("they are kept").into_iter();
        requests
            .filter(|request| request.url.path().contains("/join/"))
            .any(|request| request.url.query().unwrap_or_default().contains(server))
    }

    /// The queries of the requests for pages.
    async fn asked(&self) -> Vec<String> {
        let requests = self.server.server().received_requests().await;
        let requests = requests.expect("they are kept").into_iter();
        requests
            .filter(|request| request.url.path().ends_with("/hierarchy"))
            .map(|request| request.url.query().unwrap_or_default().to_owned())
            .collect()
    }
}

/// The room the account is in is there as the browser opens, by the name its
/// own client knows, and the two others are waited for. Nothing was asked.
/// The pages then put theirs where the space has them, around it.
#[tokio::test]
async fn what_the_account_holds_is_there_before_the_answer() {
    let mut browser = Browser::new(true).await;
    let via: &[&str] = &["via.example"];
    browser
        .names(&[(FIRST, via), (MINE, via), (LAST, via)])
        .await;
    browser.open().await;
    assert_eq!(browser.shown(), (vec![MINE.to_owned()], 2));
    assert_eq!(browser.rows[0].name, "mine");
    assert_eq!(browser.rows[0].membership, Membership::Joined);
    assert_eq!(browser.asked().await, Vec::<String>::new());

    browser.answers(page(&[LAST], true)).await;
    browser.page().await.expect("a page");
    assert_eq!(
        browser.shown(),
        (vec![MINE.to_owned(), LAST.to_owned()], 1),
        "the row that was there keeps its place"
    );
    assert_eq!(browser.paging, Some(Paging::Idle { end: false }));

    browser.answers(page(&[FIRST, MINE], false)).await;
    browser.page().await.expect("the last page");
    let all = [FIRST, MINE, LAST].map(str::to_owned).to_vec();
    assert_eq!(browser.shown(), (all, 0));
    assert_eq!(browser.rows[1].name, "mine", "its own facts");
    assert_eq!(browser.paging, Some(Paging::Idle { end: true }));
}

/// A room that the whole answer leaves out is no longer waited for: the
/// homeserver doesn't say what the account may not see.
#[tokio::test]
async fn nothing_is_waited_for_after_the_answer() {
    let mut browser = Browser::new(true).await;
    let via: &[&str] = &["via.example"];
    browser.names(&[(FIRST, via), (LAST, via)]).await;
    browser.open().await;
    assert_eq!(browser.shown(), (Vec::new(), 2));
    browser.answers(page(&[LAST], false)).await;
    browser.page().await.expect("a page");
    assert_eq!(browser.shown(), (vec![LAST.to_owned()], 0));
}

/// The homeserver's answer is there when the browser opens again, for a space
/// the account isn't in too, and the next whole answer takes its place. In
/// the store it is under a name and in a form that say nothing.
#[tokio::test]
async fn the_last_answer_is_kept() {
    let mut browser = Browser::new(false).await;
    browser.open().await;
    assert_eq!(browser.shown(), (Vec::new(), 0));
    browser.answers(page(&[FIRST, LAST], false)).await;
    browser.page().await.expect("a page");

    browser.open().await;
    let kept = [FIRST, LAST].map(str::to_owned).to_vec();
    assert_eq!(browser.shown(), (kept, 0));
    assert_eq!(browser.rows[0].name, format!("{FIRST} by the server"));
    assert_eq!(browser.rows[0].members, 3);
    assert_eq!(browser.asked().await.len(), 1, "opening asks nothing");

    browser.answers(page(&[OTHER, LAST], false)).await;
    browser.page().await.expect("a page");
    let now = [OTHER, LAST].map(str::to_owned).to_vec();
    assert_eq!(browser.shown(), (now.clone(), 0));
    browser.open().await;
    assert_eq!(browser.shown(), (now, 0), "the old answer is gone");
}

/// What one account kept opens under no other store key, and without one
/// nothing is kept at all.
#[tokio::test]
async fn another_key_opens_nothing() {
    let mut browser = Browser::new(false).await;
    browser.open().await;
    browser.answers(page(&[FIRST], false)).await;
    browser.page().await.expect("a page");

    let other = StoreKey::create(&MemoryStore::default(), AcctId::new_random());
    browser.hierarchies = Hierarchies::keeping(Arc::new(other.expect("a store key")));
    browser.open().await;
    assert_eq!(browser.shown(), (Vec::new(), 0));
    browser.hierarchies = Hierarchies::default();
    browser.open().await;
    assert_eq!(browser.shown(), (Vec::new(), 0));
}

/// A kept room that the space names no more has no row, also where the space
/// names none at all now.
#[tokio::test]
async fn a_room_taken_from_the_space_does_not_come_back() {
    let mut browser = Browser::new(true).await;
    let via: &[&str] = &["via.example"];
    browser.names(&[(FIRST, via), (LAST, via)]).await;
    browser.open().await;
    browser.answers(page(&[FIRST, LAST], false)).await;
    browser.page().await.expect("a page");

    browser.names(&[(FIRST, &[])]).await;
    browser.open().await;
    assert_eq!(browser.shown(), (vec![LAST.to_owned()], 0));
    browser.names(&[(LAST, &[])]).await;
    browser.until(&[], 0).await;
    browser.open().await;
    assert_eq!(browser.shown(), (Vec::new(), 0));
}

/// An open browser follows the space's state and the account's rooms.
#[tokio::test]
async fn an_open_browser_follows_the_state() {
    let mut browser = Browser::new(true).await;
    browser.open().await;
    assert_eq!(browser.shown(), (Vec::new(), 0));
    browser.names(&[(MINE, &["via.example"])]).await;
    browser.until(&[MINE], 0).await;
    browser.names(&[(FIRST, &["via.example"])]).await;
    browser.until(&[MINE], 1).await;
    let user = browser.client.user_id().expect("logged in").to_owned();
    let factory = EventFactory::new().sender(&user);
    let first = JoinedRoomBuilder::new(id(FIRST))
        .add_state_event(factory.create(&user, RoomVersionId::V11))
        .add_state_event(factory.room_name("first"))
        .add_state_event(factory.member(&user));
    browser.server.sync_room(&browser.client, first).await;
    // Its time is the older one, so it stands first.
    for _ in 0..100 {
        browser.take();
        if browser.rows.len() == 2 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(browser.waiting, 0);
    assert!(browser.rows.iter().any(|row| row.name == "first"));
}

/// A page that fails says so and takes nothing away, and the next try can
/// succeed.
#[tokio::test]
async fn a_failed_page_takes_nothing_away() {
    let mut browser = Browser::new(true).await;
    let via: &[&str] = &["via.example"];
    browser.names(&[(FIRST, via), (MINE, via)]).await;
    browser.open().await;
    let fails = browser.server.mock_get_hierarchy().error500();
    fails.mock_once().mount().await;
    assert_eq!(browser.page().await, Err(HierarchyError::Failed));
    assert_eq!(browser.shown(), (vec![MINE.to_owned()], 1));
    assert_eq!(browser.paging, Some(Paging::Failed));
    browser.answers(page(&[FIRST, MINE], false)).await;
    browser.page().await.expect("a page");
    assert_eq!(browser.rows.len(), 2);
}

/// B1862: where the homeserver has forgotten how far the pages came, they
/// start over and go on from where they were, and the rows stay.
#[tokio::test]
async fn forgotten_pages_start_over() {
    let mut browser = Browser::new(false).await;
    browser.open().await;
    browser.answers(page(&[FIRST], true)).await;
    browser.page().await.expect("the first page");

    let forgotten = json!({ "errcode": "M_INVALID_PARAM", "error": "Unknown pagination token" });
    let forgotten = ResponseTemplate::new(400).set_body_json(forgotten);
    let mock = browser.server.mock_get_hierarchy().respond_with(forgotten);
    mock.mock_once().mount().await;
    browser.answers(page(&[FIRST], true)).await;
    browser.answers(page(&[LAST], false)).await;
    browser.page().await.expect("the second page");
    let both = [FIRST, LAST].map(str::to_owned).to_vec();
    assert_eq!(browser.shown(), (both, 0));
    let from: Vec<bool> = (browser.asked().await.iter())
        .map(|query| query.contains("from="))
        .collect();
    assert_eq!(from, [false, true, false, true]);
}

/// B1860: a page that takes long is a future of its own, which holds nothing
/// of the browsers, and it ends as soon as the browser closes.
#[tokio::test]
async fn a_slow_page_holds_nothing_up() {
    let mut browser = Browser::new(true).await;
    browser.names(&[(MINE, &["via.example"])]).await;
    browser.open().await;
    let slow = ResponseTemplate::new(200)
        .set_body_json(page(&[MINE], false))
        .set_delay(Duration::from_secs(60));
    let mock = browser.server.mock_get_hierarchy().respond_with(slow);
    mock.mount().await;
    let paging = tokio::spawn(browser.hierarchies.page(&browser.tx, 1, permit()));
    while browser.asked().await.is_empty() {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    browser.hierarchies.close(1);
    let ended = tokio::time::timeout(Duration::from_secs(10), paging).await;
    let ended = ended.expect("it ends with the browser");
    assert_eq!(ended.expect("no panic"), Ok(()));
}

/// B1861: a room that the account left again is still joined over the servers
/// that the space names, not over none, also where the SDK has put an entry
/// without them in its place and sends the whole list again.
#[tokio::test]
async fn a_left_room_keeps_its_servers() {
    let mut browser = Browser::new(false).await;
    browser.open().await;
    browser.answers(page(&[MINE], true)).await;
    browser.page().await.expect("a page");
    assert_eq!(browser.rows[0].membership, Membership::Joined);
    let user = browser.client.user_id().expect("logged in").to_owned();
    let factory = EventFactory::new().sender(&user);
    let renamed = JoinedRoomBuilder::new(id(MINE)).add_state_event(factory.room_name("ours"));
    browser.server.sync_room(&browser.client, renamed).await;
    browser.names_first("ours").await;
    // More than the SDK's stream holds for one who hasn't read it.
    let many: Vec<String> = (0..40).map(|n| format!("!many{n}:c.example")).collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    browser.answers(page(&many, false)).await;
    browser.page().await.expect("the last page");
    assert_eq!(browser.rows.len(), 41);
    browser
        .server
        .sync_room(&browser.client, LeftRoomBuilder::new(id(MINE)))
        .await;
    for _ in 0..100 {
        browser.take();
        if browser.rows[0].membership == Membership::Left {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(browser.rows[0].membership, Membership::Left);
    browser.join_first(MINE).await;
    assert!(browser.joined_over("via.example").await);
}

/// What an old state of a space says counts for nothing once the account has
/// left the space, for the servers of a join either; and nothing is kept of
/// it.
#[tokio::test]
async fn a_left_space_is_as_the_homeserver_says() {
    let mut browser = Browser::new(true).await;
    browser.names(&[(FIRST, &["old.example"])]).await;
    browser
        .server
        .sync_room(&browser.client, LeftRoomBuilder::new(id(SPACE)))
        .await;
    browser.open().await;
    assert_eq!(browser.shown(), (Vec::new(), 0));
    browser.answers(page(&[FIRST], false)).await;
    browser.page().await.expect("a page");
    assert_eq!(browser.shown(), (vec![FIRST.to_owned()], 0));
    browser.join_first(FIRST).await;
    assert!(browser.joined_over("via.example").await);
    assert!(!browser.joined_over("old.example").await);
    browser.open().await;
    assert_eq!(browser.shown(), (Vec::new(), 0), "nothing was kept");
}

/// A room that was joined a moment ago, of which no sync has brought anything,
/// is still drawn as the homeserver described it.
#[tokio::test]
async fn a_room_just_joined_keeps_its_name() {
    let mut browser = Browser::new(false).await;
    browser.open().await;
    browser.answers(page(&[FIRST, LAST], true)).await;
    browser.page().await.expect("a page");
    browser.join_first(FIRST).await;
    browser.answers(page(&[OTHER], false)).await;
    browser.page().await.expect("the last page");
    assert_eq!(browser.rows[0].name, format!("{FIRST} by the server"));
    assert_eq!(browser.rows[0].membership, Membership::Joined);
    browser.open().await;
    assert_eq!(browser.rows[0].name, format!("{FIRST} by the server"));
}

/// Pages that start over end, whatever the homeserver answers.
#[tokio::test]
async fn pages_without_end_are_not_asked_for() {
    let mut browser = Browser::new(false).await;
    browser.open().await;
    browser.answers(page(&[FIRST, LAST], true)).await;
    browser.page().await.expect("the first page");
    let mock = browser.server.mock_get_hierarchy();
    let mock = mock.respond_with(ResponseTemplate::new(400));
    mock.mock_once().mount().await;
    let mock = browser.server.mock_get_hierarchy();
    mock.ok_json(page(&[], true)).mount().await;
    browser.page().await.expect("a page");
    assert_eq!(browser.rows.len(), 2);
    assert_eq!(browser.paging, Some(Paging::Idle { end: false }));
    assert_eq!(browser.asked().await.len(), 3);
}
