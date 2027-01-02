// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The composer's key bindings over gpui-base 1.0.0's input, and what
//! GPUI (gpui 0.3.0) does with a pending sequence in a text input.
//!
//! Q44 (docs/open-questions.md) asks whether the composer's overrides of
//! `Input`'s `enter`, `escape`, `up` and `tab`, and parenthesized
//! predicates such as `(Composer && empty) > Input`, parse and work
//! without breaking IME composition or the input's own menus. Q109 asks
//! whether GPUI types the keystrokes of a pending sequence that matches
//! nothing into a focused text input. Both are answered here as far as
//! GPUI's test window can answer them: through the real keymap in a
//! whole workspace, and through bindings these tests make in a small
//! field of their own, since the default keymap binds no sequence in a
//! context that holds a text input (ui-and-keyboard.md, rule 3 of
//! Multi-stroke sequences).
//!
//! A test window has no platform IME. It dispatches every keystroke to
//! the bindings first (`Window::dispatch_keystroke`), so what a binding
//! does while text is marked is what GPUI does when the platform hands it
//! the key; whether the platform hands it the key while an IME composes
//! is the platform's code, read in Q44 and not tested here.
//!
//! The composer's own keys go through the core's answers: `enter` and
//! `secondary-enter` through `enter_step` (SL-12, SL-13), from a timeline
//! panel's composer and a thread panel's, and `escape` through
//! `escape_step` (SL-10). The last test is of the colours Markdown takes in
//! both composers (`composer_marks.rs`).

use std::sync::Arc;
use std::time::Duration;

use gpui::{
    AppContext as _, Context, Entity, EntityInputHandler as _, Focusable as _, FontWeight,
    InteractiveElement as _, IntoElement, KeyBinding, KeyBindingContextPredicate,
    ParentElement as _, Render, Styled as _, Subscription, TestAppContext, VisualTestContext,
    Window, div, px, size,
};
use gpui_base::input::{InputEvent, Textarea, TextareaState};
use kyubi_core::layout::OpenKind;
use kyubi_feature_api::registry::Modules;
use kyubi_matrix::account::actor::{AccountEvent, AccountHandle, AccountState};
use kyubi_matrix::account::room_settings::RoomSettingValues;
use kyubi_matrix::account::rows::RoomKey;

use kyubi_matrix::account::threads::ThreadKey;
use kyubi_matrix::storage::AcctId;

use super::super::Workspace;
use super::super::drafts::ReplyTo;
use super::{Bodies, Queuing, workspace};

/// The actions the tests bind to keys of their own, each of which the
/// field records by name.
mod probe {
    gpui::actions!(
        probe,
        [
            /// Bound to `up` in an empty composer.
            Up,
            /// Bound to `tab` in the composer.
            Tab,
            /// Bound to `enter` in the composer.
            Send,
            /// Bound to `escape` in the composer.
            Leave,
            /// Bound to a sequence.
            Sequence,
            /// Bound to the first keystroke of a sequence on its own.
            Alone,
        ]
    );
}

/// A field like the composer's: a `Composer` context, with `empty` while
/// the first input holds no text, around two gpui-base textareas, and the
/// names of the probe actions that reached it, in order.
struct Field {
    inputs: [Entity<TextareaState>; 2],
    heard: Vec<&'static str>,
    _changes: Vec<Subscription>,
}

impl Field {
    fn new(window: &mut Window, cx: &mut Context<'_, Self>) -> Self {
        let inputs = [
            cx.new(|cx| TextareaState::new(window, cx)),
            cx.new(|cx| TextareaState::new(window, cx)),
        ];
        // The context reads the first input's text, so a change draws the
        // field again.
        let changes = inputs
            .iter()
            .map(|input| {
                cx.subscribe(input, |_, _, event: &InputEvent, cx| {
                    if matches!(event, InputEvent::Change) {
                        cx.notify();
                    }
                })
            })
            .collect();
        Self {
            inputs,
            heard: Vec::new(),
            _changes: changes,
        }
    }
}

