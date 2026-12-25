// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! An account's connection changed while its panels stay open
//! ([D541, D542](../../../../docs/architecture.md#decision-records)).
//!
//! The account's actor is stopped and another one takes its place, with
//! another connection or on new Tor circuits
//! (`kyubi_matrix::account::restart`, which keeps the two apart). The
//! account keeps its slot, its number and its panels: the new actor goes on
//! with the keys of the old one, so a panel's room is the same room to it.
//! What the old actor followed is asked for again ([`Workspace::ask_again`]),
//! and the window shows what it had until the answers come.
//!
//! An account whose new connection could not be written, and whose old one
//! shows the address, stays stopped (AE-3). The user can then try again, or
//! say in so many words that it is to use the connection it has.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{BorrowAppContext as _, Context, SharedString};
use kyubi_core::account_edit::RestartRefusal;
use kyubi_core::account_state::AccountState;
use kyubi_core::egress::NetworkPolicy as Policy;
use kyubi_matrix::account::actor::{AccountHandle, Command};
use kyubi_matrix::account::manager::{Listed, Listing, RestoreInputs};
use kyubi_matrix::account::restart::NoRestart;
use kyubi_matrix::storage::NetworkPolicy;
use tokio::sync::oneshot;

use super::status::StatusLine;
use super::{Workspace, drain_events, nav_style};
use crate::accounts::AccountsGlobal;
use crate::settings::SettingsGlobal;

/// The accounts of the window whose actor is being replaced, or was.
#[derive(Default)]
pub(super) struct Reroutes {
    running: HashSet<usize>,
    /// Those a change left stopped.
    stopped: HashSet<usize>,
    /// How many times each account was given another actor.
    runs: HashMap<usize, u64>,
    /// Those whose list of rooms is still the last actor's.
    old_rooms: HashSet<usize>,
    /// The same of the rooms of the tab browsed.
    old_tab_rooms: HashSet<usize>,
    /// The account whose change was refused because it was still sending,
    /// and when. Asked again soon, it goes ahead.
    warned: Option<(usize, Instant)>,
}

impl Reroutes {
    /// How many run, for the idle signal.
    pub(super) fn pending(&self) -> usize {
        self.running.len()
    }

    /// Whether one runs.
    pub(super) fn any(&self) -> bool {
        !self.running.is_empty()
    }

    /// Whether account `index` is being reconnected.
    pub(super) fn runs(&self, index: usize) -> bool {
        self.running.contains(&index)
    }

    /// The change of another run left account `index` stopped: it is listed
    /// so, in this window for the first time.
    pub(super) fn hold(&mut self, index: usize) {
        self.stopped.insert(index);
    }

    /// Whether account `index` may be on its way to a connection that shows
    /// less than the one it has, or did not get it.
    pub(super) fn unsettled(&self, index: usize) -> bool {
        self.runs(index) || self.left_stopped(index)
    }

    /// Whether a change left account `index` stopped.
    pub(super) fn left_stopped(&self, index: usize) -> bool {
        self.stopped.contains(&index)
    }

    /// Which of its actors account `index` has.
    pub(super) fn run_of(&self, index: usize) -> u64 {
        self.runs.get(&index).copied().unwrap_or_default()
    }

    /// Whether the rooms just sent are the first of another actor.
    pub(super) fn first_rooms(&mut self, index: usize) -> bool {
        self.old_rooms.remove(&index)
    }

    /// The same of the rooms of the tab browsed.
    pub(super) fn first_tab_rooms(&mut self, index: usize) -> bool {
        self.old_tab_rooms.remove(&index)
    }

    /// Account `index` left the window.
    pub(super) fn forget_account(&mut self, index: usize) {
        self.stopped.remove(&index);
        self.old_rooms.remove(&index);
        self.old_tab_rooms.remove(&index);
        self.warned.take_if(|(warned, _)| *warned == index);
    }
}

