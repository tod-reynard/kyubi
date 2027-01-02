// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of the poll dialog and the composer's button for it (D1050):
//! once with the keys alone and once with the mouse alone, and what closing,
//! dragging and the limits do. Which fields there are and where the keys go
//! is the core's, proved there (component 181); here it is that the dialog
//! draws and does what the core says.

use std::sync::{Arc, Mutex};

use gpui::{
    Entity, Focusable as _, Modifiers, MouseButton, Pixels, Point, TestAppContext,
    VisualTestContext,
};
use kyubi_core::egress::NetworkPolicy;
use kyubi_core::layout::OpenKind;
use kyubi_feature_api::ModuleId;
use kyubi_matrix::account::facts::ServerFactsData;
use kyubi_matrix::account::rows::RoomKey;

use super::Workspace;
use super::drag_tests::{open, press, run};
use super::guard_tests::two;
use super::open_by_mouse_tests::click_room;
use super::poll_dialog::PollDraftSnap;
use super::view_tests::{active, click};
use crate::accounts::composer;
use crate::actions::panel;

/// The test's stand-in for the polls module's `polls::Create`, which the
/// dialog dispatches by name; the module crate is not linked into
/// `kyubi-ui`'s tests.
#[derive(Clone, PartialEq, Debug, serde::Deserialize, schemars::JsonSchema, gpui::Action)]
#[expect(
    clippy::unsafe_derive_deserialize,
    reason = "the unsafe is in the impls gpui's Action derive generates; the arguments are plain values"
)]
#[action(namespace = polls)]
struct Create {
    question: String,
    answers: Vec<String>,
    undisclosed: bool,
    max_selections: u64,
}

type Created = Arc<Mutex<Vec<Create>>>;

/// A room in a timeline panel with polls offered and its composer in use,
/// and the polls it is asked to send.
fn room(cx: &mut TestAppContext) -> (Entity<Workspace>, u64, Created, &mut VisualTestContext) {
    let created = Created::default();
    let seen = Arc::clone(&created);
    cx.update(|cx| {
        cx.on_action(move |action: &Create, _| {
            if let Ok(mut all) = seen.lock() {
                all.push(action.clone());
            }
        });
    });
    let (workspace, _, cx) = two(cx);
    // A window tells its fields that they have the keys while it is active.
    cx.update(|window, _| window.activate_window());
    press(cx, "shift-enter");
    offer(&workspace, cx);
    cx.dispatch_action(crate::accounts::FocusComposer);
    cx.run_until_parked();
    let panel = cx.update(|_, cx| workspace.read(cx).layout.focused_panel().raw());
    (workspace, panel, created, cx)
}

/// Has the first account's server offer polls.
fn offer(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) {
    workspace.update(cx, |ws, cx| {
        ws.features.set_account_resolutions(
            0,
            ServerFactsData::none(NetworkPolicy::Direct),
            vec![(ModuleId::new("polls"), active())],
        );
        cx.notify();
    });
    cx.run_until_parked();
}

fn write(cx: &mut VisualTestContext, text: &str) {
    cx.simulate_input(text);
    cx.run_until_parked();
}

/// Opens the dialog and writes a question and `answers` in it with the
/// keys alone.
fn draft(cx: &mut VisualTestContext, answers: &[&str]) {
    press(cx, "secondary-l");
    write(cx, "Lunch?");
    for answer in answers {
        press(cx, "enter");
        write(cx, answer);
    }
}

fn snap(
    workspace: &Entity<Workspace>,
    panel: u64,
    cx: &mut VisualTestContext,
) -> Option<PollDraftSnap> {
    cx.update(|_, cx| workspace.read(cx).poll_draft_snap(panel, cx))
}

fn status(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<String> {
    cx.update(|_, cx| {
        let status = workspace.read(cx).status.as_deref();
        status.map(ToOwned::to_owned)
    })
}

/// The end of the ID of the element that a click could press.
fn drawn(cx: &mut VisualTestContext, end: &str) -> bool {
    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
        crate::a11y::Pressables::drawn(window, cx)
            .iter()
            .any(|d| d.id.ends_with(end))
    })
}

