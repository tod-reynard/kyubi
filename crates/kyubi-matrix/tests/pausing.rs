// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests of accounts that rest (`Manager::pause`, `Manager::connect` and
//! the start modes, D594 and D595) against matrix-sdk's `MatrixMockServer`:
//! a paused account sends nothing and is paused after a restart, one that
//! paused by itself is not, a change of its connection leaves it at rest,
//! and a start mode that is not known connects nothing. Every identifier is
//! synthetic.

use std::collections::HashMap;
use std::sync::Arc;

use kyubi_core::account_state::AccountState;
use kyubi_core::connect_when::StartMode;
use kyubi_matrix::account::actor::AccountHandle;
use kyubi_matrix::account::manager::{Listed, RestoreInputs};
use kyubi_matrix::account::restart::NoRestart;
use kyubi_matrix::storage::{AccountBook, DEFAULT_PROFILE, NetworkPolicy};

use crate::edit_account::{QUIET, Rig, STEP};
use crate::restore::{next_state, run, seeds, step, stop};

impl Rig {
    fn old(&self) -> Arc<dyn AccountHandle> {
        Arc::clone(&self.handle) as Arc<dyn AccountHandle>
    }

    /// Whether the registry on disk lets the account connect.
    fn enabled_on_disk(&self) -> bool {
        AccountBook::open(self.store.as_ref(), &self.temp.data())
            .and_then(|book| book.registry())
            .expect("the registry as it is on disk")
            .accounts[0]
            .enabled
    }

    /// Pauses the account and goes on with what is listed for it.
    async fn pause(&mut self, by_hand: bool) -> Seen {
        let old = self.old();
        let answer = self
            .manager
            .pause(old, by_hand, RestoreInputs::default(), seeds(vec![1, 2]));
        self.listed(answer).await
    }

    async fn connect(&mut self) -> Seen {
        let old = self.old();
        let answer = self
            .manager
            .connect(old, RestoreInputs::default(), seeds(vec![1, 2]));
        self.listed(answer).await
    }

    async fn listed(
        &mut self,
        answer: Result<
            tokio::sync::oneshot::Receiver<Option<kyubi_matrix::account::manager::Listing>>,
            NoRestart,
        >,
    ) -> Seen {
        let listing = step("it is listed", answer.expect("allowed")).await;
        let listing = listing.expect("answered").expect("the registry has it");
        let mut rows = step("its row", listing.rows).await.expect("the rows");
        assert_eq!(rows.len(), 1);
        let seen = Seen::of(&rows[0]);
        let row = rows.remove(0);
        self.handle = Arc::new(row.handle);
        self.events = row.events;
        seen
    }

    /// Disconnects the profile, and connects it with these start modes.
    async fn start_again(
        &mut self,
        modes: Option<HashMap<kyubi_matrix::storage::AcctId, StartMode>>,
    ) -> AccountState {
        let none = RestoreInputs::default();
        let ended =
            self.manager
                .deactivate(DEFAULT_PROFILE, vec![self.old()], &none, seeds(vec![1]));
        step("the profile stops", ended).await.expect("answered");
        let inputs = RestoreInputs {
            modes,
            ..RestoreInputs::default()
        };
        let rows = self
            .manager
            .restore_with(DEFAULT_PROFILE, inputs, seeds(vec![1, 2]));
        let mut rows = step("the profile is active", rows).await.expect("the list");
        let row = rows.remove(0);
        self.handle = Arc::new(row.handle);
        self.events = row.events;
        row.state
    }

    async fn sends_nothing(&self) {
        let before = self.requests().await;
        tokio::time::sleep(QUIET).await;
        assert_eq!(self.requests().await, before, "nothing is sent");
    }

    async fn syncs(&mut self) {
        while next_state(&mut self.events, STEP).await != Some(AccountState::Syncing) {}
    }
}

/// What an account was listed with.
#[derive(PartialEq, Eq, Debug)]
struct Seen {
    state: AccountState,
    enabled: bool,
    unsaved: bool,
}

impl Seen {
    fn of(row: &Listed) -> Self {
        Self {
            state: row.state,
            enabled: row.enabled,
            unsaved: row.unsaved,
        }
    }
}

const fn seen(state: AccountState, enabled: bool) -> Seen {
    Seen {
        state,
        enabled,
        unsaved: false,
    }
}

