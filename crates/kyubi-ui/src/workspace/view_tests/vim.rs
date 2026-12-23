// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of Vim's modes in the composers (`workspace/vim.rs`, D560 to
//! D563), through the real keymap and the text field: what types and what is
//! a command, where `escape`, `enter` and `k` lead, the clipboard and its
//! question, and what stays when the focus comes and goes.

use std::sync::Arc;

use eyeball_im::VectorDiff;
use gpui::{ClipboardItem, Entity, TestAppContext, VisualTestContext};
use kyubi_core::layout::{NodeView, OpenKind};
use kyubi_matrix::account::actor::AccountHandle;
use kyubi_matrix::account::rows::{RoomKey, RowKey};
use kyubi_matrix::storage::AcctId;
use kyubi_settings::groups::{Keymap, KeymapPreset, ModalScope};

use super::super::status_bar::Lead;
use super::super::{Workspace, vim_actions};
use super::{Bodies, Queuing, feed, message_row, workspace_in};
use crate::snapshot::{ModelSnap, VimSnap};

const VIM: Keymap = Keymap::vim(KeymapPreset::Kyubi);

/// A room of a window with one account and `keys` bound.
fn room(cx: &mut TestAppContext, keys: Keymap) -> (Entity<Workspace>, &mut VisualTestContext) {
    let handles: Vec<Arc<dyn AccountHandle>> = vec![Arc::new(Queuing {
        acct: AcctId::new_random(),
        bodies: Bodies::default(),
    })];
    let (workspace, cx) = workspace_in(cx, handles, keys);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
        ws.focus_composer(window, cx);
    });
    cx.run_until_parked();
    (workspace, cx)
}

fn press(cx: &mut VisualTestContext, keys: &str) {
    cx.simulate_keystrokes(keys);
    cx.run_until_parked();
}

fn draft(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> String {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        let at = ws.messages_at(ws.layout.focused_panel()).expect("a room");
        let field = ws.composer_at(at).expect("a composer");
        field.read(cx).value().to_string()
    })
}

/// The field's selection, in bytes.
fn selected(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> std::ops::Range<usize> {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        let at = ws.messages_at(ws.layout.focused_panel()).expect("a room");
        let field = ws.composer_at(at).expect("a composer");
        field.read(cx).selected_range()
    })
}

/// The mode and the keys that wait, as the snapshot has them.
fn vim(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<VimSnap> {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        match ws.panel_model(ws.layout.focused_panel(), cx) {
            Some(ModelSnap::Timeline { vim, .. }) => vim,
            _ => None,
        }
    })
}

fn mode(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> &'static str {
    vim(workspace, cx).expect("modes").mode
}

