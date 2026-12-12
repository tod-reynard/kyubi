// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The differential test of the Matrix link parsers (component 4 of
//! verification.md, the test table's row "Identifier parsers"):
//! `kyubi_core::ids::MatrixUri::parse_link` against ruma's `MatrixUri` and
//! `MatrixToUri` (ruma-common 0.21.0, the version `Cargo.lock` holds).
//!
//! Three parts, all deterministic, so a run in the merge gate answers the
//! same every time:
//!
//! - **Corpus.** The specification's examples are read alike by both. Each
//!   disagreement found by reading both parsers' source is recorded below
//!   as a class with an example, and the test asserts each example still
//!   disagrees the recorded way: kyubi's reading is its specification's
//!   (ID-9, ID-12), so a recorded class is a difference of ruma's, not a
//!   defect, unless its note says otherwise.
//! - **Generated links.** Links built from identifiers, routing servers and
//!   actions in the forms both parsers read, with a fixed seed: the
//!   specification's types and their drafts' names, percent-encoding chosen
//!   byte by byte, the sigil of a `matrix.to` identifier as itself or
//!   encoded, an authority and a fragment on a `matrix:` URI. Both parsers
//!   must accept each and read the same.
//! - **Mutations.** Each generated link with one or two characters
//!   inserted, deleted or replaced. Where both parsers accept a mutant,
//!   they must read the same, except for the recorded class of an action
//!   kyubi drops. Where only one accepts, the mutant is counted by
//!   direction, and a failure message lists the counts; which of the
//!   recorded classes each falls in is not checked one by one.
//!
//! ruma's `matrix.to` parser indexes the first byte of a piece that can be
//! empty, and panics (recorded below). Its side runs under `catch_unwind`.

use std::fmt::Write as _;
use std::panic::{AssertUnwindSafe, catch_unwind};

use kyubi_core::ids::{MatrixUri, UriAction, UriKind};
use ruma::matrix_uri::MatrixId;

/// What a parser reads a link as, in terms both share: the kind, the
/// identifier and the event with their sigils, the routing servers and the
/// action.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Reading {
    kind: &'static str,
    id: Vec<u8>,
    event: Option<Vec<u8>>,
    via: Vec<Vec<u8>>,
    action: Option<String>,
}

/// kyubi's reading of a link, if its parser accepts it.
fn kyubi(text: &str) -> Option<Reading> {
    let uri = MatrixUri::parse_link(text)?;
    Some(Reading {
        kind: match uri.kind() {
            UriKind::User => "user",
            UriKind::RoomAlias => "alias",
            UriKind::RoomId => "room",
        },
        id: uri.id().to_vec(),
        event: uri.event().map(<[u8]>::to_vec),
        via: uri.via().to_vec(),
        action: uri.action().map(|a| {
            match a {
                UriAction::Join => "join",
                UriAction::Chat => "chat",
            }
            .to_owned()
        }),
    })
}

/// ruma's reading of an identifier.
fn ruma_id(id: &MatrixId) -> (&'static str, Vec<u8>, Option<Vec<u8>>) {
    match id {
        MatrixId::Room(room) => ("room", room.as_str().as_bytes().to_vec(), None),
        MatrixId::RoomAlias(alias) => ("alias", alias.as_str().as_bytes().to_vec(), None),
        MatrixId::User(user) => ("user", user.as_str().as_bytes().to_vec(), None),
        MatrixId::Event(room, event) => (
            if room.is_room_id() { "room" } else { "alias" },
            room.as_str().as_bytes().to_vec(),
            Some(event.as_str().as_bytes().to_vec()),
        ),
        // `MatrixId` is non-exhaustive; a kind ruma adds reads as none of
        // kyubi's, so the comparison reports it.
        _ => ("unknown", Vec::new(), None),
    }
}

