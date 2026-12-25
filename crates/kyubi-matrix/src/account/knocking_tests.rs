// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests of asking to join (D740) against matrix-sdk's
//! `MatrixMockServer`: a look sends the room nothing, what the homeserver
//! says decides how the account gets in, and an ask sends one request with
//! its reason and servers, only once it was agreed to and only where the
//! account is neither in the room nor waiting. Every identifier is
//! synthetic.

use std::cell::Cell;

use matrix_sdk::ruma::{RoomId, room_id};
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk::test_utils::wiremock::matchers::{method, path_regex};
use matrix_sdk::test_utils::wiremock::{Mock, ResponseTemplate};
use matrix_sdk_test::{InvitedRoomBuilder, JoinedRoomBuilder, KnockedRoomBuilder};
use serde_json::{Value, json};

use super::*;

const LINK: &str = "https://matrix.to/#/!tea:hs.test?via=one.example";
const ALIAS: &str = "https://matrix.to/#/%23tea:hs.test";

fn tea() -> &'static RoomId {
    room_id!("!tea:hs.test")
}

struct Asker {
    server: MatrixMockServer,
    client: Client,
    keys: Keys,
    /// The room the user was asked about.
    named: Cell<Option<RoomKey>>,
}

impl Asker {
    async fn new() -> Self {
        let server = MatrixMockServer::new().await;
        let client = server.client_builder().build().await;
        Self {
            server,
            client,
            keys: Keys::default(),
            named: Cell::new(None),
        }
    }

    /// The homeserver's summary of the room, with `more` in it.
    async fn says(&self, more: Value) {
        let mut body = json!({
            "room_id": tea(),
            "guest_can_join": false,
            "num_joined_members": 3,
            "world_readable": false,
            "name": "Tea house",
        });
        if let (Some(body), Value::Object(more)) = (body.as_object_mut(), more) {
            body.extend(more);
        }
        Mock::given(method("GET"))
            .and(path_regex("summary"))
            .respond_with(ResponseTemplate::new(200).set_body_json(body))
            .mount(self.server.server())
            .await;
    }

    async fn carried_out(&self, place: &Place, command: KnockCommand) -> Option<RoomKey> {
        let asked = Cell::new(None);
        let target = target(&self.client, &self.keys, place, |_, _| None).await;
        run(&self.client, &self.keys, target, command, |room| {
            asked.set(Some(room));
        })
        .await;
        asked.get()
    }

    async fn look(&self, place: Place, join_refused: bool) -> LookOutcome {
        let (done, answer) = look_reply();
        let command = KnockCommand::Look {
            place: place.clone(),
            join_refused,
            done,
        };
        assert_eq!(self.carried_out(&place, command).await, None);
        answer.await.expect("an answer")
    }

    async fn ask(&self, place: Place, reason: &str, confirmed: bool) -> KnockOutcome {
        let (done, answer) = knock_reply();
        let command = KnockCommand::Ask {
            place: place.clone(),
            named: self.named.get(),
            reason: reason.to_owned(),
            confirmed,
            done,
        };
        let told = self.carried_out(&place, command).await;
        let outcome = answer.await.expect("an answer");
        assert_eq!(told, outcome.ok(), "a request that went out is told of");
        outcome
    }

    /// The requests to join that were sent: their query and body.
    async fn sent(&self) -> Vec<(String, Value)> {
        let all = self.server.server().received_requests().await;
        all.unwrap_or_default()
            .into_iter()
            .filter(|request| request.url.path().contains("/knock/"))
            .map(|request| {
                (
                    request.url.query().unwrap_or_default().to_owned(),
                    serde_json::from_slice(&request.body).unwrap_or(Value::Null),
                )
            })
            .collect()
    }
}

fn link(href: &str) -> Place {
    Place::Link(href.to_owned())
}

/// The rule and the account's place decide: a room that takes requests is
/// asked, one with a mixed rule after a refused join alone, and a ban shuts
/// it. The look itself asks nothing of the room.
#[tokio::test]
async fn a_look_says_how_to_get_in() {
    for (more, refused, way) in [
        (json!({ "join_rule": "knock" }), false, WayIn::Ask),
        (
            json!({ "join_rule": "knock", "membership": "leave" }),
            false,
            WayIn::Ask,
        ),
        (
            json!({ "join_rule": "knock", "membership": "ban" }),
            false,
            WayIn::Barred,
        ),
        (json!({ "join_rule": "public" }), false, WayIn::Join),
        (json!({}), true, WayIn::Closed),
        (json!({ "join_rule": "invite" }), true, WayIn::Closed),
        (
            json!({ "join_rule": "knock_restricted", "allowed_room_ids": [] }),
            false,
            WayIn::Join,
        ),
        (
            json!({ "join_rule": "knock_restricted", "allowed_room_ids": [] }),
            true,
            WayIn::Ask,
        ),
    ] {
        let asker = Asker::new().await;
        asker.says(more.clone()).await;
        let looked = asker.look(link(LINK), refused).await.expect("a room");
        assert_eq!(way_name(looked.way), way_name(way), "{more}");
        assert_eq!(looked.name.as_deref(), Some("Tea house"));
        assert_eq!(looked.room, Some(asker.keys.room(tea())));
        assert_eq!(asker.sent().await, []);
    }
}

