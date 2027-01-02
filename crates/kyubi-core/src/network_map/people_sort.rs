// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Sorting, binary-search, and outranking-cardinality proofs for two-stage
//! people capping in `kyubi-core::network_map` (component 183, NM-8).
#[cfg(verus_only)]
use super::sort::{lemma_concat_contains, lemma_push_contains};
#[cfg(verus_only)]
use super::{
    AccountObs, FilterModel, PersonObs, RoomObsModel, lemma_cand_person_total_over,
    lemma_people_ids_set_members, lemma_room_ids_set_members, spec_better_person,
    spec_cand_person_edge, spec_cand_person_msgs, spec_people_ids_set, spec_person_cand_room_count,
    spec_person_cand_rooms, spec_person_room_msgs, spec_room_ids_set, spec_room_outranking_set,
    spec_rooms_sum, spec_saturated, spec_stage1_edge, spec_stage1_person,
    spec_total_outranking_set,
};
use vstd::prelude::*;

verus! {

/// Candidate person paired with their ranking activity count and distinct
/// candidate emitted room count (D1071).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct PersonScore {
    pub id: u64,
    pub msgs: u64,
    pub rooms: usize,
}

/// All `id`s in `s` are pairwise distinct.
pub(super) open spec fn spec_person_scores_distinct(s: Seq<PersonScore>) -> bool {
    forall|i: int, j: int| #![trigger s[i], s[j]] 0 <= i < j < s.len() ==> s[i].id != s[j].id
}

/// Strictly descending by `spec_better_person` (those in `kept` first, then higher `msgs`, then more
/// candidate rooms, then lower `id`).
pub(super) open spec fn spec_person_scores_desc(kept: Seq<u64>, s: Seq<PersonScore>) -> bool {
    forall|i: int, j: int|
        #![trigger s[i], s[j]]
        0 <= i < j < s.len() ==> spec_better_person(
            kept,
            s[i].msgs,
            s[i].rooms as nat,
            s[i].id,
            s[j].msgs,
            s[j].rooms as nat,
            s[j].id,
        )
}

/// Strictly ascending by `id`.
pub(super) open spec fn spec_person_scores_by_id(s: Seq<PersonScore>) -> bool {
    forall|i: int, j: int| #![trigger s[i], s[j]] 0 <= i < j < s.len() ==> s[i].id < s[j].id
}

/// Surviving Stage-1 `(person, room)` edge with merged message count.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Stage1Edge {
    pub person: u64,
    pub room: u64,
    pub msgs: u64,
}

/// Strict lexicographic order on [`Stage1Edge`] keys `(person, room)`.
pub(super) open spec fn spec_stage1_edge_lt(a: Stage1Edge, b: Stage1Edge) -> bool {
    a.person < b.person || (a.person == b.person && a.room < b.room)
}

/// All `(person, room)` pairs in `s` are pairwise distinct.
pub(super) open spec fn spec_stage1_edges_distinct(s: Seq<Stage1Edge>) -> bool {
    forall|i: int, j: int|
        #![trigger s[i], s[j]]
        0 <= i < j < s.len() ==> (s[i].person != s[j].person || s[i].room != s[j].room)
}

/// Strictly ascending sequence of [`Stage1Edge`] by `(person, room)`.
pub(super) open spec fn spec_stage1_edges_sorted(s: Seq<Stage1Edge>) -> bool {
    forall|i: int, j: int|
        #![trigger s[i], s[j]]
        0 <= i < j < s.len() ==> spec_stage1_edge_lt(s[i], s[j])
}

/// Whether `id` is one of those who are kept.
fn is_kept(kept: &[u64], id: u64) -> (found: bool)
    ensures
        found == kept@.contains(id),
{
    let mut i: usize = 0;
    while i < kept.len()
        invariant
            i <= kept.len(),
            forall|k: int| 0 <= k < i ==> kept@[k] != id,
        decreases kept.len() - i,
    {
        if kept[i] == id {
            return true;
        }
        i += 1;
    }
    false
}

/// Exec comparison matching `spec_better_person`.
fn better_person_exec(kept: &[u64], a: PersonScore, b: PersonScore) -> (better: bool)
    ensures
        better == spec_better_person(
            kept@,
            a.msgs,
            a.rooms as nat,
            a.id,
            b.msgs,
            b.rooms as nat,
            b.id,
        ),
{
    if a.id == b.id {
        return false;
    }
    let a_is_kept = is_kept(kept, a.id);
    if a_is_kept != is_kept(kept, b.id) {
        return a_is_kept;
    }
    a.msgs > b.msgs || (a.msgs == b.msgs && a.rooms > b.rooms) || (a.msgs == b.msgs && a.rooms
        == b.rooms && a.id < b.id)
}

