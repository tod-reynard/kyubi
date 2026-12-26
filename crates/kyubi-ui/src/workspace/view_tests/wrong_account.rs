// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of the two guards against acting as the wrong account: the
//! notice in place of a read-only room's composer (`read_only.rs`, D350),
//! and the question before text copied as one account is pasted as another
//! (`paste_check.rs`, D351), asked and answered through the real actions,
//! keys and clicks. What each guard answers is the core's (component 102);
//! that the actor holds sends back is `kyubi-matrix`'s to test.

use std::sync::Arc;

use gpui::{ClipboardItem, Entity, Focusable as _, Modifiers, TestAppContext, VisualTestContext};
use gpui_base::input::{self, TextareaState};
use kyubi_core::layout::OpenKind;
use kyubi_feature_api::registry::Modules;
use kyubi_matrix::account::actor::{AccountEvent, AccountHandle, AccountState};
use kyubi_matrix::account::room_settings::RoomSettingValues;
use kyubi_matrix::account::rows::{RoomKey, RowKey};
use kyubi_matrix::account::threads::ThreadKey;
use kyubi_matrix::storage::AcctId;
use kyubi_settings::groups::{Keymap, KeymapPreset};
use serde_json::{Value, json};

use super::super::read_only::REFUSED;
use super::super::{PanelKind, SettingsOf, Workspace};
use super::source::{message, reset, status};
use super::{Bodies, Queuing, workspace_of};
use crate::accounts::{self, composer, paste};
use crate::paste_check::PASTE_CHECK;
use crate::snapshot::ModelSnap;

const READ_ONLY: &str = "composer.read_only";

/// A window with three accounts that each joined room 1: the first two of
/// one profile and the third of another.
fn three_accounts(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext) {
    cx.update(|cx| crate::features::install(Modules::collect(), cx));
    let handle = || -> Arc<dyn AccountHandle> {
        Arc::new(Queuing {
            acct: AcctId::new_random(),
            bodies: Bodies::default(),
        })
    };
    let (workspace, cx) = workspace_of(cx, vec![handle(), handle(), handle()]);
    workspace.update(cx, |ws, _| {
        "elsewhere".clone_into(&mut ws.accounts[2].profile);
    });
    (workspace, cx)
}

/// Shows room 1 through account `account`, and hands the window the room's
/// value of the setting `key`.
fn open(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    account: usize,
    (key, value): (&str, Value),
) -> u64 {
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(account, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    set(workspace, cx, account, (key, value));
    cx.update(|_, cx| workspace.read(cx).layout.focused_panel().raw())
}

/// The room's value of the setting `key`, as the account's actor sends it.
fn set(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    account: usize,
    (key, value): (&str, Value),
) {
    set_both(workspace, cx, account, key, [value.clone(), value]);
}

/// The same, with one value for the room and one for its threads.
fn set_both(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    account: usize,
    key: &str,
    values: [Value; 2],
) {
    let [values, in_thread] =
        values.map(|value| RoomSettingValues(vec![(key.to_owned(), Some(value))]));
    workspace.update_in(cx, |ws, _, cx| {
        let handle = Arc::clone(&ws.accounts[account].handle);
        let event = AccountEvent::RoomSettings {
            room: RoomKey(1),
            values,
            in_thread,
        };
        let syncing = AccountState::Syncing;
        ws.features
            .before_event(account, "acct-test", &handle, syncing, &event, cx);
        cx.notify();
    });
    cx.run_until_parked();
}

/// The focused panel's composer.
fn composer_of(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Entity<TextareaState> {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        let panel = ws.layout.focused_panel();
        ws.thread_composer(panel)
            .or_else(|| ws.composers.get(&panel.raw()).cloned())
            .expect("the panel has a composer")
    })
}

