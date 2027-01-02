// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of the message index's database: whatever the order events come in,
//! it holds what a list of the messages would, and a query finds in it what
//! reading every message would find; and of how it follows the writes of an
//! event cache, one that ends too early and one it cannot note among them.
//! What the event cache and the homeserver bring to it is tested in
//! `tests/search.rs`.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use kyubi_core::message_index::{Kind, Seen, edit_may_change};
use kyubi_core::message_search::{Stretch, message_wanted};
use matrix_sdk::deserialized_responses::{
    AlgorithmInfo, DecryptedRoomEvent, EncryptionInfo, TimelineEvent, UnableToDecryptInfo,
    UnableToDecryptReason, VerificationLevel, VerificationState,
};
use matrix_sdk::ruma::room_version_rules::RedactionRules;
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{
    OwnedEventId, OwnedRoomId, OwnedUserId, RoomId, owned_device_id, room_id, user_id,
};
use matrix_sdk_base::check_validity_of_replacement_events;
use proptest::collection::vec;
use proptest::prelude::*;
use proptest::sample::select;
use rusqlite::Connection;
use serde_json::json;

use super::content::{Entry, Says, entry, fold};
use super::table::{self, Asks, Looked, Opened, Query};
use super::{MessageIndex, Told, locked};
use crate::account::search::Has;

struct Temp(PathBuf);

impl Temp {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("kyubi-table-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("a directory");
        Self(dir)
    }

    fn open(&self) -> (Connection, Opened) {
        table::open(&self.0).expect("the index opens")
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _gone = std::fs::remove_dir_all(&self.0);
    }
}

fn event_id(event: u8) -> OwnedEventId {
    format!("$e{event}:hs.test")
        .try_into()
        .expect("an event ID")
}

fn person(person: u8) -> OwnedUserId {
    format!("@p{person}:hs.test").try_into().expect("a user ID")
}

fn rooms() -> [OwnedRoomId; 2] {
    [
        room_id!("!a:hs.test").to_owned(),
        room_id!("!b:hs.test").to_owned(),
    ]
}

/// An event of the model: what it is once it can be read. An event ID always
/// stands for the same.
#[derive(Clone, Debug)]
struct Event {
    /// The event it edits.
    edits: Option<u8>,
    sender: u8,
    time: u64,
    kind: Kind,
    encrypted: bool,
    text: Option<String>,
    has: Option<Has>,
}

impl Event {
    fn entry(&self, event: u8, seen: Seen) -> Entry {
        let says = matches!(seen, Seen::Read).then(|| Says {
            edits: self.edits.map(event_id),
            answers: None,
            mentions: Vec::new(),
            sender: person(self.sender),
            time: self.time,
            kind: self.kind,
            encrypted: self.encrypted,
            content: match (&self.text, self.edits) {
                (Some(text), _) => Some((text.clone(), self.has)),
                (None, Some(_)) => None,
                (None, None) => Some((String::new(), self.has)),
            },
        });
        Entry {
            event: event_id(event),
            seen,
            says,
        }
    }
}

fn words() -> impl Strategy<Value = String> {
    vec(
        select(vec![
            'a', 'b', 'A', 'ß', 's', ' ', '茶', '"', '*', 'İ', '\'', ':',
        ]),
        0..9,
    )
    .prop_map(String::from_iter)
}

fn an_event() -> impl Strategy<Value = Event> {
    (
        proptest::option::of(0_u8..6),
        0_u8..2,
        0_u64..4,
        prop_oneof![6 => Just(Kind::Message), 1 => Just(Kind::Poll)],
        any::<bool>(),
        proptest::option::weighted(0.9, words()),
        proptest::option::of(select(vec![Has::Image, Has::Poll])),
    )
        .prop_map(|(edits, sender, time, kind, encrypted, text, has)| Event {
            edits,
            sender,
            time,
            kind,
            encrypted,
            text,
            has,
        })
}

