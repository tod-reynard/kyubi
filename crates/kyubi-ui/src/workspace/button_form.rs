// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The form of a button whose command takes values (D921; `buttons.rs`).
//!
//! It opens under the panel's messages, like the poll dialog, with a field for
//! each parameter in the bot's order. What the bot proposes stands in the
//! field from the start, so that nothing goes out that was not shown, and an
//! empty field is no value. Where the bot fixed the values they stand under
//! the field as buttons, and `alt-down` and `alt-up` go through them.
//! `enter` goes to the next field and sends from the last one, `ctrl-enter`
//! sends from any, and `escape` closes the form.
//!
//! Which fields hold it back is the core's answer (`filled`), and what is
//! wrong is said under the first of them. The form keeps the button it was
//! opened on: once the bot has changed or removed that one nothing is sent.
//! Values are message content: never logged, and in no snapshot.

use std::sync::Arc;

use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, Focusable as _, InteractiveElement as _,
    IntoElement as _, ParentElement as _, Role, SharedString, StatefulInteractiveElement as _,
    Styled as _, Window, div,
};
use gpui_base::input::{InputAccessibility, InputState};
use kyubi_core::bot_button::{Gap, Given, Press, Why, filled};
use kyubi_matrix::account::actor::SendError;
use kyubi_matrix::account::bots::{Argument, Parameter};
use kyubi_matrix::account::buttons::{Does, Pressed, off_text};
use kyubi_matrix::account::rows::{RowKey, TimelineRow};

use super::Workspace;
use super::bot_commands::{self as bot, BotName, spoken};
use super::buttons::name_of;
use super::link_opener::LINK_WAITS;
use super::messages_at::MessagesAt;
use super::questions::Answer;
use super::status::StatusLine;
use super::timeline_view::click_all;
use crate::a11y::Pressable as _;
use crate::accounts::Text;
use crate::theme::{OUTLINE, RADIUS_CONTROL, scaled};

/// The form's actions, bound in its fields.
pub mod actions {
    #![expect(
        clippy::unsafe_derive_deserialize,
        reason = "the unsafe is in the impls gpui's Action derive generates; the argument struct holds two numbers"
    )]

    gpui::actions!(
        button_form,
        [
            /// Go to the next field of a bot's form, or send it from the
            /// last one.
            Next,
            /// Go to the field before.
            Previous,
            /// Take the next of the values the bot offers for the field.
            NextChoice,
            /// Take the one before.
            PreviousChoice,
            /// Send the form's command to the bot.
            Send,
            /// Close the form without sending.
            Cancel,
        ]
    );

    /// Take one of the values the bot offers for a field, or for one of
    /// several values add it.
    #[derive(
        Clone, PartialEq, Eq, Debug, serde::Deserialize, schemars::JsonSchema, gpui::Action,
    )]
    #[action(namespace = button_form)]
    pub struct Choose {
        /// The field's place, from 1.
        pub field: usize,
        /// The value's place among those offered, from 1.
        pub value: usize,
    }
}

/// A field of the form.
struct Field {
    parameter: Parameter,
    input: Entity<InputState>,
    /// The values the bot offers, each as typed and as it calls it.
    choices: Vec<(String, String)>,
}

/// One panel's open form.
pub(super) struct ButtonForm {
    /// The panel's messages.
    pub(super) at: MessagesAt,
    /// The button it was opened on.
    pressed: Pressed,
    /// The bot's user ID, and what it is called.
    bot: (Arc<str>, BotName),
    /// The bot's message, for who wrote it.
    row: TimelineRow,
    fields: Vec<Field>,
    /// The field that holds it back, and what is wrong with it.
    wrong: Option<(usize, String)>,
}

impl ButtonForm {
    /// Whether it is of the button `pressed`.
    fn is_of(&self, pressed: &Pressed) -> bool {
        self.pressed.row == pressed.row && self.pressed.button.is_still(&pressed.button)
    }

    /// Its text fields, in the bot's order.
    pub(super) fn inputs(&self) -> impl Iterator<Item = &Entity<InputState>> {
        self.fields.iter().map(|field| &field.input)
    }

