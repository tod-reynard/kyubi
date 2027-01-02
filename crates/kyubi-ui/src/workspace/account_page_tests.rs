// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of an account's page in the account manager: its devices, the
//! questions before devices are signed out and an account is deactivated,
//! the form for another connection, and the account's change of actor
//! (`account_page.rs`, `devices_sheet.rs`, `deed_dialog.rs`,
//! `connection_form.rs`, `reroute.rs`; D540 to D544). The actor is a fake
//! that keeps what it was sent for the test to answer. What the real one
//! does is tested in `kyubi-matrix`.

use std::sync::{Arc, Mutex};

use gpui::{Entity, Focusable as _, TestAppContext, VisualTestContext};
use gpui_base::input::InputState;
use kyubi_core::account_edit::{DeedOutcome, DeedStage, SignOutWarnings};
use kyubi_core::account_state::AccountState;
use kyubi_core::device_trust::DeviceTrust;
use kyubi_core::egress::{NetworkPolicy, PanelPolicy};
use kyubi_core::layout::OpenKind;
use kyubi_matrix::account::actor::{AccountEvent, AccountHandle, ActorGone, Command};
use kyubi_matrix::account::crypto::DeviceStatus;
use kyubi_matrix::account::deed::{DeedAsk, DeedCommand, DeedMove, NoDeed};
use kyubi_matrix::account::devices::{
    DeviceKey, DeviceList, DeviceMarks, DevicesCommand, ListedDevice, NoAnswer, PageFor,
};
use kyubi_matrix::account::file_facts::OlderPhotos;
use kyubi_matrix::account::requests::RoomRequests;
use kyubi_matrix::account::rows::RoomKey;
use kyubi_matrix::storage::AcctId;

use super::Workspace;
use super::account_manager::{ManagerSnap, manager_actions as manager, rename_actions as rename};
use super::account_page::actions as account;
use super::add_account::actions::Connection;
use super::connection_form::actions as connection;
use super::deed_dialog::actions as deed;
use super::devices_sheet::actions as devices;
use super::reroute::{For, Next};
use super::view_tests::{click, workspace_of};
use crate::snapshot::ModelSnap;

/// What a fake actor was sent, oldest first.
pub(super) type Sent = Arc<Mutex<Vec<Command>>>;

/// An actor that keeps what it is sent.
struct Keeping {
    acct: AcctId,
    sent: Sent,
}

impl AccountHandle for Keeping {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        self.sent.lock().map_err(|_poison| ActorGone)?.push(command);
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

pub(super) fn keeping(acct: AcctId) -> (Arc<dyn AccountHandle>, Sent) {
    let sent = Sent::default();
    let handle = Keeping {
        acct,
        sent: Arc::clone(&sent),
    };
    (Arc::new(handle), sent)
}

/// Takes the commands `of` picks out of what was sent.
pub(super) fn take<T>(sent: &Sent, of: impl Fn(Command) -> Result<T, Box<Command>>) -> Vec<T> {
    let mut sent = sent.lock().unwrap();
    let mut picked = Vec::new();
    for command in std::mem::take(&mut *sent) {
        match of(command) {
            Ok(one) => picked.push(one),
            Err(other) => sent.push(*other),
        }
    }
    picked
}

fn devices_sent(sent: &Sent) -> Vec<DevicesCommand> {
    take(sent, |command| match command {
        Command::Devices(command) => Ok(command),
        other => Err(Box::new(other)),
    })
}

fn deeds_sent(sent: &Sent) -> Vec<DeedCommand> {
    take(sent, |command| match command {
        Command::Deed(command) => Ok(command),
        other => Err(Box::new(other)),
    })
}

/// The focused account manager in the snapshot.
pub(super) fn snap(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> ManagerSnap {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        match ws.panel_model(ws.layout.focused_panel(), cx) {
            Some(ModelSnap::AccountManager(manager)) => manager,
            _ => panic!("an account manager has the focus"),
        }
    })
}

pub(super) fn status(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<String> {
    cx.update(|_, cx| workspace.read(cx).status.as_deref().map(str::to_owned))
}

pub(super) fn panel(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> u64 {
    cx.update(|_, cx| workspace.read(cx).layout.focused_panel().raw())
}

/// The accessibility IDs of what can be pressed now.
fn pressable(cx: &mut VisualTestContext) -> Vec<String> {
    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
        let drawn = crate::a11y::Pressables::drawn(window, cx);
        drawn.into_iter().map(|d| d.id.to_string()).collect()
    })
}

pub(super) fn shows(cx: &mut VisualTestContext, end: &str) -> bool {
    pressable(cx).iter().any(|id| id.ends_with(end))
}

pub(super) fn run(cx: &mut VisualTestContext, action: impl gpui::Action) {
    cx.dispatch_action(action);
    cx.run_until_parked();
}

fn device(key: u64, name: &str, this: bool) -> ListedDevice {
    ListedDevice {
        number: 1000 + key,
        key: DeviceKey(key),
        name: Some(name.to_owned()),
        seen: Some(1_700_000_000_000),
        address: Some("192.0.2.7".to_owned()),
        this,
        trust: Some(if this {
            DeviceTrust::Verified
        } else {
            DeviceTrust::NotSigned
        }),
    }
}

