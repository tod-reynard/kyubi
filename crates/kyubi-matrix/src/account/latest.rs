// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A room's latest message, for the navigator's rows
//! ([D175](../../../../docs/architecture.md#decision-records)).
//!
//! Which event is the latest is the SDK's answer (`Room::latest_event`):
//! it keeps one for every room a sync names, in the account's store, and
//! asks the homeserver for nothing while its automatic back-pagination is
//! off, as kyubi leaves it. An event the account cannot decrypt is no
//! candidate there, so the line is the latest message the account can read.
//! This converts that event into what a view draws.

use matrix_sdk::latest_events::LatestEventValue;
use matrix_sdk::ruma::events::room::message::{
    FormattedBody, MessageFormat, MessageType, Relation, RoomMessageEventContent,
};
use matrix_sdk::ruma::events::{
    AnyMessageLikeEventContent, AnySyncStateEvent, AnySyncTimelineEvent,
};
use matrix_sdk::ruma::html::{HtmlSanitizerMode, RemoveReplyFallback};
use matrix_sdk_ui::room_list_service::RoomListItem;

/// A room's latest message.
#[derive(Clone, PartialEq, Eq)]
pub struct Latest {
    /// Whether the account sent it.
    pub own: bool,
    /// What it is.
    pub kind: LatestKind,
    /// Its text, as sent: a text message's body, a media message's caption
    /// or a poll's question. Empty where it has none.
    pub body: String,
    /// The HTML that `body` is the plain form of, if any. A view reads it
    /// only to tell whether the text holds a spoiler.
    pub html: Option<String>,
}

impl std::fmt::Debug for Latest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Latest")
            .field("own", &self.own)
            .field("kind", &self.kind)
            .finish_non_exhaustive()
    }
}

/// What a room's latest message is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LatestKind {
    /// A text, a notice or an emote.
    Text,
    /// An image.
    Image,
    /// A video.
    Video,
    /// Audio.
    Audio,
    /// A file.
    File,
    /// A place on a map.
    Location,
    /// A live location, shared now or no longer.
    LiveLocation,
    /// A sticker.
    Sticker,
    /// A poll.
    Poll,
    /// A call.
    Call,
    /// An invitation the account has not answered.
    Invitation,
    /// The account joined, and nobody wrote since.
    Joined,
    /// Someone asks to join, and the account may let them in.
    Knock,
    /// A message of a kind kyubi does not know.
    Other,
}

impl Latest {
    fn of(own: bool, kind: LatestKind) -> Self {
        Self {
            own,
            kind,
            body: String::new(),
            html: None,
        }
    }
}

/// The room's latest message, if the SDK has one.
pub(super) fn latest(item: &RoomListItem) -> Option<Latest> {
    match item.latest_event() {
        LatestEventValue::None => None,
        LatestEventValue::RemoteInvite { .. } => Some(Latest::of(false, LatestKind::Invitation)),
        LatestEventValue::Remote(event) => {
            let me = item.own_user_id();
            match event.raw().deserialize().ok()? {
                AnySyncTimelineEvent::MessageLike(event) => {
                    message(event.sender() == me, event.original_content()?)
                }
                AnySyncTimelineEvent::State(event) => {
                    let own = event.sender() == me;
                    let kind = match &event {
                        AnySyncStateEvent::BeaconInfo(_) => LatestKind::LiveLocation,
                        AnySyncStateEvent::RoomMember(member) if member.state_key() == me => {
                            LatestKind::Joined
                        }
                        AnySyncStateEvent::RoomMember(_) => LatestKind::Knock,
                        _ => return None,
                    };
                    Some(Latest::of(own, kind))
                }
            }
        }
        LatestEventValue::LocalIsSending(value)
        | LatestEventValue::LocalHasBeenSent { value, .. }
        | LatestEventValue::LocalCannotBeSent(value) => {
            message(true, value.content.deserialize().ok()?)
        }
    }
}

/// A message-like event the SDK took for the latest, as the row shows it.
fn message(own: bool, content: AnyMessageLikeEventContent) -> Option<Latest> {
    let kind = match content {
        AnyMessageLikeEventContent::RoomMessage(content) => return Some(text(own, content)),
        AnyMessageLikeEventContent::UnstablePollStart(poll) => {
            return Some(Latest {
                body: poll.poll_start().question.text.clone(),
                ..Latest::of(own, LatestKind::Poll)
            });
        }
        AnyMessageLikeEventContent::Sticker(_) => LatestKind::Sticker,
        AnyMessageLikeEventContent::CallInvite(_)
        | AnyMessageLikeEventContent::RtcNotification(_) => LatestKind::Call,
        _ => return None,
    };
    Some(Latest::of(own, kind))
}

