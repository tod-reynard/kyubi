// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What moderators did, read from a homeserver whose events each test lists.

use std::sync::{Arc, Mutex};

use matrix_sdk::ruma::events::AnySyncStateEvent;
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{RoomId, room_id};
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk::test_utils::wiremock::matchers::{method, path_regex};
use matrix_sdk::test_utils::wiremock::{Mock, Request, Respond, ResponseTemplate};
use matrix_sdk_test::JoinedRoomBuilder;
use serde_json::{Value, json};

use super::super::changes::What;
use super::super::moderation::stopper;
use super::*;

const ADA: &str = "@ada:a.example";
const BEN: &str = "@ben:b.example";
const CLEO: &str = "@cleo:b.example";

/// What the homeserver has: pages of events, the newest first, and what it was
/// asked.
#[derive(Default)]
struct Inner {
    pages: Vec<Vec<Value>>,
    /// The page whose request fails.
    fails: Option<usize>,
    /// Who wrote a message, by its ID.
    authors: Vec<(&'static str, &'static str)>,
    /// The types asked for, a page each.
    types: Vec<Vec<String>>,
    /// The messages asked about.
    asked: Vec<String>,
}

#[derive(Clone, Default)]
struct Home(Arc<Mutex<Inner>>);

impl Home {
    fn with<T>(&self, f: impl FnOnce(&mut Inner) -> T) -> T {
        f(&mut self.0.lock().expect("no thread panicked with it"))
    }
}

impl Respond for Home {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let path = request.url.path();
        if let Some((_, id)) = path.split_once("/event/") {
            let id = id.replace("%24", "$");
            return self.with(|home| {
                let author = home.authors.iter().find(|(message, _)| *message == id);
                let author = author.map(|(_, author)| *author);
                home.asked.push(id.clone());
                match author {
                    Some(author) => ResponseTemplate::new(200).set_body_json(json!({
                        "type": "m.room.message", "event_id": id, "sender": author,
                        "origin_server_ts": 1, "content": {}, "room_id": "!tea:a.example",
                    })),
                    None => ResponseTemplate::new(404)
                        .set_body_json(json!({ "errcode": "M_NOT_FOUND", "error": "none" })),
                }
            });
        }
        let query = |name: &str| {
            let mut pairs = request.url.query_pairs();
            pairs
                .find(|(key, _)| key == name)
                .map(|(_, v)| v.into_owned())
        };
        let at: usize = query("from").map_or(0, |from| from.parse().expect("its own token"));
        let filter: Value =
            serde_json::from_str(&query("filter").expect("a filter")).expect("it is JSON");
        let types = serde_json::from_value(filter["types"].clone()).expect("a list of types");
        self.with(|home| {
            home.types.push(types);
            if home.fails == Some(at) {
                return ResponseTemplate::new(403)
                    .set_body_json(json!({ "errcode": "M_FORBIDDEN", "error": "no" }));
            }
            let mut body = json!({ "start": at.to_string(), "chunk": home.pages[at] });
            if at + 1 < home.pages.len() {
                body["end"] = json!((at + 1).to_string());
            }
            ResponseTemplate::new(200).set_body_json(body)
        })
    }
}

struct Fixture {
    _server: MatrixMockServer,
    client: Client,
    keys: Keys,
    home: Home,
}

fn tea() -> &'static RoomId {
    room_id!("!tea:a.example")
}

/// A room in which Ada is a moderator, with these pages of events.
async fn fixture(pages: Vec<Vec<Value>>) -> Fixture {
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    let home = Home::default();
    home.with(|home| home.pages = pages);
    Mock::given(method("GET"))
        .and(path_regex(r"/rooms/[^/]+/(messages|event/.*)$"))
        .respond_with(home.clone())
        .mount(server.server())
        .await;
    let levels = json!({
        "type": "m.room.power_levels", "state_key": "", "sender": ADA,
        "event_id": "$levels", "origin_server_ts": 1, "content": { "users": { ADA: 50 } },
    });
    let ada = json!({
        "type": MEMBER, "state_key": ADA, "sender": ADA, "event_id": "$ada",
        "origin_server_ts": 1, "content": { "membership": "join", "displayname": "Ada" },
    });
    let mut room = JoinedRoomBuilder::new(tea());
    for event in [levels, ada] {
        let event: Raw<AnySyncStateEvent> = Raw::new(&event).expect("an event").cast_unchecked();
        room = room.add_state_event(event);
    }
    server.sync_room(&client, room).await;
    Fixture {
        _server: server,
        client,
        keys: Keys::default(),
        home,
    }
}

impl Fixture {
    async fn read(&self, log: Log) -> Result<Log, Failure> {
        let (_stopper, stop) = stopper();
        let log = read(&self.client, &self.keys, Box::new(log), stop).await;
        log.map(|log| *log)
    }

