// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Restoring a profile's accounts when it is activated
//! (`kyubi_matrix::account::manager::Manager::activate`;
//! accounts-and-crypto.md, Restoring at startup): each account in the
//! state the core gives it (AS-9), its own start delay (D134, PF-9), one
//! profile's accounts at a time (D134), and an account added through the account
//! manager restored after a restart without its server
//! ([Q71](../../../docs/open-questions.md#settled-by-a-test-or-prototype)).
//! Every test runs on temporary directories and an in-memory secret store,
//! never the user's keyring.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use kyubi_core::account_state::AccountState;
use kyubi_core::add_account::Left;
use kyubi_core::network::Environment;
use kyubi_core::person::{Cause, DeviceReads, Unsent};
use kyubi_matrix::account::actor::{AccountEvent, AccountHandle, ActorHandle, Command, Events};
use kyubi_matrix::account::manager::{
    AddError, AddFailed, AddFailure, ClientSettings, Manager, PasswordLogin, RestoreInputs,
    Restored, Seeds,
};
use kyubi_matrix::account::person::{PersonCommand, PersonEvent, PersonIn};
use kyubi_matrix::account::profile_work::Written;
use kyubi_matrix::account::saved::{SavedCommand, SavedId};
use kyubi_matrix::account::{BackupDownload, ReceiveFrom, SendTo, Threading, url_parts};
use kyubi_matrix::key_pool::KeyPool;
use kyubi_matrix::storage::{
    AccountBook, AcctId, DEFAULT_PROFILE, NetworkPolicy, Registry, SecretName, SecretStore,
    StateKey, StoreError, StoreKey, StoredSession,
};
use matrix_sdk::SessionMeta;
use matrix_sdk::authentication::SessionTokens;
use matrix_sdk::authentication::matrix::MatrixSession;
use matrix_sdk::ruma::{OwnedUserId, UserId, owned_device_id, owned_user_id, user_id};
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk::test_utils::wiremock::matchers::{method, path_regex};
use matrix_sdk::test_utils::wiremock::{Mock, ResponseTemplate};
use serde_json::json;
use tokio::sync::{mpsc, oneshot};
use zeroize::Zeroizing;

/// A temporary directory for one test, removed on drop.
pub(crate) struct Temp(PathBuf);

impl Temp {
    pub(crate) fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "kyubi-restore-{name}-{}",
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::create_dir_all(&dir).expect("temp dir");
        Self(dir)
    }

    pub(crate) fn data(&self) -> PathBuf {
        self.0.join("data")
    }

    pub(crate) fn cache(&self) -> PathBuf {
        self.0.join("cache")
    }

    pub(crate) fn config(&self) -> PathBuf {
        self.0.join("config")
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _removed = std::fs::remove_dir_all(&self.0);
    }
}

/// An in-memory secret store that counts the reads of each entry.
#[derive(Default)]
pub(crate) struct MemoryStore {
    pub(crate) entries: Mutex<Vec<(String, Vec<u8>)>>,
    reads: Mutex<HashMap<String, usize>>,
    /// When set, the next write of a session waits for it, as a locked
    /// keyring makes it, after it took it from here.
    pub(crate) held: Mutex<Option<std::sync::mpsc::Receiver<()>>>,
}

impl MemoryStore {
    fn reads_of(&self, name: SecretName) -> usize {
        self.reads
            .lock()
            .unwrap()
            .get(&name.user())
            .copied()
            .unwrap_or(0)
    }
}

impl SecretStore for MemoryStore {
    fn kind(&self) -> kyubi_core::storage::SecretStore {
        kyubi_core::storage::SecretStore::OsKeyring
    }

    fn get(&self, name: SecretName) -> Result<Option<Zeroizing<Vec<u8>>>, StoreError> {
        *self
            .reads
            .lock()
            .map_err(|_poison| StoreError::BadName)?
            .entry(name.user())
            .or_default() += 1;
        Ok(self
            .entries
            .lock()
            .map_err(|_poison| StoreError::BadName)?
            .iter()
            .find(|(n, _)| *n == name.user())
            .map(|(_, v)| Zeroizing::new(v.clone())))
    }

    fn set(&self, name: SecretName, value: &[u8]) -> Result<(), StoreError> {
        if matches!(name, SecretName::Session(_)) {
            let held = self
                .held
                .lock()
                .map_err(|_poison| StoreError::BadName)?
                .take();
            if let Some(held) = held {
                let _let_go = held.recv();
            }
        }
        let mut entries = self.entries.lock().map_err(|_poison| StoreError::BadName)?;
        entries.retain(|(n, _)| *n != name.user());
        entries.push((name.user(), value.to_vec()));
        Ok(())
    }

    fn delete(&self, name: SecretName) -> Result<(), StoreError> {
        self.entries
            .lock()
            .map_err(|_poison| StoreError::BadName)?
            .retain(|(n, _)| *n != name.user());
        Ok(())
    }
}

/// A synthetic session, which no server ever issued.
fn session() -> StoredSession {
    session_of(owned_user_id!("@restore:hs.test"))
}

fn session_of(user_id: OwnedUserId) -> StoredSession {
    StoredSession::Matrix(MatrixSession {
        meta: SessionMeta {
            user_id,
            device_id: owned_device_id!("RESTORED"),
        },
        tokens: SessionTokens {
            access_token: "synthetic".to_owned(),
            refresh_token: None,
        },
    })
}

/// An account of the registry: its entry, and, with `keys`, its store key
/// and session.
fn account(store: &MemoryStore, book: &AccountBook, network: NetworkPolicy, keys: bool) -> AcctId {
    let acct = AcctId::new_random();
    if keys {
        StoreKey::create(store, acct).expect("store key");
        store
            .set(
                SecretName::Session(acct),
                &session().to_bytes().expect("session bytes"),
            )
            .expect("session");
    }
    book.add(acct, "https://hs.test", network, DEFAULT_PROFILE)
        .expect("entry");
    acct
}

/// Sets `acct`'s entry to not enabled, as a pause leaves it, in the sealed
/// registry on disk.
fn pause_entry(store: &MemoryStore, temp: &Temp, acct: AcctId) {
    let key = StateKey::read(store).expect("read").expect("state key");
    let mut registry = Registry::load(&temp.data(), &key)
        .expect("load")
        .expect("registry");
    for entry in &mut registry.accounts {
        if entry.acct == acct {
            entry.enabled = false;
        }
    }
    registry.save(&temp.data(), &key).expect("save");
}

/// The client settings of a profile that lets its accounts connect without
/// Tor, the rest at their defaults.
pub(crate) fn direct() -> ClientSettings {
    ClientSettings {
        require_tor: false,
        ipv4_only: false,
        ..ClientSettings::default()
    }
}

/// A manager over `temp` and `store`, with the registry as it is on disk,
/// whose default profile lets accounts connect without Tor.
pub(crate) fn manager(temp: &Temp, store: &Arc<MemoryStore>, harness: &[String]) -> Manager {
    let book = AccountBook::open(store.as_ref(), &temp.data()).expect("book");
    let harness = harness
        .iter()
        .map(|url| url_parts(url, "harness").expect("harness URL"))
        .collect();
    Manager::new(
        tokio::runtime::Handle::current(),
        Arc::clone(store) as Arc<dyn SecretStore>,
        temp.data(),
        temp.cache(),
        temp.config(),
        harness,
        Environment::Plain,
        Arc::new(book),
    )
    .with_profile(DEFAULT_PROFILE, direct())
}

/// Seeds from a list, in turn.
pub(crate) fn seeds(list: Vec<u64>) -> Seeds {
    let mut list = list.into_iter();
    Box::new(move || list.next().ok_or(StoreError::Random))
}

/// The next state an account's events report, within `limit`.
pub(crate) async fn next_state(events: &mut Events, limit: Duration) -> Option<AccountState> {
    tokio::time::timeout(limit, async {
        while let Some(event) = events.recv().await {
            if let AccountEvent::State(state) = event {
                return Some(state);
            }
        }
        None
    })
    .await
    .ok()
    .flatten()
}

/// How long one awaited step of a restore test may take.
const STEP: Duration = Duration::from_secs(60);

/// Awaits `future` as the step `name` of a test, so the test fails naming
/// the step instead of hanging: the name goes to stderr first, which a
/// test killed while blocked still shows, and a step not done within
/// [`STEP`] fails the test.
#[expect(
    clippy::print_stderr,
    clippy::panic,
    reason = "a test helper that names the step it fails at"
)]
pub(crate) async fn step<T>(name: &str, future: impl Future<Output = T>) -> T {
    eprintln!("step: {name}");
    tokio::time::timeout(STEP, future)
        .await
        .unwrap_or_else(|_elapsed| panic!("{name}: not done within {STEP:?}"))
}

/// Runs `test` on a multi-thread runtime, as
/// `#[tokio::test(flavor = "multi_thread")]` does, then shuts the runtime
/// down within [`STEP`]: a task the shutdown cannot end, such as a client
/// still dropping its store (TODO.md, "An account still starting at
/// exit"), fails the test instead of hanging it.
#[expect(
    clippy::print_stderr,
    reason = "a test helper that names the step it fails at"
)]
pub(crate) fn run(test: impl Future<Output = ()>) {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("a runtime");
    runtime.block_on(test);
    eprintln!("step: the runtime shuts down");
    let begun = Instant::now();
    runtime.shutdown_timeout(STEP);
    assert!(
        begun.elapsed() < STEP,
        "the runtime did not shut down within {STEP:?}"
    );
}

