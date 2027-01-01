// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The lines and gaps of rooms against a pretended homeserver, and what
//! becomes of a room whose text is not wanted.

use std::collections::HashMap;
use std::sync::atomic::AtomicBool;

use kyubi_core::history::{Floor, Record};
use kyubi_core::message_index::Held;
use kyubi_core::message_search::Stretch;
use matrix_sdk::deserialized_responses::{
    TimelineEvent, UnableToDecryptInfo, UnableToDecryptReason,
};
use matrix_sdk::ruma::room_version_rules::RedactionRules;
use matrix_sdk::ruma::serde::Raw;
use proptest::prelude::*;
use serde_json::json;

use super::super::content;
use super::super::table;
use super::*;

const MINUTE: u64 = 60_000;

fn room() -> OwnedRoomId {
    RoomId::parse("!old:example.org").expect("a room ID")
}

/// The event at `place` of the room, sent that many minutes after its
/// creation.
fn event(place: usize) -> TimelineEvent {
    let time = MINUTE * (1 + u64::try_from(place).expect("few"));
    let event = if place == 0 {
        json!({
            "type": "m.room.create", "event_id": "$0", "sender": "@a:example.org",
            "origin_server_ts": time, "state_key": "", "content": {"room_version": "12"},
        })
    } else {
        json!({
            "type": "m.room.message", "event_id": format!("${place}"),
            "sender": "@a:example.org", "origin_server_ts": time,
            "content": {"msgtype": "m.text", "body": format!("number {place}")},
        })
    };
    TimelineEvent::from_plaintext(Raw::from_json_string(event.to_string()).expect("JSON"))
}

fn part(places: impl Iterator<Item = usize>) -> Part {
    let events: Vec<TimelineEvent> = places.map(event).collect();
    content::part(&events, &RedactionRules::V11)
}

/// What a token names: the events below this place.
fn token(place: usize) -> String {
    format!("t{place}")
}

struct Temp(std::path::PathBuf);

impl Temp {
    fn new() -> Self {
        let name = format!("kyubi-lines-{}", uuid::Uuid::new_v4());
        let dir = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&dir).expect("a directory");
        Self(dir)
    }

    fn open(&self) -> Connection {
        table::open(&self.0).expect("the index opens").0
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _left = std::fs::remove_dir_all(&self.0);
    }
}

#[derive(Clone, Copy, Debug)]
enum Step {
    /// So many events are sent.
    Sent(usize),
    /// A sync brings at most so many of those not seen.
    Sync(usize),
    /// What was sent is not heard of, and that is known.
    Lost,
    /// A page of so many events is fetched for the newest gap.
    Page(usize),
    /// The homeserver ends a page early and names no token.
    Cut(usize),
    /// It forgets the token of the newest gap.
    Forgets,
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        (1..12_usize).prop_map(Step::Sent),
        (1..8_usize).prop_map(Step::Sync),
        Just(Step::Lost),
        (1..10_usize).prop_map(Step::Page),
        (1..4_usize).prop_map(Step::Cut),
        Just(Step::Forgets),
    ]
}

/// The room at its homeserver, and how far the syncs came.
struct Server {
    sent: usize,
    seen: usize,
}

impl Server {
    fn now(&self) -> u64 {
        MINUTE * (2 + u64::try_from(self.sent).expect("few"))
    }

    fn sync(&mut self, connection: &mut Connection, most: usize) {
        if self.sent == self.seen {
            return;
        }
        let from = self.seen.max(self.sent.saturating_sub(most));
        let came = Synced {
            came_ms: self.now(),
            part: part(from..self.sent),
            limited: from > self.seen,
            token: (from > 0).then(|| token(from)),
        };
        synced(connection, &room(), &came, self.now()).expect("taken in");
        self.seen = self.sent;
    }

