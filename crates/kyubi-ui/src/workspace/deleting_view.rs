// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What `deleting.rs` draws: the question before several messages are
//! deleted ([D467](../../../../docs/architecture.md#decision-records)).

use std::ops::Range;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement as _, IntoElement as _, ParentElement as _,
    Role, SharedString, StatefulInteractiveElement as _, Styled as _, div, uniform_list,
};
use kyubi_matrix::account::moderation::Answer;

use super::acting::{answer_text, counted};
use super::deleting::{Deleting, Group, Stage, actions};
use super::labels::moment;
use super::navigator_view::id_text;
use super::questions::Answer as Button;
use super::{Workspace, id_draw};
use crate::accounts::Reader;
use crate::scroll::scroll_bar;
use crate::theme::{OUTLINE, RADIUS_CONTROL, fonts, scaled};

/// How high one line of the list of people is, in design pixels.
const LINE: f32 = 24.;
/// How many lines the list shows before it scrolls.
const LINES: usize = 7;

/// What the list says behind a person: how many, and what of them.
fn group_words(group: &Group, stage: Stage, events: bool) -> String {
    let mut words = vec![group.all.words(events)];
    if matches!(stage, Stage::Acting | Stage::Finished) {
        words.push(format!("{} deleted", group.done));
    }
    if group.refused > 0 {
        words.push(format!("{} you may not delete", group.refused));
    }
    if group.failed > 0 {
        words.push(match &group.why {
            Some(why) => format!("{} failed ({why})", group.failed),
            None => format!("{} failed", group.failed),
        });
    }
    words.join(", ")
}

impl Workspace {
    /// What the question says under its title, to `reader`.
    fn deleting_lines(&self, question: &Deleting, reader: Reader) -> Vec<String> {
        let mut lines = Vec::new();
        if question.stage == Stage::Reading {
            return lines;
        }
        if let Some((first, last)) = question.span()
            && let (Some(first), Some(last)) = (moment(first), moment(last))
        {
            lines.push(if first == last {
                format!("Sent {first}.")
            } else {
                format!("Sent from {first} to {last}.")
            });
        }
        if question.stage == Stage::Asked {
            if question.dry {
                lines.push("Nothing is deleted: this only shows what would be.".to_owned());
            } else if question.offers() {
                lines.push(
                    "The homeserver removes them for everybody in the room, and they cannot be \
                     brought back."
                        .to_owned(),
                );
            }
            match (question.refused(), question.going().all()) {
                (0, _) => {}
                (_, 0) => lines.push("You may delete none of them.".to_owned()),
                (refused, _) => lines.push(format!(
                    "{refused} of them you may not delete, and they stay."
                )),
            }
        }
        // Where the rest is tried again too: it may ask for this.
        if question.offers() {
            let keys = self.keys_used(question);
            if !keys.is_empty()
                && let Some(model) = self.accounts.get(question.account)
            {
                let (which, some) = match question.going().all() {
                    1 => ("It was", "a message"),
                    _ => ("Some were", "messages"),
                };
                lines.push(format!(
                    "{which} decrypted with keys from {}: the room's members and servers \
                     will see {} delete {some} it had no key for, which can link the \
                     accounts.",
                    self.decrypters(reader, &keys),
                    model.name(reader),
                ));
            }
        }
        for (room, failure) in &question.missed {
            let name = self
                .accounts
                .get(question.account)
                .and_then(|model| Self::timeline_entry(model, *room))
                .map_or("A room", |entry| entry.name.as_str());
            let why = answer_text(Answer::Failed(*failure));
            lines.push(format!("{name} was not read to the end: {why}."));
        }
        lines
    }

