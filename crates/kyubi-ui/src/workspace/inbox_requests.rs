// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The inbox's tab of requests to join
//! ([D437, D742](../../../../docs/architecture.md#decision-records);
//! [ui-and-keyboard.md, The inbox](../../../../docs/ui-and-keyboard.md#the-inbox);
//! [verification.md §110](../../../../docs/verification.md#110-the-inbox)).
//!
//! One row for each person who asks to join a room that an account of the
//! window's profile may answer for, whatever is muted. The lists are those of
//! `requests.rs`, in its order: a room that several accounts are in stands
//! once, under the account that may do the most there (IB-33). An answer goes the one
//! way acts on people go (`acting.rs`, D470), whose question is drawn in the
//! inbox. How many wait is the core's sum (IB-32).
//!
//! Names and reasons are strangers' text: they are drawn on one line, as
//! plain text, and are in no log.

use gpui::{
    AnyElement, AnyView, App, AppContext as _, Context, Div, FontWeight, InteractiveElement as _,
    IntoElement as _, ParentElement as _, SharedString, StatefulInteractiveElement as _,
    Styled as _, Window, div,
};
use gpui_component::tooltip::Tooltip;
use kyubi_core::inbox::Tab;
use kyubi_core::moderation::Act;
use kyubi_matrix::account::requests::Request;
use kyubi_matrix::account::rows::UserKey;

use super::inbox::{Line, Place};
use super::navigator_view::{Tip, id_ranges};
use super::people::label_of;
use super::{Workspace, id_draw, labels};
use crate::assets::MONO;
use crate::notify::actions::{LetIn, Select, TurnDown};
use crate::theme::scaled;
use crate::views::ViewKind;

/// The reason somebody gives, on one line; `None` where they gave none.
pub(super) fn reason_of(asks: &Request) -> Option<String> {
    let reason = asks.reason.as_deref()?;
    let end = if asks.cut { "…" } else { "" };
    Some(format!("{}{end}", reason.replace(char::is_whitespace, " ")))
}

/// A tooltip that says `text`, with the ID of who asks as every tooltip draws
/// one (D123, D124, D130).
fn asker_tip(text: &str, id: &str) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let drawn = id_draw::tip_text(text, &id_ranges(text, &[id]));
    move |window, cx| {
        let drawn = drawn.clone();
        let tip =
            Tooltip::element(move |_, _| id_draw::styled(drawn.clone(), &[])).build(window, cx);
        cx.new(|_| Tip(tip)).into()
    }
}

impl Workspace {
    /// How many ask to join each room, and, while the tab is shown, its
    /// rows. Under a room of which not everybody is listed stands a row that
    /// opens its whole list.
    pub(super) fn request_lines(&self) -> (Vec<usize>, Vec<Line>) {
        let lists = self.requests();
        let totals = lists.iter().map(|(_, list)| list.total).collect();
        if self.inbox.tab() != Tab::Requests {
            return (totals, Vec::new());
        }
        let mut lines = Vec::new();
        for (account, list) in lists {
            let at = (account, list.room);
            lines.extend(list.people.iter().map(|asks| Line::Request {
                at,
                user: asks.person.user,
                shared: (list.shared, asks.shared),
                time: asks.at,
            }));
            let more = list.total.saturating_sub(list.people.len());
            if more > 0 {
                lines.push(Line::More { at, more });
            }
        }
        (totals, lines)
    }

    /// Whether the inbox is on screen with the tab of requests.
    pub(super) fn inbox_lists_requests(&self) -> bool {
        self.inbox.tab() == Tab::Requests
            && self
                .layout
                .find(ViewKind::Notifications.key())
                .is_some_and(|panel| self.on_screen(panel))
    }

    /// Who asks in the inbox's selected row, and which account may answer in
    /// which room.
    pub(super) fn asker_in_inbox(&self) -> Option<(Place, UserKey)> {
        match self.inbox_line()? {
            Line::Request { at, user, .. } => Some((at, user)),
            _ => None,
        }
    }

    /// `notifications::LetIn`, `TurnDown` and `BanAsker`: `act` on who asks
    /// in the selected row, asked first where the core wants it.
    pub(super) fn answer_in_inbox(
        &mut self,
        act: Act,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let (at, user) = match self.chosen_line() {
            Ok(Line::Request { at, user, .. }) => (at, user),
            Ok(_) => {
                return self.refuse_in_inbox("Refused: nobody asks to join in that row", cx);
            }
            Err(why) => return self.refuse_in_inbox(why, cx),
        };
        // The question is drawn in the focused panel.
        self.open_inbox(window, cx);
        self.answer_requests(at.0, act, &[(at.1, user)], window, cx);
    }

