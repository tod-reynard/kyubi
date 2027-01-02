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
//! (`Command::RequestMemberVerification`). `verification::VerifyDevice`
//! asks the account's own other devices to verify this one
//! (`Command::RequestOwnVerification`); once they have, the SDK asks them
//! for the account's keys and loads the key backup. Every move of a flow is one of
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
//! An incoming request opens the account's panel behind what the user is
//! at, as a tab that is not activated, because focus moves only on the
//! user's action (LT-47; Q251). While the panel is not on screen, a notice
//! says that a request waits, and the navigator shows a banner for the
//! browsed account. What the panel draws is in `verification/view.rs`.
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
//! it. A key that is lost is replaced, and an identity nobody can verify a
//! device with is reset, in `verification/reset.rs`.

use std::collections::HashMap;
use std::time::Duration;

use gpui::{AppContext as _, Context, Entity, Focusable as _, Role, Window};
use gpui_base::input::{InputAccessibility, InputState};
use kyubi_core::identity_change::Seen;
use kyubi_core::key_verification::{self, FlowAction, FlowStep};
use kyubi_core::layout::{AcctRef, ContextKey, PanelAccounts, PanelFacts, PanelId, PanelRole};
use kyubi_core::navigator::Step;
use kyubi_matrix::account::actor::{AccountEvent, Command};
use kyubi_matrix::account::crypto::{
    BackupStatus, CryptoOutcome, DeviceStatus, FlowKey, FlowOutcome, RecoveryKey, RecoveryOutcome,
    RecoveryStatus, SasEmoji, VerificationStep, flow_reply, recovery_reply, reply, secret_key,
};
use kyubi_matrix::account::rows::UserKey;

use super::status::StatusLine;
use super::tasks::watched::Own;
use super::{PanelKind, SettingsOf, Workspace, move_in};
use crate::accounts::Reader;
use crate::secret_clipboard::{self, ClipboardError};

mod key_file;
mod reset;
mod view;

pub use reset::ResetSnap;

/// The view name in accessibility IDs and snapshots.
pub(super) const VERIFICATION_VIEW: &str = "verification";

