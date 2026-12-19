// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The resolution fold, as a specification
//! ([configuration.md](../../../../docs/configuration.md), *The resolution
//! fold*).
//!
//! For one setting, a stack of layers comes down to a list of [`Step`]s: one
//! for each layer that defines the key, applies in the context and may set
//! the setting to its value. [`vfold`] folds the steps into the result,
//! starting from the plain default. Every property of the resolver is a
//! statement about the steps of one stack or of two.
//!
//! [`trace`] is the same fold with a record of which layer did what, for
//! `inspect` (SR-8).
#[cfg(verus_only)]
use super::layer::{
    Facts, MergeKind, MetaModel, Permit, Scope, applies, permitted, same_value, spec_permits,
};
use super::layer::{Ignored, LayerKey, LayerModel};
#[cfg(verus_only)]
use super::order::meet;
use super::value::ValueModel;
#[cfg(verus_only)]
use super::value::{deep_merge, has_key, index_of, is_empty_set, value_union};
use vstd::prelude::*;

verus! {

/// A layer in a stack, with the trust the core derived for it.
pub ghost struct Placed {
    /// The layer.
    pub layer: LayerModel,
    /// Whether it is trusted (SR-13).
    pub trusted: bool,
}

/// What one layer contributes to one setting.
pub ghost struct Step {
    /// The layer's value for the key.
    pub value: ValueModel,
    /// Whether the layer is trusted.
    pub trusted: bool,
    /// Whether the layer is a policy layer.
    pub policy: bool,
}

/// The state of the fold: the result so far, whether a tighten-only setting
/// has its anchor, and whether a policy layer set the value.
pub ghost struct VState {
    /// The result so far.
    pub acc: ValueModel,
    /// A layer has anchored the setting.
    pub anchored: bool,
    /// A policy layer has set the value.
    pub locked: bool,
}

/// The model of a `Resolved`.
pub ghost struct ResolvedModel {
    /// The effective value.
    pub value: ValueModel,
    /// A policy layer set it.
    pub locked: bool,
}

/// The fold with its record of which layer did what, for `inspect`.
pub ghost struct Trace {
    /// The state of the fold.
    pub v: VState,
    /// The layer that last gave the result its value, by its position in the
    /// stack: the last layer that set it, or whose meet gave its own value
    /// (S-5). `None` while the value is still the default's.
    pub winner: Option<int>,
    /// The layers since the winner, or since the start while there is none,
    /// whose meet changed the result, the winner included when it gave the
    /// value by a meet.
    pub tightened: Seq<int>,
    /// The layers since the last layer that set the value whose value was
    /// met and is not the same as the result of that meet: it would have
    /// loosened, so it was limited.
    pub clamped: Seq<int>,
    /// The layers since the last layer that set the value whose value was
    /// merged in by `deep-merge` or `union`.
    pub merged: Seq<int>,
}

/// Whether a layer defines the key.
pub open spec fn defines(p: Placed, key: Seq<char>) -> bool {
    has_key(p.layer.entries, key)
}

/// A layer's value for a key it defines.
pub open spec fn value_at(p: Placed, key: Seq<char>) -> ValueModel {
    p.layer.entries[index_of(p.layer.entries, key)].1
}

/// SR-14. What a layer contributes to a setting: a step when it defines the
/// key, applies in the context and may set the setting to its value, and
/// nothing otherwise.
pub open spec fn contribution(p: Placed, key: Seq<char>, meta: MetaModel, facts: Facts) -> Option<
    Step,
> {
    if defines(p, key) && applies(p.layer.key, facts) && permitted(
        meta,
        p.layer.key,
        value_at(p, key),
    ) {
        Some(
            Step {
                value: value_at(p, key),
                trusted: p.trusted,
                policy: p.layer.key.scope is Policy,
            },
        )
    } else {
        None
    }
}

/// The steps of a stack for one setting, in application order.
pub open spec fn steps(s: Seq<Placed>, key: Seq<char>, meta: MetaModel, facts: Facts) -> Seq<Step>
    decreases s.len(),
{
    if s.len() == 0 {
        Seq::empty()
    } else {
        let rest = steps(s.drop_last(), key, meta, facts);
        match contribution(s.last(), key, meta, facts) {
            Some(step) => rest.push(step),
            None => rest,
        }
    }
}

/// The merge kind the fold uses. The registry lets only `replace` and
/// `tighten-only` settings have a safety order, and requires one of a
/// `tighten-only` setting. The fold answers for any metadata: a
/// security-ordered setting of another kind is read as `replace`, and
/// `tighten-only` without an order as `replace` too.
pub open spec fn effective_merge(meta: MetaModel) -> MergeKind {
    match meta.order {
        Some(_) => if meta.merge is TightenOnly {
            MergeKind::TightenOnly
        } else {
            MergeKind::Replace
        },
        None => if meta.merge is TightenOnly {
            MergeKind::Replace
        } else {
            meta.merge
        },
    }
}

/// What a step does to the result, the branches of the fold in its order:
/// an untrusted layer of a security-ordered setting is met; a policy layer
/// sets; a `tighten-only` layer sets when it is the anchor and is met after
/// it; a `replace` layer sets; `deep-merge` and `union` layers merge.
pub open spec fn step_kind(meta: MetaModel, anchored: bool, step: Step) -> StepKind {
    if meta.order is Some && !step.trusted {
        StepKind::Meet
    } else if step.policy {
        StepKind::Set
    } else {
        match effective_merge(meta) {
            MergeKind::TightenOnly => if anchored {
                StepKind::Meet
            } else {
                StepKind::Set
            },
            MergeKind::Replace => StepKind::Set,
            MergeKind::DeepMerge => StepKind::Deep,
            MergeKind::Union => StepKind::Union,
        }
    }
}

/// The result after one step.
pub open spec fn stepped_value(
    meta: MetaModel,
    kind: StepKind,
    acc: ValueModel,
    step: Step,
) -> ValueModel {
    match kind {
        StepKind::Meet => match meta.order {
            Some(order) => meet(order, acc, step.value),
            None => step.value,
        },
        StepKind::Set => step.value,
        StepKind::Deep => deep_merge(acc, step.value),
        StepKind::Union => value_union(acc, step.value),
    }
}

/// One step of the fold.
pub open spec fn vstep(meta: MetaModel, state: VState, step: Step) -> VState {
    let kind = step_kind(meta, state.anchored, step);
    VState {
        acc: stepped_value(meta, kind, state.acc, step),
        anchored: state.anchored || (meta.order is Some && !step.trusted) || step.policy
            || effective_merge(meta) is TightenOnly,
        locked: state.locked || step.policy,
    }
}

/// The fold's start: the plain default.
pub open spec fn initial(meta: MetaModel) -> VState {
    VState { acc: meta.default, anchored: false, locked: false }
}

/// The fold over a setting's steps.
pub open spec fn vfold(meta: MetaModel, steps: Seq<Step>) -> VState
    decreases steps.len(),
{
    if steps.len() == 0 {
        initial(meta)
    } else {
        vstep(meta, vfold(meta, steps.drop_last()), steps.last())
    }
}

/// SR-1 to SR-4. The effective value of a setting for a stack and a
/// context's facts: the fold over the stack's steps for the key.
pub open spec fn spec_resolve(
    s: Seq<Placed>,
    key: Seq<char>,
    meta: MetaModel,
    facts: Facts,
) -> ResolvedModel {
    let state = vfold(meta, steps(s, key, meta, facts));
    ResolvedModel { value: state.acc, locked: state.locked }
}

/// SR-4. `locked`: some policy layer defines the key with a value
/// `permitted` accepts.
pub open spec fn locked(s: Seq<Placed>, key: Seq<char>, meta: MetaModel, facts: Facts) -> bool {
    exists|i: int|
        0 <= i < s.len() && (#[trigger] s[i]).layer.key.scope is Policy && contribution(
            s[i],
            key,
            meta,
            facts,
        ) is Some
}

/// SR-8. Whether a meet gave the layer's own value: the result after the
/// meet is the same value as the layer's (`same_value`, so a set in another
/// order counts as the same, S-11) and not the same as the result before it.
/// The layer then gave the value, as a layer that sets it does (S-5).
pub open spec fn meet_gives(
    meta: MetaModel,
    before: ValueModel,
    after: ValueModel,
    layer: ValueModel,
) -> bool {
    same_value(meta, after, layer) && !same_value(meta, after, before)
}

/// One step of the fold with its record.
///
/// A layer that sets the value becomes the winner, and the record since the
/// winner starts again: every earlier layer's value was replaced. A meet
/// records, each by `same_value`, whether it changed the result
/// (`tightened`) and whether the result is not the layer's own value
/// (`clamped`). A meet that gives its own value ([`meet_gives`]) becomes
/// the winner and the only layer that limits the result: the earlier
/// layers that tightened gave a value it is at least as safe as, so without
/// them the result is the same, and they no longer count as limiting. The
/// layers clamped before it stay clamped, a layer that also tightened
/// included, since their own values were still not applied; an earlier
/// layer that tightened and was not clamped is overridden, like a winner
/// that set the value (audit of the frozen spec, 2026-12-19, findings 1
/// and 2; re-audit, finding 2; third audit, finding 1).
pub open spec fn tstep(meta: MetaModel, t: Trace, step: Step, at: int) -> Trace {
    let kind = step_kind(meta, t.v.anchored, step);
    let next = vstep(meta, t.v, step);
    match kind {
        StepKind::Set => Trace {
            v: next,
            winner: Some(at),
            tightened: Seq::empty(),
            clamped: Seq::empty(),
            merged: Seq::empty(),
        },
        StepKind::Meet => if meet_gives(meta, t.v.acc, next.acc, step.value) {
            Trace {
                v: next,
                winner: Some(at),
                tightened: seq![at],
                clamped: t.clamped,
                merged: t.merged,
            }
        } else {
            Trace {
                v: next,
                winner: t.winner,
                tightened: if !same_value(meta, next.acc, t.v.acc) {
                    t.tightened.push(at)
                } else {
                    t.tightened
                },
                clamped: if !same_value(meta, next.acc, step.value) {
                    t.clamped.push(at)
                } else {
                    t.clamped
                },
                merged: t.merged,
            }
        },
        StepKind::Deep | StepKind::Union => Trace {
            v: next,
            winner: t.winner,
            tightened: t.tightened,
            clamped: t.clamped,
            merged: t.merged.push(at),
        },
    }
}

/// The fold over a stack, with its record.
pub open spec fn trace(s: Seq<Placed>, key: Seq<char>, meta: MetaModel, facts: Facts) -> Trace
    decreases s.len(),
{
    if s.len() == 0 {
        Trace {
            v: initial(meta),
            winner: None,
            tightened: Seq::empty(),
            clamped: Seq::empty(),
            merged: Seq::empty(),
        }
    } else {
        let t = trace(s.drop_last(), key, meta, facts);
        match contribution(s.last(), key, meta, facts) {
            Some(step) => tstep(meta, t, step, s.len() - 1),
            None => t,
        }
    }
}

/// SR-8. The part a contributing layer played in the result.
pub open spec fn active_role(t: Trace, at: int) -> Role {
    if t.winner == Some(at) {
        Role::Winner { tightened: t.tightened.contains(at) }
    } else if t.tightened.contains(at) || t.clamped.contains(at) {
        Role::Met { tightened: t.tightened.contains(at), clamped: t.clamped.contains(at) }
    } else if t.merged.contains(at) {
        Role::Merged
    } else {
        Role::Overridden
    }
}

/// SR-8, SR-14. The part a layer that defines the key played: ignored with
/// the reason when it may not set the setting to its value, inactive when
/// its condition block does not hold, and otherwise its part in the fold.
pub open spec fn spec_role(
    s: Seq<Placed>,
    key: Seq<char>,
    meta: MetaModel,
    facts: Facts,
    at: int,
) -> Role {
    let p = s[at];
    match spec_permits(meta, p.layer.key) {
        Permit::Never(reason) => Role::Ignored(reason),
        permit => if permit is EmptyOnly && !is_empty_set(value_at(p, key)) {
            Role::Ignored(Ignored::NonEmptyScope)
        } else if !applies(p.layer.key, facts) {
            Role::Inactive
        } else {
            active_role(trace(s, key, meta, facts), at)
        },
    }
}

/// The report of the layer at `at`.
pub open spec fn spec_report(
    s: Seq<Placed>,
    key: Seq<char>,
    meta: MetaModel,
    facts: Facts,
    at: int,
) -> LayerReport {
    LayerReport {
        key: s[at].layer.key,
        trust: if s[at].trusted {
            Trust::Trusted
        } else {
            Trust::Untrusted
        },
        role: spec_role(s, key, meta, facts, at),
    }
}

/// SR-8. The reports of the first `n` layers of a stack: one for every layer
/// that defines the key, in stack order.
pub open spec fn spec_reports(
    s: Seq<Placed>,
    key: Seq<char>,
    meta: MetaModel,
    facts: Facts,
    n: int,
) -> Seq<LayerReport>
    decreases n,
{
    if n <= 0 {
        Seq::empty()
    } else {
        let rest = spec_reports(s, key, meta, facts, n - 1);
        if defines(s[n - 1], key) {
            rest.push(spec_report(s, key, meta, facts, n - 1))
        } else {
            rest
        }
    }
}

/// What a step of the fold does to the result.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum StepKind {
    /// The result becomes the meet of itself and the layer's value.
    Meet,
    /// The result becomes the layer's value.
    Set,
    /// The layer's value is merged in by `deep-merge`.
    Deep,
    /// The layer's value is merged in by `union`.
    Union,
}