/// ruma's reading of a link: `MatrixUri::parse`, else `MatrixToUri::parse`.
/// `Err` when ruma panicked.
fn ruma(text: &str) -> Result<Option<Reading>, ()> {
    let read = catch_unwind(AssertUnwindSafe(|| {
        if let Ok(uri) = ruma::MatrixUri::parse(text) {
            let (kind, id, event) = ruma_id(uri.id());
            return Some(Reading {
                kind,
                id,
                event,
                via: uri
                    .via()
                    .iter()
                    .map(|s| s.as_str().as_bytes().to_vec())
                    .collect(),
                action: uri.action().map(|a| a.as_str().to_owned()),
            });
        }
        ruma::MatrixToUri::parse(text).ok().map(|uri| {
            let (kind, id, event) = ruma_id(uri.id());
            Reading {
                kind,
                id,
                event,
                via: uri
                    .via()
                    .iter()
                    .map(|s| s.as_str().as_bytes().to_vec())
                    .collect(),
                action: None,
            }
        })
    }));
    read.map_err(|_panicked| ())
}

/// How the two parsers answer one text.
#[derive(Debug, PartialEq, Eq)]
enum Answer {
    /// Both accept and read the same.
    Same,
    /// Both refuse.
    BothRefuse,
    /// Only kyubi accepts.
    KyubiOnly,
    /// Only ruma accepts.
    RumaOnly,
    /// ruma panics, and kyubi refuses.
    RumaPanics,
    /// Both accept and read the same but for the action: kyubi keeps none,
    /// ruma one that does not fit or that kyubi does not know.
    ActionDropped,
    /// Both accept and read differently in some other way.
    Differ,
}

fn answer(text: &str) -> Answer {
    match (kyubi(text), ruma(text)) {
        (Some(k), Ok(Some(r))) if k == r => Answer::Same,
        (Some(k), Ok(Some(r))) => {
            let without = |x: &Reading| Reading {
                action: None,
                ..x.clone()
            };
            if without(&k) == without(&r) && k.action.is_none() {
                Answer::ActionDropped
            } else {
                Answer::Differ
            }
        }
        (None, Ok(None)) => Answer::BothRefuse,
        (Some(_), Ok(None)) => Answer::KyubiOnly,
        (None, Ok(Some(_))) => Answer::RumaOnly,
        (None, Err(())) => Answer::RumaPanics,
        (Some(_), Err(())) => Answer::Differ,
    }
}

/// The specification's examples (v1.19, appendices, *URIs*), and the forms
/// of them verification.md records, are read alike.
#[test]
fn the_specifications_examples_are_read_alike() {
    for text in [
        "matrix:r/somewhere:example.org",
        "matrix:roomid/somewhere:example.org?via=elsewhere.ca",
        "matrix:roomid/somewhere:example.org/e/event?via=elsewhere.ca",
        "matrix:u/alice:example.org?action=chat",
        "matrix:roomid/somewhere:example.org?action=join&via=elsewhere.ca",
        "matrix:user/alice:example.org",
        "matrix:room/somewhere:example.org",
        "matrix:roomid/somewhere:example.org/event/event",
        "matrix:r/somewhere:example.org/e/event",
        "MATRIX:u/alice:example.org",
        "matrix://example.org/u/alice:example.org",
        "matrix:u/alice:example.org#fragment",
        "https://matrix.to/#/%23somewhere:example.org",
        "https://matrix.to/#/!somewhere:example.org?via=elsewhere.ca",
        "https://matrix.to/#/!somewhere:example.org/$event:example.org?via=elsewhere.ca",
        "https://matrix.to/#/@alice:example.org",
        "https://matrix.to/#/%23somewhere%3Aexample.org",
        "https://matrix.to/#/%21somewhere%3Aexample.org?via=elsewhere.ca",
        "https://matrix.to/#/%21somewhere%3Aexample.org/%24event%3Aexample.org?via=elsewhere.ca",
        "https://matrix.to/#/%40alice%3Aexample.org",
        "https://matrix.to/#/#somewhere:example.org",
        "https://matrix.to/#/!31hneApxJ_1o-63DmFrpeqnkFfWppnzWso1JvH3ogLM?via=a.example&via=b.example:8448",
    ] {
        assert_eq!(answer(text), Answer::Same, "{text}");
    }
}

