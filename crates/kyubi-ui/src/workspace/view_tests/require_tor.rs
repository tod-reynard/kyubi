// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of `network.tor.required` turned on while accounts run
//! (`workspace/require_tor.rs`): an account the setting refuses is told to
//! stop, once, and one that uses Tor is left alone.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use gpui::{BorrowAppContext as _, Entity, TestAppContext, VisualTestContext};
use kyubi_core::account_state::AccountState;
use kyubi_core::egress::NetworkPolicy;
use kyubi_matrix::account::actor::{AccountHandle, ActorGone, Command};
use kyubi_matrix::storage::AcctId;

use super::super::require_tor::TOR_DISCONNECTED;
use super::super::{TOR_REQUIRED, Workspace};
use super::links::settings;
use super::workspace;
use crate::settings::SettingsGlobal;

/// An actor that counts how often it was told to stop.
struct Stops {
    acct: AcctId,
    stops: Arc<AtomicUsize>,
}

impl AccountHandle for Stops {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        if matches!(command, Command::Stop { .. }) {
            self.stops.fetch_add(1, Ordering::Relaxed);
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

/// A window with one account under `policy` in `state`, over a settings
/// store that then says the setting is `on`, and the count of its stops.
fn with_setting(
    cx: &mut TestAppContext,
    policy: NetworkPolicy,
    state: AccountState,
    on: bool,
) -> (Entity<Workspace>, &mut VisualTestContext, Arc<AtomicUsize>) {
    let acct = AcctId::new_random();
    let stops: Arc<AtomicUsize> = Arc::default();
    let handle: Arc<dyn AccountHandle> = Arc::new(Stops {
        acct,
        stops: Arc::clone(&stops),
    });
    let (workspace, cx) = workspace(cx, handle);
    workspace.update(cx, |ws, _| {
        ws.status = None;
        if let Some(model) = ws.accounts.get_mut(0) {
            model.policy = policy;
            model.state = state;
        }
    });
    // A directory of its own: this module's tests run side by side. The
    // store's change alone has the accounts checked.
    settings(cx, &format!("require-tor-{acct}"), acct, policy, on);
    cx.run_until_parked();
    (workspace, cx, stops)
}

/// How often an account under `policy` in `state` is told to stop once
/// the setting is `on`, and what the status line then says.
fn stopped(
    cx: &mut TestAppContext,
    policy: NetworkPolicy,
    state: AccountState,
    on: bool,
) -> (usize, Option<String>) {
    let (workspace, cx, stops) = with_setting(cx, policy, state, on);
    let status = workspace.read_with(cx, |ws, _| ws.status.as_ref().map(ToString::to_string));
    (stops.load(Ordering::Relaxed), status)
}

/// B266, NP-4: a running account that does not use Tor is stopped as soon
/// as the setting is on, whatever its sync is doing, and one that waits to
/// start is not started.
#[gpui::test]
fn requiring_tor_stops_the_accounts_that_do_not_use_it(cx: &mut TestAppContext) {
    for policy in [NetworkPolicy::Direct, NetworkPolicy::Proxy] {
        for state in [
            AccountState::Syncing,
            AccountState::Offline,
            AccountState::Error,
        ] {
            assert_eq!(
                stopped(cx, policy, state, true),
                (1, Some(TOR_DISCONNECTED.to_owned()))
            );
        }
        assert_eq!(
            stopped(cx, policy, AccountState::Starting, true),
            (1, Some(TOR_REQUIRED.to_owned()))
        );
    }
}

/// An account that was signed out has no connection to lose: it is stopped
/// and the status line does not claim otherwise.
#[gpui::test]
fn requiring_tor_says_nothing_of_an_account_without_a_connection(cx: &mut TestAppContext) {
    for state in [
        AccountState::SignedOut,
        AccountState::SoftLoggedOut,
        AccountState::Unsupported,
    ] {
        assert_eq!(
            stopped(cx, NetworkPolicy::Direct, state, true),
            (1, None),
            "{state:?}"
        );
    }
}

/// The status line speaks of an account once: a settings write that comes
/// while it still ends leaves what the line says by then.
#[gpui::test]
fn requiring_tor_is_said_once(cx: &mut TestAppContext) {
    let (workspace, cx, _) = with_setting(cx, NetworkPolicy::Direct, AccountState::Syncing, true);
    workspace.update(cx, |ws, _| {
        assert_eq!(ws.status.as_deref(), Some(TOR_DISCONNECTED));
        ws.status = Some("Zoom: 110 %".into());
    });
    cx.update(|_, cx| cx.update_global::<SettingsGlobal, _>(|_, _| {}));
    cx.run_until_parked();
    workspace.read_with(cx, |ws, _| {
        assert_eq!(ws.status.as_deref(), Some("Zoom: 110 %"));
    });
}

/// An account that uses Tor goes on, and so does every account while the
/// setting is off; an account that has ended is not told again.
#[gpui::test]
fn requiring_tor_leaves_every_other_account_alone(cx: &mut TestAppContext) {
    for policy in [NetworkPolicy::Tor, NetworkPolicy::TorExternal] {
        assert_eq!(stopped(cx, policy, AccountState::Syncing, true), (0, None));
    }
    assert_eq!(
        stopped(cx, NetworkPolicy::Direct, AccountState::Syncing, false),
        (0, None)
    );
    assert_eq!(
        stopped(cx, NetworkPolicy::Direct, AccountState::Stopped, true),
        (0, None)
    );
}