/// What an account got another actor for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum For {
    /// Another connection, or another address for it.
    Change,
    /// New Tor circuits, with the connection it has.
    Circuits,
    /// The connection it had, after a change left it stopped.
    AsBefore,
}

impl For {
    /// What the status line says of it.
    pub(super) const fn words(self) -> &'static str {
        match self {
            Self::Change => "Reconnecting the account the new way",
            Self::Circuits => "Reconnecting the account through new Tor circuits",
            Self::AsBefore => "Reconnecting the account the way it was connected before",
        }
    }
}

/// An account's next actor, as the window takes it over.
pub(super) struct Next {
    pub(super) why: For,
    pub(super) handle: Arc<dyn AccountHandle>,
    pub(super) policy: Policy,
    pub(super) state: AccountState,
}

/// Why account manager and status line say nothing was changed.
fn refusal(why: NoRestart) -> &'static str {
    match why {
        NoRestart::Refused(RestartRefusal::Busy) => {
            "Refused: another change to this account is not finished"
        }
        NoRestart::Refused(RestartRefusal::NoTor) => "Refused: this account does not use Tor",
        NoRestart::Refused(RestartRefusal::Unchanged) => {
            "Refused: the account is connected that way already"
        }
        NoRestart::Refused(RestartRefusal::NotAllowed) => {
            "Refused: this account may not connect that way"
        }
        NoRestart::BadAddress => {
            "Refused: that is no address of a proxy, such as socks5h://127.0.0.1:9050"
        }
        NoRestart::NoAccount => "Refused: the list of accounts could not be read",
    }
}

/// What the status line says of an account that is not connected again.
const STAYED_STOPPED: &str = "The account is not connected: its new connection could not be \
     saved, and Kyubi did not go back to the old one";

/// How soon a change must be asked for again to be done although something
/// is still being sent, as for a profile that is disconnected.
const ASKED_FOR: Duration = Duration::from_secs(30);

/// What it says the first time while the account still sends something.
const STILL_SENDING: &str =
    "Refused: the account is still sending something. Ask again to reconnect it all the same";

impl Workspace {
    /// Changes account `index`'s connection to `to`, or without it gives the
    /// account new Tor circuits.
    ///
    /// # Errors
    ///
    /// What to tell the user. Nothing was changed then.
    pub(super) fn reroute(
        &mut self,
        index: usize,
        to: Option<NetworkPolicy>,
        cx: &mut Context<'_, Self>,
    ) -> Result<(), SharedString> {
        let gone = || SharedString::from("Refused: no such account");
        let model = self.accounts.get(index).filter(|a| !a.removed);
        let handle = Arc::clone(&model.ok_or_else(gone)?.handle);
        let manager = cx
            .try_global::<AccountsGlobal>()
            .map(|global| Arc::clone(&global.0))
            .ok_or("Refused: no account manager in this build")?;
        let busy = self.account_changes(index);
        let inputs = self.restart_inputs(index, to.as_ref().map(NetworkPolicy::kind), cx)?;
        let settings = inputs.accounts.get(&handle.acct()).copied();
        // Refused for good before it is refused for now.
        if let Some(settings) = settings {
            manager
                .may_restart(handle.acct(), to.as_ref(), settings, busy)
                .map_err(refusal)?;
        }
        let now = cx.background_executor().now();
        let again = self
            .reroutes
            .warned
            .take()
            .is_some_and(|(warned, at)| warned == index && now - at <= ASKED_FOR);
        if handle.busy() > 0 && !again {
            self.reroutes.warned = Some((index, now));
            return Err(STILL_SENDING.into());
        }
        let why = if to.is_some() {
            For::Change
        } else {
            For::Circuits
        };
        drop(self.save_drafts_now(cx));
        let answer = manager
            .restart(
                handle,
                to,
                busy,
                inputs,
                Box::new(kyubi_matrix::storage::keys::random_seed),
            )
            .map_err(refusal)?;
        self.await_restart(index, why, answer, cx);
        Ok(())
    }