/// AS-9: every entry is listed in `order`, in the state the core gives it.
/// An entry that is not enabled is paused, and its keys give its user ID and
/// nothing else, read once (D597, D793); an enabled one without its keys is locked. Neither has an actor, so its
/// handle refuses commands. Only the starting account gets a wait.
#[test]
fn as9_entries_start_paused_locked_or_starting_and_only_starting_ones_wait() {
    run(async {
        let temp = Temp::new("as9");
        let store = Arc::new(MemoryStore::default());
        let book = AccountBook::open(store.as_ref(), &temp.data()).expect("book");
        // A `tor` account stops at its bridge, so nothing reaches a network.
        let starting = account(&store, &book, NetworkPolicy::Tor, true);
        let locked = account(&store, &book, NetworkPolicy::Direct, false);
        let paused = account(&store, &book, NetworkPolicy::Direct, true);
        drop(book);
        pause_entry(&store, &temp, paused);
        let reads_before = store.reads_of(SecretName::StoreKey(paused))
            + store.reads_of(SecretName::Session(paused));
        let manager = manager(&temp, &store, &[]);
        let mut listed: Vec<Restored> = step(
            "the restore lists",
            manager.restore_with(
                DEFAULT_PROFILE,
                RestoreInputs::default(),
                seeds(vec![1, 11]),
            ),
        )
        .await
        .expect("the list");
        let order: Vec<(AcctId, AccountState, Option<u32>)> =
            listed.iter().map(|r| (r.acct, r.state, r.wait)).collect();
        assert_eq!(
            order,
            [
                (starting, AccountState::Starting, Some(0)),
                (locked, AccountState::Locked, None),
                (paused, AccountState::Paused, None),
            ],
            "listed in order, each where at_restore says"
        );
        let named: Vec<bool> = listed.iter().map(|r| r.user_id.is_some()).collect();
        assert_eq!(
            named,
            [true, false, true],
            "a paused account has its name, a locked one has none to read"
        );
        assert_eq!(
            store.reads_of(SecretName::StoreKey(paused))
                + store.reads_of(SecretName::Session(paused)),
            reads_before + 2,
            "read once, for the list of the user's own accounts"
        );
        for restored in &mut listed[1..] {
            assert_eq!(
                next_state(&mut restored.events, Duration::from_secs(5)).await,
                Some(restored.state),
                "the first event is the listed state"
            );
            let (done, _answer) = oneshot::channel();
            assert!(
                restored.handle.command(Command::Stop { done }).is_err(),
                "an account without an actor refuses commands"
            );
        }
        // The starting `tor` account waits for Tor once its delay has passed: no
        // supervisor holds a lease for it (AS-11).
        let first = &mut listed[0];
        assert_eq!(
            next_state(&mut first.events, Duration::from_secs(5)).await,
            Some(AccountState::Starting)
        );
        assert_eq!(
            next_state(&mut first.events, Duration::from_secs(5)).await,
            Some(AccountState::WaitingForTor)
        );
        // A second restore gives no answer at all: the accounts restore
        // once, and a caller takes a closed channel for no listing, never
        // for an empty registry (D110: no layout restored, none saved).
        let _closed = step(
            "the second restore answers",
            manager.restore_with(DEFAULT_PROFILE, RestoreInputs::default(), seeds(vec![2])),
        )
        .await
        .unwrap_err();
        let again =
            manager.activate_with(DEFAULT_PROFILE, RestoreInputs::default(), seeds(vec![3]));
        let _closed = step("the third restore's rows", again.rows)
            .await
            .unwrap_err();
        let _closed = step("the third restore's reads", again.read)
            .await
            .unwrap_err();
    });
}

/// D33, LR-8: a restore tells the log redactor's hook each account's
/// homeserver host and the server part of its user ID before it lists the
/// accounts, so before any of them builds a client whose requests would be
/// logged. An account whose session is not read has only its homeserver.
#[test]
fn a_restore_tells_the_server_names_before_any_account_starts() {
    run(async {
        let temp = Temp::new("names");
        let store = Arc::new(MemoryStore::default());
        let book = AccountBook::open(store.as_ref(), &temp.data()).expect("book");
        let started = account(&store, &book, NetworkPolicy::Tor, true);
        let paused = AcctId::new_random();
        book.add(
            paused,
            "https://paused.test:8448",
            NetworkPolicy::Direct,
            DEFAULT_PROFILE,
        )
        .expect("entry");
        drop(book);
        pause_entry(&store, &temp, paused);
        let told: Arc<Mutex<Vec<String>>> = Arc::default();
        let hook = Arc::clone(&told);
        let manager =
            manager(&temp, &store, &[]).with_known_servers(Arc::new(move |name: &str| {
                hook.lock().expect("told").push(name.to_owned());
            }));
        let mut listed = step(
            "the restore lists",
            manager.restore_with(DEFAULT_PROFILE, RestoreInputs::default(), seeds(vec![1, 2])),
        )
        .await
        .expect("the list");
        assert_eq!(
            *told.lock().expect("told"),
            ["hs.test", "hs.test", "paused.test"],
            "the homeserver and the user ID's server, then the paused one's homeserver"
        );
        // The started account is stopped at its bridge before the test ends.
        let restored = listed.first_mut().expect("the started account");
        assert_eq!(restored.acct, started);
        while next_state(&mut restored.events, STEP).await != Some(AccountState::WaitingForTor) {}
    });
}

/// D134, PF-9: an account whose settings ask for a delay within its profile
/// waits its own seed's, and one whose settings do not starts at once,
/// whatever the other's say. Each account's first step after the listing
/// comes when its wait has passed, never before. Short bounds keep it to
/// seconds of real time.
#[test]
fn an_account_waits_its_own_delay_only_where_its_settings_ask_for_one() {
    run(async {
        let temp = Temp::new("own-delay");
        let store = Arc::new(MemoryStore::default());
        let book = AccountBook::open(store.as_ref(), &temp.data()).expect("book");
        let spread = account(&store, &book, NetworkPolicy::Tor, true);
        let plain = account(&store, &book, NetworkPolicy::Tor, true);
        drop(book);

        let manager = manager(&temp, &store, &[]);
        // Before the call, so no step can come sooner than its wait after it:
        // the waits count from when the keys were read.
        let begun = tokio::time::Instant::now();
        // The seeds are drawn in the registry's order, two an account: its
        // start delay's, then its server-facts timer's. 6 modulo four is 2.
        let listed = step(
            "the restore lists",
            manager.restore_with(
                DEFAULT_PROFILE,
                RestoreInputs {
                    max_secs: 3,
                    spread: HashSet::from([spread]),
                    ..RestoreInputs::default()
                },
                seeds(vec![6, 7, 5, 9]),
            ),
        )
        .await
        .expect("the list");
        let waits: Vec<(AcctId, Option<u32>)> = listed.iter().map(|r| (r.acct, r.wait)).collect();
        assert_eq!(waits, [(spread, Some(2)), (plain, Some(0))]);
        let mut timed = Vec::new();
        for mut restored in listed {
            timed.push(async move {
                assert_eq!(
                    next_state(&mut restored.events, Duration::from_secs(1)).await,
                    Some(AccountState::Starting)
                );
                let state = next_state(&mut restored.events, Duration::from_secs(30)).await;
                (restored.wait, state, begun.elapsed())
            });
        }
        let (first, second) = {
            let mut timed = timed.into_iter();
            let first = timed.next().expect("the spread one");
            let second = timed.next().expect("the plain one");
            tokio::join!(first, second)
        };
        for (wait, state, elapsed) in [first, second] {
            let wait = Duration::from_secs(u64::from(wait.expect("it starts")));
            assert_eq!(state, Some(AccountState::WaitingForTor));
            assert!(
                elapsed >= wait && elapsed < wait + Duration::from_secs(2),
                "a step after {elapsed:?}, the wait is {wait:?}"
            );
        }
    });
}

/// D134: activating a profile lists and starts that profile's accounts and no
/// other's. Of the others kyubi reads once whose they are (D793). A profile is activated again only once
/// its stop was reported, and its accounts then start anew.
#[test]
fn only_the_activated_profiles_accounts_are_started() {
    run(async {
        let temp = Temp::new("one-profile");
        let store = Arc::new(MemoryStore::default());
        let book = AccountBook::open(store.as_ref(), &temp.data()).expect("book");
        let mut made = Vec::new();
        for profile in [DEFAULT_PROFILE, "other"] {
            let acct = AcctId::new_random();
            StoreKey::create(store.as_ref(), acct).expect("store key");
            store
                .set(
                    SecretName::Session(acct),
                    &session().to_bytes().expect("session bytes"),
                )
                .expect("session");
            book.add(acct, "https://hs.test", NetworkPolicy::Tor, profile)
                .expect("entry");
            made.push(acct);
        }
        drop(book);
        let (here, other) = (made[0], made[1]);
        let reads = |acct| {
            store.reads_of(SecretName::StoreKey(acct)) + store.reads_of(SecretName::Session(acct))
        };
        let manager = manager(&temp, &store, &[]);
        let activate = |profile: &'static str| {
            step(
                "the profile is activated",
                manager.restore_with(profile, RestoreInputs::default(), seeds(vec![1, 2])),
            )
        };

        let before = reads(other);
        let mut listed = activate(DEFAULT_PROFILE).await.expect("the list");
        assert_eq!(listed.iter().map(|r| r.acct).collect::<Vec<_>>(), [here]);
        assert_eq!(
            reads(other),
            before + 2,
            "the other profile's account is read once, for whose it is"
        );

        let _closed = activate(DEFAULT_PROFILE).await.unwrap_err();
        let running = listed.pop().expect("the account");
        let stopped = manager.deactivate(
            DEFAULT_PROFILE,
            vec![Arc::new(running.handle)],
            &RestoreInputs::default(),
            seeds(vec![1]),
        );
        step("the profile's accounts stop", stopped)
            .await
            .expect("answered");

        let second = activate("other").await.expect("the other list");
        assert_eq!(second.iter().map(|r| r.acct).collect::<Vec<_>>(), [other]);
        let mut again = activate(DEFAULT_PROFILE).await.expect("the list again");
        let running = again.first_mut().expect("the account");
        assert_eq!(running.acct, here);
        while next_state(&mut running.events, STEP).await != Some(AccountState::WaitingForTor) {}
    });
}

