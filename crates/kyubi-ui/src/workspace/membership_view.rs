// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What `membership.rs` draws: the page an invited room's panel shows in
//! the place of its timeline, and the question before a room is left or its
//! invitation declined with a reason
//! ([D280, D282](../../../../docs/architecture.md#decision-records)). What
//! this device knows of the sender is `sender_facts.rs`'s.
//!
//! The page's words about the room and the inviter are other people's, so
//! they are drawn as plain text and cut where the core cuts them (JL-8), all
//! but the user ID and the room's address, and its pictures come through the media
//! rules like any avatar. Its label names the inviter by their display name
//! alone (D92).

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, FontWeight, InteractiveElement as _, IntoElement as _, ParentElement as _, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, div,
};
use kyubi_core::membership::{LeaveNotice, Return, Words};
use kyubi_matrix::account::membership::{Invitation, MembershipAsk, shown, shown_name};
use kyubi_matrix::account::person::CutText;
use kyubi_matrix::account::rows::RoomKey;

use super::identity::Element;
use super::membership::{Question, actions};
use super::person::actions as person;
use super::questions::Answer;
use super::timeline_view::opens_person;
use super::{Workspace, id_draw};
use crate::theme::{RADIUS_CONTROL, scaled, spaced};

/// How wide the page's column gets, in pixels at 100 %.
const PAGE: f32 = 420.;

/// What the leave question says is lost, each with its name in a snapshot.
/// The core chose which hold (JL-7); this only words them.
pub(super) fn warnings(
    notice: LeaveNotice,
    members_known: bool,
) -> Vec<(&'static str, &'static str)> {
    let mut said = Vec::new();
    if notice.empties {
        said.push((
            "empties",
            "Nobody else is in this room. Once you leave, it is empty.",
        ));
    }
    if notice.last_manager {
        said.push((
            "last_manager",
            "You are its last administrator. Nobody will be left to manage it.",
        ));
    }
    if !members_known {
        said.push((
            "members_unknown",
            "Its members could not be loaded, so you may be its last administrator.",
        ));
    }
    said.push(match notice.again {
        Return::Freely => ("freely", "You can join it again at any time."),
        Return::FromAnotherRoom => (
            "from_another_room",
            "You can join it again only while you are in a room or space that lets you in.",
        ),
        Return::ByAsking => (
            "by_asking",
            "To come back, you will have to ask to join and be let in.",
        ),
        Return::ByInvitation => (
            "by_invitation",
            "To come back, you will need a new invitation.",
        ),
    });
    said
}

/// A text somebody else wrote, with a mark where it was cut.
pub(super) fn marked(text: &CutText) -> String {
    if text.cut {
        format!("{}…", text.text)
    } else {
        text.text.clone()
    }
}

/// What an ask that is out says while it waits.
pub(super) const fn waiting_text(ask: MembershipAsk) -> &'static str {
    match ask {
        MembershipAsk::Accept => "Joining…",
        MembershipAsk::Decline => "Declining…",
        MembershipAsk::Leave => "Leaving…",
        MembershipAsk::Withdraw => "Withdrawing…",
    }
}

