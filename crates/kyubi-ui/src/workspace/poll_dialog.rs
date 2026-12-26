// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The dialog that drafts a new poll in a timeline panel
//! ([features-and-mscs.md, Roadmap](../../../../docs/features-and-mscs.md#roadmap),
//! MSC3381; [ui-and-keyboard.md](../../../../docs/ui-and-keyboard.md#timeline)).
//!
//! The palette dispatches `polls::Create` with no question, and the polls
//! module's handler asks the view host for this dialog
//! (`HostRequest::OpenPollDialog`). It opens under the panel's rows, like
//! the report dialog, with a field for the question and one for the next
//! answer, and focuses the question. `enter` in the question moves to the
//! answer field (`poll_dialog::Next`); `enter` in the answer field adds the
//! answer to the list (`poll_dialog::AddAnswer`), `alt-x` takes the last one
//! out and the button beside an answer that one (`RemoveAnswer`), `alt-d` switches whether results show before the
//! end (`ToggleDisclosed`), `alt-up` and `alt-down` change how many answers
//! one user may select (`MoreSelections`, `FewerSelections`), `ctrl-enter`
//! sends (`Send`) and `escape` drops the draft (`Cancel`).
//!
//! How many answers one user may select stays between 1 and the number of
//! answers, as the core has it: a step out of there is not taken, and its
//! button is not drawn.
//!
//! Whether the draft may be sent is the core's `check_poll_draft` (PL-17),
//! asked before the dialog lets it go; a refusal stays in the dialog with
//! the reason in the status line. The send itself is the module's: the
//! dialog dispatches `polls::Create` with the draft on the panel, so it
//! goes through the module's handler, the actor's send-as check and the
//! same check again. Nothing leaves the machine before `Send`.
//!
//! The draft is message content: it is never logged, and the snapshot
//! gives only counts.

use std::collections::HashMap;
use std::collections::hash_map::Entry;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, AppContext as _, Context, Entity, Focusable as _, InteractiveElement as _,
    IntoElement as _, ParentElement as _, Role, SharedString, StatefulInteractiveElement as _,
    Styled as _, Subscription, Window, div,
};
use gpui_base::input::{InputAccessibility, InputEvent, InputState};
use kyubi_core::poll::check_poll_draft;
use kyubi_matrix::account::polls::PollError;

use super::Workspace;
use super::questions::Answer;
use super::status::StatusLine;
use crate::assets::Icon;
use crate::theme::scaled;

/// The dialog's actions, bound in its two fields.
pub mod actions {
    #![expect(
        clippy::unsafe_derive_deserialize,
        reason = "the unsafe is in the impls gpui's Action derive generates; the argument struct holds a place in a list"
    )]

    use gpui::Action;
    use schemars::JsonSchema;
    use serde::Deserialize;

    gpui::actions!(
        poll_dialog,
        [
            /// Move from the question to the answer field.
            Next,
            /// Add the answer field's text to the poll's answers.
            AddAnswer,
            /// Switch whether the results show before the poll ends.
            ToggleDisclosed,
            /// Let each user select one more answer.
            MoreSelections,
            /// Let each user select one answer fewer.
            FewerSelections,
            /// Send the poll to the room.
            Send,
            /// Close the poll dialog without sending.
            Cancel,
        ]
    );

    /// Take an answer out of the poll.
    #[derive(Clone, PartialEq, Eq, Debug, Default, Deserialize, JsonSchema, Action)]
    #[action(namespace = poll_dialog)]
    pub struct RemoveAnswer {
        /// The answer's place, from 1; the last one when absent.
        #[serde(default)]
        pub answer: Option<usize>,
    }
}

/// One panel's open dialog.
pub(super) struct PollDraft {
    pub(super) question: Entity<InputState>,
    pub(super) answer: Entity<InputState>,
    /// Whether the answer field holds text, which counts as an answer.
    typed: bool,
    /// Keeps `typed`, and draws the dialog again for it.
    _typing: Subscription,
    /// The answers added so far, in order.
    answers: Vec<String>,
    /// Whether results stay hidden until the poll ends.
    undisclosed: bool,
    /// How many answers one user may select.
    max_selections: u64,
}

