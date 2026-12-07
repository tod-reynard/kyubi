// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The members view's list: which of a room's members it shows under a
//! filter, and in which order.
//!
//! Component 38 of [verification.md](../../../docs/verification.md),
//! properties MB-1 to MB-7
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
            proof {
                assert(name@.subrange(at as int, at + filter@.len())[k as int]
                    != filter@[k as int]);
            }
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

/// The list with the place `place` put in before the first place it is
/// listed before.
fn placed(members: &[MemberSeen], shown: &[usize], place: usize) -> (next: Vec<usize>)
    requires
        place < members@.len(),
        forall|k: int| 0 <= k < shown@.len() ==> (#[trigger] shown@[k]) < place,
        forall|j: int, k: int|
            0 <= j < k < shown@.len() ==> spec_stands_before(
                members@,
                #[trigger] shown@[j] as int,
                #[trigger] shown@[k] as int,
            ),
    ensures
        next@.len() == shown@.len() + 1,
        next@.contains(place),
        forall|k: int| 0 <= k < shown@.len() ==> next@.contains(#[trigger] shown@[k]),
        forall|k: int|
            0 <= k < next@.len() ==> (#[trigger] next@[k]) == place || shown@.contains(next@[k]),
        forall|j: int, k: int|
            0 <= j < k < next@.len() ==> spec_stands_before(
                members@,
                #[trigger] next@[j] as int,
                #[trigger] next@[k] as int,
            ),
{
    let mut next: Vec<usize> = Vec::new();
    let mut k: usize = 0;
    let mut put = false;
    let ghost mut at: int = 0;
    while k < shown.len()
        invariant
            k <= shown@.len(),
            place < members@.len(),
            forall|j: int| 0 <= j < shown@.len() ==> (#[trigger] shown@[j]) < place,
            !put ==> next@ == shown@.subrange(0, k as int),
            put ==> 0 <= at < k && next@ == shown@.subrange(0, at).push(place) + shown@.subrange(
                at,
                k as int,
            ),
            forall|j: int|
                0 <= j < (if put {
                    at
                } else {
                    k as int
                }) ==> !spec_ranks_before(
                    members@[place as int],
                    members@[(#[trigger] shown@[j]) as int],
                ),
            put ==> spec_ranks_before(members@[place as int], members@[shown@[at] as int]),
        decreases shown.len() - k,
    {
        if !put && ranks_before(&members[place], &members[shown[k]]) {
            proof {
                at = k as int;
            }
            next.push(place);
            put = true;
        }
        next.push(shown[k]);
        proof {
            if put {
                assert(next@ =~= shown@.subrange(0, at).push(place) + shown@.subrange(
                    at,
                    k as int + 1,
                ));
            } else {
                assert(next@ =~= shown@.subrange(0, k as int + 1));
            }
        }
        k += 1;
    }
    if !put {
        proof {
            at = shown@.len() as int;
        }
        next.push(place);
    }
    proof {
        assert(next@ =~= shown@.subrange(0, at).push(place) + shown@.subrange(
            at,
            shown@.len() as int,
        ));
        lemma_placed(members@, shown@, place, at, next@);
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
    let mut shown: Vec<usize> = Vec::new();
    let mut place: usize = 0;
    while place < members.len()
        invariant
            place <= members@.len(),
            forall|k: int|
                0 <= k < shown@.len() ==> (#[trigger] shown@[k]) < place && spec_matches(
                    members@[shown@[k] as int].name@,
                    filter@,
                ),
            forall|i: int|
                0 <= i < place && spec_matches((#[trigger] members@[i]).name@, filter@)
                    ==> shown@.contains(i as usize),
            forall|j: int, k: int|
                0 <= j < k < shown@.len() ==> spec_stands_before(
                    members@,
                    #[trigger] shown@[j] as int,
                    #[trigger] shown@[k] as int,
                ),
            shown@.len() <= place,
            filter@.len() == 0 ==> shown@.len() == place,
        decreases members.len() - place,
    {
        proof {
            if filter@.len() == 0 {
                lemma_the_empty_filter_matches(members@[place as int].name@, filter@);
            }
        }
        if matches(members[place].name.as_slice(), filter) {
            shown = placed(members, shown.as_slice(), place);
        }
        place += 1;
    }
    proof {
        lemma_in_order_once(members@, shown@);
    }
    shown
}

/// MB-1. The filter keeps exactly the members it matches: a member's place
/// is in the list exactly when the filter's text stands somewhere in the
/// member's name. The empty filter matches every name, and the empty name,
/// which is a member without a name, matches the empty filter alone.
pub proof fn lemma_mb1_the_filter_keeps_exactly_its_matches(
    members: Seq<MemberSeen>,
    filter: Seq<u32>,
    shown: Seq<usize>,
    i: int,
)
    requires
        spec_shown(members, filter, shown),
        0 <= i < members.len(),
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
    // A place is a `usize`: the first clause is proved for the places a
    // `usize` holds. For a place past `usize::MAX`, `i as usize` names
    // another member, and the clause does not follow: TODO.md, "A length
    // bound for MB-1, MB-2 and KT-17".
    if i <= usize::MAX && shown.contains(i as usize) {
        let k = choose|k: int| 0 <= k < shown.len() && shown[k] == i as usize;
        assert(spec_matches(members[shown[k] as int].name@, filter));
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
pub proof fn lemma_mb2_the_list_is_a_permutation_of_what_the_filter_keeps(
    members: Seq<MemberSeen>,
    filter: Seq<u32>,
    shown: Seq<usize>,
)
    requires
        spec_shown(members, filter, shown),
    ensures
        shown.no_duplicates(),
        forall|k: int| 0 <= k < shown.len() ==> (#[trigger] shown[k]) < members.len(),
        shown.len() <= members.len(),
        filter.len() == 0 ==> shown.len() == members.len() && forall|i: int|
            0 <= i < members.len() ==> #[trigger] shown.contains(i as usize),
{
    // Distinct places number at most `usize::MAX + 1`, so the length under
    // the empty filter is proved for at most that many members: TODO.md, "A
    // length bound for MB-1, MB-2 and KT-17".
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
        assert(spec_matches(members[place as int].name@, filter));
    }
    assert forall|place: usize| #[trigger] other.contains(place) implies one.contains(place) by {
        let k = choose|k: int| 0 <= k < other.len() && other[k] == place;
        assert(spec_matches(members[place as int].name@, filter));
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
    assert(all.contains(one));
    assert(all.contains(two));
    let a = choose|a: int| 0 <= a < all.len() && all[a] == one;
    let b = choose|b: int| 0 <= b < all.len() && all[b] == two;
    if b < a {
        assert(spec_stands_before(members, all[b] as int, all[a] as int));
        lemma_stands_before_is_strict(members, two as int, one as int);
    }
    assert(a < b);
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
    } else if at == a.len() && at == b.len() {
        assert(a =~= b);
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
    if a.len() == 0 && b.len() == 0 {
        assert(a =~= b);
    }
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
    lemma_named_order(a.name@, a.name@, a.name@);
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
        0 <= i < ints.len() && 0 <= j < ints.len() && i != j implies ints[i] != ints[j] by {
        assert(shown[i] != shown[j]);
    }
    ints.unique_seq_to_set();
    vstd::set_lib::lemma_int_range(0, n);
    let range = vstd::set_lib::set_int_range(0, n);
    assert forall|x: int| ints.to_set().contains(x) implies range.contains(x) by {
        assert(ints.contains(x));
        let k = choose|k: int| 0 <= k < ints.len() && ints[k] == x;
        assert(shown[k] < n);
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

/// The list with a place put in before the first place it is listed
/// before: each place listed before every later one, the new place among
/// them and nothing else new.
proof fn lemma_placed(
    members: Seq<MemberSeen>,
    shown: Seq<usize>,
    place: usize,
    at: int,
    next: Seq<usize>,
)
    requires
        place < members.len(),
        forall|k: int| 0 <= k < shown.len() ==> (#[trigger] shown[k]) < place,
        forall|j: int, k: int|
            0 <= j < k < shown.len() ==> spec_stands_before(
                members,
                #[trigger] shown[j] as int,
                #[trigger] shown[k] as int,
            ),
        0 <= at <= shown.len(),
        next == shown.subrange(0, at).push(place) + shown.subrange(at, shown.len() as int),
        forall|j: int|
            0 <= j < at ==> !spec_ranks_before(
                members[place as int],
                members[(#[trigger] shown[j]) as int],
            ),
        at < shown.len() ==> spec_ranks_before(members[place as int], members[shown[at] as int]),
    ensures
        next.len() == shown.len() + 1,
        next.contains(place),
        forall|k: int| 0 <= k < shown.len() ==> next.contains(#[trigger] shown[k]),
        forall|k: int|
            0 <= k < next.len() ==> (#[trigger] next[k]) == place || shown.contains(next[k]),
        forall|j: int, k: int|
            0 <= j < k < next.len() ==> spec_stands_before(
                members,
                #[trigger] next[j] as int,
                #[trigger] next[k] as int,
            ),
{
    assert forall|k: int| 0 <= k < at implies #[trigger] next[k] == shown[k] by {}
    assert(next[at] == place);
    assert forall|k: int| at < k < next.len() implies #[trigger] next[k] == shown[k - 1] by {}
    assert forall|k: int| 0 <= k < shown.len() implies next.contains(#[trigger] shown[k]) by {
        if k < at {
            assert(next[k] == shown[k]);
        } else {
            assert(next[k + 1] == shown[k]);
        }
    }
    assert forall|k: int| 0 <= k < next.len() implies (#[trigger] next[k]) == place
        || shown.contains(next[k]) by {
        if k < at {
            assert(next[k] == shown[k]);
        } else if k > at {
            assert(next[k] == shown[k - 1]);
        }
    }
    let new = members[place as int];
    assert forall|j: int, k: int| 0 <= j < k < next.len() implies spec_stands_before(
        members,
        #[trigger] next[j] as int,
        #[trigger] next[k] as int,
    ) by {
        if k < at {
            assert(next[j] == shown[j] && next[k] == shown[k]);
        } else if k == at {
            assert(next[j] == shown[j]);
        } else if j < at {
            assert(next[j] == shown[j] && next[k] == shown[k - 1]);
        } else if j == at {
            assert(next[k] == shown[k - 1]);
            if k - 1 > at {
                let first = members[shown[at] as int];
                let later = members[shown[k - 1] as int];
                assert(spec_stands_before(members, shown[at] as int, shown[k - 1] as int));
                lemma_stands_before_is_strict(members, shown[at] as int, shown[k - 1] as int);
                lemma_rank_order(new, first, later);
                lemma_rank_order(first, later, new);
            }
        } else {
            assert(next[j] == shown[j - 1] && next[k] == shown[k - 1]);
        }
    }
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
        assert(one =~= other);
    } else {
        assert(one.contains(one[0]));
        assert(other.len() > 0);
        assert(other.contains(other[0]));
        let m = choose|m: int| 0 <= m < other.len() && other[m] == one[0];
        let n = choose|n: int| 0 <= n < one.len() && one[n] == other[0];
        if m > 0 {
            lemma_stands_before_is_strict(members, other[0] as int, other[m] as int);
        }
        if n > 0 {
            lemma_stands_before_is_strict(members, one[0] as int, one[n] as int);
        }
        assert(one[0] == other[0]);
        let first = one[0];
        let rest = one.drop_first();
        let others = other.drop_first();
        assert forall|place: usize| #[trigger] rest.contains(place) <==> others.contains(place) by {
            if rest.contains(place) {
                let i = choose|i: int| 0 <= i < rest.len() && rest[i] == place;
                lemma_stands_before_is_strict(members, one[0] as int, one[i + 1] as int);
                assert(one.contains(place));
                let k = choose|k: int| 0 <= k < other.len() && other[k] == place;
                assert(k != 0);
                assert(others[k - 1] == place);
            }
            if others.contains(place) {
                let i = choose|i: int| 0 <= i < others.len() && others[i] == place;
                lemma_stands_before_is_strict(members, other[0] as int, other[i + 1] as int);
                assert(other.contains(place));
                let k = choose|k: int| 0 <= k < one.len() && one[k] == place;
                assert(k != 0);
                assert(rest[k - 1] == place);
            }
        }
        lemma_one_list(members, rest, others);
        assert(one =~= seq![first] + rest);
        assert(other =~= seq![first] + others);
    }
}

} // verus!
