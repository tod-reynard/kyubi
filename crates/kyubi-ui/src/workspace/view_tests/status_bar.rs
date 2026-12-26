// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The status bar in a window (D420): how long a message stays, what
//! uncovers what, a bar that is hidden, the parts a setting takes away,
//! what the accounts say of themselves, the keys named for where the
//! keyboard is, and what a press on each part does.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext, px, size};
use kyubi_core::egress::NetworkPolicy;
use kyubi_core::layout::{Dest, OpenKind, Region, Visibility};
use kyubi_matrix::account::actor::{AccountHandle, AccountState};
use kyubi_matrix::account::rows::RoomKey;
use kyubi_matrix::storage::AcctId;
use kyubi_settings::groups::KeymapPreset;
use kyubi_settings::schema::FileFormat;
use kyubi_settings::store::{Options, Settings};

use super::{Joined, workspace_in};
use crate::a11y::Pressables;
use crate::actions::{OpenLog, ToggleLog};
use crate::logs::{LogRing, LogRingGlobal, Record};
use crate::notify::actions::{OpenInbox, ToggleInbox};
use crate::settings::SettingsGlobal;
use crate::views::ViewKind;
use crate::workspace::Workspace;
use crate::workspace::log_view::actions::{LevelArg, SetLevel};
use crate::workspace::status::StatusLine;
use crate::workspace::status_bar::Lead;
use crate::workspace::status_bar::actions::{Dismiss, Part, Toggle};

/// A window with `accounts` accounts over an empty configuration, and the
/// configuration's directory.
fn window(
    cx: &mut TestAppContext,
    accounts: usize,
) -> (Entity<Workspace>, PathBuf, &mut VisualTestContext) {
    let name = std::thread::current().name().map(str::to_owned);
    let name = name.unwrap_or_default().replace(':', "-");
    let dir = std::env::temp_dir().join(format!("kyubi-{name}-{}", std::process::id()));
    let _clean = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("the config directory");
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
    let handles = (0..accounts)
        .map(|_| {
            Arc::new(Joined {
                acct: AcctId::new_random(),
                rooms: Vec::new(),
            }) as Arc<dyn AccountHandle>
        })
        .collect();
    let (workspace, cx) = workspace_in(cx, handles, KeymapPreset::Kyubi);
    cx.simulate_resize(size(px(1200.), px(700.)));
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    (workspace, dir, cx)
}

/// Puts `message` in the bar.
fn say(workspace: &Entity<Workspace>, cx: &mut VisualTestContext, message: StatusLine) {
    workspace.update(cx, |ws, cx| {
        ws.status = Some(message);
        cx.notify();
    });
    cx.run_until_parked();
}

