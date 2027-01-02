// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Whom messages are to, as the network map asks for it.

use matrix_sdk::deserialized_responses::TimelineEvent;
use matrix_sdk::ruma::room_version_rules::RedactionRules;
use matrix_sdk::ruma::serde::Raw;
use serde_json::{Value, json};

use super::super::content;
use super::*;

const ROOM: &str = "!town:example.org";

struct Temp(PathBuf);

impl Temp {
    fn new() -> Self {
        let name = format!("kyubi-talk-{}", uuid::Uuid::new_v4());
        let dir = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&dir).expect("a directory");
        Self(dir)
    }

    fn open(&self) -> Connection {
        open(&self.0).expect("the index opens").0
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _left = std::fs::remove_dir_all(&self.0);
    }
}

fn room() -> OwnedRoomId {
    RoomId::parse(ROOM).expect("a room ID")
}

/// A message of `sender` at `time` with what else its content says.
fn message(id: &str, sender: &str, time: u64, more: &Value) -> TimelineEvent {
    let mut content = json!({ "msgtype": "m.text", "body": "hello there" });
    for (key, value) in more.as_object().expect("an object") {
        content[key] = value.clone();
    }
    let event = json!({
        "type": "m.room.message", "event_id": id, "sender": sender,
        "origin_server_ts": time, "content": content,
    });
    TimelineEvent::from_plaintext(Raw::from_json_string(event.to_string()).expect("JSON"))
}

fn mentions(people: &[&str]) -> Value {
    json!({ "m.mentions": { "user_ids": people } })
}

fn answers(id: &str, people: &[&str]) -> Value {
    let mut more = mentions(people);
    more["m.relates_to"] = json!({ "m.in_reply_to": { "event_id": id } });
    more
}

fn take(connection: &mut Connection, events: &[TimelineEvent]) {
    let part = content::part(events, &RedactionRules::V11);
    let _change = super::super::lines::beside(connection, &room(), &part).expect("taken in");
}

/// Who spoke with whom since `cutoff`, and how often.
fn spoke(connection: &Connection, cutoff: i64) -> Vec<(String, String, u64)> {
    let mut all: Vec<_> = talk(connection, cutoff)
        .expect("read")
        .into_iter()
        .map(|talk| {
            assert_eq!(talk.room, room());
            let mut two = talk.people.map(|person| person.localpart().to_owned());
            two.sort();
            let [one, two] = two;
            (one, two, talk.messages)
        })
        .collect();
    all.sort();
    all
}

fn line(one: &str, two: &str, messages: u64) -> (String, String, u64) {
    (one.to_owned(), two.to_owned(), messages)
}

const A: &str = "@a:example.org";
const B: &str = "@b:example.org";
const C: &str = "@c:example.org";

fn some() -> Vec<TimelineEvent> {
    vec![
        message("$1", A, 1_000, &json!({})),
        // An answer that mentions whom it answers is one message to them.
        message("$2", B, 2_000, &answers("$1", &[A])),
        message("$3", A, 3_000, &answers("$2", &[])),
        message("$4", C, 4_000, &mentions(&[A, B])),
        // Nobody speaks with themselves.
        message("$5", C, 5_000, &answers("$4", &[C])),
        // What a message in a thread names for older clients is no answer.
        message(
            "$6",
            B,
            6_000,
            &json!({ "m.relates_to": {
                "rel_type": "m.thread", "event_id": "$4",
                "is_falling_back": true, "m.in_reply_to": { "event_id": "$5" },
            }}),
        ),
        // An answer to what isn't known is an answer to nobody.
        message("$7", B, 7_000, &answers("$0", &[])),
    ]
}

#[test]
fn answers_and_mentions_tie_two_people() {
    let dir = Temp::new();
    let mut connection = dir.open();
    take(&mut connection, &some());
    let all = [line("a", "b", 2), line("a", "c", 1), line("b", "c", 1)];
    assert_eq!(spoke(&connection, 0), all);
    assert_eq!(
        spoke(&connection, 2_500),
        [line("a", "b", 1), line("a", "c", 1), line("b", "c", 1)]
    );
    // Read once more, nothing counts twice.
    take(&mut connection, &some());
    assert_eq!(spoke(&connection, 0), all);
}

#[test]
fn a_call_to_everybody_is_to_nobody() {
    let dir = Temp::new();
    let mut connection = dir.open();
    let many: Vec<String> = (0..9).map(|n| format!("@p{n}:example.org")).collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    take(
        &mut connection,
        &[
            message("$1", A, 1_000, &mentions(&many)),
            message("$2", A, 2_000, &mentions(&many[..8])),
        ],
    );
    assert_eq!(spoke(&connection, 0).len(), 8);

    // Nor is what calls the whole room, whoever it names besides.
    let mut all = mentions(&many[..1]);
    all["m.mentions"]["room"] = json!(true);
    let dir = Temp::new();
    let mut connection = dir.open();
    take(&mut connection, &[message("$3", A, 3_000, &all)]);
    assert_eq!(spoke(&connection, 0), []);
}

#[test]
fn whom_a_message_is_to_goes_with_it() {
    let dir = Temp::new();
    let mut connection = dir.open();
    take(&mut connection, &some());
    connection
        .execute("DELETE FROM message", [])
        .expect("deleted");
    for table in ["mention", "answer"] {
        let left: i64 = connection
            .query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
                row.get(0)
            })
            .expect("counted");
        assert_eq!(left, 0, "{table}");
    }
}

#[test]
fn an_index_made_before_learns_it() {
    let dir = Temp::new();
    let mut connection = dir.open();
    take(&mut connection, &some());
    connection
        .execute_batch(
            "DROP TRIGGER message_gone; DROP TABLE mention; DROP TABLE answer;
             UPDATE room SET whole = 1;",
        )
        .expect("as it was");
    drop(connection);
    let mut connection = dir.open();
    assert!(whole_rooms(&mut connection).expect("read").is_empty());
    assert_eq!(spoke(&connection, 0), []);
    take(&mut connection, &some());
    assert_eq!(spoke(&connection, 0).len(), 3);
}