/// D590: accounts are compared by the registry: over Tor there is no
/// address, one proxy is one address whatever the credentials, and an
/// account of another profile is among the others and never named.
#[test]
fn accounts_are_compared_by_the_registry() {
    let runtime = tokio::runtime::Runtime::new().expect("a runtime");
    runtime.block_on(async {
        let temp = Temp::new("links");
        let store = Arc::new(MemoryStore::default());
        let book = AccountBook::open(store.as_ref(), &temp.data()).expect("book");
        let proxy = |user: &str| NetworkPolicy::proxy(format!("socks5h://{user}:x@127.0.0.1:1080"));
        let mut own = Vec::new();
        for (url, network, profile) in [
            ("https://a.test", NetworkPolicy::Direct, DEFAULT_PROFILE),
            ("https://a.test/", NetworkPolicy::Tor, DEFAULT_PROFILE),
            ("https://b.test", proxy("one"), DEFAULT_PROFILE),
            ("https://c.test", proxy("two"), DEFAULT_PROFILE),
            ("https://a.test", NetworkPolicy::Direct, "other"),
            ("https://d.test", NetworkPolicy::Tor, "other"),
        ] {
            let acct = AcctId::new_random();
            book.add(acct, url, network, profile).expect("entry");
            if profile == DEFAULT_PROFILE {
                own.push(acct);
            }
        }
        drop(book);
        let manager = manager(&temp, &store, &[]);
        let links = manager.links(DEFAULT_PROFILE, &own);
        assert!(!links.unreadable);
        let [first, over_tor, one, two] = &links.accounts[..] else {
            unreachable!("four accounts were asked about")
        };
        assert!(first.server == over_tor.server, "one homeserver");
        assert!(first.address.is_some() && over_tor.address.is_none());
        assert!(one.address.is_some() && one.address == two.address);
        assert_ne!(one.address, first.address);
        assert_eq!(links.elsewhere.servers.len(), 2);
        assert!(links.elsewhere.servers.contains(&first.server));
        assert_eq!(
            links.elsewhere.addresses.as_slice(),
            first.address.as_slice()
        );
        assert_eq!((links.unread, links.unnamed), (2, 4));
        assert_eq!(manager.links("other", &[]).elsewhere.servers.len(), 4);
    });
}

/// D821, D793: a paused account and one of a profile that was never activated
/// are the user's own from the first start on, and one that moved to such a
/// profile stays so: a direct chat with each is asked about first, and no
/// request names them.
#[test]
fn accounts_that_do_not_run_are_the_users_own_too() {
    use kyubi_matrix::account::links::{LinkCommand, LinkTarget, link_reply};

    run(async {
        let temp = Temp::new("own-everywhere");
        let store = Arc::new(MemoryStore::default());
        let server = MatrixMockServer::new().await;
        server
            .mock_versions()
            .with_simplified_sliding_sync()
            .ok()
            .mount()
            .await;
        server.mock_login().ok().mount().await;
        server.mock_who_am_i().ok().mount().await;
        server.mock_sliding_sync().ok_json(one_room()).mount().await;
        let homeserver = server.uri();
        let paused = user_id!("@paused:hs.test");
        let elsewhere = user_id!("@elsewhere:hs.test");
        let moves = user_id!("@moves:hs.test");
        let book = AccountBook::open(store.as_ref(), &temp.data()).expect("book");
        let mut made = Vec::new();
        for (user, profile) in [
            (paused, DEFAULT_PROFILE),
            (moves, DEFAULT_PROFILE),
            (elsewhere, "other"),
        ] {
            let acct = AcctId::new_random();
            StoreKey::create(store.as_ref(), acct).expect("store key");
            let session = session_of(user.to_owned());
            let bytes = session.to_bytes().expect("session bytes");
            store
                .set(SecretName::Session(acct), &bytes)
                .expect("session");
            book.add(acct, "https://hs.test", NetworkPolicy::Tor, profile)
                .expect("entry");
            made.push(acct);
        }
        drop(book);
        pause_entry(&store, &temp, made[0]);
        let manager = manager(&temp, &store, std::slice::from_ref(&homeserver));
        let mut listed = step(
            "the restore lists",
            manager.restore_with(DEFAULT_PROFILE, RestoreInputs::default(), seeds(vec![1; 4])),
        )
        .await
        .expect("the list");
        let (_acct, handle, _events) = add_synced(&manager, &homeserver).await;
        let asks = async |user: &UserId| {
            let (done, answer) = link_reply();
            let open = Command::Links(LinkCommand::Open {
                href: format!("https://matrix.to/#/{user}"),
                confirmed: true,
                reason: None,
                own: None,
                done,
            });
            handle.command(open).expect("the actor runs");
            let target = step("the link is judged", answer).await.expect("answered");
            matches!(target, Ok(LinkTarget::AskChat { own: Some(_) }))
        };
        for user in [paused, elsewhere, moves] {
            assert!(asks(user).await, "asked about first");
        }
        let mover = listed.remove(1);
        let moved = manager.move_account(Arc::new(mover.handle), "third");
        assert_eq!(step("it moves", moved).await, Ok(true));
        assert!(asks(moves).await, "still the user's own");
        let requests = server.server().received_requests().await;
        assert!(
            requests
                .expect("recorded")
                .iter()
                .all(|r| !r.url.path().ends_with("/createRoom")),
            "nothing was started"
        );
        stop("the account stops", &handle).await;
    });
}

/// D242: an account that moves ends, is then its new profile's in the
/// registry, and starts there at once when that profile is connected; when
/// it is not, nothing starts it until that profile is activated. Its old
/// profile no longer lists it.
#[test]
fn a_moved_account_starts_in_its_new_profile_alone() {
    run(async {
        let temp = Temp::new("move");
        let store = Arc::new(MemoryStore::default());
        let book = AccountBook::open(store.as_ref(), &temp.data()).expect("book");
        let mut made = Vec::new();
        for profile in [DEFAULT_PROFILE, DEFAULT_PROFILE, "other"] {
            let acct = AcctId::new_random();
            StoreKey::create(store.as_ref(), acct).expect("store key");
            store
                .set(
                    SecretName::Session(acct),
                    &session().to_bytes().expect("session bytes"),
                )
                .expect("session");
            book.add(acct, "https://hs.test", NetworkPolicy::Tor, profile)
                .expect("entry");
            made.push(acct);
        }
        drop(book);
        let manager = manager(&temp, &store, &[]);
        let activate = |profile: &'static str| {
            step(
                "the profile is activated",
                manager.restore_with(profile, RestoreInputs::default(), seeds(vec![1; 4])),
            )
        };
        let accts = |listed: &[Restored]| listed.iter().map(|r| r.acct).collect::<Vec<_>>();
        let mut here = activate(DEFAULT_PROFILE).await.expect("the list");
        assert_eq!(accts(&here), made[..2]);

        // To a profile that is not connected.
        let first = here.remove(0);
        let moved = manager.move_account(Arc::new(first.handle), "other");
        assert_eq!(step("it moves", moved).await, Ok(true));
        let registry = AccountBook::open(store.as_ref(), &temp.data())
            .and_then(|book| book.registry())
            .expect("the registry as it is on disk");
        let of: Vec<_> = registry
            .accounts
            .iter()
            .map(|e| e.profile.as_str())
            .collect();
        assert_eq!(of, ["other", DEFAULT_PROFILE, "other"]);
        let refused = manager.start_moved(
            made[0],
            "other",
            RestoreInputs::default(),
            seeds(vec![1; 2]),
        );
        let _closed = step("no answer", refused.rows).await.unwrap_err();

        let there = activate("other").await.expect("the other list");
        assert_eq!(accts(&there), [made[0], made[2]]);

        // To one that is.
        let second = here.remove(0);
        let moved = manager.move_account(Arc::new(second.handle), "other");
        assert_eq!(step("it moves", moved).await, Ok(true));
        let started = manager.start_moved(
            made[1],
            "other",
            RestoreInputs::default(),
            seeds(vec![1; 2]),
        );
        let mut rows = step("it is listed", started.rows).await.expect("the rows");
        assert_eq!(rows.len(), 1, "it alone, not the profile's others again");
        let row = rows.first_mut().expect("the account");
        assert_eq!((row.acct, row.profile.as_str()), (made[1], "other"));
        while next_state(&mut row.events, STEP).await != Some(AccountState::WaitingForTor) {}
    });
}