impl Render for Field {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let context = if self.inputs[0].read(cx).value().is_empty() {
            "Composer empty"
        } else {
            "Composer"
        };
        div()
            .size_full()
            .key_context(context)
            .on_action(cx.listener(|this, _: &probe::Up, _, _| this.heard.push("up")))
            .on_action(cx.listener(|this, _: &probe::Tab, _, _| this.heard.push("tab")))
            .on_action(cx.listener(|this, _: &probe::Send, _, _| this.heard.push("send")))
            .on_action(cx.listener(|this, _: &probe::Leave, _, _| this.heard.push("leave")))
            .on_action(cx.listener(|this, _: &probe::Sequence, _, _| this.heard.push("sequence")))
            .on_action(cx.listener(|this, _: &probe::Alone, _, _| this.heard.push("alone")))
            .child(div().h_20().child(Textarea::new(&self.inputs[0])))
            .child(div().h_20().child(Textarea::new(&self.inputs[1])))
    }
}

/// A field in a test window with gpui-component's bindings and then
/// `bindings`, as kyubi binds its own after them; its first input focused.
fn field(
    cx: &mut TestAppContext,
    bindings: Vec<KeyBinding>,
) -> (Entity<Field>, &mut VisualTestContext) {
    cx.update(|cx| {
        gpui_component::init(cx);
        cx.bind_keys(bindings);
    });
    let (field, cx) = cx.add_window_view(Field::new);
    focus(&field, cx, 0);
    (field, cx)
}

/// Focuses the field's input `which`.
fn focus(field: &Entity<Field>, cx: &mut VisualTestContext, which: usize) {
    field.update_in(cx, |field, window, cx| {
        let handle = field.inputs[which].read(cx).focus_handle(cx);
        window.focus(&handle, cx);
    });
    cx.run_until_parked();
}

/// The text of the field's input `which`.
fn text(field: &Entity<Field>, cx: &mut VisualTestContext, which: usize) -> String {
    cx.update(|_, cx| field.read(cx).inputs[which].read(cx).value().to_string())
}

/// Empties both inputs and forgets what the field heard.
fn clear(field: &Entity<Field>, cx: &mut VisualTestContext) {
    field.update_in(cx, |field, window, cx| {
        field.heard.clear();
        for input in &field.inputs {
            input.update(cx, |input, cx| input.set_value("", window, cx));
        }
    });
    cx.run_until_parked();
}

/// What the field heard, taken.
fn heard(field: &Entity<Field>, cx: &mut VisualTestContext) -> Vec<&'static str> {
    field.update(cx, |field, _| std::mem::take(&mut field.heard))
}

/// The marked range of the field's first input: an open composition.
fn marked(field: &Entity<Field>, cx: &mut VisualTestContext) -> Option<std::ops::Range<usize>> {
    field.update_in(cx, |field, window, cx| {
        field.inputs[0].update(cx, |input, cx| input.marked_text_range(window, cx))
    })
}

/// Opens a composition in the field's first input, as an IME does.
fn compose(field: &Entity<Field>, cx: &mut VisualTestContext, preedit: &str) {
    field.update_in(cx, |field, window, cx| {
        field.inputs[0].update(cx, |input, cx| {
            input.replace_and_mark_text_in_range(None, preedit, None, window, cx);
        });
    });
    cx.run_until_parked();
}

/// How many keystrokes GPUI holds as a pending sequence.
fn pending(cx: &mut VisualTestContext) -> usize {
    cx.update(|window, _| window.pending_input_keystrokes().map_or(0, <[_]>::len))
}

/// Q44: the predicate grammar takes the parenthesized form, and the
/// binding written with it matches only while the composer's context has
/// `empty`: in an empty field `up` runs the composer's action; with text
/// in it, gpui-base's own `up` moves the caret.
#[gpui::test]
fn q44_a_parenthesized_predicate_parses_and_matches_only_its_context(cx: &mut TestAppContext) {
    for predicate in [
        "(Composer && empty) > Input",
        "(Composer && completing) > Input",
        "Composer > Input",
    ] {
        assert!(
            KeyBindingContextPredicate::parse(predicate).is_ok(),
            "{predicate} parses"
        );
    }
    let (field, cx) = field(
        cx,
        vec![KeyBinding::new(
            "up",
            probe::Up,
            Some("(Composer && empty) > Input"),
        )],
    );
    cx.simulate_keystrokes("up");
    assert_eq!(heard(&field, cx), ["up"], "an empty composer takes `up`");

    cx.simulate_input("ab");
    cx.simulate_keystrokes("shift-enter");
    cx.simulate_input("c");
    assert_eq!(text(&field, cx, 0), "ab\nc");
    cx.simulate_keystrokes("up");
    cx.simulate_input("X");
    assert!(heard(&field, cx).is_empty(), "not without `empty`");
    assert_eq!(
        text(&field, cx, 0),
        "aXb\nc",
        "gpui-base's `up` moved the caret to the line above"
    );
}

