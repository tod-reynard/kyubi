// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of a space's own room order (D450): the order button, its
//! menu and the actions while a space's tab is shown, what goes to the
//! account and what goes to a settings file, and what the list shows before
//! and after the account answers.

use std::sync::{Arc, Mutex};

use gpui::{Entity, TestAppContext, VisualTestContext};
use kyubi_matrix::account::actor::{
    AccountEvent, AccountHandle, AccountState, ActorGone, Command, Tab,
};
use kyubi_matrix::account::room_settings::{RoomChange, RoomSettingsError, SpaceSetting};
use kyubi_matrix::account::rows::RoomKey;
use kyubi_matrix::storage::{AcctId, Added, NetworkPolicy};
use serde_json::{Value, json};
use tokio::sync::oneshot;

use super::super::context_menu::actions::{Open, Subject};
use super::super::{AccountStart, Workspace};
use super::model;
use super::navigator::{browsing, settings};
use crate::accounts::navigator as nav;
use crate::snapshot::ModelSnap;

/// The space the tests browse, and another.
const WORK: RoomKey = RoomKey(10);
const OTHER: RoomKey = RoomKey(40);

/// Where the answer to a change goes.
type Answer = oneshot::Sender<Result<(), RoomSettingsError>>;

/// A change the account was asked for: the space, the value, and where the
/// answer goes.
type Asked = (RoomKey, Option<Value>, Answer);

/// An account that keeps the changes it is asked for until the test answers
/// them, or that has stopped.
struct Keeping {
    acct: AcctId,
    asked: Arc<Mutex<Vec<Asked>>>,
    watched: Arc<Mutex<Vec<String>>>,
    stopped: bool,
}

impl Keeping {
    fn new(stopped: bool) -> Self {
        Self {
            acct: AcctId::new_random(),
            asked: Arc::default(),
            watched: Arc::default(),
            stopped,
        }
    }

    fn change(&self, room: RoomKey, changes: &[RoomChange], done: Answer) {
        let [change] = changes else {
            panic!("one change");
        };
        assert_eq!(change.key, "navigator.sort");
        let mut asked = self.asked.lock().expect("not poisoned");
        asked.push((room, change.value.clone(), done));
    }
}

