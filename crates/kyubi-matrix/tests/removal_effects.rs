// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The effects of a removal's steps (`kyubi_matrix::account::removal`),
//! driven by the core's `Removals` as the shell drives them: each against
//! temporary directories, an in-memory secret store and a fake actor
//! handle, never the user's keyring or profile. The UI's step,
//! `ClosePanels`, is reported done here without being carried out; the
//! view tests of `kyubi-ui` carry it out.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use kyubi_core::storage::{
    RemovalFacts, RemovalKind, RemovalNext, RemovalStep, RemovalTicket, Removals,
};
use kyubi_matrix::account::actor::{AccountHandle, ActorGone, Command};
use kyubi_matrix::account::removal::{self, RemovalPlaces, StepError, ticket_acct};
use kyubi_matrix::account::{AccountDirs, ClientSpec, build_client, url_parts};
use kyubi_matrix::storage::{
    AccountBook, AcctId, DEFAULT_PROFILE, NetworkPolicy, SecretName, SecretStore, StoreError,
    StoreKey,
};
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use zeroize::Zeroizing;

/// A temporary directory for one test, removed on drop.
struct Temp(PathBuf);

impl Temp {
    fn new(name: &str) -> Self {
        let mut raw = [0u8; 8];
        getrandom::fill(&mut raw).expect("randomness");
        let suffix = format!("{:016x}", u64::from_le_bytes(raw));
        let dir = std::env::temp_dir().join(format!("kyubi-removal-{name}-{suffix}"));
        std::fs::create_dir_all(&dir).expect("temp dir");
        Self(dir)
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _removed = std::fs::remove_dir_all(&self.0);
    }
}

/// An in-memory secret store.
#[derive(Default)]
struct MemoryStore {
    entries: Mutex<Vec<(String, Vec<u8>)>>,
}

impl MemoryStore {
    fn has(&self, name: SecretName) -> bool {
        self.entries
            .lock()
            .unwrap()
            .iter()
            .any(|(n, _)| *n == name.user())
    }
}

impl SecretStore for MemoryStore {
    fn kind(&self) -> kyubi_core::storage::SecretStore {
        kyubi_core::storage::SecretStore::OsKeyring
    }

    fn get(&self, name: SecretName) -> Result<Option<Zeroizing<Vec<u8>>>, StoreError> {
        Ok(self
            .entries
            .lock()
            .map_err(|_poison| StoreError::BadName)?
            .iter()
            .find(|(n, _)| *n == name.user())
            .map(|(_, v)| Zeroizing::new(v.clone())))
    }

