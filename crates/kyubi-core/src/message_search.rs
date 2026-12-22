// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Message search: which messages a query finds, which results are kept,
//! what is highlighted and which part of a long message is shown (D360,
//! D361).
//!
//! Component 103 of [verification.md](../../../docs/verification.md),
//! properties MS-1 to MS-11.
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
use vstd::prelude::*;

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

/// MS-10. Whether the pages loaded so far brought a message older than every
/// one known before them.
pub closed spec fn spec_brought_older(known: Option<u64>, oldest: Option<u64>) -> bool {
    match (known, oldest) {
        (_, None) => false,
        (None, Some(_)) => true,
        (Some(before), Some(now)) => now < before,
    }
}

/// MS-10. Whether another page is asked for.
pub closed spec fn spec_loads_on(
    known: Option<u64>,
    oldest: Option<u64>,
    reached_start: bool,
    left: u32,
) -> bool {
    !reached_start && left > 0 && !spec_brought_older(known, oldest)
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
    /// Whether the edit may change the message at all: matrix-sdk's answer
    /// (the same sender, the same type, encrypted if the message is, and the
    /// rest of Matrix's rules).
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
    let _ = (query, text, marks);
    false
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
    let _ = (hits, hit, limit);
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
            #![trigger text@[at]]
            0 <= at < text@.len() ==> ((exists|k: int|
                0 <= k < spans@.len() && (#[trigger] spans@[k]).start <= at < spans@[k].end)
                <==> exists|before: Seq<u32>, after: Seq<u32>|
                text@ == #[trigger] (before + query@ + after) && before.len() <= at < before.len()
                    + query@.len()),
{
    let _ = (query, text);
    Vec::new()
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
    let _ = (len, first, width);
    Span { start: 0, end: 0 }
}

/// Decides which edit of a message stands, as a place into `edits`.
///
/// MS-9: of the valid edits the one with the greatest time, and of those with
/// that time the last listed; none exactly when no edit is valid, and then
/// the message stands as it was sent. MS-11: the function has no precondition
/// and never panics.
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
    let _ = edits;
    None
}

/// Decides whether a search that was asked to load older messages of a room
/// asks for another page. `known` is the time of the oldest message known
/// before the first page, and `oldest` that of the oldest known now, each none
/// where no message is known; `reached_start` says whether the room's start
/// was reached, and `left` how many pages it may still ask for.
///
/// MS-10: not when the room's start was reached, not when no page is left,
/// and not once a page brought a message older than every one known before;
/// otherwise yes. MS-11: the function has no precondition and never panics.
pub fn loads_on(known: Option<u64>, oldest: Option<u64>, reached_start: bool, left: u32) -> (asks:
    bool)
    ensures
        asks == spec_loads_on(known, oldest, reached_start, left),
        reached_start ==> !asks,
        left == 0 ==> !asks,
        // An older message, or the first at all, was brought.
        oldest is Some && known is None ==> !asks,
        oldest matches Some(now) ==> known matches Some(before) ==> now < before ==> !asks,
        // No message is known yet, or none older than before.
        !reached_start && left >= 1 && oldest is None ==> asks,
        !reached_start && left >= 1 ==> (oldest matches Some(now) ==> known matches Some(before)
            ==> now >= before ==> asks),
{
    let _ = (known, oldest, reached_start, left);
    false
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
}

} // verus!
