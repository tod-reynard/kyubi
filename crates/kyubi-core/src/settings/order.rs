// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Safety orders: which of two values of a security-ordered setting is the
//! safer, and their meet
//! ([configuration.md](../../../../docs/configuration.md), *Safety orders*).
//!
//! A value has the shape its order expects or it does not: a boolean for
//! [`SafeOrder::Bool`], a list for the two set orders. The resolver gets
//! values the shell has validated, but it must answer for any value, so a
//! value of the wrong shape counts as the least safe value of all. Every
//! value is then at least as safe as it, and the meet of it with any other
//! value is that other value. So a value of the wrong shape never loosens a
//! result and never limits one.
#[cfg(verus_only)]
use super::seqs::{keep, lemma_keep_contains};
use super::value::{Value, inter_lists, union_lists};
#[cfg(verus_only)]
use super::value::{
    ValueModel, is_in, lemma_list_view, list_inter, list_model, list_union, not_in,
};
use vstd::prelude::*;

verus! {

/// Whether a value has the shape its safety order expects.
pub open spec fn fits(order: SafeOrder, v: ValueModel) -> bool {
    match order {
        SafeOrder::Bool(_) => v is Bool,
        SafeOrder::Enum => v is Enum,
        SafeOrder::Lower | SafeOrder::Higher => v is Int,
        SafeOrder::Subset | SafeOrder::Superset => v is List,
    }
}

/// Whether `x` is at least as safe as `y`, for two values of the order's
/// shape.
pub open spec fn safer_fitting(order: SafeOrder, x: ValueModel, y: ValueModel) -> bool {
    match (order, x, y) {
        (SafeOrder::Bool(safe), ValueModel::Bool(a), ValueModel::Bool(b)) => a == safe || b != safe,
        (SafeOrder::Enum, ValueModel::Enum(a), ValueModel::Enum(b)) => a <= b,
        (SafeOrder::Lower, ValueModel::Int(a), ValueModel::Int(b)) => a <= b,
        (SafeOrder::Higher, ValueModel::Int(a), ValueModel::Int(b)) => a >= b,
        (SafeOrder::Subset, ValueModel::List(a), ValueModel::List(b)) => forall|e: ValueModel|
         #[trigger]
            a.contains(e) ==> b.contains(e),
        (SafeOrder::Superset, ValueModel::List(a), ValueModel::List(b)) => forall|e: ValueModel|
         #[trigger]
            b.contains(e) ==> a.contains(e),
        _ => false,
    }
}

/// SR-3, SR-11. `x ⊑ y`: `x` is at least as safe as `y` in the order. A value
/// of the wrong shape is the least safe of all.
pub open spec fn at_least_as_safe(order: SafeOrder, x: ValueModel, y: ValueModel) -> bool {
    !fits(order, y) || (fits(order, x) && safer_fitting(order, x, y))
}

/// The meet of two values of the order's shape: the safer of the two, or
/// their greatest lower bound.
pub open spec fn meet_fitting(order: SafeOrder, x: ValueModel, y: ValueModel) -> ValueModel {
    match (order, x, y) {
        (SafeOrder::Bool(safe), ValueModel::Bool(a), ValueModel::Bool(_)) => if a == safe {
            x
        } else {
            y
        },
        (SafeOrder::Enum, ValueModel::Enum(a), ValueModel::Enum(b)) => if a <= b {
            x
        } else {
            y
        },
        (SafeOrder::Lower, ValueModel::Int(a), ValueModel::Int(b)) => if a <= b {
            x
        } else {
            y
        },
        (SafeOrder::Higher, ValueModel::Int(a), ValueModel::Int(b)) => if a >= b {
            x
        } else {
            y
        },
        (SafeOrder::Subset, ValueModel::List(a), ValueModel::List(b)) => ValueModel::List(
            list_inter(a, b),
        ),
        (SafeOrder::Superset, ValueModel::List(a), ValueModel::List(b)) => ValueModel::List(
            list_union(a, b),
        ),
        _ => x,
    }
}

/// SR-3, SR-11. The meet of the result so far, `x`, with a layer's value,
/// `y`. A value of the wrong shape changes nothing, and a result of the wrong
/// shape gives way to a value of the right one.
pub open spec fn meet(order: SafeOrder, x: ValueModel, y: ValueModel) -> ValueModel {
    if !fits(order, y) {
        x
    } else if !fits(order, x) {
        y
    } else {
        meet_fitting(order, x, y)
    }
}

/// SR-15. The safe end of an order that has one value at its safe end
/// whatever the setting: the safe boolean, and the empty set for `subset`.
pub open spec fn safe_end(order: SafeOrder, v: ValueModel) -> bool {
    match (order, v) {
        (SafeOrder::Bool(safe), ValueModel::Bool(b)) => b == safe,
        (SafeOrder::Subset, ValueModel::List(items)) => items.len() == 0,
        _ => false,
    }
}

/// A safety order: which values of a setting are safer
/// (configuration.md, *Safety orders*).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SafeOrder {
    /// A boolean, with the value that is the safe one.
    Bool(bool),
    /// An enumeration whose variants are listed from the safest to the least
    /// safe: the earlier variant is the safer.
    Enum,
    /// A bounded integer where the lower value is the safer (`safe = "lower"`).
    Lower,
    /// A bounded integer where the higher value is the safer
    /// (`safe = "higher"`).
    Higher,
    /// An allow-list: the smaller set is the safer, and the meet is the
    /// intersection (`safe = "subset"`).
    Subset,
    /// A block-list: the larger set is the safer, and the meet is the union
    /// (`safe = "superset"`).
    Superset,
}

