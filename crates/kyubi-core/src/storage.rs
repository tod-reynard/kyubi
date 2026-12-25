// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Storage decisions: whether a directory's access-control list or its Unix
//! mode is acceptable, which store holds kyubi's secrets, what is asked for
//! where a passphrase opens them, the label and order of a new account, what
//! to do about the state key at startup, where a session is written, how an
//! account is removed (D14, D26, D32, D392), what a start does with a folder
//! that others can reach (D633), whether the keys move between the keyring and
//! a passphrase, and what becomes of the key file that a move to the keyring
//! leaves behind (D634).
//!
//! Properties ST-1 to ST-12 and ST-18 to ST-30 here, and ST-13 to ST-17, the
//! removal of an account, in the submodule `removal` ([`Removals`]). For all
//! but those five the shell reads the facts, which is I/O: the
//! DACL through `kyubi-platform`, a directory's mode bits on Unix
//! ([`mode_acceptable`], ST-11 and ST-12), whether a harness file exists, the
//! `privacy.at_rest.key_storage` setting, whether a keyring store opens, the
//! numbers and orders in the account registry, whether the state key and the
//! registry file are there, and whether the store refused a session as too
//! large. For the passphrase it reads whether the root holds a `keys.enc`, the
//! Argon2id numbers in that file's header, and how many characters the user
//! typed; a passphrase itself never comes here, and neither does a key: the
//! shell says only whether two of them are the same. It calls the function for
//! each decision and carries out the answer.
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

/// The least number of characters of a new passphrase (ST-22, D392), for the
/// shell's check and for its text.
pub const LEAST_PASSPHRASE_CHARS: usize = 8;

/// The least memory, in KiB, that a `keys.enc` may ask of Argon2id: 16 MiB
/// (ST-21, D392).
pub const LEAST_KDF_MEMORY_KIB: u32 = 16_384;

/// The most memory, in KiB, that a `keys.enc` may ask of Argon2id: 1 GiB
/// (ST-21, D392).
pub const MOST_KDF_MEMORY_KIB: u32 = 1_048_576;

/// The most passes, and the most lanes, that a `keys.enc` may ask of Argon2id
/// (ST-21, D392).
pub const MOST_KDF_PASSES_OR_LANES: u32 = 16;

/// The days for which a `keys.enc.old` stays at least while the keyring is the
/// place of the keys (ST-30, D634).
pub const OLD_KEYS_FILE_DAYS: u64 = 7;

/// ST-3, ST-4, ST-19. Which store holds the secrets: the fixture file exactly
/// under [`harness_root`]; otherwise the passphrase wherever the root holds a
/// `keys.enc`; otherwise the OS keyring when the setting asks for it and a
/// keyring store opens; otherwise the passphrase.
pub closed spec fn spec_secret_store(
    build: BuildKind,
    root: RootSource,
    harness_file: bool,
    setting: KeyStorage,
    keyring_opens: bool,
    keys_file: bool,
) -> SecretStore {
    if harness_root(build, root, harness_file) {
        SecretStore::FixtureFile
    } else if keys_file {
        SecretStore::Passphrase
    } else if setting is Keyring && keyring_opens {
        SecretStore::OsKeyring
    } else {
        SecretStore::Passphrase
    }
}

/// ST-3, ST-4. The whole choice: the store of [`spec_secret_store`], and the
/// notice exactly when the passphrase is used, the setting asked for a keyring
/// and none opened.
pub closed spec fn spec_choose_secret_store(
    build: BuildKind,
    root: RootSource,
    harness_file: bool,
    setting: KeyStorage,
    keyring_opens: bool,
    keys_file: bool,
) -> SecretStoreChoice {
    let store = spec_secret_store(build, root, harness_file, setting, keyring_opens, keys_file);
    SecretStoreChoice {
        store,
        keyring_unavailable: store is Passphrase && setting is Keyring && !keyring_opens,
    }
}

/// ST-20. What a start with the passphrase store asks the user for: the
/// passphrase of the file where there is one; a new one where there is no
/// registry either; and nothing where there is a registry without the file,
/// since no new passphrase could open those accounts.
pub closed spec fn spec_passphrase_start(
    keys_file: bool,
    registry_exists: bool,
) -> PassphraseStart {
    if keys_file {
        PassphraseStart::AskExisting
    } else if registry_exists {
        PassphraseStart::Refuse
    } else {
        PassphraseStart::AskNew
    }
}

/// ST-21. Whether Argon2id may run with the numbers a `keys.enc` holds: each
/// lies between its two bounds.
pub closed spec fn spec_kdf_params_acceptable(m_kib: u32, passes: u32, lanes: u32) -> bool {
    &&& LEAST_KDF_MEMORY_KIB <= m_kib <= MOST_KDF_MEMORY_KIB
    &&& 1 <= passes <= MOST_KDF_PASSES_OR_LANES
    &&& 1 <= lanes <= MOST_KDF_PASSES_OR_LANES
}

/// ST-22. Whether a new passphrase is taken, and what is wrong with it
/// otherwise: that it is too short comes first.
pub closed spec fn spec_check_new_passphrase(chars: usize, alike: bool) -> Result<
    (),
    PassphraseRefusal,