/// What a list of all the sights of a room says: of each message its text,
/// by the rules in the order the design gives them.
fn model(events: &[Event], sights: &[(u8, Seen)]) -> (BTreeMap<u8, (String, Option<Has>)>, usize) {
    let seen = |event: u8, what: Seen| sights.contains(&(event, what));
    let read = |event: u8| seen(event, Seen::Read) && !seen(event, Seen::Gone);
    let numbered = || (0_u8..).zip(events);
    let messages = numbered()
        .filter(|(event, says)| read(*event) && says.edits.is_none())
        .map(|(event, says)| {
            let standing = numbered()
                .filter(|(edit, by)| {
                    read(*edit)
                        && by.edits == Some(event)
                        && by.text.is_some()
                        && by.sender == says.sender
                        && by.kind == says.kind
                        && (by.encrypted || !says.encrypted)
                })
                .max_by_key(|(edit, by)| (by.time, event_id(*edit)));
            let stands = standing.map_or(says, |(_, by)| by);
            (event, (stands.text.clone().unwrap_or_default(), stands.has))
        })
        .collect();
    let unreadable = numbered()
        .filter(|(event, _)| {
            seen(*event, Seen::Unreadable) && !seen(*event, Seen::Read) && !seen(*event, Seen::Gone)
        })
        .count();
    (messages, unreadable)
}

fn look(connection: &mut Connection, query: &Query) -> Looked {
    let none = BTreeSet::new();
    let raised = AtomicBool::new;
    table::look(connection, query, &none, &raised(false), &raised(false))
        .expect("the index is read")
        .expect("nothing stopped it")
}

fn intact(connection: &Connection) {
    connection
        .execute(
            "INSERT INTO words (words, rank) VALUES ('integrity-check', 0)",
            [],
        )
        .expect("the full-text index is whole");
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(400))]

    /// Whatever sights of events come, in whatever order and pieces, a query
    /// finds what it finds among the messages a list of the sights gives.
    #[test]
    fn a_query_finds_what_reading_every_message_finds(
        events in vec(an_event(), 6),
        sights in vec((0_u8..6, select(vec![Seen::Read, Seen::Read, Seen::Unreadable, Seen::Gone]), 0_usize..2), 0..24),
        piece in 1_usize..8,
        queries in vec(
            prop_oneof![
                4 => words(),
                1 => (words(), select(vec!["has:image", "from:p1", "has:poll"]))
                    .prop_map(|(words, filter)| format!("{words} {filter}")),
            ],
            1..5,
        ),
        // Parts of a text, so that some are found.
        part in (0_usize..6, 0_usize..4, 1_usize..6),
        ignored in proptest::option::weighted(0.3, 0_u8..2),
        // Half the queries have nothing but a word on where or when.
        stretch in (proptest::option::of(0_u64..5), proptest::option::of(0_u64..5)),
        narrows in any::<bool>(),
    ) {
        let stretch = Stretch { from: stretch.0, until: stretch.1 };
        let temp = Temp::new();
        let (mut connection, opened) = temp.open();
        prop_assert_eq!(opened, Opened::New);
        let rooms = rooms();
        for some in sights.chunks(piece) {
            for (at, room) in rooms.iter().enumerate() {
                let entries: Vec<Entry> = some
                    .iter()
                    .filter(|(_, _, of)| *of == at)
                    .map(|(event, seen, _)| events[usize::from(*event)].entry(*event, *seen))
                    .collect();
                table::take_in(&mut connection, room, &entries).expect("taken in");
            }
        }
        intact(&connection);
        let models: Vec<_> = (0..2)
            .map(|at| {
                let of: Vec<_> = sights
                    .iter()
                    .filter(|(_, _, of)| *of == at)
                    .map(|(event, seen, _)| (*event, *seen))
                    .collect();
                model(&events, &of)
            })
            .collect();
        let cut: String = events[part.0].text.iter().flat_map(|t| t.chars()).skip(part.1).take(part.2).collect();
        // Enough rooms that the index is read as a whole.
        let mut many = rooms.to_vec();
        for at in 0..8 {
            let room = OwnedRoomId::try_from(format!("!more{at}:hs.test")).expect("a room ID");
            table::take_in(&mut connection, &room, &[]).expect("taken in");
            many.push(room);
        }
        for query in queries.iter().chain([&cut, &String::new()]) {
            for scope in [&rooms[..], &rooms[..1], &many[..]] {
                let names = |user: u8| vec![fold(&format!("from:p{user}"))];
                let asked = Query {
                    rooms: scope.to_vec(),
                    asks: Asks::Own(HashMap::new()),
                    words: fold(query),
                    narrows,
                    stretch,
                    senders: scope
                        .iter()
                        .flat_map(|room| (0..2).map(move |user| ((room.clone(), person(user)), names(user))))
                        .collect::<HashMap<_, _>>(),
                    ignored: ignored.map(person).into_iter().collect(),
                };
                let heard = |event: u8| Some(events[usize::from(event)].sender) != ignored;
                let sent = |event: u8| {
                    let time = events[usize::from(event)].time;
                    stretch.from.is_none_or(|from| time >= from) && stretch.until.is_none_or(|until| time < until)
                };
                let mut expected: Vec<(u64, String, String)> = Vec::new();
                for (room, (messages, _)) in scope.iter().zip(&models) {
                    for (event, (text, has)) in messages.iter().filter(|(event, _)| heard(**event)) {
                        let says = &events[usize::from(*event)];
                        let mut marks = names(says.sender);
                        marks.extend(has.map(|has| fold(&format!("has:{}", has.name()))));
                        if message_wanted(&asked.words, narrows, &fold(text), &marks, says.time, stretch) {
                            expected.push((says.time, format!("{room} {}", event_id(*event)), text.clone()));
                        }
                    }
                }
                let looked = look(&mut connection, &asked);
                prop_assert!(looked.rows.is_sorted_by(|a, b| a.time >= b.time));
                let mut found: Vec<_> = looked
                    .rows
                    .iter()
                    .map(|row| (row.time, format!("{} {}", row.room, row.event), row.text.clone()))
                    .collect();
                found.sort();
                expected.sort();
                prop_assert_eq!(looked.found, expected.len());
                prop_assert_eq!(found, expected);
                let held: usize = models
                    .iter()
                    .take(scope.len())
                    .map(|(m, _)| m.keys().filter(|event| heard(**event) && sent(**event)).count())
                    .sum();
                let unreadable: usize = models.iter().take(scope.len()).map(|(_, u)| u).sum();
                prop_assert_eq!((looked.looked, looked.unreadable), (held, unreadable));
            }
        }
    }
}

