// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! What an index of the messages is asked for a query (D890).
//!
//! Part of component 103 of
//! [verification.md](../../../../docs/verification.md), properties MS-12 to
//! MS-14. The index names the messages whose text holds three given code
//! points in a row. [`lookups`] says which to ask it for, so that no message
//! that [`message_found`](super::message_found) finds is passed over, and
//! [`reads_senders`] whether the names of the senders are needed.
use super::{between_words, is_filter, word_end};
#[cfg(verus_only)]
use super::{
    lemma_filter, lemma_one_word, lemma_stands, lemma_word_end, spec_begins_with,
    spec_between_words, spec_filter, spec_finds, spec_found, spec_stands_at, spec_word_at,
};
use vstd::prelude::*;
use vstd::slice::slice_subrange;

verus! {

/// MS-12. Whether a text holds a run of code points, unbroken.
pub closed spec fn spec_holds(text: Seq<u32>, run: Seq<u32>) -> bool {
    exists|at: int| spec_stands_at(text, run, at)
}

/// MS-14. Whether two messages' marks differ in nothing but their senders:
/// what one has beside marks that begin with `from:`, the other has too.
pub closed spec fn spec_alike_but_senders(one: Seq<Seq<u32>>, other: Seq<Seq<u32>>) -> bool {
    forall|mark: Seq<u32>|
        !spec_sender_mark(mark) ==> (#[trigger] one.contains(mark) <==> #[trigger] other.contains(
            mark,
        ))
}

/// MS-12. Whether three code points of the query from place `at` on are a run
/// to look up: they stand in one word, and the word is no filter.
pub closed spec fn spec_lookup(query: Seq<u32>, at: int) -> bool {
    exists|start: int, end: int|
        {
            &&& #[trigger] spec_word_at(query, start, end)
            &&& !spec_filter(query.subrange(start, end))
            &&& start <= at
            &&& at + 3 <= end
        }
}

/// MS-14. Whether a mark is one of a sender: it begins with `from:`.
pub closed spec fn spec_sender_mark(mark: Seq<u32>) -> bool {
    spec_begins_with(mark, seq![0x66u32, 0x72u32, 0x6fu32, 0x6du32, 0x3au32])
}

/// MS-14. Whether the query asks who sent a message: a word of it begins with
/// `from:`.
pub closed spec fn spec_reads_senders(query: Seq<u32>) -> bool {
    exists|start: int, end: int| #[trigger]
        spec_word_at(query, start, end) && spec_sender_mark(query.subrange(start, end))
}

