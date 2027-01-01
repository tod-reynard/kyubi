// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The second check of what `kyubi_core::storage` decides about the
//! passphrase, the key file `keys.enc` and a start (ST-3, ST-4, ST-8, ST-9
//! and ST-18 to ST-22 of verification.md;
//! [D77](../../../docs/architecture.md#decision-records)), kept in the shell
//! that calls it because the verified core holds no tests.
//!
//! Written by neither Verus role, from
//! [D14, D32 and D392](../../../docs/architecture.md#decision-records),
//! [privacy-and-security.md, Passphrase fallback](../../../docs/privacy-and-security.md#passphrase-fallback)
//! and, for the fixture store,
//! [testing-and-automation.md](../../../docs/testing-and-automation.md),
//! without reading the module's source or its specification. Each decision is
//! compared with the design for every input, or, where the inputs are numbers
//! and texts, on both sides of each bound and on random ones. Then random
//! histories of one data root, with keyrings that come, go and forget, are run
//! through the decisions together, and what they do to the keys and to the
//! accounts is judged without knowing which decision did it. The Argon2id
//! numbers are compared with the `argon2` crate itself. Where the design leaves
//! an answer open the test takes each that it allows, and says so there.
//!
//! Left out, since it needs files on disk or the shell (`kyubi`'s `main.rs`
//! and `kyubi_matrix::storage`): that the shell reads the facts rightly, asks
//! before it creates anything and changes nothing after a refusal; `keys.enc`
//! itself, its lock, two kyubis on one root and that a refreshed session
//! leaves it as it is, byte for byte; and the passphrase window. The module's
//! other parts, the access rules, labels and removal, are tested elsewhere.
//! Tested here, verified in `kyubi-core`.

use std::iter::successors;

use argon2::Params;
use kyubi_core::dirs::{BuildKind, RootSource};
use kyubi_core::storage::{
    KeyStorage, LEAST_KDF_MEMORY_KIB, LEAST_PASSPHRASE_CHARS, MOST_KDF_MEMORY_KIB,
    MOST_KDF_PASSES_OR_LANES, PassphraseRefusal, PassphraseStart, SecretStore, SecretStoreChoice,
    SessionPlace, StateKeyAction, check_new_passphrase, choose_secret_store, kdf_params_acceptable,
    passphrase_start, session_place, state_key_action,
};
use proptest::collection::vec;
use proptest::prelude::*;
use proptest::sample::select;

// Every value of the module's types. Each list is a chain through a `match`
// with no wildcard, so that a new variant stops the build.

fn chain<T: Copy>(first: T, next: fn(T) -> Option<T>) -> Vec<T> {
    successors(Some(first), |value| next(*value)).collect()
}

fn builds() -> Vec<BuildKind> {
    chain(BuildKind::Development, |build| match build {
        BuildKind::Development => Some(BuildKind::Release),
        BuildKind::Release => None,
    })
}

fn roots() -> Vec<RootSource> {
    chain(RootSource::PlatformDefaults, |root| match root {
        RootSource::PlatformDefaults => Some(RootSource::Flag),
        RootSource::Flag => Some(RootSource::Environment),
        RootSource::Environment => None,
    })
}

fn settings() -> Vec<KeyStorage> {
    chain(KeyStorage::Keyring, |setting| match setting {
        KeyStorage::Keyring => Some(KeyStorage::Passphrase),
        KeyStorage::Passphrase => None,
    })
}

fn stores() -> Vec<SecretStore> {
    chain(SecretStore::FixtureFile, |store| match store {
        SecretStore::FixtureFile => Some(SecretStore::OsKeyring),
        SecretStore::OsKeyring => Some(SecretStore::Passphrase),
        SecretStore::Passphrase => None,
    })
}

const BOTH: [bool; 2] = [false, true];

/// What a start finds before it opens any store.
#[derive(Clone, Copy, Debug)]
struct Found {
    build: BuildKind,
    root: RootSource,
    harness_file: bool,
    setting: KeyStorage,
    keyring_opens: bool,
    keys_file: bool,
}

impl Found {
    fn choice(self) -> SecretStoreChoice {
        choose_secret_store(
            self.build,
            self.root,
            self.harness_file,
            self.setting,
            self.keyring_opens,
            self.keys_file,
        )
    }

