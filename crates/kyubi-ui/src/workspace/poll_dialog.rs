// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The dialog that drafts a new poll in a timeline panel
//! ([D1050](../../../../docs/architecture.md#decision-records), MSC3381;
//! [ui-and-keyboard.md](../../../../docs/ui-and-keyboard.md#timeline)).
//!
//! The composer's button opens and closes it (`composer::TogglePoll`), and
//! so does `polls::Create` with no question, whose handler in the polls
//! module asks the view host for it (`HostRequest::OpenPollDialog`). It
//! opens under the panel's rows with the question focused.
//!
//! Every answer is a field of its own. Which fields there are, which one
//! the keys go to next, which of them are answers and how many one person
//! may choose is the core's [`PollForm`] (component 181); this file keeps
//! the text field of each of its rows, tells it of every change, and draws
//! what it says. Closing the dialog keeps the draft, and `Discard` empties
//! it. A draft is its room's (D1051): when its panel closes or shows
//! another room it waits, in memory alone, for the next panel of the room.
//!
//! Whether the draft may be sent is the core's `check_poll_draft` (PL-17),
//! asked before the dialog lets it go: what is missing stands beside the
//! button, and sending goes to that field instead. The send itself is the
//! module's: the dialog dispatches `polls::Create` with the draft on the
//! panel, so it goes through the module's handler, the actor's send-as
//! check and the same check again. Nothing leaves the machine before
//! `Send`.
//!
//! The draft is message content: it is never logged, and the snapshot
//! gives only counts.

use std::collections::HashMap;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    Action, AnyElement, App, AppContext as _, Context, Div, DragMoveEvent, Entity, EntityId,
    FocusHandle, Focusable as _, FontWeight, InteractiveElement as _, IntoElement as _,
    MouseButton, ParentElement as _, Role, SharedString, Stateful, StatefulInteractiveElement as _,
    Styled as _, Subscription, Window, div,
};
use gpui_base::input::{InputAccessibility, InputEvent, InputState};
use gpui_component::input::Input;
use kyubi_core::layout::PanelId;
use kyubi_core::poll::{DraftFault, PollField, PollForm, check_poll_draft};
use kyubi_matrix::account::polls::PollError;
use kyubi_matrix::account::rows::RoomKey;

use super::badges::Badged as _;
use super::drag::{Ghost, SOURCE_OPACITY};
use super::key_tip::Words;
use super::questions::{Answer, keep_focus, press};
use super::status::StatusLine;
use super::{PanelKind, Workspace};
use crate::a11y::Pressable as _;
use crate::assets::{Icon, icon};
use crate::scroll::scrolled;
use crate::theme::{MARK, RADIUS_CONTROL, RADIUS_SMALL, scaled, spaced};

/// The module that sends polls.
const MODULE: &str = "polls";

/// The dialog's actions, bound in its fields.
pub mod actions {
    use gpui::Action;
    use schemars::JsonSchema;
    use serde::Deserialize;

    gpui::actions!(
        poll_dialog,
        [
            /// Go to the next field: from the question to the first
            /// answer, and from one answer to the next.
            Next,
            /// Go to the field before this one.
            Previous,
            /// Move the answer the keys are in up by one.
            MoveAnswerUp,
            /// Move the answer the keys are in down by one.
            MoveAnswerDown,
            /// Switch whether a person may choose several answers.
            ToggleSeveral,
            /// Let each person choose one more answer.
            MoreSelections,
            /// Let each person choose one answer fewer.
            FewerSelections,
            /// Switch whether the results show before the poll ends.
            ToggleDisclosed,
            /// Send the poll to the room, or go to what it still lacks.
            Send,
            /// Close the poll dialog and keep what is written in it.
            Cancel,
            /// Close the poll dialog and drop what is written in it.
            Discard,
        ]
    );

    /// Take an answer out of the poll.
    #[derive(Clone, Default, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
    #[expect(
        clippy::unsafe_derive_deserialize,
        reason = "the unsafe is in the impls gpui's Action derive generates; the argument is a plain number"
    )]
    #[action(namespace = poll_dialog)]
    pub struct RemoveAnswer {
        /// The answer's place, from 1; none is the one the keys are in.
        #[serde(default)]
        pub answer: Option<usize>,
    }
}

/// The text field of one row of the form.
struct Field {
    input: Entity<InputState>,
    /// What it is called, as the last frame drew it.
    named: FieldName,
    /// Tells the form of what is typed in it.
    _typed: Subscription,
}

/// What a field is called: an answer's name changes with its place.
#[derive(Clone, Default, PartialEq, Eq)]
struct FieldName {
    /// Its accessible name.
    label: SharedString,
    /// What it says while it is empty.
    hint: SharedString,
    /// Its accessibility ID, which its box and its buttons build theirs on.
    id: SharedString,
}

/// One panel's dialog, open or closed with its draft kept.
pub(super) struct PollDraft {
    /// The room it was begun in, by its account's place and its key: the
    /// draft goes nowhere else.
    room: (usize, RoomKey),
    question: Field,
    /// Which answer fields there are, and how many may be chosen.
    form: PollForm,
    /// The field of each of the form's rows, by the row's key.
    answers: HashMap<u64, Field>,
    /// Whether results stay hidden until the poll ends.
    undisclosed: bool,
    /// Whether the dialog is open.
    open: bool,
    /// The field the keys were in last.
    at: PollField,
    /// Whether the keys go back to the composer.
    from_composer: bool,
    /// The row that is being dragged.
    dragged: Option<u64>,
}