/// D243, D244: the accounts of a profile get its new name in one write, and
/// those of one to be deleted go where each was sent. They are named from
/// this computer alone, and start under the new name.
#[test]
fn a_renamed_profiles_accounts_follow_and_a_deleted_ones_go_where_sent() {
    run(async {
        let temp = Temp::new("rename");
        let store = Arc::new(MemoryStore::default());
        let book = AccountBook::open(store.as_ref(), &temp.data()).expect("book");
        let mut made = Vec::new();
        for (n, profile) in ["work", DEFAULT_PROFILE, "work"].into_iter().enumerate() {
            let acct = AcctId::new_random();
            StoreKey::create(store.as_ref(), acct).expect("store key");
            // The last one's session cannot be read.
            if n < 2 {
                store
                    .set(
                        SecretName::Session(acct),
                        &session().to_bytes().expect("session bytes"),
                    )
                    .expect("session");
            }
            book.add(acct, "https://hs.test", NetworkPolicy::Tor, profile)
                .expect("entry");
            made.push(acct);
        }
        drop(book);
        let manager = manager(&temp, &store, &[]);
        let on_disk = || {
            let registry = AccountBook::open(store.as_ref(), &temp.data())
                .and_then(|book| book.registry())
                .expect("the registry as it is on disk");
            let of = registry.accounts.into_iter().map(|e| e.profile);
            of.collect::<Vec<_>>()
        };
        assert_eq!(manager.accounts_in("work"), Some(2));

        let named = step("they are named", manager.named("work"))
            .await
            .expect("names");
        let of: Vec<_> = named
            .iter()
            .map(|n| (n.acct, n.user_id.is_some()))
            .collect();
        assert_eq!(of, [(made[0], true), (made[2], false)]);

        let written = manager.rename_profile("work", "clients");
        assert_eq!(step("renamed", written).await, Ok(Written::Yes));
        assert_eq!(on_disk(), ["clients", DEFAULT_PROFILE, "clients"]);
        assert_eq!(manager.accounts_in("work"), Some(0));
        let listed = manager.restore_with("clients", RestoreInputs::default(), seeds(vec![1; 4]));
        let listed = step("it is activated", listed).await.expect("the list");
        let accts: Vec<_> = listed.iter().map(|r| r.acct).collect();
        assert_eq!(accts, [made[0], made[2]]);

        let moves = vec![
            (made[0], DEFAULT_PROFILE.to_owned()),
            (made[2], "home".to_owned()),
        ];
        let written = manager.move_accounts(moves);
        assert_eq!(step("moved", written).await, Ok(Written::Yes));
        assert_eq!(on_disk(), [DEFAULT_PROFILE, DEFAULT_PROFILE, "home"]);

        // A registry that cannot be written is as it was.
        let sealed = temp.data().join("accounts.enc");
        let kept = std::fs::read(&sealed).expect("the registry");
        std::fs::remove_file(&sealed).expect("deleted");
        std::fs::create_dir(&sealed).expect("a folder in its place");
        let written = manager.rename_profile("home", "away");
        assert_eq!(step("not told", written).await, Ok(Written::Unknown));
        assert_eq!(manager.accounts_in("home"), Some(1));
        std::fs::remove_dir(&sealed).expect("deleted");
        std::fs::write(&sealed, kept).expect("put back");
        assert_eq!(on_disk(), [DEFAULT_PROFILE, DEFAULT_PROFILE, "home"]);
    });
}

/// D134: disconnecting a profile stops its accounts together, except one its
/// settings spread, which stops after its own delay; the profile has stopped
/// once the last has.
#[test]
fn a_disconnected_profiles_accounts_stop_together_or_after_their_own_delay() {
    use kyubi_matrix::account::actor::ActorGone;

    /// Answers a stop at once, and says when it was asked.
    struct Stopping(AcctId, mpsc::UnboundedSender<(AcctId, Instant)>);
    impl AccountHandle for Stopping {
        fn acct(&self) -> AcctId {
            self.0
        }
        fn command(&self, command: Command) -> Result<(), ActorGone> {
            if let Command::Stop { done } = command {
                let _heard = self.1.send((self.0, Instant::now()));
                let _answered = done.send(());
            }
            Ok(())
        }
        fn busy(&self) -> usize {
            0
        }
    }

    run(async {
        let temp = Temp::new("disconnect");
        let store = Arc::new(MemoryStore::default());
        let manager = manager(&temp, &store, &[]);
        let (told, mut stops) = mpsc::unbounded_channel();
        let accts = [
            AcctId::new_random(),
            AcctId::new_random(),
            AcctId::new_random(),
        ];
        let accounts = accts
            .iter()
            .map(|acct| Arc::new(Stopping(*acct, told.clone())) as Arc<dyn AccountHandle>)
            .collect();
        let begun = Instant::now();
        let ended = manager.deactivate(
            DEFAULT_PROFILE,
            accounts,
            &RestoreInputs {
                max_secs: 3,
                spread: HashSet::from([accts[1]]),
                ..RestoreInputs::default()
            },
            // 6 modulo 4 (0 to 3 s) is 2 s.
            seeds(vec![7, 6, 7]),
        );
        step("the last account stops", ended).await.expect("told");
        assert!(begun.elapsed() >= Duration::from_secs(2));
        stops.close();
        let mut at = Vec::new();
        while let Some(stop) = stops.recv().await {
            at.push(stop);
        }
        assert_eq!(at.len(), 3);
        for (acct, when) in at {
            let after = when.duration_since(begun);
            if acct == accts[1] {
                assert!(after >= Duration::from_secs(2), "{after:?}");
            } else {
                assert!(after < Duration::from_secs(1), "{after:?}");
            }
        }
    });
}

/// The room list's answer: one joined room, named, in the `all_rooms` list.
pub(crate) fn one_room() -> serde_json::Value {
    json!({
        "pos": "1",
        "lists": { "all_rooms": { "count": 1 } },
        "rooms": {
            "!restored:hs.test": {
                "name": "Restored room",
                "initial": true,
                "required_state": [],
                "timeline": [],
            }
        },
    })
}

/// The names in an account's room list after `diffs`.
fn apply_rooms(
    names: &mut Vec<String>,
    diffs: Vec<eyeball_im::VectorDiff<kyubi_matrix::account::rows::RoomEntry>>,
) {
    let mut list: eyeball_im::Vector<String> = names.iter().cloned().collect();
    for diff in diffs {
        diff.map(|entry| entry.name).apply(&mut list);
    }
    *names = list.into_iter().collect();
}

/// NP-4: with `network.tor.required` on, the account manager neither starts a
/// restored `direct` account nor adds one, each says why, and nothing
/// reaches the server.
#[test]
fn require_tor_keeps_direct_accounts_from_starting_or_being_added() {
    run(async {
        let temp = Temp::new("require-tor");
        let store = Arc::new(MemoryStore::default());
        let server = MatrixMockServer::new().await;
        let homeserver = server.uri();
        let book = AccountBook::open(store.as_ref(), &temp.data()).expect("book");
        let acct = AcctId::new_random();
        StoreKey::create(store.as_ref(), acct).expect("store key");
        store
            .set(
                SecretName::Session(acct),
                &session().to_bytes().expect("session bytes"),
            )
            .expect("session");
        book.add(acct, &homeserver, NetworkPolicy::Direct, DEFAULT_PROFILE)
            .expect("entry");
        drop(book);

        let manager = manager(&temp, &store, std::slice::from_ref(&homeserver));
        let mut listed = step(
            "the restore lists",
            manager.restore_with(
                DEFAULT_PROFILE,
                RestoreInputs {
                    accounts: HashMap::from([(acct, ClientSettings::default())]),
                    ..RestoreInputs::default()
                },
                seeds(vec![1, 2]),
            ),
        )
        .await
        .expect("the list");
        let restored = listed.first_mut().expect("the account");
        let told = step("the account is refused", async {
            let mut told = false;
            loop {
                match restored.events.recv().await.expect("the account answers") {
                    AccountEvent::TorRequired => told = true,
                    AccountEvent::State(AccountState::Stopped) => return told,
                    _ => {}
                }
            }
        })
        .await;
        assert!(told, "the reason comes before the account stops");

        // The default profile let `direct` accounts in when kyubi started;
        // the setting was turned on since.
        manager.require_tor(DEFAULT_PROFILE);
        for profile in ["unresolved", DEFAULT_PROFILE] {
            let refused = step(
                "the login is refused",
                manager.add_password(PasswordLogin {
                    homeserver: homeserver.clone(),
                    user: "restore".to_owned(),
                    password: "synthetic".to_owned(),
                    profile: profile.to_owned(),
                }),
            )
            .await
            .expect("answered");
            assert!(
                matches!(
                    refused,
                    Err(AddFailed {
                        error: AddError::TorRequired,
                        left: Left::Nothing
                    })
                ),
                "a new account of the {profile} profile is refused"
            );
        }
        let requests = server
            .server()
            .received_requests()
            .await
            .unwrap_or_default();
        assert!(requests.is_empty(), "nothing reached the server");
    });
}

/// Listens on a port of the loopback address `host` and counts what
/// connects there, answering nothing: the URL and the count.
async fn silent(host: &str) -> (String, Arc<std::sync::atomic::AtomicUsize>) {
    let listener = tokio::net::TcpListener::bind(format!("{host}:0"))
        .await
        .expect("the loopback address is there");
    let port = listener.local_addr().expect("address").port();
    let hits = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counted = Arc::clone(&hits);
    tokio::spawn(async move {
        while let Ok((socket, _)) = listener.accept().await {
            counted.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            drop(socket);
        }
    });
    (format!("http://{host}:{port}"), hits)
}

