// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! What is on the space rail and in which order (component 162 of
//! [verification.md](../../../../docs/verification.md), RA-1 to RA-3): the
//! insertion that builds the rail, and that a rail is the one sequence of its
//! entries in which each comes before the next.
#[cfg(verus_only)]
use super::orders::{lemma_less_parts, lemma_less_through, lemma_less_total};
use super::orders::{lent, less, read, same};
use super::{RailSpace, SpaceTab};
#[cfg(verus_only)]
use super::{
    RailSpaceModel, spec_comes_first, spec_given, spec_has_order, spec_has_tab, spec_is_first,
    spec_less, spec_named_at, spec_outside, spec_put_in, spec_rail, spec_rail_entries, spec_read,
    spec_sorts_before, spec_spaces, spec_stands_before,
};
use vstd::prelude::*;

verus! {

// One entry before another.
/// Of two entries exactly one comes first.
pub(super) proof fn lemma_one_comes_first(p: Option<Seq<u8>>, i: int, q: Option<Seq<u8>>, j: int)
    requires
        i != j,
    ensures
        spec_comes_first(p, i, q, j) <==> !spec_comes_first(q, j, p, i),
{
    if let (Some(a), Some(b)) = (spec_read(p), spec_read(q)) {
        lemma_less_total(a, b);
    }
}

/// What comes before an entry comes before all behind it.
proof fn lemma_comes_through(
    p: Option<Seq<u8>>,
    i: int,
    q: Option<Seq<u8>>,
    j: int,
    r: Option<Seq<u8>>,
    k: int,
)
    requires
        spec_comes_first(p, i, q, j),
        spec_comes_first(q, j, r, k),
    ensures
        spec_comes_first(p, i, r, k),
{
    if let (Some(a), Some(b), Some(c)) = (spec_read(p), spec_read(q), spec_read(r)) {
        if spec_less(a, b) && spec_less(b, c) {
            lemma_less_through(a, b, c);
        }
    }
}

/// Whether the entry `i` comes before the entry `j`.
pub(super) open spec fn spec_before(spaces: Seq<RailSpaceModel>, i: int, j: int) -> bool {
    spec_comes_first(spaces[i].order, i, spaces[j].order, j)
}

/// Whether each of the entries comes before all behind it.
pub(super) open spec fn spec_ranked(spaces: Seq<RailSpaceModel>, places: Seq<int>) -> bool {
    forall|a: int, b: int|
        #![trigger places[a], places[b]]
        0 <= a < b < places.len() ==> spec_before(spaces, places[a], places[b])
}

// The insertion.
/// Whether `k` is where the entry `i` goes: behind the last that comes before
/// it.
spec fn spec_goes_to(spaces: Seq<RailSpaceModel>, places: Seq<int>, i: int, k: int) -> bool {
    &&& 0 <= k <= places.len()
    &&& k > 0 ==> spec_before(spaces, places[k - 1], i)
    &&& forall|a: int| k <= a < places.len() ==> !spec_before(spaces, #[trigger] places[a], i)
}

/// The walk of `spec_put_in` puts the entry there.
proof fn lemma_put_there(spaces: Seq<RailSpaceModel>, places: Seq<int>, i: int, k: int)
    requires
        spec_goes_to(spaces, places, i, k),
    ensures
        spec_put_in(spaces, places, i) == places.insert(k, i),
    decreases places.len(),
{
    if k == places.len() {
        assert(places.insert(k, i) =~= places.push(i));
    } else {
        assert(!spec_before(spaces, places[places.len() - 1], i));
        lemma_put_there(spaces, places.drop_last(), i, k);
        assert(places.insert(k, i) =~= places.drop_last().insert(k, i).push(places.last()));
    }
}

/// There is such a place.
proof fn lemma_goes_somewhere(spaces: Seq<RailSpaceModel>, places: Seq<int>, i: int) -> (k: int)
    ensures
        spec_goes_to(spaces, places, i, k),
    decreases places.len(),
{
    if places.len() == 0 || spec_before(spaces, places.last(), i) {
        places.len() as int
    } else {
        let k = lemma_goes_somewhere(spaces, places.drop_last(), i);
        assert forall|a: int| k <= a < places.len() implies !spec_before(
            spaces,
            #[trigger] places[a],
            i,
        ) by {
            if a < places.len() - 1 {
                assert(places.drop_last()[a] == places[a]);
            }
        }
        k
    }
}

/// The entries of a rail stay in their order when one is put where it goes.
proof fn lemma_ranked_with(spaces: Seq<RailSpaceModel>, places: Seq<int>, i: int, k: int)
    requires
        spec_ranked(spaces, places),
        !places.contains(i),
        spec_goes_to(spaces, places, i, k),
    ensures
        spec_ranked(spaces, places.insert(k, i)),
{
    let now = places.insert(k, i);
    assert forall|a: int, b: int|
        #![trigger now[a], now[b]]
        0 <= a < b < now.len() implies spec_before(spaces, now[a], now[b]) by {
        if b == k {
            if a < k - 1 {
                let (x, y) = (places[a], places[k - 1]);
                lemma_comes_through(spaces[x].order, x, spaces[y].order, y, spaces[i].order, i);
            }
        } else if a == k {
            let y = places[b - 1];
            lemma_one_comes_first(spaces[y].order, y, spaces[i].order, i);
        } else {
            let x = if a < k {
                a
            } else {
                a - 1
            };
            let y = if b < k {
                b
            } else {
                b - 1
            };
            assert(now[a] == places[x] && now[b] == places[y]);
        }
    }
}

/// Whether the entry `i` is on the rail.
pub(super) open spec fn spec_on_rail(spaces: Seq<RailSpaceModel>, i: int) -> bool {
    0 <= i < spaces.len() && spec_is_first(spaces, i) && spec_has_tab(spaces[i])
}

/// RA-1 and RA-2. The rail's entries are those that name their space first and
/// have a tab, each before all behind it.
pub(super) proof fn lemma_rail_entries(spaces: Seq<RailSpaceModel>)
    ensures
        forall|i: int| #[trigger]
            spec_rail_entries(spaces).contains(i) <==> spec_on_rail(spaces, i),
        spec_ranked(spaces, spec_rail_entries(spaces)),
    decreases spaces.len(),
{
    if spaces.len() > 0 {
        let earlier = spaces.drop_last();
        let before = spec_rail_entries(earlier);
        let last = spaces.len() - 1;
        lemma_rail_entries(earlier);
        assert forall|i: int| 0 <= i < last implies (#[trigger] spec_on_rail(earlier, i)
            <==> spec_on_rail(spaces, i)) by {
            assert(spaces[i] == earlier[i]);
            assert(forall|j: int| 0 <= j < i ==> spaces[j] == earlier[j]);
        }
        assert forall|a: int| 0 <= a < before.len() implies 0 <= #[trigger] before[a] < last by {
            assert(before.contains(before[a]));
        }
        assert(spec_ranked(spaces, before)) by {
            assert forall|a: int, b: int|
                #![trigger before[a], before[b]]
                0 <= a < b < before.len() implies spec_before(spaces, before[a], before[b]) by {
                assert(spec_before(earlier, before[a], before[b]));
            }
        }
        if spec_on_rail(spaces, last) {
            let k = lemma_goes_somewhere(spaces, before, last);
            lemma_put_there(spaces, before, last, k);
            lemma_ranked_with(spaces, before, last, k);
            let now = before.insert(k, last);
            assert(spec_rail_entries(spaces) == now);
            assert forall|i: int| #[trigger] now.contains(i) <==> spec_on_rail(spaces, i) by {
                if now.contains(i) {
                    let a = now.index_of(i);
                    if a != k {
                        assert(now[a] == before[if a < k {
                            a
                        } else {
                            a - 1
                        }]);
                        assert(before.contains(i));
                        assert(spec_on_rail(earlier, i));
                    }
                } else if spec_on_rail(spaces, i) {
                    if i == last {
                        assert(now[k] == i);
                    } else {
                        assert(spec_on_rail(earlier, i));
                        assert(before.contains(i));
                        let a = before.index_of(i);
                        assert(now[if a < k {
                            a
                        } else {
                            a + 1
                        }] == i);
                    }
                }
            }
        } else {
            assert forall|i: int| #[trigger] before.contains(i) <==> spec_on_rail(spaces, i) by {
                if before.contains(i) {
                    assert(spec_on_rail(earlier, i));
                } else if spec_on_rail(spaces, i) {
                    assert(spec_on_rail(earlier, i));
                }
            }
        }
    }
}

