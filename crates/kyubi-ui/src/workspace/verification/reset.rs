// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The verification panel's reset of an account's identity, and its new
//! recovery key without one
//! ([accounts-and-crypto.md, Resetting the identity](../../../../../docs/accounts-and-crypto.md#resetting-the-identity),
//! D390).
//!
//! `verification::ResetIdentity` and `verification::RenewRecoveryKey` put
//! a question in the panel; `ConfirmQuestion` does what it asks and
//! `CancelQuestion` drops it, with nothing sent either way before the
//! answer. From there the account's actor says where the reset stands
//! ([`ResetReport`]) and the panel says it in words, with a button for
//! each move the core takes at that stage ([`takes`]).
//!
//! The password goes from its masked field to the actor and nowhere else:
//! the field publishes no value and is emptied as it is sent, and neither
//! it nor the server's approval page reaches the snapshot, a label or a
//! log line. The page is opened and copied by the link opener's rules
//! (`link_opener.rs`; D6, inventory row 5).

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, Focusable as _, InteractiveElement as _,
    IntoElement as _, ParentElement as _, Role, SharedString, StatefulInteractiveElement as _,
    Styled as _, Window, div,
};
use gpui_base::input::{InputAccessibility, InputState};
use kyubi_core::egress::{LinkAction, link_action_for};
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::crypto::{
    CryptoOutcome, DeviceStatus, RecoveryKey, RecoveryOutcome, RecoveryStatus, recovery_reply,
    reply,
};
use kyubi_matrix::account::identity_reset::{
    Cause, Outcome, RecoveryAct, ResetMove, ResetReport, ResetStage, SaferWays, Said, UserMove,
    core_recovery, is_running, may_act, safer_ways, shows_reset, stage_name, takes,
};
use kyubi_matrix::account::removal::{KeyLossFacts, key_loss_reply};

use super::{AccountCrypto, PanelKind, VERIFICATION_VIEW, actions};
use crate::clipboard;
use crate::theme::{Mark, OUTLINE, RADIUS_CONTROL, fonts, scaled, spaced};
use crate::workspace::Workspace;
use crate::workspace::link_opener;
use crate::workspace::status::StatusLine;

/// What the panel asks before it sends anything.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Question {
    /// Reset the account's identity, with the ways that lose nothing.
    Reset(SaferWays),
    /// Make a new recovery key, after which the old one is of no use.
    RenewKey,
}

/// An account's reset, as the panel holds it.
#[derive(Default)]
pub(super) struct ResetUi {
    /// The question the panel asks, while it does.
    pub(super) question: Option<Question>,
    /// What the actor last said of the reset; none before the first.
    pub(super) report: Option<ResetReport>,
    /// Whether a panel on screen has shown how the last reset ended. It is said
    /// until that panel closes.
    pub(super) end_seen: bool,
    /// The password field, while the server waits for the password.
    pub(super) password: Option<Entity<InputState>>,
}

impl AccountCrypto {
    /// Whether `act` may begin now, as the actor will say when it is asked:
    /// nothing touches the account's recovery while a reset runs (IR-17).
    pub(super) fn may(&self, act: RecoveryAct) -> bool {
        may_act(self.reset.stage(), core_recovery(self.recovery), act).is_ok()
    }
}

impl ResetUi {
    pub(super) fn stage(&self) -> ResetStage {
        self.report.as_ref().map_or(ResetStage::Idle, |r| r.stage)
    }

    /// Whether a reset runs, as the core says of its stage (IR-10).
    pub(super) fn running(&self) -> bool {
        is_running(self.stage())
    }

    /// Whether the account has said how a reset ended, and none runs since.
    pub(super) fn ended(&self) -> bool {
        self.report.is_some() && !self.running()
    }