/// The poll dialogs, by `PanelId`.
#[derive(Default)]
pub(super) struct PollDialogs {
    pub(super) dialogs: HashMap<u64, PollDraft>,
    /// The drafts whose panel is gone or shows another room, by their room:
    /// its next panel takes them up (D1051).
    waiting: HashMap<(usize, RoomKey), PollDraft>,
}

impl PollDialogs {
    /// Whether `panel`'s dialog is open.
    pub(super) fn is_open(&self, panel: u64) -> bool {
        self.open(panel).is_some()
    }

    fn open(&self, panel: u64) -> Option<&PollDraft> {
        self.dialogs.get(&panel).filter(|draft| draft.open)
    }

    /// The panel whose dialog has `input` as its field `at`. A draft moves
    /// between panels with its fields, so they don't know their panel.
    fn panel_of(&self, at: PollField, input: EntityId) -> Option<u64> {
        let mut dialogs = self.dialogs.iter();
        let (panel, _) = dialogs.find(|(_, draft)| {
            draft
                .field(at)
                .is_some_and(|field| field.entity_id() == input)
        })?;
        Some(*panel)
    }

    /// Forgets the drafts of a removed account, which no room is left for.
    pub(super) fn forget_account(&mut self, account: usize) {
        self.dialogs.retain(|_, draft| draft.room.0 != account);
        self.waiting.retain(|(of, _), _| *of != account);
    }

    /// Whether a draft waits for the next panel of (`account`, `room`).
    #[cfg(test)]
    pub(super) fn waits_in(&self, account: usize, room: RoomKey) -> bool {
        self.waiting.contains_key(&(account, room))
    }

    /// Forgets which answer was dragged, once no drag is on.
    pub(super) fn settle_drag(&mut self) {
        for draft in self.dialogs.values_mut() {
            draft.dragged = None;
        }
    }
}

impl PollDraft {
    /// The field `at` names, while there is one.
    fn field(&self, at: PollField) -> Option<&Entity<InputState>> {
        match at {
            PollField::Question => Some(&self.question.input),
            PollField::Answer(row) => self.answers.get(&row).map(|field| &field.input),
        }
    }

    /// Its text fields: the question's first, and the answers' in no order.
    pub(super) fn inputs(&self) -> impl Iterator<Item = &Entity<InputState>> {
        std::iter::once(&self.question)
            .chain(self.answers.values())
            .map(|field| &field.input)
    }

    fn text(&self, at: PollField, cx: &App) -> String {
        self.field(at)
            .map_or_default(|field| field.read(cx).value().to_string())
    }

    /// The question and the answers, as they would be sent.
    fn texts(&self, cx: &App) -> (String, Vec<String>) {
        let answers = self.form.answers();
        (
            self.text(PollField::Question, cx),
            answers
                .into_iter()
                .map(|row| self.text(PollField::Answer(row), cx))
                .collect(),
        )
    }

    /// PL-17: what keeps the draft from being sent, by the same check the
    /// actor asks before it builds the event.
    fn fault(&self, cx: &App) -> Option<DraftFault> {
        let (question, answers) = self.texts(cx);
        check_poll_draft(&question, &answers, self.form.max_selections()).err()
    }

    /// Whether nothing was written or chosen yet, so there is nothing to
    /// keep.
    fn is_blank(&self, cx: &App) -> bool {
        self.form.answers().is_empty()
            && self.text(PollField::Question, cx).is_empty()
            && !self.undisclosed
            && !self.form.several()
    }
}

/// The accessibility ID of panel `panel`'s dialog, with which those of its
/// parts begin.
fn dialog_id(panel: u64) -> String {
    format!("kyubi.panel.timeline.{panel}.poll")
}

/// Gives a field its name, where that is another than it had.
fn name_field(
    field: &mut Field,
    name: FieldName,
    window: &mut Window,
    cx: &mut Context<'_, Workspace>,
) {
    if field.named == name {
        return;
    }
    field.input.update(cx, |state, cx| {
        state.set_placeholder(name.hint.clone(), window, cx);
        state.set_accessibility(
            InputAccessibility::new(Some(Role::TextInput))
                .with_label(Some(name.label.clone()))
                .with_accessibility_id(Some(name.id.clone())),
        );
    });
    field.named = name;
}

/// What is missing, as the dialog says it beside its button.
fn missing(fault: DraftFault) -> String {
    match fault {
        DraftFault::NoQuestion => "Write a question first".to_owned(),
        DraftFault::NoAnswers => "Write an answer first".to_owned(),
        other => format!("Not yet: {}", PollError::Draft(other)),
    }
}

/// What dragging an answer by its handle carries.
struct DraggedAnswer {
    panel: u64,
    row: u64,
    /// Its text, as the window draws it.
    title: SharedString,
}