    /// Has it follow its message's key, which `moved` changes.
    pub(super) fn carry(&mut self, moved: impl Fn(&mut RowKey)) {
        moved(&mut self.pressed.row);
        moved(&mut self.row.key);
    }
}

/// One of the form's actions, as [`Workspace::button_form_step`] takes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum FormStep {
    Next,
    Previous,
    /// The next value, or the one before.
    Choice(bool),
    /// A value of a field, by their places from 1.
    Choose {
        field: usize,
        value: usize,
    },
    Send,
    Cancel,
}

/// What a field is called, for its label: its key, and whether it may stay
/// empty.
fn called(parameter: &Parameter) -> String {
    let key = bot::key(parameter);
    if parameter.optional {
        format!("{key} (optional)")
    } else {
        key.to_owned()
    }
}

/// The accessibility ID of panel `p`'s form, a `view`.
fn form_id(view: &str, p: u64) -> String {
    format!("kyubi.panel.{view}.{p}.button_form")
}

impl Workspace {
    /// Opens the form of `pressed`, a button of message `row` that `bot`
    /// wrote, and goes to its first field. A form that is open there for the
    /// same button is gone back to, and another one waits for an answer.
    pub(super) fn open_button_form(
        &mut self,
        at: MessagesAt,
        pressed: Pressed,
        bot: (Arc<str>, BotName),
        row: &TimelineRow,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let p = at.panel.raw();
        // One whose question was answered with no is there still.
        if !self.buttons.forms.contains_key(&p)
            && let Some(form) = self.buttons.sent.remove(&p)
            && form.is_of(&pressed)
        {
            self.buttons.forms.insert(p, form);
        }
        let open = self.buttons.forms.get(&p);
        let same = open.is_some_and(|form| form.is_of(&pressed));
        if open.is_some() && !same {
            return self.refuse(LINK_WAITS, cx);
        }
        if !same {
            let Does::Command(command) = &pressed.button.does else {
                return;
            };
            let id = form_id(at.view(), p);
            let fields = command.parameters.iter().enumerate().map(|(i, parameter)| {
                let proposed = parameter.default.as_ref().and_then(bot::field_text);
                let label = spoken(&called(parameter));
                let label = match &parameter.description {
                    Some(about) => format!("{label}: {}", spoken(about)),
                    None => label,
                };
                let id = format!("{id}.field.{}", i + 1);
                let input = cx.new(|cx| {
                    let mut state = InputState::new(window, cx);
                    if let Some(proposed) = proposed {
                        state.set_value(proposed, window, cx);
                    }
                    state.set_accessibility(
                        InputAccessibility::new(Some(Role::TextInput))
                            .with_label(Some(label.into()))
                            .with_accessibility_id(Some(id.into())),
                    );
                    state
                });
                Field {
                    parameter: parameter.clone(),
                    input,
                    choices: bot::field_choices(parameter),
                }
            });
            let form = ButtonForm {
                at,
                fields: fields.collect(),
                pressed,
                bot,
                row: row.clone(),
                wrong: None,
            };
            self.buttons.forms.insert(p, form);
        }
        self.status = None;
        self.focus_field(p, 0, window, cx);
        self.data_revision += 1;
        cx.notify();
    }

    /// Gives the keys to field `at` of panel `p`'s form, whose text is
    /// selected, so that typing replaces it.
    fn focus_field(&self, p: u64, at: usize, window: &mut Window, cx: &mut Context<'_, Self>) {
        let form = self.buttons.forms.get(&p);
        if let Some(field) = form.and_then(|form| form.fields.get(at)) {
            let handle = field.input.read(cx).focus_handle(cx);
            window.focus(&handle, cx);
            let input = field.input.clone();
            input.update(cx, |state, cx| state.select_all(window, cx));
        }
    }

