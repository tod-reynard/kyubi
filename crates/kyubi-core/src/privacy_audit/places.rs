// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! What the two walks of the privacy audit's specification hold: the places
//! of which something is so, and the findings of the places. Lemmas alone
//! (component 126, PD-1 to PD-7).
#[cfg(verus_only)]
use super::{
    FindingModel, ListedModel, Severity, spec_collect, spec_exactly, spec_input_place, spec_ints,
    spec_number, spec_places,
};
use vstd::prelude::*;

verus! {

/// `spec_places` lists exactly the places it asks for, each before `upto`,
/// and as many as `spec_number` counts.
pub(super) proof fn lemma_places(which: spec_fn(int) -> bool, upto: int)
    ensures
        spec_exactly(spec_places(which, upto), upto, which),
        forall|j: int|
            0 <= j < spec_places(which, upto).len() ==> 0 <= #[trigger] spec_places(which, upto)[j]
                < upto && which(spec_places(which, upto)[j]),
        spec_places(which, upto).len() == spec_number(upto, which),
    decreases upto,
{
    let now = spec_places(which, upto);
    let there = Set::<int>::range(0, upto).filter(which);
    if upto > 0 {
        lemma_places(which, upto - 1);
        let before = spec_places(which, upto - 1);
        let there_before = Set::<int>::range(0, upto - 1).filter(which);
        assert forall|p: int| #[trigger] now.contains(p) <==> 0 <= p < upto && which(p) by {
            if before.contains(p) {
                let j = choose|j: int| 0 <= j < before.len() && before[j] == p;
                assert(now[j] == p);
            }
            if which(upto - 1) {
                assert(now[before.len() as int] == upto - 1);
            }
        }
        if which(upto - 1) {
            assert(there =~= there_before.insert(upto - 1));
        } else {
            assert(there =~= there_before);
        }
    } else {
        assert(there =~= Set::empty());
    }
}

/// There are at most as many places as were looked at.
pub(super) proof fn lemma_no_more_places(which: spec_fn(int) -> bool, upto: int)
    requires
        0 <= upto,
    ensures
        spec_places(which, upto).len() <= upto,
    decreases upto,
{
    if upto > 0 {
        lemma_no_more_places(which, upto - 1);
    }
}

/// Two questions with the same answers give the same places.
pub(super) proof fn lemma_same_places(
    one: spec_fn(int) -> bool,
    other: spec_fn(int) -> bool,
    upto: int,
)
    requires
        forall|p: int| 0 <= p < upto ==> #[trigger] one(p) == other(p),
    ensures
        spec_places(one, upto) == spec_places(other, upto),
    decreases upto,
{
    if upto > 0 {
        lemma_same_places(one, other, upto - 1);
    }
}

/// What an exact list is without its last place.
proof fn lemma_exactly_one_less(places: Seq<int>, upto: int, which: spec_fn(int) -> bool)
    requires
        spec_exactly(places, upto, which),
        upto > 0,
    ensures
        which(upto - 1) ==> places.len() > 0 && places.last() == upto - 1 && spec_exactly(
            places.drop_last(),
            upto - 1,
            which,
        ),
        !which(upto - 1) ==> spec_exactly(places, upto - 1, which),
{
    if which(upto - 1) {
        assert(places.contains(upto - 1));
        let k = choose|k: int| 0 <= k < places.len() && places[k] == upto - 1;
        if k < places.len() - 1 {
            assert(places.contains(places[k + 1]));
        }
        let rest = places.drop_last();
        assert forall|p: int| #[trigger] rest.contains(p) <==> 0 <= p < upto - 1 && which(p) by {
            if rest.contains(p) {
                let j = choose|j: int| 0 <= j < rest.len() && rest[j] == p;
                assert(places.contains(p));
            }
            if 0 <= p < upto - 1 && which(p) {
                assert(places.contains(p));
                let j = choose|j: int| 0 <= j < places.len() && places[j] == p;
                assert(rest[j] == p);
            }
        }
    }
}

/// There is only one exact list.
proof fn lemma_exactly_one_list(
    one: Seq<int>,
    other: Seq<int>,
    upto: int,
    which: spec_fn(int) -> bool,
)
    requires
        spec_exactly(one, upto, which),
        spec_exactly(other, upto, which),
    ensures
        one == other,
    decreases upto,
{
    if upto <= 0 {
        if one.len() > 0 {
            assert(one.contains(one[0]));
        }
        if other.len() > 0 {
            assert(other.contains(other[0]));
        }
    } else {
        lemma_exactly_one_less(one, upto, which);
        lemma_exactly_one_less(other, upto, which);
        if which(upto - 1) {
            lemma_exactly_one_list(one.drop_last(), other.drop_last(), upto - 1, which);
            assert(other =~= other.drop_last().push(upto - 1));
        } else {
            lemma_exactly_one_list(one, other, upto - 1, which);
        }
    }
}

