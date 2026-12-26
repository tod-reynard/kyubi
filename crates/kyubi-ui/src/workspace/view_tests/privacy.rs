// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of the privacy dashboard (`privacy.rs`, D590 to D593): it
//! lists what the core finds in what the window knows and asks no
//! homeserver by itself; a check asks one account, and checking all lets
//! the accounts take turns; addresses are drawn only while the user shows
//! them; a dismissal holds, is saved, and is taken back; and each button
//! does what it says to the right account.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext};
use kyubi_core::egress::NetworkPolicy;
use kyubi_core::privacy_audit::{DeviceName, Elsewhere};
use kyubi_matrix::account::actor::{AccountEvent, AccountHandle, AccountState, ActorGone, Command};
use kyubi_matrix::account::exposure::{Bound, Checked, ExposureCommand, OwnDevice};
use kyubi_matrix::account::linked::{LinkFacts, Links};
use kyubi_matrix::account::room_settings::OwnPlace;
use kyubi_matrix::account::rows::{Membership, RoomKey};
use kyubi_matrix::key_pool::FAN_OUT_MAX_GAP_MS;
use kyubi_matrix::storage::AcctId;
use kyubi_settings::rooms::RoomsText;
use kyubi_settings::store::AccountInfo;
use tokio::sync::oneshot;

use super::super::privacy::actions::{
    Check, CheckAll, Dismiss, Fix, MarkHomeNetwork, OpenDashboard, Select, SetFilter, SeverityArg,
    ShowAccount, ToggleAddress, ToggleAddresses, ToggleDismissed, WayArg,
};
use super::super::privacy::{PrivacySnap, account_number};
use super::super::session_file::Dismissals;
use super::super::stage_tests::Config;
use super::super::{PanelKind, SettingsOf, Workspace};
use super::workspace_of;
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
/// loses the focus, and it is never in the snapshot.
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
    workspace.read_with(cx, |ws, _| {
        let panel = ws.layout.focused_panel();
        assert_eq!(
            ws.panel_kind(panel),
            PanelKind::View(ViewKind::AccountManager)
        );
        assert_eq!(ws.manager_selection(panel.raw()), Some(1));
    });
}

/// A setting that is less safe than its default: the default is put back
/// where the user set it, rooms that set their own are reset by a button of
/// their own, and the editor opens at the setting.
#[gpui::test]
fn a_less_safe_setting_goes_back_to_its_default(cx: &mut TestAppContext) {
    let config = Config::new(&[("default", r#"{ "privacy.receipts.public": true }"#)]);
    let settings = config.load();
    cx.update(|cx| cx.set_global(SettingsGlobal(settings)));
    let (workspace, logs, cx) = window(cx, links(1, false));
    let acct = workspace.read_with(cx, |ws, _| ws.accounts[0].acct.to_string());
    let sealed = r#"{ "rooms": { "!a:example.org": { "privacy.receipts.public": true } } }"#;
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
    assert_eq!(key, "privacy.receipts.public");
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
            assert_eq!(editor.selected, Some("privacy.receipts.public"));
            assert_eq!(editor.search.read(cx).value(), "");
            let search = editor.search.clone();
            search.update(cx, |s, cx| s.set_value("no such setting", window, cx));
        });
        cx.run_until_parked();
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
        let more = eyeball_im::VectorDiff::PushBack { value: chat };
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
    let _invited = rooms(eyeball_im::VectorDiff::PushBack {
        value: room.clone(),
    });
    room.messages += 1;
    let changed = |value| eyeball_im::VectorDiff::Set { index: 1, value };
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

/// With `privacy.expect_vpn` a network that is no known VPN is the finding,
/// but for an account over Tor.
#[gpui::test]
fn an_expected_vpn_is_missed(cx: &mut TestAppContext) {
    let config = Config::new(&[("default", r#"{ "privacy.expect_vpn": true }"#)]);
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
