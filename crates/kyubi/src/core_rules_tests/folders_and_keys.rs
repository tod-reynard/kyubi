// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a start does with kyubi's folders (D633; ST-23, ST-27, ST-28), and
//! where its keys are and may go (D634; ST-24 to ST-26, ST-29, ST-30).

use kyubi_core::dirs::{BuildKind, RootSource};
use kyubi_core::storage::{
    Ace, AceKind, FolderAce, FolderOwner, FolderRefusal, FolderStep, Held, KeyMove, KeyMoveRefusal,
    KeyStorage, OldFileStep, OthersMay, PassphraseStart, SecretStore, StateKeyAction, Trustee,
    acl_others, choose_secret_store, folder_step, forget_in_keyring, key_move_admitted,
    key_storage_at_start, mode_others, old_keys_file_step, passphrase_start, passphrase_wait_secs,
    state_key_action,
};

use super::{BOTH, every};

fn all_others() -> Vec<OthersMay> {
    every(OthersMay::Nothing, |others| match others {
        OthersMay::Nothing => Some(OthersMay::Read),
        OthersMay::Read => Some(OthersMay::Write),
        OthersMay::Write => None,
    })
}

fn owners() -> Vec<FolderOwner> {
    every(FolderOwner::CurrentUser, |owner| match owner {
        FolderOwner::CurrentUser => Some(FolderOwner::System),
        FolderOwner::System => Some(FolderOwner::Other),
        FolderOwner::Other => None,
    })
}

fn stores() -> Vec<SecretStore> {
    every(SecretStore::FixtureFile, |store| match store {
        SecretStore::FixtureFile => Some(SecretStore::OsKeyring),
        SecretStore::OsKeyring => Some(SecretStore::Passphrase),
        SecretStore::Passphrase => None,
    })
}

fn settings() -> Vec<KeyStorage> {
    every(KeyStorage::Keyring, |setting| match setting {
        KeyStorage::Keyring => Some(KeyStorage::Passphrase),
        KeyStorage::Passphrase => None,
    })
}

fn all_held() -> Vec<Held> {
    every(Held::Absent, |held| match held {
        Held::Absent => Some(Held::Same),
        Held::Same => Some(Held::Different),
        Held::Different => None,
    })
}

fn moves() -> Vec<KeyMove> {
    every(KeyMove::ToPassphrase, |to| match to {
        KeyMove::ToPassphrase => Some(KeyMove::ToKeyring),
        KeyMove::ToKeyring => None,
    })
}

fn builds() -> Vec<BuildKind> {
    every(BuildKind::Development, |build| match build {
        BuildKind::Development => Some(BuildKind::Release),
        BuildKind::Release => None,
    })
}

fn sources() -> Vec<RootSource> {
    every(RootSource::PlatformDefaults, |source| match source {
        RootSource::PlatformDefaults => Some(RootSource::Flag),
        RootSource::Flag => Some(RootSource::Environment),
        RootSource::Environment => None,
    })
}

/// What a mode lets others do, by its octal digits as `ls` and `chmod` show
/// them.
fn others_by_digits(mode: u32) -> OthersMay {
    let digits = format!("{:03o}", mode & 0o777);
    let others = &digits.as_bytes()[1..];
    if others.iter().any(|digit| b"2367".contains(digit)) {
        OthersMay::Write
    } else if others == b"00" {
        OthersMay::Nothing
    } else {
        OthersMay::Read
    }
}

#[test]
fn st27_every_permission_mode() {
    // The kind of file and the set-ID and sticky bits change nothing.
    for around in [0, 0o040_000, 0o100_000, 0o041_000, 0o047_000] {
        for mode in 0..0o1000 {
            assert_eq!(
                mode_others(around | mode),
                others_by_digits(mode),
                "{around:o} with {mode:o}"
            );
        }
    }
}

fn entries() -> Vec<FolderAce> {
    let kinds = every(AceKind::Allow, |kind| match kind {
        AceKind::Allow => Some(AceKind::Deny),
        AceKind::Deny => Some(AceKind::Other),
        AceKind::Other => None,
    });
    let trustees = every(Trustee::CurrentUser, |trustee| match trustee {
        Trustee::CurrentUser => Some(Trustee::System),
        Trustee::System => Some(Trustee::Administrators),
        Trustee::Administrators => Some(Trustee::Other),
        Trustee::Other => None,
    });
    let mut entries = Vec::new();
    for kind in kinds {
        for trustee in &trustees {
            for passes_on in BOTH {
                for lets_write in BOTH {
                    entries.push(FolderAce {
                        ace: Ace {
                            kind,
                            trustee: *trustee,
                        },
                        passes_on,
                        lets_write,
                    });
                }
            }
        }
    }
    entries
}

