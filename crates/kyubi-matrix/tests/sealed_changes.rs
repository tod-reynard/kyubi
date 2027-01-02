// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests of what a timeline says of the changes of a room that came
//! encrypted (D1098), through a started actor against matrix-sdk's
//! `MatrixMockServer`: from a sync, which leaves them as they came, and from
//! the room's history, which matrix-sdk decrypts. Every identifier is
//! synthetic.

use eyeball_im::Vector;
use kyubi_matrix::account::actor::{Command, Options};
use kyubi_matrix::account::changes::{Swap, Was, What};
use kyubi_matrix::account::filter::TimelineClaims;
use kyubi_matrix::account::focused::{FocusCommand, FocusTarget};
use kyubi_matrix::account::links::{LinkCommand, LinkedEvent};
use kyubi_matrix::account::notify::ProfileIds;
use kyubi_matrix::account::rows::{RowContent, Shield, TimelineRow};
use matrix_sdk::ruma::{EventId, RoomId};
use matrix_sdk::test_utils::wiremock::matchers::path_regex;
use matrix_sdk::test_utils::wiremock::{Mock, ResponseTemplate};
use serde_json::{Value, json};
use tokio::sync::oneshot;

use crate::actor_timelines::{Account, ROOM};
use crate::encrypted_state::{Server, Session, deletion, first, name, start};
use crate::resend_state::answers;

const SENDER: &str = "@carol:hs.test";

/// `event`, which replaced `earlier`, as a homeserver says it.
fn after(mut event: Value, earlier: &Value) -> Value {
    event["unsigned"] = json!({
        "prev_content": earlier["content"],
        "prev_sender": earlier["sender"],
        "replaces_state": earlier["event_id"],
    });
    event
}

fn topic(session: &mut Session, id: &str, at: u64, topic: &str) -> Value {
    let inner = ("m.room.topic", Some(""), json!({ "topic": topic }));
    session.seal(id, at, "m.room.topic:", inner)
}

/// The change whose event has the ID `id`, in words: its type and what it
/// did, or that the row has no line.
fn said(account: &Account, id: &str) -> Option<String> {
    said_in(&account.rows, id)
}

fn said_in(rows: &Vector<TimelineRow>, id: &str) -> Option<String> {
    let row = rows.iter().find(|row| {
        let source = row.source.as_ref();
        let json = source.and_then(|source| source.original.as_deref());
        json.and_then(|json| serde_json::from_str::<Value>(json).ok())
            .is_some_and(|event| event["event_id"] == id)
    })?;
    let source = row.source.as_ref()?;
    let change = match &row.content {
        RowContent::Change(change) => change,
        RowContent::Other => return Some("no line".to_owned()),
        _ => return Some("another row".to_owned()),
    };
    assert!(change.known, "no module's renderer is asked");
    assert!(source.encrypted || change.what == What::Deleted);
    assert!(
        !matches!(source.shield, Shield::Red(_)),
        "it wasn't sent in the clear"
    );
    let what = match &change.what {
        What::Value(Swap { before, after }) => {
            let before = match before {
                Was::NotSaid => "?",
                Was::Unset => "nothing",
                Was::Set(before) => before,
            };
            format!("{before} > {}", after.as_deref().unwrap_or("nothing"))
        }
        What::Pins(Some((more, fewer))) => format!("+{} -{}", more.len(), fewer.len()),
        What::Locked => "locked".to_owned(),
        What::Deleted => "deleted".to_owned(),
        _ => "something else".to_owned(),
    };
    Some(format!("{}: {what}", change.event_type))
}

/// Waits until the changes are said so.
async fn until_said(account: &mut Account, expected: &[(&str, &str)]) {
    account
        .until(|account| expected.iter().all(|(id, _)| said(account, id).is_some()))
        .await;
    account.settle().await;
    for (id, words) in expected {
        assert_eq!(said(account, id).as_deref(), Some(*words), "{id}");
    }
}

