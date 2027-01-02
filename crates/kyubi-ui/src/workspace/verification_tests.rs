// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of the verification panel (`verification.rs`) under GPUI's
//! test platform, with a fake actor that records the commands it is sent:
//! a verification accepted and its emoji compared and confirmed through the
//! named actions and the snapshot, with the actions the core refuses
//! sending nothing; the recovery key shown once, copied only through the
//! secret clipboard and never into the snapshot; and the recovery-key
//! field sent as `Command::Recover`.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use gpui::{Entity, TestAppContext, VisualTestContext};
use kyubi_core::layout::OpenKind;
use kyubi_matrix::account::actor::{AccountEvent, AccountHandle, ActorGone, Command};
use kyubi_matrix::account::crypto::{
    CryptoError, DeviceStatus, FlowKey, RecoveryKey, SasEmoji, VerificationStep,
};
use kyubi_matrix::account::identities::IdentityCommand;
use kyubi_matrix::account::key_export::{KeyFileCommand, KeyFileError};
use kyubi_matrix::account::rows::RoomKey;
use kyubi_matrix::storage::AcctId;

use super::context_menu_tests::{click, drawn};
use super::verification::actions as verification;
use super::view_tests::{members_two, workspace};
use super::{PanelKind, Workspace};
use crate::secret_clipboard::{ClipboardError, SecretClipboard, SecretClipboardGlobal, SecretCopy};
use crate::snapshot::ModelSnap;
use crate::views::ViewKind;
use crate::workspace::VerificationSnap;

/// The recovery key the fake actor gives out, and the test types.
const KEY: &str = "EsTbFakeRecoveryKeyText";

/// The commands a fake actor was sent, by name.
type Seen = Arc<Mutex<Vec<&'static str>>>;

/// An actor that takes every verification and recovery command.
struct Verifying {
    acct: AcctId,
    seen: Seen,
    /// The users `RequestMemberVerification` named, by key.
    asked: Arc<Mutex<Vec<u64>>>,
    /// Whether the account has no other device to ask.
    alone: bool,
    /// The emoji each `ConfirmSas` said yes to, by number.
    agreed: Arc<Mutex<Vec<Vec<u8>>>>,
}

impl AccountHandle for Verifying {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        let (name, done) = match command {
            Command::AcceptVerification { done, .. } => ("accept", Some(done)),
            Command::StartSas { done, .. } => ("start_sas", Some(done)),
            Command::AcceptSas { done, .. } => ("accept_sas", Some(done)),
            Command::ConfirmSas { shown, done, .. } => {
                if let Ok(mut agreed) = self.agreed.lock() {
                    agreed.push(shown);
                }
                ("confirm", Some(done))
            }
            Command::CancelVerification { done, .. } => ("cancel", Some(done)),
            Command::Recover { done, .. } => ("recover", Some(done)),
            Command::RequestMemberVerification { user, done, .. } => {
                if let Ok(mut asked) = self.asked.lock() {
                    asked.push(user.0);
                }
                let _answered = done.send(Ok(FlowKey(9)));
                ("request_verification", None)
            }
            Command::Identities(IdentityCommand::NoteOwn { shown: 8, done }) => {
                ("note_own", Some(done))
            }
            Command::RequestOwnVerification { done } => {
                let answer = if self.alone {
                    Err(CryptoError::NoOtherDevice)
                } else {
                    Ok(FlowKey(9))
                };
                let _answered = done.send(answer);
                ("request_own_verification", None)
            }
            Command::EnableRecovery { done } => {
                let _answered = done.send(Ok(RecoveryKey::from_text(KEY.to_owned())));
                ("enable_recovery", None)
            }
            Command::KeyFile(KeyFileCommand::Save {
                room, path, done, ..
            }) => {
                assert_eq!(path, PathBuf::from("kept.txt"));
                let _answered = done.send(Ok(3));
                (if room.is_some() { "save_room" } else { "save" }, None)
            }
            Command::KeyFile(KeyFileCommand::Load { path, done, .. }) => {
                assert_eq!(path, PathBuf::from("kept.txt"));
                let _answered = done.send(Err(KeyFileError::WrongPassphrase));
                ("load", None)
            }
            _ => return Ok(()),
        };
        if let Ok(mut seen) = self.seen.lock() {
            seen.push(name);
        }
        if let Some(done) = done {
            let _answered = done.send(Ok(()));
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

/// A clipboard that keeps what it was given, in place of the platform's.
#[derive(Default)]
struct FakeClipboard {
    copies: RefCell<Vec<String>>,
    clears: RefCell<usize>,
}

impl SecretClipboard for FakeClipboard {
    fn copy(&self, text: &str) -> Result<SecretCopy, ClipboardError> {
        self.copies.borrow_mut().push(text.to_owned());
        Ok(SecretCopy::new(1))
    }

    fn clear_if_current(&self, _copy: SecretCopy) -> Result<bool, ClipboardError> {
        *self.clears.borrow_mut() += 1;
        Ok(true)
    }
}

/// The focused verification panel's view model.
pub(super) fn panel(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> VerificationSnap {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        match ws.panel_model(ws.layout.focused_panel(), cx) {
            Some(ModelSnap::Verification(v)) => v,
            other => panic!("the focused panel is no verification panel: {other:?}"),
        }
    })
}

/// Sends account 1's actor event `step` for flow 3.
fn step(workspace: &Entity<Workspace>, cx: &mut VisualTestContext, step: VerificationStep) {
    workspace.update_in(cx, |ws, _, cx| {
        let event = AccountEvent::Verification {
            flow: FlowKey(3),
            step,
        };
        ws.verification_event(0, event, cx);
    });
    cx.run_until_parked();
}

/// Opens account 1's verification panel, as `verification::Open` with the
/// account named does.
pub(super) fn open(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) {
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_verification(&verification::Open { account: Some(1) }, window, cx);
    });
    cx.run_until_parked();
}