    /// Whether this is a harness run, the only one that may keep its keys
    /// in plain files: "`debug_assertions`, the data-root override and a
    /// harness file in the root" (testing-and-automation.md, The fixture
    /// credential store).
    fn is_harness_run(self) -> bool {
        let development = match self.build {
            BuildKind::Development => true,
            BuildKind::Release => false,
        };
        let overridden = match self.root {
            RootSource::PlatformDefaults => false,
            RootSource::Flag | RootSource::Environment => true,
        };
        development && overridden && self.harness_file
    }

    fn asks_for_the_keyring(self) -> bool {
        match self.setting {
            KeyStorage::Keyring => true,
            KeyStorage::Passphrase => false,
        }
    }
}

/// Every start there can be.
fn every_start() -> Vec<Found> {
    let mut all = Vec::new();
    for build in builds() {
        for root in roots() {
            for setting in settings() {
                for harness_file in BOTH {
                    for keyring_opens in BOTH {
                        for keys_file in BOTH {
                            all.push(Found {
                                build,
                                root,
                                harness_file,
                                setting,
                                keyring_opens,
                                keys_file,
                            });
                        }
                    }
                }
            }
        }
    }
    all
}

/// Every start of a user, none of a harness.
fn every_users_start() -> Vec<Found> {
    let mut all = every_start();
    all.retain(|found| !found.is_harness_run());
    all
}

// Which store a start uses.

/// D26: the fixture store, which protects nothing, is chosen in a harness run
/// and in no other, whatever else is there.
#[test]
fn only_a_harness_run_keeps_its_keys_in_the_fixture_store() {
    let starts = every_start();
    assert_eq!(starts.len(), 96);
    for found in starts {
        assert_eq!(
            found.choice().store == SecretStore::FixtureFile,
            found.is_harness_run(),
            "{found:?}"
        );
    }
}

/// D392: "Once there is a `keys.enc`, it is used, also when a keyring opens
/// later."
#[test]
fn a_keys_file_is_used_whatever_the_setting_and_the_keyring_say() {
    for found in every_users_start() {
        if found.keys_file {
            assert_eq!(found.choice().store, SecretStore::Passphrase, "{found:?}");
        }
    }
}

/// D14 and configuration.md: without a `keys.enc` a user's keys go to the
/// keyring if the setting asks for it and it opens, and a user who chose the
/// passphrase gets it "even when a keyring exists".
#[test]
fn without_a_keys_file_the_setting_and_the_keyring_decide() {
    for found in every_users_start() {
        if found.keys_file {
            continue;
        }
        let expected = match (found.setting, found.keyring_opens) {
            (KeyStorage::Keyring, true) => SecretStore::OsKeyring,
            (KeyStorage::Keyring, false) | (KeyStorage::Passphrase, _) => SecretStore::Passphrase,
        };
        assert_eq!(found.choice().store, expected, "{found:?}");
    }
}

/// privacy-and-security.md: the default "falls back to a passphrase
/// automatically, after telling the user". So the user is told whenever the
/// passphrase is used though the setting asks for a keyring and none opens,
/// at the first such start and at each later one, and is never told that a
/// keyring is missing that opened or was not asked for.
#[test]
fn the_user_is_told_exactly_when_the_keyring_they_asked_for_does_not_open() {
    for found in every_start() {
        let falls_back =
            !found.is_harness_run() && found.asks_for_the_keyring() && !found.keyring_opens;
        assert_eq!(found.choice().keyring_unavailable, falls_back, "{found:?}");
    }
}

// What a start under the passphrase asks for.

/// D392: a `keys.enc` that is there is opened and never made anew; a new one
/// is made only in a root without accounts; and beside accounts no passphrase
/// opens, kyubi stops.
#[test]
fn a_new_passphrase_is_asked_for_only_where_there_is_nothing_to_lose() {
    assert_eq!(passphrase_start(true, true), PassphraseStart::AskExisting);
    assert_eq!(passphrase_start(true, false), PassphraseStart::AskExisting);
    assert_eq!(passphrase_start(false, false), PassphraseStart::AskNew);
    assert_eq!(passphrase_start(false, true), PassphraseStart::Refuse);
}

// The state key.

/// D32: the state key is "created on first start", so one that is there is
/// used, in every store.
#[test]
fn a_state_key_that_is_there_is_used_and_never_replaced() {
    for store in stores() {
        for registry in BOTH {
            assert_eq!(
                state_key_action(store, true, registry),
                StateKeyAction::UseExisting,
                "{store:?}, registry {registry}"
            );
        }
    }
}

