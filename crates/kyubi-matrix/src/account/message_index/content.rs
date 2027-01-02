// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What an event says, as a search looks for it (D360, D890): its text on
//! one line, what it has besides words, and which event it edits.

use matrix_sdk::deserialized_responses::{TimelineEvent, TimelineEventKind};
use matrix_sdk::ruma::events::poll::unstable_start::{
    UnstablePollStartContentBlock, UnstablePollStartEventContent,
};
use matrix_sdk::ruma::events::room::message::sanitize::remove_plain_reply_fallback;
use matrix_sdk::ruma::events::room::message::{MessageType, Relation};
use matrix_sdk::ruma::events::room::redaction::SyncRoomRedactionEvent;
use matrix_sdk::ruma::events::{
    AnyMessageLikeEventContent, AnySyncMessageLikeEvent, AnySyncTimelineEvent, MessageLikeEventType,
};
use matrix_sdk::ruma::room_version_rules::RedactionRules;
use matrix_sdk::ruma::{OwnedEventId, OwnedUserId};
use serde_json::Value;

use kyubi_core::message_index::{Kind, Seen};

use super::super::notify::html_body;
use super::super::rows::{SPOILER_TEXT, may_hold_spoiler};
use super::super::search::Has;
use super::lines::{Came, Part};
use crate::markdown::without_spoilers;

/// The event types the index is made of, as the event cache's store names
/// them: it holds a decrypted event under its own type, and one the account
/// could not decrypt, or that was deleted, under `m.room.encrypted`.
pub(super) const TYPES: [&str; 5] = [
    "m.room.message",
    "m.sticker",
    "org.matrix.msc3381.poll.start",
    "m.room.encrypted",
    DELETION,
];

/// The type of the event that deletes another.
const DELETION: &str = "m.room.redaction";

/// The most `<` a formatted body is read with here: the parser takes time
/// by the square of the nesting, and a room may hold many messages.
pub(in crate::account) const MARKUP: usize = 1_000;

/// An event of a room, as the index takes it in.
pub(super) struct Entry {
    pub event: OwnedEventId,
    pub seen: Seen,
    /// What it says, when it is a message or an edit that could be read.
    pub says: Option<Says>,
}

/// A message or an edit.
pub(super) struct Says {
    /// The event it edits; `None` for a message.
    pub edits: Option<OwnedEventId>,
    pub sender: OwnedUserId,
    /// In milliseconds since the Unix epoch, as the event says.
    pub time: u64,
    pub kind: Kind,
    pub encrypted: bool,
    /// The text on one line, and what else there is; `None` for an edit
    /// whose new content cannot be read.
    pub content: Option<(String, Option<Has>)>,
    /// The event it answers.
    pub answers: Option<OwnedEventId>,
    /// Whom it mentions.
    pub mentions: Vec<OwnedUserId>,
}

/// An event that could not be decrypted, as it came.
pub(super) struct Locked {
    pub event: OwnedEventId,
    /// The session whose key opens it.
    pub session: String,
    /// When it says that it was sent.
    pub time: u64,
    pub json: String,
}

/// The type of the event that every room begins with.
const CREATION: &str = "m.room.create";

/// The type of the event that says who may read a room's history.
const VISIBILITY: &str = "m.room.history_visibility";

/// Whether every member may read all that is sent under this value of it.
pub(in crate::account) fn is_open(value: Option<&str>) -> bool {
    matches!(value, Some("shared" | "world_readable"))
}

/// Whether `event`, which says who may read the history, names something else
/// than [`is_open`], or replaced something else, or something that is not
/// said (point 4 of section 192).
fn closes(event: &TimelineEvent) -> bool {
    let value = |content: Option<Value>| {
        let value = content?.get("history_visibility")?.as_str()?.to_owned();
        Some(value)
    };
    let field = |name: &str| event.raw().get_field::<Value>(name).ok().flatten();
    let unsigned = field("unsigned").unwrap_or_default();
    let replaced = unsigned.get("prev_content").cloned();
    let replaces = replaced.is_some() || unsigned.get("replaces_state").is_some();
    !is_open(value(field("content")).as_deref()) || replaces && !is_open(value(replaced).as_deref())
}

