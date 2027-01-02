// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What `acting.rs` draws: the question before people are removed, banned
//! or given another role
//! ([D470](../../../../docs/architecture.md#decision-records)).

use std::ops::Range;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement as _, IntoElement as _, ParentElement as _,
    Role, SharedString, StatefulInteractiveElement as _, Styled as _, div, uniform_list,
};
use kyubi_core::moderation::{Act, Lasting};
use kyubi_matrix::account::members::Power;
use kyubi_matrix::account::moderation::Answer;

use super::acting::{Acting, Stage, Target, actions, answer_text, counted, lowered, role_words};
use super::cleaning::spans;
use super::navigator_view::{id_text, id_wrap};
use super::people_commands::left_out;
use super::questions::Answer as Button;
use super::tick::{tick_box, whole};
use super::{Workspace, id_draw, reason_field};
use crate::a11y::{self, Pressable as _};
use crate::scroll::scroll_bar;
use crate::theme::{OUTLINE, RADIUS_CONTROL, fonts, scaled, spaced};

/// How high one line of the list of people is, in design pixels.
const LINE: f32 = 24.;
/// How many lines the list shows before it scrolls.
const LINES: usize = 7;

/// What an act is called on its button. For this and what follows, `asking`
/// says that it is about people who ask to join.
const fn verb(act: Act, asking: bool) -> &'static str {
    match act {
        Act::Invite if asking => "Let in",
        Act::Remove if asking => "Turn down",
        Act::Invite => "Invite",
        Act::Remove => "Remove",
        Act::Ban => "Ban",
        Act::Unban => "Lift ban",
        Act::SetLevel(_) => "Change role",
    }
}

/// The question itself: `who`, in `rooms`.
fn title(act: Act, asking: bool, who: &str, rooms: &str) -> String {
    match act {
        Act::Invite if asking => format!("Let {who} in to {rooms}?"),
        Act::Remove if asking => format!("Turn down {who}, asking to join {rooms}?"),
        Act::Invite => format!("Invite {who} to {rooms}?"),
        Act::Remove => format!("Remove {who} from {rooms}?"),
        Act::Ban => format!("Ban {who} from {rooms}?"),
        Act::Unban => format!("Lift the ban of {who} in {rooms}?"),
        Act::SetLevel(_) => format!("Change the role of {who} in {rooms}?"),
    }
}

/// What the act does, and what a newcomer may not know of it.
const fn about(act: Act, asking: bool) -> Option<&'static str> {
    match act {
        Act::Remove if asking => Some("They can ask again."),
        Act::Remove => Some("They can come back if the room lets them in."),
        Act::Ban => Some("They cannot come back until the ban is lifted."),
        Act::Invite | Act::Unban | Act::SetLevel(_) => None,
    }
}

/// What stands above the field for a reason.
const fn reason_label(act: Act) -> &'static str {
    match act {
        Act::Remove | Act::Ban => reason_field::REMOVAL_LABEL,
        Act::Invite | Act::Unban | Act::SetLevel(_) => reason_field::LABEL,
    }
}

/// What the account could not take back.
const fn lasting_text(lasting: Lasting) -> &'static str {
    match lasting {
        Lasting::Equal => {
            "They will have as much power as you, so you will not be able to take it back."
        }
        Lasting::OwnLevel => {
            "This lowers your own power. You will not be able to raise it again yourself."
        }
        Lasting::NoUnban => {
            "You can ban here but not lift a ban, so you cannot undo this yourself."
        }
    }
}

