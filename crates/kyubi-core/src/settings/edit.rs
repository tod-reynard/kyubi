// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Edits: what a `SettingEdit` does to a layer's values (SR-20) and to a
//! stack's results (SR-5), and which part of a file section it goes to
//! (SR-27) ([configuration.md](../../../../docs/configuration.md), *Condition
//! blocks* and *Lossless editing*).
//!
//! An edit sets one key of one layer to a value, or removes it. Reset is
//! `Remove`. The pin of a table, `settings_parent`, is no entry of a layer,
//! so no edit of a key changes a layer's trust or the chain.
#[cfg(verus_only)]
use super::fold::{Placed, contribution, defines, spec_resolve, value_at};
use super::layer::{CondSet, LayerKey, key_rank_of};
#[cfg(verus_only)]
use super::layer::{
    Facts, LayerModel, MetaModel, applies, key_rank, lemma_key_rank_is_injective,
    lemma_sr7_plain_then_blocks_fewest_first, permitted, room_block, spec_permits, system_alone,
};
#[cfg(verus_only)]
use super::props::{lemma_sr1_replace_takes_the_highest_layer, lemma_steps_agree};
use super::stack::LayerStack;
#[cfg(verus_only)]
use super::stack::{repeats_key, strictly_ordered};
use super::value::{Value, ValueModel, find_key};
#[cfg(verus_only)]
use super::value::{entries_model, has_key, index_of, lemma_index_of, lemma_index_of_is, lookup};
use crate::keys::System;
use vstd::prelude::*;

verus! {

/// The model of an [`EditOp`].
pub ghost enum EditModel {
    /// Set the key to the value.
    Set(ValueModel),
    /// Remove the key.
    Remove,
}

/// SR-20. A layer's values with one edit applied. `Set` changes the value of
/// the key's entry, or adds an entry at the end when the layer has none.
/// `Remove` deletes the key's entry.
pub open spec fn apply_edit(
    entries: Seq<(Seq<char>, ValueModel)>,
    key: Seq<char>,
    op: EditModel,
) -> Seq<(Seq<char>, ValueModel)> {
    let at = index_of(entries, key);
    match op {
        EditModel::Set(v) => if at < entries.len() {
            entries.update(at, (key, v))
        } else {
            entries.push((key, v))
        },
        EditModel::Remove => if at < entries.len() {
            entries.remove(at)
        } else {
            entries
        },
    }
}

/// SR-5. A stack with one edit applied to the layer at `at`.
pub open spec fn spec_edit(s: Seq<Placed>, at: int, key: Seq<char>, op: EditModel) -> Seq<Placed> {
    s.update(
        at,
        Placed {
            layer: LayerModel { entries: apply_edit(s[at].layer.entries, key, op), ..s[at].layer },
            trusted: s[at].trusted,
        },
    )
}

/// SR-27. The condition set of the block that asks for one operating system
/// and for nothing else, such as `[os=windows]` (D530).
pub open spec fn system_block(os: System) -> CondSet {
    CondSet {
        dm: false,
        encrypted: false,
        favourite: false,
        invite: false,
        low_priority: false,
        linux: os is Linux,
        macos: os is MacOs,
        windows: os is Windows,
        public: false,
        thread: false,
    }
}

/// SR-27. Where an edit of a setting in a file section goes, from the
/// condition sets of the section's blocks that set it
/// (configuration.md, *Syntax and content*, "An edit goes where the value
/// is"; D530): the block for this system alone when it is among them, and
/// `None`, the section's plain values, otherwise.
pub open spec fn spec_edit_block(blocks: Seq<CondSet>, os: System) -> Option<CondSet> {
    if blocks.contains(system_block(os)) {
        Some(system_block(os))
    } else {
        None
    }
}

/// Whether two layers are of one file section: they differ in their
/// conditions at most.
pub open spec fn same_section(a: LayerKey, b: LayerKey) -> bool {
    a.scope == b.scope && a.depth == b.depth && a.source == b.source
}

/// What an edit does to one key of one layer.
pub enum EditOp {
    /// Set the key to the value.
    Set(Value),
    /// Remove the key. This is also reset.
    Remove,
}

impl View for EditOp {
    type V = EditModel;

    open spec fn view(&self) -> EditModel {
        match self {
            EditOp::Set(v) => EditModel::Set(v@),
            EditOp::Remove => EditModel::Remove,
        }
    }
}

/// Why an edit of a stack is refused.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum EditError {
    /// The stack holds no layer with that key.
    NoSuchLayer,
}