    /// Carries out one of the form's actions on the focused panel's form.
    pub(super) fn button_form_step(
        &mut self,
        step: FormStep,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let p = self.layout.focused_panel().raw();
        let Some(form) = self.buttons.forms.get(&p) else {
            return;
        };
        let last = form.fields.len().saturating_sub(1);
        let keyed = form.fields.iter().position(|field| {
            let handle = field.input.read(cx).focus_handle(cx);
            handle.is_focused(window)
        });
        match step {
            FormStep::Next if keyed == Some(last) => self.send_button_form(p, window, cx),
            FormStep::Next => self.focus_field(p, keyed.map_or(0, |at| at + 1), window, cx),
            FormStep::Previous => {
                let before = keyed.map_or(last, |at| at.checked_sub(1).unwrap_or(last));
                self.focus_field(p, before, window, cx);
            }
            FormStep::Choice(forward) => {
                let Some(at) = keyed else { return };
                let Some(field) = form.fields.get(at) else {
                    return;
                };
                let count = field.choices.len();
                if count == 0 {
                    return;
                }
                let typed = field.input.read(cx).value();
                let now = field.choices.iter().position(|(word, _)| **word == *typed);
                let next = match (now, forward) {
                    (Some(now), true) => (now + 1) % count,
                    (Some(now), false) => (now + count - 1) % count,
                    (None, true) => 0,
                    (None, false) => count - 1,
                };
                self.put_value(p, at, next, false, window, cx);
            }
            FormStep::Choose { field, value } => {
                let (Some(at), Some(value)) = (field.checked_sub(1), value.checked_sub(1)) else {
                    return;
                };
                self.put_value(p, at, value, true, window, cx);
                self.focus_field(p, at, window, cx);
            }
            FormStep::Send => self.send_button_form(p, window, cx),
            FormStep::Cancel => self.close_button_form(p, window, cx),
        }
    }

    /// Puts value `value` of field `at` in it. A field for several values
    /// gets it behind those it has, if `adds`; the others hold it alone, and
    /// give an optional one back when it is chosen again.
    fn put_value(
        &mut self,
        p: u64,
        at: usize,
        value: usize,
        adds: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let form = self.buttons.forms.get_mut(&p);
        let Some(form) = form else { return };
        form.wrong = None;
        let Some(field) = form.fields.get(at) else {
            return;
        };
        let Some((word, _)) = field.choices.get(value) else {
            return;
        };
        let typed = field.input.read(cx).value().to_string();
        let several = bot::takes_several(&field.parameter);
        let text = if several && adds && !typed.trim().is_empty() {
            format!("{} {}", typed.trim_end(), bot::typed_word(word))
        } else if several {
            bot::typed_word(word)
        } else if adds && typed == *word && field.parameter.optional {
            String::new()
        } else {
            word.clone()
        };
        let input = field.input.clone();
        input.update(cx, |state, cx| state.set_value(text, window, cx));
        self.data_revision += 1;
        cx.notify();
    }

