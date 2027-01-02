// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Mentions in a draft, and what they are sent as
//! ([D410](../../../../docs/architecture.md#decision-records)). A custom
//! emoji is one unit of a draft too, and travels with them (D512).
//!
//! The UI names whom a draft mentions by the actor's keys; the user IDs, the
//! room IDs and the links are made here. A link is written by the core
//! (`MatrixUri::of_user`, `of_alias` and `of_room` with `format_matrix_to`,
//! ID-13, ID-14) from identifiers its own parsers read, and one read back
//! from a message is a mention only where the core's parser takes it. Every
//! message says whom it mentions, nobody included, so that no client searches
//! its text for names.

use std::collections::BTreeSet;
use std::ops::Range;

use kyubi_core::ids::{self as core_ids, MatrixUri, UriKind};
use matrix_sdk::ruma::events::Mentions;
use matrix_sdk::ruma::events::room::message::MessageType;
use matrix_sdk::ruma::{OwnedUserId, UserId};
use matrix_sdk::{Client, Room};

use super::link_servers::Purpose;
use super::long_messages::Goes;
use super::rows::{Keys, RoomKey, UserKey};
use crate::markdown::Named;

/// The text that mentions a whole room.
pub const ROOM: &str = "@room";

/// Whom a mention names.
#[derive(Clone, PartialEq, Eq)]
pub enum MentionTo {
    /// A person, as the account's interner has them.
    User(UserKey),
    /// A room, as the account's interner has it.
    Room(RoomKey),
    /// Everybody in the room (`@room`).
    Everyone,
    /// Whom a Matrix link names that a message already had.
    Link(String),
    /// Nobody: the text goes out as it stands, whatever Markdown would make
    /// of it, such as the face `/shrug` puts behind a message.
    Nobody,
    /// Nobody: it is the custom emoji whose picture has this `mxc://`
    /// address, and its text is `:name:` (D512).
    Emoji(String),
}

impl std::fmt::Debug for MentionTo {
    /// A link and an address name an identifier, so they are left out.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::User(key) => f.debug_tuple("User").field(key).finish(),
            Self::Room(key) => f.debug_tuple("Room").field(key).finish(),
            Self::Everyone => f.write_str("Everyone"),
            Self::Link(_) => f.write_str("Link(..)"),
            Self::Nobody => f.write_str("Nobody"),
            Self::Emoji(_) => f.write_str("Emoji(..)"),
        }
    }
}

/// A mention in a draft.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DraftMention {
    /// Where its text stands in the draft, in UTF-8 bytes.
    pub range: Range<usize>,
    /// Whom it names.
    pub to: MentionTo,
}

/// Which kind of message a draft is sent as, and a received text is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SentAs {
    /// An ordinary message (`m.text`).
    #[default]
    Text,
    /// What the sender does, as `/me` has it (`m.emote`).
    Emote,
    /// A message no program answers (`m.notice`).
    Notice,
}

impl SentAs {
    /// What a message of type `msgtype` was sent as: any type that is
    /// neither an emote nor a notice counts as an ordinary message.
    pub(crate) const fn of(msgtype: &MessageType) -> Self {
        match msgtype {
            MessageType::Emote(_) => Self::Emote,
            MessageType::Notice(_) => Self::Notice,
            _ => Self::Text,
        }
    }
}

/// How a draft's text is read.
#[derive(Clone, Default, PartialEq, Eq)]
pub enum ReadAs {
    /// As the room's `writing.composer.markdown` says (D180).
    #[default]
    Setting,
    /// As Markdown, whatever the setting says.
    Markdown,
    /// As it was typed, whatever the setting says.
    Typed,
    /// As it was typed, and hidden until it is clicked.
    Hidden {
        /// Why, for the reader to see first; empty for none.
        reason: String,
    },
}

impl std::fmt::Debug for ReadAs {
    /// The reason is what a person wrote, and is never printed.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Setting => "Setting",
            Self::Markdown => "Markdown",
            Self::Typed => "Typed",
            Self::Hidden { .. } => "Hidden(..)",
        })
    }
}

/// A draft: its text, and the mentions in it, in order and apart.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct DraftText {
    /// The text, each mention's included.
    pub text: String,
    /// The mentions.
    pub mentions: Vec<DraftMention>,
    /// Which kind of message it is sent as.
    pub sent_as: SentAs,
    /// How its text is read.
    pub read_as: ReadAs,
    /// Whether it goes as a message or as a file.
    pub goes: Goes,
}