/// What a list lets others do. The user, SYSTEM and Administrators are the
/// user's own side; no list at all lets everyone do everything.
fn others_by_the_list(protected: bool, present: bool, aces: &[FolderAce]) -> OthersMay {
    let mut answer = if protected {
        OthersMay::Nothing
    } else {
        // Entries may still come from the folder above.
        OthersMay::Read
    };
    for entry in aces {
        let own_side = entry.ace.trustee != Trustee::Other;
        if !own_side && entry.ace.kind != AceKind::Deny && entry.lets_write {
            return OthersMay::Write;
        }
        if !(own_side && entry.ace.kind == AceKind::Allow && entry.passes_on) {
            answer = OthersMay::Read;
        }
    }
    if present { answer } else { OthersMay::Write }
}

#[test]
fn st28_every_list_of_up_to_two_entries() {
    let entries = entries();
    assert_eq!(entries.len(), 48);
    let mut lists = vec![Vec::new()];
    for one in &entries {
        lists.push(vec![*one]);
        lists.extend(entries.iter().map(|two| vec![*one, *two]));
    }
    for aces in lists {
        for protected in BOTH {
            for present in BOTH {
                assert_eq!(
                    acl_others(protected, present, &aces),
                    others_by_the_list(protected, present, &aces),
                    "protected {protected}, present {present}, {aces:?}"
                );
            }
        }
    }
}

/// D633, point by point.
fn folder_by_the_design(
    owner: FolderOwner,
    others: OthersMay,
    keeps_rights: bool,
    mended: bool,
) -> FolderStep {
    if !keeps_rights {
        return FolderStep::OpenUnprotected;
    }
    match (owner, others, mended) {
        (FolderOwner::Other, _, _) => FolderStep::Refuse(FolderRefusal::AnotherOwner),
        (_, OthersMay::Nothing, _) => FolderStep::Open,
        (_, _, false) => FolderStep::Mend,
        (_, OthersMay::Read, true) => FolderStep::OpenExposed,
        (_, OthersMay::Write, true) => FolderStep::Refuse(FolderRefusal::OthersWrite),
    }
}

#[test]
fn st23_every_folder() {
    let mut asked = 0;
    for owner in owners() {
        for others in all_others() {
            for keeps_rights in BOTH {
                for mended in BOTH {
                    asked += 1;
                    assert_eq!(
                        folder_step(owner, others, keeps_rights, mended),
                        folder_by_the_design(owner, others, keeps_rights, mended),
                        "{owner:?}, {others:?}, keeps rights {keeps_rights}, mended {mended}"
                    );
                }
            }
        }
    }
    assert_eq!(asked, 36);
}

/// A start's looks at real folders.
#[cfg(unix)]
mod on_the_disk {
    use std::fs::{Permissions, create_dir_all, metadata, remove_dir_all, set_permissions};
    use std::os::unix::fs::PermissionsExt as _;
    use std::path::{Path, PathBuf};