/// Merges two strictly descending `PersonScore` slices with disjoint `id` sets.
fn merge_person_scores_desc(kept: &[u64], a: &[PersonScore], b: &[PersonScore]) -> (out: Vec<
    PersonScore,
>)
    requires
        spec_person_scores_desc(kept@, a@),
        spec_person_scores_desc(kept@, b@),
        forall|i: int, j: int|
            #![trigger a@[i], b@[j]]
            0 <= i < a@.len() && 0 <= j < b@.len() ==> a@[i].id != b@[j].id,
    ensures
        spec_person_scores_desc(kept@, out@),
        forall|v: PersonScore|
            #![trigger out@.contains(v)]
            #![trigger a@.contains(v)]
            #![trigger b@.contains(v)]
            out@.contains(v) <==> (a@.contains(v) || b@.contains(v)),
{
    let mut out: Vec<PersonScore> = Vec::new();
    let mut i: usize = 0;
    let mut j: usize = 0;
    while i < a.len() || j < b.len()
        invariant
            i <= a@.len(),
            j <= b@.len(),
            spec_person_scores_desc(kept@, a@),
            spec_person_scores_desc(kept@, b@),
            forall|p: int, q: int|
                #![trigger a@[p], b@[q]]
                0 <= p < a@.len() && 0 <= q < b@.len() ==> a@[p].id != b@[q].id,
            spec_person_scores_desc(kept@, out@),
            forall|p: int, q: int|
                #![trigger out@[p], a@[q]]
                0 <= p < out@.len() && i <= q < a@.len() ==> out@[p].id != a@[q].id,
            forall|p: int, q: int|
                #![trigger out@[p], b@[q]]
                0 <= p < out@.len() && j <= q < b@.len() ==> out@[p].id != b@[q].id,
            out@.len() > 0 ==> (i < a@.len() ==> spec_better_person(
                kept@,
                out@.last().msgs,
                out@.last().rooms as nat,
                out@.last().id,
                a@[i as int].msgs,
                a@[i as int].rooms as nat,
                a@[i as int].id,
            )),
            out@.len() > 0 ==> (j < b@.len() ==> spec_better_person(
                kept@,
                out@.last().msgs,
                out@.last().rooms as nat,
                out@.last().id,
                b@[j as int].msgs,
                b@[j as int].rooms as nat,
                b@[j as int].id,
            )),
            forall|v: PersonScore|
                #![trigger out@.contains(v)]
                #![trigger a@.take(i as int).contains(v)]
                #![trigger b@.take(j as int).contains(v)]
                out@.contains(v) <==> (a@.take(i as int).contains(v) || b@.take(j as int).contains(
                    v,
                )),
        decreases (a@.len() - i) + (b@.len() - j),
    {
        if i < a.len() && (j == b.len() || better_person_exec(kept, a[i], b[j])) {
            let item = a[i];
            let ghost prev_out = out@;
            out.push(item);
            proof {
                lemma_push_contains(prev_out, item);
                lemma_push_contains(a@.take(i as int), item);
                assert(a@.take(i + 1) =~= a@.take(i as int).push(item));
                if i + 1 < a@.len() {
                    assert(spec_better_person(
                        kept@,
                        a@[i as int].msgs,
                        a@[i as int].rooms as nat,
                        a@[i as int].id,
                        a@[i + 1].msgs,
                        a@[i + 1].rooms as nat,
                        a@[i + 1].id,
                    ));
                }
                assert forall|p: int, q: int|
                    #![trigger out@[p], out@[q]]
                    0 <= p < q < out@.len() implies spec_better_person(
                    kept@,
                    out@[p].msgs,
                    out@[p].rooms as nat,
                    out@[p].id,
                    out@[q].msgs,
                    out@[q].rooms as nat,
                    out@[q].id,
                ) by {
                    if q == prev_out.len() as int && p < prev_out.len() - 1 {
                        assert(prev_out[p].id != a@[i as int].id);
                        assert(spec_better_person(
                            kept@,
                            prev_out[p].msgs,
                            prev_out[p].rooms as nat,
                            prev_out[p].id,
                            prev_out[prev_out.len() - 1].msgs,
                            prev_out[prev_out.len() - 1].rooms as nat,
                            prev_out[prev_out.len() - 1].id,
                        ));
                    }
                }
            }
            i += 1;
        } else {
            let item = b[j];
            let ghost prev_out = out@;
            out.push(item);
            proof {
                if i < a@.len() {
                    assert(a@[i as int].id != b@[j as int].id);
                    assert(spec_better_person(
                        kept@,
                        b@[j as int].msgs,
                        b@[j as int].rooms as nat,
                        b@[j as int].id,
                        a@[i as int].msgs,
                        a@[i as int].rooms as nat,
                        a@[i as int].id,
                    ));
                }
                lemma_push_contains(prev_out, item);
                lemma_push_contains(b@.take(j as int), item);
                assert(b@.take(j + 1) =~= b@.take(j as int).push(item));
                if j + 1 < b@.len() {
                    assert(spec_better_person(
                        kept@,
                        b@[j as int].msgs,
                        b@[j as int].rooms as nat,
                        b@[j as int].id,
                        b@[j + 1].msgs,
                        b@[j + 1].rooms as nat,
                        b@[j + 1].id,
                    ));
                }
                assert forall|p: int, q: int|
                    #![trigger out@[p], out@[q]]
                    0 <= p < q < out@.len() implies spec_better_person(
                    kept@,
                    out@[p].msgs,
                    out@[p].rooms as nat,
                    out@[p].id,
                    out@[q].msgs,
                    out@[q].rooms as nat,
                    out@[q].id,
                ) by {
                    if q == prev_out.len() as int && p < prev_out.len() - 1 {
                        assert(prev_out[p].id != b@[j as int].id);
                        assert(spec_better_person(
                            kept@,
                            prev_out[p].msgs,
                            prev_out[p].rooms as nat,
                            prev_out[p].id,
                            prev_out[prev_out.len() - 1].msgs,
                            prev_out[prev_out.len() - 1].rooms as nat,
                            prev_out[prev_out.len() - 1].id,
                        ));
                    }
                }
            }
            j += 1;
        }
    }
    proof {
        assert(a@.take(a@.len() as int) =~= a@);
        assert(b@.take(b@.len() as int) =~= b@);
    }
    out
}

