// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The decisions of settings sync: which keys may be uploaded, the three-way
//! merge of one key, and the padded size of the blob
//! ([configuration.md](../../../../docs/configuration.md), *Optional settings
//! sync*; SR-17).
//!
//! Settings sync is not built (D39). These decisions stay part of the
//! resolver's component so that the rule is proved before the shell exists.
use super::layer::Scope;
use super::value::Value;
#[cfg(verus_only)]
use super::value::ValueModel;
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

/// SR-17. The three-way merge of one key between the local value, the
/// remote value and the last synced base. A side on which the key is absent
/// is `None`.
///
/// The remote value is taken only when the local value equals the base, the
/// key is not `restricted`, sync carries the key, and the remote value
/// differs from the local one; otherwise the local value is kept. A conflict
/// is reported exactly when both sides differ from the base and from each
/// other.
pub open spec fn spec_sync_merge(
    base: Option<ValueModel>,
    local: Option<ValueModel>,
    remote: Option<ValueModel>,
    restricted: bool,
    sync: SyncMode,
    chosen: bool,
) -> SyncMerge {
    SyncMerge {
        take_remote: carried(sync, chosen) && !restricted && local == base && remote != local,
        conflict: local != base && remote != base && local != remote,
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

/// Whether two values that may be absent are equal.
fn opt_same(a: Option<&Value>, b: Option<&Value>) -> (same: bool)
    ensures
        same == (opt_value(a) == opt_value(b)),
{
    match (a, b) {
        (Some(x), Some(y)) => x.same(y),
        (None, None) => true,
        _ => false,
    }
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

/// SR-17. Merges one key three ways. It takes the remote value only when
/// the local value equals the base and the key is not `restricted`, and
/// never for a key whose `sync` excludes it; it keeps the local value
/// otherwise. It reports a conflict exactly when both sides differ from the
/// base and from each other.
pub fn sync_merge(
    base: Option<&Value>,
    local: Option<&Value>,
    remote: Option<&Value>,
    restricted: bool,
    sync: SyncMode,
    chosen: bool,
) -> (merge: SyncMerge)
    ensures
        merge == spec_sync_merge(
            opt_value(base),
            opt_value(local),
            opt_value(remote),
            restricted,
            sync,
            chosen,
        ),
        merge.take_remote ==> opt_value(local) == opt_value(base) && !restricted,
        merge.take_remote ==> !merge.conflict,
{
    let is_carried = match sync {
        SyncMode::Default => true,
        SyncMode::OptIn => chosen,
        SyncMode::Never => false,
    };
    let local_unchanged = opt_same(local, base);
    let remote_unchanged = opt_same(remote, base);
    let sides_agree = opt_same(local, remote);
    SyncMerge {
        take_remote: is_carried && !restricted && local_unchanged && !sides_agree,
        conflict: !local_unchanged && !remote_unchanged && !sides_agree,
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

/// SR-17. The merge takes the remote value only when the local value equals
/// the base and the key is not `restricted`, and never for a key sync does
/// not carry. It never takes the remote value and reports a conflict at
/// once.
pub proof fn lemma_sr17_remote_taken_only_over_an_unchanged_key(
    base: Option<ValueModel>,
    local: Option<ValueModel>,
    remote: Option<ValueModel>,
    restricted: bool,
    sync: SyncMode,
    chosen: bool,
)
    ensures
        ({
            let merge = spec_sync_merge(base, local, remote, restricted, sync, chosen);
            &&& merge.take_remote ==> local == base && !restricted && carried(sync, chosen)
            &&& restricted ==> !merge.take_remote
            &&& sync is Never ==> !merge.take_remote
            &&& sync is OptIn && !chosen ==> !merge.take_remote
            &&& merge.take_remote ==> !merge.conflict
            &&& carried(sync, chosen) && !restricted && local == base && remote != base
                ==> merge.take_remote
        }),
{
}

/// SR-17. A conflict is reported exactly when both sides differ from the
/// base and from each other, whatever the key's flags.
pub proof fn lemma_sr17_conflict_exactly_when_both_sides_changed(
    base: Option<ValueModel>,
    local: Option<ValueModel>,
    remote: Option<ValueModel>,
    restricted: bool,
    sync: SyncMode,
    chosen: bool,
)
    ensures
        spec_sync_merge(base, local, remote, restricted, sync, chosen).conflict <==> local != base
            && remote != base && local != remote,
{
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
