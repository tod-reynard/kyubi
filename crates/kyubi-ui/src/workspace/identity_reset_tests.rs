// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of the verification panel's identity reset and of a new
//! recovery key without one (`verification/reset.rs`), under GPUI's test
//! platform. A fake actor records what it is sent and the test plays the
//! actor's reports: the question names what a reset costs and sends nothing
//! before it is answered, the password leaves its field for the actor alone,
//! and a key that comes while no panel shows it is kept until one has.

use std::sync::{Arc, Mutex};

use gpui::{Entity, TestAppContext, VisualTestContext};
use kyubi_core::layout::{OpenKind, PanelId};
use kyubi_matrix::account::actor::{AccountEvent, AccountHandle, ActorGone, Command};
use kyubi_matrix::account::crypto::{
    DeviceStatus, FlowKey, RecoveryKey, RecoveryStatus, VerificationStep,
};
use kyubi_matrix::account::identity_reset::{
    Cause, Outcome, ResetMove, ResetReport, ResetStage, Said,
};
use kyubi_matrix::account::removal::KeyLossFacts;
use kyubi_matrix::account::rows::RoomKey;
use kyubi_matrix::storage::AcctId;

use super::verification::actions as verification;
use super::verification_tests::{open, panel};
use super::view_tests::{workspace, workspace_of};
use super::{PanelKind, Workspace};

/// The recovery key the fake actor gives out.
const KEY: &str = "EsTbFakeRecoveryKeyText";
/// The account's password, in the tests.
const PASSWORD: &str = "a password that is not one";
/// The server's approval page.
const PAGE: &str = "https://auth.example.org/reset?for=nobody";

type Seen = Arc<Mutex<Vec<String>>>;

/// An actor that takes every move of a reset and says nothing of it.
struct Resetting {
    acct: AcctId,
    seen: Seen,
}