/// Reads events of a room, whose version has these rules, that came together
/// and in this order.
pub(super) fn part(events: &[TimelineEvent], rules: &RedactionRules) -> Part {
    let mut part = Part::default();
    for event in events {
        let id = event.event_id();
        // One that does not say counts as new: nothing is taken for reached
        // by it.
        let time = event
            .timestamp_raw()
            .map_or(u64::MAX, |time| u64::from(time.get()));
        let kept = concerns(event);
        if kept {
            part.entries.extend(entry(event, rules));
        }
        if let TimelineEventKind::UnableToDecrypt { utd_info, .. } = &event.kind
            && let (Some(event_id), Some(session)) = (&id, &utd_info.session_id)
        {
            part.locked.push(Locked {
                event: (*event_id).to_owned(),
                session: session.clone(),
                time,
                json: event.raw().json().get().to_owned(),
            });
        }
        let kind = event.raw().get_field::<String>("type").ok().flatten();
        part.closes |= kind.as_deref() == Some(VISIBILITY) && closes(event);
        part.events.push(Came {
            event: id.map(ToOwned::to_owned),
            time,
            kept,
            creation: kind.as_deref() == Some(CREATION),
        });
    }
    part
}

/// Whether the index has to hear of an event: it is, or may turn out to be, a
/// message, or was one. Reads its type alone.
pub(super) fn concerns(event: &TimelineEvent) -> bool {
    !matches!(event.kind, TimelineEventKind::PlainText { .. })
        || event
            .raw()
            .get_field::<String>("type")
            .ok()
            .flatten()
            .is_some_and(|kind| TYPES.contains(&kind.as_str()))
}

/// The event that `event` deletes, by the rules of its room's version.
///
/// The event cache rewrites a deleted event only while it still holds it, and
/// it lets go of all of them when the account starts or stops ignoring
/// somebody (matrix-sdk 0.20.1, `clear_all_events`). The index keeps them, so
/// it follows the deletion itself too. A server lets only an event in clear
/// delete another: what a decrypted one claims counts for nothing.
fn deletes(event: &TimelineEvent, rules: &RedactionRules) -> Option<OwnedEventId> {
    if !matches!(event.kind, TimelineEventKind::PlainText { .. })
        || event.raw().get_field::<String>("type").ok()?? != DELETION
    {
        return None;
    }
    let deletion = event
        .raw()
        .cast_ref_unchecked::<SyncRoomRedactionEvent>()
        .deserialize()
        .ok()?;
    Some(deletion.as_original()?.redacts(rules).to_owned())
}

/// Reads an event of a room whose version has these rules for what a
/// deletion names; `None` for one the index holds nothing of. A deletion is
/// a sight of the event it deletes.
pub(super) fn entry(event: &TimelineEvent, rules: &RedactionRules) -> Option<Entry> {
    if let Some(deleted) = deletes(event, rules) {
        return Some(Entry {
            event: deleted,
            seen: Seen::Gone,
            says: None,
        });
    }
    let id = event.event_id()?.to_owned();
    let of = |seen, says| Entry {
        event: id,
        seen,
        says,
    };
    if matches!(event.kind, TimelineEventKind::UnableToDecrypt { .. }) {
        // The event cache leaves a deleted one of this kind.
        let gone = event
            .raw()
            .deserialize()
            .is_ok_and(|event| event.is_redacted());
        return Some(of(if gone { Seen::Gone } else { Seen::Unreadable }, None));
    }
    let encrypted = event.encryption_info().is_some();
    let says = match event.raw().deserialize() {
        Ok(AnySyncTimelineEvent::MessageLike(parsed)) => {
            if parsed.original_content().is_none() {
                return is_tracked(&parsed).then(|| of(Seen::Gone, None));
            }
            says(event, &parsed, encrypted)
        }
        _ => None,
    };
    // An event that was encrypted is noted whatever it is: it may have been
    // counted among those that cannot be read.
    (says.is_some() || encrypted).then(|| of(Seen::Read, says))
}

