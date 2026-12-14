// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The Q108 prototype (docs/open-questions.md): one composer draft shared
//! between two panels' GPUI inputs, without losing IME state.
//!
//! One `TextareaState` cannot be drawn by two panels: it keeps one layout,
//! one set of bounds, one scroll offset and one IME anchor (gpui-base
//! 0.11.0, `InputBaseState`), so two elements of it overwrite each other's.
//! The prototype is therefore what ui-and-keyboard.md proposes: each panel
//! keeps its own `TextareaState`, and a draft both read is the shared
//! state. These tests drive the glue below through the platform's input
//! calls (`EntityInputHandler`, as an IME makes them) in GPUI's test window
//! and record what holds:
//!
//! - a composition stays in the input it is typed in: marked text emits no
//!   `InputEvent::Change`, so it never reaches the draft or the other input;
//! - committed text reaches the draft and the other input on every change;
//! - moving focus in the middle of a composition commits it first, when the
//!   glue does so on `Blur`;
//! - undo survives a round trip through the other panel that edited
//!   nothing, and is lost when the other panel edited the draft, because
//!   `set_value` clears the history;
//! - `set_value` on an input that is composing replaces the preedit and
//!   unmarks it, so a write into a composing input drops the composition:
//!   the glue must never write into one.
//!
//! GPUI sends `Focus` and `Blur` from a drawn frame of an active window, so
//! the test window is activated and each focus change here draws it. A headless test window has no platform IME: what
//! a real IME does when focus moves between two inputs, or after its
//! preedit was dropped (the Text Services Framework, `IBus`, macOS), is not
//! tested here.
//!
//! Nothing here is the app's draft model; the prototype lives in this test.

use std::ops::Range;

use gpui::{
    AppContext as _, Context, Entity, EntityInputHandler as _, IntoElement, ParentElement as _,
    Render, Styled as _, Subscription, TestAppContext, VisualTestContext, Window, div,
};
use gpui_base::input::{InputEvent, Textarea, TextareaState, Undo};

/// The shared draft and the two panels' inputs, with the glue between them.
struct Pair {
    /// The one draft both inputs show: committed text only.
    draft: String,
    inputs: [Entity<TextareaState>; 2],
    /// Whether `Blur` commits an open composition before focus moves on.
    commit_on_blur: bool,
    _subscriptions: Vec<Subscription>,
}

impl Pair {
    fn new(commit_on_blur: bool, window: &mut Window, cx: &mut Context<'_, Self>) -> Self {
        let inputs = [
            cx.new(|cx| TextareaState::new(window, cx)),
            cx.new(|cx| TextareaState::new(window, cx)),
        ];
        let mut subscriptions = Vec::new();
        for (index, input) in inputs.iter().enumerate() {
            subscriptions.push(cx.subscribe_in(
                input,
                window,
                move |this: &mut Self, state, event: &InputEvent, window, cx| {
                    this.on_input(index, state, event, window, cx);
                },
            ));
        }
        Self {
            draft: String::new(),
            inputs,
            commit_on_blur,
            _subscriptions: subscriptions,
        }
    }

    /// The glue: a change writes the committed text into the draft and into
    /// the other input; gaining focus loads the draft when it differs;
    /// losing focus commits an open composition, if `commit_on_blur`.
    fn on_input(
        &mut self,
        index: usize,
        state: &Entity<TextareaState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        match event {
            InputEvent::Change => {
                self.draft = state.read(cx).value().to_string();
                let other = self.inputs[1 - index].clone();
                let draft = self.draft.clone();
                other.update(cx, |other, cx| {
                    if other.value() != draft.as_str() {
                        other.set_value(draft, window, cx);
                    }
                });
            }
            InputEvent::Focus => {
                let draft = self.draft.clone();
                state.update(cx, |state, cx| {
                    if state.value() != draft.as_str() {
                        state.set_value(draft, window, cx);
                    }
                });
            }
            InputEvent::Blur if self.commit_on_blur => {
                state.update(cx, |state, cx| {
                    if state.marked_text_range(window, cx).is_some() {
                        state.unmark_text(window, cx);
                    }
                });
            }
            _ => {}
        }
    }
}