/// This device and two others.
fn three(by_page: bool) -> DeviceList {
    DeviceList {
        devices: vec![
            device(7, "Desk", true),
            device(8, "Phone", false),
            device(9, "Tablet", false),
        ],
        warnings: SignOutWarnings {
            keys: true,
            identity: false,
        },
        by_page,
    }
}

/// Answers the one list that was asked for.
fn answer_list(sent: &Sent, list: Result<DeviceList, NoAnswer>, cx: &mut VisualTestContext) {
    let mut asked = devices_sent(sent);
    assert_eq!(asked.len(), 1, "the homeserver is asked once");
    match asked.pop() {
        Some(DevicesCommand::List { done }) => done.send(list).expect("the window waits"),
        other => panic!("not a list: {other:?}"),
    }
    cx.run_until_parked();
}

/// Two accounts, the first of them selected in an open account manager.
fn managing(
    cx: &mut TestAppContext,
    policy: NetworkPolicy,
) -> (Entity<Workspace>, [Sent; 2], &mut VisualTestContext) {
    let (a, a_sent) = keeping(AcctId::new_random());
    let (b, b_sent) = keeping(AcctId::new_random());
    let (workspace, cx) = workspace_of(cx, vec![a, b]);
    workspace.update(cx, |ws, _| ws.accounts[0].policy = policy);
    run(cx, account::Edit { account: Some(1) });
    (workspace, [a_sent, b_sent], cx)
}

/// Types `text` into the field the question or the form shows.
pub(super) fn type_in(field: Option<Entity<InputState>>, text: &str, cx: &mut VisualTestContext) {
    let field = field.expect("a field is shown");
    cx.update(|window, cx| {
        assert!(
            field.read(cx).focus_handle(cx).is_focused(window),
            "the field has the keys"
        );
    });
    cx.simulate_input(text);
    cx.run_until_parked();
}

fn deed_field(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
) -> Option<Entity<InputState>> {
    let p = panel(workspace, cx);
    cx.update(|_, cx| workspace.read(cx).account_page.deeds.get(&p)?.shown_field())
}

/// Lets the one deed that was asked for begin.
fn begin(sent: &Sent, cx: &mut VisualTestContext) -> DeedCommand {
    let mut asked = deeds_sent(sent);
    assert_eq!(asked.len(), 1, "one deed is asked for");
    let mut deed = asked.pop().unwrap();
    let (kept, _) = tokio::sync::oneshot::channel();
    let begun = std::mem::replace(&mut deed.begun, kept);
    begun.send(Ok(())).expect("the window waits");
    cx.run_until_parked();
    deed
}

fn tell(deed: &DeedCommand, stage: DeedStage, cx: &mut VisualTestContext) {
    deed.stages.send(stage).expect("the window listens");
    cx.run_until_parked();
}

/// The page of the selected account has a button for each thing that can be
/// changed, and showing it asks nobody anything. A new circuit is there only
/// for an account over Tor.
#[gpui::test]
fn the_page_offers_each_change_and_asks_nothing(cx: &mut TestAppContext) {
    let (workspace, [a, b], cx) = managing(cx, NetworkPolicy::Tor);
    assert_eq!(snap(&workspace, cx).selected, Some(1));
    for name in [
        "connection",
        "new_circuit",
        "devices",
        "rename",
        "verify",
        "remove",
        "forget",
        "deactivate",
    ] {
        assert!(shows(cx, &format!(".account.{name}")), "{name}");
    }
    run(cx, manager::SelectNext);
    assert_eq!(snap(&workspace, cx).selected, Some(2));
    assert!(!shows(cx, ".account.new_circuit"), "it is not over Tor");
    for sent in [&a, &b] {
        assert!(devices_sent(sent).is_empty());
        assert!(deeds_sent(sent).is_empty());
    }
    run(cx, account::NewTorCircuit::default());
    assert!(status(&workspace, cx).is_some_and(|s| s.starts_with("Refused")));
}

/// The devices are asked of the account's own homeserver alone, the keys go
/// through them while they are listed, and their addresses are drawn only
/// on request.
#[gpui::test]
fn devices_are_listed_on_request(cx: &mut TestAppContext) {
    let (workspace, [a, b], cx) = managing(cx, NetworkPolicy::Direct);
    cx.simulate_keystrokes("d");
    let asking = snap(&workspace, cx).devices.expect("the list is open");
    assert_eq!((asking.account, asking.state), (1, "asking"));
    answer_list(&a, Ok(three(false)), cx);
    assert!(
        devices_sent(&b).is_empty(),
        "the other account is not asked"
    );

    let selected = |cx: &mut VisualTestContext| {
        let list = snap(&workspace, cx).devices.expect("the list is open");
        let one = list.devices.iter().find(|device| device.selected);
        one.map(|device| device.device)
    };
    assert_eq!(selected(cx), Some(7), "this device comes first");
    assert!(
        !shows(cx, ".devices.sign_out"),
        "this one is removed instead"
    );
    cx.simulate_keystrokes("j");
    assert_eq!(selected(cx), Some(8));
    assert!(shows(cx, ".devices.sign_out"));
    click(cx, ".devices.device.3");
    assert_eq!(selected(cx), Some(9));
    assert_eq!(snap(&workspace, cx).selected, Some(1), "the account stays");

    let list = snap(&workspace, cx).devices.expect("the list is open");
    assert!(!list.addresses, "hidden at first");
    click(cx, ".devices.addresses");
    let list = snap(&workspace, cx).devices.expect("the list is open");
    assert!(list.addresses);

    // No answer leaves no list to sign devices out from.
    run(cx, devices::Refresh);
    answer_list(&a, Err(NoAnswer), cx);
    let list = snap(&workspace, cx).devices.expect("the list is open");
    assert_eq!((list.state, list.devices.len()), ("failed", 0));

    cx.simulate_keystrokes("escape");
    assert_eq!(snap(&workspace, cx).devices, None);
    assert!(shows(cx, ".account.devices"), "back on the page");
}

