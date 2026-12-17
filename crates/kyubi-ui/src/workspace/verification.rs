// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The verification panel of an account
//! ([accounts-and-crypto.md, Verification](../../../../docs/accounts-and-crypto.md#verification)):
//! the account's interactive verifications, its own device's, recovery's
//! and the key backup's state, the recovery key's one-time display and the
//! field the recovery key is typed into.
//!
//! One panel per account, in that account's context (D11), opened by
//! `verification::Open` (`space o v`) from any panel bound to the account,
//! and by `members::RequestVerification` in a members view, which asks the
//! selected member to verify through the panel's account
//! (`Command::RequestMemberVerification`). Every move of a flow is one of
//! five named actions on the selected flow: `Accept`, `StartSas`,
//! `AcceptSas`, `Confirm`, `Cancel`. Which of them a flow offers is the
//! core's answer (`kyubi_core::key_verification::allowed`, KV-1 to KV-5),
//! and each action is asked of the core (`permits`) before its command is
//! sent; the actor asks again over the SDK's own states, so a refused
//! command sends nothing either way. A flow is named by the actor's
//! [`FlowKey`]; no flow ID, device or user ID reaches the panel, its
//! accessibility IDs or its snapshot. The emoji of a SAS comparison are
//! shown, and given in the snapshot in clear: they are what the user
//! compares, and say nothing once the flow has ended.
//!
//! An incoming request for an account whose panel is not open leaves a
//! notice naming the account; the panel is not opened for the user, because
//! focus moves only on the user's action and the layout core has no open
//! that leaves focus where it is (TODO.md, Encryption in the UI).
//!
//! The recovery key: `verification::SetUpRecovery` has the actor set up
//! recovery (`Command::EnableRecovery`) and shows the key it answers with
//! once, until `DismissRecoveryKey` drops it. `CopyRecoveryKey` copies it
//! only through [`crate::secret_clipboard`], marked as sensitive, and asks
//! the clipboard `privacy.clipboard.secret_clear_secs` later to clear it
//! if it still holds it; where the marking is not built the copy is
//! refused. The key never reaches the
//! snapshot, an accessibility node, a log line, an error or a file: the
//! display is a node with a fixed label, and the key is drawn as plain
//! text, which has no node of its own. `EnterRecoveryKey` opens a masked
//! field that publishes no value (`with_value_exposed(false)`);
//! `SubmitRecoveryKey` sends what it holds as `Command::Recover` and clears
//! it.

use std::collections::HashMap;
use std::time::Duration;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, AppContext as _, Context, Entity, Focusable as _, InteractiveElement as _,
    IntoElement as _, ParentElement as _, Role, SharedString, StatefulInteractiveElement as _,
    Styled as _, Window, div,
};
use gpui_base::input::{Input, InputAccessibility, InputState};
use kyubi_core::key_verification::{self, FlowAction, FlowStep};
use kyubi_core::layout::{
    AcctRef, ContextKey, OpenKind, PanelAccounts, PanelFacts, PanelId, PanelRole,
};
use kyubi_core::navigator::Step;
use kyubi_matrix::account::actor::{AccountEvent, Command};
use kyubi_matrix::account::crypto::{
    BackupStatus, CryptoOutcome, DeviceStatus, FlowKey, FlowOutcome, RecoveryKey, RecoveryOutcome,
    RecoveryStatus, SasEmoji, VerificationStep, flow_reply, recovery_reply, reply, secret_key,
};
use kyubi_matrix::account::rows::UserKey;

use super::status::StatusLine;
use super::{PanelKind, Workspace, move_in};
use crate::secret_clipboard::{self, ClipboardError};

/// The view name in accessibility IDs and snapshots.
pub(super) const VERIFICATION_VIEW: &str = "verification";

/// How many seconds a copied recovery key stays on the clipboard:
/// `privacy.clipboard.secret_clear_secs` as the application scope resolves
/// it, read at each copy, or the setting's default when the settings cannot
/// be read.
fn secret_clear_secs(cx: &gpui::App) -> u32 {
    cx.try_global::<crate::settings::SettingsGlobal>()
        .and_then(|settings| {
            settings
                .0
                .stack(&kyubi_settings::store::Context::Window {
                    profile: kyubi_core::settings::DEFAULT_PROFILE,
                })
                .and_then(|stack| stack.group::<kyubi_settings::groups::Clipboard>())
                .ok()
        })
        .unwrap_or_default()
        .secret_clear_secs
}

/// The verification panel's actions (D25).
pub mod actions {
    #![expect(
        clippy::unsafe_derive_deserialize,
        reason = "the unsafe is in the impls gpui's Action derive generates; the argument struct holds an integer"
    )]

    use gpui::Action;
    use schemars::JsonSchema;
    use serde::Deserialize;

    /// Open an account's verification panel: the account given, by its
    /// position on the rail from 1, or else the focused panel's.
    #[derive(Clone, PartialEq, Eq, Debug, Default, Deserialize, JsonSchema, Action)]
    #[action(namespace = verification)]
    pub struct Open {
        /// The account's position on the rail, from 1 (its `acct:<n>`);
        /// the focused panel's account when absent.
        #[serde(default)]
        pub account: Option<usize>,
    }

    /// Select one verification of the panel by its key, as in its
    /// `.flow.<k>` ID. What selecting a flow through the accessibility tree
    /// does.
    #[derive(Clone, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = verification)]
    pub struct Select {
        /// The flow's key.
        pub flow: u64,
    }

    gpui::actions!(
        verification,
        [
            /// Select the next verification of the panel.
            SelectNext,
            /// Select the previous verification of the panel.
            SelectPrev,
            /// Accept the selected verification request.
            Accept,
            /// Start emoji verification on the selected, accepted request.
            StartSas,
            /// Accept the emoji verification the other side started.
            AcceptSas,
            /// Confirm that the selected verification's emoji match the
            /// other device's.
            Confirm,
            /// Cancel the selected verification, for example because the
            /// emoji differ.
            Cancel,
            /// Set up recovery for the panel's account, and show its
            /// recovery key once.
            SetUpRecovery,
            /// Copy the shown recovery key, marked as a secret; the
            /// clipboard is cleared again after
            /// `privacy.clipboard.secret_clear_secs` (45 seconds by default).
            CopyRecoveryKey,
            /// Say the recovery key is saved, and stop showing it. It
            /// cannot be shown again.
            DismissRecoveryKey,
            /// Type the recovery key, to verify this device with it.
            EnterRecoveryKey,
            /// Verify this device with the recovery key typed.
            SubmitRecoveryKey,
            /// Close the recovery-key field without using it.
            CancelRecoveryKey,
        ]
    );

    gpui::actions!(
        members,
        [
            /// Ask the selected member to verify, through the panel's
            /// account, and open the account's verification panel.
            RequestVerification,
        ]
    );
}

