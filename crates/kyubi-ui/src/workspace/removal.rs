// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The account manager's removal dialog, and the removal run it starts
//! ([accounts-and-crypto.md, Removing an account](../../../../docs/accounts-and-crypto.md#removing-an-account);
//! [verification.md §20](../../../../docs/verification.md#20-storage-decisions),
//! ST-13 to ST-17).
//!
//! `shift-d` (`account_manager::RemoveAccount`) opens the dialog for the
//! selected account, to sign its device out and delete everything kyubi
//! holds for it; `shift-f` (`account_manager::ForgetAccount`) opens it to
//! do the same without the sign-out. `enter` confirms
//! (`account_removal::Confirm`). The account's settings go with it: they
//! are sealed with the rest of what kyubi holds for it (D620).
//! For "Remove account" the account's own actor then reads whether this is
//! its last device and whether recovery is set up, and the core decides
//! whether the removal begins: with the keys at stake the dialog shows the
//! warning that encrypted history becomes unreadable everywhere, and only
//! `ctrl-enter` (`account_removal::ConfirmKeyLoss`) goes on, reading the
//! facts again, while `alt-r` (`account_removal::SetUpRecoveryFirst`)
//! closes the dialog with nothing removed and sets up the account's
//! recovery in its verification panel. `escape` closes the dialog
//! (`account_removal::Cancel`) before the run starts.
//!
//! The run belongs to the process's one `Removals`, the account manager's
//! (`kyubi_matrix::account::manager::Manager`). Each step is carried out
//! for its ticket's account alone, by `kyubi_matrix::account::removal`'s
//! effects or, for `ClosePanels`, by the workspace edit `close_account`
//! (LT-32), and handed back with whether it succeeded; what follows is the
//! core's answer. One account per action: nothing here fans out (D11).
//! When the run finishes, every module's `on_removed` hook runs and the
//! account's slot in the window stays, marked removed, so no other
//! account's index, `acct:<n>` or panel moves.

use std::collections::HashMap;
use std::sync::Arc;

use gpui::{
    AnyElement, AsyncWindowContext, BorrowAppContext as _, Context, InteractiveElement as _,
    IntoElement as _, ParentElement as _, Role, SharedString, StatefulInteractiveElement as _,
    Styled as _, WeakEntity, Window, div,
};
use kyubi_core::account_state::AccountState;
use kyubi_core::layout::AcctRef;
use kyubi_core::storage::{
    RemovalFacts, RemovalKind, RemovalNext, RemovalRefusal, RemovalStep, RemovalTicket, Removals,
};
use kyubi_matrix::account::actor::{AccountHandle, Command};
use kyubi_matrix::account::manager::Manager;
use kyubi_matrix::account::removal::{self, KeyLossFacts, step_name, ticket_acct};

use super::questions::Answer;
use kyubi_matrix::storage::AcctId;
use tokio::sync::oneshot;

use super::staged::InPlace as _;
use super::status::StatusLine;
use super::tasks::watched::Own;
use super::{PanelKind, Workspace};
use crate::accounts::{AccountsGlobal, Reader, Text};
use crate::settings::SettingsGlobal;

/// The dialog's actions.
pub mod removal_actions {
    gpui::actions!(
        account_removal,
        [
            /// Remove the account as the dialog says. For "Remove account"
            /// with the keys at stake, the dialog asks again.
            Confirm,
            /// Go on although encrypted history becomes unreadable
            /// everywhere: the answer to the key-loss warning.
            ConfirmKeyLoss,
            /// Set up recovery before removing the account: the other
            /// answer to the key-loss warning, which closes the dialog,
            /// opens the account's verification panel and starts the
            /// setup there.
            SetUpRecoveryFirst,
            /// Save the account's room keys to a file before removing it:
            /// the other answer where keys are on this device only. It closes
            /// the dialog and asks for the file's passphrase.
            ExportKeysFirst,
            /// Close the dialog without removing anything.
            Cancel,
        ]
    );
}

/// The warning the dialog shows when the keys are at stake (ST-16).
const KEY_LOSS_WARNING: &str = "This may be the account's last device without \
     recovery set up (or that could not be checked): once it is removed, its encrypted history \
     can become unreadable everywhere.";

/// The same where there is recovery or another device, but not every key is in
/// the backup.
const KEYS_HERE_WARNING: &str = "This device holds message keys that are not in the key backup (or \
     that could not be checked). Once it is removed, the messages they open can become unreadable \
     everywhere, also on your other devices, which may not have these keys. Export the keys first \
     to keep them.";

