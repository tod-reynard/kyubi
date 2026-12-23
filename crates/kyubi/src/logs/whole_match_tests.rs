// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! That no identifier or secret is left in part in a log value (LR-10 to
//! LR-12 of verification.md §6, [D77](../../../../docs/architecture.md#decision-records)),
//! tested beside the logging layer that calls the redactor and written by
//! neither Verus role, from D33, D36, privacy-and-security.md, the grammars
//! of verification.md §4 and the inputs of the audit's findings R-1 to R-3,
//! without reading the specification functions.
//!
//! The matches are worked out here one position at a time with the standard
//! library: the longest user ID, room ID, alias, event ID, `mxc` URI,
//! encoded form, `access_token=` or `Authorization` header that starts
//! there. The spans follow from the rule: a span starts with a match and
//! ends past every match that starts inside it. No known server name is
//! passed, since where one may start depends on the spans before it, and
//! no value holds a `[`, so that a server name is a hostname.
//!
//! The file reads `kyubi_core` and the standard library only.

use kyubi_core::redact::{Kind, KnownServers, Tag, apply, find};

/// The tag every span gets here.
const TAG: &str = "0a1b2c3d";

/// The longest identifier, its sigil counted in.
const MAX_ID: usize = 255;

const NAME: &[u8] = b"authorization";
const TOKEN: &[u8] = b"access_token=";

fn is_host_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'-' || b == b'.'
}

/// How many bytes at the start of `text` meet `wanted`.
fn run(text: &[u8], wanted: impl Fn(u8) -> bool) -> usize {
    text.iter().take_while(|b| wanted(**b)).count()
}

/// The lengths of the server names `text` starts with: a hostname of 1 to
/// 255 bytes, then perhaps `:` and a port of 1 to 5 digits up to 65535.
fn servers(text: &[u8]) -> Vec<usize> {
    let mut lengths = Vec::new();
    for host in 1..=run(text, is_host_byte).min(255) {
        lengths.push(host);
        let Some(after) = text[host..].strip_prefix(b":") else {
            continue;
        };
        for digits in 1..=run(after, |b| b.is_ascii_digit()).min(5) {
            let port: u32 = std::str::from_utf8(&after[..digits])
                .expect("digits")
                .parse()
                .expect("up to five digits");
            if port <= 65_535 {
                lengths.push(host + 1 + digits);
            }
        }
    }
    lengths
}

/// The longest `sigil localpart ":" server` at the start of `text`.
fn with_a_server(text: &[u8]) -> Option<usize> {
    let colon = 1 + run(&text[1..], |b| b != b':' && b != 0);
    let server = text.get(colon..)?.strip_prefix(b":")?;
    servers(server)
        .into_iter()
        .map(|n| colon + 1 + n)
        .filter(|n| *n <= MAX_ID)
        .max()
}

/// The longest opaque ID at the start of `text`: up to a space, a control
/// byte or 255 bytes (Q114).
fn opaque(text: &[u8]) -> Option<usize> {
    let rest = run(&text[1..], |b| b != b' ' && !b.is_ascii_control());
    (rest > 0).then_some((1 + rest).min(MAX_ID))
}

fn mxc(text: &[u8]) -> Option<usize> {
    let rest = text.strip_prefix(b"mxc://")?;
    servers(rest)
        .into_iter()
        .filter_map(|n| {
            let media = rest[n..].strip_prefix(b"/")?;
            let id = run(media, |b| {
                b.is_ascii_alphanumeric() || b == b'_' || b == b'-'
            });
            (id > 0).then_some(b"mxc://".len() + n + 1 + id)
        })
        .max()
}

/// A sigil written as `%40`, `%21`, `%23` or `%24`, and what follows it in
/// its path segment: a request path ends a segment at `/`, `?` and `#`, and
/// ruma encodes the space, `"`, `<` and `>`.
fn encoded(text: &[u8]) -> Option<(usize, Kind)> {
    let kind = match text.get(..3)? {
        b"%40" => Kind::User,
        b"%21" => Kind::Room,
        b"%23" => Kind::Alias,
        b"%24" => Kind::Event,
        _ => return None,
    };
    let rest = run(&text[3..], |b| {
        b.is_ascii_graphic() && !b"/?#<>\"".contains(&b)
    });
    (rest > 0).then_some((3 + rest, kind))
}

fn token(text: &[u8]) -> Option<usize> {
    let rest = run(text.strip_prefix(TOKEN)?, |b| {
        b.is_ascii_graphic() && !b"&#<>\"'".contains(&b)
    });
    (rest > 0).then_some(TOKEN.len() + rest)
}

/// The header's name in any case, what closes a quoted name, `:`, spaces and
/// tabs, and a value to the end of the line.
fn header(text: &[u8]) -> Option<usize> {
    let name = text.get(..NAME.len())?;
    if !name.eq_ignore_ascii_case(NAME) {
        return None;
    }
    let mut at = NAME.len();
    at += run(&text[at..], |b| b"\"'\\ \t".contains(&b));
    if text.get(at) != Some(&b':') {
        return None;
    }
    at += 1;
    at += run(&text[at..], |b| b == b' ' || b == b'\t');
    let value = run(&text[at..], |b| {
        b == b'\t' || (b == b' ' || b.is_ascii_graphic()) && b != b'<' && b != b'>'
    });
    (value > 0).then_some(at + value)
}