> {
    if chars < LEAST_PASSPHRASE_CHARS {
        Err(PassphraseRefusal::TooShort)
    } else if !alike {
        Err(PassphraseRefusal::NotAlike)
    } else {
        Ok(())
    }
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
/// with a registry but no key, set the registry aside first where the store is
/// the OS keyring, and refuse the start where it is another. The registry of a
/// harness root may be sealed under the keyring's key, and a `keys.enc` always
/// holds a state key, so its absence there means damage, not loss.
pub closed spec fn spec_state_key_action(
    store: SecretStore,
    key_present: bool,
    registry_exists: bool,
) -> StateKeyAction {
    if key_present {
        StateKeyAction::UseExisting
    } else if !registry_exists {
        StateKeyAction::CreateFresh
    } else if store is OsKeyring {
        StateKeyAction::SetAsideRegistry
    } else {
        StateKeyAction::Refuse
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

/// ST-9. Where a session is written: the sealed file with the passphrase store,
/// whose one file holds no session, and wherever the store refused it as too
/// large; and else the store's own entry.
pub closed spec fn spec_session_place(store: SecretStore, too_large: bool) -> SessionPlace {
    if store is Passphrase || too_large {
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

/// ST-27. What a Unix mode lets others than the owner do: write where the
/// group's or everyone else's write bit is set (`0o022`), nothing where it is
/// acceptable (ST-11), and read otherwise.
pub closed spec fn spec_mode_others(mode: u32) -> OthersMay {
    if mode & 0o022 != 0 {
        OthersMay::Write
    } else if spec_mode_acceptable(mode) {
        OthersMay::Nothing
    } else {
        OthersMay::Read
    }
}

/// ST-28. Whether an entry lets somebody write who is not on the user's own
/// side. An entry that denies lets nobody do anything; one of a type that is
/// neither allows for all the core knows.
pub closed spec fn lets_others_write(entry: FolderAce) -> bool {
    !(entry.ace.kind is Deny) && entry.ace.trustee is Other && entry.lets_write
}

/// ST-28. What an access-control list lets others than the user's own side do
/// in a folder: write where there is no list or an entry lets them, nothing
/// where the list is acceptable (ST-1) and each entry passes on to what is
/// made inside, and read otherwise.
pub closed spec fn spec_acl_others(
    protected: bool,
    dacl_present: bool,
    entries: Seq<FolderAce>,
) -> OthersMay {
    if !dacl_present || exists|i: int|
        0 <= i < entries.len() && lets_others_write(#[trigger] entries[i]) {
        OthersMay::Write
    } else if spec_acl_acceptable(
        protected,
        dacl_present,
        entries.map_values(|entry: FolderAce| entry.ace),
    ) && forall|i: int| 0 <= i < entries.len() ==> (#[trigger] entries[i]).passes_on {
        OthersMay::Nothing
    } else {
        OthersMay::Read
    }
}

/// ST-23. What a start does with one of its folders: on a volume that keeps no
/// rights it uses it as it is; elsewhere it refuses another user's, opens one
/// that is closed to others, mends any other once, and then uses one that
/// others can only read and refuses one they can write to.
pub closed spec fn spec_folder_step(
    owner: FolderOwner,
    others: OthersMay,
    keeps_rights: bool,
    mended: bool,
) -> FolderStep {
    if !keeps_rights {
        FolderStep::OpenUnprotected
    } else if owner is Other {
        FolderStep::Refuse(FolderRefusal::AnotherOwner)
    } else {
        match others {
            OthersMay::Nothing => FolderStep::Open,
            OthersMay::Read => if mended {
                FolderStep::OpenExposed
            } else {
                FolderStep::Mend
            },
            OthersMay::Write => if mended {
                FolderStep::Refuse(FolderRefusal::OthersWrite)
            } else {
                FolderStep::Mend
            },
        }
    }
}

/// ST-24. The storage a start goes by: the keyring where a registry is there
/// and no `keys.enc` is, since its keys are in the keyring then; and the
/// setting everywhere else.
pub closed spec fn spec_key_storage_at_start(
    setting: KeyStorage,
    registry_exists: bool,
    keys_file: bool,
) -> KeyStorage {
    if registry_exists && !keys_file {
        KeyStorage::Keyring
    } else {
        setting
    }
}

/// ST-29. Whether the keys may move, and why not: a harness root's never;
/// none to where they are; and to the keyring only where one opens that holds
/// no other state key.
pub closed spec fn spec_key_move_admitted(
    store: SecretStore,
    to: KeyMove,
    keyring_opens: bool,
    keyring_state_key: Held,
) -> Result<(), KeyMoveRefusal> {
    match (store, to) {
        (SecretStore::FixtureFile, _) => Err(KeyMoveRefusal::FixtureStore),
        (SecretStore::OsKeyring, KeyMove::ToPassphrase) => Ok(()),
        (SecretStore::OsKeyring, KeyMove::ToKeyring) => Err(KeyMoveRefusal::AlreadyThere),
        (SecretStore::Passphrase, KeyMove::ToPassphrase) => Err(KeyMoveRefusal::AlreadyThere),
        (SecretStore::Passphrase, KeyMove::ToKeyring) => if !keyring_opens {
            Err(KeyMoveRefusal::NoKeyring)
        } else if keyring_state_key is Different {
            Err(KeyMoveRefusal::AnothersKeys)
        } else {
            Ok(())
        },
    }
}

/// ST-25. Whether the keyring's copy of a key is deleted: only while the
/// passphrase's file is the store in use, only a copy that is the same, and
/// only while the file on the disk holds the key too.
pub closed spec fn spec_forget_in_keyring(store: SecretStore, held: Held, keys_file: bool) -> bool {
    store is Passphrase && held is Same && keys_file
}

/// ST-30. What becomes of a `keys.enc.old`. It is deleted where the place the
/// keys are in is known to hold all of them, and where that is the keyring only
/// once a week is over. Without a `keys.enc` it is put back where there are
/// accounts and the keyring is known not to hold their state key. Otherwise it
/// stays, so also where nothing is known.
pub closed spec fn spec_old_keys_file_step(
    old_file: bool,
    keys_file: bool,
    registry_exists: bool,
    state_key: Option<bool>,
    all_keys: bool,
    days: u64,
) -> OldFileStep {
    if !old_file {
        OldFileStep::Nothing
    } else if state_key == Some(true) {
        if all_keys && (keys_file || days >= OLD_KEYS_FILE_DAYS) {
            OldFileStep::Delete
        } else {
            OldFileStep::Nothing
        }
    } else if state_key == Some(false) && !keys_file && registry_exists {
        OldFileStep::PutBack
    } else {
        OldFileStep::Nothing
    }
}

/// ST-26. How many seconds the next try waits after `failures` wrong
/// passphrases in a row: none up to the third, one after the fourth, and from
/// there on twice the wait before it, but never more than 30.
pub closed spec fn spec_passphrase_wait_secs(failures: nat) -> nat
    decreases failures,
{
    if failures <= 3 {
        0
    } else if failures == 4 {
        1
    } else {
        let twice = 2 * spec_passphrase_wait_secs((failures - 1) as nat);
        if twice > 30 {
            30
        } else {
            twice
        }
    }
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
    /// instead, because no keyring store opens. The shell tells the user. It
    /// is not set where one opens and a `keys.enc` has the passphrase used all
    /// the same (ST-19).
    pub keyring_unavailable: bool,
}

/// What a start with [`SecretStore::Passphrase`] asks the user for (D392).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PassphraseStart {
    /// The root holds a `keys.enc`: ask for the passphrase that opens it, and
    /// never replace the file.
    AskExisting,
    /// The root holds neither a `keys.enc` nor a registry: ask for a new
    /// passphrase and make the file.
    AskNew,
    /// The root holds a registry and no `keys.enc`: its accounts are sealed
    /// under a key that no passphrase opens. Stop the start, say so, and
    /// create, move and change nothing in the root.
    Refuse,
}

/// What is wrong with a new passphrase (ST-22).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PassphraseRefusal {
    /// It has fewer than [`LEAST_PASSPHRASE_CHARS`] characters.
    TooShort,
    /// It is long enough, and the second entry is not the first.
    NotAlike,
}

/// What startup does about the installation's state key (D32).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum StateKeyAction {
    /// The key is in the store: use it, and create nothing.
    UseExisting,
    /// There is no key and no registry, as on a first start: create a key.
    CreateFresh,
    /// The OS keyring holds no key, but there is a registry that only the lost
    /// key opened: set the registry aside untouched, create a key, start a
    /// fresh registry, and tell the user.
    SetAsideRegistry,
    /// Another store has no key, but the root holds a registry. With the
    /// fixture store of a harness root, accounts were stored there before the
    /// harness file was, or the harness's key was deleted; with the passphrase
    /// store, the `keys.enc` that opened is damaged, since each holds a state
    /// key. Stop the start with an error, and create, move and change nothing
    /// in the root (ST-18).
    Refuse,
}

/// Where a session is written.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SessionPlace {
    /// In the entry of the store that [`choose_secret_store`] chose: the OS
    /// keyring's, or the fixture store's.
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

/// What others than the user's own side may do in a folder (ST-27, ST-28).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum OthersMay {
    /// Nothing.
    Nothing,
    /// Something, but not write, as far as the core was told: read, search or
    /// see what is there; or files made inside may come to be open to them.
    Read,
    /// Write, and so replace what kyubi reads.
    Write,
}

/// One access-control entry of a folder.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct FolderAce {
    /// Its type and whom it names.
    pub ace: Ace,
    /// Whether every file and folder made inside gets the entry too, at any
    /// depth.
    pub passes_on: bool,
    /// Whether the rights it names let anyone write, delete, or change the
    /// access or the owner, here or in what is made inside. The shell says so
    /// too where it cannot read which rights an entry names.
    pub lets_write: bool,
}

/// Whose a folder is.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FolderOwner {
    /// The user kyubi runs as.
    CurrentUser,
    /// The system: root, or SYSTEM and the Administrators group.
    System,
    /// Anyone else, or the shell could not tell.
    Other,
}

/// Why a folder is not used.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FolderRefusal {
    /// It is another user's.
    AnotherOwner,
    /// Others can still write to it after kyubi tried to mend it.
    OthersWrite,
}

/// What a start does with one of its folders (D633).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FolderStep {
    /// Use it.
    Open,
    /// Make it the user's alone, look at it again, and ask again.
    Mend,
    /// Use it, and have the log say that others can read it.
    OpenExposed,
    /// Use it as it is, and have the log say that its drive keeps no rights, so
    /// that whoever has the drive can read and change what is there.
    OpenUnprotected,
    /// Stop the start, and open nothing in it.
    Refuse(FolderRefusal),
}

/// Where the keys are to go (D634).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum KeyMove {
    /// From the keyring into a `keys.enc`.
    ToPassphrase,
    /// From the `keys.enc` into the keyring.
    ToKeyring,
}

/// What the keyring holds under a key's name, compared with the key in use.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Held {
    /// Nothing.
    Absent,
    /// The same key.
    Same,
    /// Another one; or something that the shell could not read, whose cause it
    /// then reports or tries again.
    Different,
}

/// Why the keys do not move (ST-29).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum KeyMoveRefusal {
    /// They are where they are to go.
    AlreadyThere,
    /// No keyring opens.
    NoKeyring,
    /// The keyring holds another state key under this installation's name, and
    /// other accounts may need that one.
    AnothersKeys,
    /// The keys are a harness root's, in the fixture store.
    FixtureStore,
}

/// What a start does with the `keys.enc.old` that a move to the keyring left
/// (D634).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum OldFileStep {
    /// Leave everything as it is.
    Nothing,
    /// Rename it to `keys.enc` again, and go on as a start that finds that one.
    PutBack,
    /// Delete it.
    Delete,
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
/// `privacy.at_rest.key_storage`, `keyring_opens` says whether a keyring store
/// can be opened, and `keys_file` whether the root holds a `keys.enc`.
///
/// ST-3: the store is `FixtureFile` exactly in a development build, under a
/// data-root override, with a harness file; a release build never gets it.
/// ST-19: otherwise it is `Passphrase` wherever the root holds a `keys.enc`,
/// whatever the setting and the keyring say. ST-4: otherwise it is `OsKeyring`
/// exactly when the setting asks for the keyring and one opens, and
/// `Passphrase` in every other case; `keyring_unavailable` is set exactly when
/// the passphrase is used, the setting asked for a keyring and none opens.
/// ST-10: the function has no precondition and never panics.
pub fn choose_secret_store(
    build: BuildKind,
    root: RootSource,
    harness_file: bool,
    setting: KeyStorage,
    keyring_opens: bool,
    keys_file: bool,
) -> (r: SecretStoreChoice)
    ensures
        r == spec_choose_secret_store(build, root, harness_file, setting, keyring_opens, keys_file),
        // ST-3. The fixture store only under the harness.
        r.store is FixtureFile <==> build is Development && !(root is PlatformDefaults)
            && harness_file,
        build is Release ==> !(r.store is FixtureFile),
        // ST-4, ST-19. The file, then the keyring, then the passphrase.
        r.store is OsKeyring <==> !(build is Development && !(root is PlatformDefaults)
            && harness_file) && !keys_file && setting is Keyring && keyring_opens,
        r.store is Passphrase <==> !(build is Development && !(root is PlatformDefaults)
            && harness_file) && (keys_file || setting is Passphrase || !keyring_opens),
        // ST-4. The notice, over the arguments.
        r.keyring_unavailable <==> !(build is Development && !(root is PlatformDefaults)
            && harness_file) && setting is Keyring && !keyring_opens,
{
    let development = matches!(build, BuildKind::Development);
    let overridden = !matches!(root, RootSource::PlatformDefaults);
    let wants_keyring = matches!(setting, KeyStorage::Keyring);
    if development && overridden && harness_file {
        SecretStoreChoice { store: SecretStore::FixtureFile, keyring_unavailable: false }
    } else if !keys_file && wants_keyring && keyring_opens {
        SecretStoreChoice { store: SecretStore::OsKeyring, keyring_unavailable: false }
    } else {
        SecretStoreChoice {
            store: SecretStore::Passphrase,
            keyring_unavailable: wants_keyring && !keyring_opens,
        }
    }
}