impl std::fmt::Debug for DraftText {
    /// What a person wrote is never printed.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DraftText")
            .field("bytes", &self.text.len())
            .field("mentions", &self.mentions.len())
            .field("sent_as", &self.sent_as)
            .field("read_as", &self.read_as)
            .field("goes", &self.goes)
            .finish()
    }
}

impl DraftText {
    /// Whether it notifies a whole room (`@room`), where the sender may.
    /// The word typed out is text, and notifies nobody.
    pub fn calls_room(&self) -> bool {
        self.mentions.iter().any(|m| m.to == MentionTo::Everyone)
    }

    /// How many people it mentions, each once.
    pub fn people(&self) -> usize {
        let mut people: Vec<&MentionTo> = Vec::new();
        for DraftMention { to, .. } in &self.mentions {
            let person = match to {
                MentionTo::User(_) => true,
                MentionTo::Link(href) => linked_user(href).is_some(),
                _ => false,
            };
            if person && !people.contains(&to) {
                people.push(to);
            }
        }
        people.len()
    }

    /// Whether it names a person or a room by a key, which only the account
    /// it was written for can read.
    pub fn has_keys(&self) -> bool {
        self.mentions
            .iter()
            .any(|m| matches!(m.to, MentionTo::User(_) | MentionTo::Room(_)))
    }

    /// The same text, with what belongs to one account as its name, which
    /// mentions nobody: a key, and a custom emoji of the account's packs.
    #[must_use]
    pub fn for_any_account(mut self) -> Self {
        for DraftMention { to, .. } in &mut self.mentions {
            if matches!(
                to,
                MentionTo::User(_) | MentionTo::Room(_) | MentionTo::Emoji(_)
            ) {
                *to = MentionTo::Nobody;
            }
        }
        self
    }

    /// The same text, with every person, room and custom emoji as its name.
    /// Only `@room` still notifies.
    #[must_use]
    pub fn names_only(self) -> Self {
        let mut text = self.for_any_account();
        for DraftMention { to, .. } in &mut text.mentions {
            if matches!(to, MentionTo::Link(_)) {
                *to = MentionTo::Nobody;
            }
        }
        text
    }
}

impl From<String> for DraftText {
    fn from(text: String) -> Self {
        Self {
            text,
            ..Self::default()
        }
    }
}

impl From<&str> for DraftText {
    fn from(text: &str) -> Self {
        Self::from(text.to_owned())
    }
}

/// The mentions of a draft as they are sent.
#[derive(Debug)]
pub(crate) struct Resolved {
    /// Each with its link, for the message's HTML.
    pub(crate) named: Vec<Named>,
    /// The event's `m.mentions`.
    pub(crate) mentions: Mentions,
}

/// What a mention that names nothing by an account's key is sent as: its link,
/// and whom it notifies is added to `mentions`.
fn keyless(to: &MentionTo, mentions: &mut Mentions) -> Option<String> {
    match to {
        MentionTo::Everyone => {
            mentions.room = true;
            None
        }
        MentionTo::Link(href) => {
            mentions.user_ids.extend(linked_user(href));
            MatrixUri::parse_link(href).map(|_read| href.clone())
        }
        MentionTo::User(_) | MentionTo::Room(_) | MentionTo::Nobody | MentionTo::Emoji(_) => None,
    }
}

/// Whom `draft` mentions without an account's keys, as a draft for several
/// rooms does ([`carried`]). An account that sends it and is mentioned leaves
/// itself out, so its message mentions no more than this.
pub(crate) fn linked(draft: &DraftText) -> Resolved {
    let mut mentions = Mentions::new();
    let named = draft.mentions.iter().map(|mention| Named {
        range: mention.range.clone(),
        href: keyless(&mention.to, &mut mentions),
    });
    Resolved {
        named: named.collect(),
        mentions,
    }
}

