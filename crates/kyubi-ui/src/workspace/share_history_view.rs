// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What `share_history.rs` draws: the question before a room's older
//! messages are shared with somebody, and the notice of those that somebody
//! offers
//! ([D1100, D1101](../../../../docs/architecture.md#decision-records)).

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, Div, FontWeight, InteractiveElement as _, IntoElement as _, ParentElement as _,
    Role, SharedString, StatefulInteractiveElement as _, Styled as _, div,
};
use kyubi_core::history_share::{KnownAs, Mentions, OfferPhase, SameName};
use kyubi_matrix::account::history_share::offers::OfferedHistory;
use kyubi_matrix::account::rows::RoomKey;

use super::acting::counted;
use super::knocking_view::plain_name;
use super::navigator_view::id_wrap;
use super::questions::Answer;
use super::share_history::{Question, actions};
use super::{Workspace, id_draw};
use crate::assets::MONO;
use crate::theme::scaled;

/// What the question says goes, and that it can't be undone.
const GOES: &str = "They can then read the messages and files, and any encrypted name or topic, \
                    from the times when the room was open to new members, as far as this computer \
                    has the keys. You can't take this back.";

/// What the question says of the other side: some apps drop a share that came
/// without an invitation, and tell nobody.
const THEIR_APP: &str = "Their app has to ask them first, as Kyubi does. Some apps ignore it \
                         without a word.";

/// What the notice says an approval trusts the person with (D1102).
const TRUSTS: &str = "Only their word says who wrote these messages. Each one will show that they \
                      shared its key.";

/// What is unusual about sharing with a person, a sentence each, the
/// weightiest first.
pub(super) fn unusual(mentions: &Mentions) -> Vec<String> {
    let mut lines = Vec::new();
    if mentions.replaced {
        lines.push(REPLACED.to_owned());
    }
    match mentions.same_name {
        SameName::Nobody => {}
        SameName::Somebody => lines.push(
            "Somebody else in the room has the same name. Make sure that this is the right user \
             ID."
            .to_owned(),
        ),
        SameName::NotRead => lines.push(
            "Kyubi could not check whether somebody else in the room has the same name. Make sure \
             that this is the right user ID."
                .to_owned(),
        ),
    }
    let left_out = |count: usize, why: &str| {
        let devices = counted(count, "device", "devices");
        let verb = if count == 1 { "gets" } else { "get" };
        format!("{devices} of theirs {verb} nothing, because {why}.")
    };
    if mentions.not_signed > 0 {
        let why = if mentions.not_signed == 1 {
            "they have not verified it"
        } else {
            "they have not verified them"
        };
        lines.push(left_out(mentions.not_signed, why));
    }
    if mentions.blocked > 0 {
        let why = if mentions.blocked == 1 {
            "you blocked it"
        } else {
            "you blocked them"
        };
        lines.push(left_out(mentions.blocked, why));
    }
    lines
}

/// What is said of somebody whose identity is not the first one seen.
const REPLACED: &str = "Their identity is not the one Kyubi first saw. Ask them, in another way \
                        than this room, whether they reset it.";

/// What is said of somebody the user has not compared keys with.
const NOT_VERIFIED: &str = "You have not verified them.";

/// What a notice says of whom it is from.
const fn known_text(known: KnownAs) -> &'static str {
    match known {
        KnownAs::Verified => "You have verified them.",
        KnownAs::NotVerified => NOT_VERIFIED,
        KnownAs::Replaced => REPLACED,
    }
}

impl Workspace {
    pub(super) fn sharing_title(text: String) -> Div {
        div()
            .font_weight(FontWeight::SEMIBOLD)
            .text_size(scaled(14.))
            .child(crate::emoji::text(text))
    }

    /// A person's user ID, which is drawn only (D92).
    pub(super) fn sharing_id(&self, id: &str, name: &str) -> Div {
        id_wrap(id, &[id], name)
            .font_family(MONO)
            .text_size(scaled(12.))
            .text_color(self.tokens.text_muted)
    }

    fn sharing_warnings(&self, lines: Vec<String>) -> Vec<Div> {
        lines
            .into_iter()
            .map(|line| {
                div()
                    .min_w_0()
                    .text_size(scaled(12.5))
                    .text_color(self.tokens.warning)
                    .child(line)
            })
            .collect()
    }

    /// Something that is under way in the card `base`, for screen readers
    /// too.
    pub(super) fn sharing_status(&self, base: &str, text: &'static str) -> AnyElement {
        self.question_note(text)
            .id(SharedString::from(format!("{base}-status")))
            .role(Role::Status)
            .aria_label(text)
            .accessibility_id(format!("{base}.status"))
            .into_any_element()
    }

