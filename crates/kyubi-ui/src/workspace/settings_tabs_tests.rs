// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of the settings' scope tabs (D660): the window has one
//! settings editor with a tab for each account of its profile, a change
//! goes to the file of the tab shown and to no other account's, a tab
//! whose account left writes nothing, and the panel carries no account's
//! mark. Every name is synthetic.

use gpui::{Bounds, Entity, Modifiers, Pixels, TestAppContext, VisualTestContext, px, size};
use kyubi_core::egress::NetworkPolicy;
use kyubi_core::layout::PanelId;
use kyubi_settings::store::AccountInfo;

use super::context_menu_tests::{drawn, pick, right_click};
use super::drag_tests::{press, run};
use super::preset_tests::account_one;
use super::settings::actions as account_settings;
use super::stage_tests::{Config, show, staged};
use super::{OpenKind, PanelKind, SettingsOf, Workspace};
use crate::a11y::Pressables;
use crate::accounts::Reader;
use crate::actions;
use crate::settings::SettingsGlobal;
use crate::settings_editor::{Edit, Select, Set, SetTarget, Tab, TargetArg};
use crate::snapshot::{ModelSnap, SettingRowSnap};

/// A setting an account may hold.
const TYPING: &str = "privacy.activity.typing_notices";

/// Signs in an account of `profile` whose user ID is `user`, and gives the
/// name its settings are kept under.
pub(super) fn sign_in(
    ws: &Entity<Workspace>,
    profile: &str,
    user: &str,
    cx: &mut VisualTestContext,
) -> String {
    let acct = ws.update(cx, |ws, cx| {
        let mut account = account_one();
        account.label = format!("Account {}", ws.accounts.len() + 1);
        account.profile = profile.to_owned();
        account.user_id = Some(user.to_owned());
        let acct = account.acct.to_string();
        let info = AccountInfo {
            profile: profile.to_owned(),
            network: NetworkPolicy::Direct,
        };
        cx.global_mut::<SettingsGlobal>().0.set_account(&acct, info);
        ws.accounts.push(account);
        cx.notify();
        acct
    });
    cx.run_until_parked();
    acct
}

/// What the focused settings editor reports.
pub(super) struct Shown {
    account: Option<usize>,
    /// Its tabs.
    tabs: Vec<String>,
    /// The one shown; empty where it is gone.
    tab: String,
    editing: bool,
    message: Option<(String, bool)>,
    rows: Vec<SettingRowSnap>,
}

impl Shown {
    pub(super) fn here(&self, key: &str) -> Option<&str> {
        self.rows.iter().find(|r| r.key == key)?.here.as_deref()
    }

    fn said(&self) -> &str {
        self.message.as_ref().map_or("", |(text, _)| text)
    }
}