fn seen(seen: &Seen) -> Vec<&'static str> {
    seen.lock().map_or_else(|_| Vec::new(), |s| s.clone())
}

/// The seven emoji of the comparison.
fn emoji() -> Vec<SasEmoji> {
    ["Dog", "Cat", "Lion", "Horse", "Unicorn", "Pig", "Elephant"]
        .iter()
        .zip(["🐶", "🐱", "🦁", "🐎", "🦄", "🐷", "🐘"])
        .zip(0..)
        .map(|((description, symbol), number)| SasEmoji {
            number,
            symbol: symbol.to_owned(),
            description: (*description).to_owned(),
        })
        .collect()
}

/// Focuses the start panel, which a new window shows but does not focus.
fn focus_start(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) {
    workspace.update_in(cx, |ws, window, cx| {
        let start = ws
            .layout
            .panels()
            .into_iter()
            .find(|p| ws.panel_kind(*p) == PanelKind::View(ViewKind::Start))
            .expect("a new window has a start panel");
        ws.activate_panel(start.raw(), window, cx);
    });
    cx.run_until_parked();
}

/// A request from another device is accepted, SAS is started, the emoji
/// are compared through the snapshot and confirmed, each through its named
/// action. At every step the snapshot offers what the core allows, and an
/// action it does not allow sends nothing.
#[gpui::test]
fn a_verification_is_accepted_and_its_emoji_confirmed(cx: &mut TestAppContext) {
    let sent = Seen::default();
    let handle: Arc<dyn AccountHandle> = Arc::new(Verifying {
        acct: AcctId::new_random(),
        seen: Arc::clone(&sent),
        asked: Arc::default(),
        alone: false,
        agreed: Arc::default(),
    });
    let (workspace, cx) = workspace(cx, handle);
    open(&workspace, cx);
    assert_eq!(panel(&workspace, cx).account, 1);
    assert!(panel(&workspace, cx).flows.is_empty());

    step(
        &workspace,
        cx,
        VerificationStep::Requested { own_user: true },
    );
    let snap = panel(&workspace, cx);
    assert_eq!(snap.flows.len(), 1);
    assert_eq!(snap.flows[0].step, "requested");
    assert_eq!(snap.flows[0].own_user, Some(true));
    assert_eq!(snap.flows[0].actions, ["accept", "cancel"]);

    // The core refuses a confirmation before emoji are shown (KV-2). With
    // nothing selected, an action is for the only verification there is.
    assert_eq!(panel(&workspace, cx).selected, None);
    cx.dispatch_action(verification::Confirm);
    cx.run_until_parked();
    assert_eq!(seen(&sent), [] as [&str; 0]);
    assert_eq!(panel(&workspace, cx).selected, Some(3));
    cx.dispatch_action(verification::Accept);
    cx.run_until_parked();
    assert_eq!(seen(&sent), ["accept"]);

    step(&workspace, cx, VerificationStep::Ready);
    assert_eq!(
        panel(&workspace, cx).flows[0].actions,
        ["start_sas", "cancel"]
    );
    cx.dispatch_action(verification::StartSas);
    cx.run_until_parked();
    assert_eq!(seen(&sent), ["accept", "start_sas"]);

    step(&workspace, cx, VerificationStep::SasCreated);
    step(&workspace, cx, VerificationStep::SasAccepted);
    assert_eq!(panel(&workspace, cx).flows[0].actions, ["cancel"]);
    step(&workspace, cx, VerificationStep::Emoji(emoji()));
    let snap = panel(&workspace, cx);
    assert_eq!(snap.flows[0].step, "emoji");
    assert_eq!(snap.flows[0].actions, ["confirm", "cancel"]);
    let compared: Vec<(String, String)> = emoji()
        .into_iter()
        .map(|e| (e.symbol, e.description))
        .collect();
    assert_eq!(snap.flows[0].emoji, compared, "the other device's emoji");
    // Accepting SAS is refused at this step (KV-5).
    cx.dispatch_action(verification::AcceptSas);
    cx.run_until_parked();
    assert_eq!(seen(&sent), ["accept", "start_sas"]);
    cx.dispatch_action(verification::Confirm);
    cx.run_until_parked();
    assert_eq!(seen(&sent), ["accept", "start_sas", "confirm"]);

    step(&workspace, cx, VerificationStep::Confirmed);
    step(
        &workspace,
        cx,
        VerificationStep::SasDone {
            other_device_verified: true,
        },
    );
    let snap = panel(&workspace, cx);
    assert_eq!(snap.flows[0].step, "sas_done");
    assert_eq!(snap.flows[0].actions, [] as [&str; 0]);
    assert_eq!(snap.flows[0].emoji.len(), 0, "no emoji once it ended");
    // Nothing is taken once the flow has ended (KV-3).
    cx.dispatch_action(verification::Cancel);
    cx.run_until_parked();
    assert_eq!(seen(&sent), ["accept", "start_sas", "confirm"]);
}