/// The longest match at the start of `text`; of two as long, the kind named
/// first in the list of kinds.
fn longest(text: &[u8]) -> Option<(usize, Kind)> {
    let sigil = *text.first()?;
    let mut all: Vec<(usize, Kind)> = Vec::new();
    all.extend(encoded(text));
    let mut add = |length: Option<usize>, kind| all.extend(length.map(|n| (n, kind)));
    match sigil {
        b'@' => add(with_a_server(text), Kind::User),
        b'!' => {
            add(with_a_server(text), Kind::Room);
            add(opaque(text), Kind::Room);
        }
        b'#' => add(with_a_server(text), Kind::Alias),
        b'$' => add(opaque(text), Kind::Event),
        _ => {
            add(mxc(text), Kind::Mxc);
            add(token(text), Kind::Secret);
            add(header(text), Kind::Secret);
        }
    }
    // No two kinds start with the same byte but the two secrets, so a tie
    // is never between kinds.
    all.into_iter().max_by_key(|(n, _)| *n)
}

/// The spans of `value`: start, end and kind.
fn spans_of(value: &[u8]) -> Vec<(usize, usize, Kind)> {
    let mut spans: Vec<(usize, usize, Kind)> = Vec::new();
    for at in 0..value.len() {
        let Some((length, kind)) = longest(&value[at..]) else {
            continue;
        };
        let end = at + length;
        match spans.last_mut() {
            Some((_, last, _)) if at < *last => *last = end.max(*last),
            _ => spans.push((at, end, kind)),
        }
    }
    spans
}

fn word(kind: Kind) -> &'static str {
    match kind {
        Kind::User => "user",
        Kind::Room => "room",
        Kind::Alias => "alias",
        Kind::Event => "event",
        Kind::Mxc => "mxc",
        Kind::Secret => "secret",
        Kind::Server => "server",
    }
}

/// What the redactor writes for `value`.
fn redacted(value: &[u8]) -> Vec<u8> {
    let found = find(value.to_vec(), &KnownServers::new(&[]));
    let tags: Vec<Tag> = (0..found.span_count())
        .map(|_| Tag::new(TAG).expect("eight hex digits are a tag"))
        .collect();
    apply(found, &tags)
}

/// Checks the spans of `value` and its redacted form against the ones
/// worked out here, and says how many spans hold more than their first
/// match.
fn check(value: &[u8]) -> usize {
    let wanted = spans_of(value);
    let found = find(value.to_vec(), &KnownServers::new(&[]));
    let shown = value.escape_ascii();
    assert_eq!(found.span_count(), wanted.len(), "the spans of {shown}");
    let mut out = Vec::new();
    let mut copied = 0;
    let mut grown = 0;
    for (k, (start, end, kind)) in wanted.into_iter().enumerate() {
        assert_eq!(
            found.text(k),
            Some(&value[start..end]),
            "span {k} of {shown}"
        );
        assert_eq!(found.kind(k), Some(kind), "span {k} of {shown}");
        out.extend_from_slice(&value[copied..start]);
        out.extend_from_slice(format!("<{}::{TAG}>", word(kind)).as_bytes());
        copied = end;
        grown += usize::from(longest(&value[start..]).is_some_and(|(n, _)| start + n < end));
    }
    out.extend_from_slice(&value[copied..]);
    assert_eq!(
        redacted(value).escape_ascii().to_string(),
        out.escape_ascii().to_string(),
        "the redacted form of {shown}"
    );
    grown
}

/// The value comes out as `wanted`, with `TAG` for the tag.
#[track_caller]
fn becomes(value: &str, wanted: &str) {
    assert_eq!(
        String::from_utf8_lossy(&redacted(value.as_bytes())),
        wanted.replace("TAG", TAG),
        "of {value}"
    );
    check(value.as_bytes());
}

/// The audit's inputs, R-2: a match that starts inside another one and ends
/// after it.
#[test]
fn a_secret_that_starts_inside_an_id_goes_whole() {
    becomes("#3:Authorization: Bearer syt_secret", "<alias::TAG>");
    becomes("@a:mxc://example.org/AbCd", "<user::TAG>");
    let token = "t".repeat(100);
    let long = format!("!{}&access_token={token} end", "a".repeat(200));
    becomes(&long, "<room::TAG> end");
}