/// The middle of a part of the dialog of `panel` that no click presses.
fn part(cx: &mut VisualTestContext, panel: u64, name: &str) -> Point<Pixels> {
    let id = format!("kyubi.panel.timeline.{panel}.poll.{name}");
    cx.debug_bounds(Box::leak(id.into_boxed_str()))
        .expect("it is drawn")
        .center()
}

/// How wide the field or button is whose ID ends with `end`.
fn width(cx: &mut VisualTestContext, end: &str) -> Pixels {
    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
        crate::a11y::Pressables::drawn(window, cx)
            .iter()
            .find(|d| d.id.ends_with(end))
            .expect("it is drawn")
            .bounds
            .size
            .width
    })
}

/// Whether the composer of `panel` has the keys.
fn in_composer(workspace: &Entity<Workspace>, panel: u64, cx: &mut VisualTestContext) -> bool {
    cx.update(|window, cx| {
        let composer = &workspace.read(cx).composers[&panel];
        composer.read(cx).focus_handle(cx).is_focused(window)
    })
}

/// What was sent; the poll's question is always the same here.
fn sent(created: &Created) -> Vec<(Vec<String>, bool, u64)> {
    let created = created.lock().expect("no test panicked with it");
    created
        .iter()
        .map(|poll| {
            assert_eq!(poll.question, "Lunch?");
            (poll.answers.clone(), poll.undisclosed, poll.max_selections)
        })
        .collect()
}

fn texts(all: &[&str]) -> Vec<String> {
    all.iter().map(|text| (*text).to_owned()).collect()
}

/// D200, the keys alone: open, write, go through the fields, move an
/// answer, choose how many and that the results wait, and send.
#[gpui::test]
fn a_poll_is_written_with_the_keys_alone(cx: &mut TestAppContext) {
    let (workspace, panel, created, cx) = room(cx);
    draft(cx, &["Pizza", "Soup", "Cake"]);
    assert_eq!(
        snap(&workspace, panel, cx),
        Some(PollDraftSnap {
            question_chars: 6,
            answers: 3,
            undisclosed: false,
            max_selections: 1,
        })
    );
    // Cake goes up over Soup, and stays the field with the keys.
    press(cx, "alt-up");
    write(cx, "s");
    // Up to Pizza and the question, and down again.
    press(cx, "up up down");
    write(cx, "!");
    press(cx, "alt-m");
    assert_eq!(
        snap(&workspace, panel, cx).map(|s| s.max_selections),
        Some(3)
    );
    press(cx, "alt--");
    assert_eq!(
        snap(&workspace, panel, cx).map(|s| s.max_selections),
        Some(2)
    );
    press(cx, "alt-=");
    assert_eq!(
        snap(&workspace, panel, cx).map(|s| s.max_selections),
        Some(3)
    );
    press(cx, "alt-- alt-d secondary-enter");
    assert_eq!(
        sent(&created),
        [(texts(&["Pizza!", "Cakes", "Soup"]), true, 2)]
    );
    assert_eq!(snap(&workspace, panel, cx), None, "the dialog closed");
    assert!(in_composer(&workspace, panel, cx));
    // The next poll starts from nothing.
    press(cx, "secondary-l");
    assert_eq!(
        snap(&workspace, panel, cx).map(|s| s.question_chars),
        Some(0)
    );
}

