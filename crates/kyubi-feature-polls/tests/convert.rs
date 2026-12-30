// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The conversion of a poll row into the core's inputs and back into a
//! view (verification.md §26, "Not proved"): both start shapes parse, an
//! answer's key is its first listed position, an unknown selection gets a
//! key no answer has, users keep the actor's keys, and the view shows what
//! the core answered for the cases MSC3381 names.

use std::sync::Arc;

use kyubi_core::poll::PollKind;
use kyubi_feature_polls::convert::{
    PollView, Start, UNKNOWN_ANSWER, answer_key, core_inputs, parse_start,
};
use kyubi_feature_polls::render::{answer_line, share, status_line};
use kyubi_matrix::account::polls::{EndFacts, PollRelations, ResponseFacts};
use kyubi_matrix::account::rows::{RowContent, RowKey, SendState, TimelineRow, UserKey};
use serde_json::json;

const CREATOR: u64 = 1;
const ME: u64 = 2;
const BOB: u64 = 3;
const MOD: u64 = 4;

fn unstable_start(kind: &str, max: u64) -> String {
    json!({
        "type": "org.matrix.msc3381.poll.start",
        "content": {
            "org.matrix.msc3381.poll.start": {
                "question": { "org.matrix.msc1767.text": "Lunch?" },
                "kind": kind,
                "max_selections": max,
                "answers": [
                    { "id": "a", "org.matrix.msc1767.text": "Pizza" },
                    { "id": "b", "org.matrix.msc1767.text": "Soup" },
                    { "id": "c", "org.matrix.msc1767.text": "Salad" },
                ],
            },
            "org.matrix.msc1767.text": "Lunch?",
        },
    })
    .to_string()
}

fn stable_start() -> String {
    json!({
        "type": "m.poll.start",
        "content": {
            "m.text": [{ "body": "Lunch?" }],
            "m.poll": {
                "question": { "m.text": [{ "body": "Lunch?" }] },
                "kind": "m.undisclosed",
                "max_selections": 2,
                "answers": [
                    { "m.id": "a", "m.text": [{ "body": "Pizza" }] },
                    { "m.id": "b", "m.text": [{ "body": "<b>Soup</b>", "mimetype": "text/html" }, { "body": "Soup" }] },
                ],
            },
        },
    })
    .to_string()
}

fn start() -> Start {
    parse_start(&unstable_start("org.matrix.msc3381.poll.disclosed", 1)).expect("parses")
}

fn response(sender: u64, ts: u64, answers: &[&str]) -> ResponseFacts {
    ResponseFacts {
        sender: UserKey(sender),
        ts,
        answers: answers.iter().map(|a| (*a).to_owned()).collect(),
    }
}

fn end(sender: u64, ts: u64, can_redact: bool) -> EndFacts {
    EndFacts {
        sender: UserKey(sender),
        ts,
        can_redact,
    }
}

fn relations(responses: Vec<ResponseFacts>, ends: Vec<EndFacts>) -> PollRelations {
    PollRelations {
        responses,
        ends,
        own: Some(UserKey(ME)),
        own_can_redact: false,
        complete: true,
    }
}

fn counts(view: &PollView) -> Vec<Option<usize>> {
    view.answers.iter().map(|a| a.votes).collect()
}

#[test]
fn the_unstable_shape_parses() {
    let s = start();
    assert_eq!(s.question, "Lunch?");
    assert_eq!(
        s.answers,
        [("a", "Pizza"), ("b", "Soup"), ("c", "Salad")].map(|(i, t)| (i.to_owned(), t.to_owned()))
    );
    assert!(matches!(s.kind, PollKind::Disclosed));
    assert_eq!(s.max_selections, 1);
}

#[test]
fn the_stable_shape_parses_with_plain_text() {
    let s = parse_start(&stable_start()).expect("parses");
    assert_eq!(s.question, "Lunch?");
    assert_eq!(s.answers[1], ("b".to_owned(), "Soup".to_owned()));
    assert!(matches!(s.kind, PollKind::Undisclosed));
    assert_eq!(s.max_selections, 2);
}

#[test]
fn an_edit_parses_from_its_new_content() {
    let edit = json!({
        "type": "org.matrix.msc3381.poll.start",
        "content": {
            "m.new_content": serde_json::from_str::<serde_json::Value>(&unstable_start(
                "org.matrix.msc3381.poll.undisclosed", 1,
            )).expect("json")["content"].clone(),
            "m.relates_to": { "rel_type": "m.replace", "event_id": "$poll:hs.test" },
        },
    })
    .to_string();
    let s = parse_start(&edit).expect("parses");
    assert!(matches!(s.kind, PollKind::Undisclosed));
}

