// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of pasting formatted text into a composer (`rich_paste.rs`,
//! D1331), with the real keys: `ctrl-v` makes Markdown of it and
//! `ctrl-shift-v` pastes the plain text. What the Markdown of a piece of HTML
//! is `edit_source::pasted` tests.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{App, ClipboardItem, Entity, Focusable as _, TestAppContext, VisualTestContext};
use gpui_base::input;
use kyubi_matrix::account::rows::RowKey;
use kyubi_settings::groups::KeymapPreset;
use serde_json::json;

use super::super::Workspace;
use super::rich::html_row;
use super::source::{reset, status};
use super::wrong_account::{
    composer_of, copy_there, draft, open, paste_there, question, set, three_accounts, write_there,
};
use crate::accounts::{self, composer, paste};
use crate::clipboard::{self, Clipboard, ClipboardError, ClipboardGlobal, Copied, leave_formatted};

const MARKDOWN: &str = "writing.composer.markdown";

/// A list as a browser copies it.
const LIST: (&str, &str) = ("one\ntwo", "<ul><li>one</li><li><b>two</b></li></ul>");
/// A part of a line.
const WORD: (&str, &str) = ("bold", "<span style=\"font-weight: 700\">bold</span>");

/// Room 1 of the first account with its composer focused and empty, in a
/// room that sends Markdown.
fn writing(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext) {
    let (workspace, cx) = three_accounts(cx);
    cx.update(|_, cx| crate::keymap::bind_preset(cx, KeymapPreset::Kyubi));
    open(&workspace, cx, 0, (MARKDOWN, json!(true)));
    write_there(&workspace, cx);
    (workspace, cx)
}

fn leave(cx: &mut VisualTestContext, (text, html): (&str, &str)) {
    cx.update(|_, cx| leave_formatted(text, html, cx));
}

/// Has the composer hold `before` and `after` with the caret between.
fn type_around(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    before: &str,
    after: &str,
) {
    let composer = composer_of(workspace, cx);
    composer.update_in(cx, |state, window, cx| {
        state.set_value(after.to_owned(), window, cx);
        let handle = state.focus_handle(cx);
        window.focus(&handle, cx);
    });
    cx.dispatch_action(input::MoveToStart);
    composer.update_in(cx, |state, window, cx| {
        state.insert(before.to_owned(), window, cx);
    });
    cx.run_until_parked();
}

fn keys(workspace: &Entity<Workspace>, cx: &mut VisualTestContext, keys: &str) -> String {
    cx.simulate_keystrokes(keys);
    cx.run_until_parked();
    draft(workspace, cx)
}

/// `ctrl-v` puts Markdown in, in one step, and `ctrl-shift-v` the plain
/// text.
#[gpui::test]
fn formatted_text_is_pasted_as_markdown(cx: &mut TestAppContext) {
    let (workspace, cx) = writing(cx);
    leave(cx, LIST);
    assert_eq!(keys(&workspace, cx, "secondary-v"), "- one\n- **two**");
    assert_eq!(keys(&workspace, cx, "secondary-z"), "", "one step to undo");
    assert_eq!(keys(&workspace, cx, "secondary-shift-v"), "one\ntwo");
    type_around(&workspace, cx, "", "");
    assert_eq!(
        keys(&workspace, cx, "secondary-v"),
        "- one\n- **two**",
        "the next paste is not plain"
    );
}

/// A single line goes in where the caret is, blocks stand apart from the
/// text around them, and both take the place of what is selected.
#[gpui::test]
fn blocks_are_set_apart(cx: &mut TestAppContext) {
    let (workspace, cx) = writing(cx);
    type_around(&workspace, cx, "a ", " word");
    leave(cx, WORD);
    assert_eq!(keys(&workspace, cx, "secondary-v"), "a **bold** word");
    type_around(&workspace, cx, "above", "below");
    leave(cx, LIST);
    assert_eq!(
        keys(&workspace, cx, "secondary-v"),
        "above\n\n- one\n- **two**\n\nbelow"
    );
    type_around(&workspace, cx, "above\n", "\n\nbelow");
    assert_eq!(
        keys(&workspace, cx, "secondary-v"),
        "above\n\n- one\n- **two**\n\nbelow"
    );
    assert_eq!(
        keys(&workspace, cx, "secondary-a secondary-v"),
        "- one\n- **two**"
    );
}

