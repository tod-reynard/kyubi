// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The shield a timeline row's head draws among its notes, before its time
//! (D135, D138, `row_notes.rs`): the shield matrix-sdk-ui gives the event,
//! red or grey, with words for its code. Since D135 an account decrypts
//! from any device by default, so the shield is where a message from a
//! device its owner has not signed says so. Each shield is read one to one
//! from the SDK's; kyubi never hides or downgrades one
//! (accounts-and-crypto.md, Shields). Where somebody else shared the
//! message's key it says who, since nothing proves who wrote it (D1102).

use kyubi_matrix::account::rows::{
    KEY_SHARED, RowPool, SharedKey, SharedWords, Shield, TimelineRow,
};

use super::knocking_view::plain_name;
use crate::accounts::Reader;

/// How strongly a shield warns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Level {
    /// The SDK's red shield: drawn in the theme's danger colour.
    Red,
    /// The SDK's grey shield: drawn muted.
    Grey,
}

/// The level and words of `r`'s shield, if it has one. The words say what
/// the SDK's code means, for the tooltip and the row's label. A row another
/// account of the profile decrypted has no source of the account's own; its
/// shield is the decrypting account's view of the sender (accounts-and-crypto.md,
/// What a pooled row shows).
pub(super) fn of(r: &TimelineRow) -> Option<(Level, &'static str)> {
    let shield = match (r.pool, r.source.as_deref()) {
        (Some(RowPool::Shown { shield, .. }), _) => shield,
        (_, Some(source)) => source.shield,
        (_, None) => return None,
    };
    let (level, code) = match shield {
        Shield::None => return None,
        Shield::Red(code) => (Level::Red, code),
        Shield::Grey(code) => (Level::Grey, code),
    };
    Some((level, words(code)))
}

/// What `r`'s shield says in whole, if it has one, with who shared the
/// message's key, and the user ID in it. Only [`Reader::Eye`] is given a
/// user ID (D92).
pub(super) fn said(r: &TimelineRow, reader: Reader) -> Option<(String, Option<String>)> {
    let (level, words) = of(r)?;
    let shared = r.source.as_deref().and_then(|s| s.shared.as_deref());
    let Some(shared) = shared.filter(|_| r.pool.is_none()) else {
        return Some((words.to_owned(), None));
    };
    let name = shared.by.display_name().and_then(plain_name);
    let id = (reader == Reader::Eye).then(|| shared.by.user_id().to_owned());
    let who = match (name, &id) {
        (Some(name), Some(id)) => format!("{name} ({id})"),
        (Some(name), None) => name,
        (None, Some(id)) => id.clone(),
        (None, None) => "Somebody".to_owned(),
    };
    let sender = r.display_name().and_then(plain_name);
    let shared_words = shared_words(shared, &who, sender.as_deref().unwrap_or("its sender"));
    let text = match (level, words) {
        (_, SOMEBODY_SHARED) => shared_words,
        (Level::Red, reason) => format!("{reason}; {shared_words}"),
        (Level::Grey, reason) => format!("{shared_words}; {reason}"),
    };
    Some((text, id))
}

/// That `who` shared a message's key, and what that leaves open.
fn shared_words(shared: &SharedKey, who: &str, sender: &str) -> String {
    let key = format!("{who} shared the key to this message");
    match shared.says {
        SharedWords::SaysFromYou => format!("{key}, which says it is from {sender}"),
        SharedWords::CannotTell if shared.by_sender => {
            format!("{key} later; Kyubi cannot tell which device wrote it")
        }
        SharedWords::CannotTell => format!("{key}; Kyubi cannot tell whether {sender} wrote it"),
    }
}

/// The words where all there is to say is that somebody else shared the
/// key, without who.
const SOMEBODY_SHARED: &str = "somebody shared the key to this message";

