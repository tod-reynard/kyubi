// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests of the space rail (D940) through a started actor: what a move,
//! a pin and an unpin show and keep, and that an order leaves only for a
//! move made while the user shares the order, one request for a space at a
//! time.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use kyubi_matrix::account::actor::{self, AccountEvent, Command, Options, Tab};
use kyubi_matrix::account::room_settings::{
    RoomChange, RoomEditKind, RoomRefusal, RoomRequest, RoomSettingsError, RoomSettingsLookups,
    SpaceSetting,
};
use kyubi_matrix::account::rows::{RoomEntry, RoomKey, SpaceTab};
use kyubi_matrix::storage::rooms::RoomsRead;
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk::test_utils::wiremock::matchers::{method, path_regex};
use matrix_sdk::test_utils::wiremock::{Mock, Request, Respond, ResponseTemplate};
use serde_json::{Value, json};
use tokio::sync::{mpsc, oneshot};

use crate::actor_timelines::client_and_writer;

/// How long one awaited step may take before the test fails.
const STEP: Duration = Duration::from_secs(20);
const SHARE: &str = "interface.navigator.share_space_order";
const PLACE: &str = "interface.navigator.space_place";
const ORDER_EVENT: &str = "org.matrix.msc3230.space_order";

/// A settings store that keeps a space's own values, and whether the order is
/// shared.
#[derive(Clone, Default)]
struct Store {
    values: Arc<Mutex<BTreeMap<String, BTreeMap<String, Value>>>>,
    /// None for a setting that cannot be read.
    shares: Arc<Mutex<Option<bool>>>,
    /// Whether the sealed file takes no change.
    refuses: Arc<Mutex<bool>>,
}

impl Store {
    fn changed(&self, edits: &[(String, &[RoomChange])]) -> String {
        let mut values = self.values.lock().expect("the values").clone();
        for (space, changes) in edits {
            let own = values.entry(space.clone()).or_default();
            for change in *changes {
                match &change.value {
                    Some(value) => own.insert(change.key.clone(), value.clone()),
                    None => own.remove(&change.key),
                };
            }
        }
        json!(values).to_string()
    }

    fn own(&self, space: &str, key: &str) -> Option<Value> {
        let values = self.values.lock().expect("the values");
        values.get(space)?.get(key).cloned()
    }

    fn share(&self, on: bool) {
        *self.shares.lock().expect("the setting") = Some(on);
    }

    /// How many spaces keep an order.
    fn kept(&self) -> usize {
        let values = self.values.lock().expect("the values");
        values
            .values()
            .filter(|own| own.contains_key(PLACE))
            .count()
    }

    fn serve(&self) -> RoomSettingsLookups {
        let (route, mut requests) = RoomSettingsLookups::channel();
        let store = self.clone();
        tokio::spawn(async move {
            while let Some(request) = requests.recv().await {
                match request {
                    RoomRequest::Lookup(lookup) => {
                        let shares = *store.shares.lock().expect("the setting");
                        let values = lookup.keys.iter();
                        let values = values.map(|key| shares.filter(|_| key == SHARE));
                        let values = values.map(|value| value.map(Value::Bool));
                        let _gone = lookup.reply.send(values.collect());
                    }
                    RoomRequest::Given(given) => {
                        if let RoomsRead::Text(text) = given.rooms {
                            *store.values.lock().expect("the values") =
                                serde_json::from_str(&text).expect("what the store wrote");
                        }
                        let _gone = given.taken.send(None);
                    }
                    RoomRequest::Edit(edit) => {
                        let RoomEditKind::Change(changes) = &edit.kind else {
                            continue;
                        };
                        let text = store.changed(&[(edit.room_id.to_string(), changes)]);
                        let _gone = edit.reply.send(Ok(text.into()));
                    }
                    RoomRequest::EditSpaces(edit) if *store.refuses.lock().expect("the switch") => {
                        let _gone = edit.reply.send(Err(RoomRefusal::Because("no".to_owned())));
                    }
                    RoomRequest::EditSpaces(edit) => {
                        let edits: Vec<_> = edit
                            .changes
                            .iter()
                            .map(|(space, changes)| (space.to_string(), &**changes))
                            .collect();
                        let _gone = edit.reply.send(Ok(store.changed(&edits).into()));
                    }
                    RoomRequest::Spaces(lookup) => {
                        let values = lookup.spaces.iter().map(|(space, _)| SpaceSetting {
                            own: store.own(space.as_str(), &lookup.key),
                            ..SpaceSetting::default()
                        });
                        let _gone = lookup.reply.send(values.collect());
                    }
                    RoomRequest::Rooms(lookup) => {
                        let _gone = lookup.reply.send(vec![None; lookup.rooms.len()]);
                    }
                    RoomRequest::Report(_) => {}
                }
            }
        });
        route
    }
}