/// D594: nothing of a paused account runs, it is still paused when its
/// profile is connected again, and connecting it ends that for good.
#[test]
fn a_paused_account_rests_until_the_user_connects_it() {
    run(async {
        let mut rig = Rig::new("paused").await;
        let room = rig.restored_room().await;
        assert_eq!(rig.pause(true).await, seen(AccountState::Paused, false));
        assert!(!rig.enabled_on_disk());
        rig.sends_nothing().await;

        assert_eq!(rig.start_again(None).await, AccountState::Paused);
        rig.sends_nothing().await;

        assert_eq!(rig.connect().await, seen(AccountState::Starting, true));
        assert!(rig.enabled_on_disk());
        rig.syncs().await;
        assert_eq!(rig.restored_room().await, room, "it has the number it had");
        stop("the actor stops", rig.handle.as_ref()).await;
    });
}

/// D595: an account that paused by itself is not one the user paused.
#[test]
fn an_account_that_paused_by_itself_starts_with_its_profile() {
    run(async {
        let mut rig = Rig::new("idle").await;
        assert_eq!(rig.pause(false).await, seen(AccountState::Paused, true));
        assert!(rig.enabled_on_disk());
        rig.sends_nothing().await;
        assert_eq!(rig.start_again(None).await, AccountState::Starting);
        rig.syncs().await;
        stop("the actor stops", rig.handle.as_ref()).await;
    });
}

/// D595: only `auto` starts with the profile. An account whose mode is not
/// known rests, and the user can connect each of them.
#[test]
fn an_account_starts_as_its_mode_says() {
    run(async {
        let mut rig = Rig::new("modes").await;
        let acct = rig.acct;
        for modes in [
            HashMap::from([(acct, StartMode::Paused)]),
            HashMap::from([(acct, StartMode::OnDemand)]),
            HashMap::from([(acct, StartMode::Unread)]),
            HashMap::new(),
        ] {
            let listed = rig.start_again(Some(modes)).await;
            assert_eq!(listed, AccountState::Paused);
            assert!(rig.enabled_on_disk());
            rig.sends_nothing().await;
        }
        assert_eq!(rig.connect().await, seen(AccountState::Starting, true));
        rig.syncs().await;
        let auto = HashMap::from([(acct, StartMode::Auto)]);
        let listed = rig.start_again(Some(auto)).await;
        assert_eq!(listed, AccountState::Starting);
        stop("the actor stops", rig.handle.as_ref()).await;
    });
}

/// D594: another connection for a paused account connects nothing.
#[test]
fn a_changed_connection_leaves_a_paused_account_at_rest() {
    run(async {
        let mut rig = Rig::new("paused-change").await;
        assert_eq!(rig.pause(true).await.state, AccountState::Paused);
        let answer = rig.restart(Some(NetworkPolicy::Tor), false);
        let listed = rig.listed(answer).await;
        assert_eq!(listed, seen(AccountState::Paused, false));
        assert!(matches!(rig.on_disk(), NetworkPolicy::Tor));
        rig.sends_nothing().await;
    });
}

/// AE-3, D594: neither a pause nor "Connect" gets past an account that a
/// failed change left stopped, and a pause that can't be written holds for
/// this run, which the window is told.
#[test]
fn a_registry_that_cannot_be_written_does_not_connect_anything() {
    run(async {
        let mut rig = Rig::new("paused-unwritten").await;
        let file = rig.temp.data().join("accounts.enc");
        std::fs::remove_file(&file).expect("removed");
        std::fs::create_dir_all(file.join("in-the-way")).expect("made");

        let paused = rig.pause(true).await;
        assert_eq!((paused.state, paused.unsaved), (AccountState::Paused, true));
        rig.sends_nothing().await;

        let answer = rig.restart(Some(NetworkPolicy::Tor), false);
        let listing = step("the restart ends", answer.expect("allowed")).await;
        assert!(listing.expect("answered").is_none(), "it stays stopped");
        let old = rig.old();
        let answer = rig
            .manager
            .connect(old, RestoreInputs::default(), seeds(vec![1, 2]));
        assert_eq!(answer.err(), Some(NoRestart::Held));
        rig.sends_nothing().await;
    });
}