/// Whether the device at place `at` of a list is drawn with `mark`.
fn marked(cx: &mut VisualTestContext, at: usize, mark: &str) -> bool {
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let name = format!("device-mark-{at}-{mark}");
    cx.debug_bounds(name.leak()).is_some()
}

/// Each device says who vouches for it, and only one that somebody does is
/// drawn in green. When an identity changes, the open list says so without
/// asking the homeserver, also where the change came before its answer
/// (D1300).
#[gpui::test]
fn an_open_list_says_who_vouches_for_each_device(cx: &mut TestAppContext) {
    let (workspace, [a, _], cx) = managing(cx, NetworkPolicy::Direct);
    let says = |cx: &mut VisualTestContext| {
        let list = snap(&workspace, cx).devices.expect("the list is open");
        let trust = list.devices.iter().map(|device| device.trust);
        trust.collect::<Vec<_>>()
    };
    let told = |event: AccountEvent, cx: &mut VisualTestContext| {
        workspace.update(cx, |ws, cx| ws.account_event(0, event, cx));
        cx.run_until_parked();
    };
    let answer = |trust: [Option<DeviceTrust>; 3], cx: &mut VisualTestContext| {
        let mut asked = devices_sent(&a);
        assert_eq!(asked.len(), 1);
        let Some(DevicesCommand::Marks { done }) = asked.pop() else {
            panic!("the account's store is read, and nothing else")
        };
        let of = [7, 8, 9].map(DeviceKey).into_iter().zip(trust);
        let marks = DeviceMarks {
            trust: of.filter_map(|(key, trust)| Some((key, trust?))).collect(),
            warnings: three(false).warnings,
        };
        done.send(marks).expect("the window waits");
        cx.run_until_parked();
    };
    cx.simulate_keystrokes("d");
    let mut first = devices_sent(&a);
    told(AccountEvent::Device(DeviceStatus::Unverified), cx);
    assert!(devices_sent(&a).is_empty(), "there is no list yet");
    let Some(DevicesCommand::List { done }) = first.pop() else {
        panic!("the homeserver is asked")
    };
    done.send(Ok(three(false))).expect("the window waits");
    cx.run_until_parked();
    assert_eq!(
        says(cx),
        [Some("verified"), Some("not_signed"), Some("not_signed")]
    );
    assert!(marked(cx, 0, "ShieldCheck-Safe"));
    assert!(marked(cx, 1, "ShieldWarning-Careful"));
    answer(
        [
            Some(DeviceTrust::OwnUnverified),
            Some(DeviceTrust::OwnerChanged),
            None,
        ],
        cx,
    );
    assert_eq!(
        says(cx),
        [Some("own_unverified"), Some("owner_changed"), None]
    );
    for at in 0..3 {
        assert!(marked(cx, at, "ShieldWarning-Careful"), "{at}");
    }
    told(AccountEvent::Identities, cx);
    answer([Some(DeviceTrust::Signed), None, None], cx);
    assert_eq!(says(cx), [Some("signed"), None, None]);
    assert!(marked(cx, 0, "Lock-Safe"));
}

/// A device that an action names is the selected one once they are listed,
/// and another account's page closes the list.
#[gpui::test]
fn a_named_device_is_selected(cx: &mut TestAppContext) {
    let (workspace, [a, _], cx) = managing(cx, NetworkPolicy::Direct);
    run(
        cx,
        account::Devices {
            account: Some(1),
            device: Some(9),
        },
    );
    answer_list(&a, Ok(three(false)), cx);
    let list = snap(&workspace, cx).devices.expect("the list is open");
    let selected: Vec<u64> = list
        .devices
        .iter()
        .filter(|d| d.selected)
        .map(|d| d.device)
        .collect();
    assert_eq!(selected, [9]);
    run(cx, manager::Select { account: 2 });
    assert_eq!(snap(&workspace, cx).devices, None);
}

/// However another account comes to be the selected one, the list is not
/// the first one's any more: its buttons would sign out that one's devices.
#[gpui::test]
fn the_list_is_the_selected_accounts(cx: &mut TestAppContext) {
    let (workspace, [a, b], cx) = managing(cx, NetworkPolicy::Direct);
    run(cx, account::Devices::default());
    answer_list(&a, Ok(three(false)), cx);
    run(
        cx,
        account::Devices {
            account: Some(2),
            device: None,
        },
    );
    assert!(devices_sent(&a).is_empty(), "only the one meant is asked");
    answer_list(&b, Ok(three(false)), cx);
    let list = snap(&workspace, cx).devices.expect("the list is open");
    assert_eq!(list.account, 2);
    run(cx, account::Edit { account: Some(1) });
    let now = snap(&workspace, cx);
    assert_eq!((now.selected, now.devices), (Some(1), None));
}

