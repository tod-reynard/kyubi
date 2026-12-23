// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The reactions to one message, those that mean one emoji together
//! ([D513](../../../../docs/architecture.md#decision-records)).
//!
//! The SDK keeps reactions by the text of their key. This looks up what
//! each key means; which keys are then one reaction, who is counted and what
//! a press does is the core's (`kyubi_core::reactions`, component 132).

use std::collections::HashMap;

use kyubi_core::reactions::{MergedReaction, Press, SentKey, merge_reactions, press};
use matrix_sdk::ruma::UserId;
use matrix_sdk_ui::timeline::EventTimelineItem;

/// The emoji of Unicode's that `text` is, in any form: with or without
/// `U+FE0F`, also after a character that needs none.
pub fn unicode_emoji(text: &str) -> Option<&'static emojis::Emoji> {
    const SELECTOR: char = '\u{fe0f}';
    let bare = || {
        let held = text.contains(SELECTOR);
        held.then(|| emojis::get(&text.replace(SELECTOR, "")))
    };
    emojis::get(text).or_else(|| bare().flatten())
}

/// The key a reaction is shown and sent with: the emoji as the picker sends
/// it where `key` is one in any form or a short code for one between colons,
/// and `key` itself elsewhere.
pub(super) fn plain(key: &str) -> &str {
    let by_code = || {
        let code = key.strip_prefix(':')?.strip_suffix(':')?;
        emojis::get_by_shortcode(code)
    };
    let emoji = unicode_emoji(key).or_else(by_code);
    emoji.map_or(key, |emoji| emoji.as_str())
}

/// What a message was reacted with, in the numbers the core is asked with.
pub(super) struct Reacted<'a> {
    /// The keys, in the SDK's order, as they were sent.
    keys: Vec<&'a str>,
    /// Everybody who sent one, by their number.
    users: Vec<&'a UserId>,
    /// The number of each meaning, by its plain key.
    meanings: HashMap<&'a str, u64>,
    sent: Vec<SentKey>,
    own: Option<u64>,
}

/// The number of `of` in `numbers`, the next free one where it has none.
fn number<T: std::hash::Hash + Eq>(numbers: &mut HashMap<T, u64>, of: T) -> u64 {
    let next = numbers.len() as u64;
    *numbers.entry(of).or_insert(next)
}

impl<'a> Reacted<'a> {
    /// The reactions to `event`, seen by the account's user `own`.
    pub(super) fn to(event: &'a EventTimelineItem, own: Option<&UserId>) -> Self {
        let reactions = event.reactions().iter();
        Self::with(
            reactions.map(|(key, senders)| (key.as_str(), senders.keys().map(|user| &**user))),
            own,
        )
    }

    fn with<P: Iterator<Item = &'a UserId>>(
        reactions: impl Iterator<Item = (&'a str, P)>,
        own: Option<&UserId>,
    ) -> Self {
        let (mut keys, mut sent, mut users) = (Vec::new(), Vec::new(), Vec::new());
        let mut meanings = HashMap::new();
        let mut numbers: HashMap<&UserId, u64> = HashMap::new();
        for (key, senders) in reactions {
            let people = senders.map(|user| {
                let person = number(&mut numbers, user);
                if users.len() < numbers.len() {
                    users.push(user);
                }
                person
            });
            sent.push(SentKey {
                people: people.collect(),
                meaning: number(&mut meanings, plain(key)),
            });
            keys.push(key);
        }
        Self {
            own: own.and_then(|own| numbers.get(own).copied()),
            keys,
            users,
            meanings,
            sent,
        }
    }