/// Whether a value has the shape its safety order expects.
pub(crate) fn fits_order(order: SafeOrder, v: &Value) -> (fit: bool)
    ensures
        fit == fits(order, v@),
{
    match order {
        SafeOrder::Bool(_) => matches!(v, Value::Bool(_)),
        SafeOrder::Enum => matches!(v, Value::Enum(_)),
        SafeOrder::Lower | SafeOrder::Higher => matches!(v, Value::Int(_)),
        SafeOrder::Subset | SafeOrder::Superset => matches!(v, Value::List(_)),
    }
}

/// SR-3, SR-11. The meet of the result so far with a layer's value.
pub(crate) fn meet_values(order: SafeOrder, x: &Value, y: &Value) -> (met: Value)
    ensures
        met@ == meet(order, x@, y@),
{
    if !fits_order(order, y) {
        return x.duplicate();
    }
    if !fits_order(order, x) {
        return y.duplicate();
    }
    match (order, x, y) {
        (SafeOrder::Bool(safe), Value::Bool(a), Value::Bool(_)) => if *a == safe {
            x.duplicate()
        } else {
            y.duplicate()
        },
        (SafeOrder::Enum, Value::Enum(a), Value::Enum(b)) => if *a <= *b {
            x.duplicate()
        } else {
            y.duplicate()
        },
        (SafeOrder::Lower, Value::Int(a), Value::Int(b)) => if *a <= *b {
            x.duplicate()
        } else {
            y.duplicate()
        },
        (SafeOrder::Higher, Value::Int(a), Value::Int(b)) => if *a >= *b {
            x.duplicate()
        } else {
            y.duplicate()
        },
        (SafeOrder::Subset, Value::List(a), Value::List(b)) => {
            let out = inter_lists(a, b);
            proof {
                lemma_list_view(*a);
                lemma_list_view(*b);
                lemma_list_view(out);
            }
            Value::List(out)
        },
        (SafeOrder::Superset, Value::List(a), Value::List(b)) => {
            let out = union_lists(a, b);
            proof {
                lemma_list_view(*a);
                lemma_list_view(*b);
                lemma_list_view(out);
            }
            Value::List(out)
        },
        _ => x.duplicate(),
    }
}

/// What the members of an intersection are.
pub(crate) proof fn lemma_inter_members(a: Seq<ValueModel>, b: Seq<ValueModel>)
    ensures
        forall|e: ValueModel| #[trigger]
            list_inter(a, b).contains(e) <==> a.contains(e) && b.contains(e),
{
    assert forall|e: ValueModel| #[trigger]
        list_inter(a, b).contains(e) <==> a.contains(e) && b.contains(e) by {
        lemma_keep_contains(a, is_in(b), e);
    }
}