/// Whether the core trusts a layer (SR-13).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Trust {
    /// The layer is trusted.
    Trusted,
    /// The layer may only tighten a security-ordered setting: a space layer
    /// whose binding is not pinned, or a condition block another member of
    /// the room can make hold.
    Untrusted,
}

/// The part a layer that defines a key played in the key's result (SR-8).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// The layer that last gave the result its value: the winner, which set
    /// it or whose meet gave its own value. Layers marked [`Role::Met`] after
    /// it and [`Role::Merged`] changed it afterwards.
    Winner {
        /// It gave the value by a meet that changed the result: it also
        /// limits the result ("Limited by", SR-8's `clamped_by`).
        tightened: bool,
    },
    /// The layer's value was met with the result so far, and it is not the
    /// winner.
    Met {
        /// The meet changed the result: this layer limits it ("Limited by").
        tightened: bool,
        /// The meet did not give this layer's own value: it would have
        /// loosened the result, so it was not applied in full.
        clamped: bool,
    },
    /// The layer's value was merged in by `deep-merge` or `union`.
    Merged,
    /// The layer may set the setting and applies, and a later layer's value
    /// replaced the result it contributed to, or its own value was applied
    /// and a later meet gave a value at least as safe; or its value was met
    /// and changed nothing.
    Overridden,
    /// The layer may not set the setting to its value, for the reason given.
    Ignored(Ignored),
    /// The layer is a condition block that does not hold in the context.
    Inactive,
}