/// The homeserver's answers to the orders sent, and what they were.
#[derive(Clone, Default)]
struct Orders {
    sent: Arc<Mutex<Vec<(String, String)>>>,
    refuses: Arc<Mutex<bool>>,
    /// How long an answer takes.
    takes: Arc<Mutex<Duration>>,
}

impl Orders {
    fn sent(&self) -> Vec<(String, String)> {
        self.sent.lock().expect("the orders").clone()
    }

    fn of(&self, space: &str) -> Vec<String> {
        let sent = self.sent().into_iter().filter(|(id, _)| id == space);
        sent.map(|(_, order)| order).collect()
    }
}

impl Respond for Orders {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let path = request.url.path().replace("%21", "!").replace("%3A", ":");
        let room = path.split('/').nth(7).expect("the room").to_owned();
        let body: Value = serde_json::from_slice(&request.body).expect("a body");
        assert_eq!(body.as_object().map(serde_json::Map::len), Some(1));
        let order = body["order"].as_str().expect("an order").to_owned();
        self.sent.lock().expect("the orders").push((room, order));
        if *self.refuses.lock().expect("the switch") {
            ResponseTemplate::new(403)
                .set_body_json(json!({ "errcode": "M_FORBIDDEN", "error": "no" }))
        } else {
            ResponseTemplate::new(200)
                .set_body_json(json!({}))
                .set_delay(*self.takes.lock().expect("the delay"))
        }
    }
}

/// Answers the room list's sync with what the test puts here, once each.
#[derive(Clone, Default)]
struct Next(Arc<Mutex<Option<Value>>>);

impl Respond for Next {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let room_list = serde_json::from_slice::<Value>(&request.body)
            .is_ok_and(|body| body["conn_id"] == "room-list");
        let next = room_list
            .then(|| self.0.lock().ok().and_then(|mut next| next.take()))
            .flatten();
        match next {
            Some(body) => ResponseTemplate::new(200).set_body_json(body),
            None => ResponseTemplate::new(200)
                .set_body_json(json!({ "pos": "2" }))
                .set_delay(Duration::from_millis(50)),
        }
    }
}

/// A space of the first sync, or a room, with the spaces and rooms under it.
fn room(name: &str, space: bool, children: &[&str]) -> Value {
    let event = |kind: &str, key: &str, content: Value| {
        json!({
            "type": kind, "state_key": key, "event_id": format!("$e{name}{kind}{}:hs.test", key.len()),
            "sender": "@admin:hs.test", "origin_server_ts": 1, "content": content,
        })
    };
    let mut create = json!({ "room_version": "11" });
    if space {
        create["type"] = json!("m.space");
    }
    let named = json!({ "name": name });
    let mut state = vec![
        event("m.room.create", "", create),
        event("m.room.name", "", named),
    ];
    for child in children {
        let via = json!({ "via": ["hs.test"] });
        state.push(event("m.space.child", &id(child), via));
    }
    json!({ "name": name, "initial": true, "required_state": state, "timeline": [],
        "bump_stamp": 1, "joined_count": 1 })
}