/// A yes gives back the emoji the panel shows, and those stay the first that
/// the flow had: a second comparison in the place of the first is never drawn,
/// so that a yes to what was seen can't count for it (KV-26).
#[gpui::test]
fn a_yes_is_for_the_emoji_that_were_shown_first(cx: &mut TestAppContext) {
    let sent = Seen::default();
    let agreed = Arc::new(Mutex::new(Vec::new()));
    let handle: Arc<dyn AccountHandle> = Arc::new(Verifying {
        acct: AcctId::new_random(),
        seen: Arc::clone(&sent),
        asked: Arc::default(),
        alone: false,
        agreed: Arc::clone(&agreed),
    });
    let (workspace, cx) = workspace(cx, handle);
    open(&workspace, cx);
    step(&workspace, cx, VerificationStep::Ready);
    step(&workspace, cx, VerificationStep::Emoji(emoji()));
    let shown = panel(&workspace, cx).flows[0].emoji.clone();
    let mut others = emoji();
    others.reverse();
    step(&workspace, cx, VerificationStep::Emoji(others));
    assert_eq!(panel(&workspace, cx).flows[0].emoji, shown);

    cx.dispatch_action(verification::Confirm);
    cx.run_until_parked();
    assert_eq!(
        *agreed.lock().expect("no panic"),
        [[0, 1, 2, 3, 4, 5, 6].to_vec()]
    );
}