/// Merge-sorts `xs[from..to]` strictly descending by `spec_better_person`.
fn sort_person_scores_desc_range(kept: &[u64], xs: &[PersonScore], from: usize, to: usize) -> (out:
    Vec<PersonScore>)
    requires
        from <= to <= xs@.len(),
        spec_person_scores_distinct(xs@),
    ensures
        spec_person_scores_desc(kept@, out@),
        forall|v: PersonScore|
            #![trigger out@.contains(v)]
            #![trigger xs@.subrange(from as int, to as int).contains(v)]
            out@.contains(v) <==> xs@.subrange(from as int, to as int).contains(v),
    decreases to - from,
{
    let len = to - from;
    if len == 0 {
        return Vec::new();
    }
    if len == 1 {
        let out: Vec<PersonScore> = vec![xs[from]];
        proof {
            assert(out@ =~= xs@.subrange(from as int, to as int));
        }
        return out;
    }
    let mid = from + len / 2;
    let left = sort_person_scores_desc_range(kept, xs, from, mid);
    let right = sort_person_scores_desc_range(kept, xs, mid, to);
    proof {
        let s1 = xs@.subrange(from as int, mid as int);
        let s2 = xs@.subrange(mid as int, to as int);
        assert forall|p: int, q: int|
            #![trigger left@[p], right@[q]]
            0 <= p < left@.len() && 0 <= q < right@.len() implies left@[p].id != right@[q].id by {
            assert(left@.contains(left@[p]));
            assert(s1.contains(left@[p]));
            let i1 = choose|i1: int| 0 <= i1 < s1.len() && s1[i1] == left@[p];
            assert(right@.contains(right@[q]));
            assert(s2.contains(right@[q]));
            let i2 = choose|i2: int| 0 <= i2 < s2.len() && s2[i2] == right@[q];
            assert(xs@[from + i1] == s1[i1]);
            assert(xs@[mid + i2] == s2[i2]);
            assert(from + i1 < mid + i2);
        }
    }
    let merged = merge_person_scores_desc(kept, &left, &right);
    proof {
        let s1 = xs@.subrange(from as int, mid as int);
        let s2 = xs@.subrange(mid as int, to as int);
        assert(xs@.subrange(from as int, to as int) =~= s1 + s2);
        lemma_concat_contains(s1, s2);
    }
    merged
}

/// Merge-sorts distinct `PersonScore`s strictly descending by `spec_better_person`.
pub(super) fn sort_person_scores_desc(kept: &[u64], xs: &[PersonScore]) -> (out: Vec<PersonScore>)
    requires
        spec_person_scores_distinct(xs@),
    ensures
        spec_person_scores_desc(kept@, out@),
        forall|v: PersonScore|
            #![trigger out@.contains(v)]
            #![trigger xs@.contains(v)]
            out@.contains(v) <==> xs@.contains(v),
{
    let out = sort_person_scores_desc_range(kept, xs, 0, xs.len());
    proof {
        assert(xs@.subrange(0, xs@.len() as int) =~= xs@);
    }
    out
}

/// Merges two strictly ascending-by-`id` `PersonScore` slices with disjoint `id` sets.
fn merge_person_scores_by_id(a: &[PersonScore], b: &[PersonScore]) -> (out: Vec<PersonScore>)
    requires
        spec_person_scores_by_id(a@),
        spec_person_scores_by_id(b@),
        forall|i: int, j: int|
            #![trigger a@[i], b@[j]]
            0 <= i < a@.len() && 0 <= j < b@.len() ==> a@[i].id != b@[j].id,
    ensures
        spec_person_scores_by_id(out@),
        forall|v: PersonScore|
            #![trigger out@.contains(v)]
            #![trigger a@.contains(v)]
            #![trigger b@.contains(v)]
            out@.contains(v) <==> (a@.contains(v) || b@.contains(v)),
{
    let mut out: Vec<PersonScore> = Vec::new();
    let mut i: usize = 0;
    let mut j: usize = 0;
    while i < a.len() || j < b.len()
        invariant
            i <= a@.len(),
            j <= b@.len(),
            spec_person_scores_by_id(a@),
            spec_person_scores_by_id(b@),
            forall|p: int, q: int|
                #![trigger a@[p], b@[q]]
                0 <= p < a@.len() && 0 <= q < b@.len() ==> a@[p].id != b@[q].id,
            spec_person_scores_by_id(out@),
            out@.len() > 0 ==> (i < a@.len() ==> out@.last().id < a@[i as int].id),
            out@.len() > 0 ==> (j < b@.len() ==> out@.last().id < b@[j as int].id),
            forall|v: PersonScore|
                #![trigger out@.contains(v)]
                #![trigger a@.take(i as int).contains(v)]
                #![trigger b@.take(j as int).contains(v)]
                out@.contains(v) <==> (a@.take(i as int).contains(v) || b@.take(j as int).contains(
                    v,
                )),
        decreases (a@.len() - i) + (b@.len() - j),
    {
        if i < a.len() && (j == b.len() || a[i].id < b[j].id) {
            let item = a[i];
            let ghost prev_out = out@;
            out.push(item);
            proof {
                lemma_push_contains(prev_out, item);
                lemma_push_contains(a@.take(i as int), item);
                assert(a@.take(i + 1) =~= a@.take(i as int).push(item));
                if i + 1 < a@.len() {
                    assert(a@[i as int].id < a@[i + 1].id);
                }
                assert forall|p: int, q: int|
                    #![trigger out@[p], out@[q]]
                    0 <= p < q < out@.len() implies out@[p].id < out@[q].id by {
                    if q == prev_out.len() as int && p < prev_out.len() - 1 {
                        assert(prev_out[p].id < prev_out[prev_out.len() - 1].id);
                    }
                }
            }
            i += 1;
        } else {
            let item = b[j];
            let ghost prev_out = out@;
            out.push(item);
            proof {
                if i < a@.len() {
                    assert(b@[j as int].id < a@[i as int].id);
                }
                lemma_push_contains(prev_out, item);
                lemma_push_contains(b@.take(j as int), item);
                assert(b@.take(j + 1) =~= b@.take(j as int).push(item));
                if j + 1 < b@.len() {
                    assert(b@[j as int].id < b@[j + 1].id);
                }
                assert forall|p: int, q: int|
                    #![trigger out@[p], out@[q]]
                    0 <= p < q < out@.len() implies out@[p].id < out@[q].id by {
                    if q == prev_out.len() as int && p < prev_out.len() - 1 {
                        assert(prev_out[p].id < prev_out[prev_out.len() - 1].id);
                    }
                }
            }
            j += 1;
        }
    }
    proof {
        assert(a@.take(a@.len() as int) =~= a@);
        assert(b@.take(b@.len() as int) =~= b@);
    }
    out
}