/// D134: only the accounts of a profile that was activated reach their
/// homeservers. The account of the other one connects nowhere while the
/// first goes about its start, and does once its own profile is activated.
#[test]
fn an_inactive_profiles_account_connects_nowhere() {
    use std::sync::atomic::Ordering::SeqCst;

    run(async {
        let temp = Temp::new("nowhere");
        let store = Arc::new(MemoryStore::default());
        let book = AccountBook::open(store.as_ref(), &temp.data()).expect("book");
        let mut servers = Vec::new();
        let mut accounts = HashMap::new();
        for profile in [DEFAULT_PROFILE, "other"] {
            let (url, hits) = silent("127.0.0.1").await;
            let acct = AcctId::new_random();
            StoreKey::create(store.as_ref(), acct).expect("store key");
            store
                .set(
                    SecretName::Session(acct),
                    &session().to_bytes().expect("session bytes"),
                )
                .expect("session");
            book.add(acct, &url, NetworkPolicy::Direct, profile)
                .expect("entry");
            accounts.insert(acct, direct());
            servers.push((url, hits));
        }
        drop(book);
        let urls: Vec<String> = servers.iter().map(|(url, _)| url.clone()).collect();
        let manager = manager(&temp, &store, &urls);
        let activate = |profile: &'static str, reaches: usize| {
            let inputs = RestoreInputs {
                accounts: accounts.clone(),
                ..RestoreInputs::default()
            };
            let listed = manager.restore_with(profile, inputs, seeds(vec![1, 2]));
            let hits = Arc::clone(&servers[reaches].1);
            async move {
                let listed = step("the restore lists", listed).await.expect("the list");
                step("the account reaches its server", async {
                    while hits.load(SeqCst) == 0 {
                        tokio::time::sleep(Duration::from_millis(20)).await;
                    }
                })
                .await;
                listed
            }
        };
        let _first = activate(DEFAULT_PROFILE, 0).await;
        // Long enough for what an account's start does without a delay.
        tokio::time::sleep(Duration::from_millis(500)).await;
        assert_eq!(servers[1].1.load(SeqCst), 0, "of the other profile");
        let _second = activate("other", 1).await;
    });
}

/// An account that still waits for its start delay never connects once its
/// profile is disconnected, however long its own stop delay is, nor once
/// kyubi quits.
#[test]
fn a_waiting_account_never_starts_after_a_disconnect_or_a_quit() {
    use std::sync::atomic::Ordering::SeqCst;

    run(async {
        for quits in [false, true] {
            let temp = Temp::new("waits");
            let store = Arc::new(MemoryStore::default());
            let (url, hits) = silent("127.0.0.1").await;
            let book = AccountBook::open(store.as_ref(), &temp.data()).expect("book");
            let acct = AcctId::new_random();
            StoreKey::create(store.as_ref(), acct).expect("store key");
            store
                .set(
                    SecretName::Session(acct),
                    &session().to_bytes().expect("session bytes"),
                )
                .expect("session");
            book.add(acct, &url, NetworkPolicy::Direct, DEFAULT_PROFILE)
                .expect("entry");
            drop(book);
            let manager = manager(&temp, &store, std::slice::from_ref(&url));
            let inputs = RestoreInputs {
                max_secs: 3,
                spread: HashSet::from([acct]),
                accounts: HashMap::from([(acct, direct())]),
                modes: None,
                exits: HashMap::new(),
            };
            // 1 s before it starts, and 3 s before it would stop.
            let listed = step(
                "the restore lists",
                manager.restore_with(DEFAULT_PROFILE, inputs.clone(), seeds(vec![1, 2])),
            )
            .await
            .expect("the list");
            assert_eq!(listed[0].wait, Some(1));
            let begun = Instant::now();
            let mut kept = Vec::new();
            for restored in listed {
                kept.push(Arc::new(restored.handle) as Arc<dyn AccountHandle>);
            }
            if quits {
                manager.close();
            } else {
                let ended = manager.deactivate(
                    DEFAULT_PROFILE,
                    std::mem::take(&mut kept),
                    &inputs,
                    seeds(vec![3]),
                );
                step("it stops", ended).await.expect("told");
                assert!(begun.elapsed() < Duration::from_secs(1), "at once");
            }
            tokio::time::sleep(Duration::from_millis(1800)).await;
            assert_eq!(hits.load(SeqCst), 0, "quits: {quits}");
        }
    });
}