/// Two lists of the same entries, each in the rail's order, are one list.
pub(super) proof fn lemma_one_sequence(spaces: Seq<RailSpaceModel>, a: Seq<int>, b: Seq<int>)
    requires
        spec_ranked(spaces, a),
        spec_ranked(spaces, b),
        a.no_duplicates(),
        b.no_duplicates(),
        forall|i: int|
            #![trigger a.contains(i)]
            #![trigger b.contains(i)]
            a.contains(i) <==> b.contains(i),
    ensures
        a == b,
    decreases a.len(),
{
    if a.len() == 0 {
        if b.len() > 0 {
            assert(b.contains(b[0]));
        }
        assert(a =~= b);
    } else {
        assert(a.contains(a.last()));
        assert(b.contains(a.last()));
        let (x, y) = (a.last(), b.last());
        if x != y {
            assert(b.contains(y));
            assert(a.contains(y));
            let at = a.index_of(y);
            let bt = b.index_of(x);
            assert(spec_before(spaces, a[at], a[a.len() - 1]));
            assert(spec_before(spaces, b[bt], b[b.len() - 1]));
            lemma_one_comes_first(spaces[x].order, x, spaces[y].order, y);
        }
        let (c, d) = (a.drop_last(), b.drop_last());
        assert forall|i: int|
            #![trigger c.contains(i)]
            #![trigger d.contains(i)]
            c.contains(i) <==> d.contains(i) by {
            if c.contains(i) {
                let t = c.index_of(i);
                assert(a[t] == i);
                assert(a.contains(i));
                assert(b.contains(i));
                let s = b.index_of(i);
                assert(s != b.len() - 1);
                assert(d[s] == i);
            }
            if d.contains(i) {
                let t = d.index_of(i);
                assert(b[t] == i);
                assert(b.contains(i));
                assert(a.contains(i));
                let s = a.index_of(i);
                assert(s != a.len() - 1);
                assert(c[s] == i);
            }
        }
        lemma_one_sequence(spaces, c, d);
        assert(a =~= c.push(x));
        assert(b =~= d.push(y));
    }
}