/// What `inspect` says of one layer that defines the key.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct LayerReport {
    /// The layer, by its key in the stack.
    pub key: LayerKey,
    /// Its trust.
    pub trust: Trust,
    /// The part it played.
    pub role: Role,
}

/// The fold with its record agrees with the fold over the steps.
pub proof fn lemma_trace_is_the_fold(s: Seq<Placed>, key: Seq<char>, meta: MetaModel, facts: Facts)
    ensures
        trace(s, key, meta, facts).v == vfold(meta, steps(s, key, meta, facts)),
    decreases s.len(),
{
    if s.len() > 0 {
        lemma_trace_is_the_fold(s.drop_last(), key, meta, facts);
        let rest = steps(s.drop_last(), key, meta, facts);
        match contribution(s.last(), key, meta, facts) {
            Some(step) => {
                assert(rest.push(step).drop_last() =~= rest);
            },
            None => {},
        }
    }
}

/// The steps of a stack with one more layer.
pub proof fn lemma_steps_push(
    s: Seq<Placed>,
    p: Placed,
    key: Seq<char>,
    meta: MetaModel,
    facts: Facts,
)
    ensures
        steps(s.push(p), key, meta, facts) == match contribution(p, key, meta, facts) {
            Some(step) => steps(s, key, meta, facts).push(step),
            None => steps(s, key, meta, facts),
        },
{
    assert(s.push(p).drop_last() =~= s);
}