impl Render for Pair {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<'_, Self>) -> impl IntoElement {
        div()
            .size_full()
            .child(div().h_20().child(Textarea::new(&self.inputs[0])))
            .child(div().h_20().child(Textarea::new(&self.inputs[1])))
    }
}

fn pair(cx: &mut TestAppContext, commit_on_blur: bool) -> (Entity<Pair>, &mut VisualTestContext) {
    cx.update(gpui_component::init);
    let (pair, cx) = cx.add_window_view(|window, cx| Pair::new(commit_on_blur, window, cx));
    // Focus and blur reach an input only in an active window: an inactive
    // one reports empty focus paths. A test window is not active until the
    // test platform is told so, and telling it again changes nothing.
    cx.deactivate_window();
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    assert!(cx.update(|window, _| window.is_window_active()));
    (pair, cx)
}

fn input(pair: &Entity<Pair>, index: usize, cx: &mut VisualTestContext) -> Entity<TextareaState> {
    cx.update(|_, cx| pair.read(cx).inputs[index].clone())
}

fn focus(pair: &Entity<Pair>, index: usize, cx: &mut VisualTestContext) {
    let state = input(pair, index, cx);
    cx.update(|window, cx| state.update(cx, |state, cx| state.focus(window, cx)));
    // The frame that dispatches `Focus` and `Blur`.
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.run_until_parked();
}

/// Text committed as a keyboard or an IME commits it, at the caret.
fn commit(pair: &Entity<Pair>, index: usize, text: &str, cx: &mut VisualTestContext) {
    let state = input(pair, index, cx);
    cx.update(|window, cx| {
        state.update(cx, |state, cx| {
            state.replace_text_in_range(None, text, window, cx);
        });
    });
    cx.run_until_parked();
}

/// A preedit, as an IME marks it: replaces the marked range, or the
/// selection when nothing is marked.
fn mark(pair: &Entity<Pair>, index: usize, text: &str, cx: &mut VisualTestContext) {
    let state = input(pair, index, cx);
    cx.update(|window, cx| {
        state.update(cx, |state, cx| {
            state.replace_and_mark_text_in_range(None, text, None, window, cx);
        });
    });
    cx.run_until_parked();
}

fn value(pair: &Entity<Pair>, index: usize, cx: &mut VisualTestContext) -> String {
    let state = input(pair, index, cx);
    cx.update(|_, cx| state.read(cx).value().to_string())
}

fn marked(pair: &Entity<Pair>, index: usize, cx: &mut VisualTestContext) -> Option<Range<usize>> {
    let state = input(pair, index, cx);
    cx.update(|window, cx| state.update(cx, |state, cx| state.marked_text_range(window, cx)))
}

fn draft(pair: &Entity<Pair>, cx: &mut VisualTestContext) -> String {
    cx.update(|_, cx| pair.read(cx).draft.clone())
}

fn undo(cx: &mut VisualTestContext) {
    cx.dispatch_action(Undo);
    cx.run_until_parked();
}

#[gpui::test]
fn a_composition_stays_in_its_input_until_it_is_committed(cx: &mut TestAppContext) {
    let (pair, cx) = pair(cx, true);
    focus(&pair, 0, cx);
    commit(&pair, 0, "hi ", cx);
    assert_eq!(draft(&pair, cx), "hi ");
    assert_eq!(value(&pair, 1, cx), "hi ");

    // The preedit is in the first input's text, marked, and nowhere else.
    mark(&pair, 0, "ni", cx);
    assert_eq!(value(&pair, 0, cx), "hi ni");
    assert_eq!(marked(&pair, 0, cx), Some(3..5));
    assert_eq!(draft(&pair, cx), "hi ");
    assert_eq!(value(&pair, 1, cx), "hi ");
    assert_eq!(marked(&pair, 1, cx), None);

    // A longer preedit replaces the marked range; still not in the draft.
    mark(&pair, 0, "niho", cx);
    assert_eq!(marked(&pair, 0, cx), Some(3..7));
    assert_eq!(draft(&pair, cx), "hi ");

    // The commit replaces the marked range and reaches both.
    commit(&pair, 0, "\u{65e5}\u{672c}", cx);
    assert_eq!(marked(&pair, 0, cx), None);
    assert_eq!(draft(&pair, cx), "hi \u{65e5}\u{672c}");
    assert_eq!(value(&pair, 1, cx), "hi \u{65e5}\u{672c}");
}

