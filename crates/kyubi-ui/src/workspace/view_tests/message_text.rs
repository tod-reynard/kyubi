// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of a message's text (D266): a web address in a message with
//! no formatting is a link like any other, an action reads with its
//! sender's name, a message of only emoji is drawn large, and a notice is
//! fainter than what people say (D492).

use std::sync::Arc;

use gpui::{
    Entity, MouseButton, MouseDownEvent, MouseUpEvent, PlatformInput, TestAppContext,
    VisualTestContext,
};
use kyubi_matrix::account::rows::{RowContent, RowSource, SentAs, TimelineRow, UserKey};

use super::super::Workspace;
use super::super::rich_rows::actions::OpenLink;

use super::rich::{draw, html_row, quiet, shown_with};
use crate::snapshot::ModelSnap;

/// A message of plain text, whose web addresses the row carries as
/// `kyubi-matrix` gives them.
fn plain_row(key: u64, body: &str, addressed: bool) -> TimelineRow {
    let mut row = html_row(key, body, "");
    let source = row.source.as_deref().cloned().expect("a source");
    row.source = Some(Arc::new(RowSource {
        html: None,
        addressed: addressed.then(|| Arc::from(body)),
        ..source
    }));
    row
}

/// The same, as an `m.emote` of `sender`.
fn action_row(key: u64, sender: &str, body: &str, addressed: bool) -> TimelineRow {
    let mut row = plain_row(key, body, addressed);
    sender.clone_into(&mut row.sender_name);
    row.content = RowContent::Message {
        body: body.to_owned(),
        sent_as: SentAs::Emote,
    };
    row
}

/// What the focused timeline's snapshot gives as row `key`'s text.
fn text(workspace: &Entity<Workspace>, cx: &mut VisualTestContext, key: u64) -> Option<String> {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        match ws.panel_model(ws.layout.focused_panel(), cx) {
            Some(ModelSnap::Timeline { rows, .. }) => {
                rows.into_iter().find(|r| r.key == key).and_then(|r| r.text)
            }
            _ => None,
        }
    })
}

/// The height row `key`'s text is drawn with.
fn height(cx: &mut VisualTestContext, panel: u64, key: u64) -> f32 {
    let selector: &'static str = format!("text-{panel}-{key}-0").leak();
    let bounds = cx.debug_bounds(selector).expect("the text is drawn");
    f32::from(bounds.size.height)
}

/// The address asks its question when it is opened, as a marked-up link
/// does, and the selected message's first is the one with no arguments.
#[gpui::test]
fn an_address_in_plain_text_opens_as_a_link(cx: &mut TestAppContext) {
    let body = "see  https://example.org/a, and http://example.org/b.";
    let rows = vec![plain_row(5, body, true)];
    let (workspace, cx, _) = shown_with(cx, quiet(), rows, 5);
    draw(cx);
    cx.run_until_parked();
    assert_eq!(text(&workspace, cx, 5).as_deref(), Some(body));
    for (link, href) in [(0, "https://example.org/a"), (1, "http://example.org/b")] {
        let found = workspace.read_with(cx, |ws, _| {
            ws.find_link(&OpenLink {
                link,
                ..OpenLink::default()
            })
        });
        assert_eq!(found.map(|(_, _, href)| href), Ok(href.to_owned()));
    }
    let third = workspace.read_with(cx, |ws, _| {
        ws.find_link(&OpenLink {
            link: 2,
            ..OpenLink::default()
        })
        .map(|(_, _, href)| href)
    });
    assert_eq!(third, Err("Refused: the message has no such link"));
}

/// An action says who acts, before its text is parsed and after it, and a
/// name that is a user ID stays out of the snapshot.
#[gpui::test]
fn an_action_reads_with_its_sender(cx: &mut TestAppContext) {
    let mut unnamed = action_row(6, "@mika:example.org", "waves", false);
    unnamed.sender = Some(UserKey(1));
    let rows = vec![
        action_row(4, "Mika", "waves", false),
        action_row(5, "Mika", "reads https://example.org/a", true),
        unnamed,
    ];
    let (workspace, cx, panel) = shown_with(cx, quiet(), rows, 5);
    draw(cx);
    let linked = Some("* Mika reads https://example.org/a");
    assert_eq!(text(&workspace, cx, 4).as_deref(), Some("* Mika waves"));
    assert_eq!(text(&workspace, cx, 5).as_deref(), linked);
    let before = height(cx, panel, 5);
    cx.run_until_parked();
    draw(cx);
    assert_eq!(text(&workspace, cx, 5).as_deref(), linked);
    assert!((height(cx, panel, 5) - before).abs() < 0.5);
    let unnamed = text(&workspace, cx, 6).expect("its text");
    assert!(!unnamed.contains('@'), "{unnamed}");
}

