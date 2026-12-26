// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The members view's list: which of a room's members it shows under a
//! filter, and in which order.
//!
//! Component 38 of [verification.md](../../../docs/verification.md),
//! properties MB-1 to MB-8
//! ([ui-and-keyboard.md](../../../docs/ui-and-keyboard.md#views)). The shell
//! reads a room's members through the panel's account, converts each to a
//! [`MemberSeen`] and calls [`member_order`] with the filter's text. The
//! answer is the places of the members to list, in the order to list them:
//!
//! - creators first, as a room of version 12 gives them power above every
//!   number (MSC4289);
//! - then by power level, the highest first;
//! - then by display name, a member without one last;
//! - two members the rule does not tell apart stand as they were given.
//!
//! A filter keeps the members whose name contains its text. The shell folds
//! the case of each name and of the filter's text and passes them as code
//! points (EX-3). A name is a user's text: nothing here is written to a log.
//!
//! When the list changes under a selection, [`selection_after`] says where
//! the selection is (MB-8): on its member at the member's new place, and
//! nowhere once the member is no longer listed. It reads the shell's
//! interned keys of the members, never a name or an identifier.
use vstd::prelude::*;

verus! {

/// MB-3. Whether the name `a` comes before the name `b` from place `at` on,
/// the code points before `at` being the same in both: at the first place
/// where they differ `a` has the lower code point, or `a` ends there and `b`
/// goes on.
pub closed spec fn spec_name_before(a: Seq<u32>, b: Seq<u32>, at: int) -> bool
    decreases a.len() - at,
{
    if at < 0 || at >= b.len() {
        false
    } else if at >= a.len() {
        true
    } else if a[at] != b[at] {
        a[at] < b[at]
    } else {
        spec_name_before(a, b, at + 1)
    }
}

/// MB-3. Whether a member named `a` comes before one named `b` by name: a
/// member with a name before one without, and two with names in the order
/// of their code points. The empty name is no name.
pub closed spec fn spec_named_before(a: Seq<u32>, b: Seq<u32>) -> bool {
    if a.len() == 0 {
        false
    } else if b.len() == 0 {
        true
    } else {
        spec_name_before(a, b, 0)
    }
}

/// MB-3. Whether the rule puts member `a` before member `b`: a creator
/// before a member who is none; of two who are no creators the one with the
/// higher power level; and otherwise the one whose name comes first. The
/// power level of a creator is not read.
pub closed spec fn spec_ranks_before(a: MemberSeen, b: MemberSeen) -> bool {
    if a.creator != b.creator {
        a.creator
    } else if !a.creator && a.power != b.power {
        a.power > b.power
    } else {
        spec_named_before(a.name@, b.name@)
    }
}

/// MB-3. Whether the member at place `p` is listed before the member at
/// place `q`: the rule puts it first, or the rule does not tell the two
/// apart and it was given first.
pub closed spec fn spec_stands_before(members: Seq<MemberSeen>, p: int, q: int) -> bool {
    spec_ranks_before(members[p], members[q]) || (!spec_ranks_before(members[q], members[p]) && p
        < q)
}

/// MB-1. Whether the filter's text stands in a name at place `at`.
pub closed spec fn spec_occurs_at(name: Seq<u32>, filter: Seq<u32>, at: int) -> bool {
    0 <= at && at + filter.len() <= name.len() && name.subrange(at, at + filter.len()) == filter
}

/// MB-1. Whether a filter matches a name: its text stands in the name at
/// some place. The empty filter matches every name, the empty one included.
pub closed spec fn spec_matches(name: Seq<u32>, filter: Seq<u32>) -> bool {
    exists|at: int| spec_occurs_at(name, filter, at)
}

/// MB-1 and MB-3. Whether `shown` is the list of the members under a
/// filter: it holds places of members the filter matches and no other, it
/// holds every such place, and each place it holds is listed before every
/// place after it.
pub closed spec fn spec_shown(
    members: Seq<MemberSeen>,
    filter: Seq<u32>,
    shown: Seq<usize>,
) -> bool {
    &&& forall|k: int|
        0 <= k < shown.len() ==> (#[trigger] shown[k]) < members.len() && spec_matches(
            members[shown[k] as int].name@,
            filter,
        )
    &&& forall|i: int|
        0 <= i < members.len() && spec_matches((#[trigger] members[i]).name@, filter)
            ==> shown.contains(i as usize)
    &&& forall|j: int, k: int|
        0 <= j < k < shown.len() ==> spec_stands_before(
            members,
            #[trigger] shown[j] as int,
            #[trigger] shown[k] as int,
        )
}

/// MB-8. The place of the first member with the key `key` among the first
/// `n` members listed, or none when none of them has it.
pub closed spec fn spec_key_place(listed: Seq<u64>, key: u64, n: nat) -> Option<int>
    decreases n,
{
    if n == 0 || n > listed.len() {
        None
    } else {
        let before = spec_key_place(listed, key, (n - 1) as nat);
        if before is Some {
            before
        } else if listed[n - 1] == key {
            Some(n - 1)
        } else {
            None
        }
    }
}

/// MB-8. Where the selection is once the list has changed: on the member
/// that was selected, at the place the new list gives it, and nowhere when
/// the new list does not hold that member or nothing was selected.
pub closed spec fn spec_selection_after(listed: Seq<u64>, selected: Option<u64>) -> Option<int> {
    match selected {
        Some(key) => spec_key_place(listed, key, listed.len()),
        None => None,
    }
}

/// A member of a room, as the members view reads it.
pub struct MemberSeen {
    /// Whether the member is a creator of the room in a room version that
    /// gives creators power above every number (MSC4289).
    pub creator: bool,
    /// The member's power level. It is not read for a creator.
    pub power: i64,
    /// The member's display name with its case folded, as code points, and
    /// empty for a member who has none.
    pub name: Vec<u32>,
}

/// Whether the name `a` comes before the name `b`, a name before none.
fn named_before(a: &[u32], b: &[u32]) -> (before: bool)
    ensures
        before == spec_named_before(a@, b@),
{
    if a.is_empty() {
        return false;
    }
    if b.is_empty() {
        return true;
    }
    let mut at: usize = 0;
    while at < a.len() && at < b.len()
        invariant
            at <= a@.len(),
            at <= b@.len(),
            a@.len() > 0,
            b@.len() > 0,
            spec_name_before(a@, b@, at as int) == spec_name_before(a@, b@, 0),
        decreases a.len() - at,
    {
        if a[at] != b[at] {
            return a[at] < b[at];
        }
        at += 1;
    }
    at < b.len()
}

/// Whether the rule puts member `a` before member `b`.
fn ranks_before(a: &MemberSeen, b: &MemberSeen) -> (before: bool)
    ensures
        before == spec_ranks_before(*a, *b),
{
    if a.creator != b.creator {
        a.creator
    } else if !a.creator && a.power != b.power {
        a.power > b.power
    } else {
        named_before(a.name.as_slice(), b.name.as_slice())
    }
}

/// Whether the filter's text stands in the name at place `at`.
fn occurs_at(name: &[u32], filter: &[u32], at: usize) -> (occurs: bool)
    requires
        at + filter@.len() <= name@.len(),
    ensures
        occurs == spec_occurs_at(name@, filter@, at as int),
{
    let mut k: usize = 0;
    while k < filter.len()
        invariant
            k <= filter.len(),
            at + filter.len() <= name.len(),
            forall|j: int| 0 <= j < k ==> name@[at + j] == filter@[j],
        decreases filter.len() - k,
    {
        if name[at + k] != filter[k] {
            return false;
        }
        k += 1;
    }
    proof {
        assert(name@.subrange(at as int, at + filter@.len()) =~= filter@);
    }
    true
}

/// Whether a filter matches a name.
fn matches(name: &[u32], filter: &[u32]) -> (found: bool)
    ensures
        found == spec_matches(name@, filter@),
{
    if filter.len() > name.len() {
        return false;
    }
    let last = name.len() - filter.len();
    let mut at: usize = 0;
    while at <= last
        invariant
            filter.len() <= name.len(),
            last == name.len() - filter.len(),
            at <= last,
            forall|j: int| 0 <= j < at ==> !spec_occurs_at(name@, filter@, j),
        decreases last + 1 - at,
    {
        if occurs_at(name, filter, at) {
            return true;
        }
        if at == last {
            return false;
        }
        at += 1;
    }
    false
}

/// MB-3. Whether each place of `shown` is listed before every place after it.
spec fn spec_in_order(members: Seq<MemberSeen>, shown: Seq<usize>) -> bool {
    forall|j: int, k: int|
        0 <= j < k < shown.len() ==> spec_stands_before(
            members,
            #[trigger] shown[j] as int,
            #[trigger] shown[k] as int,
        )
}

/// Merges two lists that are each in order, every place of `left` given
/// before every place of `right`, into one in order.
fn merged(members: &[MemberSeen], left: &[usize], right: &[usize]) -> (next: Vec<usize>)
    requires
        spec_in_order(members@, left@),
        spec_in_order(members@, right@),
        forall|k: int| 0 <= k < left@.len() ==> (#[trigger] left@[k]) < members@.len(),
        forall|k: int| 0 <= k < right@.len() ==> (#[trigger] right@[k]) < members@.len(),
        forall|j: int, k: int|
            0 <= j < left@.len() && 0 <= k < right@.len() ==> (#[trigger] left@[j]) < (
            #[trigger] right@[k]),
    ensures
        spec_in_order(members@, next@),
        next@.len() == left@.len() + right@.len(),
        forall|k: int| 0 <= k < left@.len() ==> next@.contains(#[trigger] left@[k]),
        forall|k: int| 0 <= k < right@.len() ==> next@.contains(#[trigger] right@[k]),
        forall|k: int|
            0 <= k < next@.len() ==> left@.contains(#[trigger] next@[k]) || right@.contains(
                next@[k],
            ),
{
    let mut next: Vec<usize> = Vec::new();
    let mut l: usize = 0;
    let mut r: usize = 0;
    while l < left.len() || r < right.len()
        invariant
            l <= left@.len(),
            r <= right@.len(),
            spec_in_order(members@, left@),
            spec_in_order(members@, right@),
            forall|k: int| 0 <= k < left@.len() ==> (#[trigger] left@[k]) < members@.len(),
            forall|k: int| 0 <= k < right@.len() ==> (#[trigger] right@[k]) < members@.len(),
            forall|j: int, k: int|
                0 <= j < left@.len() && 0 <= k < right@.len() ==> (#[trigger] left@[j]) < (
                #[trigger] right@[k]),
            next@.len() == l + r,
            spec_in_order(members@, next@),
            forall|k: int, m: int|
                0 <= k < next@.len() && l <= m < left@.len() ==> spec_stands_before(
                    members@,
                    #[trigger] next@[k] as int,
                    #[trigger] left@[m] as int,
                ),
            forall|k: int, m: int|
                0 <= k < next@.len() && r <= m < right@.len() ==> spec_stands_before(
                    members@,
                    #[trigger] next@[k] as int,
                    #[trigger] right@[m] as int,
                ),
            forall|m: int| 0 <= m < l ==> next@.contains(#[trigger] left@[m]),
            forall|m: int| 0 <= m < r ==> next@.contains(#[trigger] right@[m]),
            forall|k: int|
                0 <= k < next@.len() ==> left@.contains(#[trigger] next@[k]) || right@.contains(
                    next@[k],
                ),
        decreases left@.len() - l + right@.len() - r,
    {
        let from_left = if l >= left.len() {
            false
        } else if r >= right.len() {
            true
        } else {
            !ranks_before(&members[right[r]], &members[left[l]])
        };
        let ghost before = next@;
        let place = if from_left {
            left[l]
        } else {
            right[r]
        };
        proof {
            // The place taken is listed before every place still waiting.
            assert forall|m: int|
                l <= m < left@.len() && !(from_left && m == l) implies spec_stands_before(
                members@,
                place as int,
                #[trigger] left@[m] as int,
            ) by {
                if !from_left {
                    assert(spec_stands_before(members@, place as int, left@[l as int] as int));
                    if m > l {
                        lemma_stands_before_carries(
                            members@,
                            place as int,
                            left@[l as int] as int,
                            left@[m] as int,
                        );
                    }
                }
            }
            assert forall|m: int|
                r <= m < right@.len() && !(!from_left && m == r) implies spec_stands_before(
                members@,
                place as int,
                #[trigger] right@[m] as int,
            ) by {
                if from_left {
                    assert(spec_stands_before(members@, place as int, right@[r as int] as int));
                    if m > r {
                        lemma_stands_before_carries(
                            members@,
                            place as int,
                            right@[r as int] as int,
                            right@[m] as int,
                        );
                    }
                }
            }
        }
        next.push(place);
        proof {
            assert(next@[before.len() as int] == place);
            assert forall|x: usize| #[trigger] before.contains(x) implies next@.contains(x) by {
                let k = choose|k: int| 0 <= k < before.len() && before[k] == x;
                assert(next@[k] == x);
            }
            assert(next@.contains(place));
        }
        if from_left {
            l += 1;
        } else {
            r += 1;
        }
    }
    next
}

/// The places `kept[from..to]`, which are given in rising order, in the order
/// the members are listed: each half sorted, and the two merged.
fn sorted(members: &[MemberSeen], kept: &[usize], from: usize, to: usize) -> (shown: Vec<usize>)
    requires
        from <= to <= kept@.len(),
        forall|k: int| 0 <= k < kept@.len() ==> (#[trigger] kept@[k]) < members@.len(),
        forall|j: int, k: int|
            0 <= j < k < kept@.len() ==> (#[trigger] kept@[j]) < (#[trigger] kept@[k]),
    ensures
        spec_in_order(members@, shown@),
        shown@.len() == to - from,
        forall|k: int| from <= k < to ==> shown@.contains(#[trigger] kept@[k]),
        forall|k: int|
            0 <= k < shown@.len() ==> kept@.subrange(from as int, to as int).contains(
                #[trigger] shown@[k],
            ),
    decreases to - from,
{
    let mut shown: Vec<usize> = Vec::new();
    if from == to {
        return shown;
    }
    if to - from == 1 {
        shown.push(kept[from]);
        proof {
            assert(shown@[0] == kept@[from as int]);
            assert(kept@.subrange(from as int, to as int)[0] == kept@[from as int]);
        }
        return shown;
    }
    let half = from + (to - from) / 2;
    let left = sorted(members, kept, from, half);
    let right = sorted(members, kept, half, to);
    let ghost first = kept@.subrange(from as int, half as int);
    let ghost second = kept@.subrange(half as int, to as int);
    proof {
        assert forall|j: int, k: int| 0 <= j < left@.len() && 0 <= k < right@.len() implies (
        #[trigger] left@[j]) < (#[trigger] right@[k]) by {
            assert(first.contains(left@[j]));
            assert(second.contains(right@[k]));
            let a = choose|a: int| 0 <= a < first.len() && first[a] == left@[j];
            let b = choose|b: int| 0 <= b < second.len() && second[b] == right@[k];
            assert(kept@[from + a] < kept@[half + b]);
        }
        assert forall|j: int| 0 <= j < left@.len() implies (#[trigger] left@[j])
            < members@.len() by {
            assert(first.contains(left@[j]));
            let a = choose|a: int| 0 <= a < first.len() && first[a] == left@[j];
            assert(kept@[from + a] < members@.len());
        }
        assert forall|j: int| 0 <= j < right@.len() implies (#[trigger] right@[j])
            < members@.len() by {
            assert(second.contains(right@[j]));
            let b = choose|b: int| 0 <= b < second.len() && second[b] == right@[j];
            assert(kept@[half + b] < members@.len());
        }
    }
    let next = merged(members, left.as_slice(), right.as_slice());
    proof {
        let whole = kept@.subrange(from as int, to as int);
        assert forall|k: int| from <= k < to implies next@.contains(#[trigger] kept@[k]) by {
            if k < half {
                assert(left@.contains(kept@[k]));
                let a = choose|a: int| 0 <= a < left@.len() && left@[a] == kept@[k];
                assert(next@.contains(left@[a]));
            } else {
                assert(right@.contains(kept@[k]));
                let b = choose|b: int| 0 <= b < right@.len() && right@[b] == kept@[k];
                assert(next@.contains(right@[b]));
            }
        }
        assert forall|k: int| 0 <= k < next@.len() implies whole.contains(#[trigger] next@[k]) by {
            if left@.contains(next@[k]) {
                let j = choose|j: int| 0 <= j < left@.len() && left@[j] == next@[k];
                assert(first.contains(left@[j]));
                let a = choose|a: int| 0 <= a < first.len() && first[a] == left@[j];
                assert(whole[a] == next@[k]);
            } else {
                assert(right@.contains(next@[k]));
                let j = choose|j: int| 0 <= j < right@.len() && right@[j] == next@[k];
                assert(second.contains(right@[j]));
                let b = choose|b: int| 0 <= b < second.len() && second[b] == right@[j];
                assert(whole[half - from + b] == next@[k]);
            }
        }
    }
    next
}

/// Decides which members the members view lists and in which order, from
/// the room's members and the filter's text. The answer holds places into
/// `members`, the first to list first.
///
/// - MB-1: a member is listed exactly when the filter matches its name:
///   the filter's text stands in the name. The empty filter matches every
///   member, and a member without a name matches it alone.
/// - MB-2: no member is listed twice, so without a filter the answer is a
///   permutation of the members.
/// - MB-3: creators come first, then the members by power level from the
///   highest, then by name with a member without a name last; two members
///   the rule does not tell apart stand in the order given.
/// - MB-7: the function has no precondition and never panics.
pub fn member_order(members: &[MemberSeen], filter: &[u32]) -> (shown: Vec<usize>)
    ensures
        spec_shown(members@, filter@, shown@),
        // MB-2. No place twice, and none that is no member's.
        shown@.no_duplicates(),
        shown@.len() <= members@.len(),
        filter@.len() == 0 ==> shown@.len() == members@.len(),
{
    let mut kept: Vec<usize> = Vec::new();
    let mut place: usize = 0;
    while place < members.len()
        invariant
            place <= members@.len(),
            forall|k: int|
                0 <= k < kept@.len() ==> (#[trigger] kept@[k]) < place && spec_matches(
                    members@[kept@[k] as int].name@,
                    filter@,
                ),
            forall|i: int|
                0 <= i < place && spec_matches((#[trigger] members@[i]).name@, filter@)
                    ==> kept@.contains(i as usize),
            forall|j: int, k: int|
                0 <= j < k < kept@.len() ==> (#[trigger] kept@[j]) < (#[trigger] kept@[k]),
            kept@.len() <= place,
            filter@.len() == 0 ==> kept@.len() == place,
        decreases members.len() - place,
    {
        proof {
            if filter@.len() == 0 {
                lemma_the_empty_filter_matches(members@[place as int].name@, filter@);
            }
        }
        if matches(members[place].name.as_slice(), filter) {
            proof {
                let next = kept@.push(place);
                assert(next[kept@.len() as int] == place);
                assert forall|x: usize| #[trigger] kept@.contains(x) implies next.contains(x) by {
                    let k = choose|k: int| 0 <= k < kept@.len() && kept@[k] == x;
                    assert(next[k] == x);
                }
            }
            kept.push(place);
        }
        place += 1;
    }
    let shown = sorted(members, kept.as_slice(), 0, kept.len());
    proof {
        assert(kept@.subrange(0, kept@.len() as int) =~= kept@);
        assert forall|k: int| 0 <= k < shown@.len() implies (#[trigger] shown@[k]) < members@.len()
            && spec_matches(members@[shown@[k] as int].name@, filter@) by {
            assert(kept@.contains(shown@[k]));
            let a = choose|a: int| 0 <= a < kept@.len() && kept@[a] == shown@[k];
            assert(kept@[a] < place);
        }
        assert forall|i: int|
            0 <= i < members@.len() && spec_matches(
                (#[trigger] members@[i]).name@,
                filter@,
            ) implies shown@.contains(i as usize) by {
            assert(kept@.contains(i as usize));
            let a = choose|a: int| 0 <= a < kept@.len() && kept@[a] == i as usize;
            assert(shown@.contains(kept@[a]));
        }
        lemma_in_order_once(members@, shown@);
    }
    shown
}

/// Says where the members view's selection is once its list has changed.
/// `listed` holds the keys of the members the view lists now, in the order
/// it draws them: the shell's interned key of each member [`member_order`]
/// answered, for the membership and under the filter it shows. `selected`
/// is the key of the member that was selected before the change, if one
/// was.
///
/// MB-8: the selection stays on its member. The answer is the place of the
/// selected member in the new list, the first place that holds its key, and
/// none when the new list does not hold it: the selection is then dropped
/// and nothing is selected. Nothing selected stays nothing selected. No
/// other member is ever selected in its stead, so the list that was drawn
/// before the change is not an argument. The function has no precondition
/// and never panics.
pub fn selection_after(listed: &[u64], selected: Option<u64>) -> (place: Option<usize>)
    ensures
        place matches Some(at) ==> spec_selection_after(listed@, selected) == Some(at as int),
        place is None ==> spec_selection_after(listed@, selected) is None,
        // Nothing selected stays nothing selected.
        selected is None ==> place is None,
        // The place answered holds the selected member, and no place
        // before it does.
        place matches Some(at) ==> {
            &&& at < listed@.len()
            &&& selected == Some(listed@[at as int])
            &&& forall|j: int| 0 <= j < at ==> selected != Some(#[trigger] listed@[j])
        },
        // The selection is dropped only when the member is not listed.
        place is None ==> forall|j: int|
            0 <= j < listed@.len() ==> selected != Some(#[trigger] listed@[j]),
{
    let key = selected?;
    let mut at: usize = 0;
    while at < listed.len()
        invariant
            selected == Some(key),
            at <= listed@.len(),
            forall|j: int| 0 <= j < at ==> (#[trigger] listed@[j]) != key,
        decreases listed.len() - at,
    {
        if listed[at] == key {
            proof {
                lemma_mb8_key_place_among_the_first(listed@, key, listed@.len());
            }
            return Some(at);
        }
        at += 1;
    }
    proof {
        lemma_mb8_key_place_among_the_first(listed@, key, listed@.len());
    }
    None
}

/// MB-1. The filter keeps exactly the members it matches: a member's place
/// is in the list exactly when the filter's text stands somewhere in the
/// member's name. The empty filter matches every name, and the empty name,
/// which is a member without a name, matches the empty filter alone.
///
/// The members are no more than a `usize` counts, which holds of every
/// slice, where `members@.len() == members.len()`. The list names a member
/// by its place as a `usize`, and in a longer list a place past
/// `usize::MAX` has none: `i as usize` is then some other member's place.
pub proof fn lemma_mb1_the_filter_keeps_exactly_its_matches(
    members: Seq<MemberSeen>,
    filter: Seq<u32>,
    shown: Seq<usize>,
    i: int,
)
    requires
        spec_shown(members, filter, shown),
        0 <= i < members.len(),
        members.len() <= usize::MAX,
    ensures
        shown.contains(i as usize) <==> spec_matches(members[i].name@, filter),
        spec_matches(members[i].name@, filter) <==> exists|at: int|
            0 <= at && at + filter.len() <= members[i].name@.len()
                && #[trigger] members[i].name@.subrange(at, at + filter.len()) == filter,
        filter.len() == 0 ==> spec_matches(members[i].name@, filter),
        members[i].name@.len() == 0 ==> (spec_matches(members[i].name@, filter) <==> filter.len()
            == 0),
        filter.len() > members[i].name@.len() ==> !spec_matches(members[i].name@, filter),
{
    let name = members[i].name@;
    if shown.contains(i as usize) {
        let k = choose|k: int| 0 <= k < shown.len() && shown[k] == i as usize;
    }
    if exists|at: int|
        0 <= at && at + filter.len() <= name.len() && #[trigger] name.subrange(
            at,
            at + filter.len(),
        ) == filter {
        let at = choose|at: int|
            0 <= at && at + filter.len() <= name.len() && #[trigger] name.subrange(
                at,
                at + filter.len(),
            ) == filter;
        assert(spec_occurs_at(name, filter, at));
    }
    if filter.len() == 0 {
        lemma_the_empty_filter_matches(name, filter);
    }
}

/// MB-2. A permutation: the list holds no place twice and none that is no
/// member's, and without a filter it holds every member's place, so it is
/// the members in another order, as many as were given.
///
/// The members are no more than a `usize` counts, as in the lemma of MB-1
/// and as every slice is: a list of places that holds none twice holds at
/// most `usize::MAX + 1`, so it cannot hold every place of a list with more
/// members.
pub proof fn lemma_mb2_the_list_is_a_permutation_of_what_the_filter_keeps(
    members: Seq<MemberSeen>,
    filter: Seq<u32>,
    shown: Seq<usize>,
)
    requires
        spec_shown(members, filter, shown),
        members.len() <= usize::MAX,
    ensures
        shown.no_duplicates(),
        forall|k: int| 0 <= k < shown.len() ==> (#[trigger] shown[k]) < members.len(),
        shown.len() <= members.len(),
        filter.len() == 0 ==> shown.len() == members.len() && forall|i: int|
            0 <= i < members.len() ==> #[trigger] shown.contains(i as usize),
{
    lemma_in_order_once(members, shown);
    if filter.len() == 0 {
        assert forall|i: int| 0 <= i < members.len() implies #[trigger] shown.contains(
            i as usize,
        ) by {
            lemma_the_empty_filter_matches(members[i].name@, filter);
        }
    }
    lemma_places_fit(shown, members.len() as int);
}

/// MB-3. The order: of two listed members the later one is never put
/// before the earlier one by the rule. So no member who is no creator
/// stands before a creator, of two who are no creators the one listed first
/// has the power level that is at least as high, and two members the rule
/// does not tell apart stand in the order they were given.
pub proof fn lemma_mb3_creators_then_power_then_name(
    members: Seq<MemberSeen>,
    filter: Seq<u32>,
    shown: Seq<usize>,
    j: int,
    k: int,
)
    requires
        spec_shown(members, filter, shown),
        0 <= j < k < shown.len(),
    ensures
        ({
            let first = members[shown[j] as int];
            let second = members[shown[k] as int];
            &&& !spec_ranks_before(second, first)
            &&& second.creator ==> first.creator
            &&& !first.creator && !second.creator ==> first.power >= second.power
            &&& first.creator == second.creator && (first.creator || first.power == second.power)
                ==> !spec_named_before(second.name@, first.name@)
            &&& !spec_ranks_before(first, second) ==> shown[j] < shown[k]
        }),
{
    let first = members[shown[j] as int];
    let second = members[shown[k] as int];
    lemma_rank_order(first, second, first);
}

/// MB-4. The rule is a total order of the members up to those it does not
/// tell apart: no member comes before itself, of two members at most one
/// comes before the other, the rule carries over a member in between, and
/// it tells two members apart unless both are creators or both are none
/// with one power level, and both have the same name or both have none.
pub proof fn lemma_mb4_the_rule_orders_every_two_members(
    a: MemberSeen,
    b: MemberSeen,
    c: MemberSeen,
)
    ensures
        !spec_ranks_before(a, a),
        spec_ranks_before(a, b) ==> !spec_ranks_before(b, a),
        spec_ranks_before(a, b) && spec_ranks_before(b, c) ==> spec_ranks_before(a, c),
        !spec_ranks_before(a, b) && !spec_ranks_before(b, a) <==> a.creator == b.creator && (
        a.creator || a.power == b.power) && a.name@ == b.name@,
        // What the rule reads.
        a.creator && !b.creator ==> spec_ranks_before(a, b),
        !a.creator && !b.creator && a.power > b.power ==> spec_ranks_before(a, b),
        a.creator == b.creator && (a.creator || a.power == b.power) ==> (spec_ranks_before(a, b)
            <==> spec_named_before(a.name@, b.name@)),
        a.name@.len() > 0 && b.name@.len() == 0 ==> spec_named_before(a.name@, b.name@),
        a.name@.len() == 0 ==> !spec_named_before(a.name@, b.name@),
{
    lemma_rank_order(a, b, c);
}

/// MB-5. One order: two lists of the same members under the same filter are
/// the same list. So the answer does not depend on how it is sorted, and
/// reading the members again in the same order gives the same list.
pub proof fn lemma_mb5_the_list_is_the_only_one(
    members: Seq<MemberSeen>,
    filter: Seq<u32>,
    one: Seq<usize>,
    other: Seq<usize>,
)
    requires
        spec_shown(members, filter, one),
        spec_shown(members, filter, other),
    ensures
        one == other,
{
    assert forall|place: usize| #[trigger] one.contains(place) implies other.contains(place) by {
        let k = choose|k: int| 0 <= k < one.len() && one[k] == place;
    }
    assert forall|place: usize| #[trigger] other.contains(place) implies one.contains(place) by {
        let k = choose|k: int| 0 <= k < other.len() && other[k] == place;
    }
    lemma_one_list(members, one, other);
}

/// MB-6. A filter does not reorder: two members a filter keeps stand under
/// it in the order they stand in without it.
pub proof fn lemma_mb6_a_filter_keeps_the_order(
    members: Seq<MemberSeen>,
    filter: Seq<u32>,
    all: Seq<usize>,
    kept: Seq<usize>,
    j: int,
    k: int,
)
    requires
        spec_shown(members, Seq::<u32>::empty(), all),
        spec_shown(members, filter, kept),
        0 <= j < k < kept.len(),
    ensures
        exists|a: int, b: int|
            0 <= a < b < all.len() && #[trigger] all[a] == kept[j] && #[trigger] all[b] == kept[k],
{
    let one = kept[j];
    let two = kept[k];
    lemma_stands_before_is_strict(members, one as int, two as int);
    lemma_the_empty_filter_matches(members[one as int].name@, Seq::<u32>::empty());
    lemma_the_empty_filter_matches(members[two as int].name@, Seq::<u32>::empty());
    let a = choose|a: int| 0 <= a < all.len() && all[a] == one;
    let b = choose|b: int| 0 <= b < all.len() && all[b] == two;
}

/// MB-8. What the rule answers. Nothing selected stays nothing selected.
/// The place answered holds the selected member's key and is the first
/// that does, and none is answered exactly when no place holds it. So the
/// selection never moves to another member.
pub proof fn lemma_mb8_the_selection_stays_on_its_member(listed: Seq<u64>, selected: Option<u64>)
    ensures
        selected is None ==> spec_selection_after(listed, selected) is None,
        spec_selection_after(listed, selected) matches Some(at) ==> {
            &&& 0 <= at < listed.len()
            &&& selected == Some(listed[at])
            &&& forall|j: int| 0 <= j < at ==> selected != Some(#[trigger] listed[j])
        },
        spec_selection_after(listed, selected) is None <==> forall|j: int|
            0 <= j < listed.len() ==> selected != Some(#[trigger] listed[j]),
{
    match selected {
        Some(key) => lemma_mb8_key_place_among_the_first(listed, key, listed.len()),
        None => {},
    }
}

/// MB-8, what a change of the list does to the selection. Where each
/// member is listed once and the member at `at` is selected: taking out a
/// member listed before it moves the selection one place up, and putting
/// that member back moves it down again; taking out one listed after it
/// leaves it where it is; and taking the selected member out drops the
/// selection.
pub proof fn lemma_mb8_the_selection_follows_its_member(listed: Seq<u64>, at: int, other: int)
    requires
        listed.no_duplicates(),
        0 <= at < listed.len(),
        0 <= other < listed.len(),
        other != at,
    ensures
        spec_selection_after(listed, Some(listed[at])) == Some(at),
        other < at ==> spec_selection_after(listed.remove(other), Some(listed[at])) == Some(at - 1),
        other > at ==> spec_selection_after(listed.remove(other), Some(listed[at])) == Some(at),
        spec_selection_after(listed.remove(at), Some(listed[at])) is None,
        // Putting the member at `other` back into the list without it
        // gives the place the whole list gives.
        spec_selection_after(listed.remove(other).insert(other, listed[other]), Some(listed[at]))
            == Some(at),
{
    let key = listed[at];
    lemma_mb8_the_only_place(listed, key, at);
    // Without another member, the key is at the place `at` moves to, and
    // at no other.
    let fewer = listed.remove(other);
    listed.remove_ensures(other);
    let moved = if other < at {
        at - 1
    } else {
        at
    };
    assert forall|j: int| 0 <= j < fewer.len() && j != moved implies #[trigger] fewer[j] != key by {
        let from = if j < other {
            j
        } else {
            j + 1
        };
        assert(fewer[j] == listed[from]);
    }
    lemma_mb8_the_only_place(fewer, key, moved);
    // Without the selected member, no place holds the key.
    let without = listed.remove(at);
    listed.remove_ensures(at);
    assert forall|j: int| 0 <= j < without.len() implies #[trigger] without[j] != key by {
        let from = if j < at {
            j
        } else {
            j + 1
        };
        assert(without[j] == listed[from]);
    }
    lemma_mb8_key_place_among_the_first(without, key, without.len());
    // Putting the other member back gives the whole list.
    fewer.insert_ensures(other, listed[other]);
    assert(fewer.insert(other, listed[other]) =~= listed);
}

/// MB-8 in seven lists written out, the members' keys as numbers.
pub proof fn lemma_mb8_cases()
    ensures
// The selected member is listed where it was.

        spec_selection_after(seq![7u64, 8, 9], Some(8u64)) == Some(1int),
        // A filter took the member before it out: it is selected still,
        // one place up.
        spec_selection_after(seq![8u64, 9], Some(8u64)) == Some(0int),
        // The order changed under it: it is selected still, at its new
        // place.
        spec_selection_after(seq![9u64, 7, 8], Some(8u64)) == Some(2int),
        // The selected member is not listed any more: nothing is
        // selected, and neither its neighbour nor the first member is.
        spec_selection_after(seq![7u64, 9], Some(8u64)) is None,
        // Nothing was selected: a list that has members selects none.
        spec_selection_after(seq![7u64, 8, 9], None) is None,
        // An empty list drops the selection.
        spec_selection_after(Seq::<u64>::empty(), Some(8u64)) is None,
        // A key listed twice: the first place is the answer.
        spec_selection_after(seq![9u64, 8, 7, 8], Some(8u64)) == Some(1int),
{
    reveal_with_fuel(spec_key_place, 5);
}

/// MB-8, by induction over the first `n` members: the place found among
/// them holds the key and is the first that does, and there is none
/// exactly when none of them holds it.
proof fn lemma_mb8_key_place_among_the_first(listed: Seq<u64>, key: u64, n: nat)
    requires
        n <= listed.len(),
    ensures
        spec_key_place(listed, key, n) is None <==> forall|j: int|
            0 <= j < n ==> #[trigger] listed[j] != key,
        spec_key_place(listed, key, n) matches Some(at) ==> {
            &&& 0 <= at < n
            &&& listed[at] == key
            &&& forall|j: int| 0 <= j < at ==> #[trigger] listed[j] != key
        },
    decreases n,
{
    if n > 0 {
        lemma_mb8_key_place_among_the_first(listed, key, (n - 1) as nat);
    }
}

/// MB-8. A key that one place holds, and no other, is found at that place.
proof fn lemma_mb8_the_only_place(listed: Seq<u64>, key: u64, at: int)
    requires
        0 <= at < listed.len(),
        listed[at] == key,
        forall|j: int| 0 <= j < listed.len() && j != at ==> #[trigger] listed[j] != key,
    ensures
        spec_selection_after(listed, Some(key)) == Some(at),
{
    lemma_mb8_key_place_among_the_first(listed, key, listed.len());
}

/// The empty filter matches every name.
proof fn lemma_the_empty_filter_matches(name: Seq<u32>, filter: Seq<u32>)
    requires
        filter.len() == 0,
    ensures
        spec_matches(name, filter),
{
    assert(name.subrange(0, 0) =~= filter);
    assert(spec_occurs_at(name, filter, 0));
}

/// No name comes before itself from place `at` on.
proof fn lemma_name_irreflexive(a: Seq<u32>, at: int)
    requires
        0 <= at,
    ensures
        !spec_name_before(a, a, at),
    decreases a.len() - at,
{
    if at < a.len() {
        lemma_name_irreflexive(a, at + 1);
    }
}

/// Of two names, at most one comes before the other from place `at` on.
proof fn lemma_name_asymmetric(a: Seq<u32>, b: Seq<u32>, at: int)
    requires
        0 <= at,
    ensures
        spec_name_before(a, b, at) ==> !spec_name_before(b, a, at),
    decreases a.len() - at,
{
    if at < a.len() && at < b.len() && a[at] == b[at] {
        lemma_name_asymmetric(a, b, at + 1);
    }
}

/// The order of names from place `at` on carries over a name in between.
proof fn lemma_name_transitive(a: Seq<u32>, b: Seq<u32>, c: Seq<u32>, at: int)
    requires
        0 <= at,
    ensures
        spec_name_before(a, b, at) && spec_name_before(b, c, at) ==> spec_name_before(a, c, at),
    decreases a.len() - at,
{
    if at < a.len() && at < b.len() && at < c.len() && a[at] == b[at] && b[at] == c[at] {
        lemma_name_transitive(a, b, c, at + 1);
    }
}

/// Two names that agree before place `at`, neither of which comes before
/// the other from there on, are one name.
proof fn lemma_name_total(a: Seq<u32>, b: Seq<u32>, at: int)
    requires
        0 <= at <= a.len(),
        at <= b.len(),
        forall|j: int| 0 <= j < at ==> a[j] == b[j],
    ensures
        !spec_name_before(a, b, at) && !spec_name_before(b, a, at) ==> a == b,
    decreases a.len() - at,
{
    if at < a.len() && at < b.len() && a[at] == b[at] {
        lemma_name_total(a, b, at + 1);
    }
}

/// The order of names: no name comes before itself, of two names at most
/// one comes before the other, it carries over a name in between, and it
/// tells two names apart unless they are one.
proof fn lemma_named_order(a: Seq<u32>, b: Seq<u32>, c: Seq<u32>)
    ensures
        !spec_named_before(a, a),
        spec_named_before(a, b) ==> !spec_named_before(b, a),
        spec_named_before(a, b) && spec_named_before(b, c) ==> spec_named_before(a, c),
        !spec_named_before(a, b) && !spec_named_before(b, a) <==> a == b,
{
    lemma_name_irreflexive(a, 0);
    lemma_name_asymmetric(a, b, 0);
    lemma_name_transitive(a, b, c, 0);
    lemma_name_total(a, b, 0);
}

/// The rule's order: no member comes before itself, of two members at most
/// one comes before the other, it carries over a member in between, it
/// tells two members apart unless they agree in what it reads, and a third
/// member stands the same way to two it does not tell apart.
proof fn lemma_rank_order(a: MemberSeen, b: MemberSeen, c: MemberSeen)
    ensures
        !spec_ranks_before(a, a),
        spec_ranks_before(a, b) ==> !spec_ranks_before(b, a),
        spec_ranks_before(a, b) && spec_ranks_before(b, c) ==> spec_ranks_before(a, c),
        !spec_ranks_before(a, b) && !spec_ranks_before(b, a) <==> a.creator == b.creator && (
        a.creator || a.power == b.power) && a.name@ == b.name@,
        !spec_ranks_before(a, b) && !spec_ranks_before(b, a) ==> spec_ranks_before(c, a)
            == spec_ranks_before(c, b),
{
    lemma_named_order(a.name@, b.name@, c.name@);
}

/// Of two places, at most one is listed before the other, and none before
/// itself; a place listed before another is not put after it by the rule.
proof fn lemma_stands_before_is_strict(members: Seq<MemberSeen>, p: int, q: int)
    ensures
        !spec_stands_before(members, p, p),
        spec_stands_before(members, p, q) ==> !spec_stands_before(members, q, p),
        spec_stands_before(members, p, q) ==> !spec_ranks_before(members[q], members[p]),
{
    lemma_rank_order(members[p], members[q], members[p]);
}

/// A list where each place is listed before every later one holds no place
/// twice.
proof fn lemma_in_order_once(members: Seq<MemberSeen>, shown: Seq<usize>)
    requires
        forall|j: int, k: int|
            0 <= j < k < shown.len() ==> spec_stands_before(
                members,
                #[trigger] shown[j] as int,
                #[trigger] shown[k] as int,
            ),
    ensures
        shown.no_duplicates(),
{
    assert forall|j: int, k: int|
        0 <= j < shown.len() && 0 <= k < shown.len() && j != k implies shown[j] != shown[k] by {
        if j < k {
            lemma_stands_before_is_strict(members, shown[j] as int, shown[k] as int);
        } else {
            lemma_stands_before_is_strict(members, shown[k] as int, shown[j] as int);
        }
    }
}

/// Places that are all below `n`, none twice, are at most `n`, and exactly
/// `n` when every place below `n` is among them.
proof fn lemma_places_fit(shown: Seq<usize>, n: int)
    requires
        0 <= n,
        shown.no_duplicates(),
        forall|k: int| 0 <= k < shown.len() ==> (#[trigger] shown[k]) < n,
    ensures
        shown.len() <= n,
        n <= usize::MAX + 1 && (forall|i: int| 0 <= i < n ==> #[trigger] shown.contains(i as usize))
            ==> shown.len() == n,
{
    let ints = shown.map_values(|x: usize| x as int);
    assert forall|i: int, j: int|
        0 <= i < ints.len() && 0 <= j < ints.len() && i != j implies ints[i] != ints[j] by {}
    ints.unique_seq_to_set();
    let range = vstd::set_lib::set_int_range(0, n);
    assert forall|x: int| ints.to_set().contains(x) implies range.contains(x) by {
        let k = choose|k: int| 0 <= k < ints.len() && ints[k] == x;
    }
    vstd::set_lib::lemma_len_subset(ints.to_set(), range);
    if n <= usize::MAX + 1 && forall|i: int| 0 <= i < n ==> #[trigger] shown.contains(i as usize) {
        assert forall|x: int| range.contains(x) implies ints.to_set().contains(x) by {
            assert(shown.contains(x as usize));
            let k = choose|k: int| 0 <= k < shown.len() && shown[k] == x as usize;
            assert(ints[k] == x);
        }
        vstd::set_lib::lemma_len_subset(range, ints.to_set());
    }
}

/// Being listed before carries over a place in between.
proof fn lemma_stands_before_carries(members: Seq<MemberSeen>, p: int, q: int, r: int)
    requires
        spec_stands_before(members, p, q),
        spec_stands_before(members, q, r),
    ensures
        spec_stands_before(members, p, r),
{
    lemma_rank_order(members[p], members[q], members[r]);
    lemma_rank_order(members[q], members[r], members[p]);
    lemma_rank_order(members[p], members[r], members[q]);
}

/// Two lists of the same places, each in the order of
/// `spec_stands_before`, are one list.
proof fn lemma_one_list(members: Seq<MemberSeen>, one: Seq<usize>, other: Seq<usize>)
    requires
        forall|j: int, k: int|
            0 <= j < k < one.len() ==> spec_stands_before(
                members,
                #[trigger] one[j] as int,
                #[trigger] one[k] as int,
            ),
        forall|j: int, k: int|
            0 <= j < k < other.len() ==> spec_stands_before(
                members,
                #[trigger] other[j] as int,
                #[trigger] other[k] as int,
            ),
        forall|place: usize|
            #![trigger one.contains(place)]
            #![trigger other.contains(place)]
            one.contains(place) <==> other.contains(place),
    ensures
        one == other,
    decreases one.len(),
{
    if one.len() == 0 {
        if other.len() > 0 {
            assert(other.contains(other[0]));
        }
    } else {
        assert(one.contains(one[0]));
        assert(other.contains(other[0]));
        let m = choose|m: int| 0 <= m < other.len() && other[m] == one[0];
        let n = choose|n: int| 0 <= n < one.len() && one[n] == other[0];
        if n > 0 {
            lemma_stands_before_is_strict(members, one[0] as int, one[n] as int);
        }
        let first = one[0];
        let rest = one.drop_first();
        let others = other.drop_first();
        assert forall|place: usize| #[trigger] rest.contains(place) <==> others.contains(place) by {
            if rest.contains(place) {
                let i = choose|i: int| 0 <= i < rest.len() && rest[i] == place;
                lemma_stands_before_is_strict(members, one[0] as int, one[i + 1] as int);
                assert(one.contains(place));
                let k = choose|k: int| 0 <= k < other.len() && other[k] == place;
                assert(others[k - 1] == place);
            }
            if others.contains(place) {
                let i = choose|i: int| 0 <= i < others.len() && others[i] == place;
                lemma_stands_before_is_strict(members, other[0] as int, other[i + 1] as int);
                assert(other.contains(place));
                let k = choose|k: int| 0 <= k < one.len() && one[k] == place;
                assert(rest[k - 1] == place);
            }
        }
        lemma_one_list(members, rest, others);
        assert(other =~= seq![first] + others);
    }
}

} // verus!