/// The fold over steps with one more step.
pub proof fn lemma_vfold_push(meta: MetaModel, st: Seq<Step>, step: Step)
    ensures
        vfold(meta, st.push(step)) == vstep(meta, vfold(meta, st), step),
{
    assert(st.push(step).drop_last() =~= st);
}

/// The steps of two stacks joined are the two lists of steps joined.
pub proof fn lemma_steps_concat(
    a: Seq<Placed>,
    b: Seq<Placed>,
    key: Seq<char>,
    meta: MetaModel,
    facts: Facts,
)
    ensures
        steps(a + b, key, meta, facts) == steps(a, key, meta, facts) + steps(b, key, meta, facts),
    decreases b.len(),
{
    if b.len() == 0 {
        assert(a + b =~= a);
        assert(steps(a, key, meta, facts) + steps(b, key, meta, facts) =~= steps(
            a,
            key,
            meta,
            facts,
        ));
    } else {
        lemma_steps_concat(a, b.drop_last(), key, meta, facts);
        assert((a + b).drop_last() =~= a + b.drop_last());
        assert((a + b).last() == b.last());
        let head = steps(a, key, meta, facts);
        let tail = steps(b.drop_last(), key, meta, facts);
        match contribution(b.last(), key, meta, facts) {
            Some(step) => {
                assert((head + tail).push(step) =~= head + tail.push(step));
            },
            None => {},
        }
    }
}

} // verus!