/// Emoji alone stand at twice the text's size, and the same emoji beside a
/// word, in an action or in a formatted body do not.
#[gpui::test]
fn only_emoji_are_drawn_large(cx: &mut TestAppContext) {
    let fox = "\u{1f98a}";
    let rows = vec![
        plain_row(1, fox, false),
        plain_row(2, &format!("a {fox}"), false),
        action_row(3, "Mika", fox, false),
        html_row(4, fox, &format!("<p>{fox}</p>")),
    ];
    let (_workspace, cx, panel) = shown_with(cx, quiet(), rows, 1);
    cx.run_until_parked();
    draw(cx);
    let text = height(cx, panel, 2);
    assert!(height(cx, panel, 1) > 1.5 * text);
    assert!((height(cx, panel, 3) - text).abs() < 0.5);
    assert!((height(cx, panel, 4) - text).abs() < 0.5);
}

/// A click whose press and release come before the next frame, as a tap on a
/// touchpad may send them, opens the link (B215); one that ends beside it
/// does not, and leaves nothing for the next.
#[gpui::test]
fn a_click_within_one_frame_opens_a_link(cx: &mut TestAppContext) {
    let rows = vec![plain_row(5, "https://example.org/a then words", true)];
    let (workspace, cx, panel) = shown_with(cx, quiet(), rows, 5);
    draw(cx);
    cx.run_until_parked();
    draw(cx);
    let selector: &'static str = format!("text-{panel}-5-0").leak();
    let bounds = cx.debug_bounds(selector).expect("the text is drawn");
    let on = gpui::point(bounds.left() + gpui::px(20.), bounds.center().y);
    let beside = gpui::point(bounds.right() - gpui::px(4.), bounds.center().y);
    let asks = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        cx.update(|_, cx| {
            let ws = workspace.read(cx);
            matches!(
                ws.panel_model(ws.layout.focused_panel(), cx),
                Some(ModelSnap::Timeline { link: Some(_), .. })
            )
        })
    };
    let click = |cx: &mut VisualTestContext, from, to| {
        cx.update(|window, cx| {
            let down = MouseDownEvent {
                position: from,
                button: MouseButton::Left,
                click_count: 1,
                ..MouseDownEvent::default()
            };
            window.dispatch_event(PlatformInput::MouseDown(down), cx);
            let up = MouseUpEvent {
                position: to,
                button: MouseButton::Left,
                click_count: 1,
                ..MouseUpEvent::default()
            };
            window.dispatch_event(PlatformInput::MouseUp(up), cx);
        });
    };
    click(cx, beside, beside);
    assert!(!asks(cx));
    click(cx, beside, on);
    assert!(!asks(cx));
    click(cx, on, on);
    assert!(asks(cx));
}

/// What programs send as a notice is drawn in the muted colour, formatted or
/// not, and what people say is not. The line under underlined text takes
/// the text's colour, and is what a test can see of it.
#[gpui::test]
fn a_notice_is_fainter_than_a_message(cx: &mut TestAppContext) {
    let html = "all <u>built</u>";
    let mut notice = html_row(4, "all built", html);
    notice.content = RowContent::Message {
        body: "all built".to_owned(),
        sent_as: SentAs::Notice,
    };
    let rows = vec![notice, html_row(5, "all built", html)];
    let (workspace, cx, panel) = shown_with(cx, quiet(), rows, 5);
    draw(cx);
    cx.run_until_parked();
    let (text, muted) = workspace.read_with(cx, |ws, _| (ws.tokens.text, ws.tokens.text_muted));
    for (key, colour) in [(4, muted), (5, text)] {
        let selector: &'static str = format!("text-{panel}-{key}-0").leak();
        let row = cx.debug_bounds(selector).expect("the text is drawn");
        let lines = cx.update(|window, _| {
            let scale = window.scale_factor();
            let row = row.scale(scale);
            let under = window.painted_underlines();
            let within = under.into_iter().filter(|u| row.intersects(&u.bounds));
            within.map(|u| u.color).collect::<Vec<_>>()
        });
        assert_eq!(lines, [colour], "message {key}");
    }
}
