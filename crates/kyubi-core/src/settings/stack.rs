// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The layer stack of a context: its layers in application order, each with
//! the trust the core derived for it.
//!
//! [`LayerStack::new`] is the checked constructor (SR-0). It sorts the layers
//! itself (SR-7, SR-9), checks them against the context's space chain, and
//! derives each layer's trust from the chain's pins and the layer's
//! conditions (SR-13). No input lets the caller mark a layer as trusted.
#[cfg(verus_only)]
use super::chain::pinned_through;
use super::chain::{ChainModel, Hop, SpaceChain};
use super::fold::{Placed, Trust};
use super::layer::{Layer, LayerKey, Scope, Source, block_untrusted, key_rank_of};
#[cfg(verus_only)]
use super::layer::{
    LayerModel, cond_untrusted, key_rank, layers_model, lemma_key_rank_is_injective,
};
use super::seqs::{bytes_eq, flags_copy, indices_copy, insert_at};
#[cfg(verus_only)]
use super::seqs::{increasing, lemma_insert_keeps_increasing, lemma_insert_props};
use super::value::{Value, find_key};
#[cfg(verus_only)]
use super::value::{ValueModel, entries_model, index_of, lemma_index_of};
use vstd::prelude::*;

verus! {

/// SR-13. `trusted`: a layer's trust, from its key and the context's space
/// chain. A space layer is trusted exactly when every hop from the context to
/// its space was selected by a pin, and a condition block exactly when it
/// holds none of the conditions another member of the room can make hold.
pub open spec fn spec_trusted(key: LayerKey, chain: ChainModel) -> bool {
    &&& key.scope is Space ==> pinned_through(chain, key.depth as int)
    &&& key.condition is Some ==> !cond_untrusted(key.condition->0)
}

/// SR-0. Whether two of the layers share scope, chain position, condition
/// and source.
pub open spec fn shares_key(input: Seq<LayerModel>) -> bool {
    exists|i: int, j: int|
        #![trigger input[i], input[j]]
        0 <= i < j < input.len() && input[i].key == input[j].key
}

/// SR-0. Whether a layer's entries define a key twice.
pub open spec fn repeats_key(entries: Seq<(Seq<char>, ValueModel)>) -> bool {
    exists|m: int, n: int|
        #![trigger entries[m], entries[n]]
        0 <= m < n < entries.len() && entries[m].0 == entries[n].0
}

/// SR-0. Whether some layer defines a key twice.
pub open spec fn some_repeats(input: Seq<LayerModel>) -> bool {
    exists|i: int| 0 <= i < input.len() && repeats_key((#[trigger] input[i]).entries)
}

/// SR-0. Whether a layer is a policy layer that holds a condition block.
pub open spec fn policy_block(layer: LayerModel) -> bool {
    layer.key.scope is Policy && layer.key.condition is Some
}

/// SR-0. Whether some policy layer holds a condition block.
pub open spec fn some_policy_block(input: Seq<LayerModel>) -> bool {
    exists|i: int| 0 <= i < input.len() && policy_block(#[trigger] input[i])
}

/// SR-25. Whether a layer has a depth where its scope has no chain. Only the
/// profile chain and the space chain have places to count; a layer of any
/// other scope has depth 0.
pub open spec fn stray_depth(layer: LayerModel) -> bool {
    layer.key.depth != 0 && !(layer.key.scope is Profile || layer.key.scope is Space)
}

/// SR-25. Whether some layer has a depth its scope does not use.
pub open spec fn some_stray_depth(input: Seq<LayerModel>) -> bool {
    exists|i: int| 0 <= i < input.len() && stray_depth(#[trigger] input[i])
}

/// SR-26. Whether a policy layer has a source that is no policy: only the
/// user's lock file, the machine policy file and the derived policy values
/// are.
pub open spec fn stray_policy(layer: LayerModel) -> bool {
    layer.key.scope is Policy && !(layer.key.source is File || layer.key.source is MachinePolicy
        || layer.key.source is Derived)
}

/// SR-26. Whether some policy layer has a source that is no policy.
pub open spec fn some_stray_policy(input: Seq<LayerModel>) -> bool {
    exists|i: int| 0 <= i < input.len() && stray_policy(#[trigger] input[i])
}

/// SR-13. Whether a layer belongs to the context the chain was walked for. A
/// space layer's table is the space of the chain entry its `depth` names,
/// and a room layer's table is the room the chain was walked from. Other
/// layers are bound to nothing.
pub open spec fn bound(layer: LayerModel, chain: ChainModel) -> bool {
    &&& layer.key.scope is Space ==> layer.key.depth < chain.hops.len() && layer.table == Some(
        chain.hops[layer.key.depth as int].space,
    )
    &&& layer.key.scope is Room ==> chain.room is Some && layer.table == chain.room
}

/// SR-13. Whether some space or room layer does not belong to the chain's
/// context.
pub open spec fn some_unbound(input: Seq<LayerModel>, chain: ChainModel) -> bool {
    exists|i: int| 0 <= i < input.len() && !bound(#[trigger] input[i], chain)
}

/// SR-13. Whether a layer is the table that holds the pin of chain entry
/// `hop`: the plain file layer of the room for the first entry, and of the
/// space one entry nearer for the others.
pub open spec fn pin_table(layer: LayerModel, hop: int) -> bool {
    &&& layer.key.condition is None
    &&& layer.key.source is File
    &&& if hop == 0 {
        layer.key.scope is Room
    } else {
        layer.key.scope is Space && layer.key.depth == hop - 1
    }
}

/// SR-13. Whether the layers hold the `settings_parent` entry that pins
/// chain entry `hop`.
pub open spec fn pin_confirmed(input: Seq<LayerModel>, chain: ChainModel, hop: int) -> bool {
    exists|i: int|
        0 <= i < input.len() && pin_table(#[trigger] input[i], hop) && input[i].settings_parent
            == Some(chain.hops[hop].space)
}

/// SR-13. Whether every hop the chain says a pin selected matches the
/// `settings_parent` entry in the layers.
pub open spec fn pins_match(input: Seq<LayerModel>, chain: ChainModel) -> bool {
    forall|hop: int|
        0 <= hop < chain.hops.len() && (#[trigger] chain.hops[hop]).how is Pin ==> pin_confirmed(
            input,
            chain,
            hop,
        )
}

/// SR-0, SR-13, SR-25, SR-26. Why a list of layers is refused, taking the checks in the
/// order of [`StackError`]'s variants, or `None` when it is accepted. The
/// answer does not depend on the order the layers are listed in (SR-9).
pub open spec fn first_error(input: Seq<LayerModel>, chain: ChainModel) -> Option<StackError> {
    if shares_key(input) {
        Some(StackError::DuplicateLayer)
    } else if some_repeats(input) {
        Some(StackError::RepeatedKey)
    } else if some_policy_block(input) {
        Some(StackError::PolicyBlock)
    } else if some_unbound(input, chain) {
        Some(StackError::ChainMismatch)
    } else if !pins_match(input, chain) {
        Some(StackError::PinMismatch)
    } else if some_stray_depth(input) {
        Some(StackError::StrayDepth)
    } else if some_stray_policy(input) {
        Some(StackError::StrayPolicy)
    } else {
        None
    }
}

/// SR-7. Whether a stack's layers are in application order, with no two of
/// the same rank.
pub open spec fn strictly_ordered(s: Seq<Placed>) -> bool {
    forall|i: int, j: int|
        #![trigger s[i], s[j]]
        0 <= i < j < s.len() ==> key_rank(s[i].layer.key) < key_rank(s[j].layer.key)
}

/// SR-13. Whether every layer of a stack carries the trust its key and the
/// chain give it.
pub open spec fn trust_derived(s: Seq<Placed>, chain: ChainModel) -> bool {
    forall|i: int|
        0 <= i < s.len() ==> (#[trigger] s[i]).trusted == spec_trusted(s[i].layer.key, chain)
}

/// Whether a stack holds the layer.
pub open spec fn holds(s: Seq<Placed>, layer: LayerModel) -> bool {
    exists|r: int| 0 <= r < s.len() && (#[trigger] s[r]).layer == layer
}

/// SR-0. What a stack built from the layers `input` is: the same layers,
/// each once, in application order (SR-7), each with its derived trust
/// (SR-13).
pub open spec fn is_stack_of(s: Seq<Placed>, input: Seq<LayerModel>, chain: ChainModel) -> bool {
    &&& s.len() == input.len()
    &&& forall|r: int| 0 <= r < s.len() ==> input.contains((#[trigger] s[r]).layer)
    &&& forall|i: int| 0 <= i < input.len() ==> holds(s, #[trigger] input[i])
    &&& strictly_ordered(s)
    &&& trust_derived(s, chain)
}

/// What holds of every stack [`LayerStack::new`] accepted: the conditions of
/// SR-0, SR-13 and SR-25, over the stack's model.
pub open spec fn well_formed(s: Seq<Placed>, chain: ChainModel) -> bool {
    &&& strictly_ordered(s)
    &&& trust_derived(s, chain)
    &&& forall|r: int| 0 <= r < s.len() ==> !policy_block((#[trigger] s[r]).layer)
    &&& forall|r: int| 0 <= r < s.len() ==> !repeats_key((#[trigger] s[r]).layer.entries)
    &&& forall|r: int| 0 <= r < s.len() ==> bound((#[trigger] s[r]).layer, chain)
    &&& forall|r: int| 0 <= r < s.len() ==> !stray_depth((#[trigger] s[r]).layer)
}

/// The stack of the layers `input` taken in the order `order`, with the
/// trust `trust` of each.
pub open spec fn placed(input: Seq<LayerModel>, trust: Seq<bool>, order: Seq<usize>) -> Seq<
    Placed,
> {
    Seq::new(
        order.len(),
        |r: int| Placed { layer: input[order[r] as int], trusted: trust[order[r] as int] },
    )
}

/// The ranks of the layers `input` taken in the order `order`.
pub open spec fn ranks_of(input: Seq<LayerModel>, order: Seq<usize>) -> Seq<int> {
    Seq::new(order.len(), |r: int| key_rank(input[order[r] as int].key))
}

/// Whether `order` lists every position of `input` once, in application
/// order.
pub open spec fn ordered_indices(input: Seq<LayerModel>, order: Seq<usize>) -> bool {
    &&& order.len() == input.len()
    &&& input.len() <= usize::MAX
    &&& forall|r: int| 0 <= r < order.len() ==> (#[trigger] order[r]) < input.len()
    &&& increasing(ranks_of(input, order))
    &&& forall|i: usize| i < input.len() ==> #[trigger] order.contains(i)
}

/// The invariant of a [`LayerStack`], over its parts.
pub open spec fn stack_inv(
    input: Seq<LayerModel>,
    trust: Seq<bool>,
    order: Seq<usize>,
    chain: ChainModel,
) -> bool {
    &&& trust.len() == input.len()
    &&& ordered_indices(input, order)
    &&& forall|i: int|
        0 <= i < input.len() ==> #[trigger] trust[i] == spec_trusted(input[i].key, chain)
    &&& first_error(input, chain) is None
}

/// Why [`LayerStack::new`] refuses a list of layers. The variants are in the
/// order the checks are made.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum StackError {
    /// Two layers share scope, chain position, condition and source.
    DuplicateLayer,
    /// A layer defines a key twice.
    RepeatedKey,
    /// A policy layer holds a condition block.
    PolicyBlock,
    /// A space or room layer does not belong to the chain's context: a space
    /// layer's table is not the space of the chain entry its depth names, or
    /// a room layer's table is not the room the chain was walked from.
    ChainMismatch,
    /// The chain says a pin selected a hop, and the layers hold no matching
    /// `settings_parent` entry.
    PinMismatch,
    /// A layer whose scope has no chain has a depth other than 0.
    StrayDepth,
    /// A policy layer comes from a source that is no policy.
    StrayPolicy,
}

/// The layers of one context in application order, each with its derived
/// trust. Only [`LayerStack::new`] and the edits of an existing stack make
/// one.
pub struct LayerStack {
    /// The layers, as they were given.
    layers: Vec<Layer>,
    /// The application order: positions in `layers`.
    order: Vec<usize>,
    /// The trust of each layer, by its position in `layers`.
    trust: Vec<bool>,
    /// The chain the trust was derived from. It is ghost state, erased from
    /// the built code.
    ghost_chain: Ghost<ChainModel>,
}

impl View for LayerStack {
    type V = Seq<Placed>;

    closed spec fn view(&self) -> Seq<Placed> {
        placed(layers_model(self.layers@), self.trust@, self.order@)
    }
}

impl LayerStack {
    /// The space chain the stack was built for.
    pub closed spec fn chain(self) -> ChainModel {
        self.ghost_chain@
    }

    /// SR-0, SR-7, SR-13. A stack's layers passed the constructor's checks,
    /// are in application order, and carry their derived trust.
    #[verifier::type_invariant]
    spec fn inv(self) -> bool {
        stack_inv(layers_model(self.layers@), self.trust@, self.order@, self.ghost_chain@)
    }

    /// SR-0. Builds the stack of a context from its layers, in whatever
    /// order they are listed, and the space chain that
    /// [`space_chain`](super::space_chain) returned for the context.
    ///
    /// It returns `Ok` exactly when no two layers share
    /// `(scope, depth, condition, source)`, no layer defines a key twice, no
    /// policy layer holds a condition block, every space and room layer
    /// belongs to the chain's context, every hop the chain says a pin
    /// selected matches the `settings_parent` entry in the layers (SR-13),
    /// every layer of a scope other than `profile` and `space` has depth 0
    /// (SR-25), and every policy layer comes from the user's lock file, the
    /// machine policy file or the derived values (SR-26).
    /// The result holds the same layers, sorted scope-major (SR-7), each
    /// with the trust `spec_trusted` gives it (SR-13). SR-9: the result
    /// does not depend on the order the layers were listed in.
    ///
    /// # Errors
    ///
    /// The first check that fails, in the order of [`StackError`]'s variants.
    pub fn new(layers: Vec<Layer>, chain: &SpaceChain) -> (r: Result<LayerStack, StackError>)
        ensures
            r is Ok <==> first_error(layers_model(layers@), chain@) is None,
            r matches Err(e) ==> first_error(layers_model(layers@), chain@) == Some(e),
            r matches Ok(stack) ==> is_stack_of(stack@, layers_model(layers@), chain@)
                && well_formed(stack@, chain@) && stack.chain() == chain@,
            // SR-25. A layer of a scope without a chain has no depth.
            r is Ok ==> forall|i: int|
                0 <= i < layers@.len() ==> (#[trigger] layers@[i]).key.depth == 0
                    || layers@[i].key.scope is Profile || layers@[i].key.scope is Space,
            r matches Err(e) && e is StrayDepth ==> exists|i: int|
                0 <= i < layers@.len() && (#[trigger] layers@[i]).key.depth != 0 && (
                layers@[i].key.scope is Default || layers@[i].key.scope is Application
                    || layers@[i].key.scope is Account || layers@[i].key.scope is Room
                    || layers@[i].key.scope is Session || layers@[i].key.scope is Policy),
            // SR-26. A policy layer has one of the three policy sources.
            r is Ok ==> forall|i: int|
                0 <= i < layers@.len() && (#[trigger] layers@[i]).key.scope is Policy ==> (
                layers@[i].key.source is File || layers@[i].key.source is MachinePolicy
                    || layers@[i].key.source is Derived),
            r matches Err(e) && e is StrayPolicy ==> exists|i: int|
                0 <= i < layers@.len() && (#[trigger] layers@[i]).key.scope is Policy && (
                layers@[i].key.source is BuiltIn || layers@[i].key.source is Sync
                    || layers@[i].key.source is CommandLine || layers@[i].key.source is Session),
    {
        let ghost input = layers_model(layers@);
        let Some(order) = sorted_order(&layers) else {
            return Err(StackError::DuplicateLayer);
        };
        if any_repeats(&layers) {
            return Err(StackError::RepeatedKey);
        }
        if any_policy_block(&layers) {
            return Err(StackError::PolicyBlock);
        }
        if any_unbound(&layers, chain) {
            return Err(StackError::ChainMismatch);
        }
        if !pins_confirmed(&layers, chain) {
            return Err(StackError::PinMismatch);
        }
        if any_stray_depth(&layers) {
            return Err(StackError::StrayDepth);
        }
        if any_stray_policy(&layers) {
            proof {
                let i = choose|i: int| 0 <= i < input.len() && stray_policy(#[trigger] input[i]);
                assert(input[i].key == layers@[i].key);
            }
            return Err(StackError::StrayPolicy);
        }
        let mut trust: Vec<bool> = Vec::new();
        let mut i: usize = 0;
        while i < layers.len()
            invariant
                i <= layers@.len(),
                input == layers_model(layers@),
                trust@.len() == i,
                forall|k: int|
                    0 <= k < i ==> #[trigger] trust@[k] == spec_trusted(input[k].key, chain@),
            decreases layers@.len() - i,
        {
            let trusted = trust_of(&layers.as_slice()[i].key, chain);
            proof {
                assert(input[i as int].key == layers@[i as int].key);
            }
            trust.push(trusted);
            i += 1;
        }
        proof {
            lemma_placed_is_well_formed(input, trust@, order@, chain@);
            assert forall|i: int| 0 <= i < layers@.len() implies !stray_depth(
                (#[trigger] layers@[i])@,
            ) && !stray_policy(layers@[i]@) by {
                assert(input[i] == layers@[i]@);
            }
        }
        Ok(LayerStack { layers, order, trust, ghost_chain: Ghost(chain@) })
    }

    /// The number of layers.
    pub fn len(&self) -> (n: usize)
        ensures
            n == self@.len(),
    {
        self.order.len()
    }

    /// Whether the stack has no layer.
    pub fn is_empty(&self) -> (empty: bool)
        ensures
            empty == (self@.len() == 0),
    {
        self.order.len() == 0
    }

    /// The layer at `at` in application order.
    pub fn layer(&self, at: usize) -> (layer: Option<&Layer>)
        ensures
            match layer {
                Some(l) => at < self@.len() && l@ == self@[at as int].layer,
                None => at >= self@.len(),
            },
    {
        if at < self.order.len() {
            Some(self.layer_at(at))
        } else {
            None
        }
    }

    /// SR-13. The derived trust of the layer at `at` in application order.
    pub fn trust(&self, at: usize) -> (trust: Option<Trust>)
        ensures
            match trust {
                Some(t) => at < self@.len() && (t is Trusted <==> self@[at as int].trusted),
                None => at >= self@.len(),
            },
    {
        if at < self.order.len() {
            if self.trusted_at(at) {
                Some(Trust::Trusted)
            } else {
                Some(Trust::Untrusted)
            }
        } else {
            None
        }
    }

    /// The layer at `at` in application order.
    pub(super) fn layer_at(&self, at: usize) -> (layer: &Layer)
        requires
            at < self@.len(),
        ensures
            layer@ == self@[at as int].layer,
            !repeats_key(layer@.entries),
    {
        proof {
            use_type_invariant(self);
            let input = layers_model(self.layers@);
            assert(!repeats_key(input[self.order@[at as int] as int].entries));
        }
        &self.layers.as_slice()[self.order.as_slice()[at]]
    }

    /// Whether the layer at `at` in application order is trusted.
    pub(super) fn trusted_at(&self, at: usize) -> (trusted: bool)
        requires
            at < self@.len(),
        ensures
            trusted == self@[at as int].trusted,
    {
        proof {
            use_type_invariant(self);
        }
        self.trust.as_slice()[self.order.as_slice()[at]]
    }

    /// The stack with the entries of the layer at `at` replaced. Nothing
    /// else of the layer changes, so its key, table and pin stay, and with
    /// them the order, every layer's trust and the chain.
    pub(super) fn with_entries(&self, at: usize, entries: Vec<(String, Value)>) -> (stack:
        LayerStack)
        requires
            at < self@.len(),
            !repeats_key(entries_model(entries@)),
        ensures
            stack@ == self@.update(
                at as int,
                Placed {
                    layer: LayerModel {
                        entries: entries_model(entries@),
                        ..self@[at as int].layer
                    },
                    trusted: self@[at as int].trusted,
                },
            ),
            stack.chain() == self.chain(),
    {
        proof {
            use_type_invariant(self);
        }
        let ghost input = layers_model(self.layers@);
        let ghost new_entries = entries_model(entries@);
        let idx = self.order.as_slice()[at];
        let ghost edited = LayerModel { entries: new_entries, ..input[idx as int] };
        let n = self.layers.len();
        let mut layers: Vec<Layer> = Vec::new();
        let mut i: usize = 0;
        while i < idx
            invariant
                i <= idx < n,
                n == self.layers@.len(),
                input == layers_model(self.layers@),
                layers@.len() == i,
                forall|k: int| 0 <= k < i ==> (#[trigger] layers@[k])@ == input[k],
            decreases idx - i,
        {
            layers.push(self.layers.as_slice()[i].duplicate());
            i += 1;
        }
        let mut changed = self.layers.as_slice()[idx].duplicate();
        changed.entries = entries;
        layers.push(changed);
        i = idx + 1;
        while i < n
            invariant
                idx < i <= n,
                n == self.layers@.len(),
                input == layers_model(self.layers@),
                layers@.len() == i,
                forall|k: int|
                    0 <= k < i ==> (#[trigger] layers@[k])@ == if k == idx {
                        edited
                    } else {
                        input[k]
                    },
            decreases n - i,
        {
            layers.push(self.layers.as_slice()[i].duplicate());
            i += 1;
        }
        let order = indices_copy(&self.order);
        let trust = flags_copy(&self.trust);
        proof {
            assert(layers_model(layers@) =~= input.update(idx as int, edited));
            lemma_inv_survives_new_entries(
                input,
                self.trust@,
                self.order@,
                self.ghost_chain@,
                idx as int,
                new_entries,
            );
            let old_stack = placed(input, self.trust@, self.order@);
            let new_stack = placed(input.update(idx as int, edited), self.trust@, self.order@);
            let ranks = ranks_of(input, self.order@);
            assert forall|r: int| 0 <= r < new_stack.len() implies new_stack[r] == old_stack.update(
                at as int,
                Placed { layer: edited, trusted: old_stack[at as int].trusted },
            )[r] by {
                if r != at {
                    if r < at {
                        assert(ranks[r] < ranks[at as int]);
                    } else {
                        assert(ranks[at as int] < ranks[r]);
                    }
                }
            }
            assert(new_stack =~= old_stack.update(
                at as int,
                Placed { layer: edited, trusted: old_stack[at as int].trusted },
            ));
        }
        LayerStack { layers, order, trust, ghost_chain: self.ghost_chain }
    }
}

/// A stack's invariant holds when one layer gets other entries that define
/// no key twice.
proof fn lemma_inv_survives_new_entries(
    input: Seq<LayerModel>,
    trust: Seq<bool>,
    order: Seq<usize>,
    chain: ChainModel,
    idx: int,
    entries: Seq<(Seq<char>, ValueModel)>,
)
    requires
        stack_inv(input, trust, order, chain),
        0 <= idx < input.len(),
        !repeats_key(entries),
    ensures
        stack_inv(input.update(idx, LayerModel { entries, ..input[idx] }), trust, order, chain),
{
    let after = input.update(idx, LayerModel { entries, ..input[idx] });
    assert forall|i: int| 0 <= i < input.len() implies (#[trigger] after[i]).key == input[i].key
        && after[i].table == input[i].table && after[i].settings_parent
        == input[i].settings_parent by {}
    assert(ranks_of(after, order) =~= ranks_of(input, order));
    assert forall|i: int, j: int|
        #![trigger after[i], after[j]]
        0 <= i < j < after.len() implies after[i].key != after[j].key by {
        assert(input[i].key != input[j].key);
    }
    assert forall|i: int| 0 <= i < after.len() implies !repeats_key(
        (#[trigger] after[i]).entries,
    ) by {
        if i != idx {
            assert(!repeats_key(input[i].entries));
        }
    }
    assert forall|i: int| 0 <= i < after.len() implies !policy_block(#[trigger] after[i]) by {
        assert(!policy_block(input[i]));
    }
    assert forall|i: int| 0 <= i < after.len() implies !stray_depth(#[trigger] after[i])
        && !stray_policy(after[i]) by {
        assert(!stray_depth(input[i]) && !stray_policy(input[i]));
    }
    assert forall|i: int| 0 <= i < after.len() implies bound(#[trigger] after[i], chain) by {
        assert(bound(input[i], chain));
    }
    assert forall|hop: int|
        0 <= hop < chain.hops.len() && (
        #[trigger] chain.hops[hop]).how is Pin implies pin_confirmed(after, chain, hop) by {
        assert(pin_confirmed(input, chain, hop));
        let i = choose|i: int|
            0 <= i < input.len() && pin_table(#[trigger] input[i], hop) && input[i].settings_parent
                == Some(chain.hops[hop].space);
        assert(pin_table(after[i], hop));
    }
    assert forall|i: int| 0 <= i < after.len() implies #[trigger] trust[i] == spec_trusted(
        after[i].key,
        chain,
    ) by {
        assert(trust[i] == spec_trusted(input[i].key, chain));
    }
}

/// SR-13. The trust of a layer, from its key and the chain.
fn trust_of(key: &LayerKey, chain: &SpaceChain) -> (trusted: bool)
    ensures
        trusted == spec_trusted(*key, chain@),
{
    let space_ok = if matches!(key.scope, Scope::Space) {
        chain.pinned_through(key.depth)
    } else {
        true
    };
    let block_ok = match key.condition {
        Some(conditions) => !block_untrusted(conditions),
        None => true,
    };
    space_ok && block_ok
}

/// Where a layer of rank `rank` goes in the order, and whether a layer of
/// that rank is already there.
fn insertion_point(layers: &Vec<Layer>, order: &Vec<usize>, rank: u32) -> (r: (usize, bool))
    requires
        forall|q: int| 0 <= q < order@.len() ==> (#[trigger] order@[q]) < layers@.len(),
    ensures
        r.0 <= order@.len(),
        forall|q: int| 0 <= q < r.0 ==> key_rank(layers@[(#[trigger] order@[q]) as int].key) < rank,
        r.0 < order@.len() ==> key_rank(layers@[order@[r.0 as int] as int].key) >= rank,
        r.1 <==> r.0 < order@.len() && key_rank(layers@[order@[r.0 as int] as int].key) == rank,
{
    let mut p: usize = 0;
    while p < order.len()
        invariant
            p <= order@.len(),
            forall|q: int| 0 <= q < order@.len() ==> (#[trigger] order@[q]) < layers@.len(),
            forall|q: int|
                0 <= q < p ==> key_rank(layers@[(#[trigger] order@[q]) as int].key) < rank,
        decreases order@.len() - p,
    {
        let other = key_rank_of(&layers.as_slice()[order.as_slice()[p]].key);
        if other >= rank {
            return (p, other == rank);
        }
        p += 1;
    }
    (p, false)
}

/// SR-7, SR-0. The application order of the layers, as positions, or `None`
/// when two layers share a key.
fn sorted_order(layers: &Vec<Layer>) -> (r: Option<Vec<usize>>)
    ensures
        match r {
            Some(order) => !shares_key(layers_model(layers@)) && ordered_indices(
                layers_model(layers@),
                order@,
            ),
            None => shares_key(layers_model(layers@)),
        },
{
    let ghost input = layers_model(layers@);
    let n = layers.len();
    let mut order: Vec<usize> = Vec::new();
    let mut i: usize = 0;
    proof {
        assert(ranks_of(input, order@) =~= Seq::<int>::empty());
    }
    while i < n
        invariant
            n == layers@.len(),
            i <= n,
            input == layers_model(layers@),
            order@.len() == i,
            forall|r: int| 0 <= r < order@.len() ==> (#[trigger] order@[r]) < i,
            increasing(ranks_of(input, order@)),
            forall|j: usize| j < i ==> #[trigger] order@.contains(j),
        decreases n - i,
    {
        let rank = key_rank_of(&layers.as_slice()[i].key);
        let ghost before = order@;
        let ghost ranks = ranks_of(input, before);
        proof {
            assert(input[i as int].key == layers@[i as int].key);
            assert forall|q: int| 0 <= q < before.len() implies #[trigger] ranks[q] == key_rank(
                layers@[before[q] as int].key,
            ) by {
                assert(input[before[q] as int].key == layers@[before[q] as int].key);
            }
        }
        let (p, equal) = insertion_point(layers, &order, rank);
        if equal {
            proof {
                let other = before[p as int] as int;
                assert(ranks[p as int] == rank);
                lemma_key_rank_is_injective(input[other].key, input[i as int].key);
                assert(input[other].key == input[i as int].key);
            }
            return None;
        }
        order = insert_at(&order, p, i);
        proof {
            lemma_insert_props(before, p as int, i);
            assert forall|q: int| 0 <= q < p implies #[trigger] ranks[q] < rank by {
                assert(before[q] < layers@.len());
            }
            if p < before.len() {
                assert(ranks[p as int] > rank);
            }
            lemma_insert_keeps_increasing(ranks, p as int, rank as int);
            lemma_insert_props(ranks, p as int, rank as int);
            assert(ranks_of(input, order@) =~= ranks.insert(p as int, rank as int));
            assert forall|r: int| 0 <= r < order@.len() implies (#[trigger] order@[r]) < i + 1 by {
                if r < p {
                    assert(order@[r] == before[r]);
                } else if r > p {
                    assert(order@[r] == before[r - 1]);
                }
            }
            assert forall|j: usize| j < i + 1 implies #[trigger] order@.contains(j) by {
                if j < i {
                    assert(before.contains(j));
                }
            }
        }
        i += 1;
    }
    proof {
        let ranks = ranks_of(input, order@);
        assert forall|a: int, b: int|
            #![trigger input[a], input[b]]
            0 <= a < b < input.len() implies input[a].key != input[b].key by {
            assert(order@.contains(a as usize));
            assert(order@.contains(b as usize));
            let ra = choose|r: int| 0 <= r < order@.len() && order@[r] == a as usize;
            let rb = choose|r: int| 0 <= r < order@.len() && order@[r] == b as usize;
            if ra < rb {
                assert(ranks[ra] < ranks[rb]);
            } else {
                assert(ranks[rb] < ranks[ra]);
            }
        }
    }
    Some(order)
}

/// SR-0. Whether a layer's entries define a key twice.
pub(crate) fn has_repeat(entries: &Vec<(String, Value)>) -> (found: bool)
    ensures
        found == repeats_key(entries_model(entries@)),
{
    let ghost e = entries_model(entries@);
    let mut n: usize = 0;
    while n < entries.len()
        invariant
            n <= entries@.len(),
            e == entries_model(entries@),
            forall|b: int| 0 <= b < n ==> index_of(e, (#[trigger] e[b]).0) == b,
        decreases entries@.len() - n,
    {
        proof {
            lemma_index_of(e, e[n as int].0);
            assert(e[n as int].0 == entries@[n as int].0@);
        }
        // The key at `n` is found at `n` or before it.
        let first = find_key(entries, entries.as_slice()[n].0.as_str());
        let repeated = match first {
            Some(j) => j != n,
            None => true,
        };
        if repeated {
            proof {
                assert(first is Some);
                assert(e[first->0 as int].0 == e[n as int].0);
            }
            return true;
        }
        n += 1;
    }
    proof {
        assert forall|a: int, b: int| #![trigger e[a], e[b]] 0 <= a < b < e.len() implies e[a].0
            != e[b].0 by {
            lemma_index_of(e, e[b].0);
        }
    }
    false
}

/// SR-0. Whether some layer defines a key twice.
fn any_repeats(layers: &Vec<Layer>) -> (found: bool)
    ensures
        found == some_repeats(layers_model(layers@)),
{
    let ghost input = layers_model(layers@);
    let mut i: usize = 0;
    while i < layers.len()
        invariant
            i <= layers@.len(),
            input == layers_model(layers@),
            forall|k: int| 0 <= k < i ==> !repeats_key((#[trigger] input[k]).entries),
        decreases layers@.len() - i,
    {
        if has_repeat(&layers.as_slice()[i].entries) {
            proof {
                assert(repeats_key(input[i as int].entries));
            }
            return true;
        }
        proof {
            assert(!repeats_key(input[i as int].entries));
        }
        i += 1;
    }
    false
}

/// SR-0. Whether some policy layer holds a condition block.
fn any_policy_block(layers: &Vec<Layer>) -> (found: bool)
    ensures
        found == some_policy_block(layers_model(layers@)),
{
    let ghost input = layers_model(layers@);
    let mut i: usize = 0;
    while i < layers.len()
        invariant
            i <= layers@.len(),
            input == layers_model(layers@),
            forall|k: int| 0 <= k < i ==> !policy_block(#[trigger] input[k]),
        decreases layers@.len() - i,
    {
        let key = &layers.as_slice()[i].key;
        if matches!(key.scope, Scope::Policy) && key.condition.is_some() {
            proof {
                assert(policy_block(input[i as int]));
            }
            return true;
        }
        proof {
            assert(!policy_block(input[i as int]));
        }
        i += 1;
    }
    false
}

/// SR-25. Whether some layer has a depth its scope does not use.
fn any_stray_depth(layers: &Vec<Layer>) -> (found: bool)
    ensures
        found == some_stray_depth(layers_model(layers@)),
{
    let ghost input = layers_model(layers@);
    let mut i: usize = 0;
    while i < layers.len()
        invariant
            i <= layers@.len(),
            input == layers_model(layers@),
            forall|k: int| 0 <= k < i ==> !stray_depth(#[trigger] input[k]),
        decreases layers@.len() - i,
    {
        let key = &layers.as_slice()[i].key;
        if key.depth != 0 && !matches!(key.scope, Scope::Profile | Scope::Space) {
            proof {
                assert(stray_depth(input[i as int]));
            }
            return true;
        }
        i += 1;
    }
    false
}

/// SR-26. Whether some policy layer has a source that is no policy.
fn any_stray_policy(layers: &Vec<Layer>) -> (found: bool)
    ensures
        found == some_stray_policy(layers_model(layers@)),
{
    let ghost input = layers_model(layers@);
    let mut i: usize = 0;
    while i < layers.len()
        invariant
            i <= layers@.len(),
            input == layers_model(layers@),
            forall|k: int| 0 <= k < i ==> !stray_policy(#[trigger] input[k]),
        decreases layers@.len() - i,
    {
        let key = &layers.as_slice()[i].key;
        if matches!(key.scope, Scope::Policy)
            && !matches!(
            key.source,
            Source::File | Source::MachinePolicy | Source::Derived
        ) {
            proof {
                assert(stray_policy(input[i as int]));
            }
            return true;
        }
        i += 1;
    }
    false
}

/// Whether an optional byte string is the given one.
fn opt_bytes_is(have: Option<&Vec<u8>>, want: &[u8]) -> (same: bool)
    ensures
        same == match have {
            Some(bytes) => bytes@ == want@,
            None => false,
        },
{
    match have {
        Some(bytes) => bytes_eq(bytes.as_slice(), want),
        None => false,
    }
}

/// SR-13. Whether a layer belongs to the chain's context.
fn is_bound(layer: &Layer, chain: &SpaceChain) -> (ok: bool)
    ensures
        ok == bound(layer@, chain@),
{
    match layer.key.scope {
        Scope::Space => match chain.space(layer.key.depth as usize) {
            Some(space) => opt_bytes_is(layer.table.as_ref(), space),
            None => false,
        },
        Scope::Room => match chain.room() {
            Some(room) => opt_bytes_is(layer.table.as_ref(), room),
            None => false,
        },
        _ => true,
    }
}

/// SR-13. Whether some space or room layer does not belong to the chain's
/// context.
fn any_unbound(layers: &Vec<Layer>, chain: &SpaceChain) -> (found: bool)
    ensures
        found == some_unbound(layers_model(layers@), chain@),
{
    let ghost input = layers_model(layers@);
    let mut i: usize = 0;
    while i < layers.len()
        invariant
            i <= layers@.len(),
            input == layers_model(layers@),
            forall|k: int| 0 <= k < i ==> bound(#[trigger] input[k], chain@),
        decreases layers@.len() - i,
    {
        if !is_bound(&layers.as_slice()[i], chain) {
            proof {
                assert(!bound(input[i as int], chain@));
            }
            return true;
        }
        proof {
            assert(bound(input[i as int], chain@));
        }
        i += 1;
    }
    false
}

/// SR-13. Whether the layers hold the `settings_parent` entry that pins the
/// chain entry `hop`, whose space is `space`.
fn pin_is_confirmed(
    layers: &Vec<Layer>,
    Ghost(chain): Ghost<ChainModel>,
    hop: usize,
    space: &[u8],
) -> (found: bool)
    requires
        hop < chain.hops.len(),
        space@ == chain.hops[hop as int].space,
    ensures
        found == pin_confirmed(layers_model(layers@), chain, hop as int),
{
    let ghost input = layers_model(layers@);
    let mut i: usize = 0;
    while i < layers.len()
        invariant
            i <= layers@.len(),
            input == layers_model(layers@),
            hop < chain.hops.len(),
            space@ == chain.hops[hop as int].space,
            forall|k: int|
                0 <= k < i ==> !(pin_table(#[trigger] input[k], hop as int)
                    && input[k].settings_parent == Some(chain.hops[hop as int].space)),
        decreases layers@.len() - i,
    {
        let layer = &layers.as_slice()[i];
        let table = layer.key.condition.is_none() && matches!(layer.key.source, Source::File)
            && if hop == 0 {
            matches!(layer.key.scope, Scope::Room)
        } else {
            matches!(layer.key.scope, Scope::Space) && layer.key.depth as usize == hop - 1
        };
        proof {
            assert(input[i as int] == layer@);
            assert(table == pin_table(input[i as int], hop as int));
        }
        if table && opt_bytes_is(layer.settings_parent.as_ref(), space) {
            return true;
        }
        i += 1;
    }
    false
}

/// SR-13. Whether every hop the chain says a pin selected matches the
/// `settings_parent` entry in the layers.
fn pins_confirmed(layers: &Vec<Layer>, chain: &SpaceChain) -> (ok: bool)
    ensures
        ok == pins_match(layers_model(layers@), chain@),
{
    let ghost input = layers_model(layers@);
    let n = chain.len();
    let mut hop: usize = 0;
    while hop < n
        invariant
            hop <= n,
            n == chain@.hops.len(),
            input == layers_model(layers@),
            forall|h: int|
                0 <= h < hop && (#[trigger] chain@.hops[h]).how is Pin ==> pin_confirmed(
                    input,
                    chain@,
                    h,
                ),
        decreases n - hop,
    {
        let pinned = match chain.how(hop) {
            Some(how) => matches!(how, Hop::Pin),
            None => false,
        };
        if pinned {
            let confirmed = match chain.space(hop) {
                Some(space) => pin_is_confirmed(layers, Ghost(chain@), hop, space),
                None => false,
            };
            if !confirmed {
                proof {
                    assert(chain@.hops[hop as int].how is Pin);
                }
                return false;
            }
        }
        hop += 1;
    }
    true
}

/// What the invariant of a stack gives of its model.
pub proof fn lemma_placed_is_well_formed(
    input: Seq<LayerModel>,
    trust: Seq<bool>,
    order: Seq<usize>,
    chain: ChainModel,
)
    requires
        stack_inv(input, trust, order, chain),
    ensures
        is_stack_of(placed(input, trust, order), input, chain),
        well_formed(placed(input, trust, order), chain),
{
    let s = placed(input, trust, order);
    assert forall|r: int| 0 <= r < s.len() implies input.contains((#[trigger] s[r]).layer) by {
        assert(order[r] < input.len());
        assert(input[order[r] as int] == s[r].layer);
    }
    assert forall|i: int| 0 <= i < input.len() implies holds(s, #[trigger] input[i]) by {
        assert(order.contains(i as usize));
        let r = choose|r: int| 0 <= r < order.len() && order[r] == i as usize;
        assert(s[r].layer == input[i]);
    }
    assert forall|i: int, j: int| #![trigger s[i], s[j]] 0 <= i < j < s.len() implies key_rank(
        s[i].layer.key,
    ) < key_rank(s[j].layer.key) by {
        assert(ranks_of(input, order)[i] < ranks_of(input, order)[j]);
    }
    assert forall|r: int| 0 <= r < s.len() implies (#[trigger] s[r]).trusted == spec_trusted(
        s[r].layer.key,
        chain,
    ) by {
        assert(order[r] < input.len());
        assert(trust[order[r] as int] == spec_trusted(input[order[r] as int].key, chain));
    }
    assert forall|r: int| 0 <= r < s.len() implies !policy_block((#[trigger] s[r]).layer) by {
        assert(order[r] < input.len());
        assert(!policy_block(input[order[r] as int]));
    }
    assert forall|r: int| 0 <= r < s.len() implies !repeats_key(
        (#[trigger] s[r]).layer.entries,
    ) by {
        assert(order[r] < input.len());
        assert(!repeats_key(input[order[r] as int].entries));
    }
    assert forall|r: int| 0 <= r < s.len() implies bound((#[trigger] s[r]).layer, chain) by {
        assert(order[r] < input.len());
        assert(bound(input[order[r] as int], chain));
    }
}

} // verus!