/// The rail's entries are different ones.
pub(super) proof fn lemma_rail_once(spaces: Seq<RailSpaceModel>)
    ensures
        spec_rail_entries(spaces).no_duplicates(),
        spec_rail(spaces).no_duplicates(),
        spec_rail(spaces).len() == spec_rail_entries(spaces).len(),
        forall|a: int|
            0 <= a < spec_rail_entries(spaces).len() ==> spec_on_rail(
                spaces,
                #[trigger] spec_rail_entries(spaces)[a],
            ),
{
    lemma_rail_entries(spaces);
    let places = spec_rail_entries(spaces);
    assert forall|a: int| 0 <= a < places.len() implies spec_on_rail(
        spaces,
        #[trigger] places[a],
    ) by {
        assert(places.contains(places[a]));
    }
    assert forall|a: int, b: int| 0 <= a < b < places.len() implies places[a] != places[b] by {
        assert(spec_before(spaces, places[a], places[b]));
        if let Some(it) = spec_read(spaces[places[a]].order) {
            lemma_less_total(it, it);
        }
    }
    lemma_names(spaces, places);
}

/// Entries that each name their space first name each space once.
proof fn lemma_names(spaces: Seq<RailSpaceModel>, places: Seq<int>)
    requires
        places.no_duplicates(),
        forall|a: int|
            0 <= a < places.len() ==> 0 <= #[trigger] places[a] < spaces.len() && spec_is_first(
                spaces,
                places[a],
            ),
    ensures
        places.map_values(|i: int| spaces[i].space).no_duplicates(),
{
    let names = places.map_values(|i: int| spaces[i].space);
    assert forall|a: int, b: int| 0 <= a < b < names.len() implies names[a] != names[b] by {
        let (i, j) = (places[a], places[b]);
        assert(i != j);
        if i < j {
            assert(spaces[i].space != spaces[j].space);
        } else {
            assert(spaces[j].space != spaces[i].space);
        }
    }
}