/// Another device is renamed by the dialog this one has, and the list is
/// asked for again.
#[gpui::test]
fn another_device_is_renamed(cx: &mut TestAppContext) {
    let (workspace, [a, _], cx) = managing(cx, NetworkPolicy::Direct);
    run(cx, account::Devices::default());
    answer_list(&a, Ok(three(false)), cx);
    run(cx, devices::SelectNext);
    run(cx, devices::Rename);
    let dialog = snap(&workspace, cx).rename.expect("the dialog is open");
    assert!(dialog.other_device);
    run(cx, rename::Continue);
    run(cx, rename::Generate);
    run(cx, rename::Submit);
    let mut sent = take(&a, |command| match command {
        Command::RenameDevice(rename) => Ok(rename),
        other => Err(Box::new(other)),
    });
    let sent = sent.pop().expect("a rename was asked for");
    assert_eq!(sent.device, Some(DeviceKey(8)));
    sent.done.send(Ok(())).expect("the window waits");
    cx.run_until_parked();
    assert_eq!(snap(&workspace, cx).rename, None);
    answer_list(&a, Ok(three(false)), cx);
}

/// A blank name and none are told apart, as other users can (D545).
#[test]
fn a_blank_name_is_not_called_none() {
    let named = |name: Option<&str>| {
        let mut other = device(8, "", false);
        other.name = name.map(ToOwned::to_owned);
        super::devices_sheet::device_name(&other)
    };
    assert_eq!(named(None), "Device without a name");
    assert_eq!(named(Some("")), "Device with a blank name");
    assert_eq!(named(Some("  ")), "Device with a blank name");
    assert_eq!(named(Some("Phone")), "Phone");
}

/// The end of a rename has the list of its own account asked for again, and
/// not the one of an account the panel went on to (D11).
#[gpui::test]
fn a_rename_asks_no_other_account_for_its_list(cx: &mut TestAppContext) {
    let (workspace, [a, b], cx) = managing(cx, NetworkPolicy::Direct);
    run(
        cx,
        account::Devices {
            account: Some(1),
            device: None,
        },
    );
    answer_list(&a, Ok(three(false)), cx);
    run(cx, devices::SelectNext);
    run(cx, devices::Rename);
    run(cx, rename::Continue);
    run(cx, rename::RemoveName);
    run(cx, rename::ConfirmRemoval);
    let sent = take(&a, |command| match command {
        Command::RemoveDeviceName(removal) => Ok(removal),
        other => Err(Box::new(other)),
    });
    run(cx, rename::Cancel);
    run(
        cx,
        account::Devices {
            account: Some(2),
            device: None,
        },
    );
    answer_list(&b, Ok(three(false)), cx);
    let sent = sent.into_iter().next().expect("a removal was asked for");
    assert_eq!(sent.device, Some(DeviceKey(8)));
    let gone = kyubi_core::device_name::RemovalOutcome::NoName { already: false };
    sent.done.send(gone).expect("the window waits");
    cx.run_until_parked();
    assert_eq!(snap(&workspace, cx).devices.map(|d| d.account), Some(2));
    assert!(devices_sent(&a).is_empty() && devices_sent(&b).is_empty());
}

/// The other devices are signed out after a question and with the password
/// the homeserver wants; then they are listed again.
#[gpui::test]
fn the_other_devices_are_signed_out(cx: &mut TestAppContext) {
    let (workspace, [a, _], cx) = managing(cx, NetworkPolicy::Direct);
    run(cx, account::Devices::default());
    answer_list(&a, Ok(three(false)), cx);
    click(cx, ".devices.sign_out_others");
    let mut deed = begin(&a, cx);
    let ask = DeedAsk::SignOut {
        listed: vec![DeviceKey(7), DeviceKey(8), DeviceKey(9)],
        one: None,
    };
    assert_eq!(deed.ask, ask);
    let question = snap(&workspace, cx).deed.expect("the question is open");
    assert_eq!(
        (question.kind, question.devices, question.stage),
        ("sign_out", 2, "asked")
    );
    assert_eq!(question.warnings, ["keys"]);
    assert!(deed.moves.is_empty(), "nothing before the yes");

    cx.simulate_keystrokes("enter");
    assert!(matches!(
        deed.moves.try_recv(),
        Ok(DeedMove::Confirm { .. })
    ));
    tell(&deed, DeedStage::Sent, cx);
    // What is out cannot be taken back.
    run(cx, deed::Cancel);
    assert!(snap(&workspace, cx).deed.is_some());
    assert!(deed.moves.is_empty());

    tell(&deed, DeedStage::Password { wrong: false }, cx);
    let field = deed_field(&workspace, cx);
    type_in(field.clone(), "synthetic", cx);
    cx.simulate_keystrokes("enter");
    assert!(matches!(deed.moves.try_recv(), Ok(DeedMove::Password(_))));
    let left = cx.update(|_, cx| field.unwrap().read(cx).value().to_string());
    assert_eq!(left, "", "the window keeps no password");
    tell(&deed, DeedStage::SentWithPassword, cx);
    tell(&deed, DeedStage::Ended(DeedOutcome::Done), cx);
    assert_eq!(snap(&workspace, cx).deed, None);
    answer_list(&a, Ok(three(false)), cx);
}

