// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of the privacy dashboard (`privacy.rs`, D590 to D593): it
//! lists what the core finds in what the window knows and asks no
//! homeserver by itself; a check asks one account, and checking all lets
//! the accounts take turns; addresses are drawn only while the user shows
//! them; a dismissal holds, is saved, and is taken back; and each button
//! does what it says to the right account.

use std::rc::Rc;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use eyeball_im::VectorDiff;
use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext};
use kyubi_core::account_edit::SignOutWarnings;
use kyubi_core::egress::NetworkPolicy;
use kyubi_core::exposure::TraceKind;
use kyubi_core::privacy_audit::{DeviceName, Elsewhere};
use kyubi_core::storage::SecretStore;
use kyubi_matrix::account::actor::{AccountEvent, AccountHandle, AccountState, ActorGone, Command};
use kyubi_matrix::account::devices::{
    DeviceKey, DeviceList, DevicesCommand, ListedDevice, NoAnswer,
};
use kyubi_matrix::account::downloads::FileKey;
use kyubi_matrix::account::exposure::{Bound, Checked, ExposureCommand, OwnDevice};
use kyubi_matrix::account::file_facts::{
    FileAnswer, FileFacts, Found, OlderPhotos, OlderPhotosAsk,
};
use kyubi_matrix::account::linked::{LinkFacts, Links};
use kyubi_matrix::account::room_settings::OwnPlace;
use kyubi_matrix::account::rows::{Membership, RoomKey};
use kyubi_matrix::key_pool::FAN_OUT_MAX_GAP_MS;
use kyubi_matrix::storage::AcctId;
use kyubi_settings::rooms::RoomsText;
use kyubi_settings::store::AccountInfo;
use tokio::sync::oneshot;

use super::super::account_manager::ManagerSnap;
use super::super::file_facts::actions::{CheckOlderPhotos, StopCheckingPhotos};
use super::super::privacy::actions::{
    Check, CheckAll, Dismiss, Fix, MarkHomeNetwork, OpenDashboard, Select, SetFilter, SeverityArg,
    ShowAccount, ToggleAddress, ToggleAddresses, ToggleDismissed, WayArg,
};
use super::super::privacy::{PrivacySnap, account_number};
use super::super::session_file::Dismissals;
use super::super::stage_tests::Config;
use super::super::tasks::phase_name;
use super::super::{PanelKind, SettingsOf, Workspace};
use super::file_facts::{holds, photo};
use super::{click, workspace_of};
use crate::at_rest::KeysGlobal;
use crate::settings::SettingsGlobal;
use crate::settings_editor::Tab;
use crate::snapshot::ModelSnap;
use crate::views::ViewKind;

/// A time the answers here are near, in milliseconds.
const NOON: u64 = 1_766_000_000_000;

/// The address a homeserver saw, from the block for documentation.
const ADDRESS: &str = "203.0.113.7";

/// What an account was asked that sends something or changes something.
#[derive(Default)]
struct Asked {
    checks: Vec<oneshot::Sender<Checked>>,
    clears: Vec<oneshot::Sender<bool>>,
    resets: Vec<(String, Vec<OwnPlace>, oneshot::Sender<usize>)>,
    /// What was asked about its older photos.
    photos: Vec<OlderPhotosAsk>,
    /// The files whose message was looked for, which is gone.
    located: Vec<FileKey>,
    /// The account manager's questions for the devices.
    lists: Vec<oneshot::Sender<Result<DeviceList, NoAnswer>>>,
    /// How often its store was read.
    reads: usize,
    /// What its store has beside this device.
    store: Vec<OwnDevice>,
}

type Log = Arc<Mutex<Asked>>;

/// An actor whose store has one device, this one, and which keeps what it
/// is asked to send.
struct Exposed {
    acct: AcctId,
    asked: Log,
}