/// Q44: kyubi's bindings under `Composer > Input`, bound after
/// gpui-component's, win over gpui-base's `Input` bindings of the same
/// keys at the same depth, and take their effect from the input: without
/// them `tab` indents and `enter` breaks the line; with them both run the
/// composer's actions and leave the text alone. `shift-enter`, which
/// kyubi does not bind, still breaks the line.
#[gpui::test]
fn q44_the_composers_bindings_win_over_the_inputs_own(cx: &mut TestAppContext) {
    let (field, cx) = field(cx, Vec::new());
    cx.simulate_input("a");
    cx.simulate_keystrokes("tab");
    let indented = text(&field, cx, 0);
    assert!(
        indented.len() > 1 && indented.starts_with('a'),
        "gpui-base's `tab` indents: {indented:?}"
    );
    clear(&field, cx);
    cx.simulate_input("a");
    cx.simulate_keystrokes("enter");
    assert_eq!(
        text(&field, cx, 0),
        "a\n",
        "gpui-base's `enter` breaks the line"
    );

    cx.update(|_, cx| {
        cx.bind_keys([
            KeyBinding::new("tab", probe::Tab, Some("Composer > Input")),
            KeyBinding::new("enter", probe::Send, Some("Composer > Input")),
            KeyBinding::new("escape", probe::Leave, Some("Composer > Input")),
        ]);
    });
    clear(&field, cx);
    cx.simulate_input("a");
    cx.simulate_keystrokes("tab enter escape");
    assert_eq!(heard(&field, cx), ["tab", "send", "leave"]);
    assert_eq!(text(&field, cx, 0), "a", "no indent and no newline");
    cx.simulate_keystrokes("shift-enter");
    assert_eq!(
        text(&field, cx, 0),
        "a\n",
        "`shift-enter` keeps gpui-base's"
    );
    assert_eq!(heard(&field, cx), [] as [&str; 0]);
}

/// Q44: GPUI matches a key's bindings without asking whether the input
/// composes. Handed `enter` or `escape` while text is marked, the
/// composer's binding runs, and the composition stays open with its
/// preedit in the text, where gpui-base's own `escape` ends it.
#[gpui::test]
fn q44_with_a_composition_open_the_binding_runs_and_leaves_it_marked(cx: &mut TestAppContext) {
    let (field, cx) = field(cx, Vec::new());
    compose(&field, cx, "か");
    assert!(marked(&field, cx).is_some(), "composing");
    cx.simulate_keystrokes("escape");
    assert_eq!(marked(&field, cx), None, "gpui-base's `escape` commits it");
    assert_eq!(text(&field, cx, 0), "か");

    cx.update(|_, cx| {
        cx.bind_keys([
            KeyBinding::new("enter", probe::Send, Some("Composer > Input")),
            KeyBinding::new("escape", probe::Leave, Some("Composer > Input")),
        ]);
    });
    clear(&field, cx);
    compose(&field, cx, "か");
    cx.simulate_keystrokes("enter escape");
    assert_eq!(heard(&field, cx), ["send", "leave"]);
    assert!(
        marked(&field, cx).is_some(),
        "the composition is still open"
    );
    assert_eq!(text(&field, cx, 0), "か", "the preedit is in the text");
}