    use super::*;
    use crate::{Dirs, folders};

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir()
                .join(format!("kyubi-core-rules-{name}-{}", std::process::id()));
            let _before = remove_dir_all(&dir);
            create_dir_all(&dir).expect("a directory");
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _removed = remove_dir_all(&self.0);
        }
    }

    fn set(dir: &Path, mode: u32) {
        set_permissions(dir, Permissions::from_mode(mode)).expect("a mode");
    }

    fn mode(dir: &Path) -> u32 {
        metadata(dir).expect("a folder").permissions().mode()
    }

    /// What comes of the change of a folder's mode.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Mending {
        Works,
        Fails,
        /// It reports success and changes nothing, as on a FAT drive.
        Ignored,
    }

    /// Modes, and what each lets others do.
    const MODES: [(u32, OthersMay); 14] = [
        (0o700, OthersMay::Nothing),
        (0o500, OthersMay::Nothing),
        (0o1700, OthersMay::Nothing),
        (0o755, OthersMay::Read),
        (0o750, OthersMay::Read),
        (0o705, OthersMay::Read),
        (0o711, OthersMay::Read),
        (0o744, OthersMay::Read),
        (0o775, OthersMay::Write),
        (0o770, OthersMay::Write),
        (0o720, OthersMay::Write),
        (0o702, OthersMay::Write),
        (0o777, OthersMay::Write),
        (0o1777, OthersMay::Write),
    ];

    /// The first look, the change of the mode, and the second look.
    #[test]
    fn st23_two_looks_at_real_folders() {
        let dir = TempDir::new("looks");
        for (before, others) in MODES {
            for mending in [Mending::Works, Mending::Fails, Mending::Ignored] {
                set(&dir.0, before);
                let case = format!("{before:o}, mending {mending:?}");
                let (mut keeps_rights, mut mended) = (true, false);
                let came_to = loop {
                    let step = folder_step(
                        FolderOwner::CurrentUser,
                        mode_others(mode(&dir.0)),
                        keeps_rights,
                        mended,
                    );
                    if step != FolderStep::Mend {
                        break step;
                    }
                    assert!(!mended, "mended twice: {case}");
                    mended = true;
                    match mending {
                        Mending::Works => set(&dir.0, 0o700),
                        Mending::Fails => {}
                        Mending::Ignored => keeps_rights = false,
                    }
                };
                let expected = match (others, mending) {
                    (OthersMay::Nothing, _) | (_, Mending::Works) => FolderStep::Open,
                    (_, Mending::Ignored) => FolderStep::OpenUnprotected,
                    (OthersMay::Read, Mending::Fails) => FolderStep::OpenExposed,
                    (OthersMay::Write, Mending::Fails) => {
                        FolderStep::Refuse(FolderRefusal::OthersWrite)
                    }
                };
                assert_eq!(came_to, expected, "{case}");
                assert_eq!(mended, others != OthersMay::Nothing, "{case}");
            }
        }
    }

    /// The same by the function `main` calls: a folder that others can reach
    /// is made the user's alone, one that they cannot is left as it is, and
    /// the next start finds nothing to say.
    #[test]
    fn st23_a_start_closes_its_folders() {
        let at = TempDir::new("start");
        let dirs = Dirs {
            root: Some(at.0.clone()),
            config: at.0.join("config"),
            data: at.0.join("data"),
            cache: at.0.join("cache"),
        };
        for dir in [&dirs.config, &dirs.data, &dirs.cache] {
            create_dir_all(dir).expect("a directory");
        }
        for (before, others) in MODES {
            set(&dirs.config, 0o700);
            set(&dirs.data, before);
            set(&dirs.cache, 0o755);
            let found = folders::check(&dirs).expect("nothing is refused");
            let found: Vec<_> = found.iter().map(|f| (f.folder, f.outcome)).collect();
            let mut expected = vec![("data", "mended"), ("cache", "mended")];
            if others == OthersMay::Nothing {
                expected.remove(0);
                assert_eq!(mode(&dirs.data) & 0o7777, before, "{before:o}");
            } else {
                assert_eq!(mode(&dirs.data) & 0o777, 0o700, "{before:o}");
            }
            assert_eq!(found, expected, "{before:o}");
            let again = folders::check(&dirs).expect("nothing is refused");
            assert!(again.is_empty(), "{before:o}: {again:?}");
        }
    }
}

/// What a start comes to, up to the question for a passphrase.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Begins {
    Fixture,
    Keyring,
    AsksForThePassphrase,
    AsksForANewPassphrase,
    Refused,
}

/// What a start finds in the root.
#[derive(Clone, Copy, Debug)]
struct Found {
    harness: bool,
    keys_file: bool,
    registry: bool,
}

/// The three questions of a start, in their order, and whether it says that
/// no keyring opened.
fn begins(
    build: BuildKind,
    source: RootSource,
    found: Found,
    setting: KeyStorage,
    keyring_opens: bool,
) -> (Begins, bool) {
    let Found {
        harness,
        keys_file,
        registry,
    } = found;
    let goes_by = key_storage_at_start(setting, registry, keys_file);
    let choice = choose_secret_store(build, source, harness, goes_by, keyring_opens, keys_file);
    let begins = match choice.store {
        SecretStore::FixtureFile => Begins::Fixture,
        SecretStore::OsKeyring => Begins::Keyring,
        SecretStore::Passphrase => match passphrase_start(keys_file, registry) {
            PassphraseStart::AskExisting => Begins::AsksForThePassphrase,
            PassphraseStart::AskNew => Begins::AsksForANewPassphrase,
            PassphraseStart::Refuse => Begins::Refused,
        },
    };
    (begins, choice.keyring_unavailable)
}