fn draft(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> String {
    let composer = composer_of(workspace, cx);
    cx.update(|_, cx| composer.read(cx).value().to_string())
}

/// Puts the focus in the focused panel's composer.
fn write_there(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) {
    let composer = composer_of(workspace, cx);
    cx.update(|window, cx| {
        let handle = composer.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
    });
    cx.run_until_parked();
}

fn writing(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> bool {
    let composer = composer_of(workspace, cx);
    cx.update(|window, cx| composer.read(cx).focus_handle(cx).is_focused(window))
}

/// Types `text` in the focused panel's composer and copies it from there.
fn copy_there(workspace: &Entity<Workspace>, cx: &mut VisualTestContext, text: &'static str) {
    write_there(workspace, cx);
    let composer = composer_of(workspace, cx);
    composer.update_in(cx, |state, window, cx| state.set_value(text, window, cx));
    cx.dispatch_action(input::SelectAll);
    cx.dispatch_action(input::Copy);
    cx.run_until_parked();
    composer.update_in(cx, |state, window, cx| state.set_value("", window, cx));
}

fn paste_there(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) {
    write_there(workspace, cx);
    cx.dispatch_action(input::Paste);
    cx.run_until_parked();
}

/// What the focused panel's snapshot says of the two guards.
fn guards(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> (bool, Option<String>) {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        match ws.panel_model(ws.layout.focused_panel(), cx) {
            Some(
                ModelSnap::Timeline {
                    read_only, paste, ..
                }
                | ModelSnap::Thread {
                    read_only, paste, ..
                },
            ) => (read_only, paste),
            other => panic!("no timeline or thread panel: {other:?}"),
        }
    })
}

fn question(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<String> {
    guards(workspace, cx).1
}

/// Whether an element of this selector is drawn.
fn drawn(cx: &mut VisualTestContext, selector: String) -> bool {
    cx.debug_bounds(selector.leak()).is_some()
}

fn click(cx: &mut VisualTestContext, selector: String) {
    let at = cx
        .debug_bounds(selector.leak())
        .expect("it is drawn")
        .center();
    cx.simulate_click(at, Modifiers::default());
    cx.run_until_parked();
}

/// While the room is read-only its timeline draws the notice and no
/// composer, takes the keys out of the composer that had them, and refuses
/// each action that would write there with the reason. The draft is kept:
/// it is back with the composer once the setting is off.
#[gpui::test]
fn a_read_only_room_shows_a_notice_in_place_of_its_composer(cx: &mut TestAppContext) {
    let (workspace, cx) = three_accounts(cx);
    let p = open(&workspace, cx, 0, (READ_ONLY, json!(false)));
    reset(&workspace, cx, vec![message(5)]);
    write_there(&workspace, cx);
    let state = composer_of(&workspace, cx);
    state.update_in(cx, |state, window, cx| state.set_value("half", window, cx));
    cx.run_until_parked();
    assert!(drawn(cx, format!("composer-input-{p}")));
    assert!(!drawn(cx, format!("read-only-{p}")));
    cx.dispatch_action(composer::PickEmoji);
    cx.run_until_parked();
    assert!(drawn(cx, "emoji-picker".to_owned()));

    set(&workspace, cx, 0, (READ_ONLY, json!(true)));
    assert!(guards(&workspace, cx).0);
    assert!(
        !drawn(cx, "emoji-picker".to_owned()),
        "it would write there"
    );
    assert!(!drawn(cx, format!("composer-input-{p}")));
    assert!(drawn(cx, format!("read-only-{p}")));
    assert!(!writing(&workspace, cx), "the keys go to the panel");

    workspace.update(cx, |ws, _| {
        ws.timeline_ui.entry(p).or_default().selected = Some(RowKey(5));
    });
    let acts: [Box<dyn gpui::Action>; 9] = [
        Box::new(accounts::FocusComposer),
        Box::new(composer::Attach::default()),
        Box::new(accounts::Reply),
        Box::new(accounts::Quote),
        Box::new(accounts::React {
            key: "+".to_owned(),
        }),
        Box::new(accounts::PickReaction),
        Box::new(accounts::MentionSender),
        Box::new(composer::PickEmoji),
        Box::new(composer::TogglePoll),
    ];
    for act in acts {
        workspace.update(cx, |ws, _| ws.status = None);
        let name = act.name();
        cx.update(|window, cx| window.dispatch_action(act, cx));
        cx.run_until_parked();
        assert_eq!(status(&workspace, cx).as_deref(), Some(REFUSED), "{name}");
        assert!(!writing(&workspace, cx), "{name}");
    }

    set(&workspace, cx, 0, (READ_ONLY, json!(false)));
    assert!(drawn(cx, format!("composer-input-{p}")));
    assert_eq!(draft(&workspace, cx), "half");
}

/// The notice's button opens the settings of that room, where read-only can
/// be turned off for the room alone.
#[gpui::test]
fn the_notices_button_opens_the_rooms_own_settings(cx: &mut TestAppContext) {
    let (workspace, cx) = three_accounts(cx);
    let p = open(&workspace, cx, 0, (READ_ONLY, json!(true)));
    click(cx, format!("read-only-settings-{p}"));
    cx.run_until_parked();
    let shown = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        ws.panel_kind(ws.layout.focused_panel())
    });
    assert_eq!(shown, PanelKind::Settings(SettingsOf::Room(0, RoomKey(1))));
}