/// Whether the composer has the keyboard.
fn writing(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> bool {
    cx.update(|window, cx| {
        let ws = workspace.read(cx);
        ws.composer_has_keys(ws.layout.focused_panel(), window, cx)
    })
}

/// A chat is opened to write: letters type, and after `escape` they are
/// commands and type nothing.
#[gpui::test]
fn letters_type_in_insert_and_command_in_normal(cx: &mut TestAppContext) {
    let (workspace, cx) = room(cx, VIM);
    assert_eq!(mode(&workspace, cx), "insert");
    cx.simulate_input("one two three");
    press(cx, "escape");
    assert_eq!(mode(&workspace, cx), "normal");
    assert_eq!(selected(&workspace, cx), 12..12);
    press(cx, "0 w d w");
    assert_eq!(draft(&workspace, cx), "one three");
    press(cx, "q z tab");
    assert_eq!(draft(&workspace, cx), "one three", "no key of these types");
    press(cx, "u");
    assert_eq!(draft(&workspace, cx), "one two three");
    press(cx, "2 d");
    let waits = VimSnap {
        mode: "normal",
        pending: "2d".to_owned(),
    };
    assert_eq!(vim(&workspace, cx), Some(waits));
    press(cx, "w");
    assert_eq!(draft(&workspace, cx), "one ");
}

/// The keys that the field or the preset binds reach the modes too.
#[gpui::test]
fn the_named_keys_are_commands(cx: &mut TestAppContext) {
    let (workspace, cx) = room(cx, VIM);
    cx.simulate_input("abcd");
    press(cx, "escape home right delete");
    assert_eq!(draft(&workspace, cx), "acd");
    press(cx, "backspace x end x");
    assert_eq!(draft(&workspace, cx), "c");
    press(cx, "secondary-z");
    assert_eq!(draft(&workspace, cx), "cd");
    press(cx, "u ctrl-r");
    assert_eq!(draft(&workspace, cx), "cd");
}

/// Visual selects in the field, and an operator takes what is selected.
#[gpui::test]
fn visual_selects_in_the_field(cx: &mut TestAppContext) {
    let (workspace, cx) = room(cx, VIM);
    cx.simulate_input("one two");
    press(cx, "escape 0 v e");
    assert_eq!(mode(&workspace, cx), "visual");
    assert_eq!(selected(&workspace, cx), 0..3);
    press(cx, "shift-u");
    assert_eq!(draft(&workspace, cx), "ONE two");
    assert_eq!(mode(&workspace, cx), "normal");
    press(cx, "shift-v escape");
    assert_eq!(mode(&workspace, cx), "normal");
}

/// In Insert the field's keys are its own, but for the few Vim has there.
#[gpui::test]
fn insert_deletes_a_word_and_to_the_lines_start(cx: &mut TestAppContext) {
    let (workspace, cx) = room(cx, VIM);
    cx.simulate_input("one two three");
    press(cx, "ctrl-w");
    assert_eq!(draft(&workspace, cx), "one two ");
    press(cx, "ctrl-u");
    assert_eq!(draft(&workspace, cx), "");
    cx.simulate_input("a");
    press(cx, "shift-enter");
    cx.simulate_input("b");
    assert_eq!(draft(&workspace, cx), "a\nb");
    // Replace writes over what is there.
    press(cx, "escape shift-r x y");
    assert_eq!(draft(&workspace, cx), "a\nxy");
    assert_eq!(mode(&workspace, cx), "replace");
}

/// A room as [`room`] opens it, and what its account was given to send.
fn heard(
    cx: &mut TestAppContext,
    keys: Keymap,
) -> (Entity<Workspace>, Bodies, &mut VisualTestContext) {
    let (workspace, cx) = room(cx, keys);
    let bodies = Bodies::default();
    workspace.update(cx, |ws, _| {
        ws.accounts[0].handle = Arc::new(Queuing {
            acct: ws.accounts[0].acct,
            bodies: Arc::clone(&bodies),
        });
    });
    (workspace, bodies, cx)
}

/// The messages sent so far.
fn sent(bodies: &Bodies) -> Vec<String> {
    let bodies = bodies.lock().expect("no test panicked with it");
    bodies.iter().map(|(body, _)| body.clone()).collect()
}

/// `enter` sends from Normal, once, and the mode stays. Nothing that was
/// sent comes back with `u`.
#[gpui::test]
fn enter_sends_and_the_mode_stays(cx: &mut TestAppContext) {
    let (workspace, bodies, cx) = heard(cx, VIM);
    cx.simulate_input("hello");
    press(cx, "escape enter");
    assert_eq!(sent(&bodies), ["hello"]);
    workspace.update_in(cx, |ws, window, cx| {
        // As the queue's answer does.
        let at = ws.messages_at(ws.layout.focused_panel()).expect("a room");
        let field = ws.composer_at(at).expect("a composer");
        ws.put_draft(&field, 0, &String::new().into(), window, cx);
    });
    cx.run_until_parked();
    assert_eq!(draft(&workspace, cx), "");
    assert_eq!(mode(&workspace, cx), "normal");
    press(cx, "u");
    assert_eq!(draft(&workspace, cx), "");
}

/// `enter` held down in Normal sends once, and a key that moves goes on.
#[gpui::test]
fn a_held_enter_sends_once(cx: &mut TestAppContext) {
    let (workspace, bodies, cx) = heard(cx, VIM);
    let release = |cx: &mut VisualTestContext, key: &'static str| {
        let keystroke = gpui::Keystroke::parse(key).expect("a key");
        cx.simulate_event(gpui::KeyUpEvent { keystroke });
    };
    cx.simulate_input("abcd");
    press(cx, "escape");
    release(cx, "escape");
    press(cx, "x x");
    release(cx, "x");
    assert_eq!(draft(&workspace, cx), "ab");
    press(cx, "enter");
    assert_eq!(sent(&bodies), ["ab"]);
    workspace.update_in(cx, |ws, window, cx| {
        let at = ws.messages_at(ws.layout.focused_panel()).expect("a room");
        // The queue took it, and the draft is another one.
        let _row = ws.drafts.end_send(at.account, at.place());
        let field = ws.composer_at(at).expect("a composer");
        ws.put_draft(&field, 0, &"next".to_owned().into(), window, cx);
    });
    press(cx, "enter enter");
    assert_eq!(sent(&bodies), ["ab"], "still held");
    release(cx, "enter");
    press(cx, "enter");
    assert_eq!(sent(&bodies), ["ab", "next"]);
}

