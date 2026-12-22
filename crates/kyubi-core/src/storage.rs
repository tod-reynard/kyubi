// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Storage decisions: whether a directory's access-control list or its Unix
//! mode is acceptable, which store holds kyubi's secrets, the label and order
//! of a new account, what to do about the state key at startup, where a
//! session is written, and how an account is removed (D14, D26, D32).
//!
//! Properties ST-1 to ST-12 and ST-18 here, and ST-13 to ST-17, the removal
//! of an account, in the submodule `removal` ([`Removals`]). For the first
//! thirteen the shell reads the facts, which is I/O: the
//! DACL through `kyubi-platform`, a directory's mode bits on Unix
//! ([`mode_acceptable`], ST-11 and ST-12), whether a harness file exists, the
//! `privacy.at_rest.key_storage` setting, whether a keyring store opens, the
//! numbers and orders in the account registry, whether the state key and the
//! registry file are there, and whether the keyring refused a session as too
//! large. It calls the function for each decision and carries out the answer.
//!
//! [`choose_secret_store`] takes the build kind and the root source of
//! [`crate::dirs`], so the fixture store is chosen under the conditions of the
//! harness allowlist and nowhere else, and an open automation gate implies it
//! (ST-5).
use crate::dirs::{BuildKind, RootSource};
#[cfg(verus_only)]
use crate::network::UrlModel;
use vstd::prelude::*;

mod removal;

pub use removal::{
    DoneModel, RemovalEvent, RemovalFacts, RemovalKind, RemovalNext, RemovalRefusal, RemovalStep,
    RemovalTicket, Removals, RunModel,
};