impl AccountHandle for Resetting {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        let name = match command {
            Command::ResetIdentity { by_user, done } => {
                let _answered = done.send(Ok(()));
                match by_user {
                    ResetMove::Confirm => "confirm",
                    ResetMove::Password(_) => "password",
                    ResetMove::Approved => "approved",
                    ResetMove::Cancel => "cancel",
                    ResetMove::Retry => "retry",
                }
                .to_owned()
                    + by_user.password_text().unwrap_or_default()
            }
            Command::RenewRecoveryKey { done } => {
                let _answered = done.send(Ok(RecoveryKey::from_text(KEY.to_owned())));
                "renew".to_owned()
            }
            Command::ReadKeyLoss { done } => {
                let _answered = done.send(KeyLossFacts {
                    last_device: Some(true),
                    recovery_set_up: Some(true),
                    only_here: false,
                });
                return Ok(());
            }
            _ => return Ok(()),
        };
        if let Ok(mut seen) = self.seen.lock() {
            seen.push(name);
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

fn start(cx: &mut TestAppContext) -> (Seen, Entity<Workspace>, &mut VisualTestContext) {
    let seen = Seen::default();
    let handle: Arc<dyn AccountHandle> = Arc::new(Resetting {
        acct: AcctId::new_random(),
        seen: Arc::clone(&seen),
    });
    let (workspace, cx) = workspace(cx, handle);
    (seen, workspace, cx)
}

fn seen(seen: &Seen) -> Vec<String> {
    seen.lock().map_or_else(|_| Vec::new(), |s| s.clone())
}

/// Sends an event of account 1's actor.
fn tell(workspace: &Entity<Workspace>, cx: &mut VisualTestContext, event: AccountEvent) {
    workspace.update(cx, |ws, cx| ws.verification_event(0, event, cx));
    cx.run_until_parked();
}

/// Says where account 1's reset stands.
fn stand(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    stage: ResetStage,
    said: Option<Said>,
) {
    let approval = (stage == ResetStage::Approval).then(|| PAGE.to_owned());
    let report = ResetReport {
        stage,
        approval,
        said,
    };
    tell(workspace, cx, AccountEvent::IdentityReset(report));
}

/// `verification::ResetIdentity` asks first, naming the ways that lose
/// nothing by what is known of the account (IR-11), and `CancelQuestion`
/// sends nothing. `enter` alone answers nothing; `ctrl-enter` confirms, and
/// the actor is sent the one move.
#[gpui::test]
fn a_reset_is_asked_about_before_anything_is_sent(cx: &mut TestAppContext) {
    let (sent, workspace, cx) = start(cx);
    open(&workspace, cx);
    let unverified = AccountEvent::Device(DeviceStatus::Unverified);
    tell(&workspace, cx, unverified);
    let enabled = AccountEvent::Recovery(RecoveryStatus::Enabled);
    tell(&workspace, cx, enabled);

    cx.dispatch_action(verification::ResetIdentity);
    cx.run_until_parked();
    let reset = panel(&workspace, cx).reset;
    assert_eq!(reset.question, Some("reset"));
    // The account said that this is its last device, and that it has a
    // recovery key.
    assert_eq!(reset.safer, ["recovery_key"]);
    cx.dispatch_action(verification::CancelQuestion);
    cx.run_until_parked();
    assert_eq!(panel(&workspace, cx).reset.question, None);
    assert_eq!(seen(&sent), [] as [&str; 0]);

    cx.simulate_keystrokes("shift-i");
    cx.run_until_parked();
    assert_eq!(panel(&workspace, cx).reset.question, Some("reset"));
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(panel(&workspace, cx).reset.question, Some("reset"));
    assert_eq!(seen(&sent), [] as [&str; 0]);
    cx.simulate_keystrokes("ctrl-enter");
    cx.run_until_parked();
    assert_eq!(panel(&workspace, cx).reset.question, None);
    assert_eq!(seen(&sent), ["confirm"]);
}

/// The password goes from its field to the actor, which `enter` sends, and
/// into no snapshot; the field is empty afterwards and closes once the
/// server no longer waits for it. A wrong one is said, and asked for again.
/// `escape` in the field cancels the reset.
#[gpui::test]
fn the_password_reaches_the_actor_alone(cx: &mut TestAppContext) {
    let (sent, workspace, cx) = start(cx);
    open(&workspace, cx);
    stand(&workspace, cx, ResetStage::Password, None);
    let reset = panel(&workspace, cx).reset;
    assert_eq!(reset.stage, "password");
    assert_eq!(reset.offers, ["password", "cancel"]);

    // The field took the focus, from its own panel.
    cx.simulate_input(PASSWORD);
    let snap = panel(&workspace, cx);
    assert!(!format!("{snap:?}").contains(PASSWORD));
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(seen(&sent), [format!("password{PASSWORD}")]);
    let left = cx.update(|_, cx| {
        let field = workspace.read(cx).reset_password(0);
        field.map(|f| f.read(cx).value().to_string())
    });
    assert_eq!(left.as_deref(), Some(""));

    stand(
        &workspace,
        cx,
        ResetStage::CheckingPassword { cancelled: false },
        None,
    );
    assert!(cx.update(|_, cx| workspace.read(cx).reset_password(0).is_none()));
    let wrong = Some(Said::WrongPassword);
    stand(&workspace, cx, ResetStage::Password, wrong);
    assert_eq!(panel(&workspace, cx).reset.said, Some("wrong_password"));
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(seen(&sent).last().map(String::as_str), Some("cancel"));
}

/// The server's approval page is offered to open and copy, its address in
/// no snapshot; `enter` says it is approved, and after a failed step
/// `enter` tries it again. The end is said.
#[gpui::test]
fn the_approval_page_and_a_stopped_reset_take_their_moves(cx: &mut TestAppContext) {
    let (sent, workspace, cx) = start(cx);
    open(&workspace, cx);
    stand(&workspace, cx, ResetStage::Approval, None);
    let snap = panel(&workspace, cx);
    assert!(snap.reset.approval);
    assert_eq!(snap.reset.offers, ["approved", "cancel"]);
    assert!(!format!("{snap:?}").contains("example.org"));
    cx.dispatch_action(verification::CopyApproval);
    cx.run_until_parked();
    let copied = cx.read_from_clipboard().and_then(|c| c.text());
    assert_eq!(copied.as_deref(), Some(PAGE));
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(seen(&sent), ["approved"]);

    let stopped = ResetStage::Stopped {
        at: kyubi_core::identity_reset::ResetStep::DeleteBackup,
    };
    stand(&workspace, cx, stopped, None);
    assert_eq!(panel(&workspace, cx).reset.offers, ["retry"]);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(seen(&sent), ["approved", "retry"]);

    let ended = Some(Said::Ended(Outcome::Finished));
    stand(&workspace, cx, ResetStage::Idle, ended);
    let reset = panel(&workspace, cx).reset;
    assert_eq!((reset.stage, reset.said), ("idle", Some("finished")));
    assert_eq!(reset.offers, [] as [&str; 0]);
}

/// A new recovery key is offered only where there is one to replace, asked
/// about first, and shown once like the first.
#[gpui::test]
fn a_new_recovery_key_is_asked_about_and_shown_once(cx: &mut TestAppContext) {
    let (sent, workspace, cx) = start(cx);
    open(&workspace, cx);
    cx.dispatch_action(verification::RenewRecoveryKey);
    cx.run_until_parked();
    assert_eq!(panel(&workspace, cx).reset.question, None);

    let enabled = AccountEvent::Recovery(RecoveryStatus::Enabled);
    tell(&workspace, cx, enabled);
    cx.dispatch_action(verification::RenewRecoveryKey);
    cx.run_until_parked();
    let asked = panel(&workspace, cx).reset.question;
    assert_eq!(asked, Some("new_recovery_key"));
    assert_eq!(seen(&sent), [] as [&str; 0]);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(seen(&sent), ["renew"]);
    let snap = panel(&workspace, cx);
    assert!(snap.recovery_key_shown);
    assert!(!format!("{snap:?}").contains(KEY));
    cx.dispatch_action(verification::DismissRecoveryKey);
    cx.run_until_parked();
    assert!(!panel(&workspace, cx).recovery_key_shown);
}

/// A recovery key that comes while no panel of its account is open is kept
/// until one has shown it, since nothing can show it again; closing that
/// panel then drops it.
#[gpui::test]
fn a_recovery_key_that_comes_late_waits_for_its_panel(cx: &mut TestAppContext) {
    let (_sent, workspace, cx) = start(cx);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    let key = RecoveryKey::from_text(KEY.to_owned());
    tell(&workspace, cx, AccountEvent::NewRecoveryKey(key));
    let notice = cx.update(|_, cx| workspace.read(cx).notice.clone());
    assert!(notice.is_some_and(|n| n.contains("recovery key") && !n.contains(KEY)));

    open(&workspace, cx);
    assert!(panel(&workspace, cx).recovery_key_shown);
    cx.dispatch_action(crate::actions::Close);
    cx.run_until_parked();
    open(&workspace, cx);
    assert!(!panel(&workspace, cx).recovery_key_shown);
}

/// How many verification panels are open, on screen or not.
fn open_panels(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<PanelId> {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        let panels = ws.layout.panels().into_iter();
        panels
            .filter(|p| matches!(ws.panel_kind(*p), PanelKind::Verification(_)))
            .collect()
    })
}

/// Opens a room, and account 1's verification panel as a tab behind it, by
/// an arriving request.
fn panel_behind_a_room(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) {
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    let request = AccountEvent::Verification {
        flow: FlowKey(3),
        step: VerificationStep::Requested { own_user: true },
    };
    tell(workspace, cx, request);
    assert_eq!(open_panels(workspace, cx).len(), 1);
}

/// Closes the verification panel that is a tab behind another.
fn close_behind(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) {
    let behind = open_panels(workspace, cx);
    workspace.update_in(cx, |ws, window, cx| {
        for panel in behind {
            ws.close_panel(panel.raw(), window, cx);
        }
    });
    cx.run_until_parked();
    assert_eq!(open_panels(workspace, cx), []);
}

/// A panel that is a tab behind another has shown nobody its key: the
/// notice and the banner say that one waits, and closing the tab keeps it.
#[gpui::test]
fn a_tab_behind_another_has_not_shown_the_key(cx: &mut TestAppContext) {
    let (_sent, workspace, cx) = start(cx);
    panel_behind_a_room(&workspace, cx);
    let key = RecoveryKey::from_text(KEY.to_owned());
    tell(&workspace, cx, AccountEvent::NewRecoveryKey(key));
    let (notice, banner) = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        (ws.notice.clone(), ws.verify_banner())
    });
    assert!(notice.is_some_and(|n| n.contains("recovery key") && !n.contains(KEY)));
    assert_eq!(banner, Some(("A new recovery key is waiting", "Show it")));

    close_behind(&workspace, cx);
    open(&workspace, cx);
    assert!(panel(&workspace, cx).recovery_key_shown);
    cx.dispatch_action(crate::actions::Close);
    cx.run_until_parked();
    open(&workspace, cx);
    assert!(!panel(&workspace, cx).recovery_key_shown);
}