/// One verification flow as the panel shows it.
struct FlowRow {
    key: FlowKey,
    /// The latest step the actor sent; none for a flow this side asked for
    /// that has had no answer yet.
    step: Option<VerificationStep>,
    /// Whether this side asked for it.
    outgoing: bool,
    /// Whether the other device is this account's user's, when known.
    own_user: Option<bool>,
}

impl FlowRow {
    /// The core's name for the step, converted one to one: a flow this
    /// side asked for and that has no answer is at `Created`; emoji are
    /// shown when the SDK gave any.
    fn flow_step(&self) -> FlowStep {
        match &self.step {
            None => FlowStep::Created,
            Some(VerificationStep::Requested { .. }) => FlowStep::Requested,
            Some(VerificationStep::Ready) => FlowStep::Ready,
            Some(VerificationStep::SasCreated) => FlowStep::SasCreated,
            Some(VerificationStep::SasStarted) => FlowStep::SasStarted,
            Some(VerificationStep::SasAccepted) => FlowStep::SasAccepted,
            Some(VerificationStep::Emoji(emoji)) => FlowStep::Emoji {
                shown: !emoji.is_empty(),
            },
            Some(VerificationStep::Confirmed) => FlowStep::Confirmed,
            Some(VerificationStep::SasDone { .. }) => FlowStep::SasDone,
            Some(VerificationStep::Done) => FlowStep::Done,
            Some(VerificationStep::Cancelled { .. }) => FlowStep::Cancelled,
        }
    }

    fn step_name(&self) -> &'static str {
        self.step.as_ref().map_or("created", VerificationStep::name)
    }

    fn emoji(&self) -> &[SasEmoji] {
        match &self.step {
            Some(VerificationStep::Emoji(emoji)) => emoji,
            _ => &[],
        }
    }

    /// The actions the core offers at the flow's step (KV-1), by name.
    fn actions(&self) -> Vec<&'static str> {
        let set = key_verification::allowed(self.flow_step());
        FLOW_ACTIONS
            .iter()
            .filter(|(action, _)| set.has(*action))
            .map(|(_, name)| *name)
            .collect()
    }

    /// What the flow says to the user.
    fn describe(&self) -> String {
        let who = match (self.outgoing, self.own_user) {
            (_, Some(true)) => "another device of this account",
            (true, _) => "the member asked",
            (false, _) => "another user",
        };
        let what = match &self.step {
            None => "asked; waiting for an answer".to_owned(),
            Some(VerificationStep::Requested { .. }) => "asks to verify".to_owned(),
            Some(VerificationStep::Ready) => "accepted; start emoji verification".to_owned(),
            Some(VerificationStep::SasCreated) => "emoji verification started; waiting".to_owned(),
            Some(VerificationStep::SasStarted) => "started emoji verification".to_owned(),
            Some(VerificationStep::SasAccepted) => "exchanging keys".to_owned(),
            Some(VerificationStep::Emoji(emoji)) if emoji.is_empty() => {
                "no emoji to compare; cancel".to_owned()
            }
            Some(VerificationStep::Emoji(_)) => {
                "compare these emoji with the other device".to_owned()
            }
            Some(VerificationStep::Confirmed) => "confirmed; waiting for the other side".to_owned(),
            Some(VerificationStep::SasDone {
                other_device_verified: true,
            }) => "verified".to_owned(),
            Some(VerificationStep::SasDone { .. }) => "finished, not verified".to_owned(),
            Some(VerificationStep::Done) => "finished".to_owned(),
            Some(VerificationStep::Cancelled { by_us: true }) => "cancelled here".to_owned(),
            Some(VerificationStep::Cancelled { .. }) => "cancelled by the other side".to_owned(),
        };
        format!("Verification with {who}: {what}")
    }
}

/// The panel's flow actions, in the order the snapshot lists them, with
/// their names.
const FLOW_ACTIONS: [(FlowAction, &str); 5] = [
    (FlowAction::Accept, "accept"),
    (FlowAction::StartSas, "start_sas"),
    (FlowAction::AcceptSas, "accept_sas"),
    (FlowAction::Confirm, "confirm"),
    (FlowAction::Cancel, "cancel"),
];

/// An account's encryption, as the panel shows it.
struct AccountCrypto {
    flows: Vec<FlowRow>,
    selected: Option<FlowKey>,
    device: DeviceStatus,
    recovery: RecoveryStatus,
    backup: BackupStatus,
    /// The recovery key, while it is shown, the one time it is given out.
    key: Option<RecoveryKey>,
    /// The recovery-key field, while it is open.
    entry: Option<Entity<InputState>>,
    /// The latest recovery command's state: `setting_up`, `set_up`,
    /// `setup_failed`, `recovering`, `recovered` or `recovery_failed`.
    task: Option<&'static str>,
    /// The latest copy of the key: `copied`, `refused`, `failed` or
    /// `cleared`.
    clipboard: Option<&'static str>,
}

