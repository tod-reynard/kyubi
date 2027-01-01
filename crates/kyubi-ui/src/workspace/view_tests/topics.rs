// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of a room's topic (`topic.rs`, D950): that the header's line
//! opens and closes the card by mouse and by key without taking the keys
//! from where they are, that a link and a spoiler of a topic act as a
//! message's in the card, the room info and the Manage view, and that the
//! topic's field starts from the Markdown that gives the topic again.

use gpui::{Entity, TestAppContext, VisualTestContext};
use kyubi_core::egress::NetworkPolicy;
use kyubi_core::layout::OpenKind;
use kyubi_matrix::account::moderation::ModerationEvent;
use kyubi_matrix::account::room_admin::RoomEvent;
use kyubi_matrix::account::room_info::{RoomDetails, RoomInfoEvent};
use kyubi_matrix::account::rows::RoomKey;
use kyubi_matrix::account::topic::Topic;
use serde_json::json;

use super::super::context_menu_tests::{bounds, click, drawn};
use super::super::topic::actions as topic;
use super::super::{PanelKind, Workspace};
use super::link_panel::Browsers;
use super::links::shown;
use super::rich::{draw, status};
use super::{moderation, search, vim_workspace};
use crate::a11y::Pressables;

const HREF: &str = "https://example.org/page";

/// The topic an event with `html` beside the plain text `typed` sets.
pub(super) fn formatted(typed: &str, html: &str) -> Topic {
    Topic::read(&json!({
        "topic": typed,
        "m.topic": { "m.text": [{ "mimetype": "text/html", "body": html }] },
    }))
    .expect("a topic")
}

/// A topic with a link, and a second line with a spoiler.
fn rich() -> Topic {
    formatted(
        "Tea and trains",
        &format!(
            "<strong>Tea</strong> and <a href=\"{HREF}\">trains</a><br>\
             The end: <span data-mx-spoiler>rain</span>"
        ),
    )
}

/// Hands the workspace what room 1 is, as the actor would.
pub(super) fn read(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    topic: Option<Topic>,
    may_set_topic: bool,
) {
    let details = RoomDetails {
        topic,
        may_set_topic,
        ..search::details()
    };
    workspace.update(cx, |ws, cx| {
        let event = RoomInfoEvent::Read {
            room: RoomKey(1),
            details: Some(Box::new(details)),
        };
        ws.room_info_event(0, event, cx);
    });
    cx.run_until_parked();
    draw(cx);
}

/// The same of what the Manage view shows, for an account with level `own`.
fn manage(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    topic: Option<Topic>,
    own: i64,
) {
    let mut admin = moderation::room(own);
    admin.topic = topic;
    workspace.update(cx, |ws, cx| {
        let event = RoomEvent {
            room: RoomKey(1),
            outcome: Ok(Box::new(admin)),
        };
        ws.manage_event(0, ModerationEvent::Room(event), cx);
    });
    cx.run_until_parked();
    draw(cx);
}

fn open(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext, u64) {
    shown(cx, "topic", Some((NetworkPolicy::Direct, false)), HREF)
}

/// Whether panel `p` shows the card, and whether the keys are in a composer.
fn state(workspace: &Entity<Workspace>, cx: &mut VisualTestContext, p: u64) -> (bool, bool) {
    cx.update(|window, cx| {
        let ws = workspace.read(cx);
        let writing = ws
            .composers
            .get(&p)
            .is_some_and(|c| gpui::Focusable::focus_handle(c, cx).is_focused(window));
        (ws.topics.is_open(p), writing)
    })
}

fn kind(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> PanelKind {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        ws.panel_kind(ws.layout.focused_panel())
    })
}

/// Whether the focused panel asks about a link.
fn asks(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> bool {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        ws.link_asking(ws.layout.focused_panel().raw())
    })
}

/// Whether the last frame drew a part to press whose ID ends with `end`.
fn has(cx: &mut VisualTestContext, end: &str) -> bool {
    draw(cx);
    cx.update(|window, cx| {
        let all = Pressables::drawn(window, cx);
        all.iter().any(|part| part.id.ends_with(end))
    })
}

