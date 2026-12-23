// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of the files a user edits as text: which file the settings
//! view's button and the palette's commands open, that a missing one is made
//! with its schema, what the status line says, and that an account's
//! settings have no such button.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use gpui::{Action, Entity, Modifiers, Pixels, Point, TestAppContext, VisualTestContext};
use kyubi_settings::keymap::KeymapRead;
use kyubi_settings::schema::FileFormat;
use kyubi_settings::store::{AccountInfo, FileId};

use super::stage_tests::{Config, show, staged};
use super::user_files::actions as files;
use super::{SettingsOf, Workspace};
use crate::a11y::Pressables;
use crate::settings::SettingsGlobal;
use crate::settings_editor::{self, SetTarget, TargetArg};
use crate::text_editor::{OpenError, Opened, StandIn};

/// The files given to the system, in order.
type Files = Rc<RefCell<Vec<PathBuf>>>;

fn stand_in(cx: &mut VisualTestContext, answer: Result<Opened, OpenError>) -> Files {
    let files = Files::default();
    let asked = Rc::clone(&files);
    cx.update(|_, cx| {
        cx.set_global(StandIn(Box::new(move |path| {
            asked.borrow_mut().push(path.to_owned());
            answer
        })));
    });
    files
}

fn run(cx: &mut VisualTestContext, action: impl Action) {
    cx.dispatch_action(action);
    cx.run_until_parked();
}