    /// The question before older messages are shared, in the panel `p` of
    /// view `view` it was asked from.
    pub(super) fn render_sharing(&self, p: u64, view: &str) -> Option<AnyElement> {
        let question: &Question = self.share_history.question(p)?;
        let model = self.accounts.get(question.account)?;
        let base = format!("kyubi.panel.{view}.{p}.share_history");
        let room = Self::timeline_entry(model, question.room)
            .and_then(|entry| plain_name(&entry.name))
            .unwrap_or_else(|| "this room".to_owned());
        let person = question.name.as_deref().and_then(plain_name);
        let person = person.unwrap_or_else(|| "this person".to_owned());
        let title = format!("Share the older messages of {room} with {person}?");
        let warnings = unusual(&question.mentions);
        let unverified = question.mentions.not_verified && !question.mentions.replaced;
        let label = [
            title.clone(),
            format!("As {}.", model.label),
            warnings.join(" "),
            GOES.to_owned(),
            THEIR_APP.to_owned(),
            if unverified { NOT_VERIFIED } else { "" }.to_owned(),
        ];
        let label: Vec<String> = label.into_iter().filter(|part| !part.is_empty()).collect();
        let answers = if question.sending {
            vec![Answer::plain("cancel", "Close".to_owned(), actions::Cancel)]
        } else {
            vec![
                Answer::strong("confirm", "Share".to_owned(), actions::Confirm),
                Answer::cancel(actions::Cancel),
            ]
        };
        Some(
            self.question(Role::AlertDialog, &base, label.join(" "))
                .child(Self::sharing_title(title))
                .child(self.sharing_id(&question.user_id, &format!("{base}-id")))
                .children(self.several_accounts().then(|| {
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
                        ))
                }))
                .children(self.sharing_warnings(warnings))
                .child(self.question_note(GOES))
                .child(self.question_note(THEIR_APP))
                .children(unverified.then(|| self.question_note(NOT_VERIFIED)))
                .when(question.sending, |d| {
                    d.child(self.sharing_status(&base, "Sharing the keys…"))
                })
                .child(self.answers(p, &base, answers, &[]))
                .into_any_element(),
        )
    }

    /// The notices of what others offer in (account, room), in panel `p`.
    pub(super) fn render_offered_history(
        &self,
        p: u64,
        account: usize,
        room: RoomKey,
    ) -> Vec<AnyElement> {
        self.share_history
            .offers((account, room))
            .iter()
            .filter(|offer| offer.phase != OfferPhase::Dismissed)
            .map(|offer| self.render_one_offer(p, offer, self.share_history.phase(account, offer)))
            .collect()
    }

    fn render_one_offer(&self, p: u64, offered: &OfferedHistory, phase: OfferPhase) -> AnyElement {
        let base = format!("kyubi.panel.timeline.{p}.offered_history.{}", offered.key);
        let person = offered.name.as_deref().and_then(plain_name);
        let person = person.unwrap_or_else(|| "Somebody without a name".to_owned());
        let title = format!("{person} offers you older messages of this room");
        let known = offered.known_as.map(known_text);
        let replaced = offered.known_as == Some(KnownAs::Replaced);
        let label = [Some(title.as_str()), known, Some(TRUSTS)];
        let label: Vec<&str> = label.into_iter().flatten().collect();
        let offer = Some(offered.key);
        let again = phase == OfferPhase::Failed;
        let fetching = phase == OfferPhase::Fetching;
        let get = if again {
            "Try again"
        } else {
            "Get the messages"
        };
        let answers = vec![
            Answer::strong("get", get.to_owned(), actions::GetMessages { offer }),
            Answer::plain("not_now", "Not now".to_owned(), actions::NotNow { offer }),
        ];
        self.question(Role::Alert, &base, label.join(". "))
            .child(Self::sharing_title(title))
            .child(self.sharing_id(&offered.user_id, &format!("{base}-id")))
            .children(known.map(|known| {
                if replaced {
                    self.question_note(known).text_color(self.tokens.warning)
                } else {
                    self.question_note(known)
                }
            }))
            .child(self.question_note(TRUSTS))
            .when(again, |d| {
                d.child(self.sharing_status(&base, "They could not be fetched just now."))
            })
            .when(fetching, |d| {
                d.child(self.sharing_status(&base, "Fetching the keys…"))
            })
            .when(!fetching, |d| d.child(self.answers(p, &base, answers, &[])))
            .into_any_element()
    }
}