/// The ID of the room or space with this name.
fn id(name: &str) -> String {
    format!("!{name}:hs.test")
}

/// An account in the spaces `Ash`, `Elm` and `Oak`, a space `Sub` under
/// `Ash`, and a room `Den` in it.
struct Fixture {
    handle: Box<dyn actor::AccountHandle>,
    events: mpsc::UnboundedReceiver<AccountEvent>,
    store: Store,
    orders: Orders,
    next: Next,
    rail: Vec<SpaceTab>,
    outside: Vec<RoomKey>,
    dir: PathBuf,
    _server: MatrixMockServer,
}

impl Fixture {
    async fn new(name: &str) -> Self {
        let server = MatrixMockServer::new().await;
        server
            .mock_versions()
            .with_simplified_sliding_sync()
            .ok()
            .mount()
            .await;
        let next = Next::default();
        *next.0.lock().expect("the answer") = Some(json!({
            "pos": "1",
            "lists": { "all_rooms": { "count": 5 } },
            "rooms": {
                id("Ash"): room("Ash", true, &["Sub"]),
                id("Elm"): room("Elm", true, &[]),
                id("Oak"): room("Oak", true, &[]),
                id("Sub"): room("Sub", true, &["Den"]),
                id("Den"): room("Den", false, &[]),
            },
        }));
        server
            .mock_sliding_sync()
            .respond_with(next.clone())
            .mount()
            .await;
        let orders = Orders::default();
        Mock::given(method("PUT"))
            .and(path_regex(format!(
                "/rooms/[^/]+/account_data/{ORDER_EVENT}$"
            )))
            .respond_with(orders.clone())
            .mount(server.server())
            .await;
        let (client, dir, writer) = client_and_writer(&server, name).await;
        let store = Store::default();
        let options = Options {
            room_settings: Some(store.serve()),
            ..Options::default()
        };
        let acct = writer.acct;
        let (handle, events) = actor::start_with(acct, client, writer, options)
            .await
            .expect("the actor starts");
        let mut fixture = Self {
            handle: Box::new(handle),
            events,
            store,
            orders,
            next,
            rail: Vec::new(),
            outside: Vec::new(),
            dir,
            _server: server,
        };
        fixture.shows(&["Ash", "Elm", "Oak"]).await;
        fixture
    }

    fn names(&self) -> Vec<&str> {
        self.rail.iter().map(|tab| &*tab.name).collect()
    }

    fn key(&self, name: &str) -> RoomKey {
        let tab = self.rail.iter().find(|tab| tab.name == name);
        tab.expect("on the rail").space
    }

    fn take(&mut self, event: AccountEvent) {
        match event {
            AccountEvent::Spaces(diffs) => {
                let mut rail = self.rail.drain(..).collect();
                for diff in diffs {
                    diff.apply(&mut rail);
                }
                self.rail = rail.into_iter().collect();
            }
            AccountEvent::OutsideSpaces(spaces) => self.outside = spaces,
            _ => {}
        }
    }

    /// Waits until the rail shows these spaces.
    async fn shows(&mut self, names: &[&str]) {
        let shown = tokio::time::timeout(STEP, async {
            while self.names() != names {
                let event = self.events.recv().await.expect("the actor runs");
                self.take(event);
            }
        });
        assert!(shown.await.is_ok(), "{:?} and not {names:?}", self.names());
    }

    /// Checks that no other rail than this is reported for a while.
    async fn stays(&mut self, names: &[&str]) {
        assert_eq!(self.names(), names);
        let watched = tokio::time::timeout(Duration::from_millis(300), async {
            loop {
                let event = self.events.recv().await.expect("the actor runs");
                self.take(event);
                assert_eq!(self.names(), names);
            }
        });
        let _in_time = watched.await;
    }

    /// Sends a command that is done, and takes what was reported before its
    /// answer.
    async fn told(
        &mut self,
        with: impl FnOnce(oneshot::Sender<Result<(), RoomSettingsError>>) -> Command,
    ) {
        self.answered(with).await.expect("done");
    }

