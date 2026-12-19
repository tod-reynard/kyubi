// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The decisions of settings sync: which keys may be uploaded, the three-way
//! merge of one key, and the padded size of the blob
//! ([configuration.md](../../../../docs/configuration.md), *Optional settings
//! sync*; SR-17).
//!
//! Settings sync is not built (D39). These decisions stay part of the
//! resolver's component so that the rule is proved before the shell exists.
#[cfg(verus_only)]
use super::layer::{MetaModel, same_value, set_valued};
use super::layer::{Scope, SettingMeta, same_value_of};
#[cfg(verus_only)]
use super::props::{lemma_contains_literals, lemma_letters_differ};
use super::value::Value;
#[cfg(verus_only)]
use super::value::{ValueModel, same_members};
use vstd::prelude::*;

verus! {

/// The size the blob is padded to a multiple of: 4 KiB.
pub const PAD_BLOCK: u64 = 4096;

/// The model of a value that may be absent.
pub open spec fn opt_value(v: Option<&Value>) -> Option<ValueModel> {
    match v {
        Some(value) => Some(value@),
        None => None,
    }
}

/// SR-17. Whether settings sync carries a key: its `sync` is `default`, or
/// `opt-in` and the user chose it.
pub open spec fn carried(sync: SyncMode, chosen: bool) -> bool {
    sync is Default || (sync is OptIn && chosen)
}

/// SR-17. The keys settings sync may upload: those of the account's own
/// file, which holds its account, space and room scopes, that sync carries.
pub open spec fn spec_may_upload(scope: Scope, sync: SyncMode, chosen: bool) -> bool {
    (scope is Account || scope is Space || scope is Room) && carried(sync, chosen)
}

/// SR-17. Whether two sides of a merge hold the same value of a setting:
/// both absent, or both present with values that are the same by
/// `same_value`, so for a setting whose values are sets, two lists with the
/// same members in any order (S-11).
pub open spec fn same_side(meta: MetaModel, a: Option<ValueModel>, b: Option<ValueModel>) -> bool {
    match (a, b) {
        (Some(x), Some(y)) => same_value(meta, x, y),
        (None, None) => true,
        _ => false,
    }
}

/// SR-17. The three-way merge of one key between the local value, the
/// remote value and the last synced base. A side on which the key is absent
/// is `None`. `meta` is the key's metadata: its `restricted` flag, and
/// whether its values are sets.
///
/// The remote value is taken only when the local value is the same as the
/// base, the key is not `restricted`, sync carries the key, and the remote
/// value is not the same as the local one; otherwise the local value is
/// kept. A conflict is reported exactly when both sides differ from the base
/// and from each other. "The same" is [`same_side`]: for a setting whose
/// values are sets, the same members in any order.
pub open spec fn spec_sync_merge(
    base: Option<ValueModel>,
    local: Option<ValueModel>,
    remote: Option<ValueModel>,
    meta: MetaModel,
    sync: SyncMode,
    chosen: bool,
) -> SyncMerge {
    SyncMerge {
        take_remote: carried(sync, chosen) && !meta.restricted && same_side(meta, local, base)
            && !same_side(meta, remote, local),
        conflict: !same_side(meta, local, base) && !same_side(meta, remote, base) && !same_side(
            meta,
            local,
            remote,
        ),
    }
}

/// Whether settings sync carries a setting (configuration.md, *Setting
/// metadata*, `sync`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SyncMode {
    /// Never synced.
    Never,
    /// Synced when the user chose it.
    OptIn,
    /// Synced unless the user says otherwise.
    Default,
}

/// The answer of [`sync_merge`] for one key.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct SyncMerge {
    /// Write the remote value over the local one. When it is false the local
    /// value is kept.
    pub take_remote: bool,
    /// Both sides changed the key, differently: list it as a conflict.
    pub conflict: bool,
}

/// SR-17. Decides whether settings sync may upload a key.
pub fn may_upload(scope: Scope, sync: SyncMode, chosen: bool) -> (allowed: bool)
    ensures
        allowed == spec_may_upload(scope, sync, chosen),
{
    let in_account_file = matches!(scope, Scope::Account | Scope::Space | Scope::Room);
    let is_carried = match sync {
        SyncMode::Default => true,
        SyncMode::OptIn => chosen,
        SyncMode::Never => false,
    };
    in_account_file && is_carried
}

