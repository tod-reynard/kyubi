// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What `knocking.rs` draws: the question before a request to join is sent,
//! and the page a panel shows of a room the account has asked to join, in
//! the place of its timeline
//! ([D740, D741](../../../../docs/architecture.md#decision-records)).

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, FontWeight, InteractiveElement as _, IntoElement as _, ParentElement as _, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, div,
};
use kyubi_core::knocking::{Outcome, shown_reason};
use kyubi_matrix::account::membership::{MembershipAsk, shown_name};
use kyubi_matrix::account::rows::RoomKey;

use super::identity::Element;
use super::knocking::actions;
use super::membership::actions::WithdrawRequest;
use super::questions::Answer;
use super::{Workspace, id_draw};
use crate::theme::{RADIUS_CONTROL, scaled};

/// How wide the page's column gets, in pixels at 100 %.
const PAGE: f32 = 420.;

/// What the question says of what the room learns.
const SEEN: &str = "Everyone in the room can see your user ID, your name, your picture and the \
                    reason. The request is not encrypted, and it stays in the room's history even \
                    if you withdraw it.";

/// What the page says of a request that came to an end; `None` where the
/// room has a page of its own again.
const fn ended_text(outcome: Outcome) -> Option<(&'static str, &'static str)> {
    match outcome {
        Outcome::TurnedDown => Some((
            "Your request to join was turned down",
            "You can ask again, for example with another reason.",
        )),
        Outcome::Banned => Some((
            "Your request to join was turned down",
            "This account was banned from the room, so it cannot ask again.",
        )),
        Outcome::Withdrawn => Some((
            "You withdrew your request to join",
            "The room keeps it in its history.",
        )),
        Outcome::Ended => Some((
            "Your request to join does not wait any more",
            "It was turned down, or withdrawn on another device.",
        )),
        Outcome::LetIn | Outcome::Joined => None,
    }
}

/// A room's name in a sentence of kyubi's own: without what reorders text,
/// which would turn the rest of the sentence around, and cut as names are.
fn plain_name(name: &str) -> Option<String> {
    shown_reason(name).and_then(|name| shown_name(&name.text))
}

impl Workspace {
    /// What a panel shows of a room the account has yet to join: its
    /// request, what became of that, or the invitation.
    pub(super) fn render_not_joined(&self, p: u64, account: usize, room: RoomKey) -> AnyElement {
        if self.offers_for(account, room).withdraw {
            return self.render_waiting_request(p, account, room);
        }
        if self.invitation_gone(account, room)
            && let Some(answered) = self.knocking.answered((account, room))
            && let Some((heading, about)) = ended_text(answered.outcome)
        {
            let reason = answered.reason.clone();
            let again = answered.outcome != Outcome::Banned;
            return self.render_ended_request(p, (heading, about), reason, again);
        }
        self.render_invitation(p, account, room)
    }

    /// The page's frame: a column in the middle of a tall panel, from the
    /// top of a short one.
    fn request_page(p: u64, column: impl gpui::IntoElement) -> AnyElement {
        crate::scroll::scrolled(
            format!("request-page-{p}"),
            div().flex_1().min_h_0(),
            div()
                .id("page")
                .p(scaled(20.))
                .flex()
                .flex_col()
                .items_center()
                .child(div().flex_1())
                .child(column)
                .child(div().flex_1()),
        )
        .into_any_element()
    }

    fn request_column(p: u64, base: String, label: String) -> gpui::Stateful<gpui::Div> {
        div()
            .id(SharedString::from(format!("request-{p}")))
            .role(Role::Group)
            .aria_label(label)
            .accessibility_id(base)
            .w_full()
            .max_w(scaled(PAGE))
            .flex()
            .flex_col()
            .items_center()
            .gap(scaled(10.))
    }