/// The walk's list is the only exact one, also where the question is asked in
/// other words.
pub(super) proof fn lemma_exactly_the_places(
    places: Seq<int>,
    upto: int,
    walked: spec_fn(int) -> bool,
    asked: spec_fn(int) -> bool,
)
    requires
        forall|p: int| 0 <= p < upto ==> #[trigger] walked(p) == asked(p),
    ensures
        spec_exactly(places, upto, asked) <==> places == spec_places(walked, upto),
        spec_places(walked, upto).len() == spec_number(upto, asked),
{
    lemma_places(asked, upto);
    lemma_same_places(walked, asked, upto);
    if spec_exactly(places, upto, asked) {
        lemma_exactly_one_list(places, spec_places(walked, upto), upto, asked);
    }
}

/// A place is among those of a list exactly when some entry is it.
pub(super) proof fn lemma_among_ints(places: Seq<usize>, p: int)
    ensures
        spec_ints(places).contains(p) <==> exists|j: int|
            0 <= j < places.len() && #[trigger] places[j] == p,
{
    let ints = spec_ints(places);
    if ints.contains(p) {
        let j = choose|j: int| 0 <= j < ints.len() && ints[j] == p;
    }
    if exists|j: int| 0 <= j < places.len() && #[trigger] places[j] == p {
        let j = choose|j: int| 0 <= j < places.len() && #[trigger] places[j] == p;
        assert(ints[j] == p);
    }
}

/// What a walk that collects findings gives: the findings of its places, all
/// of them, as serious as asked, and in the order of the places when each
/// finding is about its place.
pub(super) proof fn lemma_collect(
    at: spec_fn(int) -> Option<FindingModel>,
    severity: Severity,
    upto: int,
)
    ensures
        forall|j: int|
            0 <= j < spec_collect(at, severity, upto).len() ==> (#[trigger] spec_collect(
                at,
                severity,
                upto,
            )[j]).severity == severity && exists|p: int|
                0 <= p < upto && #[trigger] at(p) == Some(
                    spec_collect(at, severity, upto)[j].finding,
                ),
        forall|p: int|
            0 <= p < upto && (#[trigger] at(p)) is Some ==> spec_collect(
                at,
                severity,
                upto,
            ).contains(ListedModel { finding: at(p)->0, severity }),
        (forall|p: int|
            0 <= p < upto && (#[trigger] at(p)) is Some ==> spec_input_place(at(p)->0) == p)
            ==> forall|j: int, k: int|
            0 <= j < k < spec_collect(at, severity, upto).len() ==> spec_input_place(
                (#[trigger] spec_collect(at, severity, upto)[j]).finding,
            ) < spec_input_place((#[trigger] spec_collect(at, severity, upto)[k]).finding),
    decreases upto,
{
    if upto > 0 {
        lemma_collect(at, severity, upto - 1);
        let before = spec_collect(at, severity, upto - 1);
        let now = spec_collect(at, severity, upto);
        if let Some(finding) = at(upto - 1) {
            assert(now[before.len() as int] == ListedModel { finding, severity });
            assert forall|p: int| 0 <= p < upto && (#[trigger] at(p)) is Some implies now.contains(
                ListedModel { finding: at(p)->0, severity },
            ) by {
                if p < upto - 1 {
                    let line = ListedModel { finding: at(p)->0, severity };
                    let j = choose|j: int| 0 <= j < before.len() && before[j] == line;
                    assert(now[j] == line);
                }
            }
        }
    }
}

/// The next step of a walk that collects findings behind a list.
pub(super) proof fn lemma_collect_one_more(
    head: Seq<ListedModel>,
    at: spec_fn(int) -> Option<FindingModel>,
    severity: Severity,
    upto: int,
)
    requires
        0 <= upto,
    ensures
        head + spec_collect(at, severity, upto + 1) == match at(upto) {
            Some(finding) => (head + spec_collect(at, severity, upto)).push(
                ListedModel { finding, severity },
            ),
            None => head + spec_collect(at, severity, upto),
        },
{
}

} // verus!