/// How an event was encrypted.
fn sealed() -> Arc<EncryptionInfo> {
    Arc::new(EncryptionInfo {
        sender: user_id!("@p0:hs.test").to_owned(),
        sender_device: Some(owned_device_id!("DEVICE")),
        forwarder: None,
        algorithm_info: AlgorithmInfo::MegolmV1AesSha2 {
            curve25519_key: "key".to_owned(),
            sender_claimed_keys: BTreeMap::new(),
            session_id: None,
        },
        verification_state: VerificationState::Unverified(VerificationLevel::UnsignedDevice),
    })
}

/// The core's rule for edits is matrix-sdk's, over events it can tell apart:
/// every pair of senders, types, and whether each was encrypted and can be
/// read.
#[test]
fn an_edit_may_change_what_the_sdk_says_it_may() {
    let poll = json!({
        "question": { "org.matrix.msc1767.text": "Tea?" },
        "kind": "org.matrix.msc3381.poll.disclosed",
        "max_selections": 1,
        "answers": [{ "id": "1", "org.matrix.msc1767.text": "Yes" }],
    });
    let content = |poll_event: bool| {
        if poll_event {
            json!({
                "org.matrix.msc1767.text": "Tea?",
                "org.matrix.msc3381.poll.start": poll,
            })
        } else {
            json!({ "msgtype": "m.text", "body": "Tea" })
        }
    };
    let event = |id: &str, sender: u8, is_poll: bool, content: serde_json::Value| {
        let raw = json!({
            "type": if is_poll { "org.matrix.msc3381.poll.start" } else { "m.room.message" },
            "event_id": id,
            "sender": person(sender),
            "origin_server_ts": 1,
            "content": content,
        });
        TimelineEvent::from_plaintext(serde_json::from_value(raw).expect("a raw event"))
    };
    let mut allowed = 0;
    for bits in 0_u8..64 {
        let bit = |n: u8| bits & (1 << n) != 0;
        let (sender, is_poll, encrypted) = (u8::from(bit(0)), bit(1), bit(2));
        let message = event("$first:hs.test", 0, bit(3), content(bit(3)));
        let mut changed = content(is_poll);
        changed["m.relates_to"] = json!({ "rel_type": "m.replace", "event_id": "$first:hs.test" });
        if bit(5) {
            changed["m.new_content"] = content(is_poll);
        }
        let edit = event("$edit:hs.test", sender, is_poll, changed);
        let message_info = bit(4).then(sealed);
        let edit_info = encrypted.then(sealed);
        let sdk = check_validity_of_replacement_events(
            message.raw(),
            message_info.as_deref(),
            edit.raw(),
            edit_info.as_deref(),
        )
        .is_ok();
        let says = |event: &TimelineEvent, encrypted: bool| {
            let says = entry(event, &RedactionRules::V11)?.says?;
            let readable = says.content.is_some();
            let sent = kyubi_core::message_index::Sent {
                sender: u64::from(says.sender != person(0)),
                kind: says.kind,
                encrypted,
            };
            Some((sent, readable, says.edits))
        };
        let (of, _, _) = says(&message, bit(4)).expect("a message");
        // An edit without new content does not parse as one.
        let core = says(&edit, encrypted).is_some_and(|(by, readable, edits)| {
            edits.is_some() && edit_may_change(of, by, readable)
        });
        // Without new content the SDK lets an edit in clear pass, which says
        // nothing that could be shown.
        assert_eq!(core, sdk && bit(5), "{bits:06b}");
        allowed += u8::from(core);
    }
    assert_eq!(allowed, 6);
}