/// A key that came while no panel was open is not dropped by a request that
/// opens the panel behind a room, nor by closing that tab.
#[gpui::test]
fn a_waiting_key_outlives_a_panel_opened_behind(cx: &mut TestAppContext) {
    let (_sent, workspace, cx) = start(cx);
    let key = RecoveryKey::from_text(KEY.to_owned());
    tell(&workspace, cx, AccountEvent::NewRecoveryKey(key));
    panel_behind_a_room(&workspace, cx);
    close_behind(&workspace, cx);
    open(&workspace, cx);
    assert!(panel(&workspace, cx).recovery_key_shown);
}

/// A panel closed while a reset has nothing to say yet forgets nothing that
/// comes later: opened again, it asks for the password. An end is said until
/// a panel on screen has said it.
#[gpui::test]
fn a_panel_closed_during_a_reset_shows_it_when_opened_again(cx: &mut TestAppContext) {
    let (sent, workspace, cx) = start(cx);
    open(&workspace, cx);
    let old = Some(Said::Ended(Outcome::Unchanged(Cause::Cancelled)));
    stand(&workspace, cx, ResetStage::Idle, old);
    cx.dispatch_action(verification::ResetIdentity);
    cx.run_until_parked();
    cx.simulate_keystrokes("ctrl-enter");
    cx.run_until_parked();
    assert_eq!(seen(&sent), ["confirm"]);
    cx.dispatch_action(crate::actions::Close);
    cx.run_until_parked();
    assert_eq!(open_panels(&workspace, cx), []);

    stand(&workspace, cx, ResetStage::Password, None);
    open(&workspace, cx);
    assert_eq!(panel(&workspace, cx).reset.stage, "password");
    cx.dispatch_action(crate::actions::Close);
    cx.run_until_parked();

    stand(&workspace, cx, ResetStage::Idle, old);
    open(&workspace, cx);
    assert_eq!(panel(&workspace, cx).reset.said, Some("cancelled"));
    cx.dispatch_action(crate::actions::Close);
    cx.run_until_parked();
    open(&workspace, cx);
    assert_eq!(panel(&workspace, cx).reset.said, None);
}