// The rail, computed.
/// Decides whether the first of two entries comes first (RA-2).
fn comes_first(one: Option<&[u8]>, at: usize, other: Option<&[u8]>, than: usize) -> (first: bool)
    ensures
        first == spec_comes_first(spec_given(one), at as int, spec_given(other), than as int),
{
    let (mine, theirs) = (read(one), read(other));
    match (mine, theirs) {
        (Some(a), Some(b)) => less(a, b) || (at < than && same(mine, theirs)),
        (Some(_), None) => true,
        (None, Some(_)) => false,
        (None, None) => at < than,
    }
}

/// Decides whether a space has a tab (RA-1).
fn has_tab(one: &RailSpace) -> (tab: bool)
    ensures
        tab == spec_has_tab(one@),
{
    match one.choice {
        SpaceTab::Shown => true,
        SpaceTab::Automatic => one.top_level,
        SpaceTab::Hidden => false,
    }
}

/// Decides whether no earlier entry names the space of the entry `at`.
fn is_first(spaces: &[RailSpace], at: usize) -> (first: bool)
    requires
        at < spaces@.len(),
    ensures
        first == spec_is_first(spec_spaces(spaces@), at as int),
{
    let mut i: usize = 0;
    while i < at
        invariant
            i <= at < spaces@.len(),
            forall|j: int|
                0 <= j < i ==> (#[trigger] spec_spaces(spaces@)[j]).space
                    != spaces@[at as int].space,
        decreases at - i,
    {
        if spaces[i].space == spaces[at].space {
            assert(spec_spaces(spaces@)[i as int].space == spaces@[at as int].space);
            return false;
        }
        i += 1;
    }
    true
}

/// Places in a list, in a specification.
pub(super) open spec fn spec_places(places: Seq<usize>) -> Seq<int> {
    places.map_values(|i: usize| i as int)
}

/// The rail's entries, by an insertion of each where it goes.
pub(super) fn entries(spaces: &[RailSpace]) -> (places: Vec<usize>)
    ensures
        spec_places(places@) == spec_rail_entries(spec_spaces(spaces@)),
{
    let ghost all = spec_spaces(spaces@);
    let mut places: Vec<usize> = Vec::new();
    assert(spec_places(places@) =~= spec_rail_entries(all.take(0)));
    let mut i: usize = 0;
    while i < spaces.len()
        invariant
            all == spec_spaces(spaces@),
            i <= spaces@.len(),
            spec_places(places@) == spec_rail_entries(all.take(i as int)),
        decreases spaces@.len() - i,
    {
        let ghost now = all.take(i + 1);
        proof {
            assert(now.drop_last() =~= all.take(i as int));
            assert(now[i as int] == spaces@[i as int]@);
            assert(spec_is_first(now, i as int) == spec_is_first(all, i as int)) by {
                assert(forall|j: int| 0 <= j <= i ==> now[j] == all[j]);
            }
            lemma_rail_once(all.take(i as int));
        }
        if has_tab(&spaces[i]) && is_first(spaces, i) {
            let ghost before = spec_places(places@);
            let mut k: usize = places.len();
            while k > 0 && !comes_first(
                lent(&spaces[places[k - 1]].order),
                places[k - 1],
                lent(&spaces[i].order),
                i,
            )
                invariant
                    all == spec_spaces(spaces@),
                    i < spaces@.len(),
                    now == all.take(i + 1),
                    k <= places@.len(),
                    before == spec_places(places@),
                    forall|a: int| 0 <= a < before.len() ==> 0 <= #[trigger] before[a] < i,
                    forall|a: int|
                        #![trigger before[a]]
                        #![trigger places@[a]]
                        0 <= a < before.len() ==> before[a] == places@[a],
                    forall|a: int|
                        k <= a < before.len() ==> !spec_before(now, #[trigger] before[a], i as int),
                ensures
                    k > 0 ==> spec_before(now, before[k - 1], i as int),
                decreases k,
            {
                k -= 1;
            }
            proof {
                lemma_put_there(now, before, i as int, k as int);
            }
            places.insert(k, i);
            assert(spec_places(places@) =~= before.insert(k as int, i as int));
        }
        i += 1;
    }
    assert(all.take(all.len() as int) =~= all);
    places
}

/// The first entry that names a space, in the terms of the list given.
pub(super) proof fn lemma_named(spaces: Seq<RailSpace>, i: int, space: u64)
    ensures
        spec_named_at(spaces, i, space) <==> 0 <= i < spaces.len() && spaces[i].space == space
            && spec_is_first(spec_spaces(spaces), i),
{
    let all = spec_spaces(spaces);
    assert(forall|j: int| 0 <= j < spaces.len() ==> (#[trigger] all[j]).space == spaces[j].space);
    if 0 <= i < spaces.len() && spaces[i].space == space && spec_is_first(all, i) {
        assert forall|j: int| 0 <= j < i implies (#[trigger] spaces[j]).space != space by {
            assert(all[j].space != all[i].space);
        }
    }
}

/// RA-1 and RA-2, in the terms of the list given.
pub(super) proof fn lemma_rail_written_out(spaces: Seq<RailSpace>)
    ensures
        ({
            let tabs = spec_rail(spec_spaces(spaces));
            &&& tabs.no_duplicates()
            &&& forall|space: u64| #[trigger]
                tabs.contains(space) <==> exists|i: int| #[trigger]
                    spec_named_at(spaces, i, space) && (spaces[i].choice is Shown || (
                    spaces[i].choice is Automatic && spaces[i].top_level))
            &&& forall|a: int, b: int, i: int, j: int|
                #![trigger spec_named_at(spaces, i, tabs[a]), spec_named_at(spaces, j, tabs[b])]
                0 <= a < b < tabs.len() && spec_named_at(spaces, i, tabs[a]) && spec_named_at(
                    spaces,
                    j,
                    tabs[b],
                ) ==> spec_stands_before(spaces, i, j)
        }),
{
    let all = spec_spaces(spaces);
    let places = spec_rail_entries(all);
    let tabs = spec_rail(all);
    lemma_rail_entries(all);
    lemma_rail_once(all);
    assert forall|space: u64| #[trigger]
        tabs.contains(space) <==> exists|i: int| #[trigger]
            spec_named_at(spaces, i, space) && (spaces[i].choice is Shown || (
            spaces[i].choice is Automatic && spaces[i].top_level)) by {
        if tabs.contains(space) {
            let a = tabs.index_of(space);
            let i = places[a];
            assert(spec_on_rail(all, i));
            lemma_named(spaces, i, space);
            assert(spec_named_at(spaces, i, space));
        }
        if exists|i: int| #[trigger]
            spec_named_at(spaces, i, space) && (spaces[i].choice is Shown || (
            spaces[i].choice is Automatic && spaces[i].top_level)) {
            let i = choose|i: int| #[trigger]
                spec_named_at(spaces, i, space) && (spaces[i].choice is Shown || (
                spaces[i].choice is Automatic && spaces[i].top_level));
            lemma_named(spaces, i, space);
            assert(all[i] == spaces[i]@);
            assert(spec_on_rail(all, i));
            assert(places.contains(i));
            let a = places.index_of(i);
            assert(tabs[a] == space);
        }
    }
    assert forall|a: int, b: int, i: int, j: int|
        #![trigger spec_named_at(spaces, i, tabs[a]), spec_named_at(spaces, j, tabs[b])]
        0 <= a < b < tabs.len() && spec_named_at(spaces, i, tabs[a]) && spec_named_at(
            spaces,
            j,
            tabs[b],
        ) implies spec_stands_before(spaces, i, j) by {
        let (x, y) = (places[a], places[b]);
        assert(spec_on_rail(all, x) && spec_on_rail(all, y));
        lemma_named(spaces, x, tabs[a]);
        lemma_named(spaces, y, tabs[b]);
        assert(x == i && y == j) by {
            assert(spec_named_at(spaces, x, tabs[a]));
            assert(spec_named_at(spaces, y, tabs[b]));
            assert(!(x < i) && !(i < x) && !(y < j) && !(j < y));
        }
        assert(spec_before(all, places[a], places[b]));
        lemma_has_order(spaces[i]);
        lemma_has_order(spaces[j]);
        if spec_has_order(spaces[i]) && spec_has_order(spaces[j]) {
            let (p, q) = (spaces[i].order->0@, spaces[j].order->0@);
            if spec_less(p, q) {
                let k = lemma_less_parts(p, q);
                assert(spec_sorts_before(p, q));
            }
        }
    }
}

/// RA-4, in the terms of the list given.
proof fn lemma_has_order(one: RailSpace)
    ensures
        spec_has_order(one) <==> spec_read(one@.order) is Some,
        spec_has_order(one) ==> spec_read(one@.order) == Some(one.order->0@),
{
}

// The Rooms tab.
/// Whether the Rooms tab lists the entry `i`.
pub(super) open spec fn spec_listed(spaces: Seq<RailSpaceModel>, i: int) -> bool {
    &&& 0 <= i < spaces.len()
    &&& spec_is_first(spaces, i)
    &&& spaces[i].top_level
    &&& spaces[i].choice is Hidden
}

/// Whether `rows` are the spaces of the entries `places`, which are all that
/// the Rooms tab lists of the first `n`, by rising place.
pub(super) open spec fn spec_lists(
    spaces: Seq<RailSpaceModel>,
    places: Seq<int>,
    rows: Seq<u64>,
    n: int,
) -> bool {
    &&& rows == places.map_values(|i: int| spaces[i].space)
    &&& forall|a: int|
        0 <= a < places.len() ==> #[trigger] places[a] < n && spec_listed(spaces, places[a])
    &&& forall|a: int, b: int|
        #![trigger places[a], places[b]]
        0 <= a < b < places.len() ==> places[a] < places[b]
    &&& forall|i: int| i < n && #[trigger] spec_listed(spaces, i) ==> places.contains(i)
}

/// RA-3. The entries that the Rooms tab lists.
pub(super) proof fn lemma_outside_entries(spaces: Seq<RailSpaceModel>, n: int) -> (places: Seq<int>)
    requires
        0 <= n <= spaces.len(),
    ensures
        spec_lists(spaces, places, spec_outside(spaces.take(n)), n),
    decreases n,
{
    if n == 0 {
        assert(spec_outside(spaces.take(0)) =~= Seq::<int>::empty().map_values(
            |i: int| spaces[i].space,
        ));
        Seq::empty()
    } else {
        let before = lemma_outside_entries(spaces, n - 1);
        let now = spaces.take(n);
        assert(now.drop_last() =~= spaces.take(n - 1));
        assert(spec_is_first(now, n - 1) == spec_is_first(spaces, n - 1)) by {
            assert(forall|j: int| 0 <= j < n ==> now[j] == spaces[j]);
        }
        if spec_listed(spaces, n - 1) {
            let places = before.push(n - 1);
            assert(places.map_values(|i: int| spaces[i].space) =~= before.map_values(
                |i: int| spaces[i].space,
            ).push(spaces[n - 1].space));
            assert forall|i: int|
                i < n && #[trigger] spec_listed(spaces, i) implies places.contains(i) by {
                if i < n - 1 {
                    let a = before.index_of(i);
                    assert(places[a] == i);
                } else {
                    assert(places[before.len() as int] == i);
                }
            }
            places
        } else {
            before
        }
    }
}

/// RA-3, in the terms of the model.
pub(super) proof fn lemma_outside_names(spaces: Seq<RailSpaceModel>, i: int)
    requires
        0 <= i < spaces.len(),
        spec_is_first(spaces, i),
    ensures
        spec_outside(spaces).contains(spaces[i].space) <==> spaces[i].top_level
            && spaces[i].choice is Hidden,
{
    assert(spaces.take(spaces.len() as int) =~= spaces);
    let places = lemma_outside_entries(spaces, spaces.len() as int);
    let rows = spec_outside(spaces);
    if rows.contains(spaces[i].space) {
        let a = rows.index_of(spaces[i].space);
        assert(spec_listed(spaces, places[a]));
        assert(places[a] == i);
    }
    if spec_listed(spaces, i) {
        let a = places.index_of(i);
        assert(rows[a] == spaces[i].space);
    }
}

/// RA-3, in the terms of the list given.
proof fn lemma_outside_written_out(spaces: Seq<RailSpace>)
    ensures
        ({
            let rows = spec_outside(spec_spaces(spaces));
            &&& rows.no_duplicates()
            &&& forall|space: u64| #[trigger]
                rows.contains(space) <==> exists|i: int| #[trigger]
                    spec_named_at(spaces, i, space) && spaces[i].choice is Hidden
                        && spaces[i].top_level
            &&& forall|a: int, b: int, i: int, j: int|
                #![trigger spec_named_at(spaces, i, rows[a]), spec_named_at(spaces, j, rows[b])]
                0 <= a < b < rows.len() && spec_named_at(spaces, i, rows[a]) && spec_named_at(
                    spaces,
                    j,
                    rows[b],
                ) ==> i < j
        }),
{
    let all = spec_spaces(spaces);
    let rows = spec_outside(all);
    assert(all.take(all.len() as int) =~= all);
    let places = lemma_outside_entries(all, all.len() as int);
    lemma_names(all, places);
    assert forall|space: u64| #[trigger]
        rows.contains(space) <==> exists|i: int| #[trigger]
            spec_named_at(spaces, i, space) && spaces[i].choice is Hidden
                && spaces[i].top_level by {
        if rows.contains(space) {
            let a = rows.index_of(space);
            assert(spec_listed(all, places[a]));
            lemma_named(spaces, places[a], space);
            assert(spec_named_at(spaces, places[a], space));
        }
        if exists|i: int| #[trigger]
            spec_named_at(spaces, i, space) && spaces[i].choice is Hidden && spaces[i].top_level {
            let i = choose|i: int| #[trigger]
                spec_named_at(spaces, i, space) && spaces[i].choice is Hidden
                    && spaces[i].top_level;
            lemma_named(spaces, i, space);
            assert(all[i] == spaces[i]@);
            lemma_outside_names(all, i);
        }
    }
    assert forall|a: int, b: int, i: int, j: int|
        #![trigger spec_named_at(spaces, i, rows[a]), spec_named_at(spaces, j, rows[b])]
        0 <= a < b < rows.len() && spec_named_at(spaces, i, rows[a]) && spec_named_at(
            spaces,
            j,
            rows[b],
        ) implies i < j by {
        let (x, y) = (places[a], places[b]);
        assert(spec_listed(all, x) && spec_listed(all, y));
        lemma_named(spaces, x, rows[a]);
        lemma_named(spaces, y, rows[b]);
        assert(!(x < i) && !(i < x) && !(y < j) && !(j < y));
    }
}

/// The spaces that the Rooms tab lists (RA-3).
pub(super) fn listed(spaces: &[RailSpace]) -> (rows: Vec<u64>)
    ensures
        rows@ == spec_outside(spec_spaces(spaces@)),
        rows@.no_duplicates(),
        forall|space: u64| #[trigger]
            rows@.contains(space) <==> exists|i: int| #[trigger]
                spec_named_at(spaces@, i, space) && spaces@[i].choice is Hidden
                    && spaces@[i].top_level,
        forall|a: int, b: int, i: int, j: int|
            #![trigger spec_named_at(spaces@, i, rows@[a]), spec_named_at(spaces@, j, rows@[b])]
            0 <= a < b < rows@.len() && spec_named_at(spaces@, i, rows@[a]) && spec_named_at(
                spaces@,
                j,
                rows@[b],
            ) ==> i < j,
{
    let ghost all = spec_spaces(spaces@);
    let mut rows: Vec<u64> = Vec::new();
    assert(rows@ =~= spec_outside(all.take(0)));
    let mut i: usize = 0;
    while i < spaces.len()
        invariant
            all == spec_spaces(spaces@),
            i <= spaces@.len(),
            rows@ == spec_outside(all.take(i as int)),
        decreases spaces@.len() - i,
    {
        proof {
            let now = all.take(i + 1);
            assert(now.drop_last() =~= all.take(i as int));
            assert(now[i as int] == spaces@[i as int]@);
            assert(spec_is_first(now, i as int) == spec_is_first(all, i as int)) by {
                assert(forall|j: int| 0 <= j <= i ==> now[j] == all[j]);
            }
        }
        let one = &spaces[i];
        if one.top_level && matches!(one.choice, SpaceTab::Hidden) && is_first(spaces, i) {
            rows.push(one.space);
        }
        i += 1;
    }
    proof {
        assert(all.take(all.len() as int) =~= all);
        lemma_outside_written_out(spaces@);
    }
    rows
}

} // verus!