/// A root without a key and without accounts is a first start.
#[test]
fn a_first_start_makes_a_state_key_in_every_store() {
    for store in stores() {
        assert_eq!(
            state_key_action(store, false, false),
            StateKeyAction::CreateFresh,
            "{store:?}"
        );
    }
}

/// Accounts whose key is missing: only a keyring can have lost it, and then
/// the registry is kept beside a fresh one (accounts-and-crypto.md). A
/// harness's store never had it, and a `keys.enc` without one is damaged:
/// "kyubi stops and moves nothing".
#[test]
fn accounts_without_their_key_are_set_aside_only_for_a_keyring() {
    for store in stores() {
        let expected = match store {
            SecretStore::OsKeyring => StateKeyAction::SetAsideRegistry,
            SecretStore::FixtureFile | SecretStore::Passphrase => StateKeyAction::Refuse,
        };
        assert_eq!(state_key_action(store, false, true), expected, "{store:?}");
    }
}

// Where a session goes.

/// D392: sessions stay in `session.enc`, "so a refreshed token never touches
/// `keys.enc`", at the first question and after any answer.
#[test]
fn a_session_never_goes_to_the_keys_file() {
    for too_large in BOTH {
        assert_eq!(
            session_place(SecretStore::Passphrase, too_large),
            SessionPlace::SealedFile
        );
    }
}

/// privacy-and-security.md, Session: the store's own entry is tried first, and
/// a session that the store refuses as too large is sealed in the file.
#[test]
fn another_stores_session_goes_to_the_file_only_once_it_was_refused() {
    for store in [SecretStore::OsKeyring, SecretStore::FixtureFile] {
        assert_eq!(session_place(store, false), SessionPlace::Keyring);
        assert_eq!(session_place(store, true), SessionPlace::SealedFile);
    }
}

// The Argon2id numbers a `keys.enc` may ask for.

const MIB: u32 = 1024;
const GIB: u32 = 1024 * MIB;

/// D392: "The core refuses numbers below 16 MiB or above 1 GiB, more than 16
/// passes or lanes, or none".
fn numbers_allowed(m_kib: u32, passes: u32, lanes: u32) -> bool {
    let (too_little, too_much) = (m_kib < 16 * MIB, m_kib > GIB);
    let (too_many, none) = (passes > 16 || lanes > 16, passes == 0 || lanes == 0);
    !(too_little || too_much || too_many || none)
}

/// Memories on both sides of each bound, of argon2's own least, and of every
/// power of two, where a number cut to fewer bits would go wrong.
fn memories() -> Vec<u32> {
    let mut all = vec![0, u32::MAX];
    for bound in [16 * MIB, GIB, 19 * MIB, 64 * MIB, 256 * MIB, 8 * 16] {
        all.extend([bound - 1, bound, bound + 1]);
    }
    for bit in 0..u32::BITS {
        let power = 1_u32 << bit;
        all.extend([power - 1, power, power + 1, power | (64 * MIB)]);
    }
    all
}

/// Passes or lanes: all the small ones, and large ones as above.
fn counts() -> Vec<u32> {
    let mut all: Vec<u32> = (0..=34).collect();
    for bit in 5..u32::BITS {
        let power = 1_u32 << bit;
        all.extend([power - 1, power, power + 1, power + 4]);
    }
    all.push(u32::MAX);
    all
}

/// Every bound from both sides, each number beside every other, so that no
/// good number makes up for a bad one.
#[test]
fn the_numbers_of_a_keys_file_are_bounded_on_both_sides() {
    for m_kib in memories() {
        for passes in counts() {
            for lanes in counts() {
                assert_eq!(
                    kdf_params_acceptable(m_kib, passes, lanes),
                    numbers_allowed(m_kib, passes, lanes),
                    "{m_kib} KiB, {passes} passes, {lanes} lanes"
                );
            }
        }
    }
}

/// The numbers kyubi writes itself, the second choice of RFC 9106 section 4
/// (64 MiB, 3 passes, 4 lanes), open again; and so do those the plan names to
/// raise them to, or for a single core, and the crate's own.
#[test]
fn the_numbers_kyubi_writes_are_accepted() {
    for (m_kib, passes, lanes) in [
        (64 * MIB, 3, 4),
        (64 * MIB, 3, 1),
        (256 * MIB, 4, 4),
        (
            Params::DEFAULT_M_COST,
            Params::DEFAULT_T_COST,
            Params::DEFAULT_P_COST,
        ),
    ] {
        assert!(
            kdf_params_acceptable(m_kib, passes, lanes),
            "{m_kib} KiB, {passes} passes, {lanes} lanes"
        );
    }
}

