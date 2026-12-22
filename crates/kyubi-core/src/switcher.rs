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
use crate::keys::best_total;
#[cfg(verus_only)]
use crate::keys::{
    is_subsequence, lemma_kt9_empty_query_matches_every_entry, lemma_strictly_ordered_lists_agree,
    score,
};
use vstd::prelude::*;
use vstd::slice::slice_subrange;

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

/// What decides where a listed place stands, read once a place.
#[derive(Clone, Copy)]
struct Stand {
    /// The place's index.
    place: usize,
    /// Whether what is matched is in its name.
    named: bool,
    /// The score it is found by.
    total: u128,
    /// Its part of the base order.
    part: u8,
    /// Its place within that part.
    within: usize,
}

/// QS-4. Where place `i` stands within its part of the base order.
spec fn spec_within(
    query: Seq<u32>,
    places: Seq<Place>,
    been: Seq<usize>,
    here: Option<usize>,
    i: usize,
) -> int {
    if spec_part(query, places, been, here, i) == 0 {
        spec_front(query, places, been, here).index_of(i)
    } else {
        i as int
    }
}

/// Whether a stand is that of the place it names, which is listed.
spec fn spec_is_stand(
    query: Seq<u32>,
    places: Seq<Place>,
    been: Seq<usize>,
    here: Option<usize>,
    stand: Stand,
) -> bool {
    let place = places[stand.place as int];
    &&& spec_listed(query, places, stand.place)
    &&& stand.named == is_subsequence(spec_matched(query), place.name@)
    &&& stand.total == spec_found_score(query, place)
    &&& stand.part == spec_part(query, places, been, here, stand.place)
    &&& stand.within == spec_within(query, places, been, here, stand.place)
}