/// D634, "It is done, not set": an installation with accounts goes by where
/// its keys are, whatever the setting says, and only one without begins with
/// what the setting asks for.
#[test]
fn st24_every_start_goes_by_where_the_keys_are() {
    for registry in BOTH {
        for keys_file in BOTH {
            for setting in settings() {
                let expected = if registry && !keys_file {
                    KeyStorage::Keyring
                } else {
                    setting
                };
                assert_eq!(
                    key_storage_at_start(setting, registry, keys_file),
                    expected,
                    "{setting:?}, registry {registry}, keys.enc {keys_file}"
                );
                for build in builds() {
                    for source in sources() {
                        for harness in BOTH {
                            for keyring_opens in BOTH {
                                let fixture = build == BuildKind::Development
                                    && source != RootSource::PlatformDefaults
                                    && harness;
                                let found = Found {
                                    harness,
                                    keys_file,
                                    registry,
                                };
                                let wants_keyring = registry || setting == KeyStorage::Keyring;
                                let (expected, says_so) = if fixture {
                                    (Begins::Fixture, false)
                                } else if keys_file {
                                    let says_so = setting == KeyStorage::Keyring && !keyring_opens;
                                    (Begins::AsksForThePassphrase, says_so)
                                } else if wants_keyring && keyring_opens {
                                    (Begins::Keyring, false)
                                } else if registry {
                                    (Begins::Refused, true)
                                } else {
                                    (Begins::AsksForANewPassphrase, wants_keyring)
                                };
                                assert_eq!(
                                    begins(build, source, found, setting, keyring_opens),
                                    (expected, says_so),
                                    "{build:?}, {source:?}, {found:?}, {setting:?}, keyring opens {keyring_opens}"
                                );
                            }
                        }
                    }
                }
            }
        }
    }
}

/// D634: the keys move only to the other store, never in a harness root, and
/// never to a keyring that is not there or holds another state key.
#[test]
fn st29_every_move() {
    for store in stores() {
        for to in moves() {
            for keyring_opens in BOTH {
                for held in all_held() {
                    let expected = match (store, to) {
                        (SecretStore::FixtureFile, _) => Err(KeyMoveRefusal::FixtureStore),
                        (SecretStore::OsKeyring, KeyMove::ToKeyring)
                        | (SecretStore::Passphrase, KeyMove::ToPassphrase) => {
                            Err(KeyMoveRefusal::AlreadyThere)
                        }
                        (SecretStore::OsKeyring, KeyMove::ToPassphrase) => Ok(()),
                        (SecretStore::Passphrase, KeyMove::ToKeyring) => {
                            if !keyring_opens {
                                Err(KeyMoveRefusal::NoKeyring)
                            } else if held == Held::Different {
                                Err(KeyMoveRefusal::AnothersKeys)
                            } else {
                                Ok(())
                            }
                        }
                    };
                    assert_eq!(
                        key_move_admitted(store, to, keyring_opens, held),
                        expected,
                        "{store:?}, {to:?}, keyring opens {keyring_opens}, holds {held:?}"
                    );
                }
            }
        }
    }
}

/// D634: a key is deleted from the keyring "only where it is the same there
/// and `keys.enc` holds it on the disk at that moment".
#[test]
fn st25_every_key_in_the_keyring() {
    for store in stores() {
        for held in all_held() {
            for keys_file in BOTH {
                let expected =
                    (store, held, keys_file) == (SecretStore::Passphrase, Held::Same, true);
                assert_eq!(
                    forget_in_keyring(store, held, keys_file),
                    expected,
                    "{store:?}, {held:?}, keys.enc holds it {keys_file}"
                );
            }
        }
    }
}

#[test]
fn st26_the_wait_after_wrong_tries() {
    let written = [
        0, 0, 0, 0, 1, 2, 4, 8, 16, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30,
    ];
    for (failures, wait) in (0..=20).zip(written) {
        assert_eq!(passphrase_wait_secs(failures), wait, "{failures} wrong");
    }
    assert_eq!(passphrase_wait_secs(u32::MAX), 30);
}

