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
//! holds indices into the places, the first to show first. Which place a query
//! finds, and how well, is component 15's: KT-23 to KT-27, the rule of
//! [`rank_named`](crate::keys::rank_named) for a name and what else finds it.
//!
//! Names and words are a user's text: nothing here is written to a log.
use crate::keys::{Leads, fit_of, sorted_positions};
#[cfg(verus_only)]
use crate::keys::{
    lemma_kt23_nothing_typed_fits_every_entry, lemma_step_by, lemma_steps_in_other_words,
    lemma_strictly_ordered_lists_agree, spec_apart, spec_reaches, spec_sorted, spec_spelled,
    spec_spread, spec_step, step_by,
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

/// QS-2. The step in which what is matched finds a place, by its name and by
/// its words as what else finds it (KT-27): 1 to 12, or 13 for not at all.
pub closed spec fn spec_found_step(query: Seq<u32>, place: Place) -> int {
    spec_step(spec_matched(query), place.name@, place.words@)
}

/// QS-2. Whether the place `i` is listed: the query admits its kind, and what
/// is matched finds it in one of the first ten steps, or loosely, in one of
/// the last two, while it finds no place that is admitted in the first ten.
pub closed spec fn spec_listed(query: Seq<u32>, places: Seq<Place>, i: usize) -> bool {
    &&& i < places.len()
    &&& spec_admits(query, places[i as int].kind)
    &&& {
        ||| spec_found_step(query, places[i as int]) <= 10
        ||| spec_found_step(query, places[i as int]) <= 12 && forall|j: int|
            0 <= j < places.len() && spec_admits(query, (#[trigger] places[j]).kind)
                ==> spec_found_step(query, places[j]) > 10
    }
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

/// QS-5. How far the letters that find a place stand apart (KT-26): 0 where
/// they are not scattered.
pub closed spec fn spec_found_spread(query: Seq<u32>, place: Place) -> int {
    spec_spread(spec_matched(query), place.name@, place.words@)
}

/// QS-5 and QS-6. Whether place `i` stands before place `j`: it is found in a
/// better step, or in the same one by letters closer together, or as well and
/// it stands first in the base order. Nothing to match finds every place in
/// the first step, so then the base order alone decides.
pub closed spec fn spec_stands_before(
    query: Seq<u32>,
    places: Seq<Place>,
    been: Seq<usize>,
    here: Option<usize>,
    i: usize,
    j: usize,
) -> bool {
    let step_i = spec_found_step(query, places[i as int]);
    let step_j = spec_found_step(query, places[j as int]);
    let spread_i = spec_found_spread(query, places[i as int]);
    let spread_j = spec_found_spread(query, places[j as int]);
    if step_i != step_j {
        step_i < step_j
    } else if spread_i != spread_j {
        spread_i < spread_j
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

/// QS-1 and QS-2, in other words than `spec_listed`: whether the place `i` is
/// listed for what is `typed` after the sigil, among the places of the kinds
/// that are `admitted`.
pub open spec fn spec_finds_among(
    typed: Seq<u32>,
    places: Seq<Place>,
    admitted: spec_fn(PlaceKind) -> bool,
    i: int,
) -> bool {
    &&& admitted(places[i].kind)
    &&& {
        ||| spec_reaches(typed, places[i].name@, places[i].words@, 10)
        ||| spec_reaches(typed, places[i].name@, places[i].words@, 12) && forall|j: int|
            0 <= j < places.len() && admitted((#[trigger] places[j]).kind) ==> !spec_reaches(
                typed,
                places[j].name@,
                places[j].words@,
                10,
            )
    }
}

/// What decides where a listed place stands, read once a place.
#[derive(Clone, Copy)]
struct Stand {
    /// The place's index.
    place: usize,
    /// The step it is found in.
    step: u8,
    /// How far the letters that find it stand apart.
    spread: usize,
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
    &&& stand.step == spec_found_step(query, place)
    &&& stand.spread == spec_found_spread(query, place)
    &&& stand.part == spec_part(query, places, been, here, stand.place)
    &&& stand.within == spec_within(query, places, been, here, stand.place)
}

/// How each of the first `upto` places is found: none where the query does not
/// admit it or finds nothing in it, and otherwise the step and the spread.
spec fn spec_all_fits(
    query: Seq<u32>,
    places: Seq<Place>,
    fits: Seq<Option<(u8, usize)>>,
    upto: int,
) -> bool {
    &&& fits.len() == upto
    &&& forall|i: int|
        0 <= i < upto ==> match #[trigger] fits[i] {
            Some((step, spread)) => spec_admits(query, places[i].kind) && step == spec_found_step(
                query,
                places[i],
            ) && step <= 12 && spread == spec_found_spread(query, places[i]),
            None => !spec_admits(query, places[i].kind) || spec_found_step(query, places[i]) > 12,
        }
}

/// Whether some place that is admitted is found in one of the first ten steps.
spec fn spec_some_close(query: Seq<u32>, places: Seq<Place>) -> bool {
    exists|j: int|
        0 <= j < places.len() && spec_admits(query, (#[trigger] places[j]).kind) && spec_found_step(
            query,
            places[j],
        ) <= 10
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

impl Leads for Stand {
    /// Whether the place of this stand stands before that of the other, by
    /// their stands.
    closed spec fn spec_leads(self, other: Self) -> bool {
        if self.step != other.step {
            self.step < other.step
        } else if self.spread != other.spread {
            self.spread < other.spread
        } else if self.part != other.part {
            self.part < other.part
        } else {
            self.within < other.within
        }
    }

    proof fn lemma_leads_on(one: Self, two: Self, three: Self) {
    }

    fn leads(&self, other: &Self) -> (before: bool) {
        if self.step != other.step {
            self.step < other.step
        } else if self.spread != other.spread {
            self.spread < other.spread
        } else if self.part != other.part {
            self.part < other.part
        } else {
            self.within < other.within
        }
    }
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
    /// shell puts a room's alias first in it, then the name and the account's
    /// label; nothing here relies on that.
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
///   finds it by its name or its words (KT-27), one found loosely only when no
///   admitted place is found better (KT-25), and it is listed once.
/// - QS-3: in front stand the five places focused last, the latest first,
///   each once, `here` and what the query does not admit left out of the
///   count.
/// - QS-4: the base order is those, then the places with a mention, then those
///   with something unread, then the others, each of the three by index, and
///   `here` last. With nothing to match the answer is in this order.
/// - QS-5: with something to match, places stand by the twelve steps of KT-27,
///   the words being what else finds a place, and in the steps of scattered
///   letters by how close those stand (KT-26).
/// - QS-6: places found equally well stand in the base order.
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
            i < places@.len() ==> (#[trigger] r@.contains(i) <==> spec_finds_among(
                query@.skip(1),
                places@,
                |kind: PlaceKind| kind is Room,
                i as int,
            )),
        // after `@` the direct messages that the rest finds,
        query@.len() > 0 && query@[0] == '@' as u32 ==> forall|i: usize|
            i < places@.len() ==> (#[trigger] r@.contains(i) <==> spec_finds_among(
                query@.skip(1),
                places@,
                |kind: PlaceKind| kind is Direct,
                i as int,
            )),
        // and otherwise the places that the whole query finds.
        query@.len() == 0 || (query@[0] != '#' as u32 && query@[0] != '@' as u32) ==> forall|
            i: usize,
        |
            i < places@.len() ==> (#[trigger] r@.contains(i) <==> spec_finds_among(
                query@,
                places@,
                |kind: PlaceKind| true,
                i as int,
            )),
        // With nothing typed every place is listed,
        query@.len() == 0 ==> r@.len() == places@.len(),
        // QS-4. the one the focus is in last,
        query@.len() == 0 ==> (here matches Some(h) ==> h < places@.len() ==> r@.last() == h),
        // QS-3. and the one focused before it first: `secondary-k` `enter`
        // goes back and forth between two rooms (D370).
        query@.len() == 0 && been@.len() >= 2 && here == Some(been@[been@.len() - 1])
            && been@[been@.len() - 2] != been@[been@.len() - 1] && been@[been@.len() - 2]
            < places@.len() ==> r@[0] == been@[been@.len() - 2],
        // QS-5. After the sigil, if there is one, whatever step a place is found
        // in, those before it are found in it or a better one.
        ({
            let typed = query@.skip(
                if query@.len() > 0 && (query@[0] == '#' as u32 || query@[0] == '@' as u32) {
                    1
                } else {
                    0
                },
            );
            typed.len() > 0 ==> forall|a: int, b: int, step: int|
                #![trigger r@[a], spec_reaches(typed, places@[r@[b] as int].name@, places@[r@[b] as int].words@, step)]
                0 <= a < b < r@.len() && spec_reaches(
                    typed,
                    places@[r@[b] as int].name@,
                    places@[r@[b] as int].words@,
                    step,
                ) ==> spec_reaches(
                    typed,
                    places@[r@[a] as int].name@,
                    places@[r@[a] as int].words@,
                    step,
                )
        }),
{
    let front = front_places(query, places, been, here);
    let matched = what_is_matched(query);
    let (fits, some_close) = found_places(query, matched, places);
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
            spec_all_fits(query@, places@, fits@, places@.len() as int),
            some_close == spec_some_close(query@, places@),
            spec_stands(query@, places@, been@, here, stands@, i as int),
        decreases places@.len() - i,
    {
        let ghost before = stands@;
        if let Some((step, spread)) = fits[i] {
            // The loose ones are left out where one is found better (KT-25).
            if step <= 10 || !some_close {
                let (part, within) = base_place(&places[i], front.as_slice(), here, i);
                stands.push(Stand { place: i, step, spread, part, within });
            }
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
    let sorted = sorted_positions(stands.as_slice(), 0, stands.len());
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
        let admitted = if query@.len() > 0 && query@[0] == 0x23 {
            |kind: PlaceKind| kind is Room
        } else if query@.len() > 0 && query@[0] == 0x40 {
            |kind: PlaceKind| kind is Direct
        } else {
            |kind: PlaceKind| true
        };
        lemma_an_order_in_other_words(
            query@,
            spec_matched(query@),
            admitted,
            places@,
            been@,
            here,
            order@,
        );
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

/// How each place is found that the query admits, and whether one is found in
/// one of the first ten steps, so that the loose ones are left out (QS-2).
fn found_places(query: &[u32], matched: &[u32], places: &[Place]) -> (r: (
    Vec<Option<(u8, usize)>>,
    bool,
))
    requires
        matched@ == spec_matched(query@),
    ensures
        spec_all_fits(query@, places@, r.0@, places@.len() as int),
        r.1 == spec_some_close(query@, places@),
{
    let mut fits: Vec<Option<(u8, usize)>> = Vec::with_capacity(places.len());
    let mut some_close = false;
    let mut i: usize = 0;
    while i < places.len()
        invariant
            i <= places@.len(),
            matched@ == spec_matched(query@),
            spec_all_fits(query@, places@, fits@, i as int),
            some_close == exists|j: int|
                0 <= j < i && spec_admits(query@, (#[trigger] places@[j]).kind) && spec_found_step(
                    query@,
                    places@[j],
                ) <= 10,
        decreases places@.len() - i,
    {
        let place = &places[i];
        let found = if admits(query, place.kind) {
            found_by(matched, place)
        } else {
            None
        };
        some_close = some_close || matches!(found, Some((0..=10, _)));
        fits.push(found);
        i += 1;
    }
    (fits, some_close)
}

/// How a place is found, if it is: the step, and how far the letters stand
/// apart (QS-2 and QS-5).
fn found_by(matched: &[u32], place: &Place) -> (r: Option<(u8, usize)>)
    ensures
        r is None <==> spec_step(matched@, place.name@, place.words@) > 12,
        r matches Some((step, spread)) ==> step == spec_step(matched@, place.name@, place.words@)
            && spread == spec_spread(matched@, place.name@, place.words@),
{
    let fit = fit_of(matched, place.name.as_slice(), place.words.as_slice());
    if fit.step > 12 {
        None
    } else {
        Some((fit.step, fit.spread))
    }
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

/// An empty text finds every place in the first step.
proof fn lemma_nothing_to_match(query: Seq<u32>, place: Place)
    requires
        spec_matched(query).len() == 0,
    ensures
        spec_found_step(query, place) == 1,
        spec_found_spread(query, place) == 0,
{
    assert(spec_matched(query) =~= Seq::empty());
    lemma_kt23_nothing_typed_fits_every_entry(place.name@, place.words@);
}

/// An empty text finds all of the places so.
proof fn lemma_nothing_finds_all(query: Seq<u32>, places: Seq<Place>)
    requires
        spec_matched(query).len() == 0,
    ensures
        forall|i: int|
            0 <= i < places.len() ==> spec_found_step(query, #[trigger] places[i]) == 1
                && spec_found_spread(query, places[i]) == 0,
{
    assert forall|i: int| 0 <= i < places.len() implies spec_found_step(query, #[trigger] places[i])
        == 1 && spec_found_spread(query, places[i]) == 0 by {
        lemma_nothing_to_match(query, places[i]);
    }
}

/// With nothing to match the base order alone decides.
proof fn lemma_nothing_leaves_the_base_order(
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
        forall|a: int| 0 <= a < order.len() ==> (#[trigger] order[a]) < places.len(),
        forall|a: int, b: int|
            0 <= a < b < order.len() ==> spec_base_before(
                query,
                places,
                been,
                here,
                #[trigger] order[a],
                #[trigger] order[b],
            ),
{
    assert forall|a: int| 0 <= a < order.len() implies (#[trigger] order[a]) < places.len() by {
        assert(order.contains(order[a]));
    }
    assert forall|a: int, b: int| 0 <= a < b < order.len() implies spec_base_before(
        query,
        places,
        been,
        here,
        #[trigger] order[a],
        #[trigger] order[b],
    ) by {
        lemma_nothing_to_match(query, places[order[a] as int]);
        lemma_nothing_to_match(query, places[order[b] as int]);
        assert(spec_stands_before(query, places, been, here, order[a], order[b]));
    }
}

/// QS-1, QS-2 and QS-5 in the words of [`switcher_order`]'s clauses: `typed` is
/// what is matched, and `admitted` says which kinds the query admits.
proof fn lemma_an_order_in_other_words(
    query: Seq<u32>,
    typed: Seq<u32>,
    admitted: spec_fn(PlaceKind) -> bool,
    places: Seq<Place>,
    been: Seq<usize>,
    here: Option<usize>,
    order: Seq<usize>,
)
    requires
        spec_order(query, places, been, here, order),
        typed == spec_matched(query),
        forall|kind: PlaceKind| #[trigger] admitted(kind) == spec_admits(query, kind),
    ensures
        forall|i: usize|
            i < places.len() ==> (#[trigger] order.contains(i) <==> spec_finds_among(
                typed,
                places,
                admitted,
                i as int,
            )),
        typed.len() > 0 ==> forall|a: int, b: int, step: int|
            #![trigger order[a], spec_reaches(typed, places[order[b] as int].name@, places[order[b] as int].words@, step)]
            0 <= a < b < order.len() && spec_reaches(
                typed,
                places[order[b] as int].name@,
                places[order[b] as int].words@,
                step,
            ) ==> spec_reaches(
                typed,
                places[order[a] as int].name@,
                places[order[a] as int].words@,
                step,
            ),
{
    hide(spec_reaches);
    assert forall|j: int| 0 <= j < places.len() implies (spec_reaches(
        typed,
        (#[trigger] places[j]).name@,
        places[j].words@,
        10,
    ) <==> spec_found_step(query, places[j]) <= 10) by {
        lemma_steps_in_other_words(typed, places[j].name@, places[j].words@, 10);
    }
    assert forall|i: usize| i < places.len() implies (#[trigger] order.contains(i)
        <==> spec_finds_among(typed, places, admitted, i as int)) by {
        lemma_steps_in_other_words(typed, places[i as int].name@, places[i as int].words@, 12);
        assert(admitted(places[i as int].kind) == spec_admits(query, places[i as int].kind));
        if forall|j: int|
            0 <= j < places.len() && spec_admits(query, (#[trigger] places[j]).kind)
                ==> spec_found_step(query, places[j]) > 10 {
        } else {
            let j = choose|j: int|
                0 <= j < places.len() && spec_admits(query, (#[trigger] places[j]).kind)
                    && spec_found_step(query, places[j]) <= 10;
            assert(admitted(places[j].kind));
        }
    }
    assert forall|a: int, b: int, step: int|
        #![trigger order[a], spec_reaches(typed, places[order[b] as int].name@, places[order[b] as int].words@, step)]
        typed.len() > 0 && 0 <= a < b < order.len() && spec_reaches(
            typed,
            places[order[b] as int].name@,
            places[order[b] as int].words@,
            step,
        ) implies spec_reaches(
        typed,
        places[order[a] as int].name@,
        places[order[a] as int].words@,
        step,
    ) by {
        let one = places[order[a] as int];
        let other = places[order[b] as int];
        lemma_steps_in_other_words(typed, one.name@, one.words@, step);
        lemma_steps_in_other_words(typed, other.name@, other.words@, step);
        assert(spec_stands_before(query, places, been, here, order[a], order[b]));
    }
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
        a.spec_leads(b) == spec_stands_before(query, places, been, here, a.place, b.place),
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
        lemma_nothing_finds_all(query, places);
        assert forall|i: usize| i < places.len() implies order.contains(i) by {
            assert(spec_found_step(query, places[i as int]) == 1);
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
        lemma_nothing_leaves_the_base_order(query, places, been, here, order);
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
    lemma_nothing_finds_all(query, places);
    assert forall|i: usize| #[trigger] order.contains(i) <==> spec_listed(query, places, i) by {
        if i < places.len() {
            assert(spec_found_step(query, places[i as int]) == 1);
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
    assert forall|a: int, b: int| 0 <= a < b < order.len() implies spec_stands_before(
        query,
        places,
        been,
        here,
        #[trigger] order[a],
        #[trigger] order[b],
    ) by {
        assert(order.contains(order[a]) && order.contains(order[b]));
        assert(spec_base_before(query, places, been, here, order[a], order[b]));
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
    lemma_nothing_leaves_the_base_order(nothing, places, been, here, order);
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

/// QS-2, QS-5 and QS-6 in values: `ab` typed over eight places, each with its
/// name and its words. 3 "ab" is it; 1 "cab" and 2 "dab" have it inside their
/// names; 0 "x" and 5 "y" have it as a later word of their words, "x ab" and "y
/// ab"; 4 "z" has its letters over three code points of "z a b"; and 6 "a big
/// bus" over three of its name. 7 "a long bus" has them over eight, which is
/// loose, and is left out. 2 was focused before, 4, 5 and 7 have a mention, and
/// the focus is in 3. So 3 is first though the focus is in it, 2 comes before 1
/// for its visit, 5 before 0 for its mention, and 6 before 4, by its name,
/// though 4 has a mention.
pub proof fn lemma_qs5_typing_in_values(query: Seq<u32>, places: Seq<Place>)
    requires
        query == spec_spelled("ab"),
        places.len() == 8,
        forall|i: int|
            0 <= i < 8 ==> ((#[trigger] places[i]).mentions <==> i == 4 || i == 5 || i == 7)
                && !places[i].unread,
        places[0].name@ == spec_spelled("x") && places[0].words@ == spec_spelled("x ab"),
        places[1].name@ == spec_spelled("cab") && places[1].words@ == spec_spelled("cab"),
        places[2].name@ == spec_spelled("dab") && places[2].words@ == spec_spelled("dab"),
        places[3].name@ == spec_spelled("ab") && places[3].words@ == spec_spelled("ab"),
        places[4].name@ == spec_spelled("z") && places[4].words@ == spec_spelled("z a b"),
        places[5].name@ == spec_spelled("y") && places[5].words@ == spec_spelled("y ab"),
        places[6].name@ == spec_spelled("a big bus") && places[6].words@ == spec_spelled(
            "a big bus",
        ),
        places[7].name@ == spec_spelled("a long bus") && places[7].words@ == spec_spelled(
            "a long bus",
        ),
    ensures
        spec_order(query, places, seq![2usize], Some(3usize), seq![3usize, 2, 1, 5, 0, 6, 4]),
{
    reveal_strlit("ab");
    reveal_strlit("x");
    reveal_strlit("x ab");
    reveal_strlit("cab");
    reveal_strlit("dab");
    reveal_strlit("z");
    reveal_strlit("z a b");
    reveal_strlit("y");
    reveal_strlit("y ab");
    reveal_strlit("a big bus");
    reveal_strlit("a long bus");
    assert(spec_spelled("ab") =~= seq![97u32, 98]);
    assert(spec_spelled("x") =~= seq![120u32]);
    assert(spec_spelled("x ab") =~= seq![120u32, 32, 97, 98]);
    assert(spec_spelled("cab") =~= seq![99u32, 97, 98]);
    assert(spec_spelled("dab") =~= seq![100u32, 97, 98]);
    assert(spec_spelled("z") =~= seq![122u32]);
    assert(spec_spelled("z a b") =~= seq![122u32, 32, 97, 32, 98]);
    assert(spec_spelled("y") =~= seq![121u32]);
    assert(spec_spelled("y ab") =~= seq![121u32, 32, 97, 98]);
    assert(spec_spelled("a big bus") =~= seq![97u32, 32, 98, 105, 103, 32, 98, 117, 115]);
    assert(spec_spelled("a long bus") =~= seq![97u32, 32, 108, 111, 110, 103, 32, 98, 117, 115]);
    assert(spec_matched(query) == query);
    assert(step_by(seq![97u32, 98], seq![120u32], seq![120u32, 32, 97, 98]) == (7int, 0int))
        by (compute_only);
    lemma_step_by(query, places[0].name@, places[0].words@);
    assert(step_by(seq![97u32, 98], seq![99u32, 97, 98], seq![99u32, 97, 98]) == (6int, 0int))
        by (compute_only);
    lemma_step_by(query, places[1].name@, places[1].words@);
    assert(step_by(seq![97u32, 98], seq![100u32, 97, 98], seq![100u32, 97, 98]) == (6int, 0int))
        by (compute_only);
    lemma_step_by(query, places[2].name@, places[2].words@);
    assert(step_by(seq![97u32, 98], seq![97u32, 98], seq![97u32, 98]) == (1int, 0int))
        by (compute_only);
    lemma_step_by(query, places[3].name@, places[3].words@);
    assert(step_by(seq![97u32, 98], seq![122u32], seq![122u32, 32, 97, 32, 98]) == (10int, 3int))
        by (compute_only);
    lemma_step_by(query, places[4].name@, places[4].words@);
    assert(step_by(seq![97u32, 98], seq![121u32], seq![121u32, 32, 97, 98]) == (7int, 0int))
        by (compute_only);
    lemma_step_by(query, places[5].name@, places[5].words@);
    assert(step_by(
        seq![97u32, 98],
        seq![97u32, 32, 98, 105, 103, 32, 98, 117, 115],
        seq![97u32, 32, 98, 105, 103, 32, 98, 117, 115],
    ) == (9int, 3int)) by (compute_only);
    lemma_step_by(query, places[6].name@, places[6].words@);
    assert(step_by(
        seq![97u32, 98],
        seq![97u32, 32, 108, 111, 110, 103, 32, 98, 117, 115],
        seq![97u32, 32, 108, 111, 110, 103, 32, 98, 117, 115],
    ) == (11int, 8int)) by (compute_only);
    lemma_step_by(query, places[7].name@, places[7].words@);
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
            &&& spec_step(rest, one.name@, one.words@) == spec_step(rest, other.name@, other.words@)
            &&& spec_spread(rest, one.name@, one.words@) == spec_spread(
                rest,
                other.name@,
                other.words@,
            )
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
    assert(spec_matched(bare_query) =~= Seq::empty());
    lemma_nothing_leaves_the_base_order(bare_query, places, been, here, bare);
    assert(spec_stands_before(query, places, been, here, typed[a], typed[b]));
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
