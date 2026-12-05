// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Percent-encoding and UTF-8 validity, for the Matrix link parsers of
//! `ids::uri`.
//!
//! Component 4 of [verification.md](../../../../docs/verification.md). A
//! `matrix:` URI and an `https://matrix.to/#/` link carry their identifiers
//! percent-encoded (RFC 3986, section 2.1): `%` and two hexadecimal digits
//! stand for one byte. Decoding can give any bytes, so the parser also has
//! to decide whether what it decoded is UTF-8 (ID-9), which `utf8_ok` does
//! against `vstd`'s model of the encoding.
//!
//! `pct_decode` says what a text stands for and `pct_encode` how `format`
//! writes bytes: the unreserved characters of RFC 3986 and `:` as
//! themselves, every other byte as `%` and two upper-case hexadecimal
//! digits. Decoding what was encoded gives the bytes back
//! (`lemma_pct_round_trip`), which the URI round trip (ID-11) rests on.
//!
//! `to_encode` is how the writer of `matrix.to` links writes bytes (ID-13).
//! It leaves more bytes as themselves than `pct_encode` does: the ones
//! ruma's writer leaves, so that a link kyubi writes into a message is the
//! link a plain matrix-rust-sdk client would write (D23). Decoding it gives
//! the bytes back too (`lemma_to_round_trip`).
use vstd::prelude::*;