/// The disagreements found by reading both parsers, one example each, with
/// how each parser answers it. kyubi's answers are its specification's
/// (ID-9, ID-12); the column says what ruma does differently.
const RECORDED: &[(&str, &str, Answer)] = &[
    // An item kyubi does not know is ignored (ID-9); ruma refuses.
    (
        "unknown query item",
        "matrix:u/alice:example.org?knock=yes",
        Answer::KyubiOnly,
    ),
    // An action is kept only where it fits (ID-9); ruma keeps any.
    (
        "action that does not fit",
        "matrix:u/alice:example.org?action=join",
        Answer::ActionDropped,
    ),
    (
        "action kyubi does not know",
        "matrix:roomid/somewhere:example.org?action=knock",
        Answer::ActionDropped,
    ),
    // kyubi reads the first action and ignores a second (ID-9); ruma
    // refuses two.
    (
        "second action",
        "matrix:u/alice:example.org?action=chat&action=chat",
        Answer::KyubiOnly,
    ),
    // A `%` that two hexadecimal digits do not follow refuses the URI
    // (ID-9); ruma keeps it as the byte `%`.
    (
        "bad percent escape",
        "matrix:u/al%zzice:example.org",
        Answer::RumaOnly,
    ),
    // ruma percent-decodes query keys and values as a form does; kyubi
    // compares an item's bytes as they stand, so an encoded key or action
    // is an item it does not know.
    (
        "encoded query key",
        "matrix:roomid/somewhere:example.org?action=jo%69n",
        Answer::ActionDropped,
    ),
    // The path of a `matrix:` URI starts right after the scheme, or after
    // `//`, an authority and `/` (ID-9); ruma's URL parser also takes a
    // path that starts with `/`, and ruma drops one `/` at either end.
    (
        "leading slash in a matrix: path",
        "matrix:/u/alice:example.org",
        Answer::RumaOnly,
    ),
    (
        "trailing slash in a matrix: path",
        "matrix:u/alice:example.org/",
        Answer::RumaOnly,
    ),
    (
        "trailing slash in a matrix.to path",
        "https://matrix.to/#/!somewhere:example.org/",
        Answer::RumaOnly,
    ),
    // ruma's URL parser removes `.` and `..` segments of a path after an
    // authority; kyubi reads the segments as written.
    (
        "dot segments after an authority",
        "matrix://example.org/x/../u/alice:example.org",
        Answer::RumaOnly,
    ),
    // ruma takes the event before the room as well as after it.
    (
        "event before the room, matrix:",
        "matrix:e/event/roomid/somewhere:example.org",
        Answer::RumaOnly,
    ),
    (
        "event before the room, matrix.to",
        "https://matrix.to/#/$event/!somewhere:example.org",
        Answer::RumaOnly,
    ),
    // kyubi compares `https://matrix.to/#/` in any ASCII case (ID-12);
    // ruma as written.
    (
        "matrix.to prefix in upper case",
        "HTTPS://Matrix.To/#/@alice:example.org",
        Answer::KyubiOnly,
    ),
    // A `matrix.to` link names no action, and other items are ignored
    // (ID-12); ruma refuses any argument but `via`.
    (
        "argument a matrix.to link does not use",
        "https://matrix.to/#/!somewhere:example.org?action=join",
        Answer::KyubiOnly,
    ),
    // A port is one to five digits writing at most 65535 (ID-7); ruma
    // parses it as a `u16`, which takes a sign and leading zeros.
    (
        "port with a sign",
        "matrix:u/alice:example.org:+8448",
        Answer::RumaOnly,
    ),
    (
        "port of six digits",
        "matrix:u/alice:example.org:008448",
        Answer::RumaOnly,
    ),
    // An IPv6 literal is two to forty-five IPv6 characters in brackets
    // (verification.md's grammar table); ruma parses it as an address.
    (
        "IPv6 literal that is no address",
        "matrix:u/alice:[1:2]",
        Answer::KyubiOnly,
    ),
    // An event ID and a room ID without a domain have at least one byte
    // after the sigil (ID-1); ruma takes the sigil alone.
    (
        "event ID of the sigil alone",
        "https://matrix.to/#/!somewhere:example.org/$",
        Answer::RumaOnly,
    ),
    (
        "room ID of the sigil alone",
        "https://matrix.to/#/!",
        Answer::RumaOnly,
    ),
    // An event ID is opaque (ID-1); ruma checks the server name after a
    // `:` in it.
    (
        "event ID with a colon and no server name",
        "https://matrix.to/#/!somewhere:example.org/$event:not_a_server",
        Answer::KyubiOnly,
    ),
    // ruma's `MatrixId::parse_with_sigil` reads the first byte of each
    // piece around a `/`, and a piece can be empty: it panics where kyubi
    // refuses. A defect of ruma's, recorded for an upstream report.
    (
        "empty piece before the event",
        "https://matrix.to/#///$event",
        Answer::RumaPanics,
    ),
    (
        "empty piece after the room",
        "https://matrix.to/#/!somewhere:example.org///",
        Answer::RumaPanics,
    ),
];

