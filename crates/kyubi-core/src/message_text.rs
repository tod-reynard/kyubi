// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Where the web addresses stand in a message's text, which text of a
//! formatted body is looked through for them, and whether a text is only
//! emoji.
//!
//! Component 112 of [verification.md](../../../docs/verification.md),
//! properties MT-1 to MT-8 (D266).
//!
//! [`addresses`] takes the code points of one text and answers the stretches
//! of it that the shell draws as links. What must never happen is that a link
//! leads somewhere else than it reads, so a link's target is the text of its
//! stretch and nothing else: the contract says of the answer itself that no
//! character in a stretch ends an address (MT-3), and that what follows it up
//! to one that does is only what an address's end gives back to the sentence
//! (MT-4). [`looked_through`] says in which texts of a parsed body the shell
//! asks, and [`only_emoji`] whether a text is one to ten emoji and white space.
//!
//! The end rule is written twice, on purpose. The rule goes forward once, with
//! the number of brackets open (`spec_end`), and back over what is given back
//! (`spec_kept`), by D266's lists in D266's order (`spec_ends`, `spec_trails`).
//! The clauses count brackets (`spec_count`), and take the characters that an
//! address may hold and the marks of the sentence in the order of their codes
//! (`spec_holds`, `spec_sentence_mark`).
//!
//! Since D269 also where the `matrix:` URIs, user IDs and room aliases stand
//! that somebody typed as plain text ([`matrix_names`]), outside the web
//! addresses, and where each leads ([`name_target`]): MT-9 to MT-16.
use crate::emoji::{EmojiChar, EmojiPlatform, EmojiSetting, Face, Run, TextKind, emoji_runs};
#[cfg(verus_only)]
use crate::emoji::{spec_char, spec_char_faces, spec_expand, spec_platform, spec_total};
use crate::ids::{MatrixUri, RoomAlias, UserId};
#[cfg(verus_only)]
use crate::ids::{
    UriError, UriKind, UriModel, lemma_id12_the_two_forms_are_apart,
    lemma_id13_matrix_to_round_trip, room_alias_ok, spec_format_matrix_to, spec_parse_link,
    spec_parse_matrix_to, uri_model_ok, user_id_acceptable,
};
use crate::registry::same_text;
use crate::rich_text::HtmlToken;
use vstd::prelude::*;
#[cfg(verus_only)]
use vstd::utf8::encode_utf8;

verus! {

/// MT-7. The most emoji a text that is only emoji holds (D266, proposed).
pub const MOST_EMOJI: usize = 10;

/// MT-3, MT-7. Whether a code point is white space: Unicode's `White_Space`.
pub closed spec fn spec_white(code: u32) -> bool {
    ||| 0x09 <= code <= 0x0D
    ||| code == 0x20
    ||| code == 0x85
    ||| code == 0xA0
    ||| code == 0x1680
    ||| 0x2000 <= code <= 0x200A
    ||| code == 0x2028
    ||| code == 0x2029
    ||| code == 0x202F
    ||| code == 0x205F
    ||| code == 0x3000
}

/// MT-3. Whether a character ends an address wherever it stands:
///
/// - white space and control characters, `<`, `>`, `"`, the backtick, `{`, `}`,
///   `|`, the backslash and `^`;
/// - the characters that draw nothing, or nothing of their own: U+00AD, U+061C,
///   U+115F, U+1160, U+180E, U+200B to U+200F, U+202A to U+202E, U+2060 to
///   U+206F, U+2800, U+3164, U+FEFF, U+FFA0, U+FFF9 to U+FFFB and U+E0000 to
///   U+E0FFF;
/// - the punctuation of Japanese and Chinese text: U+3000 to U+303F, U+FF01 to
///   U+FF0F, U+FF1A to U+FF20, U+FF3B to U+FF40 and U+FF5B to U+FF65.
///
/// A `)` or `]` ends one or not by what stands before it (`spec_end`).
pub closed spec fn spec_ends(code: u32) -> bool {
    ||| spec_white(code)
    ||| code <= 0x1F
    ||| 0x7F <= code <= 0x9F
    ||| code == 0x3C
    ||| code == 0x3E
    ||| code == 0x22
    ||| code == 0x60
    ||| code == 0x7B
    ||| code == 0x7D
    ||| code == 0x7C
    ||| code == 0x5C
    ||| code == 0x5E
    ||| code == 0xAD
    ||| code == 0x61C
    ||| code == 0x115F
    ||| code == 0x1160
    ||| code == 0x180E
    ||| 0x200B <= code <= 0x200F
    ||| 0x202A <= code <= 0x202E
    ||| 0x2060 <= code <= 0x206F
    ||| code == 0x2800
    ||| code == 0x3164
    ||| code == 0xFEFF
    ||| code == 0xFFA0
    ||| 0xFFF9 <= code <= 0xFFFB
    ||| 0xE0000 <= code <= 0xE0FFF
    ||| 0x3000 <= code <= 0x303F
    ||| 0xFF01 <= code <= 0xFF0F
    ||| 0xFF1A <= code <= 0xFF20
    ||| 0xFF3B <= code <= 0xFF40
    ||| 0xFF5B <= code <= 0xFF65
}

/// MT-4. Whether a character belongs to the sentence and not to the address
/// when an address ends with it: `?`, `!`, `.`, `,`, `:`, `;`, `*`, `_`, `~`,
/// `'` and U+2026, and the quotation marks U+00AB, U+00BB, U+2018 to U+201F,
/// U+2039 and U+203A.
pub closed spec fn spec_trails(code: u32) -> bool {
    ||| code == 0x3F
    ||| code == 0x21
    ||| code == 0x2E
    ||| code == 0x2C
    ||| code == 0x3A
    ||| code == 0x3B
    ||| code == 0x2A
    ||| code == 0x5F
    ||| code == 0x7E
    ||| code == 0x27
    ||| code == 0x2026
    ||| code == 0xAB
    ||| code == 0xBB
    ||| 0x2018 <= code <= 0x201F
    ||| code == 0x2039
    ||| code == 0x203A
}

/// MT-2. Whether a code point is an ASCII letter or digit.
pub closed spec fn spec_letter_or_digit(code: u32) -> bool {
    ||| 0x30 <= code <= 0x39
    ||| 0x41 <= code <= 0x5A
    ||| 0x61 <= code <= 0x7A
}

/// MT-2. A code point with an ASCII capital letter made small, and every other
/// one unchanged.
pub closed spec fn spec_small(code: u32) -> u32 {
    if 0x41 <= code <= 0x5A {
        (code + 0x20) as u32
    } else {
        code
    }
}

/// MT-2. Whether `://` stands at `at`.
pub closed spec fn spec_slashes(text: Seq<u32>, at: int) -> bool {
    &&& 0 <= at
    &&& at + 3 <= text.len()
    &&& text[at] == 0x3A
    &&& text[at + 1] == 0x2F
    &&& text[at + 2] == 0x2F
}

/// MT-2. How many characters the scheme that stands at `at` has, with its
/// `://`: eight for `https://`, seven for `http://`, in any ASCII case, and 0
/// where neither stands.
pub closed spec fn spec_scheme(text: Seq<u32>, at: int) -> int {
    if 0 <= at && at + 4 <= text.len() && spec_small(text[at]) == 0x68 && spec_small(text[at + 1])
        == 0x74 && spec_small(text[at + 2]) == 0x74 && spec_small(text[at + 3]) == 0x70 {
        if at + 5 <= text.len() && spec_small(text[at + 4]) == 0x73 && spec_slashes(text, at + 5) {
            8
        } else if spec_slashes(text, at + 4) {
            7
        } else {
            0
        }
    } else {
        0
    }
}

/// MT-2. Whether a character may stand right after the scheme: an ASCII letter
/// or digit, or a character beyond ASCII that neither ends an address nor is
/// given back at its end. Without the last condition the `https://` of a
/// sentence that ends "with https://" and U+2026 would be a link to nothing.
pub closed spec fn spec_follows(code: u32) -> bool {
    ||| spec_letter_or_digit(code)
    ||| (code >= 0x80 && !spec_ends(code) && !spec_trails(code))
}

/// MT-2. Whether an address can start at `at`: a scheme stands there, a
/// character that may follow it stands right after it, and no ASCII letter or
/// digit right before it.
pub closed spec fn spec_start(text: Seq<u32>, at: int) -> bool {
    let after = at + spec_scheme(text, at);
    &&& spec_scheme(text, at) > 0
    &&& after < text.len()
    &&& spec_follows(text[after])
    &&& !(at > 0 && spec_letter_or_digit(text[at - 1]))
}

/// MT-3. What a character adds to the number of brackets open: 1 for `open`, -1
/// for `close`, and 0 for any other.
pub closed spec fn spec_turn(code: u32, open: u32, close: u32) -> int {
    if code == open {
        1
    } else if code == close {
        -1
    } else {
        0
    }
}

/// MT-3. The place at or after `at` where an address ends, or the text's length
/// when nothing ends it, with `round` of its `(` and `square` of its `[` open
/// before `at`: the first character that ends one wherever it stands, or the
/// first `)` or `]` with none of its kind open.
pub closed spec fn spec_end(text: Seq<u32>, at: int, round: int, square: int) -> int
    decreases text.len() - at,
{
    if at >= text.len() {
        text.len() as int
    } else if spec_ends(text[at]) || (text[at] == 0x29 && round <= 0) || (text[at] == 0x5D && square
        <= 0) {
        at
    } else {
        spec_end(
            text,
            at + 1,
            round + spec_turn(text[at], 0x28, 0x29),
            square + spec_turn(text[at], 0x5B, 0x5D),
        )
    }
}

/// MT-4. Where the address from `from` up to `to` ends once it has given back,
/// one by one, every last character that belongs to the sentence.
pub closed spec fn spec_kept(text: Seq<u32>, from: int, to: int) -> int
    decreases to - from,
{
    if to <= from {
        from
    } else if spec_trails(text[to - 1]) {
        spec_kept(text, from, to - 1)
    } else {
        to
    }
}

/// MT-3 and MT-4. The end of the address that starts at `at`: the place after
/// its last character. A scheme holds no bracket.
pub closed spec fn spec_to(text: Seq<u32>, at: int) -> int {
    spec_kept(text, at, spec_end(text, at + spec_scheme(text, at), 0, 0))
}

/// MT-5. The addresses that start before place `upto`, each as its start and
/// its end, scanning from the left: a place where an address can start begins
/// one unless it is inside the one before.
pub closed spec fn spec_found(text: Seq<u32>, upto: int) -> Seq<(int, int)>
    decreases upto,
{
    if upto <= 0 {
        Seq::empty()
    } else {
        let at = upto - 1;
        let found = spec_found(text, at);
        if spec_start(text, at) && (found.len() == 0 || found.last().1 <= at) {
            found.push((at, spec_to(text, at)))
        } else {
            found
        }
    }
}

/// MT-1 to MT-5. The addresses of a text, each as its start and its end.
pub closed spec fn spec_addresses(text: Seq<u32>) -> Seq<(int, int)> {
    spec_found(text, text.len() as int)
}

/// MT-3, a second time: whether an address may hold a character, by its code,
/// from the lowest to the highest. In ASCII these are the graphic characters
/// but `"`, `<`, `>`, the backslash, `^`, the backtick, `{`, `|` and `}`. It may
/// hold a `)` or `]` that closes one of its own (`spec_stops`).
pub closed spec fn spec_holds(code: u32) -> bool {
    ||| code == 0x21
    ||| 0x23 <= code <= 0x3B
    ||| code == 0x3D
    ||| 0x3F <= code <= 0x5B
    ||| code == 0x5D
    ||| code == 0x5F
    ||| 0x61 <= code <= 0x7A
    ||| code == 0x7E
    ||| 0xA1 <= code <= 0xAC
    ||| 0xAE <= code <= 0x61B
    ||| 0x61D <= code <= 0x115E
    ||| 0x1161 <= code <= 0x167F
    ||| 0x1681 <= code <= 0x180D
    ||| 0x180F <= code <= 0x1FFF
    ||| 0x2010 <= code <= 0x2027
    ||| 0x2030 <= code <= 0x205E
    ||| 0x2070 <= code <= 0x27FF
    ||| 0x2801 <= code <= 0x2FFF
    ||| 0x3040 <= code <= 0x3163
    ||| 0x3165 <= code <= 0xFEFE
    ||| code == 0xFF00
    ||| 0xFF10 <= code <= 0xFF19
    ||| 0xFF21 <= code <= 0xFF3A
    ||| 0xFF41 <= code <= 0xFF5A
    ||| 0xFF66 <= code <= 0xFF9F
    ||| 0xFFA1 <= code <= 0xFFF8
    ||| 0xFFFC <= code <= 0xDFFFF
    ||| 0xE1000 <= code
}

/// MT-4, a second time: whether a character that an address ends with goes back
/// to the sentence, by its code, from the lowest to the highest.
pub closed spec fn spec_sentence_mark(code: u32) -> bool {
    ||| code == 0x21
    ||| code == 0x27
    ||| code == 0x2A
    ||| code == 0x2C
    ||| code == 0x2E
    ||| 0x3A <= code <= 0x3B
    ||| code == 0x3F
    ||| code == 0x5F
    ||| code == 0x7E
    ||| code == 0xAB
    ||| code == 0xBB
    ||| 0x2018 <= code <= 0x201F
    ||| code == 0x2026
    ||| 0x2039 <= code <= 0x203A
}

/// MT-3, a second time: how many of the characters from `from` up to and
/// without `to` are `code`.
pub closed spec fn spec_count(text: Seq<u32>, code: u32, from: int, to: int) -> nat
    decreases to - from,
{
    if to <= from {
        0
    } else if text[to - 1] == code {
        spec_count(text, code, from, to - 1) + 1
    } else {
        spec_count(text, code, from, to - 1)
    }
}

/// MT-3, a second time: whether an address that starts at `from` cannot hold
/// the character at `at`: the text is over, no address holds the character, or
/// it is a `)` or `]` and there are not more of `(` or `[` than of it between.
pub closed spec fn spec_stops(text: Seq<u32>, from: int, at: int) -> bool {
    ||| at >= text.len()
    ||| !spec_holds(text[at])
    ||| (text[at] == 0x29 && spec_count(text, 0x28, from, at) <= spec_count(text, 0x29, from, at))
    ||| (text[at] == 0x5D && spec_count(text, 0x5B, from, at) <= spec_count(text, 0x5D, from, at))
}

/// MT-3 and MT-4, a second time: whether an address from `from` up to and
/// without `to` leaves out no character that belongs to it: only marks of the
/// sentence stand between `to` and a place where the address must stop.
pub closed spec fn spec_leaves_none_out(text: Seq<u32>, from: int, to: int) -> bool {
    exists|end: int|
        to <= end && #[trigger] spec_stops(text, from, end) && (forall|m: int|
            to <= m < end ==> spec_sentence_mark(#[trigger] text[m]))
}

/// MT-2, a second time: whether `//` stands at `at` with a character after it
/// that an address may start with.
pub closed spec fn spec_reads_on(text: Seq<u32>, at: int) -> bool {
    &&& at + 2 < text.len()
    &&& text[at] == 0x2F
    &&& text[at + 1] == 0x2F
    &&& {
        ||| 0x30 <= text[at + 2] <= 0x39
        ||| 0x41 <= text[at + 2] <= 0x5A
        ||| 0x61 <= text[at + 2] <= 0x7A
        ||| (0x80 <= text[at + 2] && spec_holds(text[at + 2]) && !spec_sentence_mark(text[at + 2]))
    }
}

/// MT-2, a second time, letter by letter in both cases: whether `http:` or
/// `https:` stands at `at` with `//` and a character after it that an address
/// may start with, and no ASCII letter or digit before it.
pub closed spec fn spec_reads_as_start(text: Seq<u32>, at: int) -> bool {
    &&& 0 <= at
    &&& at + 7 < text.len()
    &&& at > 0 ==> {
        &&& !(0x30 <= text[at - 1] <= 0x39)
        &&& !(0x41 <= text[at - 1] <= 0x5A)
        &&& !(0x61 <= text[at - 1] <= 0x7A)
    }
    &&& text[at] == 0x48 || text[at] == 0x68
    &&& text[at + 1] == 0x54 || text[at + 1] == 0x74
    &&& text[at + 2] == 0x54 || text[at + 2] == 0x74
    &&& text[at + 3] == 0x50 || text[at + 3] == 0x70
    &&& {
        ||| (text[at + 4] == 0x3A && spec_reads_on(text, at + 5))
        ||| ((text[at + 4] == 0x53 || text[at + 4] == 0x73) && text[at + 5] == 0x3A
            && spec_reads_on(text, at + 6))
    }
}

/// MT-6. Whether the text inside an element of this tag is not looked through:
/// `a`, `code` and `pre`. Tags are compared as the parser gives them, in lower
/// case.
pub closed spec fn spec_kept_out(tag: Seq<char>) -> bool {
    tag == "a"@ || tag == "code"@ || tag == "pre"@
}

/// MT-6. How many elements stand open before token `upto`, counted from the
/// outermost one that keeps its text out: 0 outside every such element. A
/// `Close` with no such element open changes nothing.
pub closed spec fn spec_inside(tokens: Seq<HtmlToken>, upto: int) -> nat
    decreases upto,
{
    if upto <= 0 || upto > tokens.len() {
        0
    } else {
        let before = spec_inside(tokens, upto - 1);
        match tokens[upto - 1] {
            HtmlToken::Open { tag, .. } => if before > 0 || spec_kept_out(tag@) {
                before + 1
            } else {
                0
            },
            HtmlToken::Close => if before > 0 {
                (before - 1) as nat
            } else {
                0
            },
            HtmlToken::Text(_) => before,
        }
    }
}

/// MT-6. Whether token `at` is a text that is looked through for addresses.
pub closed spec fn spec_looked(tokens: Seq<HtmlToken>, at: int) -> bool {
    tokens[at] is Text && spec_inside(tokens, at) == 0
}

/// MT-6, a second time: whether a token opens an element of the tag `tag`.
pub closed spec fn spec_opens(token: HtmlToken, tag: Seq<char>) -> bool {
    match token {
        HtmlToken::Open { tag: opened, .. } => opened@ == tag,
        _ => false,
    }
}

/// MT-6, a second time: how many more elements are opened than closed by the
/// tokens from `from` up to and without `to`. An element that token `from`
/// opens is still open before `to` while this has stayed above 0.
pub closed spec fn spec_balance(tokens: Seq<HtmlToken>, from: int, to: int) -> int
    decreases to - from,
{
    if to <= from {
        0
    } else {
        spec_balance(tokens, from, to - 1) + match tokens[to - 1] {
            HtmlToken::Open { .. } => 1int,
            HtmlToken::Close => -1int,
            HtmlToken::Text(_) => 0int,
        }
    }
}

/// MT-7. Whether the character at `at` is drawn as emoji in a message's text,
/// by component 50's rule (EP-3, EP-4). The setting and the platform choose
/// only among the emoji faces (`lemma_ep4_text_whatever_the_face`).
pub closed spec fn spec_drawn_as_emoji(text: Seq<EmojiChar>, at: int) -> bool {
    spec_char_faces(text, TextKind::Prose, EmojiSetting::System, spec_platform(true, true))[at]
        != Face::Text
}

/// MT-7. How many emoji start before place `upto`: grapheme clusters that are
/// drawn as emoji. The text's first character starts a cluster whatever its
/// flag says.
pub closed spec fn spec_emoji_count(text: Seq<EmojiChar>, upto: int) -> nat
    decreases upto,
{
    if upto <= 0 {
        0
    } else if (upto == 1 || text[upto - 1].starts_cluster) && spec_drawn_as_emoji(text, upto - 1) {
        spec_emoji_count(text, upto - 1) + 1
    } else {
        spec_emoji_count(text, upto - 1)
    }
}

/// MT-7. Whether a text is only emoji: one to ten of them, and every character
/// that is not drawn as emoji is white space.
pub closed spec fn spec_only_emoji(text: Seq<EmojiChar>) -> bool {
    &&& 1 <= spec_emoji_count(text, text.len() as int) <= MOST_EMOJI
    &&& forall|k: int|
        0 <= k < text.len() ==> spec_drawn_as_emoji(text, k) || spec_white(
            (#[trigger] text[k]).code,
        )
}

/// Where an address stands in a text.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Address {
    /// The place of its first character among the text's characters.
    pub from: usize,
    /// The place after its last character.
    pub to: usize,
}

/// The starts and ends of an answer, as numbers.
pub closed spec fn spec_places(found: Seq<Address>) -> Seq<(int, int)> {
    Seq::new(found.len(), |k: int| (found[k].from as int, found[k].to as int))
}

// What follows up to `addresses` is its exec helpers, each proved against the
// specification function it computes, and the proof's own specification
// functions and lemmas.
// MT-3. `spec_ends`.
fn ends(code: u32) -> (r: bool)
    ensures
        r == spec_ends(code),
{
    matches!(
        code,
        0..=0x20 | 0x22 | 0x3C | 0x3E | 0x5C | 0x5E | 0x60 | 0x7B..=0x7D | 0x7F..=0xA0 | 0xAD | 0x61C
            | 0x115F | 0x1160 | 0x1680 | 0x180E | 0x2000..=0x200F | 0x2028..=0x202F
            | 0x205F..=0x206F | 0x2800 | 0x3000..=0x303F | 0x3164 | 0xFEFF | 0xFF01..=0xFF0F
            | 0xFF1A..=0xFF20 | 0xFF3B..=0xFF40 | 0xFF5B..=0xFF65 | 0xFFA0 | 0xFFF9..=0xFFFB
            | 0xE0000..=0xE0FFF
    )
}

// MT-4. `spec_trails`.
fn trails(code: u32) -> (r: bool)
    ensures
        r == spec_trails(code),
{
    matches!(
        code,
        0x21 | 0x27 | 0x2A | 0x2C | 0x2E | 0x3A | 0x3B | 0x3F | 0x5F | 0x7E | 0xAB | 0xBB
            | 0x2018..=0x201F | 0x2026 | 0x2039 | 0x203A
    )
}

// MT-2. `spec_letter_or_digit`.
fn letter_or_digit(code: u32) -> (r: bool)
    ensures
        r == spec_letter_or_digit(code),
{
    matches!(code, 0x30..=0x39 | 0x41..=0x5A | 0x61..=0x7A)
}

// MT-2. `spec_small`.
fn small(code: u32) -> (r: u32)
    ensures
        r == spec_small(code),
{
    match code {
        0x41..=0x5A => code + 0x20,
        _ => code,
    }
}

// MT-2. `spec_slashes`, at a place with three characters from it on.
fn slashes(text: &[u32], at: usize) -> (r: bool)
    requires
        at + 3 <= text.len(),
    ensures
        r == spec_slashes(text@, at as int),
{
    text[at] == 0x3A && text[at + 1] == 0x2F && text[at + 2] == 0x2F
}

// MT-2. `spec_scheme`.
fn scheme_at(text: &[u32], at: usize) -> (count: usize)
    requires
        at < text.len(),
    ensures
        count == spec_scheme(text@, at as int),
        at + count <= text@.len(),
{
    let left = text.len() - at;
    if left < 7 || small(text[at]) != 0x68 || small(text[at + 1]) != 0x74 || small(text[at + 2])
        != 0x74 || small(text[at + 3]) != 0x70 {
        0
    } else if left >= 8 && small(text[at + 4]) == 0x73 && slashes(text, at + 5) {
        8
    } else if slashes(text, at + 4) {
        7
    } else {
        0
    }
}

// MT-2. `spec_start`, for the `scheme` characters that `scheme_at` answers.
fn starts_at(text: &[u32], at: usize, scheme: usize) -> (r: bool)
    requires
        at < text.len(),
        scheme == spec_scheme(text@, at as int),
        at + scheme <= text.len(),
    ensures
        r == spec_start(text@, at as int),
{
    if scheme == 0 || at + scheme >= text.len() {
        return false;
    }
    if at > 0 && letter_or_digit(text[at - 1]) {
        return false;
    }
    let after = text[at + scheme];
    letter_or_digit(after) || (after >= 0x80 && !ends(after) && !trails(after))
}

// MT-3. `spec_end` from `first` on, with no bracket open.
fn end_from(text: &[u32], first: usize) -> (end: usize)
    requires
        first <= text.len(),
    ensures
        end == spec_end(text@, first as int, 0, 0),
        first <= end <= text@.len(),
{
    let mut at = first;
    let mut round: usize = 0;
    let mut square: usize = 0;
    while at < text.len()
        invariant
            first <= at <= text@.len(),
            round <= at,
            square <= at,
            spec_end(text@, at as int, round as int, square as int) == spec_end(
                text@,
                first as int,
                0,
                0,
            ),
        decreases text@.len() - at,
    {
        let code = text[at];
        if ends(code) || (code == 0x29 && round == 0) || (code == 0x5D && square == 0) {
            return at;
        }
        if code == 0x28 {
            round += 1;
        } else if code == 0x29 {
            round -= 1;
        } else if code == 0x5B {
            square += 1;
        } else if code == 0x5D {
            square -= 1;
        }
        at += 1;
    }
    at
}

// MT-4. `spec_kept`.
fn kept(text: &[u32], from: usize, end: usize) -> (to: usize)
    requires
        from <= end <= text.len(),
    ensures
        to == spec_kept(text@, from as int, end as int),
        from <= to <= end,
{
    let mut to = end;
    while to > from && trails(text[to - 1])
        invariant
            from <= to <= end <= text@.len(),
            spec_kept(text@, from as int, to as int) == spec_kept(text@, from as int, end as int),
        decreases to,
    {
        to -= 1;
    }
    to
}

// MT-1 to MT-4. What the contract of `addresses` says of one address, in the
// words of the clauses.
spec fn spec_is_address(text: Seq<u32>, from: int, to: int) -> bool {
    &&& 0 <= from
    &&& from + 8 <= to <= text.len()
    &&& spec_reads_as_start(text, from)
    &&& forall|at: int| from <= at < to ==> !(#[trigger] spec_stops(text, from, at))
    &&& !spec_sentence_mark(text[to - 1])
    &&& exists|end: int|
        to <= end && #[trigger] spec_stops(text, from, end) && (forall|m: int|
            to <= m < end ==> spec_sentence_mark(#[trigger] text[m]))
}

// MT-3, MT-4. The two ways the characters are listed agree.
proof fn lemma_lists(code: u32)
    ensures
        spec_ends(code) == !spec_holds(code),
        spec_trails(code) == spec_sentence_mark(code),
{
}

// MT-2. The two ways a start is said agree.
proof fn lemma_start(text: Seq<u32>, at: int)
    ensures
        spec_start(text, at) == spec_reads_as_start(text, at),
{
    if 0 <= at && at + 7 < text.len() {
        lemma_lists(text[at + 7]);
        if at + 8 < text.len() {
            lemma_lists(text[at + 8]);
        }
    }
}

// MT-2, MT-3. A scheme is seven or eight characters, none of which ends an
// address and none a bracket.
proof fn lemma_scheme(text: Seq<u32>, at: int)
    requires
        spec_scheme(text, at) > 0,
    ensures
        0 <= at,
        7 <= spec_scheme(text, at) <= 8,
        at + spec_scheme(text, at) <= text.len(),
        forall|i: int|
            at <= i < at + spec_scheme(text, at) ==> {
                &&& spec_holds(#[trigger] text[i])
                &&& text[i] != 0x28 && text[i] != 0x29
                &&& text[i] != 0x5B && text[i] != 0x5D
            },
{
    assert forall|i: int| at <= i < at + spec_scheme(text, at) implies {
        &&& spec_holds(#[trigger] text[i])
        &&& text[i] != 0x28 && text[i] != 0x29
        &&& text[i] != 0x5B && text[i] != 0x5D
    } by {
        assert(i == at || i == at + 1 || i == at + 2 || i == at + 3 || i == at + 4 || i == at + 5
            || i == at + 6 || i == at + 7);
    }
}

// MT-3. A stretch without the character has none of it.
proof fn lemma_count_none(text: Seq<u32>, code: u32, from: int, to: int)
    requires
        forall|i: int| from <= i < to ==> #[trigger] text[i] != code,
    ensures
        spec_count(text, code, from, to) == 0,
    decreases to - from,
{
    if from < to {
        lemma_count_none(text, code, from, to - 1);
    }
}

// MT-3. The rule's end is the first place where an address that starts at
// `from` must stop: the number of brackets open is the difference of the two
// counts for as long as nothing has stopped the address.
proof fn lemma_end_stops(text: Seq<u32>, from: int, at: int, round: int, square: int)
    requires
        0 <= from <= at <= text.len(),
        round == spec_count(text, 0x28, from, at) - spec_count(text, 0x29, from, at),
        square == spec_count(text, 0x5B, from, at) - spec_count(text, 0x5D, from, at),
        forall|i: int| from <= i < at ==> !(#[trigger] spec_stops(text, from, i)),
    ensures
        at <= spec_end(text, at, round, square) <= text.len(),
        spec_stops(text, from, spec_end(text, at, round, square)),
        forall|i: int|
            from <= i < spec_end(text, at, round, square) ==> !(#[trigger] spec_stops(
                text,
                from,
                i,
            )),
    decreases text.len() - at,
{
    if at < text.len() {
        lemma_lists(text[at]);
        if !spec_stops(text, from, at) {
            lemma_end_stops(
                text,
                from,
                at + 1,
                round + spec_turn(text[at], 0x28, 0x29),
                square + spec_turn(text[at], 0x5B, 0x5D),
            );
        }
    }
}

// MT-4. The rule's walk back stops at the first character that stays, and
// everything after it goes back to the sentence.
proof fn lemma_kept(text: Seq<u32>, from: int, to: int)
    requires
        from <= to,
    ensures
        from <= spec_kept(text, from, to) <= to,
        spec_kept(text, from, to) > from ==> !spec_trails(text[spec_kept(text, from, to) - 1]),
        forall|m: int| spec_kept(text, from, to) <= m < to ==> spec_trails(#[trigger] text[m]),
    decreases to - from,
{
    if from < to && spec_trails(text[to - 1]) {
        lemma_kept(text, from, to - 1);
    }
}

// MT-1 to MT-4. From a place where an address can start to the rule's end is
// an address as the clauses say it.
proof fn lemma_address(text: Seq<u32>, at: int)
    requires
        spec_start(text, at),
    ensures
        spec_is_address(text, at, spec_to(text, at)),
{
    let first = at + spec_scheme(text, at);
    lemma_start(text, at);
    lemma_scheme(text, at);
    lemma_count_none(text, 0x28, at, first);
    lemma_count_none(text, 0x29, at, first);
    lemma_count_none(text, 0x5B, at, first);
    lemma_count_none(text, 0x5D, at, first);
    assert forall|i: int| at <= i < first implies !(#[trigger] spec_stops(text, at, i)) by {
        assert(spec_holds(text[i]));
    }
    lemma_end_stops(text, at, first, 0, 0);
    let end = spec_end(text, first, 0, 0);
    lemma_lists(text[first]);
    lemma_kept(text, at, end);
    let to = spec_kept(text, at, end);
    if to <= first {
        assert(spec_trails(text[first]));
    }
    lemma_lists(text[to - 1]);
    assert forall|m: int| to <= m < end implies spec_sentence_mark(#[trigger] text[m]) by {
        lemma_lists(text[m]);
    }
}

// MT-1. An address is longer than its scheme.
proof fn lemma_longer(text: Seq<u32>, at: int)
    requires
        spec_start(text, at),
    ensures
        at + 8 <= spec_to(text, at) <= text.len(),
{
    lemma_address(text, at);
}

// MT-1. What the rule's list up to place `upto` keeps of its entry `k`: an
// address where the rule has one.
proof fn lemma_entry(text: Seq<u32>, upto: int, k: int)
    requires
        0 <= k < spec_found(text, upto).len(),
    ensures
        0 <= spec_found(text, upto)[k].0 < upto,
        spec_start(text, spec_found(text, upto)[k].0),
        spec_found(text, upto)[k].1 == spec_to(text, spec_found(text, upto)[k].0),
    decreases upto,
{
    if upto > 0 && k < spec_found(text, upto - 1).len() {
        lemma_entry(text, upto - 1, k);
    }
}

// MT-1. Two entries of the rule's list are apart.
proof fn lemma_apart(text: Seq<u32>, upto: int, j: int, k: int)
    requires
        0 <= j < k < spec_found(text, upto).len(),
    ensures
        spec_found(text, upto)[j].1 <= spec_found(text, upto)[k].0,
    decreases upto,
{
    if upto > 0 {
        let before = spec_found(text, upto - 1);
        let last = before.len() - 1;
        if k <= last {
            lemma_apart(text, upto - 1, j, k);
        } else if j < last {
            lemma_apart(text, upto - 1, j, last);
            lemma_entry(text, upto - 1, last);
            lemma_longer(text, before[last].0);
        }
    }
}

// MT-5. The entry of the rule's list that holds a place where an address can
// start.
proof fn lemma_holds_start(text: Seq<u32>, upto: int, at: int) -> (k: int)
    requires
        0 <= at < upto,
        spec_start(text, at),
    ensures
        0 <= k < spec_found(text, upto).len(),
        spec_found(text, upto)[k].0 <= at < spec_found(text, upto)[k].1,
    decreases upto,
{
    if at < upto - 1 {
        lemma_holds_start(text, upto - 1, at)
    } else {
        let k = spec_found(text, upto).len() - 1;
        lemma_longer(text, at);
        if k >= 0 {
            lemma_entry(text, upto, k);
        }
        k
    }
}

// MT-5. Inside its last address the rule's list does not change.
proof fn lemma_found_inside(text: Seq<u32>, from: int, to: int)
    requires
        0 <= from <= to,
        spec_found(text, from).len() > 0,
        to <= spec_found(text, from).last().1,
    ensures
        spec_found(text, to) == spec_found(text, from),
    decreases to - from,
{
    if from < to {
        lemma_found_inside(text, from, to - 1);
    }
}

// MT-1 to MT-5. The clauses of `addresses` hold of the rule's list.
proof fn lemma_clauses(text: Seq<u32>, found: Seq<Address>)
    requires
        spec_places(found) == spec_addresses(text),
    ensures
        forall|k: int|
            0 <= k < found.len() ==> spec_is_address(
                text,
                (#[trigger] found[k]).from as int,
                found[k].to as int,
            ),
        forall|j: int, k: int|
            0 <= j < k < found.len() ==> (#[trigger] found[j]).to <= (#[trigger] found[k]).from,
        forall|at: int| #[trigger]
            spec_reads_as_start(text, at) ==> exists|k: int|
                0 <= k < found.len() && (#[trigger] found[k]).from <= at < found[k].to,
{
    let places = spec_places(found);
    let n = text.len() as int;
    assert forall|k: int| 0 <= k < found.len() implies spec_is_address(
        text,
        (#[trigger] found[k]).from as int,
        found[k].to as int,
    ) by {
        lemma_entry(text, n, k);
        lemma_address(text, places[k].0);
    }
    assert forall|j: int, k: int| 0 <= j < k < found.len() implies (#[trigger] found[j]).to <= (
    #[trigger] found[k]).from by {
        lemma_apart(text, n, j, k);
    }
    assert forall|at: int| #[trigger] spec_reads_as_start(text, at) implies exists|k: int|
        0 <= k < found.len() && (#[trigger] found[k]).from <= at < found[k].to by {
        lemma_start(text, at);
        let k = lemma_holds_start(text, n, at);
    }
}

// MT-1 to MT-5. `spec_addresses`.
fn scan(text: &[u32]) -> (found: Vec<Address>)
    ensures
        spec_places(found@) == spec_addresses(text@),
{
    // One pass from the left. After an address the scan goes on from its end:
    // what an address gives back is read once more, and holds no start.
    let mut found: Vec<Address> = Vec::new();
    let mut at: usize = 0;
    while at < text.len()
        invariant
            at <= text@.len(),
            spec_places(found@) == spec_found(text@, at as int),
            spec_places(found@).len() == 0 || spec_places(found@).last().1 <= at,
        decreases text@.len() - at,
    {
        let scheme = scheme_at(text, at);
        if starts_at(text, at, scheme) {
            let end = end_from(text, at + scheme);
            let to = kept(text, at, end);
            let ghost before = found@;
            found.push(Address { from: at, to });
            proof {
                lemma_longer(text@, at as int);
                assert(spec_places(found@) =~= spec_places(before).push((at as int, to as int)));
                lemma_found_inside(text@, at + 1, to as int);
            }
            at = to;
        } else {
            at += 1;
        }
    }
    found
}

/// Finds the web addresses in a text, given as its characters' code points in
/// order. The shell draws the characters of each stretch as a link whose target
/// is those same characters. Places count characters, not bytes.
///
/// - MT-1: the addresses stand in the text's order, apart from each other and
///   inside the text, and each is longer than its scheme.
/// - MT-2: an address starts with `https://` or `http://`, in any ASCII case,
///   where no ASCII letter or digit stands right before it, and goes on with
///   an ASCII letter or digit, or a character beyond ASCII that neither ends an
///   address nor is given back at its end.
/// - MT-3: it ends before the first character that ends one wherever it stands
///   (`spec_ends`), or the first `)` or `]` that closes no `(` or `[` of the
///   address, each kind counted by itself; but for what MT-4 gives back.
/// - MT-4: its end gives back, one by one, `?`, `!`, `.`, `,`, `:`, `;`, `*`,
///   `_`, `~`, `'`, U+2026 and the quotation marks of `spec_trails`; and nothing
///   else.
/// - MT-5: every place where an address can start is in one of them: it
///   starts one, or it lies inside one that started before it.
/// - MT-8: the function has no precondition and never panics.
pub fn addresses(text: &[u32]) -> (found: Vec<Address>)
    ensures
        spec_places(found@) == spec_addresses(text@),
        // What follows is said of the answer itself, and names none of the
        // functions the rule is written with.
        // MT-1. In order, apart and inside the text; `http://` and one
        // character are the least an address can be.
        forall|k: int|
            0 <= k < found@.len() ==> (#[trigger] found@[k]).from + 8 <= found@[k].to
                <= text@.len(),
        forall|j: int, k: int|
            0 <= j < k < found@.len() ==> (#[trigger] found@[j]).to <= (#[trigger] found@[k]).from,
        // MT-2. Each starts where one reads a start.
        forall|k: int|
            0 <= k < found@.len() ==> spec_reads_as_start(
                text@,
                (#[trigger] found@[k]).from as int,
            ),
        // MT-3. A link never holds a character that no address holds, nor a
        // closing bracket that closes none of its own.
        forall|k: int, at: int|
            0 <= k < found@.len() && found@[k].from <= at < found@[k].to ==> !(
            #[trigger] spec_stops(text@, found@[k].from as int, at)),
        // MT-4. Its last character is none that goes back to the sentence.
        forall|k: int|
            0 <= k < found@.len() ==> !spec_sentence_mark(text@[(#[trigger] found@[k]).to - 1]),
        // MT-3, MT-4. A link never leaves out a character that belongs to it:
        // only marks of the sentence stand between it and the place where an
        // address must stop.
        forall|k: int|
            0 <= k < found@.len() ==> spec_leaves_none_out(
                text@,
                (#[trigger] found@[k]).from as int,
                found@[k].to as int,
            ),
        // MT-5. None is missed.
        forall|at: int| #[trigger]
            spec_reads_as_start(text@, at) ==> exists|k: int|
                0 <= k < found@.len() && (#[trigger] found@[k]).from <= at < found@[k].to,
{
    let found = scan(text);
    proof {
        lemma_clauses(text@, found@);
        // The clause that a link leaves out no character that belongs to it.
        assert forall|k: int| 0 <= k < found@.len() implies spec_leaves_none_out(
            text@,
            (#[trigger] found@[k]).from as int,
            found@[k].to as int,
        ) by {
            assert(spec_is_address(text@, found@[k].from as int, found@[k].to as int));
        }
    }
    found
}

// MT-6. Whether text in an element of this tag is not looked through:
// `spec_kept_out`.
fn keeps_out(tag: &str) -> (r: bool)
    ensures
        r == spec_kept_out(tag@),
{
    same_text(tag, "a") || same_text(tag, "code") || same_text(tag, "pre")
}

// MT-6. Whether a token opens an element that keeps its text out.
spec fn spec_keeps_out(token: HtmlToken) -> bool {
    match token {
        HtmlToken::Open { tag, .. } => spec_kept_out(tag@),
        _ => false,
    }
}

// MT-6. Whether every `a`, `code` or `pre` opened before token `at` is closed
// before it, as the contract of `looked_through` writes it.
spec fn spec_all_closed(tokens: Seq<HtmlToken>, at: int) -> bool {
    forall|start: int|
        0 <= start < at && (spec_opens(#[trigger] tokens[start], seq!['a']) || spec_opens(
            tokens[start],
            seq!['c', 'o', 'd', 'e'],
        ) || spec_opens(tokens[start], seq!['p', 'r', 'e'])) ==> exists|to: int|
            start < to <= at && (#[trigger] spec_balance(tokens, start, to)) <= 0
}

// MT-6. The two ways a tag that keeps its text out is said agree.
proof fn lemma_keeps_out(token: HtmlToken)
    ensures
        spec_keeps_out(token) == (spec_opens(token, seq!['a']) || spec_opens(
            token,
            seq!['c', 'o', 'd', 'e'],
        ) || spec_opens(token, seq!['p', 'r', 'e'])),
{
    reveal_strlit("a");
    reveal_strlit("code");
    reveal_strlit("pre");
    assert("a"@ =~= seq!['a']);
    assert("code"@ =~= seq!['c', 'o', 'd', 'e']);
    assert("pre"@ =~= seq!['p', 'r', 'e']);
}

// MT-6. Where the depth is above 0, the element it is counted from: it keeps
// its text out and is still open.
proof fn lemma_still_inside(tokens: Seq<HtmlToken>, at: int) -> (start: int)
    requires
        0 <= at <= tokens.len(),
        spec_inside(tokens, at) > 0,
    ensures
        0 <= start < at,
        spec_keeps_out(tokens[start]),
        spec_balance(tokens, start, at) == spec_inside(tokens, at),
        forall|to: int| start < to <= at ==> (#[trigger] spec_balance(tokens, start, to)) > 0,
    decreases at,
{
    if spec_inside(tokens, at - 1) > 0 {
        lemma_still_inside(tokens, at - 1)
    } else {
        assert(spec_balance(tokens, at - 1, at - 1) == 0);
        at - 1
    }
}

// MT-6. While an element that keeps its text out is open, the depth is at
// least the number of elements open since it.
proof fn lemma_open_counts(tokens: Seq<HtmlToken>, start: int, at: int)
    requires
        0 <= start < at <= tokens.len(),
        spec_keeps_out(tokens[start]),
        forall|to: int| start < to <= at ==> (#[trigger] spec_balance(tokens, start, to)) > 0,
    ensures
        spec_inside(tokens, at) >= spec_balance(tokens, start, at),
    decreases at,
{
    if start + 1 < at {
        lemma_open_counts(tokens, start, at - 1);
    } else {
        assert(spec_balance(tokens, start, start) == 0);
    }
}

// MT-6. The depth is 0 exactly when every element that keeps its text out is
// closed.
proof fn lemma_all_closed(tokens: Seq<HtmlToken>, at: int)
    requires
        0 <= at <= tokens.len(),
    ensures
        (spec_inside(tokens, at) == 0) == spec_all_closed(tokens, at),
{
    if spec_inside(tokens, at) == 0 {
        assert forall|start: int|
            0 <= start < at && (spec_opens(#[trigger] tokens[start], seq!['a']) || spec_opens(
                tokens[start],
                seq!['c', 'o', 'd', 'e'],
            ) || spec_opens(tokens[start], seq!['p', 'r', 'e'])) implies exists|to: int|
            start < to <= at && (#[trigger] spec_balance(tokens, start, to)) <= 0 by {
            lemma_keeps_out(tokens[start]);
            if forall|to: int|
                start < to <= at ==> (#[trigger] spec_balance(tokens, start, to)) > 0 {
                lemma_open_counts(tokens, start, at);
            }
        }
    } else {
        let start = lemma_still_inside(tokens, at);
        lemma_keeps_out(tokens[start]);
        if spec_all_closed(tokens, at) {
            let to = choose|to: int|
                start < to <= at && (#[trigger] spec_balance(tokens, start, to)) <= 0;
        }
    }
}

/// Says which tokens of a parsed body are texts that the shell looks through
/// for addresses: one answer for each token, in order. Each such text is
/// looked through on its own.
///
/// - MT-6: it is exactly the texts that stand in no `a`, `code` or `pre`
///   element, however deep. A `Close` that closes nothing changes nothing,
///   and an element that is never closed goes on to the end.
/// - MT-8: the function has no precondition and never panics, also for tokens
///   that do not balance.
pub fn looked_through(tokens: &[HtmlToken]) -> (looked: Vec<bool>)
    ensures
        looked@.len() == tokens@.len(),
        forall|at: int|
            0 <= at < tokens@.len() ==> (#[trigger] looked@[at]) == spec_looked(tokens@, at),
        // MT-6, a second time. A text, and each `a`, `code` or `pre` opened
        // before it is closed before it.
        forall|at: int|
            0 <= at < tokens@.len() ==> ((#[trigger] looked@[at]) <==> {
                &&& tokens@[at] is Text
                &&& forall|start: int|
                    0 <= start < at && (spec_opens(#[trigger] tokens@[start], seq!['a'])
                        || spec_opens(tokens@[start], seq!['c', 'o', 'd', 'e']) || spec_opens(
                        tokens@[start],
                        seq!['p', 'r', 'e'],
                    )) ==> exists|to: int|
                        start < to <= at && (#[trigger] spec_balance(tokens@, start, to)) <= 0
            }),
{
    let mut looked: Vec<bool> = Vec::new();
    // How many elements stand open, counted from the outermost one that keeps
    // its text out.
    let mut inside: usize = 0;
    while looked.len() < tokens.len()
        invariant
            looked@.len() <= tokens@.len(),
            inside <= looked@.len(),
            inside == spec_inside(tokens@, looked@.len() as int),
            forall|at: int|
                0 <= at < looked@.len() ==> (#[trigger] looked@[at]) == spec_looked(tokens@, at),
        decreases tokens.len() - looked.len(),
    {
        let token = &tokens[looked.len()];
        looked.push(matches!(token, HtmlToken::Text(_)) && inside == 0);
        match token {
            HtmlToken::Open { tag, .. } => {
                if inside > 0 || keeps_out(tag) {
                    inside += 1;
                }
            },
            HtmlToken::Close => {
                inside = inside.saturating_sub(1);
            },
            HtmlToken::Text(_) => {},
        }
    }
    proof {
        assert forall|at: int| 0 <= at < tokens@.len() implies (#[trigger] looked@[at]) == (
        tokens@[at] is Text && spec_all_closed(tokens@, at)) by {
            lemma_all_closed(tokens@, at);
        }
    }
    looked
}

// MT-7. `spec_white`.
fn white(code: u32) -> (r: bool)
    ensures
        r == spec_white(code),
{
    matches!(
        code,
        0x09..=0x0D | 0x20 | 0x85 | 0xA0 | 0x1680 | 0x2000..=0x200A | 0x2028 | 0x2029 | 0x202F
            | 0x205F | 0x3000
    )
}

// MT-7. Whether every character before place `upto` is drawn as emoji or is
// white space, place by place.
spec fn spec_nothing_else(text: Seq<EmojiChar>, upto: int) -> bool
    decreases upto,
{
    if upto <= 0 {
        true
    } else {
        &&& spec_nothing_else(text, upto - 1)
        &&& spec_drawn_as_emoji(text, upto - 1) || spec_white(text[upto - 1].code)
    }
}

// MT-7. `spec_nothing_else`, said of all the places at once.
proof fn lemma_nothing_else(text: Seq<EmojiChar>, upto: int)
    requires
        0 <= upto <= text.len(),
    ensures
        spec_nothing_else(text, upto) <==> forall|k: int|
            0 <= k < upto ==> spec_drawn_as_emoji(text, k) || spec_white((#[trigger] text[k]).code),
    decreases upto,
{
    if upto > 0 {
        lemma_nothing_else(text, upto - 1);
    }
}

// MT-7. `spec_only_emoji` of a text of `n` characters, place by place.
proof fn lemma_only(text: Seq<EmojiChar>, n: int)
    requires
        n == text.len(),
    ensures
        spec_only_emoji(text) == (1 <= spec_emoji_count(text, n) <= 10 && spec_nothing_else(
            text,
            n,
        )),
{
    lemma_nothing_else(text, n);
}

// MT-7. Component 50's rule for a message's text, in the codes and flags: a
// character that starts no cluster is drawn as the one before it, and what a
// cluster's start needs to be drawn as emoji.
proof fn lemma_drawn(text: Seq<EmojiChar>)
    ensures
        forall|m: int|
            0 < m < text.len() && !(#[trigger] text[m]).starts_cluster ==> spec_drawn_as_emoji(
                text,
                m,
            ) == spec_drawn_as_emoji(text, m - 1),
        forall|k: int|
            0 <= k < text.len() && (k == 0 || text[k].starts_cluster)
                && #[trigger] spec_drawn_as_emoji(text, k) ==> {
                &&& text[k].emoji
                &&& !(k + 1 < text.len() && !text[k + 1].starts_cluster && text[k + 1].code
                    == 0xFE0E)
                &&& {
                    ||| text[k].presentation
                    ||| (k + 1 < text.len() && !text[k + 1].starts_cluster && text[k + 1].code
                        == 0xFE0F)
                    ||| exists|j: int| k < j < text.len() && (#[trigger] text[j]).code >= 0x80
                }
            },
        forall|k: int|
            0 <= k < text.len() && (k == 0 || text[k].starts_cluster) && text[k].emoji
                && text[k].presentation && !(k + 1 < text.len() && !text[k + 1].starts_cluster
                && text[k + 1].code == 0xFE0E) ==> #[trigger] spec_drawn_as_emoji(text, k),
        forall|k: int|
            0 <= k < text.len() && (k == 0 || text[k].starts_cluster) && text[k].emoji && k + 1
                < text.len() && !text[k + 1].starts_cluster && text[k + 1].code == 0xFE0F
                ==> #[trigger] spec_drawn_as_emoji(text, k),
{
    let platform = spec_platform(true, true);
    let faces = spec_char_faces(text, TextKind::Prose, EmojiSetting::System, platform);
    crate::emoji::lemma_faces_follow(text, TextKind::Prose, EmojiSetting::System, platform, faces);
    crate::emoji::lemma_faces_emoji_rule(
        text,
        TextKind::Prose,
        EmojiSetting::System,
        platform,
        faces,
    );
    crate::emoji::lemma_faces_made_emoji(
        text,
        TextKind::Prose,
        EmojiSetting::System,
        platform,
        faces,
    );
}

// MT-7. Where an emoji is counted, a cluster that is drawn as one starts.
proof fn lemma_some_emoji(text: Seq<EmojiChar>, upto: int) -> (at: int)
    requires
        0 <= upto <= text.len(),
        spec_emoji_count(text, upto) > 0,
    ensures
        0 <= at < upto,
        at == 0 || text[at].starts_cluster,
        spec_drawn_as_emoji(text, at),
    decreases upto,
{
    if (upto == 1 || text[upto - 1].starts_cluster) && spec_drawn_as_emoji(text, upto - 1) {
        upto - 1
    } else {
        lemma_some_emoji(text, upto - 1)
    }
}

// MT-7. A text of emoji of one character each has as many as characters.
proof fn lemma_count_all(text: Seq<EmojiChar>, upto: int)
    requires
        0 <= upto <= text.len(),
        forall|k: int|
            0 <= k < text.len() ==> (#[trigger] text[k]).starts_cluster && text[k].emoji
                && text[k].presentation,
    ensures
        spec_emoji_count(text, upto) == upto,
        spec_nothing_else(text, upto),
    decreases upto,
{
    if upto > 0 {
        lemma_count_all(text, upto - 1);
        lemma_drawn(text);
        assert(spec_drawn_as_emoji(text, upto - 1));
    }
}

// MT-7. The clauses of `only_emoji` in the characters' codes and flags hold of
// the rule.
proof fn lemma_only_in_the_codes(text: Seq<EmojiChar>)
    ensures
        spec_only_emoji(text) ==> exists|k: int|
            0 <= k < text.len() && (k == 0 || text[k].starts_cluster) && (#[trigger] text[k]).emoji,
        spec_only_emoji(text) ==> forall|k: int|
            0 <= k < text.len() && (k == 0 || (#[trigger] text[k]).starts_cluster) ==> {
                ||| (text[k].emoji && !(k + 1 < text.len() && !text[k + 1].starts_cluster && text[k
                    + 1].code == 0xFE0E))
                ||| spec_white(text[k].code)
            },
        (forall|k: int|
            0 <= k < text.len() ==> (#[trigger] text[k]).starts_cluster && text[k].emoji
                && text[k].presentation) ==> (spec_only_emoji(text) <==> 1 <= text.len() <= 10),
        (forall|k: int|
            0 <= k < text.len() ==> (#[trigger] text[k]).code < 0x80 && !text[k].presentation)
            ==> !spec_only_emoji(text),
{
    let n = text.len() as int;
    lemma_drawn(text);
    lemma_only(text, n);
    if spec_emoji_count(text, n) > 0 {
        let at = lemma_some_emoji(text, n);
    }
    if spec_only_emoji(text) {
        assert forall|k: int|
            0 <= k < text.len() && (k == 0 || (#[trigger] text[k]).starts_cluster) implies {
            ||| (text[k].emoji && !(k + 1 < text.len() && !text[k + 1].starts_cluster && text[k
                + 1].code == 0xFE0E))
            ||| spec_white(text[k].code)
        } by {
            assert(spec_drawn_as_emoji(text, k) || spec_white(text[k].code));
        }
    }
    if forall|k: int|
        0 <= k < text.len() ==> (#[trigger] text[k]).starts_cluster && text[k].emoji
            && text[k].presentation {
        lemma_count_all(text, n);
    }
}

// EP-1. The runs spelled out have as many places as the runs hold characters,
// and the places of run `r` have its face.
proof fn lemma_run_faces(runs: Seq<Run>, r: int)
    requires
        0 <= r < runs.len(),
    ensures
        spec_expand(runs).len() == spec_total(runs),
        spec_total(runs.take(r + 1)) == spec_total(runs.take(r)) + runs[r].chars,
        spec_total(runs.take(r + 1)) <= spec_total(runs),
        forall|k: int|
            spec_total(runs.take(r)) <= k < spec_total(runs.take(r + 1)) ==> (
            #[trigger] spec_expand(runs)[k]) == runs[r].face,
    decreases runs.len(),
{
    let before = runs.drop_last();
    if r + 1 < runs.len() {
        lemma_run_faces(before, r);
        assert(before.take(r) =~= runs.take(r));
        assert(before.take(r + 1) =~= runs.take(r + 1));
        assert forall|k: int| spec_total(runs.take(r)) <= k < spec_total(runs.take(r + 1)) implies (
        #[trigger] spec_expand(runs)[k]) == runs[r].face by {
            assert(spec_expand(runs)[k] == spec_expand(before)[k]);
        }
    } else {
        if before.len() > 0 {
            lemma_run_faces(before, 0);
        }
        assert(runs.take(r) =~= before);
        assert(runs.take(r + 1) =~= runs);
    }
}

// MT-7. The number of emoji before place `end`, from the number before place
// `at`, over a stretch of one run: `None` where the stretch holds a character
// that is neither drawn as emoji nor white space.
fn count_in_run(
    text: &[EmojiChar],
    from: usize,
    end: usize,
    emoji: bool,
    before: usize,
) -> (counted: Option<usize>)
    requires
        from <= end <= text.len(),
        before <= from,
        before == spec_emoji_count(text@, from as int),
        spec_nothing_else(text@, from as int),
        forall|k: int| from <= k < end ==> #[trigger] spec_drawn_as_emoji(text@, k) == emoji,
    ensures
        counted is None ==> !spec_only_emoji(text@),
        counted matches Some(count) ==> {
            &&& count <= end
            &&& count == spec_emoji_count(text@, end as int)
            &&& spec_nothing_else(text@, end as int)
        },
{
    let mut count = before;
    let mut at = from;
    while at < end
        invariant
            at <= end <= text.len(),
            count <= at,
            count == spec_emoji_count(text@, at as int),
            spec_nothing_else(text@, at as int),
            forall|k: int| at <= k < end ==> #[trigger] spec_drawn_as_emoji(text@, k) == emoji,
        decreases end - at,
    {
        let one = text[at];
        assert(spec_drawn_as_emoji(text@, at as int) == emoji);
        if emoji {
            if at == 0 || one.starts_cluster {
                count += 1;
            }
        } else if !white(one.code) {
            return None;
        }
        at += 1;
    }
    Some(count)
}

// MT-7. The runs that the text is drawn in. Of the contract of `emoji_runs`
// the pass over them needs only this; all of it spends the rlimit there.
fn prose_runs(text: &Vec<EmojiChar>) -> (runs: Vec<Run>)
    ensures
        spec_expand(runs@) == spec_char_faces(
            text@,
            TextKind::Prose,
            EmojiSetting::System,
            spec_platform(true, true),
        ),
        spec_total(runs@) == text@.len(),
{
    let platform = EmojiPlatform { bundled_colour: true, system_flags: true };
    emoji_runs(text, TextKind::Prose, EmojiSetting::System, platform)
}

// MT-7. `spec_only_emoji`, by one pass over the runs that the text is drawn in.
fn only_by_runs(text: &Vec<EmojiChar>) -> (only: bool)
    ensures
        only == spec_only_emoji(text@),
{
    let runs = prose_runs(text);
    let mut count: usize = 0;
    let mut at: usize = 0;
    let mut run: usize = 0;
    while run < runs.len()
        invariant
            spec_expand(runs@) == spec_char_faces(
                text@,
                TextKind::Prose,
                EmojiSetting::System,
                spec_platform(true, true),
            ),
            spec_total(runs@) == text@.len(),
            run <= runs@.len(),
            at == spec_total(runs@.take(run as int)),
            at <= text.len(),
            count <= at,
            count == spec_emoji_count(text@, at as int),
            spec_nothing_else(text@, at as int),
        decreases runs@.len() - run,
    {
        proof {
            lemma_run_faces(runs@, run as int);
        }
        let emoji = !matches!(runs[run].face, Face::Text);
        let end = at + runs[run].chars;
        assert forall|k: int| at <= k < end implies #[trigger] spec_drawn_as_emoji(text@, k)
            == emoji by {
            assert(spec_expand(runs@)[k] == runs@[run as int].face);
        }
        match count_in_run(text.as_slice(), at, end, emoji, count) {
            Some(more) => count = more,
            None => return false,
        }
        at = end;
        run += 1;
    }
    proof {
        assert(runs@.take(run as int) =~= runs@);
        lemma_only(text@, text@.len() as int);
    }
    count > 0 && count <= MOST_EMOJI
}

// EP-3. Every character has a face.
proof fn lemma_faces_len(text: Seq<EmojiChar>)
    ensures
        spec_char_faces(
            text,
            TextKind::Prose,
            EmojiSetting::System,
            spec_platform(true, true),
        ).len() == text.len(),
{
    crate::emoji::lemma_ep4_text_whatever_the_face(
        text,
        TextKind::Prose,
        EmojiSetting::System,
        spec_platform(true, true),
        EmojiSetting::System,
        spec_platform(true, true),
    );
}

// MT-7. A text cut where a cluster starts: its places are drawn as in the two
// parts, its emoji are those of both, and it holds nothing else exactly when
// neither part does.
proof fn lemma_parts(a: Seq<EmojiChar>, b: Seq<EmojiChar>, upto: int)
    requires
        b.len() == 0 || b[0].starts_cluster,
        0 <= upto <= a.len() + b.len(),
    ensures
        upto <= a.len() ==> {
            &&& spec_emoji_count(a + b, upto) == spec_emoji_count(a, upto)
            &&& spec_nothing_else(a + b, upto) == spec_nothing_else(a, upto)
        },
        upto >= a.len() ==> {
            &&& spec_emoji_count(a + b, upto) == spec_emoji_count(a, a.len() as int)
                + spec_emoji_count(b, upto - a.len())
            &&& spec_nothing_else(a + b, upto) == (spec_nothing_else(a, a.len() as int)
                && spec_nothing_else(b, upto - a.len()))
        },
    decreases upto,
{
    if upto > 0 {
        let k = upto - 1;
        lemma_parts(a, b, k);
        crate::emoji::lemma_ep3_clusters_are_drawn_apart(
            a,
            b,
            TextKind::Prose,
            EmojiSetting::System,
            spec_platform(true, true),
        );
        lemma_faces_len(a);
        lemma_faces_len(b);
        if k < a.len() {
            assert((a + b)[k] == a[k]);
            assert(spec_drawn_as_emoji(a + b, k) == spec_drawn_as_emoji(a, k));
        } else {
            let there = k - a.len();
            assert((a + b)[k] == b[there]);
            assert(spec_drawn_as_emoji(a + b, k) == spec_drawn_as_emoji(b, there));
        }
    }
}

/// Whether a message's text is only emoji, and so is drawn larger (D266). The
/// text is given as component 50 takes it, one [`EmojiChar`] for each
/// character; white space is known by its code point.
///
/// - MT-7: exactly when the text holds one to ten grapheme clusters that are
///   drawn as emoji in a message's text (EP-4), and every other character is
///   white space.
/// - MT-8: the function has no precondition and never panics.
pub fn only_emoji(text: &Vec<EmojiChar>) -> (only: bool)
    ensures
        only == spec_only_emoji(text@),
        // What follows is said in the characters' codes and flags.
        // MT-7. At least one cluster of such a text starts as an emoji does.
        only ==> exists|k: int|
            0 <= k < text@.len() && (k == 0 || text@[k].starts_cluster) && (
            #[trigger] text@[k]).emoji,
        // MT-7. Every cluster of it starts as an emoji does, with no U+FE0E
        // second, or with white space.
        only ==> forall|k: int|
            0 <= k < text@.len() && (k == 0 || (#[trigger] text@[k]).starts_cluster) ==> {
                ||| (text@[k].emoji && !(k + 1 < text@.len() && !text@[k + 1].starts_cluster
                    && text@[k + 1].code == 0xFE0E))
                ||| 0x09 <= text@[k].code <= 0x0D
                ||| text@[k].code == 0x20
                ||| text@[k].code == 0x85
                ||| text@[k].code == 0xA0
                ||| text@[k].code == 0x1680
                ||| 0x2000 <= text@[k].code <= 0x200A
                ||| 0x2028 <= text@[k].code <= 0x2029
                ||| text@[k].code == 0x202F
                ||| text@[k].code == 0x205F
                ||| text@[k].code == 0x3000
            },
        // MT-7. A text of emoji that are one character each is only emoji
        // exactly when it has one to ten characters.
        (forall|k: int|
            0 <= k < text@.len() ==> (#[trigger] text@[k]).starts_cluster && text@[k].emoji
                && text@[k].presentation) ==> (only <==> 1 <= text@.len() <= 10),
        // MT-7. ASCII text is not, digits among it.
        (forall|k: int|
            0 <= k < text@.len() ==> (#[trigger] text@[k]).code < 0x80 && !text@[k].presentation)
            ==> !only,
{
    proof {
        lemma_only_in_the_codes(text@);
    }
    only_by_runs(text)
}

/// The code points of a text, for the values below.
pub closed spec fn spec_codes(text: Seq<char>) -> Seq<u32> {
    Seq::new(text.len(), |k: int| text[k] as u32)
}

// The code points of "http://", "https://", "matrix:" and "example.org", for the
// proofs of the values below. There a text is written out as its code points, so that
// the specification functions can be evaluated on it.
spec fn spec_http() -> Seq<u32> {
    seq![0x68u32, 0x74u32, 0x74u32, 0x70u32, 0x3Au32, 0x2Fu32, 0x2Fu32]
}

spec fn spec_https() -> Seq<u32> {
    seq![0x68u32, 0x74u32, 0x74u32, 0x70u32, 0x73u32, 0x3Au32, 0x2Fu32, 0x2Fu32]
}

spec fn spec_uri_scheme() -> Seq<u32> {
    seq![0x6Du32, 0x61u32, 0x74u32, 0x72u32, 0x69u32, 0x78u32, 0x3Au32]
}

spec fn spec_example() -> Seq<u32> {
    seq![
        0x65u32,
        0x78u32,
        0x61u32,
        0x6Du32,
        0x70u32,
        0x6Cu32,
        0x65u32,
        0x2Eu32,
        0x6Fu32,
        0x72u32,
        0x67u32,
    ]
}

// MT-7. Faces with a space between each two: every other character is one.
proof fn lemma_every_other(text: Seq<EmojiChar>, upto: int)
    requires
        0 <= upto <= text.len(),
        forall|k: int|
            0 <= k < text.len() ==> #[trigger] text[k] == if k % 2 == 0 {
                spec_lone(0x1F600)
            } else {
                spec_plain(0x20)
            },
    ensures
        spec_emoji_count(text, upto) == (upto + 1) / 2,
        spec_nothing_else(text, upto),
    decreases upto,
{
    if upto > 0 {
        let k = upto - 1;
        lemma_every_other(text, k);
        lemma_drawn(text);
        assert(spec_drawn_as_emoji(text, k) == (k % 2 == 0));
    }
}

/// MT-1 to MT-5, in values: D266's example, "(see https://example.org/a_(b))."
/// links `https://example.org/a_(b)`.
pub proof fn lemma_mt4_the_designs_example()
    ensures
        spec_addresses(spec_codes("(see https://example.org/a_(b))."@)) == seq![(5int, 30int)],
{
    assert(spec_addresses(spec_codes("(see https://example.org/a_(b))."@)) == seq![(5int, 30int)])
        by {
        reveal_strlit("(see https://example.org/a_(b)).");
        assert(spec_codes("(see https://example.org/a_(b))."@) =~= seq![
            0x28u32,
            0x73u32,
            0x65u32,
            0x65u32,
            0x20u32,
        ] + spec_https() + spec_example() + seq![
            0x2Fu32,
            0x61u32,
            0x5Fu32,
            0x28u32,
            0x62u32,
            0x29u32,
            0x29u32,
            0x2Eu32,
        ]);
        assert(spec_addresses(
            seq![0x28u32, 0x73u32, 0x65u32, 0x65u32, 0x20u32] + spec_https() + spec_example()
                + seq![0x2Fu32, 0x61u32, 0x5Fu32, 0x28u32, 0x62u32, 0x29u32, 0x29u32, 0x2Eu32],
        ) == seq![(5int, 30int)]) by (compute_only);
    }
}

/// MT-2 to MT-5, in values: addresses in Japanese text, which puts no space
/// around them.
///
/// - A kanji and three hiragana (U+8A73 U+3057 U+304F U+306F), an address whose
///   path is U+65E5 U+672C U+8A9E ("Japanese"), an ideographic comma (U+3001),
///   three hiragana, a second address and an ideographic full stop (U+3002):
///   the first address holds the three characters of its path and ends before
///   the comma, and the second ends before the full stop.
/// - An address in full-width parentheses (U+FF08, U+FF09) holds neither.
pub proof fn lemma_mt3_addresses_in_japanese_text()
    ensures
        spec_addresses(
            seq![0x8A73u32, 0x3057u32, 0x304Fu32, 0x306Fu32] + spec_codes("https://example.org/"@)
                + seq![0x65E5u32, 0x672Cu32, 0x8A9Eu32, 0x3001u32, 0x307Eu32, 0x305Fu32, 0x306Fu32]
                + spec_codes("http://example.org/"@) + seq![0x3002u32],
        ) == seq![(4int, 27int), (31int, 50int)],
        spec_addresses(seq![0xFF08u32] + spec_codes("https://example.org"@) + seq![0xFF09u32])
            == seq![(1int, 20int)],
{
    assert(spec_addresses(
        seq![0x8A73u32, 0x3057u32, 0x304Fu32, 0x306Fu32] + spec_codes("https://example.org/"@)
            + seq![0x65E5u32, 0x672Cu32, 0x8A9Eu32, 0x3001u32, 0x307Eu32, 0x305Fu32, 0x306Fu32]
            + spec_codes("http://example.org/"@) + seq![0x3002u32],
    ) == seq![(4int, 27int), (31int, 50int)]) by {
        reveal_strlit("https://example.org/");
        reveal_strlit("http://example.org/");
        assert(spec_codes("https://example.org/"@) =~= spec_https() + spec_example() + seq![
            0x2Fu32,
        ]);
        assert(spec_codes("http://example.org/"@) =~= spec_http() + spec_example() + seq![0x2Fu32]);
        assert(spec_addresses(
            seq![0x8A73u32, 0x3057u32, 0x304Fu32, 0x306Fu32] + (spec_https() + spec_example()
                + seq![0x2Fu32]) + seq![
                0x65E5u32,
                0x672Cu32,
                0x8A9Eu32,
                0x3001u32,
                0x307Eu32,
                0x305Fu32,
                0x306Fu32,
            ] + (spec_http() + spec_example() + seq![0x2Fu32]) + seq![0x3002u32],
        ) == seq![(4int, 27int), (31int, 50int)]) by (compute_only);
    }
    assert(spec_addresses(seq![0xFF08u32] + spec_codes("https://example.org"@) + seq![0xFF09u32])
        == seq![(1int, 20int)]) by {
        reveal_strlit("https://example.org");
        assert(spec_codes("https://example.org"@) =~= spec_https() + spec_example());
        assert(spec_addresses(seq![0xFF08u32] + (spec_https() + spec_example()) + seq![0xFF09u32])
            == seq![(1int, 20int)]) by (compute_only);
    }
}

/// MT-3, in values: Markdown that a client sent as plain text. In
/// "[words](https://example.org)" the address ends before the parenthesis, and
/// in "[https://example.org](https://example.org)" there are two, neither with
/// its bracket.
pub proof fn lemma_mt3_markdown_in_values()
    ensures
        spec_addresses(spec_codes("[words](https://example.org)"@)) == seq![(8int, 27int)],
        spec_addresses(spec_codes("[https://example.org](https://example.org)"@)) == seq![
            (1int, 20int),
            (22int, 41int),
        ],
{
    assert(spec_addresses(spec_codes("[words](https://example.org)"@)) == seq![(8int, 27int)]) by {
        reveal_strlit("[words](https://example.org)");
        assert(spec_codes("[words](https://example.org)"@) =~= seq![
            0x5Bu32,
            0x77u32,
            0x6Fu32,
            0x72u32,
            0x64u32,
            0x73u32,
            0x5Du32,
            0x28u32,
        ] + spec_https() + spec_example() + seq![0x29u32]);
        assert(spec_addresses(
            seq![0x5Bu32, 0x77u32, 0x6Fu32, 0x72u32, 0x64u32, 0x73u32, 0x5Du32, 0x28u32]
                + spec_https() + spec_example() + seq![0x29u32],
        ) == seq![(8int, 27int)]) by (compute_only);
    }
    assert(spec_addresses(spec_codes("[https://example.org](https://example.org)"@)) == seq![
        (1int, 20int),
        (22int, 41int),
    ]) by {
        reveal_strlit("[https://example.org](https://example.org)");
        assert(spec_codes("[https://example.org](https://example.org)"@) =~= seq![0x5Bu32]
            + spec_https() + spec_example() + seq![0x5Du32, 0x28u32] + spec_https() + spec_example()
            + seq![0x29u32]);
        assert(spec_addresses(
            seq![0x5Bu32] + spec_https() + spec_example() + seq![0x5Du32, 0x28u32] + spec_https()
                + spec_example() + seq![0x29u32],
        ) == seq![(1int, 20int), (22int, 41int)]) by (compute_only);
    }
}

/// MT-2, in values: where an address can start. In any ASCII case and with
/// either scheme; before a letter, a digit or a letter beyond ASCII; after a
/// character that is no ASCII letter or digit, `_` and a hiragana among them.
/// Not before the text's end, `-`, `.`, `/`, `[`, `(`, a space, an ideographic
/// full stop, a zero-width space, an ellipsis or a closing quotation mark; not
/// after a letter or a digit; and not for another scheme, a missing `/` or `:`,
/// a second `s`, or the long s (U+017F), which Unicode folds to `s` and ASCII
/// does not.
pub proof fn lemma_mt2_starts_in_values()
    ensures
        spec_start(spec_codes("http://a"@), 0),
        spec_start(spec_codes("HTTP://Z"@), 0),
        spec_start(spec_codes("hTtPs://9"@), 0),
        spec_start(spec_codes("https://"@) + seq![0xE4u32], 0),
        spec_start(spec_codes("_http://a"@), 1),
        spec_start(seq![0x306Fu32] + spec_codes("http://a"@), 1),
        !spec_start(spec_codes("http://"@), 0),
        !spec_start(spec_codes("https://"@), 0),
        !spec_start(spec_codes("http://-"@), 0),
        !spec_start(spec_codes("http://.a"@), 0),
        !spec_start(spec_codes("http:///a"@), 0),
        !spec_start(spec_codes("https://[::1]"@), 0),
        !spec_start(spec_codes("http://(a)"@), 0),
        !spec_start(spec_codes("http:// a"@), 0),
        !spec_start(spec_codes("http://"@) + seq![0x3002u32], 0),
        !spec_start(spec_codes("http://"@) + seq![0x200Bu32], 0),
        !spec_start(spec_codes("https://"@) + seq![0x2026u32], 0),
        !spec_start(spec_codes("http://"@) + seq![0x201Du32], 0),
        !spec_start(spec_codes("xhttp://a"@), 1),
        !spec_start(spec_codes("Zhttp://a"@), 1),
        !spec_start(spec_codes("9https://a"@), 1),
        !spec_start(spec_codes("ftp://a"@), 0),
        !spec_start(spec_codes("https:/a"@), 0),
        !spec_start(spec_codes("http//a"@), 0),
        !spec_start(spec_codes("httpss://a"@), 0),
        !spec_start(spec_codes("http"@) + seq![0x17Fu32] + spec_codes("://a"@), 0),
{
    assert(spec_start(spec_codes("http://a"@), 0)) by {
        reveal_strlit("http://a");
        assert(spec_codes("http://a"@) =~= spec_http() + seq![0x61u32]);
        assert(spec_start(spec_http() + seq![0x61u32], 0)) by (compute_only);
    }
    assert(spec_start(spec_codes("HTTP://Z"@), 0)) by {
        reveal_strlit("HTTP://Z");
        assert(spec_codes("HTTP://Z"@) =~= seq![
            0x48u32,
            0x54u32,
            0x54u32,
            0x50u32,
            0x3Au32,
            0x2Fu32,
            0x2Fu32,
            0x5Au32,
        ]);
        assert(spec_start(
            seq![0x48u32, 0x54u32, 0x54u32, 0x50u32, 0x3Au32, 0x2Fu32, 0x2Fu32, 0x5Au32],
            0,
        )) by (compute_only);
    }
    assert(spec_start(spec_codes("hTtPs://9"@), 0)) by {
        reveal_strlit("hTtPs://9");
        assert(spec_codes("hTtPs://9"@) =~= seq![
            0x68u32,
            0x54u32,
            0x74u32,
            0x50u32,
            0x73u32,
            0x3Au32,
            0x2Fu32,
            0x2Fu32,
            0x39u32,
        ]);
        assert(spec_start(
            seq![0x68u32, 0x54u32, 0x74u32, 0x50u32, 0x73u32, 0x3Au32, 0x2Fu32, 0x2Fu32, 0x39u32],
            0,
        )) by (compute_only);
    }
    assert(spec_start(spec_codes("https://"@) + seq![0xE4u32], 0)) by {
        reveal_strlit("https://");
        assert(spec_codes("https://"@) =~= spec_https());
        assert(spec_start(spec_https() + seq![0xE4u32], 0)) by (compute_only);
    }
    assert(spec_start(spec_codes("_http://a"@), 1)) by {
        reveal_strlit("_http://a");
        assert(spec_codes("_http://a"@) =~= seq![0x5Fu32] + spec_http() + seq![0x61u32]);
        assert(spec_start(seq![0x5Fu32] + spec_http() + seq![0x61u32], 1)) by (compute_only);
    }
    assert(spec_start(seq![0x306Fu32] + spec_codes("http://a"@), 1)) by {
        reveal_strlit("http://a");
        assert(spec_codes("http://a"@) =~= spec_http() + seq![0x61u32]);
        assert(spec_start(seq![0x306Fu32] + (spec_http() + seq![0x61u32]), 1)) by (compute_only);
    }
    assert(!spec_start(spec_codes("http://"@), 0)) by {
        reveal_strlit("http://");
        assert(spec_codes("http://"@) =~= spec_http());
        assert(!spec_start(spec_http(), 0)) by (compute_only);
    }
    assert(!spec_start(spec_codes("https://"@), 0)) by {
        reveal_strlit("https://");
        assert(spec_codes("https://"@) =~= spec_https());
        assert(!spec_start(spec_https(), 0)) by (compute_only);
    }
    assert(!spec_start(spec_codes("http://-"@), 0)) by {
        reveal_strlit("http://-");
        assert(spec_codes("http://-"@) =~= spec_http() + seq![0x2Du32]);
        assert(!spec_start(spec_http() + seq![0x2Du32], 0)) by (compute_only);
    }
    assert(!spec_start(spec_codes("http://.a"@), 0)) by {
        reveal_strlit("http://.a");
        assert(spec_codes("http://.a"@) =~= spec_http() + seq![0x2Eu32, 0x61u32]);
        assert(!spec_start(spec_http() + seq![0x2Eu32, 0x61u32], 0)) by (compute_only);
    }
    assert(!spec_start(spec_codes("http:///a"@), 0)) by {
        reveal_strlit("http:///a");
        assert(spec_codes("http:///a"@) =~= spec_http() + seq![0x2Fu32, 0x61u32]);
        assert(!spec_start(spec_http() + seq![0x2Fu32, 0x61u32], 0)) by (compute_only);
    }
    assert(!spec_start(spec_codes("https://[::1]"@), 0)) by {
        reveal_strlit("https://[::1]");
        assert(spec_codes("https://[::1]"@) =~= spec_https() + seq![
            0x5Bu32,
            0x3Au32,
            0x3Au32,
            0x31u32,
            0x5Du32,
        ]);
        assert(!spec_start(spec_https() + seq![0x5Bu32, 0x3Au32, 0x3Au32, 0x31u32, 0x5Du32], 0))
            by (compute_only);
    }
    assert(!spec_start(spec_codes("http://(a)"@), 0)) by {
        reveal_strlit("http://(a)");
        assert(spec_codes("http://(a)"@) =~= spec_http() + seq![0x28u32, 0x61u32, 0x29u32]);
        assert(!spec_start(spec_http() + seq![0x28u32, 0x61u32, 0x29u32], 0)) by (compute_only);
    }
    assert(!spec_start(spec_codes("http:// a"@), 0)) by {
        reveal_strlit("http:// a");
        assert(spec_codes("http:// a"@) =~= spec_http() + seq![0x20u32, 0x61u32]);
        assert(!spec_start(spec_http() + seq![0x20u32, 0x61u32], 0)) by (compute_only);
    }
    assert(!spec_start(spec_codes("http://"@) + seq![0x3002u32], 0)) by {
        reveal_strlit("http://");
        assert(spec_codes("http://"@) =~= spec_http());
        assert(!spec_start(spec_http() + seq![0x3002u32], 0)) by (compute_only);
    }
    assert(!spec_start(spec_codes("http://"@) + seq![0x200Bu32], 0)) by {
        reveal_strlit("http://");
        assert(spec_codes("http://"@) =~= spec_http());
        assert(!spec_start(spec_http() + seq![0x200Bu32], 0)) by (compute_only);
    }
    assert(!spec_start(spec_codes("https://"@) + seq![0x2026u32], 0)) by {
        reveal_strlit("https://");
        assert(spec_codes("https://"@) =~= spec_https());
        assert(!spec_start(spec_https() + seq![0x2026u32], 0)) by (compute_only);
    }
    assert(!spec_start(spec_codes("http://"@) + seq![0x201Du32], 0)) by {
        reveal_strlit("http://");
        assert(spec_codes("http://"@) =~= spec_http());
        assert(!spec_start(spec_http() + seq![0x201Du32], 0)) by (compute_only);
    }
    assert(!spec_start(spec_codes("xhttp://a"@), 1)) by {
        reveal_strlit("xhttp://a");
        assert(spec_codes("xhttp://a"@) =~= seq![0x78u32] + spec_http() + seq![0x61u32]);
        assert(!spec_start(seq![0x78u32] + spec_http() + seq![0x61u32], 1)) by (compute_only);
    }
    assert(!spec_start(spec_codes("Zhttp://a"@), 1)) by {
        reveal_strlit("Zhttp://a");
        assert(spec_codes("Zhttp://a"@) =~= seq![0x5Au32] + spec_http() + seq![0x61u32]);
        assert(!spec_start(seq![0x5Au32] + spec_http() + seq![0x61u32], 1)) by (compute_only);
    }
    assert(!spec_start(spec_codes("9https://a"@), 1)) by {
        reveal_strlit("9https://a");
        assert(spec_codes("9https://a"@) =~= seq![0x39u32] + spec_https() + seq![0x61u32]);
        assert(!spec_start(seq![0x39u32] + spec_https() + seq![0x61u32], 1)) by (compute_only);
    }
    assert(!spec_start(spec_codes("ftp://a"@), 0)) by {
        reveal_strlit("ftp://a");
        assert(spec_codes("ftp://a"@) =~= seq![
            0x66u32,
            0x74u32,
            0x70u32,
            0x3Au32,
            0x2Fu32,
            0x2Fu32,
            0x61u32,
        ]);
        assert(!spec_start(seq![0x66u32, 0x74u32, 0x70u32, 0x3Au32, 0x2Fu32, 0x2Fu32, 0x61u32], 0))
            by (compute_only);
    }
    assert(!spec_start(spec_codes("https:/a"@), 0)) by {
        reveal_strlit("https:/a");
        assert(spec_codes("https:/a"@) =~= seq![
            0x68u32,
            0x74u32,
            0x74u32,
            0x70u32,
            0x73u32,
            0x3Au32,
            0x2Fu32,
            0x61u32,
        ]);
        assert(!spec_start(
            seq![0x68u32, 0x74u32, 0x74u32, 0x70u32, 0x73u32, 0x3Au32, 0x2Fu32, 0x61u32],
            0,
        )) by (compute_only);
    }
    assert(!spec_start(spec_codes("http//a"@), 0)) by {
        reveal_strlit("http//a");
        assert(spec_codes("http//a"@) =~= seq![
            0x68u32,
            0x74u32,
            0x74u32,
            0x70u32,
            0x2Fu32,
            0x2Fu32,
            0x61u32,
        ]);
        assert(!spec_start(seq![0x68u32, 0x74u32, 0x74u32, 0x70u32, 0x2Fu32, 0x2Fu32, 0x61u32], 0))
            by (compute_only);
    }
    assert(!spec_start(spec_codes("httpss://a"@), 0)) by {
        reveal_strlit("httpss://a");
        assert(spec_codes("httpss://a"@) =~= seq![
            0x68u32,
            0x74u32,
            0x74u32,
            0x70u32,
            0x73u32,
            0x73u32,
            0x3Au32,
            0x2Fu32,
            0x2Fu32,
            0x61u32,
        ]);
        assert(!spec_start(
            seq![
                0x68u32,
                0x74u32,
                0x74u32,
                0x70u32,
                0x73u32,
                0x73u32,
                0x3Au32,
                0x2Fu32,
                0x2Fu32,
                0x61u32,
            ],
            0,
        )) by (compute_only);
    }
    assert(!spec_start(spec_codes("http"@) + seq![0x17Fu32] + spec_codes("://a"@), 0)) by {
        reveal_strlit("http");
        reveal_strlit("://a");
        assert(spec_codes("http"@) =~= seq![0x68u32, 0x74u32, 0x74u32, 0x70u32]);
        assert(spec_codes("://a"@) =~= seq![0x3Au32, 0x2Fu32, 0x2Fu32, 0x61u32]);
        assert(!spec_start(
            seq![0x68u32, 0x74u32, 0x74u32, 0x70u32] + seq![0x17Fu32] + seq![
                0x3Au32,
                0x2Fu32,
                0x2Fu32,
                0x61u32,
            ],
            0,
        )) by (compute_only);
    }
}

/// MT-3, in values: every character ends an address wherever it stands or may
/// be held by one, and never both; and both sides of every edge of D266's list.
pub proof fn lemma_mt3_the_end_rule_in_values()
    ensures
        forall|code: u32| #![auto] spec_ends(code) <==> !spec_holds(code),
        // ASCII and the controls after it.
        spec_ends(0x00) && spec_ends(0x09) && spec_ends(0x0A) && spec_ends(0x1F) && spec_ends(0x20),
        !spec_ends(0x21) && spec_ends(0x22) && !spec_ends(0x23),
        !spec_ends(0x3B) && spec_ends(0x3C) && !spec_ends(0x3D) && spec_ends(0x3E) && !spec_ends(
            0x3F,
        ),
        !spec_ends(0x5B) && spec_ends(0x5C) && !spec_ends(0x5D) && spec_ends(0x5E) && !spec_ends(
            0x5F,
        ),
        spec_ends(0x60) && !spec_ends(0x61) && !spec_ends(0x7A),
        spec_ends(0x7B) && spec_ends(0x7C) && spec_ends(0x7D) && !spec_ends(0x7E),
        spec_ends(0x7F) && spec_ends(0x80) && spec_ends(0x85) && spec_ends(0x9F) && spec_ends(0xA0),
        !spec_ends(0xA1),
        // Spaces, and characters that draw nothing.
        !spec_ends(0xAC) && spec_ends(0xAD) && !spec_ends(0xAE),
        !spec_ends(0x61B) && spec_ends(0x61C) && !spec_ends(0x61D),
        !spec_ends(0x115E) && spec_ends(0x115F) && spec_ends(0x1160) && !spec_ends(0x1161),
        !spec_ends(0x167F) && spec_ends(0x1680) && !spec_ends(0x1681),
        !spec_ends(0x180D) && spec_ends(0x180E) && !spec_ends(0x180F),
        !spec_ends(0x1FFF) && spec_ends(0x2000) && spec_ends(0x200A),
        spec_ends(0x200B) && spec_ends(0x200F) && !spec_ends(0x2010),
        !spec_ends(0x2027) && spec_ends(0x2028) && spec_ends(0x2029),
        spec_ends(0x202A) && spec_ends(0x202E) && spec_ends(0x202F) && !spec_ends(0x2030),
        !spec_ends(0x205E) && spec_ends(0x205F) && spec_ends(0x2060) && spec_ends(0x206F),
        !spec_ends(0x2070) && !spec_ends(0x27FF) && spec_ends(0x2800) && !spec_ends(0x2801),
        !spec_ends(0x3163) && spec_ends(0x3164) && !spec_ends(0x3165),
        !spec_ends(0xFEFE) && spec_ends(0xFEFF) && !spec_ends(0xFF00),
        !spec_ends(0xFF9F) && spec_ends(0xFFA0) && !spec_ends(0xFFA1),
        !spec_ends(0xFFF8) && spec_ends(0xFFF9) && spec_ends(0xFFFB) && !spec_ends(0xFFFC),
        !spec_ends(0xDFFFF) && spec_ends(0xE0000) && spec_ends(0xE0FFF) && !spec_ends(0xE1000),
        // The punctuation of Japanese and Chinese text, and the full-width
        // digits and letters between.
        !spec_ends(0x2FFF) && spec_ends(0x3000) && spec_ends(0x303F) && !spec_ends(0x3040),
        spec_ends(0xFF01) && spec_ends(0xFF0F) && !spec_ends(0xFF10) && !spec_ends(0xFF19),
        spec_ends(0xFF1A) && spec_ends(0xFF20) && !spec_ends(0xFF21) && !spec_ends(0xFF3A),
        spec_ends(0xFF3B) && spec_ends(0xFF40) && !spec_ends(0xFF41) && !spec_ends(0xFF5A),
        spec_ends(0xFF5B) && spec_ends(0xFF65) && !spec_ends(0xFF66),
        // Letters beyond ASCII: a German umlaut, a kanji, a rare kanji.
        !spec_ends(0xE4) && !spec_ends(0x65E5) && !spec_ends(0x20BB7),
{
}

/// MT-3, in values: which brackets end an address. One that closes none of the
/// address's own, wherever it stands: at the end or inside, after brackets that
/// were closed, and before others that open. One that opens before the address
/// does not count. One that is left open is kept, neither kind makes up for the
/// other, and the two kinds need not nest. After the bracket the next address
/// can start at once, and it counts its own brackets alone.
pub proof fn lemma_mt3_brackets_in_values()
    ensures
        spec_addresses(spec_codes("(http://a)"@)) == seq![(1int, 9int)],
        spec_addresses(spec_codes("[http://a/[b]]"@)) == seq![(1int, 13int)],
        spec_addresses(spec_codes("((http://a/b)"@)) == seq![(2int, 12int)],
        spec_addresses(spec_codes("http://a/b)c"@)) == seq![(0int, 10int)],
        spec_addresses(spec_codes("http://a/(b))(c)"@)) == seq![(0int, 12int)],
        spec_addresses(spec_codes("http://a/(b"@)) == seq![(0int, 11int)],
        spec_addresses(spec_codes("http://a/(]"@)) == seq![(0int, 10int)],
        spec_addresses(spec_codes("http://a/[)"@)) == seq![(0int, 10int)],
        spec_addresses(spec_codes("http://a/([)]"@)) == seq![(0int, 13int)],
        spec_addresses(spec_codes("http://a](http://b)"@)) == seq![(0int, 8int), (10int, 18int)],
        spec_addresses(spec_codes("http://a/(b http://c)"@)) == seq![(0int, 11int), (12int, 20int)],
{
    assert(spec_addresses(spec_codes("(http://a)"@)) == seq![(1int, 9int)]) by {
        reveal_strlit("(http://a)");
        assert(spec_codes("(http://a)"@) =~= seq![0x28u32] + spec_http() + seq![0x61u32, 0x29u32]);
        assert(spec_addresses(seq![0x28u32] + spec_http() + seq![0x61u32, 0x29u32]) == seq![
            (1int, 9int),
        ]) by (compute_only);
    }
    assert(spec_addresses(spec_codes("[http://a/[b]]"@)) == seq![(1int, 13int)]) by {
        reveal_strlit("[http://a/[b]]");
        assert(spec_codes("[http://a/[b]]"@) =~= seq![0x5Bu32] + spec_http() + seq![
            0x61u32,
            0x2Fu32,
            0x5Bu32,
            0x62u32,
            0x5Du32,
            0x5Du32,
        ]);
        assert(spec_addresses(
            seq![0x5Bu32] + spec_http() + seq![
                0x61u32,
                0x2Fu32,
                0x5Bu32,
                0x62u32,
                0x5Du32,
                0x5Du32,
            ],
        ) == seq![(1int, 13int)]) by (compute_only);
    }
    assert(spec_addresses(spec_codes("((http://a/b)"@)) == seq![(2int, 12int)]) by {
        reveal_strlit("((http://a/b)");
        assert(spec_codes("((http://a/b)"@) =~= seq![0x28u32, 0x28u32] + spec_http() + seq![
            0x61u32,
            0x2Fu32,
            0x62u32,
            0x29u32,
        ]);
        assert(spec_addresses(
            seq![0x28u32, 0x28u32] + spec_http() + seq![0x61u32, 0x2Fu32, 0x62u32, 0x29u32],
        ) == seq![(2int, 12int)]) by (compute_only);
    }
    assert(spec_addresses(spec_codes("http://a/b)c"@)) == seq![(0int, 10int)]) by {
        reveal_strlit("http://a/b)c");
        assert(spec_codes("http://a/b)c"@) =~= spec_http() + seq![
            0x61u32,
            0x2Fu32,
            0x62u32,
            0x29u32,
            0x63u32,
        ]);
        assert(spec_addresses(spec_http() + seq![0x61u32, 0x2Fu32, 0x62u32, 0x29u32, 0x63u32])
            == seq![(0int, 10int)]) by (compute_only);
    }
    assert(spec_addresses(spec_codes("http://a/(b))(c)"@)) == seq![(0int, 12int)]) by {
        reveal_strlit("http://a/(b))(c)");
        assert(spec_codes("http://a/(b))(c)"@) =~= spec_http() + seq![
            0x61u32,
            0x2Fu32,
            0x28u32,
            0x62u32,
            0x29u32,
            0x29u32,
            0x28u32,
            0x63u32,
            0x29u32,
        ]);
        assert(spec_addresses(
            spec_http() + seq![
                0x61u32,
                0x2Fu32,
                0x28u32,
                0x62u32,
                0x29u32,
                0x29u32,
                0x28u32,
                0x63u32,
                0x29u32,
            ],
        ) == seq![(0int, 12int)]) by (compute_only);
    }
    assert(spec_addresses(spec_codes("http://a/(b"@)) == seq![(0int, 11int)]) by {
        reveal_strlit("http://a/(b");
        assert(spec_codes("http://a/(b"@) =~= spec_http() + seq![
            0x61u32,
            0x2Fu32,
            0x28u32,
            0x62u32,
        ]);
        assert(spec_addresses(spec_http() + seq![0x61u32, 0x2Fu32, 0x28u32, 0x62u32]) == seq![
            (0int, 11int),
        ]) by (compute_only);
    }
    assert(spec_addresses(spec_codes("http://a/(]"@)) == seq![(0int, 10int)]) by {
        reveal_strlit("http://a/(]");
        assert(spec_codes("http://a/(]"@) =~= spec_http() + seq![
            0x61u32,
            0x2Fu32,
            0x28u32,
            0x5Du32,
        ]);
        assert(spec_addresses(spec_http() + seq![0x61u32, 0x2Fu32, 0x28u32, 0x5Du32]) == seq![
            (0int, 10int),
        ]) by (compute_only);
    }
    assert(spec_addresses(spec_codes("http://a/[)"@)) == seq![(0int, 10int)]) by {
        reveal_strlit("http://a/[)");
        assert(spec_codes("http://a/[)"@) =~= spec_http() + seq![
            0x61u32,
            0x2Fu32,
            0x5Bu32,
            0x29u32,
        ]);
        assert(spec_addresses(spec_http() + seq![0x61u32, 0x2Fu32, 0x5Bu32, 0x29u32]) == seq![
            (0int, 10int),
        ]) by (compute_only);
    }
    assert(spec_addresses(spec_codes("http://a/([)]"@)) == seq![(0int, 13int)]) by {
        reveal_strlit("http://a/([)]");
        assert(spec_codes("http://a/([)]"@) =~= spec_http() + seq![
            0x61u32,
            0x2Fu32,
            0x28u32,
            0x5Bu32,
            0x29u32,
            0x5Du32,
        ]);
        assert(spec_addresses(
            spec_http() + seq![0x61u32, 0x2Fu32, 0x28u32, 0x5Bu32, 0x29u32, 0x5Du32],
        ) == seq![(0int, 13int)]) by (compute_only);
    }
    assert(spec_addresses(spec_codes("http://a](http://b)"@)) == seq![(0int, 8int), (10int, 18int)])
        by {
        reveal_strlit("http://a](http://b)");
        assert(spec_codes("http://a](http://b)"@) =~= spec_http() + seq![0x61u32, 0x5Du32, 0x28u32]
            + spec_http() + seq![0x62u32, 0x29u32]);
        assert(spec_addresses(
            spec_http() + seq![0x61u32, 0x5Du32, 0x28u32] + spec_http() + seq![0x62u32, 0x29u32],
        ) == seq![(0int, 8int), (10int, 18int)]) by (compute_only);
    }
    assert(spec_addresses(spec_codes("http://a/(b http://c)"@)) == seq![
        (0int, 11int),
        (12int, 20int),
    ]) by {
        reveal_strlit("http://a/(b http://c)");
        assert(spec_codes("http://a/(b http://c)"@) =~= spec_http() + seq![
            0x61u32,
            0x2Fu32,
            0x28u32,
            0x62u32,
            0x20u32,
        ] + spec_http() + seq![0x63u32, 0x29u32]);
        assert(spec_addresses(
            spec_http() + seq![0x61u32, 0x2Fu32, 0x28u32, 0x62u32, 0x20u32] + spec_http() + seq![
                0x63u32,
                0x29u32,
            ],
        ) == seq![(0int, 11int), (12int, 20int)]) by (compute_only);
    }
}

/// MT-4, in values: what an address's end gives back. Every character that goes
/// back to the sentence, in a row; not a `/` or a `#`; marks before the bracket
/// that ends the address, and none behind a bracket that the address keeps. An
/// address in curly quotation marks (U+201C, U+201D) holds neither, also with a
/// comma before the closing one; an apostrophe (`'` or U+2019) inside an address
/// stays; and a French quotation (U+00AB, U+00BB) and an ellipsis (U+2026) end
/// as a sentence does.
pub proof fn lemma_mt4_what_is_given_back_in_values()
    ensures
        forall|code: u32| #![auto] spec_trails(code) <==> spec_sentence_mark(code),
        spec_addresses(
            spec_codes("https://a.org?!.,:;*_~'"@) + seq![
                0x2026u32,
                0xABu32,
                0xBBu32,
                0x2018u32,
                0x2019u32,
                0x201Au32,
                0x201Bu32,
                0x201Cu32,
                0x201Du32,
                0x201Eu32,
                0x201Fu32,
                0x2039u32,
                0x203Au32,
            ],
        ) == seq![(0int, 13int)],
        spec_addresses(spec_codes("https://a.org/#"@)) == seq![(0int, 15int)],
        spec_addresses(spec_codes("http://a/b.)."@)) == seq![(0int, 10int)],
        spec_addresses(spec_codes("http://a/(b).)."@)) == seq![(0int, 12int)],
        spec_addresses(spec_codes("http://a/(b.)."@)) == seq![(0int, 13int)],
        spec_addresses(seq![0x201Cu32] + spec_codes("https://example.org"@) + seq![0x201Du32])
            == seq![(1int, 20int)],
        spec_addresses(seq![0x201Cu32] + spec_codes("https://example.org,"@) + seq![0x201Du32])
            == seq![(1int, 20int)],
        spec_addresses(spec_codes("http://a/b'c"@)) == seq![(0int, 12int)],
        spec_addresses(spec_codes("http://a/b"@) + seq![0x2019u32] + spec_codes("c"@)) == seq![
            (0int, 12int),
        ],
        spec_addresses(seq![0xABu32] + spec_codes("http://a"@) + seq![0x2026u32, 0xBBu32]) == seq![
            (1int, 9int),
        ],
{
    assert(spec_addresses(
        spec_codes("https://a.org?!.,:;*_~'"@) + seq![
            0x2026u32,
            0xABu32,
            0xBBu32,
            0x2018u32,
            0x2019u32,
            0x201Au32,
            0x201Bu32,
            0x201Cu32,
            0x201Du32,
            0x201Eu32,
            0x201Fu32,
            0x2039u32,
            0x203Au32,
        ],
    ) == seq![(0int, 13int)]) by {
        reveal_strlit("https://a.org?!.,:;*_~'");
        assert(spec_codes("https://a.org?!.,:;*_~'"@) =~= spec_https() + seq![
            0x61u32,
            0x2Eu32,
            0x6Fu32,
            0x72u32,
            0x67u32,
            0x3Fu32,
            0x21u32,
            0x2Eu32,
            0x2Cu32,
            0x3Au32,
            0x3Bu32,
            0x2Au32,
            0x5Fu32,
            0x7Eu32,
            0x27u32,
        ]);
        assert(spec_addresses(
            (spec_https() + seq![
                0x61u32,
                0x2Eu32,
                0x6Fu32,
                0x72u32,
                0x67u32,
                0x3Fu32,
                0x21u32,
                0x2Eu32,
                0x2Cu32,
                0x3Au32,
                0x3Bu32,
                0x2Au32,
                0x5Fu32,
                0x7Eu32,
                0x27u32,
            ]) + seq![
                0x2026u32,
                0xABu32,
                0xBBu32,
                0x2018u32,
                0x2019u32,
                0x201Au32,
                0x201Bu32,
                0x201Cu32,
                0x201Du32,
                0x201Eu32,
                0x201Fu32,
                0x2039u32,
                0x203Au32,
            ],
        ) == seq![(0int, 13int)]) by (compute_only);
    }
    assert(spec_addresses(spec_codes("https://a.org/#"@)) == seq![(0int, 15int)]) by {
        reveal_strlit("https://a.org/#");
        assert(spec_codes("https://a.org/#"@) =~= spec_https() + seq![
            0x61u32,
            0x2Eu32,
            0x6Fu32,
            0x72u32,
            0x67u32,
            0x2Fu32,
            0x23u32,
        ]);
        assert(spec_addresses(
            spec_https() + seq![0x61u32, 0x2Eu32, 0x6Fu32, 0x72u32, 0x67u32, 0x2Fu32, 0x23u32],
        ) == seq![(0int, 15int)]) by (compute_only);
    }
    assert(spec_addresses(spec_codes("http://a/b.)."@)) == seq![(0int, 10int)]) by {
        reveal_strlit("http://a/b.).");
        assert(spec_codes("http://a/b.)."@) =~= spec_http() + seq![
            0x61u32,
            0x2Fu32,
            0x62u32,
            0x2Eu32,
            0x29u32,
            0x2Eu32,
        ]);
        assert(spec_addresses(
            spec_http() + seq![0x61u32, 0x2Fu32, 0x62u32, 0x2Eu32, 0x29u32, 0x2Eu32],
        ) == seq![(0int, 10int)]) by (compute_only);
    }
    assert(spec_addresses(spec_codes("http://a/(b).)."@)) == seq![(0int, 12int)]) by {
        reveal_strlit("http://a/(b).).");
        assert(spec_codes("http://a/(b).)."@) =~= spec_http() + seq![
            0x61u32,
            0x2Fu32,
            0x28u32,
            0x62u32,
            0x29u32,
            0x2Eu32,
            0x29u32,
            0x2Eu32,
        ]);
        assert(spec_addresses(
            spec_http() + seq![
                0x61u32,
                0x2Fu32,
                0x28u32,
                0x62u32,
                0x29u32,
                0x2Eu32,
                0x29u32,
                0x2Eu32,
            ],
        ) == seq![(0int, 12int)]) by (compute_only);
    }
    assert(spec_addresses(spec_codes("http://a/(b.)."@)) == seq![(0int, 13int)]) by {
        reveal_strlit("http://a/(b.).");
        assert(spec_codes("http://a/(b.)."@) =~= spec_http() + seq![
            0x61u32,
            0x2Fu32,
            0x28u32,
            0x62u32,
            0x2Eu32,
            0x29u32,
            0x2Eu32,
        ]);
        assert(spec_addresses(
            spec_http() + seq![0x61u32, 0x2Fu32, 0x28u32, 0x62u32, 0x2Eu32, 0x29u32, 0x2Eu32],
        ) == seq![(0int, 13int)]) by (compute_only);
    }
    assert(spec_addresses(seq![0x201Cu32] + spec_codes("https://example.org"@) + seq![0x201Du32])
        == seq![(1int, 20int)]) by {
        reveal_strlit("https://example.org");
        assert(spec_codes("https://example.org"@) =~= spec_https() + spec_example());
        assert(spec_addresses(seq![0x201Cu32] + (spec_https() + spec_example()) + seq![0x201Du32])
            == seq![(1int, 20int)]) by (compute_only);
    }
    assert(spec_addresses(seq![0x201Cu32] + spec_codes("https://example.org,"@) + seq![0x201Du32])
        == seq![(1int, 20int)]) by {
        reveal_strlit("https://example.org,");
        assert(spec_codes("https://example.org,"@) =~= spec_https() + spec_example() + seq![
            0x2Cu32,
        ]);
        assert(spec_addresses(
            seq![0x201Cu32] + (spec_https() + spec_example() + seq![0x2Cu32]) + seq![0x201Du32],
        ) == seq![(1int, 20int)]) by (compute_only);
    }
    assert(spec_addresses(spec_codes("http://a/b'c"@)) == seq![(0int, 12int)]) by {
        reveal_strlit("http://a/b'c");
        assert(spec_codes("http://a/b'c"@) =~= spec_http() + seq![
            0x61u32,
            0x2Fu32,
            0x62u32,
            0x27u32,
            0x63u32,
        ]);
        assert(spec_addresses(spec_http() + seq![0x61u32, 0x2Fu32, 0x62u32, 0x27u32, 0x63u32])
            == seq![(0int, 12int)]) by (compute_only);
    }
    assert(spec_addresses(spec_codes("http://a/b"@) + seq![0x2019u32] + spec_codes("c"@)) == seq![
        (0int, 12int),
    ]) by {
        reveal_strlit("http://a/b");
        reveal_strlit("c");
        assert(spec_codes("http://a/b"@) =~= spec_http() + seq![0x61u32, 0x2Fu32, 0x62u32]);
        assert(spec_codes("c"@) =~= seq![0x63u32]);
        assert(spec_addresses(
            (spec_http() + seq![0x61u32, 0x2Fu32, 0x62u32]) + seq![0x2019u32] + seq![0x63u32],
        ) == seq![(0int, 12int)]) by (compute_only);
    }
    assert(spec_addresses(seq![0xABu32] + spec_codes("http://a"@) + seq![0x2026u32, 0xBBu32])
        == seq![(1int, 9int)]) by {
        reveal_strlit("http://a");
        assert(spec_codes("http://a"@) =~= spec_http() + seq![0x61u32]);
        assert(spec_addresses(
            seq![0xABu32] + (spec_http() + seq![0x61u32]) + seq![0x2026u32, 0xBBu32],
        ) == seq![(1int, 9int)]) by (compute_only);
    }
}

/// MT-5, in values: a comma ends no address, so a scheme after one begins no
/// other, and a space does; a scheme that no address follows is skipped, and
/// the one right after it is found; one that an address follows is not,
/// whatever its name; a line break parts two addresses; and `www.`, a mail
/// address, another scheme, a scheme with an ellipsis (U+2026) and an IPv6
/// address in brackets are none, nor is an empty text.
pub proof fn lemma_mt5_the_scan_in_values()
    ensures
        spec_addresses(spec_codes("http://a,http://b http://c"@)) == seq![
            (0int, 17int),
            (18int, 26int),
        ],
        spec_addresses(spec_codes("http://-https://a.org"@)) == seq![(8int, 21int)],
        spec_addresses(spec_codes("http://http://a"@)) == seq![(0int, 15int)],
        spec_addresses(spec_codes("http://a."@) + seq![0x0Au32] + spec_codes("http://b."@)) == seq![
            (0int, 8int),
            (10int, 18int),
        ],
        spec_addresses(spec_codes("www.a.org a@b.org ftp://a"@)) == Seq::<(int, int)>::empty(),
        spec_addresses(
            spec_codes("https://"@) + seq![0x2026u32] + spec_codes(" http://[::1]:80/."@),
        ) == Seq::<(int, int)>::empty(),
        spec_addresses(Seq::<u32>::empty()) == Seq::<(int, int)>::empty(),
{
    assert(spec_addresses(spec_codes("http://a,http://b http://c"@)) == seq![
        (0int, 17int),
        (18int, 26int),
    ]) by {
        reveal_strlit("http://a,http://b http://c");
        assert(spec_codes("http://a,http://b http://c"@) =~= spec_http() + seq![0x61u32, 0x2Cu32]
            + spec_http() + seq![0x62u32, 0x20u32] + spec_http() + seq![0x63u32]);
        assert(spec_addresses(
            spec_http() + seq![0x61u32, 0x2Cu32] + spec_http() + seq![0x62u32, 0x20u32]
                + spec_http() + seq![0x63u32],
        ) == seq![(0int, 17int), (18int, 26int)]) by (compute_only);
    }
    assert(spec_addresses(spec_codes("http://-https://a.org"@)) == seq![(8int, 21int)]) by {
        reveal_strlit("http://-https://a.org");
        assert(spec_codes("http://-https://a.org"@) =~= spec_http() + seq![0x2Du32] + spec_https()
            + seq![0x61u32, 0x2Eu32, 0x6Fu32, 0x72u32, 0x67u32]);
        assert(spec_addresses(
            spec_http() + seq![0x2Du32] + spec_https() + seq![
                0x61u32,
                0x2Eu32,
                0x6Fu32,
                0x72u32,
                0x67u32,
            ],
        ) == seq![(8int, 21int)]) by (compute_only);
    }
    assert(spec_addresses(spec_codes("http://http://a"@)) == seq![(0int, 15int)]) by {
        reveal_strlit("http://http://a");
        assert(spec_codes("http://http://a"@) =~= spec_http() + spec_http() + seq![0x61u32]);
        assert(spec_addresses(spec_http() + spec_http() + seq![0x61u32]) == seq![(0int, 15int)])
            by (compute_only);
    }
    assert(spec_addresses(spec_codes("http://a."@) + seq![0x0Au32] + spec_codes("http://b."@))
        == seq![(0int, 8int), (10int, 18int)]) by {
        reveal_strlit("http://a.");
        reveal_strlit("http://b.");
        assert(spec_codes("http://a."@) =~= spec_http() + seq![0x61u32, 0x2Eu32]);
        assert(spec_codes("http://b."@) =~= spec_http() + seq![0x62u32, 0x2Eu32]);
        assert(spec_addresses(
            (spec_http() + seq![0x61u32, 0x2Eu32]) + seq![0x0Au32] + (spec_http() + seq![
                0x62u32,
                0x2Eu32,
            ]),
        ) == seq![(0int, 8int), (10int, 18int)]) by (compute_only);
    }
    assert(spec_addresses(spec_codes("www.a.org a@b.org ftp://a"@)) == Seq::<(int, int)>::empty())
        by {
        reveal_strlit("www.a.org a@b.org ftp://a");
        assert(spec_codes("www.a.org a@b.org ftp://a"@) =~= seq![
            0x77u32,
            0x77u32,
            0x77u32,
            0x2Eu32,
            0x61u32,
            0x2Eu32,
            0x6Fu32,
            0x72u32,
            0x67u32,
            0x20u32,
            0x61u32,
            0x40u32,
            0x62u32,
            0x2Eu32,
            0x6Fu32,
            0x72u32,
            0x67u32,
            0x20u32,
            0x66u32,
            0x74u32,
            0x70u32,
            0x3Au32,
            0x2Fu32,
            0x2Fu32,
            0x61u32,
        ]);
        assert(spec_addresses(
            seq![
                0x77u32,
                0x77u32,
                0x77u32,
                0x2Eu32,
                0x61u32,
                0x2Eu32,
                0x6Fu32,
                0x72u32,
                0x67u32,
                0x20u32,
                0x61u32,
                0x40u32,
                0x62u32,
                0x2Eu32,
                0x6Fu32,
                0x72u32,
                0x67u32,
                0x20u32,
                0x66u32,
                0x74u32,
                0x70u32,
                0x3Au32,
                0x2Fu32,
                0x2Fu32,
                0x61u32,
            ],
        ) == Seq::<(int, int)>::empty()) by (compute_only);
    }
    assert(spec_addresses(
        spec_codes("https://"@) + seq![0x2026u32] + spec_codes(" http://[::1]:80/."@),
    ) == Seq::<(int, int)>::empty()) by {
        reveal_strlit("https://");
        reveal_strlit(" http://[::1]:80/.");
        assert(spec_codes("https://"@) =~= spec_https());
        assert(spec_codes(" http://[::1]:80/."@) =~= seq![0x20u32] + spec_http() + seq![
            0x5Bu32,
            0x3Au32,
            0x3Au32,
            0x31u32,
            0x5Du32,
            0x3Au32,
            0x38u32,
            0x30u32,
            0x2Fu32,
            0x2Eu32,
        ]);
        assert(spec_addresses(
            spec_https() + seq![0x2026u32] + (seq![0x20u32] + spec_http() + seq![
                0x5Bu32,
                0x3Au32,
                0x3Au32,
                0x31u32,
                0x5Du32,
                0x3Au32,
                0x38u32,
                0x30u32,
                0x2Fu32,
                0x2Eu32,
            ]),
        ) == Seq::<(int, int)>::empty()) by (compute_only);
    }
    assert(spec_addresses(Seq::<u32>::empty()) == Seq::<(int, int)>::empty()) by {
        assert(spec_addresses(Seq::<u32>::empty()) == Seq::<(int, int)>::empty()) by (compute_only);
    }
}

/// MT-6. The parsed body of the values below: thirty tokens that do not
/// balance, with a text before and after each of these. A `Close` that closes
/// nothing (0); a `p` (2 to 22) with an `a` (4 to 10) that holds a `b`
/// (6 to 8), a `code` (12 to 14), and a `pre` (15 to 20) that holds a `code`
/// (16 to 18); a second `Close` that closes nothing (23); an SVG `a`, which the
/// parser writes as `svg:a` (25 to 27); and an `a` that is never closed (28).
pub closed spec fn spec_example_body(tokens: Seq<HtmlToken>) -> bool {
    &&& tokens.len() == 30
    &&& tokens[0] is Close
    &&& tokens[1] is Text
    &&& spec_opens(tokens[2], "p"@)
    &&& tokens[3] is Text
    &&& spec_opens(tokens[4], "a"@)
    &&& tokens[5] is Text
    &&& spec_opens(tokens[6], "b"@)
    &&& tokens[7] is Text
    &&& tokens[8] is Close
    &&& tokens[9] is Text
    &&& tokens[10] is Close
    &&& tokens[11] is Text
    &&& spec_opens(tokens[12], "code"@)
    &&& tokens[13] is Text
    &&& tokens[14] is Close
    &&& spec_opens(tokens[15], "pre"@)
    &&& spec_opens(tokens[16], "code"@)
    &&& tokens[17] is Text
    &&& tokens[18] is Close
    &&& tokens[19] is Text
    &&& tokens[20] is Close
    &&& tokens[21] is Text
    &&& tokens[22] is Close
    &&& tokens[23] is Close
    &&& tokens[24] is Text
    &&& spec_opens(tokens[25], "svg:a"@)
    &&& tokens[26] is Text
    &&& tokens[27] is Close
    &&& spec_opens(tokens[28], "a"@)
    &&& tokens[29] is Text
}

/// MT-6, in values: of the example's texts, those at 1, 3, 11, 21, 24 and 26
/// are looked through, and those at 5, 7, 9, 13, 17, 19 and 29 are not.
pub proof fn lemma_mt6_a_body_in_values(tokens: Seq<HtmlToken>)
    requires
        spec_example_body(tokens),
    ensures
        forall|at: int|
            0 <= at < 30 ==> (#[trigger] spec_looked(tokens, at) <==> at == 1 || at == 3 || at == 11
                || at == 21 || at == 24 || at == 26),
{
    reveal_strlit("a");
    reveal_strlit("b");
    reveal_strlit("p");
    reveal_strlit("code");
    reveal_strlit("pre");
    reveal_strlit("svg:a");
    assert(spec_inside(tokens, 0) == 0);
    assert(spec_inside(tokens, 1) == 0);
    assert(spec_inside(tokens, 2) == 0);
    assert(spec_inside(tokens, 3) == 0);
    assert(spec_inside(tokens, 4) == 0);
    assert(spec_inside(tokens, 5) == 1);
    assert(spec_inside(tokens, 6) == 1);
    assert(spec_inside(tokens, 7) == 2);
    assert(spec_inside(tokens, 8) == 2);
    assert(spec_inside(tokens, 9) == 1);
    assert(spec_inside(tokens, 10) == 1);
    assert(spec_inside(tokens, 11) == 0);
    assert(spec_inside(tokens, 12) == 0);
    assert(spec_inside(tokens, 13) == 1);
    assert(spec_inside(tokens, 14) == 1);
    assert(spec_inside(tokens, 15) == 0);
    assert(spec_inside(tokens, 16) == 1);
    assert(spec_inside(tokens, 17) == 2);
    assert(spec_inside(tokens, 18) == 2);
    assert(spec_inside(tokens, 19) == 1);
    assert(spec_inside(tokens, 20) == 1);
    assert(spec_inside(tokens, 21) == 0);
    assert(spec_inside(tokens, 22) == 0);
    assert(spec_inside(tokens, 23) == 0);
    assert(spec_inside(tokens, 24) == 0);
    assert(spec_inside(tokens, 25) == 0);
    assert(spec_inside(tokens, 26) == 0);
    assert(spec_inside(tokens, 27) == 0);
    assert(spec_inside(tokens, 28) == 0);
    assert(spec_inside(tokens, 29) == 1);
    assert forall|at: int| 0 <= at < 30 implies (#[trigger] spec_looked(tokens, at) <==> at == 1
        || at == 3 || at == 11 || at == 21 || at == 24 || at == 26) by {
        assert(at == 0 || at == 1 || at == 2 || at == 3 || at == 4 || at == 5 || at == 6 || at == 7
            || at == 8 || at == 9 || at == 10 || at == 11 || at == 12 || at == 13 || at == 14 || at
            == 15 || at == 16 || at == 17 || at == 18 || at == 19 || at == 20 || at == 21 || at
            == 22 || at == 23 || at == 24 || at == 25 || at == 26 || at == 27 || at == 28 || at
            == 29);
    }
}

/// MT-7. An emoji of one character that is drawn as emoji by itself, for the
/// values below.
pub closed spec fn spec_lone(code: u32) -> EmojiChar {
    spec_char(code, true, true, true)
}

/// MT-7. A character that is no emoji and starts a cluster, for the values
/// below.
pub closed spec fn spec_plain(code: u32) -> EmojiChar {
    spec_char(code, false, false, true)
}

/// MT-7. A character that is no emoji and goes on with the cluster before it,
/// for the values below.
pub closed spec fn spec_joined(code: u32) -> EmojiChar {
    spec_char(code, false, false, false)
}

/// MT-7, in values. Only emoji are: a grinning face; a heart with U+FE0F; the
/// keycap 1; a flag; two families of seven characters each, which are two
/// emoji; two faces with a space, a line break and an ideographic space around
/// them; a face after CR LF, which is one cluster; ten faces, also with a space
/// between each two. Not only emoji are: nothing; white space; a heart alone or
/// with U+FE0E, which are text; the digit 1; a face and a letter, a zero-width
/// space or a space that carries an accent; and eleven faces, together or
/// apart.
pub proof fn lemma_mt7_only_emoji_in_values()
    ensures
        MOST_EMOJI == 10,
        spec_only_emoji(seq![spec_lone(0x1F600)]),
        spec_only_emoji(seq![spec_char(0x2764, true, false, true), spec_joined(0xFE0F)]),
        spec_only_emoji(
            seq![spec_char(0x31, true, false, true), spec_joined(0xFE0F), spec_joined(0x20E3)],
        ),
        spec_only_emoji(seq![spec_lone(0x1F1E9), spec_char(0x1F1EA, true, true, false)]),
        spec_only_emoji(
            seq![
                spec_lone(0x1F468),
                spec_joined(0x200D),
                spec_char(0x1F469, true, true, false),
                spec_joined(0x200D),
                spec_char(0x1F467, true, true, false),
                spec_joined(0x200D),
                spec_char(0x1F466, true, true, false),
                spec_lone(0x1F468),
                spec_joined(0x200D),
                spec_char(0x1F469, true, true, false),
                spec_joined(0x200D),
                spec_char(0x1F467, true, true, false),
                spec_joined(0x200D),
                spec_char(0x1F466, true, true, false),
            ],
        ),
        spec_only_emoji(
            seq![
                spec_plain(0x20),
                spec_lone(0x1F600),
                spec_plain(0x0A),
                spec_lone(0x1F600),
                spec_plain(0x3000),
            ],
        ),
        spec_only_emoji(seq![spec_plain(0x0D), spec_joined(0x0A), spec_lone(0x1F600)]),
        spec_only_emoji(Seq::new(10, |_k: int| spec_lone(0x1F600))),
        spec_only_emoji(
            Seq::new(
                19,
                |k: int|
                    if k % 2 == 0 {
                        spec_lone(0x1F600)
                    } else {
                        spec_plain(0x20)
                    },
            ),
        ),
        !spec_only_emoji(Seq::<EmojiChar>::empty()),
        !spec_only_emoji(seq![spec_plain(0x20), spec_plain(0x0A)]),
        !spec_only_emoji(seq![spec_char(0x2764, true, false, true)]),
        !spec_only_emoji(seq![spec_char(0x2764, true, false, true), spec_joined(0xFE0E)]),
        !spec_only_emoji(seq![spec_char(0x31, true, false, true)]),
        !spec_only_emoji(seq![spec_lone(0x1F600), spec_plain(0x61)]),
        !spec_only_emoji(seq![spec_lone(0x1F600), spec_plain(0x200B)]),
        !spec_only_emoji(seq![spec_plain(0x20), spec_joined(0x0301), spec_lone(0x1F600)]),
        !spec_only_emoji(Seq::new(11, |_k: int| spec_lone(0x1F600))),
        !spec_only_emoji(
            Seq::new(
                21,
                |k: int|
                    if k % 2 == 0 {
                        spec_lone(0x1F600)
                    } else {
                        spec_plain(0x20)
                    },
            ),
        ),
{
    assert(spec_only_emoji(seq![spec_lone(0x1F600)])) by {
        let text = seq![spec_lone(0x1F600)];
        lemma_only(text, 1);
        lemma_drawn(text);
        reveal_with_fuel(spec_emoji_count, 2);
        reveal_with_fuel(spec_nothing_else, 2);
    }
    assert(spec_only_emoji(seq![spec_char(0x2764, true, false, true), spec_joined(0xFE0F)])) by {
        let text = seq![spec_char(0x2764, true, false, true), spec_joined(0xFE0F)];
        lemma_only(text, 2);
        lemma_drawn(text);
        reveal_with_fuel(spec_emoji_count, 3);
        reveal_with_fuel(spec_nothing_else, 3);
    }
    assert(spec_only_emoji(
        seq![spec_char(0x31, true, false, true), spec_joined(0xFE0F), spec_joined(0x20E3)],
    )) by {
        let text = seq![
            spec_char(0x31, true, false, true),
            spec_joined(0xFE0F),
            spec_joined(0x20E3),
        ];
        lemma_only(text, 3);
        lemma_drawn(text);
        reveal_with_fuel(spec_emoji_count, 4);
        reveal_with_fuel(spec_nothing_else, 4);
    }
    assert(spec_only_emoji(seq![spec_lone(0x1F1E9), spec_char(0x1F1EA, true, true, false)])) by {
        let text = seq![spec_lone(0x1F1E9), spec_char(0x1F1EA, true, true, false)];
        lemma_only(text, 2);
        lemma_drawn(text);
        reveal_with_fuel(spec_emoji_count, 3);
        reveal_with_fuel(spec_nothing_else, 3);
    }
    assert(spec_only_emoji(
        seq![
            spec_lone(0x1F468),
            spec_joined(0x200D),
            spec_char(0x1F469, true, true, false),
            spec_joined(0x200D),
            spec_char(0x1F467, true, true, false),
            spec_joined(0x200D),
            spec_char(0x1F466, true, true, false),
            spec_lone(0x1F468),
            spec_joined(0x200D),
            spec_char(0x1F469, true, true, false),
            spec_joined(0x200D),
            spec_char(0x1F467, true, true, false),
            spec_joined(0x200D),
            spec_char(0x1F466, true, true, false),
        ],
    )) by {
        let text = seq![
            spec_lone(0x1F468),
            spec_joined(0x200D),
            spec_char(0x1F469, true, true, false),
            spec_joined(0x200D),
            spec_char(0x1F467, true, true, false),
            spec_joined(0x200D),
            spec_char(0x1F466, true, true, false),
            spec_lone(0x1F468),
            spec_joined(0x200D),
            spec_char(0x1F469, true, true, false),
            spec_joined(0x200D),
            spec_char(0x1F467, true, true, false),
            spec_joined(0x200D),
            spec_char(0x1F466, true, true, false),
        ];
        lemma_only(text, 14);
        lemma_drawn(text);
        reveal_with_fuel(spec_emoji_count, 15);
        reveal_with_fuel(spec_nothing_else, 15);
    }
    assert(spec_only_emoji(
        seq![
            spec_plain(0x20),
            spec_lone(0x1F600),
            spec_plain(0x0A),
            spec_lone(0x1F600),
            spec_plain(0x3000),
        ],
    )) by {
        let text = seq![
            spec_plain(0x20),
            spec_lone(0x1F600),
            spec_plain(0x0A),
            spec_lone(0x1F600),
            spec_plain(0x3000),
        ];
        lemma_only(text, 5);
        lemma_drawn(text);
        reveal_with_fuel(spec_emoji_count, 6);
        reveal_with_fuel(spec_nothing_else, 6);
    }
    assert(spec_only_emoji(seq![spec_plain(0x0D), spec_joined(0x0A), spec_lone(0x1F600)])) by {
        let text = seq![spec_plain(0x0D), spec_joined(0x0A), spec_lone(0x1F600)];
        lemma_only(text, 3);
        lemma_drawn(text);
        reveal_with_fuel(spec_emoji_count, 4);
        reveal_with_fuel(spec_nothing_else, 4);
    }
    assert(!spec_only_emoji(Seq::<EmojiChar>::empty())) by {
        let text = Seq::<EmojiChar>::empty();
        lemma_only(text, 0);
        lemma_drawn(text);
        reveal_with_fuel(spec_emoji_count, 1);
        reveal_with_fuel(spec_nothing_else, 1);
    }
    assert(!spec_only_emoji(seq![spec_plain(0x20), spec_plain(0x0A)])) by {
        let text = seq![spec_plain(0x20), spec_plain(0x0A)];
        lemma_only(text, 2);
        lemma_drawn(text);
        reveal_with_fuel(spec_emoji_count, 3);
        reveal_with_fuel(spec_nothing_else, 3);
    }
    assert(!spec_only_emoji(seq![spec_char(0x2764, true, false, true)])) by {
        let text = seq![spec_char(0x2764, true, false, true)];
        lemma_only(text, 1);
        lemma_drawn(text);
        reveal_with_fuel(spec_emoji_count, 2);
        reveal_with_fuel(spec_nothing_else, 2);
    }
    assert(!spec_only_emoji(seq![spec_char(0x2764, true, false, true), spec_joined(0xFE0E)])) by {
        let text = seq![spec_char(0x2764, true, false, true), spec_joined(0xFE0E)];
        lemma_only(text, 2);
        lemma_drawn(text);
        reveal_with_fuel(spec_emoji_count, 3);
        reveal_with_fuel(spec_nothing_else, 3);
    }
    assert(!spec_only_emoji(seq![spec_char(0x31, true, false, true)])) by {
        let text = seq![spec_char(0x31, true, false, true)];
        lemma_only(text, 1);
        lemma_drawn(text);
        reveal_with_fuel(spec_emoji_count, 2);
        reveal_with_fuel(spec_nothing_else, 2);
    }
    assert(!spec_only_emoji(seq![spec_lone(0x1F600), spec_plain(0x61)])) by {
        let text = seq![spec_lone(0x1F600), spec_plain(0x61)];
        lemma_only(text, 2);
        lemma_drawn(text);
        reveal_with_fuel(spec_emoji_count, 3);
        reveal_with_fuel(spec_nothing_else, 3);
    }
    assert(!spec_only_emoji(seq![spec_lone(0x1F600), spec_plain(0x200B)])) by {
        let text = seq![spec_lone(0x1F600), spec_plain(0x200B)];
        lemma_only(text, 2);
        lemma_drawn(text);
        reveal_with_fuel(spec_emoji_count, 3);
        reveal_with_fuel(spec_nothing_else, 3);
    }
    assert(!spec_only_emoji(seq![spec_plain(0x20), spec_joined(0x0301), spec_lone(0x1F600)])) by {
        let text = seq![spec_plain(0x20), spec_joined(0x0301), spec_lone(0x1F600)];
        lemma_only(text, 3);
        lemma_drawn(text);
        reveal_with_fuel(spec_emoji_count, 4);
        reveal_with_fuel(spec_nothing_else, 4);
    }
    assert(spec_only_emoji(Seq::new(10, |_k: int| spec_lone(0x1F600)))) by {
        let text = Seq::new(10, |_k: int| spec_lone(0x1F600));
        lemma_only(text, 10);
        lemma_count_all(text, 10);
    }
    assert(!spec_only_emoji(Seq::new(11, |_k: int| spec_lone(0x1F600)))) by {
        let text = Seq::new(11, |_k: int| spec_lone(0x1F600));
        lemma_only(text, 11);
        lemma_count_all(text, 11);
    }
    assert(spec_only_emoji(
        Seq::new(
            19,
            |k: int|
                if k % 2 == 0 {
                    spec_lone(0x1F600)
                } else {
                    spec_plain(0x20)
                },
        ),
    )) by {
        let text = Seq::new(
            19,
            |k: int|
                if k % 2 == 0 {
                    spec_lone(0x1F600)
                } else {
                    spec_plain(0x20)
                },
        );
        lemma_only(text, 19);
        lemma_every_other(text, 19);
    }
    assert(!spec_only_emoji(
        Seq::new(
            21,
            |k: int|
                if k % 2 == 0 {
                    spec_lone(0x1F600)
                } else {
                    spec_plain(0x20)
                },
        ),
    )) by {
        let text = Seq::new(
            21,
            |k: int|
                if k % 2 == 0 {
                    spec_lone(0x1F600)
                } else {
                    spec_plain(0x20)
                },
        );
        lemma_only(text, 21);
        lemma_every_other(text, 21);
    }
}

/// MT-7. White space counts for nothing: a white-space character put into a
/// text, or taken out of it, where a cluster starts changes no answer.
pub proof fn lemma_mt7_white_space_counts_for_nothing(
    before: Seq<EmojiChar>,
    space: EmojiChar,
    after: Seq<EmojiChar>,
)
    requires
        spec_white(space.code),
        !space.emoji,
        space.starts_cluster,
        after.len() == 0 || after[0].starts_cluster,
    ensures
        spec_only_emoji(before.push(space) + after) == spec_only_emoji(before + after),
{
    let alone = seq![space];
    let with = before + alone;
    let n = before.len() as int;
    let m = after.len() as int;
    assert(before.push(space) =~= with);
    lemma_drawn(alone);
    reveal_with_fuel(spec_emoji_count, 2);
    reveal_with_fuel(spec_nothing_else, 2);
    lemma_parts(before, alone, n + 1);
    lemma_parts(with, after, n + 1 + m);
    lemma_parts(before, after, n + m);
    lemma_only(with + after, n + 1 + m);
    lemma_only(before + after, n + m);
}

// Matrix names typed as text (D269), MT-9 to MT-16. What follows adds to the
// functions above and changes none of them. The rule is in the functions up to
// `spec_names`, in D269's order; `spec_reads_as_uri`, `spec_reads_as_user` and
// `spec_reads_as_room` say it a second time, without a scan.
/// MT-9. What a Matrix name that somebody typed is.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum NameKind {
    /// A `matrix:` URI.
    Uri,
    /// A user ID.
    User,
    /// A room alias.
    Room,
}

/// Where a Matrix name stands in a text, and what it is.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct MatrixName {
    /// The place of its first character among the text's characters.
    pub from: usize,
    /// The place after its last character.
    pub to: usize,
    /// What it is.
    pub kind: NameKind,
}

/// MT-9. Whether the character at `at` belongs to one of the stretches `taken`.
/// One that ends where it starts, or before, holds none.
pub closed spec fn spec_taken(taken: Seq<Address>, at: int) -> bool
    decreases taken.len(),
{
    if taken.len() == 0 {
        false
    } else {
        (taken.last().from <= at && at < taken.last().to) || spec_taken(taken.drop_last(), at)
    }
}

/// MT-9. The text as a name reads it: a character that belongs to a web address
/// is a space there, so a name starts in none, reaches into none and ends
/// before one. What stands right before a name is asked of the text itself.
pub closed spec fn spec_outside(text: Seq<u32>, taken: Seq<Address>) -> Seq<u32> {
    Seq::new(
        text.len(),
        |k: int|
            if spec_taken(taken, k) {
                0x20u32
            } else {
                text[k]
            },
    )
}

/// MT-10. Whether `matrix:` stands at `at`, in any ASCII case.
pub closed spec fn spec_matrix(text: Seq<u32>, at: int) -> bool {
    &&& 0 <= at
    &&& at + 7 <= text.len()
    &&& spec_small(text[at]) == 0x6D
    &&& spec_small(text[at + 1]) == 0x61
    &&& spec_small(text[at + 2]) == 0x74
    &&& spec_small(text[at + 3]) == 0x72
    &&& spec_small(text[at + 4]) == 0x69
    &&& spec_small(text[at + 5]) == 0x78
    &&& text[at + 6] == 0x3A
}

/// MT-10. Whether the text has the character `code` at `at`.
pub closed spec fn spec_has(text: Seq<u32>, at: int, code: u32) -> bool {
    0 <= at < text.len() && text[at] == code
}

/// MT-10. How many characters the type that stands at `at` has, with its `/`:
/// `u/`, `r/`, `roomid/`, `user/` or `room/`, in small letters as the parser
/// reads them, and 0 where none stands.
pub closed spec fn spec_type(text: Seq<u32>, at: int) -> int {
    if spec_has(text, at, 0x75) && spec_has(text, at + 1, 0x2F) {
        2
    } else if spec_has(text, at, 0x72) && spec_has(text, at + 1, 0x2F) {
        2
    } else if spec_has(text, at, 0x75) && spec_has(text, at + 1, 0x73) && spec_has(
        text,
        at + 2,
        0x65,
    ) && spec_has(text, at + 3, 0x72) && spec_has(text, at + 4, 0x2F) {
        5
    } else if spec_has(text, at, 0x72) && spec_has(text, at + 1, 0x6F) && spec_has(
        text,
        at + 2,
        0x6F,
    ) && spec_has(text, at + 3, 0x6D) {
        if spec_has(text, at + 4, 0x2F) {
            5
        } else if spec_has(text, at + 4, 0x69) && spec_has(text, at + 5, 0x64) && spec_has(
            text,
            at + 6,
            0x2F,
        ) {
            7
        } else {
            0
        }
    } else {
        0
    }
}

/// MT-10. Whether a character may stand right after a URI's type: one that may
/// stand right after an address's scheme (MT-2), `_`, `%`, `-`, `.`, `=` or `+`.
/// A bridge's names start with `_`, Matrix clients write a letter beyond ASCII
/// with `%`, a room ID of room version 12 can start with `-`, and a user ID with
/// any of the last four (MT-11).
pub closed spec fn spec_opens_id(code: u32) -> bool {
    ||| spec_follows(code)
    ||| code == 0x5F
    ||| code == 0x25
    ||| code == 0x2D
    ||| code == 0x2E
    ||| code == 0x3D
    ||| code == 0x2B
}

/// MT-10. The place after the `matrix:` URI that starts at `at`, or `at` where
/// none starts. It ends as an address does (MT-3, MT-4), and something of it is
/// left after its type. `seen` is the text as `spec_outside` has it.
pub closed spec fn spec_uri_to(text: Seq<u32>, seen: Seq<u32>, at: int) -> int {
    let first = at + 7 + spec_type(seen, at + 7);
    if spec_matrix(seen, at) && spec_type(seen, at + 7) > 0 && first < seen.len() && spec_opens_id(
        seen[first],
    ) && !(at > 0 && spec_letter_or_digit(text[at - 1])) {
        let to = spec_kept(seen, at, spec_end(seen, first, 0, 0));
        if to > first {
            to
        } else {
            at
        }
    } else {
        at
    }
}

/// MT-11, MT-12. Whether a character right before an `@` or `#` keeps it from
/// starting a name: an ASCII letter or digit, `_`, `.`, `-`, `+`, `/`, `=`, `%`,
/// `&`, `@`, `#` or `:`. So neither a mail address nor part of a path is one.
pub closed spec fn spec_glues(code: u32) -> bool {
    ||| spec_letter_or_digit(code)
    ||| code == 0x5F
    ||| code == 0x2E
    ||| code == 0x2D
    ||| code == 0x2B
    ||| code == 0x2F
    ||| code == 0x3D
    ||| code == 0x25
    ||| code == 0x26
    ||| code == 0x40
    ||| code == 0x23
    ||| code == 0x3A
}

/// MT-11. Whether a character may stand between the `@` and the `:` of a user
/// ID: an ASCII letter or digit, `.`, `_`, `=`, `-`, `/` or `+`.
pub closed spec fn spec_in_user(code: u32) -> bool {
    ||| spec_letter_or_digit(code)
    ||| code == 0x2E
    ||| code == 0x5F
    ||| code == 0x3D
    ||| code == 0x2D
    ||| code == 0x2F
    ||| code == 0x2B
}

/// MT-12. Whether a character may stand between the `#` and the `:` of a room
/// alias: any but `:`, `,`, `(`, `)`, `[`, `]` and those that end an address
/// (MT-3).
pub closed spec fn spec_in_alias(code: u32) -> bool {
    &&& code != 0x3A
    &&& code != 0x2C
    &&& code != 0x28
    &&& code != 0x29
    &&& code != 0x5B
    &&& code != 0x5D
    &&& !spec_ends(code)
}

/// MT-11, MT-12. The place at or after `at` of the first character that may not
/// stand before the `:` of a room alias (`room`) or of a user ID, or the text's
/// length.
pub closed spec fn spec_colon_at(text: Seq<u32>, at: int, room: bool) -> int
    decreases text.len() - at,
{
    if at >= text.len() {
        text.len() as int
    } else if (room && spec_in_alias(text[at])) || (!room && spec_in_user(text[at])) {
        spec_colon_at(text, at + 1, room)
    } else {
        at
    }
}

/// MT-13. The place after the last of the characters from `at` on that can end
/// a server's name, reading its labels from the left, or `best` where none can.
///
/// `dotted` says whether a dot stands before the label that is read, `lettered`
/// whether that label starts with a letter, and `fresh` whether nothing of it
/// is read yet. A label holds ASCII letters, digits and `-`, and neither starts
/// nor ends with a `-`. The name can end after a letter or digit of the second
/// label or a later one, when that label starts with a letter and the letter or
/// digit is not its first character: the last label has two or more.
pub closed spec fn spec_host_end(
    text: Seq<u32>,
    at: int,
    dotted: bool,
    lettered: bool,
    fresh: bool,
    best: int,
) -> int
    decreases text.len() - at,
{
    if at >= text.len() {
        best
    } else if spec_letter_or_digit(text[at]) {
        let starts = if fresh {
            text[at] > 0x39
        } else {
            lettered
        };
        spec_host_end(
            text,
            at + 1,
            dotted,
            starts,
            false,
            if dotted && starts && !fresh {
                at + 1
            } else {
                best
            },
        )
    } else if text[at] == 0x2D && !fresh {
        spec_host_end(text, at + 1, dotted, lettered, false, best)
    } else if text[at] == 0x2E && !fresh && text[at - 1] != 0x2D {
        spec_host_end(text, at + 1, true, false, true, best)
    } else {
        best
    }
}

/// MT-13. The place at or after `at` of the first character that is no ASCII
/// digit, or the text's length.
pub closed spec fn spec_digits_end(text: Seq<u32>, at: int) -> int
    decreases text.len() - at,
{
    if at >= text.len() {
        text.len() as int
    } else if 0x30 <= text[at] <= 0x39 {
        spec_digits_end(text, at + 1)
    } else {
        at
    }
}

/// MT-13. The place after the server name that starts at `at`, or `at` where
/// none starts: the longest run of two or more labels, and then, if they
/// follow, `:` and one to five digits that no other digit follows.
pub closed spec fn spec_server_end(text: Seq<u32>, at: int) -> int {
    let host = spec_host_end(text, at, false, false, true, at);
    let port = spec_digits_end(text, host + 1);
    if host > at && spec_has(text, host, 0x3A) && 1 <= port - (host + 1) <= 5 {
        port
    } else {
        host
    }
}

/// MT-11, MT-12. The place after the room alias (`room`) or user ID whose `#`
/// or `@` stands at `at`, or `at` where the text goes on otherwise: one or more
/// characters that may stand before the `:`, then `:` and a server name.
pub closed spec fn spec_id_to(text: Seq<u32>, at: int, room: bool) -> int {
    let colon = spec_colon_at(text, at + 1, room);
    if colon > at + 1 && spec_has(text, colon, 0x3A) && spec_server_end(text, colon + 1) > colon
        + 1 {
        spec_server_end(text, colon + 1)
    } else {
        at
    }
}

/// MT-10 to MT-12. The name that can start at `at`: the place after it, and
/// what it is.
pub closed spec fn spec_name_at(text: Seq<u32>, seen: Seq<u32>, at: int) -> Option<
    (int, NameKind),
> {
    if spec_uri_to(text, seen, at) > at {
        Some((spec_uri_to(text, seen, at), NameKind::Uri))
    } else if at > 0 && spec_glues(text[at - 1]) {
        None
    } else if spec_has(seen, at, 0x40) && spec_id_to(seen, at, false) > at {
        Some((spec_id_to(seen, at, false), NameKind::User))
    } else if spec_has(seen, at, 0x23) && spec_id_to(seen, at, true) > at {
        Some((spec_id_to(seen, at, true), NameKind::Room))
    } else {
        None
    }
}

/// MT-14. The names that start before place `upto`, each as its start, its end
/// and what it is, scanning from the left: a place where a name can start
/// begins one unless it is inside the one before.
pub closed spec fn spec_names_before(text: Seq<u32>, seen: Seq<u32>, upto: int) -> Seq<
    (int, int, NameKind),
>
    decreases upto,
{
    if upto <= 0 {
        Seq::empty()
    } else {
        let at = upto - 1;
        let found = spec_names_before(text, seen, at);
        match spec_name_at(text, seen, at) {
            Some((to, kind)) => if found.len() == 0 || found.last().1 <= at {
                found.push((at, to, kind))
            } else {
                found
            },
            None => found,
        }
    }
}

/// MT-9 to MT-14. The Matrix names of a text outside the stretches `taken`.
pub closed spec fn spec_names(text: Seq<u32>, taken: Seq<Address>) -> Seq<(int, int, NameKind)> {
    spec_names_before(text, spec_outside(text, taken), text.len() as int)
}

/// The starts and ends of an answer, as numbers, and what each name is.
pub closed spec fn spec_name_places(found: Seq<MatrixName>) -> Seq<(int, int, NameKind)> {
    Seq::new(found.len(), |k: int| (found[k].from as int, found[k].to as int, found[k].kind))
}

/// MT-10 to MT-13, a second time: whether a code point is an ASCII letter or
/// digit.
pub closed spec fn spec_alphanumeric(code: u32) -> bool {
    ||| 0x30 <= code <= 0x39
    ||| 0x41 <= code <= 0x5A
    ||| 0x61 <= code <= 0x7A
}

/// MT-11, MT-12, a second time: whether a character right before an `@` or `#`
/// lets it start a name, by its code, from the lowest to the highest.
pub closed spec fn spec_lets_start(code: u32) -> bool {
    ||| code <= 0x22
    ||| code == 0x24
    ||| 0x27 <= code <= 0x2A
    ||| code == 0x2C
    ||| 0x3B <= code <= 0x3C
    ||| 0x3E <= code <= 0x3F
    ||| 0x5B <= code <= 0x5E
    ||| code == 0x60
    ||| 0x7B <= code
}

/// MT-11, a second time: whether a character may stand before the `:` of a user
/// ID, by its code, from the lowest to the highest.
pub closed spec fn spec_user_holds(code: u32) -> bool {
    ||| code == 0x2B
    ||| 0x2D <= code <= 0x39
    ||| code == 0x3D
    ||| 0x41 <= code <= 0x5A
    ||| code == 0x5F
    ||| 0x61 <= code <= 0x7A
}

/// MT-12, a second time: whether a character may stand before the `:` of a room
/// alias: those that an address may hold (`spec_holds`), by their codes, without
/// the four brackets, the comma and the colon.
pub closed spec fn spec_alias_holds(code: u32) -> bool {
    &&& spec_holds(code)
    &&& !(0x28 <= code <= 0x29)
    &&& !(code == 0x2C || code == 0x3A)
    &&& !(code == 0x5B || code == 0x5D)
}

/// MT-10, a second time: whether the type of a URI stands at `at`, with its
/// `/`, and ends before `first`.
pub closed spec fn spec_reads_as_type(text: Seq<u32>, at: int, first: int) -> bool {
    &&& 0 <= at
    &&& first <= text.len()
    &&& {
        ||| (first == at + 2 && (text[at] == 0x72 || text[at] == 0x75) && text[at + 1] == 0x2F)
        ||| (first == at + 5 && text[at] == 0x72 && text[at + 1] == 0x6F && text[at + 2] == 0x6F
            && text[at + 3] == 0x6D && text[at + 4] == 0x2F)
        ||| (first == at + 5 && text[at] == 0x75 && text[at + 1] == 0x73 && text[at + 2] == 0x65
            && text[at + 3] == 0x72 && text[at + 4] == 0x2F)
        ||| (first == at + 7 && text[at] == 0x72 && text[at + 1] == 0x6F && text[at + 2] == 0x6F
            && text[at + 3] == 0x6D && text[at + 4] == 0x69 && text[at + 5] == 0x64 && text[at + 6]
            == 0x2F)
    }
}

/// MT-10, a second time: whether a URI's identifier may start with a character,
/// by its code, from the lowest to the highest.
pub closed spec fn spec_may_open(code: u32) -> bool {
    ||| code == 0x25
    ||| code == 0x2B
    ||| 0x2D <= code <= 0x2E
    ||| 0x30 <= code <= 0x39
    ||| code == 0x3D
    ||| 0x41 <= code <= 0x5A
    ||| code == 0x5F
    ||| 0x61 <= code <= 0x7A
    ||| (0x80 <= code && spec_holds(code) && !spec_sentence_mark(code))
}

/// MT-10, a second time: whether the characters from `from` up to and without
/// `to` are a `matrix:` URI, letter by letter in both cases and without a scan:
///
/// - no ASCII letter or digit stands right before it;
/// - it starts with `matrix:` and one of the five types, and goes on with a
///   character that an identifier may start with;
/// - it holds nothing where an address would have to stop (MT-3), ends with no
///   mark of the sentence, and leaves out only such marks (MT-4).
pub closed spec fn spec_reads_as_uri(text: Seq<u32>, seen: Seq<u32>, from: int, to: int) -> bool {
    &&& 0 <= from
    &&& from + 10 <= to <= seen.len()
    &&& from > 0 ==> !spec_alphanumeric(text[from - 1])
    &&& seen[from] == 0x4D || seen[from] == 0x6D
    &&& seen[from + 1] == 0x41 || seen[from + 1] == 0x61
    &&& seen[from + 2] == 0x54 || seen[from + 2] == 0x74
    &&& seen[from + 3] == 0x52 || seen[from + 3] == 0x72
    &&& seen[from + 4] == 0x49 || seen[from + 4] == 0x69
    &&& seen[from + 5] == 0x58 || seen[from + 5] == 0x78
    &&& seen[from + 6] == 0x3A
    &&& exists|first: int| #[trigger]
        spec_reads_as_type(seen, from + 7, first) && first < to && spec_may_open(seen[first])
    &&& forall|at: int| from <= at < to ==> !(#[trigger] spec_stops(seen, from, at))
    &&& !spec_sentence_mark(seen[to - 1])
    &&& spec_leaves_none_out(seen, from, to)
}

/// MT-13, a second time: whether a dot stands at `at`.
pub closed spec fn spec_dot(text: Seq<u32>, at: int) -> bool {
    text[at] == 0x2E
}

/// MT-13, a second time: whether the characters from `from` up to and without
/// `to` are a server's name without its port:
///
/// - ASCII letters, digits, `-` and dots, the first and the last a letter or
///   digit, and on both sides of every dot a letter or digit;
/// - with a dot, a letter right after the last one, and at least one more
///   character after that letter.
pub closed spec fn spec_reads_as_host(text: Seq<u32>, from: int, to: int) -> bool {
    &&& 0 <= from
    &&& from + 4 <= to <= text.len()
    &&& spec_alphanumeric(text[from])
    &&& spec_alphanumeric(text[to - 1])
    &&& forall|at: int|
        from <= at < to ==> spec_alphanumeric(#[trigger] text[at]) || 0x2D <= text[at] <= 0x2E
    &&& forall|at: int|
        from < at < to - 1 && #[trigger] spec_dot(text, at) ==> spec_alphanumeric(text[at - 1])
            && spec_alphanumeric(text[at + 1])
    &&& exists|last: int|
        from < last < to - 2 && #[trigger] spec_dot(text, last) && text[last + 1] >= 0x41 && (
        forall|at: int| last < at < to ==> !(#[trigger] spec_dot(text, at)))
}

/// MT-13, a second time: whether the characters from `host` up to and without
/// `to` are a port: `:` and one to five digits that no other digit follows.
pub closed spec fn spec_reads_as_port(text: Seq<u32>, host: int, to: int) -> bool {
    &&& 0 <= host
    &&& host + 2 <= to <= host + 6
    &&& to <= text.len()
    &&& text[host] == 0x3A
    &&& forall|at: int| host < at < to ==> 0x30 <= #[trigger] text[at] <= 0x39
    &&& to < text.len() ==> !(0x30 <= text[to] <= 0x39)
}

/// MT-13, a second time: whether the characters from `from` up to and without
/// `host` are a server's name without its port, and no more characters would
/// be one.
pub closed spec fn spec_longest_host(text: Seq<u32>, from: int, host: int) -> bool {
    &&& spec_reads_as_host(text, from, host)
    &&& forall|more: int| host < more ==> !(#[trigger] spec_reads_as_host(text, from, more))
}

/// MT-13, a second time: whether `:` stands at `colon` and the characters after
/// it up to and without `to` are a server name: the longest name that stands
/// there, with its port, or without one where none follows.
pub closed spec fn spec_reads_as_server(text: Seq<u32>, colon: int, to: int) -> bool {
    &&& 0 <= colon < text.len()
    &&& text[colon] == 0x3A
    &&& exists|host: int| #[trigger]
        spec_longest_host(text, colon + 1, host) && (spec_reads_as_port(text, host, to) || (to
            == host && forall|end: int| !(#[trigger] spec_reads_as_port(text, host, end))))
}

/// MT-11, a second time: whether the characters from `from` up to and without
/// `to` are a user ID: `@` with nothing before it that keeps it from starting
/// one, one or more characters of a localpart, `:` and a server name.
pub closed spec fn spec_reads_as_user(text: Seq<u32>, seen: Seq<u32>, from: int, to: int) -> bool {
    &&& 0 <= from < seen.len()
    &&& from > 0 ==> spec_lets_start(text[from - 1])
    &&& seen[from] == 0x40
    &&& exists|colon: int|
        from + 2 <= colon && #[trigger] spec_reads_as_server(seen, colon, to) && (forall|at: int|
            from < at < colon ==> spec_user_holds(#[trigger] seen[at]))
}

/// MT-12, a second time: whether the characters from `from` up to and without
/// `to` are a room alias: `#` with nothing before it that keeps it from
/// starting one, one or more characters of a localpart, `:` and a server name.
pub closed spec fn spec_reads_as_room(text: Seq<u32>, seen: Seq<u32>, from: int, to: int) -> bool {
    &&& 0 <= from < seen.len()
    &&& from > 0 ==> spec_lets_start(text[from - 1])
    &&& seen[from] == 0x23
    &&& exists|colon: int|
        from + 2 <= colon && #[trigger] spec_reads_as_server(seen, colon, to) && (forall|at: int|
            from < at < colon ==> spec_alias_holds(#[trigger] seen[at]))
}

/// MT-14, a second time: whether the place `at` lies in one of the names, its
/// first character among them.
pub closed spec fn spec_in_a_name(found: Seq<MatrixName>, at: int) -> bool {
    exists|k: int| 0 <= k < found.len() && (#[trigger] found[k]).from <= at < found[k].to
}

// What follows up to `matrix_names` is its exec helpers, each proved against
// the specification function it computes, and the proof's own specification
// functions and lemmas.
// MT-9. `spec_outside`: the text's characters, each one that is taken marked
// as a space. The stretches are gone over once, not once for each character.
fn outside(text: &[u32], taken: &[Address]) -> (seen: Vec<u32>)
    ensures
        seen@ == spec_outside(text@, taken@),
{
    let mut seen: Vec<u32> = Vec::new();
    let mut k: usize = 0;
    while k < text.len()
        invariant
            k <= text@.len(),
            seen@ == text@.take(k as int),
        decreases text@.len() - k,
    {
        seen.push(text[k]);
        k += 1;
    }
    let mut j: usize = 0;
    while j < taken.len()
        invariant
            j <= taken@.len(),
            seen@ == spec_outside(text@, taken@.take(j as int)),
        decreases taken@.len() - j,
    {
        let stretch = taken[j];
        seen = mark(seen, stretch.from, stretch.to);
        proof {
            let now = taken@.take(j + 1);
            assert(now.drop_last() =~= taken@.take(j as int));
            assert forall|i: int| #[trigger]
                spec_taken(now, i) == (stretch.from <= i < stretch.to || spec_taken(
                    taken@.take(j as int),
                    i,
                )) by {}
        }
        j += 1;
    }
    proof {
        assert(taken@.take(taken@.len() as int) =~= taken@);
    }
    seen
}

// MT-9. The text with the characters of one stretch made spaces, as far as the
// text goes.
fn mark(text: Vec<u32>, from: usize, to: usize) -> (seen: Vec<u32>)
    ensures
        seen@.len() == text@.len(),
        forall|i: int|
            0 <= i < text@.len() ==> #[trigger] seen@[i] == if from <= i < to {
                0x20u32
            } else {
                text@[i]
            },
{
    let mut seen = text;
    let mut at = from;
    while at < to && at < seen.len()
        invariant
            from <= at,
            seen@.len() == text@.len(),
            forall|i: int|
                0 <= i < seen@.len() ==> #[trigger] seen@[i] == if from <= i < at {
                    0x20u32
                } else {
                    text@[i]
                },
            at <= to || at == from,
        decreases to - at,
    {
        seen[at] = 0x20;
        at += 1;
    }
    seen
}

// MT-10. `spec_matrix`.
fn matrix_at(text: &[u32], at: usize) -> (r: bool)
    requires
        at < text.len(),
    ensures
        r == spec_matrix(text@, at as int),
{
    text.len() - at >= 7 && small(text[at]) == 0x6D && small(text[at + 1]) == 0x61 && small(
        text[at + 2],
    ) == 0x74 && small(text[at + 3]) == 0x72 && small(text[at + 4]) == 0x69 && small(text[at + 5])
        == 0x78 && text[at + 6] == 0x3A
}

// MT-10. `spec_type`.
fn type_at(text: &[u32], at: usize) -> (count: usize)
    requires
        at <= text.len(),
    ensures
        count == spec_type(text@, at as int),
        at + count <= text@.len(),
{
    let left = text.len() - at;
    if left < 2 {
        0
    } else if text[at] == 0x75 {
        if text[at + 1] == 0x2F {
            2
        } else if left >= 5 && text[at + 1] == 0x73 && text[at + 2] == 0x65 && text[at + 3] == 0x72
            && text[at + 4] == 0x2F {
            5
        } else {
            0
        }
    } else if text[at] != 0x72 {
        0
    } else if text[at + 1] == 0x2F {
        2
    } else if left < 5 || text[at + 1] != 0x6F || text[at + 2] != 0x6F || text[at + 3] != 0x6D {
        0
    } else if text[at + 4] == 0x2F {
        5
    } else if left >= 7 && text[at + 4] == 0x69 && text[at + 5] == 0x64 && text[at + 6] == 0x2F {
        7
    } else {
        0
    }
}

// MT-10. `spec_opens_id`.
fn opens_id(code: u32) -> (r: bool)
    ensures
        r == spec_opens_id(code),
{
    letter_or_digit(code) || matches!(code, 0x5F | 0x25 | 0x2D | 0x2E | 0x3D | 0x2B) || (code
        >= 0x80 && !ends(code) && !trails(code))
}

// MT-10. `spec_uri_to`.
fn uri_to(text: &[u32], seen: &[u32], at: usize) -> (to: usize)
    requires
        at < text.len(),
        seen.len() == text.len(),
    ensures
        to == spec_uri_to(text@, seen@, at as int),
        at <= to <= text@.len(),
{
    if !matrix_at(seen, at) || (at > 0 && letter_or_digit(text[at - 1])) {
        return at;
    }
    let count = type_at(seen, at + 7);
    let first = at + 7 + count;
    if count == 0 || first >= seen.len() || !opens_id(seen[first]) {
        return at;
    }
    let end = end_from(seen, first);
    let to = kept(seen, at, end);
    if to > first {
        to
    } else {
        at
    }
}

// MT-11, MT-12. `spec_glues`.
fn glues(code: u32) -> (r: bool)
    ensures
        r == spec_glues(code),
{
    letter_or_digit(code)
        || matches!(
        code,
        0x5F | 0x2E | 0x2D | 0x2B | 0x2F | 0x3D | 0x25 | 0x26 | 0x40 | 0x23 | 0x3A
    )
}

// MT-11, MT-12. Whether a character may stand before the `:` of a room alias
// (`room`) or of a user ID.
spec fn spec_local(code: u32, room: bool) -> bool {
    (room && spec_in_alias(code)) || (!room && spec_in_user(code))
}

// MT-11, MT-12. `spec_local`.
fn local(code: u32, room: bool) -> (r: bool)
    ensures
        r == spec_local(code, room),
{
    if room {
        !matches!(code, 0x3A | 0x2C | 0x28 | 0x29 | 0x5B | 0x5D) && !ends(code)
    } else {
        letter_or_digit(code) || matches!(code, 0x2E | 0x5F | 0x3D | 0x2D | 0x2F | 0x2B)
    }
}

// MT-11, MT-12. `spec_colon_at`.
fn colon_at(text: &[u32], first: usize, room: bool) -> (colon: usize)
    requires
        first <= text.len(),
    ensures
        colon == spec_colon_at(text@, first as int, room),
        first <= colon <= text@.len(),
{
    let mut at = first;
    while at < text.len() && local(text[at], room)
        invariant
            first <= at <= text@.len(),
            spec_colon_at(text@, at as int, room) == spec_colon_at(text@, first as int, room),
        decreases text@.len() - at,
    {
        at += 1;
    }
    at
}

// MT-13. `spec_host_end` from the start of a name on.
fn host_end(text: &[u32], first: usize) -> (end: usize)
    requires
        first <= text.len(),
    ensures
        end == spec_host_end(text@, first as int, false, false, true, first as int),
        first <= end <= text@.len(),
{
    let mut at = first;
    let mut dotted = false;
    let mut lettered = false;
    let mut fresh = true;
    let mut best = first;
    while at < text.len()
        invariant
            first <= best <= at <= text@.len(),
            !fresh ==> first < at,
            spec_host_end(text@, at as int, dotted, lettered, fresh, best as int) == spec_host_end(
                text@,
                first as int,
                false,
                false,
                true,
                first as int,
            ),
        decreases text@.len() - at,
    {
        let code = text[at];
        if letter_or_digit(code) {
            if fresh {
                lettered = code > 0x39;
            } else if dotted && lettered {
                best = at + 1;
            }
            fresh = false;
        } else if code == 0x2E && !fresh && text[at - 1] != 0x2D {
            dotted = true;
            lettered = false;
            fresh = true;
        } else if code != 0x2D || fresh {
            return best;
        }
        at += 1;
    }
    best
}

// MT-13. `spec_digits_end`.
fn digits_end(text: &[u32], first: usize) -> (end: usize)
    requires
        first <= text.len(),
    ensures
        end == spec_digits_end(text@, first as int),
        first <= end <= text@.len(),
{
    let mut at = first;
    while at < text.len() && matches!(text[at], 0x30..=0x39)
        invariant
            first <= at <= text@.len(),
            spec_digits_end(text@, at as int) == spec_digits_end(text@, first as int),
        decreases text@.len() - at,
    {
        at += 1;
    }
    at
}

// MT-13. `spec_server_end`.
fn server_end(text: &[u32], at: usize) -> (end: usize)
    requires
        at <= text.len(),
    ensures
        end == spec_server_end(text@, at as int),
        at <= end <= text@.len(),
{
    let host = host_end(text, at);
    if host == at || host >= text.len() || text[host] != 0x3A {
        return host;
    }
    let port = digits_end(text, host + 1);
    let digits = port - (host + 1);
    if digits == 0 || digits > 5 {
        host
    } else {
        port
    }
}

// MT-11, MT-12. The place after the server name that follows a `:` at `colon`,
// or 0 where no `:` stands there or no server name follows it.
spec fn spec_after(text: Seq<u32>, colon: int) -> int {
    if spec_has(text, colon, 0x3A) && spec_server_end(text, colon + 1) > colon + 1 {
        spec_server_end(text, colon + 1)
    } else {
        0
    }
}

// MT-11, MT-12. `spec_after`.
fn after(text: &[u32], colon: usize) -> (to: usize)
    requires
        colon <= text.len(),
    ensures
        to == spec_after(text@, colon as int),
        to > 0 ==> colon < to <= text@.len(),
{
    if colon >= text.len() || text[colon] != 0x3A {
        return 0;
    }
    let to = server_end(text, colon + 1);
    if to > colon + 1 {
        to
    } else {
        0
    }
}

// MT-12. What the scan keeps of the last localpart of an alias it read: where
// that ends, and where the server name after it does (`spec_after`). Both are
// the same for each `#` in it, so neither is looked for again.
struct Ahead {
    colon: usize,
    to: usize,
}

// MT-12. What `Ahead` says holds for every `#` from `at` on up to its end.
spec fn spec_ahead(text: Seq<u32>, ahead: Ahead, at: int) -> bool {
    &&& forall|i: int|
        at < i <= ahead.colon ==> #[trigger] spec_colon_at(text, i, true) == ahead.colon
    &&& at < ahead.colon ==> ahead.to == spec_after(text, ahead.colon as int) && ahead.to
        <= text.len()
}

// MT-12. From each place inside a localpart its end is the same.
proof fn lemma_colon_inside(text: Seq<u32>, at: int, i: int)
    requires
        at <= i <= spec_colon_at(text, at, true),
    ensures
        spec_colon_at(text, i, true) == spec_colon_at(text, at, true),
    decreases i - at,
{
    if at < i {
        lemma_colon_inside(text, at + 1, i);
    }
}

// MT-11. `spec_id_to` of a user ID.
fn user_to(text: &[u32], at: usize) -> (to: usize)
    requires
        at < text.len(),
    ensures
        to == spec_id_to(text@, at as int, false),
        at <= to <= text@.len(),
{
    let colon = colon_at(text, at + 1, false);
    let to = after(text, colon);
    if colon > at + 1 && to > 0 {
        to
    } else {
        at
    }
}

// MT-12. `spec_id_to` of a room alias.
fn alias_to(text: &[u32], at: usize, ahead: &mut Ahead) -> (to: usize)
    requires
        at < text.len(),
        spec_ahead(text@, *old(ahead), at as int),
    ensures
        spec_ahead(text@, *final(ahead), at as int),
        to == spec_id_to(text@, at as int, true),
        at <= to <= text@.len(),
{
    if ahead.colon <= at {
        let colon = colon_at(text, at + 1, true);
        let to = after(text, colon);
        proof {
            assert forall|i: int| at < i <= colon implies #[trigger] spec_colon_at(text@, i, true)
                == colon by {
                lemma_colon_inside(text@, at + 1, i);
            }
        }
        *ahead = Ahead { colon, to };
    }
    if ahead.colon > at + 1 && ahead.to > 0 {
        ahead.to
    } else {
        at
    }
}

// MT-10 to MT-12. `spec_name_at`.
fn name_at(text: &[u32], seen: &[u32], at: usize, ahead: &mut Ahead) -> (name: Option<
    (usize, NameKind),
>)
    requires
        at < text.len(),
        seen.len() == text.len(),
        spec_ahead(seen@, *old(ahead), at as int),
    ensures
        spec_ahead(seen@, *final(ahead), at as int),
        match name {
            Some((to, kind)) => spec_name_at(text@, seen@, at as int) == Some((to as int, kind))
                && at < to <= text@.len(),
            None => spec_name_at(text@, seen@, at as int) is None,
        },
{
    let to = uri_to(text, seen, at);
    if to > at {
        return Some((to, NameKind::Uri));
    }
    if at > 0 && glues(text[at - 1]) {
        return None;
    }
    if seen[at] == 0x40 {
        let to = user_to(seen, at);
        if to > at {
            return Some((to, NameKind::User));
        }
    } else if seen[at] == 0x23 {
        let to = alias_to(seen, at, ahead);
        if to > at {
            return Some((to, NameKind::Room));
        }
    }
    None
}

// MT-10 to MT-12. The two ways the characters are listed agree.
proof fn lemma_name_lists(code: u32)
    ensures
        spec_glues(code) == !spec_lets_start(code),
        spec_in_user(code) == spec_user_holds(code),
        spec_in_alias(code) == spec_alias_holds(code),
        spec_opens_id(code) == spec_may_open(code),
        spec_letter_or_digit(code) == spec_alphanumeric(code),
{
}

// MT-10 to MT-12. What the contract of `matrix_names` says of one name, in the
// functions of the clauses.
spec fn spec_reads(text: Seq<u32>, seen: Seq<u32>, from: int, to: int, kind: NameKind) -> bool {
    match kind {
        NameKind::Uri => spec_reads_as_uri(text, seen, from, to),
        NameKind::User => spec_reads_as_user(text, seen, from, to),
        NameKind::Room => spec_reads_as_room(text, seen, from, to),
    }
}

// MT-10. The scheme and the type of a URI, said in the two ways; and no
// character of either ends an address or is a bracket.
proof fn lemma_uri_opens(seen: Seq<u32>, at: int)
    requires
        spec_matrix(seen, at),
        spec_type(seen, at + 7) > 0,
    ensures
        spec_reads_as_type(seen, at + 7, at + 7 + spec_type(seen, at + 7)),
        2 <= spec_type(seen, at + 7) <= 7,
        at + 7 + spec_type(seen, at + 7) <= seen.len(),
        forall|i: int|
            at <= i < at + 7 + spec_type(seen, at + 7) ==> {
                &&& spec_holds(#[trigger] seen[i])
                &&& seen[i] != 0x28 && seen[i] != 0x29
                &&& seen[i] != 0x5B && seen[i] != 0x5D
            },
{
    let first = at + 7 + spec_type(seen, at + 7);
    assert forall|i: int| at <= i < first implies {
        &&& spec_holds(#[trigger] seen[i])
        &&& seen[i] != 0x28 && seen[i] != 0x29
        &&& seen[i] != 0x5B && seen[i] != 0x5D
    } by {}
}

// MT-10. From a URI's start, what the rule's end of an address from `first` on
// is: the first place where an address from `at` must stop.
proof fn lemma_uri_end(seen: Seq<u32>, at: int, first: int)
    requires
        0 <= at <= first <= seen.len(),
        forall|i: int|
            at <= i < first ==> {
                &&& spec_holds(#[trigger] seen[i])
                &&& seen[i] != 0x28 && seen[i] != 0x29
                &&& seen[i] != 0x5B && seen[i] != 0x5D
            },
    ensures
        first <= spec_end(seen, first, 0, 0) <= seen.len(),
        spec_stops(seen, at, spec_end(seen, first, 0, 0)),
        forall|i: int|
            at <= i < spec_end(seen, first, 0, 0) ==> !(#[trigger] spec_stops(seen, at, i)),
{
    lemma_count_none(seen, 0x28, at, first);
    lemma_count_none(seen, 0x29, at, first);
    lemma_count_none(seen, 0x5B, at, first);
    lemma_count_none(seen, 0x5D, at, first);
    assert forall|i: int| at <= i < first implies !(#[trigger] spec_stops(seen, at, i)) by {}
    lemma_end_stops(seen, at, first, 0, 0);
}

// MT-10. A URI of the rule reads as one.
proof fn lemma_uri_reads(text: Seq<u32>, seen: Seq<u32>, at: int)
    requires
        0 <= at,
        seen.len() == text.len(),
        spec_uri_to(text, seen, at) > at,
    ensures
        spec_reads_as_uri(text, seen, at, spec_uri_to(text, seen, at)),
{
    let first = at + 7 + spec_type(seen, at + 7);
    let end = spec_end(seen, first, 0, 0);
    let to = spec_kept(seen, at, end);
    lemma_uri_end(seen, at, first);
    lemma_kept(seen, at, end);
    assert(spec_leaves_none_out(seen, at, to)) by {
        assert forall|m: int| to <= m < end implies spec_sentence_mark(#[trigger] seen[m]) by {
            lemma_lists(seen[m]);
        }
        assert(spec_stops(seen, at, end));
    }
    assert(spec_reads_as_type(seen, at + 7, first) && first < to && spec_may_open(seen[first]));
}

// MT-14. Where something reads as a URI the rule has one.
proof fn lemma_uri_found(text: Seq<u32>, seen: Seq<u32>, at: int, to: int)
    requires
        seen.len() == text.len(),
        spec_reads_as_uri(text, seen, at, to),
    ensures
        spec_uri_to(text, seen, at) > at,
{
    let first = choose|first: int| #[trigger]
        spec_reads_as_type(seen, at + 7, first) && first < to && spec_may_open(seen[first]);
    assert(first == at + 7 + spec_type(seen, at + 7));
    let end = spec_end(seen, first, 0, 0);
    lemma_uri_opens(seen, at);
    lemma_uri_end(seen, at, first);
    assert(end >= to) by {
        assert(spec_stops(seen, at, end));
    }
    lemma_kept(seen, at, end);
}

// MT-13. What the rule has read of a server's name from `from` up to `at`: it
// is in the label that starts at `start`, which its three flags tell of.
spec fn spec_reading(
    text: Seq<u32>,
    from: int,
    at: int,
    start: int,
    dotted: bool,
    lettered: bool,
    fresh: bool,
) -> bool {
    &&& 0 <= from <= start <= at <= text.len()
    &&& dotted == (from < start)
    &&& fresh == (start == at)
    &&& !fresh ==> spec_alphanumeric(text[start]) && lettered == (text[start] > 0x39)
    &&& from < start ==> from + 1 < start && spec_dot(text, start - 1)
    &&& from < at ==> spec_alphanumeric(text[from])
    &&& forall|i: int| start <= i < at ==> !(#[trigger] spec_dot(text, i))
    &&& forall|i: int|
        from <= i < at ==> spec_alphanumeric(#[trigger] text[i]) || 0x2D <= text[i] <= 0x2E
    &&& forall|i: int|
        from <= i < at && #[trigger] spec_dot(text, i) ==> from < i && spec_alphanumeric(
            text[i - 1],
        ) && (i + 1 < at ==> spec_alphanumeric(text[i + 1]))
}

// MT-13. Whether `best` is the longest server's name from `from` on that ends
// at `upto` or before, or `from` itself where there is none.
spec fn spec_best(text: Seq<u32>, from: int, best: int, upto: int) -> bool {
    &&& from <= best <= upto
    &&& from < best ==> spec_reads_as_host(text, from, best)
    &&& forall|to: int| best < to <= upto ==> !(#[trigger] spec_reads_as_host(text, from, to))
}

// MT-13. Where the rule stops, no longer name goes on.
proof fn lemma_host_stops(
    text: Seq<u32>,
    from: int,
    at: int,
    start: int,
    dotted: bool,
    lettered: bool,
    fresh: bool,
    to: int,
)
    requires
        spec_reading(text, from, at, start, dotted, lettered, fresh),
        at < text.len(),
        !spec_alphanumeric(text[at]),
        !(text[at] == 0x2D && !fresh),
        !(text[at] == 0x2E && !fresh && text[at - 1] != 0x2D),
        at < to,
    ensures
        !spec_reads_as_host(text, from, to),
{
    if spec_reads_as_host(text, from, to) {
        if !fresh {
            assert(spec_dot(text, at));
        }
    }
}

// MT-13. The rule's walk over the labels ends with the longest server's name.
proof fn lemma_host_walk(
    text: Seq<u32>,
    from: int,
    at: int,
    start: int,
    dotted: bool,
    lettered: bool,
    fresh: bool,
    best: int,
)
    requires
        spec_reading(text, from, at, start, dotted, lettered, fresh),
        spec_best(text, from, best, at),
    ensures
        spec_best(
            text,
            from,
            spec_host_end(text, at, dotted, lettered, fresh, best),
            text.len() as int,
        ),
    decreases text.len() - at,
{
    if at < text.len() {
        let code = text[at];
        if spec_letter_or_digit(code) {
            let starts = if fresh {
                code > 0x39
            } else {
                lettered
            };
            let next = if dotted && starts && !fresh {
                at + 1
            } else {
                best
            };
            lemma_host_walk(text, from, at + 1, start, dotted, starts, false, next);
        } else if code == 0x2D && !fresh {
            assert(!spec_dot(text, at));
            lemma_host_walk(text, from, at + 1, start, dotted, lettered, false, best);
        } else if code == 0x2E && !fresh && text[at - 1] != 0x2D {
            assert(!spec_dot(text, at - 1));
            lemma_host_walk(text, from, at + 1, at + 1, true, false, true, best);
        } else {
            assert forall|to: int| best < to <= text.len() implies !(#[trigger] spec_reads_as_host(
                text,
                from,
                to,
            )) by {
                if at < to {
                    lemma_host_stops(text, from, at, start, dotted, lettered, fresh, to);
                }
            }
        }
    }
}

// MT-13. The digits from a place on.
proof fn lemma_digits(text: Seq<u32>, at: int)
    requires
        0 <= at <= text.len(),
    ensures
        at <= spec_digits_end(text, at) <= text.len(),
        forall|i: int| at <= i < spec_digits_end(text, at) ==> 0x30 <= #[trigger] text[i] <= 0x39,
        spec_digits_end(text, at) < text.len() ==> !(0x30 <= text[spec_digits_end(text, at)]
            <= 0x39),
    decreases text.len() - at,
{
    if at < text.len() && 0x30 <= text[at] <= 0x39 {
        lemma_digits(text, at + 1);
    }
}

// MT-13. The rule's server name after a `:` reads as one.
proof fn lemma_server_reads(text: Seq<u32>, colon: int)
    requires
        spec_has(text, colon, 0x3A),
        spec_server_end(text, colon + 1) > colon + 1,
    ensures
        spec_reads_as_server(text, colon, spec_server_end(text, colon + 1)),
        colon + 5 <= spec_server_end(text, colon + 1) <= text.len(),
{
    let from = colon + 1;
    let host = spec_host_end(text, from, false, false, true, from);
    lemma_host_walk(text, from, from, from, false, false, true, from);
    assert(spec_longest_host(text, colon + 1, host));
    if host < text.len() {
        let port = spec_digits_end(text, host + 1);
        lemma_digits(text, host + 1);
        if !(text[host] == 0x3A && 1 <= port - (host + 1) <= 5) {
            assert forall|end: int| !(#[trigger] spec_reads_as_port(text, host, end)) by {}
        }
    }
}

// MT-14. Where something reads as a server name the rule has one.
proof fn lemma_server_found(text: Seq<u32>, colon: int, to: int)
    requires
        spec_reads_as_server(text, colon, to),
    ensures
        spec_server_end(text, colon + 1) > colon + 1,
{
    let from = colon + 1;
    let host = choose|host: int| #[trigger]
        spec_longest_host(text, colon + 1, host) && (spec_reads_as_port(text, host, to) || (to
            == host && forall|end: int| !(#[trigger] spec_reads_as_port(text, host, end))));
    lemma_host_walk(text, from, from, from, false, false, true, from);
}

// MT-11, MT-12. Where a localpart ends.
proof fn lemma_colon(text: Seq<u32>, at: int, room: bool)
    requires
        0 <= at <= text.len(),
    ensures
        at <= spec_colon_at(text, at, room) <= text.len(),
        forall|i: int|
            at <= i < spec_colon_at(text, at, room) ==> spec_local(#[trigger] text[i], room),
        spec_colon_at(text, at, room) < text.len() ==> !spec_local(
            text[spec_colon_at(text, at, room)],
            room,
        ),
    decreases text.len() - at,
{
    if at < text.len() && spec_local(text[at], room) {
        lemma_colon(text, at + 1, room);
    }
}

// MT-11, MT-12. A user ID or an alias of the rule reads as one.
proof fn lemma_id_reads(text: Seq<u32>, seen: Seq<u32>, at: int, room: bool)
    requires
        seen.len() == text.len(),
        spec_has(
            seen,
            at,
            if room {
                0x23
            } else {
                0x40
            },
        ),
        !(at > 0 && spec_glues(text[at - 1])),
        spec_id_to(seen, at, room) > at,
    ensures
        at + 7 <= spec_id_to(seen, at, room) <= seen.len(),
        room ==> spec_reads_as_room(text, seen, at, spec_id_to(seen, at, room)),
        !room ==> spec_reads_as_user(text, seen, at, spec_id_to(seen, at, room)),
{
    let colon = spec_colon_at(seen, at + 1, room);
    lemma_colon(seen, at + 1, room);
    lemma_server_reads(seen, colon);
    if room {
        assert forall|i: int| at < i < colon implies spec_alias_holds(#[trigger] seen[i]) by {}
    } else {
        assert forall|i: int| at < i < colon implies spec_user_holds(#[trigger] seen[i]) by {}
    }
}

// MT-14. Where a localpart, a `:` and a server name follow, the rule has a user
// ID or an alias.
proof fn lemma_id_found(seen: Seq<u32>, at: int, colon: int, to: int, room: bool)
    requires
        0 <= at,
        at + 2 <= colon,
        spec_reads_as_server(seen, colon, to),
        forall|i: int| at < i < colon ==> spec_local(#[trigger] seen[i], room),
    ensures
        spec_id_to(seen, at, room) > at,
{
    let end = spec_colon_at(seen, at + 1, room);
    lemma_colon(seen, at + 1, room);
    if end < colon {
        assert(spec_local(seen[end], room));
    }
    lemma_server_found(seen, colon, to);
}

// MT-10 to MT-12. A name of the rule reads as one of its kind, and has seven
// characters or more.
proof fn lemma_name_reads(text: Seq<u32>, seen: Seq<u32>, at: int)
    requires
        0 <= at < text.len(),
        seen.len() == text.len(),
        spec_name_at(text, seen, at) is Some,
    ensures
        spec_name_at(text, seen, at) matches Some((to, kind)) ==> at + 7 <= to <= text.len()
            && spec_reads(text, seen, at, to, kind),
{
    if spec_uri_to(text, seen, at) > at {
        lemma_uri_reads(text, seen, at);
    } else if seen[at] == 0x40 {
        lemma_id_reads(text, seen, at, false);
    } else {
        lemma_id_reads(text, seen, at, true);
    }
}

// MT-14. Where something reads as a name the rule has one.
proof fn lemma_name_found(text: Seq<u32>, seen: Seq<u32>, at: int, to: int, kind: NameKind)
    requires
        seen.len() == text.len(),
        spec_reads(text, seen, at, to, kind),
    ensures
        0 <= at < text.len(),
        spec_name_at(text, seen, at) is Some,
{
    match kind {
        NameKind::Uri => {
            lemma_uri_found(text, seen, at, to);
        },
        NameKind::User => {
            let colon = choose|colon: int|
                at + 2 <= colon && #[trigger] spec_reads_as_server(seen, colon, to) && (forall|
                    i: int,
                |
                    at < i < colon ==> spec_user_holds(#[trigger] seen[i]));
            assert forall|i: int| at < i < colon implies spec_local(#[trigger] seen[i], false) by {
                lemma_name_lists(seen[i]);
            }
            lemma_id_found(seen, at, colon, to, false);
        },
        NameKind::Room => {
            let colon = choose|colon: int|
                at + 2 <= colon && #[trigger] spec_reads_as_server(seen, colon, to) && (forall|
                    i: int,
                |
                    at < i < colon ==> spec_alias_holds(#[trigger] seen[i]));
            assert forall|i: int| at < i < colon implies spec_local(#[trigger] seen[i], true) by {
                lemma_name_lists(seen[i]);
            }
            lemma_id_found(seen, at, colon, to, true);
        },
    }
}

// MT-9. No space stands in a server name or in the `:` before it.
proof fn lemma_no_space_in_server(seen: Seq<u32>, colon: int, to: int, at: int)
    requires
        spec_reads_as_server(seen, colon, to),
        colon <= at < to,
    ensures
        seen[at] != 0x20,
{
    let host = choose|host: int| #[trigger]
        spec_longest_host(seen, colon + 1, host) && (spec_reads_as_port(seen, host, to) || (to
            == host && forall|end: int| !(#[trigger] spec_reads_as_port(seen, host, end))));
}

// MT-9. No space stands in a name.
proof fn lemma_no_space(text: Seq<u32>, seen: Seq<u32>, from: int, to: int, kind: NameKind, at: int)
    requires
        spec_reads(text, seen, from, to, kind),
        from <= at < to,
    ensures
        seen[at] != 0x20,
{
    match kind {
        NameKind::Uri => {
            assert(!spec_stops(seen, from, at));
        },
        NameKind::User => {
            let colon = choose|colon: int|
                from + 2 <= colon && #[trigger] spec_reads_as_server(seen, colon, to) && (forall|
                    i: int,
                |
                    from < i < colon ==> spec_user_holds(#[trigger] seen[i]));
            if colon <= at {
                lemma_no_space_in_server(seen, colon, to, at);
            } else if from < at {
                assert(spec_user_holds(seen[at]));
            }
        },
        NameKind::Room => {
            let colon = choose|colon: int|
                from + 2 <= colon && #[trigger] spec_reads_as_server(seen, colon, to) && (forall|
                    i: int,
                |
                    from < i < colon ==> spec_alias_holds(#[trigger] seen[i]));
            if colon <= at {
                lemma_no_space_in_server(seen, colon, to, at);
            } else if from < at {
                assert(spec_alias_holds(seen[at]));
            }
        },
    }
}

// MT-9. A place in one of the stretches is taken.
proof fn lemma_taken(taken: Seq<Address>, j: int, at: int)
    requires
        0 <= j < taken.len(),
        taken[j].from <= at < taken[j].to,
    ensures
        spec_taken(taken, at),
    decreases taken.len(),
{
    if j < taken.len() - 1 {
        lemma_taken(taken.drop_last(), j, at);
    }
}

// MT-9. What the rule's list up to place `upto` keeps of its entry `k`: a name
// where the rule has one.
proof fn lemma_name_entry(text: Seq<u32>, seen: Seq<u32>, upto: int, k: int)
    requires
        0 <= k < spec_names_before(text, seen, upto).len(),
    ensures
        0 <= spec_names_before(text, seen, upto)[k].0 < upto,
        spec_name_at(text, seen, spec_names_before(text, seen, upto)[k].0) == Some(
            (spec_names_before(text, seen, upto)[k].1, spec_names_before(text, seen, upto)[k].2),
        ),
    decreases upto,
{
    if upto > 0 && k < spec_names_before(text, seen, upto - 1).len() {
        lemma_name_entry(text, seen, upto - 1, k);
    }
}

// MT-9. Two entries of the rule's list are apart.
proof fn lemma_names_apart(text: Seq<u32>, seen: Seq<u32>, upto: int, j: int, k: int)
    requires
        0 <= j < k < spec_names_before(text, seen, upto).len(),
    ensures
        spec_names_before(text, seen, upto)[j].1 <= spec_names_before(text, seen, upto)[k].0,
    decreases upto,
{
    if upto > 0 {
        let before = spec_names_before(text, seen, upto - 1);
        let last = before.len() - 1;
        if k <= last {
            lemma_names_apart(text, seen, upto - 1, j, k);
        } else if j < last {
            lemma_names_apart(text, seen, upto - 1, j, last);
            lemma_name_entry(text, seen, upto - 1, last);
        }
    }
}

// MT-14. The entry of the rule's list that holds a place where a name can
// start.
proof fn lemma_holds_name(text: Seq<u32>, seen: Seq<u32>, upto: int, at: int) -> (k: int)
    requires
        0 <= at < upto,
        spec_name_at(text, seen, at) is Some,
    ensures
        0 <= k < spec_names_before(text, seen, upto).len(),
        spec_names_before(text, seen, upto)[k].0 <= at < spec_names_before(text, seen, upto)[k].1,
    decreases upto,
{
    if at < upto - 1 {
        lemma_holds_name(text, seen, upto - 1, at)
    } else {
        let k = spec_names_before(text, seen, upto).len() - 1;
        if k >= 0 {
            lemma_name_entry(text, seen, upto, k);
        }
        k
    }
}

// MT-14. Inside its last name the rule's list does not change.
proof fn lemma_names_inside(text: Seq<u32>, seen: Seq<u32>, from: int, to: int)
    requires
        0 <= from <= to,
        spec_names_before(text, seen, from).len() > 0,
        to <= spec_names_before(text, seen, from).last().1,
    ensures
        spec_names_before(text, seen, to) == spec_names_before(text, seen, from),
    decreases to - from,
{
    if from < to {
        lemma_names_inside(text, seen, from, to - 1);
    }
}

// MT-9 to MT-13. What the contract of `matrix_names` says of one name holds of
// the rule's list.
proof fn lemma_one_name(text: Seq<u32>, taken: Seq<Address>, found: Seq<MatrixName>, k: int)
    requires
        spec_name_places(found) == spec_names(text, taken),
        0 <= k < found.len(),
    ensures
        found[k].from + 7 <= found[k].to <= text.len(),
        spec_reads(
            text,
            spec_outside(text, taken),
            found[k].from as int,
            found[k].to as int,
            found[k].kind,
        ),
{
    let seen = spec_outside(text, taken);
    let places = spec_name_places(found);
    lemma_name_entry(text, seen, text.len() as int, k);
    lemma_name_reads(text, seen, places[k].0);
}

// MT-9. A name and a stretch that holds characters are apart.
proof fn lemma_beside(text: Seq<u32>, taken: Seq<Address>, found: Seq<MatrixName>, k: int, j: int)
    requires
        spec_name_places(found) == spec_names(text, taken),
        0 <= k < found.len(),
        0 <= j < taken.len(),
        taken[j].from < taken[j].to,
    ensures
        found[k].to <= taken[j].from || taken[j].to <= found[k].from,
{
    lemma_one_name(text, taken, found, k);
    if taken[j].from < found[k].to && found[k].from < taken[j].to {
        let at = if found[k].from <= taken[j].from {
            taken[j].from as int
        } else {
            found[k].from as int
        };
        lemma_taken(taken, j, at);
        lemma_no_space(
            text,
            spec_outside(text, taken),
            found[k].from as int,
            found[k].to as int,
            found[k].kind,
            at,
        );
    }
}

// MT-14. Where something reads as a name, one of the names holds the place.
proof fn lemma_none_missed(
    text: Seq<u32>,
    taken: Seq<Address>,
    found: Seq<MatrixName>,
    at: int,
    to: int,
    kind: NameKind,
)
    requires
        spec_name_places(found) == spec_names(text, taken),
        spec_reads(text, spec_outside(text, taken), at, to, kind),
    ensures
        spec_in_a_name(found, at),
{
    let seen = spec_outside(text, taken);
    lemma_name_found(text, seen, at, to, kind);
    let k = lemma_holds_name(text, seen, text.len() as int, at);
    let places = spec_name_places(found);
}

// MT-9 to MT-14. `spec_names`, for the text as `spec_outside` has it.
fn scan_names(text: &[u32], seen: &[u32]) -> (found: Vec<MatrixName>)
    requires
        seen.len() == text.len(),
    ensures
        spec_name_places(found@) == spec_names_before(text@, seen@, text@.len() as int),
{
    // One pass from the left. After a name the scan goes on from its end; what
    // a URI gives back there is read once more, and holds no start.
    let mut found: Vec<MatrixName> = Vec::new();
    let mut ahead = Ahead { colon: 0, to: 0 };
    let mut at: usize = 0;
    while at < text.len()
        invariant
            at <= text@.len(),
            seen@.len() == text@.len(),
            spec_ahead(seen@, ahead, at as int),
            spec_name_places(found@) == spec_names_before(text@, seen@, at as int),
            spec_name_places(found@).len() == 0 || spec_name_places(found@).last().1 <= at,
        decreases text@.len() - at,
    {
        if let Some((to, kind)) = name_at(text, seen, at, &mut ahead) {
            found.push(MatrixName { from: at, to, kind });
            proof {
                lemma_names_inside(text@, seen@, at + 1, to as int);
            }
            at = to;
        } else {
            at += 1;
        }
    }
    found
}

/// Finds the `matrix:` URIs, user IDs and room aliases that somebody typed in a
/// text (D269), given as its characters' code points in order, outside the
/// stretches `taken`: the web addresses that [`addresses`] finds in the same
/// text. The shell asks [`name_target`] where each leads, and draws its
/// characters as a link there, or as text where it leads nowhere. Places count
/// characters, not bytes.
///
/// - MT-9: the names stand in the text's order, inside the text, apart from each
///   other and from every stretch in `taken`, whatever `taken` holds.
/// - MT-10: a URI is `matrix:` in any ASCII case, where no ASCII letter or digit
///   stands right before it, a type (`u/`, `r/`, `roomid/`, `user/`, `room/`),
///   and a character that may stand after an address's scheme, `_`, `%`, `-`,
///   `.`, `=` or `+`. It ends as an address does, or before one, and something is
///   left after its type.
/// - MT-11: a user ID is `@`, one or more ASCII letters, digits, `.`, `_`, `=`,
///   `-`, `/` or `+`, `:` and a server name; and right before it stands no ASCII
///   letter or digit and none of `_.-+/=%&@#:`.
/// - MT-12: a room alias is `#`, one or more characters but `:`, `,`, the four
///   brackets and those that end an address, `:` and a server name; and right
///   before it stands what may stand before a user ID.
/// - MT-13: a server name is two or more labels of ASCII letters, digits and
///   `-`, divided by single dots, each starting and ending with a letter or
///   digit, the last one starting with a letter and having two or more
///   characters, as long as the text allows; and then, if they follow, `:` and
///   one to five digits that no other digit follows.
/// - MT-14: every place where a name can start is in one of them: it starts
///   one, or it lies inside one that started before it.
/// - MT-16: the function has no precondition and never panics, also for
///   stretches that overlap, end before they start or lie outside the text.
pub fn matrix_names(text: &[u32], taken: &[Address]) -> (found: Vec<MatrixName>)
    ensures
        spec_name_places(found@) == spec_names(text@, taken@),
        // What follows is said of the answer itself, and names none of the
        // functions the rule is written with but `spec_outside`.
        // MT-9. In order, apart and inside the text; `@a:b.cd` is the least a
        // name can be.
        forall|k: int|
            0 <= k < found@.len() ==> (#[trigger] found@[k]).from + 7 <= found@[k].to
                <= text@.len(),
        forall|j: int, k: int|
            0 <= j < k < found@.len() ==> (#[trigger] found@[j]).to <= (#[trigger] found@[k]).from,
        // MT-9. No name holds a character of a web address.
        forall|k: int, j: int|
            0 <= k < found@.len() && 0 <= j < taken@.len() && (#[trigger] taken@[j]).from
                < taken@[j].to ==> (#[trigger] found@[k]).to <= taken@[j].from || taken@[j].to
                <= found@[k].from,
        // MT-10. Each URI reads as one.
        forall|k: int|
            0 <= k < found@.len() && (#[trigger] found@[k]).kind is Uri ==> spec_reads_as_uri(
                text@,
                spec_outside(text@, taken@),
                found@[k].from as int,
                found@[k].to as int,
            ),
        // MT-11, MT-13. Each user ID reads as one.
        forall|k: int|
            0 <= k < found@.len() && (#[trigger] found@[k]).kind is User ==> spec_reads_as_user(
                text@,
                spec_outside(text@, taken@),
                found@[k].from as int,
                found@[k].to as int,
            ),
        // MT-12, MT-13. Each room alias reads as one.
        forall|k: int|
            0 <= k < found@.len() && (#[trigger] found@[k]).kind is Room ==> spec_reads_as_room(
                text@,
                spec_outside(text@, taken@),
                found@[k].from as int,
                found@[k].to as int,
            ),
        // MT-14. None is missed.
        forall|at: int, to: int| #[trigger]
            spec_reads_as_uri(text@, spec_outside(text@, taken@), at, to) ==> spec_in_a_name(
                found@,
                at,
            ),
        forall|at: int, to: int| #[trigger]
            spec_reads_as_user(text@, spec_outside(text@, taken@), at, to) ==> spec_in_a_name(
                found@,
                at,
            ),
        forall|at: int, to: int| #[trigger]
            spec_reads_as_room(text@, spec_outside(text@, taken@), at, to) ==> spec_in_a_name(
                found@,
                at,
            ),
{
    let seen = outside(text, taken);
    let found = scan_names(text, seen.as_slice());
    proof {
        let marked = spec_outside(text@, taken@);
        assert forall|k: int| 0 <= k < found@.len() implies (#[trigger] found@[k]).from + 7
            <= found@[k].to <= text@.len() && spec_reads(
            text@,
            marked,
            found@[k].from as int,
            found@[k].to as int,
            found@[k].kind,
        ) by {
            lemma_one_name(text@, taken@, found@, k);
        }
        assert forall|j: int, k: int| 0 <= j < k < found@.len() implies (#[trigger] found@[j]).to
            <= (#[trigger] found@[k]).from by {
            let places = spec_name_places(found@);
            assert(places[j].1 == found@[j].to && places[k].0 == found@[k].from);
            lemma_names_apart(text@, marked, text@.len() as int, j, k);
        }
        assert forall|k: int, j: int|
            0 <= k < found@.len() && 0 <= j < taken@.len() && (#[trigger] taken@[j]).from
                < taken@[j].to implies (#[trigger] found@[k]).to <= taken@[j].from || taken@[j].to
            <= found@[k].from by {
            lemma_beside(text@, taken@, found@, k, j);
        }
        assert forall|at: int, to: int| #[trigger]
            spec_reads_as_uri(text@, marked, at, to) implies spec_in_a_name(found@, at) by {
            lemma_none_missed(text@, taken@, found@, at, to, NameKind::Uri);
        }
        assert forall|at: int, to: int| #[trigger]
            spec_reads_as_user(text@, marked, at, to) implies spec_in_a_name(found@, at) by {
            lemma_none_missed(text@, taken@, found@, at, to, NameKind::User);
        }
        assert forall|at: int, to: int| #[trigger]
            spec_reads_as_room(text@, marked, at, to) implies spec_in_a_name(found@, at) by {
            lemma_none_missed(text@, taken@, found@, at, to, NameKind::Room);
        }
    }
    found
}

/// MT-15. What the link of a user ID or a room alias names: that user or that
/// room, by the bytes of the text, and no event, action or routing server.
pub open spec fn spec_named(name: Seq<char>, kind: UriKind) -> UriModel {
    UriModel { kind, id: encode_utf8(name), event: None, action: None, via: Seq::empty() }
}

// MT-15. The link that is written of a value without an action reads back as
// that value (ID-13), and is a Matrix link (ID-12).
proof fn lemma_target(model: UriModel)
    requires
        uri_model_ok(model),
        model.action is None,
    ensures
        spec_parse_matrix_to(spec_format_matrix_to(model)) == Ok::<UriModel, UriError>(model),
        spec_parse_link(spec_format_matrix_to(model)) is Some,
{
    lemma_id13_matrix_to_round_trip(model);
    lemma_id12_the_two_forms_are_apart(spec_format_matrix_to(model));
}

/// Says where a name that [`matrix_names`] found leads (D269): the target of its
/// link, or nothing where the core's own parsers refuse the text, and the name
/// is drawn as text. The shell gives the name's characters as they stand in the
/// text, and what `matrix_names` said it is.
///
/// - MT-15: a `matrix:` URI leads somewhere exactly when
///   [`MatrixUri::parse_link`] accepts it, and its target is the text itself. A
///   user ID or a room alias does exactly when [`UserId::parse`] or
///   [`RoomAlias::parse`] accepts it, and its target is the `matrix.to` link
///   that [`MatrixUri::format_matrix_to`] writes of it, which reads back as
///   exactly the user or the alias that the text names (ID-13). So every target
///   is a Matrix link to the sanitizer (HS-3), and none leads elsewhere than its
///   text reads.
/// - MT-16: the function has no precondition and never panics, also for a text
///   that is no name of the kind.
///
/// [`MatrixUri::parse_link`]: crate::ids::MatrixUri::parse_link
/// [`MatrixUri::format_matrix_to`]: crate::ids::MatrixUri::format_matrix_to
/// [`UserId::parse`]: crate::ids::UserId::parse
/// [`RoomAlias::parse`]: crate::ids::RoomAlias::parse
pub fn name_target(name: &str, kind: NameKind) -> (target: Option<String>)
    ensures
        kind is Uri ==> (target is Some <==> spec_parse_link(encode_utf8(name@)) is Some),
        kind is User ==> (target is Some <==> user_id_acceptable(encode_utf8(name@))),
        kind is Room ==> (target is Some <==> room_alias_ok(encode_utf8(name@))),
        // MT-15. So the core's parsers decide. The target:
        target matches Some(href) ==> match kind {
            NameKind::Uri => href@ == name@,
            NameKind::User => encode_utf8(href@) == spec_format_matrix_to(
                spec_named(name@, UriKind::User),
            ),
            NameKind::Room => encode_utf8(href@) == spec_format_matrix_to(
                spec_named(name@, UriKind::RoomAlias),
            ),
        },
        // MT-15, a second time. Read back, a target is a Matrix link; that of a
        // user ID or an alias is a `matrix.to` link and names the bytes of the
        // text, with their sigil, and nothing beside them.
        target matches Some(href) ==> spec_parse_link(encode_utf8(href@)) is Some,
        target matches Some(href) ==> kind is User ==> spec_parse_matrix_to(encode_utf8(href@))
            == Ok::<UriModel, UriError>(
            UriModel {
                kind: UriKind::User,
                id: encode_utf8(name@),
                event: None,
                action: None,
                via: Seq::empty(),
            },
        ),
        target matches Some(href) ==> kind is Room ==> spec_parse_matrix_to(encode_utf8(href@))
            == Ok::<UriModel, UriError>(
            UriModel {
                kind: UriKind::RoomAlias,
                id: encode_utf8(name@),
                event: None,
                action: None,
                via: Seq::empty(),
            },
        ),
{
    match kind {
        NameKind::Uri => if MatrixUri::parse_link(name).is_some() {
            Some(name.to_owned())
        } else {
            None
        },
        NameKind::User => match UserId::parse(name) {
            Ok(user) => {
                let uri = MatrixUri::of_user(&user);
                let href = uri.format_matrix_to();
                proof {
                    lemma_target(uri@);
                }
                Some(href)
            },
            Err(_) => None,
        },
        NameKind::Room => match RoomAlias::parse(name) {
            Ok(alias) => {
                let uri = MatrixUri::of_alias(&alias);
                let href = uri.format_matrix_to();
                proof {
                    lemma_target(uri@);
                }
                Some(href)
            },
            Err(_) => None,
        },
    }
}

/// The names of a text in which no web address stands, for the values below.
pub closed spec fn spec_names_alone(text: Seq<u32>) -> Seq<(int, int, NameKind)> {
    spec_names(text, Seq::empty())
}

/// MT-9, in values: names beside web addresses, inside them and across them.
///
/// - Of a name inside a web address, one is found only when the address is not
///   taken; the name after the address is found either way.
/// - A URI ends before the address that stands after its comma.
/// - Of stretches no address could be: one before a name takes nothing from it,
///   but its character still counts as what stands before; one that lies over a
///   name's end and beyond the text's cuts the name short; one that ends before
///   it starts, or where it starts, takes nothing; and one inside a name leaves
///   none.
pub proof fn lemma_mt9_beside_addresses_in_values()
    ensures
        spec_addresses(spec_codes("https://example.org/(@mika:example.org) #room:example.org"@))
            == seq![(0int, 39int)],
        spec_names(
            spec_codes("https://example.org/(@mika:example.org) #room:example.org"@),
            seq![Address { from: 0, to: 39 }],
        ) == seq![(40int, 57int, NameKind::Room)],
        spec_names_alone(spec_codes("https://example.org/(@mika:example.org) #room:example.org"@))
            == seq![(21int, 38int, NameKind::User), (40int, 57int, NameKind::Room)],
        spec_names(
            spec_codes("matrix:r/room:example.org,https://example.org"@),
            seq![Address { from: 26, to: 45 }],
        ) == seq![(0int, 25int, NameKind::Uri)],
        spec_names(spec_codes(",@a:b.org"@), seq![Address { from: 0, to: 1 }]) == seq![
            (1int, 9int, NameKind::User),
        ],
        spec_names(spec_codes("x@a:b.org"@), seq![Address { from: 0, to: 1 }]).len() == 0,
        spec_names(
            spec_codes(",@a:b.org"@),
            seq![Address { from: 8, to: 20 }, Address { from: 5, to: 2 }],
        ) == seq![(1int, 8int, NameKind::User)],
        spec_names(
            spec_codes(",@a:b.org"@),
            seq![Address { from: 4, to: 4 }, Address { from: 2, to: 3 }],
        ).len() == 0,
{
    // Unfolded beside the values, the rule spends most of the limit.
    hide(spec_addresses);
    hide(spec_names);
    hide(spec_names_alone);
    assert(spec_addresses(spec_codes("https://example.org/(@mika:example.org) #room:example.org"@))
        == seq![(0int, 39int)]) by {
        reveal_strlit("https://example.org/(@mika:example.org) #room:example.org");
        assert(spec_codes("https://example.org/(@mika:example.org) #room:example.org"@)
            =~= spec_https() + spec_example() + seq![
            0x2Fu32,
            0x28u32,
            0x40u32,
            0x6Du32,
            0x69u32,
            0x6Bu32,
            0x61u32,
            0x3Au32,
        ] + spec_example() + seq![
            0x29u32,
            0x20u32,
            0x23u32,
            0x72u32,
            0x6Fu32,
            0x6Fu32,
            0x6Du32,
            0x3Au32,
        ] + spec_example());
        assert(spec_addresses(
            spec_https() + spec_example() + seq![
                0x2Fu32,
                0x28u32,
                0x40u32,
                0x6Du32,
                0x69u32,
                0x6Bu32,
                0x61u32,
                0x3Au32,
            ] + spec_example() + seq![
                0x29u32,
                0x20u32,
                0x23u32,
                0x72u32,
                0x6Fu32,
                0x6Fu32,
                0x6Du32,
                0x3Au32,
            ] + spec_example(),
        ) == seq![(0int, 39int)]) by (compute_only);
    }
    assert(spec_names(
        spec_codes("https://example.org/(@mika:example.org) #room:example.org"@),
        seq![Address { from: 0, to: 39 }],
    ) == seq![(40int, 57int, NameKind::Room)]) by {
        reveal_strlit("https://example.org/(@mika:example.org) #room:example.org");
        assert(spec_codes("https://example.org/(@mika:example.org) #room:example.org"@)
            =~= spec_https() + spec_example() + seq![
            0x2Fu32,
            0x28u32,
            0x40u32,
            0x6Du32,
            0x69u32,
            0x6Bu32,
            0x61u32,
            0x3Au32,
        ] + spec_example() + seq![
            0x29u32,
            0x20u32,
            0x23u32,
            0x72u32,
            0x6Fu32,
            0x6Fu32,
            0x6Du32,
            0x3Au32,
        ] + spec_example());
        assert(spec_names(
            spec_https() + spec_example() + seq![
                0x2Fu32,
                0x28u32,
                0x40u32,
                0x6Du32,
                0x69u32,
                0x6Bu32,
                0x61u32,
                0x3Au32,
            ] + spec_example() + seq![
                0x29u32,
                0x20u32,
                0x23u32,
                0x72u32,
                0x6Fu32,
                0x6Fu32,
                0x6Du32,
                0x3Au32,
            ] + spec_example(),
            seq![Address { from: 0, to: 39 }],
        ) == seq![(40int, 57int, NameKind::Room)]) by (compute_only);
    }
    assert(spec_names_alone(
        spec_codes("https://example.org/(@mika:example.org) #room:example.org"@),
    ) == seq![(21int, 38int, NameKind::User), (40int, 57int, NameKind::Room)]) by {
        reveal_strlit("https://example.org/(@mika:example.org) #room:example.org");
        assert(spec_codes("https://example.org/(@mika:example.org) #room:example.org"@)
            =~= spec_https() + spec_example() + seq![
            0x2Fu32,
            0x28u32,
            0x40u32,
            0x6Du32,
            0x69u32,
            0x6Bu32,
            0x61u32,
            0x3Au32,
        ] + spec_example() + seq![
            0x29u32,
            0x20u32,
            0x23u32,
            0x72u32,
            0x6Fu32,
            0x6Fu32,
            0x6Du32,
            0x3Au32,
        ] + spec_example());
        assert(spec_names_alone(
            spec_https() + spec_example() + seq![
                0x2Fu32,
                0x28u32,
                0x40u32,
                0x6Du32,
                0x69u32,
                0x6Bu32,
                0x61u32,
                0x3Au32,
            ] + spec_example() + seq![
                0x29u32,
                0x20u32,
                0x23u32,
                0x72u32,
                0x6Fu32,
                0x6Fu32,
                0x6Du32,
                0x3Au32,
            ] + spec_example(),
        ) == seq![(21int, 38int, NameKind::User), (40int, 57int, NameKind::Room)])
            by (compute_only);
    }
    assert(spec_names(
        spec_codes("matrix:r/room:example.org,https://example.org"@),
        seq![Address { from: 26, to: 45 }],
    ) == seq![(0int, 25int, NameKind::Uri)]) by {
        reveal_strlit("matrix:r/room:example.org,https://example.org");
        assert(spec_codes("matrix:r/room:example.org,https://example.org"@) =~= spec_uri_scheme()
            + seq![0x72u32, 0x2Fu32, 0x72u32, 0x6Fu32, 0x6Fu32, 0x6Du32, 0x3Au32] + spec_example()
            + seq![0x2Cu32] + spec_https() + spec_example());
        assert(spec_names(
            spec_uri_scheme() + seq![0x72u32, 0x2Fu32, 0x72u32, 0x6Fu32, 0x6Fu32, 0x6Du32, 0x3Au32]
                + spec_example() + seq![0x2Cu32] + spec_https() + spec_example(),
            seq![Address { from: 26, to: 45 }],
        ) == seq![(0int, 25int, NameKind::Uri)]) by (compute_only);
    }
    assert(spec_names(spec_codes(",@a:b.org"@), seq![Address { from: 0, to: 1 }]) == seq![
        (1int, 9int, NameKind::User),
    ]) by {
        reveal_strlit(",@a:b.org");
        assert(spec_codes(",@a:b.org"@) =~= seq![
            0x2Cu32,
            0x40u32,
            0x61u32,
            0x3Au32,
            0x62u32,
            0x2Eu32,
            0x6Fu32,
            0x72u32,
        ] + seq![0x67u32]);
        assert(spec_names(
            seq![0x2Cu32, 0x40u32, 0x61u32, 0x3Au32, 0x62u32, 0x2Eu32, 0x6Fu32, 0x72u32] + seq![
                0x67u32,
            ],
            seq![Address { from: 0, to: 1 }],
        ) == seq![(1int, 9int, NameKind::User)]) by (compute_only);
    }
    assert(spec_names(spec_codes("x@a:b.org"@), seq![Address { from: 0, to: 1 }]).len() == 0) by {
        reveal_strlit("x@a:b.org");
        assert(spec_codes("x@a:b.org"@) =~= seq![
            0x78u32,
            0x40u32,
            0x61u32,
            0x3Au32,
            0x62u32,
            0x2Eu32,
            0x6Fu32,
            0x72u32,
        ] + seq![0x67u32]);
        assert(spec_names(
            seq![0x78u32, 0x40u32, 0x61u32, 0x3Au32, 0x62u32, 0x2Eu32, 0x6Fu32, 0x72u32] + seq![
                0x67u32,
            ],
            seq![Address { from: 0, to: 1 }],
        ).len() == 0) by (compute_only);
    }
    assert(spec_names(
        spec_codes(",@a:b.org"@),
        seq![Address { from: 8, to: 20 }, Address { from: 5, to: 2 }],
    ) == seq![(1int, 8int, NameKind::User)]) by {
        reveal_strlit(",@a:b.org");
        assert(spec_codes(",@a:b.org"@) =~= seq![
            0x2Cu32,
            0x40u32,
            0x61u32,
            0x3Au32,
            0x62u32,
            0x2Eu32,
            0x6Fu32,
            0x72u32,
        ] + seq![0x67u32]);
        assert(spec_names(
            seq![0x2Cu32, 0x40u32, 0x61u32, 0x3Au32, 0x62u32, 0x2Eu32, 0x6Fu32, 0x72u32] + seq![
                0x67u32,
            ],
            seq![Address { from: 8, to: 20 }, Address { from: 5, to: 2 }],
        ) == seq![(1int, 8int, NameKind::User)]) by (compute_only);
    }
    assert(spec_names(
        spec_codes(",@a:b.org"@),
        seq![Address { from: 4, to: 4 }, Address { from: 2, to: 3 }],
    ).len() == 0) by {
        reveal_strlit(",@a:b.org");
        assert(spec_codes(",@a:b.org"@) =~= seq![
            0x2Cu32,
            0x40u32,
            0x61u32,
            0x3Au32,
            0x62u32,
            0x2Eu32,
            0x6Fu32,
            0x72u32,
        ] + seq![0x67u32]);
        assert(spec_names(
            seq![0x2Cu32, 0x40u32, 0x61u32, 0x3Au32, 0x62u32, 0x2Eu32, 0x6Fu32, 0x72u32] + seq![
                0x67u32,
            ],
            seq![Address { from: 4, to: 4 }, Address { from: 2, to: 3 }],
        ).len() == 0) by (compute_only);
    }
}

/// MT-10, in values: `matrix:` URIs. With each of the five types; with the
/// scheme in any case; with a query, but for the full stop after it; in brackets;
/// between the marks of emphasis; with an identifier that starts with `_`, with
/// `%` or with a kanji, before an ideographic full stop; two divided by a comma,
/// which are one, as two web addresses are (MT-5); a room ID of room version 12
/// that starts with `-`, with its routing server; and identifiers that start
/// with `.`, `=` and `+`.
pub proof fn lemma_mt10_uris_in_values()
    ensures
        spec_names_alone(spec_codes("matrix:u/mika:example.org"@)) == seq![
            (0int, 25int, NameKind::Uri),
        ],
        spec_names_alone(spec_codes("MaTRiX:r/room:example.org"@)) == seq![
            (0int, 25int, NameKind::Uri),
        ],
        spec_names_alone(spec_codes("matrix:roomid/abc:example.org?via=example.org&action=join."@))
            == seq![(0int, 57int, NameKind::Uri)],
        spec_names_alone(spec_codes("matrix:user/mika:example.org"@)) == seq![
            (0int, 28int, NameKind::Uri),
        ],
        spec_names_alone(spec_codes("matrix:room/room:example.org"@)) == seq![
            (0int, 28int, NameKind::Uri),
        ],
        spec_names_alone(spec_codes("see (matrix:u/mika:example.org)."@)) == seq![
            (5int, 30int, NameKind::Uri),
        ],
        spec_names_alone(spec_codes("_matrix:u/a_"@)) == seq![(1int, 11int, NameKind::Uri)],
        spec_names_alone(spec_codes("matrix:u/_bot:example.org"@)) == seq![
            (0int, 25int, NameKind::Uri),
        ],
        spec_names_alone(spec_codes("matrix:r/%E9%83%A8:example.org"@)) == seq![
            (0int, 30int, NameKind::Uri),
        ],
        spec_names_alone(
            spec_codes("matrix:r/"@) + seq![0x90E8u32, 0x5C4Bu32] + spec_codes(":example.org"@)
                + seq![0x3002u32],
        ) == seq![(0int, 23int, NameKind::Uri)],
        spec_names_alone(spec_codes("matrix:u/a,matrix:u/b"@)) == seq![
            (0int, 21int, NameKind::Uri),
        ],
        spec_names_alone(
            spec_codes(
                "matrix:roomid/-AbCdEfGhIjKlMnOpQrStUvWxYz0123456789abcdeE?via=example.org"@,
            ),
        ) == seq![(0int, 73int, NameKind::Uri)],
        spec_names_alone(spec_codes("matrix:u/.a:example.org"@)) == seq![
            (0int, 23int, NameKind::Uri),
        ],
        spec_names_alone(spec_codes("matrix:u/=a:example.org"@)) == seq![
            (0int, 23int, NameKind::Uri),
        ],
        spec_names_alone(spec_codes("matrix:u/+a:example.org"@)) == seq![
            (0int, 23int, NameKind::Uri),
        ],
{
    // Unfolded beside the values, the rule spends most of the limit.
    hide(spec_names_alone);
    assert(spec_names_alone(spec_codes("matrix:u/mika:example.org"@)) == seq![
        (0int, 25int, NameKind::Uri),
    ]) by {
        reveal_strlit("matrix:u/mika:example.org");
        assert(spec_codes("matrix:u/mika:example.org"@) =~= spec_uri_scheme() + seq![
            0x75u32,
            0x2Fu32,
            0x6Du32,
            0x69u32,
            0x6Bu32,
            0x61u32,
            0x3Au32,
        ] + spec_example());
        assert(spec_names_alone(
            spec_uri_scheme() + seq![0x75u32, 0x2Fu32, 0x6Du32, 0x69u32, 0x6Bu32, 0x61u32, 0x3Au32]
                + spec_example(),
        ) == seq![(0int, 25int, NameKind::Uri)]) by (compute_only);
    }
    assert(spec_names_alone(spec_codes("MaTRiX:r/room:example.org"@)) == seq![
        (0int, 25int, NameKind::Uri),
    ]) by {
        reveal_strlit("MaTRiX:r/room:example.org");
        assert(spec_codes("MaTRiX:r/room:example.org"@) =~= seq![
            0x4Du32,
            0x61u32,
            0x54u32,
            0x52u32,
            0x69u32,
            0x58u32,
            0x3Au32,
            0x72u32,
        ] + seq![0x2Fu32, 0x72u32, 0x6Fu32, 0x6Fu32, 0x6Du32, 0x3Au32] + spec_example());
        assert(spec_names_alone(
            seq![0x4Du32, 0x61u32, 0x54u32, 0x52u32, 0x69u32, 0x58u32, 0x3Au32, 0x72u32] + seq![
                0x2Fu32,
                0x72u32,
                0x6Fu32,
                0x6Fu32,
                0x6Du32,
                0x3Au32,
            ] + spec_example(),
        ) == seq![(0int, 25int, NameKind::Uri)]) by (compute_only);
    }
    assert(spec_names_alone(
        spec_codes("matrix:roomid/abc:example.org?via=example.org&action=join."@),
    ) == seq![(0int, 57int, NameKind::Uri)]) by {
        reveal_strlit("matrix:roomid/abc:example.org?via=example.org&action=join.");
        assert(spec_codes("matrix:roomid/abc:example.org?via=example.org&action=join."@)
            =~= spec_uri_scheme() + seq![
            0x72u32,
            0x6Fu32,
            0x6Fu32,
            0x6Du32,
            0x69u32,
            0x64u32,
            0x2Fu32,
            0x61u32,
        ] + seq![0x62u32, 0x63u32, 0x3Au32] + spec_example() + seq![
            0x3Fu32,
            0x76u32,
            0x69u32,
            0x61u32,
            0x3Du32,
        ] + spec_example() + seq![
            0x26u32,
            0x61u32,
            0x63u32,
            0x74u32,
            0x69u32,
            0x6Fu32,
            0x6Eu32,
            0x3Du32,
        ] + seq![0x6Au32, 0x6Fu32, 0x69u32, 0x6Eu32, 0x2Eu32]);
        assert(spec_names_alone(
            spec_uri_scheme() + seq![
                0x72u32,
                0x6Fu32,
                0x6Fu32,
                0x6Du32,
                0x69u32,
                0x64u32,
                0x2Fu32,
                0x61u32,
            ] + seq![0x62u32, 0x63u32, 0x3Au32] + spec_example() + seq![
                0x3Fu32,
                0x76u32,
                0x69u32,
                0x61u32,
                0x3Du32,
            ] + spec_example() + seq![
                0x26u32,
                0x61u32,
                0x63u32,
                0x74u32,
                0x69u32,
                0x6Fu32,
                0x6Eu32,
                0x3Du32,
            ] + seq![0x6Au32, 0x6Fu32, 0x69u32, 0x6Eu32, 0x2Eu32],
        ) == seq![(0int, 57int, NameKind::Uri)]) by (compute_only);
    }
    assert(spec_names_alone(spec_codes("matrix:user/mika:example.org"@)) == seq![
        (0int, 28int, NameKind::Uri),
    ]) by {
        reveal_strlit("matrix:user/mika:example.org");
        assert(spec_codes("matrix:user/mika:example.org"@) =~= spec_uri_scheme() + seq![
            0x75u32,
            0x73u32,
            0x65u32,
            0x72u32,
            0x2Fu32,
            0x6Du32,
            0x69u32,
            0x6Bu32,
        ] + seq![0x61u32, 0x3Au32] + spec_example());
        assert(spec_names_alone(
            spec_uri_scheme() + seq![
                0x75u32,
                0x73u32,
                0x65u32,
                0x72u32,
                0x2Fu32,
                0x6Du32,
                0x69u32,
                0x6Bu32,
            ] + seq![0x61u32, 0x3Au32] + spec_example(),
        ) == seq![(0int, 28int, NameKind::Uri)]) by (compute_only);
    }
    assert(spec_names_alone(spec_codes("matrix:room/room:example.org"@)) == seq![
        (0int, 28int, NameKind::Uri),
    ]) by {
        reveal_strlit("matrix:room/room:example.org");
        assert(spec_codes("matrix:room/room:example.org"@) =~= spec_uri_scheme() + seq![
            0x72u32,
            0x6Fu32,
            0x6Fu32,
            0x6Du32,
            0x2Fu32,
            0x72u32,
            0x6Fu32,
            0x6Fu32,
        ] + seq![0x6Du32, 0x3Au32] + spec_example());
        assert(spec_names_alone(
            spec_uri_scheme() + seq![
                0x72u32,
                0x6Fu32,
                0x6Fu32,
                0x6Du32,
                0x2Fu32,
                0x72u32,
                0x6Fu32,
                0x6Fu32,
            ] + seq![0x6Du32, 0x3Au32] + spec_example(),
        ) == seq![(0int, 28int, NameKind::Uri)]) by (compute_only);
    }
    assert(spec_names_alone(spec_codes("see (matrix:u/mika:example.org)."@)) == seq![
        (5int, 30int, NameKind::Uri),
    ]) by {
        reveal_strlit("see (matrix:u/mika:example.org).");
        assert(spec_codes("see (matrix:u/mika:example.org)."@) =~= seq![
            0x73u32,
            0x65u32,
            0x65u32,
            0x20u32,
            0x28u32,
        ] + spec_uri_scheme() + seq![0x75u32, 0x2Fu32, 0x6Du32, 0x69u32, 0x6Bu32, 0x61u32, 0x3Au32]
            + spec_example() + seq![0x29u32, 0x2Eu32]);
        assert(spec_names_alone(
            seq![0x73u32, 0x65u32, 0x65u32, 0x20u32, 0x28u32] + spec_uri_scheme() + seq![
                0x75u32,
                0x2Fu32,
                0x6Du32,
                0x69u32,
                0x6Bu32,
                0x61u32,
                0x3Au32,
            ] + spec_example() + seq![0x29u32, 0x2Eu32],
        ) == seq![(5int, 30int, NameKind::Uri)]) by (compute_only);
    }
    assert(spec_names_alone(spec_codes("_matrix:u/a_"@)) == seq![(1int, 11int, NameKind::Uri)]) by {
        reveal_strlit("_matrix:u/a_");
        assert(spec_codes("_matrix:u/a_"@) =~= seq![0x5Fu32] + spec_uri_scheme() + seq![
            0x75u32,
            0x2Fu32,
            0x61u32,
            0x5Fu32,
        ]);
        assert(spec_names_alone(
            seq![0x5Fu32] + spec_uri_scheme() + seq![0x75u32, 0x2Fu32, 0x61u32, 0x5Fu32],
        ) == seq![(1int, 11int, NameKind::Uri)]) by (compute_only);
    }
    assert(spec_names_alone(spec_codes("matrix:u/_bot:example.org"@)) == seq![
        (0int, 25int, NameKind::Uri),
    ]) by {
        reveal_strlit("matrix:u/_bot:example.org");
        assert(spec_codes("matrix:u/_bot:example.org"@) =~= spec_uri_scheme() + seq![
            0x75u32,
            0x2Fu32,
            0x5Fu32,
            0x62u32,
            0x6Fu32,
            0x74u32,
            0x3Au32,
        ] + spec_example());
        assert(spec_names_alone(
            spec_uri_scheme() + seq![0x75u32, 0x2Fu32, 0x5Fu32, 0x62u32, 0x6Fu32, 0x74u32, 0x3Au32]
                + spec_example(),
        ) == seq![(0int, 25int, NameKind::Uri)]) by (compute_only);
    }
    assert(spec_names_alone(spec_codes("matrix:r/%E9%83%A8:example.org"@)) == seq![
        (0int, 30int, NameKind::Uri),
    ]) by {
        reveal_strlit("matrix:r/%E9%83%A8:example.org");
        assert(spec_codes("matrix:r/%E9%83%A8:example.org"@) =~= spec_uri_scheme() + seq![
            0x72u32,
            0x2Fu32,
            0x25u32,
            0x45u32,
            0x39u32,
            0x25u32,
            0x38u32,
            0x33u32,
        ] + seq![0x25u32, 0x41u32, 0x38u32, 0x3Au32] + spec_example());
        assert(spec_names_alone(
            spec_uri_scheme() + seq![
                0x72u32,
                0x2Fu32,
                0x25u32,
                0x45u32,
                0x39u32,
                0x25u32,
                0x38u32,
                0x33u32,
            ] + seq![0x25u32, 0x41u32, 0x38u32, 0x3Au32] + spec_example(),
        ) == seq![(0int, 30int, NameKind::Uri)]) by (compute_only);
    }
    assert(spec_names_alone(
        spec_codes("matrix:r/"@) + seq![0x90E8u32, 0x5C4Bu32] + spec_codes(":example.org"@) + seq![
            0x3002u32,
        ],
    ) == seq![(0int, 23int, NameKind::Uri)]) by {
        reveal_strlit(":example.org");
        assert(spec_codes(":example.org"@) =~= seq![0x3Au32] + spec_example());
        reveal_strlit("matrix:r/");
        assert(spec_codes("matrix:r/"@) =~= spec_uri_scheme() + seq![0x72u32, 0x2Fu32]);
        assert(spec_names_alone(
            (spec_uri_scheme() + seq![0x72u32, 0x2Fu32]) + seq![0x90E8u32, 0x5C4Bu32] + (seq![
                0x3Au32,
            ] + spec_example()) + seq![0x3002u32],
        ) == seq![(0int, 23int, NameKind::Uri)]) by (compute_only);
    }
    assert(spec_names_alone(spec_codes("matrix:u/a,matrix:u/b"@)) == seq![
        (0int, 21int, NameKind::Uri),
    ]) by {
        reveal_strlit("matrix:u/a,matrix:u/b");
        assert(spec_codes("matrix:u/a,matrix:u/b"@) =~= spec_uri_scheme() + seq![
            0x75u32,
            0x2Fu32,
            0x61u32,
            0x2Cu32,
        ] + spec_uri_scheme() + seq![0x75u32, 0x2Fu32, 0x62u32]);
        assert(spec_names_alone(
            spec_uri_scheme() + seq![0x75u32, 0x2Fu32, 0x61u32, 0x2Cu32] + spec_uri_scheme() + seq![
                0x75u32,
                0x2Fu32,
                0x62u32,
            ],
        ) == seq![(0int, 21int, NameKind::Uri)]) by (compute_only);
    }
    assert(spec_names_alone(
        spec_codes("matrix:roomid/-AbCdEfGhIjKlMnOpQrStUvWxYz0123456789abcdeE?via=example.org"@),
    ) == seq![(0int, 73int, NameKind::Uri)]) by {
        reveal_strlit("matrix:roomid/-AbCdEfGhIjKlMnOpQrStUvWxYz0123456789abcdeE?via=example.org");
        assert(spec_codes(
            "matrix:roomid/-AbCdEfGhIjKlMnOpQrStUvWxYz0123456789abcdeE?via=example.org"@,
        ) =~= spec_uri_scheme() + seq![
            0x72u32,
            0x6Fu32,
            0x6Fu32,
            0x6Du32,
            0x69u32,
            0x64u32,
            0x2Fu32,
            0x2Du32,
        ] + seq![0x41u32, 0x62u32, 0x43u32, 0x64u32, 0x45u32, 0x66u32, 0x47u32, 0x68u32] + seq![
            0x49u32,
            0x6Au32,
            0x4Bu32,
            0x6Cu32,
            0x4Du32,
            0x6Eu32,
            0x4Fu32,
            0x70u32,
        ] + seq![0x51u32, 0x72u32, 0x53u32, 0x74u32, 0x55u32, 0x76u32, 0x57u32, 0x78u32] + seq![
            0x59u32,
            0x7Au32,
            0x30u32,
            0x31u32,
            0x32u32,
            0x33u32,
            0x34u32,
            0x35u32,
        ] + seq![0x36u32, 0x37u32, 0x38u32, 0x39u32, 0x61u32, 0x62u32, 0x63u32, 0x64u32] + seq![
            0x65u32,
            0x45u32,
            0x3Fu32,
            0x76u32,
            0x69u32,
            0x61u32,
            0x3Du32,
        ] + spec_example());
        assert(spec_names_alone(
            spec_uri_scheme() + seq![
                0x72u32,
                0x6Fu32,
                0x6Fu32,
                0x6Du32,
                0x69u32,
                0x64u32,
                0x2Fu32,
                0x2Du32,
            ] + seq![0x41u32, 0x62u32, 0x43u32, 0x64u32, 0x45u32, 0x66u32, 0x47u32, 0x68u32] + seq![
                0x49u32,
                0x6Au32,
                0x4Bu32,
                0x6Cu32,
                0x4Du32,
                0x6Eu32,
                0x4Fu32,
                0x70u32,
            ] + seq![0x51u32, 0x72u32, 0x53u32, 0x74u32, 0x55u32, 0x76u32, 0x57u32, 0x78u32] + seq![
                0x59u32,
                0x7Au32,
                0x30u32,
                0x31u32,
                0x32u32,
                0x33u32,
                0x34u32,
                0x35u32,
            ] + seq![0x36u32, 0x37u32, 0x38u32, 0x39u32, 0x61u32, 0x62u32, 0x63u32, 0x64u32] + seq![
                0x65u32,
                0x45u32,
                0x3Fu32,
                0x76u32,
                0x69u32,
                0x61u32,
                0x3Du32,
            ] + spec_example(),
        ) == seq![(0int, 73int, NameKind::Uri)]) by (compute_only);
    }
    assert(spec_names_alone(spec_codes("matrix:u/.a:example.org"@)) == seq![
        (0int, 23int, NameKind::Uri),
    ]) by {
        reveal_strlit("matrix:u/.a:example.org");
        assert(spec_codes("matrix:u/.a:example.org"@) =~= spec_uri_scheme() + seq![
            0x75u32,
            0x2Fu32,
            0x2Eu32,
            0x61u32,
            0x3Au32,
        ] + spec_example());
        assert(spec_names_alone(
            spec_uri_scheme() + seq![0x75u32, 0x2Fu32, 0x2Eu32, 0x61u32, 0x3Au32] + spec_example(),
        ) == seq![(0int, 23int, NameKind::Uri)]) by (compute_only);
    }
    assert(spec_names_alone(spec_codes("matrix:u/=a:example.org"@)) == seq![
        (0int, 23int, NameKind::Uri),
    ]) by {
        reveal_strlit("matrix:u/=a:example.org");
        assert(spec_codes("matrix:u/=a:example.org"@) =~= spec_uri_scheme() + seq![
            0x75u32,
            0x2Fu32,
            0x3Du32,
            0x61u32,
            0x3Au32,
        ] + spec_example());
        assert(spec_names_alone(
            spec_uri_scheme() + seq![0x75u32, 0x2Fu32, 0x3Du32, 0x61u32, 0x3Au32] + spec_example(),
        ) == seq![(0int, 23int, NameKind::Uri)]) by (compute_only);
    }
    assert(spec_names_alone(spec_codes("matrix:u/+a:example.org"@)) == seq![
        (0int, 23int, NameKind::Uri),
    ]) by {
        reveal_strlit("matrix:u/+a:example.org");
        assert(spec_codes("matrix:u/+a:example.org"@) =~= spec_uri_scheme() + seq![
            0x75u32,
            0x2Fu32,
            0x2Bu32,
            0x61u32,
            0x3Au32,
        ] + spec_example());
        assert(spec_names_alone(
            spec_uri_scheme() + seq![0x75u32, 0x2Fu32, 0x2Bu32, 0x61u32, 0x3Au32] + spec_example(),
        ) == seq![(0int, 23int, NameKind::Uri)]) by (compute_only);
    }
}

/// MT-10, in values: texts without a `matrix:` URI. Another type, or one in
/// capital letters; nothing after the type, or a space, a `_` alone, a bracket,
/// an ellipsis or an `@`; an authority; a letter or digit before it; no colon;
/// one or three full stops alone after the type; and a `#`, `!`, `$` or `/`
/// there.
pub proof fn lemma_mt10_no_uris_in_values()
    ensures
        spec_names_alone(spec_codes("matrix:U/a"@)).len() == 0,
        spec_names_alone(spec_codes("matrix:e/a"@)).len() == 0,
        spec_names_alone(spec_codes("matrix:rooms/a"@)).len() == 0,
        spec_names_alone(spec_codes("matrix:u"@)).len() == 0,
        spec_names_alone(spec_codes("matrix:u/"@)).len() == 0,
        spec_names_alone(spec_codes("matrix:u/ a"@)).len() == 0,
        spec_names_alone(spec_codes("matrix:u/_"@)).len() == 0,
        spec_names_alone(spec_codes("matrix:u/(a)"@)).len() == 0,
        spec_names_alone(spec_codes("matrix:u/"@) + seq![0x2026u32]).len() == 0,
        spec_names_alone(spec_codes("matrix:u/@a"@)).len() == 0,
        spec_names_alone(spec_codes("matrix://example.org/u/a"@)).len() == 0,
        spec_names_alone(spec_codes("xmatrix:u/a"@)).len() == 0,
        spec_names_alone(spec_codes("9matrix:u/a"@)).len() == 0,
        spec_names_alone(spec_codes("matrix u/a"@)).len() == 0,
        spec_names_alone(spec_codes("matrix:u/."@)).len() == 0,
        spec_names_alone(spec_codes("matrix:u/..."@)).len() == 0,
        spec_names_alone(spec_codes("matrix:r/#a:example.org"@)).len() == 0,
        spec_names_alone(spec_codes("matrix:roomid/!a:example.org"@)).len() == 0,
        spec_names_alone(spec_codes("matrix:roomid/$a"@)).len() == 0,
        spec_names_alone(spec_codes("matrix:u//a:example.org"@)).len() == 0,
{
    // Unfolded beside the values, the rule spends most of the limit.
    hide(spec_names_alone);
    assert(spec_names_alone(spec_codes("matrix:U/a"@)).len() == 0) by {
        reveal_strlit("matrix:U/a");
        assert(spec_codes("matrix:U/a"@) =~= spec_uri_scheme() + seq![0x55u32, 0x2Fu32, 0x61u32]);
        assert(spec_names_alone(spec_uri_scheme() + seq![0x55u32, 0x2Fu32, 0x61u32]).len() == 0)
            by (compute_only);
    }
    assert(spec_names_alone(spec_codes("matrix:e/a"@)).len() == 0) by {
        reveal_strlit("matrix:e/a");
        assert(spec_codes("matrix:e/a"@) =~= spec_uri_scheme() + seq![0x65u32, 0x2Fu32, 0x61u32]);
        assert(spec_names_alone(spec_uri_scheme() + seq![0x65u32, 0x2Fu32, 0x61u32]).len() == 0)
            by (compute_only);
    }
    assert(spec_names_alone(spec_codes("matrix:rooms/a"@)).len() == 0) by {
        reveal_strlit("matrix:rooms/a");
        assert(spec_codes("matrix:rooms/a"@) =~= spec_uri_scheme() + seq![
            0x72u32,
            0x6Fu32,
            0x6Fu32,
            0x6Du32,
            0x73u32,
            0x2Fu32,
            0x61u32,
        ]);
        assert(spec_names_alone(
            spec_uri_scheme() + seq![0x72u32, 0x6Fu32, 0x6Fu32, 0x6Du32, 0x73u32, 0x2Fu32, 0x61u32],
        ).len() == 0) by (compute_only);
    }
    assert(spec_names_alone(spec_codes("matrix:u"@)).len() == 0) by {
        reveal_strlit("matrix:u");
        assert(spec_codes("matrix:u"@) =~= spec_uri_scheme() + seq![0x75u32]);
        assert(spec_names_alone(spec_uri_scheme() + seq![0x75u32]).len() == 0) by (compute_only);
    }
    assert(spec_names_alone(spec_codes("matrix:u/"@)).len() == 0) by {
        reveal_strlit("matrix:u/");
        assert(spec_codes("matrix:u/"@) =~= spec_uri_scheme() + seq![0x75u32, 0x2Fu32]);
        assert(spec_names_alone(spec_uri_scheme() + seq![0x75u32, 0x2Fu32]).len() == 0)
            by (compute_only);
    }
    assert(spec_names_alone(spec_codes("matrix:u/ a"@)).len() == 0) by {
        reveal_strlit("matrix:u/ a");
        assert(spec_codes("matrix:u/ a"@) =~= spec_uri_scheme() + seq![
            0x75u32,
            0x2Fu32,
            0x20u32,
            0x61u32,
        ]);
        assert(spec_names_alone(spec_uri_scheme() + seq![0x75u32, 0x2Fu32, 0x20u32, 0x61u32]).len()
            == 0) by (compute_only);
    }
    assert(spec_names_alone(spec_codes("matrix:u/_"@)).len() == 0) by {
        reveal_strlit("matrix:u/_");
        assert(spec_codes("matrix:u/_"@) =~= spec_uri_scheme() + seq![0x75u32, 0x2Fu32, 0x5Fu32]);
        assert(spec_names_alone(spec_uri_scheme() + seq![0x75u32, 0x2Fu32, 0x5Fu32]).len() == 0)
            by (compute_only);
    }
    assert(spec_names_alone(spec_codes("matrix:u/(a)"@)).len() == 0) by {
        reveal_strlit("matrix:u/(a)");
        assert(spec_codes("matrix:u/(a)"@) =~= spec_uri_scheme() + seq![
            0x75u32,
            0x2Fu32,
            0x28u32,
            0x61u32,
            0x29u32,
        ]);
        assert(spec_names_alone(
            spec_uri_scheme() + seq![0x75u32, 0x2Fu32, 0x28u32, 0x61u32, 0x29u32],
        ).len() == 0) by (compute_only);
    }
    assert(spec_names_alone(spec_codes("matrix:u/"@) + seq![0x2026u32]).len() == 0) by {
        reveal_strlit("matrix:u/");
        assert(spec_codes("matrix:u/"@) =~= spec_uri_scheme() + seq![0x75u32, 0x2Fu32]);
        assert(spec_names_alone(
            (spec_uri_scheme() + seq![0x75u32, 0x2Fu32]) + seq![0x2026u32],
        ).len() == 0) by (compute_only);
    }
    assert(spec_names_alone(spec_codes("matrix:u/@a"@)).len() == 0) by {
        reveal_strlit("matrix:u/@a");
        assert(spec_codes("matrix:u/@a"@) =~= spec_uri_scheme() + seq![
            0x75u32,
            0x2Fu32,
            0x40u32,
            0x61u32,
        ]);
        assert(spec_names_alone(spec_uri_scheme() + seq![0x75u32, 0x2Fu32, 0x40u32, 0x61u32]).len()
            == 0) by (compute_only);
    }
    assert(spec_names_alone(spec_codes("matrix://example.org/u/a"@)).len() == 0) by {
        reveal_strlit("matrix://example.org/u/a");
        assert(spec_codes("matrix://example.org/u/a"@) =~= spec_uri_scheme() + seq![
            0x2Fu32,
            0x2Fu32,
        ] + spec_example() + seq![0x2Fu32, 0x75u32, 0x2Fu32, 0x61u32]);
        assert(spec_names_alone(
            spec_uri_scheme() + seq![0x2Fu32, 0x2Fu32] + spec_example() + seq![
                0x2Fu32,
                0x75u32,
                0x2Fu32,
                0x61u32,
            ],
        ).len() == 0) by (compute_only);
    }
    assert(spec_names_alone(spec_codes("xmatrix:u/a"@)).len() == 0) by {
        reveal_strlit("xmatrix:u/a");
        assert(spec_codes("xmatrix:u/a"@) =~= seq![0x78u32] + spec_uri_scheme() + seq![
            0x75u32,
            0x2Fu32,
            0x61u32,
        ]);
        assert(spec_names_alone(
            seq![0x78u32] + spec_uri_scheme() + seq![0x75u32, 0x2Fu32, 0x61u32],
        ).len() == 0) by (compute_only);
    }
    assert(spec_names_alone(spec_codes("9matrix:u/a"@)).len() == 0) by {
        reveal_strlit("9matrix:u/a");
        assert(spec_codes("9matrix:u/a"@) =~= seq![0x39u32] + spec_uri_scheme() + seq![
            0x75u32,
            0x2Fu32,
            0x61u32,
        ]);
        assert(spec_names_alone(
            seq![0x39u32] + spec_uri_scheme() + seq![0x75u32, 0x2Fu32, 0x61u32],
        ).len() == 0) by (compute_only);
    }
    assert(spec_names_alone(spec_codes("matrix u/a"@)).len() == 0) by {
        reveal_strlit("matrix u/a");
        assert(spec_codes("matrix u/a"@) =~= seq![
            0x6Du32,
            0x61u32,
            0x74u32,
            0x72u32,
            0x69u32,
            0x78u32,
            0x20u32,
            0x75u32,
        ] + seq![0x2Fu32, 0x61u32]);
        assert(spec_names_alone(
            seq![0x6Du32, 0x61u32, 0x74u32, 0x72u32, 0x69u32, 0x78u32, 0x20u32, 0x75u32] + seq![
                0x2Fu32,
                0x61u32,
            ],
        ).len() == 0) by (compute_only);
    }
    assert(spec_names_alone(spec_codes("matrix:u/."@)).len() == 0) by {
        reveal_strlit("matrix:u/.");
        assert(spec_codes("matrix:u/."@) =~= spec_uri_scheme() + seq![0x75u32, 0x2Fu32, 0x2Eu32]);
        assert(spec_names_alone(spec_uri_scheme() + seq![0x75u32, 0x2Fu32, 0x2Eu32]).len() == 0)
            by (compute_only);
    }
    assert(spec_names_alone(spec_codes("matrix:u/..."@)).len() == 0) by {
        reveal_strlit("matrix:u/...");
        assert(spec_codes("matrix:u/..."@) =~= spec_uri_scheme() + seq![
            0x75u32,
            0x2Fu32,
            0x2Eu32,
            0x2Eu32,
            0x2Eu32,
        ]);
        assert(spec_names_alone(
            spec_uri_scheme() + seq![0x75u32, 0x2Fu32, 0x2Eu32, 0x2Eu32, 0x2Eu32],
        ).len() == 0) by (compute_only);
    }
    assert(spec_names_alone(spec_codes("matrix:r/#a:example.org"@)).len() == 0) by {
        reveal_strlit("matrix:r/#a:example.org");
        assert(spec_codes("matrix:r/#a:example.org"@) =~= spec_uri_scheme() + seq![
            0x72u32,
            0x2Fu32,
            0x23u32,
            0x61u32,
            0x3Au32,
        ] + spec_example());
        assert(spec_names_alone(
            spec_uri_scheme() + seq![0x72u32, 0x2Fu32, 0x23u32, 0x61u32, 0x3Au32] + spec_example(),
        ).len() == 0) by (compute_only);
    }
    assert(spec_names_alone(spec_codes("matrix:roomid/!a:example.org"@)).len() == 0) by {
        reveal_strlit("matrix:roomid/!a:example.org");
        assert(spec_codes("matrix:roomid/!a:example.org"@) =~= spec_uri_scheme() + seq![
            0x72u32,
            0x6Fu32,
            0x6Fu32,
            0x6Du32,
            0x69u32,
            0x64u32,
            0x2Fu32,
            0x21u32,
        ] + seq![0x61u32, 0x3Au32] + spec_example());
        assert(spec_names_alone(
            spec_uri_scheme() + seq![
                0x72u32,
                0x6Fu32,
                0x6Fu32,
                0x6Du32,
                0x69u32,
                0x64u32,
                0x2Fu32,
                0x21u32,
            ] + seq![0x61u32, 0x3Au32] + spec_example(),
        ).len() == 0) by (compute_only);
    }
    assert(spec_names_alone(spec_codes("matrix:roomid/$a"@)).len() == 0) by {
        reveal_strlit("matrix:roomid/$a");
        assert(spec_codes("matrix:roomid/$a"@) =~= spec_uri_scheme() + seq![
            0x72u32,
            0x6Fu32,
            0x6Fu32,
            0x6Du32,
            0x69u32,
            0x64u32,
            0x2Fu32,
            0x24u32,
        ] + seq![0x61u32]);
        assert(spec_names_alone(
            spec_uri_scheme() + seq![
                0x72u32,
                0x6Fu32,
                0x6Fu32,
                0x6Du32,
                0x69u32,
                0x64u32,
                0x2Fu32,
                0x24u32,
            ] + seq![0x61u32],
        ).len() == 0) by (compute_only);
    }
    assert(spec_names_alone(spec_codes("matrix:u//a:example.org"@)).len() == 0) by {
        reveal_strlit("matrix:u//a:example.org");
        assert(spec_codes("matrix:u//a:example.org"@) =~= spec_uri_scheme() + seq![
            0x75u32,
            0x2Fu32,
            0x2Fu32,
            0x61u32,
            0x3Au32,
        ] + spec_example());
        assert(spec_names_alone(
            spec_uri_scheme() + seq![0x75u32, 0x2Fu32, 0x2Fu32, 0x61u32, 0x3Au32] + spec_example(),
        ).len() == 0) by (compute_only);
    }
}

/// MT-11, in values: user IDs.
///
/// - Found: alone; with every kind of character a localpart may hold, before a
///   full stop; in brackets and in quotation marks; between two hiragana; and
///   two divided by a comma.
/// - None: a mail address, also with a port; an empty localpart; no colon, or
///   nothing after it; a server without a dot; a space, a `!` or a kanji in the
///   localpart; a second `@` before it; and a time of day, whose last label
///   would be one letter.
pub proof fn lemma_mt11_user_ids_in_values()
    ensures
        spec_names_alone(spec_codes("@mika:example.org"@)) == seq![(0int, 17int, NameKind::User)],
        spec_names_alone(spec_codes("Ask @Mika_1.a=b-c/d+e:example.org."@)) == seq![
            (4int, 33int, NameKind::User),
        ],
        spec_names_alone(spec_codes("(@a:b.cd)"@)) == seq![(1int, 8int, NameKind::User)],
        spec_names_alone(seq![0x22u32] + spec_codes("@a:b.cd"@) + seq![0x22u32]) == seq![
            (1int, 8int, NameKind::User),
        ],
        spec_names_alone(seq![0x306Fu32] + spec_codes("@mika:example.org"@) + seq![0x3068u32])
            == seq![(1int, 18int, NameKind::User)],
        spec_names_alone(spec_codes("@a:b.org,@c:d.org"@)) == seq![
            (0int, 8int, NameKind::User),
            (9int, 17int, NameKind::User),
        ],
        spec_names_alone(spec_codes("write to mika@example.org"@)).len() == 0,
        spec_names_alone(spec_codes("mika@example.org:80"@)).len() == 0,
        spec_names_alone(spec_codes("@:example.org"@)).len() == 0,
        spec_names_alone(spec_codes("@mika"@)).len() == 0,
        spec_names_alone(spec_codes("@mika:"@)).len() == 0,
        spec_names_alone(spec_codes("@mika:example"@)).len() == 0,
        spec_names_alone(spec_codes("@mi ka:example.org"@)).len() == 0,
        spec_names_alone(spec_codes("@mi!ka:example.org"@)).len() == 0,
        spec_names_alone(spec_codes("@"@) + seq![0x90E8u32] + spec_codes(":example.org"@)).len()
            == 0,
        spec_names_alone(spec_codes("@@a:b.org"@)).len() == 0,
        spec_names_alone(spec_codes("@5:30p.m."@)).len() == 0,
{
    // Unfolded beside the values, the rule spends most of the limit.
    hide(spec_names_alone);
    assert(spec_names_alone(spec_codes("@mika:example.org"@)) == seq![
        (0int, 17int, NameKind::User),
    ]) by {
        reveal_strlit("@mika:example.org");
        assert(spec_codes("@mika:example.org"@) =~= seq![
            0x40u32,
            0x6Du32,
            0x69u32,
            0x6Bu32,
            0x61u32,
            0x3Au32,
        ] + spec_example());
        assert(spec_names_alone(
            seq![0x40u32, 0x6Du32, 0x69u32, 0x6Bu32, 0x61u32, 0x3Au32] + spec_example(),
        ) == seq![(0int, 17int, NameKind::User)]) by (compute_only);
    }
    assert(spec_names_alone(spec_codes("Ask @Mika_1.a=b-c/d+e:example.org."@)) == seq![
        (4int, 33int, NameKind::User),
    ]) by {
        reveal_strlit("Ask @Mika_1.a=b-c/d+e:example.org.");
        assert(spec_codes("Ask @Mika_1.a=b-c/d+e:example.org."@) =~= seq![
            0x41u32,
            0x73u32,
            0x6Bu32,
            0x20u32,
            0x40u32,
            0x4Du32,
            0x69u32,
            0x6Bu32,
        ] + seq![0x61u32, 0x5Fu32, 0x31u32, 0x2Eu32, 0x61u32, 0x3Du32, 0x62u32, 0x2Du32] + seq![
            0x63u32,
            0x2Fu32,
            0x64u32,
            0x2Bu32,
            0x65u32,
            0x3Au32,
        ] + spec_example() + seq![0x2Eu32]);
        assert(spec_names_alone(
            seq![0x41u32, 0x73u32, 0x6Bu32, 0x20u32, 0x40u32, 0x4Du32, 0x69u32, 0x6Bu32] + seq![
                0x61u32,
                0x5Fu32,
                0x31u32,
                0x2Eu32,
                0x61u32,
                0x3Du32,
                0x62u32,
                0x2Du32,
            ] + seq![0x63u32, 0x2Fu32, 0x64u32, 0x2Bu32, 0x65u32, 0x3Au32] + spec_example() + seq![
                0x2Eu32,
            ],
        ) == seq![(4int, 33int, NameKind::User)]) by (compute_only);
    }
    assert(spec_names_alone(spec_codes("(@a:b.cd)"@)) == seq![(1int, 8int, NameKind::User)]) by {
        reveal_strlit("(@a:b.cd)");
        assert(spec_codes("(@a:b.cd)"@) =~= seq![
            0x28u32,
            0x40u32,
            0x61u32,
            0x3Au32,
            0x62u32,
            0x2Eu32,
            0x63u32,
            0x64u32,
        ] + seq![0x29u32]);
        assert(spec_names_alone(
            seq![0x28u32, 0x40u32, 0x61u32, 0x3Au32, 0x62u32, 0x2Eu32, 0x63u32, 0x64u32] + seq![
                0x29u32,
            ],
        ) == seq![(1int, 8int, NameKind::User)]) by (compute_only);
    }
    assert(spec_names_alone(seq![0x22u32] + spec_codes("@a:b.cd"@) + seq![0x22u32]) == seq![
        (1int, 8int, NameKind::User),
    ]) by {
        reveal_strlit("@a:b.cd");
        assert(spec_codes("@a:b.cd"@) =~= seq![
            0x40u32,
            0x61u32,
            0x3Au32,
            0x62u32,
            0x2Eu32,
            0x63u32,
            0x64u32,
        ]);
        assert(spec_names_alone(
            seq![0x22u32] + seq![0x40u32, 0x61u32, 0x3Au32, 0x62u32, 0x2Eu32, 0x63u32, 0x64u32]
                + seq![0x22u32],
        ) == seq![(1int, 8int, NameKind::User)]) by (compute_only);
    }
    assert(spec_names_alone(seq![0x306Fu32] + spec_codes("@mika:example.org"@) + seq![0x3068u32])
        == seq![(1int, 18int, NameKind::User)]) by {
        reveal_strlit("@mika:example.org");
        assert(spec_codes("@mika:example.org"@) =~= seq![
            0x40u32,
            0x6Du32,
            0x69u32,
            0x6Bu32,
            0x61u32,
            0x3Au32,
        ] + spec_example());
        assert(spec_names_alone(
            seq![0x306Fu32] + (seq![0x40u32, 0x6Du32, 0x69u32, 0x6Bu32, 0x61u32, 0x3Au32]
                + spec_example()) + seq![0x3068u32],
        ) == seq![(1int, 18int, NameKind::User)]) by (compute_only);
    }
    assert(spec_names_alone(spec_codes("@a:b.org,@c:d.org"@)) == seq![
        (0int, 8int, NameKind::User),
        (9int, 17int, NameKind::User),
    ]) by {
        reveal_strlit("@a:b.org,@c:d.org");
        assert(spec_codes("@a:b.org,@c:d.org"@) =~= seq![
            0x40u32,
            0x61u32,
            0x3Au32,
            0x62u32,
            0x2Eu32,
            0x6Fu32,
            0x72u32,
            0x67u32,
        ] + seq![0x2Cu32, 0x40u32, 0x63u32, 0x3Au32, 0x64u32, 0x2Eu32, 0x6Fu32, 0x72u32] + seq![
            0x67u32,
        ]);
        assert(spec_names_alone(
            seq![0x40u32, 0x61u32, 0x3Au32, 0x62u32, 0x2Eu32, 0x6Fu32, 0x72u32, 0x67u32] + seq![
                0x2Cu32,
                0x40u32,
                0x63u32,
                0x3Au32,
                0x64u32,
                0x2Eu32,
                0x6Fu32,
                0x72u32,
            ] + seq![0x67u32],
        ) == seq![(0int, 8int, NameKind::User), (9int, 17int, NameKind::User)]) by (compute_only);
    }
    assert(spec_names_alone(spec_codes("write to mika@example.org"@)).len() == 0) by {
        reveal_strlit("write to mika@example.org");
        assert(spec_codes("write to mika@example.org"@) =~= seq![
            0x77u32,
            0x72u32,
            0x69u32,
            0x74u32,
            0x65u32,
            0x20u32,
            0x74u32,
            0x6Fu32,
        ] + seq![0x20u32, 0x6Du32, 0x69u32, 0x6Bu32, 0x61u32, 0x40u32] + spec_example());
        assert(spec_names_alone(
            seq![0x77u32, 0x72u32, 0x69u32, 0x74u32, 0x65u32, 0x20u32, 0x74u32, 0x6Fu32] + seq![
                0x20u32,
                0x6Du32,
                0x69u32,
                0x6Bu32,
                0x61u32,
                0x40u32,
            ] + spec_example(),
        ).len() == 0) by (compute_only);
    }
    assert(spec_names_alone(spec_codes("mika@example.org:80"@)).len() == 0) by {
        reveal_strlit("mika@example.org:80");
        assert(spec_codes("mika@example.org:80"@) =~= seq![
            0x6Du32,
            0x69u32,
            0x6Bu32,
            0x61u32,
            0x40u32,
        ] + spec_example() + seq![0x3Au32, 0x38u32, 0x30u32]);
        assert(spec_names_alone(
            seq![0x6Du32, 0x69u32, 0x6Bu32, 0x61u32, 0x40u32] + spec_example() + seq![
                0x3Au32,
                0x38u32,
                0x30u32,
            ],
        ).len() == 0) by (compute_only);
    }
    assert(spec_names_alone(spec_codes("@:example.org"@)).len() == 0) by {
        reveal_strlit("@:example.org");
        assert(spec_codes("@:example.org"@) =~= seq![0x40u32, 0x3Au32] + spec_example());
        assert(spec_names_alone(seq![0x40u32, 0x3Au32] + spec_example()).len() == 0)
            by (compute_only);
    }
    assert(spec_names_alone(spec_codes("@mika"@)).len() == 0) by {
        reveal_strlit("@mika");
        assert(spec_codes("@mika"@) =~= seq![0x40u32, 0x6Du32, 0x69u32, 0x6Bu32, 0x61u32]);
        assert(spec_names_alone(seq![0x40u32, 0x6Du32, 0x69u32, 0x6Bu32, 0x61u32]).len() == 0)
            by (compute_only);
    }
    assert(spec_names_alone(spec_codes("@mika:"@)).len() == 0) by {
        reveal_strlit("@mika:");
        assert(spec_codes("@mika:"@) =~= seq![
            0x40u32,
            0x6Du32,
            0x69u32,
            0x6Bu32,
            0x61u32,
            0x3Au32,
        ]);
        assert(spec_names_alone(seq![0x40u32, 0x6Du32, 0x69u32, 0x6Bu32, 0x61u32, 0x3Au32]).len()
            == 0) by (compute_only);
    }
    assert(spec_names_alone(spec_codes("@mika:example"@)).len() == 0) by {
        reveal_strlit("@mika:example");
        assert(spec_codes("@mika:example"@) =~= seq![
            0x40u32,
            0x6Du32,
            0x69u32,
            0x6Bu32,
            0x61u32,
            0x3Au32,
            0x65u32,
            0x78u32,
        ] + seq![0x61u32, 0x6Du32, 0x70u32, 0x6Cu32, 0x65u32]);
        assert(spec_names_alone(
            seq![0x40u32, 0x6Du32, 0x69u32, 0x6Bu32, 0x61u32, 0x3Au32, 0x65u32, 0x78u32] + seq![
                0x61u32,
                0x6Du32,
                0x70u32,
                0x6Cu32,
                0x65u32,
            ],
        ).len() == 0) by (compute_only);
    }
    assert(spec_names_alone(spec_codes("@mi ka:example.org"@)).len() == 0) by {
        reveal_strlit("@mi ka:example.org");
        assert(spec_codes("@mi ka:example.org"@) =~= seq![
            0x40u32,
            0x6Du32,
            0x69u32,
            0x20u32,
            0x6Bu32,
            0x61u32,
            0x3Au32,
        ] + spec_example());
        assert(spec_names_alone(
            seq![0x40u32, 0x6Du32, 0x69u32, 0x20u32, 0x6Bu32, 0x61u32, 0x3Au32] + spec_example(),
        ).len() == 0) by (compute_only);
    }
    assert(spec_names_alone(spec_codes("@mi!ka:example.org"@)).len() == 0) by {
        reveal_strlit("@mi!ka:example.org");
        assert(spec_codes("@mi!ka:example.org"@) =~= seq![
            0x40u32,
            0x6Du32,
            0x69u32,
            0x21u32,
            0x6Bu32,
            0x61u32,
            0x3Au32,
        ] + spec_example());
        assert(spec_names_alone(
            seq![0x40u32, 0x6Du32, 0x69u32, 0x21u32, 0x6Bu32, 0x61u32, 0x3Au32] + spec_example(),
        ).len() == 0) by (compute_only);
    }
    assert(spec_names_alone(spec_codes("@"@) + seq![0x90E8u32] + spec_codes(":example.org"@)).len()
        == 0) by {
        reveal_strlit(":example.org");
        assert(spec_codes(":example.org"@) =~= seq![0x3Au32] + spec_example());
        reveal_strlit("@");
        assert(spec_codes("@"@) =~= seq![0x40u32]);
        assert(spec_names_alone(
            seq![0x40u32] + seq![0x90E8u32] + (seq![0x3Au32] + spec_example()),
        ).len() == 0) by (compute_only);
    }
    assert(spec_names_alone(spec_codes("@@a:b.org"@)).len() == 0) by {
        reveal_strlit("@@a:b.org");
        assert(spec_codes("@@a:b.org"@) =~= seq![
            0x40u32,
            0x40u32,
            0x61u32,
            0x3Au32,
            0x62u32,
            0x2Eu32,
            0x6Fu32,
            0x72u32,
        ] + seq![0x67u32]);
        assert(spec_names_alone(
            seq![0x40u32, 0x40u32, 0x61u32, 0x3Au32, 0x62u32, 0x2Eu32, 0x6Fu32, 0x72u32] + seq![
                0x67u32,
            ],
        ).len() == 0) by (compute_only);
    }
    assert(spec_names_alone(spec_codes("@5:30p.m."@)).len() == 0) by {
        reveal_strlit("@5:30p.m.");
        assert(spec_codes("@5:30p.m."@) =~= seq![
            0x40u32,
            0x35u32,
            0x3Au32,
            0x33u32,
            0x30u32,
            0x70u32,
            0x2Eu32,
            0x6Du32,
        ] + seq![0x2Eu32]);
        assert(spec_names_alone(
            seq![0x40u32, 0x35u32, 0x3Au32, 0x33u32, 0x30u32, 0x70u32, 0x2Eu32, 0x6Du32] + seq![
                0x2Eu32,
            ],
        ).len() == 0) by (compute_only);
    }
}

/// MT-12, in values: room aliases.
///
/// - Found: alone; in a Japanese sentence without spaces, "today, we talk in
///   #room:example.org.", with a localpart of two kanji and before an
///   ideographic full stop; a bridge's, with a second `#`; beside a user ID,
///   divided by a comma; after a `#` that starts none; with marks of the
///   sentence in its localpart; and in brackets.
/// - None: in a path with `/#/`; `#todo:fix` and `#3:4.5`; an empty localpart;
///   a space, a bracket or an ideographic comma in it; a letter before it;
///   `#note:e.g.`, whose last label would be one letter; and `#3:4.50`.
pub proof fn lemma_mt12_room_aliases_in_values()
    ensures
        spec_names_alone(spec_codes("#room:example.org"@)) == seq![(0int, 17int, NameKind::Room)],
        spec_names_alone(
            seq![0x4ECAu32, 0x65E5u32, 0x306Fu32] + spec_codes("#"@) + seq![0x90E8u32, 0x5C4Bu32]
                + spec_codes(":example.org"@) + seq![0x3067u32, 0x8A71u32, 0x3059u32, 0x3002u32],
        ) == seq![(3int, 18int, NameKind::Room)],
        spec_names_alone(spec_codes("#irc_#chan:example.org"@)) == seq![
            (0int, 22int, NameKind::Room),
        ],
        spec_names_alone(spec_codes("@mika:example.org,#room:example.org"@)) == seq![
            (0int, 17int, NameKind::User),
            (18int, 35int, NameKind::Room),
        ],
        spec_names_alone(spec_codes("#a,#b:example.org"@)) == seq![(3int, 17int, NameKind::Room)],
        spec_names_alone(spec_codes("#a!'*:b.org"@)) == seq![(0int, 11int, NameKind::Room)],
        spec_names_alone(spec_codes("(#a:b.org)"@)) == seq![(1int, 9int, NameKind::Room)],
        spec_names_alone(spec_codes("example.org/#/room:example.org"@)).len() == 0,
        spec_names_alone(spec_codes("matrix.to/#/#room:example.org"@)).len() == 0,
        spec_names_alone(spec_codes("#todo:fix"@)).len() == 0,
        spec_names_alone(spec_codes("#3:4.5"@)).len() == 0,
        spec_names_alone(spec_codes("#:example.org"@)).len() == 0,
        spec_names_alone(spec_codes("# a:example.org"@)).len() == 0,
        spec_names_alone(spec_codes("#a(b):example.org"@)).len() == 0,
        spec_names_alone(spec_codes("#a[b]:example.org"@)).len() == 0,
        spec_names_alone(spec_codes("#a"@) + seq![0x3001u32] + spec_codes("b:example.org"@)).len()
            == 0,
        spec_names_alone(spec_codes("a#b:example.org"@)).len() == 0,
        spec_names_alone(spec_codes("#note:e.g."@)).len() == 0,
        spec_names_alone(spec_codes("#3:4.50"@)).len() == 0,
{
    // Unfolded beside the values, the rule spends most of the limit.
    hide(spec_names_alone);
    assert(spec_names_alone(spec_codes("#room:example.org"@)) == seq![
        (0int, 17int, NameKind::Room),
    ]) by {
        reveal_strlit("#room:example.org");
        assert(spec_codes("#room:example.org"@) =~= seq![
            0x23u32,
            0x72u32,
            0x6Fu32,
            0x6Fu32,
            0x6Du32,
            0x3Au32,
        ] + spec_example());
        assert(spec_names_alone(
            seq![0x23u32, 0x72u32, 0x6Fu32, 0x6Fu32, 0x6Du32, 0x3Au32] + spec_example(),
        ) == seq![(0int, 17int, NameKind::Room)]) by (compute_only);
    }
    assert(spec_names_alone(
        seq![0x4ECAu32, 0x65E5u32, 0x306Fu32] + spec_codes("#"@) + seq![0x90E8u32, 0x5C4Bu32]
            + spec_codes(":example.org"@) + seq![0x3067u32, 0x8A71u32, 0x3059u32, 0x3002u32],
    ) == seq![(3int, 18int, NameKind::Room)]) by {
        reveal_strlit("#");
        assert(spec_codes("#"@) =~= seq![0x23u32]);
        reveal_strlit(":example.org");
        assert(spec_codes(":example.org"@) =~= seq![0x3Au32] + spec_example());
        assert(spec_names_alone(
            seq![0x4ECAu32, 0x65E5u32, 0x306Fu32] + seq![0x23u32] + seq![0x90E8u32, 0x5C4Bu32] + (
            seq![0x3Au32] + spec_example()) + seq![0x3067u32, 0x8A71u32, 0x3059u32, 0x3002u32],
        ) == seq![(3int, 18int, NameKind::Room)]) by (compute_only);
    }
    assert(spec_names_alone(spec_codes("#irc_#chan:example.org"@)) == seq![
        (0int, 22int, NameKind::Room),
    ]) by {
        reveal_strlit("#irc_#chan:example.org");
        assert(spec_codes("#irc_#chan:example.org"@) =~= seq![
            0x23u32,
            0x69u32,
            0x72u32,
            0x63u32,
            0x5Fu32,
            0x23u32,
            0x63u32,
            0x68u32,
        ] + seq![0x61u32, 0x6Eu32, 0x3Au32] + spec_example());
        assert(spec_names_alone(
            seq![0x23u32, 0x69u32, 0x72u32, 0x63u32, 0x5Fu32, 0x23u32, 0x63u32, 0x68u32] + seq![
                0x61u32,
                0x6Eu32,
                0x3Au32,
            ] + spec_example(),
        ) == seq![(0int, 22int, NameKind::Room)]) by (compute_only);
    }
    assert(spec_names_alone(spec_codes("@mika:example.org,#room:example.org"@)) == seq![
        (0int, 17int, NameKind::User),
        (18int, 35int, NameKind::Room),
    ]) by {
        reveal_strlit("@mika:example.org,#room:example.org");
        assert(spec_codes("@mika:example.org,#room:example.org"@) =~= seq![
            0x40u32,
            0x6Du32,
            0x69u32,
            0x6Bu32,
            0x61u32,
            0x3Au32,
        ] + spec_example() + seq![0x2Cu32, 0x23u32, 0x72u32, 0x6Fu32, 0x6Fu32, 0x6Du32, 0x3Au32]
            + spec_example());
        assert(spec_names_alone(
            seq![0x40u32, 0x6Du32, 0x69u32, 0x6Bu32, 0x61u32, 0x3Au32] + spec_example() + seq![
                0x2Cu32,
                0x23u32,
                0x72u32,
                0x6Fu32,
                0x6Fu32,
                0x6Du32,
                0x3Au32,
            ] + spec_example(),
        ) == seq![(0int, 17int, NameKind::User), (18int, 35int, NameKind::Room)]) by (compute_only);
    }
    assert(spec_names_alone(spec_codes("#a,#b:example.org"@)) == seq![
        (3int, 17int, NameKind::Room),
    ]) by {
        reveal_strlit("#a,#b:example.org");
        assert(spec_codes("#a,#b:example.org"@) =~= seq![
            0x23u32,
            0x61u32,
            0x2Cu32,
            0x23u32,
            0x62u32,
            0x3Au32,
        ] + spec_example());
        assert(spec_names_alone(
            seq![0x23u32, 0x61u32, 0x2Cu32, 0x23u32, 0x62u32, 0x3Au32] + spec_example(),
        ) == seq![(3int, 17int, NameKind::Room)]) by (compute_only);
    }
    assert(spec_names_alone(spec_codes("#a!'*:b.org"@)) == seq![(0int, 11int, NameKind::Room)]) by {
        reveal_strlit("#a!'*:b.org");
        assert(spec_codes("#a!'*:b.org"@) =~= seq![
            0x23u32,
            0x61u32,
            0x21u32,
            0x27u32,
            0x2Au32,
            0x3Au32,
            0x62u32,
            0x2Eu32,
        ] + seq![0x6Fu32, 0x72u32, 0x67u32]);
        assert(spec_names_alone(
            seq![0x23u32, 0x61u32, 0x21u32, 0x27u32, 0x2Au32, 0x3Au32, 0x62u32, 0x2Eu32] + seq![
                0x6Fu32,
                0x72u32,
                0x67u32,
            ],
        ) == seq![(0int, 11int, NameKind::Room)]) by (compute_only);
    }
    assert(spec_names_alone(spec_codes("(#a:b.org)"@)) == seq![(1int, 9int, NameKind::Room)]) by {
        reveal_strlit("(#a:b.org)");
        assert(spec_codes("(#a:b.org)"@) =~= seq![
            0x28u32,
            0x23u32,
            0x61u32,
            0x3Au32,
            0x62u32,
            0x2Eu32,
            0x6Fu32,
            0x72u32,
        ] + seq![0x67u32, 0x29u32]);
        assert(spec_names_alone(
            seq![0x28u32, 0x23u32, 0x61u32, 0x3Au32, 0x62u32, 0x2Eu32, 0x6Fu32, 0x72u32] + seq![
                0x67u32,
                0x29u32,
            ],
        ) == seq![(1int, 9int, NameKind::Room)]) by (compute_only);
    }
    assert(spec_names_alone(spec_codes("example.org/#/room:example.org"@)).len() == 0) by {
        reveal_strlit("example.org/#/room:example.org");
        assert(spec_codes("example.org/#/room:example.org"@) =~= spec_example() + seq![
            0x2Fu32,
            0x23u32,
            0x2Fu32,
            0x72u32,
            0x6Fu32,
            0x6Fu32,
            0x6Du32,
            0x3Au32,
        ] + spec_example());
        assert(spec_names_alone(
            spec_example() + seq![
                0x2Fu32,
                0x23u32,
                0x2Fu32,
                0x72u32,
                0x6Fu32,
                0x6Fu32,
                0x6Du32,
                0x3Au32,
            ] + spec_example(),
        ).len() == 0) by (compute_only);
    }
    assert(spec_names_alone(spec_codes("matrix.to/#/#room:example.org"@)).len() == 0) by {
        reveal_strlit("matrix.to/#/#room:example.org");
        assert(spec_codes("matrix.to/#/#room:example.org"@) =~= seq![
            0x6Du32,
            0x61u32,
            0x74u32,
            0x72u32,
            0x69u32,
            0x78u32,
            0x2Eu32,
            0x74u32,
        ] + seq![0x6Fu32, 0x2Fu32, 0x23u32, 0x2Fu32, 0x23u32, 0x72u32, 0x6Fu32, 0x6Fu32] + seq![
            0x6Du32,
            0x3Au32,
        ] + spec_example());
        assert(spec_names_alone(
            seq![0x6Du32, 0x61u32, 0x74u32, 0x72u32, 0x69u32, 0x78u32, 0x2Eu32, 0x74u32] + seq![
                0x6Fu32,
                0x2Fu32,
                0x23u32,
                0x2Fu32,
                0x23u32,
                0x72u32,
                0x6Fu32,
                0x6Fu32,
            ] + seq![0x6Du32, 0x3Au32] + spec_example(),
        ).len() == 0) by (compute_only);
    }
    assert(spec_names_alone(spec_codes("#todo:fix"@)).len() == 0) by {
        reveal_strlit("#todo:fix");
        assert(spec_codes("#todo:fix"@) =~= seq![
            0x23u32,
            0x74u32,
            0x6Fu32,
            0x64u32,
            0x6Fu32,
            0x3Au32,
            0x66u32,
            0x69u32,
        ] + seq![0x78u32]);
        assert(spec_names_alone(
            seq![0x23u32, 0x74u32, 0x6Fu32, 0x64u32, 0x6Fu32, 0x3Au32, 0x66u32, 0x69u32] + seq![
                0x78u32,
            ],
        ).len() == 0) by (compute_only);
    }
    assert(spec_names_alone(spec_codes("#3:4.5"@)).len() == 0) by {
        reveal_strlit("#3:4.5");
        assert(spec_codes("#3:4.5"@) =~= seq![
            0x23u32,
            0x33u32,
            0x3Au32,
            0x34u32,
            0x2Eu32,
            0x35u32,
        ]);
        assert(spec_names_alone(seq![0x23u32, 0x33u32, 0x3Au32, 0x34u32, 0x2Eu32, 0x35u32]).len()
            == 0) by (compute_only);
    }
    assert(spec_names_alone(spec_codes("#:example.org"@)).len() == 0) by {
        reveal_strlit("#:example.org");
        assert(spec_codes("#:example.org"@) =~= seq![0x23u32, 0x3Au32] + spec_example());
        assert(spec_names_alone(seq![0x23u32, 0x3Au32] + spec_example()).len() == 0)
            by (compute_only);
    }
    assert(spec_names_alone(spec_codes("# a:example.org"@)).len() == 0) by {
        reveal_strlit("# a:example.org");
        assert(spec_codes("# a:example.org"@) =~= seq![0x23u32, 0x20u32, 0x61u32, 0x3Au32]
            + spec_example());
        assert(spec_names_alone(seq![0x23u32, 0x20u32, 0x61u32, 0x3Au32] + spec_example()).len()
            == 0) by (compute_only);
    }
    assert(spec_names_alone(spec_codes("#a(b):example.org"@)).len() == 0) by {
        reveal_strlit("#a(b):example.org");
        assert(spec_codes("#a(b):example.org"@) =~= seq![
            0x23u32,
            0x61u32,
            0x28u32,
            0x62u32,
            0x29u32,
            0x3Au32,
        ] + spec_example());
        assert(spec_names_alone(
            seq![0x23u32, 0x61u32, 0x28u32, 0x62u32, 0x29u32, 0x3Au32] + spec_example(),
        ).len() == 0) by (compute_only);
    }
    assert(spec_names_alone(spec_codes("#a[b]:example.org"@)).len() == 0) by {
        reveal_strlit("#a[b]:example.org");
        assert(spec_codes("#a[b]:example.org"@) =~= seq![
            0x23u32,
            0x61u32,
            0x5Bu32,
            0x62u32,
            0x5Du32,
            0x3Au32,
        ] + spec_example());
        assert(spec_names_alone(
            seq![0x23u32, 0x61u32, 0x5Bu32, 0x62u32, 0x5Du32, 0x3Au32] + spec_example(),
        ).len() == 0) by (compute_only);
    }
    assert(spec_names_alone(
        spec_codes("#a"@) + seq![0x3001u32] + spec_codes("b:example.org"@),
    ).len() == 0) by {
        reveal_strlit("#a");
        assert(spec_codes("#a"@) =~= seq![0x23u32, 0x61u32]);
        reveal_strlit("b:example.org");
        assert(spec_codes("b:example.org"@) =~= seq![0x62u32, 0x3Au32] + spec_example());
        assert(spec_names_alone(
            seq![0x23u32, 0x61u32] + seq![0x3001u32] + (seq![0x62u32, 0x3Au32] + spec_example()),
        ).len() == 0) by (compute_only);
    }
    assert(spec_names_alone(spec_codes("a#b:example.org"@)).len() == 0) by {
        reveal_strlit("a#b:example.org");
        assert(spec_codes("a#b:example.org"@) =~= seq![0x61u32, 0x23u32, 0x62u32, 0x3Au32]
            + spec_example());
        assert(spec_names_alone(seq![0x61u32, 0x23u32, 0x62u32, 0x3Au32] + spec_example()).len()
            == 0) by (compute_only);
    }
    assert(spec_names_alone(spec_codes("#note:e.g."@)).len() == 0) by {
        reveal_strlit("#note:e.g.");
        assert(spec_codes("#note:e.g."@) =~= seq![
            0x23u32,
            0x6Eu32,
            0x6Fu32,
            0x74u32,
            0x65u32,
            0x3Au32,
            0x65u32,
            0x2Eu32,
        ] + seq![0x67u32, 0x2Eu32]);
        assert(spec_names_alone(
            seq![0x23u32, 0x6Eu32, 0x6Fu32, 0x74u32, 0x65u32, 0x3Au32, 0x65u32, 0x2Eu32] + seq![
                0x67u32,
                0x2Eu32,
            ],
        ).len() == 0) by (compute_only);
    }
    assert(spec_names_alone(spec_codes("#3:4.50"@)).len() == 0) by {
        reveal_strlit("#3:4.50");
        assert(spec_codes("#3:4.50"@) =~= seq![
            0x23u32,
            0x33u32,
            0x3Au32,
            0x34u32,
            0x2Eu32,
            0x35u32,
            0x30u32,
        ]);
        assert(spec_names_alone(
            seq![0x23u32, 0x33u32, 0x3Au32, 0x34u32, 0x2Eu32, 0x35u32, 0x30u32],
        ).len() == 0) by (compute_only);
    }
}

/// MT-13, in values: where a server name that starts a text ends, 0 for none.
///
/// - In any case, with a digit first or a `-` inside a label; before full
///   stops; with a port, but none of more than five digits and none without
///   one; before a `-`, a `_`, an empty label, a label that starts with `-` and
///   one that starts with a digit, unless one with a letter follows that; and
///   before a hiragana.
/// - None: one label, also with a port; an IP address of either kind and
///   `4.50`; a last label that starts with a digit; an empty first or second
///   label; a label that starts or ends with `-` before the name can end; a `_`
///   or a letter beyond ASCII there; and an empty text.
pub proof fn lemma_mt13_server_names_in_values()
    ensures
        spec_server_end(spec_codes("example.org"@), 0) == 11,
        spec_server_end(spec_codes("EXAMPLE.ORG"@), 0) == 11,
        spec_server_end(spec_codes("a.bc"@), 0) == 4,
        spec_server_end(spec_codes("xn--e1af.example"@), 0) == 16,
        spec_server_end(spec_codes("a-b.c-d.org"@), 0) == 11,
        spec_server_end(spec_codes("example.org."@), 0) == 11,
        spec_server_end(spec_codes("example.org..."@), 0) == 11,
        spec_server_end(spec_codes("example.org:8448"@), 0) == 16,
        spec_server_end(spec_codes("example.org:8448."@), 0) == 16,
        spec_server_end(spec_codes("example.org:12345"@), 0) == 17,
        spec_server_end(spec_codes("example.org:123456"@), 0) == 11,
        spec_server_end(spec_codes("example.org:"@), 0) == 11,
        spec_server_end(spec_codes("example.org:x"@), 0) == 11,
        spec_server_end(spec_codes("example.org:80a"@), 0) == 14,
        spec_server_end(spec_codes("example.org:80:90"@), 0) == 14,
        spec_server_end(spec_codes("a.bc-"@), 0) == 4,
        spec_server_end(spec_codes("a.b-c-"@), 0) == 5,
        spec_server_end(spec_codes("a.bc_d"@), 0) == 4,
        spec_server_end(spec_codes("a.bc..de"@), 0) == 4,
        spec_server_end(spec_codes("a.bc.-de"@), 0) == 4,
        spec_server_end(spec_codes("a.bc.12"@), 0) == 4,
        spec_server_end(spec_codes("a.bc.12.de"@), 0) == 10,
        spec_server_end(spec_codes("a.b9"@), 0) == 4,
        spec_server_end(spec_codes("3.ab"@), 0) == 4,
        spec_server_end(spec_codes("example"@), 0) == 0,
        spec_server_end(spec_codes("localhost:80"@), 0) == 0,
        spec_server_end(spec_codes("192.0.2.10"@), 0) == 0,
        spec_server_end(spec_codes("4.50"@), 0) == 0,
        spec_server_end(spec_codes("a.9b"@), 0) == 0,
        spec_server_end(spec_codes("a..bc"@), 0) == 0,
        spec_server_end(spec_codes(".a.bc"@), 0) == 0,
        spec_server_end(spec_codes("-a.bc"@), 0) == 0,
        spec_server_end(spec_codes("a-.bc"@), 0) == 0,
        spec_server_end(spec_codes("a.-bc"@), 0) == 0,
        spec_server_end(spec_codes("a_b.cd"@), 0) == 0,
        spec_server_end(spec_codes("[::1]"@), 0) == 0,
        spec_server_end(Seq::<u32>::empty(), 0) == 0,
        spec_server_end(spec_codes("example.org"@) + seq![0x3068u32], 0) == 11,
        spec_server_end(spec_codes("ex"@) + seq![0xE4u32] + spec_codes("mple.org"@), 0) == 0,
{
    // Unfolded beside the values, the rule spends most of the limit.
    hide(spec_server_end);
    assert(spec_server_end(spec_codes("example.org"@), 0) == 11) by {
        reveal_strlit("example.org");
        assert(spec_codes("example.org"@) =~= spec_example());
        assert(spec_server_end(spec_example(), 0) == 11) by (compute_only);
    }
    assert(spec_server_end(spec_codes("EXAMPLE.ORG"@), 0) == 11) by {
        reveal_strlit("EXAMPLE.ORG");
        assert(spec_codes("EXAMPLE.ORG"@) =~= seq![
            0x45u32,
            0x58u32,
            0x41u32,
            0x4Du32,
            0x50u32,
            0x4Cu32,
            0x45u32,
            0x2Eu32,
        ] + seq![0x4Fu32, 0x52u32, 0x47u32]);
        assert(spec_server_end(
            seq![0x45u32, 0x58u32, 0x41u32, 0x4Du32, 0x50u32, 0x4Cu32, 0x45u32, 0x2Eu32] + seq![
                0x4Fu32,
                0x52u32,
                0x47u32,
            ],
            0,
        ) == 11) by (compute_only);
    }
    assert(spec_server_end(spec_codes("a.bc"@), 0) == 4) by {
        reveal_strlit("a.bc");
        assert(spec_codes("a.bc"@) =~= seq![0x61u32, 0x2Eu32, 0x62u32, 0x63u32]);
        assert(spec_server_end(seq![0x61u32, 0x2Eu32, 0x62u32, 0x63u32], 0) == 4) by (compute_only);
    }
    assert(spec_server_end(spec_codes("xn--e1af.example"@), 0) == 16) by {
        reveal_strlit("xn--e1af.example");
        assert(spec_codes("xn--e1af.example"@) =~= seq![
            0x78u32,
            0x6Eu32,
            0x2Du32,
            0x2Du32,
            0x65u32,
            0x31u32,
            0x61u32,
            0x66u32,
        ] + seq![0x2Eu32, 0x65u32, 0x78u32, 0x61u32, 0x6Du32, 0x70u32, 0x6Cu32, 0x65u32]);
        assert(spec_server_end(
            seq![0x78u32, 0x6Eu32, 0x2Du32, 0x2Du32, 0x65u32, 0x31u32, 0x61u32, 0x66u32] + seq![
                0x2Eu32,
                0x65u32,
                0x78u32,
                0x61u32,
                0x6Du32,
                0x70u32,
                0x6Cu32,
                0x65u32,
            ],
            0,
        ) == 16) by (compute_only);
    }
    assert(spec_server_end(spec_codes("a-b.c-d.org"@), 0) == 11) by {
        reveal_strlit("a-b.c-d.org");
        assert(spec_codes("a-b.c-d.org"@) =~= seq![
            0x61u32,
            0x2Du32,
            0x62u32,
            0x2Eu32,
            0x63u32,
            0x2Du32,
            0x64u32,
            0x2Eu32,
        ] + seq![0x6Fu32, 0x72u32, 0x67u32]);
        assert(spec_server_end(
            seq![0x61u32, 0x2Du32, 0x62u32, 0x2Eu32, 0x63u32, 0x2Du32, 0x64u32, 0x2Eu32] + seq![
                0x6Fu32,
                0x72u32,
                0x67u32,
            ],
            0,
        ) == 11) by (compute_only);
    }
    assert(spec_server_end(spec_codes("example.org."@), 0) == 11) by {
        reveal_strlit("example.org.");
        assert(spec_codes("example.org."@) =~= spec_example() + seq![0x2Eu32]);
        assert(spec_server_end(spec_example() + seq![0x2Eu32], 0) == 11) by (compute_only);
    }
    assert(spec_server_end(spec_codes("example.org..."@), 0) == 11) by {
        reveal_strlit("example.org...");
        assert(spec_codes("example.org..."@) =~= spec_example() + seq![0x2Eu32, 0x2Eu32, 0x2Eu32]);
        assert(spec_server_end(spec_example() + seq![0x2Eu32, 0x2Eu32, 0x2Eu32], 0) == 11)
            by (compute_only);
    }
    assert(spec_server_end(spec_codes("example.org:8448"@), 0) == 16) by {
        reveal_strlit("example.org:8448");
        assert(spec_codes("example.org:8448"@) =~= spec_example() + seq![
            0x3Au32,
            0x38u32,
            0x34u32,
            0x34u32,
            0x38u32,
        ]);
        assert(spec_server_end(
            spec_example() + seq![0x3Au32, 0x38u32, 0x34u32, 0x34u32, 0x38u32],
            0,
        ) == 16) by (compute_only);
    }
    assert(spec_server_end(spec_codes("example.org:8448."@), 0) == 16) by {
        reveal_strlit("example.org:8448.");
        assert(spec_codes("example.org:8448."@) =~= spec_example() + seq![
            0x3Au32,
            0x38u32,
            0x34u32,
            0x34u32,
            0x38u32,
            0x2Eu32,
        ]);
        assert(spec_server_end(
            spec_example() + seq![0x3Au32, 0x38u32, 0x34u32, 0x34u32, 0x38u32, 0x2Eu32],
            0,
        ) == 16) by (compute_only);
    }
    assert(spec_server_end(spec_codes("example.org:12345"@), 0) == 17) by {
        reveal_strlit("example.org:12345");
        assert(spec_codes("example.org:12345"@) =~= spec_example() + seq![
            0x3Au32,
            0x31u32,
            0x32u32,
            0x33u32,
            0x34u32,
            0x35u32,
        ]);
        assert(spec_server_end(
            spec_example() + seq![0x3Au32, 0x31u32, 0x32u32, 0x33u32, 0x34u32, 0x35u32],
            0,
        ) == 17) by (compute_only);
    }
    assert(spec_server_end(spec_codes("example.org:123456"@), 0) == 11) by {
        reveal_strlit("example.org:123456");
        assert(spec_codes("example.org:123456"@) =~= spec_example() + seq![
            0x3Au32,
            0x31u32,
            0x32u32,
            0x33u32,
            0x34u32,
            0x35u32,
            0x36u32,
        ]);
        assert(spec_server_end(
            spec_example() + seq![0x3Au32, 0x31u32, 0x32u32, 0x33u32, 0x34u32, 0x35u32, 0x36u32],
            0,
        ) == 11) by (compute_only);
    }
    assert(spec_server_end(spec_codes("example.org:"@), 0) == 11) by {
        reveal_strlit("example.org:");
        assert(spec_codes("example.org:"@) =~= spec_example() + seq![0x3Au32]);
        assert(spec_server_end(spec_example() + seq![0x3Au32], 0) == 11) by (compute_only);
    }
    assert(spec_server_end(spec_codes("example.org:x"@), 0) == 11) by {
        reveal_strlit("example.org:x");
        assert(spec_codes("example.org:x"@) =~= spec_example() + seq![0x3Au32, 0x78u32]);
        assert(spec_server_end(spec_example() + seq![0x3Au32, 0x78u32], 0) == 11) by (compute_only);
    }
    assert(spec_server_end(spec_codes("example.org:80a"@), 0) == 14) by {
        reveal_strlit("example.org:80a");
        assert(spec_codes("example.org:80a"@) =~= spec_example() + seq![
            0x3Au32,
            0x38u32,
            0x30u32,
            0x61u32,
        ]);
        assert(spec_server_end(spec_example() + seq![0x3Au32, 0x38u32, 0x30u32, 0x61u32], 0) == 14)
            by (compute_only);
    }
    assert(spec_server_end(spec_codes("example.org:80:90"@), 0) == 14) by {
        reveal_strlit("example.org:80:90");
        assert(spec_codes("example.org:80:90"@) =~= spec_example() + seq![
            0x3Au32,
            0x38u32,
            0x30u32,
            0x3Au32,
            0x39u32,
            0x30u32,
        ]);
        assert(spec_server_end(
            spec_example() + seq![0x3Au32, 0x38u32, 0x30u32, 0x3Au32, 0x39u32, 0x30u32],
            0,
        ) == 14) by (compute_only);
    }
    assert(spec_server_end(spec_codes("a.bc-"@), 0) == 4) by {
        reveal_strlit("a.bc-");
        assert(spec_codes("a.bc-"@) =~= seq![0x61u32, 0x2Eu32, 0x62u32, 0x63u32, 0x2Du32]);
        assert(spec_server_end(seq![0x61u32, 0x2Eu32, 0x62u32, 0x63u32, 0x2Du32], 0) == 4)
            by (compute_only);
    }
    assert(spec_server_end(spec_codes("a.b-c-"@), 0) == 5) by {
        reveal_strlit("a.b-c-");
        assert(spec_codes("a.b-c-"@) =~= seq![
            0x61u32,
            0x2Eu32,
            0x62u32,
            0x2Du32,
            0x63u32,
            0x2Du32,
        ]);
        assert(spec_server_end(seq![0x61u32, 0x2Eu32, 0x62u32, 0x2Du32, 0x63u32, 0x2Du32], 0) == 5)
            by (compute_only);
    }
    assert(spec_server_end(spec_codes("a.bc_d"@), 0) == 4) by {
        reveal_strlit("a.bc_d");
        assert(spec_codes("a.bc_d"@) =~= seq![
            0x61u32,
            0x2Eu32,
            0x62u32,
            0x63u32,
            0x5Fu32,
            0x64u32,
        ]);
        assert(spec_server_end(seq![0x61u32, 0x2Eu32, 0x62u32, 0x63u32, 0x5Fu32, 0x64u32], 0) == 4)
            by (compute_only);
    }
    assert(spec_server_end(spec_codes("a.bc..de"@), 0) == 4) by {
        reveal_strlit("a.bc..de");
        assert(spec_codes("a.bc..de"@) =~= seq![
            0x61u32,
            0x2Eu32,
            0x62u32,
            0x63u32,
            0x2Eu32,
            0x2Eu32,
            0x64u32,
            0x65u32,
        ]);
        assert(spec_server_end(
            seq![0x61u32, 0x2Eu32, 0x62u32, 0x63u32, 0x2Eu32, 0x2Eu32, 0x64u32, 0x65u32],
            0,
        ) == 4) by (compute_only);
    }
    assert(spec_server_end(spec_codes("a.bc.-de"@), 0) == 4) by {
        reveal_strlit("a.bc.-de");
        assert(spec_codes("a.bc.-de"@) =~= seq![
            0x61u32,
            0x2Eu32,
            0x62u32,
            0x63u32,
            0x2Eu32,
            0x2Du32,
            0x64u32,
            0x65u32,
        ]);
        assert(spec_server_end(
            seq![0x61u32, 0x2Eu32, 0x62u32, 0x63u32, 0x2Eu32, 0x2Du32, 0x64u32, 0x65u32],
            0,
        ) == 4) by (compute_only);
    }
    assert(spec_server_end(spec_codes("a.bc.12"@), 0) == 4) by {
        reveal_strlit("a.bc.12");
        assert(spec_codes("a.bc.12"@) =~= seq![
            0x61u32,
            0x2Eu32,
            0x62u32,
            0x63u32,
            0x2Eu32,
            0x31u32,
            0x32u32,
        ]);
        assert(spec_server_end(
            seq![0x61u32, 0x2Eu32, 0x62u32, 0x63u32, 0x2Eu32, 0x31u32, 0x32u32],
            0,
        ) == 4) by (compute_only);
    }
    assert(spec_server_end(spec_codes("a.bc.12.de"@), 0) == 10) by {
        reveal_strlit("a.bc.12.de");
        assert(spec_codes("a.bc.12.de"@) =~= seq![
            0x61u32,
            0x2Eu32,
            0x62u32,
            0x63u32,
            0x2Eu32,
            0x31u32,
            0x32u32,
            0x2Eu32,
        ] + seq![0x64u32, 0x65u32]);
        assert(spec_server_end(
            seq![0x61u32, 0x2Eu32, 0x62u32, 0x63u32, 0x2Eu32, 0x31u32, 0x32u32, 0x2Eu32] + seq![
                0x64u32,
                0x65u32,
            ],
            0,
        ) == 10) by (compute_only);
    }
    assert(spec_server_end(spec_codes("a.b9"@), 0) == 4) by {
        reveal_strlit("a.b9");
        assert(spec_codes("a.b9"@) =~= seq![0x61u32, 0x2Eu32, 0x62u32, 0x39u32]);
        assert(spec_server_end(seq![0x61u32, 0x2Eu32, 0x62u32, 0x39u32], 0) == 4) by (compute_only);
    }
    assert(spec_server_end(spec_codes("3.ab"@), 0) == 4) by {
        reveal_strlit("3.ab");
        assert(spec_codes("3.ab"@) =~= seq![0x33u32, 0x2Eu32, 0x61u32, 0x62u32]);
        assert(spec_server_end(seq![0x33u32, 0x2Eu32, 0x61u32, 0x62u32], 0) == 4) by (compute_only);
    }
    assert(spec_server_end(spec_codes("example"@), 0) == 0) by {
        reveal_strlit("example");
        assert(spec_codes("example"@) =~= seq![
            0x65u32,
            0x78u32,
            0x61u32,
            0x6Du32,
            0x70u32,
            0x6Cu32,
            0x65u32,
        ]);
        assert(spec_server_end(
            seq![0x65u32, 0x78u32, 0x61u32, 0x6Du32, 0x70u32, 0x6Cu32, 0x65u32],
            0,
        ) == 0) by (compute_only);
    }
    assert(spec_server_end(spec_codes("localhost:80"@), 0) == 0) by {
        reveal_strlit("localhost:80");
        assert(spec_codes("localhost:80"@) =~= seq![
            0x6Cu32,
            0x6Fu32,
            0x63u32,
            0x61u32,
            0x6Cu32,
            0x68u32,
            0x6Fu32,
            0x73u32,
        ] + seq![0x74u32, 0x3Au32, 0x38u32, 0x30u32]);
        assert(spec_server_end(
            seq![0x6Cu32, 0x6Fu32, 0x63u32, 0x61u32, 0x6Cu32, 0x68u32, 0x6Fu32, 0x73u32] + seq![
                0x74u32,
                0x3Au32,
                0x38u32,
                0x30u32,
            ],
            0,
        ) == 0) by (compute_only);
    }
    assert(spec_server_end(spec_codes("192.0.2.10"@), 0) == 0) by {
        reveal_strlit("192.0.2.10");
        assert(spec_codes("192.0.2.10"@) =~= seq![
            0x31u32,
            0x39u32,
            0x32u32,
            0x2Eu32,
            0x30u32,
            0x2Eu32,
            0x32u32,
            0x2Eu32,
        ] + seq![0x31u32, 0x30u32]);
        assert(spec_server_end(
            seq![0x31u32, 0x39u32, 0x32u32, 0x2Eu32, 0x30u32, 0x2Eu32, 0x32u32, 0x2Eu32] + seq![
                0x31u32,
                0x30u32,
            ],
            0,
        ) == 0) by (compute_only);
    }
    assert(spec_server_end(spec_codes("4.50"@), 0) == 0) by {
        reveal_strlit("4.50");
        assert(spec_codes("4.50"@) =~= seq![0x34u32, 0x2Eu32, 0x35u32, 0x30u32]);
        assert(spec_server_end(seq![0x34u32, 0x2Eu32, 0x35u32, 0x30u32], 0) == 0) by (compute_only);
    }
    assert(spec_server_end(spec_codes("a.9b"@), 0) == 0) by {
        reveal_strlit("a.9b");
        assert(spec_codes("a.9b"@) =~= seq![0x61u32, 0x2Eu32, 0x39u32, 0x62u32]);
        assert(spec_server_end(seq![0x61u32, 0x2Eu32, 0x39u32, 0x62u32], 0) == 0) by (compute_only);
    }
    assert(spec_server_end(spec_codes("a..bc"@), 0) == 0) by {
        reveal_strlit("a..bc");
        assert(spec_codes("a..bc"@) =~= seq![0x61u32, 0x2Eu32, 0x2Eu32, 0x62u32, 0x63u32]);
        assert(spec_server_end(seq![0x61u32, 0x2Eu32, 0x2Eu32, 0x62u32, 0x63u32], 0) == 0)
            by (compute_only);
    }
    assert(spec_server_end(spec_codes(".a.bc"@), 0) == 0) by {
        reveal_strlit(".a.bc");
        assert(spec_codes(".a.bc"@) =~= seq![0x2Eu32, 0x61u32, 0x2Eu32, 0x62u32, 0x63u32]);
        assert(spec_server_end(seq![0x2Eu32, 0x61u32, 0x2Eu32, 0x62u32, 0x63u32], 0) == 0)
            by (compute_only);
    }
    assert(spec_server_end(spec_codes("-a.bc"@), 0) == 0) by {
        reveal_strlit("-a.bc");
        assert(spec_codes("-a.bc"@) =~= seq![0x2Du32, 0x61u32, 0x2Eu32, 0x62u32, 0x63u32]);
        assert(spec_server_end(seq![0x2Du32, 0x61u32, 0x2Eu32, 0x62u32, 0x63u32], 0) == 0)
            by (compute_only);
    }
    assert(spec_server_end(spec_codes("a-.bc"@), 0) == 0) by {
        reveal_strlit("a-.bc");
        assert(spec_codes("a-.bc"@) =~= seq![0x61u32, 0x2Du32, 0x2Eu32, 0x62u32, 0x63u32]);
        assert(spec_server_end(seq![0x61u32, 0x2Du32, 0x2Eu32, 0x62u32, 0x63u32], 0) == 0)
            by (compute_only);
    }
    assert(spec_server_end(spec_codes("a.-bc"@), 0) == 0) by {
        reveal_strlit("a.-bc");
        assert(spec_codes("a.-bc"@) =~= seq![0x61u32, 0x2Eu32, 0x2Du32, 0x62u32, 0x63u32]);
        assert(spec_server_end(seq![0x61u32, 0x2Eu32, 0x2Du32, 0x62u32, 0x63u32], 0) == 0)
            by (compute_only);
    }
    assert(spec_server_end(spec_codes("a_b.cd"@), 0) == 0) by {
        reveal_strlit("a_b.cd");
        assert(spec_codes("a_b.cd"@) =~= seq![
            0x61u32,
            0x5Fu32,
            0x62u32,
            0x2Eu32,
            0x63u32,
            0x64u32,
        ]);
        assert(spec_server_end(seq![0x61u32, 0x5Fu32, 0x62u32, 0x2Eu32, 0x63u32, 0x64u32], 0) == 0)
            by (compute_only);
    }
    assert(spec_server_end(spec_codes("[::1]"@), 0) == 0) by {
        reveal_strlit("[::1]");
        assert(spec_codes("[::1]"@) =~= seq![0x5Bu32, 0x3Au32, 0x3Au32, 0x31u32, 0x5Du32]);
        assert(spec_server_end(seq![0x5Bu32, 0x3Au32, 0x3Au32, 0x31u32, 0x5Du32], 0) == 0)
            by (compute_only);
    }
    assert(spec_server_end(Seq::<u32>::empty(), 0) == 0) by {
        assert(spec_server_end(Seq::<u32>::empty(), 0) == 0) by (compute_only);
    }
    assert(spec_server_end(spec_codes("example.org"@) + seq![0x3068u32], 0) == 11) by {
        reveal_strlit("example.org");
        assert(spec_codes("example.org"@) =~= spec_example());
        assert(spec_server_end(spec_example() + seq![0x3068u32], 0) == 11) by (compute_only);
    }
    assert(spec_server_end(spec_codes("ex"@) + seq![0xE4u32] + spec_codes("mple.org"@), 0) == 0)
        by {
        reveal_strlit("ex");
        assert(spec_codes("ex"@) =~= seq![0x65u32, 0x78u32]);
        reveal_strlit("mple.org");
        assert(spec_codes("mple.org"@) =~= seq![
            0x6Du32,
            0x70u32,
            0x6Cu32,
            0x65u32,
            0x2Eu32,
            0x6Fu32,
            0x72u32,
            0x67u32,
        ]);
        assert(spec_server_end(
            seq![0x65u32, 0x78u32] + seq![0xE4u32] + seq![
                0x6Du32,
                0x70u32,
                0x6Cu32,
                0x65u32,
                0x2Eu32,
                0x6Fu32,
                0x72u32,
                0x67u32,
            ],
            0,
        ) == 0) by (compute_only);
    }
}

/// MT-13, in values: the last label of a server name has two or more
/// characters. A name ends before a label of one letter, also where a port
/// follows that; such a label may stand before the last; and none starts where
/// every label after the first has one letter, whatever follows it, as in
/// `30p.m.` and `e.g.`.
pub proof fn lemma_mt13_last_labels_in_values()
    ensures
        spec_server_end(spec_codes("example.org.a"@), 0) == 11,
        spec_server_end(spec_codes("example.org.a:80"@), 0) == 11,
        spec_server_end(spec_codes("a.b.cd"@), 0) == 6,
        spec_server_end(spec_codes("a.b"@), 0) == 0,
        spec_server_end(spec_codes("a.b."@), 0) == 0,
        spec_server_end(spec_codes("a.b-"@), 0) == 0,
        spec_server_end(spec_codes("a.b:80"@), 0) == 0,
        spec_server_end(spec_codes("a.b.c"@), 0) == 0,
        spec_server_end(spec_codes("30p.m."@), 0) == 0,
        spec_server_end(spec_codes("e.g."@), 0) == 0,
{
    // Unfolded beside the values, the rule spends most of the limit.
    hide(spec_server_end);
    assert(spec_server_end(spec_codes("example.org.a"@), 0) == 11) by {
        reveal_strlit("example.org.a");
        assert(spec_codes("example.org.a"@) =~= spec_example() + seq![0x2Eu32, 0x61u32]);
        assert(spec_server_end(spec_example() + seq![0x2Eu32, 0x61u32], 0) == 11) by (compute_only);
    }
    assert(spec_server_end(spec_codes("example.org.a:80"@), 0) == 11) by {
        reveal_strlit("example.org.a:80");
        assert(spec_codes("example.org.a:80"@) =~= spec_example() + seq![
            0x2Eu32,
            0x61u32,
            0x3Au32,
            0x38u32,
            0x30u32,
        ]);
        assert(spec_server_end(
            spec_example() + seq![0x2Eu32, 0x61u32, 0x3Au32, 0x38u32, 0x30u32],
            0,
        ) == 11) by (compute_only);
    }
    assert(spec_server_end(spec_codes("a.b.cd"@), 0) == 6) by {
        reveal_strlit("a.b.cd");
        assert(spec_codes("a.b.cd"@) =~= seq![
            0x61u32,
            0x2Eu32,
            0x62u32,
            0x2Eu32,
            0x63u32,
            0x64u32,
        ]);
        assert(spec_server_end(seq![0x61u32, 0x2Eu32, 0x62u32, 0x2Eu32, 0x63u32, 0x64u32], 0) == 6)
            by (compute_only);
    }
    assert(spec_server_end(spec_codes("a.b"@), 0) == 0) by {
        reveal_strlit("a.b");
        assert(spec_codes("a.b"@) =~= seq![0x61u32, 0x2Eu32, 0x62u32]);
        assert(spec_server_end(seq![0x61u32, 0x2Eu32, 0x62u32], 0) == 0) by (compute_only);
    }
    assert(spec_server_end(spec_codes("a.b."@), 0) == 0) by {
        reveal_strlit("a.b.");
        assert(spec_codes("a.b."@) =~= seq![0x61u32, 0x2Eu32, 0x62u32, 0x2Eu32]);
        assert(spec_server_end(seq![0x61u32, 0x2Eu32, 0x62u32, 0x2Eu32], 0) == 0) by (compute_only);
    }
    assert(spec_server_end(spec_codes("a.b-"@), 0) == 0) by {
        reveal_strlit("a.b-");
        assert(spec_codes("a.b-"@) =~= seq![0x61u32, 0x2Eu32, 0x62u32, 0x2Du32]);
        assert(spec_server_end(seq![0x61u32, 0x2Eu32, 0x62u32, 0x2Du32], 0) == 0) by (compute_only);
    }
    assert(spec_server_end(spec_codes("a.b:80"@), 0) == 0) by {
        reveal_strlit("a.b:80");
        assert(spec_codes("a.b:80"@) =~= seq![
            0x61u32,
            0x2Eu32,
            0x62u32,
            0x3Au32,
            0x38u32,
            0x30u32,
        ]);
        assert(spec_server_end(seq![0x61u32, 0x2Eu32, 0x62u32, 0x3Au32, 0x38u32, 0x30u32], 0) == 0)
            by (compute_only);
    }
    assert(spec_server_end(spec_codes("a.b.c"@), 0) == 0) by {
        reveal_strlit("a.b.c");
        assert(spec_codes("a.b.c"@) =~= seq![0x61u32, 0x2Eu32, 0x62u32, 0x2Eu32, 0x63u32]);
        assert(spec_server_end(seq![0x61u32, 0x2Eu32, 0x62u32, 0x2Eu32, 0x63u32], 0) == 0)
            by (compute_only);
    }
    assert(spec_server_end(spec_codes("30p.m."@), 0) == 0) by {
        reveal_strlit("30p.m.");
        assert(spec_codes("30p.m."@) =~= seq![
            0x33u32,
            0x30u32,
            0x70u32,
            0x2Eu32,
            0x6Du32,
            0x2Eu32,
        ]);
        assert(spec_server_end(seq![0x33u32, 0x30u32, 0x70u32, 0x2Eu32, 0x6Du32, 0x2Eu32], 0) == 0)
            by (compute_only);
    }
    assert(spec_server_end(spec_codes("e.g."@), 0) == 0) by {
        reveal_strlit("e.g.");
        assert(spec_codes("e.g."@) =~= seq![0x65u32, 0x2Eu32, 0x67u32, 0x2Eu32]);
        assert(spec_server_end(seq![0x65u32, 0x2Eu32, 0x67u32, 0x2Eu32], 0) == 0) by (compute_only);
    }
}

/// MT-10 to MT-12, in values: the characters. The two ways each list is written
/// are one, for every code; and what may stand right before an `@` or `#`, what
/// a localpart may hold and what a URI's identifier may start with, for both
/// sides of the lists' edges in ASCII and for some beyond it.
pub proof fn lemma_mt12_characters_in_values()
    ensures
        forall|code: u32| #![auto] spec_glues(code) <==> !spec_lets_start(code),
        forall|code: u32| #![auto] spec_in_user(code) <==> spec_user_holds(code),
        forall|code: u32| #![auto] spec_in_alias(code) <==> spec_alias_holds(code),
        forall|code: u32| #![auto] spec_opens_id(code) <==> spec_may_open(code),
        // Right before: `"#$%&'`, `*+,-./`, `9:;<=>?@A`, `Z[`, `^_` and the
        // backtick, `az{`, an umlaut, a hiragana and an ideographic full stop.
        !spec_glues(0x22) && spec_glues(0x23) && !spec_glues(0x24) && spec_glues(0x25)
            && spec_glues(0x26) && !spec_glues(0x27),
        !spec_glues(0x2A) && spec_glues(0x2B) && !spec_glues(0x2C) && spec_glues(0x2D)
            && spec_glues(0x2E) && spec_glues(0x2F),
        spec_glues(0x39) && spec_glues(0x3A) && !spec_glues(0x3B) && !spec_glues(0x3C)
            && spec_glues(0x3D) && !spec_glues(0x3E) && !spec_glues(0x3F) && spec_glues(0x40)
            && spec_glues(0x41),
        spec_glues(0x5A) && !spec_glues(0x5B) && !spec_glues(0x5E) && spec_glues(0x5F)
            && !spec_glues(0x60) && spec_glues(0x61) && spec_glues(0x7A) && !spec_glues(0x7B),
        !spec_glues(0xE4) && !spec_glues(0x306F) && !spec_glues(0x3002),
        // In a user's localpart: `*+,-./09:`, `<=>@AZ[`, `^_`, the backtick, `az{`
        // and an umlaut.
        !spec_in_user(0x2A) && spec_in_user(0x2B) && !spec_in_user(0x2C) && spec_in_user(0x2D)
            && spec_in_user(0x2E) && spec_in_user(0x2F) && spec_in_user(0x30) && spec_in_user(0x39)
            && !spec_in_user(0x3A),
        !spec_in_user(0x3C) && spec_in_user(0x3D) && !spec_in_user(0x3E) && !spec_in_user(0x40)
            && spec_in_user(0x41) && spec_in_user(0x5A) && !spec_in_user(0x5B),
        !spec_in_user(0x5E) && spec_in_user(0x5F) && !spec_in_user(0x60) && spec_in_user(0x61)
            && spec_in_user(0x7A) && !spec_in_user(0x7B) && !spec_in_user(0xE4),
        // In an alias's: a line break and a space, `!"#`, `'()*+,-`, `9:;<`, `@`,
        // `[\]`, `{`, an umlaut, a zero-width space, an ideographic comma, a
        // hiragana and a kanji, and the full-width colon.
        !spec_in_alias(0x0A) && !spec_in_alias(0x20) && spec_in_alias(0x21) && !spec_in_alias(0x22)
            && spec_in_alias(0x23),
        spec_in_alias(0x27) && !spec_in_alias(0x28) && !spec_in_alias(0x29) && spec_in_alias(0x2A)
            && spec_in_alias(0x2B) && !spec_in_alias(0x2C) && spec_in_alias(0x2D),
        spec_in_alias(0x39) && !spec_in_alias(0x3A) && spec_in_alias(0x3B) && !spec_in_alias(0x3C)
            && spec_in_alias(0x40),
        !spec_in_alias(0x5B) && !spec_in_alias(0x5C) && !spec_in_alias(0x5D) && !spec_in_alias(
            0x7B,
        ),
        spec_in_alias(0xE4) && !spec_in_alias(0x200B) && !spec_in_alias(0x3001) && spec_in_alias(
            0x306F,
        ) && spec_in_alias(0x90E8) && !spec_in_alias(0xFF1A),
        // First in a URI's identifier: `!#$%&`, `*+,-./`, `09:`, `<=>@AZ[`, `^_` and
        // the backtick, `az~`, a no-break space, an umlaut and an ellipsis.
        !spec_opens_id(0x21) && !spec_opens_id(0x23) && !spec_opens_id(0x24) && spec_opens_id(0x25)
            && !spec_opens_id(0x26),
        !spec_opens_id(0x2A) && spec_opens_id(0x2B) && !spec_opens_id(0x2C) && spec_opens_id(0x2D)
            && spec_opens_id(0x2E) && !spec_opens_id(0x2F),
        spec_opens_id(0x30) && spec_opens_id(0x39) && !spec_opens_id(0x3A),
        !spec_opens_id(0x3C) && spec_opens_id(0x3D) && !spec_opens_id(0x3E) && !spec_opens_id(0x40)
            && spec_opens_id(0x41) && spec_opens_id(0x5A) && !spec_opens_id(0x5B),
        !spec_opens_id(0x5E) && spec_opens_id(0x5F) && !spec_opens_id(0x60),
        spec_opens_id(0x61) && spec_opens_id(0x7A) && !spec_opens_id(0x7E) && !spec_opens_id(0xA0)
            && spec_opens_id(0xE4) && !spec_opens_id(0x2026),
{
}

/// MT-14, in values: a name inside another is none of its own, in an alias, in
/// a URI and where an alias has an `@` for its first character; after an `@` or
/// a `#` that starts none, the scan goes on at the next character; right after
/// a name another starts only where nothing keeps it from it, a line break and
/// not the letter of the name before; and a text without a name, or without a
/// character, has none.
pub proof fn lemma_mt14_the_scan_in_values()
    ensures
        spec_names_alone(spec_codes("#a@b:example.org"@)) == seq![(0int, 16int, NameKind::Room)],
        spec_names_alone(spec_codes("matrix:u/a:b.org?x=(@c:d.org)"@)) == seq![
            (0int, 29int, NameKind::Uri),
        ],
        spec_names_alone(spec_codes("#todo:fix @mika:example.org"@)) == seq![
            (10int, 27int, NameKind::User),
        ],
        spec_names_alone(spec_codes("@matrix:u/a:b.org"@)) == seq![(1int, 17int, NameKind::Uri)],
        spec_names_alone(spec_codes("#matrix:r/a:b.org"@)) == seq![(1int, 17int, NameKind::Uri)],
        spec_names_alone(spec_codes("#@a:b.org"@)) == seq![(0int, 9int, NameKind::Room)],
        spec_names_alone(spec_codes("@a:b.org#c:d.org"@)) == seq![(0int, 8int, NameKind::User)],
        spec_names_alone(spec_codes("@a:b.org"@) + seq![0xAu32] + spec_codes("#c:d.org"@)) == seq![
            (0int, 8int, NameKind::User),
            (9int, 17int, NameKind::Room),
        ],
        spec_names_alone(spec_codes("#a#b"@)).len() == 0,
        spec_names_alone(Seq::<u32>::empty()).len() == 0,
{
    // Unfolded beside the values, the rule spends most of the limit.
    hide(spec_names_alone);
    assert(spec_names_alone(spec_codes("#a@b:example.org"@)) == seq![(0int, 16int, NameKind::Room)])
        by {
        reveal_strlit("#a@b:example.org");
        assert(spec_codes("#a@b:example.org"@) =~= seq![0x23u32, 0x61u32, 0x40u32, 0x62u32, 0x3Au32]
            + spec_example());
        assert(spec_names_alone(seq![0x23u32, 0x61u32, 0x40u32, 0x62u32, 0x3Au32] + spec_example())
            == seq![(0int, 16int, NameKind::Room)]) by (compute_only);
    }
    assert(spec_names_alone(spec_codes("matrix:u/a:b.org?x=(@c:d.org)"@)) == seq![
        (0int, 29int, NameKind::Uri),
    ]) by {
        reveal_strlit("matrix:u/a:b.org?x=(@c:d.org)");
        assert(spec_codes("matrix:u/a:b.org?x=(@c:d.org)"@) =~= spec_uri_scheme() + seq![
            0x75u32,
            0x2Fu32,
            0x61u32,
            0x3Au32,
            0x62u32,
            0x2Eu32,
            0x6Fu32,
            0x72u32,
        ] + seq![0x67u32, 0x3Fu32, 0x78u32, 0x3Du32, 0x28u32, 0x40u32, 0x63u32, 0x3Au32] + seq![
            0x64u32,
            0x2Eu32,
            0x6Fu32,
            0x72u32,
            0x67u32,
            0x29u32,
        ]);
        assert(spec_names_alone(
            spec_uri_scheme() + seq![
                0x75u32,
                0x2Fu32,
                0x61u32,
                0x3Au32,
                0x62u32,
                0x2Eu32,
                0x6Fu32,
                0x72u32,
            ] + seq![0x67u32, 0x3Fu32, 0x78u32, 0x3Du32, 0x28u32, 0x40u32, 0x63u32, 0x3Au32] + seq![
                0x64u32,
                0x2Eu32,
                0x6Fu32,
                0x72u32,
                0x67u32,
                0x29u32,
            ],
        ) == seq![(0int, 29int, NameKind::Uri)]) by (compute_only);
    }
    assert(spec_names_alone(spec_codes("#todo:fix @mika:example.org"@)) == seq![
        (10int, 27int, NameKind::User),
    ]) by {
        reveal_strlit("#todo:fix @mika:example.org");
        assert(spec_codes("#todo:fix @mika:example.org"@) =~= seq![
            0x23u32,
            0x74u32,
            0x6Fu32,
            0x64u32,
            0x6Fu32,
            0x3Au32,
            0x66u32,
            0x69u32,
        ] + seq![0x78u32, 0x20u32, 0x40u32, 0x6Du32, 0x69u32, 0x6Bu32, 0x61u32, 0x3Au32]
            + spec_example());
        assert(spec_names_alone(
            seq![0x23u32, 0x74u32, 0x6Fu32, 0x64u32, 0x6Fu32, 0x3Au32, 0x66u32, 0x69u32] + seq![
                0x78u32,
                0x20u32,
                0x40u32,
                0x6Du32,
                0x69u32,
                0x6Bu32,
                0x61u32,
                0x3Au32,
            ] + spec_example(),
        ) == seq![(10int, 27int, NameKind::User)]) by (compute_only);
    }
    assert(spec_names_alone(spec_codes("@matrix:u/a:b.org"@)) == seq![(1int, 17int, NameKind::Uri)])
        by {
        reveal_strlit("@matrix:u/a:b.org");
        assert(spec_codes("@matrix:u/a:b.org"@) =~= seq![0x40u32] + spec_uri_scheme() + seq![
            0x75u32,
            0x2Fu32,
            0x61u32,
            0x3Au32,
            0x62u32,
            0x2Eu32,
            0x6Fu32,
            0x72u32,
        ] + seq![0x67u32]);
        assert(spec_names_alone(
            seq![0x40u32] + spec_uri_scheme() + seq![
                0x75u32,
                0x2Fu32,
                0x61u32,
                0x3Au32,
                0x62u32,
                0x2Eu32,
                0x6Fu32,
                0x72u32,
            ] + seq![0x67u32],
        ) == seq![(1int, 17int, NameKind::Uri)]) by (compute_only);
    }
    assert(spec_names_alone(spec_codes("#matrix:r/a:b.org"@)) == seq![(1int, 17int, NameKind::Uri)])
        by {
        reveal_strlit("#matrix:r/a:b.org");
        assert(spec_codes("#matrix:r/a:b.org"@) =~= seq![0x23u32] + spec_uri_scheme() + seq![
            0x72u32,
            0x2Fu32,
            0x61u32,
            0x3Au32,
            0x62u32,
            0x2Eu32,
            0x6Fu32,
            0x72u32,
        ] + seq![0x67u32]);
        assert(spec_names_alone(
            seq![0x23u32] + spec_uri_scheme() + seq![
                0x72u32,
                0x2Fu32,
                0x61u32,
                0x3Au32,
                0x62u32,
                0x2Eu32,
                0x6Fu32,
                0x72u32,
            ] + seq![0x67u32],
        ) == seq![(1int, 17int, NameKind::Uri)]) by (compute_only);
    }
    assert(spec_names_alone(spec_codes("#@a:b.org"@)) == seq![(0int, 9int, NameKind::Room)]) by {
        reveal_strlit("#@a:b.org");
        assert(spec_codes("#@a:b.org"@) =~= seq![
            0x23u32,
            0x40u32,
            0x61u32,
            0x3Au32,
            0x62u32,
            0x2Eu32,
            0x6Fu32,
            0x72u32,
        ] + seq![0x67u32]);
        assert(spec_names_alone(
            seq![0x23u32, 0x40u32, 0x61u32, 0x3Au32, 0x62u32, 0x2Eu32, 0x6Fu32, 0x72u32] + seq![
                0x67u32,
            ],
        ) == seq![(0int, 9int, NameKind::Room)]) by (compute_only);
    }
    assert(spec_names_alone(spec_codes("@a:b.org#c:d.org"@)) == seq![(0int, 8int, NameKind::User)])
        by {
        reveal_strlit("@a:b.org#c:d.org");
        assert(spec_codes("@a:b.org#c:d.org"@) =~= seq![
            0x40u32,
            0x61u32,
            0x3Au32,
            0x62u32,
            0x2Eu32,
            0x6Fu32,
            0x72u32,
            0x67u32,
        ] + seq![0x23u32, 0x63u32, 0x3Au32, 0x64u32, 0x2Eu32, 0x6Fu32, 0x72u32, 0x67u32]);
        assert(spec_names_alone(
            seq![0x40u32, 0x61u32, 0x3Au32, 0x62u32, 0x2Eu32, 0x6Fu32, 0x72u32, 0x67u32] + seq![
                0x23u32,
                0x63u32,
                0x3Au32,
                0x64u32,
                0x2Eu32,
                0x6Fu32,
                0x72u32,
                0x67u32,
            ],
        ) == seq![(0int, 8int, NameKind::User)]) by (compute_only);
    }
    assert(spec_names_alone(spec_codes("@a:b.org"@) + seq![0xAu32] + spec_codes("#c:d.org"@))
        == seq![(0int, 8int, NameKind::User), (9int, 17int, NameKind::Room)]) by {
        reveal_strlit("#c:d.org");
        assert(spec_codes("#c:d.org"@) =~= seq![
            0x23u32,
            0x63u32,
            0x3Au32,
            0x64u32,
            0x2Eu32,
            0x6Fu32,
            0x72u32,
            0x67u32,
        ]);
        reveal_strlit("@a:b.org");
        assert(spec_codes("@a:b.org"@) =~= seq![
            0x40u32,
            0x61u32,
            0x3Au32,
            0x62u32,
            0x2Eu32,
            0x6Fu32,
            0x72u32,
            0x67u32,
        ]);
        assert(spec_names_alone(
            seq![0x40u32, 0x61u32, 0x3Au32, 0x62u32, 0x2Eu32, 0x6Fu32, 0x72u32, 0x67u32] + seq![
                0xAu32,
            ] + seq![0x23u32, 0x63u32, 0x3Au32, 0x64u32, 0x2Eu32, 0x6Fu32, 0x72u32, 0x67u32],
        ) == seq![(0int, 8int, NameKind::User), (9int, 17int, NameKind::Room)]) by (compute_only);
    }
    assert(spec_names_alone(spec_codes("#a#b"@)).len() == 0) by {
        reveal_strlit("#a#b");
        assert(spec_codes("#a#b"@) =~= seq![0x23u32, 0x61u32, 0x23u32, 0x62u32]);
        assert(spec_names_alone(seq![0x23u32, 0x61u32, 0x23u32, 0x62u32]).len() == 0)
            by (compute_only);
    }
    assert(spec_names_alone(Seq::<u32>::empty()).len() == 0) by {
        assert(spec_names_alone(Seq::<u32>::empty()).len() == 0) by (compute_only);
    }
}

} // verus!
