// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The quick switcher's list (D370): which of the places it could go to it
//! shows for what is typed, and in which order.
//!
//! Component 104 of [verification.md](../../../docs/verification.md),
//! properties QS-1 to QS-8. The shell gathers the places (rooms, spaces, open
//! panels and views), folds the case of their names and words into code
//! points (EX-3) and calls [`switcher_order`] with the query and with the
//! places focused in this window, which it reads from the layout's jump list
//! ([`Layout::visited`](crate::layout::Layout::visited), LT-58). The answer
//! holds indices into the places, the first to show first. Which text a query
//! finds, and how well, is component 15's: KT-9 and KT-11, the rule of
//! [`rank`](crate::keys::rank).
//!
//! Names and words are a user's text: nothing here is written to a log.
#[cfg(verus_only)]
use crate::keys::{is_subsequence, score};
use vstd::prelude::*;

verus! {

/// QS-1. Whether a query admits places of a kind: one that starts with `#`
/// (`0x23`) rooms alone, one that starts with `@` (`0x40`) direct messages
/// alone, and any other every place.
pub closed spec fn spec_admits(query: Seq<u32>, kind: PlaceKind) -> bool {
    if query.len() > 0 && query[0] == 0x23 {
        kind is Room
    } else if query.len() > 0 && query[0] == 0x40 {
        kind is Direct
    } else {
        true
    }
}

/// QS-1. What of a query is matched: all of it, but the first code point
/// where that is `#` or `@`.
pub closed spec fn spec_matched(query: Seq<u32>) -> Seq<u32> {
    if query.len() > 0 && (query[0] == 0x23 || query[0] == 0x40) {
        query.drop_first()
    } else {
        query
    }
}

/// QS-2. Whether the place `i` is listed: the query admits its kind, and what
/// is matched is a subsequence of its name or of its words.
pub closed spec fn spec_listed(query: Seq<u32>, places: Seq<Place>, i: usize) -> bool {
    &&& i < places.len()
    &&& spec_admits(query, places[i as int].kind)
    &&& is_subsequence(spec_matched(query), places[i as int].name@) || is_subsequence(
        spec_matched(query),
        places[i as int].words@,
    )
}

/// QS-3. Whether a place that was focused may stand in front: it is one of
/// the places, the query admits its kind, and the focus is not in it now.
/// Whether what is typed finds it makes no difference.
pub closed spec fn spec_counts(
    query: Seq<u32>,
    places: Seq<Place>,
    here: Option<usize>,
    i: usize,
) -> bool {
    i < places.len() && spec_admits(query, places[i as int].kind) && here != Some(i)
}

/// QS-3. The places focused last, the latest first, once `found` has been
/// taken from what followed `been`: from the end of `been`, each place that
/// counts and is not found yet, until [`FRONT`] are.
pub closed spec fn spec_front_after(
    query: Seq<u32>,
    places: Seq<Place>,
    been: Seq<usize>,
    here: Option<usize>,
    found: Seq<usize>,
) -> Seq<usize>
    decreases been.len(),
{
    if been.len() == 0 || found.len() >= FRONT {
        found
    } else if spec_counts(query, places, here, been.last()) && !found.contains(been.last()) {
        spec_front_after(query, places, been.drop_last(), here, found.push(been.last()))
    } else {
        spec_front_after(query, places, been.drop_last(), here, found)
    }
}

/// QS-3. The places that stand in front, the one focused last first.
pub closed spec fn spec_front(
    query: Seq<u32>,
    places: Seq<Place>,
    been: Seq<usize>,
    here: Option<usize>,
) -> Seq<usize> {
    spec_front_after(query, places, been, here, Seq::empty())
}

/// QS-4. Which part of the base order a place stands in: 4, the last, for the
/// place the focus is in, whatever else holds of it; 0 for the places focused
/// last; 1 with a mention; 2 with something unread; and 3 for the others.
pub closed spec fn spec_part(
    query: Seq<u32>,
    places: Seq<Place>,
    been: Seq<usize>,
    here: Option<usize>,
    i: usize,
) -> int {
    if here == Some(i) {
        4
    } else if spec_front(query, places, been, here).contains(i) {
        0
    } else if places[i as int].mentions {
        1
    } else if places[i as int].unread {
        2
    } else {
        3
    }
}

/// QS-4. Whether place `i` stands before place `j` in the base order: in an
/// earlier part, or in the same one, where the front has its own order and
/// every other part the order of the indices.
pub closed spec fn spec_base_before(
    query: Seq<u32>,
    places: Seq<Place>,
    been: Seq<usize>,
    here: Option<usize>,
    i: usize,
    j: usize,
) -> bool {
    let front = spec_front(query, places, been, here);
    let part_i = spec_part(query, places, been, here, i);
    let part_j = spec_part(query, places, been, here, j);
    if part_i != part_j {
        part_i < part_j
    } else if part_i == 0 {
        front.index_of(i) < front.index_of(j)
    } else {
        i < j
    }
}

/// QS-5. How well what is matched finds a place: by the score of its name
/// (KT-11) where that has it, and by the score of its words otherwise.
pub closed spec fn spec_found_score(query: Seq<u32>, place: Place) -> int {
    if is_subsequence(spec_matched(query), place.name@) {
        score(spec_matched(query), place.name@)
    } else {
        score(spec_matched(query), place.words@)
    }
}

/// QS-5 and QS-6. Whether place `i` stands before place `j`. With nothing to
/// match, by the base order. Otherwise a place found by its name stands before
/// one found by its words alone; of two found the same way the one with the
/// higher score stands first; and of two with one score the base order
/// decides.
pub closed spec fn spec_stands_before(
    query: Seq<u32>,
    places: Seq<Place>,
    been: Seq<usize>,
    here: Option<usize>,
    i: usize,
    j: usize,
) -> bool {
    let matched = spec_matched(query);
    let named_i = is_subsequence(matched, places[i as int].name@);
    let named_j = is_subsequence(matched, places[j as int].name@);
    let score_i = spec_found_score(query, places[i as int]);
    let score_j = spec_found_score(query, places[j as int]);
    if matched.len() == 0 {
        spec_base_before(query, places, been, here, i, j)
    } else if named_i != named_j {
        named_i
    } else if score_i != score_j {
        score_i > score_j
    } else {
        spec_base_before(query, places, been, here, i, j)
    }
}

/// QS-2 to QS-6. Whether `order` is the switcher's list: it holds exactly the
/// places that are listed, each once, and each stands before those after it.
pub closed spec fn spec_order(
    query: Seq<u32>,
    places: Seq<Place>,
    been: Seq<usize>,
    here: Option<usize>,
    order: Seq<usize>,
) -> bool {
    &&& forall|i: usize| #[trigger] order.contains(i) <==> spec_listed(query, places, i)
    &&& order.no_duplicates()
    &&& forall|a: int, b: int|
        0 <= a < b < order.len() ==> spec_stands_before(
            query,
            places,
            been,
            here,
            #[trigger] order[a],
            #[trigger] order[b],
        )
}

/// QS-3, in other words than `spec_front`: how many different places were
/// focused from the visit `k` on, that visit left out and also the place the
/// focus is in. For `k == -1`, how many were focused at all. An index that is
/// no place's is none.
pub open spec fn spec_others_since(
    places: Seq<Place>,
    been: Seq<usize>,
    here: Option<usize>,
    k: int,
) -> nat {
    been.skip(k + 1).filter(|i: usize| i < places.len() && here != Some(i)).to_set().len()
}

/// How many places focused last stand in front (D370).
pub const FRONT: usize = 5;

/// What a place of the switcher is.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PlaceKind {
    /// A room that is no direct message.
    Room,
    /// A direct message.
    Direct,
    /// A space.
    Space,
    /// An open panel that is no room's timeline.
    Panel,
    /// A view that no panel shows.
    View,
}

