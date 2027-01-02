// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of the message a reply answers, over the composer
//! (`answered.rs`, D1251), on the window and the fake account of the
//! drafts' tests.

use eyeball_im::VectorDiff;
use gpui::{Focusable as _, Modifiers, TestAppContext};
use kyubi_core::layout::{OpenKind, PanelId};
use kyubi_matrix::account::drafts::{Answers, Draft, StoredReply};
use kyubi_matrix::account::links::LinkedEvent;
use kyubi_matrix::account::rows::{QuoteShown, RowContent, RowKey, SentAs, TimelineRow};

use super::super::PanelKind;
use super::drafts::{ROOM, Window, push, quote};
use super::rich::html_row;
use super::{ANSWERED, feed, message_row};
use crate::accounts::composer;

fn says(key: u64, body: &str) -> TimelineRow {
    let content = RowContent::Message {
        body: body.to_owned(),
        sent_as: SentAs::Text,
    };
    TimelineRow {
        content,
        ..message_row(key, false)
    }
}

impl Window<'_> {
    /// What a screen reader hears of the reply over the composer, if the
    /// focused panel's draft is one.
    fn answers(&mut self) -> Option<String> {
        self.cx.run_until_parked();
        self.cx.update(|window, cx| window.draw(cx).clear(cx));
        let Some(tree) = self.cx.update(|window, _| window.debug_a11y_tree_json()) else {
            panic!("a frame is drawn");
        };
        let (_, rest) = tree.split_once(r#""label": "Replying to "#)?;
        Some(rest.split_once('"')?.0.to_owned())
    }

    fn selected(&mut self, panel: PanelId) -> Option<u64> {
        let workspace = &self.workspace;
        self.cx.update(|_, cx| {
            let ui = workspace.read(cx).timeline_ui.get(&panel.raw())?;
            ui.selected.map(|row| row.0)
        })
    }

    /// Puts `row` in the place of the one at `index`.
    fn becomes(&mut self, index: usize, value: TimelineRow) {
        let set = VectorDiff::Set { index, value };
        feed(&self.workspace, self.cx, vec![set]);
    }

    fn in_composer(&mut self, panel: PanelId) -> bool {
        let workspace = &self.workspace;
        self.cx.update(|window, cx| {
            let composer = workspace.read(cx).composers[&panel.raw()].clone();
            composer.read(cx).focus_handle(cx).is_focused(window)
        })
    }
}

/// Room 1 with `rows`, whose first the draft answers.
fn replying(cx: &mut TestAppContext, rows: Vec<TimelineRow>) -> (Window<'_>, PanelId) {
    let mut w = Window::new(cx);
    let panel = w.open(OpenKind::Target);
    w.answer(Some(Vec::new()));
    let first = rows.first().expect("a row").key.0;
    let rows = rows.into_iter().map(|value| VectorDiff::PushBack { value });
    feed(&w.workspace, w.cx, rows.collect());
    w.typed("yes");
    w.choose(first);
    (w, panel)
}

/// The composer says whom a reply goes to and what they said, on one line
/// whatever the message holds, and follows its edit and its deletion.
#[gpui::test]
fn a_composer_shows_the_message_it_answers(cx: &mut TestAppContext) {
    let (mut w, panel) = replying(cx, vec![says(5, "Shall we go?\n\nIt is late.")]);
    let said = |text: &str| Some(format!("Carol: {text}"));
    assert_eq!(w.answers(), said("Shall we go? It is late."));
    let words: &'static str =
        Box::leak(format!("composer-{}-reply-words", panel.raw()).into_boxed_str());
    let height = |w: &mut Window<'_>| w.cx.debug_bounds(words).expect("drawn").size.height;
    let one = height(&mut w);

    let html = "<p>Shall <b>we</b> go?</p><p>The code is <span data-mx-spoiler>7</span></p>";
    w.becomes(0, html_row(5, "Shall we go? The code is 7", html));
    let formatted = w.answers().expect("it is a reply");
    assert!(
        formatted.starts_with("Carol: Shall we go? The code is"),
        "{formatted}"
    );
    assert!(!formatted.contains('7'), "a spoiler stays covered");
    assert_eq!(height(&mut w), one, "formatted or not, it is one line");

    let mut gone = message_row(5, false);
    gone.content = RowContent::Other;
    w.becomes(0, gone);
    let deleted = "a message: This message was deleted";
    assert_eq!(w.answers().as_deref(), Some(deleted));

    w.cx.dispatch_action(composer::CancelReply);
    assert_eq!(w.answers(), None);
}