/// A click on the header's line opens the card and another closes it, as
/// do the keys; `escape`, the card's button and a press elsewhere close it.
/// The keys stay in the composer, unless the press was on what is drawn.
#[gpui::test]
fn the_header_opens_the_topic_and_closes_it(cx: &mut TestAppContext) {
    let (workspace, cx, p) = open(cx);
    read(&workspace, cx, Some(rich()), false);
    cx.simulate_accessibility_activation();
    cx.dispatch_action(crate::accounts::FocusComposer);
    cx.run_until_parked();
    assert_eq!(state(&workspace, cx, p), (false, true));
    let line = |cx: &mut VisualTestContext| drawn(cx, "kyubi.panel.timeline.", ".topic");
    let at = line(cx);
    click(cx, at);
    assert_eq!(state(&workspace, cx, p), (true, true));
    assert!(!has(cx, ".topic_card.edit"), "who may not change it");
    let at = line(cx);
    click(cx, at);
    assert_eq!(state(&workspace, cx, p), (false, true));

    let at = line(cx);
    click(cx, at);
    cx.simulate_keystrokes("escape");
    assert_eq!(state(&workspace, cx, p), (false, true), "from the composer");

    let at = line(cx);
    click(cx, at);
    let at = drawn(cx, "kyubi.panel.timeline.", ".topic_card.close");
    click(cx, at);
    assert_eq!(state(&workspace, cx, p), (false, true));
    let at = line(cx);
    click(cx, at);
    let inside = bounds(cx, &format!("topic-text-{p}")).center();
    click(cx, inside);
    assert!(state(&workspace, cx, p).0, "a press in the card");
    cx.simulate_keystrokes("escape");
    assert!(!state(&workspace, cx, p).0);

    let at = line(cx);
    click(cx, at);
    let rows = bounds(cx, &format!("rows-{p}"));
    click(
        cx,
        rows.bottom_right() - gpui::point(gpui::px(60.), gpui::px(4.)),
    );
    assert!(!state(&workspace, cx, p).0, "a press elsewhere");
}

/// `space o d` and `escape` do the same from the messages.
#[gpui::test]
fn the_keys_open_the_topic_and_close_it(cx: &mut TestAppContext) {
    let (workspace, cx) = vim_workspace(cx, super::rich::quiet());
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    read(&workspace, cx, Some(rich()), false);
    let p = cx.update(|_, cx| workspace.read(cx).layout.focused_panel().raw());
    for open in [true, false, true] {
        cx.simulate_keystrokes("space o d");
        assert_eq!(state(&workspace, cx, p), (open, false));
    }
    cx.simulate_keystrokes("escape");
    assert_eq!(state(&workspace, cx, p), (false, false));
}

/// A long topic scrolls in its card, which leaves most of the panel free.
#[gpui::test]
fn a_long_topic_scrolls_in_its_card(cx: &mut TestAppContext) {
    let (workspace, cx, p) = open(cx);
    let long = "Tea and trains.\n".repeat(200);
    read(&workspace, cx, Topic::plain(&long), false);
    cx.dispatch_action(topic::ShowTopic);
    cx.run_until_parked();
    draw(cx);
    let card = bounds(cx, &format!("topic-card-{p}"));
    let window = cx.update(|window, _| window.viewport_size());
    assert!(card.size.height < window.height * 0.7, "{card:?}");
    let top = |cx: &mut VisualTestContext| bounds(cx, &format!("topic-text-{p}")).top();
    let before = top(cx);
    cx.simulate_keystrokes("pagedown");
    draw(cx);
    assert!(top(cx) < before);
    cx.simulate_keystrokes("pageup");
    draw(cx);
    assert_eq!(top(cx), before);
}

/// A room without a topic says so, and to whoever may set one the card
/// offers it.
#[gpui::test]
fn a_room_without_a_topic(cx: &mut TestAppContext) {
    let (workspace, cx, p) = open(cx);
    read(&workspace, cx, None, false);
    cx.dispatch_action(topic::ShowTopic);
    cx.run_until_parked();
    assert!(!state(&workspace, cx, p).0);
    assert_eq!(
        status(&workspace, cx).as_deref(),
        Some("This room has no topic")
    );
    read(&workspace, cx, None, true);
    cx.dispatch_action(topic::ShowTopic);
    cx.run_until_parked();
    assert!(state(&workspace, cx, p).0);
    assert!(has(cx, ".topic_card.edit"));
}