/// Why keys may be lost.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Loss {
    /// There is no recovery, or that could not be read.
    NoRecovery,
    /// Keys are on this device that no recovery brings back.
    OnlyHere,
}

impl Loss {
    fn of(facts: KeyLossFacts) -> Self {
        // Without recovery every key may be lost, and setting it up comes
        // first; what stays then is asked about the next time.
        let others = facts.last_device == Some(false) || facts.recovery_set_up == Some(true);
        if others && facts.only_here {
            Self::OnlyHere
        } else {
            Self::NoRecovery
        }
    }

    const fn warning(self) -> &'static str {
        match self {
            Self::NoRecovery => KEY_LOSS_WARNING,
            Self::OnlyHere => KEYS_HERE_WARNING,
        }
    }
}

/// Where a removal dialog is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Stage {
    /// Asking the user, before anything is done.
    Confirm,
    /// The account's actor is reading the key-loss facts.
    Reading,
    /// The keys are at stake and the user has not confirmed that.
    KeyLoss(Loss),
    /// The run is at this step.
    Running(RemovalStep),
    /// The run ended at this step, which failed. The registry entry stays;
    /// the user can run the removal again.
    Failed(RemovalStep),
}

impl Stage {
    fn name(self) -> &'static str {
        match self {
            Stage::Confirm => "confirm",
            Stage::Reading => "reading",
            Stage::KeyLoss(_) => "key_loss",
            Stage::Running(_) => "running",
            Stage::Failed(_) => "failed",
        }
    }

    fn step(self) -> Option<RemovalStep> {
        match self {
            Stage::Running(step) | Stage::Failed(step) => Some(step),
            Stage::Confirm | Stage::Reading | Stage::KeyLoss(_) => None,
        }
    }
}

/// One panel's removal dialog.
struct RemovalDialog {
    /// The account, by its index in the window's accounts.
    account: usize,
    kind: RemovalKind,
    stage: Stage,
}

/// The account manager panels' removal dialogs.
#[derive(Default)]
pub(super) struct RemovalUi {
    /// Each panel's open dialog, by `PanelId`.
    dialogs: HashMap<u64, RemovalDialog>,
    /// Reads and runs in flight, for the idle signal.
    pub(super) pending: usize,
    /// The accounts whose panels a run has closed, by index: from then on
    /// their settings have no tab. A run that failed gives it back.
    pub(super) leaving: Vec<usize>,
}

/// One of the dialog's actions, as [`Workspace::removal_step`] takes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RemovalAct {
    Confirm,
    ConfirmKeyLoss,
    SetUpRecoveryFirst,
    ExportKeysFirst,
    Cancel,
}

/// An open removal dialog, for the snapshot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemovalSnap {
    /// The account it removes, by its position from 1.
    pub account: usize,
    /// `remove` or `forget_locally`.
    pub kind: &'static str,
    /// `confirm`, `reading`, `key_loss`, `running` or `failed`.
    pub stage: &'static str,
    /// The step the run is at, or ended at: `sign_out`, `close_panels`,
    /// `stop_actor`, `delete_secrets`, `delete_data`, `delete_cache`,
    /// `delete_settings` or `delete_entry`.
    pub step: Option<&'static str>,
}

fn kind_name(kind: RemovalKind) -> &'static str {
    match kind {
        RemovalKind::Remove => "remove",
        RemovalKind::ForgetLocally => "forget_locally",
    }
}

/// What step `step` of a removal does, for its line in Tasks.
const fn step_words(step: RemovalStep) -> &'static str {
    match step {
        RemovalStep::SignOut => "Signing out",
        RemovalStep::ClosePanels => "Closing its panels",
        RemovalStep::StopActor => "Disconnecting",
        RemovalStep::DeleteSecrets => "Deleting its keys",
        RemovalStep::DeleteData => "Deleting its messages",
        RemovalStep::DeleteCache => "Deleting its cached files",
        RemovalStep::DeleteSettings => "Deleting its settings",
        RemovalStep::DeleteEntry => "Taking it off the list",
    }
}

/// What a removal that signs out begins with, for an account with `facts`.
fn removal_of(facts: KeyLossFacts, key_loss_confirmed: bool) -> RemovalFacts {
    RemovalFacts {
        kind: RemovalKind::Remove,
        last_device: facts.last_device,
        recovery_set_up: facts.recovery_set_up,
        only_here: facts.only_here,
        key_loss_confirmed,
        keep_settings: false,
    }
}

/// Whether signing an account with `facts` out would lose its keys: the
/// core's answer to a removal that nobody confirmed (ST-16), which is not
/// begun here.
pub(crate) fn keys_at_stake(facts: KeyLossFacts) -> bool {
    let nobody = kyubi_core::key_pool::AcctId::new(0);
    Removals::idle()
        .begin(nobody, removal_of(facts, false))
        .is_err()
}