fn said(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> String {
    cx.update(|_, cx| {
        let status = ws.read(cx).status.as_ref();
        status.map_or_else(String::new, |s| s.text().to_string())
    })
}

/// Where the last frame drew the button of settings editor `panel`.
fn button(cx: &mut VisualTestContext, panel: u64) -> Option<Point<Pixels>> {
    let id = format!("kyubi.panel.settings.{panel}.open_file");
    cx.update(|window, cx| {
        let all = Pressables::drawn(window, cx);
        let button = all.iter().find(|d| d.id.as_ref() == id);
        button.map(|d| d.bounds.center())
    })
}

fn open_editor(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> u64 {
    run(cx, crate::actions::OpenSettings);
    ws.update(cx, |ws, _| ws.layout.focused_panel().raw())
}

/// The button of the settings view opens the file of the scope shown, and
/// makes it with its schema first.
#[gpui::test]
fn the_button_opens_the_file_of_the_scope_shown(cx: &mut TestAppContext) {
    let config = Config::new(&[("work", "")]);
    let (stage, cx) = staged(cx, &config, None);
    let ws = show(&stage, cx, "work");
    let opened = stand_in(cx, Ok(Opened::Editor));
    let panel = open_editor(&ws, cx);

    // The window's profile is what an edit goes to first (D145).
    let at = button(cx, panel).expect("the button is drawn");
    cx.simulate_click(at, Modifiers::default());
    cx.run_until_parked();
    let profile = config.path().join("profiles/work/settings.jsonc");
    assert_eq!(*opened.borrow(), [profile]);
    assert_eq!(said(&ws, cx), "Opened in your text editor");

    // All profiles have no file yet: one is made, in the format of new
    // files, and the store knows it.
    let format = cx.update(|_, cx| cx.global::<SettingsGlobal>().0.new_file_format());
    run(
        cx,
        SetTarget {
            scope: TargetArg::Application,
        },
    );
    run(cx, settings_editor::OpenFile);
    let made = config
        .path()
        .join(format!("settings.{}", format.extension()));
    assert_eq!(opened.borrow().last(), Some(&made));
    let text = std::fs::read_to_string(&made).expect("the file is made");
    assert!(text.contains("./schemas/application.schema.json"), "{text}");
    let known = cx.update(|_, cx| {
        let settings = &cx.global::<SettingsGlobal>().0;
        settings
            .file(&FileId::Application)
            .and_then(|f| f.path.clone())
    });
    assert_eq!(known.as_ref(), Some(&made));
}

/// Without a settings view the command opens the window's profile's file.
#[gpui::test]
fn the_command_opens_the_profiles_file_from_anywhere(cx: &mut TestAppContext) {
    let config = Config::new(&[("work", "")]);
    let (stage, cx) = staged(cx, &config, None);
    let ws = show(&stage, cx, "work");
    let opened = stand_in(cx, Ok(Opened::Folder));
    run(cx, settings_editor::OpenFile);
    let profile = config.path().join("profiles/work/settings.jsonc");
    assert_eq!(*opened.borrow(), [profile]);
    assert_eq!(
        said(&ws, cx),
        "No program opens this kind of file. Its folder is open"
    );
    let opened = stand_in(cx, Err(OpenError));
    run(cx, settings_editor::OpenFile);
    assert_eq!(opened.borrow().len(), 1);
    assert_eq!(
        said(&ws, cx),
        "Not opened: no program opens the file, or its folder. `kyubi config path` says where it is"
    );
}

/// An account's settings are not a file to open: they say whom the user
/// talks to.
#[gpui::test]
fn an_accounts_settings_are_not_opened(cx: &mut TestAppContext) {
    let config = Config::new(&[]);
    let (stage, cx) = staged(cx, &config, None);
    let ws = show(&stage, cx, "default");
    let opened = stand_in(cx, Ok(Opened::Editor));
    ws.update(cx, |ws, cx| {
        let account = super::preset_tests::account_one();
        let info = AccountInfo {
            profile: account.profile.clone(),
            network: account.policy,
        };
        cx.global_mut::<SettingsGlobal>()
            .0
            .set_account(&account.acct.to_string(), info);
        ws.accounts.push(account);
    });
    ws.update_in(cx, |ws, window, cx| {
        ws.open_editor(SettingsOf::Account(0), window, cx);
    });
    cx.run_until_parked();
    let panel = ws.update(cx, |ws, _| ws.layout.focused_panel().raw());
    run(
        cx,
        SetTarget {
            scope: TargetArg::Account,
        },
    );
    let target = ws.update(cx, |ws, _| ws.editors[&panel].target);
    assert_eq!(target, 2, "the account's scope is shown");
    assert_eq!(button(cx, panel), None);
    run(cx, settings_editor::OpenFile);
    assert_eq!(*opened.borrow(), Vec::<PathBuf>::new());
    assert!(said(&ws, cx).starts_with("Refused: "), "{}", said(&ws, cx));
    // Its profile's file is one, from the same editor.
    run(
        cx,
        SetTarget {
            scope: TargetArg::Profile,
        },
    );
    assert!(button(cx, panel).is_some(), "the button is back");
}

/// The keymap file is made with an explanation, opened, and read again on
/// request, and the status line says what it adds or what is wrong.
#[gpui::test]
fn the_keymap_file_is_made_opened_and_read_again(cx: &mut TestAppContext) {
    let config = Config::new(&[]);
    let (stage, cx) = staged(cx, &config, None);
    let ws = show(&stage, cx, "default");
    let opened = stand_in(cx, Ok(Opened::Editor));
    let dir = config.path().to_owned();
    cx.update(|_, cx| crate::keymap::user::install(Some(dir.clone()), cx));
    cx.run_until_parked();
    run(cx, files::OpenFile);
    let format = cx.update(|_, cx| cx.global::<SettingsGlobal>().0.new_file_format());
    let path = dir.join(format!("keymap.{}", format.extension()));
    assert_eq!(*opened.borrow(), std::slice::from_ref(&path));
    let file = kyubi_settings::keymap::load(&dir).expect("a look");
    assert_eq!(file.read, KeymapRead::Entries(Vec::new()));
    assert!(file.text.contains("./schemas/keymap.schema.json"));

    let write = |text: &str| std::fs::write(&path, text).expect("written");
    assert_eq!(format, FileFormat::Jsonc, "the entries below are JSON");
    write(r#"{ "bindings": [{ "keys": "f9", "action": "workspace::OpenLog" }] }"#);
    run(cx, files::Reload);
    assert_eq!(
        said(&ws, cx),
        "Your keyboard shortcuts file adds 1 shortcut"
    );
    write("{ \"bindings\": [\n{ \"keys\": \"f9\", \"action\": \"no::Such\" }] }");
    run(cx, files::Reload);
    assert_eq!(
        said(&ws, cx),
        "Your keyboard shortcuts file has a problem. Line 2: there is no action `no::Such`"
    );
}