/// Without a summary nothing is known of the rule: a join is tried first,
/// and nothing is offered after a refused one. A link to a person is no
/// room.
#[tokio::test]
async fn a_look_without_a_summary_offers_no_request() {
    let asker = Asker::new().await;
    for (refused, way) in [(false, WayIn::Join), (true, WayIn::Closed)] {
        let looked = asker.look(link(LINK), refused).await.expect("a room");
        assert_eq!(way_name(looked.way), way_name(way));
        assert_eq!(looked.name, None);
    }
    let person = link("https://matrix.to/#/@ada:hs.test");
    assert_eq!(
        asker.look(person.clone(), false).await,
        Err(KnockError::UnknownRoom)
    );
    assert_eq!(
        asker.ask(person, "", true).await,
        Err(KnockError::UnknownRoom)
    );
}

/// What the account holds itself wins over the summary.
#[tokio::test]
async fn a_look_knows_where_the_account_is() {
    let asker = Asker::new().await;
    asker.says(json!({ "join_rule": "knock" })).await;
    let place = link(LINK);
    let server = &asker.server;
    server
        .sync_room(&asker.client, KnockedRoomBuilder::new(tea()))
        .await;
    let looked = asker.look(place.clone(), false).await.expect("a room");
    assert_eq!(way_name(looked.way), "waiting");
    assert_eq!(
        asker.ask(place.clone(), "", true).await,
        Err(KnockError::AlreadyAsked)
    );
    server
        .sync_room(&asker.client, InvitedRoomBuilder::new(tea()))
        .await;
    let looked = asker.look(place.clone(), false).await.expect("a room");
    assert_eq!(way_name(looked.way), "invitation");
    assert_eq!(
        asker.ask(place.clone(), "", true).await,
        Err(KnockError::Invited)
    );
    server
        .sync_room(&asker.client, JoinedRoomBuilder::new(tea()))
        .await;
    let looked = asker.look(place.clone(), false).await.expect("a room");
    assert_eq!(way_name(looked.way), "open");
    assert_eq!(asker.ask(place, "", true).await, Err(KnockError::AlreadyIn));
    assert_eq!(asker.sent().await, []);
}

/// One request goes out, once it was agreed to, over the link's servers and
/// with the reason but for the blanks around it; an empty reason is left
/// out.
#[tokio::test]
async fn an_ask_sends_one_request() {
    let asker = Asker::new().await;
    asker.server.mock_room_knock(tea()).ok(tea()).mount().await;
    assert_eq!(
        asker.ask(link(LINK), "We met", false).await,
        Err(KnockError::Unconfirmed)
    );
    let long = "a".repeat(501);
    assert_eq!(
        asker.ask(link(LINK), &long, true).await,
        Err(KnockError::ReasonTooLong)
    );
    assert_eq!(asker.sent().await, []);
    let key = asker.keys.room(tea());
    assert_eq!(asker.ask(link(LINK), "  We met ", true).await, Ok(key));
    let sent = asker.sent().await;
    let [(query, body)] = &sent[..] else {
        panic!("one request, not {}", sent.len());
    };
    assert!(query.contains("via=one.example"), "{query}");
    assert_eq!(*body, json!({ "reason": "We met" }));

    let asker = Asker::new().await;
    asker.server.mock_room_knock(tea()).ok(tea()).mount().await;
    asker.ask(link(LINK), " \n ", true).await.expect("asked");
    assert_eq!(asker.sent().await[0].1, json!({}));
}

/// An alias is looked up first, so that the request names the room that was
/// asked about; its servers are passed on, up to five.
#[tokio::test]
async fn an_alias_is_looked_up_first() {
    let asker = Asker::new().await;
    let servers = (1..=9).map(|n| format!("s{n}.example")).collect();
    asker
        .server
        .mock_room_directory_resolve_alias()
        .ok(tea().as_str(), servers)
        .mount()
        .await;
    asker.server.mock_room_knock(tea()).ok(tea()).mount().await;
    asker.ask(link(ALIAS), "", true).await.expect("asked");
    let sent = asker.sent().await;
    assert_eq!(sent.len(), 1);
    assert!(sent[0].0.contains("s5.example") && !sent[0].0.contains("s6.example"));
}

/// An alias that leads to another room by the time the user agrees sends
/// nothing: they were asked about the first.
#[tokio::test]
async fn a_moved_alias_asks_no_other_room() {
    let asker = Asker::new().await;
    asker
        .server
        .mock_room_directory_resolve_alias()
        .ok(tea().as_str(), Vec::new())
        .mount()
        .await;
    asker.server.mock_room_knock(tea()).ok(tea()).mount().await;
    let other = asker.keys.room(room_id!("!other:hs.test"));
    asker.named.set(Some(other));
    assert_eq!(
        asker.ask(link(ALIAS), "", true).await,
        Err(KnockError::OtherRoom)
    );
    assert_eq!(asker.sent().await, []);
    let same = asker.keys.room(tea());
    asker.named.set(Some(same));
    assert_eq!(asker.ask(link(ALIAS), "", true).await, Ok(same));
}

/// What the homeserver answers is told apart, and a request it refused is
/// not sent again.
#[tokio::test]
async fn a_refused_request_says_why() {
    for (status, code, error) in [
        (403, "M_FORBIDDEN", KnockError::NotAllowed),
        (429, "M_LIMIT_EXCEEDED", KnockError::TooManyTries),
        (400, "M_INVALID_PARAM", KnockError::Refused),
    ] {
        let asker = Asker::new().await;
        Mock::given(method("POST"))
            .and(path_regex("/knock/"))
            .respond_with(
                ResponseTemplate::new(status)
                    .set_body_json(json!({ "errcode": code, "error": "No" })),
            )
            .mount(asker.server.server())
            .await;
        assert_eq!(asker.ask(link(LINK), "", true).await, Err(error));
        assert_eq!(asker.sent().await.len(), 1);
    }
}