/// The account manager `kyubi` installed, if this build has one.
pub(super) fn manager(cx: &gpui::App) -> Option<Arc<Manager>> {
    cx.try_global::<AccountsGlobal>().map(|g| Arc::clone(&g.0))
}

impl Workspace {
    /// The indices of the accounts that are not removed, in the order the
    /// user gave them (D941).
    pub(super) fn live_accounts(&self) -> Vec<usize> {
        let mut live: Vec<(u32, usize)> = self
            .accounts
            .iter()
            .enumerate()
            .filter(|(_, a)| !a.removed)
            .map(|(i, a)| (a.order, i))
            .collect();
        live.sort_unstable();
        live.into_iter().map(|(_, i)| i).collect()
    }

    /// `account_manager::RemoveAccount` and `ForgetAccount`: opens the
    /// removal dialog for the focused account manager's selected account.
    /// A dialog already open there stays as it is.
    pub(super) fn open_removal(&mut self, kind: RemovalKind, cx: &mut Context<'_, Self>) {
        let Some(panel) = self.focused_manager() else {
            return;
        };
        if self.manager_asks(panel) {
            return;
        }
        let Some(account) = self.manager_selection(panel) else {
            self.status = Some("Refused: select an account first (j, k)".into());
            cx.notify();
            return;
        };
        self.account_page.devices.remove(&panel);
        self.removal
            .dialogs
            .entry(panel)
            .or_insert_with(|| RemovalDialog {
                account,
                kind,
                stage: Stage::Confirm,
            });
        self.data_revision += 1;
        cx.notify();
    }

    /// Carries out one of the dialog's actions on the focused panel's
    /// dialog.
    pub(super) fn removal_step(
        &mut self,
        act: RemovalAct,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(panel) = self.focused_manager() else {
            return;
        };
        let Some(dialog) = self.removal.dialogs.get_mut(&panel) else {
            return;
        };
        match (act, dialog.stage) {
            (RemovalAct::Cancel, Stage::Confirm | Stage::KeyLoss(_) | Stage::Failed(_)) => {
                self.removal.dialogs.remove(&panel);
                self.sync_focus(window, cx);
            }
            (RemovalAct::Confirm, Stage::Confirm | Stage::Failed(_)) => {
                self.read_and_begin(panel, false, window, cx);
                return;
            }
            (RemovalAct::ConfirmKeyLoss, Stage::KeyLoss(_)) => {
                self.read_and_begin(panel, true, window, cx);
                return;
            }
            (RemovalAct::SetUpRecoveryFirst, Stage::KeyLoss(Loss::NoRecovery)) => {
                let account = dialog.account;
                self.removal.dialogs.remove(&panel);
                self.set_up_recovery_first(account, window, cx);
                return;
            }
            (RemovalAct::ExportKeysFirst, Stage::KeyLoss(Loss::OnlyHere)) => {
                let account = dialog.account;
                self.removal.dialogs.remove(&panel);
                self.export_keys_of(account, None, window, cx);
                return;
            }
            // Nothing else is taken while the facts are read or the run
            // goes on, and the key-loss answer only where it was asked.
            _ => return,
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// Reads the key-loss facts through the account's own actor, for
    /// "Remove account", then asks the core whether the removal begins.
    /// "Forget locally" needs no server and reads nothing.
    fn read_and_begin(
        &mut self,
        panel: u64,
        key_loss_confirmed: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(account) = self.removal.dialogs.get(&panel).map(|d| d.account) else {
            return;
        };
        if self.reroutes.runs(account) || self.deed_of(account) {
            self.status = Some("Refused: another change to this account is not finished".into());
            cx.notify();
            return;
        }
        let Some(dialog) = self.removal.dialogs.get_mut(&panel) else {
            return;
        };
        let Some(model) = self.accounts.get(account).filter(|m| !m.removed) else {
            self.status = Some("Refused: no such account".into());
            cx.notify();
            return;
        };
        if dialog.kind == RemovalKind::ForgetLocally {
            self.begin_removal(
                panel,
                KeyLossFacts::default(),
                key_loss_confirmed,
                window,
                cx,
            );
            return;
        }
        let (done, answer) = removal::key_loss_reply();
        // An actor that has stopped reads nothing: the core counts that as
        // the worse case.
        let _sent = model.handle.command(Command::ReadKeyLoss { done });
        dialog.stage = Stage::Reading;
        self.removal.pending += 1;
        self.data_revision += 1;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let facts = answer.await.unwrap_or_default();
            let _updated = this.in_place(cx, |this, window, cx| {
                this.removal.pending = this.removal.pending.saturating_sub(1);
                // The facts are of the account they were read for alone.
                let reads =
                    |d: &RemovalDialog| d.account == account && matches!(d.stage, Stage::Reading);
                if !this.removal.dialogs.get(&panel).is_some_and(reads) {
                    this.data_revision += 1;
                    cx.notify();
                    return;
                }
                this.begin_removal(panel, facts, key_loss_confirmed, window, cx);
            });
        })
        .detach();
    }