/// Where Markdown would not be read, and where nothing is formatted, the
/// plain text goes in.
#[gpui::test]
fn elsewhere_the_plain_text_is_pasted(cx: &mut TestAppContext) {
    let (workspace, cx) = writing(cx);
    leave(cx, WORD);
    for (before, after, pasted) in [
        ("run `", "`", "run `bold`"),
        ("```\n", "\n```", "```\nbold\n```"),
        ("/me ", "", "/me bold"),
    ] {
        type_around(&workspace, cx, before, after);
        assert_eq!(keys(&workspace, cx, "secondary-v"), pasted);
    }
    type_around(&workspace, cx, "", "");
    leave(cx, ("2 * 3", "<span style=\"color: red\">2 * 3</span>"));
    assert_eq!(keys(&workspace, cx, "secondary-v"), "2 * 3");

    type_around(&workspace, cx, "", "");
    leave(cx, WORD);
    set(&workspace, cx, 0, (MARKDOWN, json!(false)));
    assert_eq!(
        keys(&workspace, cx, "secondary-v"),
        "bold",
        "Markdown is off"
    );
}

/// The HTML counts only for the text it was copied with.
#[gpui::test]
fn html_of_another_copy_is_not_pasted(cx: &mut TestAppContext) {
    let (workspace, cx) = writing(cx);
    leave(cx, WORD);
    cx.write_to_clipboard(ClipboardItem::new_string("newer".to_owned()));
    assert_eq!(keys(&workspace, cx, "secondary-v"), "newer");
}

/// `composer::PastePlain` from outside every field goes into the composer
/// of the room in view, and says so where there is nothing to paste.
#[gpui::test]
fn a_plain_paste_reaches_the_composer(cx: &mut TestAppContext) {
    let (workspace, cx) = writing(cx);
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    cx.dispatch_action(composer::PastePlain);
    cx.run_until_parked();
    assert_eq!(
        status(&workspace, cx).as_deref(),
        Some("Refused: the clipboard holds no text")
    );
    leave(cx, LIST);
    cx.dispatch_action(composer::PastePlain);
    cx.run_until_parked();
    assert_eq!(draft(&workspace, cx), "one\ntwo");
}

/// A message copied from the timeline comes back as the Markdown it was
/// written in, and its masked spoiler as no more than its stand-in.
#[gpui::test]
fn a_copied_message_keeps_its_formatting(cx: &mut TestAppContext) {
    let (workspace, cx) = writing(cx);
    let html = "<h2>Plan</h2><ul><li>water the <b>trees</b></li><li>then \
                <span data-mx-spoiler>rest</span></li></ul>";
    copy_row(&workspace, cx, html);
    paste_there(&workspace, cx);
    assert_eq!(
        draft(&workspace, cx),
        "## Plan\n\n- water the **trees**\n- then (spoiler)"
    );
}

/// Shows a message with `html`, parsed, and copies it.
fn copy_row(workspace: &Entity<Workspace>, cx: &mut VisualTestContext, html: &str) {
    super::super::rich_rows::forget_prepared();
    reset(workspace, cx, vec![html_row(5, "a bold word", html)]);
    for _ in 0..2 {
        super::rich::draw(cx);
        cx.run_until_parked();
    }
    workspace.update(cx, |ws, _| {
        let p = ws.layout.focused_panel().raw();
        ws.timeline_ui.entry(p).or_default().selected = Some(RowKey(5));
    });
    cx.dispatch_action(accounts::CopyText);
    cx.run_until_parked();
}