/// The copied recovery key is cleared after
/// `privacy.clipboard.secret_clear_secs`, read from the settings at the
/// copy (privacy-and-security.md, Clipboard): with 5 seconds set, the
/// clipboard is not cleared at 4 and is at 5, and the notice says 5.
#[gpui::test]
fn the_secret_clear_step_reads_its_setting(cx: &mut TestAppContext) {
    use std::time::Duration;

    use kyubi_settings::schema::FileFormat;
    use kyubi_settings::store::{Options, Settings};

    use crate::settings::SettingsGlobal;

    let dir = std::env::temp_dir().join(format!("kyubi-clear-secs-{}", std::process::id()));
    let _clean = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("profiles/work")).expect("the config directory");
    for (file, secs) in [("settings.jsonc", 9), ("profiles/work/settings.jsonc", 5)] {
        std::fs::write(
            dir.join(file),
            format!("{{ \"privacy.clipboard.secret_clear_secs\": {secs} }}"),
        )
        .expect("the settings file");
    }
    let settings = Settings::load(Options {
        config: dir.clone(),
        machine_policy: None,
        env: kyubi_core::network::EnvFindings {
            whonix_workstation_file: false,
            whonix_marker_file: false,
            tails_version_file: false,
            tor_socks_vars: false,
        },
        new_file_format: FileFormat::Jsonc,
    })
    .expect("the settings load")
    .with_memory_accounts();
    cx.update(|cx| cx.set_global(SettingsGlobal(settings)));
    let handle: Arc<dyn AccountHandle> = Arc::new(Verifying {
        acct: AcctId::new_random(),
        seen: Seen::default(),
        asked: Arc::default(),
        alone: false,
        agreed: Arc::default(),
    });
    let (workspace, cx) = workspace(cx, handle);
    // The account is of another profile than the window (D145).
    workspace.update(cx, |ws, _| ws.accounts[0].profile = "work".to_owned());
    let clipboard = Rc::new(FakeClipboard::default());
    let installed: Rc<dyn SecretClipboard> = Rc::<FakeClipboard>::clone(&clipboard);
    cx.update(|_, cx| cx.set_global(SecretClipboardGlobal(installed)));
    open(&workspace, cx);
    cx.dispatch_action(verification::SetUpRecovery);
    cx.run_until_parked();

    cx.dispatch_action(verification::CopyRecoveryKey);
    cx.run_until_parked();
    assert_eq!(*clipboard.copies.borrow(), [KEY]);
    let notice = cx.update(|_, cx| workspace.read(cx).notice.clone());
    assert_eq!(
        notice.as_deref(),
        Some("Recovery key copied; the clipboard is cleared in 5 seconds")
    );
    cx.executor().advance_clock(Duration::from_secs(4));
    cx.run_until_parked();
    assert_eq!(
        *clipboard.clears.borrow(),
        0,
        "not cleared before 5 seconds"
    );
    assert_eq!(panel(&workspace, cx).clipboard, Some("copied"));
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    assert_eq!(*clipboard.clears.borrow(), 1, "cleared at 5 seconds");
    assert_eq!(panel(&workspace, cx).clipboard, Some("cleared"));
    let _removed = std::fs::remove_dir_all(&dir);
}

/// The recovery key is shown once: it is in no snapshot, it reaches the
/// clipboard only through the secret clipboard, never GPUI's, and it is
/// gone once dismissed. The recovery-key field sends what was typed as
/// `Command::Recover` and closes.
#[gpui::test]
fn the_recovery_key_is_shown_once_and_never_snapshotted(cx: &mut TestAppContext) {
    let sent = Seen::default();
    let handle: Arc<dyn AccountHandle> = Arc::new(Verifying {
        acct: AcctId::new_random(),
        seen: Arc::clone(&sent),
        asked: Arc::default(),
        alone: false,
        agreed: Arc::default(),
    });
    let (workspace, cx) = workspace(cx, handle);
    let clipboard = Rc::new(FakeClipboard::default());
    let installed: Rc<dyn SecretClipboard> = Rc::<FakeClipboard>::clone(&clipboard);
    cx.update(|_, cx| cx.set_global(SecretClipboardGlobal(installed)));
    open(&workspace, cx);

    cx.dispatch_action(verification::SetUpRecovery);
    cx.run_until_parked();
    let snap = panel(&workspace, cx);
    assert!(snap.recovery_key_shown);
    assert_eq!(snap.recovery_task, Some("set_up"));
    assert!(
        !format!("{snap:?}").contains(KEY),
        "the key is not in the model"
    );

    cx.dispatch_action(verification::CopyRecoveryKey);
    cx.run_until_parked();
    assert_eq!(*clipboard.copies.borrow(), [KEY]);
    assert!(
        cx.read_from_clipboard().is_none(),
        "GPUI's clipboard is not used"
    );
    let snap = panel(&workspace, cx);
    assert_eq!(snap.clipboard, Some("copied"));
    assert!(!format!("{snap:?}").contains(KEY));

    cx.dispatch_action(verification::DismissRecoveryKey);
    cx.run_until_parked();
    assert!(!panel(&workspace, cx).recovery_key_shown);
    // Gone: a second copy has nothing to copy.
    cx.dispatch_action(verification::CopyRecoveryKey);
    cx.run_until_parked();
    assert_eq!(clipboard.copies.borrow().len(), 1);

    cx.dispatch_action(verification::EnterRecoveryKey);
    cx.run_until_parked();
    assert!(panel(&workspace, cx).recovery_entry_open);
    workspace.update_in(cx, |ws, window, cx| {
        let input = ws.recovery_entry(0).expect("the field is open");
        input.update(cx, |input, cx| input.set_value(KEY, window, cx));
    });
    cx.run_until_parked();
    let snap = panel(&workspace, cx);
    assert!(
        !format!("{snap:?}").contains(KEY),
        "nor what the field holds"
    );
    cx.dispatch_action(verification::SubmitRecoveryKey);
    cx.run_until_parked();
    let snap = panel(&workspace, cx);
    assert!(!snap.recovery_entry_open);
    assert_eq!(snap.recovery_task, Some("recovered"));
    assert_eq!(seen(&sent), ["enable_recovery", "recover"]);
}