/// An approval address of a kind that is never opened, as in a message, is
/// neither opened nor copied.
#[gpui::test]
fn an_approval_address_that_is_no_web_page_is_refused(cx: &mut TestAppContext) {
    let (_sent, workspace, cx) = start(cx);
    open(&workspace, cx);
    let report = ResetReport {
        stage: ResetStage::Approval,
        approval: Some("file:///etc/hosts".to_owned()),
        said: None,
    };
    tell(&workspace, cx, AccountEvent::IdentityReset(report));
    let tries: [Box<dyn gpui::Action>; 2] = [
        Box::new(verification::CopyApproval),
        Box::new(verification::OpenApproval),
    ];
    for action in tries {
        cx.update(|window, cx| window.dispatch_action(action, cx));
        cx.run_until_parked();
        let status = cx.update(|_, cx| workspace.read(cx).status.as_ref().map(ToString::to_string));
        assert!(status.is_some_and(|s| s.starts_with("Refused")));
        assert!(cx.read_from_clipboard().and_then(|c| c.text()).is_none());
    }
}

/// With two accounts in a reset, a move and a password go to the account
/// whose panel has the focus, and never to the other (D11).
#[gpui::test]
fn a_password_goes_to_the_focused_panels_account_alone(cx: &mut TestAppContext) {
    let seens = [Seen::default(), Seen::default()];
    let handles = seens.iter().map(|seen| -> Arc<dyn AccountHandle> {
        Arc::new(Resetting {
            acct: AcctId::new_random(),
            seen: Arc::clone(seen),
        })
    });
    let (workspace, cx) = workspace_of(cx, handles.collect());
    for account in [0, 1] {
        workspace.update(cx, |ws, cx| {
            let report = ResetReport {
                stage: ResetStage::Password,
                approval: None,
                said: None,
            };
            ws.verification_event(account, AccountEvent::IdentityReset(report), cx);
        });
    }
    cx.run_until_parked();
    for account in [1, 2] {
        cx.dispatch_action(verification::Open {
            account: Some(account),
        });
        cx.run_until_parked();
        assert_eq!(panel(&workspace, cx).account, account);
    }
    cx.simulate_input(PASSWORD);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(seen(&seens[0]), [] as [&str; 0]);
    assert_eq!(seen(&seens[1]), [format!("password{PASSWORD}")]);

    cx.dispatch_action(verification::Open { account: Some(1) });
    cx.run_until_parked();
    cx.dispatch_action(verification::CancelReset);
    cx.run_until_parked();
    assert_eq!(seen(&seens[0]), ["cancel"]);
    assert_eq!(seen(&seens[1]).len(), 1);
}
