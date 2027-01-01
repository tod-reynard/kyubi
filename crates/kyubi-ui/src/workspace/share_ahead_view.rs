// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What `share_ahead.rs` draws in the question before an invitation to a
//! space: whose older messages go along, and what happens with later ones
//! ([D1104, D1106](../../../../docs/architecture.md#decision-records)).

use std::ops::Range;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, Context, InteractiveElement as _, IntoElement as _, ParentElement as _, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, div, uniform_list,
};
use kyubi_settings::groups::ShareAfterJoin;

use super::Workspace;
use super::acting::{Acting, Stage, counted};
use super::questions::Answer;
use super::share_ahead::{Ahead, CHOICES, actions, choice_name};
use super::tick::{tick_box, whole};
use crate::a11y::{self, Pressable as _};
use crate::scroll::scroll_bar;
use crate::theme::{RADIUS_CONTROL, scaled, spaced};

/// How high one line of the list of rooms is, in design pixels.
const LINE: f32 = 26.;
/// How many lines the list shows before it scrolls.
const LINES: usize = 7;

/// What sharing ahead gives away, for good.
const GOES: &str = "Whoever you invite can then read what was written there until now, once they \
                    are in the room. You can't take this back, even if they never join.";

/// What stands above the choices.
const LATER: &str = "If more is written before they join a room";

/// A choice as its button says it.
const fn choice_text(after: ShareAfterJoin) -> &'static str {
    match after {
        ShareAfterJoin::Ask => "Ask me",
        ShareAfterJoin::WithMyNextMessage => "Share it when I next write there",
        ShareAfterJoin::WhenTheyJoin => "Share it as soon as they join",
        ShareAfterJoin::Never => "Do nothing",
    }
}

/// What a choice does, where its name does not say it all.
const fn choice_note(after: ShareAfterJoin) -> Option<&'static str> {
    match after {
        ShareAfterJoin::Ask => Some("The room shows you a notice then."),
        ShareAfterJoin::WhenTheyJoin => Some("That tells them that you are online."),
        ShareAfterJoin::WithMyNextMessage | ShareAfterJoin::Never => None,
    }
}

/// What the box says of `ticked` of `all` rooms.
fn rooms_text(ticked: usize, all: usize) -> String {
    let rooms = counted(all, "room", "rooms");
    if ticked == 0 || ticked == all {
        format!("Also share the older messages of {rooms}")
    } else {
        format!("Also share the older messages of {ticked} of {rooms}")
    }
}

/// What else there is to know of it, a sentence each.
fn notes(ahead: &Ahead) -> Vec<String> {
    let mut lines = Vec::new();
    if ahead.ticked() > 0 {
        lines.push(GOES.to_owned());
    }
    let none = ahead.without_identity();
    if none > 0 {
        let who = counted(none, "person", "people");
        let (get, have) = if none == 1 {
            ("gets", "has")
        } else {
            ("get", "have")
        };
        lines.push(format!(
            "{who} of these {get} no older messages, because Kyubi found no encryption identity \
             that they {have}."
        ));
    }
    let left_out = ahead.left_out();
    if left_out > 0 {
        let rooms = counted(left_out, "more room", "more rooms");
        lines.push(format!(
            "{rooms} can't go along: one invitation shares {} at most.",
            ahead.rooms.len()
        ));
    }
    lines
}