/// What the last action said, as it still stands.
fn said(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<String> {
    cx.update(|_, cx| {
        let status = workspace.read(cx).status.as_ref();
        status.map(|s| s.text().to_string())
    })
}

/// Lets `ms` pass, and what waited for it happen.
fn pass(cx: &mut VisualTestContext, ms: u64) {
    cx.executor().advance_clock(Duration::from_millis(ms));
    cx.run_until_parked();
}

/// The IDs of the bar's buttons in the last frame, in the order drawn,
/// without their common beginning.
fn buttons(cx: &mut VisualTestContext) -> Vec<String> {
    cx.update(|window, cx| {
        Pressables::drawn(window, cx)
            .into_iter()
            .filter_map(|p| Some(p.id.strip_prefix("kyubi.status.")?.to_owned()))
            .collect()
    })
}

fn press(cx: &mut VisualTestContext, id: &str) {
    let id = format!("kyubi.status.{id}");
    let bounds = cx.update(|window, cx| {
        Pressables::drawn(window, cx)
            .into_iter()
            .find(|p| p.id == id.as_str())
            .map(|p| p.bounds)
    });
    let bounds = bounds.unwrap_or_else(|| panic!("{id} is drawn"));
    cx.simulate_click(bounds.center(), Modifiers::default());
    cx.run_until_parked();
}

fn toggle(cx: &mut VisualTestContext, part: Part) {
    cx.dispatch_action(Toggle { part });
    cx.run_until_parked();
}

fn file(dir: &Path) -> String {
    let profile = std::fs::read_to_string(dir.join("profiles/default/settings.jsonc"));
    let user = std::fs::read_to_string(dir.join("settings.jsonc"));
    [profile, user].map(Result::unwrap_or_default).concat()
}

/// A refusal leaves after its time and not before, and a failure stays
/// (B360: a refusal stood in the bar until the next message).
#[gpui::test]
fn a_message_leaves_after_its_time_and_a_failure_stays(cx: &mut TestAppContext) {
    let (ws, dir, cx) = window(cx, 1);
    say(&ws, cx, "Refused: select a room first".into());
    pass(cx, 5_900);
    assert_eq!(
        said(&ws, cx).as_deref(),
        Some("Refused: select a room first")
    );
    pass(cx, 200);
    assert_eq!(said(&ws, cx), None, "six seconds are its time");
    say(&ws, cx, StatusLine::failed("The room was not joined"));
    pass(cx, 3_600_000);
    assert!(said(&ws, cx).is_some(), "a failure waits to be seen");
    press(cx, "dismiss");
    assert_eq!(said(&ws, cx), None, "a press dismisses it");
    let _clean = std::fs::remove_dir_all(&dir);
}

/// A message that takes another's place has its whole time, also with the
/// same words: the first one's wait ends with it.
#[gpui::test]
fn a_new_message_has_its_whole_time(cx: &mut TestAppContext) {
    let (ws, dir, cx) = window(cx, 1);
    say(&ws, cx, "Copied".into());
    pass(cx, 5_000);
    say(&ws, cx, "Copied".into());
    pass(cx, 5_000);
    assert!(said(&ws, cx).is_some(), "the first one's time is not its");
    pass(cx, 1_100);
    assert_eq!(said(&ws, cx), None);
    let _clean = std::fs::remove_dir_all(&dir);
}

/// The time runs only while the window is active, and starts again when it
/// becomes active.
#[gpui::test]
fn a_message_waits_for_a_window_that_is_looked_at(cx: &mut TestAppContext) {
    let (ws, dir, cx) = window(cx, 1);
    say(&ws, cx, "Refused: no such room".into());
    pass(cx, 4_000);
    cx.deactivate_window();
    cx.run_until_parked();
    pass(cx, 60_000);
    assert!(said(&ws, cx).is_some(), "nobody was looking");
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    pass(cx, 5_000);
    assert!(said(&ws, cx).is_some(), "it starts again");
    pass(cx, 1_100);
    assert_eq!(said(&ws, cx), None);
    let _clean = std::fs::remove_dir_all(&dir);
}

/// A message that leaves uncovers the notice behind it, whose own time
/// starts then.
#[gpui::test]
fn a_notice_waits_behind_a_message(cx: &mut TestAppContext) {
    let (ws, dir, cx) = window(cx, 1);
    ws.update(cx, |ws, _| ws.notice = Some("A notice".into()));
    say(&ws, cx, "Copied".into());
    pass(cx, 6_100);
    let notice = |cx: &mut VisualTestContext| cx.update(|_, cx| ws.read(cx).notice.is_some());
    assert_eq!(said(&ws, cx), None);
    assert!(notice(cx), "the notice was not on screen yet");
    pass(cx, 5_000);
    assert!(notice(cx));
    pass(cx, 1_100);
    assert!(!notice(cx));
    let _clean = std::fs::remove_dir_all(&dir);
}

/// Kept messages stay until they are dismissed, from the moment the
/// setting is made, and the setting is saved.
#[gpui::test]
fn a_kept_message_stays_until_it_is_dismissed(cx: &mut TestAppContext) {
    let (ws, dir, cx) = window(cx, 1);
    toggle(cx, Part::KeepMessages);
    assert!(file(&dir).contains("keep_messages"), "{}", file(&dir));
    say(&ws, cx, "Copied".into());
    pass(cx, 3_600_000);
    assert!(said(&ws, cx).is_some());
    cx.dispatch_action(Dismiss);
    cx.run_until_parked();
    assert_eq!(said(&ws, cx), None);
    let _clean = std::fs::remove_dir_all(&dir);
}

/// A hidden bar says once how to bring it back, is gone when that has left,
/// and is drawn again for as long as it has a message.
#[gpui::test]
fn a_hidden_bar_appears_for_a_message(cx: &mut TestAppContext) {
    let (ws, dir, cx) = window(cx, 1);
    let drawn = |cx: &mut VisualTestContext| cx.debug_bounds("status-bar").is_some();
    assert!(drawn(cx));
    toggle(cx, Part::Shown);
    let how = said(&ws, cx).unwrap_or_default();
    assert!(how.contains("Show the status bar"), "{how}");
    assert!(drawn(cx), "while it says so");
    cx.dispatch_action(Dismiss);
    cx.run_until_parked();
    assert!(!drawn(cx), "hidden");
    say(&ws, cx, "Refused: no such room".into());
    assert!(drawn(cx), "a refusal is never lost");
    pass(cx, 6_100);
    assert!(!drawn(cx));
    toggle(cx, Part::Shown);
    assert!(drawn(cx), "and back");
    assert_eq!(said(&ws, cx), None, "which needs no words");
    let _clean = std::fs::remove_dir_all(&dir);
}

/// Each part goes and comes back by its action, and what stands beside it
/// stays.
#[gpui::test]
fn the_parts_are_taken_away_one_by_one(cx: &mut TestAppContext) {
    let (_ws, dir, cx) = window(cx, 2);
    let has = |cx: &mut VisualTestContext, start: &str| {
        buttons(cx).iter().any(|id| id.starts_with(start))
    };
    assert!(has(cx, "key.") && has(cx, "account."), "{:?}", buttons(cx));
    toggle(cx, Part::Keys);
    assert!(!has(cx, "key.") && has(cx, "account."));
    toggle(cx, Part::Accounts);
    assert!(!has(cx, "key.") && !has(cx, "account."));
    toggle(cx, Part::Keys);
    toggle(cx, Part::Accounts);
    assert!(has(cx, "key.") && has(cx, "account."));
    assert!(has(cx, "log"));
    toggle(cx, Part::Log);
    assert!(!has(cx, "log") && has(cx, "inbox"));
    let _clean = std::fs::remove_dir_all(&dir);
}

/// Accounts that sync over a direct route are avatars alone; one route that
/// is not direct names every route; and an account that does not sync says
/// so in words.
#[gpui::test]
fn accounts_speak_up_only_with_something_to_say(cx: &mut TestAppContext) {
    let (ws, dir, cx) = window(cx, 2);
    let words = |cx: &mut VisualTestContext| {
        ["status-0-word", "status-1-word"].map(|s| cx.debug_bounds(s).is_some())
    };
    assert_eq!(words(cx), [false, false]);
    ws.update(cx, |ws, cx| {
        ws.accounts[1].state = AccountState::Offline;
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(words(cx), [false, true]);
    ws.update(cx, |ws, cx| {
        ws.accounts[1].state = AccountState::Syncing;
        ws.accounts[0].policy = NetworkPolicy::Tor;
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(words(cx), [true, true], "Tor beside direct");
    let _clean = std::fs::remove_dir_all(&dir);
}

/// Of many accounts six are drawn, one in trouble among them, and the count
/// of the rest opens the account manager.
#[gpui::test]
fn many_accounts_end_in_a_count(cx: &mut TestAppContext) {
    let (ws, dir, cx) = window(cx, 9);
    ws.update(cx, |ws, cx| {
        ws.accounts[8].state = AccountState::SignedOut;
        cx.notify();
    });
    cx.run_until_parked();
    let drawn: Vec<String> = buttons(cx)
        .into_iter()
        .filter(|id| id.starts_with("account.") || id == "more")
        .collect();
    let wanted = [
        "account.1",
        "account.2",
        "account.3",
        "account.4",
        "account.5",
        "account.9",
        "more",
    ];
    assert_eq!(drawn, wanted);
    press(cx, "more");
    let open = cx.update(|_, cx| {
        let ws = ws.read(cx);
        ws.panel_kind(ws.layout.focused_panel())
    });
    assert_eq!(
        open,
        crate::workspace::PanelKind::View(ViewKind::AccountManager)
    );
    let _clean = std::fs::remove_dir_all(&dir);
}

/// The keys named are those that do something where the keyboard is: another
/// set in the navigator, on the messages and in the composer.
#[gpui::test]
fn the_keys_follow_the_keyboard(cx: &mut TestAppContext) {
    let (ws, dir, cx) = window(cx, 1);
    let leads = |cx: &mut VisualTestContext| -> Vec<Lead> {
        cx.update(|window, cx| {
            let leads = ws.read(cx).leads_now(window, cx);
            leads.into_iter().map(|(_, lead)| lead).collect()
        })
    };
    cx.dispatch_action(crate::actions::OpenNavigator);
    cx.run_until_parked();
    assert_eq!(leads(cx), [Lead::Open, Lead::Filter, Lead::Hints]);
    ws.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    let on_rows = leads(cx);
    if on_rows.contains(&Lead::Write) {
        press(cx, "key.write");
    }
    let writing = leads(cx);
    assert!(writing.contains(&Lead::Send), "{on_rows:?}, {writing:?}");
    assert!(writing.contains(&Lead::Messages), "{writing:?}");
    press(cx, "key.messages");
    let rows = leads(cx);
    assert!(rows.contains(&Lead::Write), "{rows:?}");
    assert!(!rows.contains(&Lead::Reply), "nothing is selected");
    let _clean = std::fs::remove_dir_all(&dir);
}

/// "Do not disturb" stands in the bar while it is on, and a press ends it.
#[gpui::test]
fn do_not_disturb_is_said_and_ended_in_the_bar(cx: &mut TestAppContext) {
    let (ws, dir, cx) = window(cx, 1);
    assert!(!buttons(cx).contains(&"quiet".to_owned()));
    ws.update(cx, |ws, cx| ws.toggle_do_not_disturb(None, cx));
    cx.run_until_parked();
    press(cx, "quiet");
    assert!(!buttons(cx).contains(&"quiet".to_owned()));
    let _clean = std::fs::remove_dir_all(&dir);
}

/// The bottom dock's visibility, and the view on screen in it, if one is.
fn below(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
) -> (Visibility, Option<ViewKind>) {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        let shown = [ViewKind::Notifications, ViewKind::Log]
            .into_iter()
            .find(|view| {
                let panel = ws.layout.find(view.key());
                panel.is_some_and(|p| ws.on_screen(p))
            });
        (ws.layout.dock_visibility(Region::Bottom), shown)
    })
}

fn focused_region(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<Region> {
    cx.update(|_, cx| {
        let layout = &workspace.read(cx).layout;
        layout.region_of(layout.focus())
    })
}

/// D436: a press on the inbox's or the log's button opens the bottom dock
/// at that view, switches to it where the dock shows the other one, and
/// hides the dock while the view is on screen, wherever the keyboard is.
#[gpui::test]
fn a_press_shows_a_view_and_puts_it_away(cx: &mut TestAppContext) {
    let (ws, dir, cx) = window(cx, 1);
    let (inbox, log) = (Some(ViewKind::Notifications), Some(ViewKind::Log));
    press(cx, "inbox");
    assert_eq!(below(&ws, cx), (Visibility::Shown, inbox));
    press(cx, "log");
    assert_eq!(below(&ws, cx), (Visibility::Shown, log), "it switches");
    press(cx, "inbox");
    assert_eq!(below(&ws, cx), (Visibility::Shown, inbox), "and back");
    assert_eq!(focused_region(&ws, cx), Some(Region::Bottom));
    press(cx, "inbox");
    assert_eq!(below(&ws, cx), (Visibility::Hidden, None));
    assert_eq!(focused_region(&ws, cx), Some(Region::Centre));

    // The dock kept both tabs; the log's button brings its own.
    press(cx, "log");
    assert_eq!(below(&ws, cx), (Visibility::Shown, log));
    ws.update_in(cx, |ws, window, cx| {
        ws.edit(window, cx, |l| l.focus_dock(Region::Centre));
    });
    press(cx, "log");
    assert_eq!(
        below(&ws, cx),
        (Visibility::Hidden, None),
        "it is hidden without the keyboard in it too"
    );
    let _clean = std::fs::remove_dir_all(&dir);
}

/// D436: the dock the view is in is the one put away, a dock that hides
/// itself is left and stays one, and in the centre a press only goes to the
/// view. The actions do what the buttons do, and "open" never hides.
#[gpui::test]
fn a_view_is_put_away_where_it_is(cx: &mut TestAppContext) {
    let (ws, dir, cx) = window(cx, 1);
    // Wide enough that no shown dock yields to the centre.
    cx.simulate_resize(size(px(2400.), px(1200.)));
    cx.run_until_parked();
    let act = |cx: &mut VisualTestContext, inbox: bool| {
        if inbox {
            cx.dispatch_action(ToggleInbox);
        } else {
            cx.dispatch_action(ToggleLog);
        }
        cx.run_until_parked();
    };
    let to = |cx: &mut VisualTestContext, view: ViewKind, region: Region| {
        ws.update_in(cx, |ws, window, cx| {
            let panel = ws.layout.find(view.key()).expect("it is open");
            ws.edit(window, cx, |l| l.move_panel(panel, Dest::Region(region)));
        });
        cx.run_until_parked();
    };
    let dock = |cx: &mut VisualTestContext, region| {
        cx.update(|_, cx| ws.read(cx).layout.dock_visibility(region))
    };
    act(cx, false);
    act(cx, true);
    to(cx, ViewKind::Notifications, Region::Right);
    act(cx, true);
    assert_eq!(dock(cx, Region::Right), Visibility::Hidden);
    assert_eq!(dock(cx, Region::Bottom), Visibility::Shown, "not that one");

    ws.update_in(cx, |ws, window, cx| {
        ws.edit(window, cx, |l| {
            l.set_dock_visibility(Region::Bottom, Visibility::AutoHide)
        });
    });
    act(cx, false);
    assert_eq!(below(&ws, cx), (Visibility::AutoHide, Some(ViewKind::Log)));
    act(cx, false);
    assert_eq!(below(&ws, cx), (Visibility::AutoHide, None), "it slid away");
    assert_eq!(focused_region(&ws, cx), Some(Region::Centre));

    act(cx, false);
    to(cx, ViewKind::Log, Region::Centre);
    for _ in 0..2 {
        act(cx, false);
        assert_eq!(focused_region(&ws, cx), Some(Region::Centre));
        assert_eq!(below(&ws, cx).1, Some(ViewKind::Log), "it stays");
    }

    cx.dispatch_action(OpenInbox);
    cx.dispatch_action(OpenInbox);
    cx.dispatch_action(OpenLog);
    cx.run_until_parked();
    assert_eq!(dock(cx, Region::Right), Visibility::Shown);
    let _clean = std::fs::remove_dir_all(&dir);
}

/// In a window too narrow for it all, the keys go first and whole, and the
/// view and the accounts stay inside the window.
#[gpui::test]
fn a_narrow_bar_gives_up_its_keys_first(cx: &mut TestAppContext) {
    let (_ws, dir, cx) = window(cx, 3);
    let bounds = |cx: &mut VisualTestContext, id: &'static str| cx.debug_bounds(id);
    let wide = bounds(cx, "kyubi.status.key.hints").expect("the key is drawn");
    let bar = bounds(cx, "status-bar").expect("the bar is drawn");
    assert!(wide.bottom() <= bar.bottom(), "in the bar's one line");
    cx.simulate_resize(size(px(240.), px(700.)));
    cx.run_until_parked();
    let bar = bounds(cx, "status-bar").expect("the bar is drawn");
    if let Some(key) = bounds(cx, "kyubi.status.key.hints") {
        let left = bounds(cx, "kyubi.status.view").expect("the view is drawn");
        let first = bounds(cx, "status-0-avatar").expect("an account is drawn");
        let whole = key.left() >= left.right() && key.right() <= first.left();
        assert!(
            whole || key.top() >= bar.bottom() - px(3.),
            "never half a key"
        );
    }
    for id in ["status-0-avatar", "status-1-avatar", "status-2-avatar"] {
        let avatar = bounds(cx, id).expect("each account is drawn");
        assert!(avatar.right() <= bar.right(), "{id} is inside");
    }
    let _clean = std::fs::remove_dir_all(&dir);
}

/// A log for the windows that open after it.
fn log(cx: &mut TestAppContext) -> LogRing {
    let ring = LogRing::default();
    cx.update(|cx| cx.set_global(LogRingGlobal(ring.clone())));
    ring
}

/// Stores one record of each of `levels`.
fn store(ring: &LogRing, levels: &[&'static str]) {
    for level in levels {
        ring.push(Record {
            seq: 0,
            time_ms: 1_766_000_000_000,
            level,
            target: "kyubi_ui".to_owned(),
            name: "test.event".to_owned(),
            spans: Vec::new(),
            fields: Vec::new(),
        });
    }
}

/// The name of the log's button in the last frame.
fn log_name(cx: &mut VisualTestContext) -> String {
    let tree = cx.update(|window, _| window.debug_a11y_tree_json());
    let tree: serde_json::Value = serde_json::from_str(&tree.expect("a tree")).expect("JSON");
    let nodes = tree["nodes"].as_object().expect("the nodes");
    let of = |node: &serde_json::Value, key: &str| {
        let value = node.pointer(&format!("/aria/{key}"));
        value.and_then(|v| v.as_str()).map(str::to_owned)
    };
    let name = nodes.values().find_map(|node| {
        let name = of(node, "label")?;
        let ours = name == "Log" || name.starts_with("Log, ");
        (ours && of(node, "role")? == "Button").then_some(name)
    });
    name.expect("the log's button is drawn")
}

/// D814: the log's button counts the warnings and errors since the log was
/// last on screen, also those from before the window opened, and nothing
/// below them. A press shows the log and ends the count, and what comes
/// while the log is shown is seen, also what its filter leaves out.
#[gpui::test]
fn the_log_button_counts_what_nobody_has_seen(cx: &mut TestAppContext) {
    let ring = log(cx);
    store(&ring, &["warn", "info", "debug", "trace"]);
    let (_ws, dir, cx) = window(cx, 1);
    assert_eq!(log_name(cx), "Log, 1 warning not seen yet");
    store(&ring, &["info", "warn", "error"]);
    pass(cx, 300);
    assert_eq!(log_name(cx), "Log, 1 error and 2 warnings not seen yet");

    press(cx, "log");
    assert_eq!(log_name(cx), "Log", "the log is on screen");
    cx.dispatch_action(SetLevel {
        level: LevelArg::Error,
    });
    store(&ring, &["warn"]);
    pass(cx, 300);
    assert_eq!(log_name(cx), "Log");
    press(cx, "log");
    assert_eq!(log_name(cx), "Log", "it was seen while the log was shown");

    store(&ring, &["error", "error"]);
    pass(cx, 300);
    assert_eq!(log_name(cx), "Log, 2 errors not seen yet");
    let _clean = std::fs::remove_dir_all(&dir);
}

/// D814: a record stored just before the log is put away, which no frame
/// showed, is not taken for seen.
#[gpui::test]
fn a_record_stored_as_the_log_closes_counts(cx: &mut TestAppContext) {
    let ring = log(cx);
    let (ws, dir, cx) = window(cx, 1);
    press(cx, "log");
    // In one update, so that no frame comes between the two.
    ws.update_in(cx, |ws, window, cx| {
        store(&ring, &["error"]);
        ws.toggle_view(ViewKind::Log, window, cx);
    });
    pass(cx, 300);
    assert_eq!(log_name(cx), "Log, 1 error not seen yet");
    let _clean = std::fs::remove_dir_all(&dir);
}

/// D814: a look in one window clears the badge of the others, and while
/// one shows the log the others draw no badge for what comes.
#[gpui::test]
fn a_look_in_one_window_clears_the_others(cx: &mut TestAppContext) {
    let ring = log(cx);
    let mut app = cx.clone();
    let (_ws, dir, cx) = window(cx, 1);
    let (_other, other) = app.add_window_view(Workspace::new);
    other.simulate_accessibility_activation();
    other.simulate_resize(size(px(1200.), px(700.)));
    store(&ring, &["warn"]);
    pass(cx, 300);
    assert_eq!(log_name(cx), "Log, 1 warning not seen yet");
    assert_eq!(log_name(other), "Log, 1 warning not seen yet");
    press(other, "log");
    pass(cx, 300);
    assert_eq!(log_name(cx), "Log", "the other window showed it");
    store(&ring, &["error"]);
    for _ in 0..6 {
        pass(cx, 100);
        assert_eq!(log_name(cx), "Log", "the other window shows it");
    }
    press(other, "log");
    store(&ring, &["error"]);
    pass(cx, 300);
    assert_eq!(log_name(cx), "Log, 1 error not seen yet");
    let _clean = std::fs::remove_dir_all(&dir);
}

/// D814: a flood of errors draws the window at most four times a second,
/// and the last of them is counted without another record after it.
#[gpui::test]
fn a_flood_of_errors_wakes_the_window_seldom(cx: &mut TestAppContext) {
    let ring = log(cx);
    let (ws, dir, cx) = window(cx, 1);
    let frames = |cx: &mut VisualTestContext| cx.update(|_, cx| ws.read(cx).frames);
    let before = frames(cx);
    for _ in 0..100 {
        store(&ring, &["error"]);
        pass(cx, 10);
    }
    pass(cx, 300);
    let drawn = frames(cx).wrapping_sub(before);
    assert!((1..=5).contains(&drawn), "{drawn} frames in a second");
    assert_eq!(log_name(cx), "Log, 100 errors not seen yet");
    let _clean = std::fs::remove_dir_all(&dir);
}