/// SR-17. Merges one key three ways, for the key's metadata `meta`. It
/// takes the remote value only when the local value is the same as the base
/// and the key is not `restricted`, and never for a key whose `sync`
/// excludes it; it keeps the local value otherwise. It reports a conflict
/// exactly when both sides differ from the base and from each other. For a
/// setting whose values are sets (`subset`, `superset` or `union`), two
/// lists with the same members in another order are the same value (S-11).
pub fn sync_merge(
    base: Option<&Value>,
    local: Option<&Value>,
    remote: Option<&Value>,
    meta: &SettingMeta,
    sync: SyncMode,
    chosen: bool,
) -> (merge: SyncMerge)
    ensures
        merge == spec_sync_merge(
            opt_value(base),
            opt_value(local),
            opt_value(remote),
            meta@,
            sync,
            chosen,
        ),
        merge.take_remote <==> carried(sync, chosen) && !meta.restricted && same_side(
            meta@,
            opt_value(local),
            opt_value(base),
        ) && !same_side(meta@, opt_value(remote), opt_value(local)),
        merge.conflict <==> !same_side(meta@, opt_value(local), opt_value(base)) && !same_side(
            meta@,
            opt_value(remote),
            opt_value(base),
        ) && !same_side(meta@, opt_value(local), opt_value(remote)),
        merge.take_remote ==> !merge.conflict,
{
    let local_kept = same_side_of(meta, local, base);
    let remote_kept = same_side_of(meta, remote, base);
    let remote_same = same_side_of(meta, remote, local);
    let sides_agree = same_side_of(meta, local, remote);
    let is_carried = match sync {
        SyncMode::Default => true,
        SyncMode::OptIn => chosen,
        SyncMode::Never => false,
    };
    SyncMerge {
        take_remote: is_carried && !meta.restricted && local_kept && !remote_same,
        conflict: !local_kept && !remote_kept && !sides_agree,
    }
}

/// SR-17. Whether two sides of a merge hold the same value of a setting.
fn same_side_of(meta: &SettingMeta, a: Option<&Value>, b: Option<&Value>) -> (same: bool)
    ensures
        same == same_side(meta@, opt_value(a), opt_value(b)),
{
    match (a, b) {
        (Some(x), Some(y)) => same_value_of(meta, x, y),
        (None, None) => true,
        _ => false,
    }
}

/// SR-17. The padded size of a blob of `len` bytes: the smallest multiple of
/// 4 KiB that is at least `len`, or `None` when no such size fits in 64
/// bits.
pub fn padded_size(len: u64) -> (padded: Option<u64>)
    ensures
        match padded {
            Some(size) => size % 4096 == 0 && len <= size < len + 4096,
            None => len + 4095 > u64::MAX,
        },
{
    let over = len % PAD_BLOCK;
    if over == 0 {
        Some(len)
    } else {
        len.checked_add(PAD_BLOCK - over)
    }
}

/// SR-17. The merge takes the remote value only when the local value is the
/// same as the base and the key is not `restricted`, and never for a key
/// sync does not carry. It never takes the remote value and reports a
/// conflict at once.
pub proof fn lemma_sr17_remote_taken_only_over_an_unchanged_key(
    base: Option<ValueModel>,
    local: Option<ValueModel>,
    remote: Option<ValueModel>,
    meta: MetaModel,
    sync: SyncMode,
    chosen: bool,
)
    ensures
        ({
            let merge = spec_sync_merge(base, local, remote, meta, sync, chosen);
            &&& merge.take_remote ==> same_side(meta, local, base) && !meta.restricted && carried(
                sync,
                chosen,
            )
            &&& meta.restricted ==> !merge.take_remote
            &&& sync is Never ==> !merge.take_remote
            &&& sync is OptIn && !chosen ==> !merge.take_remote
            &&& merge.take_remote ==> !merge.conflict
            &&& carried(sync, chosen) && !meta.restricted && same_side(meta, local, base)
                && !same_side(meta, remote, base) ==> merge.take_remote
        }),
{
}