impl Workspace {
    /// What goes with an invitation to a space, in the question of panel
    /// `p`, whose accessibility ID is `base`.
    pub(super) fn render_ahead(
        &self,
        p: u64,
        base: &str,
        question: &Acting,
        cx: &mut Context<'_, Self>,
    ) -> Option<AnyElement> {
        let ahead = question.ahead_to_choose()?;
        if question.stage != Stage::Asked {
            return None;
        }
        let base = format!("{base}.ahead");
        let ticked = ahead.ticked();
        let label = rooms_text(ticked, ahead.rooms.len());
        let show = if ahead.open {
            "Close the list"
        } else {
            "Choose the rooms"
        };
        let show = Answer::plain("rooms", show.to_owned(), actions::ShowRooms);
        Some(
            div()
                .flex()
                .flex_col()
                .gap(scaled(7.))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .gap(scaled(12.))
                        .child(self.check_box(
                            format!("{base}.all"),
                            label.into(),
                            ticked > 0,
                            Some(p),
                            Box::new(actions::ToggleAll),
                        ))
                        .child(self.answers(p, &base, vec![show], &[])),
                )
                .children(
                    ahead
                        .open
                        .then(|| self.render_ahead_rooms(p, &base, ahead, cx)),
                )
                .children(
                    notes(ahead)
                        .into_iter()
                        .map(|line| self.question_note(line)),
                )
                .children((ticked > 0).then(|| self.render_ahead_choices(p, &base, ahead)))
                .into_any_element(),
        )
    }

    /// The question's own words about it, for screen readers.
    pub(super) fn ahead_label(question: &Acting) -> String {
        let ahead = question.ahead_to_choose();
        let ahead = ahead.filter(|_| question.stage == Stage::Asked);
        ahead.map_or_else(String::new, |ahead| {
            let rooms = rooms_text(ahead.ticked(), ahead.rooms.len());
            format!("{rooms}. {}", notes(ahead).join(" "))
        })
    }

    fn render_ahead_choices(&self, p: u64, base: &str, ahead: &Ahead) -> AnyElement {
        let t = &self.tokens;
        let choices = CHOICES.into_iter().map(|after| {
            let chosen = after == ahead.after;
            let id = format!("{base}.after.{}", choice_name(after));
            let text = choice_text(after);
            let label = choice_note(after)
                .map_or_else(|| text.to_owned(), |note| format!("{text}. {note}"));
            div()
                .id(SharedString::from(id.clone()))
                .role(Role::RadioButton)
                .aria_label(label)
                .aria_toggled(chosen.into())
                .pressable(
                    id,
                    a11y::click_handler(Some(p), Box::new(actions::Choose { after })),
                )
                .cursor_pointer()
                .px(scaled(9.))
                .py(spaced(4.))
                .rounded(RADIUS_CONTROL)
                .text_size(scaled(12.5))
                .text_color(if chosen { t.text } else { t.text_muted })
                .when(chosen, |d| d.bg(t.selection))
                .when(!chosen, |d| d.hover(|d| d.bg(t.hover)))
                .child(text)
        });
        div()
            .flex()
            .flex_col()
            .gap(scaled(3.))
            .child(self.question_note(format!("{LATER}:")))
            .child(
                div()
                    .id(SharedString::from(format!("{base}-after")))
                    .role(Role::RadioGroup)
                    .aria_label(LATER)
                    .accessibility_id(format!("{base}.after"))
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(scaled(3.))
                    .children(choices),
            )
            .children(choice_note(ahead.after).map(|note| self.question_note(note)))
            .into_any_element()
    }

    /// The rooms, each with a box to tick.
    fn render_ahead_rooms(
        &self,
        p: u64,
        base: &str,
        ahead: &Ahead,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let count = ahead.rooms.len();
        let id = base.to_owned();
        #[expect(clippy::cast_precision_loss, reason = "at most LINES, which is small")]
        let height = LINE * count.min(LINES) as f32;
        div()
            .id(SharedString::from(format!("{base}-list")))
            .role(Role::ListBox)
            .aria_label("Rooms whose older messages can go along")
            .accessibility_id(format!("{base}.list"))
            .relative()
            .h(scaled(height))
            .overflow_hidden()
            .rounded(RADIUS_CONTROL)
            .bg(self.tokens.background)
            .child(
                uniform_list(
                    SharedString::from(format!("{base}-rows")),
                    count,
                    cx.processor(move |this, range: Range<usize>, _window, _cx| {
                        this.ahead_rows(p, &id, range)
                    }),
                )
                .size_full()
                .track_scroll(&ahead.scroll),
            )
            .child(scroll_bar(&ahead.scroll))
            .into_any_element()
    }

    fn ahead_rows(&self, p: u64, base: &str, range: Range<usize>) -> Vec<AnyElement> {
        let t = &self.tokens;
        let Some(question) = self.acting.question(p) else {
            return Vec::new();
        };
        let Some(ahead) = question.ahead_to_choose() else {
            return Vec::new();
        };
        let model = self.accounts.get(question.account);
        let keyed = self.layout.focused_panel().raw() == p;
        let count = ahead.rooms.len();
        range
            .filter_map(|at| Some((at, *ahead.rooms.get(at)?)))
            .map(|(at, (room, ticked))| {
                let name = model
                    .and_then(|model| Self::timeline_entry(model, room))
                    .map_or_else(|| "A room".to_owned(), |entry| entry.name.clone());
                let selected = at == ahead.selected;
                let id = format!("{base}.list.{at}");
                let toggle = actions::ToggleRoom { at: Some(at) };
                div()
                    .id(SharedString::from(id.clone()))
                    .role(Role::ListBoxOption)
                    .aria_label(name.clone())
                    .aria_toggled(ticked.into())
                    .aria_position_in_set(at + 1)
                    .aria_size_of_set(count)
                    .keys_on(selected && keyed)
                    .pressable(id, a11y::click_handler(Some(p), Box::new(toggle)))
                    .cursor_pointer()
                    .h(scaled(LINE))
                    .w_full()
                    .px(scaled(8.))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(scaled(8.))
                    .text_size(scaled(12.5))
                    .map(|d| {
                        if selected && keyed {
                            d.bg(t.selection)
                        } else {
                            d.hover(|d| d.bg(t.hover))
                        }
                    })
                    .child(tick_box(&self.tokens, whole(ticked), false))
                    .child(div().min_w_0().truncate().child(crate::emoji::text(name)))
                    .into_any_element()
            })
            .collect()
    }
}