impl AccountHandle for Keeping {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        if self.stopped {
            return Err(ActorGone);
        }
        match command {
            Command::ChangeRoomSettings {
                room,
                changes,
                done,
            } => self.change(room, &changes, done),
            Command::WatchSpaceSetting { key } => {
                if let Ok(mut watched) = self.watched.lock() {
                    watched.push(key);
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

struct Account {
    acct: AcctId,
    asked: Arc<Mutex<Vec<Asked>>>,
}

impl Account {
    /// The oldest change not answered.
    fn next(&self) -> Asked {
        self.asked.lock().expect("not poisoned").remove(0)
    }

    fn waiting(&self) -> usize {
        self.asked.lock().expect("not poisoned").len()
    }
}

fn keeping(
    cx: &mut TestAppContext,
    stopped: bool,
) -> (Entity<Workspace>, Account, &mut VisualTestContext) {
    let handle = Arc::new(Keeping::new(stopped));
    let (acct, asked) = (handle.acct, Arc::clone(&handle.asked));
    let (workspace, cx) = browsing(cx, handle);
    (workspace, Account { acct, asked }, cx)
}

/// The order on screen, whether it is the space's own, and the status line.
fn order(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> (&'static str, bool, String) {
    cx.run_until_parked();
    cx.update(|_, cx| {
        let ws = ws.read(cx);
        let said = ws.status.as_ref().map(|s| s.text().to_string());
        ws.layout
            .panels()
            .into_iter()
            .find_map(|p| match ws.panel_model(p, cx) {
                Some(ModelSnap::Navigator { sort, sort_own, .. }) => Some((sort, sort_own)),
                _ => None,
            })
            .map(|(sort, own)| (sort, own, said.unwrap_or_default()))
            .expect("a navigator")
    })
}

fn names(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<String> {
    cx.update(|_, cx| {
        let rows = ws.read(cx).nav_rows();
        rows.into_iter().map(|row| row.name).collect()
    })
}

fn selected(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<String> {
    cx.update(|_, cx| ws.read(cx).nav_selected().map(|row| row.name))
}

/// The account's report: each space with its own value and what applies.
fn report(
    ws: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    spaces: &[(RoomKey, Option<&str>, &str)],
) {
    report_of(0, ws, cx, spaces);
}

/// The report of account `index`, as its actor sends it.
fn report_of(
    index: usize,
    ws: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    spaces: &[(RoomKey, Option<&str>, &str)],
) {
    let values: Vec<_> = spaces
        .iter()
        .map(|(space, own, applies)| {
            let found = SpaceSetting {
                own: own.map(|own| json!(own)),
                applies: Some(json!(applies)),
            };
            (*space, found)
        })
        .collect();
    let event = AccountEvent::SpaceSettings {
        key: "navigator.sort".to_owned(),
        values,
    };
    ws.update(cx, |ws, cx| ws.account_event(index, event, cx));
    cx.run_until_parked();
}

fn answer(cx: &mut VisualTestContext, asked: Asked, answer: Result<(), RoomSettingsError>) {
    asked.2.send(answer).expect("the window waits");
    cx.run_until_parked();
}

/// A press while a space is shown goes to the account, for that space, and
/// into no settings file. The list changes at once, with the same room
/// selected, and other tabs keep the usual order.
#[gpui::test]
fn a_press_on_a_space_s_tab_is_for_that_space(cx: &mut TestAppContext) {
    let (ws, account, cx) = keeping(cx, false);
    let dir = std::env::temp_dir().join(format!("kyubi-space-order-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a directory");
    let mut store = settings(&dir);
    store.set_account(
        &account.acct.to_string(),
        kyubi_settings::store::AccountInfo {
            profile: "default".to_owned(),
            network: kyubi_core::egress::NetworkPolicy::Direct,
        },
    );
    cx.update(|_, cx| cx.set_global(crate::settings::SettingsGlobal(store)));
    let recent = names(&ws, cx);
    cx.dispatch_action(nav::SelectNext);
    assert_eq!(selected(&ws, cx).as_deref(), Some("design"));

    cx.simulate_keystrokes("space n s");
    assert_eq!(order(&ws, cx), ("name", true, String::new()));
    let by_name = names(&ws, cx);
    assert_ne!(by_name, recent);
    assert_eq!(selected(&ws, cx).as_deref(), Some("design"));
    let asked = account.next();
    assert_eq!((asked.0, &asked.1), (WORK, &Some(json!("name"))));
    report(&ws, cx, &[(WORK, Some("name"), "name")]);
    answer(cx, asked, Ok(()));
    assert_eq!(order(&ws, cx), ("name", true, String::new()));
    assert!(
        !dir.join("profiles").exists() && !dir.join("accounts").exists(),
        "nothing about the space is in a settings file"
    );

    // Another tab shows the usual order, and a press there changes that.
    ws.update(cx, |ws, cx| ws.browse_tab(Tab::Outside, cx));
    assert_eq!(order(&ws, cx), ("recent", false, String::new()));
    cx.dispatch_action(nav::SetSort {
        sort: kyubi_settings::groups::RoomSort::SpaceOrder,
    });
    assert_eq!(order(&ws, cx), ("space-order", false, String::new()));
    assert_eq!(account.waiting(), 0);
    assert!(dir.join("profiles").exists());

    // The space keeps its own; one without any follows the usual order.
    ws.update(cx, |ws, cx| ws.browse_tab(Tab::Space(WORK), cx));
    assert_eq!(order(&ws, cx).0, "name");
    ws.update(cx, |ws, cx| ws.browse_tab(Tab::Space(OTHER), cx));
    assert_eq!(order(&ws, cx), ("space-order", false, String::new()));
    let _left_behind = std::fs::remove_dir_all(&dir);
}

/// The way back is offered only for a space with an order of its own, and
/// takes that away.
#[gpui::test]
fn the_way_back_is_the_usual_order(cx: &mut TestAppContext) {
    let (ws, account, cx) = keeping(cx, false);
    cx.simulate_keystrokes("space n u");
    let (sort, own, said) = order(&ws, cx);
    assert_eq!((sort, own), ("recent", false));
    assert!(said.starts_with("Refused"), "{said}");
    assert_eq!(account.waiting(), 0);

    report(&ws, cx, &[(WORK, Some("name"), "name")]);
    assert_eq!(order(&ws, cx).0, "name");
    cx.simulate_keystrokes("space n u");
    assert_eq!(order(&ws, cx), ("recent", false, String::new()));
    let asked = account.next();
    assert_eq!((asked.0, &asked.1), (WORK, &None));
    report(&ws, cx, &[(WORK, None, "recent")]);
    answer(cx, asked, Ok(()));
    assert_eq!(order(&ws, cx), ("recent", false, String::new()));

    // A space the account has left keeps none.
    report(&ws, cx, &[(WORK, Some("name"), "name")]);
    report(&ws, cx, &[]);
    assert_eq!(order(&ws, cx).0, "recent");
}

/// Presses follow the order on screen, not the last one answered, and only
/// the answer to the newest one counts. Refused, the list goes back to what
/// the account last reported and the status line says why.
#[gpui::test]
fn a_refused_order_goes_back_and_says_why(cx: &mut TestAppContext) {
    let (ws, account, cx) = keeping(cx, false);
    report(&ws, cx, &[(WORK, Some("recent"), "recent")]);
    cx.dispatch_action(nav::NextSort);
    cx.dispatch_action(nav::NextSort);
    assert_eq!(order(&ws, cx).0, "space-order");
    let (first, second) = (account.next(), account.next());
    assert_eq!(first.1, Some(json!("name")));
    assert_eq!(second.1, Some(json!("space-order")));
    answer(cx, first, Err(RoomSettingsError::NotSaved));
    assert_eq!(order(&ws, cx), ("space-order", true, String::new()));
    answer(cx, second, Err(RoomSettingsError::NotSaved));
    let (sort, _, said) = order(&ws, cx);
    assert_eq!(sort, "recent");
    assert!(said.contains("could not be saved"), "{said}");
}

/// A stopped account takes no change, which is said.
#[gpui::test]
fn a_stopped_account_takes_no_order(cx: &mut TestAppContext) {
    let (ws, _, cx) = keeping(cx, true);
    cx.dispatch_action(nav::NextSort);
    let (sort, own, said) = order(&ws, cx);
    assert_eq!((sort, own), ("recent", false));
    assert!(said.contains("the account has stopped"), "{said}");
}

/// Where something else decides over the space's own order, the list shows
/// what applies and the status line says so once.
#[gpui::test]
fn what_decides_over_an_own_order_is_said_once(cx: &mut TestAppContext) {
    let (ws, account, cx) = keeping(cx, false);
    cx.dispatch_action(nav::NextSort);
    let asked = account.next();
    report(&ws, cx, &[(WORK, Some("name"), "space-order")]);
    answer(cx, asked, Ok(()));
    let (sort, own, said) = order(&ws, cx);
    assert_eq!((sort, own), ("space-order", false));
    assert!(said.contains("still decides"), "{said}");
    ws.update(cx, |ws, _| ws.status = None);
    report(&ws, cx, &[(WORK, Some("name"), "space-order")]);
    assert_eq!(order(&ws, cx).2, "");
}

/// The order button has a menu of the orders the list is not in, and of the
/// way back while the space has its own; a space's tab offers that too. A
/// screen reader hears whose order it is.
#[gpui::test]
fn the_order_button_and_a_space_s_tab_have_the_way_back(cx: &mut TestAppContext) {
    let (ws, account, cx) = keeping(cx, false);
    let of = |cx: &mut VisualTestContext, on: &Subject| {
        cx.run_until_parked();
        cx.update(|window, cx| ws.read(cx).menu_entries(on, window, cx))
    };
    let panel = cx.update(|_, cx| ws.read(cx).layout.focused_panel().raw());
    let button = Subject::RoomOrder { panel };
    let tab = Subject::Space {
        account: 1,
        tab: "10".to_owned(),
    };
    assert_eq!(of(cx, &button), ["name", "space_order"]);
    assert!(!of(cx, &tab).contains(&"usual"));
    let label = |cx: &mut VisualTestContext| cx.update(|_, cx| ws.read(cx).sort_label());
    assert!(label(cx).contains("the usual order"));

    report(&ws, cx, &[(WORK, Some("name"), "name")]);
    assert_eq!(of(cx, &button), ["recent", "space_order", "usual"]);
    assert!(of(cx, &tab).contains(&"usual"));
    assert!(label(cx).starts_with("This space is sorted by name"));

    // By keys alone: the menu, its last entry.
    cx.dispatch_action(Open {
        on: Some(button),
        at: None,
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("up enter");
    assert_eq!(order(&ws, cx), ("recent", false, String::new()));
    assert_eq!(account.next().1, None);
}

/// An account that starts is asked for its spaces' orders, so that a tab
/// opens in its own.
#[gpui::test]
fn a_started_account_is_asked_for_its_spaces_orders(cx: &mut TestAppContext) {
    let (ws, _, cx) = keeping(cx, false);
    let handle = Arc::new(Keeping::new(false));
    let start = AccountStart {
        acct: handle.acct,
        user_id: None,
        handle: Arc::<Keeping>::clone(&handle),
        added: Added {
            label: "Account 2".to_owned(),
            order: 1,
        },
        profile: "default".to_owned(),
        homeserver: "https://example.org".to_owned(),
        network: NetworkPolicy::Direct,
        state: AccountState::Starting,
    };
    ws.update(cx, |ws, cx| ws.account_started(start, cx));
    let watched = handle.watched.lock().expect("not poisoned");
    assert_eq!(*watched, ["navigator.sort"]);
}

/// Two accounts name their spaces by the same keys: an answer and a report
/// are for the account that was asked, whichever is browsed by then (D11).
#[gpui::test]
fn an_answer_is_for_the_account_that_was_asked(cx: &mut TestAppContext) {
    let (ws, account, cx) = keeping(cx, false);
    ws.update(cx, |ws, _| {
        ws.accounts.push(model(Arc::new(Keeping::new(false)), 1));
    });
    let browse = |cx: &mut VisualTestContext, index: usize| {
        ws.update(cx, |ws, cx| {
            ws.nav.account = index;
            ws.browse_tab(Tab::Space(WORK), cx);
        });
    };
    cx.dispatch_action(nav::NextSort);
    assert_eq!(order(&ws, cx), ("name", true, String::new()));
    let asked = account.next();

    browse(cx, 1);
    assert_eq!(order(&ws, cx), ("recent", false, String::new()));
    report_of(0, &ws, cx, &[(WORK, Some("name"), "name")]);
    assert_eq!(order(&ws, cx), ("recent", false, String::new()));
    answer(cx, asked, Ok(()));
    assert_eq!(order(&ws, cx), ("recent", false, String::new()));
    report_of(1, &ws, cx, &[(WORK, Some("space-order"), "space-order")]);
    assert_eq!(order(&ws, cx).0, "space-order");

    browse(cx, 0);
    assert_eq!(order(&ws, cx), ("name", true, String::new()));
}

/// B391: an order that arrives is no choice of the user's. Where the room
/// they selected has left the list, that is still noted, so that an answer
/// to an invitation is refused once.
#[gpui::test]
fn an_order_that_arrives_chooses_no_entry(cx: &mut TestAppContext) {
    let (ws, _, cx) = keeping(cx, false);
    let strayed = |cx: &mut VisualTestContext| cx.update(|_, cx| ws.read(cx).navigator.strayed);
    cx.dispatch_action(nav::SelectNext);
    for left in [false, true] {
        if left {
            ws.update(cx, |ws, cx| {
                let at = ws.nav.selection;
                let row = ws.nav_rows().remove(at).room;
                ws.accounts[0].tab_rooms.retain(|entry| entry.room != row);
                cx.notify();
            });
            cx.run_until_parked();
        }
        for (own, applies) in [(Some("name"), "name"), (None, "recent")] {
            let before = selected(&ws, cx);
            report(&ws, cx, &[(WORK, own, applies)]);
            assert_eq!(order(&ws, cx).0, applies);
            assert_eq!(selected(&ws, cx), before);
            assert_eq!(strayed(cx), left);
        }
    }
    // The user's own press on the button chooses no entry either.
    cx.dispatch_action(nav::NextSort);
    assert!(strayed(cx));
}
