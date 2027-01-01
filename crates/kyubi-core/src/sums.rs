// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! How a sum is spelled: what `/calculate` and `/convert` settle about a text
//! before the calculator reads it, and where the parts of a conversion stand
//! (D464, D465).
//!
//! Component 164 of [verification.md](../../../docs/verification.md),
//! properties SU-1 to SU-7. The arithmetic and the units are the library's
//! (`fend-core`, EX-3), which takes any comma between digits away, reads `in`
//! only as "convert to", and does not know `fl oz`.
//!
//! - [`spelled`]: the first comma that separates no thousands, or else which
//!   bytes the shell writes otherwise: an `in` that is the inch, and `fl oz`;
//! - [`asked`]: where the amount of a conversion ends and where its target
//!   starts, for the completion menu.
//!
//! Both take any bytes, since both are asked at each keystroke. A word is a
//! longest run of ASCII letters, `_` and bytes from 0x80 on. A number starts
//! at a digit, or at a full stop before one.
use crate::ids::digit;
#[cfg(verus_only)]
use vstd::compute::RangeAll;
use vstd::prelude::*;
#[cfg(verus_only)]
use vstd::utf8::{
    is_char_boundary, is_char_boundary_iff_not_is_continuation_byte,
    is_char_boundary_start_end_of_seq, length_of_first_scalar, pop_first_scalar, valid_utf8,
};

verus! {

/// What the shell writes in the place of an [`Edit`].
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Put {
    /// `inch`.
    Inch,
    /// `floz`.
    FluidOunce,
}

/// Bytes of the text that the calculator gets in another spelling.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Edit {
    /// Where they start.
    pub start: usize,
    /// Where they end.
    pub end: usize,
    /// What is written there instead.
    pub put: Put,
}

/// What [`spelled`] says of a text.
#[derive(Clone, PartialEq, Eq)]
pub enum Spelled {
    /// The comma at this byte stands between two digits and separates no
    /// thousands. The text is not calculated.
    Comma {
        /// Where the first such comma stands.
        at: usize,
    },
    /// Every comma between digits separates thousands.
    Sum {
        /// What is written otherwise, in the order of the text.
        edits: Vec<Edit>,
    },
}

/// Where the parts of a conversion stand in a text.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Asked {
    /// Where the amount ends, without the spaces behind it.
    pub amount_end: usize,
    /// Where the target starts, which is the text's end while nothing of it
    /// is written; `None` where the text converts nothing.
    pub target: Option<usize>,
}

/// Whether a byte is ASCII white space.
pub closed spec fn spec_space(byte: u8) -> bool {
    byte == b' ' || byte == b'\t' || byte == b'\n' || byte == 0x0cu8 || byte == b'\r'
}

/// Whether a byte is a digit of ASCII.
pub closed spec fn spec_digit(byte: u8) -> bool {
    b'0' <= byte <= b'9'
}

/// Whether a byte belongs to a word: a letter of ASCII, `_`, or a part of a
/// character outside ASCII.
pub closed spec fn spec_letter(byte: u8) -> bool {
    b'a' <= byte <= b'z' || b'A' <= byte <= b'Z' || byte == b'_' || byte >= 0x80u8
}

/// Whether a byte is an operator that takes something on both its sides.
pub closed spec fn spec_operator(byte: u8) -> bool {
    byte == b'+' || byte == b'-' || byte == b'*' || byte == b'/' || byte == b'^'
}

/// How many digits stand right before `at`.
pub closed spec fn spec_digits_before(text: Seq<u8>, at: int) -> int
    decreases at,
{
    if 0 < at <= text.len() && spec_digit(text[at - 1]) {
        spec_digits_before(text, at - 1) + 1
    } else {
        0
    }
}

/// How many digits stand from `at` on.
pub closed spec fn spec_digits_from(text: Seq<u8>, at: int) -> int
    decreases text.len() - at,
{
    if 0 <= at < text.len() && spec_digit(text[at]) {
        spec_digits_from(text, at + 1) + 1
    } else {
        0
    }
}

/// SU-1. Whether the comma at `at`, between two digits, separates thousands,
/// if every comma before it does: exactly three digits stand behind it, and
/// before it either exactly three behind another comma, or one to three that
/// start the number, so behind no full stop, and with no `0`: `0,125` is a
/// decimal comma.
pub closed spec fn spec_thousands(text: Seq<u8>, at: int) -> bool {
    let before = spec_digits_before(text, at);
    let start = at - before;
    &&& spec_digits_from(text, at + 1) == 3
    &&& if start > 0 && text[start - 1] == b',' {
        before == 3
    } else {
        before <= 3 && !(start > 0 && text[start - 1] == b'.') && text[start] != b'0'
    }
}

/// SU-1. Whether a comma stands at `at` that the calculator must not take
/// away: one between two digits that separates no thousands.
pub closed spec fn spec_wrong_comma(text: Seq<u8>, at: int) -> bool {
    &&& 0 < at < text.len() - 1
    &&& text[at] == b','
    &&& spec_digit(text[at - 1])
    &&& spec_digit(text[at + 1])
    &&& !spec_thousands(text, at)
}

/// Whether the whole word at `at` is `word`. A digit right before a word is
/// not part of it (`5in`). A word with a digit right behind it is another
/// one (`in2`), as it is for the calculator.
pub closed spec fn spec_word(text: Seq<u8>, at: int, word: Seq<u8>) -> bool {
    let end = at + word.len();
    &&& 0 <= at && end <= text.len()
    &&& text.subrange(at, end) =~= word
    &&& at == 0 || !spec_letter(text[at - 1])
    &&& end == text.len() || !(spec_letter(text[end]) || spec_digit(text[end]))
}

/// The end of what stands before `at`, without the spaces before `at`.
pub closed spec fn spec_back(text: Seq<u8>, at: int) -> int
    decreases at,
{
    if 0 < at <= text.len() && spec_space(text[at - 1]) {
        spec_back(text, at - 1)
    } else {
        at
    }
}

/// The start of what stands from `at` on, without the spaces at `at`.
pub closed spec fn spec_on(text: Seq<u8>, at: int) -> int
    decreases text.len() - at,
{
    if 0 <= at < text.len() && spec_space(text[at]) {
        spec_on(text, at + 1)
    } else {
        at
    }
}

/// SU-2. Whether the target of a conversion starts at `at`: a number, a sign
/// that can start one (`%`, `(`, and `'` and `"` for feet and inches), or a
/// word that can. `to`, `as` and `per` cannot. An `in` can only at the end of
/// the text or with an operator or a closing bracket behind it, where it
/// converts nothing.
pub closed spec fn spec_target(text: Seq<u8>, at: int) -> bool {
    &&& 0 <= at < text.len()
    &&& {
        ||| spec_digit(text[at])
        ||| text[at] == b'.' && at + 1 < text.len() && spec_digit(text[at + 1])
        ||| text[at] == b'%' || text[at] == b'(' || text[at] == b'\'' || text[at] == b'"'
        ||| {
            &&& spec_letter(text[at])
            &&& !spec_word(text, at, seq![b't', b'o'])
            &&& !spec_word(text, at, seq![b'a', b's'])
            &&& !spec_word(text, at, seq![b'p', b'e', b'r'])
            &&& spec_word(text, at, seq![b'i', b'n']) ==> {
                let next = spec_on(text, at + 2);
                next >= text.len() || spec_operator(text[next]) || text[next] == b')'
            }
        }
    }
}

/// SU-2. Whether the word at `at` is an `in` that is the inch. It is where
/// nothing stands before it that could be converted: nothing at all, an
/// operator, `per`, an opening bracket or a separator. Behind a number or a
/// closing bracket it is unless a target follows. Everywhere else it is a
/// separator.
pub closed spec fn spec_inch(text: Seq<u8>, at: int) -> bool
    decreases at, 0int,
{
    let before = spec_back(text, at);
    &&& spec_word(text, at, seq![b'i', b'n'])
    &&& {
        ||| before <= 0
        ||| spec_operator(text[before - 1]) || text[before - 1] == b'('
        ||| spec_word(text, before - 3, seq![b'p', b'e', b'r'])
        ||| 2 <= before <= at && spec_separator(text, before - 2)
        ||| {
            &&& spec_digit(text[before - 1]) || text[before - 1] == b'.' || text[before - 1] == b')'
            &&& !spec_target(text, spec_on(text, at + 2))
        }
    }
}