/// D1098: a change that a sync brings says what it set, and what was there
/// before where that can be read too.
#[tokio::test(flavor = "multi_thread")]
async fn an_encrypted_change_says_what_it_changed() {
    let mut session = Session::new();
    let mut lost = Session::new();
    let tea = name(&mut session, "$tea:hs.test", 10, "Tea");
    let garden = name(&mut session, "$garden:hs.test", 11, "Garden");
    let old_topic = topic(&mut lost, "$old:hs.test", 12, "Beans");
    let new_topic = topic(&mut session, "$topic:hs.test", 13, "Peas");
    let pins = |session: &mut Session, id: &str, at, pinned: Value| {
        let inner = (
            "m.room.pinned_events",
            Some(""),
            json!({ "pinned": pinned }),
        );
        session.seal(id, at, "m.room.pinned_events:", inner)
    };
    let one_pin = pins(&mut session, "$pin:hs.test", 14, json!(["$a:hs.test"]));
    let other_pins = json!(["$b:hs.test", "$c:hs.test"]);
    let other_pins = pins(&mut session, "$pins:hs.test", 15, other_pins);
    // What the homeserver says was before, though its key is another
    // state's.
    let wrong = name(&mut session, "$wrong:hs.test", 16, "Shed");
    // What it says in the clear can't be what an encrypted one replaced.
    let forged = |session: &mut Session, id: &str, at, before: Value| {
        let mut event = name(session, id, at, "Shed");
        event["unsigned"] = json!({
            "prev_content": before,
            "prev_sender": SENDER,
            "replaces_state": "$tea:hs.test",
        });
        event
    };
    let plain = forged(
        &mut session,
        "$plain:hs.test",
        16,
        json!({ "name": "Loud" }),
    );
    let empty = forged(&mut session, "$empty:hs.test", 16, json!({}));
    let mut nameless = after(name(&mut session, "$nameless:hs.test", 16, "Shed"), &tea);
    nameless["unsigned"]["prev_sender"].take();
    let levels = json!({ "users": { SENDER: 100 } });
    let levels = ("m.room.power_levels", Some(""), levels);
    let levels = session.seal("$levels:hs.test", 17, "m.room.power_levels:", levels);
    let other = ("m.room.topic", Some(""), json!({ "topic": "Beans" }));
    let other = session.seal("$other:hs.test", 18, "m.room.name:", other);
    let gone = name(&mut session, "$gone:hs.test", 19, "Gone");

    let server = Server::new(first(true), Vec::new());
    let mut account = start("sealed-changes", &server, &[&session]).await;
    account.open(TimelineClaims::none()).await;
    server.tell_room(&json!({ "timeline": [
        tea,
        after(garden, &tea),
        after(new_topic, &old_topic),
        one_pin,
        after(other_pins, &one_pin),
        after(wrong, &old_topic),
        plain,
        empty,
        nameless,
        levels,
        other,
        gone,
    ] }));
    until_said(
        &mut account,
        &[
            ("$tea:hs.test", "m.room.name: ? > Tea"),
            ("$garden:hs.test", "m.room.name: Tea > Garden"),
            ("$topic:hs.test", "m.room.topic: ? > Peas"),
            ("$pins:hs.test", "m.room.pinned_events: +2 -1"),
            ("$wrong:hs.test", "m.room.name: ? > Shed"),
            ("$plain:hs.test", "m.room.name: ? > Shed"),
            ("$empty:hs.test", "m.room.name: ? > Shed"),
            ("$nameless:hs.test", "m.room.name: ? > Shed"),
            ("$levels:hs.test", "no line"),
            ("$other:hs.test", "no line"),
            ("$gone:hs.test", "m.room.name: ? > Gone"),
        ],
    )
    .await;
    // The key of what was before comes late.
    lost.give_to(&account.client).await;
    account
        .until(|account| {
            said(account, "$topic:hs.test").as_deref() == Some("m.room.topic: Beans > Peas")
        })
        .await;
    // A deleted one says nothing any more.
    // One that was refused has no line then either.
    let gone = ["$other:hs.test", "$gone:hs.test"].map(deletion);
    server.tell_room(&json!({ "timeline": gone }));
    let names = |account: &Account| {
        let changes = account.rows.iter().filter_map(|row| match &row.content {
            RowContent::Change(change) if change.what == What::Deleted => Some(change),
            _ => None,
        });
        changes
            .map(|change| change.event_type.to_string())
            .collect::<Vec<_>>()
    };
    account
        .until(|account| names(account) == ["m.room.name"])
        .await;
    account.settle().await;
    assert_eq!(names(&account), ["m.room.name"]);
    account.stop().await;
}