#[test]
fn a_room_is_read_again_after_a_write_that_did_not_end() {
    let temp = Temp::new();
    let [one, two] = rooms();
    let (mut connection, _) = temp.open();
    for room in [&one, &two] {
        let missed = table::missed(&connection, room).expect("asked");
        table::mark(&connection, room).expect("marked");
        table::take_in(&mut connection, room, &[]).expect("taken in");
        assert!(table::read_whole(&connection, room, missed).expect("noted"));
    }
    table::unmark(&mut connection, std::slice::from_ref(&one)).expect("unmarked");
    drop(connection);

    let (mut connection, opened) = temp.open();
    assert_eq!(opened, Opened::Kept);
    let whole = table::whole_rooms(&mut connection).expect("read");
    assert_eq!(whole, [one.clone()].into(), "a write of the other was out");
    // What was marked is read from now on, however often it is asked.
    let whole = table::whole_rooms(&mut connection).expect("read");
    assert_eq!(whole, [one.clone()].into());

    // A write nobody followed while the room was being read.
    let missed = table::missed(&connection, &two).expect("asked");
    table::miss(&connection, &two).expect("noted");
    assert!(!table::read_whole(&connection, &two, missed).expect("asked"));
    table::miss(&connection, &one).expect("noted");
    let whole = table::whole_rooms(&mut connection).expect("read");
    assert!(whole.is_empty());
}

#[test]
fn an_index_of_another_version_or_none_gives_way_to_an_empty_one() {
    let temp = Temp::new();
    let [room, _] = rooms();
    let fill = || {
        let (mut connection, opened) = temp.open();
        table::take_in(&mut connection, &room, &[]).expect("taken in");
        let missed = table::missed(&connection, &room).expect("asked");
        assert!(table::read_whole(&connection, &room, missed).expect("noted"));
        (connection, opened)
    };
    let (connection, _) = fill();
    connection
        .execute("UPDATE meta SET version = version + 1", [])
        .expect("another version");
    drop(connection);
    let (mut connection, opened) = temp.open();
    assert_eq!(opened, Opened::Anew);
    assert!(
        table::whole_rooms(&mut connection)
            .expect("read")
            .is_empty()
    );
    drop(connection);
    let (connection, opened) = fill();
    assert_eq!(opened, Opened::Kept);
    drop(connection);
    std::fs::write(temp.0.join(table::FILE), "no database at all").expect("written");
    let (mut connection, opened) = temp.open();
    assert_eq!(opened, Opened::Anew);
    assert!(
        table::whole_rooms(&mut connection)
            .expect("read")
            .is_empty()
    );
}

