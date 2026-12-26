// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Which emoji what is typed finds, by their short codes and names, and in
//! which order (D517): those that hold it in one piece as every list has them
//! (D551), and behind them those that it finds with letters left out or with
//! one slip of the finger.
//!
//! Component 183 of [verification.md](../../../docs/verification.md),
//! properties ES-1 to ES-8. The shell gives the texts case-folded, with a space
//! for each `_` or inner `-`, and in the order that equals are to keep.
use vstd::prelude::*;

use crate::keys::Named;
#[cfg(verus_only)]
use crate::keys::{separates_by, spec_has_piece, spec_named, spec_separates};

verus! {

/// An entry that is found.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Match {
    /// Its index.
    pub entry: usize,
    /// Whether it is so near to what is typed that `enter` may take it though
    /// nobody chose it (ES-7).
    pub near: bool,
}

/// ES-2. Whether letters may be left out of `query`: it has three or more, and
/// not all of them are the same.
pub open spec fn spec_scatters(query: Seq<u32>) -> bool {
    query.len() >= 3 && exists|k: int| 0 < k < query.len() && #[trigger] query[k] != query[0]
}

/// Whether a word of `text` starts at place `p` (KT-23).
pub open spec fn spec_starts_word(text: Seq<u32>, p: int) -> bool {
    0 <= p < text.len() && (p == 0 || spec_separates(text[p - 1]))
}

/// The first place in `text` from `from` on where `c` stands, and its length
/// where there is none.
pub open spec fn spec_next(text: Seq<u32>, c: u32, from: int) -> int
    decreases text.len() - from,
{
    if from >= text.len() {
        text.len() as int
    } else if text[from] == c {
        from
    } else {
        spec_next(text, c, from + 1)
    }
}

/// The place of the last of the first `count` letters of `query`, where the
/// first stands at `p` and each other one as early as it can.
pub open spec fn spec_end(query: Seq<u32>, text: Seq<u32>, p: int, count: int) -> int
    decreases count,
{
    if count <= 1 {
        p
    } else {
        spec_next(text, query[count - 1], spec_end(query, text, p, count - 1) + 1)
    }
}

/// ES-3. How many code points of `text` the letters of `query` take in their
/// order when the first stands at `p`, the fewest; 0 where they are not there.
pub open spec fn spec_taken(query: Seq<u32>, text: Seq<u32>, p: int) -> int {
    let end = spec_end(query, text, p, query.len() as int);
    if text[p] == query[0] && end < text.len() {
        end - p + 1
    } else {
        0
    }
}

/// ES-3. The fewest that they take from the start of a word, among those that
/// start before `upto`; 0 where they are not there.
pub open spec fn spec_least(query: Seq<u32>, text: Seq<u32>, upto: int) -> int
    decreases upto,
{
    if upto <= 0 {
        0
    } else {
        let before = spec_least(query, text, upto - 1);
        let here = if spec_starts_word(text, upto - 1) {
            spec_taken(query, text, upto - 1)
        } else {
            0
        };
        if here > 0 && (before == 0 || here < before) {
            here
        } else {
            before
        }
    }
}

/// ES-4. A wrong letter: the piece of `text` from `p` on is `query` but for the
/// letter `i`, which is not the first and stands for one of the same word.
pub open spec fn spec_wrong(query: Seq<u32>, text: Seq<u32>, p: int, i: int) -> bool {
    &&& 0 < i < query.len()
    &&& p + query.len() <= text.len()
    &&& !spec_separates(text[p + i])
    &&& forall|k: int| 0 <= k < query.len() && k != i ==> #[trigger] query[k] == text[p + k]
}

/// ES-4. Two switched letters: the piece is `query` but for `i` and the one
/// behind it, each of which stands in the other's place.
pub open spec fn spec_switched(query: Seq<u32>, text: Seq<u32>, p: int, i: int) -> bool {
    &&& 0 <= i < query.len() - 1
    &&& p + query.len() <= text.len()
    &&& query[i] == text[p + i + 1]
    &&& query[i + 1] == text[p + i]
    &&& forall|k: int|
        0 <= k < query.len() && k != i && k != i + 1 ==> #[trigger] query[k] == text[p + k]
}