/// Each recorded disagreement still disagrees the way recorded.
#[test]
fn recorded_disagreements_hold() {
    let mut wrong = String::new();
    for (class, text, want) in RECORDED {
        let got = answer(text);
        if got != *want {
            let _written = writeln!(wrong, "{class}: {text}: {got:?}, recorded {want:?}");
        }
    }
    assert!(wrong.is_empty(), "{wrong}");
}

/// A fixed-seed generator (`SplitMix64`), so every run sees the same links.
struct Seeded(u64);

impl Seeded {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// A number below `n`, which is not 0.
    fn below(&mut self, n: usize) -> usize {
        usize::try_from(self.next() % u64::try_from(n).unwrap_or(1)).unwrap_or(0)
    }

    /// True one time in `n`.
    fn one_in(&mut self, n: usize) -> bool {
        self.below(n) == 0
    }

    fn pick<'a, T>(&mut self, from: &'a [T]) -> &'a T {
        &from[self.below(from.len())]
    }
}

const SERVERS: &[&str] = &[
    "example.org",
    "example.org:8448",
    "matrix.example.org",
    "a-b.example",
    "localhost",
    "EXAMPLE.ORG",
    "1.2.3.4",
    "1.2.3.4:80",
    "[2001:db8::1]",
    "[::1]:8448",
];

/// Characters of a localpart: the strict grammar's, and others a
/// historical localpart may hold. Never `:` or NUL.
const COMPLIANT: &str = "abcxyz0189-.=_/+";
const OTHER: &[&str] = &[
    "A",
    "Z",
    " ",
    "?",
    "#",
    "&",
    "%",
    "/",
    "!",
    "@",
    "$",
    "\"",
    "<",
    ">",
    "\\",
    "{",
    "}",
    "|",
    "^",
    "`",
    "~",
    "'",
    "(",
    ")",
    "*",
    ",",
    ";",
    "[",
    "]",
    "\u{fc}",
    "\u{20ac}",
    "\u{1f600}",
];

/// The bytes a generated link writes as themselves in an identifier or a
/// routing server; every other byte is percent-encoded.
fn plain(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b"-._~=+!$@,;*'():[]".contains(&b)
}