/// Three opaque IDs of the greatest length, each starting inside the last.
#[test]
fn a_chain_of_ids_is_one_span() {
    let chain = format!(
        "at ${}${}${} ok",
        "a".repeat(199),
        "b".repeat(199),
        "c".repeat(199)
    );
    becomes(&chain, "at <event::TAG> ok");
    // One that starts exactly where the span ends is a span of its own.
    becomes("@a:b.c$x", "<user::TAG><event::TAG>");
    let full = format!("!{}", "a".repeat(254));
    becomes(&format!("{full}$x"), "<room::TAG><event::TAG>");
    becomes(&format!("{full}z$x"), "<room::TAG>z<event::TAG>");
    // One byte earlier it starts inside, and takes the span with it.
    let short = "a".repeat(253);
    becomes(&format!("!{short}$xyz z"), "<room::TAG> z");
}

/// R-1: ruma writes an alias into a path with only these encoded: control
/// bytes, the space and `"`, `#`, `<`, `>`, `?`, `` ` ``, `{`, `}`, `/`,
/// `\`. Every other visible byte stands in the alias as it is.
#[test]
fn an_encoded_alias_holds_every_byte_ruma_writes_raw() {
    let raw = (b'!'..=b'~').filter(|b| !b"\"#<>?`{}/\\".contains(b));
    let mut tried = 0;
    for byte in raw {
        let byte = char::from(byte);
        // An opaque ID starts at `!` and `$`, and ends at a space only.
        let after = if "!$".contains(byte) { "" } else { "?via=a" };
        becomes(
            &format!("GET /directory/room/%23rock{byte}roll:example.org?via=a"),
            &format!("GET /directory/room/<alias::TAG>{after}"),
        );
        tried += 1;
    }
    assert_eq!(tried, 84);
    for sigil in ["%40", "%21", "%24"] {
        let out = redacted(format!("/x/{sigil}it's&co:example.org/y").as_bytes());
        let out = String::from_utf8_lossy(&out);
        assert!(!out.contains("co"), "{out}");
        assert!(out.ends_with(">/y"), "{out}");
    }
}

/// R-3: the header as a request writes it, as a header map prints it, as
/// JSON, and each quoted once more.
#[test]
fn an_authorization_header_is_found_in_each_spelling() {
    for value in ["Bearer syt_seed", "bearer\tsyt_seed", "syt_seed"] {
        for name in ["Authorization", "authorization", "AUTHORIZATION"] {
            for between in [":", ": ", ":\t", ": \t ", " : "] {
                becomes(
                    &format!("a\r\n{name}{between}{value}\r\nb"),
                    "a\r\n<secret::TAG>\r\nb",
                );
            }
        }
        let quoted = format!("{:?}", format!("{{\"authorization\":\"{value}\"}}"));
        for printed in [
            format!("{{\"authorization\": \"{value}\"}}"),
            format!("{{\"host\": \"a\", \"authorization\":\"{value}\"}}"),
            format!("{{'Authorization': '{value}'}}"),
            quoted,
        ] {
            let out = String::from_utf8_lossy(&redacted(printed.as_bytes())).into_owned();
            assert!(!out.contains("syt"), "{out}");
            assert!(out.contains(&format!("<secret::{TAG}>")), "{out}");
            check(printed.as_bytes());
        }
    }
    for kept in [
        "authorizations: x",
        "Authorization: \t",
        "authorization failed",
    ] {
        becomes(kept, kept);
    }
}

const PIECES: [&[u8]; 26] = [
    b"@",
    b"!",
    b"#",
    b"$",
    b"%40",
    b"%21",
    b"%23",
    b"%24",
    b"%2",
    b":",
    b"/",
    b" ",
    b"\n",
    b"\t",
    b"\"",
    b"&",
    b"<",
    b"a",
    b"example.org",
    b":65535",
    b":70000",
    b"mxc://",
    b"mxc://b/Cd",
    b"access_token=",
    b"Authorization",
    b"\xc3\xa9",
];

/// Every value of up to three pieces: 26 + 26^2 + 26^3 of them.
#[test]
fn every_short_value_of_pieces() {
    let mut values: Vec<Vec<u8>> = vec![Vec::new()];
    let mut grown = 0;
    for _ in 0..3 {
        values = values
            .iter()
            .flat_map(|v| PIECES.map(|piece| [v.as_slice(), piece].concat()))
            .collect();
        grown += values.iter().map(|v| check(v)).sum::<usize>();
    }
    assert!(grown > 300, "spans that hold a chain of matches: {grown}");
}

/// Long values of random pieces, with runs that pass an ID's 255 bytes, from
/// a fixed seed (`SplitMix64`).
#[test]
fn random_long_values() {
    let mut state = 0x4c52_3130_u64;
    let mut next = |below: usize| {
        state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        usize::try_from((z ^ (z >> 31)) % (below as u64)).expect("below a usize")
    };
    let mut grown = 0;
    for _ in 0..20_000 {
        let mut value = Vec::new();
        for _ in 0..=next(14) {
            if next(8) == 0 {
                value.extend(std::iter::repeat_n(b'a', next(260)));
            } else {
                value.extend_from_slice(PIECES[next(PIECES.len())]);
            }
        }
        grown += check(&value);
    }
    assert!(grown > 2_000, "spans that hold a chain of matches: {grown}");
}