/// ES-4. A letter too many: the piece is `query` without the letter `i`, which
/// is not the first.
pub open spec fn spec_extra(query: Seq<u32>, text: Seq<u32>, p: int, i: int) -> bool {
    &&& 0 < i < query.len()
    &&& p + query.len() - 1 <= text.len()
    &&& forall|k: int| 0 <= k < i ==> #[trigger] query[k] == text[p + k]
    &&& forall|k: int| i < k < query.len() ==> #[trigger] query[k] == text[p + k - 1]
}

/// ES-4. Whether a piece as long as `query` from `p` on is one slip from it.
pub open spec fn spec_slip_as_long(query: Seq<u32>, text: Seq<u32>, p: int) -> bool {
    exists|i: int|
        #![trigger spec_wrong(query, text, p, i)]
        #![trigger spec_switched(query, text, p, i)]
        spec_wrong(query, text, p, i) || spec_switched(query, text, p, i)
}

/// ES-4. Whether a piece one shorter from `p` on is one slip from it.
pub open spec fn spec_slip_shorter(query: Seq<u32>, text: Seq<u32>, p: int) -> bool {
    exists|i: int| spec_extra(query, text, p, i)
}

/// ES-4. Whether all of `text` is one slip from `query`.
pub open spec fn spec_slip_whole(query: Seq<u32>, text: Seq<u32>) -> bool {
    ||| text.len() == query.len() && spec_slip_as_long(query, text, 0)
    ||| text.len() == query.len() - 1 && spec_slip_shorter(query, text, 0)
}

/// ES-4. Whether something in `text` that starts as a word does is one slip
/// from `query`.
pub open spec fn spec_slip_word(query: Seq<u32>, text: Seq<u32>) -> bool {
    exists|p: int| #[trigger]
        spec_starts_word(text, p) && (spec_slip_as_long(query, text, p) || spec_slip_shorter(
            query,
            text,
            p,
        ))
}

/// ES-5. How an entry that has the query in no piece fits it, by its step from
/// 9, the best, to 16, and 17 where it does not.
pub open spec fn spec_loose_step(query: Seq<u32>, name: Seq<u32>, other: Seq<u32>) -> int {
    let most = 2 * query.len();
    let in_name = spec_least(query, name, name.len() as int);
    let in_other = spec_least(query, other, other.len() as int);
    let slips = query.len() >= 4;
    if !spec_scatters(query) {
        17
    } else if name.len() > 0 && 0 < spec_taken(query, name, 0) <= query.len() + 2 {
        9
    } else if slips && spec_slip_whole(query, name) {
        10
    } else if 0 < in_name <= most {
        11
    } else if slips && spec_slip_word(query, name) {
        12
    } else if 0 < in_other <= most {
        13
    } else if slips && spec_slip_word(query, other) {
        14
    } else if in_name > 0 {
        15
    } else if in_other > 0 {
        16
    } else {
        17
    }
}

/// ES-1 and ES-5. The step of an entry, from 1, the best, to 16, and 17 where
/// it does not fit: the first eight are KT-27's.
pub open spec fn spec_step(query: Seq<u32>, name: Seq<u32>, other: Seq<u32>) -> int {
    let whole = crate::keys::spec_step(query, name, other);
    if whole <= 8 {
        whole
    } else {
        spec_loose_step(query, name, other)
    }
}

/// ES-7. Whether an entry is near what is typed: it is in one of the first nine
/// steps.
pub open spec fn spec_near(query: Seq<u32>, name: Seq<u32>, other: Seq<u32>) -> bool {
    spec_step(query, name, other) <= 9
}