fn localpart(rng: &mut Seeded) -> String {
    let len = 1 + rng.below(12);
    let mut out = String::new();
    for _ in 0..len {
        if rng.below(5) < 3 {
            let at = rng.below(COMPLIANT.len());
            out.push_str(COMPLIANT.get(at..=at).unwrap_or("a"));
        } else {
            out.push_str(rng.pick(OTHER));
        }
    }
    out
}

/// Base64url characters, as room versions 4 and later write opaque IDs.
fn opaque(rng: &mut Seeded, len: usize) -> String {
    const ALPHABET: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    (0..len)
        .map(|_| {
            let at = rng.below(ALPHABET.len());
            ALPHABET.get(at..=at).unwrap_or("A")
        })
        .collect()
}

/// `text` percent-encoded: a plain byte as itself three times in four, a
/// character outside ASCII as itself half the time, everything else as `%`
/// and two hexadecimal digits in either case.
fn encode(rng: &mut Seeded, text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        let mut bytes = [0_u8; 4];
        let bytes = c.encode_utf8(&mut bytes).as_bytes();
        let raw = match bytes {
            [b] => plain(*b) && !rng.one_in(4),
            _ => rng.one_in(2),
        };
        if raw {
            out.push(c);
        } else {
            for b in bytes {
                if rng.one_in(2) {
                    let _written = write!(out, "%{b:02X}");
                } else {
                    let _written = write!(out, "%{b:02x}");
                }
            }
        }
    }
    out
}

/// One generated link and what both parsers must read it as.
struct Case {
    text: String,
    want: Reading,
}

fn generate(rng: &mut Seeded) -> Case {
    let server = |rng: &mut Seeded| (*rng.pick(SERVERS)).to_owned();
    // The identifier, without its sigil, and its kind.
    let (kind, sigil, body) = match rng.below(4) {
        0 => ("user", '@', format!("{}:{}", localpart(rng), server(rng))),
        1 => ("alias", '#', format!("{}:{}", localpart(rng), server(rng))),
        2 => ("room", '!', format!("{}:{}", localpart(rng), server(rng))),
        _ => {
            let len = 10 + rng.below(34);
            ("room", '!', opaque(rng, len))
        }
    };
    let event = (kind != "user" && rng.one_in(3)).then(|| {
        if rng.one_in(2) {
            let len = 20 + rng.below(24);
            opaque(rng, len)
        } else {
            format!("{}:{}", opaque(rng, 8), server(rng))
        }
    });
    let via: Vec<String> = if kind == "user" {
        Vec::new()
    } else {
        (0..rng.below(4)).map(|_| server(rng)).collect()
    };
    let matrix_to = rng.one_in(2);
    let action =
        (!matrix_to && rng.one_in(3)).then_some(if kind == "user" { "chat" } else { "join" });
    let mut items: Vec<String> = via
        .iter()
        .map(|s| format!("via={}", encode(rng, s)))
        .collect();
    if let Some(action) = action {
        let at = rng.below(items.len() + 1);
        items.insert(at, format!("action={action}"));
    }
    let query = if items.is_empty() {
        String::new()
    } else {
        format!("?{}", items.join("&"))
    };
    let text = if matrix_to {
        let sigil_text = match sigil {
            '#' if rng.one_in(2) => "#".to_owned(),
            '#' => "%23".to_owned(),
            other => encode(rng, &other.to_string()),
        };
        let mut text = format!("https://matrix.to/#/{sigil_text}{}", encode(rng, &body));
        if let Some(event) = &event {
            let _written = write!(text, "/{}", encode(rng, &format!("${event}")));
        }
        text.push_str(&query);
        text
    } else {
        let scheme = *rng.pick(&["matrix:", "MATRIX:", "Matrix:"]);
        let authority = if rng.one_in(4) { "//example.net/" } else { "" };
        let word = match (kind, sigil, rng.one_in(2)) {
            ("user", _, true) => "u",
            ("user", _, false) => "user",
            ("alias", _, true) => "r",
            ("alias", _, false) => "room",
            _ => "roomid",
        };
        let mut text = format!("{scheme}{authority}{word}/{}", encode(rng, &body));
        if let Some(event) = &event {
            let word = if rng.one_in(2) { "e" } else { "event" };
            let _written = write!(text, "/{word}/{}", encode(rng, event));
        }
        text.push_str(&query);
        if rng.one_in(5) {
            text.push_str("#fragment");
        }
        text
    };
    Case {
        text,
        want: Reading {
            kind,
            id: format!("{sigil}{body}").into_bytes(),
            event: event.map(|e| format!("${e}").into_bytes()),
            via: via.into_iter().map(String::into_bytes).collect(),
            action: action.map(str::to_owned),
        },
    }
}