/// A key that means nothing behind `ctrl-w` is dropped with it, as Vim
/// does, and does not run alone (B560).
#[gpui::test]
fn a_key_that_ends_no_sequence_does_nothing(cx: &mut TestAppContext) {
    let (workspace, bodies, cx) = heard(cx, VIM);
    cx.simulate_input("one two");
    press(cx, "escape");
    press(cx, "ctrl-w enter");
    assert_eq!(sent(&bodies), Vec::<String>::new());
    press(cx, "ctrl-w escape");
    assert!(writing(&workspace, cx));
    press(cx, "ctrl-w a");
    press(cx, "ctrl-w e");
    assert_eq!(mode(&workspace, cx), "normal");
    assert_eq!(draft(&workspace, cx), "one two");
    press(cx, "x");
    assert_eq!(draft(&workspace, cx), "one tw", "the next key is itself");
    press(cx, "enter");
    assert_eq!(sent(&bodies), ["one tw"]);
}

/// Of several keys given at once, those after one that led out of the
/// field do nothing there (B561).
#[gpui::test]
fn press_stops_where_the_keys_would_leave(cx: &mut TestAppContext) {
    let (workspace, bodies, cx) = heard(cx, VIM);
    let keys = |cx: &mut VisualTestContext, keys: &str| {
        cx.dispatch_action(vim_actions::Press {
            keys: keys.to_owned(),
        });
        cx.run_until_parked();
    };
    cx.simulate_input("one");
    keys(cx, "escape k x");
    assert!(!writing(&workspace, cx));
    assert_eq!(draft(&workspace, cx), "one");
    press(cx, "i escape");
    keys(cx, ": x enter");
    assert_eq!(draft(&workspace, cx), "one");
    assert_eq!(sent(&bodies), Vec::<String>::new());
}

/// The registers of an account go when it is removed (D562).
#[gpui::test]
fn registers_go_with_their_account(cx: &mut TestAppContext) {
    let (workspace, cx) = room(cx, VIM);
    let held = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let ws = workspace.read(cx);
            ws.vim.has_registers_of(ws.accounts[0].acct)
        })
    };
    cx.simulate_input("one");
    assert!(!held(cx));
    press(cx, "escape x");
    assert!(held(cx));
    workspace.update(cx, |ws, cx| ws.account_removed(0, cx));
    cx.run_until_parked();
    assert!(!held(cx));
}

