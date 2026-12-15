// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Where an opaque ID's span ends in a log value (LR-9 of verification.md
//! §6, [D77](../../../../docs/architecture.md#decision-records)), tested
//! beside the logging layer that calls the redactor and written by neither
//! Verus role, from the owner's answer to Q114 rather than from the
//! specification: "a span of an opaque room or event ID ends at the first
//! space or control byte, so `failed! retrying in 5s` keeps its text;
//! LR-4 still holds, as each `!x` and `$x` starts a span."
//!
//! The spans are worked out here with the standard library's searches:
//! from each `!` or `$` whose next byte is neither a space nor a control
//! byte, to the first such byte, the end of the value or 255 bytes. The
//! values hold only what that answer decides. Left out until the owner
//! answers [Q266](../../../../docs/open-questions.md#for-the-user): a room
//! ID with a domain (no value here holds a `:`), and with it a localpart
//! that holds a space; bytes from `0x80` up, which the readings count into
//! a span (1); and punctuation, a sigil among it, after the sigil or inside
//! a span (2). The values hold no `@`, `#`, `%`, `mxc` or secret name
//! either, so no other kind of span is found, and no known server name is
//! passed.
//!
//! The file reads `kyubi_core` and the standard library only, so the same
//! tests can be run against `kyubi-core` as any commit left it.

use kyubi_core::redact::{Kind, KnownServers, Tag, apply, find};

/// The tag every span gets here.
const TAG: &str = "0a1b2c3d";

/// The longest span of an opaque ID, its sigil counted in (component 4's
/// 255-byte bound on an identifier).
const MAX_ID: usize = 255;

/// The two sigils of an opaque ID and the kind of span each starts.
const SIGILS: [(u8, Kind, &str); 2] = [(b'!', Kind::Room, "room"), (b'$', Kind::Event, "event")];

/// A space or a control byte, as the answer to Q114 names them: `0x20`,
/// and the ASCII control bytes `0x00` to `0x1F` and `0x7F`.
fn ends_a_span(byte: u8) -> bool {
    byte == b' ' || byte.is_ascii_control()
}

/// Every byte that ends a span: the space and the 33 control bytes.
fn enders() -> Vec<u8> {
    (0..=0x7f_u8).filter(|b| ends_a_span(*b)).collect()
}

/// The spans of `value` by the answer to Q114, as (start, end, sigil).
fn spans_of(value: &[u8]) -> Vec<(usize, usize, u8)> {
    let mut spans = Vec::new();
    let mut at = 0;
    while at < value.len() {
        let sigil = value[at];
        let starts = SIGILS.iter().any(|(s, _, _)| *s == sigil)
            && value.get(at + 1).is_some_and(|next| !ends_a_span(*next));
        if starts {
            let rest = &value[at + 1..];
            let to_ender = rest
                .iter()
                .position(|b| ends_a_span(*b))
                .unwrap_or(rest.len());
            let end = (at + 1 + to_ender).min(at + MAX_ID);
            spans.push((at, end, sigil));
            at = end;
        } else {
            at += 1;
        }
    }
    spans
}

/// The kind of span a sigil starts.
fn kind_of(sigil: u8) -> Kind {
    SIGILS
        .iter()
        .find(|(s, _, _)| *s == sigil)
        .map(|(_, kind, _)| *kind)
        .expect("a sigil")
}

/// `value` with each span in place of a placeholder, as LR-2 writes it.
fn redacted(value: &[u8], spans: &[(usize, usize, u8)]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut copied = 0;
    for (start, end, sigil) in spans {
        out.extend_from_slice(&value[copied..*start]);
        let word = SIGILS
            .iter()
            .find(|(s, _, _)| s == sigil)
            .map(|(_, _, word)| *word)
            .expect("a sigil");
        out.extend_from_slice(format!("<{word}::{TAG}>").as_bytes());
        copied = *end;
    }
    out.extend_from_slice(&value[copied..]);
    out
}

/// Checks what the redactor finds in `value` and writes for it against
/// the spans worked out here.
fn check(value: &[u8]) {
    let wanted = spans_of(value);
    let found = find(value.to_vec(), &KnownServers::new(&[]));
    assert_eq!(found.span_count(), wanted.len(), "the spans of {value:?}");
    for (k, (start, end, sigil)) in wanted.iter().enumerate() {
        assert_eq!(
            found.text(k),
            Some(&value[*start..*end]),
            "span {k} of {value:?}"
        );
        assert_eq!(
            found.kind(k),
            Some(kind_of(*sigil)),
            "span {k} of {value:?}"
        );
    }
    let tags: Vec<Tag> = wanted
        .iter()
        .map(|_| Tag::new(TAG).expect("eight hex digits are a tag"))
        .collect();
    let out = apply(found, &tags);
    assert_eq!(
        String::from_utf8_lossy(&out),
        String::from_utf8_lossy(&redacted(value, &wanted)),
        "the redacted form of {value:?}"
    );
}

/// Letters and digits of an ID, `len` of them.
fn body(len: usize) -> Vec<u8> {
    b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789"
        .iter()
        .copied()
        .cycle()
        .take(len)
        .collect()
}