/// One of the dialog's actions, as [`Workspace::poll_dialog_step`] takes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PollStep {
    Next,
    Previous,
    /// The answer's place from 1, or none for the one the keys are in.
    Remove(Option<usize>),
    MoveUp,
    MoveDown,
    ToggleSeveral,
    More,
    Fewer,
    ToggleDisclosed,
    Send,
    Cancel,
    Discard,
}

impl Workspace {
    /// Whether polls are offered in timeline panel `panel`, so that its
    /// composer has the button.
    pub(super) fn polls_offered(&self, panel: PanelId) -> bool {
        self.poll_dialogs.is_open(panel.raw())
            || matches!(self.panel_kind(panel),
                PanelKind::Timeline(account, room) if self.features.offered(account, room, MODULE))
    }

    /// `composer::TogglePoll`: opens the poll dialog of timeline panel
    /// `panel`, or closes it and keeps the draft.
    pub(super) fn toggle_poll(
        &mut self,
        panel: PanelId,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let raw = panel.raw();
        if self.poll_dialogs.is_open(raw) {
            self.close_poll_dialog(raw, false, window, cx);
            return;
        }
        if self.refuse_read_only(panel, cx) {
            return;
        }
        match self.panel_kind(panel) {
            PanelKind::Timeline(account, room) if self.features.offered(account, room, MODULE) => {}
            PanelKind::Timeline(..) => {
                self.refuse("Refused: polls are off here", cx);
                return;
            }
            _ => {
                self.refuse("Refused: a poll is started in the room itself", cx);
                return;
            }
        }
        self.open_poll_dialog(raw, window, cx);
        if let Some(draft) = self.poll_dialogs.dialogs.get_mut(&raw) {
            draft.from_composer = true;
        }
    }