verus! {

/// A hexadecimal digit, in either case.
pub open spec fn is_hex(b: u8) -> bool {
    (b'0' <= b <= b'9') || (b'A' <= b <= b'F') || (b'a' <= b <= b'f')
}

/// The value of a hexadecimal digit.
pub open spec fn hex_value(b: u8) -> int {
    if b'0' <= b <= b'9' {
        b - b'0'
    } else if b'A' <= b <= b'F' {
        b - b'A' + 10
    } else {
        b - b'a' + 10
    }
}

/// ID-9. The bytes a percent-encoded text stands for: `%` and two hexadecimal
/// digits stand for the byte they write, and every other byte stands for
/// itself. A `%` that two hexadecimal digits do not follow has no meaning,
/// and neither has the text then.
pub open spec fn pct_decode(s: Seq<u8>) -> Option<Seq<u8>>
    decreases s.len(),
{
    if s.len() == 0 {
        Some(Seq::empty())
    } else if s[0] == b'%' {
        if s.len() >= 3 && is_hex(s[1]) && is_hex(s[2]) {
            match pct_decode(s.skip(3)) {
                Some(rest) => Some(seq![(hex_value(s[1]) * 16 + hex_value(s[2])) as u8] + rest),
                None => None,
            }
        } else {
            None
        }
    } else {
        match pct_decode(s.skip(1)) {
            Some(rest) => Some(seq![s[0]] + rest),
            None => None,
        }
    }
}

/// ID-11. Whether `format` writes a byte as itself: the unreserved characters
/// of RFC 3986 (letters, digits, `-`, `.`, `_`, `~`) and `:`.
pub open spec fn is_plain(b: u8) -> bool {
    (b'0' <= b <= b'9') || (b'A' <= b <= b'Z') || (b'a' <= b <= b'z') || b == b'-' || b == b'.' || b
        == b'_' || b == b'~' || b == b':'
}

/// The upper-case hexadecimal digit that writes a value below 16.
pub open spec fn hex_digit(v: int) -> u8 {
    if v < 10 {
        (v + 48) as u8
    } else {
        (v + 55) as u8
    }
}

/// ID-11. How `format` writes one byte.
pub open spec fn pct_encode_byte(b: u8) -> Seq<u8> {
    if is_plain(b) {
        seq![b]
    } else {
        seq![b'%', hex_digit(b as int / 16), hex_digit(b as int % 16)]
    }
}

/// ID-11. How `format` writes bytes: each as `pct_encode_byte` writes it.
pub open spec fn pct_encode(s: Seq<u8>) -> Seq<u8>
    decreases s.len(),
{
    if s.len() == 0 {
        Seq::empty()
    } else {
        pct_encode_byte(s[0]) + pct_encode(s.skip(1))
    }
}

/// ID-13. Whether the writer of `matrix.to` links writes a byte as itself:
/// a printable ASCII byte other than `"`, `#`, `%`, `/`, `<`, `>`, `?`,
/// `\`, `` ` ``, `{` and `}`. Those, the space, the control characters and
/// every byte outside ASCII are what ruma 0.18's `MatrixToUri` encodes in an
/// identifier (ruma-common 0.21.0, `PATH_PERCENT_ENCODE_SET`), and `%`,
/// which ruma leaves, is encoded here so that the text reads back.
pub open spec fn is_to_plain(b: u8) -> bool {
    0x21 <= b <= 0x7e && b != b'"' && b != b'#' && b != b'%' && b != b'/' && b != b'<' && b != b'>'
        && b != b'?' && b != b'\\' && b != b'`' && b != b'{' && b != b'}'
}

/// ID-13. How the writer of `matrix.to` links writes one byte.
pub open spec fn to_encode_byte(b: u8) -> Seq<u8> {
    if is_to_plain(b) {
        seq![b]
    } else {
        seq![b'%', hex_digit(b as int / 16), hex_digit(b as int % 16)]
    }
}

/// ID-13. How the writer of `matrix.to` links writes bytes: each as
/// `to_encode_byte` writes it.
pub open spec fn to_encode(s: Seq<u8>) -> Seq<u8>
    decreases s.len(),
{
    if s.len() == 0 {
        Seq::empty()
    } else {
        to_encode_byte(s[0]) + to_encode(s.skip(1))
    }
}

/// What is decoded so far, before what the rest of the text stands for.
spec fn joined(done: Seq<u8>, rest: Option<Seq<u8>>) -> Option<Seq<u8>> {
    match rest {
        Some(rest) => Some(done + rest),
        None => None,
    }
}

/// How many bytes the first scalar of `rest` takes, read from the ranges of
/// its bytes as `utf8_ok` reads them: 0 when `rest` does not start with a
/// well-formed scalar.
spec fn first_width(rest: Seq<u8>) -> int {
    let b0 = rest[0];
    if b0 <= 0x7f {
        1
    } else if 0xc2 <= b0 <= 0xdf {
        if rest.len() < 2 || !vstd::utf8::is_continuation_byte(rest[1]) {
            0
        } else {
            2
        }
    } else if 0xe0 <= b0 <= 0xef {
        if rest.len() < 3 || !vstd::utf8::is_continuation_byte(rest[1])
            || !vstd::utf8::is_continuation_byte(rest[2]) {
            0
        } else if b0 == 0xe0 && rest[1] < 0xa0 {
            0
        } else if b0 == 0xed && rest[1] >= 0xa0 {
            0
        } else {
            3
        }
    } else if 0xf0 <= b0 <= 0xf4 {
        if rest.len() < 4 || !vstd::utf8::is_continuation_byte(rest[1])
            || !vstd::utf8::is_continuation_byte(rest[2]) || !vstd::utf8::is_continuation_byte(
            rest[3],
        ) {
            0
        } else if b0 == 0xf0 && rest[1] < 0x90 {
            0
        } else if b0 == 0xf4 && rest[1] >= 0x90 {
            0
        } else {
            4
        }
    } else {
        0
    }
}

/// The value of `b` as a hexadecimal digit, if it is one.
fn hex(b: u8) -> (r: Option<u8>)
    ensures
        r is Some <==> is_hex(b),
        r matches Some(v) ==> v == hex_value(b) && v < 16,
{
    if b'0' <= b && b <= b'9' {
        Some(b - b'0')
    } else if b'A' <= b && b <= b'F' {
        Some(b - b'A' + 10)
    } else if b'a' <= b && b <= b'f' {
        Some(b - b'a' + 10)
    } else {
        None
    }
}

/// Whether `b` is written as itself.
fn plain(b: u8) -> (r: bool)
    ensures
        r == is_plain(b),
{
    (b'0' <= b && b <= b'9') || (b'A' <= b && b <= b'Z') || (b'a' <= b && b <= b'z') || b == b'-'
        || b == b'.' || b == b'_' || b == b'~' || b == b':'
}

/// The upper-case hexadecimal digit of a value below 16.
fn hex_digit_of(v: u8) -> (r: u8)
    requires
        v < 16,
    ensures
        r == hex_digit(v as int),
        is_hex(r),
        hex_value(r) == v,
{
    if v < 10 {
        v + 48
    } else {
        v + 55
    }
}

/// Decodes the percent-encoded `b[start..end]` onto the end of `out`. When
/// the range has no meaning the answer is `false`, and `out` then holds
/// whatever was decoded before the defect.
pub(crate) fn pct_decode_onto(b: &[u8], start: usize, end: usize, out: &mut Vec<u8>) -> (ok: bool)
    requires
        start <= end <= b@.len(),
    ensures
        ok <==> pct_decode(b@.subrange(start as int, end as int)) is Some,
        ok ==> final(out)@ == old(out)@ + pct_decode(b@.subrange(start as int, end as int))->0,
{
    let ghost seg = b@.subrange(start as int, end as int);
    let ghost base = out@;
    let ghost mut done: Seq<u8> = Seq::empty();
    let mut k = start;
    proof {
        assert(seg.skip(0) =~= seg);
        assert(base + done =~= base);
    }
    while k < end
        invariant
            start <= k <= end <= b@.len(),
            seg == b@.subrange(start as int, end as int),
            out@ == base + done,
            pct_decode(seg) == joined(done, pct_decode(seg.skip(k - start))),
        decreases end - k,
    {
        let ghost rest = seg.skip(k - start);
        assert(rest[0] == b@[k as int]);
        if b[k] == b'%' {
            if end - k < 3 {
                return false;
            }
            assert(rest[1] == b@[k + 1] && rest[2] == b@[k + 2]);
            match (hex(b[k + 1]), hex(b[k + 2])) {
                (Some(high), Some(low)) => {
                    let value = high * 16 + low;
                    out.push(value);
                    proof {
                        let after = seg.skip(k + 3 - start);
                        assert(rest.skip(3) =~= after);
                        lemma_joined_push(done, value, pct_decode(after));
                        assert(base + done.push(value) =~= (base + done).push(value));
                        done = done.push(value);
                    }
                    k += 3;
                },
                _ => {
                    return false;
                },
            }
        } else {
            let value = b[k];
            out.push(value);
            proof {
                let after = seg.skip(k + 1 - start);
                assert(rest.skip(1) =~= after);
                lemma_joined_push(done, value, pct_decode(after));
                assert(base + done.push(value) =~= (base + done).push(value));
                done = done.push(value);
            }
            k += 1;
        }
    }
    proof {
        assert(seg.skip(k - start).len() == 0);
        assert(done + Seq::<u8>::empty() =~= done);
    }
    true
}

/// Writes `b[start..end]` percent-encoded onto the end of `out`.
pub(crate) fn pct_encode_onto(b: &[u8], start: usize, end: usize, out: &mut Vec<u8>)
    requires
        start <= end <= b@.len(),
    ensures
        final(out)@ == old(out)@ + pct_encode(b@.subrange(start as int, end as int)),
{
    let ghost seg = b@.subrange(start as int, end as int);
    let ghost base = out@;
    let ghost mut done: Seq<u8> = Seq::empty();
    let mut k = start;
    proof {
        assert(seg.skip(0) =~= seg);
        assert(base + done =~= base);
        assert(done + pct_encode(seg) =~= pct_encode(seg));
    }
    while k < end
        invariant
            start <= k <= end <= b@.len(),
            seg == b@.subrange(start as int, end as int),
            out@ == base + done,
            pct_encode(seg) == done + pct_encode(seg.skip(k - start)),
        decreases end - k,
    {
        let ghost rest = seg.skip(k - start);
        let value = b[k];
        assert(rest[0] == value);
        proof {
            assert(rest.skip(1) =~= seg.skip(k + 1 - start));
        }
        if plain(value) {
            out.push(value);
            proof {
                let next = done.push(value);
                assert(next + pct_encode(rest.skip(1)) =~= done + (seq![value] + pct_encode(
                    rest.skip(1),
                )));
                assert(base + next =~= (base + done).push(value));
                done = next;
            }
        } else {
            let high = hex_digit_of(value / 16);
            let low = hex_digit_of(value % 16);
            out.push(b'%');
            out.push(high);
            out.push(low);
            proof {
                let next = done.push(b'%').push(high).push(low);
                assert(next + pct_encode(rest.skip(1)) =~= done + (seq![b'%', high, low]
                    + pct_encode(rest.skip(1))));
                assert(base + next =~= (base + done).push(b'%').push(high).push(low));
                done = next;
            }
        }
        k += 1;
    }
    proof {
        assert(seg.skip(k - start).len() == 0);
        assert(done + Seq::<u8>::empty() =~= done);
    }
}

/// Whether the writer of `matrix.to` links writes `b` as itself.
fn to_plain(b: u8) -> (r: bool)
    ensures
        r == is_to_plain(b),
{
    0x21 <= b && b <= 0x7e && b != b'"' && b != b'#' && b != b'%' && b != b'/' && b != b'<' && b
        != b'>' && b != b'?' && b != b'\\' && b != b'`' && b != b'{' && b != b'}'
}

/// Writes `b[start..end]` onto the end of `out` as the writer of `matrix.to`
/// links encodes it.
pub(crate) fn to_encode_onto(b: &[u8], start: usize, end: usize, out: &mut Vec<u8>)
    requires
        start <= end <= b@.len(),
    ensures
        final(out)@ == old(out)@ + to_encode(b@.subrange(start as int, end as int)),
{
    let ghost seg = b@.subrange(start as int, end as int);
    let ghost base = out@;
    let ghost mut done: Seq<u8> = Seq::empty();
    let mut k = start;
    proof {
        assert(seg.skip(0) =~= seg);
        assert(base + done =~= base);
        assert(done + to_encode(seg) =~= to_encode(seg));
    }
    while k < end
        invariant
            start <= k <= end <= b@.len(),
            seg == b@.subrange(start as int, end as int),
            out@ == base + done,
            to_encode(seg) == done + to_encode(seg.skip(k - start)),
        decreases end - k,
    {
        let ghost rest = seg.skip(k - start);
        let value = b[k];
        assert(rest[0] == value);
        proof {
            assert(rest.skip(1) =~= seg.skip(k + 1 - start));
        }
        if to_plain(value) {
            out.push(value);
            proof {
                let next = done.push(value);
                assert(next + to_encode(rest.skip(1)) =~= done + (seq![value] + to_encode(
                    rest.skip(1),
                )));
                assert(base + next =~= (base + done).push(value));
                done = next;
            }
        } else {
            let high = hex_digit_of(value / 16);
            let low = hex_digit_of(value % 16);
            out.push(b'%');
            out.push(high);
            out.push(low);
            proof {
                let next = done.push(b'%').push(high).push(low);
                assert(next + to_encode(rest.skip(1)) =~= done + (seq![b'%', high, low] + to_encode(
                    rest.skip(1),
                )));
                assert(base + next =~= (base + done).push(b'%').push(high).push(low));
                done = next;
            }
        }
        k += 1;
    }
    proof {
        assert(seg.skip(k - start).len() == 0);
        assert(done + Seq::<u8>::empty() =~= done);
    }
}

/// Whether `b` is a continuation byte of UTF-8.
fn continuation(b: u8) -> (r: bool)
    ensures
        r == vstd::utf8::is_continuation_byte(b),
{
    0x80 <= b && b <= 0xbf
}

/// How many bytes the scalar at `b[i]` takes, or 0 when no well-formed scalar
/// starts there.
fn scalar_width(b: &[u8], i: usize) -> (width: usize)
    requires
        i < b@.len(),
    ensures
        width == first_width(b@.subrange(i as int, b@.len() as int)),
        width <= 4,
        i + width <= b@.len(),
{
    let len = b.len();
    let ghost rest = b@.subrange(i as int, len as int);
    let b0 = b[i];
    assert(rest[0] == b0);
    if b0 <= 0x7f {
        1
    } else if 0xc2 <= b0 && b0 <= 0xdf {
        if len - i < 2 || !continuation(b[i + 1]) {
            0
        } else {
            2
        }
    } else if 0xe0 <= b0 && b0 <= 0xef {
        if len - i < 3 || !continuation(b[i + 1]) || !continuation(b[i + 2]) || (b0 == 0xe0 && b[i
            + 1] < 0xa0) || (b0 == 0xed && b[i + 1] >= 0xa0) {
            0
        } else {
            3
        }
    } else if 0xf0 <= b0 && b0 <= 0xf4 {
        if len - i < 4 || !continuation(b[i + 1]) || !continuation(b[i + 2]) || !continuation(
            b[i + 3],
        ) || (b0 == 0xf0 && b[i + 1] < 0x90) || (b0 == 0xf4 && b[i + 1] >= 0x90) {
            0
        } else {
            4
        }
    } else {
        0
    }
}

/// ID-9. Whether `b` is valid UTF-8, as `vstd` models it: scalars of one to
/// four bytes with their continuation bytes, none of them written longer
/// than it needs, none a surrogate and none above U+10FFFF.
pub(crate) fn utf8_ok(b: &[u8]) -> (r: bool)
    ensures
        r == vstd::utf8::valid_utf8(b@),
{
    let len = b.len();
    let mut i: usize = 0;
    while i < len
        invariant
            i <= len == b@.len(),
            vstd::utf8::partial_valid_utf8(b@, i as int),
        decreases len - i,
    {
        let width = scalar_width(b, i);
        proof {
            lemma_first_scalar(b@.subrange(i as int, len as int));
        }
        if width == 0 {
            proof {
                vstd::utf8::partial_valid_partial_invalid_utf8(b@, i as int);
            }
            return false;
        }
        proof {
            vstd::utf8::partial_valid_utf8_extend(b@, i as int);
        }
        i += width;
    }
    proof {
        assert(b@.subrange(0, len as int) =~= b@);
    }
    true
}

/// The text whose UTF-8 bytes are the ASCII bytes `b`.
pub(crate) fn ascii_string(b: &[u8]) -> (text: String)
    requires
        forall|k: int| 0 <= k < b@.len() ==> #[trigger] b@[k] < 128,
    ensures
        vstd::utf8::encode_utf8(text@) == b@,
{
    let mut text = String::new();
    let mut k: usize = 0;
    while k < b.len()
        invariant
            k <= b@.len(),
            forall|j: int| 0 <= j < b@.len() ==> #[trigger] b@[j] < 128,
            text@.len() == k,
            forall|j: int| 0 <= j < k ==> (#[trigger] text@[j]) as u32 == b@[j],
        decreases b@.len() - k,
    {
        let byte = b[k];
        assert(byte < 128);
        text.push(byte as char);
        k += 1;
    }
    proof {
        let chars = text@;
        assert(vstd::utf8::is_ascii_chars(chars)) by {
            assert forall|j: int| 0 <= j < chars.len() implies '\0' <= #[trigger] chars[j]
                <= '\u{7f}' by {
                assert(chars[j] as u32 == b@[j]);
                assert(b@[j] < 128);
            }
        }
        vstd::utf8::is_ascii_chars_encode_utf8(chars);
        assert(vstd::utf8::encode_utf8(chars) =~= b@) by {
            assert forall|j: int| 0 <= j < chars.len() implies vstd::utf8::encode_utf8(chars)[j]
                == b@[j] by {
                assert(chars[j] as u32 == b@[j]);
            }
        }
    }
    text
}

/// A byte decoded next joins what was decoded before it.
proof fn lemma_joined_push(done: Seq<u8>, value: u8, rest: Option<Seq<u8>>)
    ensures
        joined(done.push(value), rest) == joined(
            done,
            match rest {
                Some(rest) => Some(seq![value] + rest),
                None => None,
            },
        ),
{
    if let Some(rest) = rest {
        assert(done.push(value) + rest =~= done + (seq![value] + rest));
    }
}

/// What the ranges `utf8_ok` reads say of the first scalar of `rest`: a
/// width of 0 means `rest` is not UTF-8, and any other width is the length
/// of a well-formed first scalar.
proof fn lemma_first_scalar(rest: Seq<u8>)
    requires
        rest.len() > 0,
    ensures
        first_width(rest) == 0 ==> !vstd::utf8::valid_utf8(rest),
        first_width(rest) != 0 ==> vstd::utf8::valid_first_scalar(rest)
            && vstd::utf8::length_of_first_scalar(rest) == first_width(rest),
{
    let b0 = rest[0];
    assert(((b0 & 0x7F) as u32) <= 0x7f) by (bit_vector);
    if rest.len() >= 2 {
        let b1 = rest[1];
        assert(0xc0 <= b0 <= 0xdf ==> (((((b0 & 0x1F) as u32) << 6) | ((b1 & 0x3f) as u32)) >= 0x80
            <==> b0 >= 0xc2)) by (bit_vector);
        assert(((((b0 & 0x1F) as u32) << 6) | ((b1 & 0x3f) as u32)) <= 0x7ff) by (bit_vector);
    }
    if rest.len() >= 3 {
        let b1 = rest[1];
        let b2 = rest[2];
        assert(0xe0 <= b0 <= 0xef && 0x80 <= b1 <= 0xbf ==> (((((b0 & 0x0F) as u32) << 12) | (((b1
            & 0x3f) as u32) << 6) | ((b2 & 0x3f) as u32)) >= 0x800 <==> !(b0 == 0xe0 && b1 < 0xa0)))
            by (bit_vector);
        assert(0xe0 <= b0 <= 0xef && 0x80 <= b1 <= 0xbf ==> ((0xD800 <= ((((b0 & 0x0F) as u32)
            << 12) | (((b1 & 0x3f) as u32) << 6) | ((b2 & 0x3f) as u32)) <= 0xDFFF) <==> (b0 == 0xed
            && b1 >= 0xa0))) by (bit_vector);
    }
    if rest.len() >= 4 {
        let b1 = rest[1];
        let b2 = rest[2];
        let b3 = rest[3];
        assert(0xf0 <= b0 <= 0xf7 && 0x80 <= b1 <= 0xbf ==> (((((b0 & 0x07) as u32) << 18) | (((b1
            & 0x3f) as u32) << 12) | (((b2 & 0x3f) as u32) << 6) | ((b3 & 0x3f) as u32)) >= 0x10000
            <==> !(b0 == 0xf0 && b1 < 0x90))) by (bit_vector);
        assert(0xf0 <= b0 <= 0xf7 && 0x80 <= b1 <= 0xbf ==> (((((b0 & 0x07) as u32) << 18) | (((b1
            & 0x3f) as u32) << 12) | (((b2 & 0x3f) as u32) << 6) | ((b3 & 0x3f) as u32)) <= 0x10ffff
            <==> (b0 < 0xf4 || (b0 == 0xf4 && b1 < 0x90)))) by (bit_vector);
    }
}

/// ID-11. Decoding what `format` wrote gives the bytes back.
pub proof fn lemma_pct_round_trip(s: Seq<u8>)
    ensures
        pct_decode(pct_encode(s)) == Some(s),
    decreases s.len(),
{
    if s.len() > 0 {
        let first = s[0];
        let tail = s.skip(1);
        let written = pct_encode(s);
        lemma_pct_round_trip(tail);
        if is_plain(first) {
            assert(written.skip(1) =~= pct_encode(tail));
            assert(seq![first] + tail =~= s);
        } else {
            let high = hex_digit(first as int / 16);
            let low = hex_digit(first as int % 16);
            assert(written.skip(3) =~= pct_encode(tail));
            assert(written[0] == b'%' && written[1] == high && written[2] == low);
            assert(hex_value(high) * 16 + hex_value(low) == first);
            assert(seq![first] + tail =~= s);
        }
    }
}

/// ID-13. Decoding what the writer of `matrix.to` links wrote gives the
/// bytes back.
pub proof fn lemma_to_round_trip(s: Seq<u8>)
    ensures
        pct_decode(to_encode(s)) == Some(s),
    decreases s.len(),
{
    if s.len() > 0 {
        let first = s[0];
        let tail = s.skip(1);
        let written = to_encode(s);
        lemma_to_round_trip(tail);
        if is_to_plain(first) {
            assert(written.skip(1) =~= to_encode(tail));
            assert(seq![first] + tail =~= s);
        } else {
            let high = hex_digit(first as int / 16);
            let low = hex_digit(first as int % 16);
            assert(written.skip(3) =~= to_encode(tail));
            assert(written[0] == b'%' && written[1] == high && written[2] == low);
            assert(hex_value(high) * 16 + hex_value(low) == first);
            assert(seq![first] + tail =~= s);
        }
    }
}

/// ID-13. What the writer of `matrix.to` links writes of bytes holds the
/// bytes it leaves as themselves and `%` only: no `/`, `?`, `#` or space,
/// and nothing outside ASCII.
pub proof fn lemma_to_encode_bytes(s: Seq<u8>)
    ensures
        forall|k: int|
            0 <= k < to_encode(s).len() ==> is_to_plain(#[trigger] to_encode(s)[k]) || to_encode(
                s,
            )[k] == b'%',
    decreases s.len(),
{
    if s.len() > 0 {
        lemma_to_encode_bytes(s.skip(1));
        let head = to_encode_byte(s[0]);
        let tail = to_encode(s.skip(1));
        assert forall|k: int| 0 <= k < to_encode(s).len() implies is_to_plain(
            #[trigger] to_encode(s)[k],
        ) || to_encode(s)[k] == b'%' by {
            if k >= head.len() {
                assert(to_encode(s)[k] == tail[k - head.len()]);
            }
        }
    }
}

/// ID-13. A text without `%` stands for itself.
pub proof fn lemma_pct_decode_plain(s: Seq<u8>)
    requires
        forall|k: int| 0 <= k < s.len() ==> #[trigger] s[k] != b'%',
    ensures
        pct_decode(s) == Some(s),
    decreases s.len(),
{
    if s.len() > 0 {
        let tail = s.skip(1);
        assert forall|k: int| 0 <= k < tail.len() implies #[trigger] tail[k] != b'%' by {
            assert(tail[k] == s[k + 1]);
        }
        lemma_pct_decode_plain(tail);
        assert(seq![s[0]] + tail =~= s);
    }
}

/// ID-11. What `format` writes holds plain bytes and `%` only: no byte that
/// ends a piece of a URI (`/`, `?`, `#`, `&`), and nothing outside ASCII.
pub proof fn lemma_pct_encode_bytes(s: Seq<u8>)
    ensures
        forall|k: int|
            0 <= k < pct_encode(s).len() ==> is_plain(#[trigger] pct_encode(s)[k]) || pct_encode(
                s,
            )[k] == b'%',
    decreases s.len(),
{
    if s.len() > 0 {
        lemma_pct_encode_bytes(s.skip(1));
        let head = pct_encode_byte(s[0]);
        let tail = pct_encode(s.skip(1));
        assert forall|k: int| 0 <= k < pct_encode(s).len() implies is_plain(
            #[trigger] pct_encode(s)[k],
        ) || pct_encode(s)[k] == b'%' by {
            if k >= head.len() {
                assert(pct_encode(s)[k] == tail[k - head.len()]);
            }
        }
    }
}

} // verus!