/// A thread panel of a read-only room draws the notice too. The room is
/// read-only for the account it is set for, and not for another that is in
/// the same room.
#[gpui::test]
fn a_read_only_rooms_threads_are_read_only_for_that_account_alone(cx: &mut TestAppContext) {
    let (workspace, cx) = three_accounts(cx);
    open(&workspace, cx, 0, (READ_ONLY, json!(true)));
    let timeline = cx.update(|_, cx| workspace.read(cx).layout.focused_panel());
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_thread(timeline, 0, RoomKey(1), ThreadKey(7), window, cx);
    });
    cx.run_until_parked();
    let thread = cx.update(|_, cx| workspace.read(cx).layout.focused_panel().raw());
    assert_ne!(thread, timeline.raw());
    assert!(guards(&workspace, cx).0);
    assert!(drawn(cx, format!("read-only-{thread}")));

    // A `[thread]` block may keep the threads open for writing.
    set_both(&workspace, cx, 0, READ_ONLY, [json!(true), json!(false)]);
    assert!(!guards(&workspace, cx).0);
    set_both(&workspace, cx, 0, READ_ONLY, [json!(false), json!(true)]);
    assert!(guards(&workspace, cx).0);

    let other = open(&workspace, cx, 1, (READ_ONLY, json!(false)));
    assert!(!guards(&workspace, cx).0);
    assert!(drawn(cx, format!("composer-input-{other}")));
}

/// Text copied as one account and pasted as an account of another profile
/// asks first, naming both. `escape` pastes nothing and gives the composer
/// its keys back; `enter` pastes, and the same copy then pastes unasked.
/// The next copy asks again.
#[gpui::test]
fn a_paste_as_another_profiles_account_asks_first(cx: &mut TestAppContext) {
    let (workspace, cx) = three_accounts(cx);
    let ask = (PASTE_CHECK, json!("other-profile"));
    open(&workspace, cx, 0, ask.clone());
    copy_there(&workspace, cx, "a plan");
    paste_there(&workspace, cx);
    assert_eq!(question(&workspace, cx), None, "its own account");
    assert_eq!(draft(&workspace, cx), "a plan");

    open(&workspace, cx, 1, ask.clone());
    paste_there(&workspace, cx);
    assert_eq!(question(&workspace, cx), None, "an account of its profile");
    assert_eq!(draft(&workspace, cx), "a plan");

    let p = open(&workspace, cx, 2, ask);
    paste_there(&workspace, cx);
    let text = question(&workspace, cx).expect("it asks");
    assert!(
        text.contains("Paste as Account 3") && text.contains("copied as Account 1"),
        "{text}"
    );
    assert!(!text.contains("a plan"), "the text is not shown");
    assert!(drawn(cx, format!("kyubi.panel.timeline.{p}.paste-text")));
    assert_eq!(draft(&workspace, cx), "");
    cx.simulate_keystrokes("escape");
    assert_eq!(question(&workspace, cx), None);
    assert_eq!(draft(&workspace, cx), "", "nothing is pasted");
    assert!(writing(&workspace, cx));

    paste_there(&workspace, cx);
    assert!(question(&workspace, cx).is_some(), "a no is for one paste");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(question(&workspace, cx), None);
    assert_eq!(draft(&workspace, cx), "a plan");
    assert!(writing(&workspace, cx));
    paste_there(&workspace, cx);
    assert_eq!(question(&workspace, cx), None, "asked once for this copy");
    assert_eq!(draft(&workspace, cx), "a plana plan");

    open(&workspace, cx, 0, (PASTE_CHECK, json!("other-profile")));
    copy_there(&workspace, cx, "another");
    open(&workspace, cx, 2, (PASTE_CHECK, json!("other-profile")));
    paste_there(&workspace, cx);
    assert!(question(&workspace, cx).is_some(), "a new copy asks");
}