/// Whether a deleted event may have been a message.
fn is_tracked(event: &AnySyncMessageLikeEvent) -> bool {
    matches!(
        event.event_type(),
        MessageLikeEventType::RoomMessage
            | MessageLikeEventType::Sticker
            | MessageLikeEventType::UnstablePollStart
            | MessageLikeEventType::RoomEncrypted
    )
}

fn says(event: &TimelineEvent, parsed: &AnySyncMessageLikeEvent, encrypted: bool) -> Option<Says> {
    let (edits, content) = match read(parsed)? {
        Read::Message(content) => (None, Some(content)),
        Read::Edit { target, content } => (Some(target), content),
    };
    let (answers, mentions) = to_whom(parsed);
    Some(Says {
        edits,
        answers,
        mentions,
        sender: event.sender()?,
        time: event
            .timestamp_raw()
            .map_or(0, |time| u64::from(time.get())),
        kind: match parsed {
            AnySyncMessageLikeEvent::Sticker(_) => Kind::Sticker,
            AnySyncMessageLikeEvent::UnstablePollStart(_) => Kind::Poll,
            _ => Kind::Message,
        },
        encrypted,
        content: content.map(|content| (content.text(), content.has)),
    })
}

/// The message that `event` answers, and whom it mentions. A message in a
/// thread names one that it doesn't answer, for clients that know no threads.
fn to_whom(event: &AnySyncMessageLikeEvent) -> (Option<OwnedEventId>, Vec<OwnedUserId>) {
    let Some(AnyMessageLikeEventContent::RoomMessage(message)) = event.original_content() else {
        return (None, Vec::new());
    };
    let answers = match message.relates_to {
        Some(Relation::Reply(reply)) => Some(reply.in_reply_to.event_id),
        Some(Relation::Thread(thread)) if !thread.is_falling_back => {
            thread.in_reply_to.map(|answered| answered.event_id)
        }
        _ => None,
    };
    // What calls the whole room is to none of its people.
    let mentions = message.mentions.filter(|named| !named.room);
    let mentions = mentions.map(|named| named.user_ids);
    (answers, mentions.into_iter().flatten().collect())
}

/// What a message says and has: the parts of its text, and its kind.
pub(in crate::account) struct Content {
    pub parts: Vec<String>,
    pub has: Option<Has>,
}

impl Content {
    /// The parts joined with a space, on one line.
    pub(in crate::account) fn text(&self) -> String {
        self.parts
            .iter()
            .map(|part| part.trim())
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .map(plain)
            .collect()
    }
}

/// A space for every white space of Unicode, and for the null character, at
/// which the index's tokenizer would stop reading.
fn plain(c: char) -> char {
    if c.is_whitespace() || c == '\0' {
        ' '
    } else {
        c
    }
}

/// A character with its case folded: upper case first, so that `ß` and `ss`
/// are alike and so are the two small sigmas. A space stands for every
/// white space of Unicode.
pub(in crate::account) fn folded(c: char) -> impl Iterator<Item = char> {
    plain(c).to_uppercase().flat_map(char::to_lowercase)
}

/// The code points of `text` with its case folded.
pub(in crate::account) fn fold(text: &str) -> Vec<u32> {
    let mut codes = Vec::new();
    fold_into(text, &mut codes);
    codes
}

/// Puts the code points of `text`, with its case folded, in place of what
/// `codes` held.
pub(super) fn fold_into(text: &str, codes: &mut Vec<u32>) {
    codes.clear();
    codes.reserve(text.len());
    for c in text.chars() {
        // The same as below, without the tables of Unicode.
        if c.is_ascii_graphic() || c == ' ' {
            codes.push(u32::from(c.to_ascii_lowercase()));
        } else {
            codes.extend(folded(c).map(u32::from));
        }
    }
}