    /// Asks for the page that the newest gap goes on with; whether there is
    /// a gap. `cut` ends it without a token.
    fn page(&self, connection: &mut Connection, most: usize, cut: bool) -> bool {
        let all = missing(connection).expect("read");
        let Some(of_room) = all.first().filter(|room| !room.gaps.is_empty()) else {
            return false;
        };
        let record = Record::restored(
            of_room.top,
            &of_room.gaps.iter().map(|gap| gap.at).collect::<Vec<_>>(),
        );
        let wanted = record.wanted(Floor::All).expect("a gap");
        let gap = of_room
            .gaps
            .iter()
            .find(|gap| gap.at.line == wanted.line)
            .expect("its row");
        // `/context` answers with the place after the event it is asked for.
        let asked = gap.token.clone().or_else(|| {
            let oldest = gap.oldest.as_ref()?.as_str();
            let place: usize = oldest.strip_prefix('$')?.parse().ok()?;
            Some(token(place + 1))
        });
        let to = asked.as_ref().map_or(self.sent, |token| {
            token
                .strip_prefix('t')
                .expect("ours")
                .parse()
                .expect("a place")
        });
        let from = to.saturating_sub(most);
        let page = Page {
            part: part((from..to).rev()),
            asked,
            next: (from > 0 && !cut).then(|| token(from)),
            at_ms: self.now(),
        };
        let (_, after) = paged(connection, &room(), wanted.line, &page).expect("taken in");
        assert_ne!(after, Paged::Dropped);
        true
    }
}

/// Since when nothing is missing in the room.
fn cover(connection: &Connection) -> Option<Cover> {
    let reaches = covers(connection, &[room()], &BTreeSet::new());
    Reaches::of(reaches.expect("read")).cover
}

/// The places of the messages the index holds.
fn held(connection: &Connection) -> BTreeSet<usize> {
    connection
        .prepare("SELECT event FROM event WHERE held = 2")
        .expect("asked")
        .query_map([], |row| row.get::<_, String>(0))
        .expect("asked")
        .map(|event| {
            let event = event.expect("a row");
            let place = event.strip_prefix('$').expect("an event ID");
            place.parse().expect("a place")
        })
        .collect()
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 48, ..ProptestConfig::default() })]

    /// Whatever a room went through, the index holds every message since the
    /// moment it names, and in the end all of them.
    #[test]
    fn nothing_is_missing_since_the_moment_named(
        before in 0..30_usize,
        steps in proptest::collection::vec(step(), 1..30),
    ) {
        let temp = Temp::new();
        let mut connection = temp.open();
        let mut server = Server { sent: 1 + before, seen: 1 + before };
        follow(&mut connection, &[room()], server.now()).expect("followed");
        for step in steps {
            match step {
                Step::Sent(count) => server.sent += count,
                Step::Sync(most) => server.sync(&mut connection, most),
                Step::Lost => {
                    server.seen = server.sent;
                    lost(&mut connection, None, server.now()).expect("noted");
                }
                Step::Page(most) => {
                    server.page(&mut connection, most, false);
                }
                Step::Cut(most) => {
                    server.page(&mut connection, most, true);
                }
                Step::Forgets => {
                    let all = missing(&connection).expect("read");
                    if let Some(gap) = all.first().and_then(|room| room.gaps.first()) {
                        super::token(&connection, &room(), gap.at.line, None).expect("noted");
                    }
                }
            }
            let held = held(&connection);
            let since = match cover(&connection).expect("followed") {
                Cover::Whole => 0,
                Cover::Since(moment) => moment,
            };
            for place in 1..server.seen {
                let time = MINUTE * (1 + u64::try_from(place).expect("few"));
                prop_assert!(
                    time <= since || held.contains(&place),
                    "{step:?}: {place} is missing, and nothing since {since}"
                );
            }
        }
        let mut pages = 0;
        while server.page(&mut connection, 5, false) {
            pages += 1;
            prop_assert!(pages < 400, "the fetching does not end");
        }
        prop_assert_eq!(cover(&connection), Some(Cover::Whole));
        let all: BTreeSet<usize> = (1..server.sent).collect();
        let held = held(&connection);
        prop_assert!(held.is_superset(&(1..server.seen).collect()), "not all of {all:?}");
    }
}