/// Q44 through the real keymap and the real composer: in a timeline
/// panel's composer `enter` sends the draft as typed, with no newline
/// added, `shift-enter` breaks the line in it, and `escape` leaves the
/// composer.
#[gpui::test]
fn q44_the_composer_sends_on_enter_and_breaks_the_line_on_shift_enter(cx: &mut TestAppContext) {
    let bodies = Bodies::default();
    let handle: Arc<dyn AccountHandle> = Arc::new(Queuing {
        acct: AcctId::new_random(),
        bodies: Arc::clone(&bodies),
    });
    let (workspace, cx) = workspace(cx, handle);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    // The panel's composer is made when the panel is first drawn.
    workspace.update_in(cx, Workspace::focus_composer);
    cx.run_until_parked();
    assert!(composer_focused(&workspace, cx), "the composer has focus");

    cx.simulate_input("hello");
    cx.simulate_keystrokes("shift-enter");
    cx.simulate_input("world");
    assert_eq!(composer_text(&workspace, cx), "hello\nworld");
    cx.simulate_keystrokes("enter");
    let sent = bodies.lock().map_or_else(|_| Vec::new(), |b| b.clone());
    assert_eq!(sent, [("hello\nworld".to_owned(), None)], "sent as typed");
    assert_eq!(composer_text(&workspace, cx), "", "the queued draft clears");

    cx.simulate_keystrokes("escape");
    assert!(!composer_focused(&workspace, cx), "`escape` left it");
}

/// `enter` and `secondary-enter` each send from a timeline panel's
/// composer and from a thread panel's, through `composer::Send` and the
/// core's `enter_step` with no completion menu, under which both keys send
/// (SL-13); `composer::Send` with no arguments, as `kyubi-ctl do` sends
/// it, is `enter`.
#[gpui::test]
fn enter_and_secondary_enter_send_from_either_composer(cx: &mut TestAppContext) {
    use kyubi_matrix::account::threads::ThreadKey;

    let bodies = Bodies::default();
    let handle: Arc<dyn AccountHandle> = Arc::new(Queuing {
        acct: AcctId::new_random(),
        bodies: Arc::clone(&bodies),
    });
    let (workspace, cx) = workspace(cx, handle);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    workspace.update_in(cx, Workspace::focus_composer);
    cx.run_until_parked();
    let sent = || {
        bodies
            .lock()
            .map_or_else(|_| Vec::new(), |mut b| b.drain(..).collect::<Vec<_>>())
    };

    cx.simulate_input("one");
    cx.simulate_keystrokes("enter");
    cx.simulate_input("two");
    cx.simulate_keystrokes("secondary-enter");
    cx.simulate_input("three");
    // Built by name with no arguments, as `kyubi-ctl do` has the
    // automation server build it.
    let argless = cx
        .update(|_, cx| cx.build_action("composer::Send", None))
        .expect("composer::Send builds with no arguments");
    assert!(
        argless.partial_eq(&crate::accounts::composer::Send::default()),
        "and is `enter`"
    );
    cx.update(|window, cx| window.dispatch_action(argless, cx));
    cx.run_until_parked();
    assert_eq!(
        sent(),
        [
            ("one".to_owned(), None),
            ("two".to_owned(), None),
            ("three".to_owned(), None)
        ],
        "the timeline panel's composer"
    );

    let timeline = cx.update(|_, cx| workspace.read(cx).layout.focused_panel());
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_thread(timeline, 0, RoomKey(1), ThreadKey(7), window, cx);
    });
    cx.run_until_parked();
    workspace.update_in(cx, |ws, window, cx| {
        let panel = ws.layout.focused_panel();
        let composer = ws.thread_composer(panel).expect("a thread composer");
        let handle = composer.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
    });
    cx.run_until_parked();
    assert!(composer_focused(&workspace, cx), "the thread composer");
    cx.simulate_input("four");
    cx.simulate_keystrokes("enter");
    cx.simulate_input("five");
    cx.simulate_keystrokes("secondary-enter");
    assert_eq!(
        sent(),
        [
            ("four".to_owned(), Some(ThreadKey(7))),
            ("five".to_owned(), Some(ThreadKey(7)))
        ],
        "the thread panel's composer"
    );
    assert_eq!(composer_text(&workspace, cx), "");
}