    /// Starts account `index`, which a change left stopped, with the
    /// connection it has.
    ///
    /// # Errors
    ///
    /// As [`Self::reroute`].
    pub(super) fn start_stopped(
        &mut self,
        index: usize,
        cx: &mut Context<'_, Self>,
    ) -> Result<(), SharedString> {
        if !self.reroutes.left_stopped(index) {
            return Err("Refused: the account was not left stopped".into());
        }
        if self.account_changes(index) {
            return Err(refusal(NoRestart::Refused(RestartRefusal::Busy)).into());
        }
        let model = self.accounts.get(index).filter(|a| !a.removed);
        let handle = Arc::clone(&model.ok_or("Refused: no such account")?.handle);
        let manager = cx
            .try_global::<AccountsGlobal>()
            .map(|global| Arc::clone(&global.0))
            .ok_or("Refused: no account manager in this build")?;
        let inputs = self.restart_inputs(index, None, cx)?;
        let answer = manager
            .start_stopped(
                handle,
                inputs,
                Box::new(kyubi_matrix::storage::keys::random_seed),
            )
            .map_err(refusal)?;
        self.await_restart(index, For::AsBefore, answer, cx);
        Ok(())
    }

    /// Whether account `index` is being changed, so that nothing else may
    /// change it.
    pub(super) fn account_changes(&self, index: usize) -> bool {
        self.reroutes.runs(index) || self.deed_of(index) || self.removal.pending > 0
    }