    /// What the reset says now: nothing before the first one.
    fn said(&self) -> Option<&'static str> {
        let report = self.report.as_ref()?;
        Some(match report.stage {
            ResetStage::Idle => match report.said? {
                Said::Ended(outcome) => ended_text(outcome),
                Said::WrongPassword | Said::NotApproved => return None,
            },
            ResetStage::Asking { cancelled: true }
            | ResetStage::CheckingPassword { cancelled: true }
            | ResetStage::CheckingApproval { cancelled: true } => {
                "Cancelling, as soon as the server has answered."
            }
            ResetStage::Asking { .. } => "Asking the server for a new identity.",
            ResetStage::Password if report.said == Some(Said::WrongPassword) => {
                "The server did not take that password. Nothing has changed yet."
            }
            ResetStage::Password => {
                "The server wants this account's password to go on. Nothing has changed yet."
            }
            ResetStage::Approval if report.said == Some(Said::NotApproved) => {
                "The server has not heard of your approval. Approve the reset on this page, then \
                 go on. Nothing has changed yet."
            }
            ResetStage::Approval => {
                "The server wants you to approve the reset on this page. Come back and go on once \
                 you have. Nothing has changed yet."
            }
            ResetStage::CheckingPassword { .. } => "Checking the password.",
            ResetStage::CheckingApproval { .. } => {
                "Waiting for the server to hear of your approval, for two minutes at most."
            }
            ResetStage::Signing => "The server took the new identity. Signing this device with it.",
            ResetStage::DeletingBackup => "Deleting the old key backup.",
            ResetStage::SettingUpRecovery => {
                "Backing up the keys this device holds, and making a new recovery key."
            }
            ResetStage::Stopped { .. } => {
                "The account has its new identity, but the reset is not finished: its last step \
                 failed. Try it again."
            }
        })
    }

    /// Whether what it says is that something went wrong.
    fn alarming(&self) -> bool {
        self.report.as_ref().is_some_and(|r| {
            matches!(r.stage, ResetStage::Stopped { .. })
                || matches!(
                    r.said,
                    Some(
                        Said::WrongPassword
                            | Said::NotApproved
                            | Said::Ended(Outcome::Unchanged(Cause::WantsOther | Cause::Failed))
                    )
                )
        })
    }
}

/// What the panel says of a reset that ended.
const fn ended_text(outcome: Outcome) -> &'static str {
    match outcome {
        Outcome::Finished => {
            "The account has a new identity, and this device is verified. Verify your other \
             devices again."
        }
        Outcome::Unchanged(Cause::Cancelled) => "The reset was cancelled. Nothing was deleted.",
        Outcome::Unchanged(Cause::WantsOther) => {
            "The server wants a confirmation that Kyubi cannot give. Nothing was deleted."
        }
        Outcome::Unchanged(Cause::Failed) => {
            "The reset did not go through. Nothing was deleted; you can try again."
        }
    }
}

/// The sentence on the ways that lose nothing, if there may be one.
const fn safer_text(ways: SaferWays) -> Option<&'static str> {
    match (ways.device, ways.key) {
        (true, true) => Some(
            "Try first what loses nothing: verify with another device you are logged in on, or \
             enter your recovery key.",
        ),
        (true, false) => {
            Some("Try first what loses nothing: verify with another device you are logged in on.")
        }
        (false, true) => Some("Try first what loses nothing: enter your recovery key."),
        (false, false) => None,
    }
}

/// The status line for an approval page whose address is never opened.
const NEVER_OPENED: &str = "Refused: this link is never opened";

/// What a reset costs, a line each.
const COSTS: [&str; 4] = [
    "Encrypted messages that this device cannot read now stay unreadable for good: the old key \
     backup is deleted.",
    "Your other devices have to be verified again.",
    "People who verified you see that your identity changed.",
    "You get a new recovery key, and the old one stops working.",
];

/// Whether recovery is known to be off.
const fn recovery_off(status: RecoveryStatus) -> Option<bool> {
    match status {
        RecoveryStatus::Unknown => None,
        RecoveryStatus::Disabled => Some(true),
        RecoveryStatus::Enabled | RecoveryStatus::Incomplete => Some(false),
    }
}

/// The `accessibility_id` of a part of verification panel `p`.
fn part(p: u64, name: &str) -> String {
    format!("kyubi.panel.{VERIFICATION_VIEW}.{p}.{name}")
}