    /// The page of a room that has yet to answer.
    fn render_waiting_request(&self, p: u64, account: usize, room: RoomKey) -> AnyElement {
        const HEADING: &str = "You asked to join this room";
        const ABOUT: &str = "Someone who may let people in has to answer. You can close this and \
                             go on; the status bar says when there is an answer.";
        let Some(model) = self.accounts.get(account) else {
            return div().into_any_element();
        };
        let t = &self.tokens;
        let base = format!("kyubi.panel.timeline.{p}.request");
        let entry = Self::timeline_entry(model, room);
        let name = plain_name(&model.room_name(room))
            .unwrap_or_else(|| "A room without a name".to_owned());
        let muted = |text: SharedString| {
            div()
                .max_w_full()
                .text_center()
                .text_size(scaled(12.5))
                .text_color(t.text_muted)
                .child(crate::emoji::text(text))
        };
        let sending = self.membership.sent((account, room)) == Some(MembershipAsk::Withdraw);
        let column = Self::request_column(
            p,
            base.clone(),
            format!("{HEADING}: {name}, for {}. {ABOUT}", model.label),
        )
        .child(muted(HEADING.into()))
        .child(self.room_avatar(
            account,
            room,
            entry.map_or_default(|e| e.face),
            &name,
            64.,
            Element::TitleBarAvatar,
        ))
        .child(
            div()
                .max_w_full()
                .text_center()
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(scaled(18.))
                .child(crate::emoji::text(name)),
        )
        .children(entry.map(|e| {
            div()
                .max_w_full()
                .text_size(scaled(11.5))
                .text_color(t.text_muted)
                .child(id_draw::name_or_id(&e.address, true))
        }))
        .child(muted(ABOUT.into()))
        .child(if sending {
            muted("Withdrawing…".into())
                .id(SharedString::from(format!("request-{p}-sending")))
                .role(Role::Status)
                .aria_label("Withdrawing…")
                .accessibility_id(format!("{base}.sending"))
                .into_any_element()
        } else {
            self.text_button(
                p,
                format!("{base}.withdraw"),
                "Withdraw request",
                false,
                Box::new(WithdrawRequest),
            )
        });
        Self::request_page(p, column)
    }

    /// The page of a room whose request came to an end. The account's list
    /// has the room no more, so it has no name here.
    fn render_ended_request(
        &self,
        p: u64,
        (heading, about): (&'static str, &'static str),
        reason: Option<String>,
        again: bool,
    ) -> AnyElement {
        let t = &self.tokens;
        let base = format!("kyubi.panel.timeline.{p}.request");
        let column = Self::request_column(p, base.clone(), format!("{heading}. {about}"))
            .child(
                div()
                    .text_center()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(scaled(14.))
                    .child(heading),
            )
            .children(reason.map(|reason| {
                div()
                    .max_w_full()
                    .max_h(scaled(120.))
                    .overflow_hidden()
                    .px(scaled(11.))
                    .py(scaled(7.))
                    .rounded(RADIUS_CONTROL)
                    .bg(t.surface_raised)
                    .text_size(scaled(13.))
                    .child(crate::emoji::text(reason))
            }))
            .child(
                div()
                    .text_center()
                    .text_size(scaled(12.5))
                    .text_color(t.text_muted)
                    .child(about),
            )
            .when(again, |d| {
                d.child(self.text_button(
                    p,
                    format!("{base}.again"),
                    "Ask again…",
                    false,
                    Box::new(actions::AskToJoin),
                ))
            });
        Self::request_page(p, column)
    }

    /// The question before a request to join is sent, in the panel `p` of
    /// view `view` it was asked from.
    pub(super) fn render_knock(&self, p: u64, view: &str) -> Option<AnyElement> {
        let question = self.knocking.question(p)?;
        let model = self.accounts.get(question.account)?;
        let base = format!("kyubi.panel.{view}.{p}.knock");
        let title = question.name.as_deref().and_then(plain_name).map_or_else(
            || "Ask to join this room?".to_owned(),
            |name| format!("Ask to join {name}?"),
        );
        let cancel = actions::question::Cancel;
        let answers = if question.sending {
            vec![Answer::plain("cancel", "Close".to_owned(), cancel)]
        } else {
            vec![
                Answer::strong(
                    "confirm",
                    "Ask to join".to_owned(),
                    actions::question::Confirm,
                ),
                Answer::cancel(cancel),
            ]
        };
        let label = format!("{title} As {}. {SEEN}", model.label);
        Some(
            self.question(Role::Dialog, &base, label)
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
                        .text_color(self.tokens.text_muted)
                        .child("as")
                        .child(id_draw::name_or_id(
                            model.drawn_name(),
                            model.drawn_id().is_some(),
                        )),
                )
                .child(self.question_note(SEEN))
                .child(self.add_field("Reason (optional)", "KnockReason", &question.reason))
                .when(question.sending, |d| {
                    d.child(
                        self.question_note("Asking…")
                            .id(SharedString::from(format!("knock-{p}-sending")))
                            .role(Role::Status)
                            .aria_label("Asking…")
                            .accessibility_id(format!("{base}.sending")),
                    )
                })
                .child(self.answers(p, &base, answers, &[]))
                .into_any_element(),
        )
    }
}