/// The words for a shield code as `kyubi-matrix` names it
/// (`rows::shield_code`); a code this list does not know is said as named.
pub(super) fn words(code: &'static str) -> &'static str {
    match code {
        "unsigned device" => "sent from a device its owner has not verified",
        "unknown device" => "sent from a device that is not known",
        "unverified identity" => "the sender's identity is not verified",
        "verification violation" => "the sender's identity changed since it was verified",
        "authenticity not guaranteed" => "the authenticity of this message cannot be guaranteed",
        "mismatched sender" => "the sender is not the owner of the device that encrypted it",
        "sent in clear" => "not encrypted",
        KEY_SHARED => SOMEBODY_SHARED,
        other => other,
    }
}

/// `words` with its first letter in capitals, for a tooltip.
pub(super) fn capitalised(words: &str) -> String {
    let mut chars = words.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use kyubi_matrix::account::avatars::Face;
    use kyubi_matrix::account::rows::{Person, RowSource, UserKey};

    use super::super::view_tests::message_row;
    use super::super::view_tests::row_notes::shielded;
    use super::*;

    /// Every code `kyubi-matrix` names has words of its own (D135).
    #[test]
    fn every_shield_code_has_words() {
        for code in [
            "unsigned device",
            "unknown device",
            "unverified identity",
            "verification violation",
            "authenticity not guaranteed",
            "mismatched sender",
            "sent in clear",
            KEY_SHARED,
        ] {
            assert_ne!(words(code), code, "{code}");
        }
        assert_eq!(words("a code added later"), "a code added later");
    }

    /// Who shared a key is said with the shield, the user ID to the eye
    /// alone, and no other reason is lost (D1102, HX-18).
    #[test]
    fn a_shield_says_who_shared_the_key() {
        let person = |name: &str, id: Option<&str>| Person {
            user: UserKey(4),
            name: name.to_owned(),
            id: id.map(str::to_owned),
            face: Face::default(),
        };
        let row = |shield, by: Person, by_sender, says| {
            let mut row = message_row(1, false);
            "Erin".clone_into(&mut row.sender_name);
            row.sender_id = Some("@erin:example.org".to_owned());
            let mut source = RowSource::clone(&shielded(shield));
            source.shared = Some(Arc::new(SharedKey {
                by,
                by_sender,
                says,
            }));
            row.source = Some(Arc::new(source));
            row
        };
        let dan = || person("Dan", Some("@dan:example.org"));
        let tree = |row: &TimelineRow| said(row, Reader::Tree).expect("a shield");
        let theirs = row(
            Shield::Grey(KEY_SHARED),
            dan(),
            false,
            SharedWords::CannotTell,
        );
        assert_eq!(
            tree(&theirs),
            (
                "Dan shared the key to this message; Kyubi cannot tell whether Erin wrote it"
                    .to_owned(),
                None
            )
        );
        let (text, id) = said(&theirs, Reader::Eye).expect("a shield");
        assert!(text.starts_with("Dan (@dan:example.org) shared the key"));
        assert_eq!(id.as_deref(), Some("@dan:example.org"));

        let own = row(
            Shield::Grey(KEY_SHARED),
            dan(),
            false,
            SharedWords::SaysFromYou,
        );
        assert!(tree(&own).0.ends_with("which says it is from Erin"));
        let itself = row(
            Shield::Grey(KEY_SHARED),
            dan(),
            true,
            SharedWords::CannotTell,
        );
        assert!(!tree(&itself).0.contains("whether"));

        let nameless = person("@dan:example.org", None);
        let red = Shield::Red("mismatched sender");
        let red = row(red, nameless, false, SharedWords::CannotTell);
        let (text, _) = tree(&red);
        assert!(text.starts_with(words("mismatched sender")), "{text}");
        assert!(text.contains("; Somebody shared the key"), "{text}");
        assert!(!text.contains('@'), "{text}");
        let grey = Shield::Grey("unsigned device");
        let grey = row(grey, dan(), false, SharedWords::CannotTell);
        assert!(tree(&grey).0.ends_with(words("unsigned device")));
    }

    #[test]
    fn a_tooltip_starts_with_a_capital() {
        assert_eq!(
            capitalised("sent from a device its owner has not verified"),
            "Sent from a device its owner has not verified"
        );
        assert_eq!(capitalised(""), "");
    }
}
