// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Message search: which messages a query finds, which results are kept,
//! what is highlighted and which part of a long message is shown (D360,
//! D361).
//!
//! Component 103 of [verification.md](../../../docs/verification.md),
//! properties MS-1 to MS-21.
//!
//! [`message_found`] decides over one message at a time, so that the shell
//! never holds a whole account's messages for it. The query is split into
//! words at spaces and tabs, and a message is found when there is a word and
//! every word finds it: a word that begins with `from:` or `has:` is a filter
//! and finds a message by its marks, any other word by standing in its text.
//! The shell folds the case of the query, the texts and the marks, turns
//! every other white space of Unicode into a space, and passes them as code
//! points (EX-3).
//!
//! [`hit_put`] keeps the newest results, [`text_spans`] says what to
//! highlight of a message found and [`excerpt`] which part of a long one to
//! show. [`standing_edit`] says which edit of a message is searched, and
//! [`loads_on`] whether a search asks the homeserver for one more page of a
//! room's older messages.
//!
//! The messages are looked up in an index before they are decided over
//! (D890): [`lookups`] names what every message a query finds must hold, and
//! [`reads_senders`] says whether the query asks who sent a message at all.
//!
//! What a query says of where and when to look is read first (D892):
//! [`narrowing`] takes it out of the query, [`place_wanted`] and
//! [`message_wanted`] decide by it. The answers of several accounts become
//! one list with [`joined`], [`found_by`] and [`found_together`].
use vstd::prelude::*;
use vstd::slice::slice_subrange;

mod joined;
mod lookups;
mod narrowing;

pub use joined::{Joined, Tally, Total, found_by, found_together, joined};
pub use lookups::{lookups, reads_senders};
#[cfg(verus_only)]
pub use narrowing::spec_within;
pub use narrowing::{
    Day, Narrowing, Period, Place, Stretch, message_wanted, narrowing, place_wanted,
};

