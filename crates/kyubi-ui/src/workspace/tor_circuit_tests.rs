// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of the Tor circuits on an account's page (`tor_circuit.rs`,
//! D1350): who is asked and when, what is drawn, and what stays hidden. The
//! actor is the fake of `account_page_tests.rs`. Which stops a circuit has is
//! tested in `tests/core/tor_circuit.rs`.

use std::net::IpAddr;
use std::time::Duration;

use gpui::{Entity, TestAppContext, VisualTestContext};
use kyubi_core::account_state::AccountState;
use kyubi_core::egress::NetworkPolicy;
use kyubi_core::tor_circuit::STALE_MS;
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::tor_service::Hop;
use kyubi_matrix::storage::AcctId;
use kyubi_settings::store::AccountInfo;
use tokio::sync::oneshot;

use super::Workspace;
use super::account_manager::manager_actions as manager;
use super::account_page::actions as account;
use super::account_page_tests::{Sent, keeping, run, shows, status, take};
use super::reroute::{For, Next};
use super::stage_tests::Config;
use super::tor_circuit::CircuitSnap;
use super::view_tests::{click, workspace_of};
use crate::settings::SettingsGlobal;
use crate::snapshot::ModelSnap;

/// Two public resolvers, whose network the tables name.
const ENTRY: &str = "9.9.9.9";
const EXIT: &str = "8.8.8.8";

type Answer = oneshot::Sender<Vec<Vec<Hop>>>;

/// Two accounts over kyubi's Tor, the page of the first open in a window in
/// front.
fn page(cx: &mut TestAppContext) -> (Entity<Workspace>, [Sent; 2], &mut VisualTestContext) {
    let (a, a_sent) = keeping(AcctId::new_random());
    let (b, b_sent) = keeping(AcctId::new_random());
    let (workspace, cx) = workspace_of(cx, vec![a, b]);
    cx.update(|window, _| window.activate_window());
    workspace.update(cx, |ws, _| {
        for account in &mut ws.accounts {
            account.policy = NetworkPolicy::Tor;
        }
    });
    run(cx, account::TorCircuit { account: Some(1) });
    draw(&workspace, cx);
    (workspace, [a_sent, b_sent], cx)
}

/// Draws a frame.
fn draw(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) {
    workspace.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
}

/// Time goes by and the page looks at it, as its timer does outside a test.
fn later(workspace: &Entity<Workspace>, ms: u64, cx: &mut VisualTestContext) {
    cx.executor().advance_clock(Duration::from_millis(ms));
    workspace.update(cx, Workspace::look_at_circuits);
    cx.run_until_parked();
}

/// The questions about circuits that were sent, oldest first.
fn asked(sent: &Sent) -> Vec<Answer> {
    take(sent, |command| match command {
        Command::TorCircuits { done } => Ok(done),
        other => Err(Box::new(other)),
    })
}

fn one(sent: &Sent) -> Answer {
    let mut asked = asked(sent);
    assert_eq!(asked.len(), 1, "it is asked once");
    asked.remove(0)
}

fn relay(address: &str) -> Hop {
    let address: IpAddr = address.parse().expect("an address");
    Hop::Relay {
        addresses: vec![address],
    }
}

fn to_the_web() -> Vec<Hop> {
    vec![relay(ENTRY), relay("192.0.2.1"), relay(EXIT)]
}

fn answer(done: Answer, circuits: Vec<Vec<Hop>>, cx: &mut VisualTestContext) {
    done.send(circuits).expect("the window waits");
    cx.run_until_parked();
}

fn snap(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<CircuitSnap> {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        match ws.panel_model(ws.layout.focused_panel(), cx) {
            Some(ModelSnap::AccountManager(manager)) => manager.circuit,
            _ => panic!("an account manager has the focus"),
        }
    })
}

fn says(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> &'static str {
    snap(workspace, cx).expect("it goes through Tor").says
}

fn tree(cx: &mut VisualTestContext) -> String {
    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
        window.debug_a11y_tree_json().expect("the tree is there")
    })
}