    /// The reactions as they are shown, each with its plain key.
    pub(super) fn shown(&self) -> impl Iterator<Item = (&'a str, MergedReaction)> + use<'a> {
        let keys = self.keys.clone();
        let merged = merge_reactions(&self.sent, self.own).into_iter();
        merged.filter_map(move |one| Some((plain(keys.get(*one.keys.first()?)?), one)))
    }

    /// Who sent `reaction`, in the core's order.
    pub(super) fn people<'s>(
        &'s self,
        reaction: &'s MergedReaction,
    ) -> impl Iterator<Item = &'a UserId> + use<'a, 's> {
        let people = reaction.people.iter();
        people.filter_map(|person| self.users.get(usize::try_from(*person).ok()?).copied())
    }

    /// The keys a press on `key` takes back, as they were sent, or none where
    /// it sends the plain key.
    pub(super) fn taken_back(&self, key: &str) -> Vec<&'a str> {
        let Some(meaning) = self.meanings.get(plain(key)) else {
            // Nobody has reacted with it.
            return Vec::new();
        };
        match press(&self.sent, *meaning, self.own) {
            Press::Send => Vec::new(),
            Press::TakeBack { keys } => {
                let keys = keys.into_iter();
                keys.filter_map(|at| self.keys.get(at).copied()).collect()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use matrix_sdk::ruma::{UserId, user_id};

    use super::{Reacted, plain};

    /// The keys that mean one emoji, and those that do not.
    #[test]
    fn a_key_means_its_emoji() {
        let party = "\u{1f389}";
        for (key, means) in [
            (party, party),
            (":tada:", party),
            // Both of an emoji's codes, and both ways to write a heart.
            (":+1:", "\u{1f44d}"),
            (":thumbsup:", "\u{1f44d}"),
            ("\u{2764}", "\u{2764}\u{fe0f}"),
            ("\u{2764}\u{fe0f}", "\u{2764}\u{fe0f}"),
            (":heart:", "\u{2764}\u{fe0f}"),
            // The selector where none belongs.
            ("\u{1f389}\u{fe0f}", party),
            ("\u{261d}\u{fe0f}\u{1f3fd}", "\u{261d}\u{1f3fd}"),
            // A skin tone is an emoji of its own.
            ("\u{1f44d}\u{1f3fd}", "\u{1f44d}\u{1f3fd}"),
            // Not the whole key, no code, or none that is known.
            (":tada: :tada:", ":tada: :tada:"),
            ("tada", "tada"),
            (":no_such_code:", ":no_such_code:"),
            ("::", "::"),
            (":", ":"),
            ("", ""),
            ("1", "1"),
            ("mxc://example.org/tada", "mxc://example.org/tada"),
        ] {
            assert_eq!(plain(key), means, "{key:?}");
        }
    }

    /// One reaction for an emoji and its code, with everybody once, and a
    /// press that takes back all that is the account's own and nothing else.
    #[test]
    fn an_emoji_and_its_code_are_one_reaction() {
        let (own, ren, mika) = (
            user_id!("@own:example.org"),
            user_id!("@ren:example.org"),
            user_id!("@mika:example.org"),
        );
        let party = "\u{1f389}";
        let sent: [(&str, &[&UserId]); 4] = [
            (":tada:", &[ren, own]),
            (":no_such_code:", &[ren]),
            (party, &[mika, own, ren]),
            ("\u{1f44d}", &[ren]),
        ];
        let sent = || sent.iter().map(|(key, by)| (*key, by.iter().copied()));
        let reacted = Reacted::with(sent(), Some(own));
        let shown: Vec<_> = reacted
            .shown()
            .map(|(key, one)| (key, reacted.people(&one).collect::<Vec<_>>(), one.own))
            .collect();
        assert_eq!(
            shown,
            [
                (party, vec![ren, own, mika], true),
                (":no_such_code:", vec![ren], false),
                ("\u{1f44d}", vec![ren], false),
            ]
        );
        for key in [party, ":tada:"] {
            assert_eq!(reacted.taken_back(key), [":tada:", party]);
        }
        for key in ["\u{1f44d}", ":no_such_code:", "\u{1f98a}"] {
            assert!(reacted.taken_back(key).is_empty(), "{key}");
        }
        // Somebody else's press on the same reactions.
        let mikas = Reacted::with(sent(), Some(mika));
        assert_eq!(mikas.taken_back(":tada:"), [party]);
        assert_eq!(Reacted::with(sent(), None).taken_back(party), [""; 0]);
    }
}