    /// Sends the command of panel `p`'s form where the core lets it go, and
    /// closes the form; or says under a field what is wrong with it.
    fn send_button_form(&mut self, p: u64, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(form) = self.buttons.forms.get(&p) else {
            return;
        };
        let (at, row) = (form.at, form.pressed.row);
        let Does::Command(command) = &form.pressed.button.does else {
            return;
        };
        let typed: Vec<String> = form
            .fields
            .iter()
            .map(|field| field.input.read(cx).value().to_string())
            .collect();
        let read: Vec<Option<Result<Argument, String>>> = form
            .fields
            .iter()
            .zip(&typed)
            .map(|(field, typed)| bot::field_value(&field.parameter, typed))
            .collect();
        let given: Vec<Given> = read
            .iter()
            .map(|read| match read {
                None => Given::Nothing,
                Some(Ok(_)) => Given::Fits,
                Some(Err(_)) => Given::Misfit,
            })
            .collect();
        let sent = match filled(command.facts(), &given) {
            Ok(sent) => sent,
            Err(Gap::NoSuchForm) => return self.press_refused(Why::Unreadable, cx),
            Err(Gap::Missing { field }) => {
                return self.hold_form(p, field, "Needs a value".to_owned(), window, cx);
            }
            Err(Gap::Misfit { field }) => {
                let wrong = read.get(field).cloned().flatten().and_then(Result::err);
                let wrong = format!("Takes {}", wrong.unwrap_or_default());
                return self.hold_form(p, field, wrong, window, cx);
            }
        };
        let values = sent.into_iter().filter_map(|field| {
            let value = read.get(field)?.clone()?.ok()?;
            let key = Arc::clone(&command.parameters.get(field)?.key);
            Some((key, value, typed.get(field)?.clone()))
        });
        let values: Vec<(Arc<str>, Argument, String)> = values.collect();
        // The message as it is now, which the bot may have edited since.
        let now = self
            .row_of(at, row)
            .and_then(|row| self.buttons_of(at.account, at.room, row));
        let button = &form.pressed.button;
        let same = now.as_ref().and_then(|now| now.same(button));
        let same = same.is_some_and(|now| now.is_still(button));
        let under_way = self.is_under_way(at, row, button);
        match (
            button.press(&given, self.may_press(at), same, under_way),
            now,
        ) {
            (Press::Send { .. }, Some(now)) => {
                let Some(form) = self.buttons.forms.remove(&p) else {
                    return;
                };
                let handle = self.handle_for(at.panel, cx);
                window.focus(&handle, cx);
                let pressed = form.pressed.clone().on(&now);
                let (bot, row) = (form.bot.clone(), form.row.clone());
                self.buttons.sent.insert(p, form);
                self.send_press(at, pressed, bot, &row, values, window, cx);
                self.data_revision += 1;
                cx.notify();
            }
            (Press::Off(why), _) => self.press_refused(why, cx),
            // A button that is another now is off, so this is one that the
            // core would ask about again.
            _ => self.press_refused(Why::Changed, cx),
        }
    }

    /// Opens the form of `pressed` in the panel of `at` again, with what was
    /// typed, where the account refused its command with `error`; and forgets
    /// it once the command is queued. The keys go back to the form if they are
    /// still where sending it left them.
    pub(super) fn form_answered(
        &mut self,
        at: MessagesAt,
        pressed: &Pressed,
        error: Option<&SendError>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let p = at.panel.raw();
        let sent = self.buttons.sent.get(&p);
        let asks = matches!(
            error,
            Some(SendError::ConfirmSend | SendError::RootNeedsConfirmation)
        );
        if !sent.is_some_and(|form| form.is_of(pressed)) || asks {
            return;
        }
        if let Some(form) = self.buttons.sent.remove(&p)
            && error.is_some()
            && !self.buttons.forms.contains_key(&p)
            && self.messages_at(at.panel) == Some(at)
        {
            self.buttons.forms.insert(p, form);
            let left = self.focus_handles.get(&p);
            if left.is_some_and(|handle| handle.is_focused(window)) {
                self.focus_field(p, 0, window, cx);
            }
        }
    }

    /// Says why a press sends nothing.
    pub(super) fn press_refused(&mut self, why: Why, cx: &mut Context<'_, Self>) {
        self.status = Some(StatusLine::refused(format!("Refused: {}", off_text(why))));
        cx.notify();
    }

    /// Says under field `at` of panel `p`'s form what is wrong, and goes
    /// there.
    fn hold_form(
        &mut self,
        p: u64,
        at: usize,
        wrong: String,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(form) = self.buttons.forms.get_mut(&p) {
            form.wrong = Some((at, wrong));
        }
        self.focus_field(p, at, window, cx);
        self.data_revision += 1;
        cx.notify();
    }

    fn close_button_form(&mut self, p: u64, window: &mut Window, cx: &mut Context<'_, Self>) {
        if let Some(form) = self.buttons.forms.remove(&p) {
            let handle = self.handle_for(form.at.panel, cx);
            window.focus(&handle, cx);
            self.data_revision += 1;
            cx.notify();
        }
    }

    /// Forgets the forms of panels that are gone, or that show something else
    /// by now. `live` lists the open panels' raw IDs.
    pub(super) fn keep_button_forms(&mut self, live: &[u64]) {
        let forms = self.buttons.forms.iter().chain(&self.buttons.sent);
        let gone = forms.filter(|(raw, form)| {
            !live.contains(raw) || self.messages_at(form.at.panel) != Some(form.at)
        });
        for raw in gone.map(|(raw, _)| *raw).collect::<Vec<_>>() {
            self.buttons.forms.remove(&raw);
            self.buttons.sent.remove(&raw);
        }
    }