    /// The settings account `index` starts with, as they are where it is
    /// connected by `policy`: they may differ from one to another.
    fn restart_inputs(
        &self,
        index: usize,
        policy: Option<Policy>,
        cx: &mut Context<'_, Self>,
    ) -> Result<RestoreInputs, SharedString> {
        let Some(model) = self.accounts.get(index) else {
            return Ok(RestoreInputs::default());
        };
        let (profile, acct) = (model.profile.clone(), model.acct.to_string());
        let info = |network| kyubi_settings::store::AccountInfo {
            profile: profile.clone(),
            network,
        };
        let set = |network, cx: &mut Context<'_, Self>| {
            if cx.has_global::<SettingsGlobal>() {
                cx.update_global::<SettingsGlobal, _>(|g, _| g.0.set_account(&acct, info(network)));
            }
        };
        if let Some(policy) = policy {
            set(policy, cx);
        }
        let read = crate::stage::profile_settings(&profile, cx);
        // The account has the connection it had until it has the new one.
        if policy.is_some() {
            set(model.policy, cx);
        }
        read.map(|settings| settings.map_or_default(|s| s.restore))
            .map_err(|why| format!("Refused: {why}").into())
    }

    /// Waits for account `index`'s next actor.
    fn await_restart(
        &mut self,
        index: usize,
        why: For,
        answer: oneshot::Receiver<Option<Listing>>,
        cx: &mut Context<'_, Self>,
    ) {
        self.reroutes.running.insert(index);
        self.reroutes.stopped.remove(&index);
        self.reroutes.warned = None;
        self.status = None;
        self.data_revision += 1;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let listing = answer.await.ok().flatten();
            let (row, read) = match listing {
                Some(Listing { rows, read }) => {
                    let row = rows.await.ok().and_then(|mut rows| rows.pop());
                    (row, Some(read))
                }
                None => (None, None),
            };
            let Some(Listed {
                handle,
                events,
                state,
                network,
                ..
            }) = row
            else {
                let _gone = this.update(cx, |this, cx| this.stayed_stopped(index, cx));
                return;
            };
            let unheard = handle.clone();
            let next = Next {
                why,
                handle: Arc::new(handle),
                policy: network.kind(),
                state,
            };
            if this
                .update(cx, |this, cx| this.take_over(index, next, cx))
                .is_err()
            {
                // The window went while the account started: nobody else
                // knows this actor.
                let (done, _ended) = oneshot::channel();
                let _sent = unheard.command(Command::Stop { done });
                return;
            }
            let heard = this.clone();
            cx.spawn(async move |cx| drain_events(&heard, cx, index, events).await)
                .detach();
            let keys = match read {
                Some(read) => read.await.unwrap_or_default(),
                None => Vec::new(),
            };
            let user_id = keys.into_iter().find_map(|read| read.user_id);
            let _gone = this.update(cx, |this, cx| {
                if let Some(model) = this.accounts.get_mut(index)
                    && user_id.is_some()
                {
                    model.user_id = user_id;
                }
                this.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
    }

    /// The change left account `index` stopped.
    pub(super) fn stayed_stopped(&mut self, index: usize, cx: &mut Context<'_, Self>) {
        self.reroutes.running.remove(&index);
        self.reroutes.stopped.insert(index);
        if let Some(model) = self.accounts.get_mut(index) {
            model.state = AccountState::Stopped;
        }
        self.status = Some(StatusLine::failed(STAYED_STOPPED));
        self.data_revision += 1;
        cx.notify();
    }

    /// Account `index` goes on with `next`, in the slot and with the panels
    /// it has.
    pub(super) fn take_over(&mut self, index: usize, next: Next, cx: &mut Context<'_, Self>) {
        self.reroutes.running.remove(&index);
        self.reroutes.stopped.remove(&index);
        if self.accounts.get(index).is_none_or(|a| a.removed) {
            // The account left the window meanwhile: nobody else would stop
            // what was started for it.
            let (done, _ended) = oneshot::channel();
            let _sent = next.handle.command(Command::Stop { done });
            return;
        }
        *self.reroutes.runs.entry(index).or_default() += 1;
        self.reroutes.old_rooms.insert(index);
        self.reroutes.old_tab_rooms.insert(index);
        let Some(model) = self.accounts.get_mut(index) else {
            return;
        };
        let changed = model.policy != next.policy;
        model.handle = next.handle;
        model.policy = next.policy;
        model.state = next.state;
        // Nobody will say when these end.
        model.typing.clear();
        model.held.clear();
        self.requests.forget_lists(index);
        let acct = model.acct;
        if changed && cx.has_global::<SettingsGlobal>() {
            let info = kyubi_settings::store::AccountInfo {
                profile: model.profile.clone(),
                network: next.policy,
            };
            cx.update_global::<SettingsGlobal, _>(|g, _| g.0.set_account(&acct.to_string(), info));
        }
        // `network.require_tor` speaks up again for the connection it has.
        self.tor_told.remove(&acct);
        self.ask_again(index, cx);
        self.notice = Some(next.why.words().into());
        // The setting may have come on while the account was between its
        // two actors, whatever became of its connection (NP-4).
        self.stop_accounts_without_tor(cx);
        self.data_revision += 1;
        cx.notify();
    }

    /// Asks account `index`'s actor for everything the window shows of the
    /// account, which it asked another actor for before. Only this account
    /// is asked, and only for what is open (D11).
    fn ask_again(&mut self, index: usize, cx: &mut Context<'_, Self>) {
        let Some(model) = self.accounts.get(index) else {
            return;
        };
        let _sent = model.handle.command(Command::WatchSpaceSetting {
            key: nav_style::SORT.to_owned(),
        });
        if self.nav.account == index {
            let _sent = model
                .handle
                .command(Command::BrowseTab { tab: self.nav.tab });
        }
        self.features
            .account_again(index, &model.handle, model.policy, cx);
        for room in self.features.opened(index) {
            self.lists.rebuilt(index, room);
            self.ask_timeline(index, room, cx);
        }
        self.threads_again(index);
        self.pins_again(index);
        self.focused_again(index);
        self.members_again(index, cx);
        self.manage_again(index);
        self.room_info_again(index);
        self.people_again(index);
        self.searches_again(index, cx);
        self.browsers_again(index, cx);
        self.verification_again(index);
        self.recoveries.remove(&index);
        self.avatars.ask_again(Some(index));
        self.previews.ask_again(Some(index));
        self.unread.end_reading();
        self.rows_shown_changed(index, cx);
    }
}
