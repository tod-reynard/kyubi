// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of what the search leaves to its shell: folding, the words the
//! filters find, and the way back from the folded text to the text shown.
//! What the store and the homeserver give is tested in `tests/search.rs`.

use proptest::collection::vec;
use proptest::prelude::*;
use proptest::sample::select;

use matrix_sdk::ruma::events::AnySyncMessageLikeEvent;
use serde_json::{Value, json};

use super::{EXCERPT, Found, FoundRow, Has, fold, marks_of, show};
use crate::account::avatars::Face;
use crate::account::message_index::content::{Content, MARKUP, Read, read};
use crate::account::rows::{Person, RoomKey, UserKey};

fn text_of(codes: &[u32]) -> String {
    codes.iter().filter_map(|c| char::from_u32(*c)).collect()
}

/// `text` as found by `query`.
fn found(text: &str, query: &str) -> Found {
    let content = Content {
        parts: vec![text.to_owned()],
        has: None,
    };
    let message = FoundRow {
        room: "!room:hs.test".try_into().expect("a room ID"),
        event: "$event:hs.test".try_into().expect("an event ID"),
        sender: "@hana:hs.test".try_into().expect("a user ID"),
        time: 0,
        has: None,
        text: content.text(),
    };
    let sender = Person {
        user: UserKey(1),
        name: "Hana".to_owned(),
        id: None,
        face: Face::default(),
    };
    show(&message, RoomKey(1), sender, 1, &fold(query))
}

/// Shows `text` as found by `query`: the part shown, what is marked in it,
/// and whether it goes on.
fn shown(text: &str, query: &str) -> (String, Vec<String>, (bool, bool)) {
    let found = found(text, query);
    let marked = found
        .marks
        .iter()
        .map(|range| {
            let marked = found.text.get(range.clone());
            marked.expect("whole characters").to_owned()
        })
        .collect();
    (found.text, marked, found.cut)
}

#[test]
fn folding_makes_letters_that_differ_in_case_alike() {
    for (a, b) in [
        ("TEA", "tea"),
        ("Straße", "STRASSE"),
        ("ΣΟΦΟΣ", "σοφος"),
        ("σοφος", "σοφοσ"),
        ("Ёлка", "ёлка"),
        ("a\u{a0}b\u{3000}c\td", "A B C D"),
    ] {
        assert_eq!(text_of(&fold(a)), text_of(&fold(b)), "{a} and {b}");
    }
}

#[test]
fn a_sender_is_found_by_a_word_the_whole_name_and_the_id() {
    let marks: Vec<String> = marks_of("from", Some("Hana  Mori"), Some("@hana:hs.test"))
        .iter()
        .map(|mark| text_of(mark))
        .collect();
    assert_eq!(
        marks,
        [
            "from:hana",
            "from:mori",
            "from:hanamori",
            "from:@hana:hs.test",
            "from:hana:hs.test"
        ]
    );
    assert_eq!(marks_of("from", None, Some("@hana:hs.test")).len(), 2);
    let room: Vec<String> = marks_of("in", Some("Tea"), Some("#tea:hs.test"))
        .iter()
        .map(|mark| text_of(mark))
        .collect();
    assert_eq!(
        room,
        ["in:tea", "in:tea", "in:#tea:hs.test", "in:tea:hs.test"]
    );
}

#[test]
fn the_parts_of_a_message_stand_on_one_line() {
    let content = Content {
        parts: vec![
            "tea.jpg".to_owned(),
            "  ".to_owned(),
            "for\n\u{3000}later ".to_owned(),
        ],
        has: Some(Has::Image),
    };
    assert_eq!(content.text(), "tea.jpg for  later");
}

/// The text the search has of a message event with this content.
fn text_read(content: &Value) -> String {
    let event = json!({
        "type": "m.room.message",
        "event_id": "$event:hs.test",
        "sender": "@hana:hs.test",
        "origin_server_ts": 1,
        "content": content,
    });
    let event: AnySyncMessageLikeEvent = serde_json::from_value(event).expect("an event");
    match read(&event) {
        Some(Read::Message(content)) => content.text(),
        Some(Read::Edit { content, .. }) => content.expect("a readable edit").text(),
        None => panic!("the event is a message"),
    }
}

/// What a spoiler hides is neither shown nor found, in a message, a
/// caption and an edit, though the plain body has it in the clear (B442).
/// What stands outside it is.
#[test]
fn a_result_never_gives_a_spoiler() {
    let html = "The end: <span data-mx-spoiler>it <b>rains</b></span>, sadly";
    let said = |kind: &str| {
        json!({
            "msgtype": kind,
            "body": "The end: it rains, sadly",
            "format": "org.matrix.custom.html",
            "formatted_body": html,
        })
    };
    let masked = "The end: [Spoiler], sadly";
    for kind in ["m.text", "m.notice", "m.emote"] {
        assert_eq!(text_read(&said(kind)), masked, "{kind}");
    }
    let mut picture = said("m.image");
    picture["filename"] = json!("end.jpg");
    picture["url"] = json!("mxc://hs.test/end");
    assert_eq!(text_read(&picture), format!("end.jpg {masked}"));
    let edit = json!({
        "msgtype": "m.text",
        "body": "* The end: it rains, sadly",
        "m.new_content": said("m.text"),
        "m.relates_to": { "rel_type": "m.replace", "event_id": "$first:hs.test" },
    });
    assert_eq!(text_read(&edit), masked);

    // Without a spoiler the plain body is what is searched.
    let mut open = said("m.text");
    open["formatted_body"] = json!("The end: it <b>rains</b>, sadly");
    assert_eq!(text_read(&open), "The end: it rains, sadly");
    // Nothing is parsed that could take long, and nothing of it is shown.
    let mut deep = said("m.text");
    deep["formatted_body"] = json!(format!("{}{html}", "<i>".repeat(MARKUP)));
    assert_eq!(text_read(&deep), "Message with a spoiler");
}

