// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of VPN exits: the sheet with the lists (`exits_sheet.rs`), the
//! forms that draw one and the page that changes it (`exits.rs`; D1390).
//! The manager and its files are real ones, and the provider's server is a
//! function that counts how often it is asked. No VPN takes part (Q1580).

use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use gpui::{Entity, TestAppContext, VisualTestContext};
use gpui_base::input::InputState;
use kyubi_core::egress::NetworkPolicy as Policy;
use kyubi_core::vpn_exits::{ExitChange, Rules};
use kyubi_matrix::account::exits::{Fetcher, NoExits};
use kyubi_matrix::account::manager::{ClientSettings, Manager};
use kyubi_matrix::storage::exits::{ExitMark, ExitSource};
use kyubi_matrix::storage::{AcctId, NetworkPolicy};
use kyubi_settings::store::AccountInfo;

use super::Workspace;
use super::account_page::actions as account;
use super::account_page_tests::{Sent, keeping, panel, run, shows, snap, status, type_in};
use super::add_account::actions as add;
use super::add_account_tests::settings;
use super::connection_form::{ConnectAct, actions as connection};
use super::exits::{STILL_PICKING, exit_settings};
use super::exits_sheet::{ExitListSnap, actions as exits};
use super::session_file::DEFAULT_PROFILE;
use super::session_tests::{Temp, wait_for};
use super::view_tests::{click, workspace_of};
use crate::accounts::AccountsGlobal;

use crate::settings::SettingsGlobal;

/// Three exits in two countries, one of them out of service.
const LIST: &str = r#"[
  {"online": true, "hostname": "jp-osa-001.relays.mullvad.net", "ipv4_address": "10.124.0.1",
   "location": {"city": "Osaka", "code": "jp-osa", "country": "Japan"}, "port": 1080},
  {"online": true, "hostname": "jp-osa-002.relays.mullvad.net", "ipv4_address": "10.124.0.2",
   "location": {"city": "Osaka", "code": "jp-osa", "country": "Japan"}, "port": 1080},
  {"online": false, "hostname": "se-sto-001.relays.mullvad.net", "ipv4_address": "10.124.0.3",
   "location": {"city": "Stockholm", "code": "se-sto", "country": "Sweden"}, "port": 1080}
]"#;

fn exit(at: u8) -> NetworkPolicy {
    NetworkPolicy::Proxy {
        url: format!("socks5h://10.124.0.{at}:1080"),
        exit: Some(ExitMark {
            list: ExitSource::Mullvad,
            name: format!("jp-osa-00{at}.relays.mullvad.net"),
            country: Some("JP".to_owned()),
            city: Some("Osaka".to_owned()),
        }),
    }
}

/// What a test holds of a window with a manager.
struct Kept {
    /// How often a provider was asked.
    asked: Arc<AtomicUsize>,
    manager: Arc<Manager>,
    accts: Vec<AcctId>,
    /// What each account's actor was told, until the test takes it.
    sent: Vec<Sent>,
    _temp: Temp,
    runtime: tokio::runtime::Runtime,
}