/// `body`, a message's text or its caption, with the spoilers of its
/// formatted body masked: `body` holds their text in the clear, and a
/// result has no way to reveal one. So what a spoiler hides is not found
/// either, and the index never holds it.
fn masked(message: &MessageType, body: &str) -> String {
    let Some(html) = html_body(message).filter(|html| may_hold_spoiler(html)) else {
        return body.to_owned();
    };
    if html.bytes().filter(|b| *b == b'<').count() > MARKUP {
        return SPOILER_TEXT.to_owned();
    }
    without_spoilers(&html).unwrap_or_else(|| SPOILER_TEXT.to_owned())
}

/// What a message of this type says; `None` for one that is no message to
/// read, such as a request to verify a device.
fn of_message(message: &MessageType) -> Option<Content> {
    let words = |text: &str| Content {
        parts: vec![masked(message, text)],
        has: None,
    };
    let file = |has: Has, name: &str, caption: Option<&str>| Content {
        parts: std::iter::once(name.to_owned())
            .chain(caption.map(|caption| masked(message, caption)))
            .collect(),
        has: Some(has),
    };
    Some(match message {
        MessageType::Text(m) => words(&m.body),
        MessageType::Notice(m) => words(&m.body),
        MessageType::Emote(m) => words(&m.body),
        MessageType::Location(m) => words(&m.body),
        MessageType::ServerNotice(m) => words(&m.body),
        MessageType::Image(m) => file(Has::Image, m.filename(), m.caption()),
        MessageType::Video(m) => file(Has::Video, m.filename(), m.caption()),
        MessageType::Audio(m) => file(Has::Audio, m.filename(), m.caption()),
        MessageType::File(m) => file(Has::File, m.filename(), m.caption()),
        MessageType::VerificationRequest(_) => return None,
        // A type the SDK does not know still has a body.
        other => words(other.body()),
    })
}

/// What a poll says: its question and its answers.
fn of_poll(poll: &UnstablePollStartContentBlock) -> Content {
    Content {
        parts: std::iter::once(&poll.question.text)
            .chain(poll.answers.iter().map(|answer| &answer.text))
            .cloned()
            .collect(),
        has: Some(Has::Poll),
    }
}

/// An event of a room as a search looks for it.
pub(in crate::account) enum Read {
    /// A message.
    Message(Content),
    /// An edit of `target`, whose new content is this one, if it can be
    /// read.
    Edit {
        target: OwnedEventId,
        content: Option<Content>,
    },
}

/// Reads an event; `None` for a deleted one and for one that is no message.
pub(in crate::account) fn read(event: &AnySyncMessageLikeEvent) -> Option<Read> {
    if let AnySyncMessageLikeEvent::Sticker(sticker) = event {
        return Some(Read::Message(Content {
            parts: vec![sticker.as_original()?.content.body.clone()],
            has: Some(Has::Sticker),
        }));
    }
    match event.original_content()? {
        AnyMessageLikeEventContent::RoomMessage(message) => Some(match &message.relates_to {
            Some(Relation::Replacement(edit)) => Read::Edit {
                target: edit.event_id.clone(),
                content: of_message(&edit.new_content.msgtype),
            },
            // A reply from an older client begins with a quotation of the
            // message it answers, which is not what its sender wrote.
            Some(Relation::Reply(_)) => {
                let mut content = of_message(&message.msgtype)?;
                if let [body] = content.parts.as_mut_slice() {
                    *body = remove_plain_reply_fallback(body).to_owned();
                }
                Read::Message(content)
            }
            _ => Read::Message(of_message(&message.msgtype)?),
        }),
        AnyMessageLikeEventContent::UnstablePollStart(poll) => match &poll {
            UnstablePollStartEventContent::New(poll) => {
                Some(Read::Message(of_poll(&poll.poll_start)))
            }
            UnstablePollStartEventContent::Replacement(edit) => Some(Read::Edit {
                target: edit.relates_to.event_id.clone(),
                content: Some(of_poll(&edit.relates_to.new_content.poll_start)),
            }),
            _ => None,
        },
        _ => None,
    }
}