/// Of a deleted message, and of what an edit replaced, no file keeps a word.
/// Outside an account's directory the pages are not encrypted, so the files
/// can be read here.
#[test]
fn nothing_a_deleted_message_said_stays_on_disk() {
    let temp = Temp::new();
    let [room, _] = rooms();
    let said = |edits: Option<u8>, text: &str| Event {
        edits,
        sender: 0,
        time: 1,
        kind: Kind::Message,
        encrypted: false,
        text: Some(text.to_owned()),
        has: None,
    };
    let (mut connection, _) = temp.open();
    let mut take = |entry: Entry| {
        table::take_in(&mut connection, &room, &[entry]).expect("taken in");
    };
    let message = said(None, "zanzibar");
    let edit = said(Some(0), "quixotic");
    for other in 10..60 {
        take(said(None, "some other message").entry(other, Seen::Read));
    }
    take(message.entry(0, Seen::Read));
    take(edit.entry(1, Seen::Read));
    take(message.entry(0, Seen::Gone));
    // An edit that comes after the deletion is not kept either.
    take(said(Some(0), "xylorimba").entry(2, Seen::Read));
    intact(&connection);
    connection
        .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_row| Ok(()))
        .expect("written back");
    let kept = std::fs::read(temp.0.join(table::FILE)).expect("the file");
    let holds = |word: &str| kept.windows(word.len()).any(|at| at == word.as_bytes());
    assert!(holds("some other message"));
    connection
        .execute_batch("CREATE VIRTUAL TABLE temp.runs USING fts5vocab (main, words, row)")
        .expect("the runs of three letters");
    for word in ["zanzibar", "quixotic", "xylorimba"] {
        assert!(!holds(word), "{word}");
        for run in (0..word.len() - 2).filter_map(|at| word.get(at..at + 3)) {
            assert!(!holds(run), "a run of {word}");
            let kept: i64 = connection
                .query_row("SELECT count(*) FROM runs WHERE term = ?1", [run], |row| {
                    row.get(0)
                })
                .expect("asked");
            assert_eq!(kept, 0, "a run of {word}");
        }
    }
}

/// A search raised to stop ends without an answer.
#[test]
fn a_search_nobody_waits_for_ends() {
    let temp = Temp::new();
    let (mut connection, _) = temp.open();
    let [room, _] = rooms();
    table::take_in(&mut connection, &room, &[]).expect("taken in");
    let query = Query {
        rooms: vec![room],
        asks: Asks::Own(HashMap::new()),
        words: fold("tea"),
        narrows: false,
        stretch: Stretch {
            from: None,
            until: None,
        },
        senders: HashMap::new(),
        ignored: Vec::new(),
    };
    let none = BTreeSet::new();
    let raised = AtomicBool::new;
    let stopped = table::look(
        &mut connection,
        &query,
        &none,
        &raised(true),
        &raised(false),
    );
    assert!(stopped.expect("read").is_none());
}

/// A raw event of `$it`, with these fields beside its sender and time.
fn raw<T>(fields: serde_json::Value) -> Raw<T> {
    let mut event = json!({
        "event_id": "$it",
        "sender": "@p0:hs.test",
        "origin_server_ts": 1,
        "room_id": "!one:hs.test",
    });
    let (Some(event_fields), serde_json::Value::Object(fields)) = (event.as_object_mut(), fields)
    else {
        unreachable!("both are objects")
    };
    event_fields.extend(fields);
    serde_json::from_value(event).expect("a raw event")
}

/// A deletion counts for the event it names, in the place where the rules of
/// the room's version have it, and for nothing when somebody encrypted it.
#[test]
fn a_deletion_is_a_sight_of_what_it_deletes() {
    let gone = |event: &TimelineEvent, rules: &RedactionRules| {
        entry(event, rules)
            .filter(|entry| entry.seen == Seen::Gone)
            .map(|entry| entry.event.to_string())
    };
    let both = json!({
        "type": "m.room.redaction",
        "redacts": "$old",
        "content": { "redacts": "$new" },
    });
    let event = TimelineEvent::from_plaintext(raw(both.clone()));
    assert_eq!(gone(&event, &RedactionRules::V1).as_deref(), Some("$old"));
    assert_eq!(gone(&event, &RedactionRules::V9).as_deref(), Some("$old"));
    assert_eq!(gone(&event, &RedactionRules::V11).as_deref(), Some("$new"));

    let decrypted = DecryptedRoomEvent {
        event: raw(both),
        encryption_info: sealed(),
        unsigned_encryption_info: None,
    };
    let event = TimelineEvent::from_decrypted(decrypted, None);
    assert_eq!(gone(&event, &RedactionRules::V11), None);

    // One that was deleted itself no longer says what it deleted.
    let event = TimelineEvent::from_plaintext(raw(json!({
        "type": "m.room.redaction",
        "content": {},
        "unsigned": { "redacted_because": deletion() },
    })));
    assert_eq!(gone(&event, &RedactionRules::V9), None);
}

fn deletion() -> serde_json::Value {
    json!({
        "type": "m.room.redaction",
        "event_id": "$deletion",
        "sender": "@p0:hs.test",
        "origin_server_ts": 2,
        "content": { "redacts": "$it" },
        "redacts": "$it",
    })
}