/// How many seconds a copied recovery key stays on the clipboard:
/// `privacy.clipboard.secret_clear_secs` as `profile` resolves it (D145), read at each copy, or the setting's default when the
/// settings cannot be read.
fn secret_clear_secs(profile: &str, cx: &gpui::App) -> u32 {
    cx.try_global::<crate::settings::SettingsGlobal>()
        .and_then(|settings| {
            settings
                .0
                .stack(&kyubi_settings::store::Context::Window { profile })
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
            /// Ask the account's other devices to verify this one.
            VerifyDevice,
            /// Take note that the account's own identity was replaced: it
            /// was the user, on another device.
            NoteIdentity,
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
            /// Save the account's message keys to a file, under a passphrase
            /// that is asked for first.
            ExportKeys,
            /// Take message keys from a file that this account exported.
            ImportKeys,
            /// Go on with the passphrase typed: to the second field, to where
            /// the file is saved, or to the import.
            SubmitKeyFile,
            /// Close the passphrase's form; nothing is written or read.
            CancelKeyFile,
            /// Ask whether to make a new recovery key, for one that is
            /// lost; the old one then stops working.
            RenewRecoveryKey,
            /// Ask whether to reset the account's identity, when no other
            /// device and no recovery key can verify this one.
            ResetIdentity,
            /// Do what the panel asks: reset the identity, or make the new
            /// recovery key.
            ConfirmQuestion,
            /// Drop what the panel asks; nothing is sent.
            CancelQuestion,
            /// Send the account's password, which the server wants before
            /// it takes the new identity.
            SubmitResetPassword,
            /// Open the server's page on which the reset is approved.
            OpenApproval,
            /// Copy the address of the server's approval page.
            CopyApproval,
            /// Say the reset is approved on the server's page, and go on.
            ResetApproved,
            /// Try the step of the reset that failed again.
            RetryReset,
            /// Cancel the reset, while the server has not taken the new
            /// identity yet.
            CancelReset,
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

    /// Moves to `step`. The emoji on screen stay those the flow showed first:
    /// others in their place are another comparison than the one the user
    /// looks at, and the actor refuses a yes to that (KV-26).
    fn move_to(&mut self, step: VerificationStep) {
        if let (Some(VerificationStep::Emoji(shown)), VerificationStep::Emoji(_)) =
            (&self.step, &step)
            && !shown.is_empty()
        {
            return;
        }
        self.step = Some(step);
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
    /// The number of the account's own identity, where it replaced one this
    /// device had trusted (D872).
    replaced: Option<u64>,
    recovery: RecoveryStatus,
    backup: BackupStatus,
    /// The recovery key, while it is shown, the one time it is given out.
    key: Option<RecoveryKey>,
    /// Whether a panel on screen has shown that key. One that came while
    /// none was is kept until one has.
    key_seen: bool,
    /// Whether the panel that showed the key was a preview that made way
    /// for another: the key then waits for the next one (D960).
    key_waits: bool,
    /// The reset of the account's identity, and the panel's questions.
    reset: reset::ResetUi,
    /// The recovery-key field, while it is open.
    entry: Option<Entity<InputState>>,
    /// The form about a file of message keys, while it is open.
    key_file: Option<key_file::KeyFile>,
    /// The latest recovery command's state: `setting_up`, `set_up`,
    /// `setup_failed`, `recovering`, `recovered` or `recovery_failed`.
    task: Option<&'static str>,
    /// Why the latest command the panel sent failed, in words without
    /// identifiers; none once another is sent.
    trouble: Option<String>,
    /// The latest copy of the key: `copied`, `refused`, `failed` or
    /// `cleared`.
    clipboard: Option<&'static str>,
    /// Whether a request to the account's other devices is on its way: the
    /// actor has not answered with its flow yet.
    asking: bool,
}

impl AccountCrypto {
    /// The flow an action without one of its own acts on: the selected
    /// flow, or the only live flow when the selected one has ended or none
    /// is selected. It becomes the selected flow.
    fn acted_on(&mut self) -> Option<&FlowRow> {
        let selected = self.flows.iter().position(|r| Some(r.key) == self.selected);
        let mut live =
            (0..self.flows.len()).filter(|&i| self.flows.get(i).is_some_and(FlowRow::live));
        let only = match (live.next(), live.next()) {
            (Some(only), None) => Some(only),
            _ => None,
        };
        let at = match selected {
            Some(i) if self.flows.get(i).is_some_and(FlowRow::live) => i,
            other => only.or(other)?,
        };
        let row = self.flows.get(at)?;
        self.selected = Some(row.key);
        Some(row)
    }
}

impl Default for AccountCrypto {
    fn default() -> Self {
        Self {
            flows: Vec::new(),
            selected: None,
            device: DeviceStatus::Unknown,
            replaced: None,
            recovery: RecoveryStatus::Unknown,
            backup: BackupStatus::Unknown,
            key: None,
            key_seen: false,
            key_waits: false,
            reset: reset::ResetUi::default(),
            entry: None,
            key_file: None,
            task: None,
            trouble: None,
            clipboard: None,
            asking: false,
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

    /// Whether account `account` is verifying a device or a person.
    pub(super) fn under_way(&self, account: usize) -> bool {
        self.accounts.get(&account).is_some_and(|state| {
            state.flows.iter().any(|flow| {
                flow.step.as_ref().is_some_and(|step| {
                    !matches!(
                        step,
                        VerificationStep::SasDone { .. }
                            | VerificationStep::Done
                            | VerificationStep::Cancelled { .. }
                    )
                })
            })
        })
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
                    row.move_to(step);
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
            AccountEvent::OwnIdentity { replaced } => {
                state.replaced = replaced;
                false
            }
            AccountEvent::IdentityReset(report) => {
                state.reset.report = Some(report);
                state.reset.end_seen = false;
                false
            }
            _ => false,
        }
    }

    /// The number of `account`'s own identity, where it was replaced
    /// elsewhere (D872).
    pub(super) fn replaced(&self, account: usize) -> Option<u64> {
        self.accounts.get(&account).and_then(|s| s.replaced)
    }

    /// What account `account`'s marker says of its encryption: a mark for a
    /// replaced identity, one for its own device's state and one for
    /// recovery's, where that state has one ([`CryptoMark`]), in this order.
    pub(super) fn marks(&self, account: usize) -> Vec<CryptoMark> {
        self.accounts.get(&account).map_or_else(Vec::new, |state| {
            state
                .replaced
                .map(|_| CryptoMark::ReplacedIdentity)
                .into_iter()
                .chain(device_mark(state.device))
                .chain(recovery_mark(state.recovery))
                .collect()
        })
    }

    /// Records a flow this side asked for, once the actor answered with
    /// it, and selects it: `own` when the account's own devices were asked.
    /// An event for the flow may have come first; it is kept.
    fn requested(&mut self, account: usize, flow: FlowKey, own: bool) {
        let state = self.accounts.entry(account).or_default();
        state.selected = Some(flow);
        if let Some(row) = state.flows.iter_mut().find(|r| r.key == flow) {
            row.outgoing = true;
            row.own_user = Some(own);
        } else {
            state.flows.push(FlowRow {
                key: flow,
                step: None,
                outgoing: true,
                own_user: Some(own),
            });
        }
    }

    /// Starts the wait for a command of account `account`'s panel, which
    /// takes the last one's failure away.
    fn sent(&mut self, account: usize) -> &mut AccountCrypto {
        self.pending += 1;
        let state = self.accounts.entry(account).or_default();
        state.trouble = None;
        state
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
    /// What the open form about a file of message keys does: `export`,
    /// `export_room` or `import`; never what it holds.
    pub key_file: Option<&'static str>,
    /// Whether the account's own identity was replaced elsewhere, until the
    /// user settles it.
    pub replaced: bool,
    /// The latest recovery command's state.
    pub recovery_task: Option<&'static str>,
    /// The latest copy of the key: `copied`, `refused`, `failed` or
    /// `cleared`.
    pub clipboard: Option<&'static str>,
    /// The reset of the account's identity, and what the panel asks.
    pub reset: ResetSnap,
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
    /// The account's own identity was replaced by one this device does not
    /// trust (D872).
    ReplacedIdentity,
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
            Self::ReplacedIdentity => "replaced_identity",
            Self::UnverifiedDevice => "unverified_device",
            Self::RecoveryNotSetUp => "recovery_not_set_up",
            Self::RecoveryIncomplete => "recovery_incomplete",
        }
    }

    /// What the marker says.
    #[must_use]
    pub(super) const fn text(self) -> &'static str {
        match self {
            Self::ReplacedIdentity => "identity replaced",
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
            | PanelKind::Settings(SettingsOf::Room(account, _))
            | PanelKind::Thread(account, ..)
            | PanelKind::ThreadList(account, _)
            | PanelKind::Event(account, ..)
            | PanelKind::Members(account, _)
            | PanelKind::Manage(account, _)
            | PanelKind::Several(account, _)
            | PanelKind::Search(account, _)
            | PanelKind::RoomInfo(account, _)
            | PanelKind::Person(account, _)
            | PanelKind::Source(account, ..)
            | PanelKind::Verification(account) => Some(account),
            PanelKind::SpaceBrowser(context) => self.browsed_space(context).map(|(a, _)| a),
            PanelKind::Kept(context) => self.kept_account(context),
            PanelKind::View(crate::views::ViewKind::Navigator) if !self.accounts.is_empty() => {
                Some(self.nav.account)
            }
            _ => None,
        }
    }

    /// `verification::Open`: opens the verification panel of the account
    /// named, or else of the focused panel's account (in the account
    /// manager, the selected one), or else of the only account there is,
    /// where the layout core's open rules place it.
    pub(super) fn open_verification(
        &mut self,
        open: &actions::Open,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        match self.account_meant(open.account) {
            Ok(account) => self.open_verification_of(account, window, cx),
            Err(why) => {
                self.status = Some(why.into());
                cx.notify();
            }
        }
    }

    /// Drops everything the panel holds for a removed account: its flows, a
    /// shown recovery key and an open recovery-key field, and its failed
    /// invites (`invites.rs`). Its slot keeps its index, so no other
    /// account's state moves.
    pub(super) fn forget_verification_account(&mut self, account: usize) {
        self.verification.accounts.remove(&account);
        self.invites.forget_account(account);
    }

    /// Account `account` has another actor than before: the verifications of
    /// the last one ended with it, and so did what it was asked. A recovery
    /// key that is shown stays, since nothing could show it again.
    pub(super) fn verification_again(&mut self, account: usize) {
        if let Some(state) = self.verification.accounts.get_mut(&account) {
            *state = AccountCrypto {
                device: state.device,
                recovery: state.recovery,
                backup: state.backup,
                key: state.key.take(),
                key_seen: state.key_seen,
                key_waits: state.key_waits,
                entry: state.entry.take(),
                key_file: state.key_file.take(),
                ..AccountCrypto::default()
            };
        }
    }

    /// Opens account `account`'s verification panel where every click
    /// leads (D205), and not in a split beside what was clicked. It stays a
    /// preview, which the next click replaces, until something is done in it
    /// or asked of it ([`Self::keep_verification`]).
    fn open_verification_of(
        &mut self,
        account: usize,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(facts) = self.verification_facts(account) {
            self.open_in_preview(facts, window, cx);
        }
    }

    /// What account `account`'s verification panel is to the core, its
    /// context and its state made on first use: for an open, and for a
    /// restored layout (`session.rs`).
    pub(super) fn verification_facts(&mut self, account: usize) -> Option<PanelFacts> {
        let raw = u32::try_from(account + 1).ok()?;
        let context = self.verification_context(account);
        self.verification.accounts.entry(account).or_default();
        Some(PanelFacts {
            context,
            role: PanelRole::Other,
            accounts: PanelAccounts::One(AcctRef::new(raw)),
            per_room: false,
        })
    }

    /// Takes an encryption event of account `account`. A request that
    /// arrives opens the account's panel behind the focused one, and leaves
    /// a notice unless the panel is on screen.
    pub(super) fn verification_event(
        &mut self,
        account: usize,
        event: AccountEvent,
        cx: &mut Context<'_, Self>,
    ) {
        let event = match event {
            AccountEvent::NewRecoveryKey(key) => {
                self.recovery_key_came(account, key);
                self.data_revision += 1;
                cx.notify();
                return;
            }
            event => event,
        };
        if matches!(event, AccountEvent::OwnIdentity { replaced: Some(_) }) {
            // By its place and not its user ID, as below.
            self.status = Some(StatusLine::failed(format!(
                "The identity of account {} on the rail was replaced: open its verification",
                account + 1
            )));
        }
        let arrived = self.verification.apply(account, event);
        if arrived {
            self.open_verification_behind(account, cx);
        }
        if arrived && !self.verification_on_screen(account) {
            // The notice is in the accessibility tree too, so it says the
            // account's place and not its user ID (D96).
            self.notice = Some(
                format!(
                    "A verification request is waiting for account {} on the rail",
                    account + 1
                )
                .into(),
            );
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// Opens account `account`'s verification panel for a request that
    /// arrived, behind what the user is at: as a tab that is not activated,
    /// or in place of a start panel that is not focused (LT-47). Where the
    /// core refuses, as on a focused start panel, no panel opens and the
    /// notice alone says it (Q251).
    fn open_verification_behind(&mut self, account: usize, cx: &mut Context<'_, Self>) {
        if self.verification_shown(account) {
            self.keep_verification(account, cx);
            return;
        }
        // It would be a tab nobody asked for: the notice says it alone.
        if self.tabs_only_when_asked(cx) {
            return;
        }
        let Some(facts) = self.verification_facts(account) else {
            return;
        };
        let homes = self.account_homes();
        if self.layout.open_background(facts, &homes).is_ok() {
            self.layout_changed(cx);
        }
    }

    /// Whether a panel with account `account`'s verifications is drawn, and
    /// not a tab behind another or in a group out of sight.
    fn verification_on_screen(&self, account: usize) -> bool {
        self.layout
            .panels()
            .into_iter()
            .any(|p| self.panel_kind(p) == PanelKind::Verification(account) && self.on_screen(p))
    }

    /// Has the recovery key that account `account`'s panel shows wait for
    /// the next panel, since this one made way for another, and says so.
    pub(super) fn key_waits(&mut self, account: usize) {
        if let Some(state) = self.verification.accounts.get_mut(&account)
            && state.key.is_some()
        {
            state.key_waits = true;
            self.notice = Some(
                format!(
                    "The recovery key still waits in the verification panel of account {} on the \
                     rail",
                    account + 1
                )
                .into(),
            );
        }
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

    /// The focused verification panel's account, for an action that does
    /// something there: from then on the panel is an ordinary tab.
    pub(super) fn acting_verification(&mut self, cx: &mut Context<'_, Self>) -> Option<usize> {
        let account = self.focused_verification()?;
        self.keep_verification(account, cx);
        Some(account)
    }

    /// Makes account `account`'s verification panel an ordinary tab if it is
    /// a preview: the next click would replace a preview, and with it end
    /// unseen what goes on there, or drop a recovery key that is shown once
    /// (D811).
    fn keep_verification(&mut self, account: usize, cx: &mut Context<'_, Self>) {
        let panel = self
            .layout
            .panels()
            .into_iter()
            .find(|p| self.panel_kind(*p) == PanelKind::Verification(account));
        if let Some(panel) = panel {
            self.keep_used(panel.raw(), cx);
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

    /// One of the five flow actions on the focused panel's selected flow,
    /// or on its only live one while the selection is on none that is live:
    /// asked of the core at the flow's step (KV-6) before the command goes
    /// to the panel's account's actor, and no other (D11). The flow it acts
    /// on is then the selected one.
    pub(super) fn flow_action(&mut self, action: FlowAction, cx: &mut Context<'_, Self>) {
        let Some(account) = self.acting_verification(cx) else {
            return;
        };
        let row = self
            .verification
            .accounts
            .get_mut(&account)
            .and_then(AccountCrypto::acted_on);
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
        let shown = row.emoji().iter().map(|emoji| emoji.number).collect();
        let Some(model) = self.accounts.get(account) else {
            return;
        };
        let (done, answer) = reply();
        let command = match action {
            FlowAction::Accept => Command::AcceptVerification { flow, done },
            FlowAction::StartSas => Command::StartSas { flow, done },
            FlowAction::AcceptSas => Command::AcceptSas { flow, done },
            FlowAction::Confirm => Command::ConfirmSas { flow, shown, done },
            FlowAction::Cancel => Command::CancelVerification { flow, done },
        };
        if model.handle.command(command).is_err() {
            self.status = Some("Refused: the account is not connected".into());
            cx.notify();
            return;
        }
        self.verification.sent(account);
        cx.spawn(async move |this, cx| {
            let outcome: Result<CryptoOutcome, _> = answer.await;
            let _updated = this.update(cx, |this, cx| {
                this.verification.pending = this.verification.pending.saturating_sub(1);
                match outcome {
                    Ok(Ok(())) => {}
                    Ok(Err(e)) => this.command_failed(account, &format!("Refused: {e}")),
                    Err(_) => this.status = Some("Refused: the account is not connected".into()),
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
        let user = member.user;
        self.ask_to_verify(account, user, None, window, cx);
    }

    /// Asks `user` to verify, through `account`, and opens that account's
    /// verification panel, where the flow appears. `shown` is the identity
    /// of the notice this was asked from, if it was (D870).
    pub(super) fn ask_to_verify(
        &mut self,
        account: usize,
        user: UserKey,
        shown: Option<Seen>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(model) = self.accounts.get(account) else {
            return;
        };
        let (done, answer) = flow_reply();
        if model
            .handle
            .command(Command::RequestMemberVerification { user, shown, done })
            .is_err()
        {
            self.status = Some("Refused: the account is not connected".into());
            cx.notify();
            return;
        }
        self.open_verification_of(account, window, cx);
        // The request is sent, though its flow is not known yet.
        self.keep_verification(account, cx);
        self.await_flow(account, false, answer, cx);
    }

    /// `verification::VerifyDevice`: asks the focused panel's account's own
    /// other devices to verify this one. The flow appears in the panel.
    pub(super) fn verify_device(&mut self, cx: &mut Context<'_, Self>) {
        let Some(account) = self.acting_verification(cx) else {
            self.status = Some("Refused: verify this device from the verification panel".into());
            cx.notify();
            return;
        };
        let Some(model) = self.accounts.get(account) else {
            return;
        };
        if self
            .verification
            .accounts
            .get(&account)
            .is_some_and(|s| s.asking)
        {
            self.status = Some("Refused: the request is on its way".into());
            cx.notify();
            return;
        }
        let (done, answer) = flow_reply();
        if model
            .handle
            .command(Command::RequestOwnVerification { done })
            .is_err()
        {
            self.status = Some("Refused: the account is not connected".into());
            cx.notify();
            return;
        }
        self.await_flow(account, true, answer, cx);
        self.data_revision += 1;
        cx.notify();
    }

    /// Waits for the flow account `account`'s actor answers a request with,
    /// and records it: `own` when the account's own devices were asked.
    fn await_flow<E: 'static>(
        &mut self,
        account: usize,
        own: bool,
        answer: impl Future<Output = Result<FlowOutcome, E>> + 'static,
        cx: &mut Context<'_, Self>,
    ) {
        let state = self.verification.sent(account);
        state.asking |= own;
        cx.spawn(async move |this, cx| {
            let outcome = answer.await;
            let _updated = this.update(cx, |this, cx| {
                this.verification.pending = this.verification.pending.saturating_sub(1);
                if own && let Some(state) = this.verification.accounts.get_mut(&account) {
                    state.asking = false;
                }
                match outcome {
                    Ok(Ok(flow)) => {
                        this.verification.requested(account, flow, own);
                        this.notice = Some("Verification requested".into());
                    }
                    Ok(Err(e)) => this.command_failed(account, &format!("Request failed: {e}")),
                    Err(_) => this.status = Some("Refused: the account is not connected".into()),
                }
                this.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
    }

    /// Says why a command account `account`'s panel sent failed: in the
    /// status line, and in the panel until it sends another.
    fn command_failed(&mut self, account: usize, why: &str) {
        self.verification
            .accounts
            .entry(account)
            .or_default()
            .trouble = Some(why.to_owned());
        self.status = Some(StatusLine::failed(why.to_owned()));
    }

    /// `verification::SetUpRecovery`: has the focused panel's account set
    /// up recovery, and keeps the key it answers with for its one display.
    pub(super) fn set_up_recovery(&mut self, cx: &mut Context<'_, Self>) {
        let Some(account) = self.acting_verification(cx) else {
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
            self.status = Some("Refused: the account is not connected".into());
            cx.notify();
            return;
        }
        self.verification.sent(account).task = Some("setting_up");
        let task = self.watch_work(Some(account), Own::Recovery, "", cx);
        self.data_revision += 1;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let outcome: Result<RecoveryOutcome, _> = answer.await;
            let _updated = this.update(cx, |this, cx| {
                this.verification.pending = this.verification.pending.saturating_sub(1);
                let ended = match &outcome {
                    Ok(Ok(_key)) => Ok(()),
                    Ok(Err(why)) => Err(why.to_string()),
                    Err(_gone) => Err("The account is not connected".to_owned()),
                };
                this.watched_ended(task, ended, cx);
                this.recovery_key_answered(account, outcome, "Recovery setup failed");
                // Whether a sign-out loses keys was held for so meanwhile.
                this.mark_devices(account, cx);
                this.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
    }

    /// Takes the answer to a command that makes a recovery key.
    fn recovery_key_answered<E>(
        &mut self,
        account: usize,
        outcome: Result<RecoveryOutcome, E>,
        failed: &str,
    ) {
        let why = match outcome {
            Ok(Ok(key)) => return self.recovery_key_came(account, key),
            Ok(Err(e)) => format!("{failed}: {e}"),
            Err(_) => "Refused: the account is not connected".to_owned(),
        };
        self.verification.accounts.entry(account).or_default().task = Some("setup_failed");
        self.command_failed(account, &why);
    }

    /// `verification::CopyRecoveryKey`: copies the shown key through the
    /// secret clipboard, marked, and clears it after
    /// `privacy.clipboard.secret_clear_secs` ([`secret_clear_secs`]) if the
    /// clipboard still holds it. Refused where marking is not built.
    pub(super) fn copy_recovery_key(&mut self, cx: &mut Context<'_, Self>) {
        let Some(account) = self.acting_verification(cx) else {
            return;
        };
        if self.copy_withheld("Recovery key", cx) {
            return;
        }
        let clipboard = secret_clipboard::current(cx);
        let Some(model) = self.accounts.get(account) else {
            return;
        };
        let clear_secs = secret_clear_secs(&model.profile, cx);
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
                    ClipboardError::Unsupported | ClipboardError::Withheld => "refused",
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
        self.keep_verification(account, cx);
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
            self.status = Some("Refused: the account is not connected".into());
            cx.notify();
            return;
        }
        self.verification.sent(account).task = Some("recovering");
        let task = self.watch_work(Some(account), Own::Keys, "", cx);
        self.data_revision += 1;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let outcome: Result<CryptoOutcome, _> = answer.await;
            let _updated = this.update(cx, |this, cx| {
                this.verification.pending = this.verification.pending.saturating_sub(1);
                let ended = match outcome {
                    Ok(Ok(())) => Ok(()),
                    Ok(Err(why)) => Err(why.to_string()),
                    Err(_gone) => Err("the account is not connected".to_owned()),
                };
                this.verification.accounts.entry(account).or_default().task =
                    Some(if ended.is_ok() {
                        "recovered"
                    } else {
                        "recovery_failed"
                    });
                match &ended {
                    Ok(()) => this.notice = Some("Recovered: this device is verified".into()),
                    Err(why) => this.command_failed(account, &format!("Recovery failed: {why}")),
                }
                this.watched_ended(task, ended, cx);
                this.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
    }

    /// Drops what no open panel shows: a key a panel has shown, a question
    /// and an open field of an account whose panel was closed. The flows
    /// stay, so a panel opened again lists them, and so does a key that
    /// came while the panel was closed, which nothing could show again.
    /// Opens and closes the password field of a reset.
    pub(super) fn reconcile_verification(
        &mut self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let shown: Vec<usize> = self
            .layout
            .panels()
            .into_iter()
            .filter_map(|p| match self.panel_kind(p) {
                PanelKind::Verification(account) => Some(account),
                _ => None,
            })
            .collect();
        // A panel that is a tab behind another shows nothing, so it counts
        // as open but not as having shown a key or a reset's end.
        let drawn: Vec<usize> = shown
            .iter()
            .copied()
            .filter(|account| self.verification_on_screen(*account))
            .collect();
        // A key that came while no panel was open is shown by the next one,
        // the one time it is; a verification or a reset that still runs may
        // have begun before this panel opened.
        for account in &drawn {
            let state = self.verification.accounts.get(account);
            if state.is_some_and(|s| {
                s.key.is_some() || s.flows.iter().any(FlowRow::live) || s.reset.running()
            }) {
                self.keep_verification(*account, cx);
            }
        }
        for (account, state) in &mut self.verification.accounts {
            if drawn.contains(account) {
                state.key_seen = state.key.is_some();
                state.key_waits = false;
                state.reset.end_seen = state.reset.ended();
            }
            if !shown.contains(account) {
                if state.key_seen && !state.key_waits {
                    state.key = None;
                    state.key_seen = false;
                }
                if state.reset.end_seen {
                    state.reset.report = None;
                    state.reset.end_seen = false;
                }
                state.entry = None;
                state.key_file = None;
                state.reset.question = None;
            }
        }
        self.reconcile_reset_fields(window, cx);
    }

    /// Account `account`'s open password field, for a test to type in.
    #[cfg(test)]
    pub(super) fn reset_password(&self, account: usize) -> Option<Entity<InputState>> {
        self.verification
            .accounts
            .get(&account)?
            .reset
            .password
            .clone()
    }

    /// Account `account`'s open recovery-key field, for a test to type in.
    #[cfg(test)]
    pub(super) fn recovery_entry(&self, account: usize) -> Option<Entity<InputState>> {
        self.verification.accounts.get(&account)?.entry.clone()
    }

    /// A verification panel's tab title.
    pub(super) fn verification_title(&self, reader: Reader, account: usize) -> String {
        self.accounts.get(account).map_or_else(
            || "Verification".to_owned(),
            |a| format!("Verification - {}", a.name(reader)),
        )
    }

    /// The key context of a verification panel.
    pub(super) fn verification_key_context(&self, account: usize) -> &'static str {
        match self.verification.accounts.get(&account) {
            Some(s) if s.key.is_some() => "Verification key_shown",
            Some(s) => Self::reset_key_context(s),
            None => "Verification",
        }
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
            key_file: state.and_then(|s| Some(s.key_file.as_ref()?.name())),
            replaced: state.is_some_and(|s| s.replaced.is_some()),
            recovery_task: state.and_then(|s| s.task),
            clipboard: state.and_then(|s| s.clipboard),
            reset: state.map_or_else(|| reset::ResetUi::default().snap(), |s| s.reset.snap()),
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
        // A replaced identity comes first, until it is settled.
        let _ = ui.apply(0, AccountEvent::Recovery(RecoveryStatus::Disabled));
        let _ = ui.apply(0, AccountEvent::OwnIdentity { replaced: Some(1) });
        assert_eq!(
            ui.marks(0),
            [CryptoMark::ReplacedIdentity, CryptoMark::RecoveryNotSetUp]
        );
        assert!(ui.replaced(1).is_none());
        let _ = ui.apply(0, AccountEvent::OwnIdentity { replaced: None });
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
