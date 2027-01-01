// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `network.require_tor` turned on while accounts run
//! ([privacy-and-security.md, Network policies](../../../../docs/privacy-and-security.md#network-policies)).
//!
//! The account manager refuses an account that would start against the
//! setting (NP-4). One that already runs is stopped here: whenever the
//! settings store changes, which every write and every account's start
//! does, each account's setting is read in the account's own context, and
//! an account the core would refuse now
//! (`kyubi_matrix::account::may_stay_connected`) is told to stop, as a
//! removal tells it: its sync ends, its actor ends, and nothing of it is
//! sent any more. It stays listed, stopped, until its profile is
//! activated again. The account manager hears of each profile's setting
//! too, which ends a login under way.
//!
//! Every such account stops in the same turn, an exception to D11 (D322).

use gpui::{App, Context, Subscription};
use kyubi_core::account_state::AccountState;
use kyubi_core::egress::PanelPolicy;
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::may_stay_connected;

use super::{AccountsGlobal, TOR_REQUIRED, Workspace};
use crate::settings::SettingsGlobal;

/// What the status line says when running accounts were stopped because
/// `network.require_tor` was turned on. It names no account.
pub(super) const TOR_DISCONNECTED: &str =
    "Disconnected: network.require_tor is on, and accounts that do not use Tor may not connect";

/// What stopping an account in `state` for the setting takes.
enum Stopping {
    /// Nothing: it has no client.
    Ended,
    /// A stop the status line does not mention: the account had no
    /// connection to lose.
    Quiet,
    /// A stop, and what the status line says of it.
    Said(&'static str),
}

fn stopping(state: AccountState) -> Stopping {
    match state {
        // Never built, or ended already.
        AccountState::Locked | AccountState::Paused | AccountState::Stopped => Stopping::Ended,
        AccountState::Unsupported | AccountState::SoftLoggedOut | AccountState::SignedOut => {
            Stopping::Quiet
        }
        AccountState::Starting => Stopping::Said(TOR_REQUIRED),
        AccountState::WaitingForTor
        | AccountState::Syncing
        | AccountState::Offline
        | AccountState::Error => Stopping::Said(TOR_DISCONNECTED),
    }
}

/// `network.require_tor` as it resolves for `profile`; none when it cannot
/// be read. Without a settings store it is off.
fn setting(profile: &str, cx: &App) -> Option<bool> {
    let Some(settings) = cx.try_global::<SettingsGlobal>() else {
        return Some(false);
    };
    settings
        .0
        .stack(&kyubi_settings::store::Context::Window { profile })
        .and_then(|stack| stack.group::<kyubi_settings::groups::Network>())
        .ok()
        .map(|group| group.require_tor)
}

/// Whether a login into `profile` is refused unless it uses Tor. A setting
/// that cannot be read counts as on, since a login can be refused (D322).
pub(super) fn profile_requires_tor(profile: &str, cx: &App) -> bool {
    setting(profile, cx).unwrap_or(true)
}

/// Checks the accounts whenever the settings store changes, whatever wrote
/// it.
pub(super) fn observe(cx: &mut Context<'_, Workspace>) -> Subscription {
    cx.observe_global::<SettingsGlobal>(Workspace::stop_accounts_without_tor)
}

impl Workspace {
    /// Stops every running account `network.require_tor` refuses now, and
    /// every login under way that it refuses. An account whose setting
    /// cannot be read goes on: the last answer stands (D322).
    pub(super) fn stop_accounts_without_tor(&mut self, cx: &mut Context<'_, Self>) {
        if let Some(manager) = cx.try_global::<AccountsGlobal>() {
            let mut profiles: Vec<&str> = self
                .accounts
                .iter()
                .map(|a| a.profile.as_str())
                .chain([self.window_profile()])
                .collect();
            profiles.sort_unstable();
            profiles.dedup();
            for profile in profiles {
                if setting(profile, cx) == Some(true) {
                    manager.0.require_tor(profile);
                }
            }
        }
        for index in 0..self.accounts.len() {
            let PanelPolicy::Known {
                policy,
                require_tor,
            } = self.policy_it_has(index, cx)
            else {
                continue;
            };
            // The one that is about to start in its place was given the
            // settings as they were.
            if require_tor
                && self.reroutes.runs(index)
                && let (Some(manager), Some(model)) =
                    (cx.try_global::<AccountsGlobal>(), self.accounts.get(index))
            {
                manager.0.require_tor_of(model.acct);
            }
            if may_stay_connected(policy, require_tor) {
                continue;
            }
            let Some(model) = self.accounts.get(index).filter(|a| !a.removed) else {
                continue;
            };
            let said = match stopping(model.state) {
                Stopping::Ended => continue,
                Stopping::Quiet => None,
                Stopping::Said(status) => Some(status),
            };
            // Nobody waits for the answer: the account's last event is its
            // state, `Stopped`. An actor that is gone has stopped.
            let acct = model.acct;
            let (done, _answer) = tokio::sync::oneshot::channel();
            let _sent = model.handle.command(Command::Stop { done });
            self.cancel_network_member_sync_for(index);
            // Once an account: a later settings write finds it stopping.
            if let Some(status) = said
                && self.tor_told.insert(acct)
            {
                self.status = Some(status.into());
                cx.notify();
            }
        }
    }
}