/// D1409: whether a change is one that the room encrypts. Nobody has to be
/// told of any other that it is readable.
#[tokio::test(flavor = "multi_thread")]
async fn a_change_says_whether_its_kind_is_encrypted_there() {
    let plain = |id: &str, at: u64, kind: &str, key: &str, content: Value| {
        json!({
            "event_id": id,
            "origin_server_ts": at,
            "sender": SENDER,
            "type": kind,
            "state_key": key,
            "content": content,
        })
    };
    let topic = json!({ "topic": "Beans" });
    let space = json!({ "via": ["hs.test"] });
    for (folder, sealed) in [("guarded-changes", true), ("open-changes", false)] {
        let mut session = Session::new();
        let server = Server::new(first(sealed), Vec::new());
        let mut account = start(folder, &server, &[&session]).await;
        account.open(TimelineClaims::none()).await;
        server.tell_room(&json!({ "timeline": [
            plain("$topic:hs.test", 10, "m.room.topic", "", topic.clone()),
            plain("$space:hs.test", 11, "m.space.child", "!a:hs.test", space.clone()),
            name(&mut session, "$tea:hs.test", 12, "Tea"),
        ] }));
        let guarded = |account: &Account| {
            let changes = account.rows.iter().filter_map(|row| match &row.content {
                RowContent::Change(change) => Some((change.event_type.to_string(), change.guarded)),
                _ => None,
            });
            changes
                .filter(|(kind, _)| !kind.starts_with("m.room.member"))
                .collect::<Vec<_>>()
        };
        let expected = [
            ("m.room.topic".to_owned(), sealed),
            ("m.space.child".to_owned(), false),
            ("m.room.name".to_owned(), true),
        ];
        account
            .until(|account| guarded(account).len() >= expected.len())
            .await;
        account.settle().await;
        let found = guarded(&account);
        assert!(found.ends_with(&expected), "{folder}: {found:?}");
        if !sealed {
            // Once the room's state is encrypted, the rows that are there
            // say so too.
            let on = json!({
                "algorithm": "m.megolm.v1.aes-sha2",
                "io.element.msc4362.encrypt_state_events": true,
            });
            let on = plain("$on:hs.test", 13, "m.room.encryption", "", on);
            server.tell_room(&json!({ "required_state": [on.clone()], "timeline": [on] }));
            let topic = ("m.room.topic".to_owned(), true);
            account
                .until(|account| guarded(account).contains(&topic))
                .await;
        }
        account.stop().await;
    }
}

/// D1098: one without its key says so, and what it set once the key comes.
#[tokio::test(flavor = "multi_thread")]
async fn a_change_whose_key_comes_late_is_read_then() {
    let mut session = Session::new();
    let garden = name(&mut session, "$garden:hs.test", 10, "Garden");
    let server = Server::new(first(true), Vec::new());
    let mut account = start("sealed-changes-late", &server, &[]).await;
    account.open(TimelineClaims::none()).await;
    server.tell_room(&json!({ "timeline": [garden] }));
    until_said(&mut account, &[("$garden:hs.test", "m.room.name: locked")]).await;
    session.give_to(&account.client).await;
    account
        .until(|account| {
            said(account, "$garden:hs.test").as_deref() == Some("m.room.name: ? > Garden")
        })
        .await;
    account.stop().await;
}