const SEED: u64 = 0x6b79_7562_695f_7572;
const CASES: usize = 4000;

/// Both parsers accept every generated link and read what it was built
/// from.
#[test]
fn generated_links_are_read_alike() {
    let mut rng = Seeded(SEED);
    let mut wrong = String::new();
    let mut count = 0_usize;
    for _ in 0..CASES {
        let case = generate(&mut rng);
        let k = kyubi(&case.text);
        let r = ruma(&case.text);
        if k.as_ref() != Some(&case.want) || r != Ok(Some(case.want.clone())) {
            count += 1;
            if count <= 20 {
                let _written = writeln!(
                    wrong,
                    "{}\n  built {:?}\n  kyubi {k:?}\n  ruma  {r:?}",
                    case.text, case.want
                );
            }
        }
    }
    assert!(count == 0, "{count} generated links read wrongly:\n{wrong}");
}

const MUTATE: &[char] = &[
    '/', '?', '&', '=', '#', '%', ':', '!', '@', '$', '+', '.', '[', ']', 'a', 'e', 'r', 'u', '0',
    '2', '9', 'F',
];

/// `text` with one or two characters inserted, deleted or replaced.
fn mutate(rng: &mut Seeded, text: &str) -> String {
    let mut chars: Vec<char> = text.chars().collect();
    for _ in 0..=rng.below(2) {
        let at = rng.below(chars.len() + 1);
        match rng.below(3) {
            0 => chars.insert(at, *rng.pick(MUTATE)),
            1 if at < chars.len() => {
                chars.remove(at);
            }
            _ if at < chars.len() => chars[at] = *rng.pick(MUTATE),
            _ => chars.push(*rng.pick(MUTATE)),
        }
    }
    chars.into_iter().collect()
}

/// Where both parsers accept a mutated link they read the same, but for an
/// action kyubi drops. Where one accepts it alone, it is counted.
#[test]
fn mutated_links_are_read_alike_where_both_accept() {
    let mut rng = Seeded(SEED ^ 0xffff);
    let mut differ = String::new();
    let mut counts = [0_usize; 7];
    for _ in 0..CASES {
        let case = generate(&mut rng);
        for _ in 0..4 {
            let text = mutate(&mut rng, &case.text);
            let got = answer(&text);
            let slot = match got {
                Answer::Same => 0,
                Answer::BothRefuse => 1,
                Answer::KyubiOnly => 2,
                Answer::RumaOnly => 3,
                Answer::RumaPanics => 4,
                Answer::ActionDropped => 5,
                Answer::Differ => 6,
            };
            counts[slot] += 1;
            if got == Answer::Differ && counts[6] <= 20 {
                let _written = writeln!(
                    differ,
                    "{text}\n  kyubi {:?}\n  ruma  {:?}",
                    kyubi(&text),
                    ruma(&text)
                );
            }
        }
    }
    assert!(
        counts[6] == 0,
        "{} mutants read differently (same {}, both refuse {}, kyubi only {}, ruma only {}, ruma panics {}, action dropped {}):\n{differ}",
        counts[6],
        counts[0],
        counts[1],
        counts[2],
        counts[3],
        counts[4],
        counts[5]
    );
}
