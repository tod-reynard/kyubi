// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The resolver's properties over the fold: precedence (SR-1), scope
//! non-interference (SR-2), tighten-only (SR-3), policy dominance (SR-4),
//! what `inspect` records (SR-8), storage-order independence (SR-9),
//! untrusted layers never loosen (SR-11), profile locality (SR-12), derived
//! trust (SR-13), permission (SR-14), non-empty scopes (SR-21), depths
//! (SR-25) and, in values, where an edit goes (SR-27).
//!
//! "Two stacks differ only in layers of a kind" is written with [`keep`]:
//! the two stacks are equal once the layers of that kind are dropped.
#[cfg(verus_only)]
use super::chain::ChainModel;
#[cfg(verus_only)]
use super::edit::{EditModel, lemma_sr5_set_gives_the_value, spec_edit, spec_edit_block};
#[cfg(verus_only)]
use super::fold::{
    Placed, Role, Step, StepKind, Trace, VState, active_role, contribution, defines,
    effective_merge, initial, lemma_steps_concat, lemma_steps_push, lemma_trace_is_the_fold,
    lemma_vfold_push, locked, meet_gives, spec_report, spec_reports, spec_resolve, spec_role,
    step_kind, steps, trace, tstep, value_at, vfold, vstep,
};
#[cfg(verus_only)]
use super::layer::{
    CondSet, Facts, Ignored, JoinRule, LayerKey, LayerModel, MetaModel, Permit, Scope, Source,
    applies, in_scopes, key_rank, lemma_key_rank_is_injective, lemma_sr7_scope_major,
    lemma_sr7_sources_apply_in_order, narrower, permitted, same_value, scope_rank, source_rank,
    spec_permits, system_alone,
};
#[cfg(verus_only)]
use super::order::{
    SafeOrder, at_least_as_safe, lemma_meet_is_lower_bound, lemma_meet_is_monotone,
    lemma_safe_reflexive, lemma_safe_transitive, lemma_subset_meet_keeps_empty,
    lemma_union_members, meet,
};
#[cfg(verus_only)]
use super::seqs::{keep, lemma_keep_contains, lemma_keep_push};
#[cfg(verus_only)]
use super::stack::{
    StackError, bound, first_error, holds, is_stack_of, pin_confirmed, pin_table, pins_match,
    policy_block, repeats_key, shares_key, some_policy_block, some_repeats, some_stray_depth,
    some_stray_policy, some_unbound, spec_trusted, stray_depth, stray_policy, strictly_ordered,
    trust_derived, well_formed,
};
#[cfg(verus_only)]
use super::value::{ValueModel, index_of, is_empty_set, is_in, list_inter, same_members};
#[cfg(verus_only)]
use crate::keys::System;
use vstd::prelude::*;