/// A mark stands on whole characters of the text shown, also where one
/// character folds to several.
#[test]
fn marks_stand_on_the_text_shown() {
    assert_eq!(
        shown("Green tea, TEA bags", "tea"),
        (
            "Green tea, TEA bags".to_owned(),
            vec!["tea".to_owned(), "TEA".to_owned()],
            (false, false)
        )
    );
    assert_eq!(shown("Die Straße", "ss").1, ["ß"]);
    assert_eq!(shown("Die Straße", "stras").1, ["Straß"]);
    assert_eq!(shown("お茶とteaと🍵", "tea 茶").1, ["茶", "tea"]);
    assert_eq!(shown("tea", "from:hana").1, Vec::<String>::new());
}

/// Of a long message the part around the first word found is shown.
#[test]
fn a_long_message_shows_the_part_found() {
    let long = format!("{}needle{}", "ä ".repeat(400), " ö".repeat(400));
    let (text, marked, cut) = shown(&long, "needle");
    assert_eq!(marked, ["needle"]);
    assert_eq!(cut, (true, true));
    assert!(text.chars().count() <= EXCERPT, "{}", text.chars().count());
}

/// The core knows two separators; whatever else Unicode calls white space
/// reaches it as a space, in the query and in the text.
#[test]
fn every_white_space_reaches_the_core_as_a_space() {
    let spaces: Vec<char> = (0..=0x0010_FFFF)
        .filter_map(char::from_u32)
        .filter(|c| c.is_whitespace())
        .collect();
    assert!(spaces.len() >= 25, "{}", spaces.len());
    for space in spaces {
        let code = u32::from(space);
        assert_eq!(fold(&space.to_string()), [0x20], "U+{code:04X}");
        let content = Content {
            parts: vec![format!("a{space}b")],
            has: None,
        };
        assert_eq!(text_of(&fold(&content.text())), "a b", "U+{code:04X}");
    }
}

/// Folding takes a short way for the letters of ASCII, which comes to the
/// same; and the null character, at which the index would stop reading a
/// text, reaches nothing.
#[test]
fn every_character_folds_as_the_rules_say() {
    for c in (0..=0x0010_FFFF).filter_map(char::from_u32) {
        let plain = if c.is_whitespace() || c == '\0' {
            ' '
        } else {
            c
        };
        let rule = plain.to_uppercase().flat_map(char::to_lowercase);
        let rule: Vec<u32> = rule.map(u32::from).collect();
        assert_eq!(fold(&c.to_string()), rule, "U+{:04X}", u32::from(c));
    }
}

/// Letters of which some fold to two or three.
fn letters(len: std::ops::Range<usize>) -> impl Strategy<Value = String> {
    vec(
        select(vec!['s', 'S', 'ß', 'a', 'A', 'ﬀ', 'f', '茶', 'İ']),
        len,
    )
    .prop_map(String::from_iter)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2048))]

    /// A word is found in a message exactly when one of its parts holds it.
    #[test]
    fn no_word_matches_across_two_parts(parts in vec(letters(0..4), 0..4), word in letters(1..4)) {
        let folded = |text: &str| text_of(&fold(text));
        let expected = parts.iter().any(|part| folded(part).contains(&folded(&word)));
        let content = Content { parts, has: None };
        prop_assert_eq!(folded(&content.text()).contains(&folded(&word)), expected);
    }

    /// The characters marked are those whose folded letters an occurrence of
    /// a folded word covers, at least in part.
    #[test]
    fn marks_are_the_places_of_the_folded_words(
        words in vec(letters(1..4), 1..3),
        lines in vec(letters(1..8), 1..3),
    ) {
        let text = lines.join(" ");
        // Every folded letter, with the character it comes from.
        let folded: Vec<(u32, usize)> = text
            .chars()
            .enumerate()
            .flat_map(|(place, c)| fold(&c.to_string()).into_iter().map(move |c| (c, place)))
            .collect();
        let mut expected = vec![false; text.chars().count()];
        for word in words.iter().map(|word| fold(word)) {
            for window in folded.windows(word.len()) {
                if window.iter().map(|(c, _)| c).eq(&word) {
                    for (_, place) in window {
                        expected[*place] = true;
                    }
                }
            }
        }
        let found = found(&text, &words.join(" "));
        prop_assert_eq!(&found.text, &text);
        let marked: Vec<bool> = text
            .char_indices()
            .map(|(at, _)| found.marks.iter().any(|mark| mark.contains(&at)))
            .collect();
        prop_assert_eq!(marked, expected);
    }
}
