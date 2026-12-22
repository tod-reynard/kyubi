// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! `resolve` and `inspect`: the resolution fold over a [`LayerStack`], and the
//! same fold with a report of what each layer did.
use super::fold::{LayerReport, ResolvedModel, Role, StepKind, Trace, Trust};
#[cfg(verus_only)]
use super::fold::{
    Placed, Step, VState, active_role, contribution, effective_merge, lemma_trace_is_the_fold,
    meet_gives, spec_reports, spec_resolve, step_kind, trace, tstep,
};
#[cfg(verus_only)]
use super::layer::permitted;
use super::layer::{
    Facts, Ignored, Layer, LayerKey, MergeKind, Permit, Scope, SettingMeta, layer_applies, permits,
    same_value_of,
};
use super::order::meet_values;
use super::stack::LayerStack;
#[cfg(verus_only)]
use super::value::entries_model;
use super::value::{Value, find_key, merge_values, union_values};
use vstd::prelude::*;

verus! {

/// Positions in a stack, as integers.
pub open spec fn as_ints(positions: Seq<usize>) -> Seq<int> {
    Seq::new(positions.len(), |i: int| positions[i] as int)
}

/// A position that may be absent, as an integer.
pub open spec fn opt_int(position: Option<usize>) -> Option<int> {
    match position {
        Some(at) => Some(at as int),
        None => None,
    }
}

/// The answer of [`resolve`].
pub struct Resolved {
    /// The effective value.
    pub value: Value,
    /// A policy layer set it: the setting is managed.
    pub locked: bool,
}

impl View for Resolved {
    type V = ResolvedModel;

    open spec fn view(&self) -> ResolvedModel {
        ResolvedModel { value: self.value@, locked: self.locked }
    }
}

/// The answer of [`inspect`].
pub struct Inspection {
    /// The effective value, equal to the one [`resolve`] returns.
    pub value: Value,
    /// A policy layer set it.
    pub locked: bool,
    /// One report for every layer that defines the key, in application
    /// order.
    pub layers: Vec<LayerReport>,
}

/// The state of the fold over a stack, with its record.
struct Folded {
    /// The result so far.
    acc: Value,
    /// A layer has anchored the setting.
    anchored: bool,
    /// A policy layer has set the value.
    locked: bool,
    /// The layer that last gave the result its value, by setting it or by a
    /// meet that gave its own value.
    winner: Option<usize>,
    /// The layers since the winner, or since the start while there is none,
    /// whose meet changed the result, the winner included when it gave the
    /// value by a meet.
    tightened: Vec<usize>,
    /// The layers since the last layer that set the value whose own value
    /// was not applied in full.
    clamped: Vec<usize>,
    /// The layers since the last layer that set the value whose value was
    /// merged in.
    merged: Vec<usize>,
}

impl View for Folded {
    type V = Trace;

    closed spec fn view(&self) -> Trace {
        Trace {
            v: VState { acc: self.acc@, anchored: self.anchored, locked: self.locked },
            winner: opt_int(self.winner),
            tightened: as_ints(self.tightened@),
            clamped: as_ints(self.clamped@),
            merged: as_ints(self.merged@),
        }
    }
}

/// `as_ints` of a list with one more position.
proof fn lemma_as_ints_push(positions: Seq<usize>, at: usize)
    ensures
        as_ints(positions.push(at)) == as_ints(positions).push(at as int),
{
    assert(as_ints(positions.push(at)) =~= as_ints(positions).push(at as int));
}

/// The merge kind the fold uses.
fn effective_merge_of(meta: &SettingMeta) -> (kind: MergeKind)
    ensures
        kind == effective_merge(meta@),
{
    let tighten = matches!(meta.merge, MergeKind::TightenOnly);
    match meta.order {
        Some(_) => if tighten {
            MergeKind::TightenOnly
        } else {
            MergeKind::Replace
        },
        None => if tighten {
            MergeKind::Replace
        } else {
            meta.merge
        },
    }
}

/// SR-14. Whether a layer may set a setting to a value.
pub(super) fn is_permitted(meta: &SettingMeta, key: &LayerKey, v: &Value) -> (ok: bool)
    ensures
        ok == permitted(meta@, *key, v@),
{
    match permits(meta, key) {
        Permit::Any => true,
        Permit::EmptyOnly => v.is_empty_set(),
        Permit::Never(_) => false,
    }
}

/// SR-14. A layer's value for the key, when the layer contributes it.
fn contribution_of<'a>(
    layer: &'a Layer,
    Ghost(trusted): Ghost<bool>,
    key: &str,
    meta: &SettingMeta,
    facts: Facts,
) -> (v: Option<&'a Value>)
    ensures
        match v {
            Some(value) => contribution(Placed { layer: layer@, trusted }, key@, meta@, facts)
                == Some(Step { value: value@, trusted, policy: layer@.key.scope is Policy }),
            None => contribution(Placed { layer: layer@, trusted }, key@, meta@, facts) is None,
        },
{
    match find_key(&layer.entries, key) {
        Some(j) => {
            let value = &layer.entries.as_slice()[j].1;
            proof {
                assert(entries_model(layer.entries@)[j as int].1 == value@);
            }
            if layer_applies(&layer.key, facts) && is_permitted(meta, &layer.key, value) {
                Some(value)
            } else {
                None
            }
        },
        None => None,
    }
}

/// The fold over a stack, with its record.
fn fold_stack(stack: &LayerStack, key: &str, meta: &SettingMeta, facts: Facts) -> (f: Folded)
    ensures
        f@ == trace(stack@, key@, meta@, facts),
{
    let n = stack.len();
    let merge = effective_merge_of(meta);
    let mut f = Folded {
        acc: meta.default.duplicate(),
        anchored: false,
        locked: false,
        winner: None,
        tightened: Vec::new(),
        clamped: Vec::new(),
        merged: Vec::new(),
    };
    let mut at: usize = 0;
    proof {
        assert(stack@.take(0) =~= Seq::<Placed>::empty());
        assert(as_ints(f.tightened@) =~= Seq::<int>::empty());
        assert(as_ints(f.clamped@) =~= Seq::<int>::empty());
        assert(as_ints(f.merged@) =~= Seq::<int>::empty());
    }
    while at < n
        invariant
            at <= n,
            n == stack@.len(),
            merge == effective_merge(meta@),
            f@ == trace(stack@.take(at as int), key@, meta@, facts),
        decreases n - at,
    {
        let layer = stack.layer_at(at);
        let trusted = stack.trusted_at(at);
        let ghost before = f@;
        proof {
            assert(stack@.take(at as int + 1).drop_last() =~= stack@.take(at as int));
            assert(stack@.take(at as int + 1).last() == stack@[at as int]);
            assert(stack@[at as int] == Placed { layer: layer@, trusted });
        }
        if let Some(value) = contribution_of(layer, Ghost(trusted), key, meta, facts) {
            let policy = matches!(layer.key.scope, Scope::Policy);
            let untrusted_secure = meta.order.is_some() && !trusted;
            let ghost step = Step { value: value@, trusted, policy };
            let ghost expected = tstep(meta@, before, step, at as int);
            let kind = if untrusted_secure {
                StepKind::Meet
            } else if policy {
                StepKind::Set
            } else {
                match merge {
                    MergeKind::TightenOnly => if f.anchored {
                        StepKind::Meet
                    } else {
                        StepKind::Set
                    },
                    MergeKind::Replace => StepKind::Set,
                    MergeKind::DeepMerge => StepKind::Deep,
                    MergeKind::Union => StepKind::Union,
                }
            };
            proof {
                assert(kind == step_kind(meta@, before.v.anchored, step));
            }
            match kind {
                StepKind::Meet => {
                    let met = match meta.order {
                        Some(order) => meet_values(order, &f.acc, value),
                        None => value.duplicate(),
                    };
                    let changed = !same_value_of(meta, &met, &f.acc);
                    let own = same_value_of(meta, &met, value);
                    proof {
                        assert((own && changed) == meet_gives(meta@, before.v.acc, met@, value@));
                    }
                    if own && changed {
                        f.winner = Some(at);
                        f.tightened = vec![at];
                        proof {
                            assert(as_ints(f.tightened@) =~= seq![at as int]);
                        }
                    } else {
                        if changed {
                            proof {
                                lemma_as_ints_push(f.tightened@, at);
                            }
                            f.tightened.push(at);
                        }
                        if !own {
                            proof {
                                lemma_as_ints_push(f.clamped@, at);
                            }
                            f.clamped.push(at);
                        }
                    }
                    f.acc = met;
                },
                StepKind::Set => {
                    f.acc = value.duplicate();
                    f.winner = Some(at);
                    f.tightened = Vec::new();
                    f.clamped = Vec::new();
                    f.merged = Vec::new();
                    proof {
                        assert(as_ints(f.tightened@) =~= Seq::<int>::empty());
                        assert(as_ints(f.clamped@) =~= Seq::<int>::empty());
                        assert(as_ints(f.merged@) =~= Seq::<int>::empty());
                    }
                },
                StepKind::Deep => {
                    f.acc = merge_values(&f.acc, value);
                    proof {
                        lemma_as_ints_push(f.merged@, at);
                    }
                    f.merged.push(at);
                },
                StepKind::Union => {
                    f.acc = union_values(&f.acc, value);
                    proof {
                        lemma_as_ints_push(f.merged@, at);
                    }
                    f.merged.push(at);
                },
            }
            f.anchored = f.anchored || untrusted_secure || policy
                || matches!(
                merge,
                MergeKind::TightenOnly
            );
            f.locked = f.locked || policy;
            proof {
                assert(f@.v == expected.v);
                assert(f@.winner == expected.winner);
                assert(f@.tightened == expected.tightened);
                assert(f@.clamped == expected.clamped);
                assert(f@.merged == expected.merged);
            }
        }
        at += 1;
    }
    proof {
        assert(stack@.take(n as int) =~= stack@);
    }
    f
}

/// Whether a list of positions holds `at`.
fn has_position(positions: &Vec<usize>, at: usize) -> (found: bool)
    ensures
        found == as_ints(positions@).contains(at as int),
{
    let mut i: usize = 0;
    while i < positions.len()
        invariant
            i <= positions@.len(),
            forall|k: int| 0 <= k < i ==> #[trigger] as_ints(positions@)[k] != at as int,
        decreases positions@.len() - i,
    {
        if positions.as_slice()[i] == at {
            proof {
                assert(as_ints(positions@)[i as int] == at as int);
            }
            return true;
        }
        proof {
            assert(as_ints(positions@)[i as int] != at as int);
        }
        i += 1;
    }
    false
}

/// SR-8. The part a contributing layer played in the result.
fn active_role_of(f: &Folded, at: usize) -> (role: Role)
    ensures
        role == active_role(f@, at as int),
{
    let winner = match f.winner {
        Some(w) => w == at,
        None => false,
    };
    if winner {
        return Role::Winner { tightened: has_position(&f.tightened, at) };
    }
    let tightened = has_position(&f.tightened, at);
    let clamped = has_position(&f.clamped, at);
    if tightened || clamped {
        Role::Met { tightened, clamped }
    } else if has_position(&f.merged, at) {
        Role::Merged
    } else {
        Role::Overridden
    }
}

/// SR-1 to SR-4, SR-10. Resolves a setting for a context: the stack of the
/// context's layers, the setting's key and metadata, and the context's
/// condition facts.
///
/// The result is `spec_resolve`: the fold of configuration.md over the
/// layers that define the key, apply in the context and may set the setting.
/// It starts from the plain default; an untrusted layer of a
/// security-ordered setting is met with the result so far; a policy layer
/// pins; and the other layers combine by the setting's merge kind. `locked`
/// says whether a policy layer set the value (SR-4). The function has no
/// precondition and never panics (SR-10).
pub fn resolve(stack: &LayerStack, key: &str, meta: &SettingMeta, facts: Facts) -> (r: Resolved)
    ensures
        r@ == spec_resolve(stack@, key@, meta@, facts),
{
    let f = fold_stack(stack, key, meta, facts);
    proof {
        lemma_trace_is_the_fold(stack@, key@, meta@, facts);
    }
    Resolved { value: f.acc, locked: f.locked }
}

/// SR-8, SR-14. Resolves a setting as [`resolve`] does, and reports what
/// each layer that defines the key did.
///
/// `value` and `locked` are those of [`resolve`]. `layers` holds one report
/// for every layer that defines the key, in application order, with the
/// layer's trust and its [`Role`]: the winner, the last layer that gave the
/// result its value, by setting it or by a meet that gave its own value,
/// with whether it limited the result; the other layers met with the
/// result, with whether each limited it and whether its own value was
/// limited; the layers merged in; the layers
/// that contribute and were overridden; the layers that may not set the
/// setting, with the reason [`permits`] gives; and the condition blocks that
/// do not hold.
pub fn inspect(stack: &LayerStack, key: &str, meta: &SettingMeta, facts: Facts) -> (i: Inspection)
    ensures
        i.value@ == spec_resolve(stack@, key@, meta@, facts).value,
        i.locked == spec_resolve(stack@, key@, meta@, facts).locked,
        i.layers@ == spec_reports(stack@, key@, meta@, facts, stack@.len() as int),
{
    let f = fold_stack(stack, key, meta, facts);
    proof {
        lemma_trace_is_the_fold(stack@, key@, meta@, facts);
    }
    let n = stack.len();
    let mut layers: Vec<LayerReport> = Vec::new();
    let mut at: usize = 0;
    while at < n
        invariant
            at <= n,
            n == stack@.len(),
            f@ == trace(stack@, key@, meta@, facts),
            layers@ == spec_reports(stack@, key@, meta@, facts, at as int),
        decreases n - at,
    {
        let layer = stack.layer_at(at);
        let trusted = stack.trusted_at(at);
        if let Some(j) = find_key(&layer.entries, key) {
            let value = &layer.entries.as_slice()[j].1;
            proof {
                assert(entries_model(layer.entries@)[j as int].1 == value@);
            }
            let ignored = match permits(meta, &layer.key) {
                Permit::Never(reason) => Some(reason),
                Permit::EmptyOnly => if value.is_empty_set() {
                    None
                } else {
                    Some(Ignored::NonEmptyScope)
                },
                Permit::Any => None,
            };
            let role = match ignored {
                Some(reason) => Role::Ignored(reason),
                None => if layer_applies(&layer.key, facts) {
                    active_role_of(&f, at)
                } else {
                    Role::Inactive
                },
            };
            let trust = if trusted {
                Trust::Trusted
            } else {
                Trust::Untrusted
            };
            layers.push(LayerReport { key: layer.key, trust, role });
        }
        at += 1;
    }
    Inspection { value: f.acc, locked: f.locked, layers }
}

} // verus!