/// What the core lets through, argon2 takes as it is, for a key of 32 bytes,
/// and takes no more than 1 GiB for it.
fn argon2_takes_it(m_kib: u32, passes: u32, lanes: u32) -> bool {
    Params::new(m_kib, passes, lanes, Some(32)).is_ok_and(|params| {
        params.m_cost() == m_kib
            && params.t_cost() == passes
            && params.p_cost() == lanes
            && u32::try_from(params.block_count()).is_ok_and(|blocks| blocks <= GIB)
    })
}

/// No file passes the core and then fails in argon2, at any bound.
#[test]
fn argon2_takes_every_number_that_is_accepted() {
    let mut accepted = 0_u32;
    for m_kib in memories() {
        for passes in counts() {
            for lanes in counts() {
                if kdf_params_acceptable(m_kib, passes, lanes) {
                    accepted += 1;
                    assert!(
                        argon2_takes_it(m_kib, passes, lanes),
                        "{m_kib} KiB, {passes} passes, {lanes} lanes"
                    );
                }
            }
        }
    }
    assert!(accepted > 0, "the test compared nothing");
}

/// The named bounds, which the shell and its texts use, are the design's.
#[test]
fn the_named_bounds_are_the_designs() {
    assert_eq!(LEAST_KDF_MEMORY_KIB, 16 * MIB);
    assert_eq!(MOST_KDF_MEMORY_KIB, GIB);
    assert_eq!(MOST_KDF_PASSES_OR_LANES, 16);
    assert_eq!(LEAST_PASSPHRASE_CHARS, 8);
}

/// Numbers mostly near what is allowed, and any others.
fn number(near: std::ops::Range<u32>) -> impl Strategy<Value = u32> {
    prop_oneof![3 => near, 1 => any::<u32>()]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(4096))]

    /// The same two rules for random numbers.
    #[test]
    fn random_numbers_are_judged_as_the_design_and_argon2_do(
        m_kib in number(15 * MIB..GIB + 16 * MIB),
        passes in number(0..19),
        lanes in number(0..19),
    ) {
        let accepted = kdf_params_acceptable(m_kib, passes, lanes);
        prop_assert_eq!(accepted, numbers_allowed(m_kib, passes, lanes));
        prop_assert!(!accepted || argon2_takes_it(m_kib, passes, lanes));
    }
}

// A new passphrase.

/// Whether the answer to a passphrase is the design's: taken with at least 8
/// characters, typed twice. A refusal gives a reason that is true. Where both
/// are, the design does not say which one is given, and either will do.
fn answer_is_right(chars: usize, alike: bool, answer: Result<(), PassphraseRefusal>) -> bool {
    match answer {
        Ok(()) => chars >= 8 && alike,
        Err(PassphraseRefusal::TooShort) => chars < 8,
        Err(PassphraseRefusal::NotAlike) => !alike,
    }
}

/// D392: "at least 8 characters and is typed twice".
#[test]
fn a_new_passphrase_has_8_characters_and_is_typed_twice() {
    for alike in BOTH {
        for chars in (0..=300).chain([usize::MAX - 1, usize::MAX]) {
            let answer = check_new_passphrase(chars, alike);
            assert!(
                answer_is_right(chars, alike, answer),
                "{chars} characters, alike {alike}: {answer:?}"
            );
        }
    }
}

/// "Any character counts": one of several bytes counts once, and a space
/// counts as any other does.
#[test]
fn characters_count_and_not_bytes() {
    for character in ["a", " ", "\t", "é", "茶", "🦊", "\u{301}", "\0"] {
        for length in 0..=9_usize {
            let typed = character.repeat(length);
            assert_eq!(
                check_new_passphrase(typed.chars().count(), true).is_ok(),
                length >= 8,
                "{length} times {character:?}"
            );
        }
    }
}