/// `escape` in a timeline panel's composer does the one step the core's
/// `escape_step` answers (SL-10), with no completion menu and no edit
/// mode, since the composer has neither: with a reply target the first
/// press clears it and keeps focus in the composer, with the draft as it
/// was; the next leaves the composer for the panel.
#[gpui::test]
fn escape_clears_the_reply_target_first_and_then_leaves(cx: &mut TestAppContext) {
    use kyubi_matrix::account::send_as::Target;

    let acct = AcctId::new_random();
    let handle: Arc<dyn AccountHandle> = Arc::new(Queuing {
        acct,
        bodies: Bodies::default(),
    });
    let (workspace, cx) = workspace(cx, handle);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    workspace.update_in(cx, Workspace::focus_composer);
    cx.run_until_parked();
    let panel = cx.update(|_, cx| workspace.read(cx).layout.focused_panel().raw());
    workspace.update(cx, |ws, _| {
        ws.timeline_ui.entry(panel).or_default().reply_to = Some(ReplyTo::of(
            5,
            Target {
                acct,
                room: RoomKey(1),
            },
        ));
    });
    let reply_to = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            workspace
                .read(cx)
                .timeline_ui
                .get(&panel)
                .and_then(|u| u.reply_to)
                .map(|reply| reply.row)
        })
    };
    cx.simulate_input("draft");

    cx.simulate_keystrokes("escape");
    assert_eq!(
        reply_to(cx),
        None,
        "the first press clears the reply target"
    );
    assert!(
        composer_focused(&workspace, cx),
        "and stays in the composer"
    );
    assert_eq!(composer_text(&workspace, cx), "draft");

    cx.simulate_keystrokes("escape");
    assert!(!composer_focused(&workspace, cx), "the second leaves it");
    assert_eq!(
        cx.update(|_, cx| workspace.read(cx).layout.focused_panel().raw()),
        panel,
        "for its own panel"
    );
    assert_eq!(composer_text(&workspace, cx), "draft", "keeping the draft");
}

/// The focused panel's composer: a thread panel's, or a timeline panel's.
fn composer(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Entity<TextareaState> {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        let panel = ws.layout.focused_panel();
        ws.thread_composer(panel)
            .or_else(|| ws.composers.get(&panel.raw()).cloned())
            .expect("a composer")
    })
}