impl Workspace {
    /// The page of a room the account is invited to, or has asked to join.
    pub(super) fn render_invitation(&self, p: u64, account: usize, room: RoomKey) -> AnyElement {
        let Some(model) = self.accounts.get(account) else {
            return div().into_any_element();
        };
        let t = &self.tokens;
        let base = format!("kyubi.panel.timeline.{p}.invitation");
        let offered = self.offers_for(account, room);
        if self.invitation_gone(account, room) {
            return self.render_invitation_gone(p, account, room, base);
        }
        let entry = Self::timeline_entry(model, room);
        let read = self.membership.invitation((account, room));
        let name = shown_name(&model.room_name(room))
            .unwrap_or_else(|| "A room without a name".to_owned());
        let heading = match (offered.accept, read.is_some_and(|i| i.space)) {
            (true, false) if self.was_let_in(account, room) => "You asked to join, and were let in",
            (true, false) => "Invitation to a room",
            (true, true) => "Invitation to a space",
            (false, _) => "You asked to join this room",
        };
        let inviter = read.and_then(|i| i.inviter.display_name());
        let label = match inviter {
            Some(who) => format!("{heading}: {name}, from {who}, for {}", model.label),
            None => format!("{heading}: {name}, for {}", model.label),
        };
        let muted = |text: SharedString| {
            div()
                .text_size(scaled(12.5))
                .text_color(t.text_muted)
                .child(crate::emoji::text(text))
        };
        let topic = entry
            .and_then(|e| e.topic.as_deref())
            .map(|topic| muted(marked(&shown(topic, Words::Topic)).into()).text_center());
        let members = read.and_then(|i| i.members).map(|count| {
            muted(
                match count {
                    1 => "1 member".to_owned(),
                    n => format!("{n} members"),
                }
                .into(),
            )
        });
        let column = div()
            .id(SharedString::from(format!("invitation-{p}")))
            .role(Role::Group)
            .aria_label(label)
            .accessibility_id(base.clone())
            .w_full()
            .max_w(scaled(PAGE))
            .flex()
            .flex_col()
            .items_center()
            .gap(scaled(10.))
            .child(muted(heading.into()))
            .child(
                self.room_avatar(
                    account,
                    room,
                    entry.map_or_default(|e| e.face),
                    &name,
                    64.,
                    Element::TitleBarAvatar,
                )
                .debug_selector(|| format!("invitation-{p}-avatar")),
            )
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
            .children(topic)
            .children(members)
            .children(read.map(|read| self.render_inviter(p, account, room, read)))
            .children(read.map(|read| self.sender_facts(p, (account, room), read)))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .justify_center()
                    .gap(scaled(6.))
                    .text_size(scaled(12.5))
                    .child(div().text_color(t.text_muted).child("For your account"))
                    .child(self.account_avatar(account, 18., Element::TitleBarAvatar))
                    .child(
                        div()
                            .font_weight(FontWeight::BOLD)
                            .child(id_draw::name_or_id(
                                model.drawn_name(),
                                model.drawn_id().is_some(),
                            )),
                    ),
            )
            // The question before a decline stands in place of the buttons.
            .child(match self.render_leaving(p, "timeline") {
                Some(question) => div().w_full().child(question),
                None => self.render_invitation_buttons(p, account, room, &base),
            });
        let page = crate::scroll::scrolled(
            format!("invitation-page-{p}"),
            div().flex_1().min_h_0(),
            div()
                .id("page")
                .p(scaled(20.))
                .flex()
                .flex_col()
                .items_center()
                // In the middle of a tall panel, from the top of a short one.
                .child(div().flex_1())
                .child(column)
                .child(div().flex_1()),
        );
        match self.membership.scroll_of(p, (account, room)) {
            Some(handle) => page.track(handle).into_any_element(),
            None => page.into_any_element(),
        }
    }

    /// The page once the invitation was taken back, or answered from
    /// another device. The panel's tab and header still name the room.
    fn render_invitation_gone(
        &self,
        p: u64,
        account: usize,
        room: RoomKey,
        base: String,
    ) -> AnyElement {
        const GONE: &str = "This invitation is no longer there";
        const WHY: &str = "It was taken back, or answered from another device.";
        let sending = self.membership.sent((account, room)).map(waiting_text);
        div()
            .id(SharedString::from(format!("invitation-{p}")))
            .role(Role::Group)
            .aria_label(format!("{GONE}. {WHY}"))
            .accessibility_id(base)
            .flex_1()
            .min_h_0()
            .p(scaled(20.))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(scaled(6.))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(scaled(14.))
                    .child(sending.unwrap_or(GONE)),
            )
            .when(sending.is_none(), |d| {
                d.child(
                    div()
                        .text_size(scaled(12.5))
                        .text_color(self.tokens.text_muted)
                        .child(WHY),
                )
            })
            // A question that was open keeps the keys until it is closed.
            .children(self.render_leaving(p, "timeline"))
            .into_any_element()
    }

    /// Who invited the account, and why.
    fn render_inviter(
        &self,
        p: u64,
        account: usize,
        room: RoomKey,
        read: &Invitation,
    ) -> gpui::Div {
        let t = &self.tokens;
        let person = &read.inviter;
        let who = person.user;
        let person = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .justify_center()
            .gap(scaled(6.))
            .text_size(scaled(13.))
            .child(opens_person(
                div()
                    .id(SharedString::from(format!("invitation-{p}-inviter-avatar")))
                    .child(self.person_avatar(account, room, person.face, &person.name, 22., None)),
                p,
                Some(who),
            ))
            .child(opens_person(
                div()
                    .id(SharedString::from(format!("invitation-{p}-inviter")))
                    .debug_selector(|| format!("invitation-{p}-inviter"))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(id_draw::name_or_id(&person.name, person.id.is_none())),
                p,
                Some(who),
            ))
            .children(person.id.as_deref().map(|id| {
                div()
                    .text_size(scaled(11.5))
                    .text_color(t.text_muted)
                    .child(id_draw::name_or_id(id, true))
            }))
            .child(if read.direct {
                "invited you to a direct chat"
            } else {
                "invited you"
            });
        let reason = read.reason.as_ref().map(|reason| {
            div()
                .max_w_full()
                .px(scaled(11.))
                .py(spaced(7.))
                .rounded(RADIUS_CONTROL)
                .bg(t.surface_raised)
                .text_size(scaled(13.))
                .child(crate::emoji::text(marked(reason)))
        });
        div()
            .max_w_full()
            .flex()
            .flex_col()
            .items_center()
            .gap(scaled(8.))
            .child(person)
            .children(reason)
    }

    /// The page's buttons: what the core offers, or what is out.
    fn render_invitation_buttons(
        &self,
        p: u64,
        account: usize,
        room: RoomKey,
        base: &str,
    ) -> gpui::Div {
        let row = div()
            .pt(spaced(6.))
            .flex()
            .flex_row()
            .flex_wrap()
            .justify_center()
            .gap(scaled(8.));
        if let Some(ask) = self.membership.sent((account, room)) {
            return row.child(self.waiting(format!("{base}.sending"), waiting_text(ask)));
        }
        let offered = self.offers_for(account, room);
        // A direct chat's history is never open to everyone (D730).
        let direct = self
            .membership
            .invitation((account, room))
            .is_some_and(|read| read.direct);
        row.when(offered.accept, |d| {
            d.child(self.text_button(
                p,
                format!("{base}.accept"),
                "Accept",
                true,
                Box::new(actions::AcceptInvitation),
            ))
        })
        .when(offered.decline, |d| {
            d.child(self.text_button(
                p,
                format!("{base}.decline"),
                "Decline",
                false,
                Box::new(actions::DeclineInvitation),
            ))
            .child(self.text_button(
                p,
                format!("{base}.decline_why"),
                "Decline with a reason…",
                false,
                Box::new(actions::DeclineWithReason),
            ))
        })
        .when(self.membership.invitation((account, room)).is_some(), |d| {
            d.child(self.text_button(
                p,
                format!("{base}.profile"),
                "Show profile",
                false,
                Box::new(person::Open::default()),
            ))
        })
        .when(offered.withdraw, |d| {
            d.child(self.text_button(
                p,
                format!("{base}.withdraw"),
                "Withdraw request",
                false,
                Box::new(actions::WithdrawRequest),
            ))
        })
        .when(!direct, |d| {
            d.child(self.text_button(
                p,
                format!("{base}.preview"),
                "Preview",
                false,
                Box::new(super::room_preview::actions::Open),
            ))
        })
    }

    /// A line that says what a request is doing.
    pub(super) fn waiting(&self, id: String, text: &'static str) -> AnyElement {
        div()
            .id(SharedString::from(id.clone()))
            .role(Role::Status)
            .aria_label(text)
            .accessibility_id(id)
            .py(spaced(5.))
            .text_size(scaled(12.5))
            .text_color(self.tokens.text_muted)
            .child(text)
            .into_any_element()
    }

    /// The question before a room is left or its invitation declined, in the
    /// panel `p` of view `view` it was asked from.
    pub(super) fn render_leaving(&self, p: u64, view: &str) -> Option<AnyElement> {
        let question = self.membership.question(p)?;
        let (account, room) = question.at;
        let model = self.accounts.get(account)?;
        let base = format!("kyubi.panel.{view}.{p}.leaving");
        let name = Self::timeline_entry(model, room).map_or_else(String::new, |e| e.name.clone());
        let declines = question.ask == MembershipAsk::Decline;
        let title = if declines {
            format!("Decline the invitation to {name}?")
        } else {
            format!("Leave {name}?")
        };
        let lines: Vec<&'static str> = match question.state {
            Question::Asked {
                notice: Some((notice, members_known)),
            } => warnings(notice, members_known)
                .into_iter()
                .map(|(_, text)| text)
                .collect(),
            Question::Asked { notice: None } | Question::Reading | Question::Leaving => Vec::new(),
        };
        let mut answers = Vec::new();
        if matches!(question.state, Question::Asked { .. }) {
            answers.push(Answer::strong(
                "confirm",
                if declines { "Decline" } else { "Leave" }.to_owned(),
                actions::leave_question::Confirm,
            ));
        }
        let cancel = actions::leave_question::Cancel;
        let waiting = match question.state {
            Question::Asked { .. } => None,
            Question::Reading => Some("Checking the room…"),
            Question::Leaving => Some(waiting_text(question.ask)),
        };
        answers.push(if matches!(question.state, Question::Leaving) {
            Answer::plain("cancel", "Close".to_owned(), cancel)
        } else {
            Answer::cancel(cancel)
        });
        let label = format!("{title} As {}. {}", model.label, lines.join(" "));
        Some(
            self.question(Role::AlertDialog, &base, label)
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
                .children(lines.into_iter().map(|line| self.question_note(line)))
                .children(waiting.map(|text| self.waiting(format!("{base}.sending"), text)))
                .children(question.field().map(|field| self.render_reason(field)))
                .child(self.answers(p, &base, answers, &[]))
                .into_any_element(),
        )
    }
}