/// An actor that ends while a request is out may have had it done: that is
/// told as unknown, and going back asks for the devices again.
#[gpui::test]
fn a_lost_answer_is_told_as_unknown(cx: &mut TestAppContext) {
    let (workspace, [a, _], cx) = managing(cx, NetworkPolicy::Direct);
    run(cx, account::Devices::default());
    answer_list(&a, Ok(three(false)), cx);
    run(cx, devices::SelectNext);
    run(cx, devices::SignOut);
    let deed = begin(&a, cx);
    assert!(matches!(
        &deed.ask,
        DeedAsk::SignOut { one, .. } if *one == Some(DeviceKey(8))
    ));
    run(cx, deed::Confirm);
    tell(&deed, DeedStage::Sent, cx);
    drop(deed);
    cx.run_until_parked();
    let question = snap(&workspace, cx).deed.expect("the question stays");
    assert_eq!(question.stage, "unknown");
    run(cx, deed::Cancel);
    assert_eq!(snap(&workspace, cx).deed, None);
    answer_list(&a, Ok(three(false)), cx);
}

/// From the yes on the question stays, also before the actor has said that
/// the request is out.
#[gpui::test]
fn a_yes_cannot_be_taken_back(cx: &mut TestAppContext) {
    let (workspace, [a, _], cx) = managing(cx, NetworkPolicy::Direct);
    run(cx, account::Deactivate);
    let mut deed = begin(&a, cx);
    let field = deed_field(&workspace, cx);
    type_in(field, "deactivate", cx);
    cx.simulate_keystrokes("enter escape enter");
    assert!(matches!(
        deed.moves.try_recv(),
        Ok(DeedMove::Confirm { .. })
    ));
    assert!(deed.moves.is_empty(), "neither taken back nor said twice");
    assert!(snap(&workspace, cx).deed.is_some());
    // The core says whether the yes counted; if not, it can be closed.
    tell(&deed, DeedStage::Asked, cx);
    run(cx, deed::Cancel);
    assert_eq!(snap(&workspace, cx).deed, None);
}

/// A panel that goes takes its question with it, but not the request that
/// is out: the account is not changed before the answer, which is told.
#[gpui::test]
fn a_request_outlives_its_panel(cx: &mut TestAppContext) {
    let ends = [
        (Some(DeedStage::Ended(DeedOutcome::Done)), "is deactivated"),
        (
            Some(DeedStage::Password { wrong: false }),
            "Nothing was done",
        ),
        (None, "No clear answer"),
    ];
    for (end, words) in ends {
        let mut cx = cx.clone();
        let (workspace, [a, _], cx) = managing(&mut cx, NetworkPolicy::Direct);
        run(cx, account::Deactivate);
        let deed = begin(&a, cx);
        let field = deed_field(&workspace, cx);
        type_in(field, "deactivate", cx);
        cx.simulate_keystrokes("enter");
        tell(&deed, DeedStage::Sent, cx);
        run(cx, crate::actions::Close);
        let changing = |cx: &mut VisualTestContext| {
            cx.update(|_, cx| {
                let ws = workspace.read(cx);
                assert!(ws.account_page.deeds.is_empty(), "its panel is gone");
                (ws.account_changes(0), ws.account_changes(1))
            })
        };
        assert_eq!(changing(cx), (true, false));
        match end {
            Some(stage) => tell(&deed, stage, cx),
            None => drop(deed),
        }
        cx.run_until_parked();
        assert_eq!(changing(cx), (false, false));
        let said = cx.update(|_, cx| {
            let ws = workspace.read(cx);
            let line = ws.status.as_ref().or(ws.notice.as_ref());
            line.map(ToString::to_string)
        });
        let said = said.unwrap_or_default();
        assert!(said.contains(words), "{said:?} for {end:?}");
    }
}

/// Devices of an account that was logged in with OAuth are signed out on
/// the homeserver's page, which an account over Tor never opens.
#[gpui::test]
fn an_oauth_account_goes_to_its_servers_page(cx: &mut TestAppContext) {
    let (workspace, [a, _], cx) = managing(cx, NetworkPolicy::Tor);
    run(cx, account::Devices::default());
    answer_list(&a, Ok(three(true)), cx);
    assert!(!shows(cx, ".devices.sign_out_others"));
    click(cx, ".devices.manage_on_page");
    let page = |cx: &mut VisualTestContext| snap(&workspace, cx).devices.and_then(|d| d.page);
    assert_eq!(page(cx), Some("asking"));
    match devices_sent(&a).pop() {
        Some(DevicesCommand::Page {
            page: PageFor::Devices,
            done,
        }) => done
            .send(Ok(Some("https://account.example.org/devices".to_owned())))
            .expect("the window waits"),
        other => panic!("not a page: {other:?}"),
    }
    cx.run_until_parked();
    assert_eq!(page(cx), Some("show_only"));
    assert!(!shows(cx, ".devices.open_page"));
    run(cx, devices::OpenPage);
    assert!(status(&workspace, cx).is_some_and(|s| s.starts_with("Refused")));
    assert_eq!(cx.opened_url(), None);
}