/// While copies are withheld from automation (D156) the recovery key's copy
/// is refused and says why; one the user made before is still cleared on
/// time, and by a clipboard asked for meanwhile too.
#[gpui::test]
fn a_withheld_recovery_key_is_refused_and_an_earlier_copy_cleared(cx: &mut TestAppContext) {
    let handle: Arc<dyn AccountHandle> = Arc::new(Verifying {
        acct: AcctId::new_random(),
        seen: Seen::default(),
        asked: Arc::default(),
        alone: false,
        agreed: Arc::default(),
    });
    let (workspace, cx) = workspace(cx, handle);
    let clipboard = Rc::new(FakeClipboard::default());
    let installed: Rc<dyn SecretClipboard> = Rc::<FakeClipboard>::clone(&clipboard);
    cx.update(|_, cx| cx.set_global(SecretClipboardGlobal(installed)));
    open(&workspace, cx);
    cx.dispatch_action(verification::SetUpRecovery);
    cx.run_until_parked();
    cx.dispatch_action(verification::CopyRecoveryKey);
    cx.run_until_parked();
    assert_eq!(clipboard.copies.borrow().len(), 1);

    cx.update(|_, cx| crate::clipboard::withhold(true, cx));
    cx.dispatch_action(verification::CopyRecoveryKey);
    cx.run_until_parked();
    assert_eq!(clipboard.copies.borrow().len(), 1);
    let status = cx.update(|_, cx| workspace.read(cx).status.as_ref().map(ToString::to_string));
    assert_eq!(
        status.as_deref(),
        Some("Recovery key not copied: automation may not copy from real accounts")
    );
    cx.update(|_, cx| {
        let secret = crate::secret_clipboard::current(cx);
        assert_eq!(secret.copy("a key"), Err(ClipboardError::Withheld));
        assert_eq!(secret.clear_if_current(SecretCopy::new(1)), Ok(true));
    });
    assert_eq!(*clipboard.clears.borrow(), 1);
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(60));
    cx.run_until_parked();
    assert_eq!(*clipboard.clears.borrow(), 2, "the user's copy is cleared");
}

/// `verification::VerifyDevice` asks the account's own other devices, and
/// the flow the actor answers with is this device's own, waits for them and
/// is selected, so the next action is on it.
#[gpui::test]
fn this_device_asks_the_accounts_others_to_verify_it(cx: &mut TestAppContext) {
    let sent = Seen::default();
    let handle: Arc<dyn AccountHandle> = Arc::new(Verifying {
        acct: AcctId::new_random(),
        seen: Arc::clone(&sent),
        asked: Arc::default(),
        alone: false,
        agreed: Arc::default(),
    });
    let (workspace, cx) = workspace(cx, handle);
    open(&workspace, cx);
    cx.dispatch_action(verification::VerifyDevice);
    cx.run_until_parked();
    let snap = panel(&workspace, cx);
    assert_eq!(snap.flows.len(), 1);
    assert_eq!(snap.flows[0].step, "created");
    assert!(snap.flows[0].outgoing);
    assert_eq!(snap.flows[0].own_user, Some(true));
    assert_eq!(snap.selected, Some(9));
    cx.dispatch_action(verification::Cancel);
    cx.run_until_parked();
    assert_eq!(seen(&sent), ["request_own_verification", "cancel"]);
}

/// With no other device to ask, the status line says to use the recovery
/// key, and no flow appears.
#[gpui::test]
fn an_only_device_is_told_to_use_the_recovery_key(cx: &mut TestAppContext) {
    let handle: Arc<dyn AccountHandle> = Arc::new(Verifying {
        acct: AcctId::new_random(),
        seen: Seen::default(),
        asked: Arc::default(),
        alone: true,
        agreed: Arc::default(),
    });
    let (workspace, cx) = workspace(cx, handle);
    open(&workspace, cx);
    cx.dispatch_action(verification::VerifyDevice);
    cx.run_until_parked();
    assert!(panel(&workspace, cx).flows.is_empty());
    let status = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        ws.status.as_ref().map(super::status::StatusLine::text)
    });
    assert!(
        status.is_some_and(|s| s.contains("use the recovery key")),
        "the status line says why"
    );
}