/// A room that is not wanted leaves nothing behind, takes nothing in, and is
/// followed from the start once it is wanted again.
#[test]
fn a_room_that_is_not_wanted_is_let_go_of() {
    let temp = Temp::new();
    let mut connection = temp.open();
    let mut server = Server { sent: 9, seen: 5 };
    follow(&mut connection, &[room()], 1).expect("followed");
    server.sync(&mut connection, 9);
    assert_eq!(held(&connection).len(), 4);
    assert!(switch(&mut connection, &room(), true).expect("switched"));
    assert!(!switch(&mut connection, &room(), true).expect("the same"));
    assert_eq!(
        switched_off(&connection).expect("read"),
        BTreeSet::from([room()])
    );
    for rows in ["event", "message", "gap", "locked"] {
        let left: i64 = connection
            .query_row(&format!("SELECT count(*) FROM {rows}"), [], |row| {
                row.get(0)
            })
            .expect("counted");
        assert_eq!(left, 0, "{rows}");
    }
    server.sent += 3;
    server.sync(&mut connection, 9);
    follow(&mut connection, &[room()], 1).expect("nothing to do");
    let events = part(1..4).entries;
    table::take_in(&mut connection, &room(), &events).expect("nothing to do");
    assert!(held(&connection).is_empty());
    // It is counted, and does not count against the rooms beside it.
    let none = BTreeSet::new();
    let reaches = Reaches::of(covers(&connection, &[room()], &none).expect("read"));
    assert_eq!((reaches.cover, reaches.off), (Some(Cover::Whole), 1));
    assert_eq!(reaches.rooms, 0);

    assert!(switch(&mut connection, &room(), false).expect("switched"));
    follow(&mut connection, &[room()], server.now()).expect("followed");
    while server.page(&mut connection, 5, false) {}
    assert_eq!(held(&connection).len(), 11);
}

/// What the user wants, and whether the last run ended in order, is there
/// after a restart.
#[test]
fn a_run_that_did_not_end_in_order_is_known() {
    let temp = Temp::new();
    let connection = temp.open();
    // A new one follows no room yet.
    assert!(begin_run(&connection).expect("asked"));
    drop(connection);
    let connection = temp.open();
    assert!(!begin_run(&connection).expect("asked"), "it did not end");
    let paused = Wanted {
        paused: true,
        cancelled_ms: 7,
        resting: Some("5-years".to_owned()),
    };
    want(&connection, &paused).expect("noted");
    end_run(&connection).expect("noted");
    drop(connection);
    let connection = temp.open();
    assert!(begin_run(&connection).expect("asked"));
    assert!(!begin_run(&connection).expect("asked"), "it holds once");
    assert_eq!(wanted(&connection).expect("read"), paused);

    // A run in which the index could not be opened, or in which it could not
    // take that note away, leaves a note beside it.
    end_run(&connection).expect("noted");
    drop(connection);
    table::note_behind(&temp.0, false).expect("noted");
    let connection = temp.open();
    assert!(!begin_run(&connection).expect("asked"));
}

/// What is asked for where only what arrives is wanted.
fn arriving(connection: &Connection) -> Option<u64> {
    let of_room = missing(connection).expect("read").pop()?;
    let gaps: Vec<GapAt> = of_room.gaps.iter().map(|gap| gap.at).collect();
    let record = Record::restored(of_room.top, &gaps);
    record
        .wanted(Floor::Since(of_room.since_ms))
        .map(|gap| gap.line)
}

/// Where only what arrives is wanted, what was there before the room was
/// followed is not, nor what was before that was chosen; what a sync leaves
/// out from then on is.
#[test]
fn only_what_arrives_is_what_comes_from_then_on() {
    let temp = Temp::new();
    let mut connection = temp.open();
    let mut server = Server { sent: 9, seen: 9 };
    follow(&mut connection, &[room()], server.now()).expect("followed");
    arrive(&connection, &room(), true, server.now()).expect("noted");
    server.sent = 10;
    server.sync(&mut connection, 2);
    assert_eq!(arriving(&connection), None, "it was all there before");
    server.sent = 20;
    server.sync(&mut connection, 2);
    assert!(arriving(&connection).is_some(), "eight messages");
    // One that names more, and then only what arrives, begins anew.
    let gap = arriving(&connection);
    arrive(&connection, &room(), true, server.now()).expect("the same");
    assert_eq!(arriving(&connection), gap);
    arrive(&connection, &room(), false, server.now()).expect("noted");
    assert_eq!(arriving(&connection), gap);
    arrive(&connection, &room(), true, server.now()).expect("noted");
    assert_eq!(arriving(&connection), None);
    server.sent = 30;
    server.sync(&mut connection, 2);
    assert!(arriving(&connection).is_some());

    // What was sent before the first sync, and did not come with it.
    let temp = Temp::new();
    let mut connection = temp.open();
    let mut server = Server { sent: 9, seen: 9 };
    follow(&mut connection, &[room()], server.now()).expect("followed");
    server.sent = 20;
    server.sync(&mut connection, 2);
    assert!(arriving(&connection).is_some());
}