    /// Sends a command, and takes what was reported before its answer.
    async fn answered(
        &mut self,
        with: impl FnOnce(oneshot::Sender<Result<(), RoomSettingsError>>) -> Command,
    ) -> Result<(), RoomSettingsError> {
        let (done, answer) = oneshot::channel();
        self.handle.command(with(done)).expect("the actor runs");
        let answer = tokio::time::timeout(STEP, answer).await;
        while let Ok(event) = self.events.try_recv() {
            self.take(event);
        }
        answer.expect("in time").expect("the actor answers")
    }

    async fn arrange(&mut self, name: &str, to: usize) {
        let space = self.key(name);
        self.told(|done| Command::ArrangeSpace { space, to, done })
            .await;
    }

    async fn pin(&mut self, space: RoomKey, pinned: bool) {
        self.told(|done| Command::PinSpace {
            space,
            pinned,
            done,
        })
        .await;
    }

    /// Has the next sync bring these orders of spaces, and waits until it was
    /// asked for and the one after it too.
    async fn sync(&self, orders: &[(&str, &str)]) {
        let order = |order: &str| json!([{ "type": ORDER_EVENT, "content": { "order": order } }]);
        let rooms: serde_json::Map<_, _> = orders
            .iter()
            .map(|(space, text)| (id(space), order(text)))
            .collect();
        for rooms in [json!(rooms), json!({})] {
            *self.next.0.lock().expect("the answer") = Some(json!({
                "pos": "3",
                "rooms": {},
                "extensions": { "account_data": { "global": [], "rooms": rooms } },
            }));
            self.until(|f| f.next.0.lock().expect("the answer").is_none())
                .await;
        }
    }

    async fn stop(self) {
        let (done, stopped) = oneshot::channel();
        self.handle
            .command(Command::Stop { done })
            .expect("the actor runs");
        let stopped = tokio::time::timeout(STEP, stopped).await;
        stopped.expect("in time").expect("the actor stopped");
        let _removed = std::fs::remove_dir_all(&self.dir);
    }

    /// Waits until `holds`, which no event tells.
    async fn until(&self, holds: impl Fn(&Self) -> bool) {
        let held = tokio::time::timeout(STEP, async {
            while !holds(self) {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        });
        held.await.expect("in time");
    }
}

/// The rail is reported before a move is answered. With the setting off, as
/// it is by default, nothing leaves, and turning it on sends nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_move_stays_on_this_computer_unless_the_order_is_shared() {
    let mut f = Fixture::new("rail-kept").await;
    f.arrange("Oak", 0).await;
    assert_eq!(f.names(), ["Oak", "Ash", "Elm"]);
    f.arrange("Oak", 1).await;
    assert_eq!(f.names(), ["Ash", "Oak", "Elm"]);
    // A place that is none changes nothing.
    f.arrange("Oak", 3).await;
    assert_eq!(f.names(), ["Ash", "Oak", "Elm"]);

    f.store.share(true);
    f.handle
        .command(Command::RefreshRoomSettings)
        .expect("the actor runs");
    // One more change, so that what the refresh did is over.
    let ash = f.key("Ash");
    f.pin(ash, true).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(f.orders.sent(), []);
    f.stop().await;
}

/// With the setting on, a move sends the orders of top-level spaces. What
/// the homeserver took is no longer kept here, and the rail stands still
/// although no sync brought it back. What another client orders later holds.
#[tokio::test(flavor = "multi_thread")]
async fn a_shared_order_moves_to_the_homeserver() {
    let mut f = Fixture::new("rail-shared").await;
    f.store.share(true);
    f.arrange("Oak", 0).await;
    assert_eq!(f.names(), ["Oak", "Ash", "Elm"]);
    f.until(|f| f.orders.sent().len() == 1 && f.store.kept() == 0)
        .await;
    assert_eq!(f.orders.of(&id("Oak")).len(), 1);
    // A change that reads the rail again leaves it as it is.
    let ash = f.key("Ash");
    f.pin(ash, true).await;
    assert_eq!(f.names(), ["Oak", "Ash", "Elm"]);

    f.sync(&[("Elm", "a"), ("Oak", "b")]).await;
    f.shows(&["Elm", "Oak", "Ash"]).await;
    assert_eq!(f.orders.sent().len(), 1, "what came is not sent back");
    f.stop().await;
}