    async fn first(&self, choice: Choice) -> Log {
        let log = Log::of(self.keys.room(tea()), choice);
        self.read(log).await.expect("it can be read")
    }
}

/// An event of `sender`; its time is `n`.
fn event(n: u64, kind: &str, sender: &str, more: Value) -> Value {
    let mut event = json!({
        "type": kind, "sender": sender, "event_id": format!("$e{n}"),
        "origin_server_ts": n, "room_id": "!tea:a.example", "content": {},
    });
    for (key, value) in more.as_object().expect("an object") {
        event[key] = value.clone();
    }
    event
}

/// `sender` sets what `who` is, who was `before`.
fn member(n: u64, sender: &str, who: &str, before: Option<&str>, now: &str) -> Value {
    let mut more = json!({ "state_key": who, "content": { "membership": now } });
    if let Some(before) = before {
        let name = if who == BEN { "Ben" } else { "Cleo" };
        more["unsigned"] = json!({
            "prev_content": { "membership": before, "displayname": name },
        });
    }
    event(n, MEMBER, sender, more)
}

fn deletion(n: u64, sender: &str, message: &str, reason: Option<&str>) -> Value {
    let mut content = json!({ "redacts": message });
    if let Some(reason) = reason {
        content["reason"] = json!(reason);
    }
    event(n, DELETION, sender, json!({ "content": content }))
}

/// Each entry in a few words: who, what, to whom, how many.
fn told(log: &Log) -> Vec<String> {
    let entries = log.entries().map(|(done, events)| {
        let what = match &done.did {
            Did::Deleted { reason, .. } => {
                format!("deleted {events} {}", reason.as_deref().unwrap_or("-"))
            }
            Did::Change(change) => match &change.what {
                What::Member { deed, reason, .. } => {
                    format!("{deed:?} {}", reason.as_deref().unwrap_or("-"))
                }
                _ => change.event_type.to_string(),
            },
        };
        let whom = done.whom().map_or("nobody", |person| person.name.as_str());
        format!("{} {what} {whom}", done.by.name)
    });
    entries.collect()
}

/// Of a page with everything on it, what one did to another or to the room is
/// in the list, with the names the room and the events have, and nothing else.
#[tokio::test]
async fn what_was_done_to_others_is_listed() {
    let mut ban = member(9, ADA, BEN, Some("join"), "ban");
    ban["content"]["reason"] = json!(" Spam ");
    let f = fixture(vec![vec![
        ban,
        member(8, CLEO, CLEO, Some("join"), "leave"),
        member(7, ADA, CLEO, Some("leave"), "invite"),
        member(6, ADA, CLEO, Some("invite"), "invite"),
        member(5, ADA, CLEO, Some("knock"), "invite"),
        member(4, ADA, CLEO, Some("join"), "leave"),
        event(
            3,
            "m.room.topic",
            ADA,
            json!({ "state_key": "", "content": { "topic": "Tea" } }),
        ),
        event(
            2,
            "m.call.member",
            BEN,
            json!({ "state_key": BEN, "content": { "a": 1 } }),
        ),
        event(
            1,
            "m.room.message",
            BEN,
            json!({ "content": { "body": "hi" } }),
        ),
    ]])
    .await;
    let log = f.first(Choice::Everything).await;
    let all = [
        "Ada Banned Spam Ben",
        "Ada LetIn - Cleo",
        "Ada Removed - Cleo",
        "Ada m.room.topic nobody",
    ];
    assert_eq!(told(&log), all);
    assert_eq!((log.has_more(), log.oldest()), (false, Some(1)));
    let (first, _) = log.entry(0).expect("there is one");
    let href = first.href.as_deref().expect("a link to the event");
    assert!(href.ends_with("$e9") || href.ends_with("%24e9"), "{href}");
}

/// Each choice asks for its own types, and everything for all of them.
#[tokio::test]
async fn a_choice_asks_for_its_types_alone() {
    let f = fixture(vec![vec![]]).await;
    let group = |group| Choice::Only(group);
    for choice in [
        group(rules::Group::People),
        group(rules::Group::Messages),
        group(rules::Group::Room),
        Choice::Everything,
    ] {
        assert_eq!(told(&f.first(choice).await), [""; 0]);
    }
    let [people, messages, room, all]: [Vec<String>; 4] = f
        .home
        .with(|home| home.types.clone())
        .try_into()
        .expect("four requests");
    assert_eq!(people, [MEMBER, BY_MAIL]);
    assert_eq!(messages, [DELETION]);
    assert_eq!(room, STATE);
    assert_eq!(all, [people, messages, room].concat());
    let mut sorted = STATE;
    sorted.sort_unstable();
    assert_eq!(sorted, STATE, "in order, so that each is there once");
}