/// `/paste` takes a text copied as another account no other way: its
/// question comes first, and a no leaves the command alone in the composer
/// (D670). In a read-only room it does nothing.
#[gpui::test]
fn a_paste_command_asks_as_a_paste_does(cx: &mut TestAppContext) {
    let (workspace, cx) = three_accounts(cx);
    let ask = (PASTE_CHECK, json!("other-profile"));
    open(&workspace, cx, 0, ask.clone());
    copy_there(&workspace, cx, "a plan");
    open(&workspace, cx, 2, ask);
    let run = |cx: &mut VisualTestContext| {
        cx.dispatch_action(composer::RunCommand {
            line: "/paste".to_owned(),
        });
        cx.run_until_parked();
    };
    run(cx);
    assert!(question(&workspace, cx).is_some());
    assert_eq!(draft(&workspace, cx), "/paste\n");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(draft(&workspace, cx), "/paste\n", "nothing is pasted");

    let composer = composer_of(&workspace, cx);
    composer.update_in(cx, |state, window, cx| state.set_value("", window, cx));
    run(cx);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(draft(&workspace, cx), "/paste\na plan");

    composer.update_in(cx, |state, window, cx| state.set_value("", window, cx));
    set(&workspace, cx, 2, (READ_ONLY, json!(true)));
    run(cx);
    assert_eq!(status(&workspace, cx).as_deref(), Some(REFUSED));
    cx.update(|_, cx| assert_eq!(composer.read(cx).value().to_string(), ""));
}

/// Has Vim's keys over the preset.
fn vim_keys(cx: &mut VisualTestContext) {
    cx.update(|_, cx| crate::keymap::bind_preset(cx, Keymap::vim(KeymapPreset::Kyubi)));
}

/// `p` asks as a paste does, and a yes puts the text where the caret is.
/// The registers of an account are its own: another one's composer puts
/// nothing of them but through the clipboard.
#[gpui::test]
fn vims_put_asks_and_registers_stay_an_accounts(cx: &mut TestAppContext) {
    let (workspace, cx) = three_accounts(cx);
    vim_keys(cx);
    let ask = (PASTE_CHECK, json!("other-profile"));
    open(&workspace, cx, 0, ask.clone());
    write_there(&workspace, cx);
    cx.simulate_input("a plan");
    cx.simulate_keystrokes("escape 0 \" a d w y y");
    cx.run_until_parked();
    assert_eq!(draft(&workspace, cx), "plan");

    open(&workspace, cx, 2, ask);
    write_there(&workspace, cx);
    cx.simulate_input("mine");
    cx.simulate_keystrokes("escape \" a p \" 0 p");
    cx.run_until_parked();
    assert_eq!(question(&workspace, cx), None);
    assert_eq!(
        draft(&workspace, cx),
        "mine",
        "no register of another account"
    );
    cx.simulate_keystrokes("0 p");
    cx.run_until_parked();
    assert!(question(&workspace, cx).is_some());
    assert_eq!(draft(&workspace, cx), "mine");
    cx.simulate_keystrokes("escape");
    assert_eq!(draft(&workspace, cx), "mine");
    assert!(writing(&workspace, cx));
    // Keys given at once stop at the question, which takes the next (B561).
    cx.dispatch_action(crate::workspace::vim_actions::Press {
        keys: "p x enter".to_owned(),
    });
    cx.run_until_parked();
    assert!(question(&workspace, cx).is_some());
    assert_eq!(draft(&workspace, cx), "mine");
    cx.simulate_keystrokes("escape");
    // What comes from the clipboard while typing asks too, and so does `.`.
    cx.simulate_keystrokes("i ctrl-r +");
    cx.run_until_parked();
    assert!(question(&workspace, cx).is_some());
    cx.simulate_keystrokes("escape escape 0");
    assert_eq!(draft(&workspace, cx), "mine");
    cx.simulate_keystrokes("p");
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(draft(&workspace, cx), "mine\nplan", "a line is put below");
    cx.simulate_keystrokes("u");
    assert_eq!(draft(&workspace, cx), "mine");
}