/// A deactivation is asked for in the account manager alone. What was typed
/// goes to the core as it is, with the box as it stands; nothing here is
/// deleted, and removing the account afterwards is asked for by itself.
#[gpui::test]
fn a_deactivation_is_typed_and_deletes_nothing_here(cx: &mut TestAppContext) {
    let (workspace, [a, b], cx) = managing(cx, NetworkPolicy::Direct);
    click(cx, ".account.deactivate");
    let mut deed = begin(&a, cx);
    assert_eq!(deed.ask, DeedAsk::Deactivate);
    assert!(deeds_sent(&b).is_empty());

    cx.simulate_keystrokes("enter");
    assert!(matches!(
        deed.moves.try_recv(),
        Ok(DeedMove::Confirm { typed, erase: false }) if typed.is_empty()
    ));
    tell(&deed, DeedStage::Asked, cx);
    let missing = |cx: &mut VisualTestContext| {
        let p = panel(&workspace, cx);
        cx.update(|_, cx| workspace.read(cx).account_page.deeds[&p].unanswered)
    };
    assert!(missing(cx), "it says that the word is missing");
    let field = deed_field(&workspace, cx);
    type_in(field, "deactivate", cx);
    assert!(!missing(cx), "until something is typed");
    cx.simulate_keystrokes("alt-e");
    assert!(snap(&workspace, cx).deed.is_some_and(|d| d.erase));
    cx.simulate_keystrokes("enter");
    assert!(matches!(
        deed.moves.try_recv(),
        Ok(DeedMove::Confirm { typed, erase: true }) if typed == "deactivate"
    ));
    tell(&deed, DeedStage::Sent, cx);
    // Meanwhile the account is not reconnected or removed.
    run(cx, account::Remove { account: Some(1) });
    assert_eq!(snap(&workspace, cx).removal, None);
    tell(&deed, DeedStage::Ended(DeedOutcome::Done), cx);
    let question = snap(&workspace, cx).deed.expect("it says so");
    assert_eq!(question.stage, "done");
    assert!(!cx.update(|_, cx| workspace.read(cx).accounts[0].removed));

    click(cx, ".deed.forget_here");
    let removal = snap(&workspace, cx).removal.expect("removing asks too");
    assert_eq!((removal.kind, removal.stage), ("forget_locally", "confirm"));
}

/// Where the homeserver's page deactivates the account, the question leads
/// there and takes no word.
#[gpui::test]
fn an_oauth_account_is_deactivated_on_its_servers_page(cx: &mut TestAppContext) {
    let (workspace, [a, _], cx) = managing(cx, NetworkPolicy::Direct);
    run(cx, account::Deactivate);
    let deed = deeds_sent(&a).pop().expect("the actor is asked");
    let _heard = deed.begun.send(Err(NoDeed::ByPage));
    cx.run_until_parked();
    let asked = devices_sent(&a).pop();
    assert!(matches!(
        asked,
        Some(DevicesCommand::Page {
            page: PageFor::Deactivation,
            ..
        })
    ));
    assert!(deed_field(&workspace, cx).is_none());
    assert!(!shows(cx, ".deed.confirm"));
    drop(asked);
    cx.run_until_parked();
    let page = snap(&workspace, cx).deed.and_then(|d| d.page);
    assert_eq!(page, Some("failed"));
    run(cx, deed::Cancel);
    assert_eq!(snap(&workspace, cx).deed, None);
}

/// The deactivation does nothing outside the account manager, so that no
/// key or menu elsewhere leads to it.
#[gpui::test]
fn a_deactivation_starts_in_the_account_manager_alone(cx: &mut TestAppContext) {
    let (a, sent) = keeping(AcctId::new_random());
    let (workspace, cx) = workspace_of(cx, vec![a]);
    run(cx, account::Deactivate);
    assert!(deeds_sent(&sent).is_empty());
    let open = cx.update(|_, cx| workspace.read(cx).account_page.deeds.len());
    assert_eq!(open, 0);
}

/// The form begins at the connection the account has, goes through the
/// others by key and click, wants an address where there is one, and
/// changes nothing where it cannot.
#[gpui::test]
fn the_connection_form_says_what_it_would_do(cx: &mut TestAppContext) {
    let (workspace, _, cx) = managing(cx, NetworkPolicy::Direct);
    cx.simulate_keystrokes("c");
    let form = |cx: &mut VisualTestContext| snap(&workspace, cx).connection;
    let open = form(cx).expect("the form is open");
    assert_eq!(
        (open.account, open.now, open.connection),
        (1, "direct", "direct")
    );
    cx.simulate_keystrokes("alt-c");
    assert_eq!(form(cx).unwrap().connection, "tor");
    run(
        cx,
        connection::UseConnection {
            connection: Connection::Proxy,
        },
    );
    let proxy = form(cx).unwrap();
    assert_eq!((proxy.connection, proxy.endpoint_chars), ("proxy", Some(0)));
    cx.simulate_keystrokes("enter");
    assert!(form(cx).unwrap().problem, "the address is missing");
    let p = panel(&workspace, cx);
    let field = cx.update(|_, cx| workspace.read(cx).account_page.connecting.get(&p)?.field());
    type_in(field, "http://proxy.invalid:3128", cx);
    // This window has no accounts to restart.
    cx.simulate_keystrokes("enter");
    assert!(form(cx).unwrap().problem);
    let policy = cx.update(|_, cx| workspace.read(cx).accounts[0].policy);
    assert_eq!(policy, NetworkPolicy::Direct);
    cx.simulate_keystrokes("escape");
    assert_eq!(form(cx), None);
}