/// Merge-sorts `xs[from..to]` strictly ascending by `id`.
fn sort_person_scores_by_id_range(xs: &[PersonScore], from: usize, to: usize) -> (out: Vec<
    PersonScore,
>)
    requires
        from <= to <= xs@.len(),
        spec_person_scores_distinct(xs@),
    ensures
        spec_person_scores_by_id(out@),
        forall|v: PersonScore|
            #![trigger out@.contains(v)]
            #![trigger xs@.subrange(from as int, to as int).contains(v)]
            out@.contains(v) <==> xs@.subrange(from as int, to as int).contains(v),
    decreases to - from,
{
    let len = to - from;
    if len == 0 {
        return Vec::new();
    }
    if len == 1 {
        let out: Vec<PersonScore> = vec![xs[from]];
        proof {
            assert(out@ =~= xs@.subrange(from as int, to as int));
        }
        return out;
    }
    let mid = from + len / 2;
    let left = sort_person_scores_by_id_range(xs, from, mid);
    let right = sort_person_scores_by_id_range(xs, mid, to);
    proof {
        let s1 = xs@.subrange(from as int, mid as int);
        let s2 = xs@.subrange(mid as int, to as int);
        assert forall|p: int, q: int|
            #![trigger left@[p], right@[q]]
            0 <= p < left@.len() && 0 <= q < right@.len() implies left@[p].id != right@[q].id by {
            assert(left@.contains(left@[p]));
            assert(s1.contains(left@[p]));
            let i1 = choose|i1: int| 0 <= i1 < s1.len() && s1[i1] == left@[p];
            assert(right@.contains(right@[q]));
            assert(s2.contains(right@[q]));
            let i2 = choose|i2: int| 0 <= i2 < s2.len() && s2[i2] == right@[q];
            assert(xs@[from + i1] == s1[i1]);
            assert(xs@[mid + i2] == s2[i2]);
            assert(from + i1 < mid + i2);
        }
    }
    let merged = merge_person_scores_by_id(&left, &right);
    proof {
        let s1 = xs@.subrange(from as int, mid as int);
        let s2 = xs@.subrange(mid as int, to as int);
        assert(xs@.subrange(from as int, to as int) =~= s1 + s2);
        lemma_concat_contains(s1, s2);
    }
    merged
}

/// Merge-sorts distinct `PersonScore`s strictly ascending by `id`.
pub(super) fn sort_person_scores_by_id(xs: &[PersonScore]) -> (out: Vec<PersonScore>)
    requires
        spec_person_scores_distinct(xs@),
    ensures
        spec_person_scores_by_id(out@),
        forall|v: PersonScore|
            #![trigger out@.contains(v)]
            #![trigger xs@.contains(v)]
            out@.contains(v) <==> xs@.contains(v),
{
    let out = sort_person_scores_by_id_range(xs, 0, xs.len());
    proof {
        assert(xs@.subrange(0, xs@.len() as int) =~= xs@);
    }
    out
}