/// The setting of a new room can be read before the room is followed. That
/// more was wanted then is noted all the same: what was left out until only
/// what arrives is chosen is not asked for.
#[test]
fn a_choice_read_before_the_room_is_followed_counts() {
    let temp = Temp::new();
    let mut connection = temp.open();
    let mut server = Server { sent: 9, seen: 9 };
    arrive(&connection, &room(), false, server.now()).expect("noted");
    follow(&mut connection, &[room()], server.now()).expect("followed");
    server.sent = 20;
    server.sync(&mut connection, 2);
    assert!(arriving(&connection).is_some());
    arrive(&connection, &room(), true, server.now()).expect("noted");
    assert_eq!(arriving(&connection), None);
}

/// An event without its key waits as it came, and is let go of once it was
/// read or deleted.
#[test]
fn an_event_waits_for_its_key() {
    let temp = Temp::new();
    let mut connection = temp.open();
    let sealed = |id: &str, session: &str| {
        let event = json!({
            "type": "m.room.encrypted", "event_id": id, "sender": "@a:example.org",
            "origin_server_ts": 1, "content": {"algorithm": "m.megolm.v1.aes-sha2"},
        });
        TimelineEvent::from_utd(
            Raw::from_json_string(event.to_string()).expect("JSON"),
            UnableToDecryptInfo {
                session_id: Some(session.to_owned()),
                reason: UnableToDecryptReason::MissingMegolmSession {
                    withheld_code: None,
                },
            },
        )
    };
    let events = [
        sealed("$1", "one"),
        sealed("$2", "one"),
        sealed("$3", "two"),
    ];
    let came = content::part(&events, &RedactionRules::V11);
    beside(&mut connection, &room(), &came).expect("taken in");
    beside(&mut connection, &room(), &came).expect("taken in twice");
    let waiting = |connection: &Connection, session: &str| {
        locked(connection, &room(), session).expect("read").len()
    };
    assert_eq!(
        (waiting(&connection, "one"), waiting(&connection, "two")),
        (2, 1)
    );
    // The newest first, some at a time until none is left.
    let (one, two) = ((room(), "one".to_owned()), (room(), "two".to_owned()));
    let all = sessions(&connection, i64::MAX, 9).expect("read");
    assert_eq!(all.some, [two.clone(), one.clone()]);
    let mut from = Some(i64::MAX);
    let mut each = Vec::new();
    while let Some(place) = from {
        let sessions = sessions(&connection, place, 1).expect("read");
        each.push(sessions.some);
        from = sessions.next;
    }
    assert_eq!(each, [vec![two], vec![one], vec![]]);

    let mut read = part(1..2).entries;
    read[0].event = "$1".try_into().expect("an event ID");
    table::take_in(&mut connection, &room(), &read).expect("taken in");
    assert_eq!(waiting(&connection, "one"), 1);
    assert!(switch(&mut connection, &room(), true).expect("switched"));
    assert_eq!(waiting(&connection, "two"), 0);
}

/// A room the homeserver gives no more of is counted, unless nothing of it is
/// missing, and one that is not followed yet leaves the whole unknown.
#[test]
fn rooms_that_cannot_be_completed_are_counted_apart() {
    let temp = Temp::new();
    let mut connection = temp.open();
    let other = RoomId::parse("!other:example.org").expect("an ID");
    follow(&mut connection, &[room()], 7).expect("followed");
    let given_up = BTreeSet::from([room()]);
    let reaches = |connection: &Connection, rooms: &[OwnedRoomId], given_up| {
        Reaches::of(covers(connection, rooms, given_up).expect("read"))
    };
    let none = BTreeSet::new();
    let all = reaches(&connection, &[room()], &none);
    assert_eq!((all.cover, all.given_up), (Some(Cover::Since(7)), 0));
    let all = reaches(&connection, &[room()], &given_up);
    assert_eq!((all.cover, all.given_up), (Some(Cover::Whole), 1));
    let all = reaches(&connection, &[room(), other.clone()], &given_up);
    assert_eq!((all.cover, all.given_up), (None, 1));
    follow(&mut connection, std::slice::from_ref(&other), 9).expect("followed");
    let all = reaches(&connection, &[room(), other], &given_up);
    assert_eq!((all.cover, all.given_up), (Some(Cover::Since(9)), 1));
}