/// D634 and the prose of ST-30: put back for accounts whose state key the
/// keyring is known to lack; deleted once the place of the keys is known to
/// hold them all and is a `keys.enc`, or a week is over.
#[test]
fn st30_every_old_file() {
    for old_file in BOTH {
        for keys_file in BOTH {
            for registry in BOTH {
                for state_key in [None, Some(false), Some(true)] {
                    for all_keys in BOTH {
                        for (days, week) in [
                            (0, false),
                            (6, false),
                            (7, true),
                            (8, true),
                            (u64::MAX, true),
                        ] {
                            let shut_out = registry && !keys_file;
                            let expected = match state_key {
                                Some(false) if old_file && shut_out => OldFileStep::PutBack,
                                Some(true) if old_file && all_keys && (keys_file || week) => {
                                    OldFileStep::Delete
                                }
                                None | Some(_) => OldFileStep::Nothing,
                            };
                            assert_eq!(
                                old_keys_file_step(
                                    old_file, keys_file, registry, state_key, all_keys, days
                                ),
                                expected,
                                "old {old_file}, keys.enc {keys_file}, registry {registry}, \
                                 state key {state_key:?}, all keys {all_keys}, {days} days"
                            );
                        }
                    }
                }
            }
        }
    }
}

/// Day after day in a root whose keys were moved to the keyring, with a
/// keyring that keeps them, forgets some or all, or does not open.
mod day_after_day {
    use std::collections::BTreeSet;

    use super::super::Draw;
    use super::*;

    /// A key by a number of its own; the state key is one of them.
    type Key = u32;

    /// The state key of the installation, which opens its registry.
    const STATE: Key = 0;
    /// Another state key, which opens nothing here.
    const ANOTHERS: Key = u32::MAX;

    #[derive(Clone, Debug, PartialEq, Eq)]
    struct KeyFile {
        /// The state key and each account's.
        keys: BTreeSet<Key>,
        /// Which of the user's passphrases opens it, the newest highest.
        passphrase: u32,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    struct Root {
        keys_file: Option<KeyFile>,
        /// `keys.enc.old`, and the day it was renamed.
        old_file: Option<(KeyFile, u64)>,
        /// The accounts of the registry.
        accounts: BTreeSet<Key>,
    }

    impl Root {
        fn has_all(&self, keys: &BTreeSet<Key>) -> bool {
            self.accounts.is_subset(keys)
        }

        /// The keys in the place where they are: the `keys.enc` where there
        /// is one, and the keyring otherwise.
        fn place<'a>(&'a self, keyring: &'a Keyring) -> &'a BTreeSet<Key> {
            self.keys_file.as_ref().map_or(&keyring.keys, |f| &f.keys)
        }
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    struct Keyring {
        opens: bool,
        /// What it holds under the name of the state key.
        state: Option<Key>,
        /// The keys it holds, the state key among them where it is the right
        /// one.
        keys: BTreeSet<Key>,
    }

    impl Keyring {
        fn put(&mut self, key: Key) {
            if key == STATE {
                self.state = Some(STATE);
            }
            self.keys.insert(key);
        }

        fn forget(&mut self, key: Key) {
            if key == STATE {
                self.state = None;
            }
            self.keys.remove(&key);
        }

        /// What it holds under the name of `key`, compared with `key`.
        fn held(&self, key: Key) -> Held {
            if self.keys.contains(&key) {
                Held::Same
            } else if key == STATE && self.state.is_some() {
                Held::Different
            } else {
                Held::Absent
            }
        }
    }

    /// What was seen, so that the runs are known to reach it.
    #[derive(Default, Debug)]
    struct Seen {
        put_back: u32,
        deleted_after_a_week: u32,
        deleted_beside_a_new_file: u32,
        refused: u32,
        second_moves: u32,
        added_and_open: u32,
        forgotten_for_good: u32,
    }

