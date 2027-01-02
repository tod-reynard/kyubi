// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the verification panel draws, and what leads to it
//! ([ui-and-keyboard.md, Verification panel](../../../../../docs/ui-and-keyboard.md#verification-panel)).
//!
//! The panel says in words whether the account's device is verified, how
//! recovery and the key backup stand, and what each verification waits
//! for. Beside each stands a button for every action that can be taken: a
//! verification's are the ones the core offers at its step
//! (`kyubi_core::key_verification::allowed`), and each button dispatches
//! the panel's named actions, so nothing here decides anything. The banner
//! in the navigator and the button in the account manager open the panel
//! for a device that is not verified.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    Action, AnyElement, InteractiveElement as _, IntoElement as _, ParentElement as _, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, div,
};
use kyubi_core::key_verification::{self, FlowAction};
use kyubi_core::layout::PanelId;
use kyubi_matrix::account::crypto::{
    BackupStatus, DeviceStatus, RecoveryKey, RecoveryStatus, VerificationStep,
};
use kyubi_matrix::account::identity_reset::RecoveryAct;

use super::{AccountCrypto, CryptoMark, FLOW_ACTIONS, FlowRow, VERIFICATION_VIEW, actions};
use crate::a11y::Pressable as _;
use crate::assets::{Icon, icon};
use crate::scroll::scrolled;
use crate::theme::{
    MARK, Mark, OUTLINE, RADIUS_CONTROL, fonts, line_colour, mark_icon, scaled, spaced, tinted,
};
use crate::workspace::Workspace;
use crate::workspace::navigator_view::tip;

/// How wide the panel's text runs.
const MEASURE: f32 = 520.;

/// What the panel says of this device.
const fn device_text(status: DeviceStatus) -> (&'static str, &'static str) {
    match status {
        DeviceStatus::Unknown => (
            "Not known yet whether this device is verified",
            "The account has not finished its first sync.",
        ),
        DeviceStatus::Verified => ("This device is verified", "It can send encrypted messages."),
        DeviceStatus::Unverified => (
            "This device is not verified",
            "Until it is, it cannot send encrypted messages, and encrypted messages from before \
             this login stay unreadable. Verify it with another device you are logged in on, or \
             with your recovery key.",
        ),
    }
}

/// What the panel says of recovery.
const fn recovery_text(status: RecoveryStatus) -> &'static str {
    match status {
        RecoveryStatus::Unknown => "Recovery: not known yet.",
        RecoveryStatus::Enabled => {
            "Recovery is set up: your recovery key verifies a new device and opens the backup of \
             your message keys."
        }
        RecoveryStatus::Disabled => {
            "Recovery is not set up: if you lose your devices, your encrypted messages are lost \
             with them."
        }
        RecoveryStatus::Incomplete => {
            "Recovery is set up, but this device does not hold all of the account's keys yet."
        }
    }
}

/// What the panel says of the key backup.
const fn backup_text(status: BackupStatus) -> &'static str {
    match status {
        BackupStatus::Unknown => "Key backup: not in use on this device.",
        BackupStatus::Creating => "Key backup: being created.",
        BackupStatus::Enabling => "Key backup: being turned on.",
        BackupStatus::Resuming => "Key backup: resuming.",
        BackupStatus::Enabled => "Key backup: on.",
        BackupStatus::Downloading => "Key backup: loading the keys of earlier messages.",
        BackupStatus::Disabling => "Key backup: being turned off.",
    }
}

/// What a flow's button for `action` says at its step.
fn button_text(action: FlowAction, step: Option<&VerificationStep>) -> &'static str {
    match (action, step) {
        (FlowAction::Accept, _) => "Accept",
        (FlowAction::StartSas | FlowAction::AcceptSas, _) => "Compare emoji",
        (FlowAction::Confirm, _) => "They match",
        (FlowAction::Cancel, Some(VerificationStep::Emoji(_))) => "They don't match",
        (FlowAction::Cancel, Some(VerificationStep::Requested { .. })) => "Decline",
        (FlowAction::Cancel, _) => "Cancel",
    }
}