/// An event that says who may read what was sent before they joined.
fn visibility(value: Option<&str>, unsigned: &serde_json::Value) -> TimelineEvent {
    let content = value.map_or_else(|| json!({}), |value| json!({ "history_visibility": value }));
    let event = json!({
        "type": "m.room.history_visibility", "event_id": "$who", "sender": "@a:example.org",
        "origin_server_ts": MINUTE, "state_key": "", "content": content, "unsigned": unsigned,
    });
    TimelineEvent::from_plaintext(Raw::from_json_string(event.to_string()).expect("JSON"))
}

/// A room counts as closed once something came that says that not everybody can
/// read all of it: an event that names such a value, one that replaced such a
/// one, or one that replaced what the homeserver doesn't say.
#[test]
fn a_room_closed_at_any_time_is_known_to_be() {
    let was = |value: &str| json!({ "prev_content": { "history_visibility": value } });
    let cases = [
        (Some("shared"), json!({}), false),
        (Some("world_readable"), json!({}), false),
        (Some("joined"), json!({}), true),
        (Some("invited"), json!({}), true),
        (Some("org.example.own"), json!({}), true),
        (None, json!({}), true),
        (Some("shared"), was("world_readable"), false),
        (Some("shared"), was("joined"), true),
        (Some("joined"), was("shared"), true),
        (Some("shared"), json!({ "prev_content": {} }), true),
        (Some("shared"), json!({ "replaces_state": "$before" }), true),
    ];
    for (value, unsigned, closed) in cases {
        let temp = Temp::new();
        let mut connection = temp.open();
        let mut server = Server { sent: 9, seen: 9 };
        follow(&mut connection, &[room()], 7).expect("followed");
        let events = [event(1), visibility(value, &unsigned), event(2)];
        let came = Synced {
            came_ms: 9,
            part: content::part(&events, &RedactionRules::V11),
            limited: false,
            token: None,
        };
        synced(&mut connection, &room(), &came, 9).expect("taken in");
        let is_closed = || missing(&connection).expect("read")[0].closed;
        assert_eq!(is_closed(), closed, "{value:?} {unsigned}");
        let lent = lent(&connection, &room()).expect("read");
        assert_eq!(lent.is_none(), closed, "{value:?} {unsigned}");
        // It stays so, whatever comes.
        server.sent = 12;
        server.sync(&mut connection, 9);
        assert_eq!(missing(&connection).expect("read")[0].closed, closed);
    }
}

/// Another account hears since when all of a room is here, and when a sync last
/// brought something of it, which a page is not; and nothing of a room that is
/// closed, not followed or switched off.
#[test]
fn what_another_account_hears_of_a_room() {
    let temp = Temp::new();
    let mut connection = temp.open();
    let hears = |connection: &Connection| lent(connection, &room()).expect("read");
    assert_eq!(hears(&connection), None);
    let mut server = Server { sent: 9, seen: 9 };
    follow(&mut connection, &[room()], server.now()).expect("followed");
    let began = server.now();
    let before = Lent {
        cover: Cover::Since(began),
        synced_ms: 0,
    };
    assert_eq!(hears(&connection), Some(before));
    server.sent = 12;
    let at = server.now();
    server.sync(&mut connection, 9);
    server.sent = 20;
    while server.page(&mut connection, 5, false) {}
    let after = Lent {
        cover: Cover::Whole,
        synced_ms: at,
    };
    assert_eq!(hears(&connection), Some(after));
    close(&connection, &room()).expect("noted");
    assert_eq!(hears(&connection), None);
    // One that is let go of and followed again is looked at anew.
    assert!(switch(&mut connection, &room(), true).expect("switched"));
    assert_eq!(hears(&connection), None);
    assert!(switch(&mut connection, &room(), false).expect("switched"));
    follow(&mut connection, &[room()], 5).expect("followed");
    let anew = Lent {
        cover: Cover::Since(5),
        synced_ms: 0,
    };
    assert_eq!(hears(&connection), Some(anew));
}