/// Somebody without a display name is not named to other programs (D92).
#[gpui::test]
fn no_user_id_leaves_the_process(cx: &mut TestAppContext) {
    let mut row = says(5, "Hello");
    row.sender = Some(kyubi_matrix::account::rows::UserKey(9));
    row.sender_name = "@carol:example.org".to_owned();
    let (mut w, _) = replying(cx, vec![row]);
    let said = w.answers().expect("it is a reply");
    assert!(
        said.ends_with(": Hello") && !said.contains("carol"),
        "{said}"
    );
}

/// A click on the lines and the key both lead to the message, and the
/// draft and the keyboard stay in the composer.
#[gpui::test]
fn the_lines_lead_to_the_message(cx: &mut TestAppContext) {
    let rows = (1..=60).map(|key| message_row(key, false)).collect();
    let (mut w, panel) = replying(cx, rows);
    let lines: &'static str =
        Box::leak(format!("composer-{}-reply-message", panel.raw()).into_boxed_str());
    for by_key in [false, true] {
        w.workspace.update(w.cx, |ws, _| {
            ws.timeline_ui.entry(panel.raw()).or_default().selected = Some(RowKey(60));
        });
        w.typed("!");
        if by_key {
            w.press(ANSWERED);
        } else {
            let drawn = w.cx.debug_bounds(lines).expect("the lines are drawn");
            w.cx.simulate_click(drawn.center(), Modifiers::default());
            w.cx.run_until_parked();
        }
        assert_eq!(w.selected(panel), Some(1), "by key: {by_key}");
        assert!(w.in_composer(panel), "by key: {by_key}");
        assert_eq!(w.reply_to(panel), Some(RowKey(1)));
    }
    assert_eq!(w.text(panel), "yes!!");
}

/// A message that is not loaded is found by the account and opens in a
/// panel of its own; one this account may not see leads nowhere.
#[gpui::test]
fn a_message_that_is_not_loaded_opens_beside(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    let panel = w.open(OpenKind::Target);
    let stored = Draft {
        text: "yes".into(),
        answers: StoredReply::of("$earlier:example.org").map(Answers::Stored),
        notify: true,
    };
    w.answer(Some(vec![(ROOM, stored)]));
    let offered = |w: &mut Window<'_>| {
        let workspace = &w.workspace;
        let idle = w.cx.update(|_, cx| workspace.read(cx).idle(cx));
        !idle.contains(&"composer::GoToReplied")
    };
    w.asked().found = Some(quote(QuoteShown::Refused, None));
    feed(&w.workspace, w.cx, push(&[3]));
    w.typed("!");
    assert!(!offered(&mut w));
    w.asked().found = Some(quote(QuoteShown::Own, None));
    feed(&w.workspace, w.cx, push(&[2]));
    assert_eq!(w.answers().as_deref(), Some("Dave: A message without text"));
    assert!(offered(&mut w));
    w.asked().located = Some(LinkedEvent::NotLoaded(7));
    w.press(ANSWERED);
    let opened = w.focused();
    assert_ne!(opened, panel, "a panel of its own");
    let workspace = &w.workspace;
    let kind = w.cx.update(|_, cx| workspace.read(cx).panel_kind(opened));
    assert!(matches!(kind, PanelKind::Event(0, ..)), "{kind:?}");
}