/// Decides what a start does when [`choose_secret_store`] answered
/// [`SecretStore::Passphrase`]. `keys_file` says whether the root holds a
/// `keys.enc`, and `registry_exists` whether it holds the account registry
/// (`accounts.enc`). The shell asks before it shows a window for a passphrase
/// and before it creates anything in the root. A file that is there and does
/// not read is there: only a root that is known to hold none may answer
/// `false`.
///
/// ST-20: with the file the answer is `AskExisting`, so a file that is there is
/// never replaced by a new one; without it `AskNew` when there is no registry,
/// and `Refuse` when there is one. ST-10: the function has no precondition and
/// never panics.
pub fn passphrase_start(keys_file: bool, registry_exists: bool) -> (r: PassphraseStart)
    ensures
        r == spec_passphrase_start(keys_file, registry_exists),
        r is AskExisting <==> keys_file,
        r is AskNew <==> !keys_file && !registry_exists,
        r is Refuse <==> !keys_file && registry_exists,
{
    if keys_file {
        PassphraseStart::AskExisting
    } else if registry_exists {
        PassphraseStart::Refuse
    } else {
        PassphraseStart::AskNew
    }
}

/// Decides whether Argon2id may run with the numbers in a `keys.enc`'s header:
/// `m_kib` its memory in KiB, `passes` and `lanes`. The shell asks before it
/// takes any memory, and treats a file whose numbers are refused as damaged:
/// it stops and changes nothing.
///
/// ST-21: exactly from 16 MiB to 1 GiB, from 1 to 16 passes and from 1 to 16
/// lanes. Argon2's own least memory, 8 KiB for each lane, follows. ST-10: the
/// function has no precondition and never panics.
pub fn kdf_params_acceptable(m_kib: u32, passes: u32, lanes: u32) -> (r: bool)
    ensures
        r == spec_kdf_params_acceptable(m_kib, passes, lanes),
        // ST-21. The memory in bytes, from 16 MiB to 1 GiB.
        r <==> 16 * 1024 * 1024 <= m_kib * 1024 <= 1024 * 1024 * 1024 && passes != 0 && passes < 17
            && lanes != 0 && lanes < 17,
        // What Argon2 asks for beside its ranges.
        r ==> m_kib >= 8 * lanes,
{
    let memory_fits = (LEAST_KDF_MEMORY_KIB..=MOST_KDF_MEMORY_KIB).contains(&m_kib);
    let passes_fit = (1..=MOST_KDF_PASSES_OR_LANES).contains(&passes);
    let lanes_fit = (1..=MOST_KDF_PASSES_OR_LANES).contains(&lanes);
    memory_fits && passes_fit && lanes_fit
}