proptest! {
    /// Two entries as a user types them, often the same and often one
    /// character apart, around the least length.
    #[test]
    fn two_typed_entries_are_judged_by_length_and_likeness(
        first in vec(select(vec!['a', 'A', ' ', 'é', '茶', '🦊']), 0..13),
        change in prop_oneof![
            Just(None),
            (0..13_usize, select(vec!['a', 'A', ' ', '茶'])).prop_map(Some),
        ],
    ) {
        let mut second = first.clone();
        if let Some((at, character)) = change {
            match second.get_mut(at) {
                Some(place) => *place = character,
                None => second.push(character),
            }
        }
        let (first, second) = (String::from_iter(first), String::from_iter(second));
        let chars = first.chars().count();
        let answer = check_new_passphrase(chars, first == second);
        prop_assert!(
            answer_is_right(chars, first == second, answer),
            "{:?} and {:?}: {:?}", first, second, answer
        );
    }
}

// Whole histories of one data root.

/// A state key, known by its number. No two that are made are the same.
type Key = u32;

/// A `keys.enc`. A damaged one opens and holds no state key.
#[derive(Clone, Copy, Debug, PartialEq)]
struct KeysFile {
    state_key: Option<Key>,
}

/// One data root and the keyring beside it.
#[derive(Clone, Debug, Default, PartialEq)]
struct World {
    keyring_opens: bool,
    /// The state key in the keyring.
    in_keyring: Option<Key>,
    keys_file: Option<KeysFile>,
    harness_file: bool,
    in_fixture: Option<Key>,
    /// The accounts, by the key their registry is sealed under.
    accounts: Option<Key>,
    /// Those that were set aside.
    aside: Vec<Key>,
    keys_made: Key,
}

/// What can happen to the root between two starts, and a start.
#[derive(Clone, Copy, Debug)]
enum Event {
    KeyringOpens(bool),
    /// As a keyring that keeps nothing over a shutdown does (Q690).
    KeyringForgets,
    KeysFileDamaged,
    KeysFileDeleted,
    HarnessFile(bool),
    Start {
        build: BuildKind,
        root: RootSource,
        setting: KeyStorage,
        /// Whether the user adds an account, which writes the registry.
        adds_account: bool,
    },
}

/// How a start ended.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Ended {
    /// It stopped with an error.
    Stopped,
    /// It runs with this state key.
    Runs(Key),
}

impl World {
    fn found(&self, build: BuildKind, root: RootSource, setting: KeyStorage) -> Found {
        Found {
            build,
            root,
            harness_file: self.harness_file,
            setting,
            keyring_opens: self.keyring_opens,
            keys_file: self.keys_file.is_some(),
        }
    }

    fn key_in(&self, store: SecretStore) -> Option<Key> {
        match store {
            SecretStore::FixtureFile => self.in_fixture,
            SecretStore::OsKeyring => self.in_keyring,
            SecretStore::Passphrase => self.keys_file.and_then(|file| file.state_key),
        }
    }

    fn make_key_in(&mut self, store: SecretStore) -> Key {
        self.keys_made += 1;
        let key = self.keys_made;
        match store {
            SecretStore::FixtureFile => self.in_fixture = Some(key),
            SecretStore::OsKeyring => self.in_keyring = Some(key),
            SecretStore::Passphrase => {
                self.keys_file = Some(KeysFile {
                    state_key: Some(key),
                });
            }
        }
        key
    }

    /// A start that does what each answer says and nothing of its own. The
    /// user knows the passphrase and gives a new one when asked to.
    fn start(&mut self, found: Found) -> Ended {
        let store = found.choice().store;
        match store {
            SecretStore::Passphrase => {
                match passphrase_start(found.keys_file, self.accounts.is_some()) {
                    PassphraseStart::Refuse => return Ended::Stopped,
                    PassphraseStart::AskExisting => {}
                    // A new file replaces what is there.
                    PassphraseStart::AskNew => self.keys_file = Some(KeysFile { state_key: None }),
                }
            }
            SecretStore::FixtureFile | SecretStore::OsKeyring => {}
        }
        let there = self.key_in(store);
        let key = match state_key_action(store, there.is_some(), self.accounts.is_some()) {
            StateKeyAction::Refuse => return Ended::Stopped,
            StateKeyAction::UseExisting => match there {
                Some(key) => key,
                None => return Ended::Stopped,
            },
            StateKeyAction::CreateFresh => self.make_key_in(store),
            StateKeyAction::SetAsideRegistry => {
                self.aside.extend(self.accounts.take());
                self.make_key_in(store)
            }
        };
        // "A registry that does not open under its own key stops startup
        // instead of being replaced" (accounts-and-crypto.md).
        if self.accounts.is_some_and(|sealed| sealed != key) {
            return Ended::Stopped;
        }
        Ended::Runs(key)
    }
}