/// D43 and D145: `network.connections.ipv4_only` reaches the client of the
/// account it was resolved for and no other. A homeserver that is only on
/// IPv6 stands for the route outside an IPv4-only VPN: the login into the
/// profile with the setting on and the restored account with it on never
/// reach it, and the same login and account with it off do.
#[test]
fn each_account_keeps_to_ipv4_by_its_own_setting() {
    use std::sync::atomic::Ordering::SeqCst;

    run(async {
        let temp = Temp::new("ipv4-only");
        let store = Arc::new(MemoryStore::default());
        let (bound_url, bound_hits) = silent("[::1]").await;
        let (any_url, any_hits) = silent("[::1]").await;
        let ipv4 = ClientSettings {
            ipv4_only: true,
            ..direct()
        };
        let book = AccountBook::open(store.as_ref(), &temp.data()).expect("book");
        let mut accounts = HashMap::new();
        for (url, own) in [(&bound_url, ipv4), (&any_url, direct())] {
            let acct = AcctId::new_random();
            StoreKey::create(store.as_ref(), acct).expect("store key");
            store
                .set(
                    SecretName::Session(acct),
                    &session().to_bytes().expect("session bytes"),
                )
                .expect("session");
            book.add(acct, url, NetworkPolicy::Direct, DEFAULT_PROFILE)
                .expect("entry");
            accounts.insert(acct, own);
        }
        drop(book);
        let manager = manager(&temp, &store, &[bound_url.clone(), any_url.clone()])
            .with_profile("ipv4", ipv4);

        for (profile, url) in [("ipv4", &bound_url), (DEFAULT_PROFILE, &any_url)] {
            let refused = step(
                "the login fails",
                manager.add_password(PasswordLogin {
                    homeserver: url.clone(),
                    user: "restore".to_owned(),
                    password: "synthetic".to_owned(),
                    profile: profile.to_owned(),
                }),
            )
            .await
            .expect("answered");
            assert!(refused.is_err(), "nothing answers there");
        }
        assert_eq!(bound_hits.load(SeqCst), 0, "a login kept to IPv4");
        let logged_in = any_hits.load(SeqCst);
        assert!(logged_in > 0, "a login may use IPv6");

        let _listed = step(
            "the restore lists",
            manager.restore_with(
                DEFAULT_PROFILE,
                RestoreInputs {
                    accounts,
                    ..RestoreInputs::default()
                },
                seeds(vec![1, 2, 3, 4]),
            ),
        )
        .await
        .expect("the list");
        step("the other account reaches its server", async {
            while any_hits.load(SeqCst) == logged_in {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await;
        // Both accounts started together; the bound one has had its turn.
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert_eq!(bound_hits.load(SeqCst), 0, "an account kept to IPv4");
    });
}

/// EG-29: "IPv4 only" also decides how certificates are checked, and an
/// account with it on reaches a homeserver that is there over IPv4.
#[test]
fn an_account_kept_to_ipv4_reaches_a_server_on_ipv4() {
    run(async {
        let temp = Temp::new("ipv4-reaches");
        let store = Arc::new(MemoryStore::default());
        let (url, hits) = silent("127.0.0.1").await;
        let ipv4 = ClientSettings {
            ipv4_only: true,
            ..direct()
        };
        let manager = manager(&temp, &store, std::slice::from_ref(&url)).with_profile("ipv4", ipv4);
        let refused = step(
            "the login fails",
            manager.add_password(PasswordLogin {
                homeserver: url,
                user: "restore".to_owned(),
                password: "synthetic".to_owned(),
                profile: "ipv4".to_owned(),
            }),
        )
        .await
        .expect("answered");
        assert!(refused.is_err(), "nothing answers there");
        assert!(hits.load(std::sync::atomic::Ordering::SeqCst) > 0);
    });
}

/// NP-4, D145: a restored account the restore's inputs do not name takes
/// its own profile's settings, not the default profile's: in a profile the
/// manager was never told of it is refused.
#[test]
fn an_account_without_inputs_takes_its_own_profiles_settings() {
    run(async {
        let temp = Temp::new("own-profile");
        let store = Arc::new(MemoryStore::default());
        let (url, hits) = silent("127.0.0.1").await;
        let book = AccountBook::open(store.as_ref(), &temp.data()).expect("book");
        let acct = AcctId::new_random();
        StoreKey::create(store.as_ref(), acct).expect("store key");
        store
            .set(
                SecretName::Session(acct),
                &session().to_bytes().expect("session bytes"),
            )
            .expect("session");
        book.add(acct, &url, NetworkPolicy::Direct, "unresolved")
            .expect("entry");
        drop(book);
        let manager = manager(&temp, &store, std::slice::from_ref(&url));
        let mut listed = step(
            "the restore lists",
            manager.restore_with("unresolved", RestoreInputs::default(), seeds(vec![1, 2])),
        )
        .await
        .expect("the list");
        let events = &mut listed.first_mut().expect("the account").events;
        step("the account is refused", async {
            while !matches!(events.recv().await, Some(AccountEvent::TorRequired)) {}
        })
        .await;
        assert_eq!(hits.load(std::sync::atomic::Ordering::SeqCst), 0);
    });
}

/// A login the server refuses leaves nothing, on the server or here. One it
/// accepts is kept, whatever fails after its identity may have been
/// published (AA-2): the account is there, stopped, and "try again" would
/// add another device.
#[test]
fn a_refused_add_leaves_nothing_and_an_accepted_one_is_kept() {
    use matrix_sdk::test_utils::wiremock::matchers::{method, path};
    use matrix_sdk::test_utils::wiremock::{Mock, Request, ResponseTemplate};
    use std::sync::atomic::{AtomicBool, Ordering};

    run(async {
        for accepts in [false, true] {
            let temp = Temp::new("accepted");
            let store = Arc::new(MemoryStore::default());
            let server = MatrixMockServer::new().await;
            // The server stops saying what it supports once it has answered
            // the login, so the account's own client cannot be built.
            let answered = Arc::new(AtomicBool::new(false));
            let gone = Arc::clone(&answered);
            Mock::given(method("GET"))
                .and(path("/_matrix/client/versions"))
                .respond_with(move |_: &Request| {
                    if gone.load(Ordering::SeqCst) {
                        ResponseTemplate::new(404)
                    } else {
                        ResponseTemplate::new(200).set_body_json(json!({
                            "versions": ["v1.11"],
                            "unstable_features": { "org.matrix.simplified_msc3575": true }
                        }))
                    }
                })
                .mount(server.server())
                .await;
            Mock::given(method("POST"))
                .and(path("/_matrix/client/v3/login"))
                .respond_with(move |_: &Request| {
                    answered.store(true, Ordering::SeqCst);
                    if accepts {
                        ResponseTemplate::new(200).set_body_json(json!({
                            "user_id": "@restore:example.org",
                            "access_token": "synthetic-token",
                            "device_id": "SYNTHETIC"
                        }))
                    } else {
                        ResponseTemplate::new(403).set_body_json(json!({
                            "errcode": "M_FORBIDDEN",
                            "error": "synthetic"
                        }))
                    }
                })
                .mount(server.server())
                .await;
            let homeserver = server.uri();
            let ended = step(
                "the add ends",
                manager(&temp, &store, std::slice::from_ref(&homeserver)).add_password(
                    PasswordLogin {
                        homeserver: homeserver.clone(),
                        user: "restore".to_owned(),
                        password: "synthetic".to_owned(),
                        profile: DEFAULT_PROFILE.to_owned(),
                    },
                ),
            )
            .await
            .expect("answered");
            let registry = AccountBook::open(store.as_ref(), &temp.data())
                .expect("book")
                .registry()
                .expect("registry");
            let secrets = store.entries.lock().unwrap().len();
            match ended {
                Err(refused) => {
                    assert!(!accepts);
                    assert_eq!(refused.failure(), AddFailure::Credentials);
                    assert_eq!(refused.left, Left::Nothing);
                    assert_eq!(registry.accounts.len(), 0);
                    assert_eq!(secrets, 1, "the state key alone");
                    let left =
                        std::fs::read_dir(temp.data().join("accounts")).map_or(0, Iterator::count);
                    assert_eq!(left, 0, "no directory of the account");
                }
                Ok(mut started) => {
                    assert!(accepts);
                    assert_eq!(registry.accounts.len(), 1);
                    step("the account is stopped", async {
                        while !matches!(
                            started.events.recv().await,
                            Some(AccountEvent::State(AccountState::Stopped))
                        ) {}
                    })
                    .await;
                }
            }
        }
    });
}

/// A login that gives another user than the whole user ID that was typed
/// adds no account: the new device is signed out again and the add is told
/// as such, or as another user still signed in when the server does not
/// take the logout. Nothing is made on the other user's account, though it
/// has no cross-signing identity and the server would take one. The same
/// user in other letter case is the one typed, and gets an identity.
#[test]
fn a_login_as_another_user_is_signed_out_again() {
    use matrix_sdk::test_utils::wiremock::matchers::{method, path};
    use matrix_sdk::test_utils::wiremock::{Mock, Request, ResponseTemplate};
    use std::sync::atomic::{AtomicUsize, Ordering};

    run(async {
        for (typed, logout, wanted, logouts) in [
            ("@someone.else:example.org", 200, Some(Left::Nothing), 1),
            ("@someone.else:example.org", 500, Some(Left::Device), 1),
            ("@Restore:example.org", 200, None, 0),
        ] {
            let temp = Temp::new("other-user");
            let store = Arc::new(MemoryStore::default());
            let server = MatrixMockServer::new().await;
            server
                .mock_versions()
                .with_simplified_sliding_sync()
                .ok()
                .mount()
                .await;
            server.mock_who_am_i().ok().mount().await;
            Mock::given(method("POST"))
                .and(path("/_matrix/client/v3/login"))
                .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                    "user_id": "@restore:example.org",
                    "access_token": "synthetic-token",
                    "device_id": "SYNTHETIC"
                })))
                .mount(server.server())
                .await;
            let empty = |body| ResponseTemplate::new(200).set_body_json(body);
            for (keys, body) in [
                ("query", json!({ "device_keys": {}, "failures": {} })),
                ("upload", json!({ "one_time_key_counts": {} })),
                ("signatures/upload", json!({ "failures": {} })),
            ] {
                Mock::given(method("POST"))
                    .and(path(format!("/_matrix/client/v3/keys/{keys}")))
                    .respond_with(empty(body))
                    .mount(server.server())
                    .await;
            }
            let identities = Arc::new(AtomicUsize::new(0));
            let made = Arc::clone(&identities);
            Mock::given(method("POST"))
                .and(path("/_matrix/client/v3/keys/device_signing/upload"))
                .respond_with(move |_: &Request| {
                    made.fetch_add(1, Ordering::SeqCst);
                    ResponseTemplate::new(200).set_body_json(json!({}))
                })
                .mount(server.server())
                .await;
            let asked = Arc::new(AtomicUsize::new(0));
            let seen = Arc::clone(&asked);
            Mock::given(method("POST"))
                .and(path("/_matrix/client/v3/logout"))
                .respond_with(move |_: &Request| {
                    seen.fetch_add(1, Ordering::SeqCst);
                    ResponseTemplate::new(logout).set_body_json(json!({}))
                })
                .mount(server.server())
                .await;
            let homeserver = server.uri();
            let added = step(
                "the add is answered",
                manager(&temp, &store, std::slice::from_ref(&homeserver)).add_password(
                    PasswordLogin {
                        homeserver: homeserver.clone(),
                        user: typed.to_owned(),
                        password: "synthetic".to_owned(),
                        profile: DEFAULT_PROFILE.to_owned(),
                    },
                ),
            )
            .await
            .expect("answered");
            match added {
                Ok(started) => {
                    assert_eq!(wanted, None, "{typed} {logout}");
                    assert_eq!(started.user_id.as_deref(), Some("@restore:example.org"));
                    stop("the added actor stops", &started.handle).await;
                }
                Err(e) => {
                    assert_eq!(e.failure(), AddFailure::OtherUser);
                    assert_eq!(Some(e.left), wanted, "{typed} {logout}");
                }
            }
            let asked = asked.load(Ordering::SeqCst);
            if logouts == 0 {
                assert_eq!(asked, 0, "the device is kept");
                assert_ne!(identities.load(Ordering::SeqCst), 0, "an identity is made");
            } else {
                assert_ne!(asked, 0, "the device is signed out");
                assert_eq!(
                    identities.load(Ordering::SeqCst),
                    0,
                    "nothing is made on the other user's account"
                );
            }
        }
    });
}

/// D233: kyubi quits at any moment of an account's start without the process
/// aborting or hanging. The moments are spread over twice what a start took.
#[test]
fn quitting_while_an_account_starts_does_not_abort() {
    run(async {
        let temp = Temp::new("quit-starting");
        let store = Arc::new(MemoryStore::default());
        let server = MatrixMockServer::new().await;
        server
            .mock_versions()
            .with_simplified_sliding_sync()
            .ok()
            .mount()
            .await;
        server.mock_login().ok().mount().await;
        server.mock_who_am_i().ok().mount().await;
        server.mock_sliding_sync().ok_json(one_room()).mount().await;
        let homeserver = server.uri();
        let first = manager(&temp, &store, std::slice::from_ref(&homeserver));
        let started = step(
            "the account is added",
            first.add_password(PasswordLogin {
                homeserver: homeserver.clone(),
                user: "restore".to_owned(),
                password: "synthetic".to_owned(),
                profile: DEFAULT_PROFILE.to_owned(),
            }),
        )
        .await
        .expect("answered")
        .expect("the account is added");
        stop("the added actor stops", &started.handle).await;
        drop((started, first));

        let restore = async || {
            let manager = Arc::new(manager(&temp, &store, std::slice::from_ref(&homeserver)));
            let listed = step(
                "the restore lists",
                manager.restore_with(DEFAULT_PROFILE, RestoreInputs::default(), seeds(vec![3, 4])),
            )
            .await
            .expect("the list");
            (manager, listed)
        };
        let quit = async |manager: Arc<Manager>| {
            let quitting = tokio::task::spawn_blocking(move || manager.end());
            step("the quit ends", quitting).await.expect("no panic");
        };
        let begun = Instant::now();
        let (manager, mut listed) = restore().await;
        step("the account runs", async {
            while !matches!(
                listed[0].events.recv().await.expect("the actor runs"),
                AccountEvent::Rooms(_)
            ) {}
        })
        .await;
        let took = begun.elapsed();
        quit(manager).await;
        for part in 0..12 {
            let (manager, _listed) = restore().await;
            tokio::time::sleep(took * part / 6).await;
            quit(manager).await;
        }
    });
}