/// An order the homeserver refuses stays here, and the interface hears it.
#[tokio::test(flavor = "multi_thread")]
async fn a_refused_order_is_kept_here() {
    let mut f = Fixture::new("rail-refused").await;
    f.store.share(true);
    *f.orders.refuses.lock().expect("the switch") = true;
    f.arrange("Oak", 0).await;
    let refused = tokio::time::timeout(STEP, async {
        loop {
            match f.events.recv().await.expect("the actor runs") {
                AccountEvent::SpaceOrderNotShared => break,
                event => f.take(event),
            }
        }
    });
    refused.await.expect("told in time");
    assert_eq!(f.names(), ["Oak", "Ash", "Elm"]);
    assert_eq!(f.store.kept(), 1);
    f.stop().await;
}

/// Moves made while a space's order is on its way: one request at a time,
/// and the last of them goes last. One that still waits when the user stops
/// sharing is not sent.
#[tokio::test(flavor = "multi_thread")]
async fn the_newest_order_goes_last_and_none_after_sharing_ends() {
    let mut f = Fixture::new("rail-busy").await;
    f.store.share(true);
    *f.orders.takes.lock().expect("the delay") = Duration::from_secs(2);
    f.arrange("Oak", 0).await;
    f.arrange("Oak", 2).await;
    f.arrange("Oak", 1).await;
    assert_eq!(f.names(), ["Ash", "Oak", "Elm"]);
    f.until(|f| f.store.kept() == 0).await;
    let oak = f.orders.of(&id("Oak"));
    let ash = f.orders.of(&id("Ash"));
    assert!(ash.last() < oak.last(), "{ash:?} {oak:?}");
    assert_eq!(oak.len(), 2, "the one between never left");
    assert_eq!(f.names(), ["Ash", "Oak", "Elm"]);

    f.arrange("Oak", 0).await;
    f.arrange("Oak", 1).await;
    f.store.share(false);
    f.until(|f| f.orders.of(&id("Oak")).len() == 3).await;
    tokio::time::sleep(Duration::from_millis(2500)).await;
    assert_eq!(f.orders.of(&id("Oak")).len(), 3);
    f.shows(&["Ash", "Oak", "Elm"]).await;
    f.stop().await;
}

/// A sync that brings back an order this account sent before its newest one
/// moves nothing, whether the newest is still on its way or has been
/// accepted. Another client's order does.
#[tokio::test(flavor = "multi_thread")]
async fn an_echo_of_an_earlier_order_moves_nothing() {
    let mut f = Fixture::new("rail-echo").await;
    f.store.share(true);
    *f.orders.takes.lock().expect("the delay") = Duration::from_secs(1);
    f.arrange("Oak", 0).await;
    f.arrange("Oak", 1).await;
    assert_eq!(f.names(), ["Ash", "Oak", "Elm"]);
    f.until(|f| f.orders.of(&id("Oak")).len() == 2).await;
    let first = f.orders.of(&id("Oak")).remove(0);
    f.sync(&[("Oak", &first)]).await;
    f.until(|f| f.store.kept() == 0).await;
    f.stays(&["Ash", "Oak", "Elm"]).await;

    *f.orders.takes.lock().expect("the delay") = Duration::ZERO;
    f.arrange("Oak", 0).await;
    f.until(|f| f.store.kept() == 0).await;
    let second = f.orders.of(&id("Oak")).remove(1);
    f.sync(&[("Oak", &second)]).await;
    f.stays(&["Oak", "Ash", "Elm"]).await;
    let third = f.orders.of(&id("Oak")).remove(2);
    f.sync(&[("Oak", &third)]).await;
    f.stays(&["Oak", "Ash", "Elm"]).await;

    f.sync(&[("Oak", "~")]).await;
    f.shows(&["Ash", "Oak", "Elm"]).await;
    f.stop().await;
}