/// One thing is open at a time: a form or a question keeps the others shut.
#[gpui::test]
fn one_question_is_open_at_a_time(cx: &mut TestAppContext) {
    let (workspace, [a, _], cx) = managing(cx, NetworkPolicy::Direct);
    run(cx, account::Connection::default());
    run(cx, account::Remove::default());
    run(cx, account::Devices::default());
    run(cx, manager::RenameDevice);
    run(cx, manager::ForgetAccount);
    run(cx, account::Deactivate);
    run(cx, super::add_account::actions::Add);
    let now = snap(&workspace, cx);
    assert!(now.connection.is_some());
    assert!(now.rename.is_none() && now.removal.is_none() && now.add.is_none());
    assert!(now.devices.is_none() && now.deed.is_none());
    assert!(devices_sent(&a).is_empty() && deeds_sent(&a).is_empty());
}

/// An account that gets another actor keeps its place and its open room.
/// The new actor is asked for the room again, the other account for
/// nothing.
#[gpui::test]
fn open_tabs_go_on_with_the_new_actor(cx: &mut TestAppContext) {
    let (workspace, [a, b], cx) = managing(cx, NetworkPolicy::Direct);
    let (acct, open) = workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
        (ws.accounts[0].acct, ws.layout.panels().len())
    });
    cx.run_until_parked();
    let rooms = |sent: &Sent| {
        take(sent, |command| match command {
            Command::OpenTimeline { room, .. } => Ok(room),
            other => Err(Box::new(other)),
        })
    };
    assert_eq!(rooms(&a), [RoomKey(1)]);
    b.lock().unwrap().clear();

    let (next, next_sent) = keeping(acct);
    workspace.update(cx, |ws, cx| {
        let next = Next {
            why: For::Change,
            handle: next,
            policy: NetworkPolicy::Tor,
            state: AccountState::Starting,
            enabled: true,
            held: false,
            unsaved: false,
        };
        let running = OlderPhotos {
            running: true,
            ..OlderPhotos::default()
        };
        ws.older_photos_counted(0, running, cx);
        ws.take_over(0, next, cx);
        assert_eq!(ws.older_photos(0), None, "the actor's check ended with it");
    });
    cx.run_until_parked();
    assert_eq!(rooms(&next_sent), [RoomKey(1)], "asked again");
    assert!(b.lock().unwrap().is_empty(), "nobody else hears of it");
    workspace.update(cx, |ws, _| {
        assert_eq!(ws.accounts[0].policy, NetworkPolicy::Tor);
        assert_eq!(ws.accounts[0].state, AccountState::Starting);
        assert_eq!(ws.layout.panels().len(), open);
        assert_eq!(ws.accounts[0].rooms.len(), 1, "shown until the new list");
    });
    // The new actor's list of rooms takes the old one's place.
    workspace.update(cx, |ws, cx| {
        let none = AccountEvent::Rooms(Vec::new());
        ws.account_event(0, none, cx);
        assert!(ws.accounts[0].rooms.is_empty());
    });
}

/// Another actor reads who asks to join anew, and tells of nobody where
/// nobody is left: what the old one told is not shown any more.
#[gpui::test]
fn another_actor_starts_with_no_requests(cx: &mut TestAppContext) {
    let (workspace, _, cx) = managing(cx, NetworkPolicy::Direct);
    workspace.update(cx, |ws, cx| {
        let list = RoomRequests {
            room: RoomKey(1),
            shared: 1,
            people: Vec::new(),
            told: Vec::new(),
            total: 1,
            start: true,
            notices: None,
        };
        ws.account_event(0, AccountEvent::Requests(list), cx);
        assert_eq!(ws.requests().len(), 1);
        let (handle, _) = keeping(ws.accounts[0].acct);
        let next = Next {
            why: For::Change,
            handle,
            policy: NetworkPolicy::Direct,
            state: AccountState::Starting,
            enabled: true,
            held: false,
            unsaved: false,
        };
        ws.take_over(0, next, cx);
        assert_eq!(ws.requests().len(), 0);
    });
}