/// The question's buttons do what its keys do.
#[gpui::test]
fn the_questions_buttons_answer_it(cx: &mut TestAppContext) {
    let (workspace, cx) = three_accounts(cx);
    let ask = (PASTE_CHECK, json!("other-profile"));
    open(&workspace, cx, 0, ask.clone());
    copy_there(&workspace, cx, "a plan");
    let p = open(&workspace, cx, 2, ask);
    paste_there(&workspace, cx);
    click(cx, format!("kyubi.panel.timeline.{p}.paste.cancel"));
    assert_eq!(question(&workspace, cx), None);
    assert_eq!(draft(&workspace, cx), "");
    paste_there(&workspace, cx);
    click(cx, format!("kyubi.panel.timeline.{p}.paste.confirm"));
    assert_eq!(question(&workspace, cx), None);
    assert_eq!(draft(&workspace, cx), "a plan");
}

/// `other-account` asks within a profile too, `never` not at all, and a
/// value that could not be read asks as the safest one does.
#[gpui::test]
fn the_setting_says_which_pastes_ask(cx: &mut TestAppContext) {
    let (workspace, cx) = three_accounts(cx);
    for (into, value, asks) in [
        (1, json!("other-account"), true),
        (2, json!("other-account"), true),
        (1, json!("never"), false),
        (2, json!("never"), false),
        (1, json!("sometimes"), true),
    ] {
        open(&workspace, cx, 0, (PASTE_CHECK, json!("never")));
        // A copy of what the clipboard holds already is not told from no copy
        // at all, so each round starts with another text there.
        cx.write_to_clipboard(ClipboardItem::new_string("elsewhere".to_owned()));
        copy_there(&workspace, cx, "a plan");
        open(&workspace, cx, into, (PASTE_CHECK, value.clone()));
        paste_there(&workspace, cx);
        assert_eq!(question(&workspace, cx).is_some(), asks, "{into} {value}");
        if asks {
            cx.dispatch_action(paste::Cancel);
            cx.run_until_parked();
        }
    }
}

/// Text another program put on the clipboard is pasted unasked, and a yes
/// given after the clipboard changed pastes nothing.
#[gpui::test]
fn a_yes_is_for_the_text_it_was_asked_about(cx: &mut TestAppContext) {
    let (workspace, cx) = three_accounts(cx);
    let ask = (PASTE_CHECK, json!("other-account"));
    open(&workspace, cx, 0, ask.clone());
    copy_there(&workspace, cx, "a plan");
    open(&workspace, cx, 1, ask);
    paste_there(&workspace, cx);
    assert!(question(&workspace, cx).is_some());
    cx.write_to_clipboard(ClipboardItem::new_string("from elsewhere".to_owned()));
    cx.dispatch_action(paste::Confirm);
    cx.run_until_parked();
    assert_eq!(draft(&workspace, cx), "");
    assert!(status(&workspace, cx).is_some_and(|s| s.contains("clipboard has changed")));

    paste_there(&workspace, cx);
    assert_eq!(question(&workspace, cx), None);
    assert_eq!(draft(&workspace, cx), "from elsewhere");
}

/// A message copied by its own action is the panel's account's too, and a
/// thread panel's composer asks as a timeline's does.
#[gpui::test]
fn a_copied_message_asks_in_a_thread(cx: &mut TestAppContext) {
    let (workspace, cx) = three_accounts(cx);
    let ask = (PASTE_CHECK, json!("other-profile"));
    let p = open(&workspace, cx, 0, ask.clone());
    reset(&workspace, cx, vec![message(5)]);
    workspace.update(cx, |ws, _| {
        ws.timeline_ui.entry(p).or_default().selected = Some(RowKey(5));
    });
    cx.dispatch_action(accounts::CopyText);
    cx.run_until_parked();
    open(&workspace, cx, 2, ask);
    let timeline = cx.update(|_, cx| workspace.read(cx).layout.focused_panel());
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_thread(timeline, 2, RoomKey(1), ThreadKey(7), window, cx);
    });
    cx.run_until_parked();
    paste_there(&workspace, cx);
    assert!(question(&workspace, cx).is_some());
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(draft(&workspace, cx), "hello");
}