/// A window whose accounts are connected by `networks`, with `text` as its
/// settings, and an account manager open at the first of them.
fn window<'a>(
    cx: &'a mut TestAppContext,
    networks: &[NetworkPolicy],
    text: &str,
) -> (Entity<Workspace>, Kept, &'a mut VisualTestContext) {
    // The manager answers from a tokio thread.
    cx.executor().allow_parking();
    let runtime = tokio::runtime::Runtime::new().expect("a runtime");
    let temp = Temp::new();
    let config = std::env::temp_dir().join(format!("kyubi-exits-view-{}", AcctId::new_random()));
    std::fs::create_dir_all(&config).expect("a directory");
    std::fs::write(config.join("settings.jsonc"), text).expect("the settings file");
    let mut settings = settings(&config);
    let _removed = std::fs::remove_dir_all(&config);
    let accts: Vec<AcctId> = networks.iter().map(|_| AcctId::new_random()).collect();
    for (acct, network) in accts.iter().zip(networks) {
        temp.register_by(*acct, DEFAULT_PROFILE, network.clone());
        let info = AccountInfo {
            profile: DEFAULT_PROFILE.to_owned(),
            network: network.kind(),
        };
        settings.set_account(&acct.to_string(), info);
    }
    cx.update(|cx| cx.set_global(SettingsGlobal(settings)));
    let asked = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&asked);
    let fetcher: Fetcher = Arc::new(move |ask| {
        counted.fetch_add(1, Ordering::SeqCst);
        let list = match ask.source {
            ExitSource::Mullvad => Ok(LIST.as_bytes().to_vec()),
            _ => Err(NoExits::NoTunnel),
        };
        Box::pin(async move { list })
    });
    let direct = ClientSettings {
        require_tor: false,
        ..ClientSettings::default()
    };
    let manager = Arc::into_inner(temp.manager(&runtime)).expect("one owner");
    let manager = manager
        .with_profile(DEFAULT_PROFILE, direct)
        .with_exit_fetcher(fetcher);
    let manager = Arc::new(manager);
    let global = Arc::clone(&manager);
    cx.update(|cx| cx.set_global(AccountsGlobal(global)));
    let (handles, sent) = accts.iter().map(|acct| keeping(*acct)).unzip();
    let (workspace, cx) = workspace_of(cx, handles);
    workspace.update(cx, |ws, _| {
        for (model, network) in ws.accounts.iter_mut().zip(networks) {
            model.policy = network.kind();
        }
    });
    run(cx, account::Edit { account: Some(1) });
    let kept = Kept {
        asked,
        manager,
        accts,
        sent,
        _temp: temp,
        runtime,
    };
    (workspace, kept, cx)
}

/// Waits until nothing is asked of the manager any more.
fn settle(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) {
    let of = workspace.clone();
    let pending = move |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        cx.update(|_, cx| of.read(cx).exits.pending())
    };
    for _ in 0..500 {
        if pending(cx) == 0 {
            return;
        }
        std::thread::park_timeout(std::time::Duration::from_millis(10));
    }
    panic!("timed out");
}

/// Opens the sheet and has it get Mullvad's list.
fn with_list(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) {
    run(cx, exits::Open);
    settle(workspace, cx);
    run(cx, exits::FetchMullvad);
    settle(workspace, cx);
    run(cx, exits::Close);
}