/// Q71 and the state-at-rest item: an account added through the account
/// manager restores after a restart, with its stores opened under its own
/// key, while its server is gone: the client is built from the store's
/// `/versions` answer, and the room list shows the rooms the store holds.
#[test]
fn an_added_account_restores_offline_with_its_stored_rooms() {
    run(async {
        let temp = Temp::new("offline");
        let store = Arc::new(MemoryStore::default());
        let server = MatrixMockServer::new().await;
        server
            .mock_versions()
            .with_simplified_sliding_sync()
            .ok()
            .mount()
            .await;
        server.mock_login().ok().mount().await;
        server.mock_who_am_i().ok().mount().await;
        server.mock_sliding_sync().ok_json(one_room()).mount().await;
        let homeserver = server.uri();

        let first = manager(&temp, &store, std::slice::from_ref(&homeserver));
        let started = step(
            "the account is added",
            first.add_password(PasswordLogin {
                homeserver: homeserver.clone(),
                user: "restore".to_owned(),
                password: "synthetic".to_owned(),
                profile: DEFAULT_PROFILE.to_owned(),
            }),
        )
        .await
        .expect("answered")
        .expect("the account is added");
        let acct = started.acct;
        let mut events = started.events;
        // The UI asks for the server facts when an account starts; reading them
        // with the account's token keeps `/versions` in its store.
        started
            .handle
            .command(Command::RefreshServerFacts {
                policy: kyubi_core::egress::NetworkPolicy::Direct,
                capabilities: Vec::new(),
            })
            .expect("the actor runs");
        let mut names = Vec::new();
        let mut facts = false;
        step("the room is listed and the facts read", async {
            while !facts || names.is_empty() {
                match events.recv().await.expect("the actor runs") {
                    AccountEvent::Rooms(diffs) => apply_rooms(&mut names, diffs),
                    AccountEvent::ServerFacts(_) => facts = true,
                    _ => {}
                }
            }
        })
        .await;
        let listed_before = names.clone();
        stop("the added actor stops", &started.handle).await;
        drop((events, started.handle, first));
        // The server is gone: nothing answers at its address any more.
        drop(server);

        let second = manager(&temp, &store, std::slice::from_ref(&homeserver));
        let mut listed = step(
            "the restore lists",
            second.restore_with(DEFAULT_PROFILE, RestoreInputs::default(), seeds(vec![3, 4])),
        )
        .await
        .expect("the list");
        assert_eq!(listed.len(), 1);
        let restored = &mut listed[0];
        assert_eq!(restored.acct, acct);
        assert_eq!(restored.state, AccountState::Starting);
        let mut names = Vec::new();
        let mut states = Vec::new();
        step("the restored account lists its stored room", async {
            while names.is_empty() {
                match restored.events.recv().await.expect("the actor runs") {
                    AccountEvent::Rooms(diffs) => apply_rooms(&mut names, diffs),
                    AccountEvent::State(state) => states.push(state),
                    _ => {}
                }
            }
        })
        .await;
        // The room is the same one, read from the store; its name is not compared:
        // the SDK computes a display name ("Empty Room") from the stored state,
        // where the first listing, before that computation, carried "".
        assert_eq!(
            names.len(),
            listed_before.len(),
            "the same rooms, from the store: {names:?} after {listed_before:?}"
        );
        assert!(
            !states.contains(&AccountState::Stopped)
                && !states.contains(&AccountState::Unsupported),
            "the client was built and the actor started"
        );
        // The room list can arrive before the restore has spawned the actor
        // itself, and a runtime that shuts down while the restore spawns it
        // aborts the process (TODO.md, "An account still starting at exit").
        // A command waits until the actor runs, so its answer ends the test
        // with no restore in flight.
        stop("the restored actor stops", &restored.handle).await;
    });
}

