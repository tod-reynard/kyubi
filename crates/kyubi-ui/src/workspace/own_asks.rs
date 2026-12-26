// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a question says before one of the user's accounts invites another,
//! or starts a direct chat with one
//! ([D821](../../../../docs/architecture.md#decision-records)).
//!
//! The account answers a command that would do so with an [`OwnAsked`], and
//! nothing was sent. Each dialog keeps it, adds [`Workspace::own_text`] to
//! its question, and gives it back with the command once the user goes on.
//! The drawn text names both accounts. The label and the snapshot name the
//! acting account by its label and the other not at all (D92).

use gpui::{Div, ParentElement as _, Styled as _, div};
use kyubi_matrix::account::reach::OwnAsked;

use super::Workspace;
use super::navigator_view::id_wrap;
use crate::accounts::{Reader, Text};
use crate::theme::scaled;

/// How many own accounts a question about several names; the list below it
/// marks them all.
const NAMED: usize = 3;

impl Workspace {
    /// What `asked` means for account `account`, which would invite the
    /// account whose user ID is `other`, where the dialog has it.
    pub(super) fn own_text(&self, account: usize, asked: OwnAsked, other: Option<&str>) -> Text {
        Text::new(|reader| {
            let acting = self
                .accounts
                .get(account)
                .map_or("this account", |model| model.name(reader));
            let drawn = other.filter(|_| reader == Reader::Eye);
            if asked.unread() {
                let other = drawn.unwrap_or("this person");
                format!(
                    "Kyubi could not read whether {other} is another of your accounts. If it is, \
                     an invitation from {acting} shows their homeservers that the two belong \
                     together."
                )
            } else {
                let other = drawn.unwrap_or("This person");
                format!(
                    "{other} is another of your accounts. An invitation from {acting} shows \
                     their homeservers that the two belong together."
                )
            }
        })
    }

    /// What going on means for account `account`, which would invite `count`
    /// other accounts of the user's. The first of `others`, the user IDs the
    /// dialog has of them, are named, and the list marks them all.
    pub(super) fn own_text_of_several(
        &self,
        account: usize,
        count: usize,
        others: &[&str],
    ) -> Text {
        Text::new(|reader| {
            let acting = self
                .accounts
                .get(account)
                .map_or("this account", |model| model.name(reader));
            let named = &others[..others.len().min(NAMED)];
            let which = match count.saturating_sub(named.len()) {
                _ if reader != Reader::Eye || named.is_empty() => String::new(),
                0 => format!(" ({})", named.join(", ")),
                more => format!(" ({} and {more} more)", named.join(", ")),
            };
            format!(
                "{count} of them are other accounts of yours{which}. Invitations from {acting} show \
                 their homeservers that they belong together."
            )
        })
    }

    /// `question` with [`Self::own_text`] after it, where there is one.
    pub(super) fn with_own_text(
        &self,
        question: &str,
        account: usize,
        asked: Option<OwnAsked>,
        other: Option<&str>,
    ) -> Text {
        match asked.map(|asked| self.own_text(account, asked, other)) {
            Some(text) => Text {
                drawn: format!("{question} {}", text.drawn),
                label: format!("{question} {}", text.label),
            },
            None => question.to_owned().into(),
        }
    }

    /// The identifiers [`Self::own_text`] draws (D123).
    pub(super) fn own_ids<'a>(&'a self, account: usize, other: Option<&'a str>) -> Vec<&'a str> {
        let acting = self.accounts.get(account).and_then(|m| m.drawn_id());
        acting.into_iter().chain(other).collect()
    }

    /// [`Self::own_text`] as a line of a dialog that has fields, and its
    /// accessible text.
    pub(super) fn own_ask_line(
        &self,
        id: &str,
        account: usize,
        asked: OwnAsked,
        other: Option<&str>,
    ) -> (Div, String) {
        let text = self.own_text(account, asked, other);
        let ids = self.own_ids(account, other);
        let line = div()
            .min_w_0()
            .text_size(scaled(12.5))
            .text_color(self.tokens.warning)
            .child(id_wrap(&text.drawn, &ids, &format!("{id}-own")));
        (line, text.label)
    }
}