/// D1095, D1098: matrix-sdk decrypts what it reads from a room's history,
/// but not what was there before, which is never said to be nothing. One
/// whose type belongs in the clear has no line.
#[tokio::test(flavor = "multi_thread")]
async fn a_page_of_history_says_what_changed() {
    let mut session = Session::new();
    let mut lost = Session::new();
    let tea = name(&mut session, "$tea:hs.test", 10, "Tea");
    let garden = name(&mut session, "$garden:hs.test", 11, "Garden");
    let old_topic = topic(&mut lost, "$old:hs.test", 12, "Beans");
    let new_topic = topic(&mut session, "$topic:hs.test", 13, "Peas");
    let member = (
        "m.room.member",
        Some("@mallory:hs.test"),
        json!({ "membership": "join" }),
    );
    let packed = "m.room.member:@mallory:hs.test";
    let member = session.seal("$member:hs.test", 14, packed, member);
    let locked = name(&mut lost, "$locked:hs.test", 15, "Shed");
    let address = (
        "m.room.canonical_alias",
        Some(""),
        json!({ "alias": "#tea:hs.test" }),
    );
    let address = session.seal("$address:hs.test", 16, "m.room.canonical_alias:", address);
    let mut plain = name(&mut session, "$plain:hs.test", 17, "Shed");
    plain["unsigned"] = json!({ "prev_content": { "name": "Loud" } });
    let mut gone = name(&mut session, "$gone:hs.test", 18, "Gone");
    gone["content"] = json!({});
    gone["unsigned"] = json!({ "redacted_because": deletion("$gone:hs.test") });
    let mut page = vec![
        tea.clone(),
        address,
        plain,
        gone,
        after(garden, &tea),
        after(new_topic, &old_topic),
        member,
        locked,
    ];
    page.reverse();

    let mut room = first(true);
    let rooms = room["rooms"].as_object_mut().expect("rooms");
    for room in rooms.values_mut() {
        room["prev_batch"] = json!("t5");
        room["limited"] = json!(true);
        room["timeline"] = json!([{
            "type": "m.room.message",
            "event_id": "$last:hs.test",
            "sender": SENDER,
            "origin_server_ts": 20,
            "content": { "msgtype": "m.text", "body": "last" },
        }]);
    }
    let server = Server::new(room, Vec::new());
    let mut account = start("sealed-changes-history", &server, &[&session]).await;
    Mock::given(path_regex("/messages$"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(json!({ "start": "t5", "chunk": page })),
        )
        .with_priority(1)
        .mount(account.server.server())
        .await;
    account.open(TimelineClaims::none()).await;
    until_said(
        &mut account,
        &[
            ("$tea:hs.test", "m.room.name: ? > Tea"),
            ("$garden:hs.test", "m.room.name: Tea > Garden"),
            ("$topic:hs.test", "m.room.topic: ? > Peas"),
            ("$member:hs.test", "no line"),
            ("$address:hs.test", "no line"),
            ("$plain:hs.test", "m.room.name: ? > Shed"),
            ("$gone:hs.test", "m.room.name: deleted"),
            ("$locked:hs.test", "m.room.name: locked"),
        ],
    )
    .await;
    lost.give_to(&account.client).await;
    account
        .until(|account| {
            said(account, "$topic:hs.test").as_deref() == Some("m.room.topic: Beans > Peas")
                && said(account, "$locked:hs.test").as_deref() == Some("m.room.name: ? > Shed")
        })
        .await;
    account.stop().await;
}

/// D1098: a timeline around one event says the same, and hears of keys too.
#[tokio::test(flavor = "multi_thread")]
async fn a_timeline_around_an_event_says_what_changed() {
    let mut session = Session::new();
    let mut lost = Session::new();
    let tea = name(&mut session, "$tea:hs.test", 10, "Tea");
    let garden = name(&mut session, "$garden:hs.test", 11, "Garden");
    let locked = name(&mut lost, "$locked:hs.test", 12, "Shed");
    let mut gone = name(&mut session, "$gone:hs.test", 13, "Gone");
    gone["content"] = json!({});
    gone["unsigned"] = json!({ "redacted_because": deletion("$gone:hs.test") });
    let server = Server::new(first(true), Vec::new());
    let ids = ProfileIds::default();
    let options = Options {
        notify: Some(ids.clone()),
        ..Options::default()
    };
    let mut account =
        Account::start_over("sealed-changes-focus", server, options, async |client| {
            session.give_to(client).await;
        })
        .await;
    answers(
        &account,
        "/context/",
        json!({
            "start": "s", "end": "e", "state": [], "events_after": [gone],
            "event": locked, "events_before": [after(garden, &tea), tea],
        }),
    )
    .await;
    account.open(TimelineClaims::none()).await;
    let (done, found) = oneshot::channel();
    account.command(Command::Links(LinkCommand::Locate {
        room: account.room,
        event: ids.event(
            &RoomId::parse(ROOM).expect("a room ID"),
            &EventId::parse("$locked:hs.test").expect("an event ID"),
        ),
        done,
    }));
    let Some(LinkedEvent::NotLoaded(link)) = account.answer(found).await else {
        panic!("the room hasn't loaded it");
    };
    account.command(Command::Focus(FocusCommand::Open {
        room: account.room,
        target: FocusTarget::Link(link),
        focus: 1,
    }));
    account
        .until(|account| said_in(&account.focus_rows, "$locked:hs.test").is_some())
        .await;
    for (id, words) in [
        ("$tea:hs.test", "m.room.name: ? > Tea"),
        ("$garden:hs.test", "m.room.name: Tea > Garden"),
        ("$locked:hs.test", "m.room.name: locked"),
        ("$gone:hs.test", "m.room.name: deleted"),
    ] {
        let said = said_in(&account.focus_rows, id);
        assert_eq!(said.as_deref(), Some(words), "{id}");
    }
    lost.give_to(&account.client).await;
    account
        .until(|account| {
            let said = said_in(&account.focus_rows, "$locked:hs.test");
            said.as_deref() == Some("m.room.name: ? > Shed")
        })
        .await;
    account.stop().await;
}