/// A draft given to the field while an input method composes is still
/// another draft when it has ended (B563).
#[gpui::test]
fn a_draft_given_while_composing_is_new(cx: &mut TestAppContext) {
    let (workspace, cx) = room(cx, VIM);
    cx.simulate_input("old");
    press(cx, "escape");
    workspace.update_in(cx, |ws, window, cx| {
        let at = ws.messages_at(ws.layout.focused_panel()).expect("a room");
        let field = ws.composer_at(at).expect("a composer");
        ws.put_draft(&field, 0, &"new".to_owned().into(), window, cx);
        field.update(cx, |state, cx| {
            gpui::EntityInputHandler::replace_and_mark_text_in_range(
                state, None, "に", None, window, cx,
            );
        });
        cx.notify();
    });
    cx.run_until_parked();
    workspace.update_in(cx, |ws, window, cx| {
        let at = ws.messages_at(ws.layout.focused_panel()).expect("a room");
        let field = ws.composer_at(at).expect("a composer");
        field.update(cx, |state, cx| {
            gpui::EntityInputHandler::replace_and_mark_text_in_range(
                state, None, "", None, window, cx,
            );
            gpui::EntityInputHandler::unmark_text(state, window, cx);
        });
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(draft(&workspace, cx), "new");
    press(cx, "u");
    assert_eq!(draft(&workspace, cx), "new");
}

/// `escape` in Normal and `k` on the first line lead to the messages; `i`
/// there leads back to Insert.
#[gpui::test]
fn escape_and_k_lead_to_the_messages(cx: &mut TestAppContext) {
    let (workspace, cx) = room(cx, VIM);
    cx.simulate_input("a");
    press(cx, "shift-enter");
    cx.simulate_input("b");
    press(cx, "escape");
    assert!(writing(&workspace, cx));
    press(cx, "k");
    assert!(writing(&workspace, cx), "the line above");
    press(cx, "k");
    assert!(!writing(&workspace, cx));
    press(cx, "i");
    assert!(writing(&workspace, cx));
    assert_eq!(mode(&workspace, cx), "insert");
    press(cx, "escape escape");
    assert!(!writing(&workspace, cx));
    assert_eq!(draft(&workspace, cx), "a\nb");
}

/// `escape` leaves Insert at once with the completion menu open, and closes
/// it.
#[gpui::test]
fn escape_closes_the_menu_and_leaves_insert(cx: &mut TestAppContext) {
    let (workspace, cx) = room(cx, VIM);
    cx.simulate_input(":smile");
    cx.run_until_parked();
    let open = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let ws = workspace.read(cx);
            let panel = ws.layout.focused_panel().raw();
            ws.completion.open_in(panel).is_some()
        })
    };
    assert!(open(cx));
    press(cx, "escape");
    assert_eq!(mode(&workspace, cx), "normal");
    assert!(!open(cx));
}

/// A yank goes to the clipboard, a delete does not, and text copied in
/// another program since is put without a name.
#[gpui::test]
fn yanks_go_to_the_clipboard_and_deletes_do_not(cx: &mut TestAppContext) {
    let (workspace, cx) = room(cx, VIM);
    let held = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| cx.read_from_clipboard().and_then(|item| item.text()))
    };
    cx.simulate_input("one two");
    press(cx, "escape 0 y w");
    assert_eq!(held(cx).as_deref(), Some("one "));
    press(cx, "d w");
    assert_eq!(draft(&workspace, cx), "two");
    assert_eq!(held(cx).as_deref(), Some("one "));
    press(cx, "shift-p");
    assert_eq!(draft(&workspace, cx), "one two");
    cx.write_to_clipboard(ClipboardItem::new_string("new ".to_owned()));
    press(cx, "0 shift-p");
    assert_eq!(draft(&workspace, cx), "new one two");
}

/// A click puts the caret on a character, and the mode is there again when
/// the focus comes back.
#[gpui::test]
fn the_mode_stays_while_the_focus_is_away(cx: &mut TestAppContext) {
    let (workspace, cx) = room(cx, VIM);
    cx.simulate_input("ab");
    press(cx, "escape");
    press(cx, "secondary-shift-p");
    assert!(!writing(&workspace, cx));
    press(cx, "escape");
    workspace.update_in(cx, Workspace::focus_composer_as_left);
    cx.run_until_parked();
    assert_eq!(mode(&workspace, cx), "normal");
}