/// What the index of the searching account has only since it was looked
/// through is told from what it had, also where the last event was deleted
/// between. And no other account is shown a message that was changed by an
/// encrypted edit, or by one that came in no line.
#[test]
fn what_came_after_the_look_and_what_nobody_else_is_shown() {
    let temp = Temp::new();
    let mut connection = temp.open();
    follow(&mut connection, &[room()], 5).expect("followed");
    let mut server = Server { sent: 5, seen: 0 };
    server.sync(&mut connection, 9);
    while server.page(&mut connection, 9, false) {}
    let holding = |connection: &mut Connection, place: usize| {
        let event = (room(), format!("${place}"));
        table::holdings(connection, &[event])
            .expect("read")
            .remove(0)
    };
    let query = table::Query {
        rooms: vec![room()],
        asks: table::Asks::Own([(room(), 0)].into()),
        words: Vec::new(),
        narrows: false,
        stretch: Stretch {
            from: None,
            until: None,
        },
        senders: HashMap::new(),
        ignored: Vec::new(),
    };
    let look = |connection: &mut Connection, untaken: bool| {
        let raised = AtomicBool::new;
        let nobody = BTreeSet::new();
        let looked = table::look(
            connection,
            &query,
            &nobody,
            &raised(false),
            &raised(untaken),
        );
        looked.expect("read").expect("nobody stops it")
    };
    let before = look(&mut connection, false);
    assert!(
        !before.lacks && before.older.is_empty(),
        "all of it is here"
    );
    // While something may be missing, everything is asked for, and what is
    // here is known.
    let lacks = look(&mut connection, true);
    let known: BTreeSet<&str> = lacks.older[&room()].known.iter().map(|id| &**id).collect();
    assert!(lacks.lacks);
    assert_eq!(known, BTreeSet::from(["$1", "$2", "$3", "$4"]));

    connection
        .execute_batch(
            "DELETE FROM message WHERE id = (SELECT id FROM event WHERE event = '$4');
             DELETE FROM event WHERE event = '$4';",
        )
        .expect("deleted");
    server.sent = 6;
    server.sync(&mut connection, 9);
    assert!(holding(&mut connection, 1).id <= before.last);
    let since = holding(&mut connection, 5);
    assert!(since.id > before.last);
    assert_eq!((since.held, since.withheld), (Held::Read, false));
    let gone = holding(&mut connection, 4);
    assert_eq!(
        (gone.id, gone.held, gone.withheld),
        (0, Held::Nothing, true)
    );

    let edit = |place: usize, of: usize, sender: &str| {
        let event = json!({
            "type": "m.room.message", "event_id": format!("${place}"),
            "sender": sender, "origin_server_ts": MINUTE * 9,
            "content": {
                "msgtype": "m.text", "body": "* new",
                "m.new_content": {"msgtype": "m.text", "body": "new"},
                "m.relates_to": {"rel_type": "m.replace", "event_id": format!("${of}")},
            },
        });
        let event = Raw::from_json_string(event.to_string()).expect("JSON");
        content::part(
            &[TimelineEvent::from_plaintext(event)],
            &RedactionRules::V11,
        )
    };
    let sync = |connection: &mut Connection, part| {
        let came = Synced {
            came_ms: MINUTE * 9,
            part,
            limited: false,
            token: None,
        };
        synced(connection, &room(), &came, MINUTE * 9).expect("taken in");
    };
    let a = "@a:example.org";
    let mut sealed = edit(20, 1, a);
    for entry in &mut sealed.entries {
        entry.says.as_mut().expect("read").encrypted = true;
    }
    sync(&mut connection, sealed);
    sync(&mut connection, edit(21, 2, a));
    // Somebody else's changes nothing.
    let mut theirs = edit(22, 3, "@b:example.org");
    for entry in &mut theirs.entries {
        entry.says.as_mut().expect("read").encrypted = true;
    }
    sync(&mut connection, theirs);
    table::take_in(&mut connection, &room(), &edit(23, 5, a).entries).expect("taken in");
    let withheld = [1, 2, 3, 5].map(|place| holding(&mut connection, place).withheld);
    assert_eq!(withheld, [true, false, false, true]);
    let edits = holding(&mut connection, 2).edits;
    assert_eq!(edits, BTreeSet::from(["$21".to_owned()]));

    // Nor does the look for another account find what is withheld.
    let older = table::Older {
        stretch: query.stretch,
        known: ["$3".to_owned()].into(),
        cover: Cover::Since(u64::MAX),
        cut_ms: 0,
    };
    let query = table::Query {
        asks: table::Asks::Other([(room(), older)].into()),
        narrows: true,
        ..query
    };
    let raised = AtomicBool::new;
    let looked = table::look(
        &mut connection,
        &query,
        &BTreeSet::new(),
        &raised(false),
        &raised(false),
    );
    let looked = looked.expect("read").expect("nobody stops it");
    let rows: Vec<&str> = looked.rows.iter().map(|row| row.event.as_str()).collect();
    assert_eq!((rows, looked.found), (vec!["$2"], 1));
}