/// What the members of a union are.
pub(crate) proof fn lemma_union_members(a: Seq<ValueModel>, b: Seq<ValueModel>)
    ensures
        forall|e: ValueModel| #[trigger]
            list_union(a, b).contains(e) <==> a.contains(e) || b.contains(e),
{
    let extra = keep(b, not_in(a));
    assert forall|e: ValueModel| #[trigger]
        list_union(a, b).contains(e) <==> a.contains(e) || b.contains(e) by {
        lemma_keep_contains(b, not_in(a), e);
        if list_union(a, b).contains(e) {
            let j = choose|j: int| 0 <= j < (a + extra).len() && (a + extra)[j] == e;
            if j < a.len() {
                assert(a[j] == e);
            } else {
                assert(extra[j - a.len()] == e);
            }
        }
        if a.contains(e) {
            let j = choose|j: int| 0 <= j < a.len() && a[j] == e;
            assert((a + extra)[j] == e);
        } else if b.contains(e) {
            let j = choose|j: int| 0 <= j < extra.len() && extra[j] == e;
            assert((a + extra)[a.len() + j] == e);
        }
    }
}

/// `⊑` is reflexive.
pub(crate) proof fn lemma_safe_reflexive(order: SafeOrder, x: ValueModel)
    ensures
        at_least_as_safe(order, x, x),
{
}

/// `⊑` is transitive.
pub(crate) proof fn lemma_safe_transitive(
    order: SafeOrder,
    x: ValueModel,
    y: ValueModel,
    z: ValueModel,
)
    requires
        at_least_as_safe(order, x, y),
        at_least_as_safe(order, y, z),
    ensures
        at_least_as_safe(order, x, z),
{
}

/// The meet is a lower bound: it is at least as safe as both values.
pub(crate) proof fn lemma_meet_is_lower_bound(order: SafeOrder, x: ValueModel, y: ValueModel)
    ensures
        at_least_as_safe(order, meet(order, x, y), x),
        at_least_as_safe(order, meet(order, x, y), y),
{
    if fits(order, x) && fits(order, y) {
        match (order, x, y) {
            (SafeOrder::Subset, ValueModel::List(a), ValueModel::List(b)) => {
                lemma_inter_members(a, b);
            },
            (SafeOrder::Superset, ValueModel::List(a), ValueModel::List(b)) => {
                lemma_union_members(a, b);
            },
            _ => {},
        }
    }
}

/// The meet is monotone in the result so far: a safer result met with the
/// same value gives a result at least as safe.
pub(crate) proof fn lemma_meet_is_monotone(
    order: SafeOrder,
    x: ValueModel,
    wider: ValueModel,
    y: ValueModel,
)
    requires
        at_least_as_safe(order, x, wider),
    ensures
        at_least_as_safe(order, meet(order, x, y), meet(order, wider, y)),
{
    lemma_meet_is_lower_bound(order, x, y);
    if fits(order, x) && fits(order, wider) && fits(order, y) {
        match (order, x, wider, y) {
            (SafeOrder::Subset, ValueModel::List(a), ValueModel::List(w), ValueModel::List(b)) => {
                lemma_inter_members(a, b);
                lemma_inter_members(w, b);
            },
            (
                SafeOrder::Superset,
                ValueModel::List(a),
                ValueModel::List(w),
                ValueModel::List(b),
            ) => {
                lemma_union_members(a, b);
                lemma_union_members(w, b);
            },
            _ => {},
        }
    }
}

/// SR-15. A safe end is at least as safe as every value.
pub(crate) proof fn lemma_safe_end_is_least(order: SafeOrder, end: ValueModel, x: ValueModel)
    requires
        safe_end(order, end),
    ensures
        at_least_as_safe(order, end, x),
{
}

/// SR-21. For a `subset` order, a meet that is not the empty set comes from a
/// result that was not the empty set.
pub(crate) proof fn lemma_subset_meet_keeps_empty(x: ValueModel, y: ValueModel)
    requires
        super::value::is_empty_set(x),
    ensures
        super::value::is_empty_set(meet(SafeOrder::Subset, x, y)),
{
    if fits(SafeOrder::Subset, y) {
        match (x, y) {
            (ValueModel::List(a), ValueModel::List(b)) => {
                lemma_inter_members(a, b);
                let met = list_inter(a, b);
                if met.len() > 0 {
                    assert(met.contains(met[0]));
                    assert(a.contains(met[0]));
                }
            },
            _ => {},
        }
    }
}

} // verus!
