// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the index deletes under a cut, and what is left of it on the disk.

use matrix_sdk::deserialized_responses::TimelineEvent;
use matrix_sdk::ruma::room_version_rules::RedactionRules;
use matrix_sdk::ruma::serde::Raw;
use serde_json::json;

use super::super::{content, lines, table};
use super::*;

struct Temp(std::path::PathBuf);

impl Temp {
    fn new() -> Self {
        let name = format!("kyubi-limits-{}", uuid::Uuid::new_v4());
        let dir = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&dir).expect("a directory");
        Self(dir)
    }

    fn open(&self) -> Connection {
        table::open(&self.0).expect("the index opens").0
    }

    fn size(&self) -> u64 {
        table::files(&self.0.join(table::FILE))
            .iter()
            .filter_map(|file| std::fs::metadata(file).ok())
            .map(|file| file.len())
            .sum()
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _left = std::fs::remove_dir_all(&self.0);
    }
}

fn room(name: &str) -> OwnedRoomId {
    RoomId::parse(format!("!{name}:example.org")).expect("a room ID")
}

fn message(id: &str, time: u64, body: &str, edits: Option<&str>) -> TimelineEvent {
    let mut content = json!({ "msgtype": "m.text", "body": body });
    if let Some(target) = edits {
        content["m.new_content"] = json!({ "msgtype": "m.text", "body": body });
        content["m.relates_to"] = json!({ "rel_type": "m.replace", "event_id": target });
    }
    let event = json!({
        "type": "m.room.message", "event_id": id, "sender": "@a:example.org",
        "origin_server_ts": time, "content": content,
    });
    TimelineEvent::from_plaintext(Raw::from_json_string(event.to_string()).expect("JSON"))
}

fn take(connection: &mut Connection, room: &RoomId, events: &[TimelineEvent]) {
    let part = content::part(events, &RedactionRules::V11);
    let _change = lines::beside(connection, room, &part).expect("taken in");
}

fn count(connection: &Connection, table: &str) -> i64 {
    connection
        .query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
            row.get(0)
        })
        .expect("counted")
}

/// How many messages the word index finds the first three letters of `word`
/// in.
fn found(connection: &Connection, word: &str) -> i64 {
    connection
        .query_row(
            "SELECT count(*) FROM words WHERE words MATCH ?1",
            [word.chars().take(3).collect::<String>()],
            |row| row.get(0),
        )
        .expect("looked up")
}

fn cut_at(connection: &mut Connection, room: &RoomId, cut_ms: u64) {
    let cuts = [Cut {
        room: room.to_owned(),
        cut_ms,
        anew: false,
    }];
    let space = space(connection).expect("read");
    cut(connection, space, &cuts, 0).expect("written");
}

/// Lets go to the end. Which rooms lost something, and in how many parts.
fn let_all_go(connection: &mut Connection) -> (Vec<OwnedRoomId>, usize) {
    let (mut rooms, mut parts) = (Vec::new(), 0);
    let mut next = Some(Next::Delete);
    while let Some(part) = next {
        let gone = go_on(connection, part).expect("deleted");
        rooms.extend(gone.0);
        next = gone.1;
        parts += 1;
    }
    (rooms, parts)
}

/// Whether the word index has `letter` anywhere on disk, in what it only notes
/// as deleted too.
fn written(connection: &Connection, letter: &str) -> bool {
    connection
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM words_data WHERE instr(block, CAST(?1 AS BLOB)))",
            [letter],
            |row| row.get(0),
        )
        .expect("read")
}

/// What is older than a room's cut goes, with the edits of it, and nothing
/// else does.
#[test]
fn what_is_older_than_the_cut_goes_and_nothing_else() {
    let temp = Temp::new();
    let mut connection = temp.open();
    let (tea, jam) = (room("tea"), room("jam"));
    take(
        &mut connection,
        &tea,
        &[
            message("$1", 100, "kettle", None),
            message("$2", 300, "teapot", Some("$1")),
            message("$3", 200, "saucer", None),
            message("$4", 310, "spoons", Some("$3")),
            message("$5", 150, "lemons", Some("$gone")),
            message("$6", 320, "sugars", Some("$gone")),
        ],
    );
    take(&mut connection, &jam, &[message("$1", 100, "cherry", None)]);
    assert_eq!(found(&connection, "teapot"), 1, "as it was edited");

    cut_at(&mut connection, &tea, 200);
    let (gone, _parts) = let_all_go(&mut connection);
    assert_eq!(gone, [tea.clone(), tea.clone()], "messages, then an edit");
    assert_eq!(let_all_go(&mut connection).0, [] as [OwnedRoomId; 0]);
    // The message at the very moment stays, with its edit, and so does an
    // edit whose message is not here until its own time.
    for (word, times) in [("teapot", 0), ("kettle", 0), ("spoons", 1), ("cherry", 1)] {
        assert_eq!(found(&connection, word), times, "{word}");
    }
    assert_eq!(count(&connection, "message"), 2);
    assert_eq!(count(&connection, "edit"), 2);
    assert_eq!(count(&connection, "event"), 4);
    connection
        .execute(
            "INSERT INTO words (words, rank) VALUES ('integrity-check', 1)",
            [],
        )
        .expect("the word index fits the messages");
    let days = days(&connection, 1_000).expect("read");
    let days: Vec<(u64, u64)> = days
        .iter()
        .map(|day| (day.since_ms, day.messages))
        .collect();
    assert_eq!(days, [(0, 2)]);
}