    /// Asks about the old file, checks the answer and carries it out.
    fn old_file(root: &mut Root, keyring: &Keyring, opened: bool, day: u64, seen: &mut Seen) {
        let Some((old, renamed)) = root.old_file.clone() else {
            return;
        };
        let place = root.place(keyring);
        // A `keys.enc` that was not opened yet and a keyring that does not
        // open say nothing.
        let known = opened || (root.keys_file.is_none() && keyring.opens);
        let all = known && root.has_all(place);
        let step = old_keys_file_step(
            true,
            root.keys_file.is_some(),
            true,
            known.then(|| place.contains(&STATE)),
            all,
            day - renamed,
        );
        match step {
            OldFileStep::Nothing => {}
            OldFileStep::PutBack => {
                assert!(root.keys_file.is_none(), "a keys.enc is written over");
                assert!(keyring.opens, "put back for a keyring that did not open");
                root.keys_file = Some(old);
                root.old_file = None;
                seen.put_back += 1;
            }
            OldFileStep::Delete => {
                // No key is lost that it held and the place of the keys lacks.
                assert!(old.keys.is_subset(place), "{old:?} deleted, {place:?} left");
                if root.keys_file.is_some() {
                    seen.deleted_beside_a_new_file += 1;
                } else {
                    seen.deleted_after_a_week += 1;
                }
                root.old_file = None;
            }
        }
    }

    /// A start up to where the accounts open: the store in use, or `None`
    /// where the start is refused.
    fn start(
        root: &mut Root,
        keyring: &mut Keyring,
        setting: KeyStorage,
        day: u64,
        seen: &mut Seen,
    ) -> Option<SecretStore> {
        let before = root.clone();
        old_file(root, keyring, false, day, seen);
        let (came_to, _) = begins(
            BuildKind::Release,
            RootSource::PlatformDefaults,
            Found {
                harness: false,
                keys_file: root.keys_file.is_some(),
                registry: true,
            },
            setting,
            keyring.opens,
        );
        match came_to {
            Begins::Keyring => {
                let present = keyring.state.is_some();
                let action = state_key_action(SecretStore::OsKeyring, present, true);
                let opens = keyring.state == Some(STATE);
                if before.old_file.is_some() {
                    assert_eq!(
                        action,
                        StateKeyAction::UseExisting,
                        "the registry is set aside beside an old file: {before:?}, {keyring:?}"
                    );
                    assert!(opens, "the registry does not open: {before:?}, {keyring:?}");
                } else if !opens {
                    // Forgotten after the week: nothing is left to go back to.
                    seen.forgotten_for_good += 1;
                    return None;
                }
                Some(SecretStore::OsKeyring)
            }
            Begins::AsksForThePassphrase => {
                // The user types it, and the file opens.
                assert!(
                    root.keys_file.is_some(),
                    "no keys.enc to ask for: {before:?}"
                );
                let file = root.keys_file.clone()?;
                assert!(file.keys.contains(&STATE), "a keys.enc holds a state key");
                old_file(root, keyring, true, day, seen);
                if keyring.opens {
                    for key in &file.keys {
                        let on_disk = root.keys_file.as_ref();
                        let on_disk = on_disk.is_some_and(|file| file.keys.contains(key));
                        let held = keyring.held(*key);
                        if forget_in_keyring(SecretStore::Passphrase, held, on_disk) {
                            assert_eq!((held, on_disk), (Held::Same, true), "{key} is lost");
                            keyring.forget(*key);
                        }
                    }
                }
                if root.has_all(&file.keys) {
                    assert_eq!(
                        root.old_file, None,
                        "a file stays that an earlier passphrase opens"
                    );
                }
                Some(SecretStore::Passphrase)
            }
            Begins::Refused => {
                assert!(!keyring.opens, "refused beside a keyring that opens");
                assert_eq!(*root, before, "a refused start changes nothing");
                seen.refused += 1;
                None
            }
            Begins::Fixture | Begins::AsksForANewPassphrase => {
                panic!("{came_to:?} in a root with accounts: {before:?}")
            }
        }
    }

    /// Moves the keys to the keyring, as D634 says: written and read back,
    /// then the `keys.enc` is renamed. An old file is not written over.
    fn to_the_keyring(root: &mut Root, keyring: &mut Keyring, day: u64) -> bool {
        let store = SecretStore::Passphrase;
        let held = keyring.held(STATE);
        let admitted = key_move_admitted(store, KeyMove::ToKeyring, keyring.opens, held);
        assert_eq!(
            admitted.is_ok(),
            keyring.opens && held != Held::Different,
            "{keyring:?}"
        );
        if admitted.is_err() || root.old_file.is_some() {
            return false;
        }
        let file = root.keys_file.take().expect("the keys are in it");
        for key in &file.keys {
            keyring.put(*key);
        }
        // Until kyubi starts again the passphrase's store is in use, and the
        // keyring now has the only keys that count.
        for key in &file.keys {
            let forgotten = forget_in_keyring(store, keyring.held(*key), false);
            assert!(!forgotten, "{key} is deleted after the move back");
        }
        root.old_file = Some((file, day));
        true
    }