impl Default for AccountCrypto {
    fn default() -> Self {
        Self {
            flows: Vec::new(),
            selected: None,
            device: DeviceStatus::Unknown,
            recovery: RecoveryStatus::Unknown,
            backup: BackupStatus::Unknown,
            key: None,
            entry: None,
            task: None,
            clipboard: None,
        }
    }
}

/// The workspace's verification panels.
#[derive(Default)]
pub(super) struct VerificationUi {
    /// The interned contexts: context key to account index.
    contexts: HashMap<u64, usize>,
    /// Each account's state, by its index.
    accounts: HashMap<usize, AccountCrypto>,
    /// Commands in flight, for the idle signal.
    pending: usize,
}

impl VerificationUi {
    /// What a context key names, if it is a verification panel's.
    pub(super) fn kind(&self, context: u64) -> Option<PanelKind> {
        self.contexts
            .get(&context)
            .map(|a| PanelKind::Verification(*a))
    }

    /// Commands in flight.
    pub(super) fn pending(&self) -> usize {
        self.pending
    }

    /// Takes an account's encryption event: a flow's step, or the state of
    /// recovery, the backup or the own device. Says whether a flow the
    /// account had not shown arrived.
    pub(super) fn apply(&mut self, account: usize, event: AccountEvent) -> bool {
        let state = self.accounts.entry(account).or_default();
        match event {
            AccountEvent::Verification { flow, step } => {
                let own_user = match &step {
                    VerificationStep::Requested { own_user } => Some(*own_user),
                    _ => None,
                };
                if let Some(row) = state.flows.iter_mut().find(|r| r.key == flow) {
                    row.step = Some(step);
                    row.own_user = row.own_user.or(own_user);
                    false
                } else {
                    state.flows.push(FlowRow {
                        key: flow,
                        step: Some(step),
                        outgoing: false,
                        own_user,
                    });
                    true
                }
            }
            AccountEvent::Recovery(status) => {
                state.recovery = status;
                false
            }
            AccountEvent::Backup(status) => {
                state.backup = status;
                false
            }
            AccountEvent::Device(status) => {
                state.device = status;
                false
            }
            _ => false,
        }
    }

    /// What account `account`'s marker says of its encryption: a mark for
    /// its own device's state and one for recovery's, where that state has
    /// one ([`CryptoMark`]), device first.
    pub(super) fn marks(&self, account: usize) -> Vec<CryptoMark> {
        self.accounts.get(&account).map_or_else(Vec::new, |state| {
            device_mark(state.device)
                .into_iter()
                .chain(recovery_mark(state.recovery))
                .collect()
        })
    }

    /// Records a flow this side asked for, once the actor answered with
    /// it. An event for the flow may have come first; it is kept.
    fn requested(&mut self, account: usize, flow: FlowKey) {
        let state = self.accounts.entry(account).or_default();
        if let Some(row) = state.flows.iter_mut().find(|r| r.key == flow) {
            row.outgoing = true;
        } else {
            state.flows.push(FlowRow {
                key: flow,
                step: None,
                outgoing: true,
                own_user: Some(false),
            });
        }
    }
}

/// The view model of a verification panel. Nothing of the recovery key.
#[derive(Debug)]
pub struct VerificationSnap {
    /// The account's position, from 1.
    pub account: usize,
    /// The account's label.
    pub account_label: String,
    /// This device: `unknown`, `verified` or `unverified`.
    pub device: &'static str,
    /// Recovery: `unknown`, `enabled`, `disabled` or `incomplete`.
    pub recovery: &'static str,
    /// The key backup: `unknown`, `creating`, `enabling`, `resuming`,
    /// `enabled`, `downloading` or `disabling`.
    pub backup: &'static str,
    /// The account's verifications, oldest first.
    pub flows: Vec<FlowSnap>,
    /// The selected flow's key.
    pub selected: Option<u64>,
    /// Whether the recovery key is shown now; never the key.
    pub recovery_key_shown: bool,
    /// Whether the recovery-key field is open; never what it holds.
    pub recovery_entry_open: bool,
    /// The latest recovery command's state.
    pub recovery_task: Option<&'static str>,
    /// The latest copy of the key: `copied`, `refused`, `failed` or
    /// `cleared`.
    pub clipboard: Option<&'static str>,
}

/// One verification of a panel.
#[derive(Debug)]
pub struct FlowSnap {
    /// The actor's key for the flow.
    pub flow: u64,
    /// The step's name, as `VerificationStep::name` gives it, or `created`.
    pub step: &'static str,
    /// Whether this side asked for it.
    pub outgoing: bool,
    /// Whether the other device is this account's user's, when known.
    pub own_user: Option<bool>,
    /// The emoji to compare, with their names, while they are shown.
    pub emoji: Vec<(String, String)>,
    /// The actions the core offers at the step: `accept`, `start_sas`,
    /// `accept_sas`, `confirm`, `cancel`.
    pub actions: Vec<&'static str>,
}

/// A state of an account's encryption that its marker shows
/// ([accounts-and-crypto.md, Cross-signing bootstrap](../../../../docs/accounts-and-crypto.md#cross-signing-bootstrap)
/// and [Recovery and key backup](../../../../docs/accounts-and-crypto.md#recovery-and-key-backup)).
/// Each is the name of one value of one status the actor streams, read one
/// to one: no state is weighed against another, and a status the actor has
/// not reported yet (`Unknown`) has none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CryptoMark {
    /// `DeviceStatus::Unverified`: this device is not verified by the
    /// account's identity, so it cannot send encrypted.
    UnverifiedDevice,
    /// `RecoveryStatus::Disabled`.
    RecoveryNotSetUp,
    /// `RecoveryStatus::Incomplete`.
    RecoveryIncomplete,
}