/// D200, the mouse alone, but for the text: the composer's button, the
/// fields, the button that takes an answer out, the boxes and the buttons
/// beside them. What is chosen leaves the keys in the field.
#[gpui::test]
fn a_poll_is_written_with_the_mouse_alone(cx: &mut TestAppContext) {
    let (workspace, panel, created, cx) = room(cx);
    click(cx, ".poll");
    for field in [".poll.question", ".poll.answer_1", ".poll.answer_2"] {
        let wide = width(cx, field);
        assert!(wide > gpui::px(400.), "{field} is {wide} wide");
    }
    // Sending what is not whole yet leads to what is missing.
    click(cx, ".poll.send");
    assert_eq!(
        status(&workspace, cx).as_deref(),
        Some("Poll not sent: a poll needs a question")
    );
    write(cx, "Lunch?");
    click(cx, ".poll.send");
    assert_eq!(
        status(&workspace, cx).as_deref(),
        Some("Poll not sent: a poll needs 1 to 20 answers")
    );
    write(cx, "Pizza");
    for (field, answer) in [(2, "Soup"), (3, "Cake"), (4, "Rice")] {
        click(cx, &format!(".poll.answer_{field}"));
        write(cx, answer);
    }
    assert_eq!(sent(&created), []);
    click(cx, ".poll.remove_2");
    write(cx, "!");
    assert!(!drawn(cx, ".poll.fewer"), "one answer to choose");
    click(cx, ".poll.several");
    assert!(!drawn(cx, ".poll.more"), "already as many as there are");
    click(cx, ".poll.fewer");
    assert!(!drawn(cx, ".poll.fewer"), "never fewer than two");
    // A press on the dialog beside its controls leaves the keys where they
    // are, and brings them back from elsewhere.
    let beside = part(cx, panel, "count");
    cx.simulate_click(beside, Modifiers::default());
    write(cx, "?");
    cx.update(gpui::Window::blur);
    cx.simulate_click(beside, Modifiers::default());
    write(cx, "?");
    click(cx, ".poll.more");
    click(cx, ".poll.fewer");
    click(cx, ".poll.undisclosed");
    click(cx, ".poll.undisclosed");
    click(cx, ".poll.send");
    assert_eq!(
        sent(&created),
        [(texts(&["Pizza", "Cake", "Rice!??"]), false, 2)]
    );
    assert_eq!(snap(&workspace, panel, cx), None);
}

/// Closing keeps what was written, by `escape`, the key that opened it, the
/// cross or the composer's button; *Discard* does not. A dialog nothing was
/// written in leaves nothing behind.
#[gpui::test]
fn closing_keeps_the_draft_and_discard_does_not(cx: &mut TestAppContext) {
    let (workspace, panel, created, cx) = room(cx);
    let kept = |workspace: &Entity<Workspace>, cx: &mut VisualTestContext| {
        cx.update(|_, cx| workspace.read(cx).poll_dialogs.dialogs.len())
    };
    draft(cx, &["Pizza"]);
    for close in ["escape", "secondary-l"] {
        press(cx, close);
        assert_eq!(snap(&workspace, panel, cx), None, "{close}");
        assert!(in_composer(&workspace, panel, cx), "{close}");
        press(cx, "secondary-l");
        assert_eq!(snap(&workspace, panel, cx).map(|s| s.answers), Some(1));
    }
    for close in [".poll.close", ".timeline.2.poll"] {
        let close = close.replace(".2.", &format!(".{panel}."));
        click(cx, &close);
        assert_eq!(snap(&workspace, panel, cx), None, "{close}");
        click(cx, ".poll");
        assert_eq!(snap(&workspace, panel, cx).map(|s| s.answers), Some(1));
    }
    // The keys are back in the answer that was written last.
    write(cx, "!");
    assert_eq!(kept(&workspace, cx), 1);
    click(cx, ".poll.discard");
    assert_eq!(kept(&workspace, cx), 0);
    press(cx, "secondary-l");
    assert_eq!(
        snap(&workspace, panel, cx).map(|s| s.question_chars),
        Some(0)
    );
    click(cx, ".poll.cancel");
    assert_eq!(kept(&workspace, cx), 0, "nothing was written");
    assert_eq!(sent(&created), []);
}

