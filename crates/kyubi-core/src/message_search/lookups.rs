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
#[cfg(verus_only)]
use super::{spec_begins_with, spec_filter, spec_found, spec_stands_at, spec_word_at};
use vstd::prelude::*;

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
    Vec::new()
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
    false
}

} // verus!