/// What the address field of the form in the focused account manager holds.
fn address(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> String {
    let field = proxy_field(workspace, cx).expect("a form is open");
    cx.update(|_, cx| field.read(cx).value().to_string())
}

fn proxy_field(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
) -> Option<Entity<InputState>> {
    let p = panel(workspace, cx);
    cx.update(|_, cx| workspace.read(cx).exit_field(p))
}

/// The sheet opens by key and by click and asks nobody anything; a list
/// comes only once its button or key is pressed, and goes the same way.
#[gpui::test]
fn a_list_comes_when_it_is_asked_for(cx: &mut TestAppContext) {
    let (workspace, kept, cx) = window(cx, &[NetworkPolicy::Direct], "{}");
    let sheet = |cx: &mut VisualTestContext| snap(&workspace, cx).exits;
    cx.simulate_keystrokes("v");
    settle(&workspace, cx);
    let open = sheet(cx).expect("the sheet is open");
    assert_eq!(open.lists, Some(Vec::new()));
    assert!(open.may_fetch);
    assert!(!shows(cx, ".exits.forget_mullvad"), "nothing to forget");
    assert_eq!(kept.asked.load(Ordering::SeqCst), 0, "nobody was asked");

    cx.simulate_keystrokes("m");
    settle(&workspace, cx);
    let all = vec![ExitListSnap {
        list: "mullvad",
        exits: 3,
        up: 2,
        countries: 2,
    }];
    assert_eq!(sheet(cx).unwrap().lists, Some(all.clone()));
    assert_eq!(kept.asked.load(Ordering::SeqCst), 1);
    cx.simulate_keystrokes("shift-m");
    settle(&workspace, cx);
    assert_eq!(sheet(cx).unwrap().lists, Some(Vec::new()));
    cx.simulate_keystrokes("escape");
    assert_eq!(sheet(cx), None);

    click(cx, ".account.vpn_exits");
    settle(&workspace, cx);
    click(cx, ".exits.fetch_mullvad");
    settle(&workspace, cx);
    assert_eq!(sheet(cx).unwrap().lists, Some(all.clone()));
    // The VPN of the other provider is off.
    click(cx, ".exits.fetch_ivpn");
    settle(&workspace, cx);
    let failed = sheet(cx).unwrap();
    assert_eq!(
        (failed.problem, failed.lists),
        (Some("no_tunnel"), Some(all))
    );
    click(cx, ".exits.forget_mullvad");
    settle(&workspace, cx);
    click(cx, ".exits.close");
    assert_eq!(sheet(cx), None);
    assert_eq!(kept.asked.load(Ordering::SeqCst), 3);
}

/// Where the setting says never, and where it cannot be read, no press asks
/// a provider.
#[gpui::test]
fn the_setting_forbids_asking(cx: &mut TestAppContext) {
    let never = r#"{ "network.vpn_exits.fetch_lists": "never" }"#;
    let (workspace, kept, cx) = window(cx, &[NetworkPolicy::Direct], never);
    cx.simulate_keystrokes("v");
    settle(&workspace, cx);
    cx.simulate_keystrokes("m");
    settle(&workspace, cx);
    let sheet = snap(&workspace, cx).exits.expect("the sheet is open");
    assert!(!sheet.may_fetch);
    assert_eq!(sheet.problem, Some("not_allowed"));
    assert_eq!(kept.asked.load(Ordering::SeqCst), 0);
}

/// The form for a new account leads to the sheet while there is no list,
/// has the keys again after it, and is filled in with an exit by key and by
/// click. The exit counts until another address is typed.
#[gpui::test]
fn a_new_account_gets_an_exit_from_the_form(cx: &mut TestAppContext) {
    let (workspace, _kept, cx) = window(cx, &[NetworkPolicy::Direct], "{}");
    let form = |cx: &mut VisualTestContext| snap(&workspace, cx).add.expect("the form is open");
    run(cx, add::Add);
    run(
        cx,
        add::UseConnection {
            connection: add::Connection::Proxy,
        },
    );
    settle(&workspace, cx);
    assert!(!shows(cx, ".add.exit.mullvad"), "there is no list yet");
    cx.simulate_keystrokes("alt-v");
    settle(&workspace, cx);
    cx.simulate_keystrokes("m");
    settle(&workspace, cx);
    cx.simulate_keystrokes("escape");
    assert!(snap(&workspace, cx).exits.is_none());

    cx.simulate_keystrokes("alt-m");
    settle(&workspace, cx);
    let first = address(&workspace, cx);
    assert!(first.starts_with("socks5h://10.124.0."), "{first}");
    assert!(form(cx).exit);
    assert_eq!(form(cx).warnings, Vec::<&str>::new());
    click(cx, ".add.exit.mullvad");
    settle(&workspace, cx);
    let second = address(&workspace, cx);
    assert_ne!(first, second, "another one");
    assert!(form(cx).exit);

    let field = proxy_field(&workspace, cx).expect("a field");
    cx.update(|window, cx| field.update(cx, |f, cx| f.set_value("socks5h://", window, cx)));
    cx.run_until_parked();
    assert!(!form(cx).exit, "an address of the user's own");
    cx.update(|window, cx| field.update(cx, |f, cx| f.set_value(second, window, cx)));
    cx.run_until_parked();
    assert!(form(cx).exit);
}

/// Two accounts never get the same exit, also where one of them only has it
/// in an open form, and a form that closes lets go of its own.
#[gpui::test]
fn no_exit_is_offered_twice(cx: &mut TestAppContext) {
    let networks = [exit(1), NetworkPolicy::Direct, NetworkPolicy::Direct];
    let (workspace, _kept, cx) = window(cx, &networks, "{}");
    with_list(&workspace, cx);
    let proxy = || connection::UseConnection {
        connection: add::Connection::Proxy,
    };
    // One is another account's and one is out of service: one is left.
    run(cx, account::Connection { account: Some(2) });
    run(cx, proxy());
    cx.simulate_keystrokes("alt-m");
    settle(&workspace, cx);
    assert_eq!(address(&workspace, cx), "socks5h://10.124.0.2:1080");
    cx.simulate_keystrokes("alt-m");
    settle(&workspace, cx);
    assert!(shows(cx, ".connection.exit.mullvad"));
    assert!(snap(&workspace, cx).connection.expect("open").exit);

    run(cx, connection::Cancel);
    run(cx, account::Connection { account: Some(3) });
    run(cx, proxy());
    cx.simulate_keystrokes("alt-m");
    settle(&workspace, cx);
    assert_eq!(address(&workspace, cx), "socks5h://10.124.0.2:1080");
}

/// A list of the user's own may hold any proxy, so the form warns of the way
/// to it as it does for an address that is typed, and promises no VPN.
#[gpui::test]
fn an_exit_of_an_own_list_is_warned_of(cx: &mut TestAppContext) {
    let (workspace, kept, cx) = window(cx, &[NetworkPolicy::Direct], "{}");
    let file = std::env::temp_dir().join(format!("kyubi-exits-own-{}", AcctId::new_random()));
    std::fs::write(&file, "192.168.1.50:1080\n").expect("the list");
    let loaded = kept.runtime.block_on(kept.manager.load_exits(file.clone()));
    let _removed = std::fs::remove_file(&file);
    assert_eq!(loaded.expect("answered").expect("taken").len(), 1);
    run(cx, account::Connection::default());
    run(
        cx,
        connection::UseConnection {
            connection: add::Connection::Proxy,
        },
    );
    settle(&workspace, cx);
    cx.simulate_keystrokes("alt-e");
    settle(&workspace, cx);
    let form = snap(&workspace, cx).connection.expect("open");
    assert!(form.exit);
    assert_eq!(form.warnings, ["clear_hop"]);
}

/// A form is not sent while another exit is being picked for it: what it
/// shows then is no longer its own.
#[gpui::test]
fn no_form_is_sent_before_its_exit_is_there(cx: &mut TestAppContext) {
    let (workspace, kept, cx) = window(cx, &[NetworkPolicy::Direct], "{}");
    with_list(&workspace, cx);
    run(cx, account::Connection::default());
    run(
        cx,
        connection::UseConnection {
            connection: add::Connection::Proxy,
        },
    );
    cx.simulate_keystrokes("alt-m");
    settle(&workspace, cx);
    let p = panel(&workspace, cx);
    // Both in one turn, so that no answer comes between them.
    workspace.update_in(cx, |ws, window, cx| {
        ws.pick_exit(ExitSource::Mullvad, window, cx);
        ws.connection_step(ConnectAct::Submit, window, cx);
    });
    let problem = workspace.update(cx, |ws, _| {
        let form = ws.account_page.connecting.get(&p);
        form.expect("still open").problem.clone()
    });
    assert_eq!(problem.as_deref(), Some(STILL_PICKING));
    assert!(kept.sent[0].lock().expect("no panic").is_empty());
    settle(&workspace, cx);
    assert!(snap(&workspace, cx).connection.expect("open").exit);
}

/// What an account's settings say when its profile is activated: what nobody
/// set changes nothing, and what cannot be read neither draws nor changes.
#[test]
fn the_settings_say_when_an_exit_changes() {
    let of = |text: &str| {
        let config = std::env::temp_dir().join(format!("kyubi-exits-{}", AcctId::new_random()));
        std::fs::create_dir_all(&config).expect("a directory");
        std::fs::write(config.join("settings.jsonc"), text).expect("the settings file");
        let mut settings = settings(&config);
        let _removed = std::fs::remove_dir_all(&config);
        let acct = AcctId::new_random().to_string();
        let info = AccountInfo {
            profile: DEFAULT_PROFILE.to_owned(),
            network: Policy::Proxy,
        };
        settings.set_account(&acct, info);
        exit_settings(&settings, &acct)
    };
    assert_eq!(of("{}").change, ExitChange::ByHand);
    assert_ne!(of("{}").rules, Rules::Unread);
    let each = of(r#"{ "network.vpn_exits.change": "when-connecting" }"#);
    assert_eq!(each.change, ExitChange::WhenConnecting);
    let broken = of(r#"{ "network.vpn_exits.change": "sometimes" }"#);
    assert_eq!(broken.change, ExitChange::Unread);
    let broken = of(r#"{ "network.vpn_exits.countries": ["Japan"] }"#);
    assert_eq!(broken.rules, Rules::Unread);
}

/// The countries in the settings hold for a form, and one that leaves no
/// exit says so and fills nothing in.
#[gpui::test]
fn the_countries_hold_for_a_form(cx: &mut TestAppContext) {
    let only = r#"{ "network.vpn_exits.countries": ["SE"] }"#;
    let (workspace, _kept, cx) = window(cx, &[NetworkPolicy::Direct], only);
    with_list(&workspace, cx);
    run(cx, account::Connection::default());
    run(
        cx,
        connection::UseConnection {
            connection: add::Connection::Proxy,
        },
    );
    cx.simulate_keystrokes("alt-m");
    settle(&workspace, cx);
    assert_eq!(address(&workspace, cx), "", "the Swedish one is down");
    assert!(!snap(&workspace, cx).connection.expect("open").exit);
}

/// An account with an exit has "New exit" on its page, which changes it to
/// another one of its list; an account without one has not.
#[gpui::test]
fn an_account_gets_another_exit(cx: &mut TestAppContext) {
    let networks = [exit(1), NetworkPolicy::Direct];
    let (workspace, kept, cx) = window(cx, &networks, "{}");
    with_list(&workspace, cx);
    assert!(snap(&workspace, cx).exit);
    assert!(shows(cx, ".account.new_exit"));
    cx.simulate_keystrokes("e");
    settle(&workspace, cx);
    let (manager, acct) = (Arc::clone(&kept.manager), kept.accts[0]);
    wait_for(cx, || {
        // The actor ends at once when it is told to stop.
        kept.sent[0].lock().expect("no panic").clear();
        manager.network_of(acct) == Some(exit(2))
    });

    cx.simulate_keystrokes("j");
    assert!(!snap(&workspace, cx).exit);
    assert!(!shows(cx, ".account.new_exit"));
    run(cx, account::NewExit { account: Some(2) });
    settle(&workspace, cx);
    assert!(status(&workspace, cx).is_some_and(|s| s.starts_with("Refused")));
    assert_eq!(
        manager.network_of(kept.accts[1]),
        Some(NetworkPolicy::Direct)
    );
}

/// The form of an account that has an exit begins with it, and another
/// address typed there is a proxy like any other.
#[gpui::test]
fn the_form_knows_the_exit_an_account_has(cx: &mut TestAppContext) {
    let (workspace, _kept, cx) = window(cx, &[exit(1)], "{}");
    cx.simulate_keystrokes("c");
    settle(&workspace, cx);
    let form = |cx: &mut VisualTestContext| snap(&workspace, cx).connection.expect("open");
    assert!(form(cx).exit);
    let field = proxy_field(&workspace, cx);
    type_in(field, "1", cx);
    assert!(!form(cx).exit);
    let network = cx.update(|_, cx| workspace.read(cx).accounts[0].policy);
    assert_eq!(network, Policy::Proxy);
}

/// Neither the snapshot nor what a screen reader is told names an exit.
#[gpui::test]
fn no_exit_is_named_outside_the_window(cx: &mut TestAppContext) {
    let (workspace, _kept, cx) = window(cx, &[exit(1)], "{}");
    let named = |text: &str| {
        ["10.124", "jp-osa", "Osaka"]
            .iter()
            .any(|w| text.contains(w))
    };
    let mut seen = HashSet::new();
    for act in ["v", "escape", "c"] {
        cx.simulate_keystrokes(act);
        settle(&workspace, cx);
        let snapshot = cx.update(|_, cx| format!("{:?}", workspace.read(cx).snapshot(cx)));
        assert!(!named(&snapshot), "{act}");
        seen.insert(snapshot);
    }
    assert_eq!(seen.len(), 3, "each of them is another view");
}
