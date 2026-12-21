// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! How a Matrix identifier is drawn: component 48 of
//! [verification.md](../../../docs/verification.md), properties IE-1 to IE-7
//! (D123, D124, D130).
//!
//! Every identifier the window draws as text (a user ID, a room alias or room
//! ID, a server name) is drawn in the monospace face (D123). A character of it
//! that is not printable ASCII is drawn escaped, as `U+` and its code point in
//! uppercase hexadecimal of four to six digits (`U+0009`, `U+007F`, `U+0430`,
//! `U+1F600`), in the escape's style, with a tooltip that shows the original:
//! a Cyrillic `о` or another look-alike cannot pass for ASCII (D124), and a
//! control character or DEL, which draws as nothing or as a gap, cannot hide
//! part of the identifier (D130, Q398 answered 2026-12-21). Printable ASCII,
//! `0x20` to `0x7E`, the space and the backslash among it, is drawn as it is.
//!
//! [`escape_identifier`] splits an identifier into [`Piece`]s: a plain piece is
//! a longest run of printable ASCII, drawn as it is, and an escaped piece is
//! one character outside it. The answer is a list of pieces and not one string
//! because no string can be all three of: printable ASCII, the identifier
//! itself when the identifier is printable ASCII, and readable back into the
//! identifier. An identifier that holds `о` and the ASCII identifier that
//! spells its escape would draw alike. The escape's style tells them apart,
//! and the pieces carry it.
//!
//! The contract is stated against `spec_pieces` and a second time in literal
//! terms, property by property, with the decoding of IE-3 written as a reader
//! of the drawn text rather than as its writer; the lemmas at the end state
//! the design's examples in values and that what is drawn tells the
//! identifier.
use vstd::prelude::*;