/// What a move keeps is on disk before anything is sent, so nothing is sent
/// where that fails, and nothing where the setting cannot be read.
#[tokio::test(flavor = "multi_thread")]
async fn nothing_is_sent_without_the_setting_or_the_file() {
    let mut f = Fixture::new("rail-closed").await;
    *f.store.shares.lock().expect("the setting") = None;
    f.arrange("Oak", 0).await;
    assert_eq!(f.names(), ["Oak", "Ash", "Elm"]);

    f.store.share(true);
    *f.store.refuses.lock().expect("the switch") = true;
    let space = f.key("Elm");
    let refused = f
        .answered(|done| Command::ArrangeSpace { space, to: 0, done })
        .await;
    assert!(refused.is_err());
    assert_eq!(f.names(), ["Oak", "Ash", "Elm"]);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(f.orders.sent(), []);
    f.stop().await;
}

/// A top-level space taken off the rail is one of the Rooms tab. A pinned
/// subspace gets a tab, which lists the rooms right under it. Neither is
/// sent, also while the order is.
#[tokio::test(flavor = "multi_thread")]
async fn spaces_are_pinned_and_taken_off() {
    let mut f = Fixture::new("rail-pins").await;
    f.store.share(true);
    let elm = f.key("Elm");
    f.pin(elm, false).await;
    assert_eq!((f.names(), &*f.outside), (vec!["Ash", "Oak"], &[elm][..]));

    // The subspace's key, from the tab of the space it is in.
    let ash = f.key("Ash");
    let sub = f.browse(ash, "Sub").await;
    f.pin(sub, true).await;
    assert_eq!(f.names(), ["Ash", "Oak", "Sub"]);
    f.browse(sub, "Den").await;
    f.pin(sub, false).await;
    f.pin(elm, true).await;
    assert_eq!((f.names(), f.outside.len()), (vec!["Ash", "Elm", "Oak"], 0));
    assert!(
        f.store
            .own(&id("Elm"), "interface.navigator.space_tab")
            .is_none()
    );
    assert!(
        f.store
            .own(&id("Sub"), "interface.navigator.space_tab")
            .is_none()
    );
    assert_eq!(f.orders.sent(), []);

    // A pinned subspace is moved here alone.
    f.pin(sub, true).await;
    f.arrange("Sub", 0).await;
    assert_eq!(f.names(), ["Sub", "Ash", "Elm", "Oak"]);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(f.orders.of(&id("Sub")), [""; 0]);
    f.stop().await;
}

impl Fixture {
    /// Browses the tab of `space`, and gives the key of the room `name` in
    /// it.
    async fn browse(&mut self, space: RoomKey, name: &str) -> RoomKey {
        let browsed = Tab::Space(space);
        self.handle
            .command(Command::BrowseTab { tab: browsed })
            .expect("the actor runs");
        let mut rooms = eyeball_im::Vector::<RoomEntry>::new();
        let found = tokio::time::timeout(STEP, async {
            loop {
                let event = self.events.recv().await.expect("the actor runs");
                if let AccountEvent::TabRooms { tab, diffs } = event {
                    for diff in diffs {
                        diff.apply(&mut rooms);
                    }
                    let named = rooms.iter().find(|entry| entry.name == name);
                    if let Some(entry) = named.filter(|_| tab == browsed) {
                        assert_eq!(rooms.len(), 1);
                        return entry.room;
                    }
                } else {
                    self.take(event);
                }
            }
        });
        found.await.expect("listed in time")
    }
}