pub(super) fn shown(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Shown {
    cx.update(|_, cx| {
        let ws = ws.read(cx);
        let Some(ModelSnap::Settings {
            account,
            targets,
            editing,
            message,
            rows,
            ..
        }) = ws.panel_model(ws.layout.focused_panel(), cx)
        else {
            panic!("the focused panel is no settings editor");
        };
        let mut chosen = targets.iter().filter(|(_, selected)| *selected);
        let tab = chosen
            .next()
            .map_or_else(String::new, |(tab, _)| tab.clone());
        assert!(chosen.next().is_none(), "at most one tab is shown");
        Shown {
            account,
            tabs: targets.into_iter().map(|(name, _)| name).collect(),
            tab,
            editing,
            message,
            rows,
        }
    })
}

/// The settings editors open in the window.
fn editors(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<(PanelId, SettingsOf)> {
    ws.update(cx, |ws, _| {
        let panels = ws.layout.panels().into_iter();
        panels
            .filter_map(|p| match ws.panel_kind(p) {
                PanelKind::Settings(of) => Some((p, of)),
                _ => None,
            })
            .collect()
    })
}

/// Where the last frame drew the tab of the settings whose name ends so.
fn tab(cx: &mut VisualTestContext, end: &str) -> Bounds<Pixels> {
    cx.update(|window, cx| {
        let end = format!(".target.{end}");
        let all = Pressables::drawn(window, cx);
        let tab = all.iter().find(|d| d.id.ends_with(&end));
        tab.unwrap_or_else(|| panic!("{end} is drawn")).bounds
    })
}

fn click_tab(cx: &mut VisualTestContext, end: &str) {
    let at = tab(cx, end).center();
    cx.simulate_click(at, Modifiers::default());
    cx.run_until_parked();
}

pub(super) fn to_account(account: Option<usize>) -> SetTarget {
    SetTarget {
        scope: TargetArg::Account,
        account,
    }
}

fn set(key: &str, value: &str) -> Set {
    Set {
        key: key.to_owned(),
        value: value.to_owned(),
    }
}

/// A window of the default profile with two accounts and its settings open,
/// and the names the accounts' settings are kept under.
fn two<'a>(
    cx: &'a mut TestAppContext,
    config: &Config,
) -> (Entity<Workspace>, [String; 2], &'a mut VisualTestContext) {
    let (stage, cx) = staged(cx, config, None);
    let ws = show(&stage, cx, "default");
    let accounts =
        ["@ada:example.org", "@bob:example.org"].map(|user| sign_in(&ws, "default", user, cx));
    cx.simulate_resize(size(px(1100.), px(700.)));
    run(cx, actions::OpenSettings);
    (ws, accounts, cx)
}

/// The settings are the window's: they are called "Settings", open on the
/// profile's tab, and have one for each account. By mouse alone, a press on
/// an account's tab shows it, and what is changed there is written to that
/// account's settings and to no other's.
#[gpui::test]
fn a_change_goes_to_the_account_whose_tab_is_pressed(cx: &mut TestAppContext) {
    let config = Config::new(&[]);
    let (ws, [ada, bob], cx) = two(cx, &config);
    let first = shown(&ws, cx);
    assert_eq!(
        first.tabs,
        ["application", "profile:default", "acct:1", "acct:2"]
    );
    assert_eq!((first.account, &*first.tab), (None, "profile:default"));
    let panel = ws.update(cx, |ws, _| ws.layout.focused_panel());
    let title = ws.update(cx, |ws, _| ws.title_for(Reader::Eye, panel));
    assert_eq!(title, "Settings");

    click_tab(cx, "account.2");
    let now = shown(&ws, cx);
    assert_eq!((now.account, &*now.tab), (Some(2), "acct:2"));
    let title = ws.update(cx, |ws, _| ws.title_for(Reader::Eye, panel));
    assert_eq!(title, "Settings", "it is named for no account");
    run(
        cx,
        Select {
            key: TYPING.to_owned(),
        },
    );
    let value = drawn(cx, "kyubi.panel.settings.", &format!("{TYPING}.value"));
    cx.simulate_click(value, Modifiers::default());
    cx.run_until_parked();
    assert_eq!(shown(&ws, cx).here(TYPING), Some("true"));
    assert!(config.sealed(&bob).contains(TYPING));
    assert_eq!(config.sealed(&ada), "");

    click_tab(cx, "account.1");
    assert_eq!(shown(&ws, cx).here(TYPING), None);
    // The profile's tab says which account differs, by its place alone.
    click_tab(cx, "profile");
    let profile = shown(&ws, cx);
    let row = profile.rows.iter().find(|r| r.key == TYPING);
    assert_eq!(row.expect("a row").also_set_in, ["acct:2"]);
    assert_eq!(profile.account, None);
}

/// By keyboard alone: `]` and `[`, or the arrow keys, go from tab to tab
/// and stop at the ends, and an account's setting is changed and reset
/// there.
#[gpui::test]
fn the_tabs_are_walked_by_key(cx: &mut TestAppContext) {
    let config = Config::new(&[]);
    let (ws, [ada, bob], cx) = two(cx, &config);
    let walk = |cx: &mut VisualTestContext, key: &str| {
        press(cx, key);
        shown(&ws, cx).tab
    };
    assert_eq!(walk(cx, "]"), "acct:1");
    assert_eq!(walk(cx, "]"), "acct:2");
    assert_eq!(walk(cx, "]"), "acct:2", "it is the last");
    assert_eq!(walk(cx, "["), "acct:1");
    assert_eq!(walk(cx, "right"), "acct:2");
    for before in ["acct:1", "profile:default", "application", "application"] {
        assert_eq!(walk(cx, "left"), before);
    }
    run(cx, to_account(Some(1)));
    run(
        cx,
        Select {
            key: TYPING.to_owned(),
        },
    );
    press(cx, "enter");
    assert!(config.sealed(&ada).contains(TYPING));
    press(cx, "x");
    assert!(!config.sealed(&ada).contains(TYPING));
    assert_eq!(config.sealed(&bob), "");
}

/// What opens a setting that accounts share leaves an account's tab for the
/// profile's, and keeps a tab that is shared.
#[gpui::test]
fn a_shared_setting_is_shown_on_a_shared_tab(cx: &mut TestAppContext) {
    let config = Config::new(&[]);
    let (ws, _, cx) = two(cx, &config);
    let open = |cx: &mut VisualTestContext| {
        ws.update_in(cx, |ws, window, cx| {
            assert!(ws.open_shared_settings(window, cx));
        });
        cx.run_until_parked();
        shown(&ws, cx).tab
    };
    run(cx, to_account(Some(2)));
    assert_eq!(open(cx), "profile:default");
    press(cx, "left");
    assert_eq!(open(cx), "application");
}

/// A theme is chosen from a list of those there are, by its name (D880).
#[gpui::test]
fn a_theme_is_chosen_from_a_list(cx: &mut TestAppContext) {
    let config = Config::new(&[]);
    let (ws, _, cx) = two(cx, &config);
    ws.update_in(cx, |ws, window, cx| {
        assert!(ws.open_shared_settings(window, cx));
    });
    for key in ["appearance.colours.theme", "appearance.from.dark_colours"] {
        run(
            cx,
            Select {
                key: key.to_owned(),
            },
        );
        run(cx, Edit);
        cx.run_until_parked();
        let names: Vec<String> = cx.update(|window, cx| {
            Pressables::drawn(window, cx)
                .into_iter()
                .filter(|p| p.id.contains(".choice"))
                .map(|p| p.id.to_string())
                .collect()
        });
        assert!(
            names.iter().any(|id| id.ends_with("aizome")),
            "{key}: {names:?}"
        );
        press(cx, "escape");
    }
}

/// `SetTarget` asks which account where there are several, and refuses one
/// that is not there; neither moves the tab.
#[gpui::test]
fn an_account_is_named_where_there_are_several(cx: &mut TestAppContext) {
    let config = Config::new(&[]);
    let (ws, _, cx) = two(cx, &config);
    for (account, why) in [
        (None, "Say which account"),
        (Some(0), "no such tab"),
        (Some(3), "no such tab"),
    ] {
        run(cx, to_account(account));
        let now = shown(&ws, cx);
        assert_eq!(now.tab, "profile:default");
        assert!(now.said().contains(why), "{}", now.said());
        assert!(now.message.is_some_and(|(_, error)| error));
    }
    run(cx, to_account(Some(2)));
    let now = shown(&ws, cx);
    assert_eq!((&*now.tab, now.message), ("acct:2", None));
}

/// A value typed for one account is not written for another: going to
/// another tab closes the field.
#[gpui::test]
fn a_typed_value_stays_with_its_tab(cx: &mut TestAppContext) {
    let config = Config::new(&[]);
    let (ws, accounts, cx) = two(cx, &config);
    let key = "accounts.names.tag";
    run(cx, to_account(Some(1)));
    run(
        cx,
        Select {
            key: key.to_owned(),
        },
    );
    press(cx, "enter");
    assert!(shown(&ws, cx).editing);
    cx.simulate_input("W");
    click_tab(cx, "account.2");
    let now = shown(&ws, cx);
    assert_eq!((now.editing, &*now.tab), (false, "acct:2"));
    press(cx, "j");
    for account in &accounts {
        assert_eq!(config.sealed(account), "");
    }
    // Typed again, it is the second account's.
    run(cx, set(key, "W"));
    assert!(config.sealed(&accounts[1]).contains(key));
    assert_eq!(config.sealed(&accounts[0]), "");
}

/// The keys a user may still be typing when the tab goes: among the rows
/// they would reset, change and switch what is selected.
const TYPED: [&str; 7] = ["x", "e", "a", "enter", "j", "enter", "delete"];

/// An account that is signed out while its tab is shown, with a value typed:
/// its tab goes, no other takes its place, and what is still typed or
/// pressed changes nothing for the profile. Another tab is a key or a press
/// away, and the other accounts keep their names.
#[gpui::test]
fn a_tab_goes_with_its_account(cx: &mut TestAppContext) {
    let config = Config::new(&[]);
    let (ws, accounts, cx) = two(cx, &config);
    for key in ["accounts.names.tag", TYPING] {
        run(cx, set(key, if key == TYPING { "true" } else { "P" }));
    }
    let profile = config.read("profiles/default/settings.jsonc");
    assert!(profile.contains(TYPING) && profile.contains("accounts.names.tag"));

    run(cx, to_account(Some(1)));
    let select = |key: &str| Select {
        key: key.to_owned(),
    };
    run(cx, select("accounts.names.tag"));
    press(cx, "enter");
    assert!(shown(&ws, cx).editing);
    cx.simulate_input("W");
    ws.update(cx, |ws, cx| ws.account_removed(0, cx));
    cx.run_until_parked();
    let gone = |cx: &mut VisualTestContext| {
        let now = shown(&ws, cx);
        assert_eq!(now.tabs, ["application", "profile:default", "acct:2"]);
        assert_eq!((now.editing, &*now.tab, now.rows.len()), (false, "", 0));
        assert!(now.said().contains("Choose another tab"), "{}", now.said());
    };
    gone(cx);
    for key in TYPED {
        press(cx, key);
        gone(cx);
    }
    // A press on a control of the last frame names a setting, but no tab.
    run(cx, set(TYPING, "false"));
    run(cx, select(TYPING));
    gone(cx);
    assert_eq!(config.read("profiles/default/settings.jsonc"), profile);
    for account in &accounts {
        assert_eq!(config.sealed(account), "");
    }
    press(cx, "right");
    let now = shown(&ws, cx);
    assert_eq!((&*now.tab, now.said()), ("profile:default", ""));
    assert_eq!(now.here(TYPING), Some("true"));
    // The settings opened again leave the tab that went, too.
    run(cx, to_account(Some(2)));
    ws.update(cx, |ws, cx| ws.account_removed(1, cx));
    cx.run_until_parked();
    assert_eq!(shown(&ws, cx).tab, "");
    run(cx, actions::OpenSettings);
    assert_eq!(shown(&ws, cx).tab, "profile:default");
}

/// From the moment a removal closes the account's panels its settings have
/// no tab, so that no change makes them again once deleted; an account whose
/// removal failed has it back. So does moving an account close its tab.
#[gpui::test]
fn an_account_that_is_leaving_has_no_tab(cx: &mut TestAppContext) {
    let config = Config::new(&[]);
    let (ws, [ada, bob], cx) = two(cx, &config);
    run(cx, to_account(Some(1)));
    ws.update(cx, |ws, cx| {
        ws.removal.leaving.push(0);
        ws.settle_tabs(cx);
    });
    cx.run_until_parked();
    run(cx, set(TYPING, "true"));
    run(cx, to_account(Some(1)));
    run(cx, account_settings::OpenSettings { account: Some(1) });
    let now = shown(&ws, cx);
    assert_eq!(now.tabs, ["application", "profile:default", "acct:2"]);
    assert_eq!(&*now.tab, "");
    assert_eq!(config.sealed(&ada), "");
    ws.update(cx, |ws, cx| {
        ws.removal.leaving.clear();
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(shown(&ws, cx).tab, "acct:1", "the removal failed");

    run(cx, to_account(Some(2)));
    let parted = ws.update_in(cx, |ws, window, cx| ws.part_with(1, window, cx).is_some());
    assert!(parted);
    cx.run_until_parked();
    run(cx, set(TYPING, "true"));
    assert_eq!(shown(&ws, cx).tab, "");
    assert_eq!(config.sealed(&bob), "");
    assert_eq!(config.read("profiles/default/settings.jsonc"), "");
}

/// The window has one settings panel. An account's menu and the action open
/// it on that account's tab, also where it is open on another, and opening
/// the settings again keeps the tab they show.
#[gpui::test]
fn every_way_in_leads_to_the_one_panel(cx: &mut TestAppContext) {
    let config = Config::new(&[]);
    let (ws, _, cx) = two(cx, &config);
    let only = editors(&ws, cx);
    assert_eq!(only.len(), 1);
    run(cx, actions::OpenNavigator);
    let at = drawn(cx, "kyubi.panel.navigator.", ".account.2");
    right_click(cx, at);
    pick(cx, "settings");
    assert_eq!(shown(&ws, cx).tab, "acct:2");
    run(cx, account_settings::OpenSettings { account: Some(1) });
    assert_eq!(shown(&ws, cx).tab, "acct:1");
    // The panel's own account is the one where none is named.
    ws.update_in(cx, |ws, window, cx| {
        let room = kyubi_matrix::account::rows::RoomKey(1);
        ws.open_room(1, room, OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    run(cx, account_settings::OpenSettings { account: None });
    assert_eq!(shown(&ws, cx).tab, "acct:2");
    run(cx, actions::OpenNavigator);
    run(cx, actions::OpenSettings);
    assert_eq!(shown(&ws, cx).tab, "acct:2");
    assert_eq!(editors(&ws, cx).len(), 1);
    // An account that is not there opens nothing and moves nothing.
    run(cx, account_settings::OpenSettings { account: Some(7) });
    assert_eq!(shown(&ws, cx).tab, "acct:2");
}

/// Each profile's window has settings of its own, with that profile's
/// accounts alone, and coming back shows the tab that was left.
#[gpui::test]
fn a_profiles_settings_have_its_accounts_alone(cx: &mut TestAppContext) {
    let config = Config::new(&[("work", "{}")]);
    let (stage, cx) = staged(cx, &config, None);
    let home = show(&stage, cx, "default");
    let at_home = sign_in(&home, "default", "@ada:example.org", cx);
    run(cx, actions::OpenSettings);
    run(cx, to_account(None));
    assert_eq!(shown(&home, cx).tab, "acct:1");

    let work = show(&stage, cx, "work");
    let at_work = sign_in(&work, "work", "@bob:example.org", cx);
    run(cx, actions::OpenSettings);
    let now = shown(&work, cx);
    assert_eq!(now.tabs, ["application", "profile:work", "acct:1"]);
    assert_eq!(&*now.tab, "profile:work");
    run(cx, to_account(None));
    run(cx, set(TYPING, "true"));
    assert!(config.sealed(&at_work).contains(TYPING));
    assert_eq!(config.sealed(&at_home), "");

    let home = show(&stage, cx, "default");
    assert_eq!(shown(&home, cx).tab, "acct:1");
    assert_eq!(shown(&home, cx).here(TYPING), None);
    // All profiles' tab says that an account elsewhere differs, not which.
    run(
        cx,
        SetTarget {
            scope: TargetArg::Application,
            account: None,
        },
    );
    let all = shown(&home, cx);
    let row = all.rows.iter().find(|r| r.key == TYPING);
    assert_eq!(row.expect("a row").also_set_in, ["elsewhere"]);
}

/// Many accounts in a narrow panel: the tabs go on in further lines and
/// then scroll, so that the settings keep their room; the tab shown is in
/// view by key and by press.
#[gpui::test]
fn many_tabs_leave_room_for_the_settings(cx: &mut TestAppContext) {
    let config = Config::new(&[]);
    let (stage, cx) = staged(cx, &config, None);
    let ws = show(&stage, cx, "default");
    for n in 1..=20 {
        let user = format!("@a-rather-long-name-{n}:server-{n}.example.org");
        let _file = sign_in(&ws, "default", &user, cx);
    }
    cx.simulate_resize(size(px(700.), px(600.)));
    run(cx, actions::OpenSettings);
    let window = cx.update(|window, _| window.viewport_size());
    for n in 1..=20 {
        press(cx, "]");
        assert_eq!(shown(&ws, cx).tab, format!("acct:{n}"));
        let now = tab(cx, &format!("account.{n}"));
        assert!(now.top() >= px(0.) && now.bottom() < window.height / 2.);
        assert!(now.right() <= window.width, "{now:?}");
        let rows = drawn(
            cx,
            "kyubi.panel.settings.",
            ".setting.general.profile.label",
        );
        assert!(now.bottom() < rows.y, "{now:?} is over the settings");
    }
}

/// The tab bar and the header show the settings icon, and no account's
/// avatar, whichever tab is shown and wherever the panel is (D660).
#[gpui::test]
fn the_settings_carry_no_accounts_mark(cx: &mut TestAppContext) {
    let config = Config::new(&[]);
    let (ws, _, cx) = two(cx, &config);
    let panel = ws.update(cx, |ws, _| ws.layout.focused_panel());
    let marks = |cx: &mut VisualTestContext| {
        ["settings", "account", "room"].map(|mark| {
            let name: &'static str =
                Box::leak(format!("tab-{}-{mark}", panel.raw()).into_boxed_str());
            cx.debug_bounds(name).is_some()
        })
    };
    run(cx, to_account(Some(2)));
    assert_eq!(marks(cx), [true, false, false], "alone, under a header");
    // Beside a room of the other account, as one tab of two.
    run(cx, actions::panel::KeepOpen::default());
    ws.update_in(cx, |ws, window, cx| {
        let room = kyubi_matrix::account::rows::RoomKey(1);
        ws.open_room(0, room, OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    assert_eq!(marks(cx), [true, false, false], "behind another tab");
}

/// The tabs' names for a screen reader hold no user ID, and each account's
/// tab shows the one it has (D25).
#[gpui::test]
fn the_tabs_name_accounts_to_each_reader(cx: &mut TestAppContext) {
    let config = Config::new(&[]);
    let (ws, _, cx) = two(cx, &config);
    let tabs = cx.update(|_, cx| {
        let ws = ws.read(cx);
        let tabs = ws
            .tab_views(SettingsOf::Window, Some(Tab::Profile), cx)
            .into_iter();
        tabs.map(|tab| (tab.label.drawn, tab.label.label))
            .collect::<Vec<_>>()
    });
    let same = |s: &str| (s.to_owned(), s.to_owned());
    assert_eq!(
        tabs,
        [
            same("All profiles"),
            same("Profile: default"),
            ("@ada:example.org".to_owned(), "Account 1".to_owned()),
            ("@bob:example.org".to_owned(), "Account 2".to_owned()),
        ]
    );
}