/// In each view that draws a topic, a spoiler is masked until it is
/// pressed and a link waits behind its question, for that panel alone.
#[gpui::test]
fn links_and_spoilers_act_wherever_a_topic_is_drawn(cx: &mut TestAppContext) {
    let (workspace, cx, _) = open(cx);
    read(&workspace, cx, Some(rich()), false);
    let revealed = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let ws = workspace.read(cx);
            let panel = ws.layout.focused_panel();
            ws.topics.revealed(panel.raw(), (0, RoomKey(1)))
        })
    };
    for view in ["timeline", "room_info", "manage"] {
        match view {
            "timeline" => cx.dispatch_action(topic::ShowTopic),
            "room_info" => cx.dispatch_action(crate::workspace::room_info_actions::Open),
            _ => {
                cx.dispatch_action(crate::workspace::manage_actions::Open);
                cx.run_until_parked();
                manage(&workspace, cx, Some(rich()), 0);
            }
        }
        cx.run_until_parked();
        draw(cx);
        let start = format!("kyubi.panel.{view}.");
        assert!(!revealed(cx), "{view}");
        let at = drawn(cx, &start, ".topic_text.spoiler.0.0");
        click(cx, at);
        assert!(revealed(cx), "{view}");
        assert!(!has(cx, ".spoiler.0.0"), "{view}: nothing is masked now");
        cx.dispatch_action(topic::ToggleSpoilers::default());
        cx.run_until_parked();
        assert!(!revealed(cx), "{view}");

        draw(cx);
        let at = drawn(cx, &start, ".topic_text.link.0");
        click(cx, at);
        assert!(asks(&workspace, cx), "{view}");
        assert_eq!(cx.opened_url(), None, "{view}");
        cx.simulate_keystrokes("escape");
        assert!(!asks(&workspace, cx), "{view}: `escape` drops the question");
    }
    // The answer opens it, as a message's.
    let at = drawn(cx, "kyubi.panel.manage.", ".topic_text.link.0");
    click(cx, at);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(cx.opened_url().as_deref(), Some(HREF));
}

/// A topic's link has the panel that asks which browser opens it, with its
/// keys, in the room info and the Manage view too (D900).
#[gpui::test]
fn a_topics_link_opens_in_the_browser_chosen(cx: &mut TestAppContext) {
    let (workspace, cx, _) = open(cx);
    let browsers = Browsers::found(cx, true);
    let opened = |cx: &mut VisualTestContext, view: &str| {
        draw(cx);
        let at = drawn(cx, &format!("kyubi.panel.{view}."), ".topic_text.link.0");
        click(cx, at);
        assert!(has(cx, "link.browser.2"), "{view}: the browsers");
        cx.simulate_keystrokes("2");
        cx.run_until_parked();
        assert!(!asks(&workspace, cx), "{view}");
        let [_, wolf, _] = browsers.opened();
        wolf
    };
    let once = (HREF.to_owned(), false);
    read(&workspace, cx, Some(rich()), false);
    cx.dispatch_action(topic::ShowTopic);
    assert_eq!(opened(cx, "timeline"), std::slice::from_ref(&once));
    cx.dispatch_action(crate::workspace::room_info_actions::Open);
    cx.run_until_parked();
    assert_eq!(opened(cx, "room_info").len(), 2);
    cx.dispatch_action(crate::workspace::manage_actions::Open);
    cx.run_until_parked();
    manage(&workspace, cx, Some(rich()), 0);
    assert_eq!(opened(cx, "manage"), vec![once; 3]);
}

/// A link a spoiler hides is opened by nothing until it is revealed (B38).
#[gpui::test]
fn a_hidden_link_waits_for_its_spoiler(cx: &mut TestAppContext) {
    let (workspace, cx, _) = open(cx);
    let html = format!("Look: <span data-mx-spoiler><a href=\"{HREF}\">here</a></span>");
    read(&workspace, cx, Some(formatted("Look", &html)), false);
    cx.dispatch_action(topic::ShowTopic);
    cx.run_until_parked();
    assert!(!has(cx, ".topic_text.link.0"));
    cx.dispatch_action(topic::OpenLink::default());
    cx.run_until_parked();
    assert_eq!(
        status(&workspace, cx).as_deref(),
        Some("Refused: a spoiler hides the link until it is revealed")
    );
    assert!(!asks(&workspace, cx));
}

/// The card leads to the topic's field, which has the keys once the room is
/// read and starts from the Markdown that gives the topic again.
#[gpui::test]
fn the_card_leads_to_the_topics_field(cx: &mut TestAppContext) {
    let (workspace, cx, _) = open(cx);
    read(&workspace, cx, Some(rich()), true);
    cx.dispatch_action(topic::ShowTopic);
    cx.run_until_parked();
    draw(cx);
    let at = drawn(cx, "kyubi.panel.timeline.", ".topic_card.edit");
    click(cx, at);
    assert_eq!(kind(&workspace, cx), PanelKind::Manage(0, RoomKey(1)));
    manage(&workspace, cx, Some(rich()), 100);
    let field = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let ws = workspace.read(cx);
            let state = ws.manage.panel(ws.layout.focused_panel().raw());
            let state = state.expect("the Manage view");
            (state.topic.read(cx).value().to_string(), state.topic_whole)
        })
    };
    let markdown = format!("**Tea** and [trains]({HREF})\nThe end: ||rain||");
    assert_eq!(field(cx), (markdown.clone(), true));
    cx.simulate_input("!");
    assert_ne!(field(cx).0, markdown, "the field has the keys");

    // What no Markdown writes is said before it is lost.
    let odd = formatted("Tea", "Tea, <span data-mx-color=\"#0000ff\">hot</span>");
    cx.dispatch_action(crate::workspace::manage_actions::Discard);
    cx.run_until_parked();
    manage(&workspace, cx, Some(odd), 100);
    let odd = field(cx);
    assert!(!odd.1, "{odd:?}");
}

