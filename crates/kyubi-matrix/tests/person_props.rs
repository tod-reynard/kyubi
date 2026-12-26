// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The second check of `kyubi_core::person`, which decides what the person
//! panel asks, which rooms are mutual and where a long text is cut (component
//! 111 of verification.md; D77), kept here because the verified core holds
//! no tests
//! ([verification.md, Property tests in the shell](../../../docs/verification.md#property-tests-in-the-shell)).
//! Whether a device can read what the account sends is held against the
//! library itself in `person_props_library.rs`.
//!
//! Written by an agent that wrote neither the spec nor the proof and did not
//! read the specification functions, from D440 and D441, which the tests
//! quote, and MSC2666. Tested here, verified in `kyubi-core`.

use std::iter::successors;

use kyubi_core::person::{
    Cause, Field, PersonAsk, PersonFacts, RoomSeen, field_cut, mutual_rooms, person_asks, text_cut,
};
use proptest::collection::vec;
use proptest::prelude::*;

const BOTH: [bool; 2] = [false, true];

// What the panel asks (D441).

/// The cause after `cause`. A match with no wildcard, so that a cause added
/// to the core fails to build here until the list takes it.
fn next_cause(cause: Cause) -> Option<Cause> {
    match cause {
        Cause::Opened => Some(Cause::Refreshed),
        Cause::Refreshed => Some(Cause::Restored),
        Cause::Restored => Some(Cause::KeysAsked),
        Cause::KeysAsked => None,
    }
}

/// The panel's answer for every cause and every combination of the facts.
fn every_ask() -> Vec<(Cause, PersonFacts, PersonAsk)> {
    let mut asks = Vec::new();
    for cause in successors(Some(Cause::Opened), |cause| next_cause(*cause)) {
        for own in BOTH {
            for mutual_offered in BOTH {
                for devices_followed in BOTH {
                    let facts = PersonFacts {
                        own,
                        mutual_offered,
                        devices_followed,
                    };
                    asks.push((cause, facts, person_asks(cause, facts)));
                }
            }
        }
    }
    assert_eq!(asks.len(), 4 * 8);
    asks
}

/// Whether the user opened the panel or used its refresh: "Only the user's
/// own action asks: opening the panel, or its refresh" (D441).
fn opened_or_refreshed(cause: Cause) -> bool {
    match cause {
        Cause::Opened | Cause::Refreshed => true,
        Cause::Restored | Cause::KeysAsked => false,
    }
}

/// "A panel that comes back with a saved window asks nothing" (D441).
#[test]
fn a_restored_panel_asks_nothing() {
    for (cause, facts, ask) in every_ask() {
        if cause == Cause::Restored {
            assert!(!ask.profile && !ask.mutual && !ask.devices, "{facts:?}");
        }
    }
}

/// "Only the user's own action asks: opening the panel, or its refresh", of
/// the profile, whoever the person is and whatever the server offers. The
/// button for the devices is neither.
#[test]
fn the_profile_is_asked_on_opening_and_refresh_only() {
    for (cause, facts, ask) in every_ask() {
        assert_eq!(
            ask.profile,
            opened_or_refreshed(cause),
            "{cause:?} {facts:?}"
        );
    }
}

/// "When the user opens the panel and the homeserver offers it [...] the
/// account also asks its homeserver [...]; a refresh asks again" (D441). Of
/// the account's own user D441 says nothing. There MSC2666 decides: "If the
/// client supplies their own user ID [...], the server MUST return HTTP code
/// 400", so the request would tell nothing.
#[test]
fn the_mutual_rooms_are_asked_where_the_server_offers_and_can_answer() {
    for (cause, facts, ask) in every_ask() {
        let answerable = facts.mutual_offered && !facts.own;
        assert_eq!(
            ask.mutual,
            opened_or_refreshed(cause) && answerable,
            "{cause:?} {facts:?}"
        );
    }
}

/// "A key query goes out only on the button that says so, and only for a
/// person whose device list the account does not already keep up to date"
/// (D441).
#[test]
fn the_devices_are_asked_by_their_button_where_nobody_follows_them() {
    for (cause, facts, ask) in every_ask() {
        let button = match cause {
            Cause::KeysAsked => true,
            Cause::Opened | Cause::Refreshed | Cause::Restored => false,
        };
        assert_eq!(
            ask.devices,
            button && !facts.devices_followed,
            "{cause:?} {facts:?}"
        );
    }
}

// Which rooms are mutual (D441, with D442's shared spaces).

/// "A room the answer names counts only if the account is in it itself", and
/// the person is in it by the account's own store or by that answer. A space
/// counts as any room does (D442).
fn is_mutual(room: RoomSeen) -> bool {
    room.joined && (room.here || room.said)
}

/// Any room.
fn a_room() -> impl Strategy<Value = RoomSeen> {
    any::<[bool; 3]>().prop_map(|[joined, here, said]| RoomSeen { joined, here, said })
}