    /// Opens the poll dialog in timeline panel `panel`, with the draft kept
    /// there or waiting for the room if there is one, and focuses the field
    /// that was written in last: the question of a new one. Refused where
    /// the account only reads.
    pub(super) fn open_poll_dialog(
        &mut self,
        panel: u64,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(id) = self.panel_numbered(panel) else {
            return;
        };
        let PanelKind::Timeline(account, room) = self.panel_kind(id) else {
            return;
        };
        if self.refuse_read_only(id, cx) {
            return;
        }
        let from_composer = self.composer_has_keys(id, window, cx);
        let kept = self
            .poll_dialogs
            .dialogs
            .get(&panel)
            .is_some_and(|draft| draft.room == (account, room));
        if !kept {
            let draft = match self.poll_dialogs.waiting.remove(&(account, room)) {
                Some(draft) => draft,
                None => PollDraft {
                    room: (account, room),
                    question: Self::poll_field(PollField::Question, window, cx),
                    form: PollForm::new(),
                    answers: HashMap::new(),
                    undisclosed: false,
                    open: false,
                    at: PollField::Question,
                    from_composer,
                    dragged: None,
                },
            };
            self.poll_dialogs.dialogs.insert(panel, draft);
            self.follow_poll_form(panel, window, cx);
        }
        if let Some(draft) = self.poll_dialogs.dialogs.get_mut(&panel) {
            if !draft.open {
                draft.from_composer = from_composer;
            }
            draft.open = true;
            let at = draft.at;
            self.focus_poll_field(panel, at, window, cx);
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// A press on the dialog itself, beside its fields: the keys stay in it,
    /// or go to the field that had them last. They never go to the messages
    /// behind it, where what is typed next would run as keys.
    fn keep_poll_keys(&mut self, panel: u64, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(draft) = self.poll_dialogs.open(panel) else {
            return;
        };
        let held = std::iter::once(&draft.question)
            .chain(draft.answers.values())
            .any(|field| field.input.read(cx).focus_handle(cx).is_focused(window));
        if !held {
            let at = draft.at;
            self.focus_poll_field(panel, at, window, cx);
        }
    }

    /// Closes `panel`'s dialog and gives the keys back. The draft stays,
    /// unless it is dropped or holds nothing.
    fn close_poll_dialog(
        &mut self,
        panel: u64,
        drop: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(draft) = self.poll_dialogs.dialogs.get_mut(&panel) else {
            return;
        };
        draft.open = false;
        let from_composer = draft.from_composer;
        if drop || draft.is_blank(cx) {
            self.poll_dialogs.dialogs.remove(&panel);
        }
        if from_composer && self.composers.contains_key(&panel) {
            self.focus_composer_of(panel, window, cx);
        } else if let Some(id) = self.panel_numbered(panel) {
            let handle = self.handle_for(id, cx);
            window.focus(&handle, cx);
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// A text field of a dialog, which tells the draft what is typed in it
    /// and that the keys came to it.
    fn poll_field(at: PollField, window: &mut Window, cx: &mut Context<'_, Self>) -> Field {
        let input = cx.new(|cx| InputState::new(window, cx));
        let typed = cx.subscribe_in(&input, window, move |this, input, event, window, cx| {
            let Some(panel) = this.poll_dialogs.panel_of(at, input.entity_id()) else {
                return;
            };
            match event {
                InputEvent::Change => this.poll_typed(panel, at, window, cx),
                InputEvent::Focus => {
                    if let Some(draft) = this.poll_dialogs.dialogs.get_mut(&panel) {
                        draft.at = at;
                        cx.notify();
                    }
                }
                InputEvent::PressEnter { .. } | InputEvent::Blur => {}
            }
        });
        Field {
            input,
            named: FieldName::default(),
            _typed: typed,
        }
    }

    /// Something was typed in a field: the form decides which fields there
    /// are now. A draft keeps the panel (D99).
    fn poll_typed(
        &mut self,
        panel: u64,
        at: PollField,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(draft) = self.poll_dialogs.dialogs.get_mut(&panel) else {
            return;
        };
        let text = draft.text(at, cx);
        if let PollField::Answer(row) = at {
            draft.form.write(row, &text);
            self.follow_poll_form(panel, window, cx);
        }
        if !text.is_empty() {
            self.keep_preview(panel, cx);
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// Makes the answer fields of `panel`'s dialog those of its form's
    /// rows, and names the question and each answer, by its place.
    fn follow_poll_form(&mut self, panel: u64, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(draft) = self.poll_dialogs.dialogs.get_mut(&panel) else {
            return;
        };
        name_field(
            &mut draft.question,
            FieldName {
                label: "Question".into(),
                hint: "What do you want to ask?".into(),
                id: format!("{}.question", dialog_id(panel)).into(),
            },
            window,
            cx,
        );
        let rows = draft.form.rows();
        draft.answers.retain(|row, _| rows.contains(row));
        for row in &rows {
            if !draft.answers.contains_key(row) {
                let field = Self::poll_field(PollField::Answer(*row), window, cx);
                draft.answers.insert(*row, field);
            }
        }
        for (row, place) in rows.iter().zip(1..) {
            let Some(field) = draft.answers.get_mut(row) else {
                continue;
            };
            let hint = if place > 2 && place == rows.len() {
                "Add another answer".to_owned()
            } else {
                format!("Answer {place}")
            };
            name_field(
                field,
                FieldName {
                    label: format!("Answer {place}").into(),
                    hint: hint.into(),
                    id: format!("{}.answer_{place}", dialog_id(panel)).into(),
                },
                window,
                cx,
            );
        }
    }

    /// Gives the keys to a field of `panel`'s dialog.
    fn focus_poll_field(
        &mut self,
        panel: u64,
        at: PollField,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(draft) = self.poll_dialogs.dialogs.get_mut(&panel) else {
            return;
        };
        if let Some(field) = draft.field(at) {
            let handle = field.read(cx).focus_handle(cx);
            draft.at = at;
            window.focus(&handle, cx);
        }
    }

    /// Changes `panel`'s open draft with `edit`, lets the fields follow its
    /// form, and redraws.
    fn edit_poll_draft<T>(
        &mut self,
        panel: u64,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
        edit: impl FnOnce(&mut PollDraft) -> T,
    ) -> Option<T> {
        let draft = self.poll_dialogs.dialogs.get_mut(&panel)?;
        if !draft.open {
            return None;
        }
        let made = edit(draft);
        self.follow_poll_form(panel, window, cx);
        self.data_revision += 1;
        cx.notify();
        Some(made)
    }

    /// Carries out one of the dialog's actions on the focused panel's
    /// dialog.
    fn poll_dialog_step(
        &mut self,
        step: PollStep,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let panel = self.layout.focused_panel().raw();
        if !self.poll_dialogs.is_open(panel) {
            return;
        }
        match step {
            PollStep::Next | PollStep::Previous => {
                let to = self.poll_dialogs.open(panel).and_then(|draft| {
                    if step == PollStep::Next {
                        draft.form.next(draft.at)
                    } else {
                        draft.form.previous(draft.at)
                    }
                });
                if let Some(to) = to {
                    self.focus_poll_field(panel, to, window, cx);
                    cx.notify();
                }
            }
            PollStep::Remove(answer) => self.remove_poll_answer(panel, answer, window, cx),
            PollStep::MoveUp | PollStep::MoveDown => {
                self.edit_poll_draft(panel, window, cx, |draft| {
                    let PollField::Answer(row) = draft.at else {
                        return;
                    };
                    let Some(place) = draft.form.rows().iter().position(|r| *r == row) else {
                        return;
                    };
                    let to = if step == PollStep::MoveUp {
                        place.checked_sub(1)
                    } else {
                        place.checked_add(1)
                    };
                    if let Some(to) = to {
                        draft.form.place(row, to);
                    }
                });
            }
            PollStep::ToggleSeveral => {
                self.edit_poll_draft(panel, window, cx, |d| d.form.toggle_several());
            }
            PollStep::More => {
                self.edit_poll_draft(panel, window, cx, |d| d.form.more());
            }
            PollStep::Fewer => {
                self.edit_poll_draft(panel, window, cx, |d| d.form.fewer());
            }
            PollStep::ToggleDisclosed => {
                self.edit_poll_draft(panel, window, cx, |d| d.undisclosed = !d.undisclosed);
            }
            PollStep::Send => self.send_poll_draft(window, cx),
            PollStep::Cancel => self.close_poll_dialog(panel, false, window, cx),
            PollStep::Discard => self.close_poll_dialog(panel, true, window, cx),
        }
    }

    /// Takes an answer out. The keys follow the form where they were in
    /// that answer, and otherwise stay where they are.
    fn remove_poll_answer(
        &mut self,
        panel: u64,
        answer: Option<usize>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let goes = self.edit_poll_draft(panel, window, cx, |draft| {
            let row = match (answer, draft.at) {
                (Some(place), _) => {
                    let rows = draft.form.rows();
                    *rows.get(place.checked_sub(1)?)?
                }
                (None, PollField::Answer(row)) => row,
                (None, PollField::Question) => return None,
            };
            let to = draft.form.remove(row)?;
            // A row that stood empty at the end may be gone as well.
            let left = match draft.at {
                PollField::Question => false,
                PollField::Answer(at) => !draft.form.rows().contains(&at),
            };
            left.then_some(PollField::Answer(to))
        });
        if let Some(Some(to)) = goes {
            self.focus_poll_field(panel, to, window, cx);
        }
    }

    /// An answer is dragged over the one at `place`, from 0: it goes there
    /// at once, and the others make room.
    fn drag_poll_answer(
        &mut self,
        dragged: (u64, u64),
        place: usize,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let (panel, row) = dragged;
        let Some(draft) = self.poll_dialogs.dialogs.get_mut(&panel) else {
            return;
        };
        let begun = draft.dragged != Some(row);
        draft.dragged = Some(row);
        if draft.form.place(row, place) {
            self.follow_poll_form(panel, window, cx);
            self.data_revision += 1;
            cx.notify();
        } else if begun {
            cx.notify();
        }
    }

    /// Sends the focused panel's draft, when the core lets it go: closes
    /// the dialog and dispatches `polls::Create` with the draft on the
    /// panel. A draft that lacks something gets the keys where that goes.
    fn send_poll_draft(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let panel = self.layout.focused_panel();
        let raw = panel.raw();
        let Some(draft) = self.poll_dialogs.open(raw) else {
            return;
        };
        if let Some(fault) = draft.fault(cx) {
            let field = match fault {
                DraftFault::NoQuestion => Some(PollField::Question),
                DraftFault::NoAnswers => draft.form.rows().first().copied().map(PollField::Answer),
                _ => None,
            };
            self.refuse(format!("Poll not sent: {}", PollError::Draft(fault)), cx);
            if let Some(field) = field {
                self.focus_poll_field(raw, field, window, cx);
            }
            return;
        }
        let (question, answers) = draft.texts(cx);
        let args = serde_json::json!({
            "question": question,
            "answers": answers,
            "undisclosed": draft.undisclosed,
            "max_selections": draft.form.max_selections(),
        });
        self.close_poll_dialog(raw, true, window, cx);
        let handle = self.handle_for(panel, cx);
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

    /// Closes the dialogs of panels that are gone, or that show another room
    /// by now. What was written in them waits for the room's next panel.
    /// `live` lists the open panels' raw IDs.
    pub(super) fn keep_poll_dialogs(&mut self, live: &[u64], cx: &App) {
        let gone: Vec<u64> = self
            .poll_dialogs
            .dialogs
            .iter()
            .filter(|(raw, draft)| {
                !live.contains(raw)
                    || !self.panel_numbered(**raw).is_some_and(|panel| {
                        matches!(self.panel_kind(panel),
                            PanelKind::Timeline(account, room) if (account, room) == draft.room)
                    })
            })
            .map(|(raw, _)| *raw)
            .collect();
        for raw in gone {
            let Some(mut draft) = self.poll_dialogs.dialogs.remove(&raw) else {
                continue;
            };
            if !draft.is_blank(cx) {
                draft.open = false;
                draft.dragged = None;
                self.poll_dialogs.waiting.insert(draft.room, draft);
            }
        }
    }

    /// The handlers of the dialog's actions, on the whole window.
    pub(super) fn poll_dialog_root(root: Stateful<Div>, cx: &Context<'_, Self>) -> Stateful<Div> {
        use actions as poll;
        macro_rules! steps {
            ($root:expr, $($action:path => $step:ident),+ $(,)?) => {
                $root$(.on_action(cx.listener(|this, _: &$action, window, cx| {
                    this.poll_dialog_step(PollStep::$step, window, cx);
                })))+
            };
        }
        let root = steps!(
            root,
            poll::Next => Next,
            poll::Previous => Previous,
            poll::MoveAnswerUp => MoveUp,
            poll::MoveAnswerDown => MoveDown,
            poll::ToggleSeveral => ToggleSeveral,
            poll::MoreSelections => More,
            poll::FewerSelections => Fewer,
            poll::ToggleDisclosed => ToggleDisclosed,
            poll::Send => Send,
            poll::Cancel => Cancel,
            poll::Discard => Discard,
        );
        root.on_action(
            cx.listener(|this, action: &poll::RemoveAnswer, window, cx| {
                this.poll_dialog_step(PollStep::Remove(action.answer), window, cx);
            }),
        )
    }

    /// The composer's button that opens and closes the poll dialog of
    /// timeline panel `p`, which shows `room`: what it says, and whether it
    /// is on.
    pub(super) fn poll_button(&self, p: u64, room: (usize, RoomKey)) -> (&'static str, bool) {
        let polls = &self.poll_dialogs;
        match polls.dialogs.get(&p) {
            Some(draft) if draft.open => ("Close the poll", true),
            Some(_) => ("Go on with the poll", false),
            None if polls.waiting.contains_key(&room) => ("Go on with the poll", false),
            None => ("Create a poll", false),
        }
    }

    /// The panel's poll dialog, while it is open.
    pub(super) fn render_poll_dialog(&self, p: u64, cx: &Context<'_, Self>) -> Option<AnyElement> {
        let draft = self.poll_dialogs.open(p)?;
        let title = "New poll";
        let id = dialog_id(p);
        let fault = draft.fault(cx);
        Some(
            self.question(Role::Dialog, &id, title.to_owned())
                .key_context("PollDialog")
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event, window, cx| {
                        keep_focus(event, window, cx);
                        this.keep_poll_keys(p, window, cx);
                    }),
                )
                .w_full()
                .max_w(scaled(560.))
                // In a low panel a long list of answers gives way first, so
                // that what is under it stays in sight; the rest is as tall
                // as this at most. Then the whole dialog scrolls.
                .map(|d| {
                    if draft.form.rows().len() > 4 {
                        d.min_h(scaled(370.))
                    } else {
                        d.flex_none()
                    }
                })
                .gap(spaced(12.))
                .child(self.render_poll_head(p, title, cx))
                .child(self.render_poll_field("PollQuestion", &draft.question, None, cx))
                .child(self.render_poll_answers(p, draft, cx))
                .child(self.render_poll_choices(p, draft, cx))
                .child(self.render_poll_ends(p, draft, fault, cx))
                .into_any_element(),
        )
    }

    /// The places a key of the dialog is looked up in, for its tooltips:
    /// the field that has the keys, or had them last.
    fn poll_places(&self, p: u64, cx: &App) -> Vec<FocusHandle> {
        self.poll_dialogs
            .open(p)
            .and_then(|draft| draft.field(draft.at))
            .map(|field| field.read(cx).focus_handle(cx))
            .into_iter()
            .collect()
    }

    /// A small icon button of the dialog, which leaves the keys in the
    /// field they are in.
    fn poll_icon(
        &self,
        p: u64,
        name: &str,
        which: Icon,
        label: impl Into<SharedString>,
        action: Box<dyn Action>,
    ) -> Stateful<Div> {
        let keyed = self.layout.focused_panel().raw() == p;
        let id = format!("{}.{name}", dialog_id(p));
        self.icon_button_with(id, which, label, false, (!keyed).then_some(p), action)
            .size(scaled(22.))
            .on_mouse_down(MouseButton::Left, keep_focus)
    }

    fn render_poll_head(&self, p: u64, title: &'static str, cx: &App) -> Div {
        let t = &self.tokens;
        let close = "Close, and keep what is written";
        let tip = self.badge_tip_in(Words::say(close), self.poll_places(p, cx), |_| {
            vec![Box::new(actions::Cancel)]
        });
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(8.))
            .child(icon(Icon::Poll, 15.).text_color(t.text_muted))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .child(
                self.poll_icon(p, "close", Icon::Close, close, Box::new(actions::Cancel))
                    .key_tipped(tip),
            )
    }

    /// One field of the dialog, in a box of its own, with the mark of a
    /// choice before an answer.
    fn render_poll_field(
        &self,
        context: &'static str,
        field: &Field,
        mark: Option<Div>,
        cx: &App,
    ) -> Div {
        let t = &self.tokens;
        let input = &field.input;
        let handle = input.read(cx).focus_handle(cx);
        div()
            .key_context(context)
            .relative()
            .w_full()
            .min_w_0()
            .child(crate::a11y::field_border(input, t))
            .child(crate::a11y::field_target(
                field.named.id.clone(),
                handle.clone(),
            ))
            // The whole box is the field, the mark and the edges included.
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                window.focus(&handle, cx);
            })
            .h(scaled(32.))
            .px(scaled(9.))
            .flex()
            .items_center()
            .gap(scaled(8.))
            .rounded(RADIUS_CONTROL)
            .bg(t.background)
            .children(mark)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .child(Input::new(input).appearance(false).px_0()),
            )
    }

    /// The mark before an answer, as the poll will have it: round where one
    /// answer is chosen, square where several may be.
    fn poll_mark(&self, several: bool, filled: bool) -> Div {
        let t = &self.tokens;
        div()
            .flex_none()
            .size(scaled(12.))
            .map(|d| {
                if several {
                    d.rounded(RADIUS_SMALL)
                } else {
                    d.rounded_full()
                }
            })
            .border(MARK)
            .border_color(if filled { t.text_muted } else { t.border })
    }

    /// The answers' fields, in a column that scrolls once it is long, so
    /// that what is under it stays in sight.
    fn render_poll_answers(&self, p: u64, draft: &PollDraft, cx: &Context<'_, Self>) -> AnyElement {
        let rows = draft.form.rows();
        let count = rows.len();
        let full = draft.form.answers().len() == 20;
        let at = rows
            .iter()
            .position(|row| draft.at == PollField::Answer(*row));
        // With the last answer comes the empty field after it.
        let shown = at.map(|at| if at + 2 == count { at + 1 } else { at });
        let id = dialog_id(p);
        let lines: Vec<AnyElement> = rows
            .iter()
            .enumerate()
            .filter_map(|(place, row)| self.render_poll_answer(p, draft, (place, count), *row, cx))
            .collect();
        div()
            .flex()
            .flex_col()
            .gap(spaced(6.))
            .min_h(scaled(if count > 4 { 76. } else { 0. }))
            .child(
                scrolled(
                    format!("{id}-answers"),
                    // Seven fields and a half: the cut one says that the list
                    // goes on.
                    div().min_h_0().max_h(scaled(282.)),
                    div()
                        .id(SharedString::from(format!("{id}-answers-area")))
                        .flex()
                        .flex_col()
                        .gap(spaced(6.))
                        .children(lines),
                )
                .follow(shown)
                // Every step between the fields shows the one it goes to,
                // whatever was scrolled or resized since.
                .turn(count * (count + 1) + at.map_or(0, |at| at + 1)),
            )
            .when(full, |d| {
                d.child(self.question_note("That is as many answers as a poll can have"))
            })
            .into_any_element()
    }

    /// One answer: the handle it is dragged by, its field, and the button
    /// that takes it out. `place` is its place from 0, and of how many.
    fn render_poll_answer(
        &self,
        p: u64,
        draft: &PollDraft,
        place: (usize, usize),
        row: u64,
        cx: &Context<'_, Self>,
    ) -> Option<AnyElement> {
        let t = &self.tokens;
        let (at, count) = place;
        let number = at + 1;
        let field = draft.answers.get(&row)?;
        let text = field.input.read(cx).value();
        let filled = draft.form.filled(row);
        let id = format!("{}.answer_{number}", dialog_id(p));
        let places = vec![field.input.read(cx).focus_handle(cx)];
        // Room for the handle and the button is kept where there is none, so
        // that every field is as wide.
        let handle = div().flex_none().w(scaled(16.)).children(filled.then(|| {
            let tip = self.key_tip_in(Words::say("Drag to move it"), places.clone(), |_| {
                vec![
                    Box::new(actions::MoveAnswerUp),
                    Box::new(actions::MoveAnswerDown),
                ]
            });
            let tokens = t.clone();
            div()
                .id(SharedString::from(format!("{id}.move")))
                .debug_selector(|| format!("{id}.move"))
                .h(scaled(32.))
                .flex()
                .items_center()
                .cursor_grab()
                .on_mouse_down(MouseButton::Left, keep_focus)
                .tooltip(tip)
                .child(icon(Icon::Grip, 14.).text_color(t.text_muted))
                .on_drag(
                    DraggedAnswer {
                        panel: p,
                        row,
                        title: text.clone(),
                    },
                    move |dragged, offset, _, cx| {
                        let ghost = Ghost::new(dragged.title.clone(), tokens.clone(), offset);
                        cx.new(|_| ghost)
                    },
                )
        }));
        let takes_out = filled || (count > 2 && number < count);
        let out = div()
            .flex_none()
            .w(scaled(22.))
            .children(takes_out.then(|| {
                let label = format!("Take answer {number} out");
                let action = actions::RemoveAnswer {
                    answer: Some(number),
                };
                let tip = self.key_tip_in(Words::say(label.clone()), places, |_| {
                    vec![Box::new(actions::RemoveAnswer::default())]
                });
                self.poll_icon(
                    p,
                    &format!("remove_{number}"),
                    Icon::Close,
                    label,
                    Box::new(action),
                )
                .tooltip(tip)
            }));
        let context = if text.is_empty() {
            "PollAnswer empty"
        } else {
            "PollAnswer"
        };
        Some(
            div()
                .flex()
                .flex_row()
                .flex_none()
                .items_center()
                .gap(scaled(4.))
                .when(draft.dragged == Some(row), |d| {
                    d.opacity(t.fade(SOURCE_OPACITY))
                })
                .on_drag_move(cx.listener(
                    move |this, event: &DragMoveEvent<DraggedAnswer>, window, cx| {
                        let y = event.event.position.y;
                        let over = y >= event.bounds.top() && y < event.bounds.bottom();
                        let dragged = event.drag(cx);
                        if over && dragged.panel == p {
                            let dragged = (dragged.panel, dragged.row);
                            this.drag_poll_answer(dragged, at, window, cx);
                        }
                    },
                ))
                .child(handle)
                .child(self.render_poll_field(
                    context,
                    field,
                    Some(self.poll_mark(draft.form.several(), filled)),
                    cx,
                ))
                .child(out)
                .into_any_element(),
        )
    }

    /// The two boxes: whether several answers may be chosen, with how many,
    /// and whether the results wait for the end.
    fn render_poll_choices(&self, p: u64, draft: &PollDraft, cx: &App) -> Div {
        let form = &draft.form;
        let several = self.poll_tick(
            p,
            "several",
            "People can choose several answers",
            form.several(),
            actions::ToggleSeveral,
            cx,
        );
        let count = form.several().then(|| self.render_poll_count(p, form, cx));
        let hidden = self.poll_tick(
            p,
            "undisclosed",
            "Hide the results until the poll ends",
            draft.undisclosed,
            actions::ToggleDisclosed,
            cx,
        );
        div()
            .flex()
            .flex_col()
            .gap(spaced(8.))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap_x(scaled(14.))
                    .gap_y(scaled(4.))
                    .min_h(scaled(22.))
                    .child(several)
                    .children(count),
            )
            .child(hidden)
    }