/// Whether the core lets a poll of `answers` answers go in which one user
/// may select `selections` of them (PL-17), whatever its texts are.
fn may_select(answers: usize, selections: u64) -> bool {
    let texts = vec!["?".to_owned(); answers];
    check_poll_draft("?", &texts, selections).is_ok()
}

impl PollDraft {
    /// How many answers the poll has, with the one still in the field.
    fn count(&self) -> usize {
        self.answers.len() + usize::from(self.typed)
    }
}

/// The open poll dialogs, by `PanelId`.
#[derive(Default)]
pub(super) struct PollDialogs {
    pub(super) dialogs: HashMap<u64, PollDraft>,
}

/// A text field of the dialog, named under the panel's
/// `accessibility_id`.
fn field(
    label: &'static str,
    id: String,
    window: &mut Window,
    cx: &mut Context<'_, Workspace>,
) -> Entity<InputState> {
    cx.new(|cx| {
        let mut state = InputState::new(window, cx);
        state.set_accessibility(
            InputAccessibility::new(Some(Role::TextInput))
                .with_label(Some(label.into()))
                .with_accessibility_id(Some(id.into())),
        );
        state
    })
}

impl Workspace {
    /// Opens the poll dialog in timeline panel `panel` and focuses its
    /// question; a dialog already open there is focused as it is.
    pub(super) fn open_poll_dialog(
        &mut self,
        panel: u64,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Entry::Vacant(vacant) = self.poll_dialogs.dialogs.entry(panel) {
            let base = format!("kyubi.panel.timeline.{panel}.poll");
            let question = field("Question", format!("{base}.question"), window, cx);
            let answer = field("Next answer", format!("{base}.answer"), window, cx);
            let typing = cx.subscribe(&answer, move |this, field, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change)
                    && let Some(draft) = this.poll_dialogs.dialogs.get_mut(&panel)
                {
                    draft.typed = !field.read(cx).value().is_empty();
                    cx.notify();
                }
            });
            vacant.insert(PollDraft {
                question,
                answer,
                typed: false,
                _typing: typing,
                answers: Vec::new(),
                undisclosed: false,
                max_selections: 1,
            });
        }
        if let Some(draft) = self.poll_dialogs.dialogs.get(&panel) {
            let handle = draft.question.read(cx).focus_handle(cx);
            window.focus(&handle, cx);
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// The focused panel's open dialog.
    fn focused_poll_draft(&mut self) -> Option<&mut PollDraft> {
        let panel = self.layout.focused_panel().raw();
        self.poll_dialogs.dialogs.get_mut(&panel)
    }

    /// Changes the focused panel's draft with `edit`, and redraws.
    fn edit_poll_draft(&mut self, cx: &mut Context<'_, Self>, edit: impl FnOnce(&mut PollDraft)) {
        if let Some(draft) = self.focused_poll_draft() {
            edit(draft);
            self.data_revision += 1;
            cx.notify();
        }
    }

    /// Carries out one of the dialog's actions on the focused panel's
    /// dialog.
    pub(super) fn poll_dialog_step(
        &mut self,
        step: PollStep,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        match step {
            PollStep::Next => {
                if let Some(draft) = self.focused_poll_draft() {
                    let handle = draft.answer.read(cx).focus_handle(cx);
                    window.focus(&handle, cx);
                }
            }
            PollStep::AddAnswer => {
                let Some(draft) = self.focused_poll_draft() else {
                    return;
                };
                let text = draft.answer.read(cx).value().to_string();
                if text.is_empty() {
                    return;
                }
                draft.answers.push(text);
                draft.typed = false;
                let answer = draft.answer.clone();
                answer.update(cx, |state, cx| state.set_value("", window, cx));
                self.data_revision += 1;
                cx.notify();
            }
            PollStep::RemoveAnswer(place) => {
                self.edit_poll_draft(cx, |d| {
                    let place = place.unwrap_or(d.answers.len());
                    if (1..=d.answers.len()).contains(&place) {
                        d.answers.remove(place - 1);
                    }
                    // No more may be selected than are left, and at least 1.
                    let left = u64::try_from(d.count()).unwrap_or(u64::MAX);
                    d.max_selections = d.max_selections.min(left).max(1);
                });
            }
            PollStep::ToggleDisclosed => self.edit_poll_draft(cx, |d| {
                d.undisclosed = !d.undisclosed;
            }),
            PollStep::MoreSelections | PollStep::FewerSelections => {
                let more = step == PollStep::MoreSelections;
                let next = self.focused_poll_draft().map(|draft| {
                    let now = draft.max_selections;
                    let next = if more {
                        now.saturating_add(1)
                    } else {
                        now.saturating_sub(1)
                    };
                    (next, draft.count())
                });
                let Some((next, count)) = next else {
                    return;
                };
                if may_select(count, next) {
                    self.edit_poll_draft(cx, |d| d.max_selections = next);
                } else {
                    let why = "Refused: each person may select at least 1 answer, and at most \
                               as many as the poll has";
                    self.refuse(why, cx);
                }
            }
            PollStep::Send => self.send_poll_draft(window, cx),
            PollStep::Cancel => {
                let panel = self.layout.focused_panel();
                if self.poll_dialogs.dialogs.remove(&panel.raw()).is_some() {
                    let handle = self.handle_for(panel, cx);
                    window.focus(&handle, cx);
                    self.data_revision += 1;
                    cx.notify();
                }
            }
        }
    }

    /// Sends the focused panel's draft, when the core lets it go: closes
    /// the dialog and dispatches `polls::Create` with the draft on the
    /// panel. The answer field's text, when there is any, is the last
    /// answer.
    fn send_poll_draft(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let panel = self.layout.focused_panel();
        let Some(draft) = self.poll_dialogs.dialogs.get(&panel.raw()) else {
            return;
        };
        let question = draft.question.read(cx).value().to_string();
        let mut answers = draft.answers.clone();
        let pending = draft.answer.read(cx).value().to_string();
        if !pending.is_empty() {
            answers.push(pending);
        }
        // PL-17: the same check the actor asks before it builds the event.
        if let Err(fault) = check_poll_draft(&question, &answers, draft.max_selections) {
            self.status = Some(StatusLine::refused(format!(
                "Poll not sent: {}",
                PollError::Draft(fault)
            )));
            self.data_revision += 1;
            cx.notify();
            return;
        }
        let args = serde_json::json!({
            "question": question,
            "answers": answers,
            "undisclosed": draft.undisclosed,
            "max_selections": draft.max_selections,
        });
        self.poll_dialogs.dialogs.remove(&panel.raw());
        let handle = self.handle_for(panel, cx);
        window.focus(&handle, cx);
        self.data_revision += 1;
        cx.notify();
        match cx.build_action("polls::Create", Some(args)) {
            // Dispatched once this update has ended: the module's handler
            // reaches the workspace again through the view host.
            Ok(action) => window.defer(cx, move |window, cx| {
                handle.dispatch_action(action.as_ref(), window, cx);
            }),
            Err(_) => {
                self.status = Some(StatusLine::refused("Poll not sent: polls are off here"));
            }
        }
    }

    /// Forgets the dialogs of panels that are gone. `live` lists the open
    /// panels' raw IDs.
    pub(super) fn keep_poll_dialogs(&mut self, live: &[u64]) {
        self.poll_dialogs
            .dialogs
            .retain(|raw, _| live.contains(raw));
    }

    /// The panel's poll dialog, while it is open.
    pub(super) fn render_poll_dialog(&self, p: u64) -> Option<AnyElement> {
        let draft = self.poll_dialogs.dialogs.get(&p)?;
        let text = "New poll";
        let id = format!("kyubi.panel.timeline.{p}.poll");
        let selections = if draft.max_selections == 1 {
            "Each person may select 1 answer".to_owned()
        } else {
            format!("Each person may select {} answers", draft.max_selections)
        };
        let answers = draft.answers.iter().enumerate().map(|(at, answer)| {
            div()
                .id(SharedString::from(format!("poll-draft-{p}-{at}")))
                .role(Role::ListItem)
                .aria_label(SharedString::from(format!("Answer {}: {answer}", at + 1)))
                .aria_position_in_set(at + 1)
                .aria_size_of_set(draft.answers.len())
                .accessibility_id(format!("{id}.answer_{at}"))
                .flex()
                .flex_row()
                .items_center()
                .gap(scaled(8.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(crate::emoji::text(format!("{}. {answer}", at + 1))),
                )
                .child(self.icon_button(
                    format!("{id}.answer_{at}.remove"),
                    Icon::Close,
                    "Remove this answer",
                    false,
                    Some(p),
                    // The last one's button says the key.
                    Box::new(actions::RemoveAnswer {
                        answer: (at + 1 < draft.answers.len()).then_some(at + 1),
                    }),
                ))
        });
        let edits = vec![Answer::plain(
            "add",
            "Add the answer".to_owned(),
            actions::AddAnswer,
        )];
        let count = draft.count();
        let mut counts = Vec::new();
        if may_select(count, draft.max_selections.saturating_sub(1)) {
            let fewer = actions::FewerSelections;
            counts.push(Answer::plain("fewer", "Fewer".to_owned(), fewer));
        }
        if may_select(count, draft.max_selections.saturating_add(1)) {
            let more = actions::MoreSelections;
            counts.push(Answer::plain("more", "More".to_owned(), more));
        }
        let ends = vec![
            Answer::strong("send", "Send the poll".to_owned(), actions::Send),
            Answer::cancel(actions::Cancel),
        ];
        Some(
            self.question(Role::Dialog, &id, text.to_owned())
                .key_context("PollDialog")
                .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child(text))
                .child(self.add_field("Question", "PollQuestion", &draft.question))
                .children(answers)
                .child(self.add_field("Answer", "PollAnswer", &draft.answer))
                .child(self.answers(p, &id, edits, &[]))
                .child(self.tick(
                    p,
                    format!("{id}.undisclosed"),
                    "Hide the results until the poll ends",
                    draft.undisclosed,
                    actions::ToggleDisclosed,
                ))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .gap(scaled(10.))
                        .child(self.question_note(selections))
                        .when(!counts.is_empty(), |d| {
                            d.child(self.answers(p, &id, counts, &[]))
                        }),
                )
                .child(self.answers(p, &id, ends, &[]))
                .into_any_element(),
        )
    }

    /// The panel's poll dialog, for its snapshot: the question's length,
    /// how many answers it has, whether results are hidden and how many
    /// answers one user may select.
    pub(super) fn poll_draft_snap(&self, p: u64, cx: &gpui::App) -> Option<PollDraftSnap> {
        let draft = self.poll_dialogs.dialogs.get(&p)?;
        Some(PollDraftSnap {
            question_chars: draft.question.read(cx).value().chars().count(),
            answers: draft.answers.len(),
            undisclosed: draft.undisclosed,
            max_selections: draft.max_selections,
        })
    }
}

/// One of the dialog's actions, as [`Workspace::poll_dialog_step`] takes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PollStep {
    Next,
    AddAnswer,
    /// The answer at a place from 1, or the last.
    RemoveAnswer(Option<usize>),
    ToggleDisclosed,
    MoreSelections,
    FewerSelections,
    Send,
    Cancel,
}

/// What a panel's open poll dialog holds, without its text: the
/// timeline's snapshot gives it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PollDraftSnap {
    /// How many characters the question holds.
    pub question_chars: usize,
    /// How many answers were added.
    pub answers: usize,
    /// Whether results stay hidden until the poll ends.
    pub undisclosed: bool,
    /// How many answers one user may select.
    pub max_selections: u64,
}

#[cfg(test)]
impl PollDialogs {
    /// The panels this keeps state for, by what it keeps, for the
    /// workspace walk's check that each names a live panel.
    pub(super) fn panel_keys(&self) -> Vec<(&'static str, Vec<u64>)> {
        vec![(
            "PollDialogs.dialogs",
            self.dialogs.keys().copied().collect(),
        )]
    }
}