/// A draft is its room's (D1051): closing its panel leaves it for the next
/// panel of the room, with the keys in the answer that had them, and no
/// other room or account gets it. It goes with its account.
#[gpui::test]
fn a_draft_waits_for_its_rooms_next_panel(cx: &mut TestAppContext) {
    let (workspace, panel, created, cx) = room(cx);
    let button = |workspace: &Entity<Workspace>, cx: &mut VisualTestContext, at| {
        cx.update(|_, cx| workspace.read(cx).poll_button(u64::MAX, at).0)
    };
    let waits = |workspace: &Entity<Workspace>, cx: &mut VisualTestContext| {
        cx.update(|_, cx| workspace.read(cx).poll_dialogs.waits_in(0, RoomKey(1)))
    };
    let reopen = |cx: &mut VisualTestContext| {
        workspace.update_in(cx, |ws, window, cx| {
            ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
        });
        cx.run_until_parked();
        cx.dispatch_action(crate::accounts::FocusComposer);
        cx.run_until_parked();
        cx.update(|_, cx| workspace.read(cx).layout.focused_panel().raw())
    };
    draft(cx, &["Pizza", "Soup"]);
    press(cx, "alt-d");
    run(cx, panel::Close { panel });
    assert!(waits(&workspace, cx));
    let own = (0, RoomKey(1));
    assert_eq!(button(&workspace, cx, own), "Go on with the poll");
    for other in [(0, RoomKey(2)), (1, RoomKey(1))] {
        assert_eq!(button(&workspace, cx, other), "Create a poll");
    }

    let next = reopen(cx);
    assert_ne!(next, panel);
    assert_eq!(snap(&workspace, next, cx), None, "it is not in the way");
    press(cx, "secondary-l");
    assert!(!waits(&workspace, cx));
    write(cx, "!");
    press(cx, "enter");
    write(cx, "Cake");
    assert!(drawn(cx, &format!(".{next}.poll.answer_3")));
    press(cx, "secondary-enter");
    assert_eq!(
        sent(&created),
        [(texts(&["Pizza", "Soup!", "Cake"]), true, 1)]
    );

    // A blank one leaves nothing, and an account takes its own along.
    press(cx, "secondary-l");
    run(cx, panel::Close { panel: next });
    assert!(!waits(&workspace, cx));
    let last = reopen(cx);
    draft(cx, &["Pizza"]);
    run(cx, panel::Close { panel: last });
    assert!(waits(&workspace, cx));
    workspace.update(cx, |ws, cx| ws.account_removed(0, cx));
    cx.run_until_parked();
    assert!(!waits(&workspace, cx));
}

/// A preview that shows another room leaves the draft with the room it was
/// begun in.
#[gpui::test]
fn a_draft_stays_with_its_room_when_the_preview_moves_on(cx: &mut TestAppContext) {
    let (workspace, _, cx) = two(cx);
    offer(&workspace, cx);
    click_room(cx, 0);
    let panel = cx.update(|_, cx| workspace.read(cx).layout.focused_panel().raw());
    press(cx, "secondary-l");
    // Choosing keeps no preview, writing does.
    press(cx, "alt-m");
    click_room(cx, 1);
    assert_eq!(open(&workspace, cx), [(2, true)], "the one preview");
    press(cx, "secondary-l");
    let several = |cx: &mut VisualTestContext, panel| {
        cx.update(|_, cx| {
            let dialogs = &workspace.read(cx).poll_dialogs.dialogs;
            dialogs
                .get(&panel)
                .map(super::poll_dialog::PollDraft::several)
        })
    };
    let other = cx.update(|_, cx| workspace.read(cx).layout.focused_panel().raw());
    assert_eq!(several(cx, other), Some(false), "a new one");
    click_room(cx, 0);
    press(cx, "secondary-l");
    let back = cx.update(|_, cx| workspace.read(cx).layout.focused_panel().raw());
    assert_eq!(several(cx, back), Some(true), "panel {panel}, then {back}");
}

/// An answer is taken out by `alt-x`, or by `backspace` once it is empty,
/// and the keys go to the one before it. In the question neither does
/// anything.
#[gpui::test]
fn the_keys_follow_an_answer_taken_out(cx: &mut TestAppContext) {
    let (workspace, panel, created, cx) = room(cx);
    draft(cx, &["Pizza", "Soup", "Cake"]);
    press(cx, "alt-x");
    write(cx, "s");
    press(cx, "enter backspace");
    write(cx, "!");
    press(cx, "up up backspace backspace");
    write(cx, "h?");
    assert_eq!(snap(&workspace, panel, cx).map(|s| s.answers), Some(2));
    press(cx, "secondary-enter");
    assert_eq!(sent(&created), [(texts(&["Pizza", "Soups!"]), false, 1)]);
}