/// A link pressed in the card takes the keys from the composer, as one in a
/// message does: `enter` answers its question and sends no draft. That holds
/// for the card of a panel without the focus, which the press brings forward.
#[gpui::test]
fn a_link_in_the_card_has_the_keys_for_its_question(cx: &mut TestAppContext) {
    let (workspace, cx, p) = open(cx);
    read(&workspace, cx, Some(rich()), false);
    cx.dispatch_action(crate::accounts::FocusComposer);
    cx.run_until_parked();
    cx.simulate_input("not yet");
    let draft = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let ws = workspace.read(cx);
            let composer = ws.composers.get(&p).expect("a composer");
            composer.read(cx).value().to_string()
        })
    };
    let press_link = |cx: &mut VisualTestContext| {
        draw(cx);
        let link = format!("kyubi.panel.timeline.{p}.topic_text.link.0");
        let at = drawn(cx, &link, "");
        click(cx, at);
    };
    let at = drawn(cx, "kyubi.panel.timeline.", ".topic");
    click(cx, at);
    assert_eq!(state(&workspace, cx, p), (true, true));
    press_link(cx);
    assert_eq!(state(&workspace, cx, p), (false, false));
    assert!(asks(&workspace, cx));
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(cx.opened_url().as_deref(), Some(HREF));
    assert_eq!(draft(cx), "not yet", "nothing was sent");

    // From another panel.
    cx.dispatch_action(topic::ShowTopic);
    cx.dispatch_action(crate::actions::SplitRight);
    cx.run_until_parked();
    let focused = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| workspace.read(cx).layout.focused_panel().raw())
    };
    assert_ne!(focused(cx), p);
    assert!(state(&workspace, cx, p).0, "the card stays open");
    press_link(cx);
    assert_eq!(focused(cx), p);
    assert!(asks(&workspace, cx));
}

/// Another topic is masked again, and the room list's plain text, which may
/// say what a spoiler hides, stands in for no topic.
#[gpui::test]
fn a_spoiler_is_shown_only_when_it_was_asked_for(cx: &mut TestAppContext) {
    let (workspace, cx, p) = open(cx);
    workspace.update(cx, |ws, _| {
        let model = ws.accounts.get_mut(0).expect("an account");
        for entry in &mut model.rooms {
            entry.topic = Some("The end: rain".into());
        }
    });
    let line = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let ws = workspace.read(cx);
            ws.topic_text(0, RoomKey(1)).map(str::to_owned)
        })
    };
    assert_eq!(line(cx), None, "not read yet");
    read(&workspace, cx, Some(rich()), false);
    assert!(line(cx).is_some_and(|line| !line.contains("end: rain")));

    cx.dispatch_action(topic::ShowTopic);
    cx.dispatch_action(topic::ToggleSpoilers::default());
    cx.run_until_parked();
    let revealed = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let topics = &workspace.read(cx).topics;
            topics.revealed(p, (0, RoomKey(1)))
        })
    };
    read(&workspace, cx, Some(rich()), false);
    assert!(revealed(cx), "the same topic");
    let other = formatted("Next", "Next: <span data-mx-spoiler>snow</span>");
    read(&workspace, cx, Some(other), false);
    assert!(!revealed(cx));
}

/// The keys go to the topic's field only for as long as the user waits for
/// it: a room read after they went elsewhere moves nothing later.
#[gpui::test]
fn the_field_takes_no_keys_once_the_user_went_elsewhere(cx: &mut TestAppContext) {
    let (workspace, cx, p) = open(cx);
    read(&workspace, cx, Some(rich()), true);
    cx.dispatch_action(topic::Edit);
    cx.run_until_parked();
    let managing = cx.update(|_, cx| workspace.read(cx).layout.focused_panel().raw());
    assert_ne!(managing, p);
    let go = |cx: &mut VisualTestContext, panel| {
        cx.dispatch_action(crate::actions::ActivatePanel { panel });
        cx.run_until_parked();
    };
    cx.dispatch_action(crate::actions::SplitRight);
    cx.run_until_parked();
    manage(&workspace, cx, Some(rich()), 100);
    go(cx, managing);
    manage(&workspace, cx, Some(formatted("Tea", "<b>Tea</b>")), 100);
    let writing = cx.update(|window, cx| {
        let ws = workspace.read(cx);
        let state = ws.manage.panel(managing).expect("the Manage view");
        gpui::Focusable::focus_handle(&state.topic, cx).is_focused(window)
    });
    assert!(!writing);
}