/// An `m.room.message`: an edit as the message it makes of the edited one,
/// and a reply without the quote old clients put in its text.
fn text(own: bool, mut content: RoomMessageEventContent) -> Latest {
    content.sanitize(HtmlSanitizerMode::Compat, RemoveReplyFallback::Yes);
    let msgtype = match content.relates_to {
        Some(Relation::Replacement(edit)) => edit.new_content.msgtype,
        _ => content.msgtype,
    };
    let html = |formatted: Option<&FormattedBody>| {
        formatted
            .filter(|f| f.format == MessageFormat::Html)
            .map(|f| f.body.clone())
    };
    // A media message's `body` without a caption is its file name, which
    // says less than what it is.
    let (kind, body, html) = match &msgtype {
        MessageType::Text(m) => (LatestKind::Text, Some(&*m.body), html(m.formatted.as_ref())),
        MessageType::Notice(m) => (LatestKind::Text, Some(&*m.body), html(m.formatted.as_ref())),
        MessageType::Emote(m) => (LatestKind::Text, Some(&*m.body), html(m.formatted.as_ref())),
        MessageType::ServerNotice(m) => (LatestKind::Text, Some(&*m.body), None),
        MessageType::Image(m) => (LatestKind::Image, m.caption(), html(m.formatted_caption())),
        MessageType::Video(m) => (LatestKind::Video, m.caption(), html(m.formatted_caption())),
        MessageType::Audio(m) => (LatestKind::Audio, m.caption(), html(m.formatted_caption())),
        MessageType::File(m) => (LatestKind::File, m.caption(), html(m.formatted_caption())),
        MessageType::Location(_) => (LatestKind::Location, None, None),
        other => (LatestKind::Other, Some(other.body()), None),
    };
    Latest {
        own,
        kind,
        body: body.unwrap_or_default().to_owned(),
        html,
    }
}

#[cfg(test)]
mod tests {
    use matrix_sdk::ruma::events::room::message::{
        ImageMessageEventContent, ReplacementMetadata, RoomMessageEventContentWithoutRelation,
    };
    use matrix_sdk::ruma::{mxc_uri, owned_event_id};

    use super::*;

    fn line(content: RoomMessageEventContent) -> (LatestKind, String, Option<String>) {
        let latest = text(false, content);
        (latest.kind, latest.body, latest.html)
    }

    #[test]
    fn a_text_is_its_body_and_keeps_its_html_beside_it() {
        assert_eq!(
            line(RoomMessageEventContent::text_plain("two\nlines")),
            (LatestKind::Text, "two\nlines".to_owned(), None)
        );
        let (_, body, html) = line(RoomMessageEventContent::text_html(
            "it was them",
            "<span data-mx-spoiler>it was them</span>",
        ));
        assert_eq!(body, "it was them");
        assert!(html.is_some_and(|html| html.contains("data-mx-spoiler")));
    }

    #[test]
    fn an_edit_is_the_message_it_makes() {
        let edited = RoomMessageEventContentWithoutRelation::text_plain("after")
            .make_replacement(ReplacementMetadata::new(owned_event_id!("$one"), None));
        assert_eq!(line(edited).1, "after");
    }

    #[test]
    fn an_image_is_named_by_its_caption_and_never_by_its_file() {
        let image = |body: &str, filename: Option<&str>| {
            let mut image =
                ImageMessageEventContent::plain(body.to_owned(), mxc_uri!("mxc://a.test/b").into());
            image.filename = filename.map(ToOwned::to_owned);
            line(RoomMessageEventContent::new(MessageType::Image(image)))
        };
        assert_eq!(
            image("IMG_1.png", None),
            (LatestKind::Image, String::new(), None)
        );
        assert_eq!(
            image("the garden", Some("IMG_1.png")),
            (LatestKind::Image, "the garden".to_owned(), None)
        );
    }

    #[test]
    fn no_text_is_in_the_debug_output() {
        let latest = text(true, RoomMessageEventContent::text_plain("a secret"));
        assert!(!format!("{latest:?}").contains("secret"));
    }
}