/// The panel's action for one of the core's.
fn action_of(action: FlowAction) -> Box<dyn Action> {
    match action {
        FlowAction::Accept => Box::new(actions::Accept),
        FlowAction::StartSas => Box::new(actions::StartSas),
        FlowAction::AcceptSas => Box::new(actions::AcceptSas),
        FlowAction::Confirm => Box::new(actions::Confirm),
        FlowAction::Cancel => Box::new(actions::Cancel),
    }
}

impl FlowRow {
    /// What the flow says to the user: what it waits for, or how it ended.
    fn describe(&self) -> &'static str {
        let own = self.own_user == Some(true);
        match &self.step {
            None if own => {
                "Waiting for another of your devices: open it and accept the verification request."
            }
            None => "Waiting for the member to accept the request.",
            Some(VerificationStep::Requested { .. }) if own => {
                "Another of your devices asks to verify this one."
            }
            Some(VerificationStep::Requested { .. }) => "Another user asks to verify you.",
            Some(VerificationStep::Ready) => "The request was accepted. Compare emoji to go on.",
            Some(VerificationStep::SasCreated) => {
                "Waiting for the other device to begin comparing emoji."
            }
            Some(VerificationStep::SasStarted) => "The other device began comparing emoji.",
            Some(VerificationStep::SasAccepted) => "Exchanging keys with the other device.",
            Some(VerificationStep::Emoji(emoji)) if emoji.is_empty() => {
                "The other device cannot compare emoji. Cancel, and try another device."
            }
            Some(VerificationStep::Emoji(_)) => {
                "Does the other device show the same emoji, in the same order?"
            }
            Some(VerificationStep::Confirmed) => {
                "Confirmed here. Waiting for the other device to confirm too."
            }
            Some(VerificationStep::SasDone {
                other_device_verified: true,
            }) => "Verified.",
            Some(VerificationStep::SasDone { .. }) => "Finished, but not verified.",
            Some(VerificationStep::Done) => "Finished.",
            Some(VerificationStep::Cancelled { by_us: true }) => "Cancelled here.",
            Some(VerificationStep::Cancelled { .. }) => "Cancelled by the other device.",
        }
    }

    /// Whether the flow can still move: the core offers to cancel it
    /// (KV-1).
    pub(super) fn live(&self) -> bool {
        key_verification::allowed(self.flow_step()).has(FlowAction::Cancel)
    }
}

/// The `accessibility_id` of a part of verification panel `p`.
pub(super) fn part(p: u64, name: &str) -> String {
    format!("kyubi.panel.{VERIFICATION_VIEW}.{p}.{name}")
}

impl Workspace {
    /// The encryption states account `account`'s marker shows beside it
    /// (accounts-and-crypto.md, Cross-signing bootstrap; Recovery and key
    /// backup): one shield, whose tooltip says "unverified device",
    /// "recovery not set up" or "recovery incomplete"; none when no state
    /// has a mark. A timeline's header and its composer draw it, as `id`;
    /// the rail has its own.
    pub(in crate::workspace) fn crypto_marks(
        &self,
        account: usize,
        id: String,
    ) -> Option<gpui::Stateful<gpui::Div>> {
        let marks = self.verification.marks(account);
        (!marks.is_empty()).then(|| {
            let words: Vec<&str> = marks.into_iter().map(CryptoMark::text).collect();
            div()
                .id(SharedString::from(id))
                .flex_none()
                .tooltip(tip(format!("This account: {}", words.join(", "))))
                .child(mark_icon(
                    &self.tokens,
                    Icon::ShieldWarning,
                    15.,
                    Mark::Careful,
                    &self.tokens.grounds(),
                ))
        })
    }