/// The navigator says when the browsed account's device is not verified or
/// another device asks to verify, until the account's verification panel is
/// open; and `verification::Open` in an account manager that has nothing
/// selected opens the panel of the only account.
#[gpui::test]
fn the_window_leads_to_an_unverified_device(cx: &mut TestAppContext) {
    let handle: Arc<dyn AccountHandle> = Arc::new(Verifying {
        acct: AcctId::new_random(),
        seen: Seen::default(),
        asked: Arc::default(),
        alone: false,
        agreed: Arc::default(),
    });
    let (workspace, cx) = workspace(cx, handle);
    let banner = |cx: &mut VisualTestContext| cx.update(|_, cx| workspace.read(cx).verify_banner());
    assert_eq!(banner(cx), None, "nothing is known yet");
    workspace.update(cx, |ws, cx| {
        ws.verification_event(0, AccountEvent::Device(DeviceStatus::Unverified), cx);
    });
    cx.run_until_parked();
    assert_eq!(banner(cx), Some(("This device is not verified", "Verify")));
    focus_start(&workspace, cx);
    step(
        &workspace,
        cx,
        VerificationStep::Requested { own_user: true },
    );
    assert_eq!(
        banner(cx),
        Some(("A verification request is waiting", "Show it"))
    );

    cx.dispatch_action(crate::actions::OpenAccountManager);
    cx.run_until_parked();
    cx.dispatch_action(verification::Open::default());
    cx.run_until_parked();
    assert_eq!(panel(&workspace, cx).account, 1);
    assert_eq!(banner(cx), None, "the panel says it now");
    workspace.update(cx, |ws, cx| {
        ws.verification_event(0, AccountEvent::Device(DeviceStatus::Verified), cx);
    });
    cx.run_until_parked();
    assert_eq!(panel(&workspace, cx).device, "verified");
}

/// An identity of the account's own that somebody replaced elsewhere (D872)
/// is said in the status line, over the navigator before anything else, and
/// in the panel, where `m` or the button takes note of it. What the panel
/// says goes away when the account says that it is settled, not before.
#[gpui::test]
fn a_replaced_identity_is_said_until_it_is_settled(cx: &mut TestAppContext) {
    let seen = Seen::default();
    let handle: Arc<dyn AccountHandle> = Arc::new(Verifying {
        acct: AcctId::new_random(),
        seen: Arc::clone(&seen),
        asked: Arc::default(),
        alone: false,
        agreed: Arc::default(),
    });
    let (workspace, cx) = workspace(cx, handle);
    let own = |replaced: Option<u64>, cx: &mut VisualTestContext| {
        workspace.update(cx, |ws, cx| {
            ws.verification_event(0, AccountEvent::OwnIdentity { replaced }, cx);
        });
        cx.run_until_parked();
    };
    workspace.update(cx, |ws, cx| {
        ws.verification_event(0, AccountEvent::Device(DeviceStatus::Unverified), cx);
    });
    own(Some(8), cx);
    let (banner, status) = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        let status = ws.status.as_deref().map(str::to_owned);
        (ws.verify_banner(), status.unwrap_or_default())
    });
    assert_eq!(
        banner,
        Some(("This account's identity was replaced", "Look at it"))
    );
    assert!(status.contains("identity of account 1"), "{status}");

    workspace.update_in(cx, |ws, window, cx| {
        ws.open_verification(&verification::Open::default(), window, cx);
    });
    cx.run_until_parked();
    assert!(panel(&workspace, cx).replaced);
    cx.simulate_keystrokes("m");
    cx.run_until_parked();
    let at = drawn(cx, "kyubi.panel.verification.", ".replaced.note");
    click(cx, at);
    assert_eq!(*seen.lock().expect("no panic"), ["note_own", "note_own"]);
    assert!(panel(&workspace, cx).replaced, "the account says when");
    own(None, cx);
    assert!(!panel(&workspace, cx).replaced);
    cx.simulate_keystrokes("m");
    cx.run_until_parked();
    assert_eq!(seen.lock().expect("no panic").len(), 2, "nothing to note");
}