/// The text in the focused panel's composer.
fn composer_text(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> String {
    let composer = composer(workspace, cx);
    cx.update(|_, cx| composer.read(cx).value().to_string())
}

/// Whether the focused panel's composer has focus.
pub(super) fn composer_focused(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> bool {
    let composer = composer(workspace, cx);
    cx.update(|window, cx| composer.read(cx).focus_handle(cx).is_focused(window))
}

/// Q109: a printable keystroke that starts a sequence bound in a context
/// holding a text input is held, not typed, until the sequence is decided.
/// A keystroke that ends no sequence, or GPUI's one-second timeout, then
/// types the held keystroke into the input before the next one; a
/// keystroke the sequence ends with runs the binding and types nothing.
#[gpui::test]
fn q109_an_unmatched_sequence_is_typed_into_the_input(cx: &mut TestAppContext) {
    let (field, cx) = field(
        cx,
        vec![KeyBinding::new(
            "j k",
            probe::Sequence,
            Some("Composer > Input"),
        )],
    );
    cx.simulate_keystrokes("j");
    assert_eq!(pending(cx), 1, "`j` waits");
    assert_eq!(text(&field, cx, 0), "", "and is not typed while it waits");
    cx.simulate_keystrokes("x");
    assert_eq!(pending(cx), 0);
    assert_eq!(text(&field, cx, 0), "jx", "both typed, in order");
    assert_eq!(heard(&field, cx), [] as [&str; 0]);

    clear(&field, cx);
    cx.simulate_keystrokes("j");
    cx.executor().advance_clock(Duration::from_millis(900));
    cx.run_until_parked();
    assert_eq!(text(&field, cx, 0), "", "still waiting before the second");
    cx.executor().advance_clock(Duration::from_millis(200));
    cx.run_until_parked();
    assert_eq!(pending(cx), 0);
    assert_eq!(text(&field, cx, 0), "j", "the timeout types it");

    clear(&field, cx);
    cx.simulate_keystrokes("j k");
    assert_eq!(heard(&field, cx), ["sequence"]);
    assert_eq!(text(&field, cx, 0), "", "a matched sequence types nothing");
}

/// Q109: a held keystroke that is bound on its own is not typed when the
/// sequence fails: its own binding runs instead, and the keystroke that
/// ended the sequence is typed after it. A chord with no character, such
/// as `ctrl-w`, types nothing when it is given back.
#[gpui::test]
fn q109_a_held_keystroke_runs_its_own_binding_and_a_chord_types_nothing(cx: &mut TestAppContext) {
    let (field, cx) = field(
        cx,
        vec![
            KeyBinding::new("g", probe::Alone, Some("Composer > Input")),
            KeyBinding::new("g g", probe::Sequence, Some("Composer > Input")),
            KeyBinding::new("ctrl-w q", probe::Sequence, Some("Composer > Input")),
        ],
    );
    cx.simulate_keystrokes("g x");
    assert_eq!(heard(&field, cx), ["alone"], "`g` runs its own binding");
    assert_eq!(text(&field, cx, 0), "x", "and is not typed");

    clear(&field, cx);
    cx.simulate_keystrokes("ctrl-w");
    assert_eq!(pending(cx), 1, "`ctrl-w` waits");
    cx.simulate_keystrokes("x");
    assert_eq!(heard(&field, cx), [] as [&str; 0]);
    assert_eq!(text(&field, cx, 0), "x", "nothing typed for `ctrl-w`");
}

/// Q109: a held keystroke belongs to the focus it was typed in. Once focus
/// moves, the next keystroke drops it, and so does the timeout: it is
/// typed into neither input.
#[gpui::test]
fn q109_a_held_keystroke_is_dropped_when_focus_moves(cx: &mut TestAppContext) {
    let (field, cx) = field(
        cx,
        vec![KeyBinding::new(
            "j k",
            probe::Sequence,
            Some("Composer > Input"),
        )],
    );
    cx.simulate_keystrokes("j");
    assert_eq!(pending(cx), 1);
    focus(&field, cx, 1);
    cx.simulate_keystrokes("x");
    assert_eq!(text(&field, cx, 0), "", "nothing reaches the first input");
    assert_eq!(
        text(&field, cx, 1),
        "x",
        "only the new keystroke reaches the second"
    );

    clear(&field, cx);
    focus(&field, cx, 0);
    cx.simulate_keystrokes("j");
    focus(&field, cx, 1);
    cx.executor().advance_clock(Duration::from_secs(2));
    cx.run_until_parked();
    assert_eq!(text(&field, cx, 0), "", "the timeout types it nowhere");
    assert_eq!(text(&field, cx, 1), "");
}

/// The focused composer's coloured stretches: the text of each, and whether
/// it is bold, has a text colour and has a background.
fn colours(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<(String, [bool; 3])> {
    let composer = composer(workspace, cx);
    cx.update(|_, cx| {
        let state = composer.read(cx);
        let text = state.value();
        state
            .decorations()
            .iter()
            .map(|d| {
                (
                    text.get(d.range.clone())
                        .expect("whole characters")
                        .to_owned(),
                    [
                        d.style.font_weight == Some(FontWeight::BOLD),
                        d.style.color.is_some(),
                        d.style.background_color.is_some(),
                    ],
                )
            })
            .collect()
    })
}

/// Both composers colour Markdown as it is typed (D180), once the room's
/// `writing.composer.markdown` is known to be on; a slash command, which is never
/// sent, takes no colours, and an escaped one's stretches stand where they
/// are typed. Turning the setting off takes the colours away, but not a
/// link's (D269).
#[gpui::test]
fn markdown_is_coloured_as_it_is_typed(cx: &mut TestAppContext) {
    cx.update(|cx| crate::features::install(Modules::collect(), cx));
    let handle: Arc<dyn AccountHandle> = Arc::new(Queuing {
        acct: AcctId::new_random(),
        bodies: Bodies::default(),
    });
    let (workspace, cx) = workspace(cx, handle);
    let markdown = |cx: &mut VisualTestContext, on: bool| {
        workspace.update_in(cx, |ws, _, cx| {
            let handle = Arc::clone(&ws.accounts.first().expect("the account").handle);
            let values = || {
                RoomSettingValues(vec![(
                    "writing.composer.markdown".to_owned(),
                    Some(on.into()),
                )])
            };
            let event = AccountEvent::RoomSettings {
                room: RoomKey(1),
                values: values(),
                in_thread: values(),
            };
            let syncing = AccountState::Syncing;
            ws.features
                .before_event(0, "acct-test", &handle, syncing, &event, cx);
            cx.notify();
        });
        cx.run_until_parked();
    };
    let set = |cx: &mut VisualTestContext, text: &'static str| {
        let composer = composer(&workspace, cx);
        composer.update_in(cx, |state, window, cx| state.set_value(text, window, cx));
        cx.run_until_parked();
    };
    let bold = |text: &str| {
        vec![
            (text.to_owned(), [true, false, false]),
            ("**".to_owned(), [false, true, false]),
            ("**".to_owned(), [false, true, false]),
        ]
    };
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();

    set(cx, "a **b** ||c||");
    assert_eq!(colours(&workspace, cx), [], "the setting is not known yet");
    markdown(cx, true);
    let shown = colours(&workspace, cx);
    assert!(
        shown.contains(&("**b**".to_owned(), [true, false, false])),
        "{shown:?}"
    );
    assert!(
        shown.contains(&("||c||".to_owned(), [false, false, true])),
        "{shown:?}"
    );
    set(cx, "/me **b**");
    assert_eq!(colours(&workspace, cx), [], "a command is not sent");
    set(cx, "//me **b**");
    assert_eq!(colours(&workspace, cx), bold("**b**"));
    set(cx, "plain");
    assert_eq!(colours(&workspace, cx), []);

    let timeline = cx.update(|_, cx| workspace.read(cx).layout.focused_panel());
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_thread(timeline, 0, RoomKey(1), ThreadKey(7), window, cx);
    });
    cx.run_until_parked();
    set(cx, "**b**");
    assert_eq!(
        colours(&workspace, cx),
        bold("**b**"),
        "a thread's composer"
    );
    markdown(cx, false);
    assert_eq!(colours(&workspace, cx), [], "off");
    assert_eq!(composer_text(&workspace, cx), "**b**");
    set(cx, "**b** #garden:example.org");
    let link = ("#garden:example.org".to_owned(), [false, true, false]);
    assert_eq!(colours(&workspace, cx), [link], "a link without Markdown");
}