/// SR-27. Decides which part of a file section an edit or a reset of a
/// setting goes to, when the edit names the section and no block: the block
/// for the system kyubi runs on, or `None` for the section's plain values.
///
/// `blocks` holds the condition sets of the blocks of that one section, the
/// same table of the same file, that set the setting. The answer is a block
/// exactly when one of them asks for this system and for nothing else. A
/// block that also asks for a room or a panel, one for another system, and
/// one for two systems are never edited in place of the plain values.
#[must_use]
pub fn edit_block(blocks: &[CondSet], os: System) -> (target: Option<CondSet>)
    ensures
        target == spec_edit_block(blocks@, os),
        // In literal terms.
        match target {
            Some(c) => blocks@.contains(c) && !c.dm && !c.encrypted && !c.favourite && !c.invite
                && !c.low_priority && !c.public && !c.thread && (c.linux <==> os is Linux) && (
            c.macos <==> os is MacOs) && (c.windows <==> os is Windows),
            None => forall|i: int|
                0 <= i < blocks@.len() ==> {
                    let c = #[trigger] blocks@[i];
                    c.dm || c.encrypted || c.favourite || c.invite || c.low_priority || c.public
                        || c.thread || c.linux != (os is Linux) || c.macos != (os is MacOs)
                        || c.windows != (os is Windows)
                },
        },
{
    let linux = matches!(os, System::Linux);
    let macos = matches!(os, System::MacOs);
    let windows = matches!(os, System::Windows);
    let mut at = 0;
    while at < blocks.len()
        invariant
            at <= blocks@.len(),
            linux == (os is Linux),
            macos == (os is MacOs),
            windows == (os is Windows),
            forall|i: int| 0 <= i < at ==> #[trigger] blocks@[i] != system_block(os),
        decreases blocks@.len() - at,
    {
        let c = blocks[at];
        let asks_room = c.dm || c.encrypted || c.favourite || c.invite || c.low_priority || c.public
            || c.thread;
        if !asks_room && c.linux == linux && c.macos == macos && c.windows == windows {
            return Some(c);
        }
        at += 1;
    }
    None
}