/// A request that arrives while a room is focused opens the account's panel
/// as a tab behind the room's (LT-47, Q251): focus stays, the notice and the
/// banner say a request waits, and the panel lists it once it is shown. A
/// second request opens no second panel. On a focused start panel nothing
/// opens and the notice alone says it.
#[gpui::test]
fn an_arriving_request_opens_the_panel_behind_the_room(cx: &mut TestAppContext) {
    let handle: Arc<dyn AccountHandle> = Arc::new(Verifying {
        acct: AcctId::new_random(),
        seen: Seen::default(),
        asked: Arc::default(),
        alone: false,
        agreed: Arc::default(),
    });
    let (workspace, cx) = workspace(cx, handle);
    let requested = || VerificationStep::Requested { own_user: true };
    let open_panels = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let ws = workspace.read(cx);
            ws.layout
                .panels()
                .into_iter()
                .filter(|p| matches!(ws.panel_model(*p, cx), Some(ModelSnap::Verification(_))))
                .count()
        })
    };
    let said = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let ws = workspace.read(cx);
            (ws.notice.is_some(), ws.verify_banner().is_some())
        })
    };

    focus_start(&workspace, cx);
    step(&workspace, cx, requested());
    assert_eq!(open_panels(cx), 0, "the start panel keeps its place");
    assert_eq!(said(cx), (true, true));

    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    let room = cx.update(|_, cx| workspace.read(cx).layout.focused_panel());
    assert!(!said(cx).0, "the open cleared the notice");
    for flow in [4, 5] {
        workspace.update(cx, |ws, cx| {
            let event = AccountEvent::Verification {
                flow: FlowKey(flow),
                step: requested(),
            };
            ws.verification_event(0, event, cx);
        });
        cx.run_until_parked();
        assert_eq!(open_panels(cx), 1);
        assert_eq!(
            cx.update(|_, cx| workspace.read(cx).layout.focused_panel()),
            room,
            "focus moves only on the user's action"
        );
        assert_eq!(said(cx), (true, true));
    }

    open(&workspace, cx);
    assert_eq!(open_panels(cx), 1);
    assert_eq!(panel(&workspace, cx).flows.len(), 3);
    assert!(!said(cx).1, "the panel says it now");
}

/// A start panel that is not focused, as in a new window, gives its place to
/// the panel of an arriving request (Q251), which is then on screen: no
/// notice and no banner beside it.
#[gpui::test]
fn an_arriving_request_takes_an_unfocused_start_panels_place(cx: &mut TestAppContext) {
    let handle: Arc<dyn AccountHandle> = Arc::new(Verifying {
        acct: AcctId::new_random(),
        seen: Seen::default(),
        asked: Arc::default(),
        alone: false,
        agreed: Arc::default(),
    });
    let (workspace, cx) = workspace(cx, handle);
    let before = cx.update(|_, cx| workspace.read(cx).layout.focused_panel());
    let requested = VerificationStep::Requested { own_user: true };
    step(&workspace, cx, requested);
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        assert_eq!(ws.layout.focused_panel(), before);
        let kinds = |kind| {
            ws.layout
                .panels()
                .into_iter()
                .any(|p| ws.panel_kind(p) == kind)
        };
        assert!(kinds(PanelKind::Verification(0)));
        assert!(!kinds(PanelKind::View(ViewKind::Start)));
        assert_eq!(ws.verify_banner(), None);
        assert_eq!(ws.notice, None);
    });
}

/// `members::RequestVerification` asks the selected member to verify,
/// through the members view's account and by the member's key, and opens
/// the account's verification panel, where the flow the actor answered
/// with waits for the other side, offering only `cancel`. The view's own
/// account is refused without a command.
#[gpui::test]
fn a_member_is_asked_to_verify_from_the_members_view(cx: &mut TestAppContext) {
    use super::members::actions as members;
    let sent = Seen::default();
    let asked: Arc<Mutex<Vec<u64>>> = Arc::default();
    let handle: Arc<dyn AccountHandle> = Arc::new(Verifying {
        acct: AcctId::new_random(),
        seen: Arc::clone(&sent),
        asked: Arc::clone(&asked),
        alone: false,
        agreed: Arc::default(),
    });
    let (workspace, cx) = workspace(cx, handle);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    cx.dispatch_action(members::OpenMembers);
    cx.run_until_parked();
    workspace.update(cx, |ws, cx| {
        ws.members_event(0, members_two(), cx);
    });
    cx.run_until_parked();

    // The first member is this account: refused, nothing sent.
    cx.dispatch_action(members::SelectNext);
    cx.run_until_parked();
    cx.dispatch_action(verification::RequestVerification);
    cx.run_until_parked();
    assert_eq!(seen(&sent), [] as [&str; 0]);

    cx.dispatch_action(members::SelectNext);
    cx.run_until_parked();
    cx.dispatch_action(verification::RequestVerification);
    cx.run_until_parked();
    assert_eq!(seen(&sent), ["request_verification"]);
    assert_eq!(
        asked.lock().map_or_else(|_| Vec::new(), |a| a.clone()),
        [42]
    );
    let snap = panel(&workspace, cx);
    assert_eq!(snap.account, 1);
    assert_eq!(snap.flows.len(), 1);
    assert_eq!(snap.flows[0].flow, 9);
    assert_eq!(snap.flows[0].step, "created");
    assert!(snap.flows[0].outgoing);
    assert_eq!(snap.flows[0].actions, ["cancel"]);
}