/// A reply is written in Insert.
#[gpui::test]
fn a_reply_starts_in_insert(cx: &mut TestAppContext) {
    let (workspace, cx) = room(cx, VIM);
    press(cx, "escape");
    workspace.update_in(cx, |ws, window, cx| {
        let panel = ws.layout.focused_panel().raw();
        ws.timeline_ui.entry(panel).or_default().selected = Some(RowKey(1));
        ws.focus_composer(window, cx);
    });
    cx.run_until_parked();
    assert_eq!(mode(&workspace, cx), "insert");
}

/// `vim::Press` does what the keys do, so that other keys can be bound to
/// them, and says why it cannot.
#[gpui::test]
fn press_does_what_the_keys_do(cx: &mut TestAppContext) {
    let (workspace, cx) = room(cx, VIM);
    let keys = |cx: &mut VisualTestContext, keys: &str| {
        cx.dispatch_action(vim_actions::Press {
            keys: keys.to_owned(),
        });
        cx.run_until_parked();
    };
    cx.simulate_input("one two");
    keys(cx, "escape");
    keys(cx, "0 d w");
    assert_eq!(draft(&workspace, cx), "two");
    keys(cx, "nonsense");
    let said = cx.update(|_, cx| workspace.read(cx).status.clone());
    assert!(said.is_some_and(|line| line.text().contains("does not know")));
}

/// With `composer_only` the composer has its modes, and the messages keep
/// the preset's keys.
#[gpui::test]
fn composer_only_has_the_modes(cx: &mut TestAppContext) {
    let keys = Keymap {
        modal_scope: ModalScope::ComposerOnly,
        ..VIM
    };
    let (workspace, cx) = room(cx, keys);
    cx.simulate_input("one two");
    press(cx, "escape b x");
    assert_eq!(draft(&workspace, cx), "one wo");
    // In Insert its keys come before the preset's, of which one closes the
    // tab (B562).
    press(cx, "shift-a ctrl-w");
    assert_eq!(draft(&workspace, cx), "one ");
    press(cx, "ctrl-u");
    assert_eq!(draft(&workspace, cx), "");
}

/// Rows 1 to `count` in the open room, the last of which is the newest.
fn fed(workspace: &Entity<Workspace>, cx: &mut VisualTestContext, count: u64) {
    let values = (1..=count).map(|key| message_row(key, false)).collect();
    feed(workspace, cx, vec![VectorDiff::Reset { values }]);
}

fn selected_row(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<u64> {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        let ui = ws.timeline_ui.get(&ws.layout.focused_panel().raw())?;
        ui.selected.map(|row| row.0)
    })
}

/// What the status bar shows of the modes: the mode, and the keys that wait.
fn shown(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
) -> (Option<&'static str>, String) {
    cx.update(|_, cx| {
        let shown = workspace.read(cx).frame_keys.vim();
        (shown.mode_words(), shown.keys.clone())
    })
}

/// A count repeats a key that moves, and any other key drops it; the status
/// bar has it until then. In the field digits are typed.
#[gpui::test]
fn a_count_moves_that_many_rows(cx: &mut TestAppContext) {
    let (workspace, cx) = room(cx, VIM);
    fed(&workspace, cx, 30);
    cx.simulate_input("12");
    assert_eq!(draft(&workspace, cx), "12");
    press(cx, "escape escape shift-g");
    assert_eq!(selected_row(&workspace, cx), Some(30));
    press(cx, "1 2");
    assert_eq!(shown(&workspace, cx), (None, "12".to_owned()));
    press(cx, "k");
    assert_eq!(selected_row(&workspace, cx), Some(18));
    assert_eq!(shown(&workspace, cx), (None, String::new()));
    press(cx, "k");
    assert_eq!(selected_row(&workspace, cx), Some(17));
    // `0` begins no count, and another key drops one.
    press(cx, "0 j 3 shift-g k");
    assert_eq!(selected_row(&workspace, cx), Some(29));
    press(cx, "9 9 9 9 k");
    assert_eq!(selected_row(&workspace, cx), Some(1));
}