/// Each of the eight rooms there can be, alone in its list.
#[test]
fn every_single_room_is_mutual_as_the_design_says() {
    assert_eq!(mutual_rooms(&[]), Vec::<usize>::new());
    for bits in 0_u8..8 {
        let room = RoomSeen {
            joined: bits & 1 != 0,
            here: bits & 2 != 0,
            said: bits & 4 != 0,
        };
        let expected = if is_mutual(room) { vec![0] } else { Vec::new() };
        assert_eq!(mutual_rooms(&[room]), expected, "{room:?}");
    }
}

// Where a text is cut (D440).

/// The beginning of `text` that a limit of lines and one of characters leave,
/// counted in characters. The standard library's `split` finds the lines, and
/// the break after the last line kept goes with the lines left out.
fn beginning(text: &[char], most_chars: usize, most_lines: usize) -> usize {
    let text: String = text.iter().collect();
    let lines: Vec<&str> = text.split('\n').take(most_lines).collect();
    lines.join("\n").chars().count().min(most_chars)
}

/// One character: many line breaks, and what could be mistaken for one or
/// for more than one character.
fn a_char() -> impl Strategy<Value = char> {
    prop_oneof![
        3 => Just('\n'),
        4 => proptest::char::range('a', 'e'),
        2 => prop::sample::select(vec!['字', '🦊', '\u{301}', '\u{200d}', '\u{fe0f}']),
        1 => prop::sample::select(vec!['\r', '\u{b}', '\u{85}', '\u{2028}', '\0']),
        1 => any::<char>(),
    ]
}

/// A limit: small ones from 0, and now and then none to speak of.
fn a_limit(most: usize) -> impl Strategy<Value = usize> {
    prop_oneof![9 => 0..=most, 1 => Just(usize::MAX)]
}

/// The field after `field`. A match with no wildcard, as [`next_cause`].
fn next_field(field: Field) -> Option<Field> {
    match field {
        Field::Bio => Some(Field::Other),
        Field::Other => None,
    }
}

/// "A bio at 4,000 characters and 60 lines, any other field at 256
/// characters and one line" (D440): the characters, then the lines.
fn limits(field: Field) -> (usize, usize) {
    match field {
        Field::Bio => (4_000, 60),
        Field::Other => (256, 1),
    }
}

/// A text of lines of these lengths.
fn lines_of(lengths: &[usize]) -> Vec<char> {
    let lines: Vec<String> = lengths.iter().map(|length| "字".repeat(*length)).collect();
    lines.join("\n").chars().collect()
}

/// Lengths of the lines of a text about the limits of either field.
fn about_the_limits() -> impl Strategy<Value = Vec<usize>> {
    prop_oneof![
        vec(0..=3_usize, 55..=65),
        vec(60..=72_usize, 55..=65),
        vec(0..=1_400_usize, 1..=5),
        vec(250..=260_usize, 1..=3),
        vec(3_995..=4_005_usize, 1..=2),
    ]
}

/// Each limit of D440 met exactly, missed by one and passed by one, for both
/// fields: by characters, by lines, and with a line break on the limit.
#[test]
fn each_field_is_cut_at_the_numbers_of_the_design() {
    for field in successors(Some(Field::Bio), |field| next_field(*field)) {
        let (chars, lines) = limits(field);
        assert_eq!(field_cut(&[], field), 0);
        for length in [chars - 1, chars, chars + 1, 3 * chars] {
            let text = lines_of(&[length]);
            assert_eq!(field_cut(&text, field), length.min(chars), "{field:?}");
        }
        for count in [lines, lines + 1, lines + 2] {
            let text = lines_of(&vec![2; count]);
            // Two characters a line, and a break between two lines.
            assert_eq!(field_cut(&text, field), 3 * lines - 1, "{field:?}");
        }
        for length in [chars - 2, chars - 1, chars, chars + 1] {
            let text = lines_of(&[length, 5]);
            let expected = beginning(&text, chars, lines);
            assert_eq!(field_cut(&text, field), expected, "{field:?} {length}");
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(4096))]

    /// The rooms of any list, by place, against the standard library's
    /// `filter`: each once, in the list's order.
    #[test]
    fn the_mutual_rooms_are_those_a_filter_finds(rooms in vec(a_room(), 0..40)) {
        let expected: Vec<usize> = rooms
            .iter()
            .enumerate()
            .filter(|(_, room)| is_mutual(**room))
            .map(|(at, _)| at)
            .collect();
        prop_assert_eq!(mutual_rooms(&rooms), expected);
    }

    /// Any text, with any limits from 0, against `split`.
    #[test]
    fn a_text_is_cut_where_split_says(
        text in vec(a_char(), 0..40),
        most_chars in a_limit(42),
        most_lines in a_limit(12),
    ) {
        let expected = beginning(&text, most_chars, most_lines);
        prop_assert_eq!(text_cut(&text, most_chars, most_lines), expected);
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    /// Texts about the limits of either field, against `split` with D440's
    /// numbers.
    #[test]
    fn a_field_is_cut_where_split_says(lengths in about_the_limits()) {
        let text = lines_of(&lengths);
        for field in successors(Some(Field::Bio), |field| next_field(*field)) {
            let (chars, lines) = limits(field);
            prop_assert_eq!(field_cut(&text, field), beginning(&text, chars, lines));
        }
    }
}