/// A place the switcher can go to.
pub struct Place {
    /// What it is.
    pub kind: PlaceKind,
    /// Its name with the case folded, as code points.
    pub name: Vec<u32>,
    /// Everything that finds it with the case folded, as code points. The
    /// shell puts the name first in it; nothing here relies on that.
    pub words: Vec<u32>,
    /// Whether something unread in it mentions the user.
    pub mentions: bool,
    /// Whether it has something unread.
    pub unread: bool,
}

/// Decides which places the quick switcher lists for a query, and in which
/// order. The answer holds indices into `places`, the first to show first.
///
/// `query` is what is typed, its case folded as in the places. `been` holds
/// the places focused in this window, oldest first, repeats allowed; `here`
/// is the place the focus is in. An index in either that is no place's is
/// ignored.
///
/// - QS-1: a query that starts with `#` admits only rooms that are no direct
///   messages, one that starts with `@` only direct messages, and what
///   follows is matched. Any other query admits every place and is matched
///   whole.
/// - QS-2: a place is listed exactly when it is admitted and what is matched
///   is a subsequence of its name or of its words (KT-9), and it is listed
///   once.
/// - QS-3: in front stand the five places focused last, the latest first,
///   each once, `here` and what the query does not admit left out of the
///   count.
/// - QS-4: the base order is those, then the places with a mention, then those
///   with something unread, then the others, each of the three by index, and
///   `here` last. With nothing to match the answer is in this order.
/// - QS-5: with something to match, places found by their name stand before
///   those found by their words alone, each part from the highest score
///   (KT-11) to the lowest, of the name in the first and of the words in the
///   second.
/// - QS-6: places with one score stand in the base order.
/// - QS-7: the arguments leave one answer.
/// - QS-8: the function has no precondition and never panics.
pub fn switcher_order(query: &[u32], places: &[Place], been: &[usize], here: Option<usize>) -> (r:
    Vec<usize>)
    ensures
        spec_order(query@, places@, been@, here, r@),
        // QS-2. Indices of places, each once.
        forall|a: int| 0 <= a < r@.len() ==> (#[trigger] r@[a]) < places@.len(),
        forall|a: int, b: int| 0 <= a < b < r@.len() ==> #[trigger] r@[a] != #[trigger] r@[b],
        // QS-1 and QS-2. After `#` the rooms that the rest finds,
        query@.len() > 0 && query@[0] == '#' as u32 ==> forall|i: usize|
            i < places@.len() ==> (#[trigger] r@.contains(i) <==> places@[i as int].kind is Room
                && (is_subsequence(query@.skip(1), places@[i as int].name@) || is_subsequence(
                query@.skip(1),
                places@[i as int].words@,
            ))),
        // after `@` the direct messages that the rest finds,
        query@.len() > 0 && query@[0] == '@' as u32 ==> forall|i: usize|
            i < places@.len() ==> (#[trigger] r@.contains(i) <==> places@[i as int].kind is Direct
                && (is_subsequence(query@.skip(1), places@[i as int].name@) || is_subsequence(
                query@.skip(1),
                places@[i as int].words@,
            ))),
        // and otherwise the places that the whole query finds.
        query@.len() == 0 || (query@[0] != '#' as u32 && query@[0] != '@' as u32) ==> forall|
            i: usize,
        |
            i < places@.len() ==> (#[trigger] r@.contains(i) <==> is_subsequence(
                query@,
                places@[i as int].name@,
            ) || is_subsequence(query@, places@[i as int].words@)),
        // With nothing typed every place is listed,
        query@.len() == 0 ==> r@.len() == places@.len(),
        // QS-4. the one the focus is in last,
        query@.len() == 0 ==> (here matches Some(h) ==> h < places@.len() ==> r@.last() == h),
        // QS-3. and the one focused before it first: `secondary-k` `enter`
        // goes back and forth between two rooms (D370).
        query@.len() == 0 && been@.len() >= 2 && here == Some(been@[been@.len() - 1])
            && been@[been@.len() - 2] != been@[been@.len() - 1] && been@[been@.len() - 2]
            < places@.len() ==> r@[0] == been@[been@.len() - 2],
        // QS-5. After the sigil, if there is one, a name that has what is typed
        // comes before one that has not, and each part has falling scores.
        ({
            let typed = query@.skip(
                if query@.len() > 0 && (query@[0] == '#' as u32 || query@[0] == '@' as u32) {
                    1
                } else {
                    0
                },
            );
            typed.len() > 0 ==> forall|a: int, b: int|
                0 <= a < b < r@.len() ==> {
                    let one = places@[#[trigger] r@[a] as int];
                    let other = places@[#[trigger] r@[b] as int];
                    if is_subsequence(typed, other.name@) {
                        is_subsequence(typed, one.name@) && score(typed, one.name@) >= score(
                            typed,
                            other.name@,
                        )
                    } else {
                        is_subsequence(typed, one.name@) || score(typed, one.words@) >= score(
                            typed,
                            other.words@,
                        )
                    }
                }
        }),
{
    let _ = (query, places, been, here);
    Vec::new()
}

/// QS-3. The place whose last visit is `k` stands, with nothing typed, behind
/// as many places as were focused after it, `here` not counted, while those
/// are fewer than five.
pub proof fn lemma_qs3_a_place_stands_behind_those_focused_since(
    places: Seq<Place>,
    been: Seq<usize>,
    here: Option<usize>,
    order: Seq<usize>,
    k: int,
)
    requires
        spec_order(Seq::empty(), places, been, here, order),
        0 <= k < been.len(),
        been[k] < places.len(),
        here != Some(been[k]),
        forall|later: int| k < later < been.len() ==> #[trigger] been[later] != been[k],
        spec_others_since(places, been, here, k) < 5,
    ensures
        spec_others_since(places, been, here, k) < order.len(),
        order[spec_others_since(places, been, here, k) as int] == been[k],
{
}

/// QS-4. With nothing typed, of two places behind the front, neither the one
/// the focus is in: one with a mention is first; of two without, one with
/// something unread; and two alike in this stand as they were given. A visit
/// longer ago than the five makes no difference.
pub proof fn lemma_qs4_the_rest_stand_by_what_waits_in_them(
    places: Seq<Place>,
    been: Seq<usize>,
    here: Option<usize>,
    order: Seq<usize>,
    a: int,
    b: int,
)
    requires
        spec_order(Seq::empty(), places, been, here, order),
        a >= 5 || a >= spec_others_since(places, been, here, -1),
        0 <= a < b < order.len(),
        here != Some(order[b]),
    ensures
        ({
            let one = places[order[a] as int];
            let other = places[order[b] as int];
            &&& other.mentions ==> one.mentions
            &&& !one.mentions && other.unread ==> one.unread
            &&& one.mentions && other.mentions ==> order[a] < order[b]
            &&& !one.mentions && one.unread == other.unread ==> order[a] < order[b]
        }),
{
}

/// QS-3 and QS-4 in values, nothing typed. Ten places, 6 with something
/// unread, 1 and 8 with a mention and something unread, and 5, where the
/// focus is, with a mention. Focused, oldest first: 6, 0, 1, 2, 3, 4, 2, 5
/// and an index that is no place's. In front stand 2, 4, 3, 1 and 0: 2 by its
/// last visit, 1 with its mention where its visit puts it. 6 is the sixth, so
/// it stands by what is unread in it, behind the mention of 8; 7 and 9 have
/// nothing; and 5 is last, its mention notwithstanding.
pub proof fn lemma_qs4_the_base_order_in_values(places: Seq<Place>)
    requires
        places.len() == 10,
        forall|i: int|
            0 <= i < 10 ==> ((#[trigger] places[i]).mentions <==> i == 1 || i == 5 || i == 8),
        forall|i: int|
            0 <= i < 10 ==> ((#[trigger] places[i]).unread <==> i == 1 || i == 6 || i == 8),
    ensures
        spec_order(
            Seq::empty(),
            places,
            seq![6usize, 0, 1, 2, 3, 4, 2, 5, 99],
            Some(5usize),
            seq![2usize, 4, 3, 1, 0, 8, 6, 7, 9, 5],
        ),
{
}

/// QS-1 and QS-3 in values. Eight places, all rooms but the direct messages 3
/// and 7, nothing unread, the focus in none of them. Focused, oldest first:
/// 6, 1, 2, 4, 5, 3. After `#` the direct messages are neither listed nor
/// counted, so five rooms stand in front, the last of them 6, ahead of 0.
/// After `@` there is one in front, and 7 behind it.
pub proof fn lemma_qs1_a_sigil_in_values(places: Seq<Place>)
    requires
        places.len() == 8,
        forall|i: int|
            0 <= i < 8 ==> (#[trigger] places[i]).kind == (if i == 3 || i == 7 {
                PlaceKind::Direct
            } else {
                PlaceKind::Room
            }) && !places[i].mentions && !places[i].unread,
    ensures
        spec_order(
            seq![0x23u32],
            places,
            seq![6usize, 1, 2, 4, 5, 3],
            None,
            seq![5usize, 4, 2, 1, 6, 0],
        ),
        spec_order(seq![0x40u32], places, seq![6usize, 1, 2, 4, 5, 3], None, seq![3usize, 7]),
{
}

/// QS-1. Only the first `#` or `@` is a sigil, and only at the start: `#` and
/// `@` further on are matched like any other character, a second one too, and
/// a query of a sigil alone matches the empty text, which finds everything it
/// admits.
pub proof fn lemma_qs1_what_is_matched_in_values()
    ensures
        spec_matched(seq![0x23u32, 0x61]) == seq![0x61u32],
        spec_matched(seq![0x40u32, 0x61]) == seq![0x61u32],
        spec_matched(seq![0x23u32, 0x23, 0x61]) == seq![0x23u32, 0x61],
        spec_matched(seq![0x40u32, 0x23]) == seq![0x23u32],
        spec_matched(seq![0x61u32, 0x23]) == seq![0x61u32, 0x23],
        spec_matched(seq![0x23u32]) == Seq::<u32>::empty(),
        spec_admits(seq![0x61u32, 0x23], PlaceKind::Direct),
        spec_admits(seq![0x61u32, 0x40], PlaceKind::Room),
        !spec_admits(seq![0x23u32, 0x40], PlaceKind::Direct),
        !spec_admits(seq![0x23u32], PlaceKind::Space),
        !spec_admits(seq![0x40u32], PlaceKind::Panel),
        !spec_admits(seq![0x23u32], PlaceKind::View),
{
}

/// QS-5 and QS-6 in values: `ab` typed over six places, with the scores that
/// KT-11 gives these texts. Places 1 ("cab", 4), 2 ("dab", 4) and 3 ("ab", 7)
/// have it in their names, 0 ("x", words "x ab", 4), 4 ("z", words "z a b",
/// 2) and 5 ("y", words "y ab", 4) in their words alone. 2 was focused before,
/// 4 and 5 have a mention, and the focus is in 3. By score 3 is first though
/// the focus is in it, 2 comes before 1 for its visit, 5 before 0 for its
/// mention, and 4 is last though it has one too.
pub proof fn lemma_qs5_typing_in_values(query: Seq<u32>, places: Seq<Place>)
    requires
        query == seq![0x61u32, 0x62],
        places.len() == 6,
        forall|i: int|
            0 <= i < 6 ==> ((#[trigger] places[i]).mentions <==> i == 4 || i == 5)
                && !places[i].unread,
        forall|i: int|
            0 <= i < 6 ==> (is_subsequence(query, (#[trigger] places[i]).name@) <==> i == 1 || i
                == 2 || i == 3) && is_subsequence(query, places[i].words@),
        score(query, places[1].name@) == 4,
        score(query, places[2].name@) == 4,
        score(query, places[3].name@) == 7,
        score(query, places[0].words@) == 4,
        score(query, places[4].words@) == 2,
        score(query, places[5].words@) == 4,
    ensures
        spec_order(query, places, seq![2usize], Some(3usize), seq![3usize, 2, 1, 5, 0, 4]),
{
}

/// QS-6. What is typed after a sigil never turns two places round that it
/// finds equally well: they stand as they do with the sigil alone, or with
/// nothing typed where there is none. So the front is the same whatever else
/// is typed, also when some of it is not found.
pub proof fn lemma_qs6_ties_stand_as_with_nothing_typed(
    query: Seq<u32>,
    places: Seq<Place>,
    been: Seq<usize>,
    here: Option<usize>,
    typed: Seq<usize>,
    bare: Seq<usize>,
    a: int,
    b: int,
    c: int,
    d: int,
)
    requires
        spec_order(query, places, been, here, typed),
        spec_order(
            if query.len() > 0 && (query[0] == 0x23 || query[0] == 0x40) {
                seq![query[0]]
            } else {
                Seq::empty()
            },
            places,
            been,
            here,
            bare,
        ),
        0 <= a < b < typed.len(),
        0 <= c < bare.len(),
        0 <= d < bare.len(),
        bare[c] == typed[a],
        bare[d] == typed[b],
        ({
            let rest = if query.len() > 0 && (query[0] == 0x23 || query[0] == 0x40) {
                query.skip(1)
            } else {
                query
            };
            let one = places[typed[a] as int];
            let other = places[typed[b] as int];
            if is_subsequence(rest, other.name@) {
                score(rest, one.name@) == score(rest, other.name@)
            } else {
                !is_subsequence(rest, one.name@) && score(rest, one.words@) == score(
                    rest,
                    other.words@,
                )
            }
        }),
    ensures
        c < d,
{
}

/// QS-7. The arguments leave one answer.
pub proof fn lemma_qs7_the_order_is_the_only_one(
    query: Seq<u32>,
    places: Seq<Place>,
    been: Seq<usize>,
    here: Option<usize>,
    one: Seq<usize>,
    other: Seq<usize>,
)
    requires
        spec_order(query, places, been, here, one),
        spec_order(query, places, been, here, other),
    ensures
        one == other,
{
}

} // verus!