/// The answer's own example comes out as it went in, through `find` and
/// `apply` (Q114), and so do the same words with a `$`.
#[test]
fn lr9_the_text_of_q114_is_kept() {
    for value in ["failed! retrying in 5s", "cost $ 5", "done!", "!", "$"] {
        assert_eq!(spans_of(value.as_bytes()), Vec::new(), "{value}");
        check(value.as_bytes());
        let found = find(value.as_bytes().to_vec(), &KnownServers::new(&[]));
        assert_eq!(found.span_count(), 0, "{value} has no span");
        assert_eq!(apply(found, &[]), value.as_bytes(), "{value} is kept");
    }
}

/// A `!` or a `$` before a space or any control byte starts no span and
/// stays in the value; before a letter it starts one that ends at the
/// next space or control byte, whichever of the 34 it is.
#[test]
fn lr9_a_span_ends_at_each_space_and_control_byte() {
    for (sigil, _, _) in SIGILS {
        for ender in enders() {
            // The sigil before the byte: no span, the value as it was.
            let mut value = b"retry".to_vec();
            value.extend([sigil, ender]);
            value.extend_from_slice(b"in 5s");
            assert_eq!(spans_of(&value), Vec::new());
            check(&value);
            // An ID before the byte: the span stops at it, and the rest is
            // kept.
            let mut value = b"see ".to_vec();
            value.push(sigil);
            value.extend_from_slice(b"abc9Z");
            value.push(ender);
            value.extend_from_slice(b"now");
            assert_eq!(spans_of(&value), vec![(4, 10, sigil)]);
            check(&value);
            // The sigil right after a word, the ID before the byte.
            let mut value = b"word".to_vec();
            value.push(sigil);
            value.extend_from_slice(b"x");
            value.push(ender);
            assert_eq!(spans_of(&value), vec![(4, 6, sigil)]);
            check(&value);
        }
        // At the end of the value: alone, and after a word.
        check(&[sigil]);
        check(&[b'o', b'k', sigil]);
        // Before a letter or a digit at the end of the value: a span to the
        // end.
        for next in *b"aZ09" {
            let value = [b'a', b't', b' ', sigil, next];
            assert_eq!(spans_of(&value), vec![(3, 5, sigil)]);
            check(&value);
        }
    }
}

/// Opaque IDs of every length up to 255 bytes and beyond, each ended by a
/// space, a control byte and the end of the value: the span is the whole
/// ID up to 255 bytes, and only the first 255 bytes after that.
#[test]
fn lr9_ids_of_every_length() {
    for (sigil, _, _) in SIGILS {
        for len in 1..=300 {
            let mut id = vec![sigil];
            id.extend(body(len));
            let span = id.len().min(MAX_ID);
            for tail in [&b" after"[..], &b"\tafter"[..], &b"\x7fafter"[..], &b""[..]] {
                let mut value = b"id ".to_vec();
                value.extend_from_slice(&id);
                value.extend_from_slice(tail);
                assert_eq!(spans_of(&value), vec![(3, 3 + span, sigil)], "length {len}");
                check(&value);
            }
        }
    }
}

/// A small generator: the same numbers on every run.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        // Knuth's MMIX constants.
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        let high = usize::try_from(self.0 >> 33).unwrap_or(usize::MAX);
        high % sides
    }
}

/// Random values of words, IDs and lone sigils between spaces and control
/// bytes, each against the spans worked out with the standard library.
#[test]
fn lr9_random_values() {
    let enders = enders();
    let mut with_spans = 0_u32;
    let mut with_kept_sigils = 0_u32;
    for seed in 0..2000_u64 {
        let mut dice = Dice(seed);
        let mut value = Vec::new();
        for _ in 0..=dice.roll(8) {
            if !value.is_empty() {
                for _ in 0..=dice.roll(2) {
                    value.push(enders[dice.roll(enders.len())]);
                }
            }
            let (sigil, _, _) = SIGILS[dice.roll(2)];
            match dice.roll(4) {
                // A word, with a sigil after it or not.
                0 => {
                    value.extend(body(1 + dice.roll(9)));
                    if dice.roll(2) == 0 {
                        value.push(sigil);
                    }
                }
                // A lone sigil, kept: an ender or the end follows.
                1 => value.push(sigil),
                // An ID, short or past the bound.
                2 => {
                    value.push(sigil);
                    let len = if dice.roll(5) == 0 {
                        250 + dice.roll(20)
                    } else {
                        1 + dice.roll(30)
                    };
                    value.extend(body(len));
                }
                // A word with an ID straight after it.
                _ => {
                    value.extend(body(1 + dice.roll(5)));
                    value.push(sigil);
                    value.extend(body(1 + dice.roll(5)));
                }
            }
        }
        let spans = spans_of(&value);
        if !spans.is_empty() {
            with_spans += 1;
        }
        let kept = redacted(&value, &spans);
        if kept.iter().any(|b| *b == b'!' || *b == b'$') {
            with_kept_sigils += 1;
        }
        check(&value);
    }
    assert!(with_spans > 1000, "values with spans: {with_spans}");
    assert!(
        with_kept_sigils > 500,
        "values that keep a sigil: {with_kept_sigils}"
    );
}