    /// Draws a verification panel: how the account's device stands and
    /// what verifies it, the account's verifications, and recovery.
    pub(in crate::workspace) fn render_verification(
        &self,
        panel: PanelId,
        account: usize,
        cx: &gpui::App,
    ) -> AnyElement {
        let t = &self.tokens;
        let p = panel.raw();
        let Some(model) = self.accounts.get(account) else {
            return div().into_any_element();
        };
        let fresh = AccountCrypto::default();
        let state = self.verification.accounts.get(&account).unwrap_or(&fresh);
        let trouble = state.trouble.clone().map(|text| {
            div()
                .id(SharedString::from(format!("verification-{p}-trouble")))
                .role(Role::Alert)
                .aria_label(text.clone())
                .accessibility_id(part(p, "trouble"))
                .text_color(t.mark(Mark::Careful, t.surface))
                .child(text)
        });
        let body = div()
            .id(SharedString::from(format!("verification-{p}")))
            .child(
                div()
                    .max_w(scaled(MEASURE))
                    .flex()
                    .flex_col()
                    .gap(scaled(18.))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(scaled(8.))
                            .text_color(t.text_muted)
                            .child(
                                self.account_face(account, 20.)
                                    .debug_selector(|| format!("verification-{p}-avatar")),
                            )
                            .child(div().child(crate::workspace::id_draw::name_or_id(
                                model.drawn_name(),
                                model.drawn_id().is_some(),
                            ))),
                    )
                    .children(state.replaced.map(|_| self.render_replaced(p, account)))
                    .child(self.render_device(p, state))
                    .children(self.render_reset(p, account, state, cx))
                    .children(trouble)
                    .when(!state.flows.is_empty(), |d| {
                        d.child(self.render_flows(p, state))
                    })
                    .child(self.render_recovery(p, state))
                    .child(self.render_key_file(p, account, state.key_file.as_ref())),
            );
        scrolled(
            format!("verification-{p}-scroll"),
            div().size_full().min_h_0(),
            body,
        )
        .past_inset()
        .into_any_element()
    }

    /// That the account's own identity was replaced (D872), and what to do
    /// if it was not the user.
    fn render_replaced(&self, p: u64, account: usize) -> AnyElement {
        const HEADING: &str = "This account's identity was replaced";
        const BODY: &str = "Its cryptographic identity is a new one, which this device does not \
                            have. If you reset it on another device or in another app, verify \
                            this device below. If you did not, somebody else may have access to \
                            the account: look through its devices, sign out those you do not \
                            know and change the password.";
        let t = &self.tokens;
        let broken = t.mark(Mark::Broken, t.surface);
        div()
            .p(scaled(11.))
            .rounded(RADIUS_CONTROL)
            .border(OUTLINE)
            .border_color(broken)
            .flex()
            .flex_col()
            .gap(scaled(8.))
            .child(
                div()
                    .id(SharedString::from(format!("verification-{p}-replaced")))
                    .role(Role::Alert)
                    .aria_label(format!("{HEADING}. {BODY}"))
                    .accessibility_id(part(p, "replaced"))
                    .flex()
                    .flex_col()
                    .gap(scaled(5.))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(scaled(8.))
                            .text_size(scaled(16.))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(icon(Icon::ShieldWarning, 17.).text_color(broken))
                            .child(HEADING),
                    )
                    .child(div().text_color(t.text_muted).child(BODY)),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(scaled(8.))
                    .child(self.text_button(
                        p,
                        part(p, "replaced.devices"),
                        "Look at its devices",
                        true,
                        Box::new(crate::workspace::account_page::actions::Devices {
                            account: Some(account + 1),
                            device: None,
                        }),
                    ))
                    .child(self.text_button(
                        p,
                        part(p, "replaced.note"),
                        "It was me",
                        false,
                        Box::new(actions::NoteIdentity),
                    )),
            )
            .into_any_element()
    }

    /// Whether this device is verified, and the ways to verify it.
    fn render_device(&self, p: u64, state: &AccountCrypto) -> AnyElement {
        let t = &self.tokens;
        let (heading, body) = device_text(state.device);
        let may_verify =
            state.device == DeviceStatus::Unverified && state.may(RecoveryAct::VerifyDevice);
        let (which, colour) = match state.device {
            DeviceStatus::Unknown => (Icon::ShieldWarning, t.text_muted),
            DeviceStatus::Verified => (Icon::ShieldCheck, t.mark(Mark::Safe, t.surface)),
            DeviceStatus::Unverified => (Icon::ShieldWarning, t.mark(Mark::Careful, t.surface)),
        };
        // One verification between the account's devices at a time, whoever
        // asked: while one goes on, its row has the buttons, and the actor
        // refuses another.
        let asked = state.asking
            || state
                .flows
                .iter()
                .any(|f| f.own_user == Some(true) && f.live());
        div()
            .flex()
            .flex_col()
            .gap(scaled(8.))
            .child(
                div()
                    .id(SharedString::from(format!("verification-{p}-state")))
                    .role(Role::Status)
                    .aria_label(format!("{heading}. {body}"))
                    .accessibility_id(part(p, "state"))
                    .flex()
                    .flex_col()
                    .gap(scaled(5.))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(scaled(8.))
                            .text_size(scaled(16.))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(icon(which, 17.).text_color(colour))
                            .child(heading),
                    )
                    .child(div().text_color(t.text_muted).child(body)),
            )
            .when(may_verify && state.entry.is_none(), |d| {
                d.child(
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .gap(scaled(8.))
                        .when(!asked, |d| {
                            d.child(self.text_button(
                                p,
                                part(p, "verify_device"),
                                "Verify with another device",
                                true,
                                Box::new(actions::VerifyDevice),
                            ))
                        })
                        .child(self.text_button(
                            p,
                            part(p, "enter_recovery_key"),
                            "Enter the recovery key",
                            false,
                            Box::new(actions::EnterRecoveryKey),
                        )),
                )
            })
            .when_some(state.entry.as_ref(), |d, input| {
                d.child(
                    div()
                        .id(SharedString::from(format!("verification-{p}-entry")))
                        .role(Role::Dialog)
                        .aria_label("Enter the recovery key")
                        .accessibility_id(part(p, "recovery_entry_dialog"))
                        .flex()
                        .flex_col()
                        .gap(scaled(8.))
                        .child(self.add_field("Recovery key", "RecoveryEntry", input))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .gap(scaled(8.))
                                .child(self.text_button(
                                    p,
                                    part(p, "submit_recovery_key"),
                                    "Verify",
                                    true,
                                    Box::new(actions::SubmitRecoveryKey),
                                ))
                                .child(self.text_button(
                                    p,
                                    part(p, "cancel_recovery_key"),
                                    "Cancel",
                                    false,
                                    Box::new(actions::CancelRecoveryKey),
                                )),
                        ),
                )
            })
            .into_any_element()
    }

    /// The account's verifications, each with what it waits for, its emoji
    /// and its buttons.
    fn render_flows(&self, p: u64, state: &AccountCrypto) -> AnyElement {
        let t = &self.tokens;
        let count = state.flows.len();
        div()
            .id(SharedString::from(format!("verification-{p}-flows")))
            .role(Role::List)
            .aria_label("Verifications")
            .accessibility_id(part(p, "flows"))
            .flex()
            .flex_col()
            .gap(scaled(8.))
            .children(state.flows.iter().enumerate().map(|(i, row)| {
                let selected = state.selected == Some(row.key);
                let select = actions::Select { flow: row.key.0 };
                let k = row.key.0;
                div()
                    .id(SharedString::from(format!("verification-{p}-{k}")))
                    .role(Role::ListItem)
                    .aria_label(row.describe())
                    .keys_on(selected)
                    .aria_position_in_set(i + 1)
                    .aria_size_of_set(count)
                    .selectable(part(p, &format!("flow.{k}")), Some(p), Box::new(select))
                    .flex()
                    .flex_col()
                    .gap(scaled(10.))
                    .px(scaled(12.))
                    .py(spaced(10.))
                    .rounded(RADIUS_CONTROL)
                    .border(MARK)
                    .border_color(if selected {
                        t.link
                    } else {
                        line_colour(t.divider)
                    })
                    .when(row.live(), |d| d.bg(t.surface_raised))
                    .when(!row.live(), |d| d.text_color(t.text_muted))
                    .child(row.describe())
                    .when(!row.emoji().is_empty(), |d| {
                        d.child(self.render_emoji(p, row))
                    })
                    .when(row.live(), |d| d.child(self.render_flow_buttons(p, row)))
            }))
            .into_any_element()
    }

    /// The emoji of a comparison, each over its name.
    fn render_emoji(&self, p: u64, row: &FlowRow) -> AnyElement {
        let t = &self.tokens;
        let k = row.key.0;
        div()
            .id(SharedString::from(format!("verification-{p}-{k}-emoji")))
            .role(Role::List)
            .aria_label("Emoji to compare")
            .accessibility_id(part(p, &format!("flow.{k}.emoji")))
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(scaled(14.))
            .children(row.emoji().iter().enumerate().map(|(i, e)| {
                div()
                    .id(SharedString::from(format!(
                        "verification-{p}-{k}-emoji-{i}"
                    )))
                    .role(Role::ListItem)
                    .aria_label(format!("{} {}", e.symbol, e.description))
                    .accessibility_id(part(p, &format!("flow.{k}.emoji.{i}")))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(scaled(3.))
                    .child(div().text_size(scaled(28.)).child(e.symbol.clone()))
                    .child(
                        div()
                            .text_size(scaled(11.5))
                            .text_color(t.text_muted)
                            .child(e.description.clone()),
                    )
            }))
            .into_any_element()
    }

    /// A button for each action the core offers at the flow's step (KV-1).
    /// It selects the flow first, so it acts on the one it stands in.
    fn render_flow_buttons(&self, p: u64, row: &FlowRow) -> AnyElement {
        let k = row.key.0;
        let set = key_verification::allowed(row.flow_step());
        let offered = FLOW_ACTIONS.iter().filter(|(action, _)| set.has(*action));
        div()
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(scaled(8.))
            .children(offered.map(|(action, name)| {
                self.text_button_for(
                    p,
                    part(p, &format!("flow.{k}.{name}")),
                    button_text(*action, row.step.as_ref()),
                    *action != FlowAction::Cancel,
                    vec![Box::new(actions::Select { flow: k }), action_of(*action)],
                )
            }))
            .into_any_element()
    }

    /// Recovery and the key backup, with the recovery key while it is
    /// shown.
    fn render_recovery(&self, p: u64, state: &AccountCrypto) -> AnyElement {
        let t = &self.tokens;
        let may_set_up =
            state.recovery == RecoveryStatus::Disabled && state.may(RecoveryAct::SetUp);
        let text = format!(
            "{} {}",
            recovery_text(state.recovery),
            backup_text(state.backup)
        );
        div()
            .flex()
            .flex_col()
            .gap(scaled(8.))
            .child(
                div()
                    .id(SharedString::from(format!("verification-{p}-recovery")))
                    .role(Role::Status)
                    .aria_label(text.clone())
                    .accessibility_id(part(p, "recovery"))
                    .text_color(t.text_muted)
                    .child(text),
            )
            // The key is shown once; until it is saved nothing else of
            // recovery is offered.
            .map(|d| match &state.key {
                Some(key) => d.child(self.render_recovery_key(p, key)),
                None if state.may(RecoveryAct::NewKey) && state.reset.question.is_none() => d
                    .child(div().flex().flex_row().child(self.text_button(
                        p,
                        part(p, "renew_recovery_key"),
                        "Make a new recovery key",
                        false,
                        Box::new(actions::RenewRecoveryKey),
                    ))),
                None => d.when(may_set_up, |d| {
                    d.child(div().flex().flex_row().child(self.text_button(
                        p,
                        part(p, "set_up_recovery"),
                        "Set up recovery",
                        false,
                        Box::new(actions::SetUpRecovery),
                    )))
                }),
            })
            .into_any_element()
    }

    /// The recovery key, the one time it is shown. The key is plain text,
    /// which has no accessibility node: the dialog's label is fixed and
    /// says nothing of it.
    fn render_recovery_key(&self, p: u64, key: &RecoveryKey) -> AnyElement {
        let t = &self.tokens;
        div()
            .id(SharedString::from(format!("verification-{p}-key")))
            .role(Role::Dialog)
            .aria_label("Your recovery key, shown once")
            .accessibility_id(part(p, "recovery_key"))
            .flex()
            .flex_col()
            .gap(scaled(10.))
            .px(scaled(12.))
            .py(spaced(10.))
            .rounded(RADIUS_CONTROL)
            .border(OUTLINE)
            .border_color(t.border)
            .bg(t.surface_raised)
            .child(
                "Your recovery key, shown once. Save it in a password manager or write it down: \
                 Kyubi keeps no copy.",
            )
            .child(
                div()
                    .font_family(fonts::code())
                    .child(key.expose().to_owned()),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap(scaled(8.))
                    .child(self.text_button(
                        p,
                        part(p, "copy_recovery_key"),
                        "Copy",
                        true,
                        Box::new(actions::CopyRecoveryKey),
                    ))
                    .child(self.text_button(
                        p,
                        part(p, "dismiss_recovery_key"),
                        "I saved it",
                        false,
                        Box::new(actions::DismissRecoveryKey),
                    )),
            )
            .into_any_element()
    }

    /// What the navigator's banner says for the browsed account while its
    /// verification panel is not on screen, and its button's word: a recovery key
    /// nobody has saved yet, an identity replaced elsewhere (D872), a verification request that
    /// waits, or a device that is not verified.
    pub(in crate::workspace) fn verify_banner(&self) -> Option<(&'static str, &'static str)> {
        let account = self.nav.account;
        if self.accounts.get(account).is_none_or(|a| a.removed)
            || self.verification_on_screen(account)
        {
            return None;
        }
        let state = self.verification.accounts.get(&account)?;
        // First: a key that is lost cannot be shown again.
        if state.key.is_some() {
            return Some(("A new recovery key is waiting", "Show it"));
        }
        if state.replaced.is_some() {
            return Some(("This account's identity was replaced", "Look at it"));
        }
        let asked = state
            .flows
            .iter()
            .any(|f| matches!(f.step, Some(VerificationStep::Requested { .. })));
        if asked {
            return Some(("A verification request is waiting", "Show it"));
        }
        (state.device == DeviceStatus::Unverified)
            .then_some(("This device is not verified", "Verify"))
    }

    /// The navigator's banner ([`Self::verify_banner`]), with a button that
    /// opens the browsed account's verification panel.
    pub(in crate::workspace) fn render_verify_banner(&self, p: u64) -> Option<AnyElement> {
        let t = &self.tokens;
        let (text, button) = self.verify_banner()?;
        let mark = if self.verification.replaced(self.nav.account).is_some() {
            Mark::Broken
        } else {
            Mark::Careful
        };
        let ground = tinted(t.surface, t.mark(mark, t.surface), 0.1);
        let colour = t.mark(mark, ground);
        Some(
            div()
                .id(SharedString::from(format!("navigator-verify-{p}")))
                .role(Role::Status)
                .aria_label(text)
                .accessibility_id(format!("kyubi.panel.navigator.{p}.verify_banner"))
                .flex_none()
                .mx(scaled(8.))
                .mt(scaled(8.))
                .px(scaled(9.))
                .py(spaced(8.))
                .flex()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(scaled(8.))
                .rounded(RADIUS_CONTROL)
                .border(OUTLINE)
                .border_color(t.faint(colour, 0.45))
                .bg(ground)
                .text_size(scaled(12.5))
                .child(icon(Icon::ShieldWarning, 14.).text_color(colour))
                .child(div().flex_1().min_w(scaled(90.)).child(text))
                .child(self.text_button(
                    p,
                    format!("kyubi.panel.navigator.{p}.verify"),
                    button,
                    true,
                    Box::new(actions::Open {
                        account: Some(self.nav.account + 1),
                    }),
                ))
                .into_any_element(),
        )
    }

    /// The button on account `account`'s row of account manager `p` that
    /// opens its verification panel, while its device is not verified.
    pub(in crate::workspace) fn render_verify_button(
        &self,
        p: u64,
        account: usize,
    ) -> Option<AnyElement> {
        let marks = self.verification.marks(account);
        marks.contains(&CryptoMark::UnverifiedDevice).then(|| {
            self.text_button(
                p,
                format!(
                    "kyubi.panel.account_manager.{p}.entry.{}.verify",
                    account + 1
                ),
                "Verify this device",
                false,
                Box::new(actions::Open {
                    account: Some(account + 1),
                }),
            )
        })
    }
}