/// The page asks about its own account alone, draws the way to the
/// homeserver with each relay's country, and keeps the addresses out of the
/// snapshot and the accessibility tree, shown or not.
#[gpui::test]
fn the_page_draws_the_circuit_in_use(cx: &mut TestAppContext) {
    let (workspace, [a, b], cx) = page(cx);
    assert_eq!(says(&workspace, cx), "asking");
    answer(one(&a), vec![to_the_web()], cx);
    assert!(asked(&b).is_empty(), "the other account is not asked about");

    let drawn = snap(&workspace, cx).expect("it goes through Tor");
    assert_eq!(drawn.says, "circuits");
    assert_eq!(
        drawn.circuits,
        [["computer", "entry", "middle", "exit", "homeserver"]]
    );
    assert!(!drawn.addresses, "hidden at first");
    let hidden = tree(cx);
    assert!(hidden.contains("Entry relay, "), "its country is said");
    assert!(hidden.contains("Middle relay, country not known"));
    assert!(hidden.contains("Show the IP addresses"));

    click(cx, ".connection.circuit.1.stop.4.address");
    assert!(snap(&workspace, cx).is_some_and(|s| s.addresses));
    let shown = tree(cx);
    assert!(shown.contains("Hide the IP addresses"));
    for text in [hidden, shown, format!("{drawn:?}")] {
        for address in [ENTRY, EXIT, "192.0.2.1"] {
            assert!(!text.contains(address));
        }
    }
    cx.simulate_keystrokes("i");
    assert!(snap(&workspace, cx).is_some_and(|s| !s.addresses));
}

/// A bridge and an onion service have neither a country nor an address.
#[gpui::test]
fn a_bridge_and_an_onion_homeserver_have_no_address(cx: &mut TestAppContext) {
    let (workspace, [a, _], cx) = page(cx);
    let circuit = vec![Hop::Bridge, relay(ENTRY), relay(EXIT), Hop::Onion];
    answer(one(&a), vec![circuit, vec![Hop::Onion]], cx);
    let drawn = snap(&workspace, cx).expect("it goes through Tor");
    assert_eq!(
        drawn.circuits,
        [
            vec![
                "computer",
                "bridge",
                "middle",
                "meeting",
                "onion_relays",
                "onion_homeserver"
            ],
            vec![]
        ]
    );
    for (stop, has) in [(1, false), (2, false), (3, true), (4, true), (5, false)] {
        let id = format!(".connection.circuit.1.stop.{stop}.address");
        assert_eq!(shows(cx, &id), has, "{stop}");
    }
    assert!(tree(cx).contains("This circuit cannot be drawn."));
}

/// It is asked again after three seconds and not before, an answer that is
/// too old is not drawn, and an unanswered question is asked again.
#[gpui::test]
fn it_is_asked_again_and_an_old_answer_goes(cx: &mut TestAppContext) {
    let (workspace, [a, _], cx) = page(cx);
    answer(one(&a), vec![to_the_web()], cx);
    later(&workspace, 2_900, cx);
    assert!(asked(&a).is_empty(), "too soon");
    later(&workspace, 200, cx);
    let silent = one(&a);
    assert_eq!(says(&workspace, cx), "circuits");
    later(&workspace, STALE_MS, cx);
    assert_eq!(says(&workspace, cx), "asking", "the old one is not drawn");
    let again = one(&a);
    answer(again, Vec::new(), cx);
    assert_eq!(says(&workspace, cx), "none_in_use");
    assert!(
        silent.send(vec![to_the_web()]).is_err(),
        "nobody waits for the one that was asked before"
    );
}

/// An actor that is gone drops the question: nothing is connected.
#[gpui::test]
fn a_dropped_question_means_none(cx: &mut TestAppContext) {
    let (workspace, [a, _], cx) = page(cx);
    drop(one(&a));
    cx.run_until_parked();
    assert_eq!(says(&workspace, cx), "none_in_use");
}

/// A window behind another asks nothing, and hides what the user had shown.
/// Leaving the page hides it too.
#[gpui::test]
fn only_the_window_in_front_asks(cx: &mut TestAppContext) {
    let (workspace, [a, b], cx) = page(cx);
    answer(one(&a), vec![to_the_web()], cx);
    run(cx, account::ToggleCircuitAddresses);
    assert!(snap(&workspace, cx).is_some_and(|s| s.addresses));
    cx.deactivate_window();
    cx.run_until_parked();
    assert!(snap(&workspace, cx).is_some_and(|s| !s.addresses));
    later(&workspace, STALE_MS + 1, cx);
    assert!(asked(&a).is_empty(), "nobody looks");
    assert!(tree(cx).contains("while this window is in front"));
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    answer(one(&a), vec![to_the_web()], cx);

    run(cx, account::ToggleCircuitAddresses);
    run(cx, manager::SelectNext);
    assert_eq!(says(&workspace, cx), "asking", "the other account's");
    assert_eq!(asked(&b).len(), 1);
    run(cx, manager::SelectPrev);
    assert_eq!(says(&workspace, cx), "asking", "what was left is forgotten");
    answer(one(&a), vec![to_the_web()], cx);
    assert!(snap(&workspace, cx).is_some_and(|s| !s.addresses));
}

