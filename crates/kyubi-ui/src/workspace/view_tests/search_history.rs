// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the search view asks and says of messages that are not on this
//! computer (D893).

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use gpui::{BorrowAppContext as _, Entity, TestAppContext, VisualTestContext};
use kyubi_core::account_state::AccountState;
use kyubi_core::history::Cover;
use kyubi_matrix::account::actor::{AccountEvent, AccountHandle};
use kyubi_matrix::account::history::{HistoryNow, HistoryStands, RoomHistory};
use kyubi_matrix::account::rows::RoomKey;
use kyubi_matrix::account::search::{Older, Reaches, SearchEvent, SearchResults};
use kyubi_matrix::storage::AcctId;
use kyubi_settings::edit::EditOp;
use kyubi_settings::groups::AppearanceShape;
use kyubi_settings::schema::FileFormat;
use kyubi_settings::store::{AccountInfo, Context, Options, Place, Settings};
use kyubi_settings::write::{Edit, Target};
use serde_json::{Value, json};

use super::super::context_menu_tests::{click, drawn};
use super::super::search::actions as search;
use super::super::{PanelKind, ViewKind, Workspace};
use super::search::{fake, found, in_room, said};
use super::workspace_of;
use crate::a11y::Pressables;
use crate::settings::SettingsGlobal;
use crate::snapshot::ModelSnap;
use crate::theme::shape;

/// The settings of a profile with `accounts`, over a user file and a machine
/// policy that hold `file` and `policy`.
fn settings(name: &str, accounts: &[AcctId], file: &Value, policy: Option<&Value>) -> Settings {
    let config: PathBuf =
        std::env::temp_dir().join(format!("kyubi-depth-{name}-{}", std::process::id()));
    let _clean = std::fs::remove_dir_all(&config);
    let machine = config.join("machine");
    std::fs::create_dir_all(&machine).expect("the directories");
    std::fs::write(config.join("settings.jsonc"), file.to_string()).expect("the user file");
    if let Some(policy) = policy {
        std::fs::write(machine.join("policy.jsonc"), policy.to_string()).expect("the policy");
    }
    let mut settings = Settings::load(Options {
        config,
        machine_policy: Some(machine),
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
    for acct in accounts {
        settings.set_account(
            &acct.to_string(),
            AccountInfo {
                profile: "default".to_owned(),
                network: kyubi_core::egress::NetworkPolicy::Direct,
            },
        );
    }
    settings
}

/// A workspace of accounts that nobody chose a depth for.
fn undecided<'a>(
    cx: &'a mut TestAppContext,
    name: &str,
    handles: Vec<Arc<dyn AccountHandle>>,
    policy: Option<&Value>,
) -> (Entity<Workspace>, &'a mut VisualTestContext) {
    let accounts: Vec<AcctId> = handles.iter().map(|handle| handle.acct()).collect();
    let settings = settings(name, &accounts, &json!({}), policy);
    cx.update(|cx| cx.set_global(SettingsGlobal(settings)));
    let (workspace, cx) = workspace_of(cx, handles);
    workspace.update(cx, Workspace::refresh_markers);
    in_room(&workspace, cx);
    (workspace, cx)
}

/// What the focused search asks, and what it says of what is not here.
fn model(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
) -> (Option<&'static str>, Option<String>) {
    cx.run_until_parked();
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        match ws.panel_model(ws.layout.focused_panel(), cx) {
            Some(ModelSnap::Search {
                asks_depth, here, ..
            }) => (asks_depth, here),
            _ => panic!("the focused panel is no search"),
        }
    })
}