/// What is deleted for another reason while the word index is being merged is
/// overwritten too, and what comes in meanwhile is found.
#[test]
fn what_others_delete_during_the_merge_is_overwritten() {
    let temp = Temp::new();
    let mut connection = temp.open();
    let tea = room("tea");
    let events: Vec<TimelineEvent> = (0..1_200_u64)
        .map(|n| {
            let word = if n == 1_100 { "ффф" } else { "kettle" };
            message(
                &format!("$event{n}"),
                1_000 + n,
                &format!("{word} {}", n * 7_919),
                None,
            )
        })
        .collect();
    for some in events.chunks(100) {
        take(&mut connection, &tea, some);
    }
    assert!(written(&connection, "ф"));
    cut_at(&mut connection, &tea, 1_600);
    let mut next = Some(Next::Delete);
    while let Some(part) = next {
        next = go_on(&mut connection, part).expect("deleted").1;
        if part == (Next::Merge { begun: false }) {
            let (id, text): (i64, String) = connection
                .query_row(
                    "SELECT id, text FROM message WHERE text LIKE '%ффф%'",
                    [],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .expect("there");
            words_out(&connection, id, &text).expect("taken out");
            connection
                .execute("DELETE FROM message WHERE id = ?1", [id])
                .expect("deleted");
            take(
                &mut connection,
                &tea,
                &[message("$new", 9_000, "ыыы", None)],
            );
        }
    }
    assert!(!written(&connection, "ф"));
    assert_eq!(found(&connection, "ыыы"), 1);
    assert_eq!(count(&connection, "message"), 600);
}

/// A message that says it is from the future is of today.
#[test]
fn no_day_is_later_than_today() {
    let temp = Temp::new();
    let mut connection = temp.open();
    let tea = room("tea");
    let today = 20_000 * DAY_MS;
    let events = [
        message("$1", today - 1, "kettle", None),
        message("$2", today + 1, "saucer", None),
        message("$3", today + 400 * DAY_MS, "spoons", None),
        message("$4", u64::MAX, "lemons", None),
    ];
    take(&mut connection, &tea, &events);
    let days = days(&connection, today + 5).expect("read");
    let days: Vec<(u64, u64)> = days
        .iter()
        .map(|day| (day.since_ms, day.messages))
        .collect();
    assert_eq!(days[0], (today - DAY_MS, 1));
    assert_eq!(days[1].0, today);
    assert_eq!(days.len(), 2);
}

/// What is deleted leaves the disk: half of the messages take half the space,
/// and nothing of their words is left, also where the app stopped in between.
#[test]
fn the_space_of_what_goes_is_given_back() {
    for stopped in [false, true] {
        let temp = Temp::new();
        let mut connection = temp.open();
        let tea = room("tea");
        let words = [
            "kettle", "saucer", "spoon", "lemon", "sugar", "biscuit", "napkin",
        ];
        let events: Vec<TimelineEvent> = (0..4_000_usize)
            .map(|n| {
                let body: Vec<&str> = (0..7).map(|at| words[(n * (at + 3) + n / 7) % 7]).collect();
                let first = if n < 2_000 { "жжж" } else { "ыыы" };
                let body = format!("{first} {} {}", body.join(" "), n * 7_919);
                message(&format!("$event{n}"), 1_000 + n as u64, &body, None)
            })
            .collect();
        for some in events.chunks(100) {
            take(&mut connection, &tea, some);
        }
        let_all_go(&mut connection);
        let before = temp.size();
        assert!(written(&connection, "ж"));
        cut_at(&mut connection, &tea, 3_000);
        if stopped {
            let mut next = Next::Delete;
            while next == Next::Delete {
                let gone = go_on(&mut connection, next).expect("deleted");
                next = gone.1.expect("the space is next");
            }
            assert!(written(&connection, "ж"), "noted as deleted");
            drop(connection);
            connection = temp.open();
        }
        assert_eq!(is_merging(&connection).expect("read"), stopped);
        let_all_go(&mut connection);
        assert!(!is_merging(&connection).expect("read"));
        assert!(!written(&connection, "ж"));
        assert!(written(&connection, "ы"));
        assert_eq!(count(&connection, "message"), 2_000);
        let after = temp.size();
        assert!(after * 100 <= before * 60, "{after} of {before} bytes");
    }
}