/// What the old actor still says after another took its place is not
/// heard.
#[gpui::test]
fn the_old_actor_is_not_heard_any_more(cx: &mut TestAppContext) {
    let (workspace, _, cx) = managing(cx, NetworkPolicy::Direct);
    let (old, events) = tokio::sync::mpsc::unbounded_channel();
    workspace.update(cx, |_, cx| {
        cx.spawn(async move |this, cx| super::drain_events(&this, cx, 0, events).await)
            .detach();
    });
    cx.run_until_parked();
    let acct = workspace.update(cx, |ws, _| ws.accounts[0].acct);
    let (next, _) = keeping(acct);
    workspace.update(cx, |ws, cx| {
        let next = Next {
            why: For::Change,
            handle: next,
            policy: NetworkPolicy::Tor,
            state: AccountState::Starting,
            enabled: true,
            held: false,
            unsaved: false,
        };
        ws.take_over(0, next, cx);
    });
    let _sent = old.send(AccountEvent::State(AccountState::Stopped));
    cx.run_until_parked();
    let state = workspace.update(cx, |ws, _| ws.accounts[0].state);
    assert_eq!(state, AccountState::Starting);
}

/// An account that a change left stopped says so, and offers the way back
/// that the user has to ask for (AE-3).
#[gpui::test]
fn an_account_left_stopped_waits_for_the_user(cx: &mut TestAppContext) {
    let (workspace, _, cx) = managing(cx, NetworkPolicy::Direct);
    assert!(!shows(cx, ".account.connect_as_before"));
    workspace.update(cx, |ws, cx| ws.stayed_stopped(0, cx));
    cx.run_until_parked();
    let now = snap(&workspace, cx);
    assert!(now.left_stopped && !now.reconnecting);
    assert!(shows(cx, ".account.connect_as_before"));
    assert!(status(&workspace, cx).is_some_and(|s| s.contains("not connected")));
}

/// Once kyubi's own Tor gave up, the page of an account that uses it says so
/// and has the button that starts it again; another account's has none.
#[gpui::test]
fn tor_that_gave_up_is_started_from_the_page(cx: &mut TestAppContext) {
    let (workspace, _, cx) = managing(cx, NetworkPolicy::Tor);
    assert!(!shows(cx, ".account.restart_tor"));
    for (policy, offered) in [
        (NetworkPolicy::Tor, true),
        (NetworkPolicy::TorExternal, false),
        (NetworkPolicy::Direct, false),
    ] {
        workspace.update(cx, |ws, cx| {
            ws.accounts[0].policy = policy;
            ws.tor_for_tests = Some(kyubi_matrix::account::tor_service::TorStatus::GaveUp {
                maybe_outdated: false,
            });
            cx.notify();
        });
        cx.run_until_parked();
        assert_eq!(shows(cx, ".account.restart_tor"), offered, "{policy:?}");
    }
}

/// What the status line says of an account's new actor is what it was asked
/// for: "as before" may be a direct connection, and is no word about Tor.
#[gpui::test]
fn a_new_actor_is_told_as_what_it_is_for(cx: &mut TestAppContext) {
    let (workspace, _, cx) = managing(cx, NetworkPolicy::Direct);
    for (why, tor) in [
        (For::Change, false),
        (For::Circuits, true),
        (For::AsBefore, false),
    ] {
        let said = workspace.update(cx, |ws, cx| {
            let (handle, _) = keeping(ws.accounts[0].acct);
            let next = Next {
                why,
                handle,
                policy: NetworkPolicy::Direct,
                state: AccountState::Starting,
                enabled: true,
                held: false,
                unsaved: false,
            };
            ws.take_over(0, next, cx);
            ws.notice.as_deref().map_or_default(str::to_owned)
        });
        assert_eq!(said.contains("Tor"), tor, "{said:?} for {why:?}");
    }
}

/// An actor that comes for an account that was removed meanwhile is stopped.
#[gpui::test]
fn an_actor_for_a_removed_account_is_stopped(cx: &mut TestAppContext) {
    let (workspace, _, cx) = managing(cx, NetworkPolicy::Direct);
    let sent = workspace.update(cx, |ws, cx| {
        let (handle, sent) = keeping(ws.accounts[0].acct);
        ws.accounts[0].removed = true;
        let next = Next {
            why: For::AsBefore,
            handle,
            policy: NetworkPolicy::Direct,
            state: AccountState::Starting,
            enabled: true,
            held: false,
            unsaved: false,
        };
        ws.take_over(0, next, cx);
        sent
    });
    let sent = sent.lock().unwrap();
    assert!(matches!(sent.as_slice(), [Command::Stop { .. }]));
}

/// While an account is not where the user wanted it, the browser counts as
/// going around its connection; and it is not started while something else
/// changes it.
#[gpui::test]
fn an_unsettled_account_opens_nothing(cx: &mut TestAppContext) {
    let (workspace, [a, _], cx) = managing(cx, NetworkPolicy::Direct);
    workspace.update(cx, |ws, cx| {
        ws.stayed_stopped(0, cx);
        assert_eq!(ws.panel_policy(0, cx), PanelPolicy::Unknown);
        assert!(!matches!(
            ws.policy_it_has(0, cx),
            PanelPolicy::Known {
                policy: NetworkPolicy::Tor,
                ..
            }
        ));
    });
    run(cx, account::Deactivate);
    let _deed = begin(&a, cx);
    let refused = workspace.update(cx, |ws, cx| ws.start_stopped(0, cx));
    let why = refused.expect_err("a question about it is open");
    assert!(why.contains("another change"), "{why}");
}