verus! {

/// ST-1. Whether an access-control entry is one an owner-only directory may
/// carry: an allow entry whose trustee is the current user, SYSTEM or
/// Administrators.
pub closed spec fn owner_entry(ace: Ace) -> bool {
    ace.kind is Allow && (ace.trustee is CurrentUser || ace.trustee is System
        || ace.trustee is Administrators)
}

/// ST-1. Whether a discretionary ACL is acceptable: it is present, it is
/// protected from inheriting its parent's entries, and every entry is an
/// [`owner_entry`].
pub closed spec fn spec_acl_acceptable(
    protected: bool,
    dacl_present: bool,
    aces: Seq<Ace>,
) -> bool {
    &&& dacl_present
    &&& protected
    &&& forall|i: int| 0 <= i < aces.len() ==> owner_entry(#[trigger] aces[i])
}

/// ST-3. The conditions of the harness allowlist (D26): a development build,
/// a data-root override in effect, and a harness file in that root.
pub closed spec fn harness_root(build: BuildKind, root: RootSource, harness_file: bool) -> bool {
    build is Development && !(root is PlatformDefaults) && harness_file
}

/// ST-3, ST-4. Which store holds the secrets: the fixture file exactly under
/// [`harness_root`]; otherwise the OS keyring when the setting asks for it and
/// a keyring store opens; otherwise the passphrase.
pub closed spec fn spec_secret_store(
    build: BuildKind,
    root: RootSource,
    harness_file: bool,
    setting: KeyStorage,
    keyring_opens: bool,
) -> SecretStore {
    if harness_root(build, root, harness_file) {
        SecretStore::FixtureFile
    } else if setting is Keyring && keyring_opens {
        SecretStore::OsKeyring
    } else {
        SecretStore::Passphrase
    }
}

/// ST-3, ST-4. The whole choice: the store of [`spec_secret_store`], and the
/// notice exactly when the passphrase stands in for a keyring the setting
/// asked for.
pub closed spec fn spec_choose_secret_store(
    build: BuildKind,
    root: RootSource,
    harness_file: bool,
    setting: KeyStorage,
    keyring_opens: bool,
) -> SecretStoreChoice {
    let store = spec_secret_store(build, root, harness_file, setting, keyring_opens);
    SecretStoreChoice { store, keyring_unavailable: store is Passphrase && setting is Keyring }
}

/// ST-6. Whether `label` is the number of a new account's default label,
/// given the numbers in use: the least number from 1 up that is not in
/// `used`, or 0 when every number from 1 to `u32::MAX` is in it.
pub closed spec fn label_for(used: Seq<u32>, label: u32) -> bool {
    if label == 0 {
        forall|m: u32| m >= 1 ==> #[trigger] used.contains(m)
    } else {
        !used.contains(label) && forall|m: u32| 1 <= m < label ==> #[trigger] used.contains(m)
    }
}

/// ST-7. Whether `m` is the greatest of `orders`.
pub closed spec fn greatest(orders: Seq<u32>, m: u32) -> bool {
    &&& orders.contains(m)
    &&& forall|i: int| 0 <= i < orders.len() ==> (#[trigger] orders[i]) <= m
}

/// ST-7. Whether `next` is the order of a new account, given the orders in
/// use: 0 when there are none, otherwise one more than the greatest, and
/// `None` when the greatest is `u32::MAX`.
pub closed spec fn order_for(orders: Seq<u32>, next: Option<u32>) -> bool {
    if orders.len() == 0 {
        next == Some(0u32)
    } else {
        match next {
            Some(n) => n >= 1 && greatest(orders, (n - 1) as u32),
            None => greatest(orders, u32::MAX),
        }
    }
}

/// ST-8, ST-18. What to do about the state key at startup: use the key that
/// is there; without one, create a key when there is no registry either; and
/// with a registry but no key, set the registry aside first, except in a
/// harness root, whose registry was sealed under another store's key: there
/// the start is refused.
pub closed spec fn spec_state_key_action(
    store: SecretStore,
    key_present: bool,
    registry_exists: bool,
) -> StateKeyAction {
    if key_present {
        StateKeyAction::UseExisting
    } else if !registry_exists {
        StateKeyAction::CreateFresh
    } else if store is FixtureFile {
        StateKeyAction::Refuse
    } else {
        StateKeyAction::SetAsideRegistry
    }
}

/// ST-8. Whether an action creates a fresh state key.
pub closed spec fn creates_key(action: StateKeyAction) -> bool {
    action is CreateFresh || action is SetAsideRegistry
}

/// ST-8. Whether an action sets the registry aside, untouched, and tells the
/// user so.
pub closed spec fn sets_registry_aside(action: StateKeyAction) -> bool {
    action is SetAsideRegistry
}

/// ST-9. Where a session is written: the sealed file exactly when the keyring
/// refused it as too large.
pub closed spec fn spec_session_place(too_large: bool) -> SessionPlace {
    if too_large {
        SessionPlace::SealedFile
    } else {
        SessionPlace::Keyring
    }
}

/// ST-11. Which classes beside the owner a Unix mode lets in: the file's
/// group when any of its three permission bits is set (`0o070`: read, write,
/// and search or execute), and everyone else when any of theirs is (`0o007`).
/// No other bit of the mode is read.
pub closed spec fn spec_mode_refusals(mode: u32) -> ModeRefusals {
    ModeRefusals { group: mode & 0o070 != 0, world: mode & 0o007 != 0 }
}

/// ST-11. Whether a Unix mode keeps everyone but the owner out: it gives
/// neither the group nor everyone else a permission.
pub closed spec fn spec_mode_acceptable(mode: u32) -> bool {
    !spec_mode_refusals(mode).group && !spec_mode_refusals(mode).world
}

/// The type of an access-control entry.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum AceKind {
    /// An access-allowed entry.
    Allow,
    /// An access-denied entry.
    Deny,
    /// Any other type of entry.
    Other,
}

/// Whom an access-control entry names.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Trustee {
    /// The user kyubi runs as.
    CurrentUser,
    /// The operating system's own account, SYSTEM.
    System,
    /// The Administrators group.
    Administrators,
    /// Anyone else.
    Other,
}

/// One access-control entry, as far as the decision reads it. The entry's
/// flags and access mask play no part.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Ace {
    /// Allow, deny or another type.
    pub kind: AceKind,
    /// Whom the entry names.
    pub trustee: Trustee,
}

/// The resolved `privacy.at_rest.key_storage` setting.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum KeyStorage {
    /// `keyring`: the OS keyring, with the passphrase where none opens.
    Keyring,
    /// `passphrase`: the passphrase, even where a keyring opens.
    Passphrase,
}

/// Where kyubi keeps its secrets.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SecretStore {
    /// The file-backed fixture credential store in a harness data root.
    FixtureFile,
    /// The OS keyring.
    OsKeyring,
    /// Keys wrapped under a passphrase the user enters (D14).
    Passphrase,
}

/// The decision of [`choose_secret_store`].
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct SecretStoreChoice {
    /// Where the secrets are kept.
    pub store: SecretStore,
    /// Whether the setting asked for the keyring and the passphrase is used
    /// instead, because no keyring store opens. The shell tells the user.
    pub keyring_unavailable: bool,
}

/// What startup does about the installation's state key (D32).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum StateKeyAction {
    /// The key is in the store: use it, and create nothing.
    UseExisting,
    /// There is no key and no registry, as on a first start: create a key.
    CreateFresh,
    /// There is no key, but there is a registry that only the lost key
    /// opened: set the registry aside untouched, create a key, start a fresh
    /// registry, and tell the user.
    SetAsideRegistry,
    /// The fixture store of a harness root has no key, but the root holds a
    /// registry: accounts were stored there before the harness file was, or
    /// the harness's key was deleted. Stop the start with an error, and create,
    /// move and change nothing in the root (ST-18).
    Refuse,
}

