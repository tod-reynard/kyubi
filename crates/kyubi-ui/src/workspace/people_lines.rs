// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! People as the lines of a short list, as the tooltips of a message's
//! readers and of its reactions have them (D704): the avatar, the display
//! name in the person's colour and the user ID after it, fainter (D123),
//! and at the end when they did it. A line is made while its panel is
//! drawn and holds all it needs, so a tooltip draws it later without the
//! workspace.

use gpui::prelude::*;
use gpui::{Div, FontWeight, Hsla, Rems, StyledText, div, relative};
use kyubi_matrix::account::rows::{Person, RoomKey};

use super::Workspace;
use super::avatars::Portrait;
use super::head_line;
use super::id_draw::{self, Drawn};
use super::identity::Element;
use super::people::plain_name;
use super::whole_time;
use crate::assets::MONO;
use crate::theme::{Tokens, scaled};

/// How many people a tooltip draws before it counts the rest.
pub(super) const DRAWN: usize = 10;

/// An avatar's diameter, in design pixels.
const FACE: f32 = 18.;

/// The text sizes of the names, of the user IDs and of the times.
const NAMES: f32 = 12.5;
const IDS: f32 = 10.5;
const TIMES: f32 = 10.5;

/// The widest a list is drawn in a tooltip, in design pixels.
pub(super) const WIDEST: f32 = 400.;

/// One person's line.
#[derive(Clone)]
pub(super) struct PersonLine {
    portrait: Portrait,
    /// The display name, or the user ID of one without.
    name: Drawn,
    /// The user ID after a display name.
    id: Option<Drawn>,
    /// Where each line's baseline is, below its top.
    baseline: Rems,
    /// The person's identity colour, where names have one.
    colour: Option<Hsla>,
    /// When they did it.
    when: Option<String>,
    /// An ID for that time and all of it, for its tooltip in a list that
    /// stays.
    whole: Option<(String, u64)>,
}

impl PersonLine {
    /// The line whose time has a tooltip with the whole of `at`: `id` is the
    /// time's own in the window.
    pub(super) fn timed(mut self, id: String, at: Option<u64>) -> Self {
        self.whole = at.map(|at| (id, at));
        self
    }

    /// The line drawn, its time at the end of the whole width.
    pub(super) fn drawn(&self, t: &Tokens) -> Div {
        // A user ID never breaks (D130): one that does not fit beside the
        // name goes under it whole.
        let part = |text: &Drawn, name: &str| {
            id_draw::wrapped_on(text, &[], name, Some(self.baseline)).max_w(relative(1.))
        };
        div()
            .flex()
            .flex_row()
            .items_start()
            .line_height(scaled(head_line::LINE))
            .gap(scaled(8.))
            .child(self.portrait.drawn(FACE))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap_x(scaled(6.))
                    .child(
                        part(&self.name, "person-name")
                            .text_size(scaled(NAMES))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(self.colour.unwrap_or(t.text)),
                    )
                    .children(self.id.as_ref().map(|id| {
                        part(id, "person-id")
                            .text_size(scaled(IDS))
                            .text_color(t.text_muted)
                    })),
            )
            .children(self.when.clone().map(|when| {
                let drawn = div()
                    .flex_none()
                    .ml(scaled(8.))
                    .font_family(MONO)
                    .text_size(scaled(TIMES))
                    .text_color(t.text_muted)
                    .child(head_line::on_baseline(
                        StyledText::new(when),
                        self.baseline,
                        || "person-when".to_owned(),
                    ));
                match &self.whole {
                    Some((id, at)) => {
                        whole_time::timed(drawn, id.clone(), "Read", Some(*at)).into_any_element()
                    }
                    None => drawn.into_any_element(),
                }
            }))
    }
}

/// `lines` under each other, and how many more there are.
pub(super) fn list(lines: &[PersonLine], more: usize, t: &Tokens) -> Div {
    let rest = match (more, lines.is_empty()) {
        (0, _) => None,
        (1, true) => Some("1 person".to_owned()),
        (more, true) => Some(format!("{more} people")),
        (more, false) => Some(format!("and {more} more")),
    };
    div()
        .flex()
        .flex_col()
        .gap(scaled(4.))
        .children(lines.iter().map(|line| line.drawn(t)))
        .children(rest.map(|rest| {
            div()
                .text_size(scaled(NAMES))
                .text_color(t.text_muted)
                .child(crate::emoji::text(rest))
        }))
}

impl Workspace {
    /// The line of `person` in `room` as `account` sees them, who did what
    /// the list is of at `when`.
    pub(super) fn person_line(
        &self,
        (account, room): (usize, RoomKey),
        person: &Person,
        when: Option<String>,
    ) -> PersonLine {
        let name = plain_name(&person.name);
        let whole = |id: &str| id_draw::tip_text(id, std::slice::from_ref(&(0..id.len())));
        let (name, id) = match &person.id {
            Some(id) if name.is_empty() => (whole(id), None),
            Some(id) => (id_draw::draw_ids(&name, &[]), Some(whole(id))),
            None => (whole(&person.name), None),
        };
        PersonLine {
            portrait: self.person_portrait(account, room, person.face, &person.name),
            name,
            id,
            baseline: self.head_baseline.below_top(),
            // One known by their user ID alone has it in their colour.
            colour: self.identity(Element::TimelineNames, person.face.seed),
            when,
            whole: None,
        }
    }

    /// The line of `account` itself.
    pub(super) fn own_line(&self, account: usize) -> PersonLine {
        PersonLine {
            portrait: self.account_portrait(account),
            name: id_draw::draw_ids("You", &[]),
            id: None,
            baseline: self.head_baseline.below_top(),
            colour: None,
            when: None,
            whole: None,
        }
    }
}