#[test]
fn the_view_says_whether_a_vote_may_name_several_answers() {
    for (max, several) in [(1, false), (2, true), (9, true)] {
        let json = unstable_start("org.matrix.msc3381.poll.disclosed", max);
        let view = PollView::of_row(&row(None), &json).expect("a view");
        assert_eq!(view.several, several, "{max}");
    }
}

#[test]
fn an_unknown_kind_is_unknown_and_garbage_is_none() {
    let s = parse_start(&unstable_start("org.example.kind", 1)).expect("parses");
    assert!(matches!(s.kind, PollKind::Unknown));
    assert!(parse_start("not json").is_none());
    assert!(parse_start(&json!({ "content": { "body": "hi" } }).to_string()).is_none());
}

/// ruma keeps the first 20 answers (PL-10's input).
#[test]
fn only_twenty_answers_are_kept() {
    let answers: Vec<_> = (0..25)
        .map(|i| json!({ "id": format!("{i}"), "org.matrix.msc1767.text": format!("{i}") }))
        .collect();
    let json = json!({
        "content": { "org.matrix.msc3381.poll.start": {
            "question": { "org.matrix.msc1767.text": "Many?" },
            "kind": "org.matrix.msc3381.poll.disclosed",
            "max_selections": 1,
            "answers": answers,
        } },
    })
    .to_string();
    assert_eq!(parse_start(&json).expect("parses").answers.len(), 20);
}

#[test]
fn answers_are_keyed_by_their_first_position() {
    let mut s = start();
    s.answers.push(("a".to_owned(), "Pizza again".to_owned()));
    assert_eq!(answer_key(&s, "a"), 0);
    assert_eq!(answer_key(&s, "c"), 2);
    assert_eq!(answer_key(&s, "zzz"), UNKNOWN_ANSWER);
    let (poll, _, _) = core_inputs(&s, CREATOR, &PollRelations::default());
    assert_eq!(poll.answers, [0, 1, 2, 0], "one ID, one key");
}

#[test]
fn the_core_inputs_keep_users_times_and_order() {
    let r = relations(
        vec![response(BOB, 10, &["b", "nope"]), response(ME, 11, &["a"])],
        vec![end(MOD, 20, true)],
    );
    let (poll, ends, responses) = core_inputs(&start(), CREATOR, &r);
    assert_eq!(poll.creator, CREATOR);
    assert_eq!(poll.max_selections, 1);
    assert_eq!(ends.len(), 1);
    assert_eq!(
        (ends[0].sender, ends[0].ts, ends[0].can_redact),
        (MOD, 20, true)
    );
    assert_eq!(responses[0].sender, BOB);
    assert_eq!(responses[0].selections, [1, UNKNOWN_ANSWER]);
    assert_eq!((responses[1].sender, responses[1].ts), (ME, 11));
}

/// A changed vote: the latest response decides.
#[test]
fn a_changed_vote_counts_once() {
    let r = relations(
        vec![response(BOB, 10, &["a"]), response(BOB, 12, &["b"])],
        vec![],
    );
    let v = PollView::new(&start(), CREATOR, &r);
    assert_eq!(counts(&v), [Some(0), Some(1), Some(0)]);
    assert_eq!(v.voters, Some(1));
    assert!(!v.closed);
}

/// An empty selection withdraws the vote.
#[test]
fn an_empty_selection_withdraws() {
    let r = relations(
        vec![response(ME, 10, &["a"]), response(ME, 12, &[])],
        vec![],
    );
    let v = PollView::new(&start(), CREATOR, &r);
    assert_eq!(counts(&v), [Some(0); 3]);
    assert!(!v.voted);
}

/// A spoiled latest vote counts for nothing, even after a valid one.
#[test]
fn a_spoiled_vote_counts_for_nothing() {
    let r = relations(
        vec![response(BOB, 10, &["a"]), response(BOB, 12, &["a", "zzz"])],
        vec![],
    );
    let v = PollView::new(&start(), CREATOR, &r);
    assert_eq!(counts(&v), [Some(0); 3]);
    assert_eq!(v.voters, Some(0));
}

/// A vote after the end does not count; an end by someone who may not end
/// the poll is ignored, and of two valid ends the earlier closes it.
#[test]
fn ends_and_late_votes() {
    let r = relations(
        vec![
            response(BOB, 10, &["a"]),
            response(ME, 25, &["b"]),
            response(BOB, 40, &["c"]),
        ],
        vec![
            end(BOB, 5, false),
            end(MOD, 30, true),
            end(CREATOR, 35, false),
        ],
    );
    let v = PollView::new(&start(), CREATOR, &r);
    assert!(v.closed);
    assert_eq!(counts(&v), [Some(1), Some(1), Some(0)]);
    assert!(v.voted);
    assert!(!v.may_end, "a closed poll offers no end");
    assert!(status_line(&v).starts_with("Poll ended"));
}