/// Where a session is written.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SessionPlace {
    /// In the keyring entry.
    Keyring,
    /// In `session.enc`, sealed under the account's store key.
    SealedFile,
}

/// Why a Unix mode is not acceptable: one flag for each class beside the
/// owner that it lets in, set exactly when that class has a permission bit
/// (ST-11).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ModeRefusals {
    /// The mode gives the file's group a permission: read, write, or search
    /// or execute.
    pub group: bool,
    /// The mode gives everyone who is neither the owner nor in the group
    /// one.
    pub world: bool,
}

/// Whether an entry is an allow entry for the current user, SYSTEM or
/// Administrators.
fn is_owner_entry(ace: Ace) -> (r: bool)
    ensures
        r == owner_entry(ace),
{
    match ace.kind {
        AceKind::Allow => match ace.trustee {
            Trustee::CurrentUser | Trustee::System | Trustee::Administrators => true,
            Trustee::Other => false,
        },
        AceKind::Deny | AceKind::Other => false,
    }
}

/// Decides whether a directory's discretionary ACL keeps other users out, the
/// Windows counterpart of the Unix mode check. `protected` says whether the
/// DACL is protected from inheriting its parent's entries, `dacl_present`
/// whether there is a DACL at all, and `aces` holds its entries.
///
/// ST-1: the answer is `true` exactly when a DACL is present, it is
/// protected, and every entry is an allow entry whose trustee is the current
/// user, SYSTEM or Administrators. ST-2: so a missing DACL, an unprotected
/// one, an entry that is not an allow entry and an entry for any other
/// trustee each give `false`. ST-10: the function has no precondition and
/// never panics.
pub fn acl_acceptable(protected: bool, dacl_present: bool, aces: &[Ace]) -> (r: bool)
    ensures
        r == spec_acl_acceptable(protected, dacl_present, aces@),
        // ST-1. Exactness, over the arguments.
        r <==> dacl_present && protected && forall|i: int|
            0 <= i < aces@.len() ==> (#[trigger] aces@[i]).kind is Allow && (
            aces@[i].trustee is CurrentUser || aces@[i].trustee is System
                || aces@[i].trustee is Administrators),
{
    if !dacl_present || !protected {
        return false;
    }
    let mut at: usize = 0;
    while at < aces.len()
        invariant
            at <= aces@.len(),
            forall|k: int| 0 <= k < at ==> owner_entry(#[trigger] aces@[k]),
        decreases aces@.len() - at,
    {
        if !is_owner_entry(aces[at]) {
            return false;
        }
        at += 1;
    }
    true
}

/// Decides which store holds kyubi's secrets. `build` is the build kind,
/// `root` the source [`crate::dirs::choose_root`] chose, `harness_file` says
/// whether that root holds a harness file, `setting` is the resolved
/// `privacy.at_rest.key_storage`, and `keyring_opens` says whether a keyring
/// store can be opened.
///
/// ST-3: the store is `FixtureFile` exactly in a development build, under a
/// data-root override, with a harness file; a release build never gets it.
/// ST-4: otherwise it is `OsKeyring` exactly when the setting asks for the
/// keyring and one opens, and `Passphrase` in every other case;
/// `keyring_unavailable` is set exactly when the passphrase stands in for a
/// keyring the setting asked for. ST-10: the function has no precondition and
/// never panics.
pub fn choose_secret_store(
    build: BuildKind,
    root: RootSource,
    harness_file: bool,
    setting: KeyStorage,
    keyring_opens: bool,
) -> (r: SecretStoreChoice)
    ensures
        r == spec_choose_secret_store(build, root, harness_file, setting, keyring_opens),
        // ST-3. The fixture store only under the harness.
        r.store is FixtureFile <==> build is Development && !(root is PlatformDefaults)
            && harness_file,
        build is Release ==> !(r.store is FixtureFile),
        // ST-4. The keyring, then the passphrase.
        r.store is OsKeyring <==> !(build is Development && !(root is PlatformDefaults)
            && harness_file) && setting is Keyring && keyring_opens,
        r.store is Passphrase <==> !(build is Development && !(root is PlatformDefaults)
            && harness_file) && !(setting is Keyring && keyring_opens),
        r.keyring_unavailable <==> r.store is Passphrase && setting is Keyring,
{
    let development = matches!(build, BuildKind::Development);
    let overridden = !matches!(root, RootSource::PlatformDefaults);
    let wants_keyring = matches!(setting, KeyStorage::Keyring);
    if development && overridden && harness_file {
        SecretStoreChoice { store: SecretStore::FixtureFile, keyring_unavailable: false }
    } else if wants_keyring && keyring_opens {
        SecretStoreChoice { store: SecretStore::OsKeyring, keyring_unavailable: false }
    } else {
        SecretStoreChoice { store: SecretStore::Passphrase, keyring_unavailable: wants_keyring }
    }
}

/// Whether `number` is one of `used`.
fn is_used(used: &[u32], number: u32) -> (r: bool)
    ensures
        r == used@.contains(number),
{
    let mut at: usize = 0;
    while at < used.len()
        invariant
            at <= used@.len(),
            forall|k: int| 0 <= k < at ==> used@[k] != number,
        decreases used@.len() - at,
    {
        if used[at] == number {
            return true;
        }
        at += 1;
    }
    false
}

/// Decides the number in a new account's default label, "Account N", from
/// the numbers already in use.
///
/// ST-6: the answer is the least number from 1 up that is not in `used`. When
/// every number from 1 to `u32::MAX` is in `used`, which needs a list of more
/// than four thousand million entries, the answer is 0, which is never a
/// label's number otherwise. ST-10: the function has no precondition and
/// never panics.
pub fn next_account_label(used: &[u32]) -> (r: u32)
    ensures
        label_for(used@, r),
        // ST-6. The least free number, over the arguments.
        r >= 1 ==> !used@.contains(r) && forall|m: u32| 1 <= m < r ==> #[trigger] used@.contains(m),
        r == 0 <==> forall|m: u32| m >= 1 ==> #[trigger] used@.contains(m),
{
    let mut candidate: u32 = 1;
    while candidate < u32::MAX
        invariant
            candidate >= 1,
            forall|m: u32| 1 <= m < candidate ==> #[trigger] used@.contains(m),
        decreases u32::MAX - candidate,
    {
        if !is_used(used, candidate) {
            return candidate;
        }
        candidate += 1;
    }
    if is_used(used, candidate) {
        0
    } else {
        candidate
    }
}

/// Decides a new account's `order` from the orders already in use.
///
/// ST-7: with no order in use the answer is `Some(0)`; otherwise it is one
/// more than the greatest, and `None` exactly when the greatest is
/// `u32::MAX`, so the answer is above every order in use. ST-10: the function
/// has no precondition and never panics.
pub fn next_order(orders: &[u32]) -> (r: Option<u32>)
    ensures
        order_for(orders@, r),
        // ST-7. Over the arguments.
        orders@.len() == 0 ==> r == Some(0u32),
        r is Some ==> forall|i: int| 0 <= i < orders@.len() ==> (#[trigger] orders@[i]) < r->0,
        r is Some && orders@.len() > 0 ==> r->0 >= 1 && orders@.contains((r->0 - 1) as u32),
        r is None <==> orders@.contains(u32::MAX),
{
    let count = orders.len();
    if count == 0 {
        return Some(0);
    }
    let mut greatest_so_far: u32 = orders[0];
    let mut at: usize = 1;
    while at < count
        invariant
            count == orders@.len(),
            1 <= at <= count,
            orders@.contains(greatest_so_far),
            forall|k: int| 0 <= k < at ==> (#[trigger] orders@[k]) <= greatest_so_far,
        decreases count - at,
    {
        if orders[at] > greatest_so_far {
            greatest_so_far = orders[at];
        }
        at += 1;
    }
    if greatest_so_far == u32::MAX {
        None
    } else {
        Some(greatest_so_far + 1)
    }
}

/// Decides what startup does about the installation's state key. `store` is
/// the store [`choose_secret_store`] chose, `key_present` says whether that
/// store holds the state key, and `registry_exists` whether the account
/// registry file is there. The shell asks before it creates anything in the
/// root.
///
/// ST-8: with a key the answer is `UseExisting`, so a key that is there is
/// never replaced. Without one it is `CreateFresh` when there is no registry
/// and, outside a harness root, `SetAsideRegistry` when there is one, so a
/// fresh key is never created while an existing registry is dropped silently:
/// that registry is set aside untouched and the user is told. ST-18: in a
/// harness root it is `Refuse`: a missing key there does not say that the key
/// was lost, since the registry may be sealed under the OS keyring's, so
/// nothing is created or moved. ST-10: the function has no precondition and
/// never panics.
pub fn state_key_action(store: SecretStore, key_present: bool, registry_exists: bool) -> (r:
    StateKeyAction)
    ensures
        r == spec_state_key_action(store, key_present, registry_exists),
        r is UseExisting <==> key_present,
        r is CreateFresh <==> !key_present && !registry_exists,
        r is SetAsideRegistry <==> !key_present && registry_exists && (store is OsKeyring
            || store is Passphrase),
        // ST-18.
        r is Refuse <==> !key_present && registry_exists && store is FixtureFile,
{
    if key_present {
        StateKeyAction::UseExisting
    } else if !registry_exists {
        StateKeyAction::CreateFresh
    } else if matches!(store, SecretStore::FixtureFile) {
        StateKeyAction::Refuse
    } else {
        StateKeyAction::SetAsideRegistry
    }
}

/// Decides where a session is written. `too_large` says whether the keyring
/// refused the session as too large.
///
/// ST-9: the answer is `SealedFile` exactly when it did, and `Keyring`
/// otherwise. ST-10: the function has no precondition and never panics.
pub fn session_place(too_large: bool) -> (r: SessionPlace)
    ensures
        r == spec_session_place(too_large),
        r is SealedFile <==> too_large,
        r is Keyring <==> !too_large,
{
    if too_large {
        SessionPlace::SealedFile
    } else {
        SessionPlace::Keyring
    }
}

/// Says which classes beside the owner a Unix mode lets in, so that a
/// refusal can say why. `mode` is the mode as the operating system reports
/// it (`st_mode`), of a directory or of a file.
///
/// ST-11: `group` is set exactly when one of the group's three permission
/// bits is set, and `world` exactly when one of everyone else's is. ST-12:
/// only those six bits are read. ST-10: the function has no precondition and
/// never panics.
pub fn mode_refusals(mode: u32) -> (r: ModeRefusals)
    ensures
        r == spec_mode_refusals(mode),
        r.group <==> mode & 0o070 != 0,
        r.world <==> mode & 0o007 != 0,
{
    ModeRefusals { group: mode & 0o070 != 0, world: mode & 0o007 != 0 }
}

/// Decides whether a Unix mode keeps everyone but the owner out, the Unix
/// counterpart of [`acl_acceptable`]. `mode` is the mode as the operating
/// system reports it (`st_mode`), of a directory or of a file.
///
/// ST-11: the answer is `true` exactly when none of the six permission bits
/// of the group and of everyone else is set (`0o077`), so `0o700` and `0o600`
/// are acceptable and a mode that gives either class any permission is not.
/// ST-12: the owner's bits, the set-user-ID, set-group-ID and sticky bits and
/// the bits that say what kind of file it is change no answer. ST-10: the
/// function has no precondition and never panics.
pub fn mode_acceptable(mode: u32) -> (r: bool)
    ensures
        r == spec_mode_acceptable(mode),
        r <==> mode & 0o077 == 0,
{
    proof {
        lemma_six_bits(mode);
    }
    let refusals = mode_refusals(mode);
    !refusals.group && !refusals.world
}

/// ST-1. ACL acceptance: an ACL is acceptable exactly when a DACL is present,
/// it is protected, and every entry is an allow entry whose trustee is the
/// current user, SYSTEM or Administrators.
pub proof fn lemma_st1_acl_acceptable_exactly_owner_only(
    protected: bool,
    dacl_present: bool,
    aces: Seq<Ace>,
)
    ensures
        spec_acl_acceptable(protected, dacl_present, aces) <==> dacl_present && protected && forall|
            i: int,
        |
            0 <= i < aces.len() ==> (#[trigger] aces[i]).kind is Allow && (
            aces[i].trustee is CurrentUser || aces[i].trustee is System
                || aces[i].trustee is Administrators),
{
}

/// ST-2. ACL refusals: a missing DACL, an unprotected one, an entry that is
/// not an allow entry and an entry for another trustee each make the ACL
/// unacceptable, wherever the entry stands and whatever the others say.
pub proof fn lemma_st2_acl_refusals(protected: bool, dacl_present: bool, aces: Seq<Ace>, at: int)
    ensures
        !dacl_present ==> !spec_acl_acceptable(protected, dacl_present, aces),
        !protected ==> !spec_acl_acceptable(protected, dacl_present, aces),
        0 <= at < aces.len() && (aces[at].kind is Deny || aces[at].kind is Other
            || aces[at].trustee is Other) ==> !spec_acl_acceptable(protected, dacl_present, aces),
{
}

/// ST-2. Each entry is judged alone: two lists of entries are acceptable
/// together exactly when each is acceptable, so the order of the entries
/// plays no part, and a present, protected DACL with no entry, which grants
/// access to no one, is acceptable.
pub proof fn lemma_st2_each_entry_is_judged_alone(
    protected: bool,
    dacl_present: bool,
    first: Seq<Ace>,
    second: Seq<Ace>,
)
    ensures
        spec_acl_acceptable(protected, dacl_present, first + second) <==> spec_acl_acceptable(
            protected,
            dacl_present,
            first,
        ) && spec_acl_acceptable(protected, dacl_present, second),
        spec_acl_acceptable(true, true, Seq::empty()),
{
    let both = first + second;
    if spec_acl_acceptable(protected, dacl_present, both) {
        assert forall|i: int| 0 <= i < first.len() implies owner_entry(#[trigger] first[i]) by {
            assert(both[i] == first[i]);
        }
        assert forall|i: int| 0 <= i < second.len() implies owner_entry(#[trigger] second[i]) by {
            assert(both[first.len() + i] == second[i]);
        }
    }
}

/// ST-3. The fixture store only under the harness: the store is the fixture
/// file exactly in a development build, under a data-root override, with a
/// harness file in the root. A release build never gets it, whatever the
/// other inputs say.
pub proof fn lemma_st3_fixture_store_only_under_the_harness(
    build: BuildKind,
    root: RootSource,
    harness_file: bool,
    setting: KeyStorage,
    keyring_opens: bool,
)
    ensures
        ({
            let choice = spec_choose_secret_store(
                build,
                root,
                harness_file,
                setting,
                keyring_opens,
            );
            &&& choice.store is FixtureFile <==> build is Development && !(root is PlatformDefaults)
                && harness_file
            &&& build is Release ==> !(choice.store is FixtureFile)
            &&& root is PlatformDefaults ==> !(choice.store is FixtureFile)
            &&& !harness_file ==> !(choice.store is FixtureFile)
            &&& choice.store is FixtureFile ==> !choice.keyring_unavailable
        }),
{
}

/// ST-4. The keyring, then the passphrase: outside the harness the store is
/// the OS keyring exactly when the setting asks for the keyring and a keyring
/// store opens, and the passphrase otherwise. The notice is set exactly when
/// the passphrase stands in for a keyring the setting asked for, which
/// happens only when none opens.
pub proof fn lemma_st4_keyring_then_passphrase(
    build: BuildKind,
    root: RootSource,
    harness_file: bool,
    setting: KeyStorage,
    keyring_opens: bool,
)
    ensures
        ({
            let choice = spec_choose_secret_store(
                build,
                root,
                harness_file,
                setting,
                keyring_opens,
            );
            let harness = build is Development && !(root is PlatformDefaults) && harness_file;
            &&& choice.store is OsKeyring <==> !harness && setting is Keyring && keyring_opens
            &&& choice.store is Passphrase <==> !harness && !(setting is Keyring && keyring_opens)
            &&& choice.keyring_unavailable <==> choice.store is Passphrase && setting is Keyring
            &&& choice.keyring_unavailable ==> !keyring_opens
            &&& choice.store is OsKeyring ==> !choice.keyring_unavailable
        }),
{
}

/// ST-5. The automation endpoint never runs beside the OS keyring: whenever
/// the automation gate of [`crate::dirs`] is open (AG-1), the store chosen for
/// the same build and root, whose harness file the gate found, is the fixture
/// file.
pub proof fn lemma_st5_open_automation_gate_means_fixture_store(
    build: BuildKind,
    flag: bool,
    root: RootSource,
    allowlist: Option<Seq<UrlModel>>,
    stored: Seq<Option<UrlModel>>,
    setting: KeyStorage,
    keyring_opens: bool,
)
    requires
        crate::dirs::gate_open(build, flag, root, allowlist, stored),
    ensures
        spec_choose_secret_store(
            build,
            root,
            allowlist is Some,
            setting,
            keyring_opens,
        ).store is FixtureFile,
{
    crate::dirs::lemma_ag1_open_iff_no_refusal(build, flag, root, allowlist, stored);
    crate::dirs::lemma_ag3_reason_is_first_failing_condition(build, flag, root, allowlist, stored);
}

/// ST-6. The account label: the answer is the least number from 1 up that is
/// not in use, or 0 when every number from 1 to `u32::MAX` is in use. With no
/// number in use it is 1, and 0 in the list changes nothing.
pub proof fn lemma_st6_label_is_least_free(used: Seq<u32>, label: u32)
    ensures
        label_for(used, label) <==> if label == 0 {
            forall|m: u32| m >= 1 ==> #[trigger] used.contains(m)
        } else {
            !used.contains(label) && forall|m: u32| 1 <= m < label ==> #[trigger] used.contains(m)
        },
        label_for(Seq::empty(), 1),
        label_for(used, label) <==> label_for(used.push(0), label),
{
    assert forall|m: u32|
        #![trigger used.contains(m)]
        #![trigger used.push(0).contains(m)]
        m >= 1 implies used.contains(m) == used.push(0).contains(m) by {
        lemma_contains_after_push(used, 0, m);
    }
}

/// ST-6. The label never runs ahead of the list: every number below the
/// answer is in use, so the answer is at most one more than the number of
/// entries, and it is 0 only for a list of at least `u32::MAX` entries.
pub proof fn lemma_st6_label_is_at_most_one_past_the_count(used: Seq<u32>, label: u32)
    requires
        label_for(used, label),
    ensures
        label >= 1 ==> label - 1 <= used.len(),
        label == 0 ==> used.len() >= u32::MAX,
{
    // Every number from 1 to `top` is in use.
    let top: int = if label == 0 {
        u32::MAX as int
    } else {
        label - 1
    };
    let numbers = used.map_values(|number: u32| number as int);
    let range = vstd::set_lib::set_int_range(1, top + 1);
    vstd::set_lib::lemma_int_range(1, top + 1);
    numbers.to_set_ensures();
    assert forall|v: int| range.contains(v) implies numbers.to_set().contains(v) by {
        let m = v as u32;
        assert(used.contains(m));
        let i = choose|i: int| 0 <= i < used.len() && used[i] == m;
        assert(numbers[i] == v);
    }
    vstd::set_lib::lemma_len_subset(range, numbers.to_set());
    numbers.lemma_cardinality_of_set();
}

/// ST-6. The label is determined: at most one number is the answer for a
/// list, so the answer does not depend on the order of the list or on
/// repeats in it.
pub proof fn lemma_st6_label_is_determined(used: Seq<u32>, other: Seq<u32>, a: u32, b: u32)
    requires
        label_for(used, a),
        label_for(other, b),
        forall|m: u32| used.contains(m) == other.contains(m),
    ensures
        a == b,
{
}

/// ST-7. The order: with no order in use the answer is 0; otherwise it is one
/// more than the greatest order in use, and `None` exactly when that is
/// `u32::MAX`. A `Some` answer is above every order in use.
pub proof fn lemma_st7_order_follows_the_greatest(orders: Seq<u32>, next: Option<u32>)
    requires
        order_for(orders, next),
    ensures
        orders.len() == 0 ==> next == Some(0u32),
        next is Some ==> forall|i: int| 0 <= i < orders.len() ==> (#[trigger] orders[i]) < next->0,
        next is Some && orders.len() > 0 ==> next->0 >= 1 && orders.contains((next->0 - 1) as u32),
        next is None <==> orders.contains(u32::MAX),
{
}

/// ST-7. The order is determined: at most one answer fits a list.
pub proof fn lemma_st7_order_is_determined(orders: Seq<u32>, a: Option<u32>, b: Option<u32>)
    requires
        order_for(orders, a),
        order_for(orders, b),
    ensures
        a == b,
{
}

/// ST-8. The state key: a key that is there is used and never replaced; a
/// fresh key is created only when there is none; and whenever a fresh key
/// is created beside an existing registry, that registry is set aside and the
/// user is told. Nothing is set aside in any other case.
pub proof fn lemma_st8_no_fresh_key_drops_a_registry(
    store: SecretStore,
    key_present: bool,
    registry_exists: bool,
)
    ensures
        ({
            let action = spec_state_key_action(store, key_present, registry_exists);
            &&& creates_key(action) ==> !key_present
            &&& !key_present && !(action is Refuse) ==> creates_key(action)
            &&& creates_key(action) && registry_exists ==> sets_registry_aside(action)
            &&& sets_registry_aside(action) ==> !key_present && registry_exists
            &&& action is UseExisting <==> key_present
            &&& action is CreateFresh <==> !key_present && !registry_exists
        }),
        forall|action: StateKeyAction|
            #![trigger creates_key(action)]
            creates_key(action) <==> action is CreateFresh || action is SetAsideRegistry,
        forall|action: StateKeyAction|
            #![trigger sets_registry_aside(action)]
            sets_registry_aside(action) <==> action is SetAsideRegistry,
{
}

/// ST-18. A harness file moves no registry (D26). Whatever the setting and
/// the keyring say, a start in a harness root never sets a registry aside: it
/// creates a key only in a root without a registry, uses the fixture store's
/// key where there is one, and is refused where there is a registry and no
/// key. The same root without the harness file, under the keyring's key,
/// opens its registry as before.
pub proof fn lemma_st18_a_harness_file_moves_no_registry(
    root: RootSource,
    setting: KeyStorage,
    keyring_opens: bool,
    key_present: bool,
    registry_exists: bool,
)
    requires
        !(root is PlatformDefaults),
    ensures
        ({
            let store = spec_choose_secret_store(
                BuildKind::Development,
                root,
                true,
                setting,
                keyring_opens,
            ).store;
            let action = spec_state_key_action(store, key_present, registry_exists);
            &&& !sets_registry_aside(action)
            &&& creates_key(action) ==> !registry_exists
            &&& action is Refuse <==> registry_exists && !key_present
        }),
        spec_state_key_action(SecretStore::FixtureFile, false, true) is Refuse,
        spec_state_key_action(SecretStore::FixtureFile, false, false) is CreateFresh,
        spec_state_key_action(SecretStore::FixtureFile, true, true) is UseExisting,
        spec_state_key_action(SecretStore::OsKeyring, true, true) is UseExisting,
        spec_state_key_action(SecretStore::OsKeyring, false, true) is SetAsideRegistry,
{
}

/// ST-9. The session's place: the sealed file exactly when the keyring
/// refused the session as too large, and the keyring otherwise.
pub proof fn lemma_st9_sealed_file_only_when_too_large(too_large: bool)
    ensures
        spec_session_place(too_large) is SealedFile <==> too_large,
        spec_session_place(too_large) is Keyring <==> !too_large,
{
}

/// ST-11. Mode acceptance: a mode is acceptable exactly when none of the six
/// permission bits of the group and of everyone else is set, so `0o700` and
/// `0o600` are acceptable; each flag of a refusal is set exactly when one of
/// its class's three bits is; and a mode is acceptable exactly when no flag
/// is set.
pub proof fn lemma_st11_only_the_owner_gets_in(mode: u32)
    ensures
        spec_mode_acceptable(mode) <==> mode & 0o077 == 0,
        spec_mode_acceptable(0o700),
        spec_mode_acceptable(0o600),
        spec_mode_refusals(mode).group <==> mode & 0o040 != 0 || mode & 0o020 != 0 || mode & 0o010
            != 0,
        spec_mode_refusals(mode).world <==> mode & 0o004 != 0 || mode & 0o002 != 0 || mode & 0o001
            != 0,
        spec_mode_acceptable(mode) <==> !spec_mode_refusals(mode).group && !spec_mode_refusals(
            mode,
        ).world,
{
    lemma_six_bits(mode);
    assert(0o700u32 & 0o070u32 == 0 && 0o700u32 & 0o007u32 == 0) by (bit_vector);
    assert(0o600u32 & 0o070u32 == 0 && 0o600u32 & 0o007u32 == 0) by (bit_vector);
}

/// ST-12. Only six bits are read: a mode's answer is that of its six group
/// and world permission bits alone, so two modes that agree on them get the
/// same answer, whatever the owner's bits, the set-user-ID, set-group-ID and
/// sticky bits and the file-type bits say.
pub proof fn lemma_st12_only_six_bits_are_read(mode: u32, other: u32)
    ensures
        spec_mode_refusals(mode) == spec_mode_refusals(mode & 0o077),
        mode & 0o077 == other & 0o077 ==> spec_mode_refusals(mode) == spec_mode_refusals(other),
        mode & 0o077 == other & 0o077 ==> spec_mode_acceptable(mode) == spec_mode_acceptable(other),
{
    lemma_six_bits(mode);
}

/// The masks of the group's and everyone else's bits, and the bits within
/// them, of one mode: what ST-11 and ST-12 relate.
proof fn lemma_six_bits(mode: u32)
    ensures
        (mode & 0o070 == 0 && mode & 0o007 == 0) <==> mode & 0o077 == 0,
        mode & 0o070 != 0 <==> mode & 0o040 != 0 || mode & 0o020 != 0 || mode & 0o010 != 0,
        mode & 0o007 != 0 <==> mode & 0o004 != 0 || mode & 0o002 != 0 || mode & 0o001 != 0,
        (mode & 0o077) & 0o070 == mode & 0o070,
        (mode & 0o077) & 0o007 == mode & 0o007,
        forall|other: u32|
            #![trigger other & 0o077]
            mode & 0o077 == other & 0o077 ==> mode & 0o070 == other & 0o070 && mode & 0o007 == other
                & 0o007,
{
    assert((mode & 0o070 == 0 && mode & 0o007 == 0) <==> mode & 0o077 == 0) by (bit_vector);
    assert(mode & 0o070 != 0 <==> mode & 0o040 != 0 || mode & 0o020 != 0 || mode & 0o010 != 0)
        by (bit_vector);
    assert(mode & 0o007 != 0 <==> mode & 0o004 != 0 || mode & 0o002 != 0 || mode & 0o001 != 0)
        by (bit_vector);
    assert((mode & 0o077) & 0o070 == mode & 0o070) by (bit_vector);
    assert((mode & 0o077) & 0o007 == mode & 0o007) by (bit_vector);
    assert forall|other: u32| mode & 0o077 == other & 0o077 implies mode & 0o070 == other & 0o070
        && mode & 0o007 == other & 0o007 by {
        assert(mode & 0o077 == other & 0o077 ==> mode & 0o070 == other & 0o070 && mode & 0o007
            == other & 0o007) by (bit_vector);
    }
}

/// A list with one more element contains what it contained, and that element.
proof fn lemma_contains_after_push(list: Seq<u32>, added: u32, needle: u32)
    ensures
        list.push(added).contains(needle) <==> list.contains(needle) || added == needle,
{
    let longer = list.push(added);
    if list.contains(needle) {
        let i = choose|i: int| 0 <= i < list.len() && list[i] == needle;
        assert(longer[i] == needle);
    }
    if added == needle {
        assert(longer[list.len() as int] == needle);
    }
}

} // verus!