/// Whether `stands` holds the stands of the listed places among the first
/// `upto`, by index.
spec fn spec_stands(
    query: Seq<u32>,
    places: Seq<Place>,
    been: Seq<usize>,
    here: Option<usize>,
    stands: Seq<Stand>,
    upto: int,
) -> bool {
    &&& forall|k: int|
        0 <= k < stands.len() ==> (#[trigger] stands[k]).place < upto && spec_is_stand(
            query,
            places,
            been,
            here,
            stands[k],
        )
    &&& forall|k: int, l: int|
        0 <= k < l < stands.len() ==> (#[trigger] stands[k]).place < (#[trigger] stands[l]).place
    &&& forall|i: usize|
        i < upto && #[trigger] spec_listed(query, places, i) ==> exists|k: int|
            0 <= k < stands.len() && (#[trigger] stands[k]).place == i
}

/// Whether the place of `a` stands before that of `b`, by their stands.
spec fn spec_leads(a: Stand, b: Stand) -> bool {
    if a.named != b.named {
        a.named
    } else if a.total != b.total {
        a.total > b.total
    } else if a.part != b.part {
        a.part < b.part
    } else {
        a.within < b.within
    }
}

/// Whether of every two stands one leads.
spec fn spec_apart(stands: Seq<Stand>) -> bool {
    forall|p: int, q: int|
        0 <= p < q < stands.len() ==> spec_leads(#[trigger] stands[p], #[trigger] stands[q])
            || spec_leads(stands[q], stands[p])
}

/// Each position leads those after it.
spec fn spec_in_order(stands: Seq<Stand>, list: Seq<usize>) -> bool {
    forall|j: int, k: int|
        0 <= j < k < list.len() ==> spec_leads(
            stands[#[trigger] list[j] as int],
            stands[#[trigger] list[k] as int],
        )
}

/// Each position of `first` leads every position of `list` from `from` on.
spec fn spec_before_rest(
    stands: Seq<Stand>,
    first: Seq<usize>,
    list: Seq<usize>,
    from: int,
) -> bool {
    forall|j: int, k: int|
        0 <= j < first.len() && from <= k < list.len() ==> spec_leads(
            stands[#[trigger] first[j] as int],
            stands[#[trigger] list[k] as int],
        )
}

/// `list` holds the positions from `from` up to `to`, each once and no other,
/// in order.
spec fn spec_sorted(stands: Seq<Stand>, from: int, to: int, list: Seq<usize>) -> bool {
    &&& list.len() == to - from
    &&& forall|k: int| 0 <= k < list.len() ==> from <= (#[trigger] list[k]) < to
    &&& forall|p: usize| from <= p < to ==> #[trigger] list.contains(p)
    &&& spec_in_order(stands, list)
}

/// QS-4. Whether of two places behind the front `i` stands before `j`.
spec fn spec_waits_before(places: Seq<Place>, here: Option<usize>, i: usize, j: usize) -> bool {
    let one = places[i as int];
    let other = places[j as int];
    if here == Some(i) || here == Some(j) {
        here != Some(i)
    } else if one.mentions != other.mentions {
        one.mentions
    } else if !one.mentions && one.unread != other.unread {
        one.unread
    } else {
        i < j
    }
}

/// The places that [`spec_others_since`] counts, as a set.
spec fn spec_others(places: Seq<Place>, been: Seq<usize>, here: Option<usize>, k: int) -> Set<
    usize,
> {
    been.skip(k + 1).filter(|i: usize| i < places.len() && here != Some(i)).to_set()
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
    let front = front_places(query, places, been, here);
    let matched = what_is_matched(query);
    let mut stands: Vec<Stand> = Vec::new();
    let mut i: usize = 0;
    proof {
        lemma_front_after(query@, places@, been@, here, Seq::empty());
    }
    while i < places.len()
        invariant
            i <= places@.len(),
            matched@ == spec_matched(query@),
            front@ == spec_front(query@, places@, been@, here),
            front@.no_duplicates(),
            spec_stands(query@, places@, been@, here, stands@, i as int),
        decreases places@.len() - i,
    {
        let ghost before = stands@;
        let place = &places[i];
        let found = if admits(query, place.kind) {
            found_by(matched, place)
        } else {
            None
        };
        if let Some((named, total)) = found {
            let (part, within) = base_place(place, front.as_slice(), here, i);
            stands.push(Stand { place: i, named, total, part, within });
        }
        proof {
            assert forall|p: usize|
                p < i + 1 && #[trigger] spec_listed(query@, places@, p) implies exists|k: int|
                0 <= k < stands@.len() && (#[trigger] stands@[k]).place == p by {
                if p < i {
                    let k = choose|k: int| 0 <= k < before.len() && before[k].place == p;
                    assert(stands@[k].place == p);
                } else {
                    assert(stands@[before.len() as int].place == p);
                }
            }
        }
        i += 1;
    }
    let sorted = sorted_stands(stands.as_slice(), 0, stands.len());
    let mut order: Vec<usize> = Vec::with_capacity(sorted.len());
    let mut at: usize = 0;
    while at < sorted.len()
        invariant
            at <= sorted@.len(),
            order@.len() == at,
            spec_sorted(stands@, 0, stands@.len() as int, sorted@),
            forall|k: int| 0 <= k < at ==> #[trigger] order@[k] == stands@[sorted@[k] as int].place,
        decreases sorted@.len() - at,
    {
        order.push(stands[sorted[at]].place);
        at += 1;
    }
    proof {
        lemma_sorted_stands_are_the_order(query@, places@, been@, here, stands@, sorted@, order@);
        lemma_an_order_in_literal_terms(query@, places@, been@, here, order@);
    }
    order
}

/// Whether a query admits places of a kind (QS-1).
fn admits(query: &[u32], kind: PlaceKind) -> (admitted: bool)
    ensures
        admitted == spec_admits(query@, kind),
{
    if !query.is_empty() && query[0] == 0x23 {
        matches!(kind, PlaceKind::Room)
    } else if !query.is_empty() && query[0] == 0x40 {
        matches!(kind, PlaceKind::Direct)
    } else {
        true
    }
}

/// Whether the focus is in place `i`.
fn is_here(here: Option<usize>, i: usize) -> (yes: bool)
    ensures
        yes == (here == Some(i)),
{
    match here {
        Some(h) => h == i,
        None => false,
    }
}

/// What of a query is matched (QS-1).
fn what_is_matched(query: &[u32]) -> (matched: &[u32])
    ensures
        matched@ == spec_matched(query@),
{
    if !query.is_empty() && (query[0] == 0x23 || query[0] == 0x40) {
        slice_subrange(query, 1, query.len())
    } else {
        query
    }
}

/// Where a list has an index, if it does.
fn position_of(list: &[usize], i: usize) -> (r: Option<usize>)
    ensures
        r is None <==> !list@.contains(i),
        r matches Some(k) ==> k < list@.len() && list@[k as int] == i,
{
    let mut k: usize = 0;
    while k < list.len()
        invariant
            k <= list@.len(),
            forall|l: int| 0 <= l < k ==> #[trigger] list@[l] != i,
        decreases list@.len() - k,
    {
        if list[k] == i {
            return Some(k);
        }
        k += 1;
    }
    None
}

/// The places that stand in front, the one focused last first (QS-3).
fn front_places(query: &[u32], places: &[Place], been: &[usize], here: Option<usize>) -> (front:
    Vec<usize>)
    ensures
        front@ == spec_front(query@, places@, been@, here),
{
    let mut front: Vec<usize> = Vec::with_capacity(FRONT);
    let mut left: usize = been.len();
    assert(been@.take(left as int) =~= been@);
    while left > 0 && front.len() < FRONT
        invariant
            left <= been@.len(),
            spec_front(query@, places@, been@, here) == spec_front_after(
                query@,
                places@,
                been@.take(left as int),
                here,
                front@,
            ),
        decreases left,
    {
        assert(been@.take(left as int).drop_last() =~= been@.take(left - 1));
        left -= 1;
        let i = been[left];
        if i < places.len() && !is_here(here, i) && admits(query, places[i].kind) && position_of(
            front.as_slice(),
            i,
        ).is_none() {
            front.push(i);
        }
    }
    front
}

/// How a place is found, if it is: whether by its name, and the score (QS-2
/// and QS-5). The words are read only where the name has not what is matched.
fn found_by(matched: &[u32], place: &Place) -> (r: Option<(bool, u128)>)
    ensures
        r is None <==> !is_subsequence(matched@, place.name@) && !is_subsequence(
            matched@,
            place.words@,
        ),
        r matches Some((named, total)) ==> {
            &&& named == is_subsequence(matched@, place.name@)
            &&& total == score(
                matched@,
                if named {
                    place.name@
                } else {
                    place.words@
                },
            )
        },
{
    if let Some(total) = best_total(matched, place.name.as_slice()) {
        return Some((true, total));
    }
    if let Some(total) = best_total(matched, place.words.as_slice()) {
        return Some((false, total));
    }
    None
}

/// Where place `i` stands in the base order (QS-4): its part, and its place
/// within that.
fn base_place(place: &Place, front: &[usize], here: Option<usize>, i: usize) -> (r: (u8, usize))
    requires
        front@.no_duplicates(),
    ensures
        r.0 == if here == Some(i) {
            4int
        } else if front@.contains(i) {
            0
        } else if place.mentions {
            1
        } else if place.unread {
            2
        } else {
            3
        },
        r.1 == if r.0 == 0 {
            front@.index_of(i)
        } else {
            i as int
        },
{
    if is_here(here, i) {
        (4, i)
    } else if let Some(k) = position_of(front, i) {
        (0, k)
    } else if place.mentions {
        (1, i)
    } else if place.unread {
        (2, i)
    } else {
        (3, i)
    }
}

/// Whether the place of `a` stands before that of `b`.
fn leads(a: &Stand, b: &Stand) -> (before: bool)
    ensures
        before == spec_leads(*a, *b),
{
    if a.named != b.named {
        a.named
    } else if a.total != b.total {
        a.total > b.total
    } else if a.part != b.part {
        a.part < b.part
    } else {
        a.within < b.within
    }
}

/// The positions in `stands` from `from` up to `to`, each before those after
/// it: a merge sort, since a list may hold thousands of places.
fn sorted_stands(stands: &[Stand], from: usize, to: usize) -> (sorted: Vec<usize>)
    requires
        from <= to <= stands@.len(),
        spec_apart(stands@),
    ensures
        spec_sorted(stands@, from as int, to as int, sorted@),
    decreases to - from,
{
    let count = to - from;
    if count < 2 {
        let mut sorted: Vec<usize> = Vec::new();
        if count == 1 {
            sorted.push(from);
        }
        proof {
            if count == 1 {
                assert(sorted@[0] == from);
            }
        }
        return sorted;
    }
    let middle = from + count / 2;
    let left = sorted_stands(stands, from, middle);
    let right = sorted_stands(stands, middle, to);
    merged(
        stands,
        left.as_slice(),
        right.as_slice(),
        Ghost(from as int),
        Ghost(middle as int),
        Ghost(to as int),
    )
}

/// Two sorted lists of positions in one sorted list: the one of the two first
/// positions that leads, over and over. `left` holds the positions from
/// `from` up to `middle`, and `right` those from there up to `to`.
fn merged(
    stands: &[Stand],
    left: &[usize],
    right: &[usize],
    Ghost(from): Ghost<int>,
    Ghost(middle): Ghost<int>,
    Ghost(to): Ghost<int>,
) -> (sorted: Vec<usize>)
    requires
        0 <= from <= middle <= to <= stands@.len(),
        to <= usize::MAX,
        spec_apart(stands@),
        spec_sorted(stands@, from, middle, left@),
        spec_sorted(stands@, middle, to, right@),
    ensures
        spec_sorted(stands@, from, to, sorted@),
{
    let mut sorted: Vec<usize> = Vec::with_capacity(left.len() + right.len());
    let mut i: usize = 0;
    let mut j: usize = 0;
    while i < left.len() || j < right.len()
        invariant
            0 <= from <= middle <= to <= stands@.len(),
            spec_apart(stands@),
            spec_sorted(stands@, from, middle, left@),
            spec_sorted(stands@, middle, to, right@),
            i <= left@.len(),
            j <= right@.len(),
            sorted@.len() == i + j,
            forall|k: int| 0 <= k < sorted@.len() ==> from <= (#[trigger] sorted@[k]) < to,
            forall|k: int| 0 <= k < i ==> sorted@.contains(#[trigger] left@[k]),
            forall|k: int| 0 <= k < j ==> sorted@.contains(#[trigger] right@[k]),
            spec_in_order(stands@, sorted@),
            spec_before_rest(stands@, sorted@, left@, i as int),
            spec_before_rest(stands@, sorted@, right@, j as int),
        decreases left@.len() - i + right@.len() - j,
    {
        let from_right = if i == left.len() {
            true
        } else if j == right.len() {
            false
        } else {
            leads(&stands[right[j]], &stands[left[i]])
        };
        if from_right {
            proof {
                lemma_take(stands@, sorted@, right@, j as int, left@, i as int);
            }
            sorted.push(right[j]);
            j += 1;
        } else {
            proof {
                lemma_take(stands@, sorted@, left@, i as int, right@, j as int);
            }
            sorted.push(left[i]);
            i += 1;
        }
    }
    proof {
        assert forall|p: usize| from <= p < to implies #[trigger] sorted@.contains(p) by {
            if p < middle {
                assert(left@.contains(p));
                let k = choose|k: int| 0 <= k < left@.len() && left@[k] == p;
            } else {
                assert(right@.contains(p));
                let k = choose|k: int| 0 <= k < right@.len() && right@[k] == p;
            }
        }
    }
    sorted
}

/// What reading the places focused gives: `found` first and then more, never
/// one twice, never more than [`FRONT`], and only places that count.
proof fn lemma_front_after(
    query: Seq<u32>,
    places: Seq<Place>,
    been: Seq<usize>,
    here: Option<usize>,
    found: Seq<usize>,
)
    requires
        found.no_duplicates(),
        found.len() <= FRONT,
        forall|k: int|
            0 <= k < found.len() ==> spec_counts(query, places, here, #[trigger] found[k]),
    ensures
        ({
            let front = spec_front_after(query, places, been, here, found);
            &&& front.no_duplicates()
            &&& found.len() <= front.len() <= FRONT
            &&& forall|k: int| 0 <= k < found.len() ==> #[trigger] front[k] == found[k]
            &&& forall|k: int|
                0 <= k < front.len() ==> spec_counts(query, places, here, #[trigger] front[k])
        }),
    decreases been.len(),
{
    if been.len() > 0 && found.len() < FRONT {
        let last = been.last();
        let rest = been.drop_last();
        if spec_counts(query, places, here, last) && !found.contains(last) {
            let more = found.push(last);
            lemma_front_after(query, places, rest, here, more);
        } else {
            lemma_front_after(query, places, rest, here, found);
        }
    }
}

/// The front depends on the query by the kinds it admits alone.
proof fn lemma_front_after_by_kinds(
    query: Seq<u32>,
    other: Seq<u32>,
    places: Seq<Place>,
    been: Seq<usize>,
    here: Option<usize>,
    found: Seq<usize>,
)
    requires
        forall|kind: PlaceKind| spec_admits(query, kind) == spec_admits(other, kind),
    ensures
        spec_front_after(query, places, been, here, found) == spec_front_after(
            other,
            places,
            been,
            here,
            found,
        ),
    decreases been.len(),
{
    if been.len() > 0 && found.len() < FRONT {
        lemma_front_after_by_kinds(query, other, places, been.drop_last(), here, found);
        lemma_front_after_by_kinds(
            query,
            other,
            places,
            been.drop_last(),
            here,
            found.push(been.last()),
        );
    }
}

/// An empty text is found in every place, by its name, with the score 0.
proof fn lemma_nothing_to_match(query: Seq<u32>, place: Place)
    requires
        spec_matched(query).len() == 0,
    ensures
        is_subsequence(spec_matched(query), place.name@),
        spec_found_score(query, place) == 0,
{
    assert(spec_matched(query) =~= Seq::empty());
    lemma_kt9_empty_query_matches_every_entry(place.name@);
}

/// Which of two stands leads is which of their places stands first (QS-4 to
/// QS-6).
proof fn lemma_leads_is_stands_before(
    query: Seq<u32>,
    places: Seq<Place>,
    been: Seq<usize>,
    here: Option<usize>,
    a: Stand,
    b: Stand,
)
    requires
        spec_is_stand(query, places, been, here, a),
        spec_is_stand(query, places, been, here, b),
    ensures
        spec_leads(a, b) == spec_stands_before(query, places, been, here, a.place, b.place),
{
    if spec_matched(query).len() == 0 {
        lemma_nothing_to_match(query, places[a.place as int]);
        lemma_nothing_to_match(query, places[b.place as int]);
    }
}

/// The places of the sorted stands are the switcher's list.
proof fn lemma_sorted_stands_are_the_order(
    query: Seq<u32>,
    places: Seq<Place>,
    been: Seq<usize>,
    here: Option<usize>,
    stands: Seq<Stand>,
    sorted: Seq<usize>,
    order: Seq<usize>,
)
    requires
        places.len() <= usize::MAX,
        stands.len() <= usize::MAX,
        spec_stands(query, places, been, here, stands, places.len() as int),
        spec_sorted(stands, 0, stands.len() as int, sorted),
        order.len() == sorted.len(),
        forall|k: int|
            0 <= k < order.len() ==> #[trigger] order[k] == stands[sorted[k] as int].place,
    ensures
        spec_order(query, places, been, here, order),
{
    assert forall|a: int, b: int| 0 <= a < b < order.len() implies spec_stands_before(
        query,
        places,
        been,
        here,
        #[trigger] order[a],
        #[trigger] order[b],
    ) by {
        lemma_leads_is_stands_before(
            query,
            places,
            been,
            here,
            stands[sorted[a] as int],
            stands[sorted[b] as int],
        );
    }
    assert forall|i: usize| #[trigger] order.contains(i) <==> spec_listed(query, places, i) by {
        if spec_listed(query, places, i) {
            let k = choose|k: int| 0 <= k < stands.len() && stands[k].place == i;
            assert(sorted.contains(k as usize));
            let a = choose|a: int| 0 <= a < sorted.len() && sorted[a] == k as usize;
            assert(order[a] == i);
        }
    }
}

/// What an order says of its places, for the clauses of [`switcher_order`].
proof fn lemma_an_order_in_literal_terms(
    query: Seq<u32>,
    places: Seq<Place>,
    been: Seq<usize>,
    here: Option<usize>,
    order: Seq<usize>,
)
    requires
        places.len() <= usize::MAX,
        spec_order(query, places, been, here, order),
    ensures
        forall|a: int| 0 <= a < order.len() ==> (#[trigger] order[a]) < places.len(),
        spec_matched(query) == query.skip(
            if query.len() > 0 && (query[0] == 0x23 || query[0] == 0x40) {
                1
            } else {
                0
            },
        ),
        query.len() == 0 ==> {
            &&& order.len() == places.len()
            &&& here matches Some(h) ==> h < places.len() ==> order.last() == h
            &&& been.len() >= 2 && here == Some(been[been.len() - 1]) && been[been.len() - 2]
                != been[been.len() - 1] && been[been.len() - 2] < places.len() ==> order[0]
                == been[been.len() - 2]
        },
{
    assert forall|a: int| 0 <= a < order.len() implies (#[trigger] order[a]) < places.len() by {
        assert(order.contains(order[a]));
    }
    if query.len() == 0 {
        assert forall|i: usize| i < places.len() implies order.contains(i) by {
            lemma_nothing_to_match(query, places[i as int]);
        }
        lemma_as_many_as_below(order, places.len());
        if let Some(h) = here {
            if h < places.len() {
                assert(order.contains(h));
            }
        }
        if been.len() >= 2 && here == Some(been[been.len() - 1]) && been[been.len() - 2]
            != been[been.len() - 1] && been[been.len() - 2] < places.len() {
            let before = been[been.len() - 2];
            let rest = been.drop_last();
            assert(spec_front(query, places, been, here) == spec_front_after(
                query,
                places,
                rest,
                here,
                Seq::empty(),
            ));
            lemma_front_after(query, places, rest.drop_last(), here, seq![before]);
            lemma_the_front_stands_first(query, places, been, here, order);
        }
    }
}

/// A list of the indices below a number, each once, is as long as that.
proof fn lemma_as_many_as_below(list: Seq<usize>, count: nat)
    requires
        count <= usize::MAX,
        list.no_duplicates(),
        forall|a: int| 0 <= a < list.len() ==> (#[trigger] list[a]) < count,
        forall|i: usize| i < count ==> list.contains(i),
    ensures
        list.len() == count,
{
    let all = Seq::new(count, |i: int| i as usize);
    assert forall|i: usize| list.to_set().contains(i) <==> all.to_set().contains(i) by {
        if i < count {
            assert(all[i as int] == i);
        }
    }
    assert(list.to_set() =~= all.to_set());
    list.unique_seq_to_set();
    all.unique_seq_to_set();
}

/// QS-3 and QS-4. With nothing to match, the list starts with the front, in
/// the front's order.
proof fn lemma_the_front_stands_first(
    query: Seq<u32>,
    places: Seq<Place>,
    been: Seq<usize>,
    here: Option<usize>,
    order: Seq<usize>,
)
    requires
        spec_matched(query).len() == 0,
        spec_order(query, places, been, here, order),
    ensures
        ({
            let front = spec_front(query, places, been, here);
            &&& front.no_duplicates()
            &&& front.len() <= order.len()
            &&& forall|k: int| 0 <= k < front.len() ==> #[trigger] order[k] == front[k]
        }),
{
    lemma_front_after(query, places, been, here, Seq::empty());
    let front = spec_front(query, places, been, here);
    lemma_the_first_of_the_front(query, places, been, here, order, front.len() as int);
}

/// The first `count` of [`lemma_the_front_stands_first`].
proof fn lemma_the_first_of_the_front(
    query: Seq<u32>,
    places: Seq<Place>,
    been: Seq<usize>,
    here: Option<usize>,
    order: Seq<usize>,
    count: int,
)
    requires
        spec_matched(query).len() == 0,
        spec_order(query, places, been, here, order),
        0 <= count <= spec_front(query, places, been, here).len(),
        spec_front(query, places, been, here).no_duplicates(),
        forall|k: int|
            0 <= k < spec_front(query, places, been, here).len() ==> spec_counts(
                query,
                places,
                here,
                #[trigger] spec_front(query, places, been, here)[k],
            ),
    ensures
        count <= order.len(),
        forall|k: int|
            0 <= k < count ==> #[trigger] order[k] == spec_front(query, places, been, here)[k],
    decreases count,
{
    if count > 0 {
        let front = spec_front(query, places, been, here);
        let k = count - 1;
        lemma_the_first_of_the_front(query, places, been, here, order, k);
        let next = front[k];
        lemma_nothing_to_match(query, places[next as int]);
        assert(order.contains(next));
        let a = choose|a: int| 0 <= a < order.len() && order[a] == next;
        if a > k {
            let other = order[k];
            let m = front.index_of(other);
            assert(order[m] == order[k]);
        }
    }
}

/// The places that [`spec_others_since`] counts.
proof fn lemma_others_since(places: Seq<Place>, been: Seq<usize>, here: Option<usize>, k: int)
    requires
        -1 <= k < been.len(),
    ensures
        forall|i: usize| #[trigger]
            spec_others(places, been, here, k).contains(i) <==> i < places.len() && here != Some(i)
                && exists|l: int| k < l < been.len() && #[trigger] been[l] == i,
{
    let since = been.skip(k + 1);
    let other = |i: usize| i < places.len() && here != Some(i);
    assert forall|i: usize| #[trigger]
        spec_others(places, been, here, k).contains(i) <==> i < places.len() && here != Some(i)
            && exists|l: int| k < l < been.len() && #[trigger] been[l] == i by {
        if since.filter(other).contains(i) {
            let m = choose|m: int|
                0 <= m < since.filter(other).len() && since.filter(other)[m] == i;
            since.lemma_filter_pred(other, m);
            since.lemma_filter_contains_rev(other, i);
        }
        if other(i) && exists|l: int| k < l < been.len() && #[trigger] been[l] == i {
            let l = choose|l: int| k < l < been.len() && #[trigger] been[l] == i;
            since.lemma_filter_contains(other, l - k - 1);
        }
    }
}

/// QS-3. With nothing typed, reading back to the visit after `k` finds the
/// places focused since `k`, while they are fewer than five.
proof fn lemma_found_since(
    places: Seq<Place>,
    been: Seq<usize>,
    here: Option<usize>,
    k: int,
) -> (found: Seq<usize>)
    requires
        -1 <= k < been.len(),
        spec_others_since(places, been, here, k) < 5,
    ensures
        spec_front(Seq::empty(), places, been, here) == spec_front_after(
            Seq::empty(),
            places,
            been.take(k + 1),
            here,
            found,
        ),
        found.no_duplicates(),
        found.len() == spec_others_since(places, been, here, k),
        forall|i: usize| #[trigger]
            found.contains(i) <==> spec_others(places, been, here, k).contains(i),
        forall|l: int|
            0 <= l < found.len() ==> spec_counts(Seq::empty(), places, here, #[trigger] found[l]),
    decreases been.len() - k,
{
    let others = spec_others(places, been, here, k);
    lemma_others_since(places, been, here, k);
    let found = if k == been.len() - 1 {
        assert(been.take(k + 1) =~= been);
        Seq::empty()
    } else {
        let later = spec_others(places, been, here, k + 1);
        lemma_others_since(places, been, here, k + 1);
        vstd::set_lib::lemma_len_subset(later, others);
        let found = lemma_found_since(places, been, here, k + 1);
        let visits = been.take(k + 2);
        let last = been[k + 1];
        assert(visits.drop_last() =~= been.take(k + 1));
        if spec_counts(Seq::empty(), places, here, last) && !found.contains(last) {
            let more = found.push(last);
            assert(more[found.len() as int] == last);
            assert forall|i: usize| #[trigger] more.contains(i) <==> others.contains(i) by {
                if found.contains(i) {
                    let l = choose|l: int| 0 <= l < found.len() && found[l] == i;
                    assert(more[l] == i);
                }
            }
            more
        } else {
            found
        }
    };
    assert(found.to_set() =~= others);
    found.unique_seq_to_set();
    found
}

/// With nothing to match, a list is the switcher's if it holds what the query
/// admits, each place once, first the front and then the others, each two
/// of which stand by what waits in them.
proof fn lemma_an_order_of_literals(
    query: Seq<u32>,
    places: Seq<Place>,
    been: Seq<usize>,
    here: Option<usize>,
    front: Seq<usize>,
    order: Seq<usize>,
)
    requires
        spec_matched(query).len() == 0,
        front == spec_front(query, places, been, here),
        front.len() <= order.len(),
        forall|k: int| 0 <= k < front.len() ==> #[trigger] order[k] == front[k],
        forall|i: usize| #[trigger]
            order.contains(i) <==> i < places.len() && spec_admits(query, places[i as int].kind),
        order.no_duplicates(),
        forall|a: int, b: int|
            front.len() <= a < b < order.len() ==> spec_waits_before(
                places,
                here,
                #[trigger] order[a],
                #[trigger] order[b],
            ),
    ensures
        spec_order(query, places, been, here, order),
{
    lemma_front_after(query, places, been, here, Seq::empty());
    assert forall|i: usize| #[trigger] order.contains(i) <==> spec_listed(query, places, i) by {
        if i < places.len() {
            lemma_nothing_to_match(query, places[i as int]);
        }
    }
    assert forall|k: int| front.len() <= k < order.len() implies !front.contains(
        #[trigger] order[k],
    ) by {
        if front.contains(order[k]) {
            let l = choose|l: int| 0 <= l < front.len() && front[l] == order[k];
            assert(order[l] == order[k]);
        }
    }
}

/// The front of [`lemma_qs4_the_base_order_in_values`], read one visit at a
/// time.
proof fn lemma_the_front_in_values(places: Seq<Place>)
    requires
        places.len() == 10,
    ensures
        spec_front(Seq::empty(), places, seq![6usize, 0, 1, 2, 3, 4, 2, 5, 99], Some(5usize))
            == seq![2usize, 4, 3, 1, 0],
{
    assert(seq![2usize].push(4) =~= seq![2usize, 4]);
    assert(seq![2usize, 4].push(3) =~= seq![2usize, 4, 3]);
    reveal_with_fuel(spec_front_after, 9);
}

/// Where a list without repeats has one of its items.
proof fn lemma_index_of(list: Seq<usize>, k: int)
    requires
        list.no_duplicates(),
        0 <= k < list.len(),
    ensures
        list.contains(list[k]),
        list.index_of(list[k]) == k,
{
}

/// A merge keeps its order when it takes the first position left of one list,
/// which leads the first left of the other.
proof fn lemma_take(
    stands: Seq<Stand>,
    sorted: Seq<usize>,
    taken: Seq<usize>,
    at: int,
    other: Seq<usize>,
    other_at: int,
)
    requires
        0 <= at < taken.len(),
        0 <= other_at <= other.len(),
        spec_in_order(stands, sorted),
        spec_in_order(stands, taken),
        spec_in_order(stands, other),
        spec_before_rest(stands, sorted, taken, at),
        spec_before_rest(stands, sorted, other, other_at),
        other_at < other.len() ==> spec_leads(
            stands[taken[at] as int],
            stands[other[other_at] as int],
        ),
    ensures
        spec_in_order(stands, sorted.push(taken[at])),
        spec_before_rest(stands, sorted.push(taken[at]), taken, at + 1),
        spec_before_rest(stands, sorted.push(taken[at]), other, other_at),
        sorted.push(taken[at]).contains(taken[at]),
        forall|p: usize| #[trigger] sorted.contains(p) ==> sorted.push(taken[at]).contains(p),
{
    let longer = sorted.push(taken[at]);
    assert(longer[sorted.len() as int] == taken[at]);
    assert forall|p: usize| #[trigger] sorted.contains(p) implies longer.contains(p) by {
        let k = choose|k: int| 0 <= k < sorted.len() && sorted[k] == p;
        assert(longer[k] == p);
    }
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
    let nothing = Seq::<u32>::empty();
    let found = lemma_found_since(places, been, here, k);
    let visits = been.take(k + 1);
    lemma_others_since(places, been, here, k);
    lemma_front_after(nothing, places, visits.drop_last(), here, found.push(been[k]));
    lemma_the_front_stands_first(nothing, places, been, here, order);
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
    let nothing = Seq::<u32>::empty();
    let front = spec_front(nothing, places, been, here);
    lemma_front_after(nothing, places, been, here, Seq::empty());
    lemma_the_front_stands_first(nothing, places, been, here, order);
    if spec_others_since(places, been, here, -1) < 5 {
        let _ = lemma_found_since(places, been, here, -1);
    }
    assert forall|c: int| a <= c < order.len() implies !front.contains(#[trigger] order[c]) by {
        if front.contains(order[c]) {
            let k = choose|k: int| 0 <= k < front.len() && front[k] == order[c];
            assert(order[k] == order[c]);
        }
    }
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
    let been = seq![6usize, 0, 1, 2, 3, 4, 2, 5, 99];
    let front = seq![2usize, 4, 3, 1, 0];
    let order = seq![2usize, 4, 3, 1, 0, 8, 6, 7, 9, 5];
    lemma_the_front_in_values(places);
    lemma_an_order_of_literals(Seq::empty(), places, been, Some(5usize), front, order);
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
    let been = seq![6usize, 1, 2, 4, 5, 3];
    let rooms = seq![0x23u32];
    let front = seq![5usize, 4, 2, 1, 6];
    assert(spec_front(rooms, places, been, None) == front) by {
        reveal_with_fuel(spec_front_after, 7);
    }
    lemma_an_order_of_literals(rooms, places, been, None, front, seq![5usize, 4, 2, 1, 6, 0]);
    let directs = seq![0x40u32];
    assert(spec_front(directs, places, been, None) == seq![3usize]) by {
        reveal_with_fuel(spec_front_after, 7);
    }
    lemma_an_order_of_literals(directs, places, been, None, seq![3usize], seq![3usize, 7]);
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
    assert(spec_front(query, places, seq![2usize], Some(3usize)) == seq![2usize]) by {
        reveal_with_fuel(spec_front_after, 2);
    }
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
    let bare_query = if query.len() > 0 && (query[0] == 0x23 || query[0] == 0x40) {
        seq![query[0]]
    } else {
        Seq::empty()
    };
    lemma_front_after_by_kinds(query, bare_query, places, been, here, Seq::empty());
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
    let before = |i: usize, j: usize| spec_stands_before(query, places, been, here, i, j);
    lemma_strictly_ordered_lists_agree(one, other, before);
}

} // verus!