/// A composer is as tall as its draft, up to ten lines, and one line tall
/// again once the draft is gone.
#[gpui::test]
fn a_composer_grows_with_its_draft(cx: &mut TestAppContext) {
    let handle: Arc<dyn AccountHandle> = Arc::new(Queuing {
        acct: AcctId::new_random(),
        bodies: Bodies::default(),
    });
    let (workspace, cx) = workspace(cx, handle);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    let panel = cx.update(|_, cx| workspace.read(cx).layout.focused_panel());
    let selector: &'static str = format!("composer-input-{}", panel.raw()).leak();
    let height = |cx: &mut VisualTestContext, lines: usize| {
        let draft = vec!["x"; lines].join("\n");
        let composer = composer(&workspace, cx);
        composer.update_in(cx, |state, window, cx| state.set_value(draft, window, cx));
        cx.run_until_parked();
        cx.debug_bounds(selector).expect("the composer").size.height
    };
    let one = height(cx, 1);
    let four = height(cx, 4);
    assert!(four > one * 3., "{one:?} {four:?}");
    let ten = height(cx, 10);
    assert!(ten > four, "{four:?} {ten:?}");
    assert_eq!(height(cx, 30), ten, "it scrolls past ten lines");
    assert_eq!(height(cx, 1), one);
}

/// In a panel too narrow for the field and its buttons side by side, the
/// buttons stand under the field, which keeps a width to type in, and
/// nothing leaves the panel.
#[gpui::test]
fn a_narrow_composer_keeps_its_field(cx: &mut TestAppContext) {
    let handle: Arc<dyn AccountHandle> = Arc::new(Queuing {
        acct: AcctId::new_random(),
        bodies: Bodies::default(),
    });
    let (workspace, cx) = workspace(cx, handle);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    let panel = cx.update(|_, cx| workspace.read(cx).layout.focused_panel());
    let p = panel.raw();
    let bounds = |cx: &mut VisualTestContext, name: String| {
        cx.debug_bounds(name.clone().leak())
            .unwrap_or_else(|| panic!("{name} is drawn"))
    };
    for width in [200., 280., 900.] {
        cx.simulate_resize(size(px(width), px(700.)));
        cx.run_until_parked();
        let field = bounds(cx, format!("composer-input-{p}"));
        let send = bounds(cx, format!("composer-send-{p}"));
        let rows = bounds(cx, format!("rows-{p}"));
        assert!(field.size.width >= px(100.), "{width}: {field:?}");
        assert!(send.right() <= rows.right(), "{width}: {send:?} {rows:?}");
        let under = send.top() >= field.bottom();
        assert_eq!(under, width < 300., "{width}: {field:?} {send:?}");
    }
}