/// Names the places of the query whose three code points an index of a
/// message's text is asked for: every message the query finds holds each of
/// them, so a message that lacks one need not be looked at.
///
/// - MS-12: each place begins three code points of one word that is no
///   filter; the places rise; there are at most `most`; and when there are
///   fewer than `most`, no such place is left out. A message the query finds
///   holds the three code points of each as one unbroken run, whatever its
///   marks.
/// - MS-13: none is answered for a query whose words are all filters or
///   shorter than three code points. The index can then rule out nothing, and
///   every message has to be looked at.
/// - MS-11: the function has no precondition and never panics.
pub fn lookups(query: &[u32], most: usize) -> (places: Vec<usize>)
    ensures
        places@.len() <= most,
        forall|k: int| 0 <= k < places@.len() ==> spec_lookup(query@, #[trigger] places@[k] as int),
        forall|j: int, k: int|
            0 <= j < k < places@.len() ==> (#[trigger] places@[j]) < (#[trigger] places@[k]),
        places@.len() < most ==> forall|at: int| #[trigger]
            spec_lookup(query@, at) ==> exists|k: int|
                0 <= k < places@.len() && #[trigger] places@[k] == at,
        // MS-12. What a message found must hold.
        forall|k: int, text: Seq<u32>, marks: Seq<Seq<u32>>|
            0 <= k < places@.len() && #[trigger] spec_found(query@, text, marks) ==> spec_holds(
                text,
                query@.subrange(#[trigger] places@[k] as int, places@[k] + 3),
            ),
        // MS-12. None of the three stands between words.
        forall|k: int|
            0 <= k < places@.len() ==> (#[trigger] places@[k]) + 3 <= query@.len() && forall|i: int|

                places@[k] <= i < places@[k] + 3 ==> (#[trigger] query@[i]) != 0x20 && query@[i]
                    != 0x09,
        // MS-13. Two code points between spaces or tabs are never looked up.
        (forall|i: int|
            0 <= i && i + 3 <= query@.len() ==> {
                ||| (#[trigger] query@[i]) == 0x20 || query@[i] == 0x09
                ||| query@[i + 1] == 0x20 || query@[i + 1] == 0x09
                ||| query@[i + 2] == 0x20 || query@[i + 2] == 0x09
            }) ==> places@.len() == 0,
        // MS-12 and MS-13. A query that is one word: every place of it that
        // two more follow, from the first on; none of a filter.
        query@.len() > 0 && (forall|k: int|
            0 <= k < query@.len() ==> (#[trigger] query@[k]) != 0x20 && query@[k] != 0x09) ==> {
            let filter = {
                ||| query@.len() >= 5 && query@[0] == 0x66 && query@[1] == 0x72 && query@[2] == 0x6f
                    && query@[3] == 0x6d && query@[4] == 0x3a
                ||| query@.len() >= 4 && query@[0] == 0x68 && query@[1] == 0x61 && query@[2] == 0x73
                    && query@[3] == 0x3a
            };
            &&& filter || query@.len() < 3 ==> places@.len() == 0
            &&& !filter && query@.len() >= 3 ==> places@.len() == if query@.len() - 2 < most {
                query@.len() - 2
            } else {
                most as int
            }
        },
{
    let mut places: Vec<usize> = Vec::new();
    let mut at: usize = 0;
    let mut full = false;
    while at < query.len() && !full
        invariant
            at <= query@.len(),
            at == 0 || at == query@.len() || spec_between_words(query@[at - 1])
                || spec_between_words(query@[at as int]),
            places@.len() <= most,
            full ==> places@.len() == most,
            forall|k: int|
                0 <= k < places@.len() ==> spec_lookup(query@, #[trigger] places@[k] as int)
                    && places@[k] < at,
            forall|j: int, k: int|
                0 <= j < k < places@.len() ==> (#[trigger] places@[j]) < (#[trigger] places@[k]),
            !full ==> forall|p: int| #[trigger]
                spec_lookup(query@, p) && p < at ==> exists|k: int|
                    0 <= k < places@.len() && #[trigger] places@[k] == p,
        decreases query@.len() - at, !full as int,
    {
        if between_words(query[at]) {
            proof {
                lemma_lookup_here(query@, at as int);
            }
            at += 1;
        } else {
            let end = word_end(query, at);
            proof {
                lemma_lookup_word(query@, at as int, end as int);
            }
            let ghost before = places@;
            if !is_filter(slice_subrange(query, at, end)) {
                full = look_up_word(Ghost(query@), at, end, most, &mut places);
            }
            proof {
                if !full {
                    assert forall|p: int| #[trigger]
                        spec_lookup(query@, p) && p < end implies exists|k: int|
                        0 <= k < places@.len() && #[trigger] places@[k] == p by {
                        if p < at {
                            let k = choose|k: int|
                                0 <= k < before.len() && #[trigger] before[k] == p;
                            assert(places@[k] == p);
                        }
                    }
                }
            }
            at = end;
        }
    }
    proof {
        assert forall|p: int| #[trigger] spec_lookup(query@, p) implies p < query@.len() by {}
        lemma_lookups_stand(query@, places@);
        if places@.len() > 0 {
            let first = places@[0] as int;
            assert(query@[first] != 0x20 && query@[first] != 0x09);
        }
        if query@.len() > 0 && forall|k: int|
            0 <= k < query@.len() ==> (#[trigger] query@[k]) != 0x20 && query@[k] != 0x09 {
            lemma_lookups_of_one_word(query@, places@, most as int);
            lemma_filter(query@);
        }
    }
    places
}

/// Puts the places of one word into the list [`lookups`] makes, until there
/// are `most`. Answers whether one was left out.
fn look_up_word(
    Ghost(query): Ghost<Seq<u32>>,
    start: usize,
    end: usize,
    most: usize,
    places: &mut Vec<usize>,
) -> (full: bool)
    requires
        spec_word_at(query, start as int, end as int),
        !spec_filter(query.subrange(start as int, end as int)),
        old(places)@.len() <= most,
        forall|k: int| 0 <= k < old(places)@.len() ==> #[trigger] old(places)@[k] < start,
        forall|j: int, k: int|
            0 <= j < k < old(places)@.len() ==> (#[trigger] old(places)@[j]) < (#[trigger] old(
                places,
            )@[k]),
    ensures
        final(places)@.len() <= most,
        full ==> final(places)@.len() == most,
        final(places)@.len() >= old(places)@.len(),
        forall|k: int|
            0 <= k < old(places)@.len() ==> #[trigger] final(places)@[k] == old(places)@[k],
        forall|k: int|
            old(places)@.len() <= k < final(places)@.len() ==> start <= #[trigger] final(places)@[k]
                && final(places)@[k] + 3 <= end,
        forall|j: int, k: int|
            0 <= j < k < final(places)@.len() ==> (#[trigger] final(places)@[j]) < (
            #[trigger] final(places)@[k]),
        !full ==> forall|p: int| #[trigger]
            spec_lookup(query, p) && start <= p < end ==> exists|k: int|
                0 <= k < final(places)@.len() && #[trigger] final(places)@[k] == p,
{
    let mut at = start;
    let ghost before = places@;
    while end - at >= 3
        invariant
            start <= at <= end,
            before == old(places)@,
            before.len() <= places@.len() <= most,
            forall|k: int| 0 <= k < before.len() ==> #[trigger] places@[k] == before[k],
            forall|k: int|
                before.len() <= k < places@.len() ==> start <= #[trigger] places@[k] < at
                    && places@[k] + 3 <= end,
            forall|k: int|
                0 <= k < places@.len() ==> #[trigger] places@[k] < at || places@[k] < start,
            forall|k: int| 0 <= k < before.len() ==> #[trigger] before[k] < start,
            forall|j: int, k: int|
                0 <= j < k < places@.len() ==> (#[trigger] places@[j]) < (#[trigger] places@[k]),
            at == start || places@.len() == before.len() + (at - start),
            at == start ==> places@.len() == before.len(),
            forall|k: int|
                before.len() <= k < places@.len() ==> #[trigger] places@[k] == start + (k
                    - before.len()),
        decreases end - at,
    {
        if places.len() == most {
            return true;
        }
        places.push(at);
        at += 1;
    }
    proof {
        lemma_lookup_word(query, start as int, end as int);
        assert forall|p: int| #[trigger] spec_lookup(query, p) && start <= p < end implies exists|
            k: int,
        |
            0 <= k < places@.len() && #[trigger] places@[k] == p by {
            assert(places@[before.len() + (p - start)] == p);
        }
    }
    false
}

/// Decides whether a query asks who sent a message, so that the shell reads
/// the names of a room's members only for a query that does.
///
/// MS-14: yes exactly when a word of the query begins with `from:`. When the
/// answer is no, whether the query finds a message does not depend on the
/// message's marks of its sender. MS-11: the function has no precondition and
/// never panics.
pub fn reads_senders(query: &[u32]) -> (reads: bool)
    ensures
        reads == spec_reads_senders(query@),
        !reads ==> forall|text: Seq<u32>, one: Seq<Seq<u32>>, other: Seq<Seq<u32>>|
            spec_alike_but_senders(one, other) ==> #[trigger] spec_found(query@, text, one)
                == #[trigger] spec_found(query@, text, other),
        // In the query's code points: `from:` somewhere, with nothing, a space
        // or a tab before it.
        reads <==> exists|at: int|
            0 <= at && at + 5 <= query@.len() && (#[trigger] query@[at]) == 0x66 && query@[at + 1]
                == 0x72 && query@[at + 2] == 0x6f && query@[at + 3] == 0x6d && query@[at + 4]
                == 0x3a && (at == 0 || query@[at - 1] == 0x20 || query@[at - 1] == 0x09),
{
    let mut at: usize = 0;
    while at < query.len()
        invariant
            at <= query@.len(),
            forall|p: int| 0 <= p < at ==> !#[trigger] spec_asks_from(query@, p),
        decreases query@.len() - at,
    {
        if query.len() - at >= 5 && query[at] == 0x66 && query[at + 1] == 0x72 && query[at + 2]
            == 0x6f && query[at + 3] == 0x6d && query[at + 4] == 0x3a && (at == 0 || between_words(
            query[at - 1],
        )) {
            proof {
                assert(spec_asks_from(query@, at as int));
                lemma_reads_senders(query@);
            }
            return true;
        }
        at += 1;
    }
    proof {
        lemma_reads_senders(query@);
        lemma_senders_unread(query@);
    }
    false
}

/// Whether a word that begins with `from:` begins at this place of the query.
spec fn spec_asks_from(query: Seq<u32>, at: int) -> bool {
    &&& 0 <= at
    &&& at + 5 <= query.len()
    &&& query[at] == 0x66
    &&& query[at + 1] == 0x72
    &&& query[at + 2] == 0x6f
    &&& query[at + 3] == 0x6d
    &&& query[at + 4] == 0x3a
    &&& at == 0 || spec_between_words(query[at - 1])
}

/// The words that begin with `from:` are where the query's code points say.
proof fn lemma_reads_senders(query: Seq<u32>)
    ensures
        spec_reads_senders(query) <==> exists|at: int| #[trigger] spec_asks_from(query, at),
        spec_reads_senders(query) <==> exists|at: int|
            0 <= at && at + 5 <= query.len() && (#[trigger] query[at]) == 0x66 && query[at + 1]
                == 0x72 && query[at + 2] == 0x6f && query[at + 3] == 0x6d && query[at + 4] == 0x3a
                && (at == 0 || query[at - 1] == 0x20 || query[at - 1] == 0x09),
{
    let from = seq![0x66u32, 0x72u32, 0x6fu32, 0x6du32, 0x3au32];
    if spec_reads_senders(query) {
        let (start, end) = choose|start: int, end: int| #[trigger]
            spec_word_at(query, start, end) && spec_sender_mark(query.subrange(start, end));
        let word = query.subrange(start, end);
        lemma_stands(word, from, 0);
        assert(word[0] == from[0] && word[1] == from[1] && word[2] == from[2] && word[3] == from[3]
            && word[4] == from[4]);
        assert(spec_asks_from(query, start));
    }
    if exists|at: int| #[trigger] spec_asks_from(query, at) {
        let at = choose|at: int| #[trigger] spec_asks_from(query, at);
        let end = lemma_word_end(query, at);
        assert(spec_word_at(query, at, end)) by {
            assert forall|k: int| at <= k < end implies !spec_between_words(
                #[trigger] query[k],
            ) by {}
        }
        assert(end >= at + 5) by {
            if end < at + 5 {
                assert(spec_between_words(query[end]));
            }
        }
        let word = query.subrange(at, end);
        lemma_stands(word, from, 0);
        assert(spec_stands_at(word, from, 0));
        assert(spec_sender_mark(word));
    }
    assert forall|at: int|
        0 <= at && at + 5 <= query.len() && (#[trigger] query[at]) == 0x66 && query[at + 1] == 0x72
            && query[at + 2] == 0x6f && query[at + 3] == 0x6d && query[at + 4] == 0x3a && (at == 0
            || query[at - 1] == 0x20 || query[at - 1] == 0x09) implies spec_asks_from(
        query,
        at,
    ) by {}
}

/// A query that does not ask for a sender finds messages alike whose marks
/// differ in their senders alone.
proof fn lemma_senders_unread(query: Seq<u32>)
    ensures
        !spec_reads_senders(query) ==> forall|
            text: Seq<u32>,
            one: Seq<Seq<u32>>,
            other: Seq<Seq<u32>>,
        |
            spec_alike_but_senders(one, other) ==> #[trigger] spec_found(query, text, one)
                == #[trigger] spec_found(query, text, other),
{
    if !spec_reads_senders(query) {
        assert forall|text: Seq<u32>, one: Seq<Seq<u32>>, other: Seq<Seq<u32>>|
            spec_alike_but_senders(one, other) implies #[trigger] spec_found(query, text, one)
            == #[trigger] spec_found(query, text, other) by {
            assert forall|start: int, end: int| #[trigger]
                spec_word_at(query, start, end) implies spec_finds(
                query.subrange(start, end),
                text,
                one,
            ) == spec_finds(query.subrange(start, end), text, other) by {
                let word = query.subrange(start, end);
                if spec_filter(word) {
                    lemma_finds_alike(word, text, one, other);
                    lemma_finds_alike(word, text, other, one);
                }
            }
        }
    }
}

/// A filter that asks for no sender and finds one message finds another whose
/// marks differ in the senders alone.
proof fn lemma_finds_alike(word: Seq<u32>, text: Seq<u32>, one: Seq<Seq<u32>>, other: Seq<Seq<u32>>)
    requires
        spec_filter(word),
        !spec_sender_mark(word),
        spec_alike_but_senders(one, other),
    ensures
        spec_finds(word, text, one) ==> spec_finds(word, text, other),
{
    if spec_finds(word, text, one) {
        let m = choose|m: int| 0 <= m < one.len() && spec_begins_with(#[trigger] one[m], word);
        let mark = one[m];
        let from = seq![0x66u32, 0x72u32, 0x6fu32, 0x6du32, 0x3au32];
        lemma_filter(word);
        lemma_stands(mark, word, 0);
        lemma_stands(mark, from, 0);
        assert(mark[0] == word[0]);
        if spec_sender_mark(mark) {
            assert(mark[0] == from[0]);
            lemma_stands(word, from, 0);
        }
        assert(one.contains(mark));
        assert(other.contains(mark));
        let n = choose|n: int| 0 <= n < other.len() && other[n] == mark;
        assert(spec_begins_with(other[n], word));
    }
}

/// A place between words begins nothing to look up.
proof fn lemma_lookup_here(query: Seq<u32>, at: int)
    requires
        0 <= at < query.len(),
        spec_between_words(query[at]),
    ensures
        !spec_lookup(query, at),
{
}

/// What there is to look up in a word: every place of it that two more
/// follow, unless it is a filter.
proof fn lemma_lookup_word(query: Seq<u32>, start: int, end: int)
    requires
        spec_word_at(query, start, end),
    ensures
        forall|p: int|
            start <= p < end ==> (#[trigger] spec_lookup(query, p) <==> !spec_filter(
                query.subrange(start, end),
            ) && p + 3 <= end),
{
    assert forall|p: int| start <= p < end implies (#[trigger] spec_lookup(query, p)
        <==> !spec_filter(query.subrange(start, end)) && p + 3 <= end) by {
        if spec_lookup(query, p) {
            let (from, to) = choose|from: int, to: int|
                {
                    &&& #[trigger] spec_word_at(query, from, to)
                    &&& !spec_filter(query.subrange(from, to))
                    &&& from <= p
                    &&& p + 3 <= to
                };
            lemma_one_word_at(query, start, end, from, to, p);
        }
    }
}

/// Two words over one place are one word.
proof fn lemma_one_word_at(query: Seq<u32>, start: int, end: int, from: int, to: int, place: int)
    requires
        spec_word_at(query, start, end),
        spec_word_at(query, from, to),
        start <= place < end,
        from <= place < to,
    ensures
        start == from,
        end == to,
{
    if start < from {
        assert(spec_between_words(query[from - 1]));
    }
    if from < start {
        assert(spec_between_words(query[start - 1]));
    }
    if end < to {
        assert(spec_between_words(query[end]));
    }
    if to < end {
        assert(spec_between_words(query[to]));
    }
}

/// A message that a query finds holds what stands at each place looked up,
/// and none of it stands between words.
proof fn lemma_lookups_stand(query: Seq<u32>, places: Seq<usize>)
    requires
        forall|k: int| 0 <= k < places.len() ==> spec_lookup(query, #[trigger] places[k] as int),
    ensures
        forall|k: int, text: Seq<u32>, marks: Seq<Seq<u32>>|
            0 <= k < places.len() && #[trigger] spec_found(query, text, marks) ==> spec_holds(
                text,
                query.subrange(#[trigger] places[k] as int, places[k] + 3),
            ),
        forall|k: int|
            0 <= k < places.len() ==> (#[trigger] places[k]) + 3 <= query.len() && forall|i: int|
                places[k] <= i < places[k] + 3 ==> (#[trigger] query[i]) != 0x20 && query[i]
                    != 0x09,
{
    assert forall|k: int, text: Seq<u32>, marks: Seq<Seq<u32>>|
        0 <= k < places.len() && #[trigger] spec_found(query, text, marks) implies spec_holds(
        text,
        query.subrange(#[trigger] places[k] as int, places[k] + 3),
    ) by {
        let at = places[k] as int;
        assert(spec_lookup(query, at));
        let (start, end) = choose|start: int, end: int|
            {
                &&& #[trigger] spec_word_at(query, start, end)
                &&& !spec_filter(query.subrange(start, end))
                &&& start <= at
                &&& at + 3 <= end
            };
        let word = query.subrange(start, end);
        assert(spec_finds(word, text, marks));
        let from = choose|from: int| spec_stands_at(text, word, from);
        let run = query.subrange(at, at + 3);
        assert(text.subrange(from + (at - start), from + (at - start) + 3) =~= run) by {
            lemma_stands(text, word, from);
            assert forall|i: int| 0 <= i < 3 implies text[from + (at - start) + i] == run[i] by {
                assert(text[from + (at - start + i)] == word[at - start + i]);
            }
        }
        assert(spec_stands_at(text, run, from + (at - start)));
    }
    assert forall|k: int| 0 <= k < places.len() implies (#[trigger] places[k]) + 3 <= query.len()
        && forall|i: int|
        places[k] <= i < places[k] + 3 ==> (#[trigger] query[i]) != 0x20 && query[i] != 0x09 by {
        assert(spec_lookup(query, places[k] as int));
    }
}

/// The places looked up of a query that is one word.
proof fn lemma_lookups_of_one_word(query: Seq<u32>, places: Seq<usize>, most: int)
    requires
        places.len() <= most,
        forall|k: int| 0 <= k < places.len() ==> spec_lookup(query, #[trigger] places[k] as int),
        forall|j: int, k: int|
            0 <= j < k < places.len() ==> (#[trigger] places[j]) < (#[trigger] places[k]),
        places.len() < most ==> forall|at: int| #[trigger]
            spec_lookup(query, at) ==> exists|k: int|
                0 <= k < places.len() && #[trigger] places[k] == at,
        query.len() > 0,
        forall|k: int| 0 <= k < query.len() ==> !spec_between_words(#[trigger] query[k]),
    ensures
        spec_filter(query) || query.len() < 3 ==> places.len() == 0,
        !spec_filter(query) && query.len() >= 3 ==> places.len() == if query.len() - 2 < most {
            query.len() - 2
        } else {
            most
        },
{
    lemma_one_word(query);
    let count = query.len() - 2;
    lemma_lookup_word(query, 0, query.len() as int);
    if places.len() > 0 {
        let first = places[0] as int;
        assert(spec_lookup(query, first));
        assert(!spec_filter(query) && query.len() >= 3);
    }
    if !spec_filter(query) && query.len() >= 3 {
        lemma_rising(places, places.len() as int);
        if places.len() > 0 {
            let last = places.len() - 1;
            assert(places[last] >= last);
            assert(spec_lookup(query, places[last] as int));
        }
        if places.len() < most && places.len() < count {
            lemma_no_gap(query, places, places.len() as int);
            assert(spec_lookup(query, places.len() as int));
            let k = choose|k: int| 0 <= k < places.len() && #[trigger] places[k] == places.len();
            assert(places[k] == k);
        }
    }
}

/// Numbers that rise are each at least their place.
proof fn lemma_rising(places: Seq<usize>, upto: int)
    requires
        0 <= upto <= places.len(),
        forall|j: int, k: int|
            0 <= j < k < places.len() ==> (#[trigger] places[j]) < (#[trigger] places[k]),
    ensures
        forall|k: int| 0 <= k < upto ==> #[trigger] places[k] >= k,
    decreases upto,
{
    if upto > 0 {
        lemma_rising(places, upto - 1);
        if upto > 1 {
            assert(places[upto - 2] < places[upto - 1]);
        }
    }
}

/// Where every place of a word is looked up, none is passed over.
proof fn lemma_no_gap(query: Seq<u32>, places: Seq<usize>, upto: int)
    requires
        0 <= upto <= places.len() < query.len() - 2,
        forall|p: int| 0 <= p < query.len() - 2 ==> #[trigger] spec_lookup(query, p),
        forall|j: int, k: int|
            0 <= j < k < places.len() ==> (#[trigger] places[j]) < (#[trigger] places[k]),
        forall|at: int| #[trigger]
            spec_lookup(query, at) ==> exists|k: int|
                0 <= k < places.len() && #[trigger] places[k] == at,
    ensures
        forall|k: int| 0 <= k < upto ==> #[trigger] places[k] == k,
    decreases upto,
{
    if upto > 0 {
        lemma_no_gap(query, places, upto - 1);
        lemma_rising(places, places.len() as int);
        let at = upto - 1;
        assert(spec_lookup(query, at));
        let k = choose|k: int| 0 <= k < places.len() && #[trigger] places[k] == at;
        if k < at {
            assert(places[k] == k);
        }
        if k > at {
            assert(places[at] < places[k]);
            assert(places[at] >= at);
        }
    }
}

} // verus!