/// Types `texts` into the form about a file of keys, one a field.
fn type_passphrases(workspace: &Entity<Workspace>, cx: &mut VisualTestContext, texts: &[&str]) {
    workspace.update_in(cx, |ws, window, cx| {
        let fields = ws.key_file_fields(0).expect("the form is open");
        assert_eq!(fields.len(), texts.len());
        for (field, text) in fields.iter().zip(texts) {
            field.update(cx, |field, cx| field.set_value(*text, window, cx));
        }
    });
    cx.run_until_parked();
}

/// The account's keys are saved under a passphrase that was typed twice alike,
/// where the system's dialog says, and taken from a file that it gives. What
/// was typed is in no snapshot (D1421).
#[gpui::test]
fn keys_go_to_a_file_and_come_from_one(cx: &mut TestAppContext) {
    let sent = Seen::default();
    let handle: Arc<dyn AccountHandle> = Arc::new(Verifying {
        acct: AcctId::new_random(),
        seen: Arc::clone(&sent),
        asked: Arc::default(),
        alone: false,
        agreed: Arc::default(),
    });
    let (workspace, cx) = workspace(cx, handle);
    cx.dispatch_action(verification::Open::default());
    cx.run_until_parked();
    let press = |cx: &mut VisualTestContext, part: &str| {
        let at = drawn(cx, "kyubi.panel.verification.", part);
        click(cx, at);
        cx.run_until_parked();
    };
    let status = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| workspace.read(cx).status.as_ref().map(ToString::to_string))
    };

    cx.simulate_keystrokes("shift-e");
    cx.run_until_parked();
    assert_eq!(panel(&workspace, cx).key_file, Some("export"));
    // The first field has the focus, and `enter` goes on to the second.
    cx.simulate_input("one");
    cx.simulate_keystrokes("enter");
    cx.simulate_input("two");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(
        status(cx).as_deref(),
        Some("Refused: the two passphrases are not the same")
    );
    assert!(!cx.did_prompt_for_new_path());
    type_passphrases(&workspace, cx, &[KEY, KEY]);
    let tree = cx.update(|window, _| window.debug_a11y_tree_json().expect("a tree"));
    assert!(!tree.contains(KEY));
    assert!(!format!("{:?}", panel(&workspace, cx)).contains(KEY));
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(panel(&workspace, cx).key_file, None);
    assert!(
        seen(&sent).is_empty(),
        "nothing goes before the place is known"
    );
    cx.simulate_new_path_selection(|_| Some(PathBuf::from("kept.txt")));
    cx.run_until_parked();
    assert_eq!(seen(&sent), ["save"]);

    // A dialog that is closed saves nothing.
    press(cx, ".export_keys");
    type_passphrases(&workspace, cx, &[KEY, KEY]);
    press(cx, ".submit_key_file");
    cx.simulate_new_path_selection(|_| None);
    cx.run_until_parked();
    assert_eq!(seen(&sent), ["save"]);

    press(cx, ".import_keys");
    cx.simulate_path_prompt_response(|_| Some(vec![PathBuf::from("kept.txt")]));
    cx.run_until_parked();
    assert_eq!(panel(&workspace, cx).key_file, Some("import"));
    type_passphrases(&workspace, cx, &[KEY]);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(seen(&sent), ["save", "load"]);
    assert_eq!(
        status(cx).as_deref(),
        Some("Not done: the passphrase doesn't open the file")
    );

    press(cx, ".export_keys");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(panel(&workspace, cx).key_file, None);

    // One room's alone, as its info asks for.
    workspace.update_in(cx, |ws, window, cx| {
        ws.export_keys_of(0, Some(RoomKey(1)), window, cx);
    });
    cx.run_until_parked();
    assert_eq!(panel(&workspace, cx).key_file, Some("export_room"));
    let tree = cx.update(|window, _| window.debug_a11y_tree_json().expect("a tree"));
    let name = workspace.read_with(cx, |ws, _| ws.accounts[0].room_name(RoomKey(1)).clone());
    assert!(tree.contains(&format!("Export the message keys of {name}")));
    type_passphrases(&workspace, cx, &[KEY, KEY]);
    press(cx, ".submit_key_file");
    cx.simulate_new_path_selection(|_| Some(PathBuf::from("kept.txt")));
    cx.run_until_parked();
    assert_eq!(seen(&sent), ["save", "load", "save_room"]);
}