/// An undisclosed poll shows no count until it closes (PL-11).
#[test]
fn undisclosed_results_wait_for_the_end() {
    let s = parse_start(&unstable_start("org.matrix.msc3381.poll.undisclosed", 1)).expect("parses");
    let open = PollView::new(
        &s,
        CREATOR,
        &relations(vec![response(ME, 1, &["a"])], vec![]),
    );
    assert!(!open.visible);
    assert_eq!(counts(&open), [None; 3]);
    assert_eq!(open.voters, None);
    assert!(
        open.answers[0].mine,
        "the account still sees its own choice"
    );
    assert_eq!(status_line(&open), "Results show when the poll ends");
    let closed = PollView::new(
        &s,
        CREATOR,
        &relations(vec![response(ME, 1, &["a"])], vec![end(CREATOR, 2, false)]),
    );
    assert!(closed.visible);
    assert_eq!(counts(&closed), [Some(1), Some(0), Some(0)]);
}

/// `max_selections` keeps the first selections only.
#[test]
fn max_selections_caps_a_ballot() {
    let s = parse_start(&unstable_start("org.matrix.msc3381.poll.disclosed", 2)).expect("parses");
    let v = PollView::new(
        &s,
        CREATOR,
        &relations(vec![response(BOB, 1, &["a", "b", "c"])], vec![]),
    );
    assert_eq!(counts(&v), [Some(1), Some(1), Some(0)]);
}

/// PL-1: the creator and a user who may redact may end an open poll.
#[test]
fn who_may_end() {
    let mut r = relations(vec![], vec![]);
    assert!(!PollView::new(&start(), CREATOR, &r).may_end);
    assert!(PollView::new(&start(), ME, &r).may_end, "the creator");
    r.own_can_redact = true;
    assert!(PollView::new(&start(), CREATOR, &r).may_end, "a moderator");
    r.own = None;
    assert!(
        !PollView::new(&start(), CREATOR, &r).may_end,
        "no own user known"
    );
}

fn row(poll: Option<PollRelations>) -> TimelineRow {
    TimelineRow {
        time: None,
        key: RowKey(9),
        sender: Some(UserKey(CREATOR)),
        sender_name: "Carol".to_owned(),
        sender_id: Some("@carol:example.org".to_owned()),
        own: false,
        send_state: SendState::Remote,
        content: RowContent::Typed {
            kind: kyubi_matrix::account::rows::ContentKind::Poll,
        },
        pool: None,
        source: None,
        pooled_html: None,
        fallback: None,
        poll: poll.map(Arc::new),
        thread: None,
        pinned: false,
        face: kyubi_matrix::account::avatars::Face::default(),
        mention: false,
        everyone: false,
        edited: false,
        reply: None,
        reactions: Vec::new(),
        readers: Vec::new(),
    }
}

/// A row without relations yet draws the poll with no votes; its label
/// says what it asks and whether it is open, and the status line says
/// responses may be missing until the back-fill completes.
#[test]
fn a_row_converts_with_and_without_relations() {
    let json = unstable_start("org.matrix.msc3381.poll.disclosed", 1);
    let bare = PollView::of_row(&row(None), &json).expect("a view");
    assert_eq!(counts(&bare), [Some(0); 3]);
    assert!(!bare.may_end);
    assert!(status_line(&bare).contains("some responses may be missing"));
    assert_eq!(bare.label(), "poll, open: Lunch?, 0 voted");
    let full = PollView::of_row(
        &row(Some(relations(vec![response(ME, 1, &["c"])], vec![]))),
        &json,
    )
    .expect("a view");
    assert_eq!(full.label(), "poll, open: Lunch?, 1 voted, you voted");
    assert_eq!(answer_line("Salad", Some(1), true), "Salad · 1 · your vote");
    assert!(PollView::of_row(&row(None), "{}").is_none());
}

/// An answer's bar is its whole percent of the voters, never more than the
/// whole, and there is none while votes are hidden or nobody voted.
#[test]
fn an_answers_share_of_the_voters() {
    assert_eq!(share(Some(1), Some(3)), Some(33));
    assert_eq!(share(Some(3), Some(3)), Some(100));
    assert_eq!(share(Some(0), Some(3)), Some(0));
    assert_eq!(share(Some(4), Some(3)), Some(100));
    assert_eq!(share(Some(0), Some(0)), None);
    assert_eq!(share(None, Some(3)), None);
    assert_eq!(share(Some(1), None), None);
}