impl Workspace {
    /// The question before people are acted on, in the panel `p` of view
    /// `view` it was asked from.
    pub(super) fn render_acting(
        &self,
        p: u64,
        view: &str,
        cx: &mut Context<'_, Self>,
    ) -> Option<AnyElement> {
        let question = self.acting.question(p)?;
        let model = self.accounts.get(question.account)?;
        let t = &self.tokens;
        let base = format!("kyubi.panel.{view}.{p}.acting");
        let (people, rooms) = question.totals();
        let room_name = |target: &Target| {
            Self::timeline_entry(model, target.room).map_or_else(String::new, |e| e.name.clone())
        };
        let who = match question.listed.first() {
            Some(only) if people == 1 => only
                .target
                .name
                .clone()
                .unwrap_or_else(|| "this person".to_owned()),
            _ => counted(people, "person", "people"),
        };
        let place = match question.listed.first() {
            Some(first) if rooms == 1 => room_name(&first.target),
            _ => counted(rooms, "room", "rooms"),
        };
        let mut title = title(question.act, question.asking, &who, &place);
        if question.dry {
            title = format!("{}: a dry run", title.trim_end_matches('?'));
        } else if question.stage == Stage::Finished {
            title = format!("{}: not all done", title.trim_end_matches('?'));
        }
        let mut lines: Vec<String> = Vec::new();
        if question.stage == Stage::Asked {
            if question.dry {
                lines.push("Nothing is done: this only shows what would happen.".to_owned());
            }
            lines.extend(question.joined.and_then(left_out));
            lines.extend(about(question.act, question.asking).map(str::to_owned));
            if question.unshared {
                lines.push(
                    "They will not be able to read what was written before they join.".to_owned(),
                );
            }
            if question.no_level {
                lines.push("Type a power level.".to_owned());
            }
            let (all, going) = (question.listed.len(), question.going());
            if all > 1 && going < all && !question.no_level {
                lines.push(format!(
                    "{going} of {all} can be done; the list says why not."
                ));
            }
        }
        let mut warnings: Vec<String> = Vec::new();
        if question.stage == Stage::Asked {
            let lasting = question.lasting().into_iter().map(lasting_text);
            warnings.extend(lasting.map(str::to_owned));
            warnings.extend(
                self.delete_text(question, people, rooms)
                    .filter(|_| !self.offers_delete(question)),
            );
        }
        let own = question
            .own_accounts()
            .filter(|_| question.stage == Stage::Asked)
            .map(|(count, asked, others)| {
                let text = if count == 1 {
                    self.own_text(question.account, asked, others.first().copied())
                } else {
                    self.own_text_of_several(question.account, count, &others)
                };
                let mut ids = self.own_ids(question.account, None);
                ids.extend(others);
                (text, ids)
            });
        let label = format!(
            "{title} As {}. {} {} {} {} {}",
            model.label,
            lines.join(" "),
            warnings.join(" "),
            own.as_ref().map_or("", |(text, _)| text.label.as_str()),
            Self::ahead_label(question),
            self.delete_text(question, people, rooms)
                .filter(|_| self.offers_delete(question))
                .unwrap_or_default(),
        );
        // One person's user ID stands under the title, and one room's people
        // in the list, so that nobody is taken for a namesake.
        let single = question
            .listed
            .first()
            .filter(|_| people == 1)
            .and_then(|l| l.target.id.clone())
            .map(|id| {
                div()
                    .font_family(fonts::code())
                    .text_size(scaled(11.5))
                    .text_color(t.text_muted)
                    .child(id_text(id.clone(), &[id.as_str()]))
            });
        let listed = (question.listed.len() > 1
            || question
                .listed
                .first()
                .and_then(|l| l.answer)
                .is_some_and(|a| !matches!(a, Answer::AsksOwn(_)) && !answer_text(a).is_empty()))
        .then(|| self.render_acting_list(p, &base, question, people > 1, rooms > 1, cx));
        Some(
            div()
                .id(SharedString::from(format!("acting-{p}")))
                .role(Role::AlertDialog)
                .aria_label(label)
                .accessibility_id(base.clone())
                .flex_none()
                .my(scaled(6.))
                .px(scaled(12.))
                .py(spaced(10.))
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
                .children(single)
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
                .children(self.render_role_choice(p, &base, question))
                .children(listed)
                .children(
                    lines
                        .into_iter()
                        .map(|line| div().text_size(scaled(12.5)).child(line)),
                )
                .children(warnings.into_iter().map(|line| {
                    div()
                        .text_size(scaled(12.5))
                        .text_color(t.warning)
                        .child(line)
                }))
                .children(own.map(|(text, ids)| {
                    div()
                        .text_size(scaled(12.5))
                        .text_color(t.warning)
                        .child(id_wrap(&text.drawn, &ids, &format!("{base}-own")))
                }))
                .children(self.render_space_rooms(p, &base, question))
                .children(self.render_delete_choice(p, &base, question, (people, rooms)))
                .children(self.render_ahead(p, &base, question, cx))
                .children(
                    (!question.dry
                        && !matches!(question.act, Act::SetLevel(_))
                        && match question.stage {
                            Stage::Checking | Stage::Asked => true,
                            Stage::Acting => false,
                            Stage::Finished => question.retries(),
                        })
                    .then(|| {
                        self.add_field(reason_label(question.act), "ActingField", &question.reason)
                    }),
                )
                .child(self.render_acting_buttons(p, &base, question, cx))
                .into_any_element(),
        )
    }