/// Deletions of one person's messages for one reason are one entry, over the
/// end of a page and of a step; the homeserver is asked whose they were, and
/// what somebody deleted of their own is not listed.
#[tokio::test]
async fn deletions_in_a_row_are_one_entry() {
    let f = fixture(vec![
        vec![
            deletion(9, ADA, "$m9", Some("Spam")),
            deletion(8, ADA, "$m8", Some("Spam")),
            deletion(7, BEN, "$m7", None),
        ],
        vec![
            deletion(6, ADA, "$m6", Some("Spam")),
            deletion(5, ADA, "$m5", None),
            deletion(4, ADA, "$m4", None),
        ],
    ])
    .await;
    f.home.with(|home| {
        home.authors = vec![
            ("$m9", BEN),
            ("$m8", BEN),
            ("$m7", BEN),
            ("$m6", BEN),
            ("$m5", ADA),
        ];
    });
    let log = f.first(Choice::Only(rules::Group::Messages)).await;
    let all = [
        format!("Ada deleted 3 Spam {BEN}"),
        "Ada deleted 1 - nobody".to_owned(),
    ];
    assert_eq!(told(&log), all);
    // Ben, who can delete no message of others, comes last.
    let asked = f.home.with(|home| home.asked.clone());
    assert_eq!(asked, ["$m9", "$m8", "$m6", "$m5", "$m4", "$m7"]);
}

/// A moderator of then who is none now has what they deleted of others in the
/// list, since the homeserver says whose it was.
#[tokio::test]
async fn a_former_moderators_deletions_are_found() {
    let f = fixture(vec![vec![deletion(3, CLEO, "$m3", None)]]).await;
    f.home.with(|home| home.authors = vec![("$m3", BEN)]);
    let log = f.first(Choice::Everything).await;
    assert_eq!(told(&log), [format!("{CLEO} deleted 1 - {BEN}")]);
}

/// A step ends after five pages and says how far it came; the next one goes on
/// there.
#[tokio::test]
async fn a_step_reads_five_pages_and_the_next_goes_on() {
    let joins = |n: u64| vec![member(n, CLEO, CLEO, Some("leave"), "join")];
    let mut pages: Vec<Vec<Value>> = (0..6).map(|n| joins(100 - n)).collect();
    pages.push(vec![member(50, ADA, CLEO, Some("ban"), "leave")]);
    let f = fixture(pages).await;
    let log = f.first(Choice::Everything).await;
    assert_eq!(told(&log), [""; 0]);
    assert_eq!((log.has_more(), log.oldest()), (true, Some(96)));
    let log = f.read(log).await.expect("it can be read");
    assert_eq!(told(&log), ["Ada Unbanned - Cleo"]);
    assert_eq!((log.has_more(), log.oldest()), (false, Some(50)));
    assert_eq!(f.home.with(|home| home.types.len()), 7);
}

/// A step ends once thirty entries are found.
#[tokio::test]
async fn a_step_ends_with_thirty_entries() {
    let bans = |n: u64| (0..20).map(move |i| member(n + i, ADA, BEN, Some("join"), "ban"));
    let f = fixture(vec![
        bans(200).collect(),
        bans(100).collect(),
        bans(0).collect(),
    ])
    .await;
    let log = f.first(Choice::Everything).await;
    assert_eq!(log.entries().len(), 40);
    assert!(log.has_more());
}

/// What was found before a page failed stays, and reading goes on at that
/// page. A first page that fails is an error.
#[tokio::test]
async fn a_failed_page_loses_nothing() {
    let pages = vec![
        vec![member(9, ADA, BEN, Some("join"), "ban")],
        vec![member(8, ADA, CLEO, Some("join"), "leave")],
    ];
    let f = fixture(pages).await;
    f.home.with(|home| home.fails = Some(1));
    let log = f.first(Choice::Everything).await;
    assert_eq!(told(&log), ["Ada Banned - Ben"]);
    assert!(log.has_more() && log.broke().is_some());
    f.home.with(|home| home.fails = None);
    let log = f.read(log).await.expect("it can be read");
    assert_eq!(told(&log), ["Ada Banned - Ben", "Ada Removed - Cleo"]);
    assert_eq!((log.has_more(), log.broke()), (false, None));
    f.home.with(|home| home.fails = Some(0));
    let log = Log::of(f.keys.room(tea()), Choice::Everything);
    assert!(f.read(log).await.is_err());
}

/// An invitation of which the homeserver does not say what was before can have
/// let somebody in, so it is listed; where others say it, it is the first.
#[tokio::test]
async fn an_invitation_with_nothing_said_before_is_listed() {
    let f = fixture(vec![vec![member(9, ADA, BEN, None, "invite")]]).await;
    let log = f.first(Choice::Everything).await;
    assert_eq!(told(&log), [format!("Ada Invited - {BEN}")]);
    let says = member(8, CLEO, CLEO, Some("leave"), "join");
    let f = fixture(vec![vec![member(9, ADA, BEN, None, "invite"), says]]).await;
    assert_eq!(told(&f.first(Choice::Everything).await), [""; 0]);
}