/// The event cache still calls a deleted event one it cannot decrypt.
#[test]
fn a_deleted_event_that_was_never_read_is_gone() {
    let cannot = || UnableToDecryptInfo {
        session_id: Some("session".to_owned()),
        reason: UnableToDecryptReason::MissingMegolmSession {
            withheld_code: None,
        },
    };
    let unread = raw(json!({
        "type": "m.room.encrypted",
        "content": {
            "algorithm": "m.megolm.v1.aes-sha2",
            "ciphertext": "sealed",
            "session_id": "session",
        },
    }));
    let deleted = raw(json!({
        "type": "m.room.encrypted",
        "content": {},
        "unsigned": { "redacted_because": deletion() },
    }));
    for (event, seen) in [(unread, Seen::Unreadable), (deleted, Seen::Gone)] {
        let event = TimelineEvent::from_utd(event, cannot());
        let entry = entry(&event, &RedactionRules::V11).expect("an event to note");
        assert_eq!(entry.seen, seen);
        assert_eq!(entry.event, "$it");
    }
}

/// An index with `room` read whole, attended by the test itself: what the
/// task would be told comes from the receiver.
async fn attended(
    temp: &Temp,
    room: &RoomId,
) -> (MessageIndex, tokio::sync::mpsc::UnboundedReceiver<Told>) {
    let (connection, _) = temp.open();
    let missed = table::missed(&connection, room).expect("asked");
    assert!(table::read_whole(&connection, room, missed).expect("noted"));
    drop(connection);
    let index = MessageIndex::open(&temp.0).await;
    let heard = locked(&index.inner.heard).take().expect("never attended");
    index.inner.out.lock().await.attended = true;
    (index, heard)
}