impl CryptoMark {
    /// Its name in snapshots.
    #[must_use]
    pub(super) const fn name(self) -> &'static str {
        match self {
            Self::UnverifiedDevice => "unverified_device",
            Self::RecoveryNotSetUp => "recovery_not_set_up",
            Self::RecoveryIncomplete => "recovery_incomplete",
        }
    }

    /// What the marker says.
    #[must_use]
    pub(super) const fn text(self) -> &'static str {
        match self {
            Self::UnverifiedDevice => "unverified device",
            Self::RecoveryNotSetUp => "recovery not set up",
            Self::RecoveryIncomplete => "recovery incomplete",
        }
    }
}

/// The mark of the own device's state, if it has one.
const fn device_mark(status: DeviceStatus) -> Option<CryptoMark> {
    match status {
        DeviceStatus::Unverified => Some(CryptoMark::UnverifiedDevice),
        DeviceStatus::Unknown | DeviceStatus::Verified => None,
    }
}

/// The mark of recovery's state, if it has one.
const fn recovery_mark(status: RecoveryStatus) -> Option<CryptoMark> {
    match status {
        RecoveryStatus::Disabled => Some(CryptoMark::RecoveryNotSetUp),
        RecoveryStatus::Incomplete => Some(CryptoMark::RecoveryIncomplete),
        RecoveryStatus::Unknown | RecoveryStatus::Enabled => None,
    }
}

fn device_name(status: DeviceStatus) -> &'static str {
    match status {
        DeviceStatus::Unknown => "unknown",
        DeviceStatus::Verified => "verified",
        DeviceStatus::Unverified => "unverified",
    }
}

fn recovery_name(status: RecoveryStatus) -> &'static str {
    match status {
        RecoveryStatus::Unknown => "unknown",
        RecoveryStatus::Enabled => "enabled",
        RecoveryStatus::Disabled => "disabled",
        RecoveryStatus::Incomplete => "incomplete",
    }
}

fn backup_name(status: BackupStatus) -> &'static str {
    match status {
        BackupStatus::Unknown => "unknown",
        BackupStatus::Creating => "creating",
        BackupStatus::Enabling => "enabling",
        BackupStatus::Resuming => "resuming",
        BackupStatus::Enabled => "enabled",
        BackupStatus::Downloading => "downloading",
        BackupStatus::Disabling => "disabling",
    }
}

impl Workspace {
    /// The context key of account `account`'s verification panel, interned
    /// on first use.
    fn verification_context(&mut self, account: usize) -> ContextKey {
        if let Some((key, _)) = self
            .verification
            .contexts
            .iter()
            .find(|(_, a)| **a == account)
        {
            return ContextKey::new(*key);
        }
        let key = self.next_context;
        self.next_context += 1;
        self.verification.contexts.insert(key, account);
        ContextKey::new(key)
    }

    /// The account panel `panel` is bound to, if it is bound to one: a
    /// view of one account's, or the navigator's browsed account.
    pub(super) fn panel_account(&self, panel: PanelId) -> Option<usize> {
        match self.panel_kind(panel) {
            PanelKind::Timeline(account, _)
            | PanelKind::Settings(Some(account))
            | PanelKind::Thread(account, ..)
            | PanelKind::ThreadList(account, _)
            | PanelKind::Event(account, ..)
            | PanelKind::Members(account, _)
            | PanelKind::Source(account, ..)
            | PanelKind::Verification(account) => Some(account),
            PanelKind::View(crate::views::ViewKind::Navigator) if !self.accounts.is_empty() => {
                Some(self.nav.account)
            }
            _ => None,
        }
    }

    /// `verification::Open`: opens the verification panel of the account
    /// named, or else of the focused panel's account, where the layout
    /// core's open rules place it.
    pub(super) fn open_verification(
        &mut self,
        open: &actions::Open,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let from = self.layout.focused_panel();
        let account = match open.account {
            Some(n) => n.checked_sub(1).filter(|i| *i < self.accounts.len()),
            None => self.panel_account(from),
        };
        let Some(account) = account else {
            self.status = Some("Refused: open verification from a panel of an account".into());
            cx.notify();
            return;
        };
        if self.accounts.get(account).is_none_or(|m| m.removed) {
            self.status = Some("Refused: that account was removed".into());
            cx.notify();
            return;
        }
        self.open_verification_of(account, window, cx);
    }

    /// Drops everything the panel holds for a removed account: its flows, a
    /// shown recovery key and an open recovery-key field, and its failed
    /// invites (`invites.rs`). Its slot keeps its index, so no other
    /// account's state moves.
    pub(super) fn forget_verification_account(&mut self, account: usize) {
        self.verification.accounts.remove(&account);
        self.invites.forget_account(account);
    }

    /// Opens account `account`'s verification panel from the focused
    /// panel.
    fn open_verification_of(
        &mut self,
        account: usize,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Ok(raw) = u32::try_from(account + 1) else {
            return;
        };
        let from = self.layout.focused_panel();
        let context = self.verification_context(account);
        let facts = PanelFacts {
            context,
            role: PanelRole::Other,
            accounts: PanelAccounts::One(AcctRef::new(raw)),
            per_room: false,
        };
        self.verification.accounts.entry(account).or_default();
        self.edit(window, cx, |l| l.open(from, facts, OpenKind::Target));
    }