/// SR-17. A conflict is reported exactly when both sides differ from the
/// base and from each other, whatever the key's flags. For a setting whose
/// values are not sets, "differ" is plain inequality, as before S-11.
pub proof fn lemma_sr17_conflict_exactly_when_both_sides_changed(
    base: Option<ValueModel>,
    local: Option<ValueModel>,
    remote: Option<ValueModel>,
    meta: MetaModel,
    sync: SyncMode,
    chosen: bool,
)
    ensures
        spec_sync_merge(base, local, remote, meta, sync, chosen).conflict <==> !same_side(
            meta,
            local,
            base,
        ) && !same_side(meta, remote, base) && !same_side(meta, local, remote),
        !set_valued(meta) ==> (spec_sync_merge(base, local, remote, meta, sync, chosen).conflict
            <==> local != base && remote != base && local != remote),
        !set_valued(meta) ==> (spec_sync_merge(base, local, remote, meta, sync, chosen).take_remote
            <==> carried(sync, chosen) && !meta.restricted && local == base && remote != local),
{
}

/// SR-17, S-11, in values: the audit's input. Base `[a]`, local `[a, b]` and
/// remote `[b, a]` are no conflict for a setting whose values are sets, and
/// the remote value is not taken over the local one, which holds the same
/// members; a repeated member changes nothing. For a list that is one value
/// (no set order, not `union`), the same input is a conflict.
pub proof fn lemma_sr17_a_set_in_another_order_is_the_same(
    meta: MetaModel,
    sync: SyncMode,
    chosen: bool,
)
    ensures
        ({
            let a = ValueModel::Str(seq!['a']);
            let b = ValueModel::Str(seq!['b']);
            let base = Some(ValueModel::List(seq![a]));
            let local = Some(ValueModel::List(seq![a, b]));
            let remote = Some(ValueModel::List(seq![b, a]));
            let twice = Some(ValueModel::List(seq![a, a]));
            &&& set_valued(meta) ==> spec_sync_merge(base, local, remote, meta, sync, chosen)
                == SyncMerge { take_remote: false, conflict: false }
            &&& set_valued(meta) ==> spec_sync_merge(base, base, twice, meta, sync, chosen)
                == SyncMerge { take_remote: false, conflict: false }
            &&& set_valued(meta) && carried(sync, chosen) && !meta.restricted ==> spec_sync_merge(
                remote,
                local,
                base,
                meta,
                sync,
                chosen,
            ) == SyncMerge { take_remote: true, conflict: false }
            &&& !set_valued(meta) ==> spec_sync_merge(
                base,
                local,
                remote,
                meta,
                sync,
                chosen,
            ).conflict
        }),
{
    let a = ValueModel::Str(seq!['a']);
    let b = ValueModel::Str(seq!['b']);
    let just_a = seq![a];
    let ab = seq![a, b];
    let ba = seq![b, a];
    let twice = seq![a, a];
    lemma_letters_differ();
    lemma_contains_literals(a, b, b, a);
    lemma_contains_literals(a, b, b, b);
    lemma_contains_literals(b, a, a, a);
    lemma_contains_literals(b, a, a, b);
    assert(same_members(ab, ba)) by {
        assert forall|e: ValueModel| ab.contains(e) <==> ba.contains(e) by {
            lemma_contains_literals(a, b, b, e);
            lemma_contains_literals(b, a, a, e);
        }
    }
    assert(same_members(just_a, twice)) by {
        assert forall|e: ValueModel| just_a.contains(e) <==> twice.contains(e) by {
            lemma_contains_literals(a, a, a, e);
        }
    }
    assert(!same_members(just_a, ab));
    assert(!same_members(ba, just_a));
    assert(!same_members(ab, just_a));
    assert(!same_members(just_a, ba));
    assert(ab[0] != ba[0]);
    assert(ab != ba);
    assert(ab != just_a);
    assert(ba != just_a);
}

/// SR-17. The keys that may be uploaded are exactly those of the account's
/// file whose `sync` is `default`, or `opt-in` and chosen by the user.
pub proof fn lemma_sr17_upload_set(scope: Scope, sync: SyncMode, chosen: bool)
    ensures
        spec_may_upload(scope, sync, chosen) <==> (scope is Account || scope is Space
            || scope is Room) && (sync is Default || (sync is OptIn && chosen)),
        sync is Never ==> !spec_may_upload(scope, sync, chosen),
        scope is Application || scope is Profile || scope is Session || scope is Policy
            || scope is Default ==> !spec_may_upload(scope, sync, chosen),
{
}

/// SR-17. The padded size is the smallest multiple of 4 KiB at least the
/// serialized length: no smaller multiple is at least the length.
pub proof fn lemma_sr17_padded_size_is_the_smallest(len: int, size: int, other: int)
    requires
        size % 4096 == 0,
        len <= size < len + 4096,
        other % 4096 == 0,
        len <= other,
    ensures
        size <= other,
{
}

} // verus!