    fn set(&self, name: SecretName, value: &[u8]) -> Result<(), StoreError> {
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

/// An installation with two accounts, each with its secrets, its data,
/// cache and settings directories and its registry entry.
struct Installation {
    _temp: Temp,
    store: Arc<MemoryStore>,
    places: RemovalPlaces,
    a: AcctId,
    b: AcctId,
}

fn account_dir(root: &Path, acct: AcctId) -> PathBuf {
    root.join("accounts").join(acct.to_string())
}

impl Installation {
    fn new(name: &str) -> Self {
        let temp = Temp::new(name);
        let store = Arc::new(MemoryStore::default());
        let data = temp.0.join("data");
        let cache = temp.0.join("cache");
        let config = temp.0.join("config");
        let book = Arc::new(AccountBook::open(store.as_ref(), &data).expect("book"));
        let mut accts = Vec::new();
        for _ in 0..2 {
            let acct = AcctId::new_random();
            StoreKey::create(store.as_ref(), acct).expect("store key");
            store
                .set(SecretName::Session(acct), b"session")
                .expect("session");
            for root in [&data, &cache, &config] {
                let dir = account_dir(root, acct);
                std::fs::create_dir_all(dir.join("sub")).expect("account dir");
                std::fs::write(dir.join("sub").join("file"), b"x").expect("account file");
            }
            book.add(
                acct,
                "https://hs.test",
                NetworkPolicy::Direct,
                DEFAULT_PROFILE,
            )
            .expect("entry");
            accts.push(acct);
        }
        let places = RemovalPlaces {
            store: Arc::clone(&store) as Arc<dyn SecretStore>,
            data,
            cache,
            config,
            book,
        };
        Self {
            _temp: temp,
            store,
            places,
            a: accts[0],
            b: accts[1],
        }
    }

    fn manager(&self) -> kyubi_matrix::account::manager::Manager {
        let places = self.places.clone();
        kyubi_matrix::account::manager::Manager::new(
            tokio::runtime::Handle::current(),
            places.store,
            places.data,
            places.cache,
            places.config,
            Vec::new(),
            kyubi_core::network::Environment::Plain,
            places.book,
        )
    }

    /// Whether anything of `acct` is left: a secret, a directory or the
    /// registry entry; and whether its settings directory is.
    fn left(&self, acct: AcctId) -> (bool, bool) {
        let secrets =
            self.store.has(SecretName::StoreKey(acct)) || self.store.has(SecretName::Session(acct));
        let dirs = account_dir(&self.places.data, acct).exists()
            || account_dir(&self.places.cache, acct).exists();
        let entry = self
            .places
            .book
            .registry()
            .expect("the registry")
            .accounts
            .iter()
            .any(|e| e.acct == acct);
        (
            secrets || dirs || entry,
            account_dir(&self.places.config, acct).exists(),
        )
    }

    fn order(&self, acct: AcctId) -> Option<u32> {
        self.places
            .book
            .registry()
            .expect("the registry")
            .accounts
            .iter()
            .find(|e| e.acct == acct)
            .map(|e| e.order)
    }
}

fn core(acct: AcctId) -> kyubi_core::key_pool::AcctId {
    kyubi_core::key_pool::AcctId::new(acct.as_u128())
}

fn facts(kind: RemovalKind, keep_settings: bool) -> RemovalFacts {
    RemovalFacts {
        kind,
        last_device: Some(false),
        recovery_set_up: Some(true),
        only_here: false,
        key_loss_confirmed: false,
        keep_settings,
    }
}

/// Runs a "Forget locally" of `acct` to its end as the shell does, with the
/// panels and the actor reported done, and the storage steps carried out
/// by `places`; returns the steps carried out and how the run ended.
fn forget(
    places: &RemovalPlaces,
    acct: AcctId,
    keep_settings: bool,
) -> (Vec<RemovalStep>, RemovalNext) {
    let mut removals = Removals::idle();
    let mut ticket = removals
        .begin(core(acct), facts(RemovalKind::ForgetLocally, keep_settings))
        .expect("forget locally begins");
    let mut steps = Vec::new();
    loop {
        assert_eq!(ticket_acct(&ticket), acct, "every ticket is the run's");
        steps.push(ticket.step());
        let ok = match ticket.step() {
            RemovalStep::ClosePanels | RemovalStep::StopActor => true,
            _ => places.carry_out(&ticket).is_ok(),
        };
        match removals.done(ticket, ok) {
            RemovalNext::Do(next) => ticket = next,
            end => return (steps, end),
        }
    }
}

/// "Forget locally" deletes the account's secrets, directories, settings
/// and registry entry, and nothing of the other account, whose `order`
/// stays as it was.
#[test]
fn forgetting_an_account_deletes_it_and_nothing_of_another() {
    let install = Installation::new("forget");
    let b_order = install.order(install.b);
    let (_, end) = forget(&install.places, install.a, false);
    assert!(matches!(end, RemovalNext::Finished), "the run finishes");
    assert_eq!(
        install.left(install.a),
        (false, false),
        "nothing of A is left"
    );
    assert_eq!(install.left(install.b), (true, true), "B is as it was");
    assert!(install.store.has(SecretName::StoreKey(install.b)));
    assert!(install.store.has(SecretName::Session(install.b)));
    assert!(
        account_dir(&install.places.data, install.b)
            .join("sub")
            .join("file")
            .exists()
    );
    assert_eq!(
        install.order(install.b),
        b_order,
        "B's order is not renumbered"
    );
}

/// With the settings kept, the settings directory stays and the rest goes.
#[test]
fn kept_settings_stay() {
    let install = Installation::new("keep");
    let (steps, end) = forget(&install.places, install.a, true);
    assert!(matches!(end, RemovalNext::Finished));
    assert!(!steps.contains(&RemovalStep::DeleteSettings));
    assert_eq!(install.left(install.a), (false, true));
}

/// Every step can be carried out again: a removal of an account that is
/// already gone finishes, deleting nothing more.
#[test]
fn a_removal_runs_again_over_what_is_gone() {
    let install = Installation::new("again");
    let (_, first) = forget(&install.places, install.a, false);
    assert!(matches!(first, RemovalNext::Finished));
    let (_, second) = forget(&install.places, install.a, false);
    assert!(matches!(second, RemovalNext::Finished), "it finishes again");
    assert_eq!(
        install.left(install.b),
        (true, true),
        "B is still as it was"
    );
}

/// Every storage effect refuses a ticket for another step, and deletes
/// nothing: here the run's first ticket, the sign-out's.
#[test]
fn a_storage_effect_refuses_another_steps_ticket() {
    let install = Installation::new("refuse");
    let mut removals = Removals::idle();
    let ticket = removals
        .begin(core(install.a), facts(RemovalKind::Remove, false))
        .expect("remove begins");
    assert_eq!(ticket.step(), RemovalStep::SignOut);
    let p = &install.places;
    for result in [
        p.delete_secrets(&ticket),
        p.delete_data(&ticket),
        p.delete_cache(&ticket),
        p.delete_settings(&ticket),
        p.delete_entry(&ticket),
        p.carry_out(&ticket),
    ] {
        assert!(matches!(result, Err(StepError::WrongStep)), "{result:?}");
    }
    assert_eq!(install.left(install.a), (true, true), "nothing was deleted");
    let _ended = removals.done(ticket, false);
}

/// What a fake actor was sent.
#[derive(Default)]
struct Sent {
    sign_outs: usize,
    stops: usize,
}

/// A fake actor handle: it answers a sign-out `true` and a stop at once,
/// or, when `gone`, takes no command.
struct FakeHandle {
    acct: AcctId,
    gone: bool,
    sent: Mutex<Sent>,
}

impl AccountHandle for FakeHandle {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        if self.gone {
            return Err(ActorGone);
        }
        let mut sent = self.sent.lock().map_err(|_poison| ActorGone)?;
        match command {
            Command::SignOut { done } => {
                sent.sign_outs += 1;
                let _answered = done.send(true);
            }
            Command::Stop { done } => {
                sent.stops += 1;
                let _answered = done.send(());
            }
            _ => {}
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

fn handle(acct: AcctId, gone: bool) -> FakeHandle {
    FakeHandle {
        acct,
        gone,
        sent: Mutex::new(Sent::default()),
    }
}

/// The two effects that reach an actor send to the ticket's account's
/// actor only: a handle of another account, or a ticket for another step,
/// is refused and nothing is sent.
#[tokio::test]
async fn actor_effects_act_on_the_tickets_account_alone() {
    let a = AcctId::new_random();
    let b = AcctId::new_random();
    let mut removals = Removals::idle();
    let ticket: RemovalTicket = removals
        .begin(core(a), facts(RemovalKind::Remove, false))
        .expect("remove begins");
    let other = handle(b, false);
    assert!(matches!(
        removal::sign_out(&ticket, &other),
        Err(StepError::WrongAccount)
    ));
    assert!(matches!(
        removal::stop_actor(&ticket, &handle(a, false)),
        Err(StepError::WrongStep)
    ));
    let own = handle(a, false);
    let answer = removal::sign_out(&ticket, &own).expect("the own handle is taken");
    assert!(answer.await.expect("answered"), "the fake signs out");
    assert_eq!(
        other.sent.lock().unwrap().sign_outs,
        0,
        "B was sent nothing"
    );
    assert_eq!(own.sent.lock().unwrap().sign_outs, 1);
    let RemovalNext::Do(next) = removals.done(ticket, true) else {
        panic!("the panels come next")
    };
    let RemovalNext::Do(next) = removals.done(next, true) else {
        panic!("the actor comes next")
    };
    assert_eq!(next.step(), RemovalStep::StopActor);
    assert!(matches!(
        removal::stop_actor(&next, &other),
        Err(StepError::WrongAccount)
    ));
    let stopped = removal::stop_actor(&next, &own).expect("the own handle is taken");
    assert!(stopped.await.is_ok(), "the fake answers the stop");
    assert_eq!(own.sent.lock().unwrap().stops, 1);
    assert_eq!(other.sent.lock().unwrap().stops, 0);
    let _ended = removals.done(next, false);
}

/// An actor that has stopped is stopped: `stop_actor` answers at once,
/// with the sender dropped. A sign-out through it fails before anything is
/// sent, so the run ends there and the user can forget the account.
#[tokio::test]
async fn a_stopped_actor_counts_as_stopped_and_cannot_sign_out() {
    let a = AcctId::new_random();
    let gone = handle(a, true);
    let mut removals = Removals::idle();
    let ticket = removals
        .begin(core(a), facts(RemovalKind::Remove, false))
        .expect("remove begins");
    assert!(matches!(
        removal::sign_out(&ticket, &gone),
        Err(StepError::ActorGone)
    ));
    let _ended = removals.done(ticket, false);
    let ticket = removals
        .begin(core(a), facts(RemovalKind::ForgetLocally, false))
        .expect("forget locally begins");
    let RemovalNext::Do(ticket) = removals.done(ticket, true) else {
        panic!("the actor comes next")
    };
    let answer = removal::stop_actor(&ticket, &gone).expect("a stop is never refused");
    assert!(answer.await.is_err(), "the dropped sender answers at once");
    let _ended = removals.done(ticket, false);
}

/// `AccountBook::remove` leaves the other entries and their `order`, and
/// removing an entry that is not there succeeds.
#[test]
fn removing_an_entry_keeps_the_others() {
    let install = Installation::new("entry");
    let b_order = install.order(install.b);
    install.places.book.remove(install.a).expect("removed");
    install
        .places
        .book
        .remove(install.a)
        .expect("removed again");
    assert_eq!(install.order(install.a), None);
    assert_eq!(install.order(install.b), b_order);
}

/// The data and cache directories of an account whose client was built,
/// with its SQLite stores opened, and dropped, are deleted: what
/// `DeleteData` and `DeleteCache` do after `StopActor` on every platform,
/// Windows among them, where an open handle would refuse the deletion.
#[tokio::test(flavor = "multi_thread")]
async fn a_built_clients_directories_are_deleted_after_it_is_dropped() {
    let server = MatrixMockServer::new().await;
    server
        .mock_versions()
        .with_simplified_sliding_sync()
        .ok()
        .mount()
        .await;
    let install = Installation::new("built");
    let acct = install.a;
    let key = StoreKey::read(install.store.as_ref(), acct)
        .expect("read")
        .expect("key");
    let dirs = AccountDirs::new(&install.places.data, &install.places.cache, acct);
    let harness = vec![url_parts(&server.uri(), "harness").expect("harness URL")];
    let homeserver = server.uri();
    let spec = ClientSpec {
        homeserver: &homeserver,
        network: &NetworkPolicy::Direct,
        stage: kyubi_core::egress::Stage::Account,
        env: kyubi_core::network::Environment::Plain,
        harness: &harness,
        dirs: &dirs,
        store_key: &key,
        socks: None,
        tor: None,
        ipv4_only: false,
        require_tor: false,
        detect_environment: true,
        key_exchange: kyubi_matrix::account::KeyExchange::default(),
        backup_download: kyubi_matrix::account::BackupDownload::Once,
        receive_from: kyubi_matrix::account::ReceiveFrom::CrossSignedOrLegacy,
        send_to: kyubi_matrix::account::SendTo::CrossSignedDevices,
        threading: kyubi_matrix::account::Threading::Off,
        versions: kyubi_matrix::account::Versions::Discover,
    };
    let client = build_client(&spec).await.expect("the client is built");
    assert!(dirs.sdk.exists(), "the stores were opened");
    drop(client);
    let places = install.places.clone();
    let (_, end) = tokio::task::spawn_blocking(move || forget(&places, acct, false))
        .await
        .expect("joined");
    assert!(matches!(end, RemovalNext::Finished), "every step succeeded");
    assert!(!account_dir(&install.places.data, acct).exists());
    assert!(!account_dir(&install.places.cache, acct).exists());
}

/// The account manager holds the process's one run: a second removal is
/// refused while it runs, its storage steps are carried out by `delete`
/// on a blocking thread and handed back with their ticket, and the run
/// finishes with nothing of the account left and the other untouched.
#[tokio::test(flavor = "multi_thread")]
async fn the_manager_runs_one_removal_to_its_end() {
    use kyubi_core::storage::RemovalRefusal;

    let install = Installation::new("manager");
    let manager = install.manager();
    let forget = facts(RemovalKind::ForgetLocally, false);
    let mut ticket = manager
        .begin_removal(install.a, forget)
        .expect("the removal begins");
    assert_eq!(manager.removing(), Some(install.a));
    assert!(matches!(
        manager.begin_removal(install.b, forget),
        Err(RemovalRefusal::Busy)
    ));
    loop {
        let (back, ok) = match ticket.step() {
            RemovalStep::ClosePanels | RemovalStep::StopActor => (ticket, true),
            _ => manager.delete(ticket).await.expect("the step answered"),
        };
        assert!(ok, "every step succeeds");
        match manager.removal_done(back, ok) {
            RemovalNext::Do(next) => ticket = next,
            end => {
                assert!(matches!(end, RemovalNext::Finished), "{end:?}");
                break;
            }
        }
    }
    assert_eq!(manager.removing(), None);
    assert_eq!(install.left(install.a), (false, false));
    assert_eq!(install.left(install.b), (true, true));
}

/// A moved account's new number is in the registry when the manager answers,
/// which gives every account's; a place that is none changes nothing (D941).
#[tokio::test(flavor = "multi_thread")]
async fn the_manager_arranges_the_accounts() {
    let install = Installation::new("manager-arrange");
    let manager = install.manager();
    let (a, b) = (install.a, install.b);
    let (written, mut orders) = manager.arrange_account(b, a).await.expect("an answer");
    orders.sort_unstable_by_key(|(_, order)| *order);
    assert_eq!((written, orders), (true, vec![(b, 0), (a, 1)]));
    assert_eq!([a, b].map(|acct| install.order(acct)), [Some(1), Some(0)]);

    let nowhere = AcctId::new_random();
    let (written, orders) = manager.arrange_account(b, nowhere).await.expect("one");
    assert_eq!((written, orders.len()), (false, 2));
    assert_eq!([a, b].map(|acct| install.order(acct)), [Some(1), Some(0)]);
}
