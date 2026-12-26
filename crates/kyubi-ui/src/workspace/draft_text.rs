// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A draft between the composer's text field and the account's actor
//! ([D410](../../../../docs/architecture.md#decision-records)).
//!
//! In the field a mention is one inline token, which the caret steps over
//! and a deletion takes whole; the actor takes it as a stretch of the text
//! and whom it names ([`DraftText`]). A token's ID says whom, by the
//! account's own keys, and names that account, so that a token never
//! mentions somebody through another account. A custom emoji is a token too
//! (D512), whose text is `:name:`. A copy from the field is plain
//! text and carries no token.

use gpui::{App, Context, Entity, SharedString, Window};
use gpui_base::input::{InlineToken, InputContent, TextareaState};
use kyubi_matrix::account::mentions::{DraftMention, DraftText, MentionTo};
use kyubi_matrix::account::rows::{RoomKey, UserKey};
use kyubi_matrix::storage::AcctId;

use super::Workspace;

/// The ID of the token that mentions `to` through `acct`.
pub(super) fn token_id(acct: AcctId, to: &MentionTo) -> String {
    match to {
        MentionTo::User(user) => format!("{acct}/u/{}", user.0),
        MentionTo::Room(room) => format!("{acct}/r/{}", room.0),
        MentionTo::Everyone => format!("{acct}/a/"),
        MentionTo::Link(href) => format!("{acct}/l/{href}"),
        MentionTo::Emoji(uri) => format!("{acct}/e/{uri}"),
        // A command makes it for the message it sends; no field holds one.
        MentionTo::Nobody => format!("{acct}/n/"),
    }
}

/// Whom the token `id` mentions, if it is one of `acct`'s.
pub(super) fn mention_of(id: &str, acct: AcctId) -> Option<MentionTo> {
    let of = id.strip_prefix(&acct.to_string())?.strip_prefix('/')?;
    let (kind, name) = of.split_once('/')?;
    match kind {
        "u" => name.parse().ok().map(|key| MentionTo::User(UserKey(key))),
        "r" => name.parse().ok().map(|key| MentionTo::Room(RoomKey(key))),
        "a" => Some(MentionTo::Everyone),
        "l" => Some(MentionTo::Link(name.to_owned())),
        "e" => Some(MentionTo::Emoji(name.to_owned())),
        _ => None,
    }
}

/// The token that mentions `to` through `acct` as `text`.
pub(super) fn token(acct: AcctId, to: &MentionTo, text: impl Into<SharedString>) -> InlineToken {
    InlineToken::new(token_id(acct, to), text)
}

/// What a field of `acct`'s holds.
pub(super) fn draft_of(content: &InputContent, acct: AcctId) -> DraftText {
    let mentions = content.tokens().iter().filter_map(|span| {
        Some(DraftMention {
            range: span.range(),
            to: mention_of(span.token().id(), acct)?,
        })
    });
    DraftText {
        mentions: mentions.collect(),
        text: content.text().to_string(),
        ..DraftText::default()
    }
}

/// `draft` as a field of `acct`'s takes it. A mention the field does not
/// take, such as one whose range does not fit the text, stays as text.
pub(super) fn content_of(draft: &DraftText, acct: AcctId) -> InputContent {
    let mut content = InputContent::new(draft.text.clone());
    for DraftMention { range, to } in &draft.mentions {
        let Some(text) = draft.text.get(range.clone()) else {
            continue;
        };
        if let Ok(with) = content
            .clone()
            .with_token(range.clone(), token(acct, to, text.to_owned()))
        {
            content = with;
        }
    }
    content
}

/// `draft` with `before` put in front of it.
pub(super) fn behind(before: &str, mut draft: DraftText) -> DraftText {
    draft.text.insert_str(0, before);
    for mention in &mut draft.mentions {
        mention.range.start += before.len();
        mention.range.end += before.len();
    }
    draft
}

/// The end of `draft` that reads `text`, with the mentions in it.
pub(super) fn ending(draft: &DraftText, text: &str) -> Option<DraftText> {
    let start = draft.text.strip_suffix(text)?.len();
    let mentions = draft.mentions.iter().filter_map(|mention| {
        Some(DraftMention {
            range: mention.range.start.checked_sub(start)?..mention.range.end.checked_sub(start)?,
            to: mention.to.clone(),
        })
    });
    Some(DraftText {
        text: text.to_owned(),
        mentions: mentions.collect(),
        ..DraftText::default()
    })
}

impl Workspace {
    /// What `composer`, one of account `account`'s, holds.
    pub(super) fn draft_in(
        &self,
        composer: &Entity<TextareaState>,
        account: usize,
        cx: &App,
    ) -> DraftText {
        let content = composer.read(cx).content();
        self.accounts.get(account).map_or_else(
            || content.text().to_string().into(),
            |model| draft_of(&content, model.acct),
        )
    }

    /// Has `composer`, one of account `account`'s, hold `draft`, with the
    /// caret behind it.
    pub(super) fn put_draft(
        &self,
        composer: &Entity<TextareaState>,
        account: usize,
        draft: &DraftText,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let content = self.accounts.get(account).map_or_else(
            || InputContent::new(draft.text.clone()),
            |model| content_of(draft, model.acct),
        );
        let end = draft.text.len();
        composer.update(cx, |state, cx| {
            state.set_value(content, window, cx);
            state.set_selected_range(end..end, cx);
        });
        self.vim.refilled(composer.entity_id());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft(text: &str, mentions: Vec<(std::ops::Range<usize>, MentionTo)>) -> DraftText {
        DraftText {
            text: text.to_owned(),
            mentions: mentions
                .into_iter()
                .map(|(range, to)| DraftMention { range, to })
                .collect(),
            ..DraftText::default()
        }
    }

    /// Every kind of mention comes back as it was, through the field of the
    /// same account only.
    #[test]
    fn a_mention_goes_through_the_field_and_back() {
        let (acct, other) = (AcctId::new_random(), AcctId::new_random());
        let href = "https://matrix.to/#/@dave:example.org";
        let given = draft(
            "@Carol #Lab @room Dave :wave:",
            vec![
                (0..6, MentionTo::User(UserKey(7))),
                (7..11, MentionTo::Room(RoomKey(8))),
                (12..17, MentionTo::Everyone),
                (18..22, MentionTo::Link(href.to_owned())),
                (
                    23..29,
                    MentionTo::Emoji("mxc://example.org/wave".to_owned()),
                ),
            ],
        );
        let content = content_of(&given, acct);
        assert_eq!(content.tokens().len(), 5);
        assert_eq!(draft_of(&content, acct), given);
        assert_eq!(draft_of(&content, other), given.text.as_str().into());
        let quoted = behind("> hi\n", given.clone());
        let content = content_of(&quoted, acct);
        assert_eq!(content.tokens()[0].token().text(), "@Carol");
        assert_eq!(draft_of(&content, acct), quoted);
    }

    /// A stored mention that does not fit its text is text.
    #[test]
    fn a_mention_that_does_not_fit_is_text() {
        let acct = AcctId::new_random();
        let everyone = MentionTo::Everyone;
        let bad = draft(
            "né @room",
            vec![
                (2..4, everyone.clone()),
                (4..9, everyone.clone()),
                (6..9, everyone.clone()),
                (9..90, everyone.clone()),
            ],
        );
        let kept = draft("né @room", vec![(4..9, everyone)]);
        assert_eq!(draft_of(&content_of(&bad, acct), acct), kept);
    }
}