    /// How many answers one person may choose, between the buttons that
    /// change it. A button that would do nothing is drawn faint and cannot
    /// be pressed.
    fn render_poll_count(&self, p: u64, form: &PollForm, cx: &App) -> Div {
        let t = &self.tokens;
        let says = if form.is_any() {
            "as many as they like".to_owned()
        } else {
            format!("up to {}", form.max_selections())
        };
        let button = |name: &str, which, label: &'static str, may, action: Box<dyn Action>| {
            if may {
                let named = action.boxed_clone();
                let tip =
                    self.badge_tip_in(Words::say(label), self.poll_places(p, cx), move |_| {
                        vec![named.boxed_clone()]
                    });
                self.poll_icon(p, name, which, label, action)
                    .key_tipped(tip)
                    .into_any_element()
            } else {
                div()
                    .size(scaled(22.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icon(which, 15.).text_color(t.text_disabled))
                    .into_any_element()
            }
        };
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(4.))
            .child(button(
                "fewer",
                Icon::Minus,
                "One fewer",
                form.may_fewer(),
                Box::new(actions::FewerSelections),
            ))
            .child(
                div()
                    .id(SharedString::from(format!("{}.count", dialog_id(p))))
                    .role(Role::Status)
                    .aria_label(SharedString::from(format!("Each may choose {says}")))
                    .debug_selector(|| format!("{}.count", dialog_id(p)))
                    .accessibility_id(format!("{}.count", dialog_id(p)))
                    .text_size(scaled(12.5))
                    .text_color(t.text_muted)
                    .child(says),
            )
            .child(button(
                "more",
                Icon::Plus,
                "One more",
                form.may_more(),
                Box::new(actions::MoreSelections),
            ))
    }

    /// A box that is ticked or not, with its key in the tooltip.
    fn poll_tick(
        &self,
        p: u64,
        name: &str,
        label: &'static str,
        on: bool,
        action: impl Action,
        cx: &App,
    ) -> AnyElement {
        let keyed = self.layout.focused_panel().raw() == p;
        let id = format!("{}.{name}", dialog_id(p));
        let named = action.boxed_clone();
        let tip = self.badge_tip_in(
            Words::OnButton(label.into()),
            self.poll_places(p, cx),
            move |_| vec![named.boxed_clone()],
        );
        div()
            .id(SharedString::from(id.clone()))
            .role(Role::CheckBox)
            .aria_label(label)
            .aria_toggled(on.into())
            .debug_selector(|| id.clone())
            .on_mouse_down(MouseButton::Left, keep_focus)
            .key_tipped(tip)
            .pressable(id, press(p, keyed, Box::new(action)))
            .cursor_pointer()
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(8.))
            .text_size(scaled(12.5))
            .child(self.tick_mark(on))
            .child(div().min_w_0().child(label))
            .into_any_element()
    }

    /// The two buttons that end it, and what is still missing.
    fn render_poll_ends(
        &self,
        p: u64,
        draft: &PollDraft,
        fault: Option<DraftFault>,
        cx: &App,
    ) -> Div {
        let id = dialog_id(p);
        let send = Answer::strong("send", "Send the poll".to_owned(), actions::Send)
            .faint(fault.is_some());
        let end = if draft.is_blank(cx) {
            Answer::cancel(actions::Cancel)
        } else {
            Answer::plain("discard", "Discard".to_owned(), actions::Discard)
        };
        div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(scaled(10.))
            .child(self.answers(p, &id, vec![send, end], &[]))
            .children(fault.map(|fault| {
                let says = SharedString::from(missing(fault));
                self.question_note(says.clone())
                    .id(SharedString::from(format!("{id}.missing")))
                    .role(Role::Status)
                    .aria_label(says)
                    .accessibility_id(format!("{id}.missing"))
            }))
    }

    /// The panel's poll dialog, for its snapshot: the question's length,
    /// how many answers it has, whether results are hidden and how many
    /// answers one user may select.
    pub(super) fn poll_draft_snap(&self, p: u64, cx: &App) -> Option<PollDraftSnap> {
        let draft = self.poll_dialogs.open(p)?;
        Some(PollDraftSnap {
            question_chars: draft.question.input.read(cx).value().chars().count(),
            answers: draft.form.answers().len(),
            undisclosed: draft.undisclosed,
            max_selections: draft.form.max_selections(),
        })
    }
}

/// What a panel's open poll dialog holds, without its text: the
/// timeline's snapshot gives it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PollDraftSnap {
    /// How many characters the question holds.
    pub question_chars: usize,
    /// How many answers hold text.
    pub answers: usize,
    /// Whether results stay hidden until the poll ends.
    pub undisclosed: bool,
    /// How many answers one user may select.
    pub max_selections: u64,
}

#[cfg(test)]
impl PollDraft {
    /// How many answer fields there are.
    pub(super) fn fields(&self) -> usize {
        self.answers.len()
    }

    /// Whether several answers may be chosen.
    pub(super) fn several(&self) -> bool {
        self.form.several()
    }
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