/// Another profile in the window ends the looking: nothing is asked any
/// more, and what was shown is hidden once the user is back.
#[gpui::test]
fn another_profile_in_the_window_ends_it(cx: &mut TestAppContext) {
    let (workspace, [a, _], cx) = page(cx);
    answer(one(&a), vec![to_the_web()], cx);
    run(cx, account::ToggleCircuitAddresses);
    workspace.update_in(cx, Workspace::step_back);
    later(&workspace, 4_000, cx);
    assert!(asked(&a).is_empty(), "nobody looks");
    workspace.update_in(cx, Workspace::come_forward);
    draw(&workspace, cx);
    answer(one(&a), vec![to_the_web()], cx);
    assert!(snap(&workspace, cx).is_some_and(|s| !s.addresses));
}

/// What the actor before a restart used is never taken for the circuit of
/// the one after it, whenever its answer comes.
#[gpui::test]
fn an_old_actors_circuit_is_not_the_new_ones(cx: &mut TestAppContext) {
    let (workspace, [a, _], cx) = page(cx);
    answer(one(&a), vec![to_the_web()], cx);
    later(&workspace, 3_000, cx);
    let old = one(&a);
    let acct = workspace.read_with(cx, |ws, _| ws.accounts[0].acct);
    let (handle, next_sent) = keeping(acct);
    workspace.update(cx, |ws, cx| {
        let next = Next {
            why: For::Change,
            handle,
            policy: NetworkPolicy::Tor,
            state: AccountState::Starting,
            enabled: true,
            held: false,
            unsaved: false,
        };
        ws.take_over(0, next, cx);
        // Before the next frame, which drops the question.
        old.send(vec![to_the_web()]).expect("the window waits");
    });
    cx.run_until_parked();
    assert_eq!(says(&workspace, cx), "asking");
    answer(one(&next_sent), Vec::new(), cx);
    assert_eq!(says(&workspace, cx), "none_in_use");
    workspace.update(cx, |ws, _| ws.accounts[0].state = AccountState::Paused);
    draw(&workspace, cx);
    assert_eq!(says(&workspace, cx), "not_connected");
}

/// Over the user's own Tor the page says that it cannot tell, and without
/// Tor it says nothing. Neither asks.
#[gpui::test]
fn another_connection_has_no_circuit_to_show(cx: &mut TestAppContext) {
    let (workspace, [a, _], cx) = page(cx);
    drop(asked(&a));
    for (policy, said) in [
        (NetworkPolicy::TorExternal, Some("unseen")),
        (NetworkPolicy::Direct, None),
        (NetworkPolicy::Proxy, None),
    ] {
        workspace.update(cx, |ws, _| ws.accounts[0].policy = policy);
        draw(&workspace, cx);
        assert_eq!(snap(&workspace, cx).map(|s| s.says), said);
        assert!(asked(&a).is_empty());
    }
    run(cx, account::TorCircuit { account: Some(1) });
    assert!(status(&workspace, cx).is_some_and(|s| s.starts_with("Refused")));
    run(cx, account::ToggleCircuitAddresses);
    assert!(status(&workspace, cx).is_some_and(|s| s.contains("no relay")));
}

/// `privacy.tor_circuit` says what is drawn without a press, and a press
/// turns it round.
#[gpui::test]
fn the_setting_says_what_is_drawn(cx: &mut TestAppContext) {
    let (workspace, [a, _], cx) = page(cx);
    answer(one(&a), vec![to_the_web()], cx);
    let acct = workspace.read_with(cx, |ws, _| ws.accounts[0].acct.to_string());
    let info = AccountInfo {
        profile: "default".to_owned(),
        network: NetworkPolicy::Tor,
    };
    for (value, country, addresses) in [
        (r#""hidden""#, false, false),
        (r#""countries""#, true, false),
        (r#""addresses""#, true, true),
        ("7", false, false),
    ] {
        let text = format!(r#"{{ "privacy.tor_circuit": {value} }}"#);
        let mut settings = Config::new(&[("default", &text)]).load();
        settings.set_account(&acct, info.clone());
        cx.update(|_, cx| cx.set_global(SettingsGlobal(settings)));
        draw(&workspace, cx);
        let drawn = snap(&workspace, cx).expect("it goes through Tor");
        assert_eq!(drawn.addresses, addresses, "{value}");
        assert_eq!(tree(cx).contains("Entry relay, "), country, "{value}");
        run(cx, account::ToggleCircuitAddresses);
        let pressed = snap(&workspace, cx).expect("it goes through Tor");
        assert_eq!(pressed.addresses, !addresses, "{value}");
        // Losing the focus hides what was shown, and shows nothing.
        cx.deactivate_window();
        cx.update(|window, _| window.activate_window());
        cx.run_until_parked();
        let back = snap(&workspace, cx).expect("it goes through Tor");
        assert!(!back.addresses, "{value}");
        // The page is left, which ends the press.
        run(cx, manager::SelectNext);
        run(cx, manager::SelectPrev);
        answer(asked(&a).remove(0), vec![to_the_web()], cx);
    }
}