impl Workspace {
    /// `verification::ResetIdentity`: asks in the focused panel whether to
    /// reset the account's identity. The account first reads whether this
    /// is its last device, so that the question names the ways that lose
    /// nothing; a read that failed counts as "there may be one" (IR-11).
    pub(in crate::workspace) fn ask_identity_reset(&mut self, cx: &mut Context<'_, Self>) {
        let Some(account) = self.acting_verification(cx) else {
            return;
        };
        let state = self.verification.accounts.entry(account).or_default();
        if is_running(state.reset.stage()) {
            self.status = Some("Refused: a reset of this identity is under way".into());
            cx.notify();
            return;
        }
        let off = recovery_off(state.recovery);
        let Some(model) = self.accounts.get(account) else {
            return;
        };
        let (done, answer) = key_loss_reply();
        if model.handle.command(Command::ReadKeyLoss { done }).is_err() {
            self.status = Some("Refused: the account is not connected".into());
            cx.notify();
            return;
        }
        self.verification.sent(account).reset.question =
            Some(Question::Reset(safer_ways(None, off)));
        self.data_revision += 1;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let read: KeyLossFacts = answer.await.unwrap_or_default();
            let _updated = this.update(cx, |this, cx| {
                this.verification.pending = this.verification.pending.saturating_sub(1);
                if let Some(state) = this.verification.accounts.get_mut(&account)
                    && let Some(Question::Reset(ways)) = &mut state.reset.question
                {
                    *ways = safer_ways(read.last_device, off);
                }
                this.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
    }

    /// `verification::RenewRecoveryKey`: asks in the focused panel whether
    /// to replace the recovery key, where recovery is set up.
    pub(in crate::workspace) fn ask_new_recovery_key(&mut self, cx: &mut Context<'_, Self>) {
        let Some(account) = self.acting_verification(cx) else {
            return;
        };
        if self.may_renew_key() {
            let state = self.verification.accounts.entry(account).or_default();
            state.reset.question = Some(Question::RenewKey);
            self.data_revision += 1;
        } else {
            self.status = Some("Refused: this device has no recovery key to replace".into());
        }
        cx.notify();
    }

    /// Whether the focused panel's account has a recovery key that this
    /// device can replace, as the actor will say when it is asked.
    pub(in crate::workspace) fn may_renew_key(&self) -> bool {
        self.focused_verification()
            .and_then(|account| self.verification.accounts.get(&account))
            .is_some_and(|s| s.may(RecoveryAct::NewKey))
    }

    /// `verification::ConfirmQuestion`: does what the focused panel asks.
    pub(in crate::workspace) fn confirm_question(&mut self, cx: &mut Context<'_, Self>) {
        let Some(account) = self.acting_verification(cx) else {
            return;
        };
        let asked = self
            .verification
            .accounts
            .get_mut(&account)
            .and_then(|s| s.reset.question.take());
        match asked {
            None => self.status = Some("Refused: the panel asks nothing".into()),
            Some(Question::Reset(_)) => self.send_reset(account, ResetMove::Confirm, cx),
            Some(Question::RenewKey) => self.renew_recovery_key(account, cx),
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// `verification::CancelQuestion`: drops what the focused panel asks.
    pub(in crate::workspace) fn cancel_question(&mut self, cx: &mut Context<'_, Self>) {
        if let Some(account) = self.focused_verification()
            && let Some(state) = self.verification.accounts.get_mut(&account)
        {
            state.reset.question = None;
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// `verification::CancelReset`, `ResetApproved` and `RetryReset`: one
    /// move in the focused panel's reset, which the actor asks the core
    /// about.
    pub(in crate::workspace) fn reset_move(
        &mut self,
        by_user: ResetMove,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(account) = self.acting_verification(cx) {
            self.send_reset(account, by_user, cx);
        }
    }

    /// `verification::SubmitResetPassword`: sends what the password field
    /// holds to the account's actor, and empties the field.
    pub(in crate::workspace) fn submit_reset_password(
        &mut self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(account) = self.acting_verification(cx) else {
            return;
        };
        let field = self
            .verification
            .accounts
            .get(&account)
            .and_then(|s| s.reset.password.clone());
        let Some(field) = field else {
            self.status = Some("Refused: the server does not ask for the password".into());
            cx.notify();
            return;
        };
        let password = ResetMove::password(field.read(cx).value().to_string());
        field.update(cx, |input, cx| input.set_value("", window, cx));
        self.send_reset(account, password, cx);
    }

    /// Sends a move in account `account`'s reset to its actor and to no
    /// other (D11). A refusal is said in the panel.
    fn send_reset(&mut self, account: usize, by_user: ResetMove, cx: &mut Context<'_, Self>) {
        let Some(model) = self.accounts.get(account) else {
            return;
        };
        let (done, answer) = reply();
        if model
            .handle
            .command(Command::ResetIdentity { by_user, done })
            .is_err()
        {
            self.status = Some("Refused: the account is not connected".into());
            cx.notify();
            return;
        }
        self.verification.sent(account);
        self.data_revision += 1;
        cx.notify();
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

    /// Has account `account` make a new recovery key, and shows it once.
    fn renew_recovery_key(&mut self, account: usize, cx: &mut Context<'_, Self>) {
        let Some(model) = self.accounts.get(account) else {
            return;
        };
        let (done, answer) = recovery_reply();
        if model
            .handle
            .command(Command::RenewRecoveryKey { done })
            .is_err()
        {
            self.status = Some("Refused: the account is not connected".into());
            cx.notify();
            return;
        }
        self.verification.sent(account).task = Some("setting_up");
        cx.spawn(async move |this, cx| {
            let outcome: Result<RecoveryOutcome, _> = answer.await;
            let _updated = this.update(cx, |this, cx| {
                this.verification.pending = this.verification.pending.saturating_sub(1);
                // The SDK can fail after the server took the new key.
                this.recovery_key_answered(
                    account,
                    outcome,
                    "No new recovery key, and the old one may have stopped working; make one again",
                );
                this.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
    }

    /// Takes a recovery key made for account `account`. With its panel not
    /// on screen a notice says where the key waits, and so does the
    /// navigator's banner: it is kept until a panel has shown it, since
    /// nothing can show it again.
    pub(super) fn recovery_key_came(&mut self, account: usize, key: RecoveryKey) {
        let shown = self.verification_on_screen(account);
        let state = self.verification.accounts.entry(account).or_default();
        state.key = Some(key);
        // The next frame draws it, if the panel is on screen then.
        state.key_seen = false;
        state.task = Some("set_up");
        state.clipboard = None;
        if !shown {
            // As for a waiting request, the account's place and not its
            // user ID (D96).
            self.notice = Some(
                format!(
                    "A new recovery key waits in the verification panel of account {} on the rail",
                    account + 1
                )
                .into(),
            );
        }
    }

    /// The account and the server's approval page of the focused panel's
    /// reset, while the user is to approve there.
    fn approval_page(&self) -> Option<(usize, String)> {
        let account = self.focused_verification()?;
        let state = self.verification.accounts.get(&account)?;
        let page = state.reset.report.as_ref()?.approval.clone()?;
        Some((account, page))
    }

    /// `verification::OpenApproval`: opens the server's approval page in
    /// the browser, if the core lets the account's links go there. The
    /// panel shows the whole address, so pressing its button is the
    /// confirmation the core's answer asks for.
    pub(in crate::workspace) fn open_approval(&mut self, cx: &mut Context<'_, Self>) {
        let Some((account, page)) = self.approval_page() else {
            self.status = Some("Refused: the server asks for no approval".into());
            cx.notify();
            return;
        };
        let policy = self.panel_policy(account, cx);
        self.status = Some(match link_opener::open_in_browser(&page, policy, cx) {
            Ok(()) => "Opened in the browser".into(),
            Err(why) => why.into(),
        });
        cx.notify();
    }

    /// What the core lets account `account` do with its server's approval
    /// page.
    fn approval_action(&self, page: &str, account: usize, cx: &App) -> LinkAction {
        link_action_for(
            &kyubi_matrix::account::links::link_facts(page),
            self.panel_policy(account, cx),
        )
    }

    /// `verification::CopyApproval`: copies the approval page's address.
    pub(in crate::workspace) fn copy_approval(&mut self, cx: &mut Context<'_, Self>) {
        self.status = Some(match self.approval_page() {
            Some((account, page))
                if self.approval_action(&page, account, cx) == LinkAction::Refuse =>
            {
                NEVER_OPENED.into()
            }
            Some((account, page)) => {
                let from = self.origin(account);
                StatusLine::copied("Link", clipboard::copy(&page, from.as_ref(), cx))
            }
            None => "Refused: the server asks for no approval".into(),
        });
        cx.notify();
    }

    /// Opens the password field of a reset whose server waits for the
    /// password, and closes that of one whose server does not. Focus goes
    /// to the field only from its own panel, which the user confirmed the
    /// reset in.
    pub(super) fn reconcile_reset_fields(
        &mut self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let focused = self.layout.focused_panel();
        let here = match self.panel_kind(focused) {
            PanelKind::Verification(account) => Some(account),
            _ => None,
        };
        let handle = self.handle_for(focused, cx);
        let open: Vec<(usize, u64)> = self
            .layout
            .panels()
            .into_iter()
            .filter_map(|p| match self.panel_kind(p) {
                PanelKind::Verification(account) => Some((account, p.raw())),
                _ => None,
            })
            .collect();
        for (account, state) in &mut self.verification.accounts {
            // A field stands in the account's own panel, so there is none
            // while that is closed; the reset waits until it is open again.
            let panel = open.iter().find(|(a, _)| a == account).map(|(_, p)| *p);
            let wanted = panel.filter(|_| takes(state.reset.stage(), UserMove::Password));
            match (&state.reset.password, wanted) {
                (None, Some(panel)) => {
                    let field = password_field(panel, window, cx);
                    if here == Some(*account) && handle.is_focused(window) {
                        window.focus(&field.read(cx).focus_handle(cx), cx);
                    }
                    state.reset.password = Some(field);
                }
                (Some(field), None) => {
                    if field.read(cx).focus_handle(cx).is_focused(window) {
                        window.focus(&handle, cx);
                    }
                    state.reset.password = None;
                }
                (None, None) | (Some(_), Some(_)) => {}
            }
        }
    }

    /// The words the panel's key context adds for its reset: the question
    /// it asks, or the moves the core takes.
    pub(super) fn reset_key_context(state: &AccountCrypto) -> &'static str {
        match state.reset.question {
            Some(Question::Reset(_)) => return "Verification asks_reset",
            Some(Question::RenewKey) => return "Verification asks_new_key",
            None => {}
        }
        let stage = state.reset.stage();
        if takes(stage, UserMove::Approved) {
            "Verification reset reset_approval"
        } else if takes(stage, UserMove::Retry) {
            "Verification reset_stopped"
        } else if takes(stage, UserMove::Cancel) {
            "Verification reset"
        } else {
            "Verification"
        }
    }

    /// The reset's part of the panel: the question, how the reset stands
    /// with its buttons, or the button that begins one, shown while the
    /// device is not verified or recovery is incomplete.
    pub(super) fn render_reset(
        &self,
        p: u64,
        account: usize,
        state: &AccountCrypto,
        cx: &App,
    ) -> Option<AnyElement> {
        let verified = match state.device {
            DeviceStatus::Unknown => None,
            DeviceStatus::Unverified => Some(false),
            DeviceStatus::Verified => Some(true),
        };
        let offered = shows_reset(state.reset.stage(), verified, core_recovery(state.recovery));
        let body = match state.reset.question {
            Some(Question::Reset(ways)) => self.render_reset_question(p, ways),
            Some(Question::RenewKey) => self.render_new_key_question(p),
            None if is_running(state.reset.stage()) || state.reset.said().is_some() => {
                self.render_reset_stage(p, account, state, offered, cx)
            }
            None if offered => div()
                .flex()
                .flex_row()
                .child(self.reset_button(p, "No other device and no recovery key?"))
                .into_any_element(),
            None => return None,
        };
        Some(body)
    }

    fn reset_button(&self, p: u64, label: &'static str) -> AnyElement {
        self.text_button(
            p,
            part(p, "reset_identity"),
            label,
            false,
            Box::new(actions::ResetIdentity),
        )
    }

    /// The box a question or a stage stands in.
    fn reset_box(
        &self,
        p: u64,
        name: &str,
        role: Role,
        label: String,
    ) -> gpui::Stateful<gpui::Div> {
        let t = &self.tokens;
        div()
            .id(SharedString::from(format!("verification-{p}-{name}")))
            .role(role)
            .aria_label(label)
            .accessibility_id(part(p, name))
            .flex()
            .flex_col()
            .gap(scaled(10.))
            .px(scaled(12.))
            .py(spaced(10.))
            .rounded(RADIUS_CONTROL)
            .border(OUTLINE)
            .border_color(t.border)
            .bg(t.surface_raised)
    }

    fn render_reset_question(&self, p: u64, ways: SaferWays) -> AnyElement {
        const HEADING: &str = "Reset this account's identity?";
        let t = &self.tokens;
        let safer = safer_text(ways);
        let label = [Some(HEADING), safer]
            .into_iter()
            .flatten()
            .chain(COSTS)
            .collect::<Vec<_>>()
            .join(" ");
        self.reset_box(p, "question", Role::AlertDialog, label)
            .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child(HEADING))
            .children(safer)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(scaled(4.))
                    .text_color(t.text_muted)
                    .children(COSTS.map(|cost| {
                        div()
                            .flex()
                            .flex_row()
                            .gap(scaled(8.))
                            .child("•")
                            .child(div().flex_1().min_w_0().child(cost))
                    })),
            )
            .child(self.question_buttons(p, "Reset the identity", "Keep it"))
            .into_any_element()
    }

    fn render_new_key_question(&self, p: u64) -> AnyElement {
        const TEXT: &str = "Make a new recovery key? The one you have stops working. Nothing else \
                            changes.";
        self.reset_box(p, "question", Role::AlertDialog, TEXT.to_owned())
            .child(TEXT)
            .child(self.question_buttons(p, "Make a new key", "Keep the old one"))
            .into_any_element()
    }

    fn question_buttons(&self, p: u64, yes: &'static str, no: &'static str) -> gpui::Div {
        div()
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(scaled(8.))
            .child(self.text_button(
                p,
                part(p, "confirm_question"),
                yes,
                false,
                Box::new(actions::ConfirmQuestion),
            ))
            .child(self.text_button(
                p,
                part(p, "cancel_question"),
                no,
                true,
                Box::new(actions::CancelQuestion),
            ))
    }

    /// How the reset stands, with a button for each move the core takes.
    fn render_reset_stage(
        &self,
        p: u64,
        account: usize,
        state: &AccountCrypto,
        offered: bool,
        cx: &App,
    ) -> AnyElement {
        let t = &self.tokens;
        let reset = &state.reset;
        let stage = reset.stage();
        let text = reset.said().unwrap_or_default();
        let role = if reset.alarming() {
            Role::Alert
        } else {
            Role::Status
        };
        let page = reset.report.as_ref().and_then(|r| r.approval.as_deref());
        let mut buttons: Vec<AnyElement> = Vec::new();
        if page.is_some() && takes(stage, UserMove::Approved) {
            buttons.push(self.text_button(
                p,
                part(p, "reset_approved"),
                "I have approved it",
                true,
                Box::new(actions::ResetApproved),
            ));
        }
        if reset.password.is_some() {
            buttons.push(self.text_button(
                p,
                part(p, "submit_reset_password"),
                "Go on",
                true,
                Box::new(actions::SubmitResetPassword),
            ));
        }
        if takes(stage, UserMove::Retry) {
            buttons.push(self.text_button(
                p,
                part(p, "retry_reset"),
                "Try again",
                true,
                Box::new(actions::RetryReset),
            ));
        }
        if takes(stage, UserMove::Cancel) {
            buttons.push(self.text_button(
                p,
                part(p, "cancel_reset"),
                "Cancel the reset",
                false,
                Box::new(actions::CancelReset),
            ));
        }
        if offered {
            buttons.push(self.reset_button(p, "Reset the identity"));
        }
        self.reset_box(p, "reset", role, text.to_owned())
            .when(reset.alarming(), |d| {
                d.border_color(t.mark(Mark::Careful, t.surface))
            })
            .child(text)
            .when_some(page, |d, page| {
                d.child(self.render_approval(p, page, account, cx))
            })
            .when_some(reset.password.as_ref(), |d, field| {
                d.child(self.add_field("Password", "ResetPassword", field))
            })
            .when(!buttons.is_empty(), |d| {
                d.child(
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .gap(scaled(8.))
                        .children(buttons),
                )
            })
            .into_any_element()
    }

    /// The server's approval page: its whole address, as text with no role
    /// or label, and what the core lets the account do with it.
    fn render_approval(&self, p: u64, page: &str, account: usize, cx: &App) -> AnyElement {
        let t = &self.tokens;
        let answer = self.approval_action(page, account, cx);
        let (opens, warns) = match answer {
            LinkAction::Confirm { bypasses_proxy } => (true, bypasses_proxy),
            _ => (false, false),
        };
        // As in a message: an address of a kind that is never opened is not
        // offered for copying either.
        let never = answer == LinkAction::Refuse;
        div()
            .flex()
            .flex_col()
            .gap(scaled(8.))
            .child(
                div()
                    .font_family(fonts::code())
                    .text_size(scaled(12.))
                    .child(page.to_owned()),
            )
            .when(warns, |d| {
                d.child(
                    div()
                        .text_color(t.mark(Mark::Careful, t.surface))
                        .child("The browser does not use this account's proxy."),
                )
            })
            .when(!opens, |d| {
                d.child(
                    div()
                        .text_color(t.text_muted)
                        .child(if never {
                            "This is no address of a web page, so Kyubi does not open it. Cancel the reset."
                        } else {
                            "Kyubi does not open pages for this account. Copy the link into a browser you trust with it, such as Tor Browser."
                        }),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(scaled(8.))
                    .when(opens, |d| {
                        d.child(self.text_button(
                            p,
                            part(p, "open_approval"),
                            "Open in the browser",
                            false,
                            Box::new(actions::OpenApproval),
                        ))
                    })
                    .when(!never, |d| {
                        d.child(self.text_button(
                            p,
                            part(p, "copy_approval"),
                            "Copy the link",
                            false,
                            Box::new(actions::CopyApproval),
                        ))
                    }),
            )
            .into_any_element()
    }
}

/// The masked field a reset's password is typed into. It publishes no
/// value.
fn password_field(
    panel: u64,
    window: &mut Window,
    cx: &mut Context<'_, Workspace>,
) -> Entity<InputState> {
    cx.new(|cx| {
        let mut state = InputState::new(window, cx).masked(true);
        state.set_accessibility(
            InputAccessibility::new(Some(Role::TextInput))
                .with_label(Some("The account's password".into()))
                .with_accessibility_id(Some(part(panel, "reset_password").into()))
                .with_value_exposed(false),
        );
        state
    })
}

/// The reset in the panel's view model.
#[derive(Debug, PartialEq, Eq)]
pub struct ResetSnap {
    /// What the panel asks: `reset` or `new_recovery_key`.
    pub question: Option<&'static str>,
    /// The ways the reset's question names that lose nothing: `device`,
    /// `recovery_key`.
    pub safer: Vec<&'static str>,
    /// Where the reset stands: `idle`, `asking`, `password`, `approval`,
    /// `checking_password`, `checking_approval`, `signing`,
    /// `deleting_backup`, `setting_up_recovery` or `stopped`.
    pub stage: &'static str,
    /// What was last said beside the stage: `wrong_password`,
    /// `not_approved`, `finished`, `cancelled`, `wants_other` or `failed`.
    pub said: Option<&'static str>,
    /// Whether the panel shows a page to approve the reset on; never its
    /// address.
    pub approval: bool,
    /// The moves the core takes now: `password`, `approved`, `cancel`,
    /// `retry`.
    pub offers: Vec<&'static str>,
}

impl ResetUi {
    pub(super) fn snap(&self) -> ResetSnap {
        let stage = self.stage();
        let (question, safer) = match self.question {
            None => (None, Vec::new()),
            Some(Question::RenewKey) => (Some("new_recovery_key"), Vec::new()),
            Some(Question::Reset(ways)) => (
                Some("reset"),
                [(ways.device, "device"), (ways.key, "recovery_key")]
                    .into_iter()
                    .filter_map(|(there, name)| there.then_some(name))
                    .collect(),
            ),
        };
        ResetSnap {
            question,
            safer,
            stage: stage_name(stage),
            said: self.report.as_ref().and_then(|r| r.said).map(|s| match s {
                Said::WrongPassword => "wrong_password",
                Said::NotApproved => "not_approved",
                Said::Ended(Outcome::Finished) => "finished",
                Said::Ended(Outcome::Unchanged(Cause::Cancelled)) => "cancelled",
                Said::Ended(Outcome::Unchanged(Cause::WantsOther)) => "wants_other",
                Said::Ended(Outcome::Unchanged(Cause::Failed)) => "failed",
            }),
            approval: self.report.as_ref().is_some_and(|r| r.approval.is_some()),
            offers: [
                (UserMove::Password, "password"),
                (UserMove::Approved, "approved"),
                (UserMove::Cancel, "cancel"),
                (UserMove::Retry, "retry"),
            ]
            .into_iter()
            .filter_map(|(by_user, name)| takes(stage, by_user).then_some(name))
            .collect(),
        }
    }
}