    /// What a request says to a screen reader, and what it draws: who, over
    /// which room and why, then the answers the account may give. A ban is in
    /// the menu.
    pub(super) fn request_row(
        &self,
        p: u64,
        key: u64,
        line: Line,
    ) -> Option<(String, Vec<AnyElement>)> {
        let Line::Request { at, user, time, .. } = line else {
            return None;
        };
        let (account, room) = at;
        let asks = self.request_of(at, user)?;
        let model = self.accounts.get(account)?;
        let place = self.inbox_entry(at).map_or("", |entry| entry.name.as_str());
        let reason = reason_of(asks);
        let t = &self.tokens;
        let said = labels::row_head(
            &label_of(&asks.person),
            Some(time),
            &format!("asks to join {place}"),
        );
        let said = match &reason {
            Some(reason) => format!("{said}, reason: {reason}, {}", model.label),
            None => format!("{said}, {}", model.label),
        };
        let part = |name: &str| format!("inbox-{p}-asks-{key}-{}-{name}", user.0);
        let mut body = Vec::from_iter(self.inbox_account(p, key, account));
        body.push(
            self.linked_avatar(
                (account, room),
                asks.person.face,
                &asks.person.name,
                26.,
                true,
            )
            .flex_none()
            .into_any_element(),
        );
        let tip = match &reason {
            Some(reason) => format!(
                "{} \u{b7} {}\n{reason}",
                asks.person.name,
                asks.person.user_id()
            ),
            None => format!("{} \u{b7} {}", asks.person.name, asks.person.user_id()),
        };
        body.push(
            div()
                .id(SharedString::from(part("words")))
                .debug_selector(|| part("words"))
                .tooltip(asker_tip(&tip, asks.person.user_id()))
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(scaled(1.))
                .child(self.asker_line(asks))
                .child(self.asked_line(place, reason))
                .into_any_element(),
        );
        body.extend(labels::lately(time).map(|time| {
            div()
                .flex_none()
                .font_family(MONO)
                .text_size(scaled(11.))
                .text_color(t.text_muted)
                .child(time)
                .into_any_element()
        }));
        let row = Select {
            room: Some(key),
            user: Some(user.0),
            ..Select::default()
        };
        let id = |name: &str| {
            format!(
                "kyubi.panel.notifications.{p}.room.{key}.asks.{}.{name}",
                user.0
            )
        };
        if asks.lets_in {
            let select = row.clone();
            body.push(self.inbox_row_button(p, id("let_in"), "Let in", select, Box::new(LetIn)));
        }
        if asks.turns_down {
            body.push(self.inbox_row_button(
                p,
                id("turn_down"),
                "Turn down",
                row,
                Box::new(TurnDown),
            ));
        }
        Some((said, body))
    }

    /// The first line of a request: the person's name in their colour, and
    /// their user ID.
    fn asker_line(&self, asks: &Request) -> Div {
        let t = &self.tokens;
        let person = &asks.person;
        let own = t.hashed(person.face.seed);
        let line = div().flex().flex_row().items_center().gap(scaled(6.));
        let id = |ink| {
            div()
                .min_w_0()
                .truncate()
                .font_family(MONO)
                .text_size(scaled(11.))
                .text_color(ink)
                .child(id_draw::styled(id_draw::draw_id(person.user_id()), &[]))
        };
        match person.display_name() {
            Some(name) => line
                .child(
                    div()
                        .flex_none()
                        .max_w(gpui::relative(0.6))
                        .truncate()
                        .text_size(scaled(13.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(own)
                        .child(crate::emoji::text(name.replace(['\n', '\r'], " "))),
                )
                .child(id(t.text_muted)),
            None => line.child(id(own)),
        }
    }

    /// The second line: the room, and the reason as the person wrote it.
    fn asked_line(&self, place: &str, reason: Option<String>) -> Div {
        let t = &self.tokens;
        div()
            .h(scaled(16.))
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(5.))
            .text_size(scaled(12.))
            .text_color(t.text_muted)
            .child(div().flex_none().child("asks to join"))
            .child(
                div()
                    .flex_none()
                    .max_w(gpui::relative(0.4))
                    .truncate()
                    .font_weight(FontWeight::MEDIUM)
                    .child(crate::emoji::text(place.to_owned())),
            )
            .children(reason.map(|reason| {
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(t.text)
                    .child(crate::emoji::text(format!("\u{201c}{reason}\u{201d}")))
            }))
    }
}