/// `search.history` as each account reads it.
fn chosen(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<Value> {
    cx.update(|_, cx| {
        let settings = &cx.global::<SettingsGlobal>().0;
        let accounts = workspace.read(cx).accounts.iter();
        accounts
            .map(|model| {
                let account = model.acct.to_string();
                let context = Context::Account {
                    account: &account,
                    place: Place::Account,
                };
                let stack = settings.stack(&context).expect("the account's settings");
                let group = stack.group::<kyubi_settings::groups::Search>();
                json!(group.expect("the group").history)
            })
            .collect()
    })
}

fn status(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<String> {
    cx.update(|_, cx| workspace.read(cx).status.as_ref().map(ToString::to_string))
}

/// The accessibility IDs drawn that end with `end`.
fn drawn_ids(cx: &mut VisualTestContext, end: &str) -> usize {
    cx.run_until_parked();
    cx.update(|window, cx| {
        let all = Pressables::drawn(window, cx);
        all.iter().filter(|d| d.id.ends_with(end)).count()
    })
}

/// The question stands beside the search, and its answer, given with the
/// keys in the field, holds for every account of the profile and is not asked
/// for again.
#[gpui::test]
fn how_far_back_is_answered_once_by_the_keyboard_alone(cx: &mut TestAppContext) {
    let ((first, heard), (second, other)) = (fake(), fake());
    let (workspace, cx) = undecided(cx, "keys", vec![first, second], None);
    cx.simulate_keystrokes("secondary-f");
    assert_eq!(model(&workspace, cx).0, Some("everything"));
    cx.simulate_input("tea");
    cx.run_until_parked();
    assert!(said(&heard).contains(&"query 3 tea".to_owned()));
    let mut picked = Vec::new();
    for _ in 0..6 {
        cx.simulate_keystrokes("alt-d");
        picked.extend(model(&workspace, cx).0);
    }
    let round = ["5-years", "1-year", "90-days", "arriving", "everything"];
    assert_eq!(picked[..5], round);
    assert_eq!(picked[5], "5-years");
    assert_eq!(chosen(&workspace, cx), ["ask", "ask"]);
    said(&heard);
    said(&other);
    cx.simulate_keystrokes("alt-enter");
    assert_eq!(model(&workspace, cx).0, None);
    assert_eq!(chosen(&workspace, cx), ["5-years", "5-years"]);
    // Both accounts are told to read it, or nothing begins before the next
    // start (B1315).
    for heard in [&heard, &other] {
        assert_eq!(said(heard), ["settings"]);
    }
    assert_eq!(status(&workspace, cx), None);
    // The keys stay in the field, and nothing there asks any more.
    cx.simulate_input("s");
    cx.run_until_parked();
    assert!(said(&heard).contains(&"query 4 teas".to_owned()));
    cx.dispatch_action(search::StartFetching);
    let refused = status(&workspace, cx).expect("a refusal");
    assert!(refused.starts_with("Refused"), "{refused}");
    cx.dispatch_action(search::InAllAccounts);
    assert_eq!(model(&workspace, cx).0, None);
}

/// The mouse alone answers it, and leaves the keys in the field.
#[gpui::test]
fn how_far_back_is_answered_by_the_mouse_alone(cx: &mut TestAppContext) {
    let (first, heard) = fake();
    let (workspace, cx) = undecided(cx, "mouse", vec![first], None);
    let at = drawn(cx, "kyubi.panel.timeline.", ".search");
    click(cx, at);
    let at = drawn(cx, "kyubi.panel.search.", ".depth.90-days");
    click(cx, at);
    assert_eq!(model(&workspace, cx).0, Some("90-days"));
    let at = drawn(cx, "kyubi.panel.search.", ".depth.start");
    click(cx, at);
    assert_eq!(chosen(&workspace, cx), ["90-days"]);
    assert_eq!(drawn_ids(cx, ".depth.start"), 0);
    said(&heard);
    cx.simulate_input("t");
    cx.run_until_parked();
    assert_eq!(said(&heard), ["query 1 t"]);
}

/// In a theme without outlines each choice keeps its ring, since an empty one
/// would be nothing at all (D1133, B1481).
#[gpui::test]
fn a_choice_keeps_its_ring_without_outlines(cx: &mut TestAppContext) {
    let (_workspace, cx) = undecided(cx, "rings", vec![fake().0], None);
    cx.dispatch_action(search::InRoom);
    let thin = AppearanceShape {
        lines: 0.try_into().unwrap_or_default(),
        ..AppearanceShape::default()
    };
    shape::set(&thin, shape::OwnEdges::default());
    let (quads, _, scale) = crate::paint::redraw(cx);
    let rows = cx.update(|window, cx| Pressables::drawn(window, cx));
    for depth in ["arriving", "90-days"] {
        let end = format!(".depth.{depth}");
        let row = rows.iter().find(|row| row.id.ends_with(&end));
        let row = row.expect("the choice is drawn").bounds.scale(scale);
        let rings = quads.iter().filter(|q| {
            row.contains(&q.bounds.center())
                && q.bounds.size.width.0 < 20. * scale
                && q.border_widths.top.0 > 0.
                && q.border_color.a > 0.
        });
        assert!(rings.count() > 0, "{depth}");
    }
    shape::set(&AppearanceShape::default(), shape::OwnEdges::default());
}

/// What a policy holds is not written over, and an account's own `ask` is
/// said to stand.
#[gpui::test]
fn an_answer_that_changes_nothing_says_so(cx: &mut TestAppContext) {
    let policy = json!({ "search.history": "ask" });
    let (workspace, cx) = undecided(cx, "held", vec![fake().0], Some(&policy));
    cx.dispatch_action(search::InRoom);
    cx.dispatch_action(search::StartFetching);
    let said = status(&workspace, cx).expect("a refusal");
    assert_eq!(said, "Refused: a policy holds search.history");
    assert_eq!(chosen(&workspace, cx), ["ask"]);
}

/// An account that is set to ask goes on asking, whatever its profile says.
#[gpui::test]
fn an_accounts_own_ask_outlasts_the_answer(cx: &mut TestAppContext) {
    let (first, _heard) = fake();
    let own = first.acct();
    let (workspace, cx) = undecided(cx, "own", vec![first], None);
    let edit = Edit {
        target: Target::Account(own.to_string()),
        condition: None,
        key: "search.history".to_owned(),
        op: EditOp::Set(json!("ask")),
    };
    cx.update(|_, cx| {
        cx.update_global::<SettingsGlobal, _>(|settings, _| {
            settings.0.write(&edit).map(|_written| ())
        })
    })
    .expect("written");
    cx.dispatch_action(search::InRoom);
    cx.dispatch_action(search::StartFetching);
    let said = status(&workspace, cx).expect("a warning");
    assert!(said.contains("a narrower setting"), "{said}");
    assert_eq!(model(&workspace, cx).0, Some("everything"));
}

/// A search answers `reaches` for each account.
fn answer(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    reaches: &[Option<Reaches>],
    running: bool,
) -> Option<String> {
    workspace.update(cx, |ws, cx| {
        let p = ws.layout.focused_panel().raw();
        for (account, reaches) in reaches.iter().enumerate() {
            let results = SearchResults {
                search: ws.search.number_of(p, account),
                asked: ws.search.asked_of(p),
                hits: vec![found(1, "tea now")],
                found: 1,
                looked: 1,
                oldest: None,
                unreadable: 0,
                running,
                failed: false,
                older: Older::Never,
                reaches: *reaches,
            };
            ws.search_event(account, SearchEvent::Results(Box::new(results)), cx);
        }
    });
    model(workspace, cx).1
}

/// The view says since when nothing is missing where every account knows it,
/// and which rooms that is not said of.
#[gpui::test]
fn a_search_says_what_is_not_here(cx: &mut TestAppContext) {
    let (workspace, cx) = undecided(cx, "here", vec![fake().0, fake().0], None);
    cx.dispatch_action(search::InAllAccounts);
    cx.simulate_input("t");
    let of = |cover, (rooms, off, given_up)| {
        Some(Reaches {
            cover,
            rooms,
            off,
            given_up,
        })
    };
    let since = |ms| Some(Cover::Since(ms));
    let day = 86_400_000;
    let mut says = |all: [Option<Reaches>; 2]| answer(&workspace, cx, &all, false);
    let whole = Some(Cover::Whole);
    assert_eq!(
        says([of(whole, (3, 0, 0)), of(whole, (1, 0, 0))]).as_deref(),
        Some("Nothing is missing")
    );
    let text = says([of(since(day), (3, 0, 0)), of(since(9 * day), (1, 0, 0))]);
    let text = text.expect("a text");
    assert!(
        text.starts_with("Nothing is missing since 1970-01-10 "),
        "{text}"
    );
    let text = says([of(whole, (3, 1, 0)), of(whole, (1, 1, 1))]);
    assert_eq!(
        text.as_deref(),
        Some(
            "Nothing is missing, except in 2 rooms that the settings leave out and 1 room \
             whose server gives no older messages"
        )
    );
    // Not known of one account, it is said of none.
    assert_eq!(says([of(whole, (3, 0, 0)), of(None, (1, 0, 0))]), None);
    assert_eq!(
        says([of(whole, (0, 2, 0)), None]).as_deref(),
        Some("Not all is here of 2 rooms that the settings leave out")
    );
    assert_eq!(says([None, None]), None);
    let all = [of(whole, (3, 0, 0)), of(whole, (1, 0, 0))];
    assert_eq!(answer(&workspace, cx, &all, true), None, "not all is read");

    // An account without a connection knows nothing of what is sent now.
    for state in [AccountState::Offline, AccountState::Starting] {
        workspace.update(cx, |ws, _| ws.accounts[1].state = state);
        assert_eq!(
            answer(&workspace, cx, &all, false).as_deref(),
            Some("Nothing is missing up to the last connection")
        );
    }
    let text = answer(&workspace, cx, &[of(since(day), (3, 1, 0)), all[1]], false);
    let text = text.expect("a text");
    let end = " up to the last connection, except in 1 room that the settings leave out";
    assert!(text.ends_with(end), "{text}");
}

/// While old messages are fetched for an account the search looks in, a
/// button says so and leads to the tasks, and there to the account's own.
#[gpui::test]
fn the_fetching_is_said_and_leads_to_the_tasks(cx: &mut TestAppContext) {
    let (workspace, cx) = undecided(cx, "tasks", vec![fake().0, fake().0], None);
    cx.dispatch_action(search::InAccount);
    let stands = |account, stands, cx: &mut VisualTestContext| {
        let now = HistoryNow {
            stands,
            rooms: Vec::new(),
            cancels: 0,
        };
        workspace.update(cx, |ws, cx| {
            ws.account_event(account, AccountEvent::History(now), cx);
        });
        drawn_ids(cx, ".here.tasks")
    };
    assert_eq!(stands(1, HistoryStands::Fetches, cx), 0, "another account");
    for (now, shown) in [
        (HistoryStands::Unasked, 0),
        (HistoryStands::Fetches, 1),
        (HistoryStands::Done, 0),
        (HistoryStands::Paused, 1),
        (HistoryStands::Offline, 0),
        (HistoryStands::Full, 1),
        (HistoryStands::Trimmed, 1),
    ] {
        assert_eq!(stands(0, now, cx), shown, "{now:?}");
    }
    let at = drawn(cx, "kyubi.panel.search.", ".here.tasks");
    click(cx, at);
    let focused = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        ws.panel_kind(ws.layout.focused_panel())
    });
    assert_eq!(focused, PanelKind::View(ViewKind::Tasks));

    // Once the tasks are listed, it is the row the keys are on.
    let ids = [1, 0].map(|account| {
        let now = HistoryNow {
            stands: HistoryStands::Fetches,
            rooms: vec![(RoomKey(1), RoomHistory::Since(1_741_953_600_000))],
            cancels: 0,
        };
        workspace.update(cx, |ws, cx| {
            ws.account_event(account, AccountEvent::History(now), cx);
        });
        cx.executor().advance_clock(Duration::from_secs(6));
        cx.run_until_parked();
        let task = workspace.read_with(cx, |ws, _| ws.fetching_task(account));
        task.expect("a listed task")
    });
    for (account, id) in [(1, ids[0]), (0, ids[1])] {
        let other = ids.iter().find(|other| **other != id).copied();
        workspace.update(cx, |ws, cx| {
            ws.select_task_row(other.expect("two tasks"), None, cx);
        });
        if account == 1 {
            cx.dispatch_action(search::InAllAccounts);
            stands(0, HistoryStands::Done, cx);
        } else {
            stands(0, HistoryStands::Fetches, cx);
        }
        let at = drawn(cx, "kyubi.panel.search.", ".here.tasks");
        click(cx, at);
        let row = workspace.read_with(cx, |ws, _| ws.tasks.selected_row());
        assert_eq!(row.map(|row| row.task), Some(id), "account {account}");
    }
    stands(1, HistoryStands::Done, cx);
    workspace.update(cx, |ws, _| ws.searches_stopped(0));
    workspace.update(cx, |_, cx| cx.notify());
    assert_eq!(drawn_ids(cx, ".here.tasks"), 0, "a stopped account");
}
