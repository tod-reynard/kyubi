// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Where the passphrase is set, changed and given up, and Kyubi locked
//! (D991): the "Security" section of the settings and the Kyubi menu, with
//! the mouse alone, and no longer the account manager.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{Entity, TestAppContext, VisualTestContext, px, size};
use kyubi_core::storage::SecretStore;

use super::Workspace;
use super::context_menu::actions::Subject;
use super::context_menu_tests::{click, drawn, pick};
use super::drag_tests::run;
use super::stage_tests::{Config, show, staged};
use crate::a11y::Pressables;
use crate::actions;
use crate::at_rest::{Again, KeysGlobal};
use crate::settings_editor::Select;

type Asked = Rc<RefCell<Vec<Again>>>;

/// The setting that the privacy dashboard opens the section by.
const FIRST: &str = "security.lock.key_storage";

/// A window of a Kyubi whose keys are in `store`; what a new start is asked
/// for is noted, and none happens.
fn window<'a>(
    store: SecretStore,
    config: &Config,
    cx: &'a mut TestAppContext,
) -> (Entity<Workspace>, Asked, &'a mut VisualTestContext) {
    let asked = Asked::default();
    let note = Rc::clone(&asked);
    cx.update(|cx| {
        cx.set_global(KeysGlobal {
            store,
            restart: Rc::new(move |again, _| {
                note.borrow_mut().push(again);
                Err(std::io::Error::other("no process"))
            }),
        });
    });
    let (stage, cx) = staged(cx, config, None);
    let ws = show(&stage, cx, "default");
    cx.simulate_resize(size(px(1100.), px(800.)));
    cx.run_until_parked();
    (ws, asked, cx)
}

/// The names of the buttons of the section, as they were last drawn.
fn buttons(cx: &mut VisualTestContext) -> Vec<String> {
    cx.update(|window, cx| {
        Pressables::drawn(window, cx)
            .iter()
            .filter(|d| d.id.starts_with("kyubi.panel.settings."))
            .filter(|d| !d.id.contains(".setting.") && !d.id.contains(".section."))
            .filter_map(|d| Some(d.id.split_once(".security.")?.1.to_owned()))
            .collect()
    })
}

fn at_section(cx: &mut VisualTestContext) {
    run(cx, actions::OpenSettings);
    let key = FIRST.to_owned();
    run(cx, Select { key });
}

/// Without a passphrase the section offers one, and a press asks for it.
#[gpui::test]
fn the_settings_offer_a_passphrase(cx: &mut TestAppContext) {
    let config = Config::new(&[]);
    let (_ws, asked, cx) = window(SecretStore::OsKeyring, &config, cx);
    at_section(cx);
    assert_eq!(buttons(cx), ["protect"]);
    let at = drawn(cx, "kyubi.panel.settings.", ".security.protect");
    click(cx, at);
    assert_eq!(*asked.borrow(), [Again::Set]);
}

/// With one it is locked, changed and given up there.
#[gpui::test]
fn the_settings_change_the_passphrase(cx: &mut TestAppContext) {
    let config = Config::new(&[]);
    let (_ws, asked, cx) = window(SecretStore::Passphrase, &config, cx);
    at_section(cx);
    assert_eq!(buttons(cx), ["lock", "change", "stop"]);
    for name in ["change", "stop"] {
        let at = drawn(cx, "kyubi.panel.settings.", &format!(".security.{name}"));
        click(cx, at);
    }
    assert_eq!(*asked.borrow(), [Again::Change, Again::UseKeyring]);
}

/// The Kyubi menu has one entry for it: a passphrase to set, or the lock.
#[gpui::test]
fn the_kyubi_menu_protects_or_locks(cx: &mut TestAppContext) {
    let config = Config::new(&[]);
    let (ws, asked, cx) = window(SecretStore::OsKeyring, &config, cx);
    let entries = |cx: &mut VisualTestContext| {
        cx.update(|window, cx| ws.read(cx).menu_entries(&Subject::App, window, cx))
    };
    let has = |entries: &[&str]| (entries.contains(&"protect"), entries.contains(&"lock"));
    assert_eq!(has(&entries(cx)), (true, false));
    let mark = drawn(cx, "kyubi.bar.menu", "");
    click(cx, mark);
    pick(cx, "protect");
    assert_eq!(*asked.borrow(), [Again::Set]);

    let restart = cx.update(|_, cx| Rc::clone(&cx.global::<KeysGlobal>().restart));
    let store = |store, cx: &mut VisualTestContext| {
        let restart = Rc::clone(&restart);
        cx.update(|_, cx| cx.set_global(KeysGlobal { store, restart }));
    };
    store(SecretStore::Passphrase, cx);
    assert_eq!(has(&entries(cx)), (false, true));
    // A test session can have neither.
    store(SecretStore::FixtureFile, cx);
    assert_eq!(has(&entries(cx)), (false, false));
}

/// The account manager is about accounts.
#[gpui::test]
fn the_account_manager_has_no_passphrase(cx: &mut TestAppContext) {
    let config = Config::new(&[]);
    for store in [SecretStore::OsKeyring, SecretStore::Passphrase] {
        let (_ws, _asked, cx) = window(store, &config, cx);
        run(cx, actions::OpenAccountManager);
        // Without an account its form stands there first.
        let cancel = drawn(cx, "kyubi.panel.account_manager.", ".add.cancel");
        click(cx, cancel);
        let ids: Vec<String> = cx.update(|window, cx| {
            let all = Pressables::drawn(window, cx);
            let ids = all.iter().map(|d| d.id.to_string());
            ids.filter(|id| id.contains(".account_manager.")).collect()
        });
        assert!(ids.iter().any(|id| id.ends_with("add_account")), "{ids:?}");
        let about = ["passphrase", "lock", "keyring"];
        assert!(
            !ids.iter().any(|id| about.iter().any(|w| id.contains(w))),
            "{ids:?}"
        );
    }
}