/// Finds whom `draft` mentions. A person or a room whose identifier the core
/// does not take, or that the account does not know, is sent as text.
pub(crate) async fn resolve(client: &Client, keys: &Keys, draft: &DraftText) -> Resolved {
    let mut resolved = Resolved {
        named: Vec::with_capacity(draft.mentions.len()),
        mentions: Mentions::new(),
    };
    for mention in &draft.mentions {
        let href = match &mention.to {
            MentionTo::User(key) => keys.user_id(*key).and_then(|user| {
                let href = user_link(&user);
                resolved.mentions.user_ids.insert(user);
                href
            }),
            MentionTo::Room(key) => joined_link(client, keys, *key, Purpose::Sent).await,
            to @ (MentionTo::Everyone | MentionTo::Link(_) | MentionTo::Nobody) => {
                keyless(to, &mut resolved.mentions)
            }
            MentionTo::Emoji(uri) => core_ids::MxcUri::parse(uri).ok().map(|_read| uri.clone()),
        };
        resolved.named.push(Named {
            range: mention.range.clone(),
            href,
        });
    }
    // The specification asks senders to leave themselves out.
    if let Some(own) = client.user_id() {
        resolved.mentions.user_ids.remove(own);
    }
    resolved
}

/// `draft` as any account can send it: whom it mentions by this account's
/// keys as links, since another account's keys name other people (D236). A
/// person or a room without a link stays as a name, and so does a custom
/// emoji (D512).
pub(crate) async fn carried(client: &Client, keys: &Keys, mut draft: DraftText) -> DraftText {
    for mention in &mut draft.mentions {
        let href = match &mention.to {
            MentionTo::User(key) => keys.user_id(*key).and_then(|user| user_link(&user)),
            MentionTo::Room(key) => joined_link(client, keys, *key, Purpose::SentByAny).await,
            _ => None,
        };
        if let Some(href) = href {
            mention.to = MentionTo::Link(href);
        }
    }
    draft.for_any_account()
}

/// The link to the room `key` names, if the account has it.
async fn joined_link(
    client: &Client,
    keys: &Keys,
    key: RoomKey,
    purpose: Purpose,
) -> Option<String> {
    let room = client.get_room(&keys.room_id(key)?)?;
    room_link(keys, &room, purpose).await
}

/// The `matrix.to` link to a person, or `None` where the core's parser does
/// not take their user ID.
fn user_link(user: &UserId) -> Option<String> {
    let user = core_ids::UserId::parse(user.as_str()).ok()?;
    Some(MatrixUri::of_user(&user).format_matrix_to())
}

/// The `matrix.to` link to a room for a message: by its main address, where
/// the user lets links name its server, or by its ID through the servers that
/// `link_servers.rs` finds in the store.
async fn room_link(keys: &Keys, room: &Room, purpose: Purpose) -> Option<String> {
    let servers = keys.link_servers();
    if let Some(alias) = room.canonical_alias()
        && let Ok(read) = core_ids::RoomAlias::parse(alias.as_str())
        && servers.by_address(room, &alias).await
    {
        return Some(MatrixUri::of_alias(&read).format_matrix_to());
    }
    let id = core_ids::RoomId::parse(room.room_id().as_str()).ok()?;
    let named = servers.of_room(room, purpose).await;
    let via: Vec<_> = named
        .unwrap_or_default()
        .servers
        .iter()
        .filter_map(|server| core_ids::ServerName::parse(server.as_str()).ok())
        .collect();
    Some(MatrixUri::of_room(&id, &via).format_matrix_to())
}

/// The person a Matrix link names, if it names one.
fn linked_user(href: &str) -> Option<OwnedUserId> {
    let uri = MatrixUri::parse_link(href)?;
    if uri.kind() != UriKind::User {
        return None;
    }
    std::str::from_utf8(uri.id()).ok()?.try_into().ok()
}

/// The people the links of `html` name.
fn linked_users(html: &str) -> BTreeSet<OwnedUserId> {
    let hrefs = html.split("href=").skip(1).filter_map(|rest| {
        let quote = rest.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        rest.split(quote).nth(1)
    });
    hrefs
        .filter_map(|href| linked_user(&href.replace("&amp;", "&")))
        .collect()
}

/// Whom an edit mentions: those its text names, `named`, and of those the
/// message mentioned before the ones its text did not show, such as the
/// person it answers. Someone whose link the edit took out is not mentioned
/// any more, and the whole room is only while the text says so.
pub(crate) fn of_edit(
    mut named: Mentions,
    before: Option<&Mentions>,
    before_html: Option<&str>,
    text: &str,
) -> Mentions {
    let Some(before) = before else {
        return named;
    };
    let shown = before_html.map_or_default(linked_users);
    let unshown = before.user_ids.difference(&shown).cloned();
    named.user_ids.extend(unshown);
    named.room |= before.room && text.contains(ROOM);
    named
}

