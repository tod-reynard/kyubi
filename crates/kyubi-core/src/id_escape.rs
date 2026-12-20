// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! How a Matrix identifier is drawn: component 48 of
//! [verification.md](../../../docs/verification.md), properties IE-1 to IE-7
//! (D123, D124, Q397).
//!
//! Every identifier the window draws as text (a user ID, a room alias or room
//! ID, a server name) is drawn in the monospace face (D123). A character of it
//! outside ASCII, a code point above `0x7F`, is drawn escaped, as `U+` and its
//! code point in uppercase hexadecimal of four to six digits (`U+0430`,
//! `U+1F600`), in the escape's style, with a tooltip that shows the original,
//! so that a Cyrillic `о` or another look-alike cannot pass for ASCII (D124).
//! ASCII characters, controls and the backslash among them, are drawn as they
//! are.
//!
//! [`escape_identifier`] splits an identifier into [`Piece`]s: a plain piece is
//! a longest run of ASCII characters, drawn as it is, and an escaped piece is
//! one character outside ASCII. The answer is a list of pieces and not one
//! string because no string can be all three of: ASCII, the identifier itself
//! when the identifier is ASCII, and readable back into the identifier. An
//! identifier that holds `о` and the ASCII identifier that spells its escape
//! would draw alike. The escape's style tells them apart, and the pieces
//! carry it.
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
    /// The text drawn for the piece, in the monospace face: ASCII only. For a
    /// plain piece, the identifier's own text; for an escaped one, `U+` and
    /// the hexadecimal code point.
    pub drawn: String,
    /// Whether the piece is an escape, which the shell draws in the escape's
    /// style and gives a tooltip that shows `original`.
    pub escaped: bool,
    /// The text of the identifier the piece stands for: a run of ASCII
    /// characters, or one character above `0x7F`.
    pub original: String,
}

/// IE-1, IE-5. Whether a character is ASCII: its code point is below `0x80`.
pub open spec fn spec_ascii(c: char) -> bool {
    (c as u32) < 0x80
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
/// zero (`U+0430`, `U+1F600`, `U+10FFFF`).
pub closed spec fn spec_escape(c: char) -> Seq<char> {
    seq!['U', '+'] + spec_hex_digits(c as u32 as nat, spec_width(c as u32 as nat))
}

/// IE-2 to IE-6. The pieces of an identifier, each as its drawn text, whether
/// it is an escape and the text it stands for: each character outside ASCII
/// is an escaped piece of its own, drawn as its escape, and each longest run
/// of ASCII characters between them a plain piece, drawn as it is. Read from
/// the end: the last character joins the plain piece before it when it is
/// ASCII and that piece is plain, and starts a piece of its own otherwise.
pub closed spec fn spec_pieces(id: Seq<char>) -> Seq<(Seq<char>, bool, Seq<char>)>
    decreases id.len(),
{
    if id.len() == 0 {
        Seq::empty()
    } else {
        let before = spec_pieces(id.subrange(0, id.len() - 1));
        let c = id[id.len() - 1];
        if !spec_ascii(c) {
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

/// Splits an identifier into the pieces it is drawn as (D124).
///
/// - IE-1: every character of every piece's drawn text is ASCII.
/// - IE-2: the texts the pieces stand for, joined in order, are the
///   identifier: nothing is dropped, added, doubled or moved.
/// - IE-3: a plain piece is drawn as the text it stands for, and an escaped
///   piece's drawn text reads back as its one character; with IE-2, the
///   identifier can be read back from what is drawn and which pieces are
///   escapes.
/// - IE-4: an identifier of ASCII characters alone is drawn as it is: no
///   pieces for the empty identifier, one plain piece otherwise.
/// - IE-5: a piece is an escape exactly when it stands for one character
///   above `0x7F`; a plain piece stands for one or more ASCII characters and
///   no two plain pieces are next to each other, so the split is the only one
///   these rules allow.
/// - IE-6: an escape is drawn `U+` and the code point in uppercase
///   hexadecimal, four digits with leading zeros below `0x10000` and
///   otherwise five or six without a leading zero.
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
        // IE-1. Every drawn character is ASCII.
        forall|i: int, k: int|
            0 <= i < pieces@.len() && 0 <= k < pieces@[i].drawn@.len() ==> ((
            #[trigger] pieces@[i].drawn@[k]) as u32) < 0x80,
        // IE-2. The originals, joined, are the identifier.
        pieces@.map_values(|p: Piece| p.original@).flatten() == id@,
        // IE-3, IE-5, IE-6. Each piece.
        forall|i: int|
            0 <= i < pieces@.len() ==> {
                let p = #[trigger] pieces@[i];
                // IE-5. An escape exactly for one character above 0x7F.
                &&& (p.escaped <==> (p.original@.len() == 1 && (p.original@[0] as u32)
                    > 0x7F))
                // IE-5. A plain piece is a non-empty run of ASCII.
                &&& (!p.escaped ==> p.original@.len() > 0)
                &&& (!p.escaped ==> (forall|k: int|
                    0 <= k < p.original@.len() ==> ((#[trigger] p.original@[k]) as u32)
                        < 0x80))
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
        // IE-4. ASCII alone is drawn as it is.
        (forall|k: int| 0 <= k < id@.len() ==> ((#[trigger] id@[k]) as u32) < 0x80) ==> {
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

/// IE-6, in values: the escapes of the design's examples and of the edges of
/// each width. `U+0080` is the first character escaped; `U+00E9` has its
/// leading zeros and a letter digit in uppercase; `U+FFFF` and `U+10000` are
/// the last of four digits and the first of five; `U+FFFFF` and `U+100000`
/// the last of five and the first of six; `U+10FFFF` the last code point.
pub proof fn lemma_ie6_escapes_in_values()
    ensures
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
}

/// IE-2, IE-4, IE-5, in values: the pieces of some identifiers. The empty
/// identifier has none. `@alice:example.org`, `0x7F`, a backslash and a tab
/// among ASCII are one plain piece. `#rооm:x`, with two Cyrillic `о`, is the
/// plain `#r`, two escapes (not one for both) and the plain `m:x`. An
/// identifier that starts and ends outside ASCII has escapes at both ends.
pub proof fn lemma_ie5_pieces_in_values()
    ensures
        spec_pieces(Seq::<char>::empty()) == Seq::<(Seq<char>, bool, Seq<char>)>::empty(),
        spec_pieces(seq!['@', 'a', ':', 'b']) == seq![
            (seq!['@', 'a', ':', 'b'], false, seq!['@', 'a', ':', 'b']),
        ],
        spec_pieces(seq!['a', '\u{7F}', '\\', '\t', 'b']) == seq![
            (seq!['a', '\u{7F}', '\\', '\t', 'b'], false, seq!['a', '\u{7F}', '\\', '\t', 'b']),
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
/// draws an escape. Of glyphs it says nothing: two ASCII texts that differ in
/// a control or DEL may look alike (Q398).
pub proof fn lemma_ie3_what_is_drawn_tells_the_identifier(a: Seq<char>, b: Seq<char>)
    requires
        spec_seen(spec_pieces(a)) == spec_seen(spec_pieces(b)),
    ensures
        a == b,
{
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
}

} // verus!