    /// `account_removal::SetUpRecoveryFirst`, after the dialog closed:
    /// opens account `account`'s verification panel and, once it is the
    /// focused panel, has the account set up recovery there
    /// (`verification::SetUpRecovery`), which shows the recovery key once.
    /// Nothing is removed; the user runs the removal again afterwards, and
    /// the facts are read again then.
    fn set_up_recovery_first(
        &mut self,
        account: usize,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let open = super::verification::actions::Open {
            account: Some(account + 1),
        };
        self.open_verification(&open, window, cx);
        if self.panel_kind(self.layout.focused_panel()) == PanelKind::Verification(account) {
            self.set_up_recovery(cx);
        } else {
            self.sync_focus(window, cx);
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// Puts the dialog of `panel` at the key-loss warning, as the core's
    /// `KeyLossUnconfirmed` does: view tests install no account manager, so
    /// the core is never asked there.
    #[cfg(test)]
    pub(super) fn removal_at_key_loss(&mut self, panel: u64, facts: KeyLossFacts) {
        if let Some(dialog) = self.removal.dialogs.get_mut(&panel) {
            dialog.stage = Stage::KeyLoss(Loss::of(facts));
        }
    }

    /// Asks the core whether the dialog's removal begins with `facts`, and
    /// starts the run when it does.
    fn begin_removal(
        &mut self,
        panel: u64,
        facts: KeyLossFacts,
        key_loss_confirmed: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(manager) = manager(cx) else {
            if let Some(dialog) = self.removal.dialogs.get_mut(&panel) {
                dialog.stage = Stage::Confirm;
            }
            self.status = Some("Refused: no account manager in this build".into());
            self.data_revision += 1;
            cx.notify();
            return;
        };
        let Some(dialog) = self.removal.dialogs.get_mut(&panel) else {
            return;
        };
        let Some(model) = self.accounts.get(dialog.account).filter(|m| !m.removed) else {
            return;
        };
        let request = RemovalFacts {
            kind: dialog.kind,
            last_device: facts.last_device,
            recovery_set_up: facts.recovery_set_up,
            only_here: facts.only_here,
            key_loss_confirmed,
            keep_settings: false,
        };
        match manager.begin_removal(model.acct, request) {
            Ok(ticket) => {
                dialog.stage = Stage::Running(ticket.step());
                let handle = Arc::clone(&model.handle);
                self.status = None;
                self.removal.pending += 1;
                cx.spawn_in(window, async move |this, cx| {
                    let _ended = run(this, cx, manager, handle, Some(panel), ticket).await;
                })
                .detach();
            }
            Err(RemovalRefusal::KeyLossUnconfirmed) => {
                dialog.stage = Stage::KeyLoss(Loss::of(facts));
            }
            Err(RemovalRefusal::Busy) => {
                dialog.stage = Stage::Confirm;
                self.status = Some("Refused: another removal runs; one runs at a time".into());
            }
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// Asks the actor of `acct` whether signing it out would lose its keys,
    /// for the question a profile's deletion asks (D244); none when the
    /// account is not here. An actor that does not answer counts as the
    /// worse case.
    pub(crate) fn read_key_loss(&self, acct: AcctId) -> Option<oneshot::Receiver<KeyLossFacts>> {
        let model = self
            .accounts
            .iter()
            .find(|a| !a.removed && a.acct == acct)?;
        let (done, answer) = removal::key_loss_reply();
        let _sent = model.handle.command(Command::ReadKeyLoss { done });
        Some(answer)
    }

    /// Signs `acct` out and removes it as a step of its profile's deletion
    /// (D244), which has no dialog here: the facts are read again, and keys
    /// that have come to be at stake since stop it unless `loss_confirmed`.
    /// Answers whether the account is gone; the answer is dropped where the
    /// removal does not begin.
    pub(crate) fn remove_with_profile(
        &mut self,
        acct: AcctId,
        loss_confirmed: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> oneshot::Receiver<bool> {
        let (tx, ended) = oneshot::channel();
        let index = self
            .accounts
            .iter()
            .position(|a| !a.removed && a.acct == acct);
        let Some((index, manager)) = index.zip(manager(cx)) else {
            return ended;
        };
        if self.reroutes.runs(index) || self.deed_of(index) {
            return ended;
        }
        let Some((handle, facts)) = self
            .accounts
            .get(index)
            .map(|model| Arc::clone(&model.handle))
            .zip(self.read_key_loss(acct))
        else {
            return ended;
        };
        self.removal.pending += 1;
        self.data_revision += 1;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let facts = facts.await.unwrap_or_default();
            let begun = manager.begin_removal(acct, removal_of(facts, loss_confirmed));
            let gone = if let Ok(ticket) = begun {
                run(this, cx, manager, handle, None, ticket).await
            } else {
                let _updated = this.update(cx, |this, cx| {
                    this.removal.pending = this.removal.pending.saturating_sub(1);
                    this.data_revision += 1;
                    cx.notify();
                });
                false
            };
            let _heard = tx.send(gone);
        })
        .detach();
        ended
    }

    /// `ClosePanels`: runs the workspace edit `close_account` for the
    /// ticket's account (LT-32). Answers whether the edit was made.
    pub(super) fn close_panels_of(
        &mut self,
        ticket: &RemovalTicket,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        if ticket.step() != RemovalStep::ClosePanels {
            return false;
        }
        let acct = ticket_acct(ticket);
        let Some(index) = self
            .accounts
            .iter()
            .position(|a| !a.removed && a.acct == acct)
        else {
            return false;
        };
        let Some(raw) = index.checked_add(1).and_then(|r| u32::try_from(r).ok()) else {
            return false;
        };
        let focused = self.layout.focused_panel();
        let closed = self.layout.close_account(AcctRef::new(raw)).is_ok();
        if closed {
            self.layout_changed(cx);
            // The window's settings stay open, without the account's tab.
            self.removal.leaving.push(index);
            self.settle_tabs(cx);
        }
        // The user may be typing elsewhere meanwhile.
        if self.layout.focused_panel() != focused {
            self.sync_focus(window, cx);
        }
        cx.notify();
        closed
    }

    /// The dialog of `panel`, if it is still that of the removal of `acct`
    /// that runs: a layout opened meanwhile closes it, and numbers its panels
    /// afresh (LT-12). None for a removal that a profile's deletion runs.
    fn run_dialog(&mut self, panel: Option<u64>, acct: AcctId) -> Option<&mut RemovalDialog> {
        let accounts = &self.accounts;
        let runs = |d: &&mut RemovalDialog| {
            accounts.get(d.account).is_some_and(|a| a.acct == acct)
                && matches!(d.stage, Stage::Running(_))
        };
        self.removal.dialogs.get_mut(&panel?).filter(runs)
    }

    /// Closes the dialog of `panel`, if it is the run's.
    fn close_run_dialog(&mut self, panel: Option<u64>, acct: AcctId) {
        if self.run_dialog(panel, acct).is_some()
            && let Some(panel) = panel
        {
            self.removal.dialogs.remove(&panel);
        }
    }

    /// Marks where the run is, for the dialog of `panel`.
    fn removal_at(
        &mut self,
        panel: Option<u64>,
        acct: AcctId,
        stage: Stage,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(dialog) = self.run_dialog(panel, acct) {
            dialog.stage = stage;
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// The run ended: finished, failed, or not the core's run any more.
    fn removal_ended(
        &mut self,
        panel: Option<u64>,
        acct: AcctId,
        next: &RemovalNext,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.removal.pending = self.removal.pending.saturating_sub(1);
        let accounts = &self.accounts;
        let others = |a: &usize| accounts.get(*a).is_some_and(|a| a.acct != acct);
        self.removal.leaving.retain(others);
        match next {
            RemovalNext::Finished => {
                let focused = self.layout.focused_panel();
                self.close_run_dialog(panel, acct);
                if let Some(index) = self
                    .accounts
                    .iter()
                    .position(|a| !a.removed && a.acct == acct)
                {
                    self.close_quiet_of(index, window, cx);
                    self.account_removed(index, cx);
                    // A panel of the account opened after `ClosePanels`,
                    // while the run went on, closes now; the slot refuses
                    // any further open.
                    if let Ok(raw) = u32::try_from(index + 1)
                        && self.layout.close_account(AcctRef::new(raw)).is_ok()
                    {
                        self.layout_changed(cx);
                    }
                    match panel.filter(|_| self.layout.focused_panel() == focused) {
                        Some(panel) => self.sync_focus_from(panel, window, cx),
                        None => self.sync_focus(window, cx),
                    }
                }
                self.notice = Some("Account removed".into());
            }
            RemovalNext::Failed(step) => {
                if let Some(dialog) = self.run_dialog(panel, acct) {
                    dialog.stage = Stage::Failed(*step);
                }
                self.status = Some(StatusLine::failed(format!(
                    "Removal stopped at {}; the account is still listed, run it again",
                    step_name(*step)
                )));
            }
            RemovalNext::NotRunning | RemovalNext::Do(_) => {
                self.close_run_dialog(panel, acct);
                self.status = Some(StatusLine::failed(
                    "Removal stopped: the run was not the core's",
                ));
            }
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// The run lost a ticket (a storage step's thread ended without an
    /// answer): the core's run stays busy until the process ends.
    fn removal_lost(&mut self, panel: Option<u64>, acct: AcctId, cx: &mut Context<'_, Self>) {
        self.removal.pending = self.removal.pending.saturating_sub(1);
        self.close_run_dialog(panel, acct);
        self.status = Some(StatusLine::failed(
            "Removal stopped: a step did not answer; restart Kyubi",
        ));
        self.data_revision += 1;
        cx.notify();
    }

    /// The account at `index` is removed: its slot stays, marked removed
    /// and emptied, so no other account's index moves; every module hears
    /// of it once; the navigator browses a live account; nothing of the
    /// account is selected any more. Its gate state goes back to none, so
    /// a settings write resolves nothing for it: `resolve_account` waits
    /// for server facts the stopped actor never sends, and no hook or
    /// service follows `on_removed`. The settings store forgets the account
    /// (`forget_account`, the inverse of what `account_started` recorded).
    pub(super) fn account_removed(&mut self, index: usize, cx: &mut Context<'_, Self>) {
        if let Some(model) = self.accounts.get(index)
            && cx.has_global::<SettingsGlobal>()
        {
            let name = model.acct.to_string();
            cx.update_global::<SettingsGlobal, _>(|g, _| g.0.forget_account(&name));
        }
        if let Some(model) = self.accounts.get(index) {
            let acct = model.acct.to_string();
            self.drop_layout_account(&acct, cx);
        }
        self.empty_slot(index, cx);
    }

    /// Marks the slot at `index` removed and empties it, as
    /// [`Self::account_removed`] says, for an account that is removed or that
    /// moves to another profile. The settings store is left alone: an
    /// account that moves keeps its own settings (B192).
    pub(super) fn empty_slot(&mut self, index: usize, cx: &mut Context<'_, Self>) {
        let Some(model) = self.accounts.get_mut(index) else {
            return;
        };
        model.removed = true;
        model.rooms.clear();
        model.timelines.clear();
        model.typing.clear();
        model.held.clear();
        model.identities.clear();
        model.spaces.clear();
        model.strip.clear();
        model.outside_spaces.clear();
        model.tab_rooms.clear();
        model.out.clear();
        model.deleted.clear();
        model.tab_rooms_for = None;
        model.space_children.clear();
        model.own_profile = None;
        model.user_id = None;
        let acct = model.acct;
        self.recoveries.remove(&index);
        self.forget_verification_account(index);
        self.forget_manager_account(index);
        self.acting.forget_account(index);
        self.deleting.forget_account(index);
        self.knocking.forget_account(index);
        self.share_history.forget_account(index);
        self.requests.forget_account(index);
        self.put_out.forget_account(index);
        self.read_by_others.forget_account(index);
        self.own_deleted.forget_account(index);
        self.avatars.forget_account(index);
        self.link_tips.forget_account(index);
        self.changes.forget_account(index);
        self.previews.forget_account(index);
        self.texts.forget_account(index);
        self.file_facts.forget_account(index);
        self.arrived.forget_account(index);
        self.packs.forget_account(index);
        self.bots.forget_account(index);
        self.buttons.forget_account(index);
        self.drafts.forget_account(index);
        self.edits.forget_account(index);
        self.manage.forget_account(index);
        self.poll_dialogs.forget_account(index);
        self.completion.forget_account(index);
        self.vim.forget_account(acct);
        self.room_commands.forget_account(index);
        self.joined.forget_account(index);
        self.media.forget_account(index);
        self.forwards.forget_account(index);
        self.forget_review_account(index);
        self.membership.forget_account(index);
        self.forget_landing_of(index, cx);
        self.inbox.forget_account(index);
        if let Some(model) = self.accounts.get_mut(index) {
            model.heard = crate::heard::HeardNotes::default();
        }
        self.privacy.forget_account(index);
        self.privacy_changed(cx);
        self.forget_broadcast_account(index);
        self.tasks.forget_account(index);
        self.keep_tasks(cx);
        self.source.forget_account(index);
        self.several.forget_account(index);
        self.forget_focused_account(index);
        self.forget_closed_browsers(index);
        self.forget_quiet_account(index, cx);
        self.forget_search_account(index);
        self.forget_room_info_account(index);
        self.forget_person_account(index);
        self.readers.forget_account(index);
        self.reroutes.forget_account(index);
        self.forget_network_map_account(index, true, cx);
        self.rests.forget_account(index);
        self.tor_told.remove(&acct);
        if self.nav.account == index
            && let Some(&next) = self.live_accounts().first()
        {
            self.browse_account(next, cx);
        }
        self.features.account_removed(index, acct, cx);
        self.forget_previous_account(index);
        self.settle_tabs(cx);
        self.refresh_markers(cx);
    }

    /// Whether account manager `panel` holds its removal dialog open: its
    /// key context then says `removing`.
    pub(super) fn removing(&self, panel: u64) -> bool {
        self.removal.dialogs.contains_key(&panel)
    }

    /// Forgets the removal dialogs of panels that are gone. `live` lists
    /// the open panels' raw IDs. A run whose dialog is gone goes on.
    pub(super) fn keep_removal(&mut self, live: &[u64]) {
        self.removal.dialogs.retain(|raw, _| live.contains(raw));
    }

    /// The panel's removal dialog, while it is open.
    pub(super) fn render_removal_dialog(&self, p: u64) -> Option<AnyElement> {
        let dialog = self.removal.dialogs.get(&p)?;
        let t = &self.tokens;
        let account = self.accounts.get(dialog.account);
        let gone = account.is_some_and(|a| a.state == AccountState::SignedOut);
        let title = Text::new(|reader| {
            let name = account.map_or("", |a| a.name(reader));
            match dialog.kind {
                RemovalKind::Remove => format!("Remove {name}: sign this device out and delete it"),
                // The homeserver has said that this device is gone.
                RemovalKind::ForgetLocally if gone => {
                    format!("Remove {name}: delete it here, where it is signed out already")
                }
                RemovalKind::ForgetLocally => format!(
                    "Remove {name} without signing out: delete it here; the device stays on the \
                     server until another client removes it"
                ),
            }
        });
        let base = format!("kyubi.panel.account_manager.{p}.removal");
        let progress = match dialog.stage {
            Stage::Confirm | Stage::KeyLoss(_) => None,
            Stage::Reading => Some("Checking the account's keys".to_owned()),
            Stage::Running(step) => Some(format!("Removing: {}", step_name(step))),
            Stage::Failed(step) => Some(format!(
                "Stopped at {}; the account is still listed",
                step_name(step)
            )),
        };
        let yes = |text: &str| Answer::strong("confirm", text.to_owned(), removal_actions::Confirm);
        let mut answers = match dialog.stage {
            Stage::Confirm => vec![yes("Remove")],
            Stage::Failed(_) => vec![yes("Try again")],
            Stage::KeyLoss(loss) => vec![
                match loss {
                    Loss::NoRecovery => Answer::strong(
                        "set_up_recovery",
                        "Set up recovery first".to_owned(),
                        removal_actions::SetUpRecoveryFirst,
                    ),
                    Loss::OnlyHere => Answer::strong(
                        "export_keys",
                        "Export the keys first".to_owned(),
                        removal_actions::ExportKeysFirst,
                    ),
                },
                Answer::plain(
                    "confirm_key_loss",
                    "Go on anyway".to_owned(),
                    removal_actions::ConfirmKeyLoss,
                ),
            ],
            Stage::Reading | Stage::Running(_) => Vec::new(),
        };
        if !answers.is_empty() {
            answers.push(Answer::cancel(removal_actions::Cancel));
        }
        let loss = match dialog.stage {
            Stage::KeyLoss(loss) => Some(loss),
            _ => None,
        };
        let ids = account.and_then(crate::accounts::AccountModel::drawn_id);
        Some(
            self.question(Role::Dialog, &base, title.label)
                .key_context("AccountRemoval")
                .child(super::navigator_view::id_wrap(
                    &title.drawn,
                    ids.as_slice(),
                    &format!("{base}-text"),
                ))
                .children(loss.map(|loss| {
                    div()
                        .id(SharedString::from(format!("removal-key-loss-{p}")))
                        .role(Role::Alert)
                        .aria_label(loss.warning())
                        .accessibility_id(format!("{base}.key_loss"))
                        .text_color(t.warning)
                        .child(loss.warning())
                }))
                .children(progress.map(|text| {
                    div()
                        .id(SharedString::from(format!("removal-progress-{p}")))
                        .role(Role::Status)
                        .aria_label(text.clone())
                        .accessibility_id(format!("{base}.progress"))
                        .text_color(t.text_muted)
                        .child(text)
                }))
                .children((!answers.is_empty()).then(|| self.answers(p, &base, answers, &[])))
                .into_any_element(),
        )
    }

    /// Account manager `p`'s removal dialog, for the snapshot.
    pub(super) fn removal_snap(&self, p: u64) -> Option<RemovalSnap> {
        self.removal.dialogs.get(&p).map(|dialog| RemovalSnap {
            account: dialog.account + 1,
            kind: kind_name(dialog.kind),
            stage: dialog.stage.name(),
            step: dialog.stage.step().map(step_name),
        })
    }
}

/// Carries out the run, one step at a time, each for its ticket's account
/// alone, handing every ticket back with whether its step succeeded; what
/// follows is the core's answer. Answers whether the account is gone.
/// `panel` has the dialog; a profile's deletion has none.
async fn run(
    this: WeakEntity<Workspace>,
    cx: &mut AsyncWindowContext,
    manager: Arc<Manager>,
    handle: Arc<dyn AccountHandle>,
    panel: Option<u64>,
    mut ticket: RemovalTicket,
) -> bool {
    let acct = ticket_acct(&ticket);
    let task = this.update(cx, |this, cx| {
        // By its label: a task's line is in the accessibility tree too.
        let index = this.accounts.iter().position(|a| a.acct == acct);
        let name = index.map(|index| this.account_name(index, Reader::Tree));
        let what = Own::Removal(name.unwrap_or_default());
        this.watch_work(None, what, step_words(ticket.step()), cx)
    });
    let task = task.ok();
    let ended = |this: &mut Workspace, ended, cx: &mut Context<'_, Workspace>| {
        if let Some(task) = task {
            this.watched_ended(task, ended, cx);
        }
    };
    loop {
        let (back, ok) = match ticket.step() {
            RemovalStep::SignOut => {
                let ok = match removal::sign_out(&ticket, handle.as_ref()) {
                    Ok(answer) => answer.await.unwrap_or(false),
                    Err(_refused) => false,
                };
                (ticket, ok)
            }
            RemovalStep::ClosePanels => {
                let ok = this
                    .in_place(cx, |this, window, cx| {
                        this.close_panels_of(&ticket, window, cx)
                    })
                    .unwrap_or(false);
                (ticket, ok)
            }
            RemovalStep::StopActor => {
                let ok = match removal::stop_actor(&ticket, handle.as_ref()) {
                    // An answer, or a sender dropped by an actor that was
                    // already gone: either way it has stopped.
                    Ok(answer) => {
                        let _stopped = answer.await;
                        true
                    }
                    Err(_refused) => false,
                };
                (ticket, ok)
            }
            RemovalStep::DeleteSecrets
            | RemovalStep::DeleteData
            | RemovalStep::DeleteCache
            | RemovalStep::DeleteSettings
            | RemovalStep::DeleteEntry => {
                if let Ok(answer) = manager.delete(ticket).await {
                    answer
                } else {
                    let _updated = this.update(cx, |this, cx| {
                        ended(this, Err("A step did not answer".to_owned()), cx);
                        this.removal_lost(panel, acct, cx);
                    });
                    return false;
                }
            }
        };
        match manager.removal_done(back, ok) {
            RemovalNext::Do(next) => {
                let step = next.step();
                ticket = next;
                let _updated = this.update(cx, |this, cx| {
                    if let Some(task) = task {
                        this.watched_stands(task, step_words(step), None, cx);
                    }
                    this.removal_at(panel, acct, Stage::Running(step), cx);
                });
            }
            end => {
                let _updated = this.in_place(cx, |this, window, cx| {
                    let gone = match &end {
                        RemovalNext::Finished => Ok(()),
                        RemovalNext::Failed(step) => Err(format!("{} failed", step_words(*step))),
                        RemovalNext::NotRunning | RemovalNext::Do(_) => Err("It stopped".into()),
                    };
                    ended(this, gone, cx);
                    this.removal_ended(panel, acct, &end, window, cx);
                });
                return matches!(end, RemovalNext::Finished);
            }
        }
    }
}

#[cfg(test)]
impl RemovalUi {
    /// The panels this keeps state for, by what it keeps, for the
    /// workspace walk's check that each names a live panel.
    pub(super) fn panel_keys(&self) -> Vec<(&'static str, Vec<u64>)> {
        vec![("RemovalUi.dialogs", self.dialogs.keys().copied().collect())]
    }
}