/// Checks a new passphrase that the user typed twice. `chars` is the number of
/// characters (Unicode scalar values) of the first entry, each counted and none
/// trimmed, and `alike` says whether the second entry is the same text. The
/// passphrase itself stays with the shell.
///
/// ST-22: it is taken exactly when it has at least
/// [`LEAST_PASSPHRASE_CHARS`] characters and was typed alike. ST-10: the
/// function has no precondition and never panics.
///
/// # Errors
///
/// [`PassphraseRefusal::TooShort`] for fewer characters, alike or not; else
/// [`PassphraseRefusal::NotAlike`].
pub fn check_new_passphrase(chars: usize, alike: bool) -> (r: Result<(), PassphraseRefusal>)
    ensures
        r == spec_check_new_passphrase(chars, alike),
        r is Ok <==> chars >= 8 && alike,
        r == Err::<(), PassphraseRefusal>(PassphraseRefusal::TooShort) <==> chars < 8,
        r == Err::<(), PassphraseRefusal>(PassphraseRefusal::NotAlike) <==> chars >= 8 && !alike,
{
    if chars < LEAST_PASSPHRASE_CHARS {
        Err(PassphraseRefusal::TooShort)
    } else if !alike {
        Err(PassphraseRefusal::NotAlike)
    } else {
        Ok(())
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
/// and, with the OS keyring, `SetAsideRegistry` when there is one, so a fresh
/// key is never created while an existing registry is dropped silently: that
/// registry is set aside untouched and the user is told. ST-18: with the
/// fixture store and with the passphrase store it is `Refuse`: a missing key
/// there does not say that the key was lost, since the registry of a harness
/// root may be sealed under the OS keyring's and a `keys.enc` always holds a
/// state key, so nothing is created or moved. ST-10: the function has no
/// precondition and never panics.
pub fn state_key_action(store: SecretStore, key_present: bool, registry_exists: bool) -> (r:
    StateKeyAction)
    ensures
        r == spec_state_key_action(store, key_present, registry_exists),
        r is UseExisting <==> key_present,
        r is CreateFresh <==> !key_present && !registry_exists,
        r is SetAsideRegistry <==> !key_present && registry_exists && store is OsKeyring,
        // ST-18.
        r is Refuse <==> !key_present && registry_exists && (store is FixtureFile
            || store is Passphrase),
{
    if key_present {
        StateKeyAction::UseExisting
    } else if !registry_exists {
        StateKeyAction::CreateFresh
    } else if matches!(store, SecretStore::OsKeyring) {
        StateKeyAction::SetAsideRegistry
    } else {
        StateKeyAction::Refuse
    }
}

/// Decides where a session is written. `store` is the store
/// [`choose_secret_store`] chose, and `too_large` says whether that store has
/// refused the session as too large. The shell asks before it writes, with
/// `false`, and again after such a refusal, with `true`.
///
/// ST-9: the answer is `SealedFile` exactly when the store is the passphrase's
/// or refused the session, and `Keyring`, the store's own entry, otherwise. So
/// a session, which every refreshed token writes again, never goes to a
/// `keys.enc`, and the second question never leads back to the store. ST-10:
/// the function has no precondition and never panics.
pub fn session_place(store: SecretStore, too_large: bool) -> (r: SessionPlace)
    ensures
        r == spec_session_place(store, too_large),
        r is SealedFile <==> store is Passphrase || too_large,
        r is Keyring <==> (store is OsKeyring || store is FixtureFile) && !too_large,
{
    if matches!(store, SecretStore::Passphrase) || too_large {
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

/// Says what a folder's Unix mode lets others than its owner do. `mode` is the
/// mode as the operating system reports it (`st_mode`).
///
/// ST-27: `Write` exactly when the group's or everyone else's write bit is set;
/// `Nothing` exactly when [`mode_acceptable`] says yes; `Read` for every other
/// mode, one that lets others only search included. ST-10: the function has no
/// precondition and never panics.
pub fn mode_others(mode: u32) -> (r: OthersMay)
    ensures
        r == spec_mode_others(mode),
        // ST-27. Bit by bit.
        r is Write <==> mode & 0o020 != 0 || mode & 0o002 != 0,
        r is Nothing <==> mode & 0o077 == 0,
        r is Read <==> mode & 0o022 == 0 && mode & 0o055 != 0,
{
    proof {
        lemma_write_bits(mode);
    }
    if mode & 0o022 != 0 {
        OthersMay::Write
    } else if mode_acceptable(mode) {
        OthersMay::Nothing
    } else {
        OthersMay::Read
    }
}

/// Whether an entry may let somebody write who is not on the user's own side.
fn may_let_others_write(entry: FolderAce) -> (r: bool)
    ensures
        r == lets_others_write(entry),
{
    !matches!(entry.ace.kind, AceKind::Deny) && matches!(entry.ace.trustee, Trustee::Other)
        && entry.lets_write
}

/// Says what a folder's discretionary ACL lets others than the user, SYSTEM
/// and Administrators do, the Windows counterpart of [`mode_others`].
/// `protected` and `dacl_present` are as for [`acl_acceptable`], and `aces`
/// holds the entries, inherited ones among them.
///
/// ST-28: `Write` exactly when there is no DACL or an entry for anyone else,
/// that is not one that denies, lets them write; `Nothing` exactly when
/// [`acl_acceptable`] says yes and every entry passes on to new files; `Read`
/// otherwise. ST-10: the function has no precondition and never panics.
pub fn acl_others(protected: bool, dacl_present: bool, aces: &[FolderAce]) -> (r: OthersMay)
    ensures
        r == spec_acl_others(protected, dacl_present, aces@),
        // ST-28. Over the arguments.
        r is Write <==> !dacl_present || exists|i: int|
            0 <= i < aces@.len() && (#[trigger] aces@[i]).lets_write && aces@[i].ace.trustee
                == Trustee::Other && (aces@[i].ace.kind == AceKind::Allow || aces@[i].ace.kind
                == AceKind::Other),
        r is Nothing <==> dacl_present && protected && forall|i: int|
            0 <= i < aces@.len() ==> (#[trigger] aces@[i]).passes_on && aces@[i].ace.kind
                == AceKind::Allow && aces@[i].ace.trustee != Trustee::Other,
{
    if !dacl_present {
        return OthersMay::Write;
    }
    let mut closed = protected;
    let mut at: usize = 0;
    while at < aces.len()
        invariant
            at <= aces@.len(),
            dacl_present,
            forall|k: int| 0 <= k < at ==> !lets_others_write(#[trigger] aces@[k]),
            closed <==> protected && forall|k: int|
                0 <= k < at ==> (#[trigger] aces@[k]).passes_on && owner_entry(aces@[k].ace),
        decreases aces@.len() - at,
    {
        let entry = aces[at];
        if may_let_others_write(entry) {
            return OthersMay::Write;
        }
        if !entry.passes_on || !is_owner_entry(entry.ace) {
            closed = false;
        }
        at += 1;
    }
    proof {
        lemma_acl_by_entry(protected, dacl_present, aces@);
    }
    if closed {
        OthersMay::Nothing
    } else {
        OthersMay::Read
    }
}

/// Decides what a start does with `<config>`, `<data>` or `<cache>`, before it
/// opens anything in it. `owner` is whose the folder is, `others` what
/// [`mode_others`] or [`acl_others`] says of it as it is now, `keeps_rights`
/// whether its volume keeps owners and rights at all, and `mended` whether this
/// start has already tried to make it the user's alone, whether that worked or
/// not. `keeps_rights` is `false` only where the shell knows it: a question
/// that failed is `true`. After [`FolderStep::Mend`] the shell looks at all
/// four anew, and asks again.
///
/// ST-23: a folder on a volume that keeps no rights is used at once, whatever
/// is said of its owner and of others. Elsewhere another user's folder is
/// refused at once, and never mended. One that lets others do nothing is
/// opened. Any other is mended, once; after that one that others can only read
/// is used and reported, and one that they can write to is refused. ST-10: the
/// function has no precondition and never panics.
pub fn folder_step(owner: FolderOwner, others: OthersMay, keeps_rights: bool, mended: bool) -> (r:
    FolderStep)
    ensures
        r == spec_folder_step(owner, others, keeps_rights, mended),
        // ST-23. Each answer, over the arguments.
        r == FolderStep::OpenUnprotected <==> !keeps_rights,
        r == FolderStep::Refuse(FolderRefusal::AnotherOwner) <==> keeps_rights && owner
            == FolderOwner::Other,
        r == FolderStep::Open <==> keeps_rights && owner != FolderOwner::Other && others
            == OthersMay::Nothing,
        r == FolderStep::Mend <==> keeps_rights && owner != FolderOwner::Other && others
            != OthersMay::Nothing && !mended,
        r == FolderStep::OpenExposed <==> keeps_rights && owner != FolderOwner::Other && others
            == OthersMay::Read && mended,
        r == FolderStep::Refuse(FolderRefusal::OthersWrite) <==> keeps_rights && owner
            != FolderOwner::Other && others == OthersMay::Write && mended,
{
    if !keeps_rights {
        return FolderStep::OpenUnprotected;
    }
    if matches!(owner, FolderOwner::Other) {
        return FolderStep::Refuse(FolderRefusal::AnotherOwner);
    }
    match others {
        OthersMay::Nothing => FolderStep::Open,
        OthersMay::Read => if mended {
            FolderStep::OpenExposed
        } else {
            FolderStep::Mend
        },
        OthersMay::Write => if mended {
            FolderStep::Refuse(FolderRefusal::OthersWrite)
        } else {
            FolderStep::Mend
        },
    }
}

/// Decides which storage a start goes by: what the shell passes to
/// [`choose_secret_store`] as the setting. `setting` is the resolved
/// `privacy.at_rest.key_storage`, `registry_exists` says whether the root holds
/// the account registry, and `keys_file` whether it holds a `keys.enc`; what is
/// said of the two at [`passphrase_start`] holds here.
///
/// ST-24: an installation that has a registry and no `keys.enc` has its keys in
/// the keyring, so the answer is `Keyring` whatever the setting says. Everywhere
/// else it is the setting: without either file it is what a new installation
/// begins with, and beside a `keys.enc` the file decides anyway (ST-19). ST-10:
/// the function has no precondition and never panics.
pub fn key_storage_at_start(setting: KeyStorage, registry_exists: bool, keys_file: bool) -> (r:
    KeyStorage)
    ensures
        r == spec_key_storage_at_start(setting, registry_exists, keys_file),
        // ST-24. Over the arguments.
        r == KeyStorage::Keyring <==> setting == KeyStorage::Keyring || (registry_exists
            && !keys_file),
        r == KeyStorage::Passphrase <==> setting == KeyStorage::Passphrase && (!registry_exists
            || keys_file),
{
    if registry_exists && !keys_file {
        KeyStorage::Keyring
    } else {
        setting
    }
}

/// Decides whether the installation's keys may move to the other store. `store`
/// is the store in use, `to` where they are to go, `keyring_opens` whether a
/// keyring store opens now, and `keyring_state_key` what it holds under the
/// state key's name. The last two are read for a move to the keyring alone.
///
/// ST-29: a move to a passphrase is admitted exactly from the keyring; one to
/// the keyring exactly from the passphrase, where a keyring opens that holds no
/// state key or the same one. ST-10: the function has no precondition and never
/// panics.
///
/// # Errors
///
/// [`KeyMoveRefusal::FixtureStore`] in a harness root;
/// [`KeyMoveRefusal::AlreadyThere`] for a move to the store in use;
/// [`KeyMoveRefusal::NoKeyring`] where none opens; and
/// [`KeyMoveRefusal::AnothersKeys`] where it holds another state key.
pub fn key_move_admitted(
    store: SecretStore,
    to: KeyMove,
    keyring_opens: bool,
    keyring_state_key: Held,
) -> (r: Result<(), KeyMoveRefusal>)
    ensures
        r == spec_key_move_admitted(store, to, keyring_opens, keyring_state_key),
        // ST-29. When it is admitted, and each refusal.
        r is Ok <==> {
            ||| store == SecretStore::OsKeyring && to == KeyMove::ToPassphrase
            ||| store == SecretStore::Passphrase && to == KeyMove::ToKeyring && keyring_opens && (
            keyring_state_key == Held::Absent || keyring_state_key == Held::Same)
        },
        r == Err::<(), KeyMoveRefusal>(KeyMoveRefusal::FixtureStore) <==> store
            == SecretStore::FixtureFile,
        r == Err::<(), KeyMoveRefusal>(KeyMoveRefusal::AlreadyThere) <==> {
            ||| store == SecretStore::OsKeyring && to == KeyMove::ToKeyring
            ||| store == SecretStore::Passphrase && to == KeyMove::ToPassphrase
        },
        r == Err::<(), KeyMoveRefusal>(KeyMoveRefusal::NoKeyring) <==> store
            == SecretStore::Passphrase && to == KeyMove::ToKeyring && !keyring_opens,
        r == Err::<(), KeyMoveRefusal>(KeyMoveRefusal::AnothersKeys) <==> store
            == SecretStore::Passphrase && to == KeyMove::ToKeyring && keyring_opens
            && keyring_state_key == Held::Different,
{
    match (store, to) {
        (SecretStore::FixtureFile, _) => Err(KeyMoveRefusal::FixtureStore),
        (SecretStore::OsKeyring, KeyMove::ToPassphrase) => Ok(()),
        (SecretStore::OsKeyring, KeyMove::ToKeyring)
        | (SecretStore::Passphrase, KeyMove::ToPassphrase) => Err(KeyMoveRefusal::AlreadyThere),
        (SecretStore::Passphrase, KeyMove::ToKeyring) => if !keyring_opens {
            Err(KeyMoveRefusal::NoKeyring)
        } else if matches!(keyring_state_key, Held::Different) {
            Err(KeyMoveRefusal::AnothersKeys)
        } else {
            Ok(())
        },
    }
}

/// Decides whether the keyring's copy of one key is deleted, once a passphrase
/// has opened the `keys.enc` that the keys moved to. `store` is the store in
/// use, `held` what the keyring holds under the key's name compared with the key
/// in use, and `keys_file` whether the `keys.enc` on the disk opens at this
/// moment and holds this same key. The shell asks for each key by itself, the
/// state key and each account's alike, and reads the file anew for it: what it
/// read at the start does not say that the file is still there.
///
/// ST-25: exactly where the store in use is the passphrase's, the copy is the
/// same and the file holds the key. So nothing is deleted while the keyring is
/// the store in use, nor a key that differs; and once a move back to the
/// keyring has renamed the file, no key is deleted at all, although the
/// passphrase's store is in use until kyubi starts again. ST-10: the function
/// has no precondition and never panics.
pub fn forget_in_keyring(store: SecretStore, held: Held, keys_file: bool) -> (r: bool)
    ensures
        r == spec_forget_in_keyring(store, held, keys_file),
        // ST-25. When it is kept.
        !r <==> {
            ||| store == SecretStore::OsKeyring
            ||| store == SecretStore::FixtureFile
            ||| held == Held::Absent
            ||| held == Held::Different
            ||| !keys_file
        },
{
    matches!(store, SecretStore::Passphrase) && matches!(held, Held::Same) && keys_file
}

/// Decides what a start does with a `keys.enc.old`, the key file that a move to
/// the keyring renamed. `old_file` says whether the root holds one, `keys_file`
/// and `registry_exists` whether it holds a `keys.enc` and the account registry.
/// `state_key` says whether the place the keys are in, the `keys.enc` where
/// there is one and the keyring otherwise, holds the key that opens the
/// registry, `None` where that is not known: before the passphrase is typed,
/// where no keyring opens, or where something could not be read; without a
/// registry it says whether there is a state key at all. `all_keys` says
/// whether it holds a key for each account of the registry as well, `false`
/// where that is not known, and `days` how many whole days ago the file was
/// renamed. The shell asks at every start
/// but a harness root's, before it chooses the store, which it then chooses from
/// what the root holds once the answer was carried out; and again, at every
/// start, once a passphrase has opened the `keys.enc`. Where a keyring opens and
/// gives no answer, the shell stops the start: this function only leaves the file
/// alone, and what becomes of the registry then is not its to say.
///
/// ST-30: the file is put back exactly where there is no `keys.enc`, there are
/// accounts, and the keyring is known not to hold their state key. One start in
/// which the keyring does not open changes nothing: accounts that were added
/// since the move have their keys in the keyring alone. The file is deleted
/// exactly where the place the keys are in holds the state key and every
/// account's, and that place is a `keys.enc` or a week is over. ST-10: the
/// function has no precondition and never panics.
#[expect(clippy::fn_params_excessive_bools, reason = "four independent facts of the disk")]
pub fn old_keys_file_step(
    old_file: bool,
    keys_file: bool,
    registry_exists: bool,
    state_key: Option<bool>,
    all_keys: bool,
    days: u64,
) -> (r: OldFileStep)
    ensures
        r == spec_old_keys_file_step(
            old_file,
            keys_file,
            registry_exists,
            state_key,
            all_keys,
            days,
        ),
        // ST-30. Each answer, over the arguments.
        r == OldFileStep::PutBack <==> old_file && !keys_file && registry_exists && state_key
            == Some(false),
        r == OldFileStep::Delete <==> old_file && state_key == Some(true) && all_keys && (keys_file
            || days >= 7),
        r == OldFileStep::Nothing <==> {
            ||| !old_file
            ||| state_key is None
            ||| state_key == Some(true) && (!all_keys || !keys_file && days < 7)
            ||| state_key == Some(false) && (keys_file || !registry_exists)
        },
{
    if !old_file {
        return OldFileStep::Nothing;
    }
    match state_key {
        Some(true) => if all_keys && (keys_file || days >= OLD_KEYS_FILE_DAYS) {
            OldFileStep::Delete
        } else {
            OldFileStep::Nothing
        },
        Some(false) => if !keys_file && registry_exists {
            OldFileStep::PutBack
        } else {
            OldFileStep::Nothing
        },
        None => OldFileStep::Nothing,
    }
}

/// How many seconds the passphrase window waits before it takes another try,
/// after `failures` wrong ones in a row. The shell counts from 0 at each start
/// and stops at `u32::MAX`.
///
/// ST-26: none for up to three, then 1, 2, 4, 8 and 16 seconds, and 30 from the
/// ninth on. ST-10: the function has no precondition and never panics.
pub fn passphrase_wait_secs(failures: u32) -> (r: u32)
    ensures
        r == spec_passphrase_wait_secs(failures as nat),
        // ST-26. In values.
        failures <= 3 ==> r == 0,
        failures == 4 ==> r == 1,
        failures == 5 ==> r == 2,
        failures == 6 ==> r == 4,
        failures == 7 ==> r == 8,
        failures == 8 ==> r == 16,
        failures >= 9 ==> r == 30,
{
    proof {
        lemma_waits_in_values(failures as nat);
    }
    match failures {
        0..=3 => 0,
        4 => 1,
        5 => 2,
        6 => 4,
        7 => 8,
        8 => 16,
        _ => 30,
    }
}

/// The two write bits and the four others among the six bits of the group and of
/// everyone else.
proof fn lemma_write_bits(mode: u32)
    ensures
        mode & 0o022 != 0 <==> mode & 0o020 != 0 || mode & 0o002 != 0,
        mode & 0o077 == 0 <==> mode & 0o022 == 0 && mode & 0o055 == 0,
        (mode & 0o077) & 0o022 == mode & 0o022,
{
    assert(mode & 0o022 != 0 <==> mode & 0o020 != 0 || mode & 0o002 != 0) by (bit_vector);
    assert(mode & 0o077 == 0 <==> mode & 0o022 == 0 && mode & 0o055 == 0) by (bit_vector);
    assert((mode & 0o077) & 0o022 == mode & 0o022) by (bit_vector);
}

/// [`spec_acl_others`] over the entries themselves instead of the list of what
/// each names.
proof fn lemma_acl_by_entry(protected: bool, dacl_present: bool, entries: Seq<FolderAce>)
    ensures
        spec_acl_others(protected, dacl_present, entries) == OthersMay::Write <==> !dacl_present
            || exists|i: int| 0 <= i < entries.len() && lets_others_write(#[trigger] entries[i]),
        spec_acl_others(protected, dacl_present, entries) == OthersMay::Nothing <==> dacl_present
            && protected && forall|i: int|
            0 <= i < entries.len() ==> (#[trigger] entries[i]).passes_on && owner_entry(
                entries[i].ace,
            ),
{
    let named = entries.map_values(|entry: FolderAce| entry.ace);
    assert(forall|i: int|
        0 <= i < entries.len() ==> #[trigger] named[i] == (#[trigger] entries[i]).ace);
    if spec_acl_acceptable(protected, dacl_present, named) {
        assert forall|i: int| 0 <= i < entries.len() implies owner_entry(
            (#[trigger] entries[i]).ace,
        ) by {
            assert(owner_entry(named[i]));
        }
    }
}

/// The waits of ST-26 in values, unfolded once a failure; from the ninth on,
/// twice 30 is above 30 again.
proof fn lemma_waits_in_values(failures: nat)
    ensures
        failures <= 3 ==> spec_passphrase_wait_secs(failures) == 0,
        failures == 4 ==> spec_passphrase_wait_secs(failures) == 1,
        failures == 5 ==> spec_passphrase_wait_secs(failures) == 2,
        failures == 6 ==> spec_passphrase_wait_secs(failures) == 4,
        failures == 7 ==> spec_passphrase_wait_secs(failures) == 8,
        failures == 8 ==> spec_passphrase_wait_secs(failures) == 16,
        failures >= 9 ==> spec_passphrase_wait_secs(failures) == 30,
    decreases failures,
{
    if failures > 4 {
        lemma_waits_in_values((failures - 1) as nat);
    }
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
    keys_file: bool,
)
    ensures
        ({
            let choice = spec_choose_secret_store(
                build,
                root,
                harness_file,
                setting,
                keyring_opens,
                keys_file,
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

/// ST-4. The keyring, then the passphrase: outside the harness, and in a root
/// without a `keys.enc`, the store is the OS keyring exactly when the setting
/// asks for the keyring and a keyring store opens, and the passphrase
/// otherwise. The notice is set exactly when the passphrase is used, the
/// setting asked for a keyring and none opens.
pub proof fn lemma_st4_keyring_then_passphrase(
    build: BuildKind,
    root: RootSource,
    harness_file: bool,
    setting: KeyStorage,
    keyring_opens: bool,
    keys_file: bool,
)
    ensures
        ({
            let choice = spec_choose_secret_store(
                build,
                root,
                harness_file,
                setting,
                keyring_opens,
                keys_file,
            );
            let harness = build is Development && !(root is PlatformDefaults) && harness_file;
            &&& choice.store is OsKeyring <==> !harness && !keys_file && setting is Keyring
                && keyring_opens
            &&& choice.store is Passphrase <==> !harness && (keys_file || !(setting is Keyring
                && keyring_opens))
            &&& choice.keyring_unavailable <==> choice.store is Passphrase && setting is Keyring
                && !keyring_opens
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
    keys_file: bool,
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
            keys_file,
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
/// user is told. Nothing is set aside in any other case, and nothing but where
/// the OS keyring is the store.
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
            &&& sets_registry_aside(action) ==> !key_present && registry_exists && store
                == SecretStore::OsKeyring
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

/// ST-18. A harness file moves no registry (D26). Whatever the setting, the
/// keyring and a `keys.enc` say, a start in a harness root never sets a
/// registry aside: it creates a key only in a root without a registry, uses the
/// fixture store's key where there is one, and is refused where there is a
/// registry and no key. The same root without the harness file, under the
/// keyring's key, opens its registry as before.
pub proof fn lemma_st18_a_harness_file_moves_no_registry(
    root: RootSource,
    setting: KeyStorage,
    keyring_opens: bool,
    keys_file: bool,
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
                keys_file,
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

/// ST-18. Nor does a passphrase (D392). For any start, a registry is set aside
/// exactly where the OS keyring was asked for and opened, held no state key,
/// and neither a harness file nor a `keys.enc` had the start use another
/// store. So a start with a `keys.enc` that opened and holds no state key is
/// refused beside a registry, whatever the setting and the keyring say.
pub proof fn lemma_st18_only_an_open_keyring_moves_a_registry(
    build: BuildKind,
    root: RootSource,
    harness_file: bool,
    setting: KeyStorage,
    keyring_opens: bool,
    keys_file: bool,
    key_present: bool,
    registry_exists: bool,
)
    ensures
        ({
            let store = spec_choose_secret_store(
                build,
                root,
                harness_file,
                setting,
                keyring_opens,
                keys_file,
            ).store;
            let action = spec_state_key_action(store, key_present, registry_exists);
            &&& sets_registry_aside(action) <==> setting is Keyring && keyring_opens && !key_present
                && registry_exists && !keys_file && !(build is Development && !(
            root is PlatformDefaults) && harness_file)
            &&& keys_file && registry_exists && !key_present ==> action is Refuse
        }),
        spec_state_key_action(SecretStore::Passphrase, false, true) is Refuse,
        spec_state_key_action(SecretStore::Passphrase, false, false) is CreateFresh,
        spec_state_key_action(SecretStore::Passphrase, true, true) is UseExisting,
        spec_state_key_action(SecretStore::Passphrase, true, false) is UseExisting,
{
}

/// ST-19. Once there is a `keys.enc`, it is used. Two starts of one build in
/// one root, outside a harness root, that both find the file choose the same
/// store, the passphrase, whatever became of the setting and of the keyring in
/// between; so a keyring installed later is never read in place of the file.
/// Below, the four starts of a root without a harness file that D392 names.
pub proof fn lemma_st19_a_keys_file_is_used_whatever_opens(
    build: BuildKind,
    root: RootSource,
    harness_file: bool,
    setting: KeyStorage,
    keyring_opens: bool,
    later_setting: KeyStorage,
    later_keyring_opens: bool,
)
    requires
        build is Release || root is PlatformDefaults || !harness_file,
    ensures
        ({
            let first = spec_choose_secret_store(
                build,
                root,
                harness_file,
                setting,
                keyring_opens,
                true,
            );
            let later = spec_choose_secret_store(
                build,
                root,
                harness_file,
                later_setting,
                later_keyring_opens,
                true,
            );
            &&& first.store == later.store
            &&& first.store == SecretStore::Passphrase
        }),
        // A keyring opens beside the file: the file, and nothing to tell.
        spec_choose_secret_store(build, root, false, KeyStorage::Keyring, true, true) == (
        SecretStoreChoice { store: SecretStore::Passphrase, keyring_unavailable: false }),
        // The start that made the file, and each one after it.
        spec_choose_secret_store(build, root, false, KeyStorage::Keyring, false, false) == (
        SecretStoreChoice { store: SecretStore::Passphrase, keyring_unavailable: true }),
        spec_choose_secret_store(build, root, false, KeyStorage::Keyring, false, true) == (
        SecretStoreChoice { store: SecretStore::Passphrase, keyring_unavailable: true }),
        // No file: the keyring as before.
        spec_choose_secret_store(build, root, false, KeyStorage::Keyring, true, false) == (
        SecretStoreChoice { store: SecretStore::OsKeyring, keyring_unavailable: false }),
{
}

/// ST-20. Accounts sealed under the keyring are never given up for a
/// passphrase. Outside a harness root, a start that finds no `keys.enc` and
/// a registry either uses the keyring or is refused, whatever the setting
/// says. A new passphrase is asked for only where the state key's own rule
/// (ST-8) then makes a key beside no registry, so asking for one never sets
/// accounts aside; and the file that is there is asked for, not replaced.
pub proof fn lemma_st20_accounts_are_never_given_up_for_a_passphrase(
    build: BuildKind,
    root: RootSource,
    harness_file: bool,
    setting: KeyStorage,
    keyring_opens: bool,
    keys_file: bool,
    registry_exists: bool,
)
    requires
        build is Release || root is PlatformDefaults || !harness_file,
    ensures
        ({
            let store = spec_choose_secret_store(
                build,
                root,
                harness_file,
                setting,
                keyring_opens,
                keys_file,
            ).store;
            let start = spec_passphrase_start(keys_file, registry_exists);
            &&& registry_exists && !keys_file ==> store is OsKeyring || start is Refuse
            &&& start is AskNew ==> spec_state_key_action(
                SecretStore::Passphrase,
                false,
                registry_exists,
            ) is CreateFresh
            &&& start is AskExisting ==> store is Passphrase
        }),
        spec_passphrase_start(true, true) is AskExisting,
        spec_passphrase_start(true, false) is AskExisting,
        spec_passphrase_start(false, false) is AskNew,
        spec_passphrase_start(false, true) is Refuse,
{
}

/// ST-21. The bounds of Argon2id's numbers in values: the numbers kyubi
/// writes (64 MiB, 3 passes, 4 lanes) are read back, each bound is inside, and
/// the first number past each is not.
pub proof fn lemma_st21_kdf_bounds_in_values()
    ensures
        spec_kdf_params_acceptable(65_536, 3, 4),
        spec_kdf_params_acceptable(16_384, 1, 1),
        spec_kdf_params_acceptable(16_384, 1, 16),
        spec_kdf_params_acceptable(1_048_576, 16, 16),
        !spec_kdf_params_acceptable(16_383, 3, 4),
        !spec_kdf_params_acceptable(1_048_577, 3, 4),
        !spec_kdf_params_acceptable(u32::MAX, 3, 4),
        !spec_kdf_params_acceptable(0, 3, 4),
        !spec_kdf_params_acceptable(65_536, 0, 4),
        !spec_kdf_params_acceptable(65_536, 17, 4),
        !spec_kdf_params_acceptable(65_536, 3, 0),
        !spec_kdf_params_acceptable(65_536, 3, 17),
        // What a file in MiB or in bytes instead of KiB would hold.
        !spec_kdf_params_acceptable(64, 3, 4),
        !spec_kdf_params_acceptable(67_108_864, 3, 4),
{
}

/// ST-22. The check of a new passphrase in values, the reason for one that is
/// wrong in both ways among them; and a relation: another character never
/// turns a passphrase that was taken into one that is refused.
pub proof fn lemma_st22_new_passphrase_in_values(chars: usize, more: usize)
    ensures
        spec_check_new_passphrase(8, true) == Ok::<(), PassphraseRefusal>(()),
        spec_check_new_passphrase(7, true) == Err::<(), PassphraseRefusal>(
            PassphraseRefusal::TooShort,
        ),
        spec_check_new_passphrase(0, true) == Err::<(), PassphraseRefusal>(
            PassphraseRefusal::TooShort,
        ),
        spec_check_new_passphrase(7, false) == Err::<(), PassphraseRefusal>(
            PassphraseRefusal::TooShort,
        ),
        spec_check_new_passphrase(8, false) == Err::<(), PassphraseRefusal>(
            PassphraseRefusal::NotAlike,
        ),
        more >= chars && spec_check_new_passphrase(chars, true) is Ok ==> spec_check_new_passphrase(
            more,
            true,
        ) is Ok,
{
}

/// ST-9. The session's place in values, for each store before and after a
/// refusal; and a relation: a store that refused a session as too large is
/// never asked to take it again, and a session is never written to the store
/// that a root with a `keys.enc` uses (D392), whatever the setting and the
/// keyring say.
pub proof fn lemma_st9_no_session_in_a_keys_file(
    store: SecretStore,
    root: RootSource,
    setting: KeyStorage,
    keyring_opens: bool,
    too_large: bool,
)
    ensures
        spec_session_place(SecretStore::OsKeyring, false) == SessionPlace::Keyring,
        spec_session_place(SecretStore::OsKeyring, true) == SessionPlace::SealedFile,
        spec_session_place(SecretStore::FixtureFile, false) == SessionPlace::Keyring,
        spec_session_place(SecretStore::FixtureFile, true) == SessionPlace::SealedFile,
        spec_session_place(SecretStore::Passphrase, false) == SessionPlace::SealedFile,
        spec_session_place(SecretStore::Passphrase, true) == SessionPlace::SealedFile,
        spec_session_place(store, true) != SessionPlace::Keyring,
        spec_session_place(
            spec_choose_secret_store(
                BuildKind::Release,
                root,
                true,
                setting,
                keyring_opens,
                true,
            ).store,
            too_large,
        ) != SessionPlace::Keyring,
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

/// ST-23. The two looks a start can take at one folder. Whatever is seen, the
/// second never asks for another mend. A folder that is used on a volume that
/// keeps rights, after either look, was the user's or the system's when it was
/// looked at last, and others could not write to it; and that no rights are
/// kept is always said, and never of a volume that keeps them. The volume is
/// looked at anew too, since on Unix only the mending shows that it keeps none.
pub proof fn lemma_st23_at_most_one_mend(
    owner: FolderOwner,
    others: OthersMay,
    keeps_rights: bool,
    owner_after: FolderOwner,
    others_after: OthersMay,
    keeps_rights_after: bool,
)
    ensures
        ({
            let first = spec_folder_step(owner, others, keeps_rights, false);
            let second = spec_folder_step(owner_after, others_after, keeps_rights_after, true);
            &&& second != FolderStep::Mend
            &&& first != FolderStep::OpenExposed
            &&& first == FolderStep::Mend ==> keeps_rights
            &&& first == FolderStep::Open ==> owner != FolderOwner::Other && others
                == OthersMay::Nothing
            &&& second == FolderStep::Open || second == FolderStep::OpenExposed ==> owner_after
                != FolderOwner::Other && others_after != OthersMay::Write
            &&& first == FolderStep::OpenUnprotected <==> !keeps_rights
            &&& second == FolderStep::OpenUnprotected <==> !keeps_rights_after
        }),
{
}

/// ST-23. D633's folders in values, from the mode on: one made with the
/// system's defaults, which mending closes; one that it does not close; one
/// that anyone can still write to; one of the system's; and one of another
/// user, closed as it is. Then a stick that keeps no rights: found out by
/// mending, as on Unix, and known at the first look, as on Windows, where it
/// seems to be another's and open to all; and one that looks closed.
pub proof fn lemma_st23_folders_in_values()
    ensures
        spec_folder_step(FolderOwner::CurrentUser, spec_mode_others(0o755), true, false)
            == FolderStep::Mend,
        spec_folder_step(FolderOwner::CurrentUser, spec_mode_others(0o700), true, true)
            == FolderStep::Open,
        spec_folder_step(FolderOwner::CurrentUser, spec_mode_others(0o700), true, false)
            == FolderStep::Open,
        spec_folder_step(FolderOwner::CurrentUser, spec_mode_others(0o755), true, true)
            == FolderStep::OpenExposed,
        spec_folder_step(FolderOwner::CurrentUser, spec_mode_others(0o777), true, false)
            == FolderStep::Mend,
        spec_folder_step(FolderOwner::CurrentUser, spec_mode_others(0o777), true, true)
            == FolderStep::Refuse(FolderRefusal::OthersWrite),
        spec_folder_step(FolderOwner::System, spec_mode_others(0o755), true, true)
            == FolderStep::OpenExposed,
        spec_folder_step(FolderOwner::System, spec_mode_others(0o775), true, true)
            == FolderStep::Refuse(FolderRefusal::OthersWrite),
        spec_folder_step(FolderOwner::Other, spec_mode_others(0o700), true, false)
            == FolderStep::Refuse(FolderRefusal::AnotherOwner),
        spec_folder_step(FolderOwner::Other, spec_mode_others(0o777), true, true)
            == FolderStep::Refuse(FolderRefusal::AnotherOwner),
        // A stick.
        spec_folder_step(FolderOwner::CurrentUser, spec_mode_others(0o777), false, true)
            == FolderStep::OpenUnprotected,
        spec_folder_step(FolderOwner::Other, spec_mode_others(0o777), false, false)
            == FolderStep::OpenUnprotected,
        spec_folder_step(FolderOwner::CurrentUser, spec_mode_others(0o700), false, false)
            == FolderStep::OpenUnprotected,
{
    lemma_st27_modes_in_values(0);
    assert(0o777u32 & 0o022u32 != 0) by (bit_vector);
}

/// ST-24. The setting shuts nobody out. Over every start: where a keyring
/// opens, the passphrase is never refused for want of a `keys.enc`; an
/// installation with a registry uses the same store whatever the setting says;
/// and only one with neither file, outside a harness root, begins with what the
/// setting asks for. Where no keyring opens, a registry without the file is
/// still refused (D392), and the notice says why.
pub proof fn lemma_st24_no_setting_shuts_anyone_out(
    build: BuildKind,
    root: RootSource,
    harness_file: bool,
    setting: KeyStorage,
    other: KeyStorage,
    keyring_opens: bool,
    registry_exists: bool,
    keys_file: bool,
)
    ensures
        ({
            let choice = spec_choose_secret_store(
                build,
                root,
                harness_file,
                spec_key_storage_at_start(setting, registry_exists, keys_file),
                keyring_opens,
                keys_file,
            );
            let with_other = spec_choose_secret_store(
                build,
                root,
                harness_file,
                spec_key_storage_at_start(other, registry_exists, keys_file),
                keyring_opens,
                keys_file,
            );
            let refused = choice.store is Passphrase && spec_passphrase_start(
                keys_file,
                registry_exists,
            ) is Refuse;
            &&& keyring_opens ==> !refused
            &&& refused ==> choice.keyring_unavailable
            &&& registry_exists ==> choice.store == with_other.store
            &&& !registry_exists && !keys_file && !(choice.store is FixtureFile) && keyring_opens
                ==> (choice.store == SecretStore::Passphrase <==> setting == KeyStorage::Passphrase)
        }),
        spec_key_storage_at_start(KeyStorage::Passphrase, true, false) == KeyStorage::Keyring,
        spec_key_storage_at_start(KeyStorage::Passphrase, true, true) == KeyStorage::Passphrase,
        spec_key_storage_at_start(KeyStorage::Passphrase, false, false) == KeyStorage::Passphrase,
        spec_key_storage_at_start(KeyStorage::Passphrase, false, true) == KeyStorage::Passphrase,
        spec_key_storage_at_start(KeyStorage::Keyring, true, false) == KeyStorage::Keyring,
        spec_key_storage_at_start(KeyStorage::Keyring, false, false) == KeyStorage::Keyring,
{
}

/// ST-25. What is deleted from the keyring is not read there again. Over every
/// start, and whatever the file is found to be when a key is asked about: where
/// a key is deleted, no later start of the same build in the same root that
/// finds a `keys.enc` uses the keyring, whatever became of the setting and the
/// keyring; and a start that uses the keyring deletes nothing in it. Below,
/// each case in values.
pub proof fn lemma_st25_nothing_in_use_is_forgotten(
    build: BuildKind,
    root: RootSource,
    harness_file: bool,
    setting: KeyStorage,
    keyring_opens: bool,
    found_keys_file: bool,
    later_setting: KeyStorage,
    later_opens: bool,
    held: Held,
    keys_file: bool,
)
    ensures
        ({
            let store = spec_choose_secret_store(
                build,
                root,
                harness_file,
                setting,
                keyring_opens,
                found_keys_file,
            ).store;
            let later = spec_choose_secret_store(
                build,
                root,
                harness_file,
                later_setting,
                later_opens,
                true,
            ).store;
            &&& spec_forget_in_keyring(store, held, keys_file) ==> later == SecretStore::Passphrase
            &&& store == SecretStore::OsKeyring ==> !spec_forget_in_keyring(store, held, keys_file)
        }),
        // The one case in which a key goes.
        spec_forget_in_keyring(SecretStore::Passphrase, Held::Same, true),
        // The file gone, another key, no key, and the keyring in use.
        !spec_forget_in_keyring(SecretStore::Passphrase, Held::Same, false),
        !spec_forget_in_keyring(SecretStore::Passphrase, Held::Different, keys_file),
        !spec_forget_in_keyring(SecretStore::Passphrase, Held::Absent, keys_file),
        !spec_forget_in_keyring(SecretStore::OsKeyring, Held::Same, keys_file),
        !spec_forget_in_keyring(SecretStore::FixtureFile, Held::Same, keys_file),
{
}

/// ST-25. After a move back. Where a move to the keyring was admitted, so that
/// every key is the same there and the passphrase's store is still the one in
/// use, and the file was then renamed, nothing is deleted from the keyring,
/// whichever key is asked about and whatever the keyring holds under its name.
pub proof fn lemma_st25_a_move_back_forgets_nothing(
    store: SecretStore,
    keyring_opens: bool,
    keyring_state_key: Held,
    held: Held,
)
    requires
        spec_key_move_admitted(store, KeyMove::ToKeyring, keyring_opens, keyring_state_key) is Ok,
    ensures
        store == SecretStore::Passphrase,
        !spec_forget_in_keyring(store, held, false),
{
}

/// ST-30. An old key file keeps the accounts. Over every start that finds one
/// beside a registry, before a passphrase is typed and once the answer was
/// carried out: the store is chosen from what the root holds then (ST-3, ST-4,
/// ST-19, ST-24). Where the keyring says whether it holds the state key, or
/// there is a `keys.enc`, the start is not refused for want of a `keys.enc`
/// (ST-20), and the registry is not set aside (ST-8), whatever the setting says
/// and however old the file is. Where the keyring says nothing and there is no
/// `keys.enc`, nothing is changed, and a start without a keyring is refused, so
/// that the next one finds everything as it was. A keyring that opens and gives
/// no answer is not covered: the shell stops there. A file that was put back is
/// asked its passphrase, and asking again finds nothing to do. `key_in_file` is
/// what the store that is no keyring says of the state key.
pub proof fn lemma_st30_an_old_file_keeps_the_accounts(
    build: BuildKind,
    root: RootSource,
    harness_file: bool,
    setting: KeyStorage,
    keyring_opens: bool,
    keys_file: bool,
    state_key: Option<bool>,
    all_keys: bool,
    days: u64,
    key_in_file: bool,
)
    requires
// Before a passphrase is typed nobody knows what a `keys.enc` holds, and only
// a keyring that opens can say what it holds.

        state_key is Some ==> keyring_opens && !keys_file,
    ensures
        ({
            let step = spec_old_keys_file_step(true, keys_file, true, state_key, all_keys, days);
            let old_after = step != OldFileStep::Delete && step != OldFileStep::PutBack;
            let file_after = keys_file || step == OldFileStep::PutBack;
            let store = spec_choose_secret_store(
                build,
                root,
                harness_file,
                spec_key_storage_at_start(setting, true, file_after),
                keyring_opens,
                file_after,
            ).store;
            let key_present = if store == SecretStore::OsKeyring {
                state_key == Some(true)
            } else {
                key_in_file
            };
            &&& keys_file || state_key is Some ==> {
                &&& store == SecretStore::Passphrase ==> spec_passphrase_start(file_after, true)
                    == PassphraseStart::AskExisting
                &&& store == SecretStore::OsKeyring ==> key_present
                &&& spec_state_key_action(store, key_present, true)
                    != StateKeyAction::SetAsideRegistry
            }
            &&& state_key is None ==> step == OldFileStep::Nothing
            &&& state_key is None && !keys_file && store == SecretStore::Passphrase
                ==> !keyring_opens && spec_passphrase_start(file_after, true)
                == PassphraseStart::Refuse
            &&& step == OldFileStep::PutBack ==> store != SecretStore::OsKeyring
            &&& step == OldFileStep::Delete ==> state_key == Some(true) && all_keys && days
                >= OLD_KEYS_FILE_DAYS
            &&& step != OldFileStep::Nothing ==> spec_old_keys_file_step(
                old_after,
                file_after,
                true,
                // What a file that was put back holds is not known before its
                // passphrase.
                if file_after {
                    None
                } else {
                    state_key
                },
                all_keys,
                days,
            ) == OldFileStep::Nothing
        }),
{
    if let Some(holds) = state_key {
        assert(state_key == Some(true) || state_key == Some(false));
    }
}

/// ST-30. The second question, once a passphrase has opened the `keys.enc`:
/// the old file is never put over it, goes at once on any day where the
/// `keys.enc` holds everything, and only then; and the next start asks for the
/// `keys.enc`'s passphrase whatever was answered.
pub proof fn lemma_st30_beside_an_opened_file(
    build: BuildKind,
    root: RootSource,
    setting: KeyStorage,
    keyring_opens: bool,
    registry_exists: bool,
    state_key: Option<bool>,
    all_keys: bool,
    days: u64,
)
    ensures
        ({
            let step = spec_old_keys_file_step(
                true,
                true,
                registry_exists,
                state_key,
                all_keys,
                days,
            );
            let store = spec_choose_secret_store(
                build,
                root,
                false,
                spec_key_storage_at_start(setting, registry_exists, true),
                keyring_opens,
                true,
            ).store;
            &&& step != OldFileStep::PutBack
            &&& step == OldFileStep::Delete <==> state_key == Some(true) && all_keys
            &&& store == SecretStore::Passphrase
            &&& spec_passphrase_start(true, registry_exists) == PassphraseStart::AskExisting
        }),
{
}

/// ST-30. D634's starts in values: the root's old file, its `keys.enc`, its
/// registry, what the place of the keys says of the state key and of the
/// accounts' keys, and the days. A keyring that kept the keys, up to a week and
/// after it; one that forgot, one that does not open, and either after a year;
/// no accounts; a second move to a passphrase, before the new file opened, and
/// after it did; a place that lacks one account's key; and no old file. And a
/// relation: a file that is deleted on one day is on every later one.
pub proof fn lemma_st30_starts_in_values(
    keys_file: bool,
    registry_exists: bool,
    state_key: Option<bool>,
    all_keys: bool,
    days: u64,
    later: u64,
)
    requires
        days <= later,
    ensures
        spec_old_keys_file_step(true, false, true, Some(true), true, 0) == OldFileStep::Nothing,
        spec_old_keys_file_step(true, false, true, Some(true), true, 6) == OldFileStep::Nothing,
        spec_old_keys_file_step(true, false, true, Some(true), true, 7) == OldFileStep::Delete,
        spec_old_keys_file_step(true, false, true, Some(true), true, 365) == OldFileStep::Delete,
        spec_old_keys_file_step(true, false, true, Some(false), true, 0) == OldFileStep::PutBack,
        spec_old_keys_file_step(true, false, true, Some(false), true, 365) == OldFileStep::PutBack,
        spec_old_keys_file_step(true, false, true, None, true, 0) == OldFileStep::Nothing,
        spec_old_keys_file_step(true, false, true, None, true, 365) == OldFileStep::Nothing,
        spec_old_keys_file_step(true, false, false, Some(false), true, 365) == OldFileStep::Nothing,
        spec_old_keys_file_step(true, false, false, None, true, 365) == OldFileStep::Nothing,
        spec_old_keys_file_step(true, false, false, Some(true), true, 7) == OldFileStep::Delete,
        spec_old_keys_file_step(true, true, true, Some(false), true, 365) == OldFileStep::Nothing,
        spec_old_keys_file_step(true, true, true, None, true, 365) == OldFileStep::Nothing,
        spec_old_keys_file_step(true, true, true, Some(true), true, 0) == OldFileStep::Delete,
        spec_old_keys_file_step(true, true, false, Some(true), true, 0) == OldFileStep::Delete,
        spec_old_keys_file_step(true, true, true, Some(true), true, 7) == OldFileStep::Delete,
        spec_old_keys_file_step(true, false, true, Some(true), false, 365) == OldFileStep::Nothing,
        spec_old_keys_file_step(true, true, true, Some(true), false, 365) == OldFileStep::Nothing,
        spec_old_keys_file_step(false, keys_file, registry_exists, state_key, all_keys, days)
            == OldFileStep::Nothing,
        spec_old_keys_file_step(true, keys_file, registry_exists, state_key, all_keys, days)
            == OldFileStep::Delete ==> spec_old_keys_file_step(
            true,
            keys_file,
            registry_exists,
            state_key,
            all_keys,
            later,
        ) == OldFileStep::Delete,
{
}

/// ST-26. More wrong tries never shorten the wait, and it is never longer than
/// half a minute.
pub proof fn lemma_st26_the_wait_never_falls(failures: nat, more: nat)
    requires
        failures <= more,
    ensures
        spec_passphrase_wait_secs(failures) <= spec_passphrase_wait_secs(more),
        spec_passphrase_wait_secs(more) <= 30,
    decreases more,
{
    lemma_waits_in_values(failures);
    lemma_waits_in_values(more);
}

/// ST-27. Modes in values: the one kyubi gives, the system's defaults, one that
/// lets others only search, each write bit alone, and one with the bits that
/// say it is a folder. And a relation: what others may do follows from the six
/// bits alone, and there is a write only among them.
pub proof fn lemma_st27_modes_in_values(mode: u32)
    ensures
        spec_mode_others(0o700) == OthersMay::Nothing,
        spec_mode_others(0o40700) == OthersMay::Nothing,
        spec_mode_others(0o000) == OthersMay::Nothing,
        spec_mode_others(0o755) == OthersMay::Read,
        spec_mode_others(0o750) == OthersMay::Read,
        spec_mode_others(0o711) == OthersMay::Read,
        spec_mode_others(0o040) == OthersMay::Read,
        spec_mode_others(0o720) == OthersMay::Write,
        spec_mode_others(0o702) == OthersMay::Write,
        spec_mode_others(0o775) == OthersMay::Write,
        spec_mode_others(0o41777) == OthersMay::Write,
        spec_mode_others(mode) == spec_mode_others(mode & 0o077),
        spec_mode_others(mode) == OthersMay::Nothing <==> spec_mode_acceptable(mode),
{
    lemma_six_bits(mode);
    lemma_write_bits(mode);
    assert(0o700u32 & 0o022u32 == 0 && 0o700u32 & 0o070u32 == 0 && 0o700u32 & 0o007u32 == 0)
        by (bit_vector);
    assert(0o40700u32 & 0o022u32 == 0 && 0o40700u32 & 0o070u32 == 0 && 0o40700u32 & 0o007u32 == 0)
        by (bit_vector);
    assert(0u32 & 0o022u32 == 0 && 0u32 & 0o070u32 == 0 && 0u32 & 0o007u32 == 0) by (bit_vector);
    assert(0o755u32 & 0o022u32 == 0 && 0o755u32 & 0o070u32 != 0) by (bit_vector);
    assert(0o750u32 & 0o022u32 == 0 && 0o750u32 & 0o070u32 != 0) by (bit_vector);
    assert(0o711u32 & 0o022u32 == 0 && 0o711u32 & 0o070u32 != 0) by (bit_vector);
    assert(0o040u32 & 0o022u32 == 0 && 0o040u32 & 0o070u32 != 0) by (bit_vector);
    assert(0o720u32 & 0o022u32 != 0) by (bit_vector);
    assert(0o702u32 & 0o022u32 != 0) by (bit_vector);
    assert(0o775u32 & 0o022u32 != 0) by (bit_vector);
    assert(0o41777u32 & 0o022u32 != 0) by (bit_vector);
}

/// ST-28. Lists in values: what kyubi writes, the user, SYSTEM and
/// Administrators, each with full access that passes on, is closed; the same is
/// not where it may inherit or an entry does not pass on; and an entry more for
/// anyone else opens it, for writing exactly where it lets them write and does
/// not deny. No list lets everyone write, and an empty one nobody in.
pub proof fn lemma_st28_lists_in_values(user: FolderAce, system: FolderAce, admins: FolderAce)
    requires
        user == (FolderAce {
            ace: Ace { kind: AceKind::Allow, trustee: Trustee::CurrentUser },
            passes_on: true,
            lets_write: true,
        }),
        system == (FolderAce {
            ace: Ace { kind: AceKind::Allow, trustee: Trustee::System },
            passes_on: true,
            lets_write: true,
        }),
        admins == (FolderAce {
            ace: Ace { kind: AceKind::Allow, trustee: Trustee::Administrators },
            passes_on: true,
            lets_write: true,
        }),
    ensures
        ({
            let ours = seq![user, system, admins];
            let anyone = |kind: AceKind, lets_write: bool|
                FolderAce {
                    ace: Ace { kind, trustee: Trustee::Other },
                    passes_on: true,
                    lets_write,
                };
            &&& spec_acl_others(true, true, ours) == OthersMay::Nothing
            &&& spec_acl_others(false, true, ours) == OthersMay::Read
            &&& spec_acl_others(true, true, seq![FolderAce { passes_on: false, ..user }, system])
                == OthersMay::Read
            &&& spec_acl_others(true, true, ours.push(anyone(AceKind::Allow, false)))
                == OthersMay::Read
            &&& spec_acl_others(true, true, ours.push(anyone(AceKind::Allow, true)))
                == OthersMay::Write
            &&& spec_acl_others(true, true, ours.push(anyone(AceKind::Other, true)))
                == OthersMay::Write
            &&& spec_acl_others(true, true, ours.push(anyone(AceKind::Deny, true)))
                == OthersMay::Read
            &&& spec_acl_others(true, false, Seq::empty()) == OthersMay::Write
            &&& spec_acl_others(true, true, Seq::empty()) == OthersMay::Nothing
        }),
{
    let ours = seq![user, system, admins];
    lemma_acl_by_entry(true, true, ours);
    let not_passed_on = seq![FolderAce { passes_on: false, ..user }, system];
    lemma_acl_by_entry(true, true, not_passed_on);
    let anyone = |kind: AceKind, lets_write: bool|
        FolderAce { ace: Ace { kind, trustee: Trustee::Other }, passes_on: true, lets_write };
    assert forall|kind: AceKind, lets_write: bool| #[trigger]
        spec_acl_others(true, true, ours.push(anyone(kind, lets_write))) == if lets_write && kind
            != AceKind::Deny {
            OthersMay::Write
        } else {
            OthersMay::Read
        } by {
        let list = ours.push(anyone(kind, lets_write));
        lemma_acl_by_entry(true, true, list);
        assert(list[3] == anyone(kind, lets_write));
    }
    lemma_acl_by_entry(true, true, Seq::empty());
}

/// ST-28. An entry more never closes a folder: one that others can write to
/// stays so, and one that is closed with the entry was closed without it.
pub proof fn lemma_st28_an_entry_never_closes_a_folder(
    protected: bool,
    dacl_present: bool,
    entries: Seq<FolderAce>,
    added: FolderAce,
)
    ensures
        ({
            let before = spec_acl_others(protected, dacl_present, entries);
            let after = spec_acl_others(protected, dacl_present, entries.push(added));
            &&& before == OthersMay::Write ==> after == OthersMay::Write
            &&& after == OthersMay::Nothing ==> before == OthersMay::Nothing
        }),
{
    let longer = entries.push(added);
    lemma_acl_by_entry(protected, dacl_present, entries);
    lemma_acl_by_entry(protected, dacl_present, longer);
    assert forall|i: int| 0 <= i < entries.len() implies longer[i] == #[trigger] entries[i] by {}
}

/// ST-29. A move there and one back. From one store at most one move is
/// admitted; from the keyring always the one to a passphrase. Once it is made
/// the way back is open for as long as a keyring opens, whether its copy is
/// still there or was deleted, and a move back that was cut short after the
/// state key was written can be made again. It never is where the keyring holds
/// another's.
pub proof fn lemma_st29_there_and_back(store: SecretStore, opens: bool, held: Held)
    ensures
        !(spec_key_move_admitted(store, KeyMove::ToPassphrase, opens, held) is Ok
            && spec_key_move_admitted(store, KeyMove::ToKeyring, opens, held) is Ok),
        spec_key_move_admitted(SecretStore::OsKeyring, KeyMove::ToPassphrase, opens, held) is Ok,
        spec_key_move_admitted(
            SecretStore::Passphrase,
            KeyMove::ToKeyring,
            true,
            Held::Absent,
        ) is Ok,
        spec_key_move_admitted(SecretStore::Passphrase, KeyMove::ToKeyring, true, Held::Same) is Ok,
        spec_key_move_admitted(store, KeyMove::ToKeyring, opens, Held::Different) is Err,
        spec_key_move_admitted(store, KeyMove::ToKeyring, false, held) is Err,
        // What is wrong in two ways.
        spec_key_move_admitted(SecretStore::Passphrase, KeyMove::ToKeyring, false, Held::Different)
            == Err::<(), KeyMoveRefusal>(KeyMoveRefusal::NoKeyring),
        spec_key_move_admitted(SecretStore::Passphrase, KeyMove::ToPassphrase, false, held)
            == Err::<(), KeyMoveRefusal>(KeyMoveRefusal::AlreadyThere),
        spec_key_move_admitted(SecretStore::FixtureFile, KeyMove::ToKeyring, false, held) == Err::<
            (),
            KeyMoveRefusal,
        >(KeyMoveRefusal::FixtureStore),
{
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