/// SU-2. Whether the word at `at` separates an amount from its target: `to`,
/// `as`, or an `in` that is not the inch.
pub closed spec fn spec_separator(text: Seq<u8>, at: int) -> bool
    decreases at, 1int,
{
    ||| spec_word(text, at, seq![b't', b'o'])
    ||| spec_word(text, at, seq![b'a', b's'])
    ||| at >= 0 && spec_word(text, at, seq![b'i', b'n']) && !spec_inch(text, at)
}

/// SU-3. Where a fluid ounce ends that starts at `at`: the word `fl`, one
/// space or more, and the word `oz`.
pub closed spec fn spec_ounce(text: Seq<u8>, at: int) -> Option<int> {
    let second = spec_on(text, at + 2);
    if spec_word(text, at, seq![b'f', b'l']) && second > at + 2 && spec_word(
        text,
        second,
        seq![b'o', b'z'],
    ) {
        Some(second + 2)
    } else {
        None
    }
}

/// SU-4. Whether `edits` are what is written otherwise in a text: each is an
/// inch or a fluid ounce, each of them has its edit, and they stand in the
/// order of the text, none over another. That leaves one list for a text.
pub closed spec fn spec_edits(text: Seq<u8>, edits: Seq<Edit>) -> bool {
    &&& forall|k: int|
        0 <= k < edits.len() ==> match (#[trigger] edits[k]).put {
            Put::Inch => spec_inch(text, edits[k].start as int) && edits[k].end == edits[k].start
                + 2,
            Put::FluidOunce => spec_ounce(text, edits[k].start as int) == Some(edits[k].end as int),
        }
    &&& forall|at: int| #[trigger]
        spec_inch(text, at) ==> exists|k: int|
            0 <= k < edits.len() && (#[trigger] edits[k]).start == at
    &&& forall|at: int|
        (#[trigger] spec_ounce(text, at)) is Some ==> exists|k: int|
            0 <= k < edits.len() && (#[trigger] edits[k]).start == at
    &&& forall|j: int, k: int|
        0 <= j < k < edits.len() ==> (#[trigger] edits[j]).end <= (#[trigger] edits[k]).start
}

/// SU-5. Whether a text is split at `at`: a separator that has something
/// before it.
pub closed spec fn spec_split(text: Seq<u8>, at: int) -> bool {
    spec_separator(text, at) && spec_back(text, at) > 0
}

/// SU-5. The last split of a text that starts before `upto`.
pub closed spec fn spec_last_split(text: Seq<u8>, upto: int) -> Option<int>
    decreases upto,
{
    if upto <= 0 {
        None
    } else if spec_split(text, upto - 1) {
        Some(upto - 1)
    } else {
        spec_last_split(text, upto - 1)
    }
}

/// SU-5. Where the amount of a text ends and where its target starts, by its
/// last split.
pub closed spec fn spec_asked(text: Seq<u8>) -> (int, Option<int>) {
    match spec_last_split(text, text.len() as int) {
        Some(at) => (spec_back(text, at), Some(spec_on(text, at + 2))),
        None => (spec_back(text, text.len() as int), None),
    }
}

/// SU-6. Whether `at` is an end of the text or stands beside a byte of ASCII.
pub open spec fn spec_edge(text: Seq<u8>, at: int) -> bool {
    0 <= at <= text.len() && (at == 0 || at == text.len() || text[at - 1] < 0x80u8 || text[at]
        < 0x80u8)
}

/// Digits before a place are counted from 0 up.
proof fn lemma_digits_before_count_up(text: Seq<u8>, at: int)
    ensures
        spec_digits_before(text, at) >= 0,
    decreases at,
{
    if 0 < at <= text.len() && spec_digit(text[at - 1]) {
        lemma_digits_before_count_up(text, at - 1);
    }
}

/// Digits from a place on are counted from 0 up.
proof fn lemma_digits_from_count_up(text: Seq<u8>, at: int)
    ensures
        spec_digits_from(text, at) >= 0,
    decreases text.len() - at,
{
    if 0 <= at < text.len() && spec_digit(text[at]) {
        lemma_digits_from_count_up(text, at + 1);
    }
}

/// What stands before `at` ends behind its last byte that is no space.
proof fn lemma_back(text: Seq<u8>, at: int)
    requires
        0 <= at <= text.len(),
    ensures
        0 <= spec_back(text, at) <= at,
        spec_back(text, at) > 0 ==> !spec_space(text[spec_back(text, at) - 1]),
        forall|i: int| spec_back(text, at) <= i < at ==> spec_space(#[trigger] text[i]),
    decreases at,
{
    if 0 < at && spec_space(text[at - 1]) {
        lemma_back(text, at - 1);
    }
}

/// What stands from `at` on starts at its first byte that is no space.
proof fn lemma_on(text: Seq<u8>, at: int)
    requires
        0 <= at <= text.len(),
    ensures
        at <= spec_on(text, at) <= text.len(),
        spec_on(text, at) < text.len() ==> !spec_space(text[spec_on(text, at)]),
        forall|i: int| at <= i < spec_on(text, at) ==> spec_space(#[trigger] text[i]),
    decreases text.len() - at,
{
    if at < text.len() && spec_space(text[at]) {
        lemma_on(text, at + 1);
    }
}

/// An edit starts and ends within its text.
proof fn lemma_starts_within(text: Seq<u8>, at: int)
    ensures
        spec_inch(text, at) ==> 0 <= at && at + 2 <= text.len(),
        spec_ounce(text, at) is Some ==> 0 <= at && at + 5 <= text.len(),
{
}

/// Whether `edit` is an inch or a fluid ounce of the text.
spec fn spec_edit(text: Seq<u8>, edit: Edit) -> bool {
    match edit.put {
        Put::Inch => spec_inch(text, edit.start as int) && edit.end == edit.start + 2,
        Put::FluidOunce => spec_ounce(text, edit.start as int) == Some(edit.end as int),
    }
}

/// No edit starts within another one: none starts at the second letter of a
/// word, at a space or at `oz`.
proof fn lemma_no_edit_within(text: Seq<u8>, edit: Edit, at: int)
    requires
        spec_edit(text, edit),
        edit.start < at < edit.end,
    ensures
        !spec_inch(text, at),
        spec_ounce(text, at) is None,
{
    if edit.put is FluidOunce {
        lemma_on(text, edit.start + 2);
    }
}

/// The bytes that `edit` covers, which stand beside ASCII at both its ends.
spec fn spec_covers(text: Seq<u8>, edit: Edit) -> bool {
    &&& edit.start < edit.end <= text.len()
    &&& edit.put is Inch ==> text.subrange(edit.start as int, edit.end as int) =~= seq![b'i', b'n']
    &&& edit.put is FluidOunce ==> edit.end - edit.start >= 5 && text[edit.start as int] == b'f'
        && text[edit.start + 1] == b'l' && text[edit.end - 2] == b'o' && text[edit.end - 1] == b'z'
    &&& spec_edge(text, edit.start as int) && spec_edge(text, edit.end as int)
}

/// An edit covers `in`, or `fl`, spaces and `oz`.
proof fn lemma_an_edit_covers(text: Seq<u8>, edit: Edit)
    requires
        spec_edit(text, edit),
    ensures
        spec_covers(text, edit),
{
}

/// Whether `behind` is where the last separator ends that starts before
/// `at`, or 0 without one.
spec fn spec_behind(text: Seq<u8>, at: int, behind: int) -> bool {
    &&& behind == 0 || 2 <= behind <= at + 1 && spec_separator(text, behind - 2)
    &&& forall|i: int| i < at && #[trigger] spec_separator(text, i) ==> i + 2 <= behind
}

/// The last split is one, and none stands behind it.
proof fn lemma_last_split(text: Seq<u8>, upto: int)
    ensures
        spec_last_split(text, upto) matches Some(at) ==> 0 <= at < upto && spec_split(text, at),
        spec_last_split(text, upto) matches Some(at) ==> forall|i: int|
            at < i < upto ==> !#[trigger] spec_split(text, i),
        spec_last_split(text, upto) is None ==> forall|i: int|
            i < upto ==> !#[trigger] spec_split(text, i),
    decreases upto,
{
    if upto > 0 && !spec_split(text, upto - 1) {
        lemma_last_split(text, upto - 1);
    }
}

/// In UTF-8 a character starts behind each byte of ASCII, or the text ends
/// there.
proof fn lemma_a_character_starts_behind_ascii(text: Seq<u8>, at: int)
    requires
        valid_utf8(text),
        0 <= at < text.len(),
        text[at] < 0x80u8,
        is_char_boundary(text, at),
    ensures
        is_char_boundary(text, at + 1),
    decreases text.len(),
{
    if at == 0 {
        reveal_with_fuel(is_char_boundary, 2);
    } else {
        let width = length_of_first_scalar(text);
        lemma_a_character_starts_behind_ascii(pop_first_scalar(text), at - width);
    }
}

/// The text of the example for SU-4, `5fl oz to in`.
#[verifier::opaque]
spec fn spec_su4_text() -> Seq<u8> {
    seq![b'5', b'f', b'l', b' ', b'o', b'z', b' ', b't', b'o', b' ', b'i', b'n']
}

/// The edits of that text start at its bytes 1 and 10 alone.
proof fn lemma_su4_values()
    ensures
        spec_su4_text().len() == 12,
        spec_ounce(spec_su4_text(), 1) == Some(6int),
        forall|at: int| 0 <= at < 12 ==> (#[trigger] spec_inch(spec_su4_text(), at) <==> at == 10),
        forall|at: int|
            0 <= at < 12 ==> ((#[trigger] spec_ounce(spec_su4_text(), at)) is Some <==> at == 1),
{
    assert(spec_su4_text().len() == 12) by (compute_only);
    assert(spec_ounce(spec_su4_text(), 1) == Some(6int)) by (compute_only);
    assert((0..12int).all_spec(|at: int| spec_inch(spec_su4_text(), at) == (at == 10)))
        by (compute_only);
    assert((0..12int).all_spec(|at: int| (spec_ounce(spec_su4_text(), at) is Some) == (at == 1)))
        by (compute_only);
    let inch = |at: int| spec_inch(spec_su4_text(), at) == (at == 10);
    let ounce = |at: int| (spec_ounce(spec_su4_text(), at) is Some) == (at == 1);
    assert forall|at: int| 0 <= at < 12 implies (#[trigger] spec_inch(spec_su4_text(), at) <==> at
        == 10) by {
        assert(inch(at));
    }
    assert forall|at: int| 0 <= at < 12 implies ((#[trigger] spec_ounce(
        spec_su4_text(),
        at,
    )) is Some <==> at == 1) by {
        assert(ounce(at));
    }
}

/// Whether a byte is ASCII white space.
fn space(byte: u8) -> (r: bool)
    ensures
        r == spec_space(byte),
{
    matches!(byte, b' ' | b'\t' | b'\n' | 0x0c | b'\r')
}

/// Whether a byte belongs to a word.
fn letter(byte: u8) -> (r: bool)
    ensures
        r == spec_letter(byte),
{
    matches!(byte, b'a'..=b'z' | b'A'..=b'Z' | b'_' | 0x80..)
}

/// Whether a byte is an operator.
fn operator(byte: u8) -> (r: bool)
    ensures
        r == spec_operator(byte),
{
    matches!(byte, b'+' | b'-' | b'*' | b'/' | b'^')
}

/// SU-1. Whether a comma at `at` is one that the calculator must not take
/// away, by the bytes around it: of the digits before it, it looks at the
/// last three and at what stands before those.
fn wrong_comma(text: &[u8], at: usize) -> (r: bool)
    requires
        at < text.len(),
    ensures
        r == spec_wrong_comma(text@, at as int),
{
    if text[at] != b',' || at == 0 || !digit(text[at - 1]) || text.len() - at < 2 || !digit(
        text[at + 1],
    ) {
        return false;
    }
    proof {
        lemma_su1_a_comma_by_its_neighbours(text@, at as int);
    }
    if text.len() - at < 4 || !digit(text[at + 2]) || !digit(text[at + 3]) {
        return true;
    }
    if text.len() - at > 4 && digit(text[at + 4]) {
        return true;
    }
    let mut start = at - 1;
    if start > 0 && digit(text[start - 1]) {
        start -= 1;
        if start > 0 && digit(text[start - 1]) {
            start -= 1;
        }
    }
    if start > 0 && text[start - 1] == b',' {
        at - start != 3
    } else {
        text[start] == b'0' || start > 0 && (text[start - 1] == b'.' || digit(text[start - 1]))
    }
}

/// SU-1. The first comma that the calculator must not take away.
fn first_wrong_comma(text: &[u8]) -> (r: Option<usize>)
    ensures
        r matches Some(at) ==> spec_wrong_comma(text@, at as int),
        r matches Some(at) ==> forall|i: int| i < at ==> !#[trigger] spec_wrong_comma(text@, i),
        r is None ==> forall|i: int| !#[trigger] spec_wrong_comma(text@, i),
{
    let mut at = 0;
    while at < text.len()
        invariant
            at <= text.len(),
            forall|i: int| i < at ==> !#[trigger] spec_wrong_comma(text@, i),
        decreases text.len() - at,
    {
        if wrong_comma(text, at) {
            return Some(at);
        }
        at += 1;
    }
    None
}

/// The start of what stands from `at` on, without the spaces at `at`.
fn on(text: &[u8], at: usize) -> (r: usize)
    requires
        at <= text.len(),
    ensures
        r == spec_on(text@, at as int),
        at <= r <= text.len(),
{
    let mut next = at;
    while next < text.len() && space(text[next])
        invariant
            at <= next <= text.len(),
            spec_on(text@, next as int) == spec_on(text@, at as int),
        decreases text.len() - next,
    {
        next += 1;
    }
    next
}

/// Whether what stands from `at` to `end` is no part of a longer word.
fn stands_alone(text: &[u8], at: usize, end: usize) -> (r: bool)
    requires
        at <= end <= text.len(),
    ensures
        r == ((at == 0 || !spec_letter(text@[at - 1])) && (end == text@.len() || !(spec_letter(
            text@[end as int],
        ) || spec_digit(text@[end as int])))),
{
    (at == 0 || !letter(text[at - 1])) && (end == text.len() || !(letter(text[end]) || digit(
        text[end],
    )))
}

/// Whether the whole word at `at` is the one of these two letters.
fn pair(text: &[u8], at: usize, first: u8, second: u8) -> (r: bool)
    requires
        at <= text.len(),
    ensures
        r == spec_word(text@, at as int, seq![first, second]),
{
    text.len() - at >= 2 && text[at] == first && text[at + 1] == second && stands_alone(
        text,
        at,
        at + 2,
    )
}

/// Whether the whole word at `at` is `per`.
fn per(text: &[u8], at: usize) -> (r: bool)
    requires
        at <= text.len(),
    ensures
        r == spec_word(text@, at as int, seq![b'p', b'e', b'r']),
{
    text.len() - at >= 3 && text[at] == b'p' && text[at + 1] == b'e' && text[at + 2] == b'r'
        && stands_alone(text, at, at + 3)
}

/// SU-2. Whether the target of a conversion starts at `at`.
fn target(text: &[u8], at: usize) -> (r: bool)
    requires
        at <= text.len(),
    ensures
        r == spec_target(text@, at as int),
{
    if at == text.len() {
        return false;
    }
    let byte = text[at];
    if byte == b'.' {
        return at + 1 < text.len() && digit(text[at + 1]);
    }
    if !letter(byte) {
        return digit(byte) || matches!(byte, b'%' | b'(' | b'\'' | b'"');
    }
    if pair(text, at, b'i', b'n') {
        let next = on(text, at + 2);
        return next == text.len() || operator(text[next]) || text[next] == b')';
    }
    !pair(text, at, b't', b'o') && !pair(text, at, b'a', b's') && !per(text, at)
}

/// What the word at a place is for a conversion.
enum Word {
    /// An `in` that is the inch.
    Inch,
    /// What separates an amount from its target.
    Separator,
    /// Another word, a part of one, or none.
    Other,
}

/// SU-2. What the word at `at` is. `before` is the end of what stands before
/// it, without spaces, and `behind` where the last separator before it ends.
fn word_at(text: &[u8], at: usize, before: usize, behind: usize) -> (r: Word)
    requires
        at < text.len(),
        before == spec_back(text@, at as int),
        spec_behind(text@, at as int, behind as int),
    ensures
        r is Inch <==> spec_inch(text@, at as int),
        r is Separator <==> spec_separator(text@, at as int),
{
    if pair(text, at, b't', b'o') || pair(text, at, b'a', b's') {
        return Word::Separator;
    }
    if !pair(text, at, b'i', b'n') {
        return Word::Other;
    }
    proof {
        lemma_back(text@, at as int);
    }
    // The last separator ends before the spaces or not at all.
    assert(2 <= before && spec_separator(text@, before - 2) <==> before > 0 && before == behind);
    if before == 0 || before == behind {
        return Word::Inch;
    }
    let last = text[before - 1];
    let inch = if digit(last) || last == b'.' || last == b')' {
        !target(text, on(text, at + 2))
    } else {
        operator(last) || last == b'(' || before >= 3 && per(text, before - 3)
    };
    if inch {
        Word::Inch
    } else {
        Word::Separator
    }
}

/// SU-3. The edit of a fluid ounce that starts at `at`.
fn ounce_at(text: &[u8], at: usize) -> (r: Option<Edit>)
    requires
        at < text.len(),
    ensures
        r is Some <==> spec_ounce(text@, at as int) is Some,
        r matches Some(edit) ==> edit.start == at && edit.put is FluidOunce && spec_edit(
            text@,
            edit,
        ),
{
    if !pair(text, at, b'f', b'l') {
        return None;
    }
    let second = on(text, at + 2);
    if second > at + 2 && pair(text, second, b'o', b'z') {
        Some(Edit { start: at, end: second + 2, put: Put::FluidOunce })
    } else {
        None
    }
}

/// SU-4. The inches and the fluid ounces of a text, in its order.
fn edits_of(text: &[u8]) -> (edits: Vec<Edit>)
    ensures
        spec_edits(text@, edits@),
{
    let mut edits: Vec<Edit> = Vec::new();
    let mut before = 0;
    let mut behind = 0;
    let mut at = 0;
    while at < text.len()
        invariant
            at <= text.len(),
            before == spec_back(text@, at as int),
            spec_behind(text@, at as int, behind as int),
            forall|k: int|
                0 <= k < edits@.len() ==> spec_edit(text@, #[trigger] edits@[k]) && edits@[k].start
                    < at,
            forall|i: int|
                i < at && #[trigger] spec_inch(text@, i) ==> exists|k: int|
                    0 <= k < edits@.len() && (#[trigger] edits@[k]).start == i,
            forall|i: int|
                i < at && (#[trigger] spec_ounce(text@, i)) is Some ==> exists|k: int|
                    0 <= k < edits@.len() && (#[trigger] edits@[k]).start == i,
            forall|j: int, k: int|
                0 <= j < k < edits@.len() ==> (#[trigger] edits@[j]).end <= (
                #[trigger] edits@[k]).start,
        decreases text.len() - at,
    {
        let edit = match word_at(text, at, before, behind) {
            Word::Inch => Some(Edit { start: at, end: at + 2, put: Put::Inch }),
            Word::Separator => {
                behind = at + 2;
                None
            },
            Word::Other => ounce_at(text, at),
        };
        let ghost earlier = edits@;
        if let Some(edit) = edit {
            assert forall|k: int| 0 <= k < earlier.len() implies (#[trigger] earlier[k]).end
                <= at by {
                if earlier[k].end > at {
                    lemma_no_edit_within(text@, earlier[k], at as int);
                }
            }
            edits.push(edit);
            assert(edits@[earlier.len() as int] == edit);
        }
        assert(forall|k: int| 0 <= k < earlier.len() ==> edits@[k] == #[trigger] earlier[k]);
        if !space(text[at]) {
            before = at + 1;
        }
        at += 1;
    }
    edits
}

/// Decides how a sum is written for the calculator: the first comma that it
/// would wrongly take away, or else which bytes it gets in another spelling.
///
/// SU-1: a comma between two digits separates thousands or refuses the text.
/// SU-2, SU-3 and SU-4: the edits are exactly the inches and the fluid
/// ounces, in order, and everything else stays as it is. SU-6: each offset
/// stands beside a byte of ASCII, so it cuts no character. SU-7: no
/// precondition and no panic.
pub fn spelled(text: &[u8]) -> (r: Spelled)
    ensures
        match r {
            Spelled::Comma { at } => spec_wrong_comma(text@, at as int) && forall|i: int|
                i < at ==> !#[trigger] spec_wrong_comma(text@, i),
            Spelled::Sum { edits } => (forall|i: int| !#[trigger] spec_wrong_comma(text@, i))
                && spec_edits(text@, edits@),
        },
        // SU-1. What is refused is a comma with a digit on each side.
        r matches Spelled::Comma { at } ==> 0 < at < text@.len() - 1 && text@[at as int] == b','
            && b'0' <= text@[at - 1] <= b'9' && b'0' <= text@[at + 1] <= b'9',
        // SU-2, SU-3, SU-4. Each edit in the bytes it covers.
        r matches Spelled::Sum { edits } ==> forall|k: int|
            0 <= k < edits@.len() ==> {
                let edit = #[trigger] edits@[k];
                &&& edit.start < edit.end <= text@.len()
                &&& edit.put is Inch ==> text@.subrange(edit.start as int, edit.end as int)
                    =~= seq![b'i', b'n']
                &&& edit.put is FluidOunce ==> edit.end - edit.start >= 5
                    && text@[edit.start as int] == b'f' && text@[edit.start + 1] == b'l'
                    && text@[edit.end - 2] == b'o' && text@[edit.end - 1]
                    == b'z'
                // SU-6.
                &&& spec_edge(text@, edit.start as int) && spec_edge(text@, edit.end as int)
            },
{
    if let Some(at) = first_wrong_comma(text) {
        return Spelled::Comma { at };
    }
    let edits = edits_of(text);
    proof {
        assert forall|k: int| 0 <= k < edits@.len() implies spec_covers(
            text@,
            #[trigger] edits@[k],
        ) by {
            lemma_an_edit_covers(text@, edits@[k]);
        }
    }
    Spelled::Sum { edits }
}

/// Decides where the amount of a conversion ends and where its target
/// starts, in a text that may be unfinished.
///
/// SU-5: the last separator with something before it splits the text; without
/// one, all of the text is the amount. SU-6: each offset stands beside a byte
/// of ASCII or at an end of the text. SU-7: no precondition and no panic.
pub fn asked(text: &[u8]) -> (r: Asked)
    ensures
        r.amount_end == spec_asked(text@).0,
        r.target is Some <==> spec_asked(text@).1 is Some,
        r.target matches Some(target) ==> spec_asked(text@).1 == Some(target as int),
        // SU-5. A target exactly where something splits the text, and nothing
        // splits what stands behind its start.
        r.target is Some <==> exists|i: int| #[trigger] spec_split(text@, i),
        r.target matches Some(target) ==> forall|i: int|
            target <= i ==> !#[trigger] spec_split(text@, i),
        // SU-5. The amount ends in no space, and the target starts with none.
        r.amount_end <= text@.len(),
        r.amount_end > 0 ==> !spec_space(text@[r.amount_end - 1]),
        r.target matches Some(target) ==> 0 < r.amount_end && r.amount_end + 2 <= target
            <= text@.len() && (target < text@.len() ==> !spec_space(text@[target as int])),
        // SU-6.
        spec_edge(text@, r.amount_end as int),
        r.target matches Some(target) ==> spec_edge(text@, target as int),
{
    // The last split so far, as where its separator and its amount end.
    let mut split: Option<(usize, usize)> = None;
    let mut before = 0;
    let mut behind = 0;
    let mut at = 0;
    while at < text.len()
        invariant
            at <= text.len(),
            before == spec_back(text@, at as int),
            spec_behind(text@, at as int, behind as int),
            match split {
                Some((end, amount_end)) => {
                    &&& 2 <= end <= text.len()
                    &&& spec_last_split(text@, at as int) == Some(end - 2)
                    &&& amount_end == spec_back(text@, end - 2)
                },
                None => spec_last_split(text@, at as int) is None,
            },
        decreases text.len() - at,
    {
        if matches!(word_at(text, at, before, behind), Word::Separator) {
            behind = at + 2;
            if before > 0 {
                split = Some((at + 2, before));
            }
        }
        if !space(text[at]) {
            before = at + 1;
        }
        at += 1;
    }
    proof {
        lemma_last_split(text@, text@.len() as int);
        lemma_back(text@, text@.len() as int);
    }
    if let Some((end, amount_end)) = split {
        proof {
            lemma_back(text@, end - 2);
            lemma_on(text@, end as int);
        }
        Asked { amount_end, target: Some(on(text, end)) }
    } else {
        Asked { amount_end: before, target: None }
    }
}

/// Whether a digit stands at `at`, for the lemma below.
pub open spec fn spec_digit_at(text: Seq<u8>, at: int) -> bool {
    0 <= at < text.len() && b'0' <= text[at] <= b'9'
}

/// SU-1, by the seven bytes around a comma that stands between two digits:
/// it separates thousands exactly when three digits and no fourth stand
/// behind it, no fourth stands before it, what stands before those one to
/// three is no full stop, and a comma only before three, and the first of
/// them is no `0` unless that comma stands there.
pub proof fn lemma_su1_a_comma_by_its_neighbours(text: Seq<u8>, at: int)
    requires
        0 <= at < text.len(),
        text[at] == b',',
        spec_digit_at(text, at - 1),
        spec_digit_at(text, at + 1),
    ensures
        !spec_wrong_comma(text, at) <==> {
            &&& spec_digit_at(text, at + 2) && spec_digit_at(text, at + 3) && !spec_digit_at(
                text,
                at + 4,
            )
            &&& if !spec_digit_at(text, at - 2) {
                text[at - 1] != b'0' && (at < 2 || text[at - 2] != b'.' && text[at - 2] != b',')
            } else if !spec_digit_at(text, at - 3) {
                text[at - 2] != b'0' && (at < 3 || text[at - 3] != b'.' && text[at - 3] != b',')
            } else {
                !spec_digit_at(text, at - 4) && (at >= 4 && text[at - 4] == b',' || text[at - 3]
                    != b'0' && (at < 4 || text[at - 4] != b'.'))
            }
        },
{
    reveal_with_fuel(spec_digits_before, 5);
    reveal_with_fuel(spec_digits_from, 5);
    lemma_digits_before_count_up(text, at - 4);
    lemma_digits_from_count_up(text, at + 5);
}

/// SU-1, in values.
pub proof fn lemma_su1_commas_by_example()
    ensures
// `1,234.5` and `1,234,567`.

        !spec_wrong_comma(seq![b'1', b',', b'2', b'3', b'4', b'.', b'5'], 1),
        !spec_wrong_comma(seq![b'1', b',', b'2', b'3', b'4', b',', b'5', b'6', b'7'], 1),
        !spec_wrong_comma(seq![b'1', b',', b'2', b'3', b'4', b',', b'5', b'6', b'7'], 5),
        // `10,125` and `1,000,000`: a `0` that starts no number.
        !spec_wrong_comma(seq![b'1', b'0', b',', b'1', b'2', b'5'], 2),
        !spec_wrong_comma(seq![b'1', b',', b'0', b'0', b'0', b',', b'0', b'0', b'0'], 1),
        !spec_wrong_comma(seq![b'1', b',', b'0', b'0', b'0', b',', b'0', b'0', b'0'], 5),
        // `0,125` and `0,750 * 2`: a decimal comma.
        spec_wrong_comma(seq![b'0', b',', b'1', b'2', b'5'], 1),
        spec_wrong_comma(seq![b'0', b',', b'7', b'5', b'0', b' ', b'*', b' ', b'2'], 1),
        // `1,5`, `12,34`, `1,2345`, `1234,567` and `1.234,5`.
        spec_wrong_comma(seq![b'1', b',', b'5'], 1),
        spec_wrong_comma(seq![b'1', b'2', b',', b'3', b'4'], 2),
        spec_wrong_comma(seq![b'1', b',', b'2', b'3', b'4', b'5'], 1),
        spec_wrong_comma(seq![b'1', b'2', b'3', b'4', b',', b'5', b'6', b'7'], 4),
        spec_wrong_comma(seq![b'1', b'.', b'2', b'3', b'4', b',', b'5'], 5),
        // `0.1,234`: behind the full stop.
        spec_wrong_comma(seq![b'0', b'.', b'1', b',', b'2', b'3', b'4'], 3),
        // `1,23,456`: refused at the first.
        spec_wrong_comma(seq![b'1', b',', b'2', b'3', b',', b'4', b'5', b'6'], 1),
        // `1, 5` and `a,5`: not between two digits.
        !spec_wrong_comma(seq![b'1', b',', b' ', b'5'], 1),
        !spec_wrong_comma(seq![b'a', b',', b'5'], 1),
{
    assert(!spec_wrong_comma(seq![b'1', b',', b'2', b'3', b'4', b'.', b'5'], 1)) by (compute_only);
    assert(!spec_wrong_comma(seq![b'1', b',', b'2', b'3', b'4', b',', b'5', b'6', b'7'], 1))
        by (compute_only);
    assert(!spec_wrong_comma(seq![b'1', b',', b'2', b'3', b'4', b',', b'5', b'6', b'7'], 5))
        by (compute_only);
    assert(!spec_wrong_comma(seq![b'1', b'0', b',', b'1', b'2', b'5'], 2)) by (compute_only);
    assert(!spec_wrong_comma(seq![b'1', b',', b'0', b'0', b'0', b',', b'0', b'0', b'0'], 1))
        by (compute_only);
    assert(!spec_wrong_comma(seq![b'1', b',', b'0', b'0', b'0', b',', b'0', b'0', b'0'], 5))
        by (compute_only);
    assert(spec_wrong_comma(seq![b'0', b',', b'1', b'2', b'5'], 1)) by (compute_only);
    assert(spec_wrong_comma(seq![b'0', b',', b'7', b'5', b'0', b' ', b'*', b' ', b'2'], 1))
        by (compute_only);
    assert(spec_wrong_comma(seq![b'1', b',', b'5'], 1)) by (compute_only);
    assert(spec_wrong_comma(seq![b'1', b'2', b',', b'3', b'4'], 2)) by (compute_only);
    assert(spec_wrong_comma(seq![b'1', b',', b'2', b'3', b'4', b'5'], 1)) by (compute_only);
    assert(spec_wrong_comma(seq![b'1', b'2', b'3', b'4', b',', b'5', b'6', b'7'], 4))
        by (compute_only);
    assert(spec_wrong_comma(seq![b'1', b'.', b'2', b'3', b'4', b',', b'5'], 5)) by (compute_only);
    assert(spec_wrong_comma(seq![b'0', b'.', b'1', b',', b'2', b'3', b'4'], 3)) by (compute_only);
    assert(spec_wrong_comma(seq![b'1', b',', b'2', b'3', b',', b'4', b'5', b'6'], 1))
        by (compute_only);
    assert(!spec_wrong_comma(seq![b'1', b',', b' ', b'5'], 1)) by (compute_only);
    assert(!spec_wrong_comma(seq![b'a', b',', b'5'], 1)) by (compute_only);
}

/// SU-2, in values. `m` stands for any unit, `hex` for any other target.
pub proof fn lemma_su2_inches_by_example()
    ensures
// `5 in to m`, `5in to m` and `(5) in to m`.

        spec_inch(seq![b'5', b' ', b'i', b'n', b' ', b't', b'o', b' ', b'm'], 2),
        spec_inch(seq![b'5', b'i', b'n', b' ', b't', b'o', b' ', b'm'], 1),
        spec_inch(seq![b'(', b'5', b')', b' ', b'i', b'n', b' ', b't', b'o', b' ', b'm'], 4),
        // `5 ft 3 in` and `5 in*2`.
        spec_inch(seq![b'5', b' ', b'f', b't', b' ', b'3', b' ', b'i', b'n'], 7),
        spec_inch(seq![b'5', b' ', b'i', b'n', b'*', b'2'], 2),
        // `5 m to in` and `5 m as in`.
        spec_inch(seq![b'5', b' ', b'm', b' ', b't', b'o', b' ', b'i', b'n'], 7),
        spec_inch(seq![b'5', b' ', b'm', b' ', b'a', b's', b' ', b'i', b'n'], 7),
        // `5 m in in`: a separator, then the inch.
        !spec_inch(seq![b'5', b' ', b'm', b' ', b'i', b'n', b' ', b'i', b'n'], 4),
        spec_inch(seq![b'5', b' ', b'm', b' ', b'i', b'n', b' ', b'i', b'n'], 7),
        // `5in in m`: the inch, then a separator.
        spec_inch(seq![b'5', b'i', b'n', b' ', b'i', b'n', b' ', b'm'], 1),
        !spec_inch(seq![b'5', b'i', b'n', b' ', b'i', b'n', b' ', b'm'], 4),
        // `5 in in in`: the inch, a separator, the inch.
        spec_inch(seq![b'5', b' ', b'i', b'n', b' ', b'i', b'n', b' ', b'i', b'n'], 2),
        !spec_inch(seq![b'5', b' ', b'i', b'n', b' ', b'i', b'n', b' ', b'i', b'n'], 5),
        spec_inch(seq![b'5', b' ', b'i', b'n', b' ', b'i', b'n', b' ', b'i', b'n'], 8),
        // `5 in in` and `(5) in in`: at the end, a separator, then the inch.
        !spec_inch(seq![b'5', b' ', b'i', b'n', b' ', b'i', b'n'], 2),
        spec_inch(seq![b'5', b' ', b'i', b'n', b' ', b'i', b'n'], 5),
        !spec_inch(seq![b'(', b'5', b')', b' ', b'i', b'n', b' ', b'i', b'n'], 4),
        spec_inch(seq![b'(', b'5', b')', b' ', b'i', b'n', b' ', b'i', b'n'], 7),
        // `5 in in cm`: more follows, so the inch, then a separator.
        spec_inch(seq![b'5', b' ', b'i', b'n', b' ', b'i', b'n', b' ', b'c', b'm'], 2),
        !spec_inch(seq![b'5', b' ', b'i', b'n', b' ', b'i', b'n', b' ', b'c', b'm'], 5),
        // `3/8 in %`, `(5) in %`, `5 m^2 in (cm^2)`, `(5) in "` and `(5) in '`:
        // separators.
        !spec_inch(seq![b'3', b'/', b'8', b' ', b'i', b'n', b' ', b'%'], 4),
        !spec_inch(seq![b'(', b'5', b')', b' ', b'i', b'n', b' ', b'%'], 4),
        !spec_inch(
            seq![
                b'5',
                b' ',
                b'm',
                b'^',
                b'2',
                b' ',
                b'i',
                b'n',
                b' ',
                b'(',
                b'c',
                b'm',
                b'^',
                b'2',
                b')',
            ],
            6,
        ),
        !spec_inch(seq![b'(', b'5', b')', b' ', b'i', b'n', b' ', b'"'], 4),
        !spec_inch(seq![b'(', b'5', b')', b' ', b'i', b'n', b' ', b'\''], 4),
        // `9 in hex`, `(5) in m` and `5 m in m`: separators.
        !spec_inch(seq![b'9', b' ', b'i', b'n', b' ', b'h', b'e', b'x'], 2),
        !spec_inch(seq![b'(', b'5', b')', b' ', b'i', b'n', b' ', b'm'], 4),
        !spec_inch(seq![b'5', b' ', b'm', b' ', b'i', b'n', b' ', b'm'], 4),
        // `5 lb/in^2` and `5 in per s`: never a conversion.
        spec_inch(seq![b'5', b' ', b'l', b'b', b'/', b'i', b'n', b'^', b'2'], 5),
        spec_inch(seq![b'5', b' ', b'i', b'n', b' ', b'p', b'e', b'r', b' ', b's'], 2),
        // `5 per in` and `5 lb per in^2`: behind a division, as behind `/`. The
        // `per` is a whole word, so `5 super in` ends in a separator.
        spec_inch(seq![b'5', b' ', b'p', b'e', b'r', b' ', b'i', b'n'], 6),
        spec_inch(
            seq![b'5', b' ', b'l', b'b', b' ', b'p', b'e', b'r', b' ', b'i', b'n', b'^', b'2'],
            9,
        ),
        !spec_inch(seq![b'5', b' ', b's', b'u', b'p', b'e', b'r', b' ', b'i', b'n', b' ', b'm'], 8),
        // `5 m^2 in in^2`: a separator, then the inch.
        !spec_inch(
            seq![b'5', b' ', b'm', b'^', b'2', b' ', b'i', b'n', b' ', b'i', b'n', b'^', b'2'],
            6,
        ),
        spec_inch(
            seq![b'5', b' ', b'm', b'^', b'2', b' ', b'i', b'n', b' ', b'i', b'n', b'^', b'2'],
            9,
        ),
        // `5 min`, `5 inch` and `5 In`: no word `in`.
        !spec_inch(seq![b'5', b' ', b'm', b'i', b'n'], 3),
        !spec_inch(seq![b'5', b' ', b'i', b'n', b'c', b'h'], 2),
        !spec_inch(seq![b'5', b' ', b'I', b'n'], 2),
{
    assert(spec_inch(seq![b'5', b' ', b'i', b'n', b' ', b't', b'o', b' ', b'm'], 2))
        by (compute_only);
    assert(spec_inch(seq![b'5', b'i', b'n', b' ', b't', b'o', b' ', b'm'], 1)) by (compute_only);
    assert(spec_inch(seq![b'(', b'5', b')', b' ', b'i', b'n', b' ', b't', b'o', b' ', b'm'], 4))
        by (compute_only);
    assert(spec_inch(seq![b'5', b' ', b'f', b't', b' ', b'3', b' ', b'i', b'n'], 7))
        by (compute_only);
    assert(spec_inch(seq![b'5', b' ', b'i', b'n', b'*', b'2'], 2)) by (compute_only);
    assert(spec_inch(seq![b'5', b' ', b'm', b' ', b't', b'o', b' ', b'i', b'n'], 7))
        by (compute_only);
    assert(spec_inch(seq![b'5', b' ', b'm', b' ', b'a', b's', b' ', b'i', b'n'], 7))
        by (compute_only);
    assert(!spec_inch(seq![b'5', b' ', b'm', b' ', b'i', b'n', b' ', b'i', b'n'], 4))
        by (compute_only);
    assert(spec_inch(seq![b'5', b' ', b'm', b' ', b'i', b'n', b' ', b'i', b'n'], 7))
        by (compute_only);
    assert(spec_inch(seq![b'5', b'i', b'n', b' ', b'i', b'n', b' ', b'm'], 1)) by (compute_only);
    assert(!spec_inch(seq![b'5', b'i', b'n', b' ', b'i', b'n', b' ', b'm'], 4)) by (compute_only);
    assert(spec_inch(seq![b'5', b' ', b'i', b'n', b' ', b'i', b'n', b' ', b'i', b'n'], 2))
        by (compute_only);
    assert(!spec_inch(seq![b'5', b' ', b'i', b'n', b' ', b'i', b'n', b' ', b'i', b'n'], 5))
        by (compute_only);
    assert(spec_inch(seq![b'5', b' ', b'i', b'n', b' ', b'i', b'n', b' ', b'i', b'n'], 8))
        by (compute_only);
    assert(!spec_inch(seq![b'5', b' ', b'i', b'n', b' ', b'i', b'n'], 2)) by (compute_only);
    assert(spec_inch(seq![b'5', b' ', b'i', b'n', b' ', b'i', b'n'], 5)) by (compute_only);
    assert(!spec_inch(seq![b'(', b'5', b')', b' ', b'i', b'n', b' ', b'i', b'n'], 4))
        by (compute_only);
    assert(spec_inch(seq![b'(', b'5', b')', b' ', b'i', b'n', b' ', b'i', b'n'], 7))
        by (compute_only);
    assert(spec_inch(seq![b'5', b' ', b'i', b'n', b' ', b'i', b'n', b' ', b'c', b'm'], 2))
        by (compute_only);
    assert(!spec_inch(seq![b'5', b' ', b'i', b'n', b' ', b'i', b'n', b' ', b'c', b'm'], 5))
        by (compute_only);
    assert(!spec_inch(seq![b'3', b'/', b'8', b' ', b'i', b'n', b' ', b'%'], 4)) by (compute_only);
    assert(!spec_inch(seq![b'(', b'5', b')', b' ', b'i', b'n', b' ', b'%'], 4)) by (compute_only);
    assert(!spec_inch(
        seq![
            b'5',
            b' ',
            b'm',
            b'^',
            b'2',
            b' ',
            b'i',
            b'n',
            b' ',
            b'(',
            b'c',
            b'm',
            b'^',
            b'2',
            b')',
        ],
        6,
    )) by (compute_only);
    assert(!spec_inch(seq![b'(', b'5', b')', b' ', b'i', b'n', b' ', b'"'], 4)) by (compute_only);
    assert(!spec_inch(seq![b'(', b'5', b')', b' ', b'i', b'n', b' ', b'\''], 4)) by (compute_only);
    assert(!spec_inch(seq![b'9', b' ', b'i', b'n', b' ', b'h', b'e', b'x'], 2)) by (compute_only);
    assert(!spec_inch(seq![b'(', b'5', b')', b' ', b'i', b'n', b' ', b'm'], 4)) by (compute_only);
    assert(!spec_inch(seq![b'5', b' ', b'm', b' ', b'i', b'n', b' ', b'm'], 4)) by (compute_only);
    assert(spec_inch(seq![b'5', b' ', b'l', b'b', b'/', b'i', b'n', b'^', b'2'], 5))
        by (compute_only);
    assert(spec_inch(seq![b'5', b' ', b'i', b'n', b' ', b'p', b'e', b'r', b' ', b's'], 2))
        by (compute_only);
    assert(spec_inch(seq![b'5', b' ', b'p', b'e', b'r', b' ', b'i', b'n'], 6)) by (compute_only);
    assert(spec_inch(
        seq![b'5', b' ', b'l', b'b', b' ', b'p', b'e', b'r', b' ', b'i', b'n', b'^', b'2'],
        9,
    )) by (compute_only);
    assert(!spec_inch(
        seq![b'5', b' ', b's', b'u', b'p', b'e', b'r', b' ', b'i', b'n', b' ', b'm'],
        8,
    )) by (compute_only);
    assert(!spec_inch(
        seq![b'5', b' ', b'm', b'^', b'2', b' ', b'i', b'n', b' ', b'i', b'n', b'^', b'2'],
        6,
    )) by (compute_only);
    assert(spec_inch(
        seq![b'5', b' ', b'm', b'^', b'2', b' ', b'i', b'n', b' ', b'i', b'n', b'^', b'2'],
        9,
    )) by (compute_only);
    assert(!spec_inch(seq![b'5', b' ', b'm', b'i', b'n'], 3)) by (compute_only);
    assert(!spec_inch(seq![b'5', b' ', b'i', b'n', b'c', b'h'], 2)) by (compute_only);
    assert(!spec_inch(seq![b'5', b' ', b'I', b'n'], 2)) by (compute_only);
}

/// SU-2, in values, for each sign that the examples above leave out. Added after
/// the mutation pass of 2026-12-26, which found that they could be forgotten.
pub proof fn lemma_su2_inches_by_every_sign()
    ensures
// `5. in to m`: behind a full stop.

        spec_inch(seq![b'5', b'.', b' ', b'i', b'n', b' ', b't', b'o', b' ', b'm'], 3),
        // `3 + in`, `3 - in` and `(in)`: nothing before it to convert.
        spec_inch(seq![b'3', b' ', b'+', b' ', b'i', b'n'], 4),
        spec_inch(seq![b'3', b' ', b'-', b' ', b'i', b'n'], 4),
        spec_inch(seq![b'(', b'i', b'n', b')'], 1),
        // `(1 in in)`: the second is a target before the bracket too.
        !spec_inch(seq![b'(', b'1', b' ', b'i', b'n', b' ', b'i', b'n', b')'], 3),
        // `5 in _`, `5 in K` and `5 in °`: each is a letter, and so a target.
        !spec_inch(seq![b'5', b' ', b'i', b'n', b' ', b'_'], 2),
        !spec_inch(seq![b'5', b' ', b'i', b'n', b' ', b'K'], 2),
        !spec_inch(seq![b'5', b' ', b'i', b'n', b' ', 0xc2, 0xb0], 2),
        // Every space is passed over, and a vertical tab is none.
        !spec_inch(seq![b'5', b' ', b'i', b'n', b'\t', b'\n', 0x0c, b'\r', b'm'], 2),
        spec_inch(seq![b'5', b' ', b'i', b'n', 0x0b, b'm'], 2),
        // `5 in .`: a full stop alone is no target.
        spec_inch(seq![b'5', b' ', b'i', b'n', b' ', b'.'], 2),
        // `in2`: with a digit behind it, no word `in`.
        !spec_inch(seq![b'i', b'n', b'2'], 0),
{
    assert(spec_inch(seq![b'5', b'.', b' ', b'i', b'n', b' ', b't', b'o', b' ', b'm'], 3))
        by (compute_only);
    assert(spec_inch(seq![b'3', b' ', b'+', b' ', b'i', b'n'], 4)) by (compute_only);
    assert(spec_inch(seq![b'3', b' ', b'-', b' ', b'i', b'n'], 4)) by (compute_only);
    assert(spec_inch(seq![b'(', b'i', b'n', b')'], 1)) by (compute_only);
    assert(!spec_inch(seq![b'(', b'1', b' ', b'i', b'n', b' ', b'i', b'n', b')'], 3))
        by (compute_only);
    assert(!spec_inch(seq![b'5', b' ', b'i', b'n', b' ', b'_'], 2)) by (compute_only);
    assert(!spec_inch(seq![b'5', b' ', b'i', b'n', b' ', b'K'], 2)) by (compute_only);
    assert(!spec_inch(seq![b'5', b' ', b'i', b'n', b' ', 0xc2, 0xb0], 2)) by (compute_only);
    assert(!spec_inch(seq![b'5', b' ', b'i', b'n', b'\t', b'\n', 0x0c, b'\r', b'm'], 2))
        by (compute_only);
    assert(spec_inch(seq![b'5', b' ', b'i', b'n', 0x0b, b'm'], 2)) by (compute_only);
    assert(spec_inch(seq![b'5', b' ', b'i', b'n', b' ', b'.'], 2)) by (compute_only);
    assert(!spec_inch(seq![b'i', b'n', b'2'], 0)) by (compute_only);
}

/// SU-3, in values.
pub proof fn lemma_su3_fluid_ounces_by_example()
    ensures
// `5 fl oz`, and `5fl  oz` with two spaces.

        spec_ounce(seq![b'5', b' ', b'f', b'l', b' ', b'o', b'z'], 2) == Some(7int),
        spec_ounce(seq![b'5', b'f', b'l', b' ', b' ', b'o', b'z'], 1) == Some(7int),
        // `5 floz`, `5 fl/oz`, `5 afl oz` and `5 fl ozs`.
        spec_ounce(seq![b'5', b' ', b'f', b'l', b'o', b'z'], 2) is None,
        spec_ounce(seq![b'5', b' ', b'f', b'l', b'/', b'o', b'z'], 2) is None,
        spec_ounce(seq![b'5', b' ', b'a', b'f', b'l', b' ', b'o', b'z'], 3) is None,
        spec_ounce(seq![b'5', b' ', b'f', b'l', b' ', b'o', b'z', b's'], 2) is None,
{
    assert(spec_ounce(seq![b'5', b' ', b'f', b'l', b' ', b'o', b'z'], 2) == Some(7int))
        by (compute_only);
    assert(spec_ounce(seq![b'5', b'f', b'l', b' ', b' ', b'o', b'z'], 1) == Some(7int))
        by (compute_only);
    assert(spec_ounce(seq![b'5', b' ', b'f', b'l', b'o', b'z'], 2) is None) by (compute_only);
    assert(spec_ounce(seq![b'5', b' ', b'f', b'l', b'/', b'o', b'z'], 2) is None) by (compute_only);
    assert(spec_ounce(seq![b'5', b' ', b'a', b'f', b'l', b' ', b'o', b'z'], 3) is None)
        by (compute_only);
    assert(spec_ounce(seq![b'5', b' ', b'f', b'l', b' ', b'o', b'z', b's'], 2) is None)
        by (compute_only);
}

/// SU-4, in values: the edits of `5fl oz to in` are both and no fewer.
pub proof fn lemma_su4_edits_by_example()
    ensures
        ({
            let text = seq![b'5', b'f', b'l', b' ', b'o', b'z', b' ', b't', b'o', b' ', b'i', b'n'];
            let ounce = Edit { start: 1, end: 6, put: Put::FluidOunce };
            let inch = Edit { start: 10, end: 12, put: Put::Inch };
            &&& spec_edits(text, seq![ounce, inch])
            &&& !spec_edits(text, seq![ounce])
            &&& !spec_edits(text, seq![inch])
            &&& !spec_edits(text, seq![inch, ounce])
        }),
{
    hide(spec_inch);
    hide(spec_ounce);
    let ounce = Edit { start: 1, end: 6, put: Put::FluidOunce };
    let inch = Edit { start: 10, end: 12, put: Put::Inch };
    let text = spec_su4_text();
    assert(seq![b'5', b'f', b'l', b' ', b'o', b'z', b' ', b't', b'o', b' ', b'i', b'n'] =~= text)
        by {
        reveal(spec_su4_text);
    }
    lemma_su4_values();
    assert forall|at: int| spec_inch(text, at) implies at == 10 by {
        lemma_starts_within(text, at);
    }
    assert forall|at: int| (#[trigger] spec_ounce(text, at)) is Some implies at == 1 by {
        lemma_starts_within(text, at);
    }
    let both = seq![ounce, inch];
    assert(spec_edits(text, both));
    let turned = seq![inch, ounce];
    assert(turned[0].end > turned[1].start);
}

/// SU-5, in values.
pub proof fn lemma_su5_asked_by_example()
    ensures
// `5 m to kg`.

        spec_asked(seq![b'5', b' ', b'm', b' ', b't', b'o', b' ', b'k', b'g']) == (
            3int,
            Some(7int),
        ),
        // `5 in to m` and `5in in m`.
        spec_asked(seq![b'5', b' ', b'i', b'n', b' ', b't', b'o', b' ', b'm']) == (
            4int,
            Some(8int),
        ),
        spec_asked(seq![b'5', b'i', b'n', b' ', b'i', b'n', b' ', b'm']) == (3int, Some(7int)),
        // `3/8 in %` and `(5) in (m)`.
        spec_asked(seq![b'3', b'/', b'8', b' ', b'i', b'n', b' ', b'%']) == (3int, Some(7int)),
        spec_asked(seq![b'(', b'5', b')', b' ', b'i', b'n', b' ', b'(', b'm', b')']) == (
            3int,
            Some(7int),
        ),
        // `5 in in`: the target is the inch. `5 per in`: no conversion.
        spec_asked(seq![b'5', b' ', b'i', b'n', b' ', b'i', b'n']) == (1int, Some(5int)),
        spec_asked(seq![b'5', b' ', b'p', b'e', b'r', b' ', b'i', b'n']) == (8int, None::<int>),
        // `5 m to g to kg`: the last one splits.
        spec_asked(
            seq![
                b'5',
                b' ',
                b'm',
                b' ',
                b't',
                b'o',
                b' ',
                b'g',
                b' ',
                b't',
                b'o',
                b' ',
                b'k',
                b'g',
            ],
        ) == (8int, Some(12int)),
        // `5 m to` and `5 m to `: nothing of the target yet.
        spec_asked(seq![b'5', b' ', b'm', b' ', b't', b'o']) == (3int, Some(6int)),
        spec_asked(seq![b'5', b' ', b'm', b' ', b't', b'o', b' ']) == (3int, Some(7int)),
        // `5 in `, `to m` and an empty text: no conversion.
        spec_asked(seq![b'5', b' ', b'i', b'n', b' ']) == (4int, None::<int>),
        spec_asked(seq![b't', b'o', b' ', b'm']) == (4int, None::<int>),
        spec_asked(Seq::<u8>::empty()) == (0int, None::<int>),
{
    assert(spec_asked(seq![b'5', b' ', b'm', b' ', b't', b'o', b' ', b'k', b'g']) == (
        3int,
        Some(7int),
    )) by (compute_only);
    assert(spec_asked(seq![b'5', b' ', b'i', b'n', b' ', b't', b'o', b' ', b'm']) == (
        4int,
        Some(8int),
    )) by (compute_only);
    assert(spec_asked(seq![b'5', b'i', b'n', b' ', b'i', b'n', b' ', b'm']) == (3int, Some(7int)))
        by (compute_only);
    assert(spec_asked(seq![b'3', b'/', b'8', b' ', b'i', b'n', b' ', b'%']) == (3int, Some(7int)))
        by (compute_only);
    assert(spec_asked(seq![b'(', b'5', b')', b' ', b'i', b'n', b' ', b'(', b'm', b')']) == (
        3int,
        Some(7int),
    )) by (compute_only);
    assert(spec_asked(seq![b'5', b' ', b'i', b'n', b' ', b'i', b'n']) == (1int, Some(5int)))
        by (compute_only);
    assert(spec_asked(seq![b'5', b' ', b'p', b'e', b'r', b' ', b'i', b'n']) == (8int, None::<int>))
        by (compute_only);
    assert(spec_asked(
        seq![b'5', b' ', b'm', b' ', b't', b'o', b' ', b'g', b' ', b't', b'o', b' ', b'k', b'g'],
    ) == (8int, Some(12int))) by (compute_only);
    assert(spec_asked(seq![b'5', b' ', b'm', b' ', b't', b'o']) == (3int, Some(6int)))
        by (compute_only);
    assert(spec_asked(seq![b'5', b' ', b'm', b' ', b't', b'o', b' ']) == (3int, Some(7int)))
        by (compute_only);
    assert(spec_asked(seq![b'5', b' ', b'i', b'n', b' ']) == (4int, None::<int>)) by (compute_only);
    assert(spec_asked(seq![b't', b'o', b' ', b'm']) == (4int, None::<int>)) by (compute_only);
    assert(spec_asked(Seq::<u8>::empty()) == (0int, None::<int>)) by (compute_only);
}

/// SU-6. In UTF-8, an end of the text or a place beside a byte of ASCII is
/// where a character starts or the text ends, so the shell may cut there.
pub proof fn lemma_su6_an_edge_cuts_no_character(text: Seq<u8>, at: int)
    requires
        valid_utf8(text),
        spec_edge(text, at),
    ensures
        is_char_boundary(text, at),
{
    is_char_boundary_start_end_of_seq(text);
    if 0 < at < text.len() {
        if text[at] < 0x80u8 {
            is_char_boundary_iff_not_is_continuation_byte(text, at);
        } else {
            is_char_boundary_iff_not_is_continuation_byte(text, at - 1);
            lemma_a_character_starts_behind_ascii(text, at - 1);
        }
    }
}

} // verus!