impl AccountHandle for Exposed {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        let mut asked = self.asked.lock().unwrap_or_else(PoisonError::into_inner);
        match command {
            Command::Exposure(ExposureCommand::Read { done }) => {
                asked.reads += 1;
                let mut store = vec![device(1)];
                store.extend(asked.store.iter().cloned());
                let _told = done.send(store);
            }
            Command::Exposure(ExposureCommand::Check { done }) => asked.checks.push(done),
            Command::OlderPhotos(ask) => asked.photos.push(ask),
            Command::LocateFile { file, done, .. } => {
                asked.located.push(file);
                let _told = done.send(None);
            }
            Command::Devices(DevicesCommand::List { done }) => asked.lists.push(done),
            Command::Exposure(ExposureCommand::ClearTimeZone { done }) => asked.clears.push(done),
            Command::RestoreRoomSetting { key, rooms, done } => {
                asked.resets.push((key, rooms, done));
            }
            _ => {}
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

/// This device: without a name, and signed.
fn device(key: u64) -> OwnDevice {
    OwnDevice {
        key,
        named: key,
        name: None,
        kind: DeviceName::Unnamed,
        seen: None,
        address: None,
        this: key == 1,
        signed: Some(true),
    }
}

/// What a homeserver answers that has nothing to tell.
fn nothing() -> Checked {
    Checked {
        at: NOON,
        devices: Some(vec![OwnDevice {
            seen: Some(NOON),
            address: Some(ADDRESS.to_owned()),
            ..device(1)
        }]),
        stored: vec![device(1)],
        time_zone: Some(false),
        bound: Some(Vec::new()),
    }
}

/// Accounts with nothing in common, but for the display name of the first
/// two where `named`.
fn links(count: u64, named: bool) -> Links {
    Links {
        accounts: (0..count)
            .map(|at| LinkFacts {
                server: 100 + at,
                address: None,
                name: Some(if named && at < 2 { 7 } else { 200 + at }),
            })
            .collect(),
        ..Links::default()
    }
}

/// A window with `links`, an account for each, the dashboard open in it.
fn window(
    cx: &mut TestAppContext,
    links: Links,
) -> (Entity<Workspace>, Vec<Log>, &mut VisualTestContext) {
    let logs: Vec<Log> = links.accounts.iter().map(|_| Log::default()).collect();
    let handles = logs.iter().map(|asked| {
        Arc::new(Exposed {
            acct: AcctId::new_random(),
            asked: Arc::clone(asked),
        }) as Arc<dyn AccountHandle>
    });
    let (workspace, cx) = workspace_of(cx, handles.collect());
    workspace.update(cx, |ws, _| ws.privacy.links = Some(links));
    act(cx, OpenDashboard);
    settle(cx);
    (workspace, logs, cx)
}

/// Lets the pause before the list is made again pass.
fn settle(cx: &mut VisualTestContext) {
    wait(cx, 600);
}

fn wait(cx: &mut VisualTestContext, ms: u32) {
    cx.executor()
        .advance_clock(Duration::from_millis(u64::from(ms)));
    cx.run_until_parked();
}

fn act(cx: &mut VisualTestContext, action: impl gpui::Action) {
    cx.dispatch_action(action);
    cx.run_until_parked();
}

/// What was asked since the last look.
fn asked(log: &Log) -> Asked {
    let mut asked = log.lock().unwrap_or_else(PoisonError::into_inner);
    let store = asked.store.clone();
    std::mem::replace(
        &mut *asked,
        Asked {
            store,
            ..Asked::default()
        },
    )
}

/// Answers the one check that `log` waits for.
fn answer(log: &Log, answer: Checked, cx: &mut VisualTestContext) {
    let mut checks = asked(log).checks;
    assert_eq!(checks.len(), 1, "one check was asked");
    let check = checks.pop().expect("a check");
    assert!(check.send(answer).is_ok(), "the window waits");
    cx.run_until_parked();
}

fn snap(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> PrivacySnap {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        let panel = ws.layout.find(ViewKind::PrivacyDashboard.key());
        match ws.panel_model(panel.expect("the dashboard is open"), cx) {
            Some(ModelSnap::Privacy(snap)) => snap,
            other => panic!("no dashboard: {other:?}"),
        }
    })
}

/// The findings, each as its severity, kind and accounts.
fn found(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<String> {
    let findings = snap(workspace, cx).findings;
    findings
        .iter()
        .map(|f| format!("{} {} {:?}", f.severity, f.kind, f.accounts))
        .collect()
}

/// The number of the only finding of `kind`.
fn number(workspace: &Entity<Workspace>, cx: &mut VisualTestContext, kind: &str) -> u64 {
    let findings = snap(workspace, cx).findings;
    let finding = findings.iter().find(|f| f.kind == kind);
    finding.expect("it is listed").number
}

fn pick(workspace: &Entity<Workspace>, cx: &mut VisualTestContext, kind: &str) {
    let finding = Some(number(workspace, cx, kind));
    act(
        cx,
        Select {
            account: None,
            finding,
        },
    );
}

fn status(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> String {
    cx.update(|_, cx| {
        let line = workspace.read(cx).status.as_ref();
        line.map_or_default(|line| line.text().to_string())
    })
}

/// Opening it sends nothing. It lists what the accounts have in common, and
/// the window bar's button counts the High findings that are open.
#[gpui::test]
fn opening_it_asks_no_homeserver(cx: &mut TestAppContext) {
    let (workspace, logs, cx) = window(cx, links(2, true));
    assert_eq!(found(&workspace, cx), ["Info name [1, 2]"]);
    let shown = snap(&workspace, cx);
    assert_eq!(shown.high, 0);
    assert!(shown.accounts.iter().all(|a| a.checked == "never"));
    for log in &logs {
        let asked = asked(log);
        assert_eq!(asked.checks.len() + asked.clears.len(), 0);
    }
    let plain = cx.debug_bounds("kyubi.bar.privacy");
    let plain = plain.expect("the window bar has the button").size.width;

    workspace.update(cx, |ws, cx| {
        let mut elsewhere = links(2, true);
        elsewhere.elsewhere = Elsewhere {
            servers: vec![300],
            addresses: Vec::new(),
            names: vec![7],
        };
        ws.privacy.links = Some(elsewhere);
        ws.privacy_changed(cx);
    });
    settle(cx);
    assert_eq!(found(&workspace, cx), ["High name [1, 2]"]);
    assert_eq!(snap(&workspace, cx).high, 1);
    // The button lists what it counts, whatever was listed before.
    act(
        cx,
        SetFilter {
            severity: SeverityArg::Info,
        },
    );
    act(cx, ShowAccount { account: Some(2) });
    let button = cx.debug_bounds("kyubi.bar.privacy");
    let button = button.expect("the window bar has the button");
    assert!(button.size.width > plain, "it has a number too");
    assert_eq!(button.top(), gpui::px(0.), "as high as the bar (D812)");
    cx.simulate_click(button.center(), Modifiers::none());
    cx.run_until_parked();
    let shown = snap(&workspace, cx);
    assert_eq!((shown.severity, shown.account), ("high", None));
    assert_eq!(found(&workspace, cx), ["High name [1, 2]"]);
}

/// The hidden address says what it is, and a press on it or `v` shows the
/// one of that account alone, and hides it again.
#[gpui::test]
fn a_press_on_the_dots_shows_that_address(cx: &mut TestAppContext) {
    let (workspace, logs, cx) = window(cx, links(2, false));
    act(cx, ToggleAddress { account: Some(2) });
    assert_eq!(
        status(&workspace, cx),
        "Refused: no address of this account is known"
    );
    for (account, log) in [(1, &logs[0]), (2, &logs[1])] {
        act(
            cx,
            Check {
                account: Some(account),
            },
        );
        answer(log, nothing(), cx);
    }
    let shown = |cx: &mut VisualTestContext| {
        let accounts = snap(&workspace, cx).accounts;
        accounts.iter().map(|a| a.shows_address).collect::<Vec<_>>()
    };
    let panel = workspace.read_with(cx, |ws, _| ws.layout.focused_panel().raw());
    let press = |cx: &mut VisualTestContext| {
        // The name of an element's selector lives as long as the program.
        let id = format!("kyubi.panel.privacy_dashboard.{panel}.address.2");
        let dots = cx.debug_bounds(String::leak(id)).expect("it is drawn");
        cx.simulate_click(dots.center(), Modifiers::none());
        cx.run_until_parked();
    };
    let tree = |cx: &mut VisualTestContext| {
        let tree = cx.update(|window, _| window.debug_a11y_tree_json());
        tree.expect("a tree")
    };
    assert!(tree(cx).contains("Show the IP address"));
    press(cx);
    assert_eq!(shown(cx), [false, true]);
    assert!(tree(cx).contains("Hide the IP address"));
    assert!(
        !snap(&workspace, cx).shows_addresses,
        "not of every account"
    );
    cx.simulate_keystrokes("v");
    cx.run_until_parked();
    assert_eq!(shown(cx), [false, false]);
    cx.simulate_keystrokes("shift-v");
    cx.run_until_parked();
    assert_eq!(shown(cx), [true, true]);
    press(cx);
    assert_eq!(shown(cx), [true, false]);
}

/// What one account shares with another profile shows less while it is
/// paused (D594), so its finding offers that, but not to an account that
/// rests already.
#[gpui::test]
fn a_finding_across_profiles_offers_a_pause(cx: &mut TestAppContext) {
    let mut across = links(1, true);
    across.elsewhere.names = vec![7];
    let (workspace, _logs, cx) = window(cx, across);
    assert_eq!(found(&workspace, cx), ["High name [1]"]);
    let ways = |ws: &Workspace| -> Vec<WayArg> {
        let ways = ws.privacy_ways(&ws.privacy.report.rows[0]);
        ways.into_iter().map(|(way, _)| way).collect()
    };
    workspace.update(cx, |ws, _| {
        assert_eq!(ways(ws), [WayArg::Pause]);
        ws.accounts[0].state = AccountState::Paused;
        assert_eq!(ways(ws), []);
    });
}

/// It opens where a click opens things, in the group of the room last
/// looked at (D205), and makes no split.
#[gpui::test]
fn it_opens_as_the_preview(cx: &mut TestAppContext) {
    let (workspace, _logs, cx) = window(cx, links(1, false));
    cx.update(|_, cx| {
        let layout = &workspace.read(cx).layout;
        let panel = layout.find(ViewKind::PrivacyDashboard.key());
        let panel = panel.expect("the dashboard is open");
        assert!(layout.is_preview(panel));
        assert_eq!(layout.focused_panel(), panel);
    });
}

/// A check asks the selected account alone. What comes is listed, the
/// address is hidden until the user shows it and again when the window
/// loses the focus or shows another profile, and it is never in the snapshot.
#[gpui::test]
fn a_check_asks_one_account_and_hides_its_address(cx: &mut TestAppContext) {
    let (workspace, logs, cx) = window(cx, links(2, false));
    act(cx, Check::default());
    assert_eq!(status(&workspace, cx), "Refused: no account is selected");
    act(
        cx,
        Select {
            account: Some(2),
            finding: None,
        },
    );
    cx.simulate_keystrokes("c");
    cx.run_until_parked();
    assert_eq!(snap(&workspace, cx).accounts[1].checked, "asking");
    assert_eq!(asked(&logs[0]).checks.len(), 0);
    // A second one while it is asked is refused.
    act(cx, Check { account: Some(2) });
    let told = Checked {
        time_zone: Some(true),
        bound: Some(vec![Bound {
            phone: true,
            address: "+81 3 0000 0000".to_owned(),
        }]),
        ..nothing()
    };
    answer(&logs[1], told, cx);
    assert_eq!(
        found(&workspace, cx),
        ["High time_zone [2]", "Info bound [2]"]
    );
    let shown = snap(&workspace, cx);
    assert_eq!(shown.accounts[1].checked, "done");
    assert!(!format!("{shown:?}").contains(ADDRESS));

    assert!(!shown.shows_addresses);
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    act(cx, ToggleAddresses);
    assert!(snap(&workspace, cx).shows_addresses);
    cx.deactivate_window();
    cx.run_until_parked();
    assert!(!snap(&workspace, cx).shows_addresses, "hidden again");
    // And when another profile takes the window (B1710).
    act(cx, ToggleAddresses);
    workspace.update_in(cx, Workspace::step_back);
    workspace.update_in(cx, Workspace::come_forward);
    cx.run_until_parked();
    assert!(!snap(&workspace, cx).shows_addresses, "hidden again");
}

/// Where the homeserver leaves a part out, what it said of it before stays.
#[gpui::test]
fn a_part_that_did_not_come_stays_as_it_was(cx: &mut TestAppContext) {
    let (workspace, logs, cx) = window(cx, links(1, false));
    act(cx, Check { account: None });
    let zone = Checked {
        time_zone: Some(true),
        ..nothing()
    };
    answer(&logs[0], zone, cx);
    act(cx, Check { account: None });
    let failed = Checked {
        devices: None,
        time_zone: None,
        bound: None,
        ..nothing()
    };
    answer(&logs[0], failed, cx);
    assert_eq!(found(&workspace, cx), ["High time_zone [1]"]);
    assert_eq!(snap(&workspace, cx).accounts[0].checked, "part");
    // One that never answers is no answer either.
    act(cx, Check { account: None });
    drop(asked(&logs[0]));
    cx.run_until_parked();
    assert_eq!(snap(&workspace, cx).accounts[0].checked, "part");
}

/// "Check all" asks the connected accounts one after another, never two at
/// once, each after a pause.
#[gpui::test]
fn checking_all_lets_the_accounts_take_turns(cx: &mut TestAppContext) {
    let (workspace, logs, cx) = window(cx, links(3, false));
    workspace.update(cx, |ws, cx| {
        let away = AccountEvent::State(AccountState::Offline);
        ws.account_event(1, away, cx);
    });
    act(cx, CheckAll);
    let waits = |logs: &[Log]| -> Vec<usize> {
        let held = logs
            .iter()
            .map(|log| log.lock().expect("a log").checks.len());
        held.collect()
    };
    let first = waits(&logs);
    assert_eq!(first.iter().sum::<usize>(), 1, "one at a time");
    wait(cx, FAN_OUT_MAX_GAP_MS * 2);
    assert_eq!(waits(&logs), first, "the next waits for its answer");
    let one = first.iter().position(|n| *n == 1).expect("the first");
    answer(&logs[one], nothing(), cx);
    assert_eq!(waits(&logs), [0, 0, 0], "and for its gap");
    act(cx, CheckAll);
    assert_eq!(
        status(&workspace, cx),
        "Refused: the accounts are being checked"
    );
    wait(cx, FAN_OUT_MAX_GAP_MS);
    let other = if one == 0 { 2 } else { 0 };
    answer(&logs[other], nothing(), cx);
    let checked: Vec<_> = snap(&workspace, cx)
        .accounts
        .iter()
        .map(|a| a.checked)
        .collect();
    assert_eq!(checked, ["done", "never", "done"]);
}

/// A dismissed finding leaves the list and the count, is in the saved file
/// without a name in clear, comes back when it gets worse and when the user
/// brings it back, and goes with its account.
#[gpui::test]
fn a_dismissal_holds_until_it_gets_worse(cx: &mut TestAppContext) {
    let (workspace, _, cx) = window(cx, links(2, true));
    pick(&workspace, cx, "name");
    cx.simulate_keystrokes("x");
    cx.run_until_parked();
    let shown = snap(&workspace, cx);
    assert!(shown.findings.is_empty());
    assert_eq!(shown.dismissed, 1);
    let marks = workspace.read_with(cx, |ws, _| ws.privacy.dismissed.clone());
    let text = serde_json::to_string(&Dismissals::of(&marks)).expect("the file's form");
    let read: Dismissals = serde_json::from_str(&text).expect("read");
    assert!(read.marks() == marks, "the file keeps all of it");
    let accts = workspace.read_with(cx, |ws, _| {
        let accts = ws.accounts.iter().map(|model| model.acct.to_string());
        accts.collect::<Vec<_>>()
    });
    assert!(accts.iter().all(|acct| !text.contains(acct)), "by hashes");

    // Brought back by its key while the dismissed are listed.
    act(cx, ToggleDismissed);
    pick(&workspace, cx, "name");
    act(cx, Dismiss::default());
    assert_eq!(snap(&workspace, cx).dismissed, 0);
    act(cx, Dismiss::default());
    act(cx, ToggleDismissed);
    assert!(snap(&workspace, cx).findings.is_empty());

    // An account of another profile has the name too: worse.
    workspace.update(cx, |ws, cx| {
        let mut worse = links(2, true);
        worse.elsewhere.names = vec![7];
        ws.privacy.links = Some(worse);
        ws.privacy_changed(cx);
    });
    settle(cx);
    assert_eq!(found(&workspace, cx), ["High name [1, 2]"]);

    let gone = account_number(&accts[0]);
    workspace.update(cx, |ws, cx| {
        ws.drop_dismissed_account(&accts[0], cx);
        let left = &ws.privacy.dismissed;
        assert_eq!(left.len(), 1, "the other account's stays");
        assert!(!left[0].accounts.contains(&gone));
        ws.drop_dismissed_account(&accts[1], cx);
        assert_eq!(ws.privacy.dismissed.len(), 0);
    });
}

/// The filters by severity and by account, by action and by key, and the
/// keys that go through the lines.
#[gpui::test]
fn the_filters_and_the_keys(cx: &mut TestAppContext) {
    let (workspace, logs, cx) = window(cx, links(3, true));
    act(cx, Check { account: Some(3) });
    let zone = Checked {
        time_zone: Some(true),
        ..nothing()
    };
    answer(&logs[2], zone, cx);
    let all = ["Info name [1, 2]", "High time_zone [3]"];
    assert_eq!(found(&workspace, cx), all);
    act(cx, ShowAccount { account: Some(3) });
    assert_eq!(found(&workspace, cx), all[1..]);
    act(cx, ShowAccount { account: None });
    act(
        cx,
        SetFilter {
            severity: SeverityArg::Info,
        },
    );
    assert_eq!(found(&workspace, cx), all[..1]);
    cx.simulate_keystrokes("[");
    cx.run_until_parked();
    assert_eq!(snap(&workspace, cx).severity, "medium");
    assert_eq!(found(&workspace, cx), Vec::<String>::new());
    cx.simulate_keystrokes("[ [");
    cx.run_until_parked();
    assert_eq!(found(&workspace, cx), all);

    cx.simulate_keystrokes("j");
    cx.run_until_parked();
    assert!(snap(&workspace, cx).accounts[0].selected);
    cx.simulate_keystrokes("shift-g");
    cx.run_until_parked();
    let last = number(&workspace, cx, "time_zone");
    assert_eq!(snap(&workspace, cx).selected, Some(last));
    cx.simulate_keystrokes("k");
    cx.run_until_parked();
    let before = number(&workspace, cx, "name");
    assert_eq!(snap(&workspace, cx).selected, Some(before));
    // Nothing to be done about a name from here, and it says so.
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(
        status(&workspace, cx),
        "Refused: Kyubi can't change that for you"
    );
}

/// Taking the time zone off asks the account it is on, and the finding goes
/// once the homeserver did it.
#[gpui::test]
fn the_time_zone_goes_when_the_homeserver_says_so(cx: &mut TestAppContext) {
    let (workspace, logs, cx) = window(cx, links(2, false));
    act(cx, Check { account: Some(2) });
    let zone = Checked {
        time_zone: Some(true),
        ..nothing()
    };
    answer(&logs[1], zone, cx);
    for done in [false, true] {
        pick(&workspace, cx, "time_zone");
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert_eq!(asked(&logs[0]).clears.len(), 0);
        let clear = asked(&logs[1]).clears.pop().expect("asked");
        clear.send(done).expect("the window waits");
        cx.run_until_parked();
        assert_eq!(found(&workspace, cx).is_empty(), done);
    }
}

/// A click on a finding's button does what it says, by the mouse alone, and
/// one on a device opens the account manager at its account.
#[gpui::test]
fn a_device_leads_to_its_account(cx: &mut TestAppContext) {
    let (workspace, logs, cx) = window(cx, links(2, false));
    act(cx, Check { account: Some(2) });
    let stranger = Checked {
        devices: Some(vec![
            device(1),
            OwnDevice {
                seen: Some(NOON),
                signed: Some(false),
                name: Some("Laptop of Kit".to_owned()),
                kind: DeviceName::Other,
                ..device(5)
            },
        ]),
        ..nothing()
    };
    answer(&logs[1], stranger, cx);
    let shown = snap(&workspace, cx);
    let row = shown.findings.first().expect("the device");
    assert_eq!((row.kind, row.accounts.as_slice()), ("device", &[2][..]));
    assert!(!format!("{shown:?}").contains("Laptop"));
    act(
        cx,
        Fix {
            finding: Some(row.number),
            way: None,
        },
    );
    assert!(asked(&logs[0]).lists.is_empty());
    let ask = asked(&logs[1])
        .lists
        .pop()
        .expect("its devices are asked for");
    // The account manager has numbers of its own for the devices.
    let listed = [(1, 71), (4, 74), (5, 75)].map(|(number, key)| ListedDevice {
        key: DeviceKey(key),
        number,
        name: None,
        seen: None,
        address: None,
        this: number == 1,
        trust: None,
    });
    let list = DeviceList {
        devices: listed.to_vec(),
        warnings: SignOutWarnings {
            keys: false,
            identity: false,
        },
        by_page: false,
    };
    ask.send(Ok(list.clone())).expect("the list is waited for");
    cx.run_until_parked();
    let shown = manager(&workspace, cx)
        .devices
        .expect("the devices are open");
    assert_eq!(shown.account, 2);
    let selected = shown.devices.iter().filter(|d| d.selected);
    assert_eq!(selected.map(|d| d.device).collect::<Vec<_>>(), [75]);

    // One that the homeserver no longer lists is not another one.
    act(cx, OpenDashboard);
    act(
        cx,
        Fix {
            finding: Some(row.number),
            way: None,
        },
    );
    let ask = asked(&logs[1]).lists.pop().expect("they are asked for");
    let mut left = list;
    left.devices.pop();
    ask.send(Ok(left)).expect("the list is waited for");
    cx.run_until_parked();
    let shown = manager(&workspace, cx).devices.expect("they are open");
    assert!(shown.devices.iter().all(|d| !d.selected));
    assert_eq!(
        status(&workspace, cx),
        "The homeserver no longer lists that device"
    );
}

/// The account manager with the focus.
fn manager(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> ManagerSnap {
    workspace.read_with(cx, |ws, cx| {
        match ws.panel_model(ws.layout.focused_panel(), cx) {
            Some(ModelSnap::AccountManager(manager)) => manager,
            _ => panic!("the account manager has the focus"),
        }
    })
}

/// A finding about an account's address opens the form that changes how the
/// account connects.
#[gpui::test]
fn an_address_leads_to_the_connection(cx: &mut TestAppContext) {
    let (workspace, logs, cx) = window(cx, links(2, false));
    act(cx, Check { account: Some(2) });
    answer(&logs[1], seen_at(ELSEWHERE), cx);
    let mark = MarkHomeNetwork {
        account: Some(2),
        home: Some(true),
    };
    act(cx, mark);
    pick(&workspace, cx, "home_network");
    act(cx, Fix::default());
    let form = manager(&workspace, cx).connection;
    assert_eq!(form.expect("the form is open").account, 2);
}

/// A setting that is less safe than its default: the default is put back
/// where the user set it, rooms that set their own are reset by a button of
/// their own, and the editor opens at the setting.
#[gpui::test]
fn a_less_safe_setting_goes_back_to_its_default(cx: &mut TestAppContext) {
    let config = Config::new(&[("default", r#"{ "privacy.activity.typing_notices": true }"#)]);
    let settings = config.load();
    cx.update(|cx| cx.set_global(SettingsGlobal(settings)));
    let (workspace, logs, cx) = window(cx, links(1, false));
    let acct = workspace.read_with(cx, |ws, _| ws.accounts[0].acct.to_string());
    let sealed =
        r#"{ "rooms": { "!a:example.org": { "privacy.activity.typing_notices": true } } }"#;
    cx.update(|_, cx| {
        gpui::BorrowAppContext::update_global::<SettingsGlobal, _>(cx, |g, _| {
            let info = AccountInfo {
                profile: "default".to_owned(),
                network: NetworkPolicy::Direct,
            };
            g.0.set_account(&acct, info);
            let text = RoomsText::Text(sealed.to_owned());
            g.0.set_rooms(&acct, text).expect("taken");
        });
    });
    settle(cx);
    let shown = snap(&workspace, cx);
    let row = shown.findings.first().expect("the setting");
    assert_eq!(row.kind, "setting");
    assert_eq!(
        row.ways,
        ["Restore the default", "Open the setting", "Reset the rooms"]
    );
    let first = row.number;

    pick(&workspace, cx, "setting");
    cx.simulate_keystrokes("r");
    cx.run_until_parked();
    let (key, rooms, done) = asked(&logs[0]).resets.pop().expect("asked");
    assert_eq!(key, "privacy.activity.typing_notices");
    assert_eq!(rooms.len(), 1);
    assert!(rooms[0].id == "!a:example.org" && !rooms[0].space);
    done.send(1).expect("the window waits");
    cx.run_until_parked();
    assert_eq!(
        status(&workspace, cx),
        "1 room follows the account's setting again"
    );

    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(status(&workspace, cx), "The default is back");
    assert!(
        !config
            .read("profiles/default/settings.jsonc")
            .contains("true")
    );
    // The room's own value still stands here, under the same number.
    let shown = snap(&workspace, cx);
    assert_eq!(shown.findings[0].number, first);
    assert_eq!(
        shown.findings[0].ways,
        ["Open the setting", "Reset the rooms"]
    );
    // So a second press of `enter` leaves the room's value alone.
    pick(&workspace, cx, "setting");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(asked(&logs[0]).resets.len(), 0);

    // Twice: the second time the editor is open and lists what a search
    // found, which is not the setting.
    for _ in 0..2 {
        act(cx, OpenDashboard);
        act(
            cx,
            Fix {
                finding: Some(first),
                way: Some(WayArg::Setting),
            },
        );
        workspace.update_in(cx, |ws, window, cx| {
            let panel = ws.layout.focused_panel();
            assert_eq!(
                ws.panel_kind(panel),
                PanelKind::Settings(SettingsOf::Window)
            );
            let editor = &ws.editors[&panel.raw()];
            assert_eq!(editor.tab, Tab::Account(0));
            assert_eq!(editor.selected, Some("privacy.activity.typing_notices"));
            assert_eq!(editor.search.read(cx).value(), "");
            let search = editor.search.clone();
            search.update(cx, |s, cx| s.set_value("no such setting", window, cx));
        });
        cx.run_until_parked();
    }
}

/// Without a passphrase the dashboard says so once, whatever the accounts are,
/// and leads to the setting beside which one is set (D985). Dismissed, it is
/// not back when an account left or kyubi starts again, which reads the
/// dismissals from the file.
#[gpui::test]
fn a_missing_passphrase_is_said_once(cx: &mut TestAppContext) {
    let config = Config::new(&[]);
    let settings = config.load();
    cx.update(|cx| {
        cx.set_global(SettingsGlobal(settings));
        cx.set_global(KeysGlobal {
            store: SecretStore::OsKeyring,
            restart: Rc::new(|_, _| Ok(())),
        });
    });
    let (workspace, _, cx) = window(cx, links(2, false));
    let passphrases = |cx: &mut VisualTestContext| {
        let mut found = found(&workspace, cx);
        found.retain(|finding| finding.contains("passphrase"));
        found
    };
    assert_eq!(passphrases(cx), ["Info passphrase []"]);

    pick(&workspace, cx, "passphrase");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    workspace.read_with(cx, |ws, _| {
        let panel = ws.layout.focused_panel();
        assert_eq!(
            ws.panel_kind(panel),
            PanelKind::Settings(SettingsOf::Window)
        );
        let editor = &ws.editors[&panel.raw()];
        assert_eq!(editor.selected, Some("security.lock.key_storage"));
    });

    act(cx, OpenDashboard);
    pick(&workspace, cx, "passphrase");
    act(cx, Dismiss::default());
    let empty: [&str; 0] = [];
    assert_eq!(passphrases(cx), empty);
    workspace.update(cx, |ws, cx| {
        let acct = ws.accounts[0].acct.to_string();
        ws.drop_dismissed_account(&acct, cx);
        let text = serde_json::to_string(&Dismissals::of(&ws.privacy.dismissed));
        let read: Dismissals = serde_json::from_str(&text.expect("written")).expect("read");
        ws.privacy.dismissed = read.marks();
        ws.privacy_changed(cx);
    });
    settle(cx);
    assert_eq!(passphrases(cx), empty);
}

/// The missing passphrase is said in a profile without accounts too, where
/// no heading stands over accounts that are not there.
#[gpui::test]
fn a_missing_passphrase_needs_no_account(cx: &mut TestAppContext) {
    cx.update(|cx| {
        cx.set_global(KeysGlobal {
            store: SecretStore::OsKeyring,
            restart: Rc::new(|_, _| Ok(())),
        });
    });
    let (workspace, _, cx) = window(cx, links(0, false));
    assert_eq!(found(&workspace, cx), ["Info passphrase []"]);
    let panel = workspace.read_with(cx, |ws, _| ws.layout.focused_panel().raw());
    let mut heading = |name: &str| {
        let id = format!("privacy-{panel}-heading-{name}");
        cx.debug_bounds(String::leak(id)).is_some()
    };
    assert!(heading("settings"));
    assert!(!heading("accounts"));
}

/// With a passphrase nothing is said, nor where there can be none.
#[gpui::test]
fn a_passphrase_is_no_finding(cx: &mut TestAppContext) {
    let (workspace, _, cx) = window(cx, links(1, false));
    let empty: [&str; 0] = [];
    assert_eq!(found(&workspace, cx), empty, "a session of a test");
    for (store, said) in [
        (SecretStore::Passphrase, vec![]),
        (SecretStore::FixtureFile, vec![]),
        (SecretStore::OsKeyring, vec!["Info passphrase []"]),
    ] {
        cx.update(|_, cx| {
            cx.set_global(KeysGlobal {
                store,
                restart: Rc::new(|_, _| Ok(())),
            });
        });
        workspace.update(cx, Workspace::privacy_changed);
        settle(cx);
        assert_eq!(found(&workspace, cx), said);
    }
}

/// Direct chats that are not encrypted are counted from the room list, and
/// their button shows them.
#[gpui::test]
fn plain_direct_chats_are_counted(cx: &mut TestAppContext) {
    let (workspace, _, cx) = window(cx, links(1, false));
    workspace.update(cx, |ws, cx| {
        let mut chat = ws.accounts[0].rooms[0].clone();
        chat.room = RoomKey(2);
        chat.direct = true;
        chat.encrypted = false;
        let more = VectorDiff::PushBack { value: chat };
        ws.account_event(0, AccountEvent::Rooms(vec![more]), cx);
    });
    settle(cx);
    assert_eq!(found(&workspace, cx), ["Medium plain_chats [1]"]);
    pick(&workspace, cx, "plain_chats");
    act(cx, Fix::default());
    workspace.read_with(cx, |ws, _| {
        assert_eq!(ws.nav.tab, kyubi_matrix::account::actor::Tab::Direct);
    });
}

/// What the account's own store hears after a check is listed without
/// another one: a device that was signed in, a new name, and one that was
/// signed out.
#[gpui::test]
fn the_store_goes_on_after_a_check(cx: &mut TestAppContext) {
    let (workspace, logs, cx) = window(cx, links(1, false));
    act(cx, Check { account: Some(1) });
    answer(&logs[0], nothing(), cx);
    assert_eq!(found(&workspace, cx), Vec::<String>::new());
    let mut heard = |store: Vec<OwnDevice>| {
        logs[0].lock().expect("a log").store = store;
        workspace.update(cx, |ws, cx| ws.privacy_account_changed(0, cx));
        settle(cx);
        found(&workspace, cx)
    };
    let new = OwnDevice {
        signed: Some(false),
        ..device(5)
    };
    assert_eq!(heard(vec![new.clone()]), ["Medium device [1]"]);
    let named = OwnDevice {
        named: 6,
        kind: DeviceName::Reveals,
        ..new
    };
    assert_eq!(heard(vec![named]), ["High device [1]"]);
    assert_eq!(heard(Vec::new()), Vec::<String>::new());
}

/// A check that was under way while the time zone was taken off does not
/// bring it back, and the next one is believed again.
#[gpui::test]
fn a_late_answer_does_not_bring_the_time_zone_back(cx: &mut TestAppContext) {
    let (workspace, logs, cx) = window(cx, links(1, false));
    let zone = || Checked {
        time_zone: Some(true),
        ..nothing()
    };
    act(cx, Check { account: Some(1) });
    answer(&logs[0], zone(), cx);
    act(cx, Check { account: Some(1) });
    pick(&workspace, cx, "time_zone");
    act(cx, Fix::default());
    let clear = logs[0].lock().expect("a log").clears.pop();
    clear.expect("asked").send(true).expect("the window waits");
    cx.run_until_parked();
    answer(&logs[0], zone(), cx);
    assert_eq!(found(&workspace, cx), Vec::<String>::new());
    act(cx, Check { account: Some(1) });
    answer(&logs[0], zone(), cx);
    assert_eq!(found(&workspace, cx), ["High time_zone [1]"]);
}

/// A press on a line that has left the list acts on nothing, and not on the
/// line that was selected before.
#[gpui::test]
fn a_press_on_a_line_that_left_acts_on_nothing(cx: &mut TestAppContext) {
    let (workspace, _, cx) = window(cx, links(2, true));
    pick(&workspace, cx, "name");
    act(
        cx,
        Select {
            account: None,
            finding: Some(99),
        },
    );
    act(cx, Dismiss::default());
    assert_eq!(status(&workspace, cx), "Refused: no finding is selected");
    assert_eq!(found(&workspace, cx), ["Info name [1, 2]"]);
}

/// Accepting an invitation has the account's rooms compared again, although
/// the list is no longer than before.
#[gpui::test]
fn a_room_that_was_joined_is_compared(cx: &mut TestAppContext) {
    let (workspace, logs, cx) = window(cx, links(1, false));
    let mut room = workspace.read_with(cx, |ws, _| ws.accounts[0].rooms[0].clone());
    let mut rooms = |diff| {
        let _before = asked(&logs[0]);
        workspace.update(cx, |ws, cx| {
            ws.account_event(0, AccountEvent::Rooms(vec![diff]), cx);
        });
        settle(cx);
        asked(&logs[0]).reads
    };
    room.room = RoomKey(2);
    room.membership = Membership::Invited;
    let _invited = rooms(VectorDiff::PushBack {
        value: room.clone(),
    });
    room.messages += 1;
    let changed = |value| VectorDiff::Set { index: 1, value };
    assert_eq!(rooms(changed(room.clone())), 0, "nothing to compare");
    room.membership = Membership::Joined;
    assert_eq!(rooms(changed(room)), 1);
}

/// An address of a public service, whose network sells no VPN or hosting.
const ELSEWHERE: &str = "9.9.9.9";
/// One whose network does.
const HOSTED: &str = "8.8.8.8";

/// What a homeserver answers that saw the account at `address`.
fn seen_at(address: &str) -> Checked {
    Checked {
        devices: Some(vec![OwnDevice {
            seen: Some(NOON),
            address: Some(address.to_owned()),
            ..device(1)
        }]),
        ..nothing()
    }
}

/// Checks the first account, whose homeserver saw it at `address`.
fn check_at(log: &Log, address: &str, cx: &mut VisualTestContext) {
    act(cx, Check { account: Some(1) });
    answer(log, seen_at(address), cx);
}

fn network(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<&'static str> {
    snap(workspace, cx).accounts[0].network
}

/// The user marks the network an account was seen from as their home: that
/// is a High finding, whose dismissal ends with the sighting, and which goes
/// with the mark (D982).
#[gpui::test]
fn a_home_network_is_a_finding(cx: &mut TestAppContext) {
    let (workspace, logs, cx) = window(cx, links(1, false));
    let log = &logs[0];
    act(
        cx,
        MarkHomeNetwork {
            account: Some(1),
            home: None,
        },
    );
    assert_eq!(status(&workspace, cx), "Refused: check the account first");
    check_at(log, "192.168.0.7", cx);
    assert_eq!(network(&workspace, cx), Some("Not a public address"));
    act(
        cx,
        MarkHomeNetwork {
            account: Some(1),
            home: None,
        },
    );
    assert!(status(&workspace, cx).starts_with("Refused: it is not known"));

    check_at(log, ELSEWHERE, cx);
    let word = Some("No known VPN or hosting network");
    assert_eq!(network(&workspace, cx), word);
    assert!(found(&workspace, cx).is_empty(), "no VPN is expected");
    act(
        cx,
        Select {
            account: Some(1),
            finding: None,
        },
    );
    let mark = |home| MarkHomeNetwork {
        account: Some(1),
        home,
    };
    act(cx, mark(Some(false)));
    assert!(status(&workspace, cx).starts_with("Refused: the network is not"));
    cx.simulate_keystrokes("h");
    cx.run_until_parked();
    assert_eq!(network(&workspace, cx), Some("Home network"));
    act(cx, mark(Some(true)));
    assert!(status(&workspace, cx).starts_with("Refused: the network is marked"));
    assert_eq!(found(&workspace, cx), ["High home_network [1]"]);
    let ways = snap(&workspace, cx).findings[0].ways.clone();
    assert!(ways.contains(&"Not my home network"));

    pick(&workspace, cx, "home_network");
    act(cx, Dismiss::default());
    assert_eq!(found(&workspace, cx), [""; 0]);
    // An answer without a list of devices does not say where it was seen.
    act(cx, Check { account: Some(1) });
    let silent = Checked {
        devices: None,
        ..nothing()
    };
    answer(log, silent, cx);
    assert_eq!(snap(&workspace, cx).dismissed, 1);
    check_at(log, ELSEWHERE, cx);
    assert_eq!(snap(&workspace, cx).dismissed, 1, "it is the same sighting");
    check_at(log, HOSTED, cx);
    assert_eq!(network(&workspace, cx), Some("Hosting network"));
    assert_eq!(found(&workspace, cx), [""; 0]);
    check_at(log, ELSEWHERE, cx);
    assert_eq!(found(&workspace, cx), ["High home_network [1]"]);

    let number = number(&workspace, cx, "home_network");
    act(
        cx,
        Fix {
            finding: Some(number),
            way: Some(WayArg::HomeNetwork),
        },
    );
    assert_eq!(found(&workspace, cx), [""; 0]);
    assert_eq!(network(&workspace, cx), word);
}

/// With `network.connections.expect_vpn` a network that is no known VPN is the finding,
/// but for an account over Tor.
#[gpui::test]
fn an_expected_vpn_is_missed(cx: &mut TestAppContext) {
    let config = Config::new(&[("default", r#"{ "network.connections.expect_vpn": true }"#)]);
    let settings = config.load();
    cx.update(|cx| cx.set_global(SettingsGlobal(settings)));
    let (workspace, logs, cx) = window(cx, links(1, false));
    let acct = workspace.read_with(cx, |ws, _| ws.accounts[0].acct.to_string());
    cx.update(|_, cx| {
        gpui::BorrowAppContext::update_global::<SettingsGlobal, _>(cx, |g, _| {
            let info = AccountInfo {
                profile: "default".to_owned(),
                network: NetworkPolicy::Direct,
            };
            g.0.set_account(&acct, info);
        });
    });
    check_at(&logs[0], ELSEWHERE, cx);
    assert_eq!(found(&workspace, cx), ["High home_network [1]"]);
    let ways = snap(&workspace, cx).findings[0].ways.clone();
    assert!(ways.contains(&"It is my home network") && ways.contains(&"Open the setting"));
    check_at(&logs[0], HOSTED, cx);
    assert_eq!(found(&workspace, cx), [""; 0]);

    check_at(&logs[0], ELSEWHERE, cx);
    workspace.update(cx, |ws, cx| {
        ws.accounts[0].policy = NetworkPolicy::Tor;
        ws.privacy_changed(cx);
    });
    settle(cx);
    // The homeserver still has the address from before the move.
    assert_eq!(found(&workspace, cx), ["High home_network [1]"]);
    let tree = tree(cx);
    assert!(tree.contains("hosting network, before its connection changed"));
    assert!(!tree.contains("Tor exit"));
    check_at(&logs[0], ELSEWHERE, cx);
    assert!(found(&workspace, cx).is_empty(), "it fails closed there");
    assert!(self::tree(cx).contains("Tor exit: No known VPN or hosting network"));
}

/// What a screen reader is given of the window.
fn tree(cx: &mut VisualTestContext) -> String {
    let tree = cx.update(|window, _| window.debug_a11y_tree_json());
    tree.expect("a tree")
}

/// The country and the network's owner are drawn while the address is shown,
/// and are in nothing a screen reader or a snapshot is given; the word for
/// the network is.
#[gpui::test]
fn where_an_address_is_from_is_in_no_label(cx: &mut TestAppContext) {
    let (workspace, logs, cx) = window(cx, links(1, false));
    check_at(&logs[0], HOSTED, cx);
    // Neither is drawn before the address is, nor once it is hidden again.
    let panel = workspace.read_with(cx, |ws, _| ws.layout.focused_panel().raw());
    let place: &str = format!("kyubi.panel.privacy_dashboard.{panel}.place.1").leak();
    assert!(cx.debug_bounds(place).is_none());
    act(cx, ToggleAddress { account: Some(1) });
    act(cx, ToggleAddress { account: Some(1) });
    assert!(cx.debug_bounds(place).is_none());
    act(cx, ToggleAddress { account: Some(1) });
    assert!(cx.debug_bounds(place).is_some());
    let origin = workspace.read_with(cx, |ws, _| ws.privacy.known(0)?.origin.clone());
    let origin = origin.expect("it was looked up");
    let country = origin.country().expect("it has a country");
    let owner = origin.name.expect("the network has a name");
    let shown = format!("{:?}", snap(&workspace, cx));
    let tree = tree(cx);
    assert!(tree.contains("Hosting network"));
    for text in [tree, shown] {
        assert!(!text.contains(&country) && !text.contains(&owner) && !text.contains("15169"));
    }
}

/// Opening the dashboard counts the older photos that nobody looked at and
/// downloads none; the button starts a check of that account alone and stops
/// it, and nothing is said of an account with none to download (D584).
#[gpui::test]
fn older_photos_are_checked_from_their_line(cx: &mut TestAppContext) {
    use OlderPhotosAsk::{Check, Count, Stop};
    let (workspace, logs, cx) = window(cx, links(2, false));
    for log in &logs {
        assert_eq!(asked(log).photos, [Count]);
    }
    let tell = |cx: &mut VisualTestContext, account, older| {
        workspace.update(cx, |ws, cx| {
            ws.account_event(account, AccountEvent::OlderPhotos(older), cx);
        });
        cx.run_until_parked();
    };
    let ended = |missing| OlderPhotos {
        missing: Some(missing),
        ..OlderPhotos::default()
    };
    tell(cx, 0, ended(0));
    tell(cx, 1, ended(12));
    assert!(!tree(cx).contains("0 older photos"));
    assert!(tree(cx).contains("12 older photos of yours have not been checked"));
    click(cx, ".photos.2.check");
    assert_eq!(asked(&logs[1]).photos, [Check]);

    let runs = OlderPhotos {
        missing: None,
        left: 5,
        running: true,
    };
    tell(cx, 1, runs);
    assert!(tree(cx).contains("Checking older photos, 5 left to download"));
    click(cx, ".photos.2.stop");
    assert_eq!(asked(&logs[1]).photos, [Stop]);
    tell(cx, 1, ended(5));

    // The keys act on the selected line's account.
    act(
        cx,
        Select {
            account: Some(2),
            finding: None,
        },
    );
    cx.simulate_keystrokes("p");
    cx.run_until_parked();
    cx.simulate_keystrokes("shift-p");
    cx.run_until_parked();
    assert_eq!(asked(&logs[1]).photos, [Check, Stop]);
    assert_eq!(asked(&logs[0]).photos, []);
}

/// Tells the window what `account` says of its older photos.
fn tell_photos(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    account: usize,
    older: OlderPhotos,
) {
    workspace.update(cx, |ws, cx| {
        ws.account_event(account, AccountEvent::OlderPhotos(older), cx);
    });
    cx.run_until_parked();
}

/// `missing` photos that a check would download, and no check that runs.
fn uncounted(missing: Option<usize>) -> OlderPhotos {
    OlderPhotos {
        missing,
        ..OlderPhotos::default()
    }
}

/// An account that stops ends its check without a word, so its line goes
/// with the state, and a check can be started again after it (D584).
#[gpui::test]
fn a_check_of_photos_ends_with_its_account(cx: &mut TestAppContext) {
    let (workspace, logs, cx) = window(cx, links(2, false));
    let photos = |cx: &mut VisualTestContext| {
        let accounts = snap(&workspace, cx).accounts;
        let at = |i: usize| (accounts[i].older_photos, accounts[i].checks_photos);
        (at(0), at(1))
    };
    let none = (None, false);
    for state in [AccountState::Paused, AccountState::Locked] {
        tell_photos(&workspace, cx, 1, uncounted(Some(12)));
        assert_eq!(photos(cx), (none, (Some(12), false)));
        click(cx, ".photos.2.check");
        let runs = OlderPhotos {
            missing: None,
            left: 5,
            running: true,
        };
        tell_photos(&workspace, cx, 1, runs);
        assert_eq!(photos(cx), (none, (Some(5), true)));
        let turn = |cx: &mut VisualTestContext, state| {
            workspace.update(cx, |ws, cx| {
                ws.account_event(1, AccountEvent::State(state), cx);
            });
            settle(cx);
        };
        turn(cx, state);
        assert_eq!(photos(cx), (none, none), "{state:?}");
        assert!(!tree(cx).contains("Checking older photos"));
        // One that is away goes on, once it is back.
        turn(cx, AccountState::Offline);
        tell_photos(&workspace, cx, 1, uncounted(Some(5)));
        assert!(!tree(cx).contains("5 older photos of yours"), "not now");
        let _counts = asked(&logs[1]);
        act(cx, CheckOlderPhotos { account: Some(2) });
        assert!(status(&workspace, cx).starts_with("Refused"));
        assert_eq!(asked(&logs[1]).photos, []);
        turn(cx, AccountState::Syncing);
        assert!(tree(cx).contains("5 older photos of yours"));
        let _counts = asked(&logs[1]);
    }
}

/// The check is among the tasks, with how many photos are left. Cancelling
/// it there asks the account to stop, once, and so does the dashboard's
/// button; it has ended when the account says so.
#[gpui::test]
fn a_check_of_older_photos_is_among_the_tasks(cx: &mut TestAppContext) {
    let (workspace, logs, cx) = window(cx, links(1, false));
    let tasks = |cx: &mut VisualTestContext| {
        workspace.read_with(cx, |ws, _| {
            let tasks = ws.tasks.all();
            tasks
                .map(|(id, task)| (id, ws.task_words(task), phase_name(task.phase())))
                .collect::<Vec<_>>()
        })
    };
    let runs = |left| OlderPhotos {
        missing: None,
        left,
        running: true,
    };
    tell_photos(&workspace, cx, 0, uncounted(Some(12)));
    assert_eq!(tasks(cx), [], "a count is no work to show");
    click(cx, ".photos.1.check");
    tell_photos(&workspace, cx, 0, runs(5));
    let listed = tasks(cx);
    let [(first, words, "running")] = listed.as_slice() else {
        panic!("one goes on: {listed:?}");
    };
    assert!(words.contains("5 left to download"), "{words}");
    let _before = asked(&logs[0]);
    workspace.update(cx, |ws, cx| ws.end_task(*first, cx));
    act(cx, StopCheckingPhotos::default());
    settle(cx);
    assert_eq!(asked(&logs[0]).photos, [OlderPhotosAsk::Stop]);
    assert_eq!(tasks(cx).first().map(|task| task.2), Some("cancelling"));
    tell_photos(&workspace, cx, 0, uncounted(Some(5)));
    assert_eq!(tasks(cx), []);

    click(cx, ".photos.1.check");
    tell_photos(&workspace, cx, 0, runs(1));
    tell_photos(&workspace, cx, 0, uncounted(Some(0)));
    assert_eq!(tasks(cx), []);

    // An account that stops ends its check with it, and nobody will say how.
    tell_photos(&workspace, cx, 0, uncounted(Some(3)));
    click(cx, ".photos.1.check");
    assert_eq!(tasks(cx).len(), 1);
    workspace.update(cx, |ws, cx| {
        ws.account_event(0, AccountEvent::State(AccountState::Paused), cx);
    });
    settle(cx);
    assert_eq!(tasks(cx), []);
}

/// A count that was under way when the user started the check does not end
/// it, so that a stop still reaches the account.
#[gpui::test]
fn a_late_count_does_not_end_a_check(cx: &mut TestAppContext) {
    let (workspace, logs, cx) = window(cx, links(1, false));
    tell_photos(&workspace, cx, 0, uncounted(Some(12)));
    let _counts = asked(&logs[0]);
    click(cx, ".photos.1.check");
    let said = status(&workspace, cx);
    tell_photos(&workspace, cx, 0, uncounted(Some(12)));
    assert_eq!(status(&workspace, cx), said, "no end is said");
    click(cx, ".photos.1.stop");
    assert_eq!(
        asked(&logs[0]).photos,
        [OlderPhotosAsk::Check, OlderPhotosAsk::Stop]
    );
}

/// The older photos are counted again when the dashboard gets the focus,
/// however it does, and when a setting changes; and where a room could not
/// be read, the line says so.
#[gpui::test]
fn older_photos_are_counted_when_it_is_looked_at(cx: &mut TestAppContext) {
    let (workspace, logs, cx) = window(cx, links(2, false));
    let counts = |logs: &[Log]| -> Vec<usize> {
        let asked = logs.iter().map(|log| asked(log).photos.len());
        asked.collect()
    };
    assert_eq!(counts(&logs), [1, 1]);
    workspace.update(cx, Workspace::privacy_changed);
    settle(cx);
    assert_eq!(counts(&logs), [0, 0], "nothing they rest on changed");
    workspace.update(cx, Workspace::privacy_settings_changed);
    settle(cx);
    assert_eq!(counts(&logs), [1, 1]);
    let other = ViewKind::AccountManager.facts();
    let back = ViewKind::PrivacyDashboard.facts();
    for (facts, asks) in [(other, 0), (back, 1)] {
        workspace.update_in(cx, |ws, window, cx| ws.open_in_preview(facts, window, cx));
        settle(cx);
        assert_eq!(counts(&logs), [asks, asks]);
    }

    tell_photos(&workspace, cx, 0, uncounted(None));
    assert!(tree(cx).contains("could not read every room"));
    click(cx, ".photos.1.check");
    assert_eq!(counts(&logs), [1, 0]);
}

/// `p` starts no download for one of the several accounts that a finding is
/// about.
#[gpui::test]
fn a_check_of_photos_needs_one_account(cx: &mut TestAppContext) {
    let (workspace, logs, cx) = window(cx, links(2, true));
    for log in &logs {
        let _counts = asked(log);
    }
    pick(&workspace, cx, "name");
    cx.simulate_keystrokes("p");
    cx.run_until_parked();
    assert!(status(&workspace, cx).starts_with("Refused: select an account"));
    assert!(logs.iter().all(|log| asked(log).photos.is_empty()));
}

/// What Kyubi found in the user's own pictures is a finding, which leads to
/// the newest of them (D581).
#[gpui::test]
fn pictures_that_say_a_place_are_a_finding(cx: &mut TestAppContext) {
    let (workspace, logs, cx) = window(cx, links(1, false));
    for (file, kind) in [(1, TraceKind::Place), (2, TraceKind::Camera)] {
        let facts = FileFacts {
            own: true,
            found: vec![Found {
                kind,
                values: Vec::new(),
                held: false,
            }],
            unread: false,
            check_own: None,
            mark: None,
            may_delete: false,
            sent: Some(file),
        };
        let event = AccountEvent::FileFacts {
            file: FileKey(file),
            room: RoomKey(1),
            answer: FileAnswer::Facts(facts),
        };
        workspace.update(cx, |ws, cx| {
            ws.account_event(0, event, cx);
        });
    }
    settle(cx);
    assert_eq!(found(&workspace, cx), ["High pictures [1]"]);
    let ways = snap(&workspace, cx).findings[0].ways.clone();
    assert!(ways.contains(&"Show the newest"));
    assert!(tree(cx).contains("1 picture of yours says where you were"));
    // The one that the title warns of, though the other is newer.
    pick(&workspace, cx, "pictures");
    act(cx, Fix::default());
    assert_eq!(asked(&logs[0]).located, [FileKey(1)]);
    // The account answers that the message was deleted.
    settle(cx);
    assert!(status(&workspace, cx).starts_with("That message is not here"));
    assert_eq!(found(&workspace, cx), ["Medium pictures [1]"]);
}

/// What is drawn of a device, an address or a bound address is in nothing a
/// screen reader is given, while the user has the addresses shown.
#[gpui::test]
fn what_is_drawn_is_in_no_label(cx: &mut TestAppContext) {
    let (workspace, logs, cx) = window(cx, links(1, false));
    act(cx, Check { account: Some(1) });
    let told = Checked {
        devices: Some(vec![
            OwnDevice {
                address: Some(ADDRESS.to_owned()),
                ..device(1)
            },
            OwnDevice {
                name: Some("Laptop of Kit".to_owned()),
                kind: DeviceName::Reveals,
                ..device(5)
            },
        ]),
        bound: Some(vec![Bound {
            phone: false,
            address: "kit@example.test".to_owned(),
        }]),
        ..nothing()
    };
    answer(&logs[0], told, cx);
    act(cx, ToggleAddresses);
    assert_eq!(found(&workspace, cx), ["High device [1]", "Info bound [1]"]);
    // The contract is judged by the same tree (`contract_tests.rs`).
    let tree = cx.update(|window, _| window.debug_a11y_tree_json());
    let tree = tree.expect("a tree");
    assert!(tree.contains("IP address shown"), "the dashboard is in it");
    for secret in [ADDRESS, "Laptop", "kit@example"] {
        assert!(!tree.contains(secret), "{secret}");
    }
}

/// What a homeserver or a file did not tell is said below the list.
#[gpui::test]
fn what_is_not_known_is_said(cx: &mut TestAppContext) {
    let unknown = Links {
        unread: 1,
        unnamed: 1,
        unreadable: true,
        ..links(1, false)
    };
    let (_workspace, _, cx) = window(cx, unknown);
    let tree = cx.update(|window, _| window.debug_a11y_tree_json());
    let tree = tree.expect("a tree");
    for told in [
        "1 account of another profile has not run",
        "1 display name is not known yet",
        "The list of accounts could not be read",
    ] {
        assert!(tree.contains(told), "{told}");
    }
}

/// A picture whose message was deleted leaves the findings with the
/// message, not only when the button does not find it.
#[gpui::test]
fn a_deleted_picture_is_no_finding(cx: &mut TestAppContext) {
    let (workspace, _logs, cx) = window(cx, links(1, false));
    let tell = |cx: &mut VisualTestContext, row| {
        let event = AccountEvent::Timeline {
            room: RoomKey(1),
            diffs: vec![VectorDiff::Reset {
                values: [row].into_iter().collect(),
            }],
            carried: Vec::new(),
        };
        workspace.update(cx, |ws, cx| ws.account_event(0, event, cx));
        settle(cx);
    };
    let row = photo(4, true);
    tell(cx, row.clone());
    workspace.update(cx, |ws, cx| {
        let event = AccountEvent::FileFacts {
            file: FileKey(4),
            room: RoomKey(1),
            answer: FileAnswer::Facts(holds(true, &[TraceKind::Place])),
        };
        ws.account_event(0, event, cx);
    });
    settle(cx);
    assert_eq!(found(&workspace, cx), ["High pictures [1]"]);
    let mut deleted = row;
    deleted.source = None;
    tell(cx, deleted);
    assert_eq!(found(&workspace, cx), Vec::<String>::new());
}