#[gpui::test]
fn moving_focus_commits_an_open_composition_first(cx: &mut TestAppContext) {
    let (pair, cx) = pair(cx, true);
    focus(&pair, 0, cx);
    commit(&pair, 0, "hi ", cx);
    mark(&pair, 0, "ni", cx);

    focus(&pair, 1, cx);
    assert_eq!(marked(&pair, 0, cx), None);
    assert_eq!(draft(&pair, cx), "hi ni");
    assert_eq!(value(&pair, 1, cx), "hi ni");

    commit(&pair, 1, "!", cx);
    assert_eq!(
        value(&pair, 0, cx),
        "!hi ni",
        "a loaded input's caret is at 0"
    );
    assert_eq!(draft(&pair, cx), "!hi ni");
}

/// Without the commit on `Blur`, the preedit stays marked in the input that
/// lost focus, and the input that gained focus loads a draft without it.
#[gpui::test]
fn without_the_commit_on_blur_the_inputs_disagree(cx: &mut TestAppContext) {
    let (pair, cx) = pair(cx, false);
    focus(&pair, 0, cx);
    commit(&pair, 0, "hi ", cx);
    mark(&pair, 0, "ni", cx);

    focus(&pair, 1, cx);
    assert_eq!(marked(&pair, 0, cx), Some(3..5), "blur leaves the preedit");
    assert_eq!(value(&pair, 0, cx), "hi ni");
    assert_eq!(value(&pair, 1, cx), "hi ");
    assert_eq!(draft(&pair, cx), "hi ");
}

#[gpui::test]
fn set_value_on_a_composing_input_drops_its_composition(cx: &mut TestAppContext) {
    let (pair, cx) = pair(cx, false);
    focus(&pair, 0, cx);
    mark(&pair, 0, "ni", cx);
    assert_eq!(marked(&pair, 0, cx), Some(0..2));

    // What a mirror write from another window's input would do.
    let state = input(&pair, 0, cx);
    cx.update(|window, cx| {
        state.update(cx, |state, cx| state.set_value("elsewhere", window, cx));
    });
    cx.run_until_parked();
    assert_eq!(value(&pair, 0, cx), "elsewhere", "the preedit is gone");
    assert_eq!(marked(&pair, 0, cx), None, "and nothing is marked");
    assert_eq!(draft(&pair, cx), "", "set_value emits no change");
}

#[gpui::test]
fn undo_survives_a_round_trip_that_edits_nothing(cx: &mut TestAppContext) {
    let (pair, cx) = pair(cx, true);
    focus(&pair, 0, cx);
    commit(&pair, 0, "one", cx);
    focus(&pair, 1, cx);
    focus(&pair, 0, cx);
    undo(cx);
    assert_eq!(value(&pair, 0, cx), "");
    assert_eq!(value(&pair, 1, cx), "", "the undo reached the other input");
    assert_eq!(draft(&pair, cx), "");
}

#[gpui::test]
fn an_edit_in_the_other_input_clears_this_ones_undo(cx: &mut TestAppContext) {
    let (pair, cx) = pair(cx, true);
    focus(&pair, 0, cx);
    commit(&pair, 0, "one", cx);
    focus(&pair, 1, cx);
    commit(&pair, 1, "two ", cx);
    focus(&pair, 0, cx);
    assert_eq!(value(&pair, 0, cx), "two one");
    undo(cx);
    assert_eq!(
        value(&pair, 0, cx),
        "two one",
        "set_value cleared the history"
    );

    // The other input keeps its own history.
    focus(&pair, 1, cx);
    undo(cx);
    assert_eq!(value(&pair, 1, cx), "one");
    assert_eq!(value(&pair, 0, cx), "one");
}