/// NP-4, B266: `network.tor.required` turned on while a login without Tor
/// waits for the server ends the login at once: it is refused, no sync
/// follows, and no account is added.
#[test]
fn requiring_tor_ends_a_login_under_way() {
    run(async {
        let temp = Temp::new("tor-login");
        let store = Arc::new(MemoryStore::default());
        let server = MatrixMockServer::new().await;
        server
            .mock_versions()
            .with_simplified_sliding_sync()
            .ok()
            .mount()
            .await;
        Mock::given(method("POST"))
            .and(path_regex("/login$"))
            .respond_with(ResponseTemplate::new(200).set_delay(Duration::from_secs(60)))
            .mount(server.server())
            .await;
        let homeserver = server.uri();
        let manager = manager(&temp, &store, std::slice::from_ref(&homeserver));
        let answer = manager.add_password(PasswordLogin {
            homeserver: homeserver.clone(),
            user: "restore".to_owned(),
            password: "synthetic".to_owned(),
            profile: DEFAULT_PROFILE.to_owned(),
        });
        let logins = async || {
            let requests = server.server().received_requests().await;
            let requests = requests.expect("wiremock records requests");
            let of = |end: &str| {
                requests
                    .iter()
                    .filter(|r| r.method.as_str() == "POST" && r.url.path().ends_with(end))
                    .count()
            };
            (of("/login"), of("/sync"))
        };
        step("the login reaches the server", async {
            while logins().await.0 == 0 {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await;

        let asked = tokio::time::Instant::now();
        manager.require_tor(DEFAULT_PROFILE);
        let refused = step("the login ends", answer).await.expect("answered");
        // The server may have made the device, and nothing asks it.
        assert!(matches!(
            refused,
            Err(AddFailed {
                error: AddError::TorRequired,
                left: Left::Unknown
            })
        ));
        let took = asked.elapsed();
        assert!(took < Duration::from_secs(10), "refused after {took:?}");
        tokio::time::sleep(Duration::from_millis(500)).await;
        assert_eq!(logins().await, (1, 0), "nothing more was sent");
    });
}

/// Whether a sliding-sync request `server` received asked for the MSC4308
/// thread subscriptions extension.
async fn asked_for_thread_subscriptions(server: &MatrixMockServer) -> bool {
    server
        .server()
        .received_requests()
        .await
        .unwrap_or_default()
        .iter()
        .filter(|r| r.url.path().ends_with("simplified_msc3575/sync"))
        .filter_map(|r| serde_json::from_slice::<serde_json::Value>(&r.body).ok())
        .any(|body| {
            body["extensions"]["io.element.msc4308.thread_subscriptions"]["enabled"].as_bool()
                == Some(true)
        })
}

/// Adds an account through `first` and waits until it has synced once,
/// each a named [`step`]: the first half of a test that then stops the
/// actor and restores the account.
pub(crate) async fn add_synced(first: &Manager, homeserver: &str) -> (AcctId, ActorHandle, Events) {
    let started = step(
        "the account is added",
        first.add_password(PasswordLogin {
            homeserver: homeserver.to_owned(),
            user: "restore".to_owned(),
            password: "synthetic".to_owned(),
            profile: DEFAULT_PROFILE.to_owned(),
        }),
    )
    .await
    .expect("answered")
    .expect("the account is added");
    let acct = started.acct;
    let mut events = started.events;
    // Synced once, as the other restore tests have it before they stop.
    step("the account syncs", async {
        loop {
            if let AccountEvent::Rooms(_) = events.recv().await.expect("the actor runs") {
                break;
            }
        }
    })
    .await;
    (acct, started.handle, events)
}

/// Stops an actor through a command and waits for its answer, as the step
/// `name`. A test stops each actor it started before it ends, so no restore
/// is in flight when the runtime shuts down (TODO.md, "An account still
/// starting at exit").
pub(crate) async fn stop(name: &str, handle: &impl AccountHandle) {
    let (done, stopped) = oneshot::channel();
    handle
        .command(Command::Stop { done })
        .expect("the actor runs");
    step(name, stopped).await.expect("the actor stopped");
}

/// The restore builds each account's client with the settings resolved in
/// the account's own context, not the profile's (TODO.md, threads at
/// restore): an account added while the manager's threading, the window's
/// profile's, is off syncs without the thread subscriptions extension, and
/// restored with its own resolution, subscriptions on, its client asks for
/// it from a server that advertises `org.matrix.msc4306`.
#[test]
fn a_restored_account_builds_its_client_with_its_own_threading() {
    run(async {
        let temp = Temp::new("threading");
        let store = Arc::new(MemoryStore::default());
        let server = MatrixMockServer::new().await;
        server
            .mock_versions()
            .with_simplified_sliding_sync()
            .with_thread_subscriptions()
            .ok()
            .mount()
            .await;
        server.mock_login().ok().mount().await;
        server.mock_who_am_i().ok().mount().await;
        server.mock_sliding_sync().ok_json(one_room()).mount().await;
        let homeserver = server.uri();

        let first = manager(&temp, &store, std::slice::from_ref(&homeserver));
        let (acct, handle, events) = add_synced(&first, &homeserver).await;
        assert!(
            !asked_for_thread_subscriptions(&server).await,
            "the profile's threading has no subscriptions"
        );
        stop("the added actor stops", &handle).await;
        drop((events, handle, first));

        let own = ClientSettings {
            key_exchange: kyubi_matrix::account::KeyExchange::default(),
            require_tor: false,
            ipv4_only: false,
            backup_download: BackupDownload::Once,
            receive_from: ReceiveFrom::default(),
            send_to: SendTo::CrossSignedDevices,
            threading: Threading::On {
                subscriptions: true,
            },
        };
        let second = manager(&temp, &store, std::slice::from_ref(&homeserver));
        let listed = step(
            "the restore lists",
            second.restore_with(
                DEFAULT_PROFILE,
                RestoreInputs {
                    accounts: HashMap::from([(acct, own)]),
                    ..RestoreInputs::default()
                },
                seeds(vec![3, 4]),
            ),
        )
        .await
        .expect("the list");
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].state, AccountState::Starting);
        step("the restored client asks for thread subscriptions", async {
            while !asked_for_thread_subscriptions(&server).await {
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        })
        .await;
        stop("the restored actor stops", &listed[0].handle).await;
    });
}

/// The key pool's record of the `security.encryption.receive_from` `acct`'s client
/// was built with, once its actor has taken its seat, as the step `name`.
async fn pooled_receive_from(name: &str, pool: &KeyPool, acct: AcctId) -> ReceiveFrom {
    step(name, async {
        loop {
            if let Some(receive_from) = pool.receive_from(acct) {
                return receive_from;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
}

/// The restore builds each account with the `security.encryption.receive_from`
/// resolved in its own context (TODO.md, "`security.encryption.receive_from` as a
/// registered setting"): an account added while the manager's value, the
/// window's, is the default restarts `cross-signed` when its own settings
/// say so. The actor takes its seat in the key pool with the value read
/// back from the built client's decryption settings, so the pool's record
/// shows what the client was built with.
#[test]
fn a_restored_account_is_built_with_its_own_receive_from() {
    run(async {
        let temp = Temp::new("receive-from");
        let store = Arc::new(MemoryStore::default());
        let server = MatrixMockServer::new().await;
        server
            .mock_versions()
            .with_simplified_sliding_sync()
            .ok()
            .mount()
            .await;
        server.mock_login().ok().mount().await;
        server.mock_who_am_i().ok().mount().await;
        server.mock_sliding_sync().ok_json(one_room()).mount().await;
        let homeserver = server.uri();

        let first = manager(&temp, &store, std::slice::from_ref(&homeserver));
        let (acct, handle, events) = add_synced(&first, &homeserver).await;
        assert_eq!(
            pooled_receive_from("the added actor takes its seat", first.key_pool(), acct).await,
            ReceiveFrom::AnyDevice,
            "a new login takes its profile's value, the default since D135"
        );
        stop("the added actor stops", &handle).await;
        drop((events, handle, first));

        let own = ClientSettings {
            key_exchange: kyubi_matrix::account::KeyExchange::default(),
            require_tor: false,
            ipv4_only: false,
            backup_download: BackupDownload::Once,
            receive_from: ReceiveFrom::CrossSigned,
            send_to: SendTo::CrossSignedDevices,
            threading: Threading::Off,
        };
        // The pool knows the registry's accounts only when it is given to
        // the manager after they are recorded, as the app does.
        let second =
            manager(&temp, &store, std::slice::from_ref(&homeserver)).with_key_pool(KeyPool::new());
        let listed = step(
            "the restore lists",
            second.restore_with(
                DEFAULT_PROFILE,
                RestoreInputs {
                    accounts: HashMap::from([(acct, own)]),
                    ..RestoreInputs::default()
                },
                seeds(vec![5, 6]),
            ),
        )
        .await
        .expect("the list");
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].state, AccountState::Starting);
        assert_eq!(
            pooled_receive_from("the restored actor takes its seat", second.key_pool(), acct).await,
            ReceiveFrom::CrossSigned
        );
        stop("the restored actor stops", &listed[0].handle).await;
    });
}

/// What the person panel of an account says its own device gets of the
/// account's room keys, once its actor has read it.
async fn own_device_reads(handle: &ActorHandle, events: &mut Events) -> DeviceReads {
    let (done, found) = oneshot::channel();
    handle
        .command(Command::Saved(SavedCommand::Find {
            rooms: vec![SavedId::new("!restored:hs.test".to_owned())],
            threads: Vec::new(),
            people: vec![SavedId::new("@example:localhost".to_owned())],
            done,
        }))
        .expect("the actor runs");
    let found = step("the room is found", found).await.expect("answered");
    let person = PersonIn {
        room: found.rooms[0].expect("the account is in the room"),
        user: found.people[0].expect("an ID"),
    };
    handle
        .command(Command::Person(PersonCommand::Open {
            person,
            cause: Cause::Restored,
        }))
        .expect("the actor runs");
    step("the own user is read", async {
        loop {
            if let AccountEvent::Person(PersonEvent::Read {
                details: Some(details),
                ..
            }) = events.recv().await.expect("the actor runs")
            {
                assert!(details.own);
                let here = details.devices.iter().find(|device| device.this);
                return here.expect("the store has the own device").reads;
            }
        }
    })
    .await
}

/// The person panel says which devices get the keys by the
/// `security.encryption.send_to` the account's client was built with, added or
/// restored: with `cross-signed-devices`, an account without a
/// cross-signing identity can send to no device at all, and with
/// `all-devices` its own one reads.
#[test]
fn the_person_panel_goes_by_the_accounts_own_send_to() {
    run(async {
        let temp = Temp::new("send-to");
        let store = Arc::new(MemoryStore::default());
        let server = MatrixMockServer::new().await;
        server
            .mock_versions()
            .with_simplified_sliding_sync()
            .ok()
            .mount()
            .await;
        server.mock_login().ok().mount().await;
        server.mock_who_am_i().ok().mount().await;
        server.mock_sliding_sync().ok_json(one_room()).mount().await;
        let homeserver = server.uri();

        let first = manager(&temp, &store, std::slice::from_ref(&homeserver));
        let (acct, handle, mut events) = add_synced(&first, &homeserver).await;
        assert_eq!(
            own_device_reads(&handle, &mut events).await,
            DeviceReads::NothingSent(Unsent::NoOwnIdentity),
            "a new login takes its profile's value, the default"
        );
        stop("the added actor stops", &handle).await;
        drop((events, handle, first));

        let own = ClientSettings {
            send_to: SendTo::AllDevices,
            ..direct()
        };
        let second = manager(&temp, &store, std::slice::from_ref(&homeserver));
        let inputs = RestoreInputs {
            accounts: HashMap::from([(acct, own)]),
            ..RestoreInputs::default()
        };
        let listed = second.restore_with(DEFAULT_PROFILE, inputs, seeds(vec![7, 8]));
        let mut listed = step("the restore lists", listed).await.expect("the list");
        assert_eq!(listed.len(), 1);
        let restored = &mut listed[0];
        assert_eq!(
            own_device_reads(&restored.handle, &mut restored.events).await,
            DeviceReads::Reads
        );
        stop("the restored actor stops", &restored.handle).await;
    });
}

/// A secret store whose first read of an account's keys says that it
/// began and then waits to be let go, as a locked keyring makes it; every
/// other read goes straight to `inner`.
struct Gated {
    inner: Arc<MemoryStore>,
    began: Mutex<std::sync::mpsc::Sender<()>>,
    go: Mutex<std::sync::mpsc::Receiver<()>>,
    let_go: std::sync::atomic::AtomicBool,
}

impl SecretStore for Gated {
    fn kind(&self) -> kyubi_core::storage::SecretStore {
        kyubi_core::storage::SecretStore::OsKeyring
    }

    fn get(&self, name: SecretName) -> Result<Option<Zeroizing<Vec<u8>>>, StoreError> {
        let keys = matches!(name, SecretName::StoreKey(_) | SecretName::Session(_));
        if keys && !self.let_go.swap(true, std::sync::atomic::Ordering::SeqCst) {
            let _told = self
                .began
                .lock()
                .map_err(|_poison| StoreError::BadName)?
                .send(());
            let _went = self
                .go
                .lock()
                .map_err(|_poison| StoreError::BadName)?
                .recv_timeout(STEP);
        }
        self.inner.get(name)
    }

    fn set(&self, name: SecretName, value: &[u8]) -> Result<(), StoreError> {
        self.inner.set(name, value)
    }

    fn delete(&self, name: SecretName) -> Result<(), StoreError> {
        self.inner.delete(name)
    }
}

/// D110: the restore lists the registry's accounts, with their handles,
/// before any key is read, so a window's saved layout waits on no secret
/// store; what reading the keys gave comes after, once the read is let
/// go, with the state the core gives, which is also the first event.
#[test]
fn the_accounts_are_listed_before_any_key_is_read() {
    run(async {
        let temp = Temp::new("rows");
        let store = Arc::new(MemoryStore::default());
        let book = AccountBook::open(store.as_ref(), &temp.data()).expect("book");
        // A `tor` account stops at its bridge, so nothing reaches a network.
        let acct = account(&store, &book, NetworkPolicy::Tor, true);
        drop(book);
        let (began, begun) = std::sync::mpsc::channel();
        let (go, held) = std::sync::mpsc::channel();
        let gated: Arc<dyn SecretStore> = Arc::new(Gated {
            inner: Arc::clone(&store),
            began: Mutex::new(began),
            go: Mutex::new(held),
            let_go: std::sync::atomic::AtomicBool::new(false),
        });
        let book = AccountBook::open(store.as_ref(), &temp.data()).expect("book");
        let manager = Manager::new(
            tokio::runtime::Handle::current(),
            gated,
            temp.data(),
            temp.cache(),
            temp.config(),
            Vec::new(),
            Environment::Plain,
            Arc::new(book),
        )
        .with_profile(DEFAULT_PROFILE, direct());
        let listing =
            manager.activate_with(DEFAULT_PROFILE, RestoreInputs::default(), seeds(vec![1, 2]));
        let mut rows = step("the accounts are listed", listing.rows)
            .await
            .expect("the rows");
        let listed: Vec<(AcctId, AccountState)> = rows.iter().map(|r| (r.acct, r.state)).collect();
        assert_eq!(listed, [(acct, AccountState::Starting)]);
        // The key read has begun and still waits: the rows came first.
        let began = tokio::task::spawn_blocking(move || begun.recv_timeout(STEP).is_ok());
        assert!(step("the key read begins", began).await.expect("joined"));
        let mut read = listing.read;
        assert!(
            tokio::time::timeout(Duration::from_millis(200), &mut read)
                .await
                .is_err(),
            "nothing of the keys is answered while the read waits"
        );
        go.send(()).expect("the read waits");
        let read = step("the keys are read", read).await.expect("the reads");
        assert_eq!(read.len(), 1);
        assert_eq!(read[0].acct, acct);
        assert_eq!(read[0].state, AccountState::Starting);
        assert_eq!(read[0].user_id.as_deref(), Some("@restore:hs.test"));
        assert_eq!(read[0].wait, Some(0), "no delay with a bound of 0");
        let row = rows.first_mut().expect("the account");
        assert_eq!(
            next_state(&mut row.events, Duration::from_secs(5)).await,
            Some(AccountState::Starting),
            "the first event is the state the core gives"
        );
        while next_state(&mut row.events, STEP).await != Some(AccountState::WaitingForTor) {}
    });
}