/// Some systems give a line end of two characters back as one: the copy is
/// still known as the account's (D351).
#[gpui::test]
fn a_copy_is_known_by_its_lines(cx: &mut TestAppContext) {
    let (workspace, cx) = writing(cx);
    cx.update(|_, cx| {
        let from = workspace.read(cx).origin(0);
        clipboard::copy("one\r\ntwo", from.as_ref(), cx).expect("copied");
    });
    cx.write_to_clipboard(ClipboardItem::new_string("one\ntwo".to_owned()));
    open(&workspace, cx, 2, (MARKDOWN, json!(true)));
    paste_there(&workspace, cx);
    assert!(question(&workspace, cx).is_some());
    assert_eq!(draft(&workspace, cx), "");
}

/// A copy made in a text field is the account's also where the clipboard
/// still gives the text before it, as on Wayland right after Kyubi's own
/// formatted copy (B1693).
#[gpui::test]
fn a_fields_copy_is_known_before_the_clipboard_tells(cx: &mut TestAppContext) {
    /// Gives `old` while there is one, and then what was copied.
    struct Late(Rc<RefCell<Option<String>>>);
    impl Clipboard for Late {
        fn copy(&self, text: &str, cx: &mut App) -> Result<Copied, ClipboardError> {
            cx.write_to_clipboard(ClipboardItem::new_string(text.to_owned()));
            Ok(Copied::Made)
        }

        fn text(&self, cx: &App) -> Option<String> {
            let old = self.0.borrow().clone();
            old.or_else(|| cx.read_from_clipboard()?.text())
        }
    }
    let (workspace, cx) = writing(cx);
    copy_row(&workspace, cx, "a <b>bold</b> word");
    let old = Rc::new(RefCell::new(Some("a bold word".to_owned())));
    cx.update(|_, cx| cx.set_global(ClipboardGlobal(Rc::new(Late(Rc::clone(&old))))));
    copy_there(&workspace, cx, "typed here");
    old.take();
    open(&workspace, cx, 2, (MARKDOWN, json!(true)));
    paste_there(&workspace, cx);
    assert!(question(&workspace, cx).is_some());
    assert_eq!(draft(&workspace, cx), "");
}

/// The formatting Kyubi keeps of a copy is not pasted once the same words
/// were copied from a text field.
#[gpui::test]
fn the_same_words_copied_from_a_field_are_plain(cx: &mut TestAppContext) {
    let (workspace, cx) = writing(cx);
    copy_row(&workspace, cx, "a <b>bold</b> word");
    copy_there(&workspace, cx, "a bold word");
    paste_there(&workspace, cx);
    assert_eq!(draft(&workspace, cx), "a bold word");
}

/// The question before text of another account's comes first (D351), goes by
/// the text that was copied, and a yes pastes as was asked: with the
/// formatting, or plain.
#[gpui::test]
fn a_formatted_copy_of_another_account_asks(cx: &mut TestAppContext) {
    for (plain, pasted) in [(false, "a **bold** word"), (true, "a bold word")] {
        let (workspace, cx) = writing(cx);
        copy_row(&workspace, cx, "a <b>bold</b> word");
        // One of another profile, which asks where nothing else is set.
        open(&workspace, cx, 2, (MARKDOWN, json!(true)));
        write_there(&workspace, cx);
        if plain {
            cx.dispatch_action(composer::PastePlain);
        } else {
            cx.dispatch_action(input::Paste);
        }
        cx.run_until_parked();
        assert!(question(&workspace, cx).is_some(), "plain: {plain}");
        assert_eq!(draft(&workspace, cx), "", "plain: {plain}");
        cx.dispatch_action(paste::Confirm);
        cx.run_until_parked();
        assert_eq!(draft(&workspace, cx), pasted);
    }
}
