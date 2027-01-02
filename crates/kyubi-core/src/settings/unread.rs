// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! What stands in for a layer, or a key of it, that could not be read
//! ([configuration.md](../../../../docs/configuration.md), *What cannot be
//! read*; D147; SR-23, SR-24).
//!
//! A lost value may have been the stricter one, so the layer counts as
//! holding the least value of the setting's safety order. [`unread_value`]
//! names that value for one setting and one layer. The shell adds it as an
//! ordinary entry, and the fold treats it as it treats any other. The lemmas
//! compare the fold with a stand-in and the fold over what was lost. Whether
//! an `extends` chain lost a base is
//! [`base_unread`](super::profile::base_unread)'s to say.
#[cfg(verus_only)]
use super::chain::ChainModel;
#[cfg(verus_only)]
use super::fold::{
    Placed, Step, VState, contribution, defines, effective_merge, lemma_steps_concat,
    lemma_steps_push, lemma_vfold_push, spec_resolve, step_kind, steps, value_at, vfold, vstep,
};
#[cfg(verus_only)]
use super::layer::{
    CondSet, Facts, LayerModel, MetaModel, Scope, Source, applies, cond_rank, in_scopes, key_rank,
    permitted, scope_rank, spec_permits,
};
use super::layer::{LayerKey, SettingMeta};
use super::order::SafeOrder;
#[cfg(verus_only)]
use super::order::{at_least_as_safe, fits, lemma_meet_is_lower_bound, lemma_meet_is_monotone};
#[cfg(verus_only)]
use super::props::{lemma_same_layers_same_positions, lemma_steps_agree};
use super::resolve::is_permitted;
#[cfg(verus_only)]
use super::stack::{holds, is_stack_of, spec_trusted, strictly_ordered};
use super::value::Value;
#[cfg(verus_only)]
use super::value::{ValueModel, has_key, lemma_list_view, list_model, lookup};
use vstd::prelude::*;