/// SR-20. Computes the values a layer holds after an edit, from the values
/// it held before: the expected values the write procedure compares the
/// re-read file with. They are exactly the old values with that one edit
/// applied: `Set` changes one key's value or adds the key, `Remove` deletes
/// one key, and no other key changes.
pub fn expected_after(entries: &Vec<(String, Value)>, key: &str, op: &EditOp) -> (out: Vec<
    (String, Value),
>)
    ensures
        entries_model(out@) == apply_edit(entries_model(entries@), key@, op@),
{
    let ghost e = entries_model(entries@);
    let ghost at = index_of(e, key@);
    let found = find_key(entries, key);
    let n = entries.len();
    let mut out: Vec<(String, Value)> = Vec::new();
    let mut i: usize = 0;
    match op {
        EditOp::Set(v) => {
            while i < n
                invariant
                    i <= n,
                    n == entries@.len(),
                    e == entries_model(entries@),
                    at == index_of(e, key@),
                    match found {
                        Some(j) => j == at,
                        None => at == n,
                    },
                    out@.len() == i,
                    forall|m: int|
                        0 <= m < i ==> ((#[trigger] out@[m]).0@, out@[m].1@) == if m == at {
                            (key@, v@)
                        } else {
                            e[m]
                        },
                decreases n - i,
            {
                let hit = match found {
                    Some(j) => j == i,
                    None => false,
                };
                if hit {
                    out.push((key.to_owned(), v.duplicate()));
                } else {
                    let name = entries.as_slice()[i].0.clone();
                    let value = entries.as_slice()[i].1.duplicate();
                    out.push((name, value));
                }
                i += 1;
            }
            if found.is_none() {
                let ghost before = entries_model(out@);
                out.push((key.to_owned(), v.duplicate()));
                proof {
                    assert(before =~= e);
                    assert(entries_model(out@) =~= e.push((key@, v@)));
                }
            } else {
                proof {
                    assert(entries_model(out@) =~= e.update(at, (key@, v@)));
                }
            }
        },
        EditOp::Remove => {
            while i < n
                invariant
                    i <= n,
                    n == entries@.len(),
                    e == entries_model(entries@),
                    at == index_of(e, key@),
                    match found {
                        Some(j) => j == at,
                        None => at == n,
                    },
                    out@.len() == if i <= at {
                        i as int
                    } else {
                        i - 1
                    },
                    forall|m: int|
                        0 <= m < out@.len() ==> ((#[trigger] out@[m]).0@, out@[m].1@) == if m < at {
                            e[m]
                        } else {
                            e[m + 1]
                        },
                decreases n - i,
            {
                let hit = match found {
                    Some(j) => j == i,
                    None => false,
                };
                if !hit {
                    let name = entries.as_slice()[i].0.clone();
                    let value = entries.as_slice()[i].1.duplicate();
                    out.push((name, value));
                }
                i += 1;
            }
            proof {
                if at < n {
                    assert(entries_model(out@) =~= e.remove(at));
                } else {
                    assert(entries_model(out@) =~= e);
                }
            }
        },
    }
    out
}

/// SR-5. Applies an edit to one layer of a stack and returns the edited
/// stack. `layer` names the layer by its key. The other layers, the order,
/// every layer's trust and the chain stay as they were, and the edited
/// layer's values are those [`expected_after`] gives.
///
/// # Errors
///
/// [`EditError::NoSuchLayer`] when the stack holds no layer with that key.
pub fn edited(stack: &LayerStack, layer: &LayerKey, key: &str, op: &EditOp) -> (r: Result<
    LayerStack,
    EditError,
>)
    ensures
        match r {
            Ok(after) => exists|at: int|
                0 <= at < stack@.len() && (#[trigger] stack@[at]).layer.key == *layer && after@
                    == spec_edit(stack@, at, key@, op@) && after.chain() == stack.chain(),
            Err(_) => forall|at: int|
                0 <= at < stack@.len() ==> (#[trigger] stack@[at]).layer.key != *layer,
        },
{
    let rank = key_rank_of(layer);
    let n = stack.len();
    let mut at: usize = 0;
    while at < n
        invariant
            at <= n,
            n == stack@.len(),
            rank == key_rank(*layer),
            forall|k: int| 0 <= k < at ==> (#[trigger] stack@[k]).layer.key != *layer,
        decreases n - at,
    {
        let found = stack.layer_at(at);
        if key_rank_of(&found.key) == rank {
            proof {
                lemma_key_rank_is_injective(found.key, *layer);
                lemma_edit_keeps_keys_apart(entries_model(found.entries@), key@, op@);
            }
            let entries = expected_after(&found.entries, key, op);
            let after = stack.with_entries(at, entries);
            proof {
                assert(after@ == spec_edit(stack@, at as int, key@, op@));
            }
            return Ok(after);
        }
        at += 1;
    }
    Err(EditError::NoSuchLayer)
}

/// An edit of entries that define no key twice leaves entries that define
/// no key twice.
pub proof fn lemma_edit_keeps_keys_apart(
    e: Seq<(Seq<char>, ValueModel)>,
    key: Seq<char>,
    op: EditModel,
)
    requires
        !repeats_key(e),
    ensures
        !repeats_key(apply_edit(e, key, op)),
{
    let after = apply_edit(e, key, op);
    let at = index_of(e, key);
    lemma_index_of(e, key);
    assert forall|m: int, n: int|
        #![trigger after[m], after[n]]
        0 <= m < n < after.len() implies after[m].0 != after[n].0 by {
        match op {
            EditModel::Set(_) => {
                if at < e.len() {
                    assert(after[m].0 == e[m].0);
                    assert(after[n].0 == e[n].0);
                } else if n < e.len() {
                    assert(after[m] == e[m]);
                    assert(after[n] == e[n]);
                } else {
                    assert(after[m] == e[m]);
                }
            },
            EditModel::Remove => {
                if at < e.len() {
                    let m0 = if m < at {
                        m
                    } else {
                        m + 1
                    };
                    let n0 = if n < at {
                        n
                    } else {
                        n + 1
                    };
                    assert(after[m] == e[m0]);
                    assert(after[n] == e[n0]);
                }
            },
        }
    }
}

/// SR-20. What an edit does to a layer's values: after `Set` the key has the
/// value; after `Remove` the layer does not define the key, when it defined
/// no key twice; and every other key has the value it had.
pub proof fn lemma_sr20_edit_changes_one_key(
    e: Seq<(Seq<char>, ValueModel)>,
    key: Seq<char>,
    op: EditModel,
    other: Seq<char>,
)
    ensures
        op matches EditModel::Set(v) ==> lookup(apply_edit(e, key, op), key) == Some(v),
        op is Remove && !repeats_key(e) ==> lookup(apply_edit(e, key, op), key) is None,
        other != key ==> lookup(apply_edit(e, key, op), other) == lookup(e, other),
{
    let after = apply_edit(e, key, op);
    let at = index_of(e, key);
    let j = index_of(e, other);
    lemma_index_of(e, key);
    lemma_index_of(e, other);
    match op {
        EditModel::Set(v) => {
            if at < e.len() {
                assert forall|m: int| 0 <= m < at implies (#[trigger] after[m]).0 != key by {
                    assert(after[m] == e[m]);
                }
                lemma_index_of_is(after, key, at);
                if other != key {
                    assert forall|m: int| 0 <= m < j implies (#[trigger] after[m]).0 != other by {
                        if m != at {
                            assert(after[m] == e[m]);
                        }
                    }
                    if j < e.len() {
                        assert(after[j] == e[j]);
                    }
                    lemma_index_of_is(after, other, j);
                }
            } else {
                assert forall|m: int| 0 <= m < at implies (#[trigger] after[m]).0 != key by {
                    assert(after[m] == e[m]);
                }
                lemma_index_of_is(after, key, at);
                if other != key {
                    if j < e.len() {
                        assert forall|m: int| 0 <= m < j implies (#[trigger] after[m]).0
                            != other by {
                            assert(after[m] == e[m]);
                        }
                        assert(after[j] == e[j]);
                        lemma_index_of_is(after, other, j);
                    } else {
                        assert forall|m: int| 0 <= m < after.len() implies (#[trigger] after[m]).0
                            != other by {
                            if m < e.len() {
                                assert(after[m] == e[m]);
                            }
                        }
                        lemma_index_of_is(after, other, after.len() as int);
                    }
                }
            }
        },
        EditModel::Remove => {
            if at < e.len() {
                if !repeats_key(e) {
                    assert forall|m: int| 0 <= m < after.len() implies (#[trigger] after[m]).0
                        != key by {
                        if m < at {
                            assert(after[m] == e[m]);
                        } else {
                            assert(after[m] == e[m + 1]);
                            assert(e[at].0 != e[m + 1].0);
                        }
                    }
                    lemma_index_of_is(after, key, after.len() as int);
                }
                if other != key {
                    let j2 = if j < at {
                        j
                    } else {
                        j - 1
                    };
                    assert forall|m: int| 0 <= m < j2 implies (#[trigger] after[m]).0 != other by {
                        if m < at {
                            assert(after[m] == e[m]);
                        } else {
                            assert(after[m] == e[m + 1]);
                        }
                    }
                    if j < e.len() {
                        assert(after[j2] == e[j]);
                    }
                    lemma_index_of_is(after, other, j2);
                }
            }
        },
    }
}

/// SR-5. Edits to one key never change the result for another key.
pub proof fn lemma_sr5_other_keys_keep_their_result(
    s: Seq<Placed>,
    at: int,
    key: Seq<char>,
    op: EditModel,
    other: Seq<char>,
    meta: MetaModel,
    facts: Facts,
)
    requires
        0 <= at < s.len(),
        other != key,
    ensures
        spec_resolve(spec_edit(s, at, key, op), other, meta, facts) == spec_resolve(
            s,
            other,
            meta,
            facts,
        ),
{
    let after = spec_edit(s, at, key, op);
    lemma_sr20_edit_changes_one_key(s[at].layer.entries, key, op, other);
    assert forall|i: int| 0 <= i < after.len() implies contribution(
        #[trigger] after[i],
        other,
        meta,
        facts,
    ) == contribution(s[i], other, meta, facts) by {
        if i == at {
            assert(lookup(after[at].layer.entries, other) == lookup(s[at].layer.entries, other));
            assert(has_key(after[at].layer.entries, other) == has_key(s[at].layer.entries, other));
        }
    }
    lemma_steps_agree(after, other, facts, s, other, facts, meta);
}

/// SR-5. Edit correctness. For a `replace` setting, after a `Set` edit to
/// `v` on a layer that is trusted, applies and may set the setting to `v`,
/// with no later layer that contributes to the key (no higher permitted
/// layer that defines it, and so no later untrusted layer that clamps it),
/// the result is `v`.
pub proof fn lemma_sr5_set_gives_the_value(
    s: Seq<Placed>,
    at: int,
    key: Seq<char>,
    v: ValueModel,
    meta: MetaModel,
    facts: Facts,
)
    requires
        meta.merge is Replace,
        0 <= at < s.len(),
        s[at].trusted || meta.order is None,
        applies(s[at].layer.key, facts),
        permitted(meta, s[at].layer.key, v),
        forall|i: int| at < i < s.len() ==> contribution(#[trigger] s[i], key, meta, facts) is None,
    ensures
        spec_resolve(spec_edit(s, at, key, EditModel::Set(v)), key, meta, facts).value == v,
{
    let op = EditModel::Set(v);
    let after = spec_edit(s, at, key, op);
    lemma_sr20_edit_changes_one_key(s[at].layer.entries, key, op, key);
    assert(lookup(after[at].layer.entries, key) == Some(v));
    assert(value_at(after[at], key) == v);
    assert forall|i: int| at < i < after.len() implies contribution(
        #[trigger] after[i],
        key,
        meta,
        facts,
    ) is None by {
        assert(after[i] == s[i]);
    }
    lemma_sr1_replace_takes_the_highest_layer(after, key, meta, facts, at);
}

/// SR-5. Reset correctness. After `Remove`, the edited stack is the stack
/// with that one entry deleted: the edited layer no longer defines the key
/// and contributes nothing to it, and every other layer is as it was.
pub proof fn lemma_sr5_remove_deletes_the_entry(
    s: Seq<Placed>,
    at: int,
    key: Seq<char>,
    meta: MetaModel,
    facts: Facts,
)
    requires
        0 <= at < s.len(),
        !repeats_key(s[at].layer.entries),
    ensures
        !defines(spec_edit(s, at, key, EditModel::Remove)[at], key),
        contribution(spec_edit(s, at, key, EditModel::Remove)[at], key, meta, facts) is None,
        forall|i: int|
            0 <= i < s.len() && i != at ==> #[trigger] spec_edit(s, at, key, EditModel::Remove)[i]
                == s[i],
{
    lemma_sr20_edit_changes_one_key(s[at].layer.entries, key, EditModel::Remove, key);
}

/// SR-27. An edit goes to the last word its section has on this system. In
/// every context of the system, with a room or without one: the part of the
/// section it goes to applies; the plain values do not stand above it, nor
/// does any block that asks for the system alone and applies, since that
/// block is the one it goes to; and it may set exactly what the plain values
/// may (SR-14), so an edit that may be made in the section is not refused for
/// where it goes.
pub proof fn lemma_sr27_nothing_of_the_system_stands_above(
    blocks: Seq<CondSet>,
    section: LayerKey,
    meta: MetaModel,
    facts: Facts,
)
    ensures
        ({
            let part = |condition: Option<CondSet>| LayerKey { condition, ..section };
            let target = part(spec_edit_block(blocks, facts.os));
            &&& applies(target, facts)
            &&& key_rank(part(None)) <= key_rank(target)
            &&& forall|i: int|
                0 <= i < blocks.len() && system_alone(#[trigger] blocks[i]) && applies(
                    part(Some(blocks[i])),
                    facts,
                ) ==> part(Some(blocks[i])) == target
            &&& spec_permits(meta, target) == spec_permits(meta, part(None))
        }),
{
    let part = |condition: Option<CondSet>| LayerKey { condition, ..section };
    let target = part(spec_edit_block(blocks, facts.os));
    lemma_sr7_plain_then_blocks_fewest_first(part(None), target);
}

/// SR-27. An edit takes effect on the system it is made on. For a `replace`
/// setting, after a `Set` to `v` where [`spec_edit_block`] sends it, the
/// result is `v`, when the section's plain values may hold `v`, no later
/// section contributes to the key, and no block of the section that asks for
/// a room or a panel, and sets the key, applies. That last premise holds in
/// every lookup without a room, whose facts let no condition but the system's
/// hold. `blocks` need only hold every block of the section that sets the key.
pub proof fn lemma_sr27_an_edit_takes_effect(
    s: Seq<Placed>,
    blocks: Seq<CondSet>,
    at: int,
    key: Seq<char>,
    v: ValueModel,
    meta: MetaModel,
    facts: Facts,
)
    requires
        strictly_ordered(s),
        0 <= at < s.len(),
        s[at].layer.key.condition == spec_edit_block(blocks, facts.os),
        forall|i: int|
            0 <= i < s.len() && same_section((#[trigger] s[i]).layer.key, s[at].layer.key)
                && s[i].layer.key.condition is Some && defines(s[i], key) ==> blocks.contains(
                s[i].layer.key.condition->0,
            ),
        meta.merge is Replace,
        s[at].trusted || meta.order is None,
        permitted(meta, LayerKey { condition: None, ..s[at].layer.key }, v),
        forall|i: int|
            at < i < s.len() && !same_section((#[trigger] s[i]).layer.key, s[at].layer.key)
                ==> contribution(s[i], key, meta, facts) is None,
        forall|i: int|
            at < i < s.len() && same_section((#[trigger] s[i]).layer.key, s[at].layer.key)
                && room_block(s[i].layer.key.condition) && defines(s[i], key) ==> !applies(
                s[i].layer.key,
                facts,
            ),
    ensures
        spec_resolve(spec_edit(s, at, key, EditModel::Set(v)), key, meta, facts).value == v,
{
    let target = s[at].layer.key;
    assert forall|i: int| at < i < s.len() implies contribution(
        #[trigger] s[i],
        key,
        meta,
        facts,
    ) is None by {
        let later = s[i].layer.key;
        if same_section(later, target) && defines(s[i], key) && applies(later, facts) {
            // Plain values stand below every block, and only one block of
            // the system alone applies: the one the edit went to.
            lemma_sr7_plain_then_blocks_fewest_first(later, target);
        }
    }
    lemma_sr5_set_gives_the_value(s, at, key, v, meta, facts);
}

/// SR-27. The other systems' values stay (D530). An edit or a reset that goes
/// to the block for one system changes no setting's result on another system,
/// in any context.
pub proof fn lemma_sr27_other_systems_keep_their_results(
    s: Seq<Placed>,
    blocks: Seq<CondSet>,
    at: int,
    os: System,
    key: Seq<char>,
    op: EditModel,
    other: Seq<char>,
    meta: MetaModel,
    facts: Facts,
)
    requires
        0 <= at < s.len(),
        spec_edit_block(blocks, os) is Some,
        s[at].layer.key.condition == spec_edit_block(blocks, os),
        facts.os != os,
    ensures
        spec_resolve(spec_edit(s, at, key, op), other, meta, facts) == spec_resolve(
            s,
            other,
            meta,
            facts,
        ),
{
    // The block does not apply here, so it gives nothing before or after.
    lemma_steps_agree(spec_edit(s, at, key, op), other, facts, s, other, facts, meta);
}

} // verus!