/// ES-6. How far the letters stand apart in the text an entry has its step by,
/// where the step is one of letters left out behind the near ones, and 0 in the
/// others.
pub open spec fn spec_spread(query: Seq<u32>, name: Seq<u32>, other: Seq<u32>) -> int {
    let step = spec_step(query, name, other);
    if step == 11 || step == 15 {
        spec_least(query, name, name.len() as int)
    } else if step == 13 || step == 16 {
        spec_least(query, other, other.len() as int)
    } else {
        0
    }
}

/// ES-5. Whether the entry `i` is listed. The near ones always are, those in
/// steps 10 to 14 while no entry has the query in one piece, and those in the
/// last two while no entry is in a better one.
pub open spec fn spec_listed(query: Seq<u32>, texts: Seq<(Seq<u32>, Seq<u32>)>, i: int) -> bool {
    &&& 0 <= i < texts.len()
    &&& {
        ||| spec_near(query, texts[i].0, texts[i].1)
        ||| spec_step(query, texts[i].0, texts[i].1) <= 14 && forall|j: int|
            0 <= j < texts.len() ==> spec_step(query, (#[trigger] texts[j]).0, texts[j].1) > 8
        ||| spec_step(query, texts[i].0, texts[i].1) <= 16 && forall|j: int|
            0 <= j < texts.len() ==> spec_step(query, (#[trigger] texts[j]).0, texts[j].1) > 14
    }
}

/// ES-6. Whether the entry `i` stands before the entry `j`: by the step, then
/// by the smaller spread, then by the lower index.
pub open spec fn spec_before(
    query: Seq<u32>,
    texts: Seq<(Seq<u32>, Seq<u32>)>,
    i: int,
    j: int,
) -> bool {
    let (one, other) = (texts[i], texts[j]);
    let (a, b) = (spec_step(query, one.0, one.1), spec_step(query, other.0, other.1));
    let (c, d) = (spec_spread(query, one.0, one.1), spec_spread(query, other.0, other.1));
    a < b || a == b && (c < d || c == d && i < j)
}

/// ES-5 to ES-7. Whether `found` is the answer: it holds exactly the entries
/// that are listed, each once and before those that it stands before, and says
/// of each whether it is near.
pub open spec fn spec_found(
    query: Seq<u32>,
    texts: Seq<(Seq<u32>, Seq<u32>)>,
    found: Seq<Match>,
) -> bool {
    &&& forall|i: int|
        (exists|a: int| 0 <= a < found.len() && (#[trigger] found[a]).entry == i)
            <==> #[trigger] spec_listed(query, texts, i)
    &&& forall|a: int, b: int|
        0 <= a < b < found.len() ==> spec_before(
            query,
            texts,
            (#[trigger] found[a]).entry as int,
            (#[trigger] found[b]).entry as int,
        )
    &&& forall|a: int|
        0 <= a < found.len() ==> ((#[trigger] found[a]).near <==> spec_near(
            query,
            texts[found[a].entry as int].0,
            texts[found[a].entry as int].1,
        ))
}

/// ES-3 in other words: whether the letters of `query` stand in `text` in their
/// order, the first at `p`, over no more than `most` code points. `at` says
/// where each stands.
pub open spec fn spec_placed(
    query: Seq<u32>,
    text: Seq<u32>,
    p: int,
    most: int,
    at: Seq<int>,
) -> bool {
    &&& at.len() == query.len()
    &&& at[0] == p
    &&& at.last() - p < most
    &&& forall|k: int|
        0 <= k < at.len() ==> 0 <= #[trigger] at[k] < text.len() && text[at[k]] == query[k]
    &&& forall|k: int, l: int| 0 <= k < l < at.len() ==> #[trigger] at[k] < #[trigger] at[l]
}

/// ES-3 in other words: whether there are such places.
pub open spec fn spec_stand_within(query: Seq<u32>, text: Seq<u32>, p: int, most: int) -> bool {
    exists|at: Seq<int>| spec_placed(query, text, p, most, at)
}

/// What the entries that `query` finds are, the best first. `query` and the
/// texts are case-folded code points; an entry has a name and another text
/// that finds it too.
///
/// - ES-1: an entry that has the query in one piece is found as every list
///   finds it (KT-23, KT-27), before all others.
/// - ES-2: letters are left out of nothing shorter than three letters, or of
///   one letter alone, and no slip is forgiven in fewer than four.
/// - ES-3: with letters left out, the first stands where a word starts, and
///   what counts is over how few code points they stand.
/// - ES-4: a slip is a wrong letter, a letter too many or two switched, in a
///   piece that starts where a word does. The first letter is right or
///   switched with the second.
/// - ES-5: behind the pieces, the best first: the letters from the name's first
///   on, with at most two others between; a name that is one slip away; the
///   letters in the name over at most twice their number; a word of the name
///   one slip away; the same two of the other text; the letters over more, in
///   the name and then in the other text. All but the first of these are
///   listed only where nothing has the query in one piece, and the last two
///   only where nothing has a better step.
/// - ES-6: near ones are equals; of others with letters left out those come
///   first whose letters take fewer code points; and then the index decides.
/// - ES-7: `near` are the pieces and the first of these.
/// - ES-8: no precondition and no panic.
pub fn emoji_found(query: &[u32], entries: &[Named]) -> (found: Vec<Match>)
    ensures
        spec_found(query@, spec_named(entries@), found@),
        // ES-5. Entries, each once.
        forall|a: int| 0 <= a < found@.len() ==> (#[trigger] found@[a]).entry < entries@.len(),
        forall|a: int, b: int|
            0 <= a < b < found@.len() ==> (#[trigger] found@[a]).entry != (
            #[trigger] found@[b]).entry,
        // ES-5 and ES-7. Those that are near stand first.
        forall|a: int, b: int|
            0 <= a < b < found@.len() && (#[trigger] found@[b]).near ==> (
            #[trigger] found@[a]).near,
        // ES-5 and ES-7. Beside a piece there are only near ones.
        (exists|j: int|
            0 <= j < entries@.len() && spec_step(
                query@,
                (#[trigger] entries@[j]).name@,
                entries@[j].other@,
            ) <= 8) ==> forall|a: int| 0 <= a < found@.len() ==> (#[trigger] found@[a]).near,
{
    Vec::new()
}

/// ES-3 in other words: the letters take at most `most` code points from `p` on
/// exactly when there are places for them in their order, the first at `p`,
/// that lie within as many.
pub proof fn lemma_es3_in_other_words(query: Seq<u32>, text: Seq<u32>, p: int, most: int)
    requires
        query.len() > 0,
        0 <= p < text.len(),
    ensures
        0 < spec_taken(query, text, p) <= most <==> spec_stand_within(query, text, p, most),
{
}

/// ES-1 and ES-7 in other words: an entry is near exactly when one of its texts
/// has the query in one piece, or its name has all the letters in their order
/// from its first on, with at most two others between them, and letters may be
/// left out. A piece has a better step than all else.
pub proof fn lemma_es7_in_other_words(query: Seq<u32>, name: Seq<u32>, other: Seq<u32>)
    requires
        query.len() > 0,
    ensures
        spec_step(query, name, other) <= 8 <==> spec_has_piece(query, name) || spec_has_piece(
            query,
            other,
        ),
        spec_near(query, name, other) <==> {
            ||| spec_has_piece(query, name)
            ||| spec_has_piece(query, other)
            ||| spec_scatters(query) && name.len() > 0 && spec_stand_within(
                query,
                name,
                0,
                query.len() as int + 2,
            )
        },
{
}

/// ES-6. The query and the texts leave one answer.
pub proof fn lemma_es6_the_answer_is_the_only_one(
    query: Seq<u32>,
    texts: Seq<(Seq<u32>, Seq<u32>)>,
    one: Seq<Match>,
    other: Seq<Match>,
)
    requires
        texts.len() <= usize::MAX,
        spec_found(query, texts, one),
        spec_found(query, texts, other),
    ensures
        one == other,
{
}

/// [`spec_least`] with numbers for characters, to compute with.
spec fn least_by(query: Seq<u32>, text: Seq<u32>, upto: int) -> int
    decreases upto,
{
    if upto <= 0 {
        0
    } else {
        let before = least_by(query, text, upto - 1);
        let here = if upto == 1 || separates_by(text[upto - 2]) {
            spec_taken(query, text, upto - 1)
        } else {
            0
        };
        if here > 0 && (before == 0 || here < before) {
            here
        } else {
            before
        }
    }
}

/// ES-3 in values: how many code points the letters take from the start of a
/// word. `tda` takes four in "tada" and none in "birthday", where no word
/// starts so; `eye` takes three in "my eyes" though the first word has it
/// not; and `abc` takes three in "axxbc abc", the fewer of two.
pub proof fn lemma_es3_in_values()
    ensures
        spec_least(seq![116u32, 100, 97], seq![116u32, 97, 100, 97], 4) == 4,
        spec_least(seq![116u32, 100, 97], seq![98u32, 105, 114, 116, 104, 100, 97, 121], 8) == 0,
        spec_least(seq![101u32, 121, 101], seq![109u32, 121, 32, 101, 121, 101, 115], 7) == 3,
        spec_least(seq![97u32, 98, 99], seq![97u32, 120, 120, 98, 99, 32, 97, 98, 99], 9) == 3,
{
}

/// ES-4 in values: `abcd` is one slip from "abxd", "abdc", "bacd" and "abd",
/// and from none of "xbcd", whose first letter is another, "ab d", which has a
/// space there, "axcx", which takes two, and "abcde" as a whole.
pub proof fn lemma_es4_in_values()
    ensures
        ({
            let typed = seq![97u32, 98, 99, 100];
            &&& spec_slip_whole(typed, seq![97u32, 98, 120, 100])
            &&& spec_slip_whole(typed, seq![97u32, 98, 100, 99])
            &&& spec_slip_whole(typed, seq![98u32, 97, 99, 100])
            &&& spec_slip_whole(typed, seq![97u32, 98, 100])
            &&& !spec_slip_whole(typed, seq![120u32, 98, 99, 100])
            &&& !spec_slip_whole(typed, seq![97u32, 98, 32, 100])
            &&& !spec_slip_whole(typed, seq![97u32, 120, 99, 120])
            &&& !spec_slip_whole(typed, seq![97u32, 98, 99, 100, 101])
        }),
{
}

/// ES-2 and ES-5 in values: `abcd` over an entry for each step from 9 on, and
/// two that it does not find; and what is typed too short, or of one letter.
pub proof fn lemma_es5_in_values()
    ensures
        ({
            let typed = seq![97u32, 98, 99, 100];
            let none = Seq::<u32>::empty();
            let within = seq![122u32, 32, 97, 120, 98, 120, 99, 120, 100];
            let far = seq![97u32, 120, 120, 120, 120, 120, 98, 99, 100];
            let slipped = seq![97u32, 98, 100, 99, 122];
            &&& spec_loose_step(typed, seq![97u32, 120, 98, 99, 120, 100], none) == 9
            &&& spec_loose_step(typed, seq![97u32, 98, 100, 99], none) == 10
            &&& spec_loose_step(typed, within, none) == 11
            &&& spec_loose_step(typed, slipped, none) == 12
            &&& spec_loose_step(typed, none, within) == 13
            &&& spec_loose_step(typed, none, slipped) == 14
            &&& spec_loose_step(typed, far, none) == 15
            &&& spec_loose_step(typed, none, far) == 16
            &&& spec_loose_step(typed, seq![122u32, 97, 120, 98, 99, 100], none) == 17
            &&& spec_loose_step(typed, seq![120u32, 98, 99, 100], none) == 17
        }),
        // Two letters, one letter three times, and a slip in three letters.
        spec_loose_step(seq![97u32, 98], seq![97u32, 120, 98], Seq::empty()) == 17,
        spec_loose_step(seq![112u32, 112, 112], seq![112u32, 101, 112, 112], Seq::empty()) == 17,
        spec_loose_step(seq![97u32, 98, 99], seq![97u32, 99, 98], Seq::empty()) == 17,
{
}

} // verus!