verus! {

/// SR-23. The least value of a safety order, the one at least as safe as
/// every other: the safe boolean, the first variant of an enumeration, and
/// the empty set of an allow-list. The other orders have none the core can
/// name: a bounded integer's is a bound of the setting, which its metadata
/// does not hold, and no list holds every entry a block-list could.
pub open spec fn least_value(order: SafeOrder) -> Option<ValueModel> {
    match order {
        SafeOrder::Bool(safe) => Some(ValueModel::Bool(safe)),
        SafeOrder::Enum => Some(ValueModel::Enum(0)),
        SafeOrder::Subset => Some(ValueModel::List(Seq::empty())),
        SafeOrder::Lower | SafeOrder::Higher | SafeOrder::Superset => None,
    }
}

/// SR-23. The value a layer counts as holding for a setting that could not
/// be read there: the least value of the setting's safety order, where there
/// is one and the layer may set the setting to it (SR-14).
pub open spec fn spec_unread_value(meta: MetaModel, key: LayerKey) -> Option<ValueModel> {
    match meta.order {
        Some(order) => match least_value(order) {
            Some(least) => if permitted(meta, key, least) {
                Some(least)
            } else {
                None
            },
            None => None,
        },
        None => None,
    }
}

/// SR-23. Whether a layer stands in for a setting that could not be read
/// there: it holds the value [`spec_unread_value`] names for it.
pub open spec fn stands_in(p: Placed, key: Seq<char>, meta: MetaModel) -> bool {
    defines(p, key) && spec_unread_value(meta, p.layer.key) == Some(value_at(p, key))
}

/// SR-24. Whether two layers are the same but for the place of a profile
/// layer in its chain.
pub open spec fn same_but_place(a: Placed, b: Placed) -> bool {
    &&& a.trusted == b.trusted
    &&& a.layer.entries == b.layer.entries
    &&& a.layer.key == LayerKey { depth: a.layer.key.depth, ..b.layer.key }
    &&& !(a.layer.key.scope is Profile) ==> a.layer.key.depth == b.layer.key.depth
}

/// SR-24. The key of the layer that stands in for a lost base: plain values
/// of the profile scope, from a file, at the root of the chain.
pub open spec fn base_key() -> LayerKey {
    LayerKey { scope: Scope::Profile, depth: 0, condition: None, source: Source::File }
}

/// SR-24. A layer's key once a layer for a lost base stands at the root: a
/// profile layer moves one place up the chain.
pub open spec fn moved_up(key: LayerKey) -> LayerKey {
    if key.scope is Profile {
        LayerKey { depth: (key.depth + 1) as u8, ..key }
    } else {
        key
    }
}

/// A layer of the worked examples: plain values, or a `[dm]` block, from a
/// file, holding one value for `key`. The block is untrusted.
pub open spec fn example_at(
    scope: Scope,
    depth: u8,
    dm: bool,
    key: Seq<char>,
    v: ValueModel,
) -> Placed {
    Placed {
        layer: LayerModel {
            key: LayerKey {
                scope,
                depth,
                condition: if dm {
                    Some(
                        CondSet {
                            dm: true,
                            encrypted: false,
                            favourite: false,
                            invite: false,
                            low_priority: false,
                            linux: false,
                            macos: false,
                            windows: false,
                            public: false,
                            thread: false,
                        },
                    )
                } else {
                    None
                },
                source: Source::File,
            },
            table: None,
            settings_parent: None,
            entries: seq![(key, v)],
        },
        trusted: !dm,
    }
}

/// SR-23. Names the value a layer counts as holding for a setting that could
/// not be read there, because the layer or its key could not: the safe
/// boolean, the first variant of an enumeration, or the empty set of an
/// allow-list. `None` when the setting has no safety order, when its order
/// has no least value the core can name (`lower`, `higher`, `superset`), and
/// when the layer may not set the setting to it ([`permits`]), so that no
/// value of the setting's type could have been in force there.
///
/// The caller adds the value as the layer's one entry for the key, in the
/// layer's own place, and never beside a value it read for the key.
///
/// [`permits`]: super::permits
pub fn unread_value(meta: &SettingMeta, key: &LayerKey) -> (value: Option<Value>)
    ensures
        match value {
            Some(v) => spec_unread_value(meta@, *key) == Some(v@),
            None => spec_unread_value(meta@, *key) is None,
        },
        // By type, in values.
        spec_permits(meta@, *key) is Any ==> (meta.order matches Some(SafeOrder::Bool(safe)) ==> (
        value matches Some(v) && v@ == ValueModel::Bool(safe))),
        meta.order == Some(SafeOrder::Enum) && spec_permits(meta@, *key) is Any ==> (
        value matches Some(v) && v@ == ValueModel::Enum(0)),
        meta.order == Some(SafeOrder::Subset) && !(spec_permits(meta@, *key) is Never) ==> (
        value matches Some(v) && v@ is List && v@->List_0.len() == 0),
        // Nothing for a setting without an order, for the three orders
        // without a least value, and where the layer may not set it.
        meta.order is None ==> value is None,
        meta.order == Some(SafeOrder::Lower) || meta.order == Some(SafeOrder::Higher) || meta.order
            == Some(SafeOrder::Superset) ==> value is None,
        spec_permits(meta@, *key) is Never ==> value is None,
        spec_permits(meta@, *key) is EmptyOnly && meta.order != Some(SafeOrder::Subset)
            ==> value is None,
{
    let least = match meta.order {
        Some(SafeOrder::Bool(safe)) => Value::Bool(safe),
        Some(SafeOrder::Enum) => Value::Enum(0),
        Some(SafeOrder::Subset) => {
            let none: Vec<Value> = Vec::new();
            proof {
                lemma_list_view(none);
                assert(list_model(none@) =~= Seq::empty());
            }
            Value::List(none)
        },
        Some(SafeOrder::Lower | SafeOrder::Higher | SafeOrder::Superset) | None => return None,
    };
    if is_permitted(meta, key, &least) {
        Some(least)
    } else {
        None
    }
}

/// SR-23. The value is the safest there is: at least as safe as every value
/// of the setting, of whatever shape, and one the layer may set.
pub proof fn lemma_sr23_the_value_is_the_safest(meta: MetaModel, key: LayerKey)
    ensures
        spec_unread_value(meta, key) matches Some(least) ==> {
            &&& meta.order is Some
            &&& fits(meta.order->0, least)
            &&& permitted(meta, key, least)
            &&& forall|v: ValueModel| #[trigger] at_least_as_safe(meta.order->0, least, v)
        },
{
}

/// SR-23. Where there is no value although the order has a least one,
/// nothing was lost: the layer may set the setting to no value of its shape.
pub proof fn lemma_sr23_no_value_loses_nothing(meta: MetaModel, key: LayerKey, lost: ValueModel)
    requires
        meta.order is Some,
        least_value(meta.order->0) is Some,
        spec_unread_value(meta, key) is None,
        fits(meta.order->0, lost),
    ensures
        !permitted(meta, key, lost),
{
}

/// What a fold that met a stand-in keeps over any other fold from there on:
/// its result is at least as safe, and a `tighten-only` setting is anchored
/// in it whenever it is in the other. The anchor of a `replace` setting is
/// left out, since no step reads it and the other fold may alone have one.
spec fn covers(meta: MetaModel, with: VState, without: VState) -> bool {
    &&& at_least_as_safe(meta.order->0, with.acc, without.acc)
    &&& effective_merge(meta) is TightenOnly && without.anchored ==> with.anchored
}

/// A step both folds take keeps [`covers`].
proof fn lemma_shared_step_covers(meta: MetaModel, with: VState, without: VState, step: Step)
    requires
        meta.order is Some,
        covers(meta, with, without),
    ensures
        covers(meta, vstep(meta, with, step), vstep(meta, without, step)),
{
    let order = meta.order->0;
    let kind_with = step_kind(meta, with.anchored, step);
    let kind_without = step_kind(meta, without.anchored, step);
    if kind_with is Meet && kind_without is Meet {
        lemma_meet_is_monotone(order, with.acc, without.acc, step.value);
    } else if kind_with is Meet {
        lemma_meet_is_lower_bound(order, with.acc, step.value);
    }
}

/// The steps both folds take keep [`covers`].
proof fn lemma_shared_steps_cover(meta: MetaModel, a: Seq<Step>, b: Seq<Step>, tail: Seq<Step>)
    requires
        meta.order is Some,
        covers(meta, vfold(meta, a), vfold(meta, b)),
    ensures
        covers(meta, vfold(meta, a + tail), vfold(meta, b + tail)),
    decreases tail.len(),
{
    if tail.len() == 0 {
        assert(a + tail =~= a);
        assert(b + tail =~= b);
    } else {
        let rest = tail.drop_last();
        lemma_shared_steps_cover(meta, a, b, rest);
        assert(a + tail =~= (a + rest).push(tail.last()));
        assert(b + tail =~= (b + rest).push(tail.last()));
        lemma_vfold_push(meta, a + rest, tail.last());
        lemma_vfold_push(meta, b + rest, tail.last());
        lemma_shared_step_covers(meta, vfold(meta, a + rest), vfold(meta, b + rest), tail.last());
    }
}

/// The step of a layer that stands in and applies covers every other fold,
/// whatever came before either.
proof fn lemma_a_stand_in_covers(
    before: Seq<Placed>,
    stand: Placed,
    other: VState,
    key: Seq<char>,
    meta: MetaModel,
    facts: Facts,
)
    requires
        stands_in(stand, key, meta),
        applies(stand.layer.key, facts),
    ensures
        meta.order is Some,
        covers(meta, vfold(meta, steps(before.push(stand), key, meta, facts)), other),
{
    let order = meta.order->0;
    let least = value_at(stand, key);
    let st = steps(before, key, meta, facts);
    let step = contribution(stand, key, meta, facts)->0;
    let acc = vfold(meta, st).acc;
    lemma_steps_push(before, stand, key, meta, facts);
    lemma_vfold_push(meta, st, step);
    lemma_meet_is_lower_bound(order, acc, least);
}

/// The steps of a stack around one of its layers.
proof fn lemma_steps_around(
    before: Seq<Placed>,
    p: Placed,
    after: Seq<Placed>,
    key: Seq<char>,
    meta: MetaModel,
    facts: Facts,
)
    ensures
        steps(before.push(p) + after, key, meta, facts) == match contribution(p, key, meta, facts) {
            Some(step) => steps(before, key, meta, facts).push(step) + steps(
                after,
                key,
                meta,
                facts,
            ),
            None => steps(before + after, key, meta, facts),
        },
{
    lemma_steps_concat(before.push(p), after, key, meta, facts);
    lemma_steps_push(before, p, key, meta, facts);
    lemma_steps_concat(before, after, key, meta, facts);
}

/// The place in a sorted stack where the layers above a rank begin.
proof fn lemma_split_at_rank(s: Seq<Placed>, rank: int) -> (n: int)
    requires
        strictly_ordered(s),
    ensures
        0 <= n <= s.len(),
        forall|i: int| 0 <= i < n ==> key_rank((#[trigger] s[i]).layer.key) <= rank,
        forall|i: int| n <= i < s.len() ==> rank < key_rank((#[trigger] s[i]).layer.key),
    decreases s.len(),
{
    if s.len() == 0 {
        0
    } else {
        let last = s.len() - 1;
        if key_rank(s[last].layer.key) <= rank {
            s.len() as int
        } else {
            let t = s.drop_last();
            let n = lemma_split_at_rank(t, rank);
            assert forall|i: int| 0 <= i < n implies key_rank((#[trigger] s[i]).layer.key)
                <= rank by {
                assert(t[i] == s[i]);
            }
            assert forall|i: int| n <= i < s.len() implies rank < key_rank(
                (#[trigger] s[i]).layer.key,
            ) by {
                if i < last {
                    assert(t[i] == s[i]);
                }
            }
            n
        }
    }
}

/// The end of a sorted stack is sorted.
proof fn lemma_skip_stays_ordered(s: Seq<Placed>, n: int)
    requires
        strictly_ordered(s),
        0 <= n <= s.len(),
    ensures
        strictly_ordered(s.skip(n)),
{
}

/// When every layer of one list above a rank is in another list too, the end
/// of the other's stack above that rank holds every layer of the end of the
/// first's.
proof fn lemma_the_ends_hold_the_same(
    a: Seq<LayerModel>,
    sa: Seq<Placed>,
    ca: ChainModel,
    na: int,
    b: Seq<LayerModel>,
    sb: Seq<Placed>,
    cb: ChainModel,
    nb: int,
    rank: int,
)
    requires
        is_stack_of(sa, a, ca),
        is_stack_of(sb, b, cb),
        0 <= na <= sa.len(),
        0 <= nb <= sb.len(),
        forall|i: int| na <= i < sa.len() ==> rank < key_rank((#[trigger] sa[i]).layer.key),
        forall|i: int| 0 <= i < nb ==> key_rank((#[trigger] sb[i]).layer.key) <= rank,
        forall|layer: LayerModel| #[trigger]
            a.contains(layer) && rank < key_rank(layer.key) ==> b.contains(layer),
    ensures
        forall|r: int|
            0 <= r < sa.skip(na).len() ==> holds(sb.skip(nb), (#[trigger] sa.skip(na)[r]).layer),
{
    let x = sa.skip(na);
    let y = sb.skip(nb);
    assert forall|r: int| 0 <= r < x.len() implies holds(y, (#[trigger] x[r]).layer) by {
        let layer = x[r].layer;
        let q = choose|q: int| 0 <= q < sb.len() && (#[trigger] sb[q]).layer == layer;
        assert(y[q - nb] == sb[q]);
    }
}

/// Where a layer is in its stack, when the list holds no other layer
/// between it and a rank: the layers after it are the ones above the rank.
proof fn lemma_place_of_a_layer(
    input: Seq<LayerModel>,
    stack: Seq<Placed>,
    chain: ChainModel,
    layer: LayerModel,
    rank: int,
) -> (p: int)
    requires
        is_stack_of(stack, input, chain),
        input.contains(layer),
        key_rank(layer.key) <= rank,
        forall|other: LayerModel| #[trigger]
            input.contains(other) ==> key_rank(other.key) <= key_rank(layer.key) || rank < key_rank(
                other.key,
            ),
    ensures
        0 <= p < stack.len(),
        stack[p] == (Placed { layer, trusted: spec_trusted(layer.key, chain) }),
        forall|i: int| 0 <= i <= p ==> key_rank((#[trigger] stack[i]).layer.key) <= rank,
        forall|i: int| p < i < stack.len() ==> rank < key_rank((#[trigger] stack[i]).layer.key),
{
    choose|r: int| 0 <= r < stack.len() && (#[trigger] stack[r]).layer == layer
}

/// [`lemma_split_at_rank`] for the stack of a list of layers.
proof fn lemma_split_of_a_stack(
    input: Seq<LayerModel>,
    stack: Seq<Placed>,
    chain: ChainModel,
    rank: int,
) -> (n: int)
    requires
        is_stack_of(stack, input, chain),
    ensures
        0 <= n <= stack.len(),
        forall|i: int| 0 <= i < n ==> key_rank((#[trigger] stack[i]).layer.key) <= rank,
        forall|i: int| n <= i < stack.len() ==> rank < key_rank((#[trigger] stack[i]).layer.key),
{
    lemma_split_at_rank(stack, rank)
}

/// Two stacks whose lists hold the same layers above a rank, with the same
/// trust, are the same above that rank.
proof fn lemma_the_ends_are_the_same(
    a: Seq<LayerModel>,
    sa: Seq<Placed>,
    ca: ChainModel,
    na: int,
    b: Seq<LayerModel>,
    sb: Seq<Placed>,
    cb: ChainModel,
    nb: int,
    rank: int,
)
    requires
        is_stack_of(sa, a, ca),
        is_stack_of(sb, b, cb),
        0 <= na <= sa.len(),
        0 <= nb <= sb.len(),
        forall|i: int| 0 <= i < na ==> key_rank((#[trigger] sa[i]).layer.key) <= rank,
        forall|i: int| na <= i < sa.len() ==> rank < key_rank((#[trigger] sa[i]).layer.key),
        forall|i: int| 0 <= i < nb ==> key_rank((#[trigger] sb[i]).layer.key) <= rank,
        forall|i: int| nb <= i < sb.len() ==> rank < key_rank((#[trigger] sb[i]).layer.key),
        forall|layer: LayerModel|
            #![trigger a.contains(layer)]
            #![trigger b.contains(layer)]
            rank < key_rank(layer.key) ==> (a.contains(layer) <==> b.contains(layer)),
        forall|layer: LayerModel| #[trigger]
            a.contains(layer) && rank < key_rank(layer.key) ==> spec_trusted(layer.key, ca)
                == spec_trusted(layer.key, cb),
    ensures
        sa.skip(na) == sb.skip(nb),
{
    let x = sa.skip(na);
    let y = sb.skip(nb);
    lemma_the_ends_hold_the_same(a, sa, ca, na, b, sb, cb, nb, rank);
    lemma_the_ends_hold_the_same(b, sb, cb, nb, a, sa, ca, na, rank);
    lemma_same_layers_same_positions(x, y);
}

/// SR-23. A lost value never loosens. Of two stacks that are the same but
/// for one layer, the one where that layer stands in for the setting
/// resolves it to a value at least as safe as the other, in which the layer
/// holds any value or none. `before` and `after` are any layers, `replace`
/// and `tighten-only` settings alike, whether or not the layer is trusted, a
/// policy layer, or a condition block that does not hold.
pub proof fn lemma_sr23_a_lost_value_never_loosens(
    before: Seq<Placed>,
    stand: Placed,
    lost: Placed,
    after: Seq<Placed>,
    key: Seq<char>,
    meta: MetaModel,
    facts: Facts,
)
    requires
        stands_in(stand, key, meta),
        lost.layer.key == stand.layer.key,
        lost.trusted == stand.trusted,
    ensures
        at_least_as_safe(
            meta.order->0,
            spec_resolve(before.push(stand) + after, key, meta, facts).value,
            spec_resolve(before.push(lost) + after, key, meta, facts).value,
        ),
        at_least_as_safe(
            meta.order->0,
            spec_resolve(before.push(stand) + after, key, meta, facts).value,
            spec_resolve(before + after, key, meta, facts).value,
        ),
{
    if applies(stand.layer.key, facts) {
        lemma_sr23_whatever_came_before_never_loosens(
            before,
            stand,
            before.push(lost),
            after,
            key,
            meta,
            facts,
        );
        lemma_sr23_whatever_came_before_never_loosens(
            before,
            stand,
            before,
            after,
            key,
            meta,
            facts,
        );
    } else {
        lemma_steps_around(before, stand, after, key, meta, facts);
        lemma_steps_around(before, lost, after, key, meta, facts);
    }
}

/// SR-23. Whatever came before is covered too. When the layer that stands in
/// applies in the context, the result is at least as safe as the result of
/// any other layers in place of it and of all the layers before it, followed
/// by the same layers. So one stand-in covers every layer lost at its place,
/// before it, and up to the first layer after it that was read.
pub proof fn lemma_sr23_whatever_came_before_never_loosens(
    before: Seq<Placed>,
    stand: Placed,
    lost: Seq<Placed>,
    after: Seq<Placed>,
    key: Seq<char>,
    meta: MetaModel,
    facts: Facts,
)
    requires
        stands_in(stand, key, meta),
        applies(stand.layer.key, facts),
    ensures
        at_least_as_safe(
            meta.order->0,
            spec_resolve(before.push(stand) + after, key, meta, facts).value,
            spec_resolve(lost + after, key, meta, facts).value,
        ),
{
    let with = steps(before.push(stand), key, meta, facts);
    let without = steps(lost, key, meta, facts);
    lemma_a_stand_in_covers(before, stand, vfold(meta, without), key, meta, facts);
    lemma_shared_steps_cover(meta, with, without, steps(after, key, meta, facts));
    lemma_steps_concat(before.push(stand), after, key, meta, facts);
    lemma_steps_concat(lost, after, key, meta, facts);
}

/// SR-23, in the shell's terms: two lists of layers that
/// [`LayerStack::new`](super::LayerStack::new) accepts, with the space chain
/// of each. `input` holds the layer `stand`, which stands in for the setting
/// and applies, and `whole` is what would have been built had everything
/// been read. When the two lists hold the same layers above some rank, with
/// the same trust, and `input` holds nothing between `stand` and that rank,
/// the first resolves the setting to a value at least as safe.
pub proof fn lemma_sr23_a_stack_is_never_less_safe(
    input: Seq<LayerModel>,
    stack: Seq<Placed>,
    chain: ChainModel,
    whole: Seq<LayerModel>,
    whole_stack: Seq<Placed>,
    whole_chain: ChainModel,
    stand: LayerModel,
    rank: int,
    key: Seq<char>,
    meta: MetaModel,
    facts: Facts,
)
    requires
        is_stack_of(stack, input, chain),
        is_stack_of(whole_stack, whole, whole_chain),
        input.contains(stand),
        stands_in(Placed { layer: stand, trusted: spec_trusted(stand.key, chain) }, key, meta),
        applies(stand.key, facts),
        key_rank(stand.key) <= rank,
        forall|layer: LayerModel| #[trigger]
            input.contains(layer) ==> key_rank(layer.key) <= key_rank(stand.key) || rank < key_rank(
                layer.key,
            ),
        forall|layer: LayerModel|
            #![trigger input.contains(layer)]
            #![trigger whole.contains(layer)]
            rank < key_rank(layer.key) ==> (input.contains(layer) <==> whole.contains(layer)),
        forall|layer: LayerModel| #[trigger]
            input.contains(layer) && rank < key_rank(layer.key) ==> spec_trusted(layer.key, chain)
                == spec_trusted(layer.key, whole_chain),
    ensures
        at_least_as_safe(
            meta.order->0,
            spec_resolve(stack, key, meta, facts).value,
            spec_resolve(whole_stack, key, meta, facts).value,
        ),
{
    let p = lemma_place_of_a_layer(input, stack, chain, stand, rank);
    let m = lemma_split_of_a_stack(whole, whole_stack, whole_chain, rank);
    lemma_the_ends_are_the_same(
        input,
        stack,
        chain,
        p + 1,
        whole,
        whole_stack,
        whole_chain,
        m,
        rank,
    );
    let after = stack.skip(p + 1);
    assert(stack =~= stack.take(p).push(stack[p]) + after);
    assert(whole_stack =~= whole_stack.take(m) + after);
    lemma_sr23_whatever_came_before_never_loosens(
        stack.take(p),
        stack[p],
        whole_stack.take(m),
        after,
        key,
        meta,
        facts,
    );
}

/// SR-23. Nothing else changes. What a layer holds for one key never changes
/// the result, or the lock, of another, and a layer without an entry for a
/// key leaves that key's result as it is without the layer. So a setting
/// without a safety order, for which [`unread_value`] gives nothing, keeps
/// the result it has when the layer is left out.
pub proof fn lemma_sr23_other_settings_stay(
    before: Seq<Placed>,
    p: Placed,
    q: Placed,
    after: Seq<Placed>,
    key: Seq<char>,
    meta: MetaModel,
    facts: Facts,
)
    requires
        p.layer.key == q.layer.key,
        p.trusted == q.trusted,
        lookup(p.layer.entries, key) == lookup(q.layer.entries, key),
    ensures
        spec_resolve(before.push(p) + after, key, meta, facts) == spec_resolve(
            before.push(q) + after,
            key,
            meta,
            facts,
        ),
        !has_key(p.layer.entries, key) ==> spec_resolve(before.push(p) + after, key, meta, facts)
            == spec_resolve(before + after, key, meta, facts),
{
    lemma_steps_around(before, p, after, key, meta, facts);
    lemma_steps_around(before, q, after, key, meta, facts);
}

/// SR-23, in values: `network.tor.required`, a `tighten-only` boolean whose
/// safe value is `true` and whose default is `false`. The application's file
/// says `false`. A profile file that could not be read gives `true`, where
/// leaving it out gave `false`; the profile saying `false`, read above a
/// base that was lost, gives `true`; and an application file that could not
/// be read gives `true` under a profile that says `false`. A policy file
/// that could not be read pins `true`.
pub proof fn lemma_sr23_require_tor_in_values(key: Seq<char>, meta: MetaModel, facts: Facts)
    requires
        meta.max_scope is Profile,
        meta.merge is TightenOnly,
        meta.order == Some(SafeOrder::Bool(true)),
        meta.default == ValueModel::Bool(false),
        !meta.on_homeserver,
        forall|scope: Scope| #[trigger] in_scopes(meta.nonempty_scopes, scope),
    ensures
        ({
            let app = |v: bool| example_at(Scope::Application, 0, false, key, ValueModel::Bool(v));
            let profile = |depth: u8, v: bool|
                example_at(Scope::Profile, depth, false, key, ValueModel::Bool(v));
            let policy = |v: bool| example_at(Scope::Policy, 0, false, key, ValueModel::Bool(v));
            let result = |s: Seq<Placed>| spec_resolve(s, key, meta, facts);
            &&& stands_in(app(true), key, meta)
            &&& stands_in(profile(0, true), key, meta)
            &&& stands_in(policy(true), key, meta)
            &&& spec_unread_value(
                meta,
                example_at(Scope::Account, 0, false, key, ValueModel::Bool(true)).layer.key,
            ) is None
            &&& result(seq![app(false)]).value == ValueModel::Bool(false)
            &&& result(seq![app(false), profile(0, true)]).value == ValueModel::Bool(true)
            &&& result(seq![app(false), profile(0, true), profile(1, false)]).value
                == ValueModel::Bool(true)
            &&& result(seq![app(false), profile(0, false)]).value == ValueModel::Bool(false)
            &&& result(seq![app(true), profile(0, false)]).value == ValueModel::Bool(true)
            &&& result(seq![app(false), policy(true)]).value == ValueModel::Bool(true)
            &&& result(seq![app(false), policy(true)]).locked
        }),
{
    reveal_with_fuel(steps, 5);
    reveal_with_fuel(vfold, 5);
}

/// SR-23, in values: `privacy.media.autoload`, a `replace` enumeration
/// ordered `never` (0) ⊑ `joined` (1) ⊑ `all` (2), with the default
/// `joined`. The application's file says `all`. A profile file that could
/// not be read gives `never`; the account's own `all`, which was read, then
/// gives `all`, and `joined` gives `joined`. An account's `[dm]` block that
/// could not be read gives `never` in a direct chat and changes nothing
/// elsewhere, and the room's own table saying `all` gives `all` again.
pub proof fn lemma_sr23_autoload_in_values(key: Seq<char>, meta: MetaModel, facts: Facts)
    requires
        meta.max_scope is Room,
        meta.merge is Replace,
        meta.order == Some(SafeOrder::Enum),
        meta.default == ValueModel::Enum(1),
        !meta.on_homeserver,
        forall|scope: Scope| #[trigger] in_scopes(meta.nonempty_scopes, scope),
    ensures
        ({
            let at = |scope: Scope, v: u16| example_at(scope, 0, false, key, ValueModel::Enum(v));
            let block = example_at(Scope::Account, 0, true, key, ValueModel::Enum(0));
            let result = |s: Seq<Placed>| spec_resolve(s, key, meta, facts).value;
            let app = at(Scope::Application, 2);
            let profile = at(Scope::Profile, 0);
            &&& stands_in(profile, key, meta)
            &&& stands_in(block, key, meta)
            &&& result(seq![app]) == ValueModel::Enum(2)
            &&& result(seq![app, profile]) == ValueModel::Enum(0)
            &&& result(seq![app, profile, at(Scope::Account, 2)]) == ValueModel::Enum(2)
            &&& result(seq![app, profile, at(Scope::Account, 1)]) == ValueModel::Enum(1)
            &&& result(seq![app, block]) == ValueModel::Enum(
                if facts.direct {
                    0
                } else {
                    2
                },
            )
            &&& result(seq![app, block, at(Scope::Room, 2)]) == ValueModel::Enum(2)
        }),
{
    reveal_with_fuel(steps, 5);
}

/// SR-23, in values: an allow-list, `replace` with the order `subset`, whose
/// non-empty value counts at the room scope alone (SR-21). The account may
/// set it to the empty set, so an account file that could not be read holds
/// that; a room's table that could not be read gives the empty set where the
/// value read before it was not empty.
pub proof fn lemma_sr23_an_allow_list_in_values(
    key: Seq<char>,
    meta: MetaModel,
    facts: Facts,
    member: ValueModel,
)
    requires
        meta.max_scope is Room,
        meta.merge is Replace,
        meta.order == Some(SafeOrder::Subset),
        meta.default == ValueModel::List(Seq::empty()),
        !meta.on_homeserver,
        forall|scope: Scope| #[trigger]
            in_scopes(meta.nonempty_scopes, scope) <==> (scope is Room || scope is Space),
    ensures
        ({
            let none = ValueModel::List(Seq::<ValueModel>::empty());
            let some = ValueModel::List(seq![member]);
            let account = example_at(Scope::Account, 0, false, key, none);
            let space = example_at(Scope::Space, 0, false, key, some);
            let room = example_at(Scope::Room, 0, false, key, none);
            let result = |s: Seq<Placed>| spec_resolve(s, key, meta, facts).value;
            &&& stands_in(account, key, meta)
            &&& stands_in(room, key, meta)
            &&& result(seq![account]) == none
            &&& result(seq![account, space]) == some
            &&& result(seq![account, space, room]) == none
        }),
{
}

/// SR-24. A lost base never loosens. `stand` stands in, at the root of the
/// profile chain, for a base that could not be read, over the layers
/// `before`, which were read. `lost` is any list of layers: `before` and the
/// layers of the base and of its own bases, however many. The layers after
/// are the same in both stacks but for the places of the profile layers,
/// which count the profiles below them. The stack with the stand-in resolves
/// the setting to a value at least as safe.
pub proof fn lemma_sr24_a_lost_base_never_loosens(
    before: Seq<Placed>,
    stand: Placed,
    after: Seq<Placed>,
    lost: Seq<Placed>,
    after_lost: Seq<Placed>,
    key: Seq<char>,
    meta: MetaModel,
    facts: Facts,
)
    requires
        stand.layer.key == base_key(),
        stands_in(stand, key, meta),
        after.len() == after_lost.len(),
        forall|i: int| 0 <= i < after.len() ==> same_but_place(#[trigger] after[i], after_lost[i]),
    ensures
        at_least_as_safe(
            meta.order->0,
            spec_resolve(before.push(stand) + after, key, meta, facts).value,
            spec_resolve(lost + after_lost, key, meta, facts).value,
        ),
{
    lemma_steps_agree(after, key, facts, after_lost, key, facts, meta);
    lemma_sr23_whatever_came_before_never_loosens(
        before,
        stand,
        lost,
        after_lost,
        key,
        meta,
        facts,
    );
    lemma_steps_concat(before.push(stand), after, key, meta, facts);
    lemma_steps_concat(before.push(stand), after_lost, key, meta, facts);
}

/// SR-24, SR-7. The place of the layer that stands in for a lost base. Once
/// every profile layer of the chain has moved one place up, that layer
/// applies after every `default` and `application` layer and before every
/// profile layer of the chain and every layer of a higher scope. The move
/// keeps the order of any two layers, also of the eight profiles a chain may
/// hold, which then stand at the places 1 to 8.
pub proof fn lemma_sr24_the_place_of_the_base(a: LayerKey, b: LayerKey)
    requires
        a.scope is Profile ==> a.depth < 255,
        b.scope is Profile ==> b.depth < 255,
    ensures
        scope_rank(a.scope) < scope_rank(Scope::Profile) ==> key_rank(a) < key_rank(base_key()),
        scope_rank(a.scope) >= scope_rank(Scope::Profile) ==> key_rank(base_key()) < key_rank(
            moved_up(a),
        ),
        key_rank(a) < key_rank(b) ==> key_rank(moved_up(a)) < key_rank(moved_up(b)),
{
    reveal(key_rank);
    assert(0 <= cond_rank(a.condition) <= 10241);
    assert(0 <= cond_rank(b.condition) <= 10241);
}

} // verus!