    /// The list of who is acted on, each with why not or how it went.
    fn render_acting_list(
        &self,
        p: u64,
        base: &str,
        question: &Acting,
        names: bool,
        rooms: bool,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let count = question.listed.len();
        let id = base.to_owned();
        #[expect(clippy::cast_precision_loss, reason = "at most LINES, which is small")]
        let height = LINE * count.min(LINES) as f32;
        div()
            .id(SharedString::from(format!("acting-{p}-list")))
            .role(Role::List)
            .aria_label("Who it is about")
            .accessibility_id(format!("{base}.list"))
            .relative()
            .h(scaled(height))
            .overflow_hidden()
            .rounded(RADIUS_CONTROL)
            .bg(self.tokens.background)
            .child(
                uniform_list(
                    SharedString::from(format!("acting-{p}-rows")),
                    count,
                    cx.processor(move |this, range: Range<usize>, _window, _cx| {
                        this.acting_rows(p, &id, range, names, rooms)
                    }),
                )
                .size_full()
                .track_scroll(&question.scroll),
            )
            .child(scroll_bar(&question.scroll))
            .into_any_element()
    }

    fn acting_rows(
        &self,
        p: u64,
        base: &str,
        range: Range<usize>,
        names: bool,
        rooms: bool,
    ) -> Vec<AnyElement> {
        let t = &self.tokens;
        let Some(question) = self.acting.question(p) else {
            return Vec::new();
        };
        let model = self.accounts.get(question.account);
        let count = question.listed.len();
        range
            .filter_map(|at| Some((at, question.listed.get(at)?)))
            .map(|(at, listed)| {
                let target = &listed.target;
                let room = rooms.then(|| {
                    model
                        .and_then(|m| Self::timeline_entry(m, target.room))
                        .map_or_else(String::new, |e| e.name.clone())
                });
                let said = listed.answer.map_or_else(String::new, answer_text);
                let name = target.name.as_deref().unwrap_or("Someone without a name");
                let label = [Some(name), room.as_deref(), Some(said.as_str())]
                    .into_iter()
                    .flatten()
                    .filter(|part| !part.is_empty())
                    .collect::<Vec<_>>()
                    .join(", ");
                let bad = matches!(listed.answer, Some(Answer::Refused(_) | Answer::Failed(_)));
                div()
                    .id(SharedString::from(format!("acting-{p}-{at}")))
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
                            .when(names || !rooms, |d| {
                                d.children(target.name.clone().map(|name| {
                                    div().min_w_0().truncate().child(crate::emoji::text(name))
                                }))
                                .children(target.id.clone().map(|id| {
                                    div()
                                        .min_w_0()
                                        .truncate()
                                        .font_family(fonts::code())
                                        .text_size(scaled(11.))
                                        .text_color(t.text_muted)
                                        .child(id_text(id.clone(), &[id.as_str()]))
                                }))
                            })
                            .children(room.map(|room| {
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .when(names, |d| d.text_color(t.text_muted))
                                    .child(crate::emoji::text(room))
                            })),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_size(scaled(11.5))
                            .text_color(if bad { t.warning } else { t.text_muted })
                            .child(said),
                    )
                    .into_any_element()
            })
            .collect()
    }

    /// The roles to choose from, with the power level as a number beside
    /// them.
    fn render_role_choice(&self, p: u64, base: &str, question: &Acting) -> Option<AnyElement> {
        let Act::SetLevel(level) = question.act else {
            return None;
        };
        if question.stage == Stage::Acting {
            return None;
        }
        let t = &self.tokens;
        // What everybody asked about has now, where that is one role.
        let mut had = question.listed.iter().map(|listed| {
            let target = &listed.target;
            self.role_now(question.account, target.room, target.user)
        });
        let now = had
            .next()
            .flatten()
            .filter(|now| had.all(|other| other == Some(*now)));
        let named = question.roles();
        // A level that is no choice here is said beside them.
        let other = now
            .filter(|(_, power)| !named.iter().any(|(_, of)| *power == Power::Level(*of)))
            .map(|(role, power)| {
                format!("Now: {}", role_words(role, power, question.everyone).exact)
            });
        let roles = named.into_iter().map(|(name, given)| {
            let chosen = given == level;
            let held = now.is_some_and(|(_, power)| power == Power::Level(given));
            let said = if held { ", the role now" } else { "" };
            let id = format!("{base}.role.{}", name.to_lowercase());
            div()
                .id(SharedString::from(id.clone()))
                .role(Role::RadioButton)
                .aria_label(format!("{name}, power level {given}{said}"))
                .aria_toggled(chosen.into())
                .pressable(
                    id,
                    a11y::click_handler(Some(p), Box::new(actions::SetLevel { level: given })),
                )
                .cursor_pointer()
                .px(scaled(9.))
                .py(spaced(4.))
                .rounded(RADIUS_CONTROL)
                .text_size(scaled(12.5))
                .text_color(if chosen { t.text } else { t.text_muted })
                .when(chosen, |d| d.bg(t.selection))
                .when(!chosen, |d| d.hover(|d| d.bg(t.hover)))
                .child(if held {
                    format!("{name} (now)")
                } else {
                    name.to_owned()
                })
        });
        Some(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .items_end()
                .gap(scaled(10.))
                .child(
                    div()
                        .id(SharedString::from(format!("acting-{p}-roles")))
                        .role(Role::RadioGroup)
                        .aria_label("Role")
                        .accessibility_id(format!("{base}.roles"))
                        .flex()
                        .flex_row()
                        .gap(scaled(3.))
                        .children(roles),
                )
                .children(other.map(|text| {
                    div()
                        .id(SharedString::from(format!("acting-{p}-now")))
                        .role(Role::Paragraph)
                        .aria_label(text.clone())
                        .accessibility_id(format!("{base}.now"))
                        .py(spaced(4.))
                        .text_size(scaled(12.5))
                        .text_color(t.text_muted)
                        .child(text)
                }))
                .child(
                    self.add_field("Or a power level", "ActingField", &question.level)
                        .w(scaled(110.)),
                )
                .into_any_element(),
        )
    }

    /// The box that takes in the rooms of the space.
    fn render_space_rooms(&self, p: u64, base: &str, question: &Acting) -> Option<AnyElement> {
        if question.space_rooms.is_empty()
            || question.stage == Stage::Acting
            || matches!(question.act, Act::Invite | Act::SetLevel(_))
        {
            return None;
        }
        let label = format!(
            "Also in {}",
            counted(
                question.space_rooms.len(),
                "room of this space",
                "rooms of this space"
            )
        );
        Some(self.check_box(
            format!("{base}.space_rooms"),
            label.into(),
            question.with_rooms,
            Some(p),
            Box::new(actions::ToggleSpaceRooms),
        ))
    }

    /// What agreeing does to the messages of those the question is about.
    fn delete_text(&self, question: &Acting, people: usize, rooms: usize) -> Option<String> {
        let chosen = question.delete.as_deref()?;
        let place = if rooms > 1 {
            "these rooms"
        } else {
            "this room"
        };
        if question.asking {
            return Some("They only asked to join, so no message is deleted.".to_owned());
        }
        if !self.can_delete(question) {
            return Some(format!(
                "You may not delete what others wrote in {place}, so their messages stay."
            ));
        }
        let span = spans(Some(chosen))
            .into_iter()
            .find(|span| span.past == Some(chosen))?;
        let who = if people > 1 { "these people" } else { "they" };
        Some(if question.dry {
            format!(
                "Every message {who} wrote in {place} {} would go.",
                span.words
            )
        } else {
            format!(
                "Every message {who} wrote in {place} {} is deleted for everybody. \
                 This cannot be undone.",
                span.words
            )
        })
    }

    /// How far back their messages are deleted too (D1261).
    fn render_delete_choice(
        &self,
        p: u64,
        base: &str,
        question: &Acting,
        (people, rooms): (usize, usize),
    ) -> Option<AnyElement> {
        if !self.offers_delete(question) {
            return None;
        }
        let t = &self.tokens;
        let choices = spans(question.delete.as_deref()).into_iter().map(|span| {
            let chosen = span.past == question.delete.as_deref();
            let id = format!("{base}.delete.{}", span.past.unwrap_or("none"));
            let label = match span.past {
                Some(_) => format!("Delete their messages of the {}", lowered(&span.name)),
                None => "Delete none of their messages".to_owned(),
            };
            let past = span.past.map(str::to_owned);
            div()
                .id(SharedString::from(id.clone()))
                .role(Role::RadioButton)
                .aria_label(label)
                .aria_toggled(chosen.into())
                .pressable(
                    id,
                    a11y::click_handler(Some(p), Box::new(actions::SetDelete { past })),
                )
                .cursor_pointer()
                .px(scaled(9.))
                .py(spaced(4.))
                .rounded(RADIUS_CONTROL)
                .text_size(scaled(12.5))
                .text_color(if chosen { t.text } else { t.text_muted })
                .when(chosen, |d| d.bg(t.selection))
                .when(!chosen, |d| d.hover(|d| d.bg(t.hover)))
                .child(span.name)
        });
        let warning = self.delete_text(question, people, rooms);
        let choice = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(scaled(10.))
            .child("Delete their messages")
            .child(
                div()
                    .id(SharedString::from(format!("acting-{p}-delete")))
                    .role(Role::RadioGroup)
                    .aria_label("Delete their messages")
                    .accessibility_id(format!("{base}.delete"))
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(scaled(3.))
                    .children(choices),
            );
        Some(
            div()
                .flex()
                .flex_col()
                .gap(scaled(4.))
                .text_size(scaled(12.5))
                .child(choice)
                .children(warning.map(|line| div().text_color(t.warning).child(line)))
                .into_any_element(),
        )
    }

    /// A box to tick, with its label.
    pub(super) fn check_box(
        &self,
        id: String,
        label: SharedString,
        on: bool,
        panel: Option<u64>,
        action: Box<dyn gpui::Action>,
    ) -> AnyElement {
        let mark = tick_box(&self.tokens, whole(on), false);
        div()
            .id(SharedString::from(id.clone()))
            .role(Role::CheckBox)
            .aria_label(label.clone())
            .aria_toggled(on.into())
            .pressable(id, a11y::click_handler(panel, action))
            .cursor_pointer()
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(8.))
            .text_size(scaled(12.5))
            .child(mark)
            .child(label)
            .into_any_element()
    }

    /// The buttons, or how far it has come while requests go out.
    fn render_acting_buttons(
        &self,
        p: u64,
        base: &str,
        question: &Acting,
        cx: &gpui::App,
    ) -> gpui::Div {
        let row = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(scaled(8.));
        let status = |text: String| {
            div()
                .id(SharedString::from(format!("acting-{p}-status")))
                .role(Role::Status)
                .aria_label(text.clone())
                .accessibility_id(format!("{base}.status"))
                .py(spaced(5.))
                .text_size(scaled(12.5))
                .text_color(self.tokens.text_muted)
                .child(text)
        };
        let mut answers = Vec::new();
        let confirm =
            |label: &'static str| Button::strong("confirm", label.to_owned(), actions::Confirm);
        let row = match question.stage {
            Stage::Checking => row.child(status("Checking…".to_owned())),
            Stage::Asked if question.going() > 0 && !question.dry => {
                let deletes = question.delete.is_some() && self.offers_delete(question);
                answers.push(confirm(match question.act {
                    Act::Remove if deletes => "Remove and delete messages",
                    Act::Ban if deletes => "Ban and delete messages",
                    act => verb(act, question.asking),
                }));
                row
            }
            Stage::Asked if self.cleans_only(question, cx).is_some() => {
                answers.push(confirm("Delete messages"));
                row
            }
            Stage::Acting => {
                let told = question.listed.iter().filter(|l| l.answer.is_some());
                let mut text = format!("{} of {}…", told.count(), question.listed.len());
                if let Some(task) = question.running() {
                    answers.extend(self.task_answers(task));
                    if let Some(note) = self.task_note(task) {
                        text = format!("{text} {note}");
                    }
                }
                row.child(status(text))
            }
            Stage::Finished if question.retries() => {
                answers.push(confirm("Try again"));
                row
            }
            Stage::Asked | Stage::Finished => row,
        };
        let cancel = match question.stage {
            Stage::Asked if question.dry => "Close",
            Stage::Checking | Stage::Asked => "Cancel",
            Stage::Acting => "Stop",
            Stage::Finished => "Close",
        };
        if question.can_unshare() {
            let text = "Invite without earlier messages";
            let action = actions::WithoutHistory;
            answers.push(Button::plain("without_history", text.to_owned(), action));
        }
        answers.push(Button::plain("cancel", cancel.to_owned(), actions::Cancel));
        row.child(self.answers(p, base, answers, &[]))
    }
}