    /// Takes an encryption event of account `account`. A request that
    /// arrives while the account's panel is not open leaves a notice; the
    /// panel is not opened for the user.
    pub(super) fn verification_event(
        &mut self,
        account: usize,
        event: AccountEvent,
        cx: &mut Context<'_, Self>,
    ) {
        let moved = matches!(event, AccountEvent::Verification { .. });
        let arrived = self.verification.apply(account, event);
        if moved {
            self.verification_moved(account, cx);
        }
        if arrived && !self.verification_shown(account) {
            let label = self
                .accounts
                .get(account)
                .map_or_else(String::new, |m| m.label.clone());
            self.notice = Some(
                format!("{label}: a verification request is waiting; verification::Open shows it")
                    .into(),
            );
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// Whether a panel shows account `account`'s verifications.
    fn verification_shown(&self, account: usize) -> bool {
        self.layout
            .panels()
            .into_iter()
            .any(|p| self.panel_kind(p) == PanelKind::Verification(account))
    }

    /// The focused verification panel's account, if the focused panel is
    /// one.
    fn focused_verification(&self) -> Option<usize> {
        match self.panel_kind(self.layout.focused_panel()) {
            PanelKind::Verification(account) => Some(account),
            _ => None,
        }
    }

    /// `verification::SelectNext` and `SelectPrev`: moves the focused
    /// panel's selection where the core says (NV-1 to NV-5).
    pub(super) fn step_verification(&mut self, step: Step, cx: &mut Context<'_, Self>) {
        let Some(account) = self.focused_verification() else {
            return;
        };
        let state = self.verification.accounts.entry(account).or_default();
        let at = state
            .selected
            .and_then(|k| state.flows.iter().position(|r| r.key == k));
        state.selected = move_in(at, state.flows.len(), step)
            .and_then(|i| state.flows.get(i))
            .map(|r| r.key);
        self.data_revision += 1;
        cx.notify();
    }

    /// `verification::Select`: selects the focused panel's flow `flow`, if
    /// it lists one.
    pub(super) fn select_flow(&mut self, flow: u64, cx: &mut Context<'_, Self>) {
        let Some(account) = self.focused_verification() else {
            return;
        };
        let state = self.verification.accounts.entry(account).or_default();
        if state.flows.iter().any(|r| r.key.0 == flow) {
            state.selected = Some(FlowKey(flow));
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// One of the five flow actions on the focused panel's selected flow:
    /// asked of the core at the flow's step (KV-6) before the command goes
    /// to the panel's account's actor, and no other (D11).
    pub(super) fn flow_action(&mut self, action: FlowAction, cx: &mut Context<'_, Self>) {
        let Some(account) = self.focused_verification() else {
            return;
        };
        let row = self.verification.accounts.get(&account).and_then(|s| {
            let key = s.selected?;
            s.flows.iter().find(|r| r.key == key)
        });
        let Some(row) = row else {
            self.status = Some("Refused: select a verification first".into());
            cx.notify();
            return;
        };
        if !key_verification::permits(row.flow_step(), action) {
            self.status = Some("Refused: the verification does not take that action now".into());
            cx.notify();
            return;
        }
        let flow = row.key;
        let Some(model) = self.accounts.get(account) else {
            return;
        };
        let (done, answer) = reply();
        let command = match action {
            FlowAction::Accept => Command::AcceptVerification { flow, done },
            FlowAction::StartSas => Command::StartSas { flow, done },
            FlowAction::AcceptSas => Command::AcceptSas { flow, done },
            FlowAction::Confirm => Command::ConfirmSas { flow, done },
            FlowAction::Cancel => Command::CancelVerification { flow, done },
        };
        if model.handle.command(command).is_err() {
            self.status = Some("Refused: the account has stopped".into());
            cx.notify();
            return;
        }
        self.verification.pending += 1;
        cx.spawn(async move |this, cx| {
            let outcome: Result<CryptoOutcome, _> = answer.await;
            let _updated = this.update(cx, |this, cx| {
                this.verification.pending = this.verification.pending.saturating_sub(1);
                match outcome {
                    Ok(Ok(())) => {}
                    Ok(Err(e)) => this.status = Some(format!("Refused: {e}").into()),
                    Err(_) => this.status = Some("Refused: the account has stopped".into()),
                }
                this.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
    }

    /// `members::RequestVerification`: asks the focused members view's
    /// selected member to verify, through the panel's account, and opens
    /// that account's verification panel, where the flow appears.
    pub(super) fn request_member_verification(
        &mut self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let panel = self.layout.focused_panel();
        let Some((account, _)) = self.members_of(panel) else {
            self.status = Some("Refused: ask a member to verify from a members view".into());
            cx.notify();
            return;
        };
        let Some(member) = self.selected_member(panel.raw()) else {
            self.status = Some("Refused: select a member first".into());
            cx.notify();
            return;
        };
        if member.own {
            self.status = Some("Refused: that member is this account".into());
            cx.notify();
            return;
        }
        let user = UserKey(member.user.0);
        let Some(model) = self.accounts.get(account) else {
            return;
        };
        let (done, answer) = flow_reply();
        if model
            .handle
            .command(Command::RequestMemberVerification { user, done })
            .is_err()
        {
            self.status = Some("Refused: the account has stopped".into());
            cx.notify();
            return;
        }
        self.verification.pending += 1;
        self.open_verification_of(account, window, cx);
        cx.spawn(async move |this, cx| {
            let outcome: Result<FlowOutcome, _> = answer.await;
            let _updated = this.update(cx, |this, cx| {
                this.verification.pending = this.verification.pending.saturating_sub(1);
                match outcome {
                    Ok(Ok(flow)) => {
                        this.verification.requested(account, flow);
                        this.notice = Some("Verification requested".into());
                    }
                    Ok(Err(e)) => this.status = Some(format!("Request failed: {e}").into()),
                    Err(_) => this.status = Some("Refused: the account has stopped".into()),
                }
                this.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
    }

    /// `verification::SetUpRecovery`: has the focused panel's account set
    /// up recovery, and keeps the key it answers with for its one display.
    pub(super) fn set_up_recovery(&mut self, cx: &mut Context<'_, Self>) {
        let Some(account) = self.focused_verification() else {
            return;
        };
        let Some(model) = self.accounts.get(account) else {
            return;
        };
        let (done, answer) = recovery_reply();
        if model
            .handle
            .command(Command::EnableRecovery { done })
            .is_err()
        {
            self.status = Some("Refused: the account has stopped".into());
            cx.notify();
            return;
        }
        let state = self.verification.accounts.entry(account).or_default();
        state.task = Some("setting_up");
        self.verification.pending += 1;
        self.data_revision += 1;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let outcome: Result<RecoveryOutcome, _> = answer.await;
            let _updated = this.update(cx, |this, cx| {
                this.verification.pending = this.verification.pending.saturating_sub(1);
                let state = this.verification.accounts.entry(account).or_default();
                match outcome {
                    Ok(Ok(key)) => {
                        state.key = Some(key);
                        state.task = Some("set_up");
                        state.clipboard = None;
                    }
                    Ok(Err(e)) => {
                        state.task = Some("setup_failed");
                        this.status = Some(format!("Recovery setup failed: {e}").into());
                    }
                    Err(_) => {
                        state.task = Some("setup_failed");
                        this.status = Some("Refused: the account has stopped".into());
                    }
                }
                this.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
    }

    /// `verification::CopyRecoveryKey`: copies the shown key through the
    /// secret clipboard, marked, and clears it after
    /// `privacy.clipboard.secret_clear_secs` ([`secret_clear_secs`]) if the
    /// clipboard still holds it. Refused where marking is not built.
    pub(super) fn copy_recovery_key(&mut self, cx: &mut Context<'_, Self>) {
        let Some(account) = self.focused_verification() else {
            return;
        };
        let clipboard = secret_clipboard::current(cx);
        let clear_secs = secret_clear_secs(cx);
        let Some(state) = self.verification.accounts.get_mut(&account) else {
            return;
        };
        let Some(key) = state.key.as_ref() else {
            self.status = Some("Refused: no recovery key is shown".into());
            cx.notify();
            return;
        };
        match clipboard.copy(key.expose()) {
            Ok(copy) => {
                state.clipboard = Some("copied");
                self.notice = Some(
                    format!(
                        "Recovery key copied; the clipboard is cleared in {clear_secs} seconds"
                    )
                    .into(),
                );
                cx.spawn(async move |this, cx| {
                    cx.background_executor()
                        .timer(Duration::from_secs(u64::from(clear_secs)))
                        .await;
                    let cleared = clipboard.clear_if_current(copy);
                    let _updated = this.update(cx, |this, cx| {
                        if matches!(cleared, Ok(true))
                            && let Some(state) = this.verification.accounts.get_mut(&account)
                        {
                            state.clipboard = Some("cleared");
                        }
                        this.data_revision += 1;
                        cx.notify();
                    });
                })
                .detach();
            }
            Err(e) => {
                state.clipboard = Some(match e {
                    ClipboardError::Unsupported => "refused",
                    ClipboardError::Os => "failed",
                });
                self.status = Some(StatusLine::failed(format!("Not copied: {e}")));
            }
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// `verification::DismissRecoveryKey`: drops the shown key; it cannot
    /// be shown again.
    pub(super) fn dismiss_recovery_key(&mut self, cx: &mut Context<'_, Self>) {
        let Some(account) = self.focused_verification() else {
            return;
        };
        if let Some(state) = self.verification.accounts.get_mut(&account) {
            state.key = None;
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// `verification::EnterRecoveryKey`: opens the focused panel's masked
    /// recovery-key field and focuses it.
    pub(super) fn enter_recovery_key(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let panel = self.layout.focused_panel();
        let PanelKind::Verification(account) = self.panel_kind(panel) else {
            return;
        };
        let id = format!(
            "kyubi.panel.{VERIFICATION_VIEW}.{}.recovery_entry",
            panel.raw()
        );
        let input = cx.new(|cx| {
            let mut state = InputState::new(window, cx).masked(true);
            state.set_accessibility(
                InputAccessibility::new(Some(Role::TextInput))
                    .with_label(Some("Recovery key".into()))
                    .with_accessibility_id(Some(id.into()))
                    .with_value_exposed(false),
            );
            state
        });
        let handle = input.read(cx).focus_handle(cx);
        self.verification.accounts.entry(account).or_default().entry = Some(input);
        window.focus(&handle, cx);
        self.data_revision += 1;
        cx.notify();
    }

    /// `verification::CancelRecoveryKey`: closes the field, clearing it.
    pub(super) fn cancel_recovery_key(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let panel = self.layout.focused_panel();
        let PanelKind::Verification(account) = self.panel_kind(panel) else {
            return;
        };
        if let Some(input) = self
            .verification
            .accounts
            .get_mut(&account)
            .and_then(|s| s.entry.take())
        {
            input.update(cx, |input, cx| input.set_value("", window, cx));
        }
        let handle = self.handle_for(panel, cx);
        window.focus(&handle, cx);
        self.data_revision += 1;
        cx.notify();
    }

    /// `verification::SubmitRecoveryKey`: sends what the field holds to the
    /// panel's account's actor as the recovery key, and clears the field.
    pub(super) fn submit_recovery_key(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let panel = self.layout.focused_panel();
        let PanelKind::Verification(account) = self.panel_kind(panel) else {
            return;
        };
        let Some(input) = self
            .verification
            .accounts
            .get_mut(&account)
            .and_then(|s| s.entry.take())
        else {
            self.status = Some("Refused: the recovery-key field is not open".into());
            cx.notify();
            return;
        };
        let key = secret_key(input.read(cx).value().to_string());
        input.update(cx, |input, cx| input.set_value("", window, cx));
        let handle = self.handle_for(panel, cx);
        window.focus(&handle, cx);
        let Some(model) = self.accounts.get(account) else {
            return;
        };
        let (done, answer) = reply();
        if model
            .handle
            .command(Command::Recover { key, done })
            .is_err()
        {
            self.status = Some("Refused: the account has stopped".into());
            cx.notify();
            return;
        }
        self.verification.accounts.entry(account).or_default().task = Some("recovering");
        self.verification.pending += 1;
        self.data_revision += 1;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let outcome: Result<CryptoOutcome, _> = answer.await;
            let _updated = this.update(cx, |this, cx| {
                this.verification.pending = this.verification.pending.saturating_sub(1);
                let ok = matches!(outcome, Ok(Ok(())));
                this.verification.accounts.entry(account).or_default().task =
                    Some(if ok { "recovered" } else { "recovery_failed" });
                if ok {
                    this.notice = Some("Recovered: this device is verified".into());
                } else {
                    let why = match outcome {
                        Ok(Err(e)) => e.to_string(),
                        _ => "the account has stopped".to_owned(),
                    };
                    this.status = Some(format!("Recovery failed: {why}").into());
                }
                this.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
    }

    /// Drops what no open panel shows: the selection, a shown key and an
    /// open field of an account whose panel was closed. The flows stay, so
    /// a panel opened again lists them.
    pub(super) fn reconcile_verification(&mut self) {
        let shown: Vec<usize> = self
            .layout
            .panels()
            .into_iter()
            .filter_map(|p| match self.panel_kind(p) {
                PanelKind::Verification(account) => Some(account),
                _ => None,
            })
            .collect();
        for (account, state) in &mut self.verification.accounts {
            if !shown.contains(account) {
                state.key = None;
                state.entry = None;
            }
        }
    }

    /// Account `account`'s open recovery-key field, for a test to type in.
    #[cfg(test)]
    pub(super) fn recovery_entry(&self, account: usize) -> Option<Entity<InputState>> {
        self.verification.accounts.get(&account)?.entry.clone()
    }

    /// A verification panel's tab title.
    pub(super) fn verification_title(&self, account: usize) -> String {
        self.accounts.get(account).map_or_else(
            || "Verification".to_owned(),
            |a| format!("Verification - {}", a.label),
        )
    }

    /// The key context of a verification panel.
    pub(super) fn verification_key_context(&self, account: usize) -> &'static str {
        match self.verification.accounts.get(&account) {
            Some(s) if s.key.is_some() => "Verification key_shown",
            _ => "Verification",
        }
    }

    /// Draws a verification panel: the account's device, recovery and
    /// backup states, its verifications with the selection and the emoji,
    /// the recovery key while it is shown, and the recovery-key field while
    /// it is open.
    pub(super) fn render_verification(&self, panel: PanelId, account: usize) -> AnyElement {
        let t = &self.tokens;
        let p = panel.raw();
        let id = |part: &str| format!("kyubi.panel.{VERIFICATION_VIEW}.{p}.{part}");
        let state = self.verification.accounts.get(&account);
        let status = state.map_or_else(
            || "This device: unknown. Recovery: unknown. Key backup: unknown.".to_owned(),
            |s| {
                format!(
                    "This device: {}. Recovery: {}. Key backup: {}.",
                    device_name(s.device),
                    recovery_name(s.recovery),
                    backup_name(s.backup)
                )
            },
        );
        let selected = state.and_then(|s| s.selected);
        let rows = state
            .map_or(&[][..], |s| s.flows.as_slice())
            .iter()
            .map(|row| {
                let k = row.key.0;
                let is_selected = selected == Some(row.key);
                let emoji = row.emoji().iter().enumerate().map(|(i, e)| {
                    let label = format!("{} {}", e.symbol, e.description);
                    div()
                        .id(SharedString::from(format!(
                            "verification-{p}-{k}-emoji-{i}"
                        )))
                        .role(Role::ListItem)
                        .aria_label(label.clone())
                        .accessibility_id(id(&format!("flow.{k}.emoji.{i}")))
                        .flex()
                        .flex_col()
                        .items_center()
                        .px_1()
                        .child(e.symbol.clone())
                        .child(
                            div()
                                .text_xs()
                                .text_color(t.text_muted)
                                .child(e.description.clone()),
                        )
                });
                let actions = row.actions().join(", ");
                div()
                    .id(SharedString::from(format!("verification-{p}-{k}")))
                    .role(Role::ListItem)
                    .aria_label(row.describe())
                    .aria_selected(is_selected)
                    .accessibility_id(id(&format!("flow.{k}")))
                    .on_a11y_action(
                        gpui::AccessibleAction::Click,
                        crate::a11y::select_handler(Some(p), Box::new(actions::Select { flow: k })),
                    )
                    .flex()
                    .flex_col()
                    .gap_1()
                    .px_1()
                    .rounded_sm()
                    .when(is_selected, |d| d.bg(t.selection).text_color(t.text))
                    .child(row.describe())
                    .when(!row.emoji().is_empty(), |d| {
                        d.child(
                            div()
                                .id(SharedString::from(format!("verification-{p}-{k}-emoji")))
                                .role(Role::List)
                                .aria_label("Emoji to compare")
                                .accessibility_id(id(&format!("flow.{k}.emoji")))
                                .flex()
                                .flex_row()
                                .gap_2()
                                .children(emoji),
                        )
                    })
                    .when(!actions.is_empty(), |d| {
                        d.child(
                            div()
                                .text_xs()
                                .text_color(t.text_muted)
                                .child(format!("Actions: {actions}")),
                        )
                    })
            });
        let empty = state.is_none_or(|s| s.flows.is_empty());
        div()
            .flex()
            .flex_col()
            .gap_2()
            .flex_grow(1.)
            .min_h_0()
            .child(
                div()
                    .id(SharedString::from(format!("verification-{p}-state")))
                    .role(Role::Status)
                    .aria_label(status.clone())
                    .accessibility_id(id("state"))
                    .text_sm()
                    .text_color(t.text_muted)
                    .child(status),
            )
            .child(
                div()
                    .id(SharedString::from(format!("verification-{p}-flows")))
                    .role(Role::List)
                    .aria_label("Verifications")
                    .accessibility_id(id("flows"))
                    .flex()
                    .flex_col()
                    .gap_1()
                    .when(empty, |d| d.child(div().text_color(t.text_muted).child("No verifications")))
                    .children(rows),
            )
            .when_some(state.and_then(|s| s.key.as_ref()), |d, key| {
                // The key is plain text, which has no accessibility node:
                // the dialog's label is fixed and says nothing of it.
                d.child(
                    div()
                        .id(SharedString::from(format!("verification-{p}-key")))
                        .role(Role::Dialog)
                        .aria_label("Your recovery key, shown once")
                        .accessibility_id(id("recovery_key"))
                        .flex()
                        .flex_col()
                        .gap_1()
                        .p_2()
                        .border_1()
                        .rounded_sm()
                        .border_color(t.divider)
                        .child("Your recovery key, shown once. Write it down or copy it; kyubi keeps no copy.")
                        .child(div().font_family("monospace").child(key.expose().to_owned())),
                )
            })
            .when_some(state.and_then(|s| s.entry.as_ref()), |d, input| {
                d.child(
                    div()
                        .id(SharedString::from(format!("verification-{p}-entry")))
                        .role(Role::Dialog)
                        .aria_label("Enter the recovery key")
                        .accessibility_id(id("recovery_entry_dialog"))
                        .key_context("RecoveryEntry")
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child("Enter the recovery key to verify this device.")
                        .child(Input::new(input)),
                )
            })
            .into_any_element()
    }

    /// A verification panel's view model.
    pub(super) fn verification_model(&self, panel: PanelId) -> Option<VerificationSnap> {
        let PanelKind::Verification(account) = self.panel_kind(panel) else {
            return None;
        };
        let model = self.accounts.get(account)?;
        let state = self.verification.accounts.get(&account);
        let flows = state
            .map_or(&[][..], |s| s.flows.as_slice())
            .iter()
            .map(|r| FlowSnap {
                flow: r.key.0,
                step: r.step_name(),
                outgoing: r.outgoing,
                own_user: r.own_user,
                emoji: r
                    .emoji()
                    .iter()
                    .map(|e| (e.symbol.clone(), e.description.clone()))
                    .collect(),
                actions: r.actions(),
            })
            .collect();
        Some(VerificationSnap {
            account: account + 1,
            account_label: model.label.clone(),
            device: device_name(state.map_or(DeviceStatus::Unknown, |s| s.device)),
            recovery: recovery_name(state.map_or(RecoveryStatus::Unknown, |s| s.recovery)),
            backup: backup_name(state.map_or(BackupStatus::Unknown, |s| s.backup)),
            flows,
            selected: state.and_then(|s| s.selected).map(|k| k.0),
            recovery_key_shown: state.is_some_and(|s| s.key.is_some()),
            recovery_entry_open: state.is_some_and(|s| s.entry.is_some()),
            recovery_task: state.and_then(|s| s.task),
            clipboard: state.and_then(|s| s.clipboard),
        })
    }
}

#[cfg(test)]
mod tests {
    use kyubi_matrix::account::actor::AccountEvent;
    use kyubi_matrix::account::crypto::{DeviceStatus, RecoveryStatus};

    use super::{CryptoMark, VerificationUi};

    /// The marker's marks are the device's and recovery's states one to
    /// one: none before the actor reports them, each state with a mark
    /// shown, both together, device first, and a state without a mark
    /// takes its mark away.
    #[test]
    fn the_marker_names_each_encryption_state_that_has_a_mark() {
        let mut ui = VerificationUi::default();
        assert_eq!(ui.marks(0), Vec::<CryptoMark>::new());
        let _ = ui.apply(0, AccountEvent::Recovery(RecoveryStatus::Disabled));
        assert_eq!(ui.marks(0), [CryptoMark::RecoveryNotSetUp]);
        let _ = ui.apply(0, AccountEvent::Device(DeviceStatus::Unverified));
        assert_eq!(
            ui.marks(0),
            [CryptoMark::UnverifiedDevice, CryptoMark::RecoveryNotSetUp]
        );
        let _ = ui.apply(0, AccountEvent::Recovery(RecoveryStatus::Incomplete));
        assert_eq!(
            ui.marks(0),
            [CryptoMark::UnverifiedDevice, CryptoMark::RecoveryIncomplete]
        );
        let _ = ui.apply(0, AccountEvent::Device(DeviceStatus::Verified));
        let _ = ui.apply(0, AccountEvent::Recovery(RecoveryStatus::Enabled));
        assert_eq!(ui.marks(0), Vec::<CryptoMark>::new());
        // Another account's states are its own.
        let _ = ui.apply(1, AccountEvent::Device(DeviceStatus::Unverified));
        assert_eq!(ui.marks(0), Vec::<CryptoMark>::new());
        assert_eq!(ui.marks(1), [CryptoMark::UnverifiedDevice]);
        assert_eq!(CryptoMark::UnverifiedDevice.name(), "unverified_device");
        assert_eq!(CryptoMark::RecoveryIncomplete.text(), "recovery incomplete");
    }
}