#[cfg(test)]
mod tests {
    use matrix_sdk::ruma::events::Mentions;
    use matrix_sdk::ruma::{owned_user_id, user_id};

    use super::{DraftMention, DraftText, MentionTo, linked_user, of_edit, user_link};
    use crate::account::rows::{RoomKey, UserKey};

    /// What each kind of mention is to another account, and without its
    /// links: a key never leaves its account, and `@room` stays.
    #[test]
    fn a_key_is_only_its_accounts() {
        let person = MentionTo::Link("https://matrix.to/#/@carol:example.org".to_owned());
        let room = MentionTo::Link("https://matrix.to/#/#room:example.org".to_owned());
        let nobody = MentionTo::Nobody;
        // The mention, whether it has a key, how many people it mentions,
        // what another account gets, and what is left without links.
        let cases = [
            (MentionTo::User(UserKey(1)), true, 1, &nobody, &nobody),
            (MentionTo::Room(RoomKey(1)), true, 0, &nobody, &nobody),
            (
                MentionTo::Emoji("mxc://example.org/wave".to_owned()),
                false,
                0,
                &nobody,
                &nobody,
            ),
            (person.clone(), false, 1, &person, &nobody),
            (room.clone(), false, 0, &room, &nobody),
            (
                MentionTo::Everyone,
                false,
                0,
                &MentionTo::Everyone,
                &MentionTo::Everyone,
            ),
            (nobody.clone(), false, 0, &nobody, &nobody),
        ];
        for (to, keyed, people, carried, named) in cases {
            let everyone = to == MentionTo::Everyone;
            let draft = DraftText {
                mentions: vec![DraftMention { range: 0..4, to }],
                ..DraftText::from("name")
            };
            assert_eq!(draft.has_keys(), keyed, "{draft:?}");
            assert_eq!(draft.people(), people, "{draft:?}");
            assert_eq!(draft.calls_room(), everyone, "{draft:?}");
            assert_eq!(draft.clone().for_any_account().mentions[0].to, *carried);
            assert_eq!(draft.names_only().mentions[0].to, *named);
        }
    }

    #[test]
    fn a_person_is_linked_as_a_plain_client_links_them() {
        let link = user_link(user_id!("@carol:example.org")).expect("a link");
        assert_eq!(link, "https://matrix.to/#/@carol:example.org");
        assert_eq!(
            linked_user(&link),
            Some(owned_user_id!("@carol:example.org"))
        );
        assert_eq!(linked_user("https://matrix.to/#/#room:example.org"), None);
        assert_eq!(linked_user("https://example.org/@carol:example.org"), None);
    }

    /// Bob's link was taken out, Dave's mention had none, and Carol is new.
    #[test]
    fn an_edit_keeps_the_mentions_its_text_did_not_show() {
        let (bob, carol, dave) = (
            owned_user_id!("@bob:example.org"),
            owned_user_id!("@carol:example.org"),
            owned_user_id!("@dave:example.org"),
        );
        let mut before = Mentions::with_user_ids([bob, dave.clone()]);
        before.room = true;
        for html in [
            r#"<a href="https://matrix.to/#/@bob:example.org">Bob</a> @room"#,
            r#"<a href="https://matrix.to/#/%40bob%3Aexample.org">Bob</a> @room"#,
        ] {
            let edit = |text: &str| {
                of_edit(
                    Mentions::with_user_ids([carol.clone()]),
                    Some(&before),
                    Some(html),
                    text,
                )
            };
            let kept = edit("@Carol @room");
            assert_eq!(kept.user_ids, [carol.clone(), dave.clone()].into());
            assert!(kept.room);
            assert!(!edit("@Carol").room);
        }
        // A `/`, which bridges use, is escaped in a link; and an ID that
        // another one starts with is not shown by it.
        let bridged = owned_user_id!("@irc/bob:example.org");
        let link = user_link(&bridged).expect("a link");
        assert!(link.contains("irc%2Fbob"));
        let html = format!(r#"<a href='{link}'>Bob</a>, <a href="{link}.uk">Bob</a>"#);
        let short = owned_user_id!("@irc/bob:example.or");
        let before = Mentions::with_user_ids([bridged, short.clone()]);
        let left = of_edit(Mentions::new(), Some(&before), Some(&html), "gone");
        assert_eq!(left.user_ids, [short].into());
        let none = of_edit(Mentions::new(), None, None, "@room");
        assert!(none.user_ids.is_empty() && !none.room);
    }
}