verus! {

/// One piece of an identifier as it is drawn. Its `Debug` prints whether it
/// is an escape and the lengths of its texts, never the texts: they are an
/// identifier's.
pub struct Piece {
    /// The text drawn for the piece, in the monospace face: printable ASCII
    /// only. For a plain piece, the identifier's own text; for an escaped
    /// one, `U+` and the hexadecimal code point.
    pub drawn: String,
    /// Whether the piece is an escape, which the shell draws in the escape's
    /// style and gives a tooltip that shows `original`.
    pub escaped: bool,
    /// The text of the identifier the piece stands for: a run of printable
    /// ASCII, or one character outside it (a control, DEL, or a code point
    /// above `0x7F`).
    pub original: String,
}

/// IE-1, IE-5. Whether a character is printable ASCII, drawn as it is: its
/// code point is from `0x20`, the space, to `0x7E`, the tilde. The controls
/// below it and DEL, `0x7F`, are not (D130).
pub open spec fn spec_printable(c: char) -> bool {
    0x20 <= (c as u32) <= 0x7E
}

/// IE-6. The uppercase hexadecimal digit of a value from 0 to 15.
pub closed spec fn spec_digit(d: nat) -> char {
    seq!['0', '1', '2', '3', '4', '5', '6', '7', '8', '9', 'A', 'B', 'C', 'D', 'E', 'F'][d as int]
}

/// IE-6. The last `count` hexadecimal digits of `n`, most significant first,
/// with leading zeros where `n` has fewer.
pub closed spec fn spec_hex_digits(n: nat, count: nat) -> Seq<char>
    decreases count,
{
    if count == 0 {
        Seq::empty()
    } else {
        spec_hex_digits(n / 16, (count - 1) as nat).push(spec_digit(n % 16))
    }
}

/// IE-6. How many digits an escape of the code point `n` has: four, or as
/// many as `n` needs past four, so five from `0x10000` and six from
/// `0x100000`. No code point needs more than six.
pub closed spec fn spec_width(n: nat) -> nat {
    if n < 0x1_0000 {
        4
    } else if n < 0x10_0000 {
        5
    } else {
        6
    }
}

/// IE-6. The escape of a character: `U+` and its code point in uppercase
/// hexadecimal, zero-padded to four digits and otherwise without a leading
/// zero (`U+0000`, `U+0009`, `U+007F`, `U+0430`, `U+1F600`, `U+10FFFF`).
pub closed spec fn spec_escape(c: char) -> Seq<char> {
    seq!['U', '+'] + spec_hex_digits(c as u32 as nat, spec_width(c as u32 as nat))
}

/// IE-2 to IE-6. The pieces of an identifier, each as its drawn text, whether
/// it is an escape and the text it stands for: each character that is not
/// printable ASCII is an escaped piece of its own, drawn as its escape, and
/// each longest run of printable ASCII between them a plain piece, drawn as it
/// is. Read from the end: the last character joins the plain piece before it
/// when it is printable ASCII and that piece is plain, and starts a piece of
/// its own otherwise.
pub closed spec fn spec_pieces(id: Seq<char>) -> Seq<(Seq<char>, bool, Seq<char>)>
    decreases id.len(),
{
    if id.len() == 0 {
        Seq::empty()
    } else {
        let before = spec_pieces(id.subrange(0, id.len() - 1));
        let c = id[id.len() - 1];
        if !spec_printable(c) {
            before.push((spec_escape(c), true, seq![c]))
        } else if before.len() > 0 && !before[before.len() - 1].1 {
            let run = before[before.len() - 1].2.push(c);
            before.update(before.len() - 1, (run, false, run))
        } else {
            before.push((seq![c], false, seq![c]))
        }
    }
}

/// The pieces as values: each piece's drawn text, whether it is an escape and
/// the text it stands for, as `spec_pieces` gives them.
pub open spec fn spec_view(pieces: Seq<Piece>) -> Seq<(Seq<char>, bool, Seq<char>)> {
    Seq::new(pieces.len(), |i: int| (pieces[i].drawn@, pieces[i].escaped, pieces[i].original@))
}

/// IE-3. What a reader sees of each piece: its drawn text and whether it is
/// drawn in the escape's style, and not the text it stands for.
pub open spec fn spec_seen(pieces: Seq<(Seq<char>, bool, Seq<char>)>) -> Seq<(Seq<char>, bool)> {
    Seq::new(pieces.len(), |i: int| (pieces[i].0, pieces[i].1))
}

/// IE-3. What a reader sees, character by character: each drawn character
/// and whether it is drawn in the escape's style, with no boundary between
/// pieces. Two escapes side by side draw as one tinted run.
pub open spec fn spec_styled(pieces: Seq<(Seq<char>, bool, Seq<char>)>) -> Seq<(char, bool)> {
    pieces.map_values(
        |p: (Seq<char>, bool, Seq<char>)| Seq::new(p.0.len(), |k: int| (p.0[k], p.1)),
    ).flatten()
}

/// IE-3, IE-6. Whether a character is an uppercase hexadecimal digit, `0` to
/// `9` or `A` to `F`.
pub open spec fn spec_upper_hex(c: char) -> bool {
    ||| '0' <= c <= '9'
    ||| 'A' <= c <= 'F'
}

/// IE-3. The value of an uppercase hexadecimal digit.
pub open spec fn spec_digit_value(c: char) -> int {
    if '0' <= c <= '9' {
        (c as u32) as int - 0x30
    } else {
        (c as u32) as int - 0x37
    }
}

/// IE-3. The value of a string of uppercase hexadecimal digits, read from the
/// left: each digit multiplies what came before by sixteen and adds its own
/// value. The empty string reads as 0.
pub open spec fn spec_hex_value(digits: Seq<char>) -> int
    decreases digits.len(),
{
    if digits.len() == 0 {
        0
    } else {
        16 * spec_hex_value(digits.subrange(0, digits.len() - 1)) + spec_digit_value(
            digits[digits.len() - 1],
        )
    }
}

/// IE-3. Whether a drawn escape reads back as `c`: it is `U+` followed by at
/// least one uppercase hexadecimal digit and nothing else, and the digits'
/// value is `c`'s code point. A reader that knows the piece is an escape
/// recovers its character from the drawn text alone.
pub open spec fn spec_decodes_to(drawn: Seq<char>, c: char) -> bool {
    &&& drawn.len() >= 3
    &&& drawn[0] == 'U'
    &&& drawn[1] == '+'
    &&& (forall|k: int| 2 <= k < drawn.len() ==> spec_upper_hex(#[trigger] drawn[k]))
    &&& spec_hex_value(drawn.subrange(2, drawn.len() as int)) == (c as u32) as int
}

/// Splits an identifier into the pieces it is drawn as (D124, D130).
///
/// - IE-1: every character of every piece's drawn text is printable ASCII,
///   from `0x20` to `0x7E`.
/// - IE-2: the texts the pieces stand for, joined in order, are the
///   identifier: nothing is dropped, added, doubled or moved.
/// - IE-3: a plain piece is drawn as the text it stands for, and an escaped
///   piece's drawn text reads back as its one character; with IE-2, the
///   identifier can be read back from what is drawn and which pieces are
///   escapes.
/// - IE-4: an identifier of printable ASCII alone is drawn as it is: no
///   pieces for the empty identifier, one plain piece otherwise.
/// - IE-5: a piece is an escape exactly when it stands for one character that
///   is not printable ASCII (below `0x20` or above `0x7E`); a plain piece
///   stands for one or more printable ASCII characters and no two plain
///   pieces are next to each other, so the split is the only one these rules
///   allow.
/// - IE-6: an escape is drawn `U+` and the code point in uppercase
///   hexadecimal, four digits with leading zeros below `0x10000` (so
///   `U+0009` and `U+007F`) and otherwise five or six without a leading zero.
/// - IE-7: no precondition, no panic.
///
/// The shell passes an identifier, or parts of one cut between characters,
/// and never a text an identifier stands in; by
/// `lemma_ie3_styled_text_joins` the parts draw as the whole does.
pub fn escape_identifier(id: &str) -> (pieces: Vec<Piece>)
    ensures
        spec_view(pieces@) == spec_pieces(id@),
        // What follows is said of the answer itself, in literal terms and
        // without `spec_pieces`.
        // IE-1. Every drawn character is printable ASCII.
        forall|i: int, k: int|
            0 <= i < pieces@.len() && 0 <= k < pieces@[i].drawn@.len() ==> 0x20 <= ((
            #[trigger] pieces@[i].drawn@[k]) as u32) <= 0x7E,
        // IE-2. The originals, joined, are the identifier.
        pieces@.map_values(|p: Piece| p.original@).flatten() == id@,
        // IE-3, IE-5, IE-6. Each piece.
        forall|i: int|
            0 <= i < pieces@.len() ==> {
                let p = #[trigger] pieces@[i];
                // IE-5. An escape exactly for one character below 0x20 or
                // above 0x7E: a control, DEL, or outside ASCII.
                &&& (p.escaped <==> (p.original@.len() == 1 && !(0x20 <= (p.original@[0] as u32)
                    <= 0x7E)))
                // IE-5. A plain piece is a non-empty run of printable ASCII.
                &&& (!p.escaped ==> p.original@.len() > 0)
                &&& (!p.escaped ==> (forall|k: int|
                    0 <= k < p.original@.len() ==> 0x20 <= ((#[trigger] p.original@[k]) as u32)
                        <= 0x7E))
                // IE-3. A plain piece is drawn as it is.
                &&& (!p.escaped ==> p.drawn@
                    == p.original@)
                // IE-3. An escape reads back as its character.
                &&& (p.escaped ==> spec_decodes_to(p.drawn@, p.original@[0]))
                &&& (p.escaped ==> p.drawn@ == spec_escape(
                    p.original@[0],
                ))
                // IE-6. An escape's form: `U+`, four to six uppercase
                // hexadecimal digits, a leading zero only in four.
                &&& (p.escaped ==> 6 <= p.drawn@.len() <= 8)
                &&& (p.escaped ==> p.drawn@[0] == 'U' && p.drawn@[1] == '+')
                &&& (p.escaped ==> (forall|k: int|
                    2 <= k < p.drawn@.len() ==> ('0' <= #[trigger] p.drawn@[k] <= '9') || ('A'
                        <= p.drawn@[k] <= 'F')))
                &&& (p.escaped ==> (p.drawn@.len() == 6 || p.drawn@[2] != '0'))
            },
        // IE-5. Runs are longest: of two pieces next to each other, one is
        // an escape.
        forall|i: int|
            0 <= i && i + 1 < pieces@.len() ==> (#[trigger] pieces@[i]).escaped || pieces@[i
                + 1].escaped,
        // IE-4. Printable ASCII alone is drawn as it is.
        (forall|k: int| 0 <= k < id@.len() ==> 0x20 <= ((#[trigger] id@[k]) as u32) <= 0x7E) ==> {
            &&& id@.len() == 0 ==> pieces@.len() == 0
            &&& id@.len() > 0 ==> {
                &&& pieces@.len() == 1
                &&& !pieces@[0].escaped
                &&& pieces@[0].drawn@ == id@
                &&& pieces@[0].original@ == id@
            }
        },
{
    // A stub (D71): the verus-prover writes the body. It gives no pieces,
    // which IE-2 refuses for any identifier but the empty one.
    let _ = id;
    Vec::new()
}

/// Sixteen to the power `count`.
spec fn spec_pow16(count: nat) -> nat
    decreases count,
{
    if count == 0 {
        1
    } else {
        16 * spec_pow16((count - 1) as nat)
    }
}

/// The step of `spec_pieces` that takes one more character.
spec fn spec_step(before: Seq<(Seq<char>, bool, Seq<char>)>, c: char) -> Seq<
    (Seq<char>, bool, Seq<char>),
> {
    if !spec_printable(c) {
        before.push((spec_escape(c), true, seq![c]))
    } else if before.len() > 0 && !before[before.len() - 1].1 {
        let run = before[before.len() - 1].2.push(c);
        before.update(before.len() - 1, (run, false, run))
    } else {
        before.push((seq![c], false, seq![c]))
    }
}

/// What holds of each piece `spec_pieces` gives.
spec fn spec_piece_ok(t: (Seq<char>, bool, Seq<char>)) -> bool {
    &&& (t.1 <==> (t.2.len() == 1 && !spec_printable(t.2[0])))
    &&& (!t.1 ==> t.2.len() > 0)
    &&& (!t.1 ==> forall|k: int| 0 <= k < t.2.len() ==> spec_printable(#[trigger] t.2[k]))
    &&& (!t.1 ==> t.0 == t.2)
    &&& (t.1 ==> t.0 == spec_escape(t.2[0]))
}

/// What holds of the pieces `spec_pieces` gives: each piece, and of two
/// pieces next to each other, one is an escape.
spec fn spec_pieces_ok(ps: Seq<(Seq<char>, bool, Seq<char>)>) -> bool {
    &&& forall|i: int| 0 <= i < ps.len() ==> spec_piece_ok(#[trigger] ps[i])
    &&& forall|i: int| 0 <= i && i + 1 < ps.len() ==> (#[trigger] ps[i]).1 || ps[i + 1].1
}

/// The texts the pieces stand for, in order.
spec fn spec_origs(ps: Seq<(Seq<char>, bool, Seq<char>)>) -> Seq<Seq<char>> {
    Seq::new(ps.len(), |i: int| ps[i].2)
}

/// A text's characters, each with one style.
spec fn spec_tag(s: Seq<char>, style: bool) -> Seq<(char, bool)> {
    Seq::new(s.len(), |k: int| (s[k], style))
}

/// What one character of an identifier draws as, with its style.
spec fn spec_enc(c: char) -> Seq<(char, bool)> {
    if spec_printable(c) {
        seq![(c, false)]
    } else {
        spec_tag(spec_escape(c), true)
    }
}

/// What an identifier draws as, with its styles, character by character.
spec fn spec_enc_all(id: Seq<char>) -> Seq<(char, bool)>
    decreases id.len(),
{
    if id.len() == 0 {
        Seq::empty()
    } else {
        spec_enc_all(id.subrange(0, id.len() - 1)) + spec_enc(id[id.len() - 1])
    }
}

/// The sixteen digits.
proof fn lemma_digits()
    ensures
        spec_digit(0) == '0',
        spec_digit(1) == '1',
        spec_digit(2) == '2',
        spec_digit(3) == '3',
        spec_digit(4) == '4',
        spec_digit(5) == '5',
        spec_digit(6) == '6',
        spec_digit(7) == '7',
        spec_digit(8) == '8',
        spec_digit(9) == '9',
        spec_digit(10) == 'A',
        spec_digit(11) == 'B',
        spec_digit(12) == 'C',
        spec_digit(13) == 'D',
        spec_digit(14) == 'E',
        spec_digit(15) == 'F',
{
}

/// A digit is an uppercase hexadecimal digit and reads back as its value.
proof fn lemma_digit(d: nat)
    requires
        d < 16,
    ensures
        spec_upper_hex(spec_digit(d)),
        spec_digit_value(spec_digit(d)) == d,
{
    lemma_digits();
    if d == 0 {
    } else if d == 1 {
    } else if d == 2 {
    } else if d == 3 {
    } else if d == 4 {
    } else if d == 5 {
    } else if d == 6 {
    } else if d == 7 {
    } else if d == 8 {
    } else if d == 9 {
    } else if d == 10 {
    } else if d == 11 {
    } else if d == 12 {
    } else if d == 13 {
    } else if d == 14 {
    } else {
        assert(d == 15);
    }
}

/// The powers of sixteen the widths need.
proof fn lemma_pow16()
    ensures
        spec_pow16(3) == 0x1000,
        spec_pow16(4) == 0x1_0000,
        spec_pow16(5) == 0x10_0000,
        spec_pow16(6) == 0x100_0000,
{
    assert(spec_pow16(0) == 1);
    assert(spec_pow16(1) == 16);
    assert(spec_pow16(2) == 0x100);
    assert(spec_pow16(3) == 0x1000);
    assert(spec_pow16(4) == 0x1_0000);
    assert(spec_pow16(5) == 0x10_0000);
    assert(spec_pow16(6) == 0x100_0000);
}

/// Reading one more digit multiplies by sixteen and adds it.
proof fn lemma_hex_value_push(s: Seq<char>, c: char)
    ensures
        spec_hex_value(s.push(c)) == 16 * spec_hex_value(s) + spec_digit_value(c),
{
    assert(s.push(c).subrange(0, s.len() as int) =~= s);
}

/// The digits of `n`: `count` of them, uppercase hexadecimal, and they read
/// back as `n` when `n` has no more digits than that.
proof fn lemma_hex(n: nat, count: nat)
    ensures
        spec_hex_digits(n, count).len() == count,
        forall|k: int| 0 <= k < count ==> spec_upper_hex(#[trigger] spec_hex_digits(n, count)[k]),
        n < spec_pow16(count) ==> spec_hex_value(spec_hex_digits(n, count)) == n,
    decreases count,
{
    if count == 0 {
        assert(spec_hex_digits(n, count) =~= Seq::<char>::empty());
        assert(spec_hex_value(Seq::<char>::empty()) == 0);
    } else {
        let pre = spec_hex_digits(n / 16, (count - 1) as nat);
        let d = spec_digit(n % 16);
        lemma_hex(n / 16, (count - 1) as nat);
        lemma_digit(n % 16);
        assert(spec_hex_digits(n, count) == pre.push(d));
        assert forall|k: int| 0 <= k < count implies spec_upper_hex(
            #[trigger] spec_hex_digits(n, count)[k],
        ) by {
            if k < count - 1 {
                assert(spec_hex_digits(n, count)[k] == pre[k]);
            }
        }
        lemma_hex_value_push(pre, d);
        if n < spec_pow16(count) {
            assert(spec_pow16(count) == 16 * spec_pow16((count - 1) as nat));
            assert(n / 16 < spec_pow16((count - 1) as nat));
            assert(16 * (n / 16) + n % 16 == n);
        }
    }
}

/// Digits that start with a `0` read as less than their length allows.
proof fn lemma_leading_zero(s: Seq<char>)
    requires
        s.len() >= 1,
        s[0] == '0',
        forall|k: int| 0 <= k < s.len() ==> spec_upper_hex(#[trigger] s[k]),
    ensures
        spec_hex_value(s) < spec_pow16((s.len() - 1) as nat),
    decreases s.len(),
{
    let pre = s.subrange(0, s.len() - 1);
    assert(spec_upper_hex(s[s.len() - 1]));
    if s.len() == 1 {
        assert(pre =~= Seq::<char>::empty());
        assert(spec_hex_value(pre) == 0);
        assert(spec_pow16(0) == 1);
    } else {
        assert forall|k: int| 0 <= k < pre.len() implies spec_upper_hex(#[trigger] pre[k]) by {
            assert(pre[k] == s[k]);
        }
        assert(pre[0] == s[0]);
        lemma_leading_zero(pre);
        assert(spec_pow16((s.len() - 1) as nat) == 16 * spec_pow16((s.len() - 2) as nat));
    }
}

/// IE-1, IE-3, IE-6: what an escape is made of, for any character.
proof fn lemma_escape(c: char)
    ensures
        spec_escape(c).len() == 2 + spec_width(c as u32 as nat),
        6 <= spec_escape(c).len() <= 8,
        spec_escape(c)[0] == 'U',
        spec_escape(c)[1] == '+',
        forall|k: int|
            2 <= k < spec_escape(c).len() ==> spec_upper_hex(#[trigger] spec_escape(c)[k]),
        forall|k: int|
            0 <= k < spec_escape(c).len() ==> ((#[trigger] spec_escape(c)[k]) as u32) < 0x80,
        spec_escape(c).len() == 6 || spec_escape(c)[2] != '0',
        spec_hex_value(spec_escape(c).subrange(2, spec_escape(c).len() as int)) == (
        c as u32) as int,
        spec_decodes_to(spec_escape(c), c),
{
    let n = c as u32 as nat;
    let w = spec_width(n);
    let h = spec_hex_digits(n, w);
    let e = spec_escape(c);
    lemma_pow16();
    lemma_hex(n, w);
    assert(e == seq!['U', '+'] + h);
    assert(e[0] == 'U');
    assert(e[1] == '+');
    assert(e.subrange(2, e.len() as int) =~= h);
    assert(n <= 0x10FFFF);
    assert(n < spec_pow16(w));
    assert forall|k: int| 2 <= k < e.len() implies spec_upper_hex(#[trigger] e[k]) by {
        assert(e[k] == h[k - 2]);
    }
    assert forall|k: int| 0 <= k < e.len() implies ((#[trigger] e[k]) as u32) < 0x80 by {
        if k >= 2 {
            assert(e[k] == h[k - 2]);
            assert(spec_upper_hex(h[k - 2]));
        }
    }
    if w > 4 && e[2] == '0' {
        assert(h[0] == e[2]);
        lemma_leading_zero(h);
        assert(false);
    }
}

/// What one character draws as.
proof fn lemma_enc(c: char)
    ensures
        spec_enc(c).len() >= 1,
        spec_printable(c) ==> spec_enc(c) == seq![(c, false)],
        !spec_printable(c) ==> spec_enc(c).len() == spec_escape(c).len(),
        !spec_printable(c) ==> spec_enc(c)[0] == ('U', true),
        !spec_printable(c) ==> forall|k: int|
            0 <= k < spec_enc(c).len() ==> (#[trigger] spec_enc(c)[k]) == (spec_escape(c)[k], true),
        !spec_printable(c) ==> forall|k: int|
            1 <= k < spec_enc(c).len() ==> (#[trigger] spec_enc(c)[k]).0 != 'U',
{
    lemma_escape(c);
    if !spec_printable(c) {
        let e = spec_escape(c);
        assert forall|k: int| 1 <= k < spec_enc(c).len() implies (#[trigger] spec_enc(c)[k]).0
            != 'U' by {
            assert(spec_enc(c)[k] == (e[k], true));
            if k >= 2 {
                assert(spec_upper_hex(e[k]));
            }
        }
    }
}

/// `spec_pieces` takes one character at a time.
proof fn lemma_pieces_push(pre: Seq<char>, c: char)
    ensures
        spec_pieces(pre.push(c)) == spec_step(spec_pieces(pre), c),
{
    assert(pre.push(c).subrange(0, pre.len() as int) =~= pre);
}

/// The pieces of an identifier are well formed.
proof fn lemma_pieces_ok(id: Seq<char>)
    ensures
        spec_pieces_ok(spec_pieces(id)),
    decreases id.len(),
{
    if id.len() == 0 {
        assert(spec_pieces(id).len() == 0);
    } else {
        let pre = id.subrange(0, id.len() - 1);
        let c = id[id.len() - 1];
        assert(id =~= pre.push(c));
        lemma_pieces_ok(pre);
        lemma_pieces_push(pre, c);
        let before = spec_pieces(pre);
        let after = spec_pieces(id);
        if !spec_printable(c) {
            let t = (spec_escape(c), true, seq![c]);
            assert(after == before.push(t));
            assert(spec_piece_ok(t));
            assert forall|i: int| 0 <= i < after.len() implies spec_piece_ok(
                #[trigger] after[i],
            ) by {
                if i < before.len() {
                    assert(after[i] == before[i]);
                }
            }
            assert forall|i: int| 0 <= i && i + 1 < after.len() implies (#[trigger] after[i]).1
                || after[i + 1].1 by {
                if i + 1 < before.len() {
                    assert(after[i] == before[i]);
                    assert(after[i + 1] == before[i + 1]);
                }
            }
        } else if before.len() > 0 && !before[before.len() - 1].1 {
            let k = before.len() - 1;
            let last = before[k];
            let run = last.2.push(c);
            assert(after == before.update(k, (run, false, run)));
            assert(spec_piece_ok(last));
            assert forall|j: int| 0 <= j < run.len() implies spec_printable(#[trigger] run[j]) by {
                if j < last.2.len() {
                    assert(run[j] == last.2[j]);
                }
            }
            assert(spec_piece_ok((run, false, run)));
            assert forall|i: int| 0 <= i < after.len() implies spec_piece_ok(
                #[trigger] after[i],
            ) by {
                if i != k {
                    assert(after[i] == before[i]);
                }
            }
            assert forall|i: int| 0 <= i && i + 1 < after.len() implies (#[trigger] after[i]).1
                || after[i + 1].1 by {
                assert(after[i].1 == before[i].1);
                assert(after[i + 1].1 == before[i + 1].1);
            }
        } else {
            let t = (seq![c], false, seq![c]);
            assert(after == before.push(t));
            assert(spec_piece_ok(t));
            assert forall|i: int| 0 <= i < after.len() implies spec_piece_ok(
                #[trigger] after[i],
            ) by {
                if i < before.len() {
                    assert(after[i] == before[i]);
                }
            }
            assert forall|i: int| 0 <= i && i + 1 < after.len() implies (#[trigger] after[i]).1
                || after[i + 1].1 by {
                if i + 1 < before.len() {
                    assert(after[i] == before[i]);
                    assert(after[i + 1] == before[i + 1]);
                } else {
                    assert(after[i] == before[i]);
                }
            }
        }
    }
}

/// IE-2 over `spec_pieces`: the originals, joined, are the identifier.
proof fn lemma_pieces_join(id: Seq<char>)
    ensures
        spec_origs(spec_pieces(id)).flatten() == id,
    decreases id.len(),
{
    if id.len() == 0 {
        assert(spec_pieces(id).len() == 0);
        assert(spec_origs(spec_pieces(id)).len() == 0);
        assert(id =~= Seq::<char>::empty());
    } else {
        let pre = id.subrange(0, id.len() - 1);
        let c = id[id.len() - 1];
        assert(id =~= pre.push(c));
        lemma_pieces_join(pre);
        lemma_pieces_push(pre, c);
        let before = spec_pieces(pre);
        let after = spec_pieces(id);
        let ob = spec_origs(before);
        if !spec_printable(c) || !(before.len() > 0 && !before[before.len() - 1].1) {
            assert(spec_origs(after) =~= ob.push(seq![c]));
            ob.lemma_flatten_push(seq![c]);
            assert(pre + seq![c] =~= id);
        } else {
            let k = before.len() - 1;
            let last = before[k];
            let run = last.2.push(c);
            let od = ob.drop_last();
            assert(ob =~= od.push(last.2));
            assert(spec_origs(after) =~= od.push(run));
            od.lemma_flatten_push(last.2);
            od.lemma_flatten_push(run);
            assert(od.flatten() + run =~= (od.flatten() + last.2).push(c));
        }
    }
}

/// IE-4 over `spec_pieces`: an identifier of printable ASCII alone is one
/// plain piece.
proof fn lemma_pieces_printable(id: Seq<char>)
    requires
        forall|k: int| 0 <= k < id.len() ==> spec_printable(#[trigger] id[k]),
    ensures
        id.len() == 0 ==> spec_pieces(id).len() == 0,
        id.len() > 0 ==> spec_pieces(id) == seq![(id, false, id)],
    decreases id.len(),
{
    if id.len() > 0 {
        let pre = id.subrange(0, id.len() - 1);
        let c = id[id.len() - 1];
        assert(id =~= pre.push(c));
        assert forall|k: int| 0 <= k < pre.len() implies spec_printable(#[trigger] pre[k]) by {
            assert(pre[k] == id[k]);
        }
        lemma_pieces_printable(pre);
        lemma_pieces_push(pre, c);
        if pre.len() == 0 {
            assert(id =~= seq![c]);
        }
        assert(spec_pieces(id) =~= seq![(id, false, id)]);
    }
}

/// Drawing one more piece draws its characters after the others.
proof fn lemma_styled_push(ps: Seq<(Seq<char>, bool, Seq<char>)>, t: (Seq<char>, bool, Seq<char>))
    ensures
        spec_styled(ps.push(t)) == spec_styled(ps) + spec_tag(t.0, t.1),
{
    let m = ps.map_values(
        |p: (Seq<char>, bool, Seq<char>)| Seq::new(p.0.len(), |k: int| (p.0[k], p.1)),
    );
    let mp = ps.push(t).map_values(
        |p: (Seq<char>, bool, Seq<char>)| Seq::new(p.0.len(), |k: int| (p.0[k], p.1)),
    );
    let tag = spec_tag(t.0, t.1);
    assert forall|i: int| 0 <= i < mp.len() implies (#[trigger] mp[i]) =~= m.push(tag)[i] by {
        if i < ps.len() {
            assert(ps.push(t)[i] == ps[i]);
        } else {
            assert(ps.push(t)[i] == t);
        }
    }
    assert(mp =~= m.push(tag));
    m.lemma_flatten_push(tag);
}

/// IE-3 over `spec_pieces`: the pieces draw as their characters drawn in
/// turn.
proof fn lemma_pieces_styled(id: Seq<char>)
    ensures
        spec_styled(spec_pieces(id)) == spec_enc_all(id),
    decreases id.len(),
{
    if id.len() == 0 {
        let none = Seq::<(Seq<char>, bool, Seq<char>)>::empty();
        assert(spec_pieces(id) == none);
        assert(spec_styled(none).len() == 0);
        assert(spec_styled(none) =~= Seq::<(char, bool)>::empty());
    } else {
        let pre = id.subrange(0, id.len() - 1);
        let c = id[id.len() - 1];
        assert(id =~= pre.push(c));
        assert(spec_enc_all(id) == spec_enc_all(pre) + spec_enc(c));
        lemma_pieces_styled(pre);
        lemma_pieces_ok(pre);
        lemma_pieces_push(pre, c);
        let before = spec_pieces(pre);
        if !spec_printable(c) {
            lemma_styled_push(before, (spec_escape(c), true, seq![c]));
        } else if before.len() > 0 && !before[before.len() - 1].1 {
            let k = before.len() - 1;
            let last = before[k];
            let run = last.2.push(c);
            let bd = before.drop_last();
            assert(spec_piece_ok(last));
            assert(before =~= bd.push(last));
            assert(spec_pieces(id) =~= bd.push((run, false, run)));
            lemma_styled_push(bd, last);
            lemma_styled_push(bd, (run, false, run));
            assert(spec_tag(run, false) =~= spec_tag(last.2, false) + seq![(c, false)]);
            assert(spec_styled(bd) + spec_tag(run, false) =~= (spec_styled(bd) + spec_tag(
                last.2,
                false,
            )) + seq![(c, false)]);
        } else {
            lemma_styled_push(before, (seq![c], false, seq![c]));
            assert(spec_tag(seq![c], false) =~= seq![(c, false)]);
        }
    }
}

/// Drawing an identifier cut in two draws its parts in turn.
proof fn lemma_enc_all_join(a: Seq<char>, b: Seq<char>)
    ensures
        spec_enc_all(a + b) == spec_enc_all(a) + spec_enc_all(b),
    decreases b.len(),
{
    if b.len() == 0 {
        assert(a + b =~= a);
        assert(spec_enc_all(b) == Seq::<(char, bool)>::empty());
        assert(spec_enc_all(a) + spec_enc_all(b) =~= spec_enc_all(a));
    } else {
        let b2 = b.subrange(0, b.len() - 1);
        let y = b[b.len() - 1];
        lemma_enc_all_join(a, b2);
        assert((a + b).subrange(0, (a + b).len() - 1) =~= a + b2);
        assert((a + b)[(a + b).len() - 1] == y);
        assert(spec_enc_all(a + b) == spec_enc_all(a + b2) + spec_enc(y));
        assert(spec_enc_all(b) == spec_enc_all(b2) + spec_enc(y));
        assert((spec_enc_all(a) + spec_enc_all(b2)) + spec_enc(y) =~= spec_enc_all(a) + (
        spec_enc_all(b2) + spec_enc(y)));
    }
}

/// Two identifiers that draw as the same characters in the same styles are
/// one: a character's drawing is found at the end of the drawn text, since
/// an escape's `U` appears nowhere else in it.
proof fn lemma_enc_all_injective(a: Seq<char>, b: Seq<char>)
    requires
        spec_enc_all(a) == spec_enc_all(b),
    ensures
        a == b,
    decreases a.len(),
{
    if a.len() == 0 || b.len() == 0 {
        if a.len() > 0 {
            lemma_enc(a[a.len() - 1]);
            assert(spec_enc_all(b) == Seq::<(char, bool)>::empty());
        } else if b.len() > 0 {
            lemma_enc(b[b.len() - 1]);
            assert(spec_enc_all(a) == Seq::<(char, bool)>::empty());
        }
        assert(a =~= b);
    } else {
        let a2 = a.subrange(0, a.len() - 1);
        let x = a[a.len() - 1];
        let b2 = b.subrange(0, b.len() - 1);
        let y = b[b.len() - 1];
        let pa = spec_enc_all(a2);
        let pb = spec_enc_all(b2);
        let ex = spec_enc(x);
        let ey = spec_enc(y);
        lemma_enc(x);
        lemma_enc(y);
        assert(spec_enc_all(a) == pa + ex);
        assert(spec_enc_all(b) == pb + ey);
        let s = pa + ex;
        assert(s == pb + ey);
        let len = s.len();
        let lx = ex.len();
        let ly = ey.len();
        assert(s[len - 1] == ex[lx - 1]);
        assert((pb + ey)[len - 1] == ey[ly - 1]);
        if spec_printable(x) != spec_printable(y) {
            if spec_printable(x) {
                assert(ex[lx - 1] == (x, false));
                assert(ey[ly - 1] == (spec_escape(y)[ly - 1], true));
            } else {
                assert(ey[ly - 1] == (y, false));
                assert(ex[lx - 1] == (spec_escape(x)[lx - 1], true));
            }
            assert(false);
        }
        if lx < ly {
            assert(s[len - lx] == ex[0]);
            assert((pb + ey)[len - lx] == ey[ly - lx]);
            assert(false);
        }
        if ly < lx {
            assert(s[len - ly] == ex[lx - ly]);
            assert((pb + ey)[len - ly] == ey[0]);
            assert(false);
        }
        assert(pa =~= s.subrange(0, pa.len() as int));
        assert(pb =~= (pb + ey).subrange(0, pb.len() as int));
        assert(ex =~= s.subrange(pa.len() as int, len as int));
        assert(ey =~= (pb + ey).subrange(pb.len() as int, len as int));
        assert(pa == pb);
        assert(ex == ey);
        if spec_printable(x) {
            assert(ex[0] == (x, false));
            assert(ey[0] == (y, false));
        } else {
            let e1 = spec_escape(x);
            let e2 = spec_escape(y);
            assert forall|k: int| 0 <= k < e1.len() implies (#[trigger] e1[k]) == e2[k] by {
                assert(ex[k] == (e1[k], true));
                assert(ey[k] == (e2[k], true));
            }
            assert(e1 =~= e2);
            lemma_escape(x);
            lemma_escape(y);
            assert((x as u32) == (y as u32));
        }
        assert(x == y);
        lemma_enc_all_injective(a2, b2);
        assert(a =~= a2.push(x));
        assert(b =~= b2.push(y));
    }
}

/// IE-6, in values: the escapes of the design's examples and of the edges of
/// each width. `U+0000`, the first code point, is all zeros; a tab is
/// `U+0009`; `U+001F` is the last control below the space, and DEL is
/// `U+007F` (D130); `U+0080` is the first character above ASCII; `U+00E9`
/// has its leading zeros and a letter digit in uppercase; `U+FFFF` and
/// `U+10000` are the last of four digits and the first of five; `U+FFFFF` and
/// `U+100000` the last of five and the first of six; `U+10FFFF` the last code
/// point.
pub proof fn lemma_ie6_escapes_in_values()
    ensures
        spec_escape('\u{0}') == seq!['U', '+', '0', '0', '0', '0'],
        spec_escape('\t') == seq!['U', '+', '0', '0', '0', '9'],
        spec_escape('\u{1F}') == seq!['U', '+', '0', '0', '1', 'F'],
        spec_escape('\u{7F}') == seq!['U', '+', '0', '0', '7', 'F'],
        spec_escape('\u{80}') == seq!['U', '+', '0', '0', '8', '0'],
        spec_escape('\u{E9}') == seq!['U', '+', '0', '0', 'E', '9'],
        spec_escape('\u{430}') == seq!['U', '+', '0', '4', '3', '0'],
        spec_escape('\u{43E}') == seq!['U', '+', '0', '4', '3', 'E'],
        spec_escape('\u{FFFF}') == seq!['U', '+', 'F', 'F', 'F', 'F'],
        spec_escape('\u{10000}') == seq!['U', '+', '1', '0', '0', '0', '0'],
        spec_escape('\u{1F600}') == seq!['U', '+', '1', 'F', '6', '0', '0'],
        spec_escape('\u{FFFFF}') == seq!['U', '+', 'F', 'F', 'F', 'F', 'F'],
        spec_escape('\u{100000}') == seq!['U', '+', '1', '0', '0', '0', '0', '0'],
        spec_escape('\u{10FFFF}') == seq!['U', '+', '1', '0', 'F', 'F', 'F', 'F'],
{
    reveal_with_fuel(spec_hex_digits, 7);
    lemma_digits();
}

/// IE-3, in values: the reader of a drawn escape. `U+0430` reads as `а` and
/// `U+1F600` as its emoji; a lowercase digit, a missing `+`, no digits at
/// all or a stray letter read as nothing; and the reader takes extra leading
/// zeros, which IE-6 forbids in what is drawn, so that the two are stated
/// apart.
pub proof fn lemma_ie3_reading_in_values()
    ensures
        spec_hex_value(seq!['0', '4', '3', '0']) == 0x430,
        spec_hex_value(seq!['1', '0', 'F', 'F', 'F', 'F']) == 0x10FFFF,
        spec_decodes_to(seq!['U', '+', '0', '4', '3', '0'], '\u{430}'),
        spec_decodes_to(seq!['U', '+', '1', 'F', '6', '0', '0'], '\u{1F600}'),
        spec_decodes_to(seq!['U', '+', '0', '1', 'F', '6', '0', '0'], '\u{1F600}'),
        !spec_decodes_to(seq!['U', '+', '0', '4', '3', '0'], '\u{431}'),
        !spec_decodes_to(seq!['U', '+', '0', '0', 'e', '9'], '\u{E9}'),
        !spec_decodes_to(seq!['U', '0', '0', 'E', '9'], '\u{E9}'),
        !spec_decodes_to(seq!['U', '+'], '\u{0}'),
        !spec_decodes_to(seq!['U', '+', '0', '0', 'G', '9'], '\u{E9}'),
{
    let e = Seq::<char>::empty();
    assert(spec_hex_value(e) == 0);
    // 0430
    let a1 = e.push('0');
    let a2 = a1.push('4');
    let a3 = a2.push('3');
    let a4 = a3.push('0');
    lemma_hex_value_push(e, '0');
    lemma_hex_value_push(a1, '4');
    lemma_hex_value_push(a2, '3');
    lemma_hex_value_push(a3, '0');
    assert(seq!['0', '4', '3', '0'] =~= a4);
    assert(spec_hex_value(a4) == 0x430);
    // 10FFFF
    let b1 = e.push('1');
    let b2 = b1.push('0');
    let b3 = b2.push('F');
    let b4 = b3.push('F');
    let b5 = b4.push('F');
    let b6 = b5.push('F');
    lemma_hex_value_push(e, '1');
    lemma_hex_value_push(b1, '0');
    lemma_hex_value_push(b2, 'F');
    lemma_hex_value_push(b3, 'F');
    lemma_hex_value_push(b4, 'F');
    lemma_hex_value_push(b5, 'F');
    assert(seq!['1', '0', 'F', 'F', 'F', 'F'] =~= b6);
    assert(spec_hex_value(b6) == 0x10FFFF);
    // 1F600
    let c2 = b1.push('F');
    let c3 = c2.push('6');
    let c4 = c3.push('0');
    let c5 = c4.push('0');
    lemma_hex_value_push(b1, 'F');
    lemma_hex_value_push(c2, '6');
    lemma_hex_value_push(c3, '0');
    lemma_hex_value_push(c4, '0');
    assert(spec_hex_value(c5) == 0x1F600);
    // 01F600
    let d2 = a1.push('1');
    let d3 = d2.push('F');
    let d4 = d3.push('6');
    let d5 = d4.push('0');
    let d6 = d5.push('0');
    lemma_hex_value_push(a1, '1');
    lemma_hex_value_push(d2, 'F');
    lemma_hex_value_push(d3, '6');
    lemma_hex_value_push(d4, '0');
    lemma_hex_value_push(d5, '0');
    assert(spec_hex_value(d6) == 0x1F600);
    // U+0430, read as `а` and not as the next character.
    let u1 = seq!['U', '+', '0', '4', '3', '0'];
    assert(u1.subrange(2, 6) =~= a4);
    assert forall|k: int| 2 <= k < u1.len() implies spec_upper_hex(#[trigger] u1[k]) by {
        if k == 2 {
        } else if k == 3 {
        } else if k == 4 {
        } else {
            assert(k == 5);
        }
    }
    // U+1F600.
    let u2 = seq!['U', '+', '1', 'F', '6', '0', '0'];
    assert(u2.subrange(2, 7) =~= c5);
    assert forall|k: int| 2 <= k < u2.len() implies spec_upper_hex(#[trigger] u2[k]) by {
        if k == 2 {
        } else if k == 3 {
        } else if k == 4 {
        } else if k == 5 {
        } else {
            assert(k == 6);
        }
    }
    // U+01F600, with a leading zero.
    let u3 = seq!['U', '+', '0', '1', 'F', '6', '0', '0'];
    assert(u3.subrange(2, 8) =~= d6);
    assert forall|k: int| 2 <= k < u3.len() implies spec_upper_hex(#[trigger] u3[k]) by {
        if k == 2 {
        } else if k == 3 {
        } else if k == 4 {
        } else if k == 5 {
        } else if k == 6 {
        } else {
            assert(k == 7);
        }
    }
    // What reads as nothing.
    let n1 = seq!['U', '+', '0', '0', 'e', '9'];
    assert(n1[4] == 'e');
    assert(!spec_upper_hex(n1[4]));
    let n2 = seq!['U', '0', '0', 'E', '9'];
    assert(n2[1] == '0');
    let n3 = seq!['U', '+', '0', '0', 'G', '9'];
    assert(n3[4] == 'G');
    assert(!spec_upper_hex(n3[4]));
}

/// IE-3, in values: the reader of a control's escape (D130). `U+0000`, whose
/// digits are all zeros, reads as NUL; `U+0009` as a tab and not as the
/// digit `9` or a space; `U+001F` as the last control below the space;
/// `U+007F` as DEL and not as the `~` before it.
pub proof fn lemma_ie3_controls_read_back()
    ensures
        spec_decodes_to(seq!['U', '+', '0', '0', '0', '0'], '\u{0}'),
        spec_decodes_to(seq!['U', '+', '0', '0', '0', '9'], '\t'),
        !spec_decodes_to(seq!['U', '+', '0', '0', '0', '9'], '9'),
        !spec_decodes_to(seq!['U', '+', '0', '0', '0', '9'], ' '),
        spec_decodes_to(seq!['U', '+', '0', '0', '1', 'F'], '\u{1F}'),
        spec_decodes_to(seq!['U', '+', '0', '0', '7', 'F'], '\u{7F}'),
        !spec_decodes_to(seq!['U', '+', '0', '0', '7', 'F'], '~'),
{
}

/// IE-2, IE-4, IE-5, in values: the pieces of some identifiers. The empty
/// identifier has none. `@alice:example.org`, and the space (`0x20`), the
/// tilde (`0x7E`) and a backslash among letters, are one plain piece: they
/// are printable ASCII. DEL and a tab among letters are escaped one each,
/// and the plain runs between them stay as they are (D130). NUL and `0x1F`
/// side by side are two escapes, and the space after them a plain piece.
/// `#rооm:x`, with two Cyrillic `о`, is the plain `#r`, two escapes (not one
/// for both) and the plain `m:x`. An identifier that starts and ends outside
/// ASCII has escapes at both ends.
pub proof fn lemma_ie5_pieces_in_values()
    ensures
        spec_pieces(Seq::<char>::empty()) == Seq::<(Seq<char>, bool, Seq<char>)>::empty(),
        spec_pieces(seq!['@', 'a', ':', 'b']) == seq![
            (seq!['@', 'a', ':', 'b'], false, seq!['@', 'a', ':', 'b']),
        ],
        spec_pieces(seq!['a', ' ', '~', '\\', 'b']) == seq![
            (seq!['a', ' ', '~', '\\', 'b'], false, seq!['a', ' ', '~', '\\', 'b']),
        ],
        spec_pieces(seq!['a', '\u{7F}', '\\', '\t', 'b']) == seq![
            (seq!['a'], false, seq!['a']),
            (seq!['U', '+', '0', '0', '7', 'F'], true, seq!['\u{7F}']),
            (seq!['\\'], false, seq!['\\']),
            (seq!['U', '+', '0', '0', '0', '9'], true, seq!['\t']),
            (seq!['b'], false, seq!['b']),
        ],
        spec_pieces(seq!['\u{0}', '\u{1F}', ' ']) == seq![
            (seq!['U', '+', '0', '0', '0', '0'], true, seq!['\u{0}']),
            (seq!['U', '+', '0', '0', '1', 'F'], true, seq!['\u{1F}']),
            (seq![' '], false, seq![' ']),
        ],
        spec_pieces(seq!['#', 'r', '\u{43E}', '\u{43E}', 'm', ':', 'x']) == seq![
            (seq!['#', 'r'], false, seq!['#', 'r']),
            (seq!['U', '+', '0', '4', '3', 'E'], true, seq!['\u{43E}']),
            (seq!['U', '+', '0', '4', '3', 'E'], true, seq!['\u{43E}']),
            (seq!['m', ':', 'x'], false, seq!['m', ':', 'x']),
        ],
        spec_pieces(seq!['\u{80}', 'a', '\u{10FFFF}']) == seq![
            (seq!['U', '+', '0', '0', '8', '0'], true, seq!['\u{80}']),
            (seq!['a'], false, seq!['a']),
            (seq!['U', '+', '1', '0', 'F', 'F', 'F', 'F'], true, seq!['\u{10FFFF}']),
        ],
{
}

/// IE-3, as a relation: two identifiers whose pieces are drawn as the same
/// characters in the same styles, piece by piece, are the same identifier.
/// An identifier that holds `о` draws an escape where the ASCII one draws
/// `o`, and one that spells `U+043E` in ASCII draws it plain where the other
/// draws an escape; one that holds a tab draws `U+0009` in the escape's style
/// where one that holds a space or nothing draws otherwise. Of glyphs it says
/// nothing: by IE-1 every drawn character is printable ASCII, whose glyphs
/// D123's font check covers.
pub proof fn lemma_ie3_what_is_drawn_tells_the_identifier(a: Seq<char>, b: Seq<char>)
    requires
        spec_seen(spec_pieces(a)) == spec_seen(spec_pieces(b)),
    ensures
        a == b,
{
    let pa = spec_pieces(a);
    let pb = spec_pieces(b);
    lemma_pieces_ok(a);
    lemma_pieces_ok(b);
    lemma_pieces_join(a);
    lemma_pieces_join(b);
    assert(spec_seen(pa).len() == pa.len());
    assert(spec_seen(pb).len() == pb.len());
    assert forall|i: int| 0 <= i < pa.len() implies (#[trigger] pa[i]).2 == pb[i].2 by {
        assert(spec_seen(pa)[i] == spec_seen(pb)[i]);
        assert(spec_piece_ok(pa[i]));
        assert(spec_piece_ok(pb[i]));
        if pa[i].1 {
            let x = pa[i].2[0];
            let y = pb[i].2[0];
            lemma_escape(x);
            lemma_escape(y);
            assert(spec_escape(x) == spec_escape(y));
            assert((x as u32) == (y as u32));
            assert(pa[i].2 =~= pb[i].2);
        }
    }
    assert(spec_origs(pa) =~= spec_origs(pb));
}

/// IE-3, as the reader sees it: two identifiers drawn as the same characters
/// in the same styles are the same identifier, with no piece boundaries to
/// go by. A tinted run splits into escapes one way only, since every escape
/// starts with `U`, which is no hexadecimal digit, so two escapes side by
/// side need no mark between them.
pub proof fn lemma_ie3_styled_text_tells_the_identifier(a: Seq<char>, b: Seq<char>)
    requires
        spec_styled(spec_pieces(a)) == spec_styled(spec_pieces(b)),
    ensures
        a == b,
{
    lemma_pieces_styled(a);
    lemma_pieces_styled(b);
    lemma_enc_all_injective(a, b);
}

/// IE-3, in parts: an identifier cut between two characters draws as its two
/// parts drawn one after the other, so the shell may draw a user ID's
/// localpart and server name apart.
pub proof fn lemma_ie3_styled_text_joins(a: Seq<char>, b: Seq<char>)
    ensures
        spec_styled(spec_pieces(a + b)) == spec_styled(spec_pieces(a)) + spec_styled(
            spec_pieces(b),
        ),
{
    lemma_pieces_styled(a);
    lemma_pieces_styled(b);
    lemma_pieces_styled(a + b);
    lemma_enc_all_join(a, b);
}

/// IE-1, IE-3, in values: what a reader sees, character by character, with
/// each character's style (`true` for the escape's). A tab between letters
/// draws as `U+0009` in the escape's style between the plain letters; DEL
/// then NUL draw as one tinted run, `U+007FU+0000`, that splits at its
/// second `U`; the space and the tilde draw as themselves, plain (D130).
pub proof fn lemma_ie3_styled_text_in_values()
    ensures
        spec_styled(spec_pieces(seq!['a', '\t', 'b'])) == seq![
            ('a', false),
            ('U', true),
            ('+', true),
            ('0', true),
            ('0', true),
            ('0', true),
            ('9', true),
            ('b', false),
        ],
        spec_styled(spec_pieces(seq!['\u{7F}', '\u{0}'])) == seq![
            ('U', true),
            ('+', true),
            ('0', true),
            ('0', true),
            ('7', true),
            ('F', true),
            ('U', true),
            ('+', true),
            ('0', true),
            ('0', true),
            ('0', true),
            ('0', true),
        ],
        spec_styled(spec_pieces(seq![' ', '~'])) == seq![(' ', false), ('~', false)],
{
}

} // verus!