/// Whether the database has `room` marked, and whether as whole, as another
/// connection sees it.
fn on_disk(temp: &Temp, room: &RoomId) -> (bool, bool) {
    let connection = table::connect(&temp.0.join(table::FILE)).expect("opened");
    connection
        .query_row(
            "SELECT marked, whole FROM room WHERE room = ?1",
            [room.as_str()],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .expect("the room")
}

fn a_message() -> TimelineEvent {
    TimelineEvent::from_plaintext(raw(json!({
        "type": "m.room.message",
        "content": { "msgtype": "m.text", "body": "Tea" },
    })))
}

type Wrote = Result<(), &'static str>;

const NOTHING: [OwnedRoomId; 0] = [];

/// The rooms held whole at the next start.
fn whole_next(temp: &Temp) -> Vec<OwnedRoomId> {
    let (mut connection, opened) = temp.open();
    assert_eq!(opened, Opened::Kept);
    let whole = table::whole_rooms(&mut connection).expect("read");
    whole.into_iter().collect()
}

#[tokio::test]
async fn a_room_is_marked_before_a_write_until_every_one_is_taken_in() {
    let temp = Temp::new();
    let [room, _] = rooms();
    let (index, mut heard) = attended(&temp, &room).await;
    let inner = &index.inner;
    assert_eq!(on_disk(&temp, &room), (false, true));
    let write = async {
        assert_eq!(on_disk(&temp, &room), (true, true), "before the write");
        Wrote::Ok(())
    };
    inner
        .follow(&room, vec![a_message()], write)
        .await
        .expect("written");
    let failing = async { Wrote::Err("full") };
    let failed = inner.follow(&room, vec![a_message()], failing).await;
    assert_eq!(failed, Err("full"));
    for brought in [1, 0] {
        let told = heard.try_recv();
        assert!(
            matches!(&told, Ok(Told::Wrote { room: of, events }) if *of == room && events.len() == brought),
            "a write that failed brought nothing"
        );
    }
    inner.applied([(room.clone(), 1)].into()).await;
    assert_eq!(on_disk(&temp, &room), (true, true), "one is still out");
    inner.applied([(room.clone(), 1)].into()).await;
    assert_eq!(on_disk(&temp, &room), (false, true));

    // Given up while it writes, it may have been written or not.
    let begun = tokio::sync::Notify::new();
    let write = async {
        begun.notify_one();
        std::future::pending::<Wrote>().await
    };
    tokio::select! {
        _ = inner.follow(&room, vec![a_message()], write) => panic!("it never ends"),
        () = begun.notified() => {}
    }
    inner
        .follow(&room, vec![a_message()], async { Wrote::Ok(()) })
        .await
        .expect("written");
    inner.applied([(room.clone(), 1)].into()).await;
    assert_eq!(on_disk(&temp, &room), (true, true));
    drop(index);
    assert_eq!(whole_next(&temp), NOTHING, "it is read again");
}

#[tokio::test]
async fn a_write_that_nobody_takes_in_has_its_room_read_again() {
    for ended in [false, true] {
        let temp = Temp::new();
        let [room, _] = rooms();
        let (index, heard) = attended(&temp, &room).await;
        if ended {
            // The task went without being told to.
            drop(heard);
            assert!(index.is_over());
        } else {
            index.inner.out.lock().await.attended = false;
        }
        let write = async {
            assert_eq!(on_disk(&temp, &room), (false, false), "before the write");
            Wrote::Ok(())
        };
        index
            .inner
            .follow(&room, vec![a_message()], write)
            .await
            .expect("written");
        drop(index);
        assert_eq!(whole_next(&temp), NOTHING);
    }
}

/// A database that takes no mark: a note beside it stands for the mark, and
/// the next write tries again.
#[tokio::test]
async fn a_mark_that_cannot_be_written_has_every_room_read_again() {
    let temp = Temp::new();
    let [room, other] = rooms();
    let (index, _heard) = attended(&temp, &room).await;
    let connection = table::connect(&temp.0.join(table::FILE)).expect("opened");
    connection
        .execute_batch(
            "CREATE TRIGGER full BEFORE UPDATE ON room BEGIN SELECT RAISE(ABORT, 'full'); END",
        )
        .expect("made");
    let write = || {
        index
            .inner
            .follow(&room, vec![a_message()], async { Wrote::Ok(()) })
    };
    write().await.expect("written all the same");
    assert_eq!(on_disk(&temp, &room), (false, true));
    let missed = table::missed(&connection, &other).expect("asked");
    connection.execute_batch("DROP TRIGGER full").expect("gone");
    assert!(table::read_whole(&connection, &other, missed).expect("noted"));
    write().await.expect("written");
    assert_eq!(on_disk(&temp, &room), (true, true));
    // Even with the mark gone again.
    index.inner.applied([(room.clone(), 2)].into()).await;
    drop((connection, index));
    assert_eq!(whole_next(&temp), NOTHING);
    // And only once.
    let (connection, _) = temp.open();
    let missed = table::missed(&connection, &room).expect("asked");
    assert!(table::read_whole(&connection, &room, missed).expect("noted"));
    drop(connection);
    assert_eq!(whole_next(&temp), [room]);
}

/// An index that cannot be opened for one run is kept, and reads every room
/// again when it can be.
#[tokio::test]
async fn an_index_out_of_reach_for_a_run_is_kept_and_catches_up() {
    let temp = Temp::new();
    let [room, _] = rooms();
    drop(attended(&temp, &room).await);
    let file = temp.0.join(table::FILE);
    let aside = temp.0.join("aside");
    std::fs::rename(&file, &aside).expect("moved");
    std::fs::create_dir(&file).expect("in its place");
    let index = MessageIndex::open(&temp.0).await;
    assert!(index.is_over());
    drop(index);
    std::fs::remove_dir(&file).expect("away");
    std::fs::rename(&aside, &file).expect("moved back");
    assert_eq!(whole_next(&temp), NOTHING);
}

/// Damage that shows only once the index is used has it made anew at the
/// next start.
#[tokio::test]
async fn a_damaged_index_is_made_anew_at_the_next_start() {
    let temp = Temp::new();
    let [room, _] = rooms();
    let (index, _heard) = attended(&temp, &room).await;
    let error = |code| {
        Err::<(), _>(rusqlite::Error::SqliteFailure(
            rusqlite::ffi::Error::new(code),
            None,
        ))
    };
    // A full disk is no damage.
    let done = index
        .inner
        .worked(error(rusqlite::ffi::SQLITE_FULL), "write");
    assert!(done.is_err());
    let (connection, opened) = temp.open();
    assert_eq!(opened, Opened::Kept);
    drop(connection);
    let done = index
        .inner
        .worked(error(rusqlite::ffi::SQLITE_CORRUPT), "write");
    assert!(done.is_err());
    // A room to be read again says less.
    index.inner.note_behind(false).await;
    drop(index);
    let (connection, opened) = temp.open();
    assert_eq!(opened, Opened::Anew);
    drop(connection);
    let (_connection, opened) = temp.open();
    assert_eq!(opened, Opened::Kept);
}