verus! {

/// MS-2. Whether a code point stands between words: a space, `U+0020`, or a
/// tab, `U+0009`. No other code point does.
pub closed spec fn spec_between_words(code: u32) -> bool {
    code == 0x20 || code == 0x09
}

/// MS-2. Whether a word of the query stands from place `start` up to and
/// without place `end`: at least one code point, none of them between words,
/// and none that belongs to the word right before it or right after it.
pub closed spec fn spec_word_at(query: Seq<u32>, start: int, end: int) -> bool {
    &&& 0 <= start < end <= query.len()
    &&& forall|k: int| start <= k < end ==> !spec_between_words(#[trigger] query[k])
    &&& start == 0 || spec_between_words(query[start - 1])
    &&& end == query.len() || spec_between_words(query[end])
}

/// MS-3. Whether a text begins with the whole of `beginning`.
pub closed spec fn spec_begins_with(text: Seq<u32>, beginning: Seq<u32>) -> bool {
    beginning.len() <= text.len() && text.subrange(0, beginning.len() as int) == beginning
}

/// MS-3. Whether a word is a filter: it begins with `from:` or with `has:`.
pub closed spec fn spec_filter(word: Seq<u32>) -> bool {
    ||| spec_begins_with(word, seq![0x66u32, 0x72u32, 0x6fu32, 0x6du32, 0x3au32])
    ||| spec_begins_with(word, seq![0x68u32, 0x61u32, 0x73u32, 0x3au32])
}

/// MS-4 and MS-6. Whether the word stands in the text from place `at` on, as
/// one unbroken run.
pub closed spec fn spec_stands_at(text: Seq<u32>, word: Seq<u32>, at: int) -> bool {
    0 <= at && at + word.len() <= text.len() && text.subrange(at, at + word.len()) == word
}

/// MS-3 and MS-4. Whether a word finds a message with this text and these
/// marks: a filter by a mark that begins with it, any other word by standing
/// in the text.
pub closed spec fn spec_finds(word: Seq<u32>, text: Seq<u32>, marks: Seq<Seq<u32>>) -> bool {
    if spec_filter(word) {
        exists|m: int| 0 <= m < marks.len() && spec_begins_with(#[trigger] marks[m], word)
    } else {
        exists|at: int| spec_stands_at(text, word, at)
    }
}

/// MS-1. Whether a query finds a message with this text and these marks: it
/// has a word, and every word of it finds the message.
pub closed spec fn spec_found(query: Seq<u32>, text: Seq<u32>, marks: Seq<Seq<u32>>) -> bool {
    &&& exists|start: int, end: int| #[trigger] spec_word_at(query, start, end)
    &&& forall|start: int, end: int| #[trigger]
        spec_word_at(query, start, end) ==> spec_finds(query.subrange(start, end), text, marks)
}

/// MS-3. A message's marks, each as its code points.
pub closed spec fn spec_marks(marks: Seq<Vec<u32>>) -> Seq<Seq<u32>> {
    Seq::new(marks.len(), |m: int| marks[m]@)
}

/// MS-5. Where a hit of this time goes in a list: right after the last hit
/// that is not older than it, and at the front when every one is older.
pub closed spec fn spec_place(hits: Seq<Hit>, time: u64) -> int
    decreases hits.len(),
{
    if hits.len() == 0 {
        0
    } else if hits.last().time >= time {
        hits.len() as int
    } else {
        spec_place(hits.drop_last(), time)
    }
}

/// MS-5. The list with the hit in its place, however long it gets.
pub closed spec fn spec_put(hits: Seq<Hit>, hit: Hit) -> Seq<Hit> {
    hits.insert(spec_place(hits, hit.time), hit)
}

/// MS-5. The first `limit` hits of a list, or all of a shorter one.
pub closed spec fn spec_first(hits: Seq<Hit>, limit: nat) -> Seq<Hit> {
    if hits.len() <= limit {
        hits
    } else {
        hits.subrange(0, limit as int)
    }
}

/// MS-5. Whether a list has its newest hit first, and every hit before all
/// that are older.
pub closed spec fn spec_newest_first(hits: Seq<Hit>) -> bool {
    forall|j: int, k: int|
        0 <= j < k < hits.len() ==> (#[trigger] hits[j]).time >= (#[trigger] hits[k]).time
}

/// MS-6. Whether the text's place `at` is highlighted: some word of the query
/// that is no filter stands in the text over it.
pub closed spec fn spec_highlighted(query: Seq<u32>, text: Seq<u32>, at: int) -> bool {
    exists|start: int, end: int, from: int|
        {
            &&& #[trigger] spec_word_at(query, start, end)
            &&& !spec_filter(query.subrange(start, end))
            &&& #[trigger] spec_stands_at(text, query.subrange(start, end), from)
            &&& from <= at < from + (end - start)
        }
}

/// MS-6. Whether a place is in one of the spans.
pub closed spec fn spec_in_spans(spans: Seq<Span>, at: int) -> bool {
    exists|k: int| 0 <= k < spans.len() && (#[trigger] spans[k]).start <= at < spans[k].end
}

/// MS-6 and MS-7. Whether `spans` is what to highlight of a text under a
/// query: spans with something in them, in rising order with a place between
/// each and the next, over exactly the places that are highlighted.
pub closed spec fn spec_spans(query: Seq<u32>, text: Seq<u32>, spans: Seq<Span>) -> bool {
    &&& forall|k: int|
        0 <= k < spans.len() ==> (#[trigger] spans[k]).start < spans[k].end <= text.len()
    &&& forall|j: int, k: int|
        0 <= j < k < spans.len() ==> (#[trigger] spans[j]).end < (#[trigger] spans[k]).start
    &&& forall|at: int|
        #![trigger spec_highlighted(query, text, at)]
        #![trigger spec_in_spans(spans, at)]
        spec_highlighted(query, text, at) <==> spec_in_spans(spans, at)
}

/// MS-8. Where the part shown of a text begins: at the text's start when the
/// whole text fits or there is no span; otherwise a quarter of the width,
/// rounded down, before the span's start, moved into the text where it would
/// begin before the text's start or end after its end.
pub closed spec fn spec_excerpt_start(len: int, first: Option<Span>, width: int) -> int {
    match first {
        Some(span) if len > width => {
            let wanted = span.start - width / 4;
            if wanted < 0 {
                0
            } else if wanted > len - width {
                len - width
            } else {
                wanted
            }
        },
        _ => 0,
    }
}

/// MS-9. The edit that stands: the last one, when it is valid and none that
/// stands among those before it is later; otherwise the one that stands among
/// those before it.
pub closed spec fn spec_standing(edits: Seq<EditSeen>) -> Option<int>
    decreases edits.len(),
{
    if edits.len() == 0 {
        None
    } else {
        let before = spec_standing(edits.drop_last());
        let last = edits.len() - 1;
        if !edits[last].valid {
            before
        } else if before is Some && edits[before->0].time > edits[last].time {
            before
        } else {
            Some(last)
        }
    }
}

/// MS-10. Whether another page is asked for: nothing new was brought, the
/// room's start was not reached, no page failed, and a page is left.
pub closed spec fn spec_loads_on(
    brought: bool,
    reached_start: bool,
    failed: bool,
    left: u32,
) -> bool {
    !brought && !reached_start && !failed && left > 0
}

/// A message a search found, as the list of results keeps it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Hit {
    /// When the message was sent, as its event says.
    pub time: u64,
    /// Which message it is, by a number the shell gives it. The core reads
    /// nothing from it.
    pub message: u64,
}

/// Places of a text, in code points: from `start` up to and without `end`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Span {
    /// The first place.
    pub start: usize,
    /// The place after the last.
    pub end: usize,
}

/// An edit of a message, as the account holds it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct EditSeen {
    /// Whether the edit may change the message at all, as
    /// [`edit_may_change`](crate::message_index::edit_may_change) decides:
    /// the same sender, the same kind, encrypted if the message is, and an
    /// `m.new_content` that parses as a message.
    pub valid: bool,
    /// When the edit was sent, as its event says.
    pub time: u64,
}

/// Decides whether a query finds a message. `text` is what is searched of the
/// message, `marks` what its filters read, such as `from:` with the sender's
/// name and `has:image`; the case of all three is folded.
///
/// - MS-1: a message is found exactly when the query has at least one word
///   and every word finds the message.
/// - MS-2: a word is a longest run of code points that are neither a space,
///   `U+0020`, nor a tab, `U+0009`.
/// - MS-3: a word that begins with `from:` or `has:` finds a message one of
///   whose marks begins with the whole word, and reads nothing of the text.
/// - MS-4: any other word finds a message whose text holds it as one unbroken
///   run, and does not read the marks.
/// - MS-11: the function has no precondition and never panics.
pub fn message_found(query: &[u32], text: &[u32], marks: &[Vec<u32>]) -> (found: bool)
    ensures
        found == spec_found(query@, text@, spec_marks(marks@)),
        // MS-1. A query of spaces and tabs alone, or of nothing, finds no
        // message.
        (forall|k: int|
            0 <= k < query@.len() ==> (#[trigger] query@[k]) == 0x20 || query@[k] == 0x09)
            ==> !found,
        // MS-3. A query that is one word beginning with `from:` or `has:`
        // finds the messages with a mark made of the word and what follows
        // it, whatever the text.
        ({
            ||| query@.len() >= 5 && query@[0] == 0x66 && query@[1] == 0x72 && query@[2] == 0x6f
                && query@[3] == 0x6d && query@[4] == 0x3a
            ||| query@.len() >= 4 && query@[0] == 0x68 && query@[1] == 0x61 && query@[2] == 0x73
                && query@[3] == 0x3a
        }) && (forall|k: int|
            0 <= k < query@.len() ==> (#[trigger] query@[k]) != 0x20 && query@[k] != 0x09) ==> (
        found <==> exists|m: int, rest: Seq<u32>|
            0 <= m < marks@.len() && (#[trigger] marks@[m])@ == #[trigger] (query@ + rest)),
        // MS-4. A query that is one other word finds the messages whose text
        // is the word with something, or nothing, on either side of it,
        // whatever the marks.
        query@.len() > 0 && !(query@.len() >= 5 && query@[0] == 0x66 && query@[1] == 0x72
            && query@[2] == 0x6f && query@[3] == 0x6d && query@[4] == 0x3a) && !(query@.len() >= 4
            && query@[0] == 0x68 && query@[1] == 0x61 && query@[2] == 0x73 && query@[3] == 0x3a)
            && (forall|k: int|
            0 <= k < query@.len() ==> (#[trigger] query@[k]) != 0x20 && query@[k] != 0x09) ==> (
        found <==> exists|before: Seq<u32>, after: Seq<u32>|
            text@ == #[trigger] (before + query@ + after)),
{
    let found = every_word_finds(query, text, marks);
    proof {
        if forall|k: int|
            0 <= k < query@.len() ==> (#[trigger] query@[k]) == 0x20 || query@[k] == 0x09 {
            lemma_no_word(query@);
        }
        if query@.len() > 0 && forall|k: int|
            0 <= k < query@.len() ==> (#[trigger] query@[k]) != 0x20 && query@[k] != 0x09 {
            lemma_one_word(query@);
            lemma_filter(query@);
            if spec_filter(query@) {
                lemma_filter_finds(query@, text@, marks@);
            } else {
                lemma_text_finds(query@, text@, spec_marks(marks@));
            }
        }
    }
    found
}

/// Whether a code point stands between words.
fn between_words(code: u32) -> (between: bool)
    ensures
        between == spec_between_words(code),
{
    code == 0x20 || code == 0x09
}

/// Where the word that begins at `start` ends.
fn word_end(query: &[u32], start: usize) -> (end: usize)
    requires
        start < query@.len(),
        !spec_between_words(query@[start as int]),
        start == 0 || spec_between_words(query@[start - 1]),
    ensures
        spec_word_at(query@, start as int, end as int),
{
    let mut end = start + 1;
    while end < query.len() && !between_words(query[end])
        invariant
            start < end <= query@.len(),
            forall|k: int| start <= k < end ==> !spec_between_words(#[trigger] query@[k]),
        decreases query@.len() - end,
    {
        end += 1;
    }
    end
}

/// Whether a query has a word and every word of it finds the message.
fn every_word_finds(query: &[u32], text: &[u32], marks: &[Vec<u32>]) -> (found: bool)
    ensures
        found == spec_found(query@, text@, spec_marks(marks@)),
{
    let mut any = false;
    let mut at: usize = 0;
    while at < query.len()
        invariant
            at <= query@.len(),
            at == 0 || at == query@.len() || spec_between_words(query@[at - 1])
                || spec_between_words(query@[at as int]),
            any <==> exists|start: int, end: int| #[trigger]
                spec_word_at(query@, start, end) && start < at,
            forall|start: int, end: int| #[trigger]
                spec_word_at(query@, start, end) && start < at ==> spec_finds(
                    query@.subrange(start, end),
                    text@,
                    spec_marks(marks@),
                ),
        decreases query@.len() - at,
    {
        if between_words(query[at]) {
            at += 1;
        } else {
            let end = word_end(query, at);
            if !finds(slice_subrange(query, at, end), text, marks) {
                return false;
            }
            any = true;
            at = end;
        }
    }
    any
}

/// Whether a word is a filter.
fn is_filter(word: &[u32]) -> (filter: bool)
    ensures
        filter == spec_filter(word@),
{
    proof {
        lemma_filter(word@);
    }
    (word.len() >= 5 && word[0] == 0x66 && word[1] == 0x72 && word[2] == 0x6f && word[3] == 0x6d
        && word[4] == 0x3a) || (word.len() >= 4 && word[0] == 0x68 && word[1] == 0x61 && word[2]
        == 0x73 && word[3] == 0x3a)
}

/// Whether a word finds a message with this text and these marks.
fn finds(word: &[u32], text: &[u32], marks: &[Vec<u32>]) -> (found: bool)
    ensures
        found == spec_finds(word@, text@, spec_marks(marks@)),
{
    if is_filter(word) {
        let mut m: usize = 0;
        while m < marks.len()
            invariant
                m <= marks@.len(),
                spec_filter(word@),
                forall|i: int|
                    0 <= i < m ==> !spec_begins_with(#[trigger] spec_marks(marks@)[i], word@),
            decreases marks@.len() - m,
        {
            let mark = marks[m].as_slice();
            if word.len() <= mark.len() && stands_at(mark, word, 0) {
                assert(spec_begins_with(spec_marks(marks@)[m as int], word@));
                return true;
            }
            m += 1;
        }
        return false;
    }
    let mut at: usize = 0;
    while at <= text.len() && word.len() <= text.len() - at
        invariant
            at <= text@.len() + 1,
            text@.len() == text.len(),
            !spec_filter(word@),
            forall|i: int| 0 <= i < at ==> !spec_stands_at(text@, word@, i),
        decreases text@.len() + 1 - at,
    {
        if stands_at(text, word, at) {
            assert(spec_stands_at(text@, word@, at as int));
            return true;
        }
        if at == text.len() {
            return false;
        }
        at += 1;
    }
    false
}

/// Whether the word stands in the text from place `at` on, where the text is
/// long enough for it.
fn stands_at(text: &[u32], word: &[u32], at: usize) -> (stands: bool)
    requires
        at + word@.len() <= text@.len(),
    ensures
        stands == (text@.subrange(at as int, at + word@.len()) == word@),
{
    let mut k: usize = 0;
    while k < word.len()
        invariant
            k <= word@.len(),
            at + word@.len() <= text.len(),
            forall|i: int| 0 <= i < k ==> text@[at + i] == #[trigger] word@[i],
        decreases word@.len() - k,
    {
        if text[at + k] != word[k] {
            return false;
        }
        k += 1;
    }
    assert(text@.subrange(at as int, at + word@.len()) =~= word@);
    true
}

/// Puts a hit into the list of the results kept, which holds the newest
/// `limit` of them, the newest first.
///
/// MS-5: afterwards the list is the first `limit` hits of the old list with
/// the new one put right after the last hit that is not older than it, or at
/// the front when every one is older. So the list stays newest first, and of
/// hits of one time the one put in earlier stands earlier. The rule holds for
/// every list, also for one that is not in order, whose hits keep the order
/// they have, and for one longer than `limit`, which is cut to it. A `limit`
/// of 0 leaves the list empty. MS-11: the function has no precondition and
/// never panics.
///
/// A hit that is not newer than the last one of a full list changes nothing,
/// and is told by that last one alone.
pub fn hit_put(hits: &mut Vec<Hit>, hit: Hit, limit: usize)
    ensures
        final(hits)@ == spec_first(spec_put(old(hits)@, hit), limit as nat),
        // One hit more, up to the limit.
        final(hits)@.len() == if old(hits)@.len() < limit {
            old(hits)@.len() + 1
        } else {
            limit as nat
        },
        // Not newer than the last one: at the end where there is room, and
        // nowhere where there is none.
        old(hits)@.len() > 0 && old(hits)@[old(hits)@.len() - 1].time >= hit.time ==> final(hits)@
            == if old(hits)@.len() < limit {
            old(hits)@.push(hit)
        } else {
            old(hits)@.subrange(0, limit as int)
        },
        // Newer than every one: at the front.
        limit > 0 && (forall|k: int|
            0 <= k < old(hits)@.len() ==> (#[trigger] old(hits)@[k]).time < hit.time)
            ==> final(hits)@[0] == hit,
        // A list with its newest first stays one.
        (forall|j: int, k: int|
            0 <= j < k < old(hits)@.len() ==> (#[trigger] old(hits)@[j]).time >= (#[trigger] old(
                hits,
            )@[k]).time) ==> forall|j: int, k: int|
            0 <= j < k < final(hits)@.len() ==> (#[trigger] final(hits)@[j]).time >= (
            #[trigger] final(hits)@[k]).time,
        // And what stands at each place of it: the hits that are not older
        // than the new one where they were, then the new one, then each older
        // one a place further on.
        (forall|j: int, k: int|
            0 <= j < k < old(hits)@.len() ==> (#[trigger] old(hits)@[j]).time >= (#[trigger] old(
                hits,
            )@[k]).time) ==> forall|k: int|
            0 <= k < final(hits)@.len() ==> (#[trigger] final(hits)@[k]) == if k < old(hits)@.len()
                && old(hits)@[k].time >= hit.time {
                old(hits)@[k]
            } else if k == 0 || old(hits)@[k - 1].time >= hit.time {
                hit
            } else {
                old(hits)@[k - 1]
            },
{
    let mut at = hits.len();
    assert(hits@.subrange(0, at as int) == hits@);
    while at > 0 && hits[at - 1].time < hit.time
        invariant
            at <= hits@.len(),
            hits@ == old(hits)@,
            spec_place(hits@, hit.time) == spec_place(hits@.subrange(0, at as int), hit.time),
        decreases at,
    {
        assert(hits@.subrange(0, at as int).drop_last() == hits@.subrange(0, at - 1));
        at -= 1;
    }
    assert(at == spec_place(hits@, hit.time));
    proof {
        lemma_place(hits@, hit.time);
        lemma_put(hits@, hit, limit as nat);
    }
    if at < limit {
        hits.truncate(limit - 1);
        hits.insert(at, hit);
    } else {
        hits.truncate(limit);
    }
    assert(hits@ == spec_first(spec_put(old(hits)@, hit), limit as nat));
}

/// Decides what to highlight of a message's text under a query: the answer
/// holds spans of the text, the first one first.
///
/// - MS-6: the places in the spans are exactly the places of the text that
///   some occurrence of some word of the query covers. A filter covers
///   nothing. Every occurrence counts, one that overlaps another too.
/// - MS-7: each span holds at least one place and ends within the text, and
///   between a span and the next there is at least one place that is not
///   highlighted: they rise, and neither overlap nor touch.
/// - MS-11: the function has no precondition and never panics.
pub fn text_spans(query: &[u32], text: &[u32]) -> (spans: Vec<Span>)
    ensures
        spec_spans(query@, text@, spans@),
        // MS-7. Spans of the text with something in them, apart and rising.
        forall|k: int|
            0 <= k < spans@.len() ==> (#[trigger] spans@[k]).start < spans@[k].end <= text@.len(),
        forall|j: int, k: int|
            0 <= j < k < spans@.len() ==> (#[trigger] spans@[j]).end < (#[trigger] spans@[k]).start,
        // MS-6. A query without a word highlights nothing, nor does one that
        // is one word beginning with `from:` or `has:`.
        (forall|k: int|
            0 <= k < query@.len() ==> (#[trigger] query@[k]) == 0x20 || query@[k] == 0x09)
            ==> spans@.len() == 0,
        ({
            ||| query@.len() >= 5 && query@[0] == 0x66 && query@[1] == 0x72 && query@[2] == 0x6f
                && query@[3] == 0x6d && query@[4] == 0x3a
            ||| query@.len() >= 4 && query@[0] == 0x68 && query@[1] == 0x61 && query@[2] == 0x73
                && query@[3] == 0x3a
        }) && (forall|k: int|
            0 <= k < query@.len() ==> (#[trigger] query@[k]) != 0x20 && query@[k] != 0x09)
            ==> spans@.len() == 0,
        // MS-6. A query that is one other word highlights a place exactly
        // when the text is the word with something, or nothing, on either
        // side of it, and the place is one of the word's.
        query@.len() > 0 && !(query@.len() >= 5 && query@[0] == 0x66 && query@[1] == 0x72
            && query@[2] == 0x6f && query@[3] == 0x6d && query@[4] == 0x3a) && !(query@.len() >= 4
            && query@[0] == 0x68 && query@[1] == 0x61 && query@[2] == 0x73 && query@[3] == 0x3a)
            && (forall|k: int|
            0 <= k < query@.len() ==> (#[trigger] query@[k]) != 0x20 && query@[k] != 0x09)
            ==> forall|at: int|
            0 <= at < text@.len() ==> (#[trigger] spec_in_spans(spans@, at) <==> exists|k: int|
                0 <= k < spans@.len() && (#[trigger] spans@[k]).start <= at < spans@[k].end) && (
            spec_in_spans(spans@, at) <==> exists|before: Seq<u32>, after: Seq<u32>|
                text@ == #[trigger] (before + query@ + after) && before.len() <= at < before.len()
                    + query@.len()),
{
    let covered = covered_places(query, text);
    let spans = runs(covered.as_slice());
    proof {
        if spans@.len() > 0 {
            assert(spec_in_spans(spans@, spans@[0].start as int));
        }
        if forall|k: int|
            0 <= k < query@.len() ==> (#[trigger] query@[k]) == 0x20 || query@[k] == 0x09 {
            lemma_no_word(query@);
        }
        if query@.len() > 0 && forall|k: int|
            0 <= k < query@.len() ==> (#[trigger] query@[k]) != 0x20 && query@[k] != 0x09 {
            lemma_one_word(query@);
            lemma_filter(query@);
            if !spec_filter(query@) {
                assert forall|at: int| 0 <= at < text@.len() implies (#[trigger] spec_in_spans(
                    spans@,
                    at,
                ) <==> exists|before: Seq<u32>, after: Seq<u32>|
                    text@ == #[trigger] (before + query@ + after) && before.len() <= at
                        < before.len() + query@.len()) by {
                    lemma_one_word_highlights(query@, text@, at);
                }
            }
        }
    }
    spans
}

/// Which places of the text an occurrence of a word of the query covers, one
/// answer for each place.
fn covered_places(query: &[u32], text: &[u32]) -> (covered: Vec<bool>)
    ensures
        covered@.len() == text@.len(),
        forall|p: int|
            0 <= p < text@.len() ==> #[trigger] covered@[p] == spec_covered(
                query@,
                text@,
                p,
                0,
                query@.len() as int,
            ),
{
    let mut covered: Vec<bool> = vec![false; text.len()];
    let mut at: usize = 0;
    while at < query.len()
        invariant
            at <= query@.len(),
            at == 0 || at == query@.len() || spec_between_words(query@[at - 1])
                || spec_between_words(query@[at as int]),
            covered@.len() == text@.len(),
            forall|p: int|
                0 <= p < text@.len() ==> #[trigger] covered@[p] == spec_covered(
                    query@,
                    text@,
                    p,
                    0,
                    at as int,
                ),
        decreases query@.len() - at,
    {
        if between_words(query[at]) {
            at += 1;
        } else {
            let end = word_end(query, at);
            let word = slice_subrange(query, at, end);
            if !is_filter(word) {
                cover(covered.as_mut_slice(), text, word);
            }
            at = end;
        }
    }
    covered
}

/// Marks the places that an occurrence of the word covers, beside those that
/// are marked.
fn cover(covered: &mut [bool], text: &[u32], word: &[u32])
    requires
        old(covered)@.len() == text@.len(),
        word@.len() > 0,
    ensures
        final(covered)@.len() == text@.len(),
        forall|p: int|
            0 <= p < text@.len() ==> #[trigger] final(covered)@[p] == (old(covered)@[p]
                || spec_covers(text@, word@, p, 0)),
{
    let mut from: usize = text.len();
    while from > 0
        invariant
            from <= text@.len(),
            text@.len() == text.len(),
            word@.len() > 0,
            covered@.len() == text@.len(),
            forall|p: int|
                0 <= p < text@.len() ==> #[trigger] covered@[p] == (old(covered)@[p] || spec_covers(
                    text@,
                    word@,
                    p,
                    from as int,
                )),
        decreases from,
    {
        from -= 1;
        if word.len() <= text.len() - from && stands_at(text, word, from) {
            assert(spec_stands_at(text@, word@, from as int));
            let ghost before = covered@;
            let mut k: usize = 0;
            while k < word.len()
                invariant
                    k <= word@.len(),
                    from + word@.len() <= text.len(),
                    covered@.len() == text@.len(),
                    before.len() == text@.len(),
                    forall|p: int|
                        0 <= p < text@.len() ==> #[trigger] covered@[p] == (before[p] || from <= p
                            < from + k),
                decreases word@.len() - k,
            {
                covered[from + k] = true;
                k += 1;
            }
        }
    }
}

/// The spans of the places marked, as long as they get.
fn runs(covered: &[bool]) -> (spans: Vec<Span>)
    ensures
        forall|k: int|
            0 <= k < spans@.len() ==> (#[trigger] spans@[k]).start < spans@[k].end
                <= covered@.len(),
        forall|j: int, k: int|
            0 <= j < k < spans@.len() ==> (#[trigger] spans@[j]).end < (#[trigger] spans@[k]).start,
        forall|p: int| #[trigger]
            spec_in_spans(spans@, p) <==> 0 <= p < covered@.len() && covered@[p],
{
    let mut spans: Vec<Span> = Vec::new();
    let mut at: usize = 0;
    while at < covered.len()
        invariant
            at <= covered@.len(),
            forall|k: int|
                0 <= k < spans@.len() ==> (#[trigger] spans@[k]).start < spans@[k].end <= at,
            forall|j: int, k: int|
                0 <= j < k < spans@.len() ==> (#[trigger] spans@[j]).end < (
                #[trigger] spans@[k]).start,
            // A span that ends here ends for good.
            at < covered@.len() && covered@[at as int] ==> forall|k: int|
                0 <= k < spans@.len() ==> (#[trigger] spans@[k]).end < at,
            forall|p: int| #[trigger] spec_in_spans(spans@, p) <==> 0 <= p < at && covered@[p],
        decreases covered@.len() - at,
    {
        if covered[at] {
            let start = at;
            while at < covered.len() && covered[at]
                invariant
                    start <= at <= covered@.len(),
                    start < at || covered@[start as int],
                    forall|p: int| start <= p < at ==> #[trigger] covered@[p],
                decreases covered@.len() - at,
            {
                at += 1;
            }
            let span = Span { start, end: at };
            proof {
                lemma_push_span(spans@, span);
            }
            spans.push(span);
        } else {
            at += 1;
        }
    }
    spans
}

/// Decides which part of a text of `len` code points to show where only
/// `width` of them fit. `first` is the first span to highlight, of which only
/// the start is read, or none.
///
/// MS-8: the whole text when it fits, and otherwise a part exactly `width`
/// long: the text's start when there is no span; else the part that begins a
/// quarter of `width`, rounded down, before the span's start, or as near to
/// that as the text's own start and end allow. The span's start is in the
/// part whenever `width` is not 0 and the start lies in the text. MS-11: the
/// function has no precondition and never panics, also for a span outside the
/// text.
pub fn excerpt(len: usize, first: Option<Span>, width: usize) -> (part: Span)
    ensures
        part.start == spec_excerpt_start(len as int, first, width as int),
        // All of a text that fits, and otherwise as much as fits.
        len <= width ==> part.start == 0 && part.end == len,
        len > width ==> part.end == part.start + width && part.end <= len,
        // Without a span, from the start.
        first is None ==> part.start == 0,
        // With one, a quarter of the width stands before it, unless the
        // text's start leaves less, or its end leaves less after it.
        first matches Some(span) ==> len > width && part.start > 0 ==> part.start + width as int / 4
            <= span.start,
        first matches Some(span) ==> len > width && part.end < len ==> span.start <= part.start
            + width as int / 4,
        // The span's start is shown.
        first matches Some(span) ==> width > 0 && span.start < len ==> part.start <= span.start
            < part.end,
{
    if len <= width {
        return Span { start: 0, end: len };
    }
    let start = match first {
        None => 0,
        Some(span) => {
            let wanted = span.start.saturating_sub(width / 4);
            if wanted > len - width {
                len - width
            } else {
                wanted
            }
        },
    };
    Span { start, end: start + width }
}

/// Decides which edit of a message stands, as a place into `edits`.
///
/// MS-9: of the valid edits the one with the greatest time, and of those with
/// that time the last listed; none exactly when no edit is valid, and then
/// the message stands as it was sent. MS-11: the function has no precondition
/// and never panics.
///
/// The shell lists the edits sorted by event ID, so that of equal times the
/// one with the greatest event ID stands, which is Matrix's rule. The timeline
/// shows the last edit in its own order, which can differ in that case.
pub fn standing_edit(edits: &[EditSeen]) -> (standing: Option<usize>)
    ensures
        standing matches Some(at) ==> spec_standing(edits@) == Some(at as int),
        standing is None ==> spec_standing(edits@) is None,
        // The edit answered is valid, none valid is later, and none valid
        // after it is as late.
        standing matches Some(at) ==> at < edits@.len() && edits@[at as int].valid,
        standing matches Some(at) ==> forall|i: int|
            0 <= i < edits@.len() && (#[trigger] edits@[i]).valid ==> edits@[i].time
                <= edits@[at as int].time,
        standing matches Some(at) ==> forall|i: int|
            at < i < edits@.len() && (#[trigger] edits@[i]).valid ==> edits@[i].time
                < edits@[at as int].time,
        // None is answered only when none is valid.
        standing is None ==> forall|i: int| 0 <= i < edits@.len() ==> !(#[trigger] edits@[i]).valid,
{
    let mut standing: Option<usize> = None;
    let mut k: usize = 0;
    while k < edits.len()
        invariant
            k <= edits@.len(),
            standing matches Some(at) ==> spec_standing(edits@.subrange(0, k as int)) == Some(
                at as int,
            ),
            standing is None ==> spec_standing(edits@.subrange(0, k as int)) is None,
            standing matches Some(at) ==> at < k && edits@[at as int].valid,
            standing matches Some(at) ==> forall|i: int|
                0 <= i < k && (#[trigger] edits@[i]).valid ==> edits@[i].time
                    <= edits@[at as int].time,
            standing matches Some(at) ==> forall|i: int|
                at < i < k && (#[trigger] edits@[i]).valid ==> edits@[i].time
                    < edits@[at as int].time,
            standing is None ==> forall|i: int| 0 <= i < k ==> !(#[trigger] edits@[i]).valid,
        decreases edits@.len() - k,
    {
        assert(edits@.subrange(0, k + 1).drop_last() == edits@.subrange(0, k as int));
        if edits[k].valid {
            let earlier = match standing {
                Some(at) => edits[at].time > edits[k].time,
                None => false,
            };
            if !earlier {
                standing = Some(k);
            }
        }
        k += 1;
    }
    assert(edits@.subrange(0, k as int) == edits@);
    standing
}

/// Decides whether a search that was asked to load older messages of a room
/// asks for another page. `brought` says whether a page asked for since the
/// user's request held a searchable message the search did not hold before,
/// `reached_start` whether the room's start was reached, `failed` whether the
/// last page could not be loaded, and `left` how many pages the request may
/// still ask for.
///
/// MS-10: yes exactly when nothing new was brought, the start was not reached,
/// no page failed, and at least one page is left. No time a message states is
/// read, since its sender chooses it. MS-11: the function has no precondition
/// and never panics.
pub fn loads_on(brought: bool, reached_start: bool, failed: bool, left: u32) -> (asks: bool)
    ensures
        asks == spec_loads_on(brought, reached_start, failed, left),
        // Each of the four ends the loading alone.
        brought ==> !asks,
        reached_start ==> !asks,
        failed ==> !asks,
        left == 0 ==> !asks,
        // Nothing else does.
        !brought && !reached_start && !failed && left >= 1 ==> asks,
{
    !brought && !reached_start && !failed && left > 0
}

/// Whether an occurrence of a word that begins at place `low` or after it
/// covers the text's place `at`.
spec fn spec_covers(text: Seq<u32>, word: Seq<u32>, at: int, low: int) -> bool {
    exists|from: int|
        low <= from <= at < from + word.len() && #[trigger] spec_stands_at(text, word, from)
}

/// Whether the text's place `at` is highlighted by a word of the query that
/// begins at place `low` or after it and before place `high`.
spec fn spec_covered(query: Seq<u32>, text: Seq<u32>, at: int, low: int, high: int) -> bool {
    exists|start: int, end: int|
        {
            &&& #[trigger] spec_word_at(query, start, end)
            &&& low <= start < high
            &&& !spec_filter(query.subrange(start, end))
            &&& spec_covers(text, query.subrange(start, end), at, 0)
        }
}

/// Every word of a query counts for what is highlighted.
proof fn lemma_covered_is_highlighted(query: Seq<u32>, text: Seq<u32>, at: int)
    ensures
        spec_highlighted(query, text, at) <==> spec_covered(query, text, at, 0, query.len() as int),
{
    if spec_highlighted(query, text, at) {
        let (start, end, from) = choose|start: int, end: int, from: int|
            {
                &&& #[trigger] spec_word_at(query, start, end)
                &&& !spec_filter(query.subrange(start, end))
                &&& #[trigger] spec_stands_at(text, query.subrange(start, end), from)
                &&& from <= at < from + (end - start)
            };
    }
}

/// A word is a filter exactly when its first code points are those of `from:`
/// or `has:`.
proof fn lemma_filter(word: Seq<u32>)
    ensures
        spec_filter(word) <==> {
            ||| word.len() >= 5 && word[0] == 0x66 && word[1] == 0x72 && word[2] == 0x6f && word[3]
                == 0x6d && word[4] == 0x3a
            ||| word.len() >= 4 && word[0] == 0x68 && word[1] == 0x61 && word[2] == 0x73 && word[3]
                == 0x3a
        },
{
    let from = seq![0x66u32, 0x72u32, 0x6fu32, 0x6du32, 0x3au32];
    let has = seq![0x68u32, 0x61u32, 0x73u32, 0x3au32];
    lemma_stands(word, from, 0);
    lemma_stands(word, has, 0);
}

/// A word stands in a text exactly where its code points do, one by one.
proof fn lemma_stands(text: Seq<u32>, word: Seq<u32>, at: int)
    ensures
        spec_stands_at(text, word, at) <==> 0 <= at && at + word.len() <= text.len() && forall|
            k: int,
        |
            0 <= k < word.len() ==> text[at + k] == #[trigger] word[k],
{
    if 0 <= at && at + word.len() <= text.len() && forall|k: int|
        0 <= k < word.len() ==> text[at + k] == #[trigger] word[k] {
        assert(text.subrange(at, at + word.len()) =~= word);
    }
}

/// Spaces and tabs alone hold no word.
proof fn lemma_no_word(query: Seq<u32>)
    requires
        spec_no_word(query),
    ensures
        forall|start: int, end: int| !#[trigger] spec_word_at(query, start, end),
{
    assert forall|start: int, end: int| !#[trigger] spec_word_at(query, start, end) by {
        if spec_word_at(query, start, end) {
            assert(spec_between_words(query[start]));
        }
    }
}

/// The only word of a query without spaces and tabs is the query.
proof fn lemma_one_word(query: Seq<u32>)
    requires
        query.len() > 0,
        forall|k: int| 0 <= k < query.len() ==> !spec_between_words(#[trigger] query[k]),
    ensures
        spec_word_at(query, 0, query.len() as int),
        query.subrange(0, query.len() as int) == query,
        forall|start: int, end: int| #[trigger]
            spec_word_at(query, start, end) ==> start == 0 && end == query.len(),
{
}

/// Where the word around a place that is not between words begins.
proof fn lemma_word_start(query: Seq<u32>, place: int) -> (start: int)
    requires
        0 <= place < query.len(),
        !spec_between_words(query[place]),
    ensures
        0 <= start <= place,
        start == 0 || spec_between_words(query[start - 1]),
        forall|k: int| start <= k <= place ==> !spec_between_words(#[trigger] query[k]),
    decreases place,
{
    if place == 0 || spec_between_words(query[place - 1]) {
        place
    } else {
        lemma_word_start(query, place - 1)
    }
}

/// Where the word around a place that is not between words ends.
proof fn lemma_word_end(query: Seq<u32>, place: int) -> (end: int)
    requires
        0 <= place < query.len(),
        !spec_between_words(query[place]),
    ensures
        place < end <= query.len(),
        end == query.len() || spec_between_words(query[end]),
        forall|k: int| place <= k < end ==> !spec_between_words(#[trigger] query[k]),
    decreases query.len() - place,
{
    if place + 1 == query.len() || spec_between_words(query[place + 1]) {
        place + 1
    } else {
        lemma_word_end(query, place + 1)
    }
}

/// A query with a code point that is not between words has a word.
proof fn lemma_a_word(query: Seq<u32>)
    requires
        !spec_no_word(query),
    ensures
        exists|start: int, end: int| #[trigger] spec_word_at(query, start, end),
{
    let k = choose|k: int| 0 <= k < query.len() && !spec_between_words(#[trigger] query[k]);
    let start = lemma_word_start(query, k);
    let end = lemma_word_end(query, k);
    assert(spec_word_at(query, start, end));
}

/// A filter finds a message exactly when one of its marks is the filter and
/// what follows it.
proof fn lemma_filter_finds(word: Seq<u32>, text: Seq<u32>, marks: Seq<Vec<u32>>)
    requires
        spec_filter(word),
    ensures
        spec_finds(word, text, spec_marks(marks)) <==> exists|m: int, rest: Seq<u32>|
            0 <= m < marks.len() && (#[trigger] marks[m])@ == #[trigger] (word + rest),
{
    let views = spec_marks(marks);
    if spec_finds(word, text, views) {
        let m = choose|m: int| 0 <= m < views.len() && spec_begins_with(#[trigger] views[m], word);
        let mark = marks[m]@;
        assert(mark == word + mark.subrange(word.len() as int, mark.len() as int));
    }
    if exists|m: int, rest: Seq<u32>|
        0 <= m < marks.len() && (#[trigger] marks[m])@ == #[trigger] (word + rest) {
        let (m, rest) = choose|m: int, rest: Seq<u32>|
            0 <= m < marks.len() && (#[trigger] marks[m])@ == #[trigger] (word + rest);
        assert(views[m].subrange(0, word.len() as int) == word);
    }
}

/// A word covers a place of a text exactly when the text is the word with
/// something, or nothing, on either side, and the place is one of the word's.
proof fn lemma_covers_between(word: Seq<u32>, text: Seq<u32>, at: int)
    ensures
        spec_covers(text, word, at, 0) <==> exists|before: Seq<u32>, after: Seq<u32>|
            text == #[trigger] (before + word + after) && before.len() <= at < before.len()
                + word.len(),
{
    if spec_covers(text, word, at, 0) {
        let from = choose|from: int|
            0 <= from <= at < from + word.len() && #[trigger] spec_stands_at(text, word, from);
        assert(text == text.subrange(0, from) + word + text.subrange(
            from + word.len(),
            text.len() as int,
        ));
    }
    if exists|before: Seq<u32>, after: Seq<u32>|
        text == #[trigger] (before + word + after) && before.len() <= at < before.len()
            + word.len() {
        let (before, after) = choose|before: Seq<u32>, after: Seq<u32>|
            text == #[trigger] (before + word + after) && before.len() <= at < before.len()
                + word.len();
        assert(text.subrange(before.len() as int, (before.len() + word.len()) as int) == word);
        assert(spec_stands_at(text, word, before.len() as int));
    }
}

/// A word that is no filter finds a message exactly when the text is the word
/// with something, or nothing, on either side.
proof fn lemma_text_finds(word: Seq<u32>, text: Seq<u32>, marks: Seq<Seq<u32>>)
    requires
        word.len() > 0,
        !spec_filter(word),
    ensures
        spec_finds(word, text, marks) <==> exists|before: Seq<u32>, after: Seq<u32>|
            text == #[trigger] (before + word + after),
{
    if spec_finds(word, text, marks) {
        let at = choose|at: int| spec_stands_at(text, word, at);
        lemma_covers_between(word, text, at);
    }
    if exists|before: Seq<u32>, after: Seq<u32>| text == #[trigger] (before + word + after) {
        let (before, after) = choose|before: Seq<u32>, after: Seq<u32>|
            text == #[trigger] (before + word + after);
        lemma_covers_between(word, text, before.len() as int);
    }
}

/// A query of one word that is no filter highlights what the word covers.
proof fn lemma_one_word_highlights(query: Seq<u32>, text: Seq<u32>, at: int)
    requires
        query.len() > 0,
        forall|k: int| 0 <= k < query.len() ==> !spec_between_words(#[trigger] query[k]),
        !spec_filter(query),
    ensures
        spec_highlighted(query, text, at) <==> exists|before: Seq<u32>, after: Seq<u32>|
            text == #[trigger] (before + query + after) && before.len() <= at < before.len()
                + query.len(),
{
    lemma_one_word(query);
    lemma_covers_between(query, text, at);
}

/// A span put at a list's end adds its places to those in the list.
proof fn lemma_push_span(spans: Seq<Span>, span: Span)
    ensures
        forall|p: int| #[trigger]
            spec_in_spans(spans.push(span), p) <==> spec_in_spans(spans, p) || span.start <= p
                < span.end,
{
    let longer = spans.push(span);
    assert forall|p: int| #[trigger]
        spec_in_spans(longer, p) <==> spec_in_spans(spans, p) || span.start <= p < span.end by {
        if spec_in_spans(spans, p) {
            let k = choose|k: int|
                0 <= k < spans.len() && (#[trigger] spans[k]).start <= p < spans[k].end;
            assert(longer[k] == spans[k]);
        }
        assert(longer[spans.len() as int] == span);
    }
}

/// The hit before the place of a time is not older than it, and those from
/// the place on are older.
proof fn lemma_place(hits: Seq<Hit>, time: u64)
    ensures
        0 <= spec_place(hits, time) <= hits.len(),
        spec_place(hits, time) > 0 ==> hits[spec_place(hits, time) - 1].time >= time,
        forall|k: int|
            spec_place(hits, time) <= k < hits.len() ==> (#[trigger] hits[k]).time < time,
    decreases hits.len(),
{
    if hits.len() > 0 && hits.last().time < time {
        let shorter = hits.drop_last();
        lemma_place(shorter, time);
        assert forall|k: int| spec_place(hits, time) <= k < hits.len() implies (
        #[trigger] hits[k]).time < time by {
            if k < shorter.len() {
                assert(shorter[k] == hits[k]);
            }
        }
    }
}

/// What stands in a list cut to `limit` after a hit was put into it.
proof fn lemma_put(hits: Seq<Hit>, hit: Hit, limit: nat)
    ensures
        ({
            let put = spec_first(spec_put(hits, hit), limit);
            &&& put.len() == if hits.len() < limit {
                hits.len() + 1
            } else {
                limit
            }
            &&& forall|k: int|
                0 <= k < put.len() ==> #[trigger] put[k] == if k < spec_place(hits, hit.time) {
                    hits[k]
                } else if k == spec_place(hits, hit.time) {
                    hit
                } else {
                    hits[k - 1]
                }
        }),
{
    lemma_place(hits, hit.time);
}

/// The words of a query cut at a code point between words are those of its
/// two parts.
proof fn lemma_cut(first: Seq<u32>, code: u32, second: Seq<u32>)
    requires
        spec_between_words(code),
    ensures
        ({
            let whole = first.push(code) + second;
            let skip = first.len() + 1;
            &&& forall|start: int, end: int| #[trigger]
                spec_word_at(first, start, end) ==> spec_word_at(whole, start, end)
                    && whole.subrange(start, end) == first.subrange(start, end)
            &&& forall|start: int, end: int| #[trigger]
                spec_word_at(second, start, end) ==> spec_word_at(whole, start + skip, end + skip)
                    && whole.subrange(start + skip, end + skip) == second.subrange(start, end)
            &&& forall|start: int, end: int| #[trigger]
                spec_word_at(whole, start, end) ==> spec_word_at(first, start, end) || spec_word_at(
                    second,
                    start - skip,
                    end - skip,
                ) && whole.subrange(start, end) == second.subrange(start - skip, end - skip)
        }),
{
    let whole = first.push(code) + second;
    let skip = first.len() + 1;
    assert(whole[first.len() as int] == code);
    assert forall|start: int, end: int| #[trigger] spec_word_at(whole, start, end) implies {
        ||| spec_word_at(first, start, end)
        ||| spec_word_at(second, start - skip, end - skip) && whole.subrange(start, end)
            == second.subrange(start - skip, end - skip)
    } by {
        if start <= first.len() {
            assert forall|k: int| start <= k < end implies !spec_between_words(
                #[trigger] first[k],
            ) by {
                assert(whole[k] == first[k]);
            }
        } else {
            assert forall|k: int| start - skip <= k < end - skip implies !spec_between_words(
                #[trigger] second[k],
            ) by {
                assert(whole[k + skip] == second[k]);
            }
        }
    }
}

/// Whether a query holds a word.
spec fn spec_has_word(query: Seq<u32>) -> bool {
    exists|start: int, end: int| #[trigger] spec_word_at(query, start, end)
}

/// Whether every word of a query finds the message.
spec fn spec_every_finds(query: Seq<u32>, text: Seq<u32>, marks: Seq<Seq<u32>>) -> bool {
    forall|start: int, end: int| #[trigger]
        spec_word_at(query, start, end) ==> spec_finds(query.subrange(start, end), text, marks)
}

/// A query cut at a code point between words has a word when one of its parts
/// has, and every word of it finds the message when every one of both does.
proof fn lemma_cut_finds(
    first: Seq<u32>,
    code: u32,
    second: Seq<u32>,
    text: Seq<u32>,
    marks: Seq<Seq<u32>>,
)
    requires
        spec_between_words(code),
    ensures
        spec_has_word(first.push(code) + second) <==> spec_has_word(first) || spec_has_word(second),
        spec_every_finds(first.push(code) + second, text, marks) <==> spec_every_finds(
            first,
            text,
            marks,
        ) && spec_every_finds(second, text, marks),
{
    lemma_cut(first, code, second);
}

/// Of two lists of spans over the same places, the first is the second's
/// beginning.
proof fn lemma_spans_agree(one: Seq<Span>, other: Seq<Span>, count: int)
    requires
        0 <= count <= one.len(),
        spec_apart(one),
        spec_apart(other),
        forall|at: int|
            #![trigger spec_in_spans(one, at)]
            #![trigger spec_in_spans(other, at)]
            spec_in_spans(one, at) <==> spec_in_spans(other, at),
    ensures
        count <= other.len(),
        forall|k: int| 0 <= k < count ==> #[trigger] one[k] == other[k],
    decreases count,
{
    if count > 0 {
        let last = count - 1;
        lemma_spans_agree(one, other, last);
        let span = one[last];
        assert(spec_in_spans(other, span.start as int));
        let m = choose|m: int|
            0 <= m < other.len() && (#[trigger] other[m]).start <= span.start < other[m].end;
        assert(m >= last) by {
            if m < last {
                assert(one[m] == other[m]);
            }
        }
        let its = other[last];
        assert(spec_in_spans(one, its.start as int));
        let j = choose|j: int|
            0 <= j < one.len() && (#[trigger] one[j]).start <= its.start < one[j].end;
        if span.end < its.end {
            assert(spec_in_spans(one, span.end as int));
        }
        if its.end < span.end {
            assert(spec_in_spans(other, its.end as int));
        }
    }
}

/// Spans with something in them, in rising order with a place between each
/// and the next.
spec fn spec_apart(spans: Seq<Span>) -> bool {
    &&& forall|k: int| 0 <= k < spans.len() ==> (#[trigger] spans[k]).start < spans[k].end
    &&& forall|j: int, k: int|
        0 <= j < k < spans.len() ==> (#[trigger] spans[j]).end < (#[trigger] spans[k]).start
}

/// Whether a query has no word: every code point of it is a space or a tab.
pub closed spec fn spec_no_word(query: Seq<u32>) -> bool {
    forall|k: int| 0 <= k < query.len() ==> (#[trigger] query[k]) == 0x20 || query[k] == 0x09
}

/// The code points of a text, for the examples below.
pub closed spec fn spec_codes(text: Seq<char>) -> Seq<u32> {
    Seq::new(text.len(), |i: int| text[i] as u32)
}

/// Whether a query finds the example message: its text is `the black cat`,
/// and its marks are `from:fox tail`, `from:tail` and `has:image`.
pub closed spec fn spec_example_found(query: Seq<char>) -> bool {
    spec_found(
        spec_codes(query),
        spec_codes("the black cat"@),
        seq![spec_codes("from:fox tail"@), spec_codes("from:tail"@), spec_codes("has:image"@)],
    )
}

/// Whether a query finds a message with this text and no mark.
pub closed spec fn spec_unmarked_found(query: Seq<char>, text: Seq<char>) -> bool {
    spec_found(spec_codes(query), spec_codes(text), Seq::empty())
}

/// Whether these are the spans to highlight of a text under a query.
pub closed spec fn spec_example_spans(query: Seq<char>, text: Seq<char>, spans: Seq<Span>) -> bool {
    spec_spans(spec_codes(query), spec_codes(text), spans)
}

/// A span, for the examples below.
pub closed spec fn spec_span(start: usize, end: usize) -> Span {
    Span { start, end }
}

/// A hit, for the examples below.
pub closed spec fn spec_hit(time: u64, message: u64) -> Hit {
    Hit { time, message }
}

/// An edit, for the examples below.
pub closed spec fn spec_edit(valid: bool, time: u64) -> EditSeen {
    EditSeen { valid, time }
}

/// MS-1 and MS-2. A query cut at a space or a tab finds what both of its
/// parts find, and a part without a word asks nothing. With the clauses of
/// `message_found` on a query of one word and of none, this gives the answer
/// for every query.
pub proof fn lemma_ms1_a_cut_query_finds_what_both_parts_find(
    first: Seq<u32>,
    code: u32,
    second: Seq<u32>,
    text: Seq<u32>,
    marks: Seq<Seq<u32>>,
)
    requires
        code == 0x20 || code == 0x09,
    ensures
        !spec_no_word(first) && !spec_no_word(second) ==> (spec_found(
            first.push(code) + second,
            text,
            marks,
        ) <==> spec_found(first, text, marks) && spec_found(second, text, marks)),
        spec_no_word(second) ==> spec_found(first.push(code) + second, text, marks) == spec_found(
            first,
            text,
            marks,
        ),
        spec_no_word(first) ==> spec_found(first.push(code) + second, text, marks) == spec_found(
            second,
            text,
            marks,
        ),
{
    lemma_cut_finds(first, code, second, text, marks);
    if spec_no_word(first) {
        lemma_no_word(first);
    } else {
        lemma_a_word(first);
    }
    if spec_no_word(second) {
        lemma_no_word(second);
    } else {
        lemma_a_word(second);
    }
}

/// Whether a character is a space or a tab. The functions named `calc_` say
/// over characters what the specification says over code points, step by step,
/// so that Verus can compute the examples below.
spec fn calc_blank(code: char) -> bool {
    code == ' ' || code == '\t'
}

/// The first place from `from` on that is blank, or the query's end.
spec fn calc_word_end(query: Seq<char>, from: int) -> int
    decreases query.len() - from,
{
    if from < query.len() && !calc_blank(query[from]) {
        calc_word_end(query, from + 1)
    } else {
        from
    }
}

/// Whether the text holds the word's characters from the word's place `k` on,
/// where the word would begin at place `at`.
spec fn calc_stands(text: Seq<char>, word: Seq<char>, at: int, k: int) -> bool
    decreases word.len() - k,
{
    k >= word.len() || text[at + k] == word[k] && calc_stands(text, word, at, k + 1)
}

/// Whether the word stands in the text at a place from `low` on.
spec fn calc_in_text(text: Seq<char>, word: Seq<char>, low: int) -> bool
    decreases text.len() + 1 - low,
{
    low + word.len() <= text.len() && (calc_stands(text, word, low, 0) || calc_in_text(
        text,
        word,
        low + 1,
    ))
}

/// Whether one of the marks from place `m` on begins with the word.
spec fn calc_in_marks(marks: Seq<Seq<char>>, word: Seq<char>, m: int) -> bool
    decreases marks.len() - m,
{
    m < marks.len() && (word.len() <= marks[m].len() && calc_stands(marks[m], word, 0, 0)
        || calc_in_marks(marks, word, m + 1))
}

/// Whether a word begins with `from:` or `has:`.
spec fn calc_filter(word: Seq<char>) -> bool {
    ||| word.len() >= 5 && word[0] == 'f' && word[1] == 'r' && word[2] == 'o' && word[3] == 'm'
        && word[4] == ':'
    ||| word.len() >= 4 && word[0] == 'h' && word[1] == 'a' && word[2] == 's' && word[3] == ':'
}

/// Whether a word finds the message.
spec fn calc_finds(word: Seq<char>, text: Seq<char>, marks: Seq<Seq<char>>) -> bool {
    if calc_filter(word) {
        calc_in_marks(marks, word, 0)
    } else {
        calc_in_text(text, word, 0)
    }
}

/// Whether the query has a word from place `from` on.
spec fn calc_has_word(query: Seq<char>, from: int) -> bool
    decreases query.len() - from,
{
    from < query.len() && (!calc_blank(query[from]) || calc_has_word(query, from + 1))
}

/// Whether every word of the query from place `from` on finds the message.
spec fn calc_every_finds(
    query: Seq<char>,
    text: Seq<char>,
    marks: Seq<Seq<char>>,
    from: int,
) -> bool
    decreases query.len() - from,
{
    if from >= query.len() {
        true
    } else if calc_blank(query[from]) {
        calc_every_finds(query, text, marks, from + 1)
    } else {
        let end = calc_word_end(query, from);
        from < end <= query.len() && calc_finds(query.subrange(from, end), text, marks)
            && calc_every_finds(query, text, marks, end)
    }
}

/// Whether the query finds the message.
spec fn calc_found(query: Seq<char>, text: Seq<char>, marks: Seq<Seq<char>>) -> bool {
    calc_has_word(query, 0) && calc_every_finds(query, text, marks, 0)
}

/// `spec_example_found`, over characters.
spec fn calc_example_found(query: Seq<char>) -> bool {
    calc_found(
        query,
        seq!['t', 'h', 'e'] + seq![' ', 'b', 'l', 'a', 'c', 'k'] + seq![' ', 'c', 'a', 't'],
        seq![
            seq!['f', 'r', 'o', 'm', ':', 'f', 'o', 'x'] + seq![' ', 't', 'a', 'i', 'l'],
            seq!['f', 'r', 'o', 'm', ':', 't', 'a', 'i', 'l'],
            seq!['h', 'a', 's', ':', 'i', 'm', 'a', 'g', 'e'],
        ],
    )
}

/// Whether the word, standing at a place from `low` on, covers the text's
/// place `at`.
spec fn calc_covers(text: Seq<char>, word: Seq<char>, at: int, low: int) -> bool
    decreases text.len() + 1 - low,
{
    low + word.len() <= text.len() && (low <= at < low + word.len() && calc_stands(
        text,
        word,
        low,
        0,
    ) || calc_covers(text, word, at, low + 1))
}

/// Whether a word of the query from place `from` on highlights the text's
/// place `at`.
spec fn calc_highlighted(query: Seq<char>, text: Seq<char>, at: int, from: int) -> bool
    decreases query.len() - from,
{
    if from >= query.len() {
        false
    } else if calc_blank(query[from]) {
        calc_highlighted(query, text, at, from + 1)
    } else {
        let end = calc_word_end(query, from);
        from < end <= query.len() && (!calc_filter(query.subrange(from, end)) && calc_covers(
            text,
            query.subrange(from, end),
            at,
            0,
        ) || calc_highlighted(query, text, at, end))
    }
}

/// Whether a place is in one of the spans from the `k`th on.
spec fn calc_in_spans(spans: Seq<Span>, at: int, k: int) -> bool
    decreases spans.len() - k,
{
    k < spans.len() && (spans[k].start <= at < spans[k].end || calc_in_spans(spans, at, k + 1))
}

/// Whether the spans from the `k`th on hold something, end within `len`
/// places and leave a place between each and the next.
spec fn calc_apart(spans: Seq<Span>, len: nat, k: int) -> bool
    decreases spans.len() - k,
{
    k >= spans.len() || spans[k].start < spans[k].end <= len && (k + 1 < spans.len()
        ==> spans[k].end < spans[k + 1].start) && calc_apart(spans, len, k + 1)
}

/// Whether the places of the text from `at` on are in a span exactly when
/// they are highlighted.
spec fn calc_same_places(query: Seq<char>, text: Seq<char>, spans: Seq<Span>, at: int) -> bool
    decreases text.len() - at,
{
    at >= text.len() || calc_highlighted(query, text, at, 0) == calc_in_spans(spans, at, 0)
        && calc_same_places(query, text, spans, at + 1)
}

/// Whether these are the spans to highlight.
spec fn calc_spans(query: Seq<char>, text: Seq<char>, spans: Seq<Span>) -> bool {
    calc_apart(spans, text.len(), 0) && calc_same_places(query, text, spans, 0)
}

proof fn lemma_calc_word_end(query: Seq<char>, from: int)
    requires
        0 <= from <= query.len(),
    ensures
        from <= calc_word_end(query, from) <= query.len(),
        forall|k: int|
            from <= k < calc_word_end(query, from) ==> !spec_between_words(
                #[trigger] spec_codes(query)[k],
            ),
        calc_word_end(query, from) == query.len() || calc_blank(query[calc_word_end(query, from)]),
    decreases query.len() - from,
{
    if from < query.len() && !calc_blank(query[from]) {
        lemma_calc_word_end(query, from + 1);
    }
}

/// The word that begins at place `from`, in code points and in characters.
proof fn lemma_calc_word(query: Seq<char>, from: int)
    requires
        0 <= from < query.len(),
        !calc_blank(query[from]),
        from == 0 || calc_blank(query[from - 1]),
    ensures
        spec_word_at(spec_codes(query), from, calc_word_end(query, from)),
        spec_codes(query).subrange(from, calc_word_end(query, from)) == spec_codes(
            query.subrange(from, calc_word_end(query, from)),
        ),
{
    lemma_calc_word_end(query, from);
}

/// The word at `from` is the only one that begins there and before its end.
proof fn lemma_calc_only_word(query: Seq<char>, from: int)
    requires
        0 <= from < query.len(),
        from == 0 || calc_blank(query[from - 1]) || calc_blank(query[from]),
    ensures
        calc_blank(query[from]) ==> forall|start: int, end: int| #[trigger]
            spec_word_at(spec_codes(query), start, end) ==> start != from,
        !calc_blank(query[from]) ==> spec_word_at(
            spec_codes(query),
            from,
            calc_word_end(query, from),
        ) && forall|start: int, end: int| #[trigger]
            spec_word_at(spec_codes(query), start, end) && from <= start < calc_word_end(
                query,
                from,
            ) ==> start == from && end == calc_word_end(query, from),
{
    let q = spec_codes(query);
    assert(spec_between_words(q[from]) == calc_blank(query[from]));
    if !calc_blank(query[from]) {
        lemma_calc_word(query, from);
    }
}

proof fn lemma_calc_stands(text: Seq<char>, word: Seq<char>, at: int, k: int)
    requires
        0 <= k,
        0 <= at,
        at + word.len() <= text.len(),
    ensures
        calc_stands(text, word, at, k) <==> forall|i: int|
            k <= i < word.len() ==> text[at + i] == #[trigger] word[i],
    decreases word.len() - k,
{
    if k < word.len() {
        lemma_calc_stands(text, word, at, k + 1);
    }
}

/// A word stands in a text at a place exactly when its characters do.
proof fn lemma_stands_codes(text: Seq<char>, word: Seq<char>, at: int)
    ensures
        spec_stands_at(spec_codes(text), spec_codes(word), at) <==> 0 <= at && at + word.len()
            <= text.len() && calc_stands(text, word, at, 0),
{
    let (t, w) = (spec_codes(text), spec_codes(word));
    lemma_stands(t, w, at);
    if 0 <= at && at + word.len() <= text.len() {
        lemma_calc_stands(text, word, at, 0);
        if spec_stands_at(t, w, at) {
            assert forall|k: int| 0 <= k < word.len() implies text[at + k]
                == #[trigger] word[k] by {
                assert(t[at + k] == w[k]);
            }
        }
    }
}

proof fn lemma_calc_in_text(text: Seq<char>, word: Seq<char>, low: int)
    requires
        0 <= low,
    ensures
        calc_in_text(text, word, low) <==> exists|at: int|
            low <= at && #[trigger] spec_stands_at(spec_codes(text), spec_codes(word), at),
    decreases text.len() + 1 - low,
{
    if low + word.len() <= text.len() {
        lemma_calc_in_text(text, word, low + 1);
        lemma_stands_codes(text, word, low);
    }
}

proof fn lemma_calc_in_marks(marks: Seq<Seq<char>>, codes: Seq<Seq<u32>>, word: Seq<char>, m: int)
    requires
        0 <= m,
        codes.len() == marks.len(),
        forall|i: int| 0 <= i < marks.len() ==> #[trigger] codes[i] == spec_codes(marks[i]),
    ensures
        calc_in_marks(marks, word, m) <==> exists|i: int|
            m <= i < codes.len() && spec_begins_with(#[trigger] codes[i], spec_codes(word)),
    decreases marks.len() - m,
{
    if m < marks.len() {
        lemma_calc_in_marks(marks, codes, word, m + 1);
        lemma_stands_codes(marks[m], word, 0);
        assert(codes[m] == spec_codes(marks[m]));
    }
}

proof fn lemma_calc_finds(
    word: Seq<char>,
    text: Seq<char>,
    marks: Seq<Seq<char>>,
    codes: Seq<Seq<u32>>,
)
    requires
        codes.len() == marks.len(),
        forall|i: int| 0 <= i < marks.len() ==> #[trigger] codes[i] == spec_codes(marks[i]),
    ensures
        calc_filter(word) == spec_filter(spec_codes(word)),
        calc_finds(word, text, marks) == spec_finds(spec_codes(word), spec_codes(text), codes),
{
    lemma_filter(spec_codes(word));
    lemma_calc_in_marks(marks, codes, word, 0);
    lemma_calc_in_text(text, word, 0);
}

proof fn lemma_calc_has_word(query: Seq<char>, from: int)
    requires
        0 <= from,
    ensures
        calc_has_word(query, from) <==> exists|k: int|
            from <= k < query.len() && !calc_blank(#[trigger] query[k]),
    decreases query.len() - from,
{
    if from < query.len() {
        lemma_calc_has_word(query, from + 1);
    }
}

proof fn lemma_calc_every_finds(
    query: Seq<char>,
    text: Seq<char>,
    marks: Seq<Seq<char>>,
    codes: Seq<Seq<u32>>,
    from: int,
)
    requires
        0 <= from <= query.len(),
        from == 0 || from == query.len() || calc_blank(query[from - 1]) || calc_blank(query[from]),
        codes.len() == marks.len(),
        forall|i: int| 0 <= i < marks.len() ==> #[trigger] codes[i] == spec_codes(marks[i]),
    ensures
        calc_every_finds(query, text, marks, from) <==> forall|start: int, end: int| #[trigger]
            spec_word_at(spec_codes(query), start, end) && from <= start ==> spec_finds(
                spec_codes(query).subrange(start, end),
                spec_codes(text),
                codes,
            ),
    decreases query.len() - from,
{
    if from < query.len() {
        lemma_calc_only_word(query, from);
        if calc_blank(query[from]) {
            lemma_calc_every_finds(query, text, marks, codes, from + 1);
        } else {
            let end = calc_word_end(query, from);
            lemma_calc_word(query, from);
            lemma_calc_finds(query.subrange(from, end), text, marks, codes);
            lemma_calc_every_finds(query, text, marks, codes, end);
        }
    }
}

/// What a query finds is what the computation says.
proof fn lemma_calc_found(
    query: Seq<char>,
    text: Seq<char>,
    marks: Seq<Seq<char>>,
    codes: Seq<Seq<u32>>,
)
    requires
        codes.len() == marks.len(),
        forall|i: int| 0 <= i < marks.len() ==> #[trigger] codes[i] == spec_codes(marks[i]),
    ensures
        spec_found(spec_codes(query), spec_codes(text), codes) == calc_found(query, text, marks),
{
    let q = spec_codes(query);
    lemma_calc_has_word(query, 0);
    lemma_calc_every_finds(query, text, marks, codes, 0);
    if calc_has_word(query, 0) {
        let k = choose|k: int| 0 <= k < query.len() && !calc_blank(#[trigger] query[k]);
        assert(!spec_between_words(q[k]));
        lemma_a_word(q);
    } else {
        lemma_no_word(q);
    }
}

proof fn lemma_unmarked_found(query: Seq<char>, text: Seq<char>)
    ensures
        spec_unmarked_found(query, text) == calc_found(query, text, Seq::empty()),
{
    lemma_calc_found(query, text, Seq::empty(), Seq::empty());
}

proof fn lemma_marked_found(query: Seq<char>, mark: Seq<char>)
    ensures
        spec_found(spec_codes(query), spec_codes(""@), seq![spec_codes(mark)]) == calc_found(
            query,
            Seq::empty(),
            seq![mark],
        ),
{
    reveal_strlit("");
    assert(""@ =~= Seq::<char>::empty());
    lemma_calc_found(query, ""@, seq![mark], seq![spec_codes(mark)]);
}

proof fn lemma_example_found(query: Seq<char>)
    ensures
        spec_example_found(query) == calc_example_found(query),
{
    reveal_strlit("the black cat");
    assert(seq!['t', 'h', 'e'] + seq![' ', 'b', 'l', 'a', 'c', 'k'] + seq![' ', 'c', 'a', 't']
        =~= "the black cat"@);
    reveal_strlit("from:fox tail");
    assert(seq!['f', 'r', 'o', 'm', ':', 'f', 'o', 'x'] + seq![' ', 't', 'a', 'i', 'l']
        =~= "from:fox tail"@);
    reveal_strlit("from:tail");
    assert(seq!['f', 'r', 'o', 'm', ':', 't', 'a', 'i', 'l'] =~= "from:tail"@);
    reveal_strlit("has:image");
    assert(seq!['h', 'a', 's', ':', 'i', 'm', 'a', 'g', 'e'] =~= "has:image"@);
    lemma_calc_found(
        query,
        "the black cat"@,
        seq!["from:fox tail"@, "from:tail"@, "has:image"@],
        seq![spec_codes("from:fox tail"@), spec_codes("from:tail"@), spec_codes("has:image"@)],
    );
}

/// Queries of one word and of none, over the example
/// message.
proof fn lemma_ms4_example_words()
    ensures
        !spec_example_found(""@),
        !spec_example_found(" \t "@),
        spec_example_found("the"@),
        spec_example_found("cat"@),
        spec_example_found("lac"@),
        spec_example_found("c"@),
        !spec_example_found("dog"@),
        !spec_example_found("cats"@),
        !spec_example_found("ct"@),
        !spec_example_found("blackcat"@),
{
    reveal_strlit("");
    assert(Seq::<char>::empty() =~= ""@);
    lemma_example_found(""@);
    assert(!calc_example_found(Seq::<char>::empty())) by (compute_only);
    reveal_strlit(" \t ");
    assert(seq![' ', '\t', ' '] =~= " \t "@);
    lemma_example_found(" \t "@);
    assert(!calc_example_found(seq![' ', '\t', ' '])) by (compute_only);
    reveal_strlit("the");
    assert(seq!['t', 'h', 'e'] =~= "the"@);
    lemma_example_found("the"@);
    assert(calc_example_found(seq!['t', 'h', 'e'])) by (compute_only);
    reveal_strlit("cat");
    assert(seq!['c', 'a', 't'] =~= "cat"@);
    lemma_example_found("cat"@);
    assert(calc_example_found(seq!['c', 'a', 't'])) by (compute_only);
    reveal_strlit("lac");
    assert(seq!['l', 'a', 'c'] =~= "lac"@);
    lemma_example_found("lac"@);
    assert(calc_example_found(seq!['l', 'a', 'c'])) by (compute_only);
    reveal_strlit("c");
    assert(seq!['c'] =~= "c"@);
    lemma_example_found("c"@);
    assert(calc_example_found(seq!['c'])) by (compute_only);
    reveal_strlit("dog");
    assert(seq!['d', 'o', 'g'] =~= "dog"@);
    lemma_example_found("dog"@);
    assert(!calc_example_found(seq!['d', 'o', 'g'])) by (compute_only);
    reveal_strlit("cats");
    assert(seq!['c', 'a', 't', 's'] =~= "cats"@);
    lemma_example_found("cats"@);
    assert(!calc_example_found(seq!['c', 'a', 't', 's'])) by (compute_only);
    reveal_strlit("ct");
    assert(seq!['c', 't'] =~= "ct"@);
    lemma_example_found("ct"@);
    assert(!calc_example_found(seq!['c', 't'])) by (compute_only);
    reveal_strlit("blackcat");
    assert(seq!['b', 'l', 'a', 'c', 'k', 'c', 'a', 't'] =~= "blackcat"@);
    lemma_example_found("blackcat"@);
    assert(!calc_example_found(seq!['b', 'l', 'a', 'c', 'k', 'c', 'a', 't'])) by (compute_only);
}

/// Queries of several words, or with other white space, over the example
/// message.
proof fn lemma_ms4_example_queries()
    ensures
        spec_example_found("cat the"@),
        spec_example_found("  cat\t\tblack "@),
        spec_example_found("cat cat"@),
        !spec_example_found("cat dog"@),
        !spec_example_found("dog cat"@),
        !spec_example_found("cat\u{a0}the"@),
        !spec_example_found("cat\nthe"@),
{
    reveal_strlit("cat the");
    assert(seq!['c', 'a', 't', ' ', 't', 'h', 'e'] =~= "cat the"@);
    lemma_example_found("cat the"@);
    assert(calc_example_found(seq!['c', 'a', 't', ' ', 't', 'h', 'e'])) by (compute_only);
    reveal_strlit("  cat\t\tblack ");
    assert(seq![' ', ' ', 'c', 'a', 't'] + seq!['\t', '\t', 'b', 'l', 'a', 'c', 'k', ' ']
        =~= "  cat\t\tblack "@);
    lemma_example_found("  cat\t\tblack "@);
    assert(calc_example_found(
        seq![' ', ' ', 'c', 'a', 't'] + seq!['\t', '\t', 'b', 'l', 'a', 'c', 'k', ' '],
    )) by (compute_only);
    reveal_strlit("cat cat");
    assert(seq!['c', 'a', 't', ' ', 'c', 'a', 't'] =~= "cat cat"@);
    lemma_example_found("cat cat"@);
    assert(calc_example_found(seq!['c', 'a', 't', ' ', 'c', 'a', 't'])) by (compute_only);
    reveal_strlit("cat dog");
    assert(seq!['c', 'a', 't', ' ', 'd', 'o', 'g'] =~= "cat dog"@);
    lemma_example_found("cat dog"@);
    assert(!calc_example_found(seq!['c', 'a', 't', ' ', 'd', 'o', 'g'])) by (compute_only);
    reveal_strlit("dog cat");
    assert(seq!['d', 'o', 'g', ' ', 'c', 'a', 't'] =~= "dog cat"@);
    lemma_example_found("dog cat"@);
    assert(!calc_example_found(seq!['d', 'o', 'g', ' ', 'c', 'a', 't'])) by (compute_only);
    reveal_strlit("cat\u{a0}the");
    assert(seq!['c', 'a', 't', '\u{a0}', 't', 'h', 'e'] =~= "cat\u{a0}the"@);
    lemma_example_found("cat\u{a0}the"@);
    assert(!calc_example_found(seq!['c', 'a', 't', '\u{a0}', 't', 'h', 'e'])) by (compute_only);
    reveal_strlit("cat\nthe");
    assert(seq!['c', 'a', 't', '\n', 't', 'h', 'e'] =~= "cat\nthe"@);
    lemma_example_found("cat\nthe"@);
    assert(!calc_example_found(seq!['c', 'a', 't', '\n', 't', 'h', 'e'])) by (compute_only);
}

/// Words over messages without a mark.
proof fn lemma_ms4_other_texts()
    ensures
        spec_unmarked_found("猫"@, "黒い猫です"@),
        !spec_unmarked_found("猫黒"@, "黒い猫です"@),
        spec_unmarked_found("https://x"@, "at https://x.org"@),
        spec_unmarked_found("x.o"@, "at https://x.org"@),
        !spec_unmarked_found("a"@, ""@),
        !spec_unmarked_found(""@, ""@),
{
    reveal_strlit("猫");
    assert(seq!['猫'] =~= "猫"@);
    reveal_strlit("黒い猫です");
    assert(seq!['黒', 'い', '猫', 'で', 'す'] =~= "黒い猫です"@);
    lemma_unmarked_found("猫"@, "黒い猫です"@);
    assert(calc_found(seq!['猫'], seq!['黒', 'い', '猫', 'で', 'す'], Seq::empty()))
        by (compute_only);
    reveal_strlit("猫黒");
    assert(seq!['猫', '黒'] =~= "猫黒"@);
    lemma_unmarked_found("猫黒"@, "黒い猫です"@);
    assert(!calc_found(seq!['猫', '黒'], seq!['黒', 'い', '猫', 'で', 'す'], Seq::empty()))
        by (compute_only);
    reveal_strlit("https://x");
    assert(seq!['h', 't', 't', 'p', 's', ':', '/', '/', 'x'] =~= "https://x"@);
    reveal_strlit("at https://x.org");
    assert(seq!['a', 't'] + seq![' ', 'h', 't', 't', 'p', 's', ':'] + seq![
        '/',
        '/',
        'x',
        '.',
        'o',
        'r',
        'g',
    ] =~= "at https://x.org"@);
    lemma_unmarked_found("https://x"@, "at https://x.org"@);
    assert(calc_found(
        seq!['h', 't', 't', 'p', 's', ':', '/', '/', 'x'],
        seq!['a', 't'] + seq![' ', 'h', 't', 't', 'p', 's', ':'] + seq![
            '/',
            '/',
            'x',
            '.',
            'o',
            'r',
            'g',
        ],
        Seq::empty(),
    )) by (compute_only);
    reveal_strlit("x.o");
    assert(seq!['x', '.', 'o'] =~= "x.o"@);
    lemma_unmarked_found("x.o"@, "at https://x.org"@);
    assert(calc_found(
        seq!['x', '.', 'o'],
        seq!['a', 't'] + seq![' ', 'h', 't', 't', 'p', 's', ':'] + seq![
            '/',
            '/',
            'x',
            '.',
            'o',
            'r',
            'g',
        ],
        Seq::empty(),
    )) by (compute_only);
    reveal_strlit("a");
    assert(seq!['a'] =~= "a"@);
    reveal_strlit("");
    assert(Seq::<char>::empty() =~= ""@);
    lemma_unmarked_found("a"@, ""@);
    assert(!calc_found(seq!['a'], Seq::<char>::empty(), Seq::empty())) by (compute_only);
    lemma_unmarked_found(""@, ""@);
    assert(!calc_found(Seq::<char>::empty(), Seq::<char>::empty(), Seq::empty())) by (compute_only);
}

/// MS-1, MS-2 and MS-4 in queries written out.
pub proof fn lemma_ms4_words_in_values()
    ensures
        !spec_example_found(""@),
        // Nor does a query of spaces and tabs hold a word.
        !spec_example_found(" \t "@),
        // A word anywhere in the text: at its start, at its end, inside a
        // word of the text, and the first letters of a word being typed.
        spec_example_found("the"@),
        spec_example_found("cat"@),
        spec_example_found("lac"@),
        spec_example_found("c"@),
        // Not in the text: another word, one longer than the text's, one
        // whose code points stand in it with others between them, and one
        // the text holds only with a space inside it.
        !spec_example_found("dog"@),
        !spec_example_found("cats"@),
        !spec_example_found("ct"@),
        !spec_example_found("blackcat"@),
        // Every word, in any order, however they are parted.
        spec_example_found("cat the"@),
        spec_example_found("  cat\t\tblack "@),
        spec_example_found("cat cat"@),
        !spec_example_found("cat dog"@),
        !spec_example_found("dog cat"@),
        // A no-break space and a line's end part no words.
        !spec_example_found("cat\u{a0}the"@),
        !spec_example_found("cat\nthe"@),
        // Text without spaces between its words, and a part of a link.
        spec_unmarked_found("猫"@, "黒い猫です"@),
        !spec_unmarked_found("猫黒"@, "黒い猫です"@),
        spec_unmarked_found("https://x"@, "at https://x.org"@),
        spec_unmarked_found("x.o"@, "at https://x.org"@),
        // A message without a text is found by no word but a filter.
        !spec_unmarked_found("a"@, ""@),
        !spec_unmarked_found(""@, ""@),
{
    lemma_ms4_example_words();
    lemma_ms4_example_queries();
    lemma_ms4_other_texts();
}

/// Queries of one word that is a filter or like one, over the example
/// message.
proof fn lemma_ms3_example_filters()
    ensures
        spec_example_found("from:fox"@),
        spec_example_found("from:f"@),
        spec_example_found("from:"@),
        spec_example_found("from:tail"@),
        spec_example_found("has:image"@),
        spec_example_found("has:im"@),
        spec_example_found("has:"@),
        !spec_example_found("from:foxy"@),
        !spec_example_found("has:video"@),
        !spec_example_found("from:ail"@),
        !spec_example_found("has:cat"@),
        !spec_example_found("fox"@),
        !spec_example_found("image"@),
{
    reveal_strlit("from:fox");
    assert(seq!['f', 'r', 'o', 'm', ':', 'f', 'o', 'x'] =~= "from:fox"@);
    lemma_example_found("from:fox"@);
    assert(calc_example_found(seq!['f', 'r', 'o', 'm', ':', 'f', 'o', 'x'])) by (compute_only);
    reveal_strlit("from:f");
    assert(seq!['f', 'r', 'o', 'm', ':', 'f'] =~= "from:f"@);
    lemma_example_found("from:f"@);
    assert(calc_example_found(seq!['f', 'r', 'o', 'm', ':', 'f'])) by (compute_only);
    reveal_strlit("from:");
    assert(seq!['f', 'r', 'o', 'm', ':'] =~= "from:"@);
    lemma_example_found("from:"@);
    assert(calc_example_found(seq!['f', 'r', 'o', 'm', ':'])) by (compute_only);
    reveal_strlit("from:tail");
    assert(seq!['f', 'r', 'o', 'm', ':', 't', 'a', 'i', 'l'] =~= "from:tail"@);
    lemma_example_found("from:tail"@);
    assert(calc_example_found(seq!['f', 'r', 'o', 'm', ':', 't', 'a', 'i', 'l'])) by (compute_only);
    reveal_strlit("has:image");
    assert(seq!['h', 'a', 's', ':', 'i', 'm', 'a', 'g', 'e'] =~= "has:image"@);
    lemma_example_found("has:image"@);
    assert(calc_example_found(seq!['h', 'a', 's', ':', 'i', 'm', 'a', 'g', 'e'])) by (compute_only);
    reveal_strlit("has:im");
    assert(seq!['h', 'a', 's', ':', 'i', 'm'] =~= "has:im"@);
    lemma_example_found("has:im"@);
    assert(calc_example_found(seq!['h', 'a', 's', ':', 'i', 'm'])) by (compute_only);
    reveal_strlit("has:");
    assert(seq!['h', 'a', 's', ':'] =~= "has:"@);
    lemma_example_found("has:"@);
    assert(calc_example_found(seq!['h', 'a', 's', ':'])) by (compute_only);
    reveal_strlit("from:foxy");
    assert(seq!['f', 'r', 'o', 'm', ':', 'f', 'o', 'x', 'y'] =~= "from:foxy"@);
    lemma_example_found("from:foxy"@);
    assert(!calc_example_found(seq!['f', 'r', 'o', 'm', ':', 'f', 'o', 'x', 'y']))
        by (compute_only);
    reveal_strlit("has:video");
    assert(seq!['h', 'a', 's', ':', 'v', 'i', 'd', 'e', 'o'] =~= "has:video"@);
    lemma_example_found("has:video"@);
    assert(!calc_example_found(seq!['h', 'a', 's', ':', 'v', 'i', 'd', 'e', 'o']))
        by (compute_only);
    reveal_strlit("from:ail");
    assert(seq!['f', 'r', 'o', 'm', ':', 'a', 'i', 'l'] =~= "from:ail"@);
    lemma_example_found("from:ail"@);
    assert(!calc_example_found(seq!['f', 'r', 'o', 'm', ':', 'a', 'i', 'l'])) by (compute_only);
    reveal_strlit("has:cat");
    assert(seq!['h', 'a', 's', ':', 'c', 'a', 't'] =~= "has:cat"@);
    lemma_example_found("has:cat"@);
    assert(!calc_example_found(seq!['h', 'a', 's', ':', 'c', 'a', 't'])) by (compute_only);
    reveal_strlit("fox");
    assert(seq!['f', 'o', 'x'] =~= "fox"@);
    lemma_example_found("fox"@);
    assert(!calc_example_found(seq!['f', 'o', 'x'])) by (compute_only);
    reveal_strlit("image");
    assert(seq!['i', 'm', 'a', 'g', 'e'] =~= "image"@);
    lemma_example_found("image"@);
    assert(!calc_example_found(seq!['i', 'm', 'a', 'g', 'e'])) by (compute_only);
}

/// Filters and words together, over the example
/// message.
proof fn lemma_ms3_example_queries()
    ensures
        spec_example_found("from:fox has:image cat"@),
        spec_example_found("cat from:tail"@),
        !spec_example_found("from:fox dog"@),
        !spec_example_found("from:dog cat"@),
        !spec_example_found("from:fox tail"@),
{
    reveal_strlit("from:fox has:image cat");
    assert(seq!['f', 'r', 'o', 'm', ':', 'f', 'o', 'x'] + seq![' ', 'h', 'a', 's', ':'] + seq![
        'i',
        'm',
        'a',
        'g',
        'e',
    ] + seq![' ', 'c', 'a', 't'] =~= "from:fox has:image cat"@);
    lemma_example_found("from:fox has:image cat"@);
    assert(calc_example_found(
        seq!['f', 'r', 'o', 'm', ':', 'f', 'o', 'x'] + seq![' ', 'h', 'a', 's', ':'] + seq![
            'i',
            'm',
            'a',
            'g',
            'e',
        ] + seq![' ', 'c', 'a', 't'],
    )) by (compute_only);
    reveal_strlit("cat from:tail");
    assert(seq!['c', 'a', 't'] + seq![' ', 'f', 'r', 'o', 'm', ':'] + seq!['t', 'a', 'i', 'l']
        =~= "cat from:tail"@);
    lemma_example_found("cat from:tail"@);
    assert(calc_example_found(
        seq!['c', 'a', 't'] + seq![' ', 'f', 'r', 'o', 'm', ':'] + seq!['t', 'a', 'i', 'l'],
    )) by (compute_only);
    reveal_strlit("from:fox dog");
    assert(seq!['f', 'r', 'o', 'm', ':', 'f', 'o', 'x'] + seq![' ', 'd', 'o', 'g']
        =~= "from:fox dog"@);
    lemma_example_found("from:fox dog"@);
    assert(!calc_example_found(
        seq!['f', 'r', 'o', 'm', ':', 'f', 'o', 'x'] + seq![' ', 'd', 'o', 'g'],
    )) by (compute_only);
    reveal_strlit("from:dog cat");
    assert(seq!['f', 'r', 'o', 'm', ':', 'd', 'o', 'g'] + seq![' ', 'c', 'a', 't']
        =~= "from:dog cat"@);
    lemma_example_found("from:dog cat"@);
    assert(!calc_example_found(
        seq!['f', 'r', 'o', 'm', ':', 'd', 'o', 'g'] + seq![' ', 'c', 'a', 't'],
    )) by (compute_only);
    reveal_strlit("from:fox tail");
    assert(seq!['f', 'r', 'o', 'm', ':', 'f', 'o', 'x'] + seq![' ', 't', 'a', 'i', 'l']
        =~= "from:fox tail"@);
    lemma_example_found("from:fox tail"@);
    assert(!calc_example_found(
        seq!['f', 'r', 'o', 'm', ':', 'f', 'o', 'x'] + seq![' ', 't', 'a', 'i', 'l'],
    )) by (compute_only);
}

/// Words like filters over messages without a mark.
proof fn lemma_ms3_other_texts()
    ensures
        !spec_unmarked_found("from:x"@, "say from:x"@),
        spec_unmarked_found("from"@, "from afar"@),
        spec_unmarked_found("has"@, "it has"@),
        spec_unmarked_found("xfrom:y"@, "xfrom:y"@),
        spec_unmarked_found("Has:"@, "Has:"@),
{
    reveal_strlit("from:x");
    assert(seq!['f', 'r', 'o', 'm', ':', 'x'] =~= "from:x"@);
    reveal_strlit("say from:x");
    assert(seq!['s', 'a', 'y'] + seq![' ', 'f', 'r', 'o', 'm', ':', 'x'] =~= "say from:x"@);
    lemma_unmarked_found("from:x"@, "say from:x"@);
    assert(!calc_found(
        seq!['f', 'r', 'o', 'm', ':', 'x'],
        seq!['s', 'a', 'y'] + seq![' ', 'f', 'r', 'o', 'm', ':', 'x'],
        Seq::empty(),
    )) by (compute_only);
    reveal_strlit("from");
    assert(seq!['f', 'r', 'o', 'm'] =~= "from"@);
    reveal_strlit("from afar");
    assert(seq!['f', 'r', 'o', 'm', ' ', 'a', 'f', 'a', 'r'] =~= "from afar"@);
    lemma_unmarked_found("from"@, "from afar"@);
    assert(calc_found(
        seq!['f', 'r', 'o', 'm'],
        seq!['f', 'r', 'o', 'm', ' ', 'a', 'f', 'a', 'r'],
        Seq::empty(),
    )) by (compute_only);
    reveal_strlit("has");
    assert(seq!['h', 'a', 's'] =~= "has"@);
    reveal_strlit("it has");
    assert(seq!['i', 't', ' ', 'h', 'a', 's'] =~= "it has"@);
    lemma_unmarked_found("has"@, "it has"@);
    assert(calc_found(seq!['h', 'a', 's'], seq!['i', 't', ' ', 'h', 'a', 's'], Seq::empty()))
        by (compute_only);
    reveal_strlit("xfrom:y");
    assert(seq!['x', 'f', 'r', 'o', 'm', ':', 'y'] =~= "xfrom:y"@);
    lemma_unmarked_found("xfrom:y"@, "xfrom:y"@);
    assert(calc_found(
        seq!['x', 'f', 'r', 'o', 'm', ':', 'y'],
        seq!['x', 'f', 'r', 'o', 'm', ':', 'y'],
        Seq::empty(),
    )) by (compute_only);
    reveal_strlit("Has:");
    assert(seq!['H', 'a', 's', ':'] =~= "Has:"@);
    lemma_unmarked_found("Has:"@, "Has:"@);
    assert(calc_found(seq!['H', 'a', 's', ':'], seq!['H', 'a', 's', ':'], Seq::empty()))
        by (compute_only);
}

/// Filters over messages without a text and with one mark.
proof fn lemma_ms3_other_marks()
    ensures
        !spec_found(spec_codes("xhas:i"@), spec_codes(""@), seq![spec_codes("xhas:image"@)]),
        !spec_found(spec_codes("has:image"@), spec_codes(""@), seq![spec_codes("image"@)]),
        spec_found(spec_codes("has:i"@), spec_codes(""@), seq![spec_codes("has:image"@)]),
{
    reveal_strlit("xhas:i");
    assert(seq!['x', 'h', 'a', 's', ':', 'i'] =~= "xhas:i"@);
    reveal_strlit("xhas:image");
    assert(seq!['x', 'h', 'a', 's', ':'] + seq!['i', 'm', 'a', 'g', 'e'] =~= "xhas:image"@);
    lemma_marked_found("xhas:i"@, "xhas:image"@);
    assert(!calc_found(
        seq!['x', 'h', 'a', 's', ':', 'i'],
        Seq::empty(),
        seq![seq!['x', 'h', 'a', 's', ':'] + seq!['i', 'm', 'a', 'g', 'e']],
    )) by (compute_only);
    reveal_strlit("has:image");
    assert(seq!['h', 'a', 's', ':', 'i', 'm', 'a', 'g', 'e'] =~= "has:image"@);
    reveal_strlit("image");
    assert(seq!['i', 'm', 'a', 'g', 'e'] =~= "image"@);
    lemma_marked_found("has:image"@, "image"@);
    assert(!calc_found(
        seq!['h', 'a', 's', ':', 'i', 'm', 'a', 'g', 'e'],
        Seq::empty(),
        seq![seq!['i', 'm', 'a', 'g', 'e']],
    )) by (compute_only);
    reveal_strlit("has:i");
    assert(seq!['h', 'a', 's', ':', 'i'] =~= "has:i"@);
    lemma_marked_found("has:i"@, "has:image"@);
    assert(calc_found(
        seq!['h', 'a', 's', ':', 'i'],
        Seq::empty(),
        seq![seq!['h', 'a', 's', ':', 'i', 'm', 'a', 'g', 'e']],
    )) by (compute_only);
}

/// MS-3 in queries written out.
pub proof fn lemma_ms3_filters_in_values()
    ensures
        spec_example_found("from:fox"@),
        // A mark's beginning is enough, of any mark, and so is the filter's
        // name alone with its colon.
        spec_example_found("from:f"@),
        spec_example_found("from:"@),
        spec_example_found("from:tail"@),
        spec_example_found("has:image"@),
        spec_example_found("has:im"@),
        spec_example_found("has:"@),
        // Not the beginning of a mark: more than the mark, another mark, and
        // what stands inside a mark or at its end.
        !spec_example_found("from:foxy"@),
        !spec_example_found("has:video"@),
        !spec_example_found("from:ail"@),
        // A filter does not read the text, and another word does not read the
        // marks.
        !spec_example_found("has:cat"@),
        !spec_unmarked_found("from:x"@, "say from:x"@),
        !spec_example_found("fox"@),
        !spec_example_found("image"@),
        // Filters and words together, every one of them needed. A filter ends
        // at the space, like any word.
        spec_example_found("from:fox has:image cat"@),
        spec_example_found("cat from:tail"@),
        !spec_example_found("from:fox dog"@),
        !spec_example_found("from:dog cat"@),
        !spec_example_found("from:fox tail"@),
        // Without the colon, or with something before it, a word is looked
        // for in the text; so is one in capitals, which the shell folds.
        spec_unmarked_found("from"@, "from afar"@),
        spec_unmarked_found("has"@, "it has"@),
        spec_unmarked_found("xfrom:y"@, "xfrom:y"@),
        spec_unmarked_found("Has:"@, "Has:"@),
        !spec_found(spec_codes("xhas:i"@), spec_codes(""@), seq![spec_codes("xhas:image"@)]),
        // The mark holds the filter's name too.
        !spec_found(spec_codes("has:image"@), spec_codes(""@), seq![spec_codes("image"@)]),
        spec_found(spec_codes("has:i"@), spec_codes(""@), seq![spec_codes("has:image"@)]),
{
    lemma_ms3_example_filters();
    lemma_ms3_example_queries();
    lemma_ms3_other_texts();
    lemma_ms3_other_marks();
}

/// MS-5. Cutting the list loses nothing that a later cut would keep: a hit
/// put into the first `limit` of a list leaves the same first `limit` as put
/// into the whole list. So the list kept after any number of hits is the
/// first `limit` of all of them, in order.
pub proof fn lemma_ms5_a_cut_list_keeps_what_the_whole_would(hits: Seq<Hit>, hit: Hit, limit: nat)
    requires
        spec_newest_first(hits),
    ensures
        spec_first(spec_put(spec_first(hits, limit), hit), limit) == spec_first(
            spec_put(hits, hit),
            limit,
        ),
        spec_newest_first(spec_put(hits, hit)),
{
    let kept = spec_first(hits, limit);
    lemma_place(hits, hit.time);
    lemma_place(kept, hit.time);
    let cut = spec_place(kept, hit.time);
    if cut < kept.len() {
        assert(kept[cut] == hits[cut]);
    }
}

/// MS-5 in lists written out: each hit is its time and its message.
pub proof fn lemma_ms5_lists_in_values()
    ensures
        spec_first(spec_put(Seq::empty(), spec_hit(7, 1)), 3) == seq![spec_hit(7, 1)],
        // Between an older and a newer one; the last falls off a full list.
        spec_first(spec_put(seq![spec_hit(9, 1), spec_hit(5, 2)], spec_hit(7, 3)), 3) == seq![
            spec_hit(9, 1),
            spec_hit(7, 3),
            spec_hit(5, 2),
        ],
        spec_first(spec_put(seq![spec_hit(9, 1), spec_hit(5, 2)], spec_hit(7, 3)), 2) == seq![
            spec_hit(9, 1),
            spec_hit(7, 3),
        ],
        // Of one time, the one put in earlier first, also at the limit.
        spec_first(spec_put(seq![spec_hit(9, 1), spec_hit(5, 2)], spec_hit(9, 3)), 3) == seq![
            spec_hit(9, 1),
            spec_hit(9, 3),
            spec_hit(5, 2),
        ],
        spec_first(spec_put(seq![spec_hit(9, 1), spec_hit(5, 2)], spec_hit(5, 3)), 2) == seq![
            spec_hit(9, 1),
            spec_hit(5, 2),
        ],
        // Out of order: after the last one that is not older, and the rest as
        // they were.
        spec_first(
            spec_put(seq![spec_hit(3, 1), spec_hit(8, 2), spec_hit(5, 3)], spec_hit(6, 4)),
            4,
        ) == seq![spec_hit(3, 1), spec_hit(8, 2), spec_hit(6, 4), spec_hit(5, 3)],
        // Longer than the limit: cut to it, with the new one where it is
        // among the first and without it where it is not.
        spec_first(
            spec_put(seq![spec_hit(9, 1), spec_hit(5, 2), spec_hit(4, 3)], spec_hit(7, 4)),
            2,
        ) == seq![spec_hit(9, 1), spec_hit(7, 4)],
        spec_first(
            spec_put(seq![spec_hit(9, 1), spec_hit(5, 2), spec_hit(4, 3)], spec_hit(1, 4)),
            2,
        ) == seq![spec_hit(9, 1), spec_hit(5, 2)],
        // A limit of 0.
        spec_first(spec_put(seq![spec_hit(9, 1)], spec_hit(10, 2)), 0) == Seq::<Hit>::empty(),
{
    reveal_with_fuel(spec_place, 4);
}

/// MS-6. A query cut at a space or a tab highlights what either of its parts
/// highlights.
pub proof fn lemma_ms6_a_cut_query_highlights_what_either_part_does(
    first: Seq<u32>,
    code: u32,
    second: Seq<u32>,
    text: Seq<u32>,
    at: int,
)
    requires
        code == 0x20 || code == 0x09,
    ensures
        spec_highlighted(first.push(code) + second, text, at) <==> spec_highlighted(first, text, at)
            || spec_highlighted(second, text, at),
{
    lemma_cut(first, code, second);
}

/// MS-6. A message found by a query with a word that is no filter has
/// something to highlight.
pub proof fn lemma_ms6_what_is_found_by_its_text_is_highlighted(
    query: Seq<u32>,
    start: int,
    end: int,
    text: Seq<u32>,
    marks: Seq<Seq<u32>>,
)
    requires
        spec_found(query, text, marks),
        spec_word_at(query, start, end),
        !spec_filter(query.subrange(start, end)),
    ensures
        exists|at: int| #[trigger] spec_highlighted(query, text, at),
{
    let word = query.subrange(start, end);
    let from = choose|from: int| spec_stands_at(text, word, from);
    assert(spec_highlighted(query, text, from));
}

/// MS-7. One answer: two lists of spans for the same text under the same
/// query are the same list, so the contract leaves nothing of it open.
pub proof fn lemma_ms7_the_spans_are_the_only_ones(
    query: Seq<u32>,
    text: Seq<u32>,
    one: Seq<Span>,
    other: Seq<Span>,
)
    requires
        spec_spans(query, text, one),
        spec_spans(query, text, other),
    ensures
        one == other,
{
    lemma_spans_agree(one, other, one.len() as int);
    lemma_spans_agree(other, one, other.len() as int);
}

proof fn lemma_calc_covers(text: Seq<char>, word: Seq<char>, at: int, low: int)
    requires
        0 <= low,
    ensures
        calc_covers(text, word, at, low) <==> spec_covers(
            spec_codes(text),
            spec_codes(word),
            at,
            low,
        ),
    decreases text.len() + 1 - low,
{
    if low + word.len() <= text.len() {
        lemma_calc_covers(text, word, at, low + 1);
        lemma_stands_codes(text, word, low);
    }
}

proof fn lemma_calc_highlighted(query: Seq<char>, text: Seq<char>, at: int, from: int)
    requires
        0 <= from <= query.len(),
        from == 0 || from == query.len() || calc_blank(query[from - 1]) || calc_blank(query[from]),
    ensures
        calc_highlighted(query, text, at, from) <==> spec_covered(
            spec_codes(query),
            spec_codes(text),
            at,
            from,
            query.len() as int,
        ),
    decreases query.len() - from,
{
    if from < query.len() {
        lemma_calc_only_word(query, from);
        if calc_blank(query[from]) {
            lemma_calc_highlighted(query, text, at, from + 1);
        } else {
            let end = calc_word_end(query, from);
            let word = query.subrange(from, end);
            lemma_calc_word(query, from);
            lemma_filter(spec_codes(word));
            lemma_calc_covers(text, word, at, 0);
            lemma_calc_highlighted(query, text, at, end);
        }
    }
}

proof fn lemma_calc_in_spans(spans: Seq<Span>, at: int, k: int)
    requires
        0 <= k,
    ensures
        calc_in_spans(spans, at, k) <==> exists|i: int|
            k <= i < spans.len() && (#[trigger] spans[i]).start <= at < spans[i].end,
    decreases spans.len() - k,
{
    if k < spans.len() {
        lemma_calc_in_spans(spans, at, k + 1);
    }
}

proof fn lemma_calc_apart(spans: Seq<Span>, len: nat, k: int)
    requires
        0 <= k,
    ensures
        calc_apart(spans, len, k) <==> {
            &&& forall|i: int|
                k <= i < spans.len() ==> (#[trigger] spans[i]).start < spans[i].end <= len
            &&& forall|i: int, j: int|
                k <= i < j < spans.len() ==> (#[trigger] spans[i]).end < (#[trigger] spans[j]).start
        },
    decreases spans.len() - k,
{
    if k < spans.len() {
        lemma_calc_apart(spans, len, k + 1);
    }
}

proof fn lemma_calc_same_places(query: Seq<char>, text: Seq<char>, spans: Seq<Span>, at: int)
    requires
        0 <= at,
    ensures
        calc_same_places(query, text, spans, at) <==> forall|p: int|
            at <= p < text.len() ==> #[trigger] spec_highlighted(
                spec_codes(query),
                spec_codes(text),
                p,
            ) == spec_in_spans(spans, p),
    decreases text.len() - at,
{
    if at < text.len() {
        lemma_calc_same_places(query, text, spans, at + 1);
        lemma_calc_highlighted(query, text, at, 0);
        lemma_covered_is_highlighted(spec_codes(query), spec_codes(text), at);
        lemma_calc_in_spans(spans, at, 0);
    }
}

/// What to highlight is what the computation says.
proof fn lemma_example_spans(query: Seq<char>, text: Seq<char>, spans: Seq<Span>)
    ensures
        spec_example_spans(query, text, spans) == calc_spans(query, text, spans),
{
    lemma_calc_apart(spans, text.len(), 0);
    lemma_calc_same_places(query, text, spans, 0);
}

/// MS-6 and MS-7 in texts written out.
pub proof fn lemma_ms7_spans_in_values()
    ensures
        spec_example_spans("ab"@, "ab"@, seq![spec_span(0, 2)]),
        // Every occurrence, and the places between two stay plain.
        spec_example_spans("ab"@, "ab ab"@, seq![spec_span(0, 2), spec_span(3, 5)]),
        // Occurrences of one word that overlap, and of two words.
        spec_example_spans("aa"@, "aaab"@, seq![spec_span(0, 3)]),
        spec_example_spans("abc bcd"@, "abcde"@, seq![spec_span(0, 4)]),
        // Occurrences that touch are one span and not two.
        spec_example_spans("ab cd"@, "abcd"@, seq![spec_span(0, 4)]),
        !spec_example_spans("ab cd"@, "abcd"@, seq![spec_span(0, 2), spec_span(2, 4)]),
        // A word inside another, and one that the text does not hold.
        spec_example_spans("b abc x"@, "abcd"@, seq![spec_span(0, 3)]),
        // A filter highlights nothing, not even where the text holds it.
        spec_example_spans("has:"@, "has:"@, Seq::empty()),
        spec_example_spans("from:a a"@, "from:a"@, seq![spec_span(5, 6)]),
        // Nothing to look for, and nothing to look in.
        spec_example_spans(""@, "ab"@, Seq::empty()),
        spec_example_spans("ab"@, ""@, Seq::empty()),
{
    reveal_strlit("ab");
    assert(seq!['a', 'b'] =~= "ab"@);
    lemma_example_spans("ab"@, "ab"@, seq![spec_span(0, 2)]);
    assert(calc_spans(seq!['a', 'b'], seq!['a', 'b'], seq![spec_span(0, 2)])) by (compute_only);
    reveal_strlit("ab ab");
    assert(seq!['a', 'b', ' ', 'a', 'b'] =~= "ab ab"@);
    lemma_example_spans("ab"@, "ab ab"@, seq![spec_span(0, 2), spec_span(3, 5)]);
    assert(calc_spans(
        seq!['a', 'b'],
        seq!['a', 'b', ' ', 'a', 'b'],
        seq![spec_span(0, 2), spec_span(3, 5)],
    )) by (compute_only);
    reveal_strlit("aa");
    assert(seq!['a', 'a'] =~= "aa"@);
    reveal_strlit("aaab");
    assert(seq!['a', 'a', 'a', 'b'] =~= "aaab"@);
    lemma_example_spans("aa"@, "aaab"@, seq![spec_span(0, 3)]);
    assert(calc_spans(seq!['a', 'a'], seq!['a', 'a', 'a', 'b'], seq![spec_span(0, 3)]))
        by (compute_only);
    reveal_strlit("abc bcd");
    assert(seq!['a', 'b', 'c', ' ', 'b', 'c', 'd'] =~= "abc bcd"@);
    reveal_strlit("abcde");
    assert(seq!['a', 'b', 'c', 'd', 'e'] =~= "abcde"@);
    lemma_example_spans("abc bcd"@, "abcde"@, seq![spec_span(0, 4)]);
    assert(calc_spans(
        seq!['a', 'b', 'c', ' ', 'b', 'c', 'd'],
        seq!['a', 'b', 'c', 'd', 'e'],
        seq![spec_span(0, 4)],
    )) by (compute_only);
    reveal_strlit("ab cd");
    assert(seq!['a', 'b', ' ', 'c', 'd'] =~= "ab cd"@);
    reveal_strlit("abcd");
    assert(seq!['a', 'b', 'c', 'd'] =~= "abcd"@);
    lemma_example_spans("ab cd"@, "abcd"@, seq![spec_span(0, 4)]);
    assert(calc_spans(
        seq!['a', 'b', ' ', 'c', 'd'],
        seq!['a', 'b', 'c', 'd'],
        seq![spec_span(0, 4)],
    )) by (compute_only);
    lemma_example_spans("ab cd"@, "abcd"@, seq![spec_span(0, 2), spec_span(2, 4)]);
    assert(!calc_spans(
        seq!['a', 'b', ' ', 'c', 'd'],
        seq!['a', 'b', 'c', 'd'],
        seq![spec_span(0, 2), spec_span(2, 4)],
    )) by (compute_only);
    reveal_strlit("b abc x");
    assert(seq!['b', ' ', 'a', 'b', 'c', ' ', 'x'] =~= "b abc x"@);
    lemma_example_spans("b abc x"@, "abcd"@, seq![spec_span(0, 3)]);
    assert(calc_spans(
        seq!['b', ' ', 'a', 'b', 'c', ' ', 'x'],
        seq!['a', 'b', 'c', 'd'],
        seq![spec_span(0, 3)],
    )) by (compute_only);
    reveal_strlit("has:");
    assert(seq!['h', 'a', 's', ':'] =~= "has:"@);
    lemma_example_spans("has:"@, "has:"@, Seq::empty());
    assert(calc_spans(seq!['h', 'a', 's', ':'], seq!['h', 'a', 's', ':'], Seq::empty()))
        by (compute_only);
    reveal_strlit("from:a a");
    assert(seq!['f', 'r', 'o', 'm', ':', 'a', ' ', 'a'] =~= "from:a a"@);
    reveal_strlit("from:a");
    assert(seq!['f', 'r', 'o', 'm', ':', 'a'] =~= "from:a"@);
    lemma_example_spans("from:a a"@, "from:a"@, seq![spec_span(5, 6)]);
    assert(calc_spans(
        seq!['f', 'r', 'o', 'm', ':', 'a', ' ', 'a'],
        seq!['f', 'r', 'o', 'm', ':', 'a'],
        seq![spec_span(5, 6)],
    )) by (compute_only);
    reveal_strlit("");
    assert(Seq::<char>::empty() =~= ""@);
    lemma_example_spans(""@, "ab"@, Seq::empty());
    assert(calc_spans(Seq::<char>::empty(), seq!['a', 'b'], Seq::empty())) by (compute_only);
    lemma_example_spans("ab"@, ""@, Seq::empty());
    assert(calc_spans(seq!['a', 'b'], Seq::<char>::empty(), Seq::empty())) by (compute_only);
}

/// MS-8 in numbers: where the part of a text begins.
pub proof fn lemma_ms8_parts_in_values()
    ensures
        spec_excerpt_start(100, Some(spec_span(50, 53)), 20) == 45,
        // That was a quarter of 20 before the span. Rounded down, a quarter of
        // 7 is 1, and of 3 it is 0.
        spec_excerpt_start(100, Some(spec_span(50, 53)), 7) == 49,
        spec_excerpt_start(100, Some(spec_span(50, 53)), 3) == 50,
        // Near the text's start and its end, up to each.
        spec_excerpt_start(100, Some(spec_span(4, 6)), 20) == 0,
        spec_excerpt_start(100, Some(spec_span(5, 6)), 20) == 0,
        spec_excerpt_start(100, Some(spec_span(6, 8)), 20) == 1,
        spec_excerpt_start(100, Some(spec_span(85, 86)), 20) == 80,
        spec_excerpt_start(100, Some(spec_span(84, 86)), 20) == 79,
        spec_excerpt_start(100, Some(spec_span(99, 100)), 20) == 80,
        // A span longer than the part, and one outside the text.
        spec_excerpt_start(100, Some(spec_span(50, 90)), 20) == 45,
        spec_excerpt_start(100, Some(spec_span(400, 401)), 20) == 80,
        // No span, a text that just fits, and one that just does not.
        spec_excerpt_start(100, None, 20) == 0,
        spec_excerpt_start(20, Some(spec_span(15, 18)), 20) == 0,
        spec_excerpt_start(21, Some(spec_span(15, 18)), 20) == 1,
{
}

/// MS-9 in edits written out: whether each is valid, and its time.
pub proof fn lemma_ms9_edits_in_values()
    ensures
        spec_standing(seq![spec_edit(true, 0)]) == Some(0int),
        // The latest, wherever it is listed.
        spec_standing(seq![spec_edit(true, 5), spec_edit(true, 9), spec_edit(true, 7)]) == Some(
            1int,
        ),
        spec_standing(seq![spec_edit(true, 9), spec_edit(true, 5)]) == Some(0int),
        // Of equal times the last listed.
        spec_standing(seq![spec_edit(true, 9), spec_edit(true, 9), spec_edit(true, 5)]) == Some(
            1int,
        ),
        // An edit that is not valid counts for nothing, however late.
        spec_standing(seq![spec_edit(true, 5), spec_edit(false, 9)]) == Some(0int),
        spec_standing(seq![spec_edit(false, 9), spec_edit(true, 9), spec_edit(false, 9)]) == Some(
            1int,
        ),
        // None where none is valid.
        spec_standing(seq![spec_edit(false, 5), spec_edit(false, 6)]) is None,
        spec_standing(Seq::empty()) is None,
{
    reveal_with_fuel(spec_standing, 4);
}

} // verus!