    /// Moves the keys to a new passphrase.
    fn to_a_passphrase(root: &mut Root, keyring: &Keyring, passphrase: u32) {
        let store = SecretStore::OsKeyring;
        let admitted = key_move_admitted(store, KeyMove::ToPassphrase, true, Held::Same);
        assert_eq!(admitted, Ok(()));
        root.keys_file = Some(KeyFile {
            keys: keyring.keys.clone(),
            passphrase,
        });
    }

    fn run(draw: &mut Draw, seen: &mut Seen) {
        let accounts: BTreeSet<Key> =
            (1..=1 + u32::try_from(draw.below(3)).expect("few")).collect();
        let mut keys = accounts.clone();
        keys.insert(STATE);
        let mut root = Root {
            keys_file: Some(KeyFile {
                keys,
                passphrase: 1,
            }),
            old_file: None,
            accounts,
        };
        let mut keyring = Keyring {
            opens: true,
            state: None,
            keys: BTreeSet::new(),
        };
        let mut passphrase = 1;
        assert!(to_the_keyring(&mut root, &mut keyring, 0));
        // Accounts added while the keyring was the place of the keys, since
        // when it has forgotten neither the state key nor theirs.
        let mut added: BTreeSet<Key> = BTreeSet::new();
        let mut day = 0;
        // Some keyrings forget often, some never.
        let forgetful = draw.of(&[3, 8, 1_000_000]);
        for _ in 0..25 {
            day += draw.of(&[0, 1, 1, 1, 2, 5]);
            keyring.opens = !draw.one_in(6);
            if draw.one_in(forgetful) {
                match draw.below(4) {
                    0 => {
                        keyring.keys.clear();
                        keyring.state = None;
                    }
                    1 => keyring.forget(STATE),
                    2 => {
                        keyring.forget(STATE);
                        keyring.state = Some(ANOTHERS);
                    }
                    _ => {
                        let some: Vec<Key> = root.accounts.iter().copied().collect();
                        keyring.forget(draw.of(&some));
                    }
                }
            }
            if keyring.state == Some(STATE) {
                added.retain(|account| keyring.keys.contains(account));
            } else {
                added.clear();
            }
            let setting = draw.of(&settings());
            let store = start(&mut root, &mut keyring, setting, day, seen);
            if keyring.opens && !added.is_empty() {
                // They are open: the keys in use are where theirs are.
                let store = store.expect("a start with a keyring that opens");
                assert_eq!(store, SecretStore::OsKeyring, "{added:?} are locked");
                assert!(added.is_subset(&keyring.keys), "{added:?} are locked");
                seen.added_and_open += 1;
            }
            let Some(store) = store else {
                if keyring.opens {
                    // The registry was set aside, long after the move.
                    return;
                }
                continue;
            };
            if draw.one_in(4) {
                let account = 1 + root.accounts.last().expect("an account");
                root.accounts.insert(account);
                if let Some(file) = root.keys_file.as_mut() {
                    file.keys.insert(account);
                } else {
                    keyring.put(account);
                    added.insert(account);
                }
            }
            if draw.one_in(5) {
                if store == SecretStore::Passphrase {
                    to_the_keyring(&mut root, &mut keyring, day);
                } else {
                    passphrase += 1;
                    to_a_passphrase(&mut root, &keyring, passphrase);
                    added.clear();
                    seen.second_moves += 1;
                }
            }
        }
        if let (Some(file), Some((old, _))) = (&root.keys_file, &root.old_file) {
            assert!(old.passphrase < file.passphrase, "the older one is the old");
        }
    }

    #[test]
    fn st30_no_day_loses_a_key_or_shuts_anyone_out() {
        let mut draw = Draw(634);
        let mut seen = Seen::default();
        for _ in 0..20_000 {
            run(&mut draw, &mut seen);
        }
        let Seen {
            put_back,
            deleted_after_a_week,
            deleted_beside_a_new_file,
            refused,
            second_moves,
            added_and_open,
            forgotten_for_good,
        } = seen;
        for count in [
            put_back,
            deleted_after_a_week,
            deleted_beside_a_new_file,
            refused,
            second_moves,
            added_and_open,
            forgotten_for_good,
        ] {
            assert!(count > 200, "a case is hardly reached: {seen:?}");
        }
    }
}