/// Without Vim's keys everywhere, the digits stay the preset's.
#[gpui::test]
fn digits_count_with_vims_keys_everywhere_alone(cx: &mut TestAppContext) {
    let keys = Keymap {
        modal_scope: ModalScope::ComposerOnly,
        ..VIM
    };
    let (workspace, cx) = room(cx, keys);
    fed(&workspace, cx, 9);
    press(cx, "escape escape shift-g 3 k");
    assert_eq!(selected_row(&workspace, cx), Some(8));
}

/// `3 g t` goes to the third tab, as in Vim.
#[gpui::test]
fn a_count_names_a_tab(cx: &mut TestAppContext) {
    let (workspace, cx) = room(cx, VIM);
    for _ in 0..4 {
        cx.dispatch_action(crate::actions::NewTab);
        cx.run_until_parked();
    }
    let tab = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let ws = workspace.read(cx);
            match ws.layout.node(ws.layout.focus()) {
                Some(NodeView::TabGroup { active, .. }) => active + 1,
                _ => 0,
            }
        })
    };
    assert_eq!(tab(cx), 5);
    // Back at the room, on its messages.
    cx.dispatch_action(crate::actions::ActivateTab { tab: 1 });
    workspace.update_in(cx, |ws, window, cx| {
        let rows = ws.handle_for(ws.layout.focused_panel(), cx);
        window.focus(&rows, cx);
    });
    cx.run_until_parked();
    press(cx, "3 g t");
    assert_eq!(tab(cx), 3);
}

/// `v` opens a message's text in Normal: every motion and yank works there,
/// and nothing changes it.
#[gpui::test]
fn a_messages_text_is_read_with_the_motions(cx: &mut TestAppContext) {
    let (workspace, cx) = room(cx, VIM);
    fed(&workspace, cx, 3);
    cx.simulate_input("mine");
    let held = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| cx.read_from_clipboard().and_then(|item| item.text()))
    };
    let open = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let ws = workspace.read(cx);
            ws.text_dialogs.is_open(ws.layout.focused_panel().raw())
        })
    };
    press(cx, "escape escape shift-g v");
    assert!(open(cx));
    assert_eq!(shown(&workspace, cx).0, Some("Normal"));
    press(cx, "y w");
    assert_eq!(held(cx).as_deref(), Some("message "));
    press(cx, "w d d x p i z u . enter");
    assert!(!open(cx), "`enter` copies and closes");
    assert_eq!(held(cx).as_deref(), Some("message 3"));
    assert_eq!(draft(&workspace, cx), "mine");
    // `escape` drops a selection first, and `k` on the first line stays.
    press(cx, "v v e k");
    assert_eq!(shown(&workspace, cx).0, Some("Visual"));
    press(cx, "escape k");
    assert!(open(cx));
    press(cx, "0 v e enter");
    assert!(!open(cx));
    assert_eq!(held(cx).as_deref(), Some("message"));
    press(cx, "shift-v escape");
    assert!(!open(cx));
}

/// The status bar names the mode and the keys that lead on from it, and a
/// command that is not complete goes when the keyboard leaves the field.
#[gpui::test]
fn the_status_bar_names_the_mode(cx: &mut TestAppContext) {
    let (workspace, cx) = room(cx, VIM);
    let leads = |cx: &mut VisualTestContext| -> Vec<(String, Lead)> {
        cx.update(|window, cx| {
            let leads = workspace.read(cx).leads_now(window, cx);
            leads
                .into_iter()
                .map(|(k, lead)| (k.into(), lead))
                .collect()
        })
    };
    assert_eq!(shown(&workspace, cx).0, Some("Insert"));
    let on_insert = leads(cx);
    assert!(
        on_insert.contains(&("enter".into(), Lead::Send)),
        "{on_insert:?}"
    );
    assert!(
        on_insert.contains(&("escape".into(), Lead::Normal)),
        "{on_insert:?}"
    );
    cx.simulate_input("a b");
    press(cx, "escape 2 d");
    assert_eq!(shown(&workspace, cx), (Some("Normal"), "2d".to_owned()));
    let waiting = leads(cx);
    assert!(
        !waiting
            .iter()
            .any(|(key, _)| key == "enter" || key == "escape"),
        "either drops the command: {waiting:?}"
    );
    press(cx, "escape");
    let on_normal = leads(cx);
    assert!(
        on_normal.contains(&("enter".into(), Lead::Send)),
        "{on_normal:?}"
    );
    assert!(
        on_normal.contains(&("escape".into(), Lead::Messages)),
        "{on_normal:?}"
    );
    press(cx, "2 d");
    workspace.update_in(cx, |ws, window, cx| {
        let panel = ws.handle_for(ws.layout.focused_panel(), cx);
        window.focus(&panel, cx);
    });
    cx.run_until_parked();
    workspace.update_in(cx, Workspace::focus_composer_as_left);
    cx.run_until_parked();
    assert_eq!(shown(&workspace, cx), (Some("Normal"), String::new()));
    assert_eq!(draft(&workspace, cx), "a b");
}

