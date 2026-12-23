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
    let mut pieces: Vec<Piece> = Vec::new();
    for c in it: id.chars()
        invariant
            it.seq() == id@,
            spec_view(pieces@) == spec_pieces(id@.subrange(0, it.index())),
    {
        let ghost done = id@.subrange(0, it.index());
        let ghost before = pieces@;
        proof {
            assert(c == id@[it.index()]);
            assert(id@.subrange(0, it.index() + 1) =~= done.push(c));
            lemma_pieces_push(done, c);
            lemma_pieces_ok(done);
        }
        if 0x20 <= (c as u32) && (c as u32) <= 0x7E {
            let last = pieces.pop();
            if let Some(p) = last {
                if p.escaped {
                    pieces.push(p);
                    let piece = plain(c);
                    proof {
                        assert(spec_view(before)[before.len() - 1].1);
                        assert(pieces@ =~= before);
                        assert(spec_view(pieces@.push(piece)) =~= spec_view(before).push(
                            (seq![c], false, seq![c]),
                        ));
                    }
                    pieces.push(piece);
                } else {
                    let ghost drawn = p.drawn@;
                    let ghost original = p.original@;
                    let mut run = p;
                    run.drawn.push(c);
                    run.original.push(c);
                    proof {
                        let k = before.len() - 1;
                        assert(spec_view(before)[k] == (drawn, false, original));
                        assert(spec_piece_ok(spec_view(before)[k]));
                        assert(drawn == original);
                        let grown = original.push(c);
                        assert(spec_view(pieces@.push(run)) =~= spec_view(before).update(
                            k,
                            (grown, false, grown),
                        ));
                    }
                    pieces.push(run);
                }
            } else {
                let piece = plain(c);
                proof {
                    assert(spec_view(pieces@.push(piece)) =~= spec_view(before).push(
                        (seq![c], false, seq![c]),
                    ));
                }
                pieces.push(piece);
            }
        } else {
            let piece = Piece { drawn: escape(c), escaped: true, original: one(c) };
            proof {
                assert(spec_view(pieces@.push(piece)) =~= spec_view(before).push(
                    (spec_escape(c), true, seq![c]),
                ));
            }
            pieces.push(piece);
        }
    }
    proof {
        assert(id@.subrange(0, id@.len() as int) =~= id@);
        let ps = spec_pieces(id@);
        lemma_pieces_ok(id@);
        lemma_pieces_join(id@);
        assert(spec_view(pieces@) == ps);
        assert forall|i: int| #![trigger pieces@[i]] 0 <= i < pieces@.len() implies {
            &&& pieces@[i].drawn@ == ps[i].0
            &&& pieces@[i].escaped == ps[i].1
            &&& pieces@[i].original@ == ps[i].2
            &&& spec_piece_ok(ps[i])
        } by {
            assert(spec_view(pieces@)[i] == ps[i]);
        }
        // IE-1.
        assert forall|i: int, k: int|
            0 <= i < pieces@.len() && 0 <= k < pieces@[i].drawn@.len() implies 0x20 <= ((
        #[trigger] pieces@[i].drawn@[k]) as u32) <= 0x7E by {
            if pieces@[i].escaped {
                lemma_escape(pieces@[i].original@[0]);
            } else {
                assert(spec_printable(ps[i].2[k]));
            }
        }
        // IE-2.
        assert(pieces@.map_values(|p: Piece| p.original@) =~= spec_origs(ps));
        // IE-3, IE-5, IE-6.
        assert forall|i: int| 0 <= i < pieces@.len() implies {
            let p = #[trigger] pieces@[i];
            &&& (p.escaped <==> (p.original@.len() == 1 && !(0x20 <= (p.original@[0] as u32)
                <= 0x7E)))
            &&& (!p.escaped ==> p.original@.len() > 0)
            &&& (!p.escaped ==> (forall|k: int|
                0 <= k < p.original@.len() ==> 0x20 <= ((#[trigger] p.original@[k]) as u32)
                    <= 0x7E))
            &&& (!p.escaped ==> p.drawn@ == p.original@)
            &&& (p.escaped ==> spec_decodes_to(p.drawn@, p.original@[0]))
            &&& (p.escaped ==> p.drawn@ == spec_escape(p.original@[0]))
            &&& (p.escaped ==> 6 <= p.drawn@.len() <= 8)
            &&& (p.escaped ==> p.drawn@[0] == 'U' && p.drawn@[1] == '+')
            &&& (p.escaped ==> (forall|k: int|
                2 <= k < p.drawn@.len() ==> ('0' <= #[trigger] p.drawn@[k] <= '9') || ('A'
                    <= p.drawn@[k] <= 'F')))
            &&& (p.escaped ==> (p.drawn@.len() == 6 || p.drawn@[2] != '0'))
        } by {
            if pieces@[i].escaped {
                lemma_escape(pieces@[i].original@[0]);
            }
        }
        // IE-5, runs are longest.
        assert forall|i: int| 0 <= i && i + 1 < pieces@.len() implies (
        #[trigger] pieces@[i]).escaped || pieces@[i + 1].escaped by {
            assert(spec_view(pieces@)[i + 1] == ps[i + 1]);
        }
        // IE-4.
        if forall|k: int| 0 <= k < id@.len() ==> 0x20 <= ((#[trigger] id@[k]) as u32) <= 0x7E {
            lemma_pieces_printable(id@);
        }
    }
    pieces
}

/// A text of one character.
fn one(c: char) -> (text: String)
    ensures
        text@ == seq![c],
{
    let mut text = String::new();
    text.push(c);
    text
}

/// A plain piece of one printable ASCII character.
fn plain(c: char) -> (piece: Piece)
    ensures
        piece.drawn@ == seq![c],
        !piece.escaped,
        piece.original@ == seq![c],
{
    Piece { drawn: one(c), escaped: false, original: one(c) }
}

/// The escape of a character (IE-6).
pub(crate) fn escape(c: char) -> (drawn: String)
    ensures
        drawn@ == spec_escape(c),
{
    let n = c as u32;
    let width: u32 = if n < 0x1_0000 {
        4
    } else if n < 0x10_0000 {
        5
    } else {
        6
    };
    let mut drawn = String::new();
    drawn.push('U');
    drawn.push('+');
    push_hex(&mut drawn, n, width);
    proof {
        assert(seq!['U', '+'] =~= Seq::<char>::empty().push('U').push('+'));
    }
    drawn
}

/// Appends the last `count` hexadecimal digits of `n`, most significant
/// first.
fn push_hex(drawn: &mut String, n: u32, count: u32)
    ensures
        final(drawn)@ == old(drawn)@ + spec_hex_digits(n as nat, count as nat),
    decreases count,
{
    if count > 0 {
        push_hex(drawn, n / 16, count - 1);
        drawn.push(digit(n % 16));
    }
}

/// The uppercase hexadecimal digit of a value below 16.
fn digit(d: u32) -> (c: char)
    requires
        d < 16,
    ensures
        c == spec_digit(d as nat),
{
    proof {
        lemma_digits();
    }
    match d {
        0 => '0',
        1 => '1',
        2 => '2',
        3 => '3',
        4 => '4',
        5 => '5',
        6 => '6',
        7 => '7',
        8 => '8',
        9 => '9',
        10 => 'A',
        11 => 'B',
        12 => 'C',
        13 => 'D',
        14 => 'E',
        _ => 'F',
    }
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
pub(crate) proof fn lemma_escape(c: char)
    ensures
        spec_escape(c).len() == 2 + spec_width(c as u32 as nat),
        6 <= spec_escape(c).len() <= 8,
        spec_escape(c)[0] == 'U',
        spec_escape(c)[1] == '+',
        forall|k: int|
            2 <= k < spec_escape(c).len() ==> spec_upper_hex(#[trigger] spec_escape(c)[k]),
        forall|k: int|
            0 <= k < spec_escape(c).len() ==> 0x20 <= ((#[trigger] spec_escape(c)[k]) as u32)
                <= 0x7E,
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
    assert forall|k: int| 0 <= k < e.len() implies 0x20 <= ((#[trigger] e[k]) as u32) <= 0x7E by {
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

/// Drawing one more character draws it after the others.
proof fn lemma_enc_all_push(s: Seq<char>, c: char)
    ensures
        spec_enc_all(s.push(c)) == spec_enc_all(s) + spec_enc(c),
{
    assert(s.push(c).subrange(0, s.len() as int) =~= s);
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

/// IE-6. How long an escape is, by its code point: what
/// [`crate::text_file`] counts a name by (TF-14, TF-19).
pub(crate) proof fn lemma_escape_length(c: char)
    ensures
        spec_escape(c).len() == if (c as u32) < 0x1_0000 {
            6int
        } else if (c as u32) < 0x10_0000 {
            7int
        } else {
            8int
        },
{
    lemma_escape(c);
}

/// IE-6, in values: further escapes, of the names of [`crate::text_file`]
/// (TF-19).
pub(crate) proof fn lemma_escapes_of_names_in_values()
    ensures
        spec_escape('\u{7}') == seq!['U', '+', '0', '0', '0', '7'],
        spec_escape('\u{ad}') == seq!['U', '+', '0', '0', 'A', 'D'],
        spec_escape('\u{202e}') == seq!['U', '+', '2', '0', '2', 'E'],
        spec_escape('\u{1d173}') == seq!['U', '+', '1', 'D', '1', '7', '3'],
        spec_escape('\u{e0100}') == seq!['U', '+', 'E', '0', '1', '0', '0'],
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
    lemma_ie6_escapes_in_values();
    lemma_escape('\u{0}');
    lemma_escape('\t');
    lemma_escape('\u{1F}');
    lemma_escape('\u{7F}');
    // The digits of `U+0009` read as 9, the tab's code point, and so not as
    // `9` (0x39) or the space (0x20); those of `U+007F` read as 0x7F and not
    // as `~` (0x7E).
    let tab = seq!['U', '+', '0', '0', '0', '9'];
    assert(spec_hex_value(tab.subrange(2, tab.len() as int)) == 9);
    let del = seq!['U', '+', '0', '0', '7', 'F'];
    assert(spec_hex_value(del.subrange(2, del.len() as int)) == 0x7F);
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
    lemma_ie6_escapes_in_values();
    let e = Seq::<char>::empty();
    let none = Seq::<(Seq<char>, bool, Seq<char>)>::empty();
    assert(spec_pieces(e) =~= none);
    // Printable ASCII alone.
    let id = seq!['@', 'a', ':', 'b'];
    assert forall|k: int| 0 <= k < id.len() implies spec_printable(#[trigger] id[k]) by {
        if k == 0 {
        } else if k == 1 {
        } else if k == 2 {
        } else {
            assert(k == 3);
        }
    }
    lemma_pieces_printable(id);
    let edges = seq!['a', ' ', '~', '\\', 'b'];
    assert forall|k: int| 0 <= k < edges.len() implies spec_printable(#[trigger] edges[k]) by {
        if k == 0 {
        } else if k == 1 {
        } else if k == 2 {
        } else if k == 3 {
        } else {
            assert(k == 4);
        }
    }
    lemma_pieces_printable(edges);
    // DEL and a tab among letters.
    let pa = (seq!['a'], false, seq!['a']);
    let edel = (spec_escape('\u{7F}'), true, seq!['\u{7F}']);
    let pbs = (seq!['\\'], false, seq!['\\']);
    let etab = (spec_escape('\t'), true, seq!['\t']);
    let pb = (seq!['b'], false, seq!['b']);
    let t1 = e.push('a');
    lemma_pieces_push(e, 'a');
    assert(spec_pieces(t1) == none.push(pa));
    let t2 = t1.push('\u{7F}');
    lemma_pieces_push(t1, '\u{7F}');
    assert(spec_pieces(t2) == none.push(pa).push(edel));
    let t3 = t2.push('\\');
    lemma_pieces_push(t2, '\\');
    assert(none.push(pa).push(edel)[1].1);
    assert(spec_pieces(t3) == none.push(pa).push(edel).push(pbs));
    let t4 = t3.push('\t');
    lemma_pieces_push(t3, '\t');
    assert(spec_pieces(t4) == none.push(pa).push(edel).push(pbs).push(etab));
    let t5 = t4.push('b');
    lemma_pieces_push(t4, 'b');
    assert(none.push(pa).push(edel).push(pbs).push(etab)[3].1);
    assert(spec_pieces(t5) == none.push(pa).push(edel).push(pbs).push(etab).push(pb));
    assert(seq!['a', '\u{7F}', '\\', '\t', 'b'] =~= t5);
    assert(none.push(pa).push(edel).push(pbs).push(etab).push(pb) =~= seq![
        (seq!['a'], false, seq!['a']),
        (seq!['U', '+', '0', '0', '7', 'F'], true, seq!['\u{7F}']),
        (seq!['\\'], false, seq!['\\']),
        (seq!['U', '+', '0', '0', '0', '9'], true, seq!['\t']),
        (seq!['b'], false, seq!['b']),
    ]);
    // NUL and 0x1F side by side, then a space.
    let enul = (spec_escape('\u{0}'), true, seq!['\u{0}']);
    let e1f = (spec_escape('\u{1F}'), true, seq!['\u{1F}']);
    let psp = (seq![' '], false, seq![' ']);
    let n1 = e.push('\u{0}');
    lemma_pieces_push(e, '\u{0}');
    assert(spec_pieces(n1) == none.push(enul));
    let n2 = n1.push('\u{1F}');
    lemma_pieces_push(n1, '\u{1F}');
    assert(spec_pieces(n2) == none.push(enul).push(e1f));
    let n3 = n2.push(' ');
    lemma_pieces_push(n2, ' ');
    assert(none.push(enul).push(e1f)[1].1);
    assert(spec_pieces(n3) == none.push(enul).push(e1f).push(psp));
    assert(seq!['\u{0}', '\u{1F}', ' '] =~= n3);
    assert(none.push(enul).push(e1f).push(psp) =~= seq![
        (seq!['U', '+', '0', '0', '0', '0'], true, seq!['\u{0}']),
        (seq!['U', '+', '0', '0', '1', 'F'], true, seq!['\u{1F}']),
        (seq![' '], false, seq![' ']),
    ]);
    // `#rооm:x`.
    let r = seq!['#', 'r'];
    assert forall|k: int| 0 <= k < r.len() implies spec_printable(#[trigger] r[k]) by {
        if k == 0 {
        } else {
            assert(k == 1);
        }
    }
    lemma_pieces_printable(r);
    let pr = seq![(r, false, r)];
    let eo = (spec_escape('\u{43E}'), true, seq!['\u{43E}']);
    let s3 = r.push('\u{43E}');
    lemma_pieces_push(r, '\u{43E}');
    assert(spec_pieces(s3) == pr.push(eo));
    let s4 = s3.push('\u{43E}');
    lemma_pieces_push(s3, '\u{43E}');
    assert(spec_pieces(s4) == pr.push(eo).push(eo));
    let m1 = (seq!['m'], false, seq!['m']);
    let p5 = pr.push(eo).push(eo).push(m1);
    let s5 = s4.push('m');
    lemma_pieces_push(s4, 'm');
    assert(spec_pieces(s5) == p5);
    let mc = seq!['m'].push(':');
    let p6 = p5.update(3, (mc, false, mc));
    let s6 = s5.push(':');
    lemma_pieces_push(s5, ':');
    assert(p5[3] == m1);
    assert(spec_pieces(s6) == p6);
    let mx = seq!['m', ':', 'x'];
    assert(mc.push('x') =~= mx);
    let p7 = p6.update(3, (mx, false, mx));
    let s7 = s6.push('x');
    lemma_pieces_push(s6, 'x');
    assert(p6[3] == (mc, false, mc));
    assert(spec_pieces(s7) == p7);
    assert(seq!['#', 'r', '\u{43E}', '\u{43E}', 'm', ':', 'x'] =~= s7);
    assert(p7 =~= seq![
        (seq!['#', 'r'], false, seq!['#', 'r']),
        (seq!['U', '+', '0', '4', '3', 'E'], true, seq!['\u{43E}']),
        (seq!['U', '+', '0', '4', '3', 'E'], true, seq!['\u{43E}']),
        (seq!['m', ':', 'x'], false, seq!['m', ':', 'x']),
    ]);
    // Escapes at both ends.
    let e80 = (spec_escape('\u{80}'), true, seq!['\u{80}']);
    let q1 = e.push('\u{80}');
    lemma_pieces_push(e, '\u{80}');
    assert(spec_pieces(q1) =~= seq![e80]);
    let qa = (seq!['a'], false, seq!['a']);
    let q2 = q1.push('a');
    lemma_pieces_push(q1, 'a');
    assert(spec_pieces(q2) == seq![e80].push(qa));
    let emax = (spec_escape('\u{10FFFF}'), true, seq!['\u{10FFFF}']);
    let q3 = q2.push('\u{10FFFF}');
    lemma_pieces_push(q2, '\u{10FFFF}');
    assert(spec_pieces(q3) == seq![e80].push(qa).push(emax));
    assert(seq!['\u{80}', 'a', '\u{10FFFF}'] =~= q3);
    assert(seq![e80].push(qa).push(emax) =~= seq![
        (seq!['U', '+', '0', '0', '8', '0'], true, seq!['\u{80}']),
        (seq!['a'], false, seq!['a']),
        (seq!['U', '+', '1', '0', 'F', 'F', 'F', 'F'], true, seq!['\u{10FFFF}']),
    ]);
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
    lemma_ie6_escapes_in_values();
    let e = Seq::<char>::empty();
    let none = Seq::<(char, bool)>::empty();
    assert(spec_enc_all(e) == none);
    let tab = spec_tag(spec_escape('\t'), true);
    assert(tab =~= seq![
        ('U', true),
        ('+', true),
        ('0', true),
        ('0', true),
        ('0', true),
        ('9', true),
    ]);
    let del = spec_tag(spec_escape('\u{7F}'), true);
    assert(del =~= seq![
        ('U', true),
        ('+', true),
        ('0', true),
        ('0', true),
        ('7', true),
        ('F', true),
    ]);
    let nul = spec_tag(spec_escape('\u{0}'), true);
    assert(nul =~= seq![
        ('U', true),
        ('+', true),
        ('0', true),
        ('0', true),
        ('0', true),
        ('0', true),
    ]);
    // `a`, a tab, `b`.
    let a1 = e.push('a');
    let a2 = a1.push('\t');
    let a3 = a2.push('b');
    lemma_enc_all_push(e, 'a');
    lemma_enc_all_push(a1, '\t');
    lemma_enc_all_push(a2, 'b');
    assert(spec_enc('a') == seq![('a', false)]);
    assert(spec_enc('\t') == tab);
    assert(spec_enc('b') == seq![('b', false)]);
    assert(seq!['a', '\t', 'b'] =~= a3);
    lemma_pieces_styled(a3);
    assert(spec_enc_all(a3) =~= seq![
        ('a', false),
        ('U', true),
        ('+', true),
        ('0', true),
        ('0', true),
        ('0', true),
        ('9', true),
        ('b', false),
    ]);
    // DEL, then NUL.
    let d1 = e.push('\u{7F}');
    let d2 = d1.push('\u{0}');
    lemma_enc_all_push(e, '\u{7F}');
    lemma_enc_all_push(d1, '\u{0}');
    assert(spec_enc('\u{7F}') == del);
    assert(spec_enc('\u{0}') == nul);
    assert(seq!['\u{7F}', '\u{0}'] =~= d2);
    lemma_pieces_styled(d2);
    assert(spec_enc_all(d2) =~= seq![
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
    ]);
    // The space and the tilde.
    let w1 = e.push(' ');
    let w2 = w1.push('~');
    lemma_enc_all_push(e, ' ');
    lemma_enc_all_push(w1, '~');
    assert(spec_enc(' ') == seq![(' ', false)]);
    assert(spec_enc('~') == seq![('~', false)]);
    assert(seq![' ', '~'] =~= w2);
    lemma_pieces_styled(w2);
    assert(spec_enc_all(w2) =~= seq![(' ', false), ('~', false)]);
}

} // verus!
