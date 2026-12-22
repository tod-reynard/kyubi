// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Whether a log value holds a credential (LR-13 of verification.md §6,
//! [D77](../../../../docs/architecture.md#decision-records)), tested beside
//! the logging layer that asks it and written by neither Verus role, from
//! D155 and the prose of LR-12, LR-13 and the readings on the secret
//! patterns, without reading the specification functions.
//!
//! The answer is worked out here with the standard library's searches: a
//! credential is `access_token=` before a byte a token may hold, or
//! `authorization` in any case, what may close a quoted name, `:`, spaces
//! or tabs, and a byte a header's value may start with. The values are put
//! together from pieces of both spellings, of near misses and of the
//! identifiers whose spans can swallow one.
//!
//! The file reads `kyubi_core` and the standard library only.

use kyubi_core::redact::{KnownServers, find};

/// What the core answers of `value`.
fn core(value: &[u8]) -> bool {
    find(value.to_vec(), &KnownServers::new(&[])).holds_secret()
}

/// Whether what follows `access_token=` starts with a token's byte.
fn token_follows(rest: &[u8]) -> bool {
    rest.first()
        .is_some_and(|b| b.is_ascii_graphic() && !b"&#<>\"'".contains(b))
}

/// Whether what follows the header's name is `:` and a value.
fn header_follows(rest: &[u8]) -> bool {
    let closed = rest
        .iter()
        .position(|b| !b"\"'\\ \t".contains(b))
        .and_then(|at| rest.get(at..))
        .and_then(|rest| rest.strip_prefix(b":"));
    closed
        .and_then(|rest| rest.iter().find(|b| !b" \t".contains(b)))
        .is_some_and(|b| b.is_ascii_graphic() && !b"<>".contains(b))
}

/// The same by the prose.
fn model(value: &[u8]) -> bool {
    (0..value.len()).any(|at| {
        let rest = value.get(at..).unwrap_or_default();
        let header = rest
            .split_at_checked("authorization".len())
            .is_some_and(|(name, rest)| {
                name.eq_ignore_ascii_case(b"authorization") && header_follows(rest)
            });
        header
            || rest
                .strip_prefix(b"access_token=")
                .is_some_and(token_follows)
    })
}

#[test]
fn values_read_off_the_design() {
    for value in [
        "GET /sync?access_token=syt_a",
        "Authorization: Bearer syt_a",
        r#"{"authorization": "Bearer syt_a"}"#,
        "#3:Authorization: Bearer syt_a",
        "!room&access_token=syt_a",
    ] {
        assert!(core(value.as_bytes()), "{value}");
    }
    for value in [
        "",
        "timed out for @alice:example.org",
        "access_token=",
        "access_token=&next=1",
        "Access_Token=syt_a",
        "Authorization:",
        "Authorization: <secret::ab12>",
        "authorization failed",
    ] {
        assert!(!core(value.as_bytes()), "{value}");
    }
}

/// Every value of up to four pieces: 14^4 + 14^3 + 14^2 + 14 of them.
#[test]
fn pieces_put_together() {
    const PIECES: [&[u8]; 14] = [
        b"access_token=",
        b"Authorization",
        b"authorization:",
        b":",
        b" ",
        b"\t",
        b"\"",
        b"\n",
        b"<",
        b"&",
        b"syt",
        b"!r",
        b"#a:",
        b"\xc3\xa9",
    ];
    let mut values: Vec<Vec<u8>> = vec![Vec::new()];
    let mut held = 0_usize;
    for _ in 0..4 {
        values = values
            .iter()
            .flat_map(|v| PIECES.map(|piece| [v.as_slice(), piece].concat()))
            .collect();
        for value in &values {
            let expected = model(value);
            assert_eq!(core(value), expected, "{}", value.escape_ascii());
            held += usize::from(expected);
        }
    }
    assert!(held > 1_000, "the pieces make credentials: {held}");
}