/// Binary search by `id` in a strictly ascending `PersonScore` slice.
pub(super) fn binary_search_person_score_id(sorted: &[PersonScore], id: u64) -> (found: Option<
    usize,
>)
    requires
        spec_person_scores_by_id(sorted@),
    ensures
        found matches Some(i) ==> i < sorted@.len() && sorted@[i as int].id == id,
        found is Some <==> exists|i: int|
            0 <= i < sorted@.len() && (#[trigger] sorted@[i]).id == id,
{
    let mut lo: usize = 0;
    let mut hi: usize = sorted.len();
    while lo < hi
        invariant
            lo <= hi <= sorted@.len(),
            spec_person_scores_by_id(sorted@),
            forall|k: int| 0 <= k < lo ==> (#[trigger] sorted@[k]).id < id,
            forall|k: int| hi <= k < sorted@.len() ==> id < (#[trigger] sorted@[k]).id,
        decreases hi - lo,
    {
        let mid = lo + (hi - lo) / 2;
        if sorted[mid].id == id {
            return Some(mid);
        }
        if sorted[mid].id < id {
            proof {
                assert forall|k: int| 0 <= k < mid + 1 implies (#[trigger] sorted@[k]).id < id by {
                    if k < mid as int {
                        assert(sorted@[k].id < sorted@[mid as int].id);
                    }
                }
            }
            lo = mid + 1;
        } else {
            proof {
                assert forall|k: int| mid <= k < sorted@.len() implies id < (
                #[trigger] sorted@[k]).id by {
                    if k > mid as int {
                        assert(sorted@[mid as int].id < sorted@[k].id);
                    }
                }
            }
            hi = mid;
        }
    }
    None
}

/// Exec comparison matching `spec_stage1_edge_lt`.
fn stage1_edge_lt_exec(a: Stage1Edge, b: Stage1Edge) -> (lt: bool)
    ensures
        lt == spec_stage1_edge_lt(a, b),
{
    a.person < b.person || (a.person == b.person && a.room < b.room)
}

/// Merges two strictly sorted `Stage1Edge` slices with disjoint `(person, room)` keys.
fn merge_stage1_edges(a: &[Stage1Edge], b: &[Stage1Edge]) -> (out: Vec<Stage1Edge>)
    requires
        spec_stage1_edges_sorted(a@),
        spec_stage1_edges_sorted(b@),
        forall|i: int, j: int|
            #![trigger a@[i], b@[j]]
            0 <= i < a@.len() && 0 <= j < b@.len() ==> (a@[i].person != b@[j].person || a@[i].room
                != b@[j].room),
    ensures
        spec_stage1_edges_sorted(out@),
        forall|v: Stage1Edge|
            #![trigger out@.contains(v)]
            #![trigger a@.contains(v)]
            #![trigger b@.contains(v)]
            out@.contains(v) <==> (a@.contains(v) || b@.contains(v)),
{
    let mut out: Vec<Stage1Edge> = Vec::new();
    let mut i: usize = 0;
    let mut j: usize = 0;
    while i < a.len() || j < b.len()
        invariant
            i <= a@.len(),
            j <= b@.len(),
            spec_stage1_edges_sorted(a@),
            spec_stage1_edges_sorted(b@),
            forall|p: int, q: int|
                #![trigger a@[p], b@[q]]
                0 <= p < a@.len() && 0 <= q < b@.len() ==> (a@[p].person != b@[q].person
                    || a@[p].room != b@[q].room),
            spec_stage1_edges_sorted(out@),
            out@.len() > 0 ==> (i < a@.len() ==> spec_stage1_edge_lt(out@.last(), a@[i as int])),
            out@.len() > 0 ==> (j < b@.len() ==> spec_stage1_edge_lt(out@.last(), b@[j as int])),
            forall|v: Stage1Edge|
                #![trigger out@.contains(v)]
                #![trigger a@.take(i as int).contains(v)]
                #![trigger b@.take(j as int).contains(v)]
                out@.contains(v) <==> (a@.take(i as int).contains(v) || b@.take(j as int).contains(
                    v,
                )),
        decreases (a@.len() - i) + (b@.len() - j),
    {
        if i < a.len() && (j == b.len() || stage1_edge_lt_exec(a[i], b[j])) {
            let item = a[i];
            let ghost prev_out = out@;
            out.push(item);
            proof {
                lemma_push_contains(prev_out, item);
                lemma_push_contains(a@.take(i as int), item);
                assert(a@.take(i + 1) =~= a@.take(i as int).push(item));
                if i + 1 < a@.len() {
                    assert(spec_stage1_edge_lt(a@[i as int], a@[i + 1]));
                }
                assert forall|p: int, q: int|
                    #![trigger out@[p], out@[q]]
                    0 <= p < q < out@.len() implies spec_stage1_edge_lt(out@[p], out@[q]) by {
                    if q == prev_out.len() as int && p < prev_out.len() - 1 {
                        assert(spec_stage1_edge_lt(prev_out[p], prev_out[prev_out.len() - 1]));
                    }
                }
            }
            i += 1;
        } else {
            let item = b[j];
            let ghost prev_out = out@;
            out.push(item);
            proof {
                if i < a@.len() {
                    assert(spec_stage1_edge_lt(b@[j as int], a@[i as int]));
                }
                lemma_push_contains(prev_out, item);
                lemma_push_contains(b@.take(j as int), item);
                assert(b@.take(j + 1) =~= b@.take(j as int).push(item));
                if j + 1 < b@.len() {
                    assert(spec_stage1_edge_lt(b@[j as int], b@[j + 1]));
                }
                assert forall|p: int, q: int|
                    #![trigger out@[p], out@[q]]
                    0 <= p < q < out@.len() implies spec_stage1_edge_lt(out@[p], out@[q]) by {
                    if q == prev_out.len() as int && p < prev_out.len() - 1 {
                        assert(spec_stage1_edge_lt(prev_out[p], prev_out[prev_out.len() - 1]));
                    }
                }
            }
            j += 1;
        }
    }
    proof {
        assert(a@.take(a@.len() as int) =~= a@);
        assert(b@.take(b@.len() as int) =~= b@);
    }
    out
}

/// Merge-sorts `xs[from..to]` strictly ascending by `(person, room)`.
fn sort_stage1_edges_range(xs: &[Stage1Edge], from: usize, to: usize) -> (out: Vec<Stage1Edge>)
    requires
        from <= to <= xs@.len(),
        spec_stage1_edges_distinct(xs@),
    ensures
        spec_stage1_edges_sorted(out@),
        forall|v: Stage1Edge|
            #![trigger out@.contains(v)]
            #![trigger xs@.subrange(from as int, to as int).contains(v)]
            out@.contains(v) <==> xs@.subrange(from as int, to as int).contains(v),
    decreases to - from,
{
    let len = to - from;
    if len == 0 {
        return Vec::new();
    }
    if len == 1 {
        let out: Vec<Stage1Edge> = vec![xs[from]];
        proof {
            assert(out@ =~= xs@.subrange(from as int, to as int));
        }
        return out;
    }
    let mid = from + len / 2;
    let left = sort_stage1_edges_range(xs, from, mid);
    let right = sort_stage1_edges_range(xs, mid, to);
    proof {
        let s1 = xs@.subrange(from as int, mid as int);
        let s2 = xs@.subrange(mid as int, to as int);
        assert forall|p: int, q: int|
            #![trigger left@[p], right@[q]]
            0 <= p < left@.len() && 0 <= q < right@.len() implies (left@[p].person
            != right@[q].person || left@[p].room != right@[q].room) by {
            assert(left@.contains(left@[p]));
            assert(s1.contains(left@[p]));
            let i1 = choose|i1: int| 0 <= i1 < s1.len() && s1[i1] == left@[p];
            assert(right@.contains(right@[q]));
            assert(s2.contains(right@[q]));
            let i2 = choose|i2: int| 0 <= i2 < s2.len() && s2[i2] == right@[q];
            assert(xs@[from + i1] == s1[i1]);
            assert(xs@[mid + i2] == s2[i2]);
            assert(from + i1 < mid + i2);
        }
    }
    let merged = merge_stage1_edges(&left, &right);
    proof {
        let s1 = xs@.subrange(from as int, mid as int);
        let s2 = xs@.subrange(mid as int, to as int);
        assert(xs@.subrange(from as int, to as int) =~= s1 + s2);
        lemma_concat_contains(s1, s2);
    }
    merged
}

/// Merge-sorts distinct `Stage1Edge`s strictly ascending by `(person, room)`.
pub(super) fn sort_stage1_edges(xs: &[Stage1Edge]) -> (out: Vec<Stage1Edge>)
    requires
        spec_stage1_edges_distinct(xs@),
    ensures
        spec_stage1_edges_sorted(out@),
        forall|v: Stage1Edge|
            #![trigger out@.contains(v)]
            #![trigger xs@.contains(v)]
            out@.contains(v) <==> xs@.contains(v),
{
    let out = sort_stage1_edges_range(xs, 0, xs.len());
    proof {
        assert(xs@.subrange(0, xs@.len() as int) =~= xs@);
    }
    out
}

/// Stage-1 outranking cardinality: in a complete strictly descending list of
/// room candidates, the `idx`-th person has outranking set cardinality `idx`.
pub(super) proof fn lemma_stage1_ranked_outranking(
    accounts: Seq<AccountObs>,
    rm: Seq<RoomObsModel>,
    people: Seq<PersonObs>,
    filter: FilterModel,
    room: u64,
    ranked: Seq<PersonScore>,
)
    requires
        spec_person_scores_desc(filter.kept, ranked),
        forall|i: int|
            0 <= i < ranked.len() ==> spec_cand_person_edge(
                accounts,
                rm,
                people,
                filter,
                (#[trigger] ranked[i]).id,
                room,
            ) && ranked[i].msgs == spec_person_room_msgs(accounts, rm, people, ranked[i].id, room)
                && ranked[i].rooms as nat == spec_person_cand_room_count(
                accounts,
                rm,
                people,
                filter,
                ranked[i].id,
            ),
        forall|p: u64|
            #![trigger spec_cand_person_edge(accounts, rm, people, filter, p, room)]
            spec_cand_person_edge(accounts, rm, people, filter, p, room) ==> exists|i: int|
                0 <= i < ranked.len() && (#[trigger] ranked[i]).id == p,
    ensures
        forall|i: int|
            0 <= i < ranked.len() ==> spec_room_outranking_set(
                accounts,
                rm,
                people,
                filter,
                room,
                (#[trigger] ranked[i]).id,
            ).len() == i as nat,
{
    lemma_people_ids_set_members(people);
    assert forall|idx: int| 0 <= idx < ranked.len() implies spec_room_outranking_set(
        accounts,
        rm,
        people,
        filter,
        room,
        (#[trigger] ranked[idx]).id,
    ).len() == idx as nat by {
        let p = ranked[idx].id;
        let prefix = Seq::new(idx as nat, |j: int| ranked[j].id);
        assert(prefix.no_duplicates()) by {
            assert forall|a: int, b: int|
                0 <= a < prefix.len() && 0 <= b < prefix.len() && a != b implies prefix[a]
                != prefix[b] by {
                if a < b {
                    assert(spec_better_person(
                        filter.kept,
                        ranked[a].msgs,
                        ranked[a].rooms as nat,
                        ranked[a].id,
                        ranked[b].msgs,
                        ranked[b].rooms as nat,
                        ranked[b].id,
                    ));
                } else {
                    assert(spec_better_person(
                        filter.kept,
                        ranked[b].msgs,
                        ranked[b].rooms as nat,
                        ranked[b].id,
                        ranked[a].msgs,
                        ranked[a].rooms as nat,
                        ranked[a].id,
                    ));
                }
            }
        }
        prefix.unique_seq_to_set();
        prefix.to_set_ensures();
        let oset = spec_room_outranking_set(accounts, rm, people, filter, room, p);
        assert(oset =~= prefix.to_set()) by {
            assert forall|q: u64|
                #![trigger oset.contains(q)]
                oset.contains(q) <==> prefix.to_set().contains(q) by {
                if prefix.to_set().contains(q) {
                    assert(prefix.contains(q));
                    let j = choose|j: int| 0 <= j < prefix.len() && prefix[j] == q;
                    assert(ranked[j].id == q);
                    assert(spec_better_person(
                        filter.kept,
                        ranked[j].msgs,
                        ranked[j].rooms as nat,
                        ranked[j].id,
                        ranked[idx].msgs,
                        ranked[idx].rooms as nat,
                        ranked[idx].id,
                    ));
                    assert(spec_cand_person_edge(accounts, rm, people, filter, q, room));
                    let k = choose|k: int|
                        0 <= k < people.len() && super::spec_account_observes_room(
                            accounts,
                            rm,
                            (#[trigger] people[k]).account,
                            room,
                        ) && people[k].person == q && people[k].room == room;
                    assert(spec_people_ids_set(people).contains(people[k].person));
                }
                if oset.contains(q) {
                    assert(spec_cand_person_edge(accounts, rm, people, filter, q, room));
                    let j = choose|j: int| 0 <= j < ranked.len() && (#[trigger] ranked[j]).id == q;
                    if j == idx {
                        assert(q == p);
                        assert(false);
                    } else if j > idx {
                        assert(spec_better_person(
                            filter.kept,
                            ranked[idx].msgs,
                            ranked[idx].rooms as nat,
                            ranked[idx].id,
                            ranked[j].msgs,
                            ranked[j].rooms as nat,
                            ranked[j].id,
                        ));
                        assert(false);
                    }
                    assert(0 <= j < idx);
                    assert(prefix[j] == q);
                    assert(prefix.contains(q));
                }
            }
        }
        assert(oset.len() == idx as nat);
    }
}

/// Stage-2 outranking cardinality: in a complete strictly descending list of
/// Stage-1 persons, the `idx`-th person has global outranking cardinality `idx`.
pub(super) proof fn lemma_stage2_ranked_outranking(
    accounts: Seq<AccountObs>,
    rm: Seq<RoomObsModel>,
    people: Seq<PersonObs>,
    filter: FilterModel,
    ranked: Seq<PersonScore>,
)
    requires
        spec_person_scores_desc(filter.kept, ranked),
        forall|i: int|
            0 <= i < ranked.len() ==> spec_stage1_person(
                accounts,
                rm,
                people,
                filter,
                (#[trigger] ranked[i]).id,
            ) && ranked[i].msgs == spec_cand_person_msgs(accounts, rm, people, filter, ranked[i].id)
                && ranked[i].rooms as nat == spec_person_cand_room_count(
                accounts,
                rm,
                people,
                filter,
                ranked[i].id,
            ),
        forall|p: u64|
            #![trigger spec_stage1_person(accounts, rm, people, filter, p)]
            spec_stage1_person(accounts, rm, people, filter, p) ==> exists|i: int|
                0 <= i < ranked.len() && (#[trigger] ranked[i]).id == p,
    ensures
        forall|i: int|
            0 <= i < ranked.len() ==> spec_total_outranking_set(
                accounts,
                rm,
                people,
                filter,
                (#[trigger] ranked[i]).id,
            ).len() == i as nat,
{
    lemma_people_ids_set_members(people);
    assert forall|idx: int| 0 <= idx < ranked.len() implies spec_total_outranking_set(
        accounts,
        rm,
        people,
        filter,
        (#[trigger] ranked[idx]).id,
    ).len() == idx as nat by {
        let p = ranked[idx].id;
        let prefix = Seq::new(idx as nat, |j: int| ranked[j].id);
        assert(prefix.no_duplicates()) by {
            assert forall|a: int, b: int|
                0 <= a < prefix.len() && 0 <= b < prefix.len() && a != b implies prefix[a]
                != prefix[b] by {
                if a < b {
                    assert(spec_better_person(
                        filter.kept,
                        ranked[a].msgs,
                        ranked[a].rooms as nat,
                        ranked[a].id,
                        ranked[b].msgs,
                        ranked[b].rooms as nat,
                        ranked[b].id,
                    ));
                } else {
                    assert(spec_better_person(
                        filter.kept,
                        ranked[b].msgs,
                        ranked[b].rooms as nat,
                        ranked[b].id,
                        ranked[a].msgs,
                        ranked[a].rooms as nat,
                        ranked[a].id,
                    ));
                }
            }
        }
        prefix.unique_seq_to_set();
        prefix.to_set_ensures();
        let oset = spec_total_outranking_set(accounts, rm, people, filter, p);
        assert(oset =~= prefix.to_set()) by {
            assert forall|q: u64|
                #![trigger oset.contains(q)]
                oset.contains(q) <==> prefix.to_set().contains(q) by {
                if prefix.to_set().contains(q) {
                    assert(prefix.contains(q));
                    let j = choose|j: int| 0 <= j < prefix.len() && prefix[j] == q;
                    assert(ranked[j].id == q);
                    assert(spec_better_person(
                        filter.kept,
                        ranked[j].msgs,
                        ranked[j].rooms as nat,
                        ranked[j].id,
                        ranked[idx].msgs,
                        ranked[idx].rooms as nat,
                        ranked[idx].id,
                    ));
                    assert(spec_stage1_person(accounts, rm, people, filter, q));
                    let k1 = choose|k1: int|
                        0 <= k1 < people.len() && spec_stage1_edge(
                            accounts,
                            rm,
                            people,
                            filter,
                            q,
                            (#[trigger] people[k1]).room,
                        );
                    let r1 = people[k1].room;
                    let k2 = choose|k2: int|
                        0 <= k2 < people.len() && super::spec_account_observes_room(
                            accounts,
                            rm,
                            (#[trigger] people[k2]).account,
                            r1,
                        ) && people[k2].person == q && people[k2].room == r1;
                    assert(spec_people_ids_set(people).contains(people[k2].person));
                }
                if oset.contains(q) {
                    assert(spec_stage1_person(accounts, rm, people, filter, q));
                    let j = choose|j: int| 0 <= j < ranked.len() && (#[trigger] ranked[j]).id == q;
                    if j == idx {
                        assert(q == p);
                        assert(false);
                    } else if j > idx {
                        assert(spec_better_person(
                            filter.kept,
                            ranked[idx].msgs,
                            ranked[idx].rooms as nat,
                            ranked[idx].id,
                            ranked[j].msgs,
                            ranked[j].rooms as nat,
                            ranked[j].id,
                        ));
                        assert(false);
                    }
                    assert(0 <= j < idx);
                    assert(prefix[j] == q);
                    assert(prefix.contains(q));
                }
            }
        }
        assert(oset.len() == idx as nat);
    }
}

/// `spec_cand_person_msgs` from a maximal contiguous slice `cand_pr[start..end]`
/// of sorted candidate `(person, room)` edges, whose rooms are `rs` (D1273).
pub(super) proof fn lemma_cand_person_msgs_from_slice(
    accounts: Seq<AccountObs>,
    rm: Seq<RoomObsModel>,
    people: Seq<PersonObs>,
    filter: FilterModel,
    cand_pr: Seq<Stage1Edge>,
    start: int,
    end: int,
    person: u64,
    rs: Seq<u64>,
)
    requires
        0 <= start < end <= cand_pr.len(),
        spec_stage1_edges_sorted(cand_pr),
        forall|k: int| start <= k < end ==> (#[trigger] cand_pr[k]).person == person,
        start > 0 ==> cand_pr[start - 1].person < person,
        end < cand_pr.len() ==> person < cand_pr[end].person,
        forall|i: int|
            0 <= i < cand_pr.len() ==> spec_cand_person_edge(
                accounts,
                rm,
                people,
                filter,
                (#[trigger] cand_pr[i]).person,
                cand_pr[i].room,
            ),
        forall|p: u64, r: u64|
            #![trigger spec_cand_person_edge(accounts, rm, people, filter, p, r)]
            spec_cand_person_edge(accounts, rm, people, filter, p, r) ==> exists|i: int|
                0 <= i < cand_pr.len() && (#[trigger] cand_pr[i]).person == p && cand_pr[i].room
                    == r,
        rs.len() == end - start,
        forall|j: int| 0 <= j < rs.len() ==> (#[trigger] rs[j]) == cand_pr[start + j].room,
    ensures
        spec_cand_person_msgs(accounts, rm, people, filter, person) == spec_saturated(
            spec_rooms_sum(accounts, rm, people, person, rs),
        ),
{
    assert(rs.no_duplicates()) by {
        assert forall|a: int, b: int| 0 <= a < rs.len() && 0 <= b < rs.len() && a != b implies rs[a]
            != rs[b] by {
            if a < b {
                assert(spec_stage1_edge_lt(cand_pr[start + a], cand_pr[start + b]));
            } else {
                assert(spec_stage1_edge_lt(cand_pr[start + b], cand_pr[start + a]));
            }
        }
    }
    assert forall|r: u64| #[trigger]
        rs.contains(r) <==> spec_cand_person_edge(accounts, rm, people, filter, person, r) by {
        if rs.contains(r) {
            let j = choose|j: int| 0 <= j < rs.len() && rs[j] == r;
            assert(cand_pr[start + j].person == person && cand_pr[start + j].room == r);
        }
        if spec_cand_person_edge(accounts, rm, people, filter, person, r) {
            let i = choose|i: int|
                0 <= i < cand_pr.len() && (#[trigger] cand_pr[i]).person == person
                    && cand_pr[i].room == r;
            if i < start {
                if i < start - 1 {
                    assert(spec_stage1_edge_lt(cand_pr[i], cand_pr[start - 1]));
                }
                assert(cand_pr[i].person <= cand_pr[start - 1].person);
                assert(false);
            }
            if i >= end {
                if i > end {
                    assert(spec_stage1_edge_lt(cand_pr[end], cand_pr[i]));
                }
                assert(cand_pr[i].person >= cand_pr[end].person);
                assert(false);
            }
            assert(rs[i - start] == r);
        }
    }
    lemma_cand_person_total_over(accounts, rm, people, filter, person, rs);
}

/// Cardinality of `spec_person_cand_rooms` from a maximal contiguous slice
/// `cand_pr[start..end]` of sorted candidate `(person, room)` edges.
pub(super) proof fn lemma_cand_person_room_count_from_slice(
    accounts: Seq<AccountObs>,
    rm: Seq<RoomObsModel>,
    people: Seq<PersonObs>,
    filter: FilterModel,
    cand_pr: Seq<Stage1Edge>,
    start: int,
    end: int,
    person: u64,
)
    requires
        0 <= start < end <= cand_pr.len(),
        spec_stage1_edges_sorted(cand_pr),
        forall|k: int| start <= k < end ==> (#[trigger] cand_pr[k]).person == person,
        start > 0 ==> cand_pr[start - 1].person < person,
        end < cand_pr.len() ==> person < cand_pr[end].person,
        forall|i: int|
            0 <= i < cand_pr.len() ==> spec_cand_person_edge(
                accounts,
                rm,
                people,
                filter,
                (#[trigger] cand_pr[i]).person,
                cand_pr[i].room,
            ),
        forall|p: u64, r: u64|
            #![trigger spec_cand_person_edge(accounts, rm, people, filter, p, r)]
            spec_cand_person_edge(accounts, rm, people, filter, p, r) ==> exists|i: int|
                0 <= i < cand_pr.len() && (#[trigger] cand_pr[i]).person == p && cand_pr[i].room
                    == r,
    ensures
        spec_person_cand_room_count(accounts, rm, people, filter, person) == (end - start) as nat,
{
    let rs = Seq::new((end - start) as nat, |j: int| cand_pr[start + j].room);
    assert(rs.no_duplicates()) by {
        assert forall|a: int, b: int| 0 <= a < rs.len() && 0 <= b < rs.len() && a != b implies rs[a]
            != rs[b] by {
            if a < b {
                assert(spec_stage1_edge_lt(cand_pr[start + a], cand_pr[start + b]));
            } else {
                assert(spec_stage1_edge_lt(cand_pr[start + b], cand_pr[start + a]));
            }
        }
    }
    rs.unique_seq_to_set();
    rs.to_set_ensures();
    lemma_room_ids_set_members(rm);
    let cset = spec_person_cand_rooms(accounts, rm, people, filter, person);
    assert(cset =~= rs.to_set()) by {
        assert forall|r: u64|
            #![trigger cset.contains(r)]
            cset.contains(r) <==> rs.to_set().contains(r) by {
            if rs.to_set().contains(r) {
                assert(rs.contains(r));
                let j = choose|j: int| 0 <= j < rs.len() && rs[j] == r;
                assert(cand_pr[start + j].person == person && cand_pr[start + j].room == r);
                assert(spec_cand_person_edge(accounts, rm, people, filter, person, r));
                let k = choose|k: int|
                    0 <= k < people.len() && super::spec_account_observes_room(
                        accounts,
                        rm,
                        (#[trigger] people[k]).account,
                        r,
                    ) && people[k].person == person && people[k].room == r;
                let a = people[k].account;
                assert(super::spec_account_observes_room(accounts, rm, a, r));
                let kr = choose|kr: int|
                    0 <= kr < rm.len() && (#[trigger] rm[kr]).account == a && rm[kr].room == r;
                assert(spec_room_ids_set(rm).contains(rm[kr].room));
            }
            if cset.contains(r) {
                assert(spec_cand_person_edge(accounts, rm, people, filter, person, r));
                let i = choose|i: int|
                    0 <= i < cand_pr.len() && (#[trigger] cand_pr[i]).person == person
                        && cand_pr[i].room == r;
                if i < start {
                    if i < start - 1 {
                        assert(spec_stage1_edge_lt(cand_pr[i], cand_pr[start - 1]));
                    }
                    assert(cand_pr[i].person <= cand_pr[start - 1].person);
                    assert(false);
                }
                if i >= end {
                    if i > end {
                        assert(spec_stage1_edge_lt(cand_pr[end], cand_pr[i]));
                    }
                    assert(cand_pr[i].person >= cand_pr[end].person);
                    assert(false);
                }
                assert(rs[i - start] == r);
                assert(rs.contains(r));
            }
        }
    }
    assert(cset.len() == (end - start) as nat);
}

} // verus!