verus! {

/// SR-2. The layers that are not narrower than a max scope.
pub open spec fn not_narrower(max: Scope) -> spec_fn(Placed) -> bool {
    |p: Placed| !narrower(p.layer.key.scope, max)
}

/// SR-2. The layers no room and no panel has a part in, and that are not
/// narrower than a max scope: plain values, and the blocks that ask for the
/// operating system alone (D530).
pub open spec fn roomless_and_not_narrower(max: Scope) -> spec_fn(Placed) -> bool {
    |p: Placed|
        (p.layer.key.condition is None || system_alone(p.layer.key.condition->0)) && !narrower(
            p.layer.key.scope,
            max,
        )
}

/// SR-12. The layers of the profile chain.
pub open spec fn is_profile() -> spec_fn(Placed) -> bool {
    |p: Placed| p.layer.key.scope is Profile
}

/// SR-12. The layers outside the profile chain.
pub open spec fn not_profile() -> spec_fn(Placed) -> bool {
    |p: Placed| !(p.layer.key.scope is Profile)
}

/// The layers of scopes below `profile`.
pub open spec fn below_profile() -> spec_fn(Placed) -> bool {
    |p: Placed| scope_rank(p.layer.key.scope) < scope_rank(Scope::Profile)
}

/// The layers of scopes above `profile`.
pub open spec fn above_profile() -> spec_fn(Placed) -> bool {
    |p: Placed| scope_rank(p.layer.key.scope) > scope_rank(Scope::Profile)
}

/// SR-3. The meet of a value with the value of every step, in order.
pub open spec fn meet_all(order: SafeOrder, start: ValueModel, st: Seq<Step>) -> ValueModel
    decreases st.len(),
{
    if st.len() == 0 {
        start
    } else {
        meet(order, meet_all(order, start, st.drop_last()), st.last().value)
    }
}

/// SR-11. What the fold over a stack and the fold over the same stack
/// without some untrusted layers keep between them: the first result is at
/// least as safe, and it is anchored whenever the second is.
pub open spec fn never_looser(order: SafeOrder, with: VState, without: VState) -> bool {
    at_least_as_safe(order, with.acc, without.acc) && (without.anchored ==> with.anchored)
}

/// SR-9. Whether `b` lists layers of `a` by the positions `from`, each
/// position once.
pub open spec fn rearranged(a: Seq<LayerModel>, b: Seq<LayerModel>, from: Seq<int>) -> bool {
    &&& from.len() == b.len()
    &&& forall|i: int| 0 <= i < b.len() ==> 0 <= #[trigger] from[i] < a.len() && b[i] == a[from[i]]
    &&& forall|i: int, j: int|
        #![trigger from[i], from[j]]
        0 <= i < j < b.len() ==> from[i] != from[j]
}

/// Layers that contribute nothing to a key can be dropped from a stack.
proof fn lemma_silent_layers_drop(
    s: Seq<Placed>,
    pred: spec_fn(Placed) -> bool,
    key: Seq<char>,
    meta: MetaModel,
    facts: Facts,
)
    requires
        forall|i: int|
            0 <= i < s.len() && !pred(#[trigger] s[i]) ==> contribution(
                s[i],
                key,
                meta,
                facts,
            ) is None,
    ensures
        steps(keep(s, pred), key, meta, facts) == steps(s, key, meta, facts),
    decreases s.len(),
{
    if s.len() > 0 {
        let t = s.drop_last();
        assert forall|i: int| 0 <= i < t.len() && !pred(#[trigger] t[i]) implies contribution(
            t[i],
            key,
            meta,
            facts,
        ) is None by {
            assert(t[i] == s[i]);
        }
        lemma_silent_layers_drop(t, pred, key, meta, facts);
        assert(s.last() == s[s.len() - 1]);
        if pred(s.last()) {
            lemma_steps_push(keep(t, pred), s.last(), key, meta, facts);
        }
    }
}

/// Two stacks whose layers contribute the same, position by position, have
/// the same steps.
pub(super) proof fn lemma_steps_agree(
    a: Seq<Placed>,
    key_a: Seq<char>,
    facts_a: Facts,
    b: Seq<Placed>,
    key_b: Seq<char>,
    facts_b: Facts,
    meta: MetaModel,
)
    requires
        a.len() == b.len(),
        forall|i: int|
            0 <= i < a.len() ==> contribution(#[trigger] a[i], key_a, meta, facts_a)
                == contribution(b[i], key_b, meta, facts_b),
    ensures
        steps(a, key_a, meta, facts_a) == steps(b, key_b, meta, facts_b),
    decreases a.len(),
{
    if a.len() > 0 {
        let ta = a.drop_last();
        let tb = b.drop_last();
        assert forall|i: int| 0 <= i < ta.len() implies contribution(
            #[trigger] ta[i],
            key_a,
            meta,
            facts_a,
        ) == contribution(tb[i], key_b, meta, facts_b) by {
            assert(ta[i] == a[i]);
            assert(tb[i] == b[i]);
        }
        lemma_steps_agree(ta, key_a, facts_a, tb, key_b, facts_b, meta);
        assert(a.last() == a[a.len() - 1]);
        assert(b.last() == b[b.len() - 1]);
    }
}

/// The layers after the last one that contributes can be dropped.
proof fn lemma_silent_tail_drops(
    s: Seq<Placed>,
    n: int,
    key: Seq<char>,
    meta: MetaModel,
    facts: Facts,
)
    requires
        0 <= n <= s.len(),
        forall|i: int| n <= i < s.len() ==> contribution(#[trigger] s[i], key, meta, facts) is None,
    ensures
        steps(s, key, meta, facts) == steps(s.take(n), key, meta, facts),
    decreases s.len() - n,
{
    if n == s.len() {
        assert(s.take(n) =~= s);
    } else {
        let t = s.drop_last();
        assert forall|i: int| n <= i < t.len() implies contribution(
            #[trigger] t[i],
            key,
            meta,
            facts,
        ) is None by {
            assert(t[i] == s[i]);
        }
        lemma_silent_tail_drops(t, n, key, meta, facts);
        assert(s.last() == s[s.len() - 1]);
        assert(t.take(n) =~= s.take(n));
    }
}

/// Every layer `keep` leaves satisfies the predicate.
proof fn lemma_kept_layers_satisfy(s: Seq<Placed>, pred: spec_fn(Placed) -> bool)
    ensures
        forall|i: int| 0 <= i < keep(s, pred).len() ==> pred(#[trigger] keep(s, pred)[i]),
{
    let k = keep(s, pred);
    assert forall|i: int| 0 <= i < k.len() implies pred(#[trigger] k[i]) by {
        assert(k.contains(k[i]));
        lemma_keep_contains(s, pred, k[i]);
    }
}

/// Keeping by a narrower predicate after a wider one is keeping by the
/// narrower one.
proof fn lemma_keep_twice(
    s: Seq<Placed>,
    wide: spec_fn(Placed) -> bool,
    narrow: spec_fn(Placed) -> bool,
)
    requires
        forall|i: int| 0 <= i < s.len() && narrow(#[trigger] s[i]) ==> wide(s[i]),
    ensures
        keep(keep(s, wide), narrow) == keep(s, narrow),
    decreases s.len(),
{
    if s.len() > 0 {
        let t = s.drop_last();
        assert forall|i: int| 0 <= i < t.len() && narrow(#[trigger] t[i]) implies wide(t[i]) by {
            assert(t[i] == s[i]);
        }
        lemma_keep_twice(t, wide, narrow);
        assert(s.last() == s[s.len() - 1]);
        if wide(s.last()) {
            lemma_keep_push(keep(t, wide), narrow, s.last());
        }
    }
}

/// `keep` leaves nothing when no element satisfies the predicate.
proof fn lemma_keep_none(s: Seq<Placed>, pred: spec_fn(Placed) -> bool)
    requires
        forall|i: int| 0 <= i < s.len() ==> !pred(#[trigger] s[i]),
    ensures
        keep(s, pred) == Seq::<Placed>::empty(),
    decreases s.len(),
{
    if s.len() > 0 {
        let t = s.drop_last();
        assert forall|i: int| 0 <= i < t.len() implies !pred(#[trigger] t[i]) by {
            assert(t[i] == s[i]);
        }
        lemma_keep_none(t, pred);
        assert(s.last() == s[s.len() - 1]);
    }
}

/// A layer that applies later is of the same scope or a higher one.
proof fn lemma_later_layers_have_no_lower_scope(a: LayerKey, b: LayerKey)
    requires
        key_rank(a) < key_rank(b),
    ensures
        scope_rank(a.scope) <= scope_rank(b.scope),
{
    if scope_rank(b.scope) < scope_rank(a.scope) {
        lemma_sr7_scope_major(b, a);
    }
}

/// A sorted stack is its layers below the profile scope, then its profile
/// layers, then its layers above.
proof fn lemma_profile_layers_are_one_block(s: Seq<Placed>)
    requires
        strictly_ordered(s),
    ensures
        s == keep(s, below_profile()) + keep(s, is_profile()) + keep(s, above_profile()),
    decreases s.len(),
{
    let low = keep(s, below_profile());
    let mid = keep(s, is_profile());
    let high = keep(s, above_profile());
    if s.len() == 0 {
        assert(s =~= low + mid + high);
    } else {
        let t = s.drop_last();
        let last = s.last();
        assert forall|i: int, j: int| #![trigger t[i], t[j]] 0 <= i < j < t.len() implies key_rank(
            t[i].layer.key,
        ) < key_rank(t[j].layer.key) by {
            assert(t[i] == s[i] && t[j] == s[j]);
        }
        lemma_profile_layers_are_one_block(t);
        let tl = keep(t, below_profile());
        let tm = keep(t, is_profile());
        let th = keep(t, above_profile());
        assert forall|i: int| 0 <= i < t.len() implies scope_rank((#[trigger] t[i]).layer.key.scope)
            <= scope_rank(last.layer.key.scope) by {
            assert(t[i] == s[i]);
            assert(last == s[s.len() - 1]);
            lemma_later_layers_have_no_lower_scope(t[i].layer.key, last.layer.key);
        }
        assert(s =~= t.push(last));
        assert(t == tl + tm + th);
        if above_profile()(last) {
            assert(low == tl);
            assert(mid == tm);
            assert(high == th.push(last));
            assert((tl + tm + th).push(last) =~= tl + tm + th.push(last));
        } else if is_profile()(last) {
            lemma_keep_none(t, above_profile());
            assert(low == tl);
            assert(mid == tm.push(last));
            assert(high == th);
            assert((tl + tm + th).push(last) =~= tl + tm.push(last) + th);
        } else {
            lemma_keep_none(t, above_profile());
            lemma_keep_none(t, is_profile());
            assert(low == tl.push(last));
            assert(mid == tm);
            assert(high == th);
            assert((tl + tm + th).push(last) =~= tl.push(last) + tm + th);
        }
    }
}

/// SR-4. The fold is locked exactly when one of its steps is a policy
/// layer's.
proof fn lemma_locked_means_a_policy_step(meta: MetaModel, st: Seq<Step>)
    ensures
        vfold(meta, st).locked <==> exists|j: int| 0 <= j < st.len() && (#[trigger] st[j]).policy,
    decreases st.len(),
{
    if st.len() > 0 {
        let t = st.drop_last();
        lemma_locked_means_a_policy_step(meta, t);
        if exists|j: int| 0 <= j < t.len() && (#[trigger] t[j]).policy {
            let j = choose|j: int| 0 <= j < t.len() && (#[trigger] t[j]).policy;
            assert(st[j].policy);
        }
        if exists|j: int| 0 <= j < st.len() && (#[trigger] st[j]).policy {
            let j = choose|j: int| 0 <= j < st.len() && (#[trigger] st[j]).policy;
            if j < t.len() {
                assert(t[j].policy);
            }
        }
        if st.last().policy {
            assert(st[st.len() - 1].policy);
        }
    }
}

/// Every step of a stack is the contribution of one of its layers.
proof fn lemma_steps_come_from_layers(s: Seq<Placed>, key: Seq<char>, meta: MetaModel, facts: Facts)
    ensures
        forall|j: int|
            0 <= j < steps(s, key, meta, facts).len() ==> exists|i: int|
                0 <= i < s.len() && contribution(#[trigger] s[i], key, meta, facts) == Some(
                    #[trigger] steps(s, key, meta, facts)[j],
                ),
        forall|i: int|
            0 <= i < s.len() && contribution(#[trigger] s[i], key, meta, facts) is Some ==> steps(
                s,
                key,
                meta,
                facts,
            ).contains(contribution(s[i], key, meta, facts)->0),
    decreases s.len(),
{
    let st = steps(s, key, meta, facts);
    if s.len() > 0 {
        let t = s.drop_last();
        let rest = steps(t, key, meta, facts);
        lemma_steps_come_from_layers(t, key, meta, facts);
        assert(s.last() == s[s.len() - 1]);
        assert forall|j: int| 0 <= j < st.len() implies exists|i: int|
            0 <= i < s.len() && contribution(#[trigger] s[i], key, meta, facts) == Some(
                #[trigger] st[j],
            ) by {
            if j < rest.len() {
                let i = choose|i: int|
                    0 <= i < t.len() && contribution(#[trigger] t[i], key, meta, facts) == Some(
                        rest[j],
                    );
                assert(t[i] == s[i]);
                assert(contribution(s[i], key, meta, facts) == Some(st[j]));
            } else {
                assert(contribution(s[s.len() - 1], key, meta, facts) == Some(st[j]));
            }
        }
        assert forall|i: int|
            0 <= i < s.len() && contribution(
                #[trigger] s[i],
                key,
                meta,
                facts,
            ) is Some implies st.contains(contribution(s[i], key, meta, facts)->0) by {
            let step = contribution(s[i], key, meta, facts)->0;
            if i < t.len() {
                assert(t[i] == s[i]);
                assert(rest.contains(step));
                let j = choose|j: int| 0 <= j < rest.len() && rest[j] == step;
                assert(st[j] == step);
            } else {
                assert(st[st.len() - 1] == step);
            }
        }
    }
}

/// SR-1. Precedence, when no layer sets the key: a setting no permitted
/// layer that applies defines resolves to its default.
pub proof fn lemma_sr1_default_when_no_layer_sets_the_key(
    s: Seq<Placed>,
    key: Seq<char>,
    meta: MetaModel,
    facts: Facts,
)
    requires
        forall|i: int| 0 <= i < s.len() ==> contribution(#[trigger] s[i], key, meta, facts) is None,
    ensures
        spec_resolve(s, key, meta, facts).value == meta.default,
        !spec_resolve(s, key, meta, facts).locked,
{
    lemma_silent_tail_drops(s, 0, key, meta, facts);
    assert(s.take(0) =~= Seq::<Placed>::empty());
}

/// SR-1. Precedence for `replace`: when a permitted layer that applies
/// defines the key, the result is the value of the highest such layer. It
/// holds for a setting that is not security-ordered, and for a
/// security-ordered one when every layer that contributes is trusted.
pub proof fn lemma_sr1_replace_takes_the_highest_layer(
    s: Seq<Placed>,
    key: Seq<char>,
    meta: MetaModel,
    facts: Facts,
    top: int,
)
    requires
        meta.merge is Replace,
        0 <= top < s.len(),
        contribution(s[top], key, meta, facts) is Some,
        forall|i: int|
            top < i < s.len() ==> contribution(#[trigger] s[i], key, meta, facts) is None,
        meta.order is None || s[top].trusted,
    ensures
        spec_resolve(s, key, meta, facts).value == value_at(s[top], key),
{
    lemma_silent_tail_drops(s, top + 1, key, meta, facts);
    let head = s.take(top + 1);
    assert(head.drop_last() =~= s.take(top));
    assert(head.last() == s[top]);
    let step = contribution(s[top], key, meta, facts)->0;
    lemma_vfold_push(meta, steps(s.take(top), key, meta, facts), step);
}

/// SR-1. Precedence for `union`: for a setting that is not security-ordered
/// and that no policy layer pins, with a set as its default and as every
/// contributed value, the result is the union of the default's set and every
/// permitted layer's set.
pub proof fn lemma_sr1_union_is_the_union_of_every_layer(
    s: Seq<Placed>,
    key: Seq<char>,
    meta: MetaModel,
    facts: Facts,
)
    requires
        meta.merge is Union,
        meta.order is None,
        meta.default is List,
        forall|i: int|
            0 <= i < s.len() && contribution(#[trigger] s[i], key, meta, facts) is Some
                ==> value_at(s[i], key) is List && !(s[i].layer.key.scope is Policy),
    ensures
        spec_resolve(s, key, meta, facts).value is List,
        forall|e: ValueModel| #[trigger]
            spec_resolve(s, key, meta, facts).value->List_0.contains(e)
                <==> meta.default->List_0.contains(e) || exists|i: int|
                0 <= i < s.len() && contribution(#[trigger] s[i], key, meta, facts) is Some
                    && value_at(s[i], key)->List_0.contains(e),
    decreases s.len(),
{
    let result = spec_resolve(s, key, meta, facts).value;
    if s.len() > 0 {
        let t = s.drop_last();
        let last = s.last();
        assert(last == s[s.len() - 1]);
        assert forall|i: int|
            0 <= i < t.len() && contribution(
                #[trigger] t[i],
                key,
                meta,
                facts,
            ) is Some implies value_at(t[i], key) is List && !(t[i].layer.key.scope is Policy) by {
            assert(t[i] == s[i]);
        }
        lemma_sr1_union_is_the_union_of_every_layer(t, key, meta, facts);
        let before = spec_resolve(t, key, meta, facts).value;
        match contribution(last, key, meta, facts) {
            Some(step) => {
                lemma_vfold_push(meta, steps(t, key, meta, facts), step);
                lemma_union_members(before->List_0, step.value->List_0);
                assert forall|e: ValueModel| #[trigger]
                    result->List_0.contains(e) <==> meta.default->List_0.contains(e) || exists|
                        i: int,
                    |
                        0 <= i < s.len() && contribution(#[trigger] s[i], key, meta, facts) is Some
                            && value_at(s[i], key)->List_0.contains(e) by {
                    if before->List_0.contains(e) && !meta.default->List_0.contains(e) {
                        let i = choose|i: int|
                            0 <= i < t.len() && contribution(
                                #[trigger] t[i],
                                key,
                                meta,
                                facts,
                            ) is Some && value_at(t[i], key)->List_0.contains(e);
                        assert(t[i] == s[i]);
                    }
                    if exists|i: int|
                        0 <= i < s.len() && contribution(#[trigger] s[i], key, meta, facts) is Some
                            && value_at(s[i], key)->List_0.contains(e) {
                        let i = choose|i: int|
                            0 <= i < s.len() && contribution(
                                #[trigger] s[i],
                                key,
                                meta,
                                facts,
                            ) is Some && value_at(s[i], key)->List_0.contains(e);
                        if i < t.len() {
                            assert(t[i] == s[i]);
                        }
                    }
                }
            },
            None => {
                assert forall|e: ValueModel| #[trigger]
                    result->List_0.contains(e) <==> meta.default->List_0.contains(e) || exists|
                        i: int,
                    |
                        0 <= i < s.len() && contribution(#[trigger] s[i], key, meta, facts) is Some
                            && value_at(s[i], key)->List_0.contains(e) by {
                    if before->List_0.contains(e) && !meta.default->List_0.contains(e) {
                        let i = choose|i: int|
                            0 <= i < t.len() && contribution(
                                #[trigger] t[i],
                                key,
                                meta,
                                facts,
                            ) is Some && value_at(t[i], key)->List_0.contains(e);
                        assert(t[i] == s[i]);
                    }
                    if exists|i: int|
                        0 <= i < s.len() && contribution(#[trigger] s[i], key, meta, facts) is Some
                            && value_at(s[i], key)->List_0.contains(e) {
                        let i = choose|i: int|
                            0 <= i < s.len() && contribution(
                                #[trigger] s[i],
                                key,
                                meta,
                                facts,
                            ) is Some && value_at(s[i], key)->List_0.contains(e);
                        assert(t[i] == s[i]);
                    }
                }
            },
        }
    }
}

/// SR-2. Scope non-interference, the key security property: for a setting
/// with max scope `s`, two stacks that differ only in layers narrower than
/// `s` resolve to the same value.
pub proof fn lemma_sr2_scope_non_interference(
    a: Seq<Placed>,
    b: Seq<Placed>,
    key: Seq<char>,
    meta: MetaModel,
    facts: Facts,
)
    requires
        keep(a, not_narrower(meta.max_scope)) == keep(b, not_narrower(meta.max_scope)),
    ensures
        spec_resolve(a, key, meta, facts) == spec_resolve(b, key, meta, facts),
{
    lemma_silent_layers_drop(a, not_narrower(meta.max_scope), key, meta, facts);
    lemma_silent_layers_drop(b, not_narrower(meta.max_scope), key, meta, facts);
}

/// SR-2. When the max scope is broader than `room`, two stacks that differ
/// only in condition blocks, in layers narrower than the max scope, or in
/// the context's condition facts resolve to the same value, because no block
/// may set such a setting. Since D530 the blocks that ask for the operating
/// system alone may, so the two stacks hold the same ones, and the two
/// contexts are of one system; every other fact and every other block may
/// differ. So nothing in a room's state, its space chain or the condition
/// blocks it makes hold can change an `application` or `account` setting.
pub proof fn lemma_sr2_blocks_and_facts_cannot_reach_broader_settings(
    a: Seq<Placed>,
    facts_a: Facts,
    b: Seq<Placed>,
    facts_b: Facts,
    key: Seq<char>,
    meta: MetaModel,
)
    requires
        !(meta.max_scope is Room),
        facts_a.os == facts_b.os,
        keep(a, roomless_and_not_narrower(meta.max_scope)) == keep(
            b,
            roomless_and_not_narrower(meta.max_scope),
        ),
    ensures
        spec_resolve(a, key, meta, facts_a) == spec_resolve(b, key, meta, facts_b),
{
    let pred = roomless_and_not_narrower(meta.max_scope);
    lemma_silent_layers_drop(a, pred, key, meta, facts_a);
    lemma_silent_layers_drop(b, pred, key, meta, facts_b);
    let kept = keep(a, pred);
    lemma_kept_layers_satisfy(a, pred);
    lemma_steps_agree(kept, key, facts_a, kept, key, facts_b, meta);
}

/// SR-2. In particular: for a setting whose max scope is `application`,
/// `profile` or `account`, every space layer and every room layer is
/// narrower than the max scope, so none of them sets it.
pub proof fn lemma_sr2_space_and_room_layers_are_narrower(meta: MetaModel, p: Placed)
    requires
        meta.max_scope is Application || meta.max_scope is Profile || meta.max_scope is Account,
        p.layer.key.scope is Space || p.layer.key.scope is Room,
    ensures
        !roomless_and_not_narrower(meta.max_scope)(p),
        !not_narrower(meta.max_scope)(p),
{
}

/// The fold of a `tighten-only` setting that no policy layer pins.
proof fn lemma_tighten_only_fold(meta: MetaModel, st: Seq<Step>)
    requires
        meta.merge is TightenOnly,
        meta.order is Some,
        forall|j: int| 0 <= j < st.len() ==> !(#[trigger] st[j]).policy,
    ensures
        vfold(meta, st).anchored == (st.len() > 0),
        st.len() == 0 ==> vfold(meta, st).acc == meta.default,
        st.len() > 0 && st[0].trusted ==> vfold(meta, st).acc == meet_all(
            meta.order->0,
            st[0].value,
            st.skip(1),
        ),
        st.len() > 0 && !st[0].trusted ==> vfold(meta, st).acc == meet_all(
            meta.order->0,
            meta.default,
            st,
        ) && at_least_as_safe(meta.order->0, vfold(meta, st).acc, meta.default),
        forall|j: int|
            0 <= j < st.len() ==> at_least_as_safe(
                meta.order->0,
                vfold(meta, st).acc,
                (#[trigger] st[j]).value,
            ),
    decreases st.len(),
{
    let order = meta.order->0;
    if st.len() > 0 {
        let t = st.drop_last();
        let last = st.last();
        assert(last == st[st.len() - 1]);
        assert forall|j: int| 0 <= j < t.len() implies !(#[trigger] t[j]).policy by {
            assert(t[j] == st[j]);
        }
        lemma_tighten_only_fold(meta, t);
        let before = vfold(meta, t).acc;
        let after = vfold(meta, st).acc;
        if t.len() == 0 {
            if last.trusted {
                assert(st.skip(1) =~= Seq::<Step>::empty());
                lemma_safe_reflexive(order, after);
            } else {
                assert(st.drop_last() =~= Seq::<Step>::empty());
                lemma_meet_is_lower_bound(order, meta.default, last.value);
            }
        } else {
            assert(st[0] == t[0]);
            lemma_meet_is_lower_bound(order, before, last.value);
            if st[0].trusted {
                assert(st.skip(1).drop_last() =~= t.skip(1));
                assert(st.skip(1).last() == last);
            } else {
                lemma_safe_transitive(order, after, before, meta.default);
            }
            assert forall|j: int| 0 <= j < st.len() implies at_least_as_safe(
                order,
                after,
                (#[trigger] st[j]).value,
            ) by {
                if j < t.len() {
                    assert(t[j] == st[j]);
                    lemma_safe_transitive(order, after, before, t[j].value);
                }
            }
        }
    }
}

/// SR-3. Tighten-only. For a `tighten-only` setting that no policy layer
/// pins, the first step is the anchor: the first permitted layer that
/// defines the key. If the anchor is trusted, the result is the meet of its
/// value and the value of every later permitted layer; the anchor may be
/// less safe than the default. If the anchor is untrusted, the result is the
/// meet of the default and every permitted layer's value, so it is also at
/// least as safe as the default. Either way the result is at least as safe
/// as the value of every permitted layer from the anchor on.
pub proof fn lemma_sr3_tighten_only(s: Seq<Placed>, key: Seq<char>, meta: MetaModel, facts: Facts)
    requires
        meta.merge is TightenOnly,
        meta.order is Some,
        !spec_resolve(s, key, meta, facts).locked,
    ensures
        ({
            let st = steps(s, key, meta, facts);
            let order = meta.order->0;
            let result = spec_resolve(s, key, meta, facts).value;
            &&& st.len() == 0 ==> result == meta.default
            &&& st.len() > 0 && st[0].trusted ==> result == meet_all(order, st[0].value, st.skip(1))
            &&& st.len() > 0 && !st[0].trusted ==> result == meet_all(order, meta.default, st)
                && at_least_as_safe(order, result, meta.default)
            &&& forall|j: int|
                0 <= j < st.len() ==> at_least_as_safe(order, result, (#[trigger] st[j]).value)
            &&& forall|i: int|
                0 <= i < s.len() && contribution(#[trigger] s[i], key, meta, facts) is Some
                    ==> at_least_as_safe(order, result, value_at(s[i], key))
        }),
{
    let st = steps(s, key, meta, facts);
    let order = meta.order->0;
    let result = spec_resolve(s, key, meta, facts).value;
    lemma_locked_means_a_policy_step(meta, st);
    lemma_tighten_only_fold(meta, st);
    lemma_steps_come_from_layers(s, key, meta, facts);
    assert forall|i: int|
        0 <= i < s.len() && contribution(
            #[trigger] s[i],
            key,
            meta,
            facts,
        ) is Some implies at_least_as_safe(order, result, value_at(s[i], key)) by {
        let step = contribution(s[i], key, meta, facts)->0;
        let j = choose|j: int| 0 <= j < st.len() && st[j] == step;
        assert(at_least_as_safe(order, result, st[j].value));
    }
}

/// SR-4. Policy dominance. In a stack the constructor accepted, if a policy
/// layer defines the key with a value `permitted` accepts, the result is the
/// value of the highest-precedence such layer, whatever the other layers
/// hold and whatever the merge kind. A policy layer whose value `permitted`
/// rejects contributes nothing, so it pins nothing.
pub proof fn lemma_sr4_policy_dominance(
    s: Seq<Placed>,
    chain: ChainModel,
    key: Seq<char>,
    meta: MetaModel,
    facts: Facts,
    top: int,
)
    requires
        well_formed(s, chain),
        0 <= top < s.len(),
        s[top].layer.key.scope is Policy,
        contribution(s[top], key, meta, facts) is Some,
        forall|i: int|
            top < i < s.len() && (#[trigger] s[i]).layer.key.scope is Policy ==> contribution(
                s[i],
                key,
                meta,
                facts,
            ) is None,
    ensures
        spec_resolve(s, key, meta, facts).value == value_at(s[top], key),
        spec_resolve(s, key, meta, facts).locked,
{
    assert forall|i: int| top < i < s.len() implies contribution(
        #[trigger] s[i],
        key,
        meta,
        facts,
    ) is None by {
        assert(key_rank(s[top].layer.key) < key_rank(s[i].layer.key));
        lemma_later_layers_have_no_lower_scope(s[top].layer.key, s[i].layer.key);
    }
    lemma_silent_tail_drops(s, top + 1, key, meta, facts);
    let head = s.take(top + 1);
    assert(head.drop_last() =~= s.take(top));
    assert(head.last() == s[top]);
    let step = contribution(s[top], key, meta, facts)->0;
    lemma_vfold_push(meta, steps(s.take(top), key, meta, facts), step);
    assert(!policy_block(s[top].layer));
    assert(s[top].trusted == spec_trusted(s[top].layer.key, chain));
}

/// SR-4. The result is locked exactly when `locked` holds: some policy
/// layer defines the key with a value `permitted` accepts.
pub proof fn lemma_sr4_locked_means_a_policy_layer_set_it(
    s: Seq<Placed>,
    key: Seq<char>,
    meta: MetaModel,
    facts: Facts,
)
    ensures
        spec_resolve(s, key, meta, facts).locked <==> locked(s, key, meta, facts),
{
    let st = steps(s, key, meta, facts);
    lemma_locked_means_a_policy_step(meta, st);
    lemma_steps_come_from_layers(s, key, meta, facts);
    if exists|j: int| 0 <= j < st.len() && (#[trigger] st[j]).policy {
        let j = choose|j: int| 0 <= j < st.len() && (#[trigger] st[j]).policy;
        let i = choose|i: int|
            0 <= i < s.len() && contribution(#[trigger] s[i], key, meta, facts) == Some(st[j]);
        assert(s[i].layer.key.scope is Policy);
    }
    if locked(s, key, meta, facts) {
        let i = choose|i: int|
            0 <= i < s.len() && (#[trigger] s[i]).layer.key.scope is Policy && contribution(
                s[i],
                key,
                meta,
                facts,
            ) is Some;
        let step = contribution(s[i], key, meta, facts)->0;
        let j = choose|j: int| 0 <= j < st.len() && st[j] == step;
        assert(st[j].policy);
    }
}

/// SR-4. The three policy sources rank, from the highest: the derived
/// policy values, then the machine policy file, then the user's lock file.
/// The fold applies them in the reverse order, so the last applied wins. It
/// holds of every stack, since a policy layer has no depth (SR-25). No layer
/// of any scope or source comes after the derived values.
pub proof fn lemma_sr4_policy_sources_rank(s: Seq<Placed>, chain: ChainModel)
    requires
        well_formed(s, chain),
    ensures
        forall|i: int, j: int|
            #![trigger s[i], s[j]]
            0 <= i < s.len() && 0 <= j < s.len() && s[i].layer.key.scope is Policy
                && s[j].layer.key.scope is Policy && ((s[i].layer.key.source is File
                && s[j].layer.key.source is MachinePolicy) || (s[i].layer.key.source is File
                && s[j].layer.key.source is Derived) || (s[i].layer.key.source is MachinePolicy
                && s[j].layer.key.source is Derived)) ==> i < j,
        forall|d: int|
            0 <= d < s.len() && (#[trigger] s[d]).layer.key.scope is Policy
                && s[d].layer.key.source is Derived ==> d == s.len() - 1,
{
    assert forall|i: int, j: int|
        #![trigger s[i], s[j]]
        0 <= i < s.len() && 0 <= j < s.len() && s[i].layer.key.scope is Policy
            && s[j].layer.key.scope is Policy && source_rank(s[i].layer.key.source) < source_rank(
            s[j].layer.key.source,
        ) implies i < j by {
        assert(!stray_depth(s[i].layer) && !stray_depth(s[j].layer));
        lemma_sr7_sources_apply_in_order(s[i].layer.key, s[j].layer.key);
        if j < i {
            assert(key_rank(s[j].layer.key) < key_rank(s[i].layer.key));
        }
    }
    assert forall|d: int|
        0 <= d < s.len() && (#[trigger] s[d]).layer.key.scope is Policy
            && s[d].layer.key.source is Derived implies d == s.len() - 1 by {
        let last = s.len() - 1;
        if d < last {
            let here = s[d].layer;
            let after = s[last].layer;
            assert(key_rank(here.key) < key_rank(after.key));
            lemma_later_layers_have_no_lower_scope(here.key, after.key);
            assert(!stray_depth(here) && !stray_depth(after));
            assert(source_rank(after.key.source) < source_rank(here.key.source));
        }
    }
}

/// SR-4. The ranks of the three policy sources, for keys of one depth.
proof fn lemma_policy_sources_rank_at_one_depth(
    user: LayerKey,
    machine: LayerKey,
    derived: LayerKey,
)
    requires
        user.scope is Policy && user.source is File,
        machine.scope is Policy && machine.source is MachinePolicy,
        derived.scope is Policy && derived.source is Derived,
        user.depth == machine.depth && machine.depth == derived.depth,
    ensures
        key_rank(user) < key_rank(machine) < key_rank(derived),
{
    lemma_sr7_sources_apply_in_order(user, machine);
    lemma_sr7_sources_apply_in_order(machine, derived);
}

/// SR-8. What the record of the fold says. The fold with its record gives
/// the result of `resolve`. Its winner is a layer that contributes; the
/// layers it lists as met contribute, and those it lists as merged
/// contribute and come after the winner; and when no meet after the winner
/// changed the result and nothing was merged since, the result is the same
/// value as the winner's (S-5: so a layer whose meet gave its own value is
/// the winner), or the default's when there is no winner. The layers it
/// lists as tightening are the winner or come after it; a layer clamped
/// before a winner by a meet stays listed as clamped (audit of the frozen
/// spec, 2026-12-19, and its re-audit), so clamped layers may come before
/// the winner. That a layer which sets the value clears the record is
/// stated in values by `lemma_sr8_worked_example_2`.
pub proof fn lemma_sr8_trace_explains_the_result(
    s: Seq<Placed>,
    key: Seq<char>,
    meta: MetaModel,
    facts: Facts,
)
    ensures
        ({
            let t = trace(s, key, meta, facts);
            let floor = match t.winner {
                Some(w) => w,
                None => -1,
            };
            &&& t.v.acc == spec_resolve(s, key, meta, facts).value
            &&& t.v.locked == spec_resolve(s, key, meta, facts).locked
            &&& t.winner is Some ==> 0 <= floor < s.len() && contribution(
                s[floor],
                key,
                meta,
                facts,
            ) is Some
            &&& forall|i: int| #[trigger]
                t.tightened.contains(i) ==> 0 <= i && floor <= i < s.len() && contribution(
                    s[i],
                    key,
                    meta,
                    facts,
                ) is Some
            &&& forall|i: int| #[trigger]
                t.clamped.contains(i) ==> 0 <= i < s.len() && contribution(
                    s[i],
                    key,
                    meta,
                    facts,
                ) is Some
            &&& forall|i: int| #[trigger]
                t.merged.contains(i) ==> floor < i < s.len() && contribution(
                    s[i],
                    key,
                    meta,
                    facts,
                ) is Some
            &&& (forall|i: int| #[trigger] t.tightened.contains(i) ==> i <= floor) && t.merged.len()
                == 0 ==> same_value(
                meta,
                t.v.acc,
                match t.winner {
                    Some(w) => value_at(s[w], key),
                    None => meta.default,
                },
            )
        }),
    decreases s.len(),
{
    lemma_trace_is_the_fold(s, key, meta, facts);
    if s.len() > 0 {
        let d = s.drop_last();
        let last = s.last();
        let at = s.len() - 1;
        assert(last == s[at]);
        lemma_sr8_trace_explains_the_result(d, key, meta, facts);
        lemma_trace_is_the_fold(d, key, meta, facts);
        let before = trace(d, key, meta, facts);
        let t = trace(s, key, meta, facts);
        let old_floor = match before.winner {
            Some(w) => w,
            None => -1,
        };
        let floor = match t.winner {
            Some(w) => w,
            None => -1,
        };
        assert forall|i: int| 0 <= i < d.len() implies #[trigger] d[i] == s[i] by {}
        if before.winner is Some {
            assert(d[old_floor] == s[old_floor]);
        }
        let old_value = match before.winner {
            Some(w) => value_at(s[w], key),
            None => meta.default,
        };
        match contribution(last, key, meta, facts) {
            Some(step) => {
                assert(t == tstep(meta, before, step, at));
                assert(step.value == value_at(s[at], key));
                let kind = step_kind(meta, before.v.anchored, step);
                let next = vstep(meta, before.v, step);
                let gives = meet_gives(meta, before.v.acc, next.acc, step.value);
                if kind is Meet {
                    lemma_ordered_trace_merges_nothing(d, key, meta, facts);
                }
                assert forall|i: int| #[trigger] t.tightened.contains(i) implies 0 <= i && floor
                    <= i < s.len() && contribution(s[i], key, meta, facts) is Some by {
                    let j = choose|j: int| 0 <= j < t.tightened.len() && t.tightened[j] == i;
                    if kind is Meet && gives {
                        assert(t.tightened[j] == at);
                    } else if i != at {
                        assert(before.tightened[j] == i);
                        assert(before.tightened.contains(i));
                    }
                }
                assert forall|i: int| #[trigger] t.clamped.contains(i) implies 0 <= i < s.len()
                    && contribution(s[i], key, meta, facts) is Some by {
                    let j = choose|j: int| 0 <= j < t.clamped.len() && t.clamped[j] == i;
                    if i != at {
                        assert(before.clamped[j] == i);
                        assert(before.clamped.contains(i));
                    }
                }
                assert forall|i: int| #[trigger] t.merged.contains(i) implies floor < i < s.len()
                    && contribution(s[i], key, meta, facts) is Some by {
                    let j = choose|j: int| 0 <= j < t.merged.len() && t.merged[j] == i;
                    if i != at {
                        assert(before.merged[j] == i);
                        assert(before.merged.contains(i));
                    }
                }
                if (forall|i: int| #[trigger] t.tightened.contains(i) ==> i <= floor)
                    && t.merged.len() == 0 {
                    if kind is Meet && !gives {
                        if !same_value(meta, next.acc, before.v.acc) {
                            assert(t.tightened[t.tightened.len() - 1] == at);
                            assert(t.tightened.contains(at));
                        }
                        assert(t.tightened == before.tightened);
                        assert forall|i: int| #[trigger] before.tightened.contains(i) implies i
                            <= old_floor by {
                            assert(t.tightened.contains(i));
                        }
                        lemma_same_value_trans(meta, next.acc, before.v.acc, old_value);
                    } else if kind is Deep || kind is Union {
                        assert(t.merged[t.merged.len() - 1] == at);
                    }
                }
            },
            None => {
                assert(t == before);
                if (forall|i: int| #[trigger] t.tightened.contains(i) ==> i <= floor)
                    && t.merged.len() == 0 {
                    assert(old_value == match t.winner {
                        Some(w) => value_at(s[w], key),
                        None => meta.default,
                    });
                }
            },
        }
    }
}

/// `same_value` is transitive: the same members are an equivalence.
proof fn lemma_same_value_trans(meta: MetaModel, a: ValueModel, b: ValueModel, c: ValueModel)
    requires
        same_value(meta, a, b),
        same_value(meta, b, c),
    ensures
        same_value(meta, a, c),
{
    if a != b && b != c {
        let x = a->List_0;
        let y = b->List_0;
        let w = c->List_0;
        assert forall|e: ValueModel| x.contains(e) <==> w.contains(e) by {
            assert(x.contains(e) <==> y.contains(e));
            assert(y.contains(e) <==> w.contains(e));
        }
    }
}

/// A security-ordered setting merges nothing in: its steps meet or set.
proof fn lemma_ordered_trace_merges_nothing(
    s: Seq<Placed>,
    key: Seq<char>,
    meta: MetaModel,
    facts: Facts,
)
    requires
        meta.order is Some,
    ensures
        trace(s, key, meta, facts).merged.len() == 0,
    decreases s.len(),
{
    if s.len() > 0 {
        lemma_ordered_trace_merges_nothing(s.drop_last(), key, meta, facts);
    }
}

/// The fold with its record over the empty prefix and the whole of a stack.
proof fn lemma_trace_prefixes(s: Seq<Placed>, key: Seq<char>, meta: MetaModel, facts: Facts)
    ensures
        s.take(s.len() as int) == s,
        trace(s.take(0), key, meta, facts) == (Trace {
            v: initial(meta),
            winner: None,
            tightened: Seq::empty(),
            clamped: Seq::empty(),
            merged: Seq::empty(),
        }),
{
    assert(s.take(s.len() as int) =~= s);
}

/// The fold with its record over a prefix of a stack, one layer longer than
/// the last.
proof fn lemma_trace_step(s: Seq<Placed>, key: Seq<char>, meta: MetaModel, facts: Facts, k: int)
    requires
        0 < k <= s.len(),
    ensures
        trace(s.take(k), key, meta, facts) == match contribution(s[k - 1], key, meta, facts) {
            Some(step) => tstep(meta, trace(s.take(k - 1), key, meta, facts), step, k - 1),
            None => trace(s.take(k - 1), key, meta, facts),
        },
{
    assert(s.take(k).drop_last() =~= s.take(k - 1));
    assert(s.take(k).last() == s[k - 1]);
}

/// A layer of the worked examples that applies and may set its value
/// contributes it.
proof fn lemma_example_contributes(
    scope: Scope,
    condition: Option<CondSet>,
    key: Seq<char>,
    v: ValueModel,
    trusted: bool,
    meta: MetaModel,
    facts: Facts,
)
    ensures
        ({
            let p = Placed { layer: example_layer(scope, condition, key, v), trusted };
            let k = LayerKey { scope, depth: 0, condition, source: Source::File };
            &&& defines(p, key)
            &&& value_at(p, key) == v
            &&& applies(k, facts) && permitted(meta, k, v) ==> contribution(p, key, meta, facts)
                == Some(Step { value: v, trusted, policy: scope is Policy })
            &&& !applies(k, facts) ==> contribution(p, key, meta, facts) is None
        }),
{
    let e = seq![(key, v)];
    assert(e[0] == (key, v));
    assert(index_of(e, key) == 0);
}

/// The part a layer played, when it may set any value and applies.
proof fn lemma_role_is_active(
    s: Seq<Placed>,
    key: Seq<char>,
    meta: MetaModel,
    facts: Facts,
    at: int,
)
    requires
        0 <= at < s.len(),
        spec_permits(meta, s[at].layer.key) == Permit::Any,
        applies(s[at].layer.key, facts),
    ensures
        spec_role(s, key, meta, facts, at) == active_role(trace(s, key, meta, facts), at),
{
}

/// Membership in a list of one, two or three elements.
pub(crate) proof fn lemma_contains_literals<T>(x: T, y: T, z: T, e: T)
    ensures
        seq![x].contains(e) <==> e == x,
        seq![x, y].contains(e) <==> e == x || e == y,
        seq![x, y, z].contains(e) <==> e == x || e == y || e == z,
{
    let s1 = seq![x];
    let s2 = seq![x, y];
    let s3 = seq![x, y, z];
    assert(s1[0] == x);
    assert(s2[0] == x && s2[1] == y);
    assert(s3[0] == x && s3[1] == y && s3[2] == z);
    if s1.contains(e) {
        let i = choose|i: int| 0 <= i < s1.len() && s1[i] == e;
        assert(i == 0);
    }
    if s2.contains(e) {
        let i = choose|i: int| 0 <= i < s2.len() && s2[i] == e;
        if i != 0 {
            assert(i == 1);
        }
    }
    if s3.contains(e) {
        let i = choose|i: int| 0 <= i < s3.len() && s3[i] == e;
        if i != 0 && i != 1 {
            assert(i == 2);
        }
    }
}

/// `keep` over a list of one, two or three elements.
proof fn lemma_keep_literals<T>(x: T, y: T, z: T, pred: spec_fn(T) -> bool)
    ensures
        keep(seq![x], pred) == if pred(x) {
            seq![x]
        } else {
            Seq::<T>::empty()
        },
        keep(seq![x, y], pred) == if pred(y) {
            keep(seq![x], pred).push(y)
        } else {
            keep(seq![x], pred)
        },
        keep(seq![x, y, z], pred) == if pred(z) {
            keep(seq![x, y], pred).push(z)
        } else {
            keep(seq![x, y], pred)
        },
{
    assert(seq![x].drop_last() =~= Seq::<T>::empty());
    assert(seq![x].last() == x);
    assert(keep(Seq::<T>::empty(), pred) == Seq::<T>::empty());
    assert(seq![x, y].drop_last() =~= seq![x]);
    assert(seq![x, y, z].drop_last() =~= seq![x, y]);
    assert(seq![x, y].last() == y);
    assert(seq![x, y, z].last() == z);
}

/// The one-letter texts `a` to `d` are four different values.
pub(crate) proof fn lemma_letters_differ()
    ensures
        ({
            let a = ValueModel::Str(seq!['a']);
            let b = ValueModel::Str(seq!['b']);
            let c = ValueModel::Str(seq!['c']);
            let d = ValueModel::Str(seq!['d']);
            &&& a != b && a != c && a != d
            &&& b != c && b != d
            &&& c != d
        }),
{
    assert(seq!['a'][0] == 'a');
    assert(seq!['b'][0] == 'b');
    assert(seq!['c'][0] == 'c');
    assert(seq!['d'][0] == 'd');
}

/// A layer of the worked examples: plain values or a block, from a file, at
/// chain position 0, holding one value for `key`.
pub open spec fn example_layer(
    scope: Scope,
    condition: Option<CondSet>,
    key: Seq<char>,
    v: ValueModel,
) -> LayerModel {
    LayerModel {
        key: LayerKey { scope, depth: 0, condition, source: Source::File },
        table: None,
        settings_parent: None,
        entries: seq![(key, v)],
    }
}

/// A block holding one condition: `[dm]` when `dm`, else `[public]`.
pub open spec fn example_block(dm: bool) -> CondSet {
    CondSet {
        dm,
        encrypted: false,
        favourite: false,
        invite: false,
        low_priority: false,
        linux: false,
        macos: false,
        windows: false,
        public: !dm,
        thread: false,
    }
}

/// A stack of two trusted layers of plain values, application then account,
/// each holding a list for `key`.
pub open spec fn example_pair(
    key: Seq<char>,
    first: Seq<ValueModel>,
    second: Seq<ValueModel>,
) -> Seq<Placed> {
    seq![
        Placed {
            layer: example_layer(Scope::Application, None, key, ValueModel::List(first)),
            trusted: true,
        },
        Placed {
            layer: example_layer(Scope::Account, None, key, ValueModel::List(second)),
            trusted: true,
        },
    ]
}

/// SR-8, S-5, in values: configuration.md's worked example 1.
/// `privacy.url_previews.client_fetch` is `tighten-only`, ordered `false` ⊑
/// `true`, max scope `account`. The application file says `true`, the
/// profile `false` and the account `true`. The result is `false`, and it
/// came from the profile: the profile is the winner and limits the result,
/// the application's value is overridden, and the account's is met and
/// clamped.
pub proof fn lemma_sr8_worked_example_1(key: Seq<char>, meta: MetaModel, facts: Facts)
    requires
        meta.max_scope is Account,
        meta.merge is TightenOnly,
        meta.order == Some(SafeOrder::Bool(false)),
        !meta.on_homeserver,
        in_scopes(meta.nonempty_scopes, Scope::Application),
        in_scopes(meta.nonempty_scopes, Scope::Profile),
        in_scopes(meta.nonempty_scopes, Scope::Account),
    ensures
        ({
            let s = seq![
                Placed {
                    layer: example_layer(Scope::Application, None, key, ValueModel::Bool(true)),
                    trusted: true,
                },
                Placed {
                    layer: example_layer(Scope::Profile, None, key, ValueModel::Bool(false)),
                    trusted: true,
                },
                Placed {
                    layer: example_layer(Scope::Account, None, key, ValueModel::Bool(true)),
                    trusted: true,
                },
            ];
            &&& spec_resolve(s, key, meta, facts).value == ValueModel::Bool(false)
            &&& spec_role(s, key, meta, facts, 0) == Role::Overridden
            &&& spec_role(s, key, meta, facts, 1) == Role::Winner { tightened: true }
            &&& spec_role(s, key, meta, facts, 2) == Role::Met { tightened: false, clamped: true }
        }),
{
    let s = seq![
        Placed {
            layer: example_layer(Scope::Application, None, key, ValueModel::Bool(true)),
            trusted: true,
        },
        Placed {
            layer: example_layer(Scope::Profile, None, key, ValueModel::Bool(false)),
            trusted: true,
        },
        Placed {
            layer: example_layer(Scope::Account, None, key, ValueModel::Bool(true)),
            trusted: true,
        },
    ];
    lemma_example_contributes(
        Scope::Application,
        None,
        key,
        ValueModel::Bool(true),
        true,
        meta,
        facts,
    );
    lemma_example_contributes(
        Scope::Profile,
        None,
        key,
        ValueModel::Bool(false),
        true,
        meta,
        facts,
    );
    lemma_example_contributes(Scope::Account, None, key, ValueModel::Bool(true), true, meta, facts);
    lemma_trace_prefixes(s, key, meta, facts);
    lemma_trace_is_the_fold(s, key, meta, facts);
    lemma_trace_step(s, key, meta, facts, 1);
    let t1 = trace(s.take(1), key, meta, facts);
    lemma_trace_step(s, key, meta, facts, 2);
    let t2 = trace(s.take(2), key, meta, facts);
    lemma_trace_step(s, key, meta, facts, 3);
    let t3 = trace(s.take(3), key, meta, facts);
    assert(t1.v.acc == ValueModel::Bool(true) && t1.v.anchored && t1.winner == Some(0int));
    assert(t1.clamped.len() == 0);
    assert(t2.v.acc == ValueModel::Bool(false) && t2.winner == Some(1int));
    assert(t2.tightened == seq![1int] && t2.clamped.len() == 0);
    assert(t3.v.acc == ValueModel::Bool(false) && t3.winner == Some(1int));
    assert(t3.tightened == seq![1int] && t3.clamped == seq![2int] && t3.merged.len() == 0);
    lemma_contains_literals(1int, 1int, 1int, 1int);
    lemma_contains_literals(1int, 1int, 1int, 0int);
    lemma_contains_literals(1int, 1int, 1int, 2int);
    lemma_contains_literals(2int, 2int, 2int, 0int);
    lemma_contains_literals(2int, 2int, 2int, 2int);
    lemma_role_is_active(s, key, meta, facts, 0);
    lemma_role_is_active(s, key, meta, facts, 1);
    lemma_role_is_active(s, key, meta, facts, 2);
}

/// A space layer of plain values saying `true` for `key`, trusted when the
/// binding that brings it in is pinned.
pub open spec fn example_space(key: Seq<char>, pinned: bool) -> Placed {
    Placed {
        layer: example_layer(Scope::Space, None, key, ValueModel::Bool(true)),
        trusted: pinned,
    }
}

/// A room's own table, which is trusted, saying `false` for `key`.
pub open spec fn example_room(key: Seq<char>) -> Placed {
    Placed { layer: example_layer(Scope::Room, None, key, ValueModel::Bool(false)), trusted: true }
}

/// SR-8, in values: configuration.md's worked example 2, and the
/// re-audit of the amended spec (2026-12-19, finding 1): a layer that sets
/// the value clears the record. `privacy.activity.typing_notices` is `replace`,
/// ordered `false` ⊑ `true`, default `false`. Space S says `true`. Unpinned
/// for room X, S is untrusted: meet gives `false`, so no layer is the
/// winner and S is met and clamped. Pinned for room Y, S is trusted and
/// `true` replaces: S is the winner. Y's own table then says `false`, which
/// replaces again: Y's table is the winner, not limiting, and S is
/// overridden. One case is added to the example, `x_own`, which is not in
/// configuration.md and is the spec's reading: when X's own table says
/// `false`, which sets the value, X's table is the winner and S is
/// overridden, so the clamp is not kept.
pub proof fn lemma_sr8_worked_example_2(key: Seq<char>, meta: MetaModel, facts: Facts)
    requires
        meta.max_scope is Room,
        meta.merge is Replace,
        meta.order == Some(SafeOrder::Bool(false)),
        meta.default == ValueModel::Bool(false),
        !meta.on_homeserver,
        in_scopes(meta.nonempty_scopes, Scope::Space),
        in_scopes(meta.nonempty_scopes, Scope::Room),
    ensures
        ({
            let x = seq![example_space(key, false)];
            let x_own = seq![example_space(key, false), example_room(key)];
            let y = seq![example_space(key, true)];
            let y_own = seq![example_space(key, true), example_room(key)];
            &&& spec_resolve(x, key, meta, facts).value == ValueModel::Bool(false)
            &&& spec_role(x, key, meta, facts, 0) == Role::Met { tightened: false, clamped: true }
            &&& spec_resolve(x_own, key, meta, facts).value == ValueModel::Bool(false)
            &&& spec_role(x_own, key, meta, facts, 0) == Role::Overridden
            &&& spec_role(x_own, key, meta, facts, 1) == Role::Winner { tightened: false }
            &&& spec_resolve(y, key, meta, facts).value == ValueModel::Bool(true)
            &&& spec_role(y, key, meta, facts, 0) == Role::Winner { tightened: false }
            &&& spec_resolve(y_own, key, meta, facts).value == ValueModel::Bool(false)
            &&& spec_role(y_own, key, meta, facts, 0) == Role::Overridden
            &&& spec_role(y_own, key, meta, facts, 1) == Role::Winner { tightened: false }
        }),
{
    let x = seq![example_space(key, false)];
    let x_own = seq![example_space(key, false), example_room(key)];
    let y = seq![example_space(key, true)];
    let y_own = seq![example_space(key, true), example_room(key)];
    lemma_example_contributes(Scope::Space, None, key, ValueModel::Bool(true), false, meta, facts);
    lemma_example_contributes(Scope::Space, None, key, ValueModel::Bool(true), true, meta, facts);
    lemma_example_contributes(Scope::Room, None, key, ValueModel::Bool(false), true, meta, facts);
    lemma_contains_literals(0int, 0int, 0int, 0int);
    lemma_contains_literals(1int, 1int, 1int, 0int);
    // Room X: the untrusted space is met and clamped.
    lemma_trace_prefixes(x, key, meta, facts);
    lemma_trace_is_the_fold(x, key, meta, facts);
    lemma_trace_step(x, key, meta, facts, 1);
    let x1 = trace(x.take(1), key, meta, facts);
    assert(x1.v.acc == ValueModel::Bool(false) && x1.winner is None);
    assert(x1.tightened.len() == 0 && x1.clamped == seq![0int] && x1.merged.len() == 0);
    lemma_role_is_active(x, key, meta, facts, 0);
    // X's own table sets the value.
    lemma_trace_prefixes(x_own, key, meta, facts);
    lemma_trace_is_the_fold(x_own, key, meta, facts);
    lemma_trace_step(x_own, key, meta, facts, 1);
    let xo1 = trace(x_own.take(1), key, meta, facts);
    lemma_trace_step(x_own, key, meta, facts, 2);
    let xo2 = trace(x_own.take(2), key, meta, facts);
    assert(xo1.v.acc == ValueModel::Bool(false) && xo1.winner is None);
    assert(xo2.v.acc == ValueModel::Bool(false) && xo2.winner == Some(1int));
    assert(xo2.tightened.len() == 0 && xo2.clamped.len() == 0 && xo2.merged.len() == 0);
    lemma_role_is_active(x_own, key, meta, facts, 0);
    lemma_role_is_active(x_own, key, meta, facts, 1);
    // Room Y: the pinned space sets the value.
    lemma_trace_prefixes(y, key, meta, facts);
    lemma_trace_is_the_fold(y, key, meta, facts);
    lemma_trace_step(y, key, meta, facts, 1);
    let y1 = trace(y.take(1), key, meta, facts);
    assert(y1.v.acc == ValueModel::Bool(true) && y1.winner == Some(0int));
    assert(y1.tightened.len() == 0 && y1.clamped.len() == 0 && y1.merged.len() == 0);
    lemma_role_is_active(y, key, meta, facts, 0);
    lemma_trace_prefixes(y_own, key, meta, facts);
    lemma_trace_is_the_fold(y_own, key, meta, facts);
    lemma_trace_step(y_own, key, meta, facts, 1);
    let yo1 = trace(y_own.take(1), key, meta, facts);
    lemma_trace_step(y_own, key, meta, facts, 2);
    let yo2 = trace(y_own.take(2), key, meta, facts);
    assert(yo1.v.acc == ValueModel::Bool(true) && yo1.winner == Some(0int));
    assert(yo2.v.acc == ValueModel::Bool(false) && yo2.winner == Some(1int));
    assert(yo2.tightened.len() == 0 && yo2.clamped.len() == 0 && yo2.merged.len() == 0);
    lemma_role_is_active(y_own, key, meta, facts, 0);
    lemma_role_is_active(y_own, key, meta, facts, 1);
}

/// SR-8, S-5, in values: configuration.md's worked example 3.
/// `privacy.media.autoload` is `replace`, ordered `never` (0) ⊑ `joined`
/// (1) ⊑ `all` (2), default `joined`. The account's `[dm]` block says `all`
/// and its `[public]` block `never`, both untrusted. In a public direct chat
/// the result is `never` and it came from the `[public]` block, the winner,
/// which limits it; the `[dm]` block, whose `all` was not applied, is met
/// and clamped. In a direct chat that is not public the
/// result is the default `joined`: no layer is the winner, the `[dm]` block
/// is met and clamped, and the `[public]` block is inactive. When that
/// chat's own room table, which is trusted, says `all`, the result is
/// `all`: the room table is the winner, not limiting, and the `[dm]` block
/// is overridden.
pub proof fn lemma_sr8_worked_example_3(
    key: Seq<char>,
    meta: MetaModel,
    public_dm: Facts,
    private_dm: Facts,
)
    requires
        meta.max_scope is Room,
        meta.merge is Replace,
        meta.order == Some(SafeOrder::Enum),
        meta.default == ValueModel::Enum(1),
        !meta.on_homeserver,
        in_scopes(meta.nonempty_scopes, Scope::Account),
        in_scopes(meta.nonempty_scopes, Scope::Room),
        public_dm.direct,
        public_dm.join_rule == JoinRule::Public,
        private_dm.direct,
        private_dm.join_rule == JoinRule::Invite,
    ensures
        ({
            let s = seq![
                Placed {
                    layer: example_layer(
                        Scope::Account,
                        Some(example_block(true)),
                        key,
                        ValueModel::Enum(2),
                    ),
                    trusted: false,
                },
                Placed {
                    layer: example_layer(
                        Scope::Account,
                        Some(example_block(false)),
                        key,
                        ValueModel::Enum(0),
                    ),
                    trusted: false,
                },
            ];
            let own = s.push(
                Placed {
                    layer: example_layer(Scope::Room, None, key, ValueModel::Enum(2)),
                    trusted: true,
                },
            );
            &&& spec_resolve(s, key, meta, public_dm).value == ValueModel::Enum(0)
            &&& spec_role(s, key, meta, public_dm, 0) == Role::Met {
                tightened: false,
                clamped: true,
            }
            &&& spec_role(s, key, meta, public_dm, 1) == Role::Winner { tightened: true }
            &&& spec_resolve(s, key, meta, private_dm).value == ValueModel::Enum(1)
            &&& spec_role(s, key, meta, private_dm, 0) == Role::Met {
                tightened: false,
                clamped: true,
            }
            &&& spec_role(s, key, meta, private_dm, 1) == Role::Inactive
            &&& spec_resolve(own, key, meta, private_dm).value == ValueModel::Enum(2)
            &&& spec_role(own, key, meta, private_dm, 0) == Role::Overridden
            &&& spec_role(own, key, meta, private_dm, 1) == Role::Inactive
            &&& spec_role(own, key, meta, private_dm, 2) == Role::Winner { tightened: false }
        }),
{
    let s = seq![
        Placed {
            layer: example_layer(
                Scope::Account,
                Some(example_block(true)),
                key,
                ValueModel::Enum(2),
            ),
            trusted: false,
        },
        Placed {
            layer: example_layer(
                Scope::Account,
                Some(example_block(false)),
                key,
                ValueModel::Enum(0),
            ),
            trusted: false,
        },
    ];
    let own = s.push(
        Placed { layer: example_layer(Scope::Room, None, key, ValueModel::Enum(2)), trusted: true },
    );
    lemma_example_contributes(
        Scope::Account,
        Some(example_block(true)),
        key,
        ValueModel::Enum(2),
        false,
        meta,
        public_dm,
    );
    lemma_example_contributes(
        Scope::Account,
        Some(example_block(false)),
        key,
        ValueModel::Enum(0),
        false,
        meta,
        public_dm,
    );
    lemma_example_contributes(
        Scope::Account,
        Some(example_block(true)),
        key,
        ValueModel::Enum(2),
        false,
        meta,
        private_dm,
    );
    lemma_example_contributes(
        Scope::Account,
        Some(example_block(false)),
        key,
        ValueModel::Enum(0),
        false,
        meta,
        private_dm,
    );
    lemma_example_contributes(Scope::Room, None, key, ValueModel::Enum(2), true, meta, private_dm);
    assert(applies(s[0].layer.key, public_dm));
    assert(applies(s[1].layer.key, public_dm));
    assert(applies(s[0].layer.key, private_dm));
    assert(!applies(s[1].layer.key, private_dm));
    lemma_contains_literals(0int, 0int, 0int, 0int);
    lemma_contains_literals(0int, 0int, 0int, 1int);
    lemma_contains_literals(1int, 1int, 1int, 0int);
    lemma_contains_literals(1int, 1int, 1int, 1int);
    // A public direct chat: the `[public]` block's meet gives its own value.
    lemma_trace_prefixes(s, key, meta, public_dm);
    lemma_trace_is_the_fold(s, key, meta, public_dm);
    lemma_trace_step(s, key, meta, public_dm, 1);
    let p1 = trace(s.take(1), key, meta, public_dm);
    lemma_trace_step(s, key, meta, public_dm, 2);
    let p2 = trace(s.take(2), key, meta, public_dm);
    assert(p1.v.acc == ValueModel::Enum(1) && p1.winner is None);
    assert(p1.tightened.len() == 0 && p1.clamped == seq![0int]);
    assert(p2.v.acc == ValueModel::Enum(0) && p2.winner == Some(1int));
    assert(p2.tightened == seq![1int] && p2.clamped == seq![0int] && p2.merged.len() == 0);
    lemma_role_is_active(s, key, meta, public_dm, 0);
    lemma_role_is_active(s, key, meta, public_dm, 1);
    // A direct chat that is not public: the `[public]` block does not hold.
    lemma_trace_prefixes(s, key, meta, private_dm);
    lemma_trace_is_the_fold(s, key, meta, private_dm);
    lemma_trace_step(s, key, meta, private_dm, 1);
    let q1 = trace(s.take(1), key, meta, private_dm);
    lemma_trace_step(s, key, meta, private_dm, 2);
    let q2 = trace(s.take(2), key, meta, private_dm);
    assert(q1.v.acc == ValueModel::Enum(1) && q1.winner is None);
    assert(q1.tightened.len() == 0 && q1.clamped == seq![0int] && q1.merged.len() == 0);
    assert(q2 == q1);
    lemma_role_is_active(s, key, meta, private_dm, 0);
    // The chat's own room table sets the value.
    assert(own[0] == s[0] && own[1] == s[1]);
    lemma_trace_prefixes(own, key, meta, private_dm);
    lemma_trace_is_the_fold(own, key, meta, private_dm);
    lemma_trace_step(own, key, meta, private_dm, 1);
    let o1 = trace(own.take(1), key, meta, private_dm);
    lemma_trace_step(own, key, meta, private_dm, 2);
    let o2 = trace(own.take(2), key, meta, private_dm);
    lemma_trace_step(own, key, meta, private_dm, 3);
    let o3 = trace(own.take(3), key, meta, private_dm);
    assert(o1.v.acc == ValueModel::Enum(1) && o1.winner is None);
    assert(o2 == o1);
    assert(o3.v.acc == ValueModel::Enum(2) && o3.winner == Some(2int));
    assert(o3.tightened.len() == 0 && o3.clamped.len() == 0 && o3.merged.len() == 0);
    lemma_role_is_active(own, key, meta, private_dm, 0);
    lemma_role_is_active(own, key, meta, private_dm, 2);
}

/// SR-8. The same members in another order: the account is overridden.
proof fn lemma_sr8_the_same_members_are_overridden(
    key: Seq<char>,
    meta: MetaModel,
    facts: Facts,
    a: ValueModel,
    b: ValueModel,
)
    requires
        meta.max_scope is Account,
        meta.merge is TightenOnly,
        meta.order == Some(SafeOrder::Subset),
        !meta.on_homeserver,
        in_scopes(meta.nonempty_scopes, Scope::Application),
        in_scopes(meta.nonempty_scopes, Scope::Account),
        a != b,
    ensures
        ({
            let s = example_pair(key, seq![a, b], seq![b, a]);
            &&& spec_resolve(s, key, meta, facts).value == ValueModel::List(seq![a, b])
            &&& spec_role(s, key, meta, facts, 0) == Role::Winner { tightened: false }
            &&& spec_role(s, key, meta, facts, 1) == Role::Overridden
        }),
{
    let app = seq![a, b];
    let account = seq![b, a];
    let s = example_pair(key, app, account);
    lemma_example_contributes(
        Scope::Application,
        None,
        key,
        ValueModel::List(app),
        true,
        meta,
        facts,
    );
    lemma_example_contributes(
        Scope::Account,
        None,
        key,
        ValueModel::List(account),
        true,
        meta,
        facts,
    );
    lemma_contains_literals(0int, 0int, 0int, 0int);
    lemma_contains_literals(1int, 1int, 1int, 0int);
    lemma_contains_literals(1int, 1int, 1int, 1int);
    // The meet has the account's members, so the two are the same set.
    lemma_keep_literals(a, b, b, is_in(account));
    lemma_contains_literals(b, a, a, a);
    lemma_contains_literals(b, a, a, b);
    assert(list_inter(app, account) =~= app);
    assert(same_members(app, account)) by {
        assert forall|e: ValueModel| app.contains(e) <==> account.contains(e) by {
            lemma_contains_literals(a, b, b, e);
            lemma_contains_literals(b, a, a, e);
        }
    }
    lemma_trace_prefixes(s, key, meta, facts);
    lemma_trace_is_the_fold(s, key, meta, facts);
    lemma_trace_step(s, key, meta, facts, 1);
    let t1 = trace(s.take(1), key, meta, facts);
    lemma_trace_step(s, key, meta, facts, 2);
    let t2 = trace(s.take(2), key, meta, facts);
    assert(t1.v.acc == ValueModel::List(app) && t1.winner == Some(0int));
    assert(t2.v.acc == ValueModel::List(app) && t2.winner == Some(0int));
    assert(t2.tightened.len() == 0 && t2.clamped.len() == 0 && t2.merged.len() == 0);
    lemma_role_is_active(s, key, meta, facts, 0);
    lemma_role_is_active(s, key, meta, facts, 1);
}

/// SR-8. Fewer members, one of them new: the account limits the result and
/// is clamped.
proof fn lemma_sr8_fewer_members_limit_and_are_clamped(
    key: Seq<char>,
    meta: MetaModel,
    facts: Facts,
    a: ValueModel,
    b: ValueModel,
    c: ValueModel,
    d: ValueModel,
)
    requires
        meta.max_scope is Account,
        meta.merge is TightenOnly,
        meta.order == Some(SafeOrder::Subset),
        !meta.on_homeserver,
        in_scopes(meta.nonempty_scopes, Scope::Application),
        in_scopes(meta.nonempty_scopes, Scope::Account),
        a != b && a != c && b != c && a != d && b != d && c != d,
    ensures
        ({
            let s = example_pair(key, seq![a, b, c], seq![b, c, d]);
            &&& spec_resolve(s, key, meta, facts).value == ValueModel::List(seq![b, c])
            &&& spec_role(s, key, meta, facts, 0) == Role::Winner { tightened: false }
            &&& spec_role(s, key, meta, facts, 1) == Role::Met { tightened: true, clamped: true }
        }),
{
    let app = seq![a, b, c];
    let account = seq![b, c, d];
    let s = example_pair(key, app, account);
    lemma_example_contributes(
        Scope::Application,
        None,
        key,
        ValueModel::List(app),
        true,
        meta,
        facts,
    );
    lemma_example_contributes(
        Scope::Account,
        None,
        key,
        ValueModel::List(account),
        true,
        meta,
        facts,
    );
    lemma_contains_literals(0int, 0int, 0int, 0int);
    lemma_contains_literals(1int, 1int, 1int, 0int);
    lemma_contains_literals(1int, 1int, 1int, 1int);
    // The meet is neither layer's set.
    let met = seq![b, c];
    lemma_keep_literals(a, b, c, is_in(account));
    lemma_contains_literals(b, c, d, a);
    lemma_contains_literals(b, c, d, b);
    lemma_contains_literals(b, c, d, c);
    assert(list_inter(app, account) =~= met);
    lemma_contains_literals(b, c, c, a);
    lemma_contains_literals(b, c, c, d);
    lemma_contains_literals(a, b, c, a);
    assert(!same_members(met, app));
    assert(!same_members(met, account));
    lemma_trace_prefixes(s, key, meta, facts);
    lemma_trace_is_the_fold(s, key, meta, facts);
    lemma_trace_step(s, key, meta, facts, 1);
    let t1 = trace(s.take(1), key, meta, facts);
    lemma_trace_step(s, key, meta, facts, 2);
    let t2 = trace(s.take(2), key, meta, facts);
    assert(t1.v.acc == ValueModel::List(app) && t1.winner == Some(0int));
    assert(t2.v.acc == ValueModel::List(met) && t2.winner == Some(0int));
    assert(t2.tightened == seq![1int] && t2.clamped == seq![1int] && t2.merged.len() == 0);
    lemma_role_is_active(s, key, meta, facts, 0);
    lemma_role_is_active(s, key, meta, facts, 1);
}

/// SR-8. The account's own members in another order: the account is the winner.
proof fn lemma_sr8_its_own_members_win(
    key: Seq<char>,
    meta: MetaModel,
    facts: Facts,
    a: ValueModel,
    b: ValueModel,
    c: ValueModel,
)
    requires
        meta.max_scope is Account,
        meta.merge is TightenOnly,
        meta.order == Some(SafeOrder::Subset),
        !meta.on_homeserver,
        in_scopes(meta.nonempty_scopes, Scope::Application),
        in_scopes(meta.nonempty_scopes, Scope::Account),
        a != b && a != c && b != c,
    ensures
        ({
            let s = example_pair(key, seq![a, b, c], seq![c, b]);
            &&& spec_resolve(s, key, meta, facts).value == ValueModel::List(seq![b, c])
            &&& spec_role(s, key, meta, facts, 0) == Role::Overridden
            &&& spec_role(s, key, meta, facts, 1) == Role::Winner { tightened: true }
        }),
{
    let app = seq![a, b, c];
    let account = seq![c, b];
    let s = example_pair(key, app, account);
    lemma_example_contributes(
        Scope::Application,
        None,
        key,
        ValueModel::List(app),
        true,
        meta,
        facts,
    );
    lemma_example_contributes(
        Scope::Account,
        None,
        key,
        ValueModel::List(account),
        true,
        meta,
        facts,
    );
    lemma_contains_literals(0int, 0int, 0int, 0int);
    lemma_contains_literals(1int, 1int, 1int, 0int);
    lemma_contains_literals(1int, 1int, 1int, 1int);
    // The meet has the account's members and not the application's.
    let met = seq![b, c];
    lemma_keep_literals(a, b, c, is_in(account));
    lemma_contains_literals(c, b, b, a);
    lemma_contains_literals(c, b, b, b);
    lemma_contains_literals(c, b, b, c);
    assert(list_inter(app, account) =~= met);
    assert(same_members(met, account)) by {
        assert forall|e: ValueModel| met.contains(e) <==> account.contains(e) by {
            lemma_contains_literals(b, c, c, e);
            lemma_contains_literals(c, b, b, e);
        }
    }
    lemma_contains_literals(b, c, c, a);
    lemma_contains_literals(a, b, c, a);
    assert(!same_members(met, app));
    lemma_trace_prefixes(s, key, meta, facts);
    lemma_trace_is_the_fold(s, key, meta, facts);
    lemma_trace_step(s, key, meta, facts, 1);
    let t1 = trace(s.take(1), key, meta, facts);
    lemma_trace_step(s, key, meta, facts, 2);
    let t2 = trace(s.take(2), key, meta, facts);
    assert(t1.v.acc == ValueModel::List(app) && t1.winner == Some(0int));
    assert(t2.v.acc == ValueModel::List(met) && t2.winner == Some(1int));
    assert(t2.tightened == seq![1int] && t2.clamped.len() == 0 && t2.merged.len() == 0);
    lemma_role_is_active(s, key, meta, facts, 0);
    lemma_role_is_active(s, key, meta, facts, 1);
}

/// SR-8, S-11, in values: a `subset`-ordered `tighten-only` setting whose
/// application file anchors it. An account value holding the same members
/// in another order is neither limiting nor limited: it is overridden. One
/// that leaves a value neither layer holds limits the result and is
/// clamped, and the application stays the winner. One whose meet gives its
/// own members, in another order, is the winner.
pub proof fn lemma_sr8_a_set_in_another_order(key: Seq<char>, meta: MetaModel, facts: Facts)
    requires
        meta.max_scope is Account,
        meta.merge is TightenOnly,
        meta.order == Some(SafeOrder::Subset),
        !meta.on_homeserver,
        in_scopes(meta.nonempty_scopes, Scope::Application),
        in_scopes(meta.nonempty_scopes, Scope::Account),
    ensures
        ({
            let a = ValueModel::Str(seq!['a']);
            let b = ValueModel::Str(seq!['b']);
            let c = ValueModel::Str(seq!['c']);
            let d = ValueModel::Str(seq!['d']);
            let same = example_pair(key, seq![a, b], seq![b, a]);
            let fewer = example_pair(key, seq![a, b, c], seq![b, c, d]);
            let own = example_pair(key, seq![a, b, c], seq![c, b]);
            &&& spec_resolve(same, key, meta, facts).value == ValueModel::List(seq![a, b])
            &&& spec_role(same, key, meta, facts, 0) == Role::Winner { tightened: false }
            &&& spec_role(same, key, meta, facts, 1) == Role::Overridden
            &&& spec_resolve(fewer, key, meta, facts).value == ValueModel::List(seq![b, c])
            &&& spec_role(fewer, key, meta, facts, 0) == Role::Winner { tightened: false }
            &&& spec_role(fewer, key, meta, facts, 1) == Role::Met {
                tightened: true,
                clamped: true,
            }
            &&& spec_resolve(own, key, meta, facts).value == ValueModel::List(seq![b, c])
            &&& spec_role(own, key, meta, facts, 0) == Role::Overridden
            &&& spec_role(own, key, meta, facts, 1) == Role::Winner { tightened: true }
        }),
{
    let a = ValueModel::Str(seq!['a']);
    let b = ValueModel::Str(seq!['b']);
    let c = ValueModel::Str(seq!['c']);
    let d = ValueModel::Str(seq!['d']);
    lemma_letters_differ();
    lemma_sr8_the_same_members_are_overridden(key, meta, facts, a, b);
    lemma_sr8_fewer_members_limit_and_are_clamped(key, meta, facts, a, b, c, d);
    lemma_sr8_its_own_members_win(key, meta, facts, a, b, c);
}

/// SR-3, SR-8, S-11, in values: the third audit of the spec (2026-12-19,
/// finding 1). A `subset`-ordered `tighten-only` setting: the application
/// says `[a, b, c]`, which anchors; the profile's `[b, c, d]` leaves
/// `[b, c]`, a value neither layer holds, so the profile limits the result
/// and is clamped; the account's `[b]` then gives its own value, so it is
/// the winner and the only layer that limits the result. The profile stays
/// clamped, since its `d` was still not applied, and no longer limits.
pub proof fn lemma_sr8_a_clamp_that_limited_stays_clamped(
    key: Seq<char>,
    meta: MetaModel,
    facts: Facts,
)
    requires
        meta.max_scope is Account,
        meta.merge is TightenOnly,
        meta.order == Some(SafeOrder::Subset),
        !meta.on_homeserver,
        in_scopes(meta.nonempty_scopes, Scope::Application),
        in_scopes(meta.nonempty_scopes, Scope::Profile),
        in_scopes(meta.nonempty_scopes, Scope::Account),
    ensures
        ({
            let a = ValueModel::Str(seq!['a']);
            let b = ValueModel::Str(seq!['b']);
            let c = ValueModel::Str(seq!['c']);
            let d = ValueModel::Str(seq!['d']);
            let s = seq![
                Placed {
                    layer: example_layer(
                        Scope::Application,
                        None,
                        key,
                        ValueModel::List(seq![a, b, c]),
                    ),
                    trusted: true,
                },
                Placed {
                    layer: example_layer(
                        Scope::Profile,
                        None,
                        key,
                        ValueModel::List(seq![b, c, d]),
                    ),
                    trusted: true,
                },
                Placed {
                    layer: example_layer(Scope::Account, None, key, ValueModel::List(seq![b])),
                    trusted: true,
                },
            ];
            &&& spec_resolve(s, key, meta, facts).value == ValueModel::List(seq![b])
            &&& spec_role(s, key, meta, facts, 0) == Role::Overridden
            &&& spec_role(s, key, meta, facts, 1) == Role::Met { tightened: false, clamped: true }
            &&& spec_role(s, key, meta, facts, 2) == Role::Winner { tightened: true }
        }),
{
    let a = ValueModel::Str(seq!['a']);
    let b = ValueModel::Str(seq!['b']);
    let c = ValueModel::Str(seq!['c']);
    let d = ValueModel::Str(seq!['d']);
    let abc = seq![a, b, c];
    let bcd = seq![b, c, d];
    let bc = seq![b, c];
    let only_b = seq![b];
    let s = seq![
        Placed {
            layer: example_layer(Scope::Application, None, key, ValueModel::List(seq![a, b, c])),
            trusted: true,
        },
        Placed {
            layer: example_layer(Scope::Profile, None, key, ValueModel::List(seq![b, c, d])),
            trusted: true,
        },
        Placed {
            layer: example_layer(Scope::Account, None, key, ValueModel::List(seq![b])),
            trusted: true,
        },
    ];
    lemma_letters_differ();
    lemma_example_contributes(
        Scope::Application,
        None,
        key,
        ValueModel::List(abc),
        true,
        meta,
        facts,
    );
    lemma_example_contributes(Scope::Profile, None, key, ValueModel::List(bcd), true, meta, facts);
    lemma_example_contributes(
        Scope::Account,
        None,
        key,
        ValueModel::List(only_b),
        true,
        meta,
        facts,
    );
    // The meets.
    lemma_keep_literals(a, b, c, is_in(bcd));
    lemma_keep_literals(b, c, c, is_in(only_b));
    lemma_contains_literals(b, c, d, a);
    lemma_contains_literals(b, c, d, b);
    lemma_contains_literals(b, c, d, c);
    lemma_contains_literals(b, b, b, b);
    lemma_contains_literals(b, b, b, c);
    assert(list_inter(abc, bcd) =~= bc);
    assert(list_inter(bc, only_b) =~= only_b);
    // Which values are the same sets.
    lemma_contains_literals(b, c, c, a);
    lemma_contains_literals(b, c, c, c);
    lemma_contains_literals(b, c, c, d);
    lemma_contains_literals(a, b, c, a);
    assert(!same_members(bc, abc));
    assert(!same_members(bc, bcd));
    assert(!same_members(only_b, bc));
    lemma_contains_literals(0int, 0int, 0int, 0int);
    lemma_contains_literals(1int, 1int, 1int, 0int);
    lemma_contains_literals(1int, 1int, 1int, 1int);
    lemma_contains_literals(1int, 1int, 1int, 2int);
    lemma_contains_literals(2int, 2int, 2int, 0int);
    lemma_contains_literals(2int, 2int, 2int, 1int);
    lemma_contains_literals(2int, 2int, 2int, 2int);
    lemma_trace_prefixes(s, key, meta, facts);
    lemma_trace_is_the_fold(s, key, meta, facts);
    lemma_trace_step(s, key, meta, facts, 1);
    let t1 = trace(s.take(1), key, meta, facts);
    lemma_trace_step(s, key, meta, facts, 2);
    let t2 = trace(s.take(2), key, meta, facts);
    lemma_trace_step(s, key, meta, facts, 3);
    let t3 = trace(s.take(3), key, meta, facts);
    assert(t1.v.acc == ValueModel::List(abc) && t1.winner == Some(0int));
    assert(t1.tightened.len() == 0 && t1.clamped.len() == 0 && t1.merged.len() == 0);
    assert(t2.v.acc == ValueModel::List(bc) && t2.winner == Some(0int));
    assert(t2.tightened == seq![1int] && t2.clamped == seq![1int]);
    assert(t3.v.acc == ValueModel::List(only_b) && t3.winner == Some(2int));
    assert(t3.tightened == seq![2int] && t3.clamped == seq![1int] && t3.merged.len() == 0);
    lemma_role_is_active(s, key, meta, facts, 0);
    lemma_role_is_active(s, key, meta, facts, 1);
    lemma_role_is_active(s, key, meta, facts, 2);
}

/// Three trusted layers of plain values, application, profile and account,
/// each holding an enumeration value for `key`.
pub open spec fn example_three(key: Seq<char>, app: u16, profile: u16, account: u16) -> Seq<
    Placed,
> {
    seq![
        Placed {
            layer: example_layer(Scope::Application, None, key, ValueModel::Enum(app)),
            trusted: true,
        },
        Placed {
            layer: example_layer(Scope::Profile, None, key, ValueModel::Enum(profile)),
            trusted: true,
        },
        Placed {
            layer: example_layer(Scope::Account, None, key, ValueModel::Enum(account)),
            trusted: true,
        },
    ]
}

/// The fold over three layers that each may set the setting, step by step,
/// and membership in its records.
proof fn lemma_three_steps(
    key: Seq<char>,
    meta: MetaModel,
    facts: Facts,
    app: u16,
    profile: u16,
    account: u16,
)
    requires
        meta.max_scope is Account,
        meta.merge is TightenOnly,
        meta.order == Some(SafeOrder::Enum),
        !meta.on_homeserver,
        in_scopes(meta.nonempty_scopes, Scope::Application),
        in_scopes(meta.nonempty_scopes, Scope::Profile),
        in_scopes(meta.nonempty_scopes, Scope::Account),
    ensures
        ({
            let s = example_three(key, app, profile, account);
            let step = |v: u16| Step { value: ValueModel::Enum(v), trusted: true, policy: false };
            let t0 = Trace {
                v: initial(meta),
                winner: None,
                tightened: Seq::empty(),
                clamped: Seq::empty(),
                merged: Seq::empty(),
            };
            &&& trace(s.take(1), key, meta, facts) == tstep(meta, t0, step(app), 0)
            &&& trace(s.take(2), key, meta, facts) == tstep(
                meta,
                trace(s.take(1), key, meta, facts),
                step(profile),
                1,
            )
            &&& trace(s, key, meta, facts) == tstep(
                meta,
                trace(s.take(2), key, meta, facts),
                step(account),
                2,
            )
            &&& spec_resolve(s, key, meta, facts).value == trace(s, key, meta, facts).v.acc
        }),
        forall|x: int, e: int| #[trigger] seq![x].contains(e) <==> e == x,
{
    let s = example_three(key, app, profile, account);
    lemma_example_contributes(
        Scope::Application,
        None,
        key,
        ValueModel::Enum(app),
        true,
        meta,
        facts,
    );
    lemma_example_contributes(
        Scope::Profile,
        None,
        key,
        ValueModel::Enum(profile),
        true,
        meta,
        facts,
    );
    lemma_example_contributes(
        Scope::Account,
        None,
        key,
        ValueModel::Enum(account),
        true,
        meta,
        facts,
    );
    lemma_trace_prefixes(s, key, meta, facts);
    lemma_trace_is_the_fold(s, key, meta, facts);
    lemma_trace_step(s, key, meta, facts, 1);
    lemma_trace_step(s, key, meta, facts, 2);
    lemma_trace_step(s, key, meta, facts, 3);
    assert forall|x: int, e: int| #[trigger] seq![x].contains(e) <==> e == x by {
        lemma_contains_literals(x, x, x, e);
    }
}

/// SR-8. The application's 1 anchors, the profile's 2 is clamped, and the
/// account's 0 gives its own value.
proof fn lemma_sr8_looser_then_tighter(key: Seq<char>, meta: MetaModel, facts: Facts)
    requires
        meta.max_scope is Account,
        meta.merge is TightenOnly,
        meta.order == Some(SafeOrder::Enum),
        !meta.on_homeserver,
        in_scopes(meta.nonempty_scopes, Scope::Application),
        in_scopes(meta.nonempty_scopes, Scope::Profile),
        in_scopes(meta.nonempty_scopes, Scope::Account),
    ensures
        ({
            let s = example_three(key, 1, 2, 0);
            &&& spec_resolve(s, key, meta, facts).value == ValueModel::Enum(0)
            &&& spec_role(s, key, meta, facts, 0) == Role::Overridden
            &&& spec_role(s, key, meta, facts, 1) == Role::Met { tightened: false, clamped: true }
            &&& spec_role(s, key, meta, facts, 2) == Role::Winner { tightened: true }
        }),
{
    let s = example_three(key, 1, 2, 0);
    lemma_three_steps(key, meta, facts, 1, 2, 0);
    let t1 = trace(s.take(1), key, meta, facts);
    let t2 = trace(s.take(2), key, meta, facts);
    let t3 = trace(s, key, meta, facts);
    assert(t1.v.acc == ValueModel::Enum(1) && t1.v.anchored && t1.winner == Some(0int));
    assert(t1.tightened.len() == 0 && t1.clamped.len() == 0 && t1.merged.len() == 0);
    assert(t2.v.acc == ValueModel::Enum(1) && t2.winner == Some(0int));
    assert(t2.tightened.len() == 0 && t2.clamped == seq![1int]);
    assert(t3.v.acc == ValueModel::Enum(0) && t3.winner == Some(2int));
    assert(t3.tightened == seq![2int] && t3.clamped == seq![1int] && t3.merged.len() == 0);
    lemma_role_is_active(s, key, meta, facts, 0);
    lemma_role_is_active(s, key, meta, facts, 1);
    lemma_role_is_active(s, key, meta, facts, 2);
}

/// SR-8. The application's 1 anchors, the profile's 0 gives its own value,
/// and the account's 2 is clamped.
proof fn lemma_sr8_tighter_then_looser(key: Seq<char>, meta: MetaModel, facts: Facts)
    requires
        meta.max_scope is Account,
        meta.merge is TightenOnly,
        meta.order == Some(SafeOrder::Enum),
        !meta.on_homeserver,
        in_scopes(meta.nonempty_scopes, Scope::Application),
        in_scopes(meta.nonempty_scopes, Scope::Profile),
        in_scopes(meta.nonempty_scopes, Scope::Account),
    ensures
        ({
            let s = example_three(key, 1, 0, 2);
            &&& spec_resolve(s, key, meta, facts).value == ValueModel::Enum(0)
            &&& spec_role(s, key, meta, facts, 0) == Role::Overridden
            &&& spec_role(s, key, meta, facts, 1) == Role::Winner { tightened: true }
            &&& spec_role(s, key, meta, facts, 2) == Role::Met { tightened: false, clamped: true }
        }),
{
    let s = example_three(key, 1, 0, 2);
    lemma_three_steps(key, meta, facts, 1, 0, 2);
    let t1 = trace(s.take(1), key, meta, facts);
    let t2 = trace(s.take(2), key, meta, facts);
    let t3 = trace(s, key, meta, facts);
    assert(t1.v.acc == ValueModel::Enum(1) && t1.v.anchored && t1.winner == Some(0int));
    assert(t1.tightened.len() == 0 && t1.clamped.len() == 0 && t1.merged.len() == 0);
    assert(t2.v.acc == ValueModel::Enum(0) && t2.winner == Some(1int));
    assert(t2.tightened == seq![1int] && t2.clamped.len() == 0);
    assert(t3.v.acc == ValueModel::Enum(0) && t3.winner == Some(1int));
    assert(t3.tightened == seq![1int] && t3.clamped == seq![2int] && t3.merged.len() == 0);
    lemma_role_is_active(s, key, meta, facts, 0);
    lemma_role_is_active(s, key, meta, facts, 1);
    lemma_role_is_active(s, key, meta, facts, 2);
}

/// SR-8. Each meet gives its own value: the account is the winner, and the
/// only layer that limits the result.
proof fn lemma_sr8_each_tighter(key: Seq<char>, meta: MetaModel, facts: Facts)
    requires
        meta.max_scope is Account,
        meta.merge is TightenOnly,
        meta.order == Some(SafeOrder::Enum),
        !meta.on_homeserver,
        in_scopes(meta.nonempty_scopes, Scope::Application),
        in_scopes(meta.nonempty_scopes, Scope::Profile),
        in_scopes(meta.nonempty_scopes, Scope::Account),
    ensures
        ({
            let s = example_three(key, 2, 1, 0);
            &&& spec_resolve(s, key, meta, facts).value == ValueModel::Enum(0)
            &&& spec_role(s, key, meta, facts, 0) == Role::Overridden
            &&& spec_role(s, key, meta, facts, 1) == Role::Overridden
            &&& spec_role(s, key, meta, facts, 2) == Role::Winner { tightened: true }
        }),
{
    let s = example_three(key, 2, 1, 0);
    lemma_three_steps(key, meta, facts, 2, 1, 0);
    let t1 = trace(s.take(1), key, meta, facts);
    let t2 = trace(s.take(2), key, meta, facts);
    let t3 = trace(s, key, meta, facts);
    assert(t1.v.acc == ValueModel::Enum(2) && t1.v.anchored && t1.winner == Some(0int));
    assert(t1.tightened.len() == 0 && t1.clamped.len() == 0 && t1.merged.len() == 0);
    assert(t2.v.acc == ValueModel::Enum(1) && t2.winner == Some(1int));
    assert(t2.tightened == seq![1int] && t2.clamped.len() == 0);
    assert(t3.v.acc == ValueModel::Enum(0) && t3.winner == Some(2int));
    assert(t3.tightened == seq![2int] && t3.clamped.len() == 0 && t3.merged.len() == 0);
    lemma_role_is_active(s, key, meta, facts, 0);
    lemma_role_is_active(s, key, meta, facts, 1);
    lemma_role_is_active(s, key, meta, facts, 2);
}

/// SR-3, SR-8, in values: the audit of the frozen spec (2026-12-19, finding
/// 1). `security.encryption.receive_from` is `tighten-only`, ordered `cross-signed`
/// (0) ⊑ `cross-signed-or-legacy` (1) ⊑ `any-device` (2). The application
/// says 1, which anchors. A layer saying 2 is not applied, so it is met and
/// clamped, and a layer saying 0 gives the value, so it is the winner and
/// limits it, in whichever order the profile and the account hold them:
/// the clamp of a layer stays when a later meet makes another the winner.
/// When the application says 2, the profile 1 and the account 0, each meet
/// gives its own value: the account is the winner and the only layer that
/// limits the result, and the profile, whose limit the account's value is
/// safer than, is overridden like the application (re-audit of the amended
/// spec, 2026-12-19, finding 2).
pub proof fn lemma_sr8_a_clamp_stays_under_a_later_winner(
    key: Seq<char>,
    meta: MetaModel,
    facts: Facts,
)
    requires
        meta.max_scope is Account,
        meta.merge is TightenOnly,
        meta.order == Some(SafeOrder::Enum),
        !meta.on_homeserver,
        in_scopes(meta.nonempty_scopes, Scope::Application),
        in_scopes(meta.nonempty_scopes, Scope::Profile),
        in_scopes(meta.nonempty_scopes, Scope::Account),
    ensures
        ({
            let looser_first = example_three(key, 1, 2, 0);
            let tighter_first = example_three(key, 1, 0, 2);
            let each_tighter = example_three(key, 2, 1, 0);
            &&& spec_resolve(looser_first, key, meta, facts).value == ValueModel::Enum(0)
            &&& spec_role(looser_first, key, meta, facts, 0) == Role::Overridden
            &&& spec_role(looser_first, key, meta, facts, 1) == Role::Met {
                tightened: false,
                clamped: true,
            }
            &&& spec_role(looser_first, key, meta, facts, 2) == Role::Winner { tightened: true }
            &&& spec_resolve(tighter_first, key, meta, facts).value == ValueModel::Enum(0)
            &&& spec_role(tighter_first, key, meta, facts, 0) == Role::Overridden
            &&& spec_role(tighter_first, key, meta, facts, 1) == Role::Winner { tightened: true }
            &&& spec_role(tighter_first, key, meta, facts, 2) == Role::Met {
                tightened: false,
                clamped: true,
            }
            &&& spec_resolve(each_tighter, key, meta, facts).value == ValueModel::Enum(0)
            &&& spec_role(each_tighter, key, meta, facts, 0) == Role::Overridden
            &&& spec_role(each_tighter, key, meta, facts, 1) == Role::Overridden
            &&& spec_role(each_tighter, key, meta, facts, 2) == Role::Winner { tightened: true }
        }),
{
    lemma_sr8_looser_then_tighter(key, meta, facts);
    lemma_sr8_tighter_then_looser(key, meta, facts);
    lemma_sr8_each_tighter(key, meta, facts);
}

/// SR-3, SR-8, in values: the third audit of the spec (2026-12-19). A
/// clamp stays under every later winner, not only the next one. An
/// `enum`-ordered `tighten-only` setting: a conditional default says 2,
/// which anchors; the application's 3 is not applied, so it is met and
/// clamped; the profile's 1 and then the account's 0 each give their own
/// value. The account is the winner, the default and the profile are
/// overridden, and the application stays clamped.
pub proof fn lemma_sr8_a_clamp_stays_under_every_later_winner(
    key: Seq<char>,
    meta: MetaModel,
    facts: Facts,
)
    requires
        meta.max_scope is Account,
        meta.merge is TightenOnly,
        meta.order == Some(SafeOrder::Enum),
        !meta.on_homeserver,
        in_scopes(meta.nonempty_scopes, Scope::Default),
        in_scopes(meta.nonempty_scopes, Scope::Application),
        in_scopes(meta.nonempty_scopes, Scope::Profile),
        in_scopes(meta.nonempty_scopes, Scope::Account),
    ensures
        ({
            let s = seq![
                Placed {
                    layer: example_layer(Scope::Default, None, key, ValueModel::Enum(2)),
                    trusted: true,
                },
            ] + example_three(key, 3, 1, 0);
            &&& spec_resolve(s, key, meta, facts).value == ValueModel::Enum(0)
            &&& spec_role(s, key, meta, facts, 0) == Role::Overridden
            &&& spec_role(s, key, meta, facts, 1) == Role::Met { tightened: false, clamped: true }
            &&& spec_role(s, key, meta, facts, 2) == Role::Overridden
            &&& spec_role(s, key, meta, facts, 3) == Role::Winner { tightened: true }
        }),
{
    let s = seq![
        Placed {
            layer: example_layer(Scope::Default, None, key, ValueModel::Enum(2)),
            trusted: true,
        },
    ] + example_three(key, 3, 1, 0);
    lemma_example_contributes(Scope::Default, None, key, ValueModel::Enum(2), true, meta, facts);
    lemma_example_contributes(
        Scope::Application,
        None,
        key,
        ValueModel::Enum(3),
        true,
        meta,
        facts,
    );
    lemma_example_contributes(Scope::Profile, None, key, ValueModel::Enum(1), true, meta, facts);
    lemma_example_contributes(Scope::Account, None, key, ValueModel::Enum(0), true, meta, facts);
    assert(s.len() == 4);
    assert(s[1] == example_three(key, 3, 1, 0)[0]);
    assert(s[2] == example_three(key, 3, 1, 0)[1]);
    assert(s[3] == example_three(key, 3, 1, 0)[2]);
    lemma_contains_literals(1int, 1int, 1int, 0int);
    lemma_contains_literals(1int, 1int, 1int, 1int);
    lemma_contains_literals(1int, 1int, 1int, 2int);
    lemma_contains_literals(1int, 1int, 1int, 3int);
    lemma_contains_literals(3int, 3int, 3int, 0int);
    lemma_contains_literals(3int, 3int, 3int, 1int);
    lemma_contains_literals(3int, 3int, 3int, 2int);
    lemma_contains_literals(3int, 3int, 3int, 3int);
    lemma_trace_prefixes(s, key, meta, facts);
    lemma_trace_is_the_fold(s, key, meta, facts);
    lemma_trace_step(s, key, meta, facts, 1);
    let t1 = trace(s.take(1), key, meta, facts);
    lemma_trace_step(s, key, meta, facts, 2);
    let t2 = trace(s.take(2), key, meta, facts);
    lemma_trace_step(s, key, meta, facts, 3);
    let t3 = trace(s.take(3), key, meta, facts);
    lemma_trace_step(s, key, meta, facts, 4);
    let t4 = trace(s.take(4), key, meta, facts);
    assert(t1.v.acc == ValueModel::Enum(2) && t1.v.anchored && t1.winner == Some(0int));
    assert(t1.tightened.len() == 0 && t1.clamped.len() == 0 && t1.merged.len() == 0);
    assert(t2.v.acc == ValueModel::Enum(2) && t2.winner == Some(0int));
    assert(t2.tightened.len() == 0 && t2.clamped == seq![1int]);
    assert(t3.v.acc == ValueModel::Enum(1) && t3.winner == Some(2int));
    assert(t3.tightened == seq![2int] && t3.clamped == seq![1int]);
    assert(t4.v.acc == ValueModel::Enum(0) && t4.winner == Some(3int));
    assert(t4.tightened == seq![3int] && t4.clamped == seq![1int] && t4.merged.len() == 0);
    lemma_role_is_active(s, key, meta, facts, 0);
    lemma_role_is_active(s, key, meta, facts, 1);
    lemma_role_is_active(s, key, meta, facts, 2);
    lemma_role_is_active(s, key, meta, facts, 3);
}

/// SR-8. The reports hold one entry for every layer that defines the key.
pub proof fn lemma_sr8_every_defining_layer_is_reported(
    s: Seq<Placed>,
    key: Seq<char>,
    meta: MetaModel,
    facts: Facts,
    n: int,
    at: int,
)
    requires
        0 <= at < n <= s.len(),
        defines(s[at], key),
    ensures
        spec_reports(s, key, meta, facts, n).contains(spec_report(s, key, meta, facts, at)),
    decreases n,
{
    let reports = spec_reports(s, key, meta, facts, n);
    if at == n - 1 {
        assert(reports[reports.len() - 1] == spec_report(s, key, meta, facts, at));
    } else {
        lemma_sr8_every_defining_layer_is_reported(s, key, meta, facts, n - 1, at);
        let rest = spec_reports(s, key, meta, facts, n - 1);
        let j = choose|j: int|
            0 <= j < rest.len() && rest[j] == spec_report(s, key, meta, facts, at);
        assert(reports[j] == spec_report(s, key, meta, facts, at));
    }
}

/// A sorted stack without its last layer is sorted.
proof fn lemma_drop_last_stays_ordered(s: Seq<Placed>)
    requires
        strictly_ordered(s),
        s.len() > 0,
    ensures
        strictly_ordered(s.drop_last()),
{
    let d = s.drop_last();
    assert forall|i: int, j: int| #![trigger d[i], d[j]] 0 <= i < j < d.len() implies key_rank(
        d[i].layer.key,
    ) < key_rank(d[j].layer.key) by {
        assert(d[i] == s[i] && d[j] == s[j]);
    }
}

/// Two sorted stacks that hold the same layers end with the same layer.
proof fn lemma_last_layers_agree(x: Seq<Placed>, y: Seq<Placed>)
    requires
        strictly_ordered(x),
        strictly_ordered(y),
        x.len() > 0,
        forall|r: int| 0 <= r < x.len() ==> holds(y, (#[trigger] x[r]).layer),
        forall|r: int| 0 <= r < y.len() ==> holds(x, (#[trigger] y[r]).layer),
    ensures
        y.len() > 0,
        x.last().layer == y.last().layer,
{
    let lx = x.len() - 1;
    assert(holds(y, x[lx].layer));
    let ry = choose|r: int| 0 <= r < y.len() && (#[trigger] y[r]).layer == x[lx].layer;
    let ly = y.len() - 1;
    assert(holds(x, y[ly].layer));
    let rx = choose|r: int| 0 <= r < x.len() && (#[trigger] x[r]).layer == y[ly].layer;
    if ry < ly {
        assert(key_rank(y[ry].layer.key) < key_rank(y[ly].layer.key));
    }
    if rx < lx {
        assert(key_rank(x[rx].layer.key) < key_rank(x[lx].layer.key));
    }
}

/// When two sorted stacks end with the same layer, every other layer of the
/// first that the second holds is among the second's other layers.
proof fn lemma_rest_is_held_by_the_rest(x: Seq<Placed>, y: Seq<Placed>)
    requires
        strictly_ordered(x),
        strictly_ordered(y),
        x.len() > 0,
        y.len() > 0,
        x.last().layer == y.last().layer,
        forall|r: int| 0 <= r < x.len() ==> holds(y, (#[trigger] x[r]).layer),
    ensures
        forall|r: int|
            0 <= r < x.drop_last().len() ==> holds(
                y.drop_last(),
                (#[trigger] x.drop_last()[r]).layer,
            ),
{
    let dx = x.drop_last();
    let dy = y.drop_last();
    let lx = x.len() - 1;
    let ly = y.len() - 1;
    assert forall|r: int| 0 <= r < dx.len() implies holds(dy, (#[trigger] dx[r]).layer) by {
        assert(dx[r] == x[r]);
        assert(holds(y, x[r].layer));
        let q = choose|q: int| 0 <= q < y.len() && (#[trigger] y[q]).layer == x[r].layer;
        assert(key_rank(x[r].layer.key) < key_rank(x[lx].layer.key));
        assert(q != ly);
        assert(dy[q].layer == x[r].layer);
    }
}

/// Two sorted stacks that hold the same layers hold them at the same
/// positions.
pub(super) proof fn lemma_same_layers_same_positions(x: Seq<Placed>, y: Seq<Placed>)
    requires
        strictly_ordered(x),
        strictly_ordered(y),
        forall|r: int| 0 <= r < x.len() ==> holds(y, (#[trigger] x[r]).layer),
        forall|r: int| 0 <= r < y.len() ==> holds(x, (#[trigger] y[r]).layer),
    ensures
        x.len() == y.len(),
        forall|r: int| 0 <= r < x.len() ==> (#[trigger] x[r]).layer == y[r].layer,
    decreases x.len(),
{
    hide(strictly_ordered);
    if x.len() == 0 {
        if y.len() > 0 {
            assert(holds(x, y[0].layer));
        }
    } else {
        lemma_last_layers_agree(x, y);
        let dx = x.drop_last();
        let dy = y.drop_last();
        lemma_drop_last_stays_ordered(x);
        lemma_drop_last_stays_ordered(y);
        lemma_rest_is_held_by_the_rest(x, y);
        lemma_rest_is_held_by_the_rest(y, x);
        lemma_same_layers_same_positions(dx, dy);
        assert forall|r: int| 0 <= r < x.len() implies (#[trigger] x[r]).layer == y[r].layer by {
            if r < x.len() - 1 {
                assert(dx[r] == x[r]);
                assert(dy[r] == y[r]);
            }
        }
    }
}

/// SR-14, SR-18, D530, in values: configuration.md's example of a zoom for
/// one system. A `replace` setting without a safety order, whose max scope
/// is `profile`, has the default 90 and three layers at the `application`
/// scope: the plain value 100, 125 in `[os=windows]`, and 150 in
/// `[dm][os=windows]`, which may not set it. On Windows the result is 125,
/// from the `[os=windows]` block, in a direct chat as in no room; on Linux
/// and on macOS it is the plain 100.
pub proof fn lemma_sr14_a_value_for_one_system(
    key: Seq<char>,
    meta: MetaModel,
    none: CondSet,
    facts: Facts,
)
    requires
        meta.max_scope is Profile,
        meta.merge is Replace,
        meta.order is None,
        meta.default == ValueModel::Int(90),
        !meta.on_homeserver,
        !meta.restricted,
        in_scopes(meta.nonempty_scopes, Scope::Application),
        !none.dm && !none.encrypted && !none.favourite && !none.invite && !none.low_priority
            && !none.linux && !none.macos && !none.windows && !none.public && !none.thread,
    ensures
        ({
            let windows = CondSet { windows: true, ..none };
            let in_dm = CondSet { dm: true, ..windows };
            let layer = |condition: Option<CondSet>, zoom: i64, trusted: bool|
                Placed {
                    layer: example_layer(Scope::Application, condition, key, ValueModel::Int(zoom)),
                    trusted,
                };
            let s = seq![
                layer(None, 100, true),
                layer(Some(windows), 125, true),
                layer(Some(in_dm), 150, false),
            ];
            &&& strictly_ordered(s)
            &&& facts.os is Windows ==> spec_resolve(s, key, meta, facts).value == ValueModel::Int(
                125,
            ) && spec_role(s, key, meta, facts, 1) == Role::Winner { tightened: false }
            &&& !(facts.os is Windows) ==> spec_resolve(s, key, meta, facts).value
                == ValueModel::Int(100) && spec_role(s, key, meta, facts, 1) == Role::Inactive
            &&& spec_role(s, key, meta, facts, 2) == Role::Ignored(Ignored::BlockContent)
        }),
{
    let windows = CondSet { windows: true, ..none };
    let in_dm = CondSet { dm: true, ..windows };
    let layer = |condition: Option<CondSet>, zoom: i64, trusted: bool|
        Placed {
            layer: example_layer(Scope::Application, condition, key, ValueModel::Int(zoom)),
            trusted,
        };
    let s = seq![
        layer(None, 100, true),
        layer(Some(windows), 125, true),
        layer(Some(in_dm), 150, false),
    ];
    reveal(key_rank);
    lemma_trace_prefixes(s, key, meta, facts);
    lemma_trace_is_the_fold(s, key, meta, facts);
    lemma_trace_step(s, key, meta, facts, 2);
}

/// SR-27, D530, in values: an edit of the zoom that has one value for every
/// system and one for Windows. The application file has the plain value 100
/// and 125 in `[os=windows]`. On Windows an edit goes to the block: 150
/// written there is in force, 150 written to the plain value would leave 125
/// in force, and a reset of the block brings back the plain 100. On Linux and
/// macOS it goes to the plain value, 150 there is in force, and an edit of the
/// block changes nothing. Neither `[dm][os=windows]`, `[os=linux]` nor
/// `[os=linux][os=windows]` is where an edit on Windows goes.
pub proof fn lemma_sr27_a_zoom_edited_on_windows(
    key: Seq<char>,
    meta: MetaModel,
    none: CondSet,
    facts: Facts,
)
    requires
        meta.max_scope is Profile,
        meta.merge is Replace,
        meta.order is None,
        meta.default == ValueModel::Int(90),
        !meta.on_homeserver,
        !meta.restricted,
        in_scopes(meta.nonempty_scopes, Scope::Application),
        !none.dm && !none.encrypted && !none.favourite && !none.invite && !none.low_priority
            && !none.linux && !none.macos && !none.windows && !none.public && !none.thread,
    ensures
        ({
            let windows = CondSet { windows: true, ..none };
            let linux = CondSet { linux: true, ..none };
            let in_dm = CondSet { dm: true, ..windows };
            let both = CondSet { linux: true, ..windows };
            &&& spec_edit_block(seq![windows], System::Windows) == Some(windows)
            &&& spec_edit_block(seq![windows], System::Linux) is None
            &&& spec_edit_block(seq![windows], System::MacOs) is None
            &&& spec_edit_block(seq![in_dm, linux, both], System::Windows) is None
            &&& spec_edit_block(seq![in_dm, linux, both, windows], System::Windows) == Some(windows)
            &&& spec_edit_block(seq![in_dm, linux, both, windows], System::Linux) == Some(linux)
            &&& spec_edit_block(Seq::empty(), System::Windows) is None
        }),
        ({
            let windows = CondSet { windows: true, ..none };
            let layer = |condition: Option<CondSet>, zoom: i64|
                Placed {
                    layer: example_layer(Scope::Application, condition, key, ValueModel::Int(zoom)),
                    trusted: true,
                };
            let s = seq![layer(None, 100), layer(Some(windows), 125)];
            let set = EditModel::Set(ValueModel::Int(150));
            let zoom_after = |at: int, op: EditModel|
                spec_resolve(spec_edit(s, at, key, op), key, meta, facts).value;
            &&& facts.os is Windows ==> zoom_after(1, set) == ValueModel::Int(150)
            &&& facts.os is Windows ==> zoom_after(0, set) == ValueModel::Int(125)
            &&& facts.os is Windows ==> zoom_after(1, EditModel::Remove) == ValueModel::Int(100)
            &&& !(facts.os is Windows) ==> zoom_after(0, set) == ValueModel::Int(150)
            &&& !(facts.os is Windows) ==> zoom_after(1, set) == ValueModel::Int(100)
        }),
{
    let windows = CondSet { windows: true, ..none };
    assert(seq![windows][0] == windows);
    let layer = |condition: Option<CondSet>, zoom: i64|
        Placed {
            layer: example_layer(Scope::Application, condition, key, ValueModel::Int(zoom)),
            trusted: true,
        };
    let s = seq![layer(None, 100), layer(Some(windows), 125)];
    let v = ValueModel::Int(150);
    let set = EditModel::Set(v);
    if facts.os is Windows {
        let reset = spec_edit(s, 1, key, EditModel::Remove);
        lemma_sr1_replace_takes_the_highest_layer(reset, key, meta, facts, 0);
    } else {
        lemma_sr5_set_gives_the_value(s, 0, key, v, meta, facts);
        lemma_sr1_replace_takes_the_highest_layer(spec_edit(s, 1, key, set), key, meta, facts, 0);
    }
}

/// SR-9. Storage-order independence. Two lists that hold the same layers, in
/// any order, give the same stack, so `resolve` gives the same result for
/// every permutation of the layers passed to `LayerStack::new`.
pub proof fn lemma_sr9_storage_order_independent(
    a: Seq<LayerModel>,
    b: Seq<LayerModel>,
    stack_a: Seq<Placed>,
    stack_b: Seq<Placed>,
    chain: ChainModel,
)
    requires
        is_stack_of(stack_a, a, chain),
        is_stack_of(stack_b, b, chain),
        forall|layer: LayerModel| a.contains(layer) <==> b.contains(layer),
    ensures
        stack_a == stack_b,
        forall|key: Seq<char>, meta: MetaModel, facts: Facts|
            spec_resolve(stack_a, key, meta, facts) == spec_resolve(stack_b, key, meta, facts),
{
    assert forall|r: int| 0 <= r < stack_a.len() implies holds(
        stack_b,
        (#[trigger] stack_a[r]).layer,
    ) by {
        let layer = stack_a[r].layer;
        assert(b.contains(layer));
        let i = choose|i: int| 0 <= i < b.len() && b[i] == layer;
        assert(holds(stack_b, b[i]));
    }
    assert forall|r: int| 0 <= r < stack_b.len() implies holds(
        stack_a,
        (#[trigger] stack_b[r]).layer,
    ) by {
        let layer = stack_b[r].layer;
        assert(a.contains(layer));
        let i = choose|i: int| 0 <= i < a.len() && a[i] == layer;
        assert(holds(stack_a, a[i]));
    }
    lemma_same_layers_same_positions(stack_a, stack_b);
    assert forall|r: int| 0 <= r < stack_a.len() implies stack_a[r] == stack_b[r] by {
        assert(stack_a[r].layer == stack_b[r].layer);
        assert(stack_a[r].trusted == spec_trusted(stack_a[r].layer.key, chain));
        assert(stack_b[r].trusted == spec_trusted(stack_b[r].layer.key, chain));
    }
    assert(stack_a =~= stack_b);
}

/// One step of the two folds SR-11 compares, for a layer both stacks hold.
proof fn lemma_shared_step_never_loosens(meta: MetaModel, with: VState, without: VState, step: Step)
    requires
        meta.order is Some,
        never_looser(meta.order->0, with, without),
    ensures
        never_looser(meta.order->0, vstep(meta, with, step), vstep(meta, without, step)),
{
    let order = meta.order->0;
    let kind_with = step_kind(meta, with.anchored, step);
    let kind_without = step_kind(meta, without.anchored, step);
    if kind_with is Meet && kind_without is Meet {
        lemma_meet_is_monotone(order, with.acc, without.acc, step.value);
    } else if kind_with is Meet {
        lemma_meet_is_lower_bound(order, with.acc, step.value);
    } else {
        lemma_safe_reflexive(order, step.value);
    }
}

/// SR-11, over the two folds.
proof fn lemma_dropping_untrusted_layers_never_tightens(
    with: Seq<Placed>,
    kept: spec_fn(Placed) -> bool,
    key: Seq<char>,
    meta: MetaModel,
    facts: Facts,
)
    requires
        meta.order is Some,
        forall|i: int| 0 <= i < with.len() && (#[trigger] with[i]).trusted ==> kept(with[i]),
    ensures
        never_looser(
            meta.order->0,
            vfold(meta, steps(with, key, meta, facts)),
            vfold(meta, steps(keep(with, kept), key, meta, facts)),
        ),
    decreases with.len(),
{
    let order = meta.order->0;
    if with.len() == 0 {
        lemma_safe_reflexive(order, meta.default);
    } else {
        let t = with.drop_last();
        let last = with.last();
        assert(last == with[with.len() - 1]);
        assert forall|i: int| 0 <= i < t.len() && (#[trigger] t[i]).trusted implies kept(t[i]) by {
            assert(t[i] == with[i]);
        }
        lemma_dropping_untrusted_layers_never_tightens(t, kept, key, meta, facts);
        let w = vfold(meta, steps(t, key, meta, facts));
        let wo = vfold(meta, steps(keep(t, kept), key, meta, facts));
        match contribution(last, key, meta, facts) {
            Some(step) => {
                lemma_vfold_push(meta, steps(t, key, meta, facts), step);
                if kept(last) {
                    lemma_steps_push(keep(t, kept), last, key, meta, facts);
                    lemma_vfold_push(meta, steps(keep(t, kept), key, meta, facts), step);
                    lemma_shared_step_never_loosens(meta, w, wo, step);
                } else {
                    lemma_meet_is_lower_bound(order, w.acc, step.value);
                    lemma_safe_transitive(order, meet(order, w.acc, step.value), w.acc, wo.acc);
                }
            },
            None => {
                if kept(last) {
                    lemma_steps_push(keep(t, kept), last, key, meta, facts);
                }
            },
        }
    }
}

/// SR-11. Untrusted layers never loosen. For a security-ordered setting of
/// any merge kind, removing any set of untrusted layers from a stack gives a
/// result at least as unsafe: `resolve(with) ⊑ resolve(without)` in the
/// setting's safety order. `kept` says which layers stay, and it keeps every
/// trusted layer.
pub proof fn lemma_sr11_untrusted_layers_never_loosen(
    with: Seq<Placed>,
    kept: spec_fn(Placed) -> bool,
    key: Seq<char>,
    meta: MetaModel,
    facts: Facts,
)
    requires
        meta.order is Some,
        forall|i: int| 0 <= i < with.len() && (#[trigger] with[i]).trusted ==> kept(with[i]),
    ensures
        at_least_as_safe(
            meta.order->0,
            spec_resolve(with, key, meta, facts).value,
            spec_resolve(keep(with, kept), key, meta, facts).value,
        ),
{
    lemma_dropping_untrusted_layers_never_tightens(with, kept, key, meta, facts);
}

/// SR-12. Profile locality. Two stacks of the same context under two
/// profiles hold the same layers outside the profile scope. If the two
/// profile chains contribute the same to a key, the key resolves to the same
/// value: changing the profile changes a setting's result only if the two
/// profiles' layers differ for that key.
///
/// The result of `resolve` is a function of the stack, which holds the
/// layers of the profile the account belongs to (D37). No window is among
/// its inputs, so one account has one result for every setting whatever
/// window shows it.
pub proof fn lemma_sr12_profile_locality(
    a: Seq<Placed>,
    b: Seq<Placed>,
    key: Seq<char>,
    meta: MetaModel,
    facts: Facts,
)
    requires
        strictly_ordered(a),
        strictly_ordered(b),
        keep(a, not_profile()) == keep(b, not_profile()),
        steps(keep(a, is_profile()), key, meta, facts) == steps(
            keep(b, is_profile()),
            key,
            meta,
            facts,
        ),
    ensures
        spec_resolve(a, key, meta, facts) == spec_resolve(b, key, meta, facts),
{
    lemma_profile_layers_are_one_block(a);
    lemma_profile_layers_are_one_block(b);
    lemma_keep_twice(a, not_profile(), below_profile());
    lemma_keep_twice(b, not_profile(), below_profile());
    lemma_keep_twice(a, not_profile(), above_profile());
    lemma_keep_twice(b, not_profile(), above_profile());
    let low = keep(a, below_profile());
    let high = keep(a, above_profile());
    let mid_a = keep(a, is_profile());
    let mid_b = keep(b, is_profile());
    lemma_steps_concat(low, mid_a, key, meta, facts);
    lemma_steps_concat(low + mid_a, high, key, meta, facts);
    lemma_steps_concat(low, mid_b, key, meta, facts);
    lemma_steps_concat(low + mid_b, high, key, meta, facts);
}

/// SR-12. A setting with max scope `application` gives the same result
/// under every profile: two stacks that differ only in their profile layers
/// resolve it to the same value.
pub proof fn lemma_sr12_application_settings_ignore_the_profile(
    a: Seq<Placed>,
    b: Seq<Placed>,
    key: Seq<char>,
    meta: MetaModel,
    facts: Facts,
)
    requires
        meta.max_scope is Application,
        keep(a, not_profile()) == keep(b, not_profile()),
    ensures
        spec_resolve(a, key, meta, facts) == spec_resolve(b, key, meta, facts),
{
    lemma_silent_layers_drop(a, not_profile(), key, meta, facts);
    lemma_silent_layers_drop(b, not_profile(), key, meta, facts);
}

/// SR-13. Trust is derived from the layer's key and the chain. A layer of
/// plain values outside the space scope is trusted; a space layer is trusted
/// exactly when every hop from the context to its space was selected by a
/// pin, and its block, if it is one, holds no untrusted condition; and a
/// block holding `[dm]`, `[encrypted]`, `[public]` or `[invite]` is
/// untrusted in whichever scope it appears, while one holding only
/// `[low_priority]`, `[favourite]`, `[thread]` and the operating system is
/// not made untrusted by them. So a block that asks for the system alone is
/// trusted exactly where plain values are (D530).
pub proof fn lemma_sr13_trust_is_derived(key: LayerKey, chain: ChainModel)
    ensures
        key.condition is None && !(key.scope is Space) ==> spec_trusted(key, chain),
        key.scope is Space && key.condition is None ==> (spec_trusted(key, chain)
            <==> super::chain::pinned_through(chain, key.depth as int)),
        key.condition is Some && (key.condition->0.dm || key.condition->0.encrypted
            || key.condition->0.public || key.condition->0.invite) ==> !spec_trusted(key, chain),
        key.condition is Some && !(key.scope is Space) && !key.condition->0.dm
            && !key.condition->0.encrypted && !key.condition->0.public && !key.condition->0.invite
            ==> spec_trusted(key, chain),
        key.condition is Some && system_alone(key.condition->0) ==> (spec_trusted(key, chain)
            <==> spec_trusted(LayerKey { condition: None, ..key }, chain)),
{
}

/// SR-13, SR-22. Session layers, the command line among them, and policy
/// layers of plain values are trusted.
pub proof fn lemma_sr22_command_line_is_trusted(key: LayerKey, chain: ChainModel)
    requires
        key.scope is Session || key.scope is Policy,
        key.condition is None,
    ensures
        spec_trusted(key, chain),
{
}

/// SR-14. Permission. A layer that is not `permitted` for a setting never
/// affects the result: dropping any set of such layers from a stack leaves
/// the result as it was. `kept` says which layers stay.
pub proof fn lemma_sr14_unpermitted_layers_never_affect_the_result(
    s: Seq<Placed>,
    kept: spec_fn(Placed) -> bool,
    key: Seq<char>,
    meta: MetaModel,
    facts: Facts,
)
    requires
        forall|i: int|
            0 <= i < s.len() && !kept(#[trigger] s[i]) && defines(s[i], key) ==> !permitted(
                meta,
                s[i].layer.key,
                value_at(s[i], key),
            ),
    ensures
        spec_resolve(keep(s, kept), key, meta, facts) == spec_resolve(s, key, meta, facts),
{
    lemma_silent_layers_drop(s, kept, key, meta, facts);
}

/// SR-14. `inspect` lists a layer that may not set the setting as ignored,
/// with the reason `permits` gives, and a non-empty value outside the
/// setting's `nonempty_scopes` as `nonempty-scope`.
pub proof fn lemma_sr14_inspect_names_the_reason(
    s: Seq<Placed>,
    key: Seq<char>,
    meta: MetaModel,
    facts: Facts,
    at: int,
)
    requires
        0 <= at < s.len(),
        defines(s[at], key),
    ensures
        spec_reports(s, key, meta, facts, s.len() as int).contains(
            spec_report(s, key, meta, facts, at),
        ),
        spec_permits(meta, s[at].layer.key) matches Permit::Never(reason) ==> spec_role(
            s,
            key,
            meta,
            facts,
            at,
        ) == Role::Ignored(reason),
        spec_permits(meta, s[at].layer.key) is EmptyOnly && !is_empty_set(value_at(s[at], key))
            ==> spec_role(s, key, meta, facts, at) == Role::Ignored(Ignored::NonEmptyScope),
        spec_role(s, key, meta, facts, at) is Ignored <==> !permitted(
            meta,
            s[at].layer.key,
            value_at(s[at], key),
        ),
        permitted(meta, s[at].layer.key, value_at(s[at], key)) && applies(s[at].layer.key, facts)
            ==> spec_role(s, key, meta, facts, at) == active_role(trace(s, key, meta, facts), at),
{
    lemma_sr8_every_defining_layer_is_reported(s, key, meta, facts, s.len() as int, at);
}

/// SR-21. Non-empty scopes. For an allow-list setting whose default is the
/// empty set and whose `nonempty_scopes` is `S`, the result is not the empty
/// set only if some trusted layer whose scope is in `S` defines a value for
/// the key that is not the empty set. So no layer outside `S`, a policy
/// layer or the derived policy values included, can make the result
/// non-empty: a policy file can pin such a set to empty and cannot grant a
/// member of it.
pub proof fn lemma_sr21_nonempty_needs_a_trusted_layer_in_scope(
    s: Seq<Placed>,
    key: Seq<char>,
    meta: MetaModel,
    facts: Facts,
)
    requires
        meta.order == Some(SafeOrder::Subset),
        is_empty_set(meta.default),
    ensures
        !is_empty_set(spec_resolve(s, key, meta, facts).value) ==> exists|i: int|
            0 <= i < s.len() && (#[trigger] s[i]).trusted && in_scopes(
                meta.nonempty_scopes,
                s[i].layer.key.scope,
            ) && contribution(s[i], key, meta, facts) is Some && !is_empty_set(value_at(s[i], key)),
    decreases s.len(),
{
    if s.len() > 0 {
        let t = s.drop_last();
        let last = s.last();
        assert(last == s[s.len() - 1]);
        lemma_sr21_nonempty_needs_a_trusted_layer_in_scope(t, key, meta, facts);
        let before = spec_resolve(t, key, meta, facts).value;
        let after = spec_resolve(s, key, meta, facts).value;
        match contribution(last, key, meta, facts) {
            Some(step) => {
                lemma_vfold_push(meta, steps(t, key, meta, facts), step);
                let state = vfold(meta, steps(t, key, meta, facts));
                if step_kind(meta, state.anchored, step) is Meet {
                    if is_empty_set(before) {
                        lemma_subset_meet_keeps_empty(before, step.value);
                    }
                }
            },
            None => {},
        }
        if !is_empty_set(after) && !is_empty_set(before) {
            let i = choose|i: int|
                0 <= i < t.len() && (#[trigger] t[i]).trusted && in_scopes(
                    meta.nonempty_scopes,
                    t[i].layer.key.scope,
                ) && contribution(t[i], key, meta, facts) is Some && !is_empty_set(
                    value_at(t[i], key),
                );
            assert(t[i] == s[i]);
        }
    }
}

/// SR-21. A layer outside a setting's `nonempty_scopes`, whatever its scope
/// and source, may set the setting to the empty set at most.
pub proof fn lemma_sr21_layers_outside_the_scopes_cannot_grant(
    meta: MetaModel,
    key: LayerKey,
    v: ValueModel,
)
    requires
        !in_scopes(meta.nonempty_scopes, key.scope),
        permitted(meta, key, v),
    ensures
        is_empty_set(v),
{
}

/// SR-0. `LayerStack::new` accepts a list of layers exactly when no two
/// layers share `(scope, depth, condition, source)`, no layer defines a key
/// twice, no policy layer holds a condition block, every space and room
/// layer belongs to the chain's context, every pinned hop of the chain
/// matches the layers (SR-13), no layer has a depth its scope does not use
/// (SR-25), and no policy layer has a source that is no policy (SR-26). Each
/// reason is given exactly when its check is the first to fail.
pub proof fn lemma_sr0_accepted_exactly_when_the_checks_pass(
    input: Seq<LayerModel>,
    chain: ChainModel,
)
    ensures
        ({
            let error = first_error(input, chain);
            &&& error is None <==> !shares_key(input) && !some_repeats(input) && !some_policy_block(
                input,
            ) && !some_unbound(input, chain) && pins_match(input, chain) && !some_stray_depth(input)
                && !some_stray_policy(input)
            &&& error == Some(StackError::DuplicateLayer) <==> shares_key(input)
            &&& error == Some(StackError::RepeatedKey) <==> !shares_key(input) && some_repeats(
                input,
            )
            &&& error == Some(StackError::PolicyBlock) <==> !shares_key(input) && !some_repeats(
                input,
            ) && some_policy_block(input)
            &&& error == Some(StackError::ChainMismatch) <==> !shares_key(input) && !some_repeats(
                input,
            ) && !some_policy_block(input) && some_unbound(input, chain)
            &&& error == Some(StackError::PinMismatch) <==> !shares_key(input) && !some_repeats(
                input,
            ) && !some_policy_block(input) && !some_unbound(input, chain) && !pins_match(
                input,
                chain,
            )
            &&& error == Some(StackError::StrayDepth) <==> !shares_key(input) && !some_repeats(
                input,
            ) && !some_policy_block(input) && !some_unbound(input, chain) && pins_match(
                input,
                chain,
            ) && some_stray_depth(input)
            &&& error == Some(StackError::StrayPolicy) <==> !shares_key(input) && !some_repeats(
                input,
            ) && !some_policy_block(input) && !some_unbound(input, chain) && pins_match(
                input,
                chain,
            ) && !some_stray_depth(input) && some_stray_policy(input)
        }),
{
}

/// SR-0, SR-7. A stack built from a list of layers applies them
/// scope-major: every layer of a scope precedes every layer of a
/// higher-precedence scope.
pub proof fn lemma_sr7_stack_applies_scope_major(s: Seq<Placed>)
    requires
        strictly_ordered(s),
    ensures
        forall|i: int, j: int|
            #![trigger s[i], s[j]]
            0 <= i < s.len() && 0 <= j < s.len() && scope_rank(s[i].layer.key.scope) < scope_rank(
                s[j].layer.key.scope,
            ) ==> i < j,
{
    assert forall|i: int, j: int|
        #![trigger s[i], s[j]]
        0 <= i < s.len() && 0 <= j < s.len() && scope_rank(s[i].layer.key.scope) < scope_rank(
            s[j].layer.key.scope,
        ) implies i < j by {
        if j < i {
            assert(key_rank(s[j].layer.key) < key_rank(s[i].layer.key));
            lemma_later_layers_have_no_lower_scope(s[j].layer.key, s[i].layer.key);
        }
    }
}

/// What the checks of one list of layers say of a list that holds some of
/// its layers, each once.
proof fn lemma_checks_of_a_rearrangement(
    a: Seq<LayerModel>,
    b: Seq<LayerModel>,
    from: Seq<int>,
    chain: ChainModel,
)
    requires
        rearranged(a, b, from),
    ensures
        shares_key(b) ==> shares_key(a),
        some_repeats(b) ==> some_repeats(a),
        some_policy_block(b) ==> some_policy_block(a),
        some_unbound(b, chain) ==> some_unbound(a, chain),
        pins_match(b, chain) ==> pins_match(a, chain),
        some_stray_depth(b) ==> some_stray_depth(a),
        some_stray_policy(b) ==> some_stray_policy(a),
{
    if shares_key(b) {
        let (i, j) = choose|i: int, j: int|
            #![trigger b[i], b[j]]
            0 <= i < j < b.len() && b[i].key == b[j].key;
        assert(from[i] != from[j]);
        let x = from[i];
        let y = from[j];
        assert(a[x] == b[i] && a[y] == b[j]);
        if x < y {
            assert(a[x].key == a[y].key);
        } else {
            assert(a[y].key == a[x].key);
        }
    }
    if some_repeats(b) {
        let i = choose|i: int| 0 <= i < b.len() && repeats_key((#[trigger] b[i]).entries);
        assert(repeats_key(a[from[i]].entries));
    }
    if some_policy_block(b) {
        let i = choose|i: int| 0 <= i < b.len() && policy_block(#[trigger] b[i]);
        assert(policy_block(a[from[i]]));
    }
    if some_unbound(b, chain) {
        let i = choose|i: int| 0 <= i < b.len() && !bound(#[trigger] b[i], chain);
        assert(!bound(a[from[i]], chain));
    }
    if some_stray_depth(b) {
        let i = choose|i: int| 0 <= i < b.len() && stray_depth(#[trigger] b[i]);
        assert(stray_depth(a[from[i]]));
    }
    if some_stray_policy(b) {
        let i = choose|i: int| 0 <= i < b.len() && stray_policy(#[trigger] b[i]);
        assert(stray_policy(a[from[i]]));
    }
    if pins_match(b, chain) {
        assert forall|hop: int|
            0 <= hop < chain.hops.len() && (
            #[trigger] chain.hops[hop]).how is Pin implies pin_confirmed(a, chain, hop) by {
            assert(pin_confirmed(b, chain, hop));
            let i = choose|i: int|
                0 <= i < b.len() && pin_table(#[trigger] b[i], hop) && b[i].settings_parent == Some(
                    chain.hops[hop].space,
                );
            assert(pin_table(a[from[i]], hop));
        }
    }
}

/// SR-9. Whether a list of layers is refused, and why, does not depend on
/// the order the layers are listed in: two lists that are rearrangements of
/// each other get the same answer from `LayerStack::new`.
pub proof fn lemma_sr9_refusal_ignores_the_listing_order(
    a: Seq<LayerModel>,
    b: Seq<LayerModel>,
    a_from_b: Seq<int>,
    b_from_a: Seq<int>,
    chain: ChainModel,
)
    requires
        rearranged(a, b, b_from_a),
        rearranged(b, a, a_from_b),
    ensures
        first_error(a, chain) == first_error(b, chain),
{
    lemma_checks_of_a_rearrangement(a, b, b_from_a, chain);
    lemma_checks_of_a_rearrangement(b, a, a_from_b, chain);
}

/// The checks of a list of one or two layers, each asked of the layers
/// themselves.
proof fn lemma_checks_of_two(a: LayerModel, b: LayerModel, chain: ChainModel)
    ensures
        ({
            let one = seq![a];
            let two = seq![a, b];
            &&& !shares_key(one)
            &&& some_repeats(one) <==> repeats_key(a.entries)
            &&& some_policy_block(one) <==> policy_block(a)
            &&& some_unbound(one, chain) <==> !bound(a, chain)
            &&& some_stray_depth(one) <==> stray_depth(a)
            &&& some_stray_policy(one) <==> stray_policy(a)
            &&& shares_key(two) <==> a.key == b.key
            &&& some_repeats(two) <==> repeats_key(a.entries) || repeats_key(b.entries)
            &&& some_policy_block(two) <==> policy_block(a) || policy_block(b)
            &&& some_unbound(two, chain) <==> !bound(a, chain) || !bound(b, chain)
            &&& some_stray_depth(two) <==> stray_depth(a) || stray_depth(b)
            &&& some_stray_policy(two) <==> stray_policy(a) || stray_policy(b)
        }),
{
    let one = seq![a];
    let two = seq![a, b];
    assert(one[0] == a);
    assert(two[0] == a && two[1] == b);
}

/// SR-25. Which scopes have places, scope by scope: a list of one layer that
/// passes every other check is accepted with a depth at the `profile` and
/// `space` scopes, and at the other six only with depth 0.
pub proof fn lemma_sr25_a_depth_by_scope(layer: LayerModel, chain: ChainModel)
    requires
        layer.entries.len() == 0,
        !policy_block(layer),
        !stray_policy(layer),
        bound(layer, chain),
        pins_match(seq![layer], chain),
    ensures
        ({
            let error = first_error(seq![layer], chain);
            let refused = Some(StackError::StrayDepth);
            &&& layer.key.depth == 0 ==> error is None
            &&& layer.key.scope is Profile ==> error is None
            &&& layer.key.scope is Space ==> error is None
            &&& layer.key.scope is Default && layer.key.depth >= 1 ==> error == refused
            &&& layer.key.scope is Application && layer.key.depth >= 1 ==> error == refused
            &&& layer.key.scope is Account && layer.key.depth >= 1 ==> error == refused
            &&& layer.key.scope is Room && layer.key.depth >= 1 ==> error == refused
            &&& layer.key.scope is Session && layer.key.depth >= 1 ==> error == refused
            &&& layer.key.scope is Policy && layer.key.depth >= 1 ==> error == refused
        }),
{
    lemma_checks_of_two(layer, layer, chain);
}

/// SR-26. Which sources a policy layer has, source by source, and that the
/// rule is about policy layers alone.
pub proof fn lemma_sr26_a_policy_by_source(layer: LayerModel, chain: ChainModel)
    requires
        layer.entries.len() == 0,
        !policy_block(layer),
        !stray_depth(layer),
        bound(layer, chain),
        pins_match(seq![layer], chain),
    ensures
        ({
            let error = first_error(seq![layer], chain);
            let refused = Some(StackError::StrayPolicy);
            &&& !(layer.key.scope is Policy) ==> error is None
            &&& layer.key.scope is Policy && layer.key.source is File ==> error is None
            &&& layer.key.scope is Policy && layer.key.source is MachinePolicy ==> error is None
            &&& layer.key.scope is Policy && layer.key.source is Derived ==> error is None
            &&& layer.key.scope is Policy && layer.key.source is BuiltIn ==> error == refused
            &&& layer.key.scope is Policy && layer.key.source is Sync ==> error == refused
            &&& layer.key.scope is Policy && layer.key.source is CommandLine ==> error == refused
            &&& layer.key.scope is Policy && layer.key.source is Session ==> error == refused
        }),
{
    lemma_checks_of_two(layer, layer, chain);
}

/// SR-4, SR-25, in values: the user's lock file says that calls are on, and
/// the derived policy values, for an account on Tor, that they are off. With
/// a depth on the lock file's layer it would rank above the derived values,
/// and the list is refused. Without one the list is accepted and the derived
/// values rank above it. The same holds of the machine policy file.
pub proof fn lemma_sr25_no_file_outranks_the_derived_values(
    calls: Seq<char>,
    depth: u8,
    source: Source,
)
    requires
        depth >= 1,
        source is File || source is MachinePolicy,
    ensures
        ({
            let chain = ChainModel { room: None, hops: Seq::empty() };
            let policy = |depth: u8, source: Source, on: bool|
                LayerModel {
                    key: LayerKey { scope: Scope::Policy, depth, condition: None, source },
                    table: None,
                    settings_parent: None,
                    entries: seq![(calls, ValueModel::Bool(on))],
                };
            let derived = policy(0, Source::Derived, false);
            &&& first_error(seq![policy(depth, source, true), derived], chain) == Some(
                StackError::StrayDepth,
            )
            &&& first_error(seq![derived, policy(depth, source, true)], chain) == Some(
                StackError::StrayDepth,
            )
            &&& first_error(seq![policy(0, source, true), derived], chain) is None
            &&& key_rank(policy(depth, source, true).key) > key_rank(derived.key)
            &&& key_rank(policy(0, source, true).key) < key_rank(derived.key)
        }),
{
    let chain = ChainModel { room: None, hops: Seq::empty() };
    let policy = |depth: u8, source: Source, on: bool|
        LayerModel {
            key: LayerKey { scope: Scope::Policy, depth, condition: None, source },
            table: None,
            settings_parent: None,
            entries: seq![(calls, ValueModel::Bool(on))],
        };
    let derived = policy(0, Source::Derived, false);
    lemma_checks_of_two(policy(depth, source, true), derived, chain);
    lemma_checks_of_two(derived, policy(depth, source, true), chain);
    lemma_checks_of_two(policy(0, source, true), derived, chain);
    reveal(key_rank);
}

} // verus!
