// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `network.require_tor` turned on while accounts run
//! ([privacy-and-security.md, Network policies](../../../../docs/privacy-and-security.md#network-policies)).
//!
//! The account manager refuses an account that would start against the
//! setting (NP-4). One that already runs is stopped here: whenever an
//! account starts and after every settings write, each account's setting is
//! read in the account's own context, and an account the core would refuse
//! now (`kyubi_matrix::account::may_stay_connected`) is told to stop, as a
//! removal tells it: its sync ends, its actor ends, and nothing of it is
//! sent any more. It stays listed, stopped, until kyubi is restarted.
//!
//! Every such account stops in the same turn. That shows a network observer
//! connections that close together, which D11 otherwise avoids; going on
//! without Tor for the length of a drawn delay would be the worse answer
//! to a user who has just required it.

use gpui::{App, Context};
use kyubi_core::account_state::AccountState;
use kyubi_core::egress::PanelPolicy;
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::may_stay_connected;

use super::{TOR_REQUIRED, Workspace};
use crate::settings::SettingsGlobal;

/// What the status line says when running accounts were stopped because
/// `network.require_tor` was turned on. It names no account.
pub(super) const TOR_DISCONNECTED: &str =
    "Disconnected: network.require_tor is on, and accounts that do not use Tor may not connect";

/// What the status line says when an account in `state` is stopped for the
/// setting, or `None` for an account that has no client to stop.
fn told(state: AccountState) -> Option<&'static str> {
    match state {
        // Never built, or ended already.
        AccountState::Locked | AccountState::Paused | AccountState::Stopped => None,
        AccountState::Starting => Some(TOR_REQUIRED),
        AccountState::WaitingForTor
        | AccountState::Syncing
        | AccountState::Offline
        | AccountState::Error
        | AccountState::Unsupported
        | AccountState::SoftLoggedOut
        | AccountState::SignedOut => Some(TOR_DISCONNECTED),
    }
}

/// Whether `network.require_tor` resolves to on for `profile`. A read that
/// fails counts as on: it is asked before a login, which can be refused.
pub(super) fn profile_requires_tor(profile: &str, cx: &App) -> bool {
    cx.try_global::<SettingsGlobal>().is_some_and(|settings| {
        settings
            .0
            .stack(&kyubi_settings::store::Context::Window { profile })
            .and_then(|stack| stack.group::<kyubi_settings::groups::Network>())
            .map_or(true, |group| group.require_tor)
    })
}

impl Workspace {
    /// Stops every running account `network.require_tor` refuses now. An
    /// account whose setting cannot be read goes on: at the start such a
    /// read stops kyubi, and here the last answer stands (Q390).
    pub(super) fn stop_accounts_without_tor(&mut self, cx: &mut Context<'_, Self>) {
        for index in 0..self.accounts.len() {
            let PanelPolicy::Known {
                policy,
                require_tor,
            } = self.panel_policy(index, cx)
            else {
                continue;
            };
            if may_stay_connected(policy, require_tor) {
                continue;
            }
            let Some(model) = self.accounts.get(index).filter(|a| !a.removed) else {
                continue;
            };
            let Some(status) = told(model.state) else {
                continue;
            };
            // Nobody waits for the answer: the account's last event is its
            // state, `Stopped`. An actor that is gone has stopped.
            let (done, _answer) = tokio::sync::oneshot::channel();
            let _sent = model.handle.command(Command::Stop { done });
            self.status = Some(status.into());
        }
    }
}