/// Behind `:` the palette knows Vim's names, each before what only begins
/// with the same letters, and every other word finds what it did.
#[gpui::test]
fn the_palette_knows_vims_names(cx: &mut TestAppContext) {
    let (workspace, cx) = room(cx, VIM);
    press(cx, "escape");
    // A tab and a group more, or there are no others to close.
    let room = cx.update(|_, cx| workspace.read(cx).layout.focused_panel().raw());
    cx.dispatch_action(crate::actions::SplitRight);
    cx.dispatch_action(crate::actions::ActivatePanel { panel: room });
    cx.dispatch_action(crate::actions::NewTab);
    cx.dispatch_action(crate::actions::ActivatePanel { panel: room });
    cx.run_until_parked();
    press(cx, ":");
    let first = |cx: &mut VisualTestContext, typed: &str| {
        cx.dispatch_action(gpui_base::input::SelectAll);
        cx.update(|window, cx| {
            window.dispatch_action(Box::new(gpui_base::input::Backspace), cx);
        });
        cx.simulate_input(typed);
        cx.run_until_parked();
        let shown = cx.update(|_, cx| {
            let palette = workspace.read(cx).palette.clone();
            palette.expect("the palette is open").read(cx).shown_ids()
        });
        shown.first().cloned().unwrap_or_default()
    };
    let mut known = std::collections::BTreeSet::new();
    for (action, names) in crate::palette::catalogue::VIM_NAMES {
        assert!(names.iter().all(|name| known.insert(*name)), "{action}");
        // The shortest is the one most entries begin with or hold.
        let name = names[0];
        let item = format!("kyubi.palette.item.{action}");
        assert_eq!(first(cx, name), item, "{name}");
    }
    assert_eq!(first(cx, "quit k"), "kyubi.palette.item.app::Quit");
    assert_eq!(first(cx, "vs"), "kyubi.palette.item.tab_group::SplitRight");
    press(cx, "enter");
    let groups = cx.update(|_, cx| workspace.read(cx).layout.panels().len());
    assert!(groups > 2, "{groups}");
}

/// Without modal keys the composer is the ordinary field.
#[gpui::test]
fn without_modal_keys_there_are_no_modes(cx: &mut TestAppContext) {
    let (workspace, cx) = room(cx, Keymap::plain(KeymapPreset::Kyubi));
    cx.simulate_input("one");
    assert_eq!(vim(&workspace, cx), None);
    press(cx, "escape");
    assert!(!writing(&workspace, cx));
    assert_eq!(draft(&workspace, cx), "one");
}

/// `ctrl-w` leads the keys for windows in Normal, and `:` opens the palette.
#[gpui::test]
fn windows_and_the_palette_from_normal(cx: &mut TestAppContext) {
    let (workspace, cx) = room(cx, VIM);
    let groups =
        |cx: &mut VisualTestContext| cx.update(|_, cx| workspace.read(cx).layout.panels().len());
    press(cx, "escape :");
    assert!(cx.update(|_, cx| workspace.read(cx).palette.is_some()));
    press(cx, "escape");
    assert!(writing(&workspace, cx));
    assert_eq!(mode(&workspace, cx), "normal");
    let before = groups(cx);
    press(cx, "ctrl-w v");
    assert!(groups(cx) > before);
}