/// Judges one start by what the root and the keyring held before and hold
/// after it.
fn judge(before: &World, found: Found, ended: Ended, after: &World) -> Result<(), TestCaseError> {
    // No key that was there is gone or another one.
    for store in stores() {
        if let Some(key) = before.key_in(store) {
            prop_assert_eq!(after.key_in(store), Some(key), "a key in {:?}", store);
        }
    }
    // A start that stops changed nothing.
    if ended == Ended::Stopped {
        prop_assert_eq!(after, before);
    }
    let harness = found.is_harness_run();
    // Only a harness run writes a key where nothing protects it, and it
    // touches neither of the user's stores.
    if harness {
        prop_assert_eq!(after.in_keyring, before.in_keyring);
        prop_assert_eq!(after.keys_file, before.keys_file);
    } else {
        prop_assert_eq!(after.in_fixture, before.in_fixture);
    }
    // Who asked for the passphrase has no key put into the keyring, and a
    // keyring that does not open gets none.
    if !found.asks_for_the_keyring() || !found.keyring_opens {
        prop_assert_eq!(after.in_keyring, before.in_keyring);
    }
    // No keyring is begun beside a `keys.enc`, nor a `keys.enc` beside
    // accounts.
    if before.keys_file.is_some() {
        prop_assert_eq!(after.in_keyring, before.in_keyring);
    } else if before.accounts.is_some() {
        prop_assert_eq!(after.keys_file, None);
    }
    let Some(sealed) = before.accounts else {
        // Nothing can be lost, so nothing stops a first start.
        prop_assert_ne!(ended, Ended::Stopped);
        return Ok(());
    };
    // Accounts are still there, or were set aside whole because the keyring
    // opened and had lost their key, which no `keys.enc` holds either.
    if after.accounts != Some(sealed) {
        prop_assert_eq!(after.aside.last(), Some(&sealed));
        prop_assert!(!harness && found.asks_for_the_keyring() && found.keyring_opens);
        prop_assert_eq!(before.in_keyring, None);
        prop_assert_eq!(before.keys_file, None);
    }
    // Accounts whose key is in the store the design names are opened.
    let named = if harness {
        before.in_fixture
    } else if let Some(file) = before.keys_file {
        file.state_key
    } else if found.asks_for_the_keyring() && found.keyring_opens {
        before.in_keyring
    } else {
        None
    };
    if named == Some(sealed) {
        prop_assert_eq!(ended, Ended::Runs(sealed));
    }
    Ok(())
}

fn event() -> impl Strategy<Value = Event> {
    let start = (
        select(builds()),
        select(roots()),
        select(settings()),
        any::<bool>(),
    )
        .prop_map(|(build, root, setting, adds_account)| Event::Start {
            build,
            root,
            setting,
            adds_account,
        });
    prop_oneof![
        6 => start,
        3 => any::<bool>().prop_map(Event::KeyringOpens),
        1 => Just(Event::KeyringForgets),
        1 => Just(Event::KeysFileDamaged),
        1 => Just(Event::KeysFileDeleted),
        1 => any::<bool>().prop_map(Event::HarnessFile),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(4096))]

    /// Through any history of starts, with keyrings that open or not, forget
    /// their keys, and settings that change, no start replaces a key, gives up
    /// accounts whose key is still there, begins a second store beside the one
    /// in use or stops without a reason.
    #[test]
    fn no_history_of_starts_loses_a_key_or_an_account(
        keyring_opens in any::<bool>(),
        events in vec(event(), 1..16),
    ) {
        let mut world = World { keyring_opens, ..World::default() };
        for event in events {
            match event {
                Event::KeyringOpens(opens) => world.keyring_opens = opens,
                Event::KeyringForgets => world.in_keyring = None,
                Event::KeysFileDamaged => {
                    if let Some(file) = &mut world.keys_file {
                        file.state_key = None;
                    }
                }
                Event::KeysFileDeleted => world.keys_file = None,
                Event::HarnessFile(there) => world.harness_file = there,
                Event::Start { build, root, setting, adds_account } => {
                    let before = world.clone();
                    let found = world.found(build, root, setting);
                    let ended = world.start(found);
                    judge(&before, found, ended, &world)?;
                    if let (Ended::Runs(key), true) = (ended, adds_account) {
                        world.accounts = Some(key);
                    }
                }
            }
        }
    }
}