    /// Panel `p`'s form, while one is open.
    pub(super) fn render_button_form(&self, p: u64, cx: &App) -> Option<AnyElement> {
        let form = self.buttons.forms.get(&p)?;
        let button = &form.pressed.button;
        let id = form_id(form.at.view(), p);
        let title = Text::new(|reader| {
            let to = form.bot.1.said(reader);
            format!(
                "{} asks for values, which go to {to}",
                name_of(button, reader)
            )
        });
        let ids = [&*form.bot.0];
        let fields = form
            .fields
            .iter()
            .enumerate()
            .map(|(at, field)| self.form_field(p, &id, at, field, form.wrong.as_ref(), cx));
        let hidden = matches!(&button.does, Does::Command(command) if command.hidden);
        let note = hidden.then(|| {
            self.question_note("No message shows this command, but the room gets it as an event")
        });
        let ends = vec![
            Answer::strong("send", "Send".to_owned(), actions::Send),
            Answer::cancel(actions::Cancel),
        ];
        Some(
            self.question(Role::Dialog, &id, title.label)
                .child(super::navigator_view::id_wrap(
                    &title.drawn,
                    &ids,
                    &format!("{id}-text"),
                ))
                .children(fields)
                .children(note)
                .child(self.answers(p, &id, ends, &[]))
                .into_any_element(),
        )
    }

    /// Field `at` of form `id`, with what the bot says of it, the values it
    /// offers and what is wrong.
    fn form_field(
        &self,
        p: u64,
        id: &str,
        at: usize,
        field: &Field,
        wrong: Option<&(usize, String)>,
        cx: &App,
    ) -> AnyElement {
        let t = &self.tokens;
        let typed = field.input.read(cx).value();
        let offered = field.choices.len();
        let several = bot::takes_several(&field.parameter);
        let choices = field.choices.iter().enumerate().map(|(i, (word, called))| {
            let name = if called.is_empty() { word } else { called };
            let choose = actions::Choose {
                field: at + 1,
                value: i + 1,
            };
            let id = format!("{id}.field.{}.value.{}", at + 1, i + 1);
            let on = !several && **word == *typed;
            div()
                .id(SharedString::from(id.clone()))
                .debug_selector(|| id.clone())
                .role(Role::Button)
                .aria_label(spoken(name))
                .aria_toggled(on.into())
                .aria_position_in_set(i + 1)
                .aria_size_of_set(offered)
                .pressable(id, click_all(p, vec![Box::new(choose)]))
                .cursor_pointer()
                .max_w(scaled(260.))
                .truncate()
                .px(scaled(9.))
                .py(scaled(3.))
                .rounded(RADIUS_CONTROL)
                .border(OUTLINE)
                .border_color(if on { t.accent } else { t.divider })
                .bg(if on {
                    t.mention_highlight
                } else {
                    t.surface_raised
                })
                .hover(|d| d.border_color(t.border))
                .text_size(scaled(12.))
                .child(crate::emoji::text(name.clone()))
        });
        let choices: Vec<_> = choices.collect();
        let list = (!choices.is_empty()).then(|| {
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(scaled(6.))
                .children(choices)
        });
        let about = field.parameter.description.as_ref();
        let about = about.map(|about| self.question_note(about.to_string()));
        let wrong = wrong.filter(|(of, _)| *of == at).map(|(_, wrong)| {
            let id = format!("{id}.field.{}.wrong", at + 1);
            div()
                .id(SharedString::from(id.clone()))
                .role(Role::Alert)
                .aria_label(wrong.clone())
                .accessibility_id(id)
                .text_size(scaled(12.))
                .text_color(t.danger)
                .child(wrong.clone())
        });
        div()
            .flex()
            .flex_col()
            .gap(scaled(5.))
            .child(self.add_field(called(&field.parameter), "ButtonForm", &field.input))
            .children(about)
            .children(list)
            .children(wrong)
            .into_any_element()
    }
}