/// Dragged by its handle, an answer goes where the pointer is, and the
/// others make room while it is dragged. The keys stay where they were.
#[gpui::test]
fn an_answer_is_dragged_to_another_place(cx: &mut TestAppContext) {
    let (_, panel, created, cx) = room(cx);
    draft(cx, &["Pizza", "Soup", "Cake"]);
    let handle =
        |cx: &mut VisualTestContext, n: usize| part(cx, panel, &format!("answer_{n}.move"));
    let (from, over, past) = (handle(cx, 3), handle(cx, 2), handle(cx, 1));
    let none = Modifiers::default();
    cx.simulate_mouse_down(from, MouseButton::Left, none);
    for to in [over, past] {
        cx.simulate_mouse_move(to, MouseButton::Left, none);
        cx.run_until_parked();
    }
    cx.simulate_mouse_up(past, MouseButton::Left, none);
    cx.run_until_parked();
    write(cx, "s");
    press(cx, "secondary-enter");
    assert_eq!(
        sent(&created),
        [(texts(&["Cakes", "Pizza", "Soup"]), false, 1)]
    );
}

/// After the twentieth answer there is no further field, and the dialog
/// says why.
#[gpui::test]
fn a_poll_takes_twenty_answers(cx: &mut TestAppContext) {
    let (workspace, panel, created, cx) = room(cx);
    draft(cx, &["A"; 19]);
    // The field after the one that has the keys is in sight, the first is
    // scrolled away.
    assert!(drawn(cx, ".poll.answer_20"));
    assert!(!drawn(cx, ".poll.answer_1"));
    // In a low window the list gives way, not the button under it.
    cx.simulate_resize(gpui::size(gpui::px(1200.), gpui::px(620.)));
    cx.run_until_parked();
    click(cx, ".poll.several");
    press(cx, "alt-m");
    assert!(drawn(cx, ".poll.send"));
    for step in ["up", "enter", "enter"] {
        press(cx, step);
    }
    assert!(drawn(cx, ".poll.answer_20"));
    write(cx, "B");
    press(cx, "enter");
    write(cx, "C");
    let fields = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        ws.poll_dialogs.dialogs[&panel].fields()
    });
    assert_eq!(fields, 20);
    assert_eq!(snap(&workspace, panel, cx).map(|s| s.answers), Some(20));
    press(cx, "secondary-enter");
    let sent = sent(&created);
    assert_eq!(sent[0].0.len(), 20);
    assert_eq!(sent[0].0[19], "BC");
}

/// The composer has the button only where polls are offered, and the action
/// says why it does nothing elsewhere.
#[gpui::test]
fn the_button_stands_where_polls_are_offered(cx: &mut TestAppContext) {
    let (workspace, _, cx) = two(cx);
    press(cx, "shift-enter");
    assert!(!drawn(cx, ".poll"));
    cx.dispatch_action(composer::TogglePoll);
    cx.run_until_parked();
    assert_eq!(
        status(&workspace, cx).as_deref(),
        Some("Refused: polls are off here")
    );
    offer(&workspace, cx);
    assert!(drawn(cx, ".poll"));
}

/// Writing a poll in a preview keeps it as a tab, as a draft of a message
/// does (D99); opening the dialog alone does not.
#[gpui::test]
fn writing_a_poll_keeps_a_preview(cx: &mut TestAppContext) {
    let (workspace, _, cx) = two(cx);
    offer(&workspace, cx);
    press(cx, "p");
    let preview = |workspace: &Entity<Workspace>, cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let ws = workspace.read(cx);
            ws.layout
                .panels()
                .into_iter()
                .find(|panel| ws.layout.is_preview(*panel))
        })
    };
    let panel = preview(&workspace, cx).expect("the room is a preview");
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_poll_dialog(panel.raw(), window, cx);
    });
    cx.run_until_parked();
    assert_eq!(preview(&workspace, cx), Some(panel));
    write(cx, "L");
    assert_eq!(preview(&workspace, cx), None);
}