    /// The question before messages are deleted, in the panel `p` of view
    /// `view` it was asked from.
    pub(super) fn render_deleting(
        &self,
        p: u64,
        view: &str,
        cx: &mut Context<'_, Self>,
    ) -> Option<AnyElement> {
        let question = self.deleting.question(p)?;
        let model = self.accounts.get(question.account)?;
        let t = &self.tokens;
        let base = format!("kyubi.panel.{view}.{p}.deleting");
        let place = match question.rooms.as_slice() {
            [room] => Self::timeline_entry(model, *room)
                .map_or_else(|| "this room".to_owned(), |entry| entry.name.clone()),
            rooms => counted(rooms.len(), "room", "rooms"),
        };
        let amount = question.amount().words(question.events);
        let title = match question.stage {
            Stage::Reading => format!("Looking for messages to delete in {place}"),
            Stage::Asked if question.dry => format!("Delete {amount} in {place}: a dry run"),
            Stage::Asked => format!("Delete {amount} in {place}?"),
            Stage::Acting => format!("Deleting {amount} in {place}"),
            Stage::Finished => format!("Delete {amount} in {place}: not all done"),
        };
        let lines = self.deleting_lines(question, Reader::Eye);
        let said = self.deleting_lines(question, Reader::Tree).join(" ");
        let label = format!("{title} As {}. {said}", model.label);
        let listed = (!question.groups.is_empty())
            .then(|| self.render_deleting_list(p, &base, question, cx));
        Some(
            div()
                .id(SharedString::from(format!("deleting-{p}")))
                .role(Role::AlertDialog)
                .aria_label(label)
                .accessibility_id(base.clone())
                .flex_none()
                .my(scaled(6.))
                .px(scaled(12.))
                .py(scaled(10.))
                .rounded(RADIUS_CONTROL)
                .border(OUTLINE)
                .border_color(t.border)
                .bg(t.overlay)
                .flex()
                .flex_col()
                .gap(scaled(7.))
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(scaled(14.))
                        .child(crate::emoji::text(title)),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .gap(scaled(4.))
                        .text_size(scaled(12.))
                        .text_color(t.text_muted)
                        .child("as")
                        .child(id_draw::name_or_id(
                            model.drawn_name(),
                            model.drawn_id().is_some(),
                        )),
                )
                .children(listed)
                .children(lines.into_iter().map(|line| {
                    div()
                        .text_size(scaled(12.5))
                        .child(crate::emoji::text(line))
                }))
                .children(
                    question
                        .takes_reason()
                        .then(|| self.render_reason(&question.reason)),
                )
                .child(self.render_deleting_buttons(p, &base, question))
                .into_any_element(),
        )
    }

    /// The list of whose messages go, each with how many.
    fn render_deleting_list(
        &self,
        p: u64,
        base: &str,
        question: &Deleting,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let count = question.groups.len();
        let id = base.to_owned();
        #[expect(clippy::cast_precision_loss, reason = "at most LINES, which is small")]
        let height = LINE * count.min(LINES) as f32;
        div()
            .id(SharedString::from(format!("deleting-{p}-list")))
            .role(Role::List)
            .aria_label("Whose messages they are")
            .accessibility_id(format!("{base}.list"))
            .relative()
            .h(scaled(height))
            .overflow_hidden()
            .rounded(RADIUS_CONTROL)
            .bg(self.tokens.background)
            .child(
                uniform_list(
                    SharedString::from(format!("deleting-{p}-rows")),
                    count,
                    cx.processor(move |this, range: Range<usize>, _window, _cx| {
                        this.deleting_rows(p, &id, range)
                    }),
                )
                .size_full()
                .track_scroll(&question.scroll),
            )
            .child(scroll_bar(&question.scroll))
            .into_any_element()
    }

    fn deleting_rows(&self, p: u64, base: &str, range: Range<usize>) -> Vec<AnyElement> {
        let t = &self.tokens;
        let Some(question) = self.deleting.question(p) else {
            return Vec::new();
        };
        let model = self.accounts.get(question.account);
        let count = question.groups.len();
        range
            .filter_map(|at| Some((at, question.groups.get(at)?)))
            .map(|(at, group)| {
                let by = &group.by;
                let room = (question.rooms.len() > 1).then(|| {
                    model
                        .and_then(|m| Self::timeline_entry(m, by.room))
                        .map_or_else(String::new, |e| e.name.clone())
                });
                let said = group_words(group, question.stage, question.events);
                let name = by.name.as_deref().unwrap_or("Someone without a name");
                let label = [Some(name), room.as_deref(), Some(said.as_str())]
                    .into_iter()
                    .flatten()
                    .filter(|part| !part.is_empty())
                    .collect::<Vec<_>>()
                    .join(", ");
                let bad = group.failed > 0 || group.refused > 0;
                div()
                    .id(SharedString::from(format!("deleting-{p}-{at}")))
                    .role(Role::ListItem)
                    .aria_label(label)
                    .aria_position_in_set(at + 1)
                    .aria_size_of_set(count)
                    .accessibility_id(format!("{base}.list.{at}"))
                    .h(scaled(LINE))
                    .w_full()
                    .px(scaled(8.))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(scaled(8.))
                    .text_size(scaled(12.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_row()
                            .gap(scaled(6.))
                            .children(by.name.clone().map(|name| {
                                div().min_w_0().truncate().child(crate::emoji::text(name))
                            }))
                            .children(by.id.clone().map(|id| {
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .font_family(fonts::code())
                                    .text_size(scaled(11.))
                                    .text_color(t.text_muted)
                                    .child(id_text(id.clone(), &[id.as_str()]))
                            }))
                            .children(room.map(|room| {
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_color(t.text_muted)
                                    .child(crate::emoji::text(room))
                            })),
                    )
                    .child(
                        div()
                            .flex_none()
                            .max_w(gpui::relative(0.6))
                            .truncate()
                            .text_size(scaled(11.5))
                            .text_color(if bad { t.warning } else { t.text_muted })
                            .child(said),
                    )
                    .into_any_element()
            })
            .collect()
    }

    fn render_deleting_buttons(&self, p: u64, base: &str, question: &Deleting) -> gpui::Div {
        let status = |text: String| {
            div()
                .id(SharedString::from(format!("deleting-{p}-status")))
                .role(Role::Status)
                .aria_label(text.clone())
                .accessibility_id(format!("{base}.status"))
                .w_full()
                .py(scaled(5.))
                .text_size(scaled(12.5))
                .text_color(self.tokens.text_muted)
                .child(text)
        };
        let mut answers = Vec::new();
        let said = match question.stage {
            Stage::Reading => {
                let read = question.read;
                let text = "Ask about what was found";
                answers.push(Button::plain(
                    "stop_reading",
                    text.to_owned(),
                    actions::StopReading,
                ));
                Some(match read.back_to_ms.and_then(moment) {
                    Some(back) => format!(
                        "Read {} back to {back}, found {}…",
                        counted(read.events, "event", "events"),
                        read.messages
                    ),
                    None => "Reading…".to_owned(),
                })
            }
            Stage::Acting => {
                let (told, all) = question.told();
                let mut text = format!("{told} of {all}…");
                if let Some(task) = question.running() {
                    answers.extend(self.task_answers(task));
                    if let Some(note) = self.task_note(task) {
                        text = format!("{text} {note}");
                    }
                }
                Some(text)
            }
            Stage::Asked | Stage::Finished => {
                if question.offers() {
                    let text = if question.stage == Stage::Asked {
                        format!("Delete {}", question.going().words(question.events))
                    } else {
                        "Try again".to_owned()
                    };
                    answers.push(Button::strong("confirm", text, actions::Confirm));
                }
                None
            }
        };
        let cancel = match question.stage {
            Stage::Asked if question.dry => "Close",
            Stage::Reading | Stage::Asked => "Cancel",
            Stage::Acting => "Stop",
            Stage::Finished => "Close",
        };
        answers.push(Button::plain("cancel", cancel.to_owned(), actions::Cancel));
        div()
            .flex()
            .flex_col()
            .when_some(said, |d, text| d.child(status(text)))
            .child(self.answers(p, base, answers, &[]))
    }
}
