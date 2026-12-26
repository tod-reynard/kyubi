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
//!
//! Who sent it is named as the room's member list in the account's store has
//! them ([D452](../../../../docs/architecture.md#decision-records)); no
//! server is asked. The SDK's room list reports a room again after each sync
//! that brings something for it and after its member list is read whole, both
//! once the store has the new members, so a name that becomes known later is
//! read then.

use kyubi_core::room_order::{LatestNames, LatestSays, latest_names};
use matrix_sdk::latest_events::LatestEventValue;
use matrix_sdk::ruma::events::room::member::MembershipState;
use matrix_sdk::ruma::events::room::message::{
    FormattedBody, MessageFormat, MessageType, Relation, RoomMessageEventContent,
};
use matrix_sdk::ruma::events::{
    AnyMessageLikeEventContent, AnySyncStateEvent, AnySyncTimelineEvent,
};
use matrix_sdk::ruma::html::{HtmlSanitizerMode, RemoveReplyFallback};
use matrix_sdk::ruma::{OwnedUserId, UserId};
use matrix_sdk_ui::room_list_service::RoomListItem;

use super::readers::person_in;
use super::rows::{Keys, Person};

/// A room's latest message.
#[derive(Clone, PartialEq, Eq)]
pub struct Latest {
    /// What it is.
    pub kind: LatestKind,
    /// Who sent it, or who joined or asks to join; `None` for an
    /// invitation.
    pub by: Option<Person>,
    /// Whether a line that shows it names them, and where (D452).
    pub names: LatestNames,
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
            .field("kind", &self.kind)
            .finish_non_exhaustive()
    }
}

/// What a room's latest message is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LatestKind {
    /// A text or a notice.
    Text,
    /// An emote: its text says what the sender does.
    Emote,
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

impl LatestKind {
    /// Whether it is something that somebody wrote or shared in the room,
    /// and no news of who is in it.
    #[must_use]
    pub const fn written(self) -> bool {
        match self {
            Self::Text
            | Self::Emote
            | Self::Image
            | Self::Video
            | Self::Audio
            | Self::File
            | Self::Location
            | Self::LiveLocation
            | Self::Sticker
            | Self::Poll
            | Self::Call
            | Self::Other => true,
            Self::Invitation | Self::Joined | Self::Knock => false,
        }
    }

    /// What it is to the rule of whom the line names.
    const fn says(self) -> LatestSays {
        match self {
            Self::Text
            | Self::Image
            | Self::Video
            | Self::Audio
            | Self::File
            | Self::Location
            | Self::LiveLocation
            | Self::Sticker
            | Self::Poll
            | Self::Call
            | Self::Other => LatestSays::Message,
            Self::Emote => LatestSays::Emote,
            Self::Joined | Self::Knock => LatestSays::Happening,
            Self::Invitation => LatestSays::Invitation,
        }
    }
}

/// What a room's latest event says, before its sender is looked up.
struct Said {
    kind: LatestKind,
    body: String,
    html: Option<String>,
}

impl Said {
    fn of(kind: LatestKind) -> Self {
        Self {
            kind,
            body: String::new(),
            html: None,
        }
    }
}

/// The room's latest message, if the SDK has one, with its sender as the
/// account's store has them.
pub(super) async fn latest(keys: &Keys, item: &RoomListItem) -> Option<Latest> {
    let (by, said) = said(item.latest_event(), item.own_user_id())?;
    let by = match by {
        Some(user) => Some(person_in(item, keys, &user).await),
        None => None,
    };
    Some(Latest {
        kind: said.kind,
        by,
        names: latest_names(said.kind.says()),
        body: said.body,
        html: said.html,
    })
}

/// What the event the SDK took for the latest says, and who sent it, or
/// `None` for an invitation; `me` is the account.
fn said(event: LatestEventValue, me: &UserId) -> Option<(Option<OwnedUserId>, Said)> {
    let invitation = || (None, Said::of(LatestKind::Invitation));
    match event {
        LatestEventValue::None => None,
        LatestEventValue::RemoteInvite { .. } => Some(invitation()),
        LatestEventValue::Remote(event) => match event.raw().deserialize().ok()? {
            AnySyncTimelineEvent::MessageLike(event) => Some((
                Some(event.sender().to_owned()),
                message(event.original_content()?)?,
            )),
            AnySyncTimelineEvent::State(event) => {
                let kind = match &event {
                    AnySyncStateEvent::BeaconInfo(_) => LatestKind::LiveLocation,
                    // The SDK takes the account's own invitations and joins,
                    // and others' knocks. Whoever joins or knocks sends the
                    // event; an invitation is the inviter's.
                    AnySyncStateEvent::RoomMember(member) if member.state_key() != me => {
                        LatestKind::Knock
                    }
                    AnySyncStateEvent::RoomMember(member)
                        if *member.membership() == MembershipState::Invite =>
                    {
                        return Some(invitation());
                    }
                    AnySyncStateEvent::RoomMember(_) => LatestKind::Joined,
                    _ => return None,
                };
                Some((Some(event.sender().to_owned()), Said::of(kind)))
            }
        },
        LatestEventValue::LocalIsSending(value)
        | LatestEventValue::LocalHasBeenSent { value, .. }
        | LatestEventValue::LocalCannotBeSent(value) => Some((
            Some(me.to_owned()),
            message(value.content.deserialize().ok()?)?,
        )),
    }
}

/// A message-like event the SDK took for the latest, as the row shows it.
fn message(content: AnyMessageLikeEventContent) -> Option<Said> {
    let kind = match content {
        AnyMessageLikeEventContent::RoomMessage(content) => return Some(text(content)),
        AnyMessageLikeEventContent::UnstablePollStart(poll) => {
            return Some(Said {
                body: poll.poll_start().question.text.clone(),
                ..Said::of(LatestKind::Poll)
            });
        }
        AnyMessageLikeEventContent::Sticker(_) => LatestKind::Sticker,
        AnyMessageLikeEventContent::CallInvite(_)
        | AnyMessageLikeEventContent::RtcNotification(_) => LatestKind::Call,
        _ => return None,
    };
    Some(Said::of(kind))
}

/// An `m.room.message`: an edit as the message it makes of the edited one,
/// and a reply without the quote old clients put in its text.
fn text(mut content: RoomMessageEventContent) -> Said {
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
        MessageType::Emote(m) => (
            LatestKind::Emote,
            Some(&*m.body),
            html(m.formatted.as_ref()),
        ),
        MessageType::ServerNotice(m) => (LatestKind::Text, Some(&*m.body), None),
        MessageType::Image(m) => (LatestKind::Image, m.caption(), html(m.formatted_caption())),
        MessageType::Video(m) => (LatestKind::Video, m.caption(), html(m.formatted_caption())),
        MessageType::Audio(m) => (LatestKind::Audio, m.caption(), html(m.formatted_caption())),
        MessageType::File(m) => (LatestKind::File, m.caption(), html(m.formatted_caption())),
        MessageType::Location(_) => (LatestKind::Location, None, None),
        other => (LatestKind::Other, Some(other.body()), None),
    };
    Said {
        kind,
        body: body.unwrap_or_default().to_owned(),
        html,
    }
}

#[cfg(test)]
mod tests {
    use matrix_sdk::deserialized_responses::TimelineEvent;
    use matrix_sdk::ruma::events::room::message::{
        ImageMessageEventContent, ReplacementMetadata, RoomMessageEventContentWithoutRelation,
    };
    use matrix_sdk::ruma::serde::Raw;
    use matrix_sdk::ruma::{mxc_uri, owned_event_id, user_id};
    use serde_json::json;

    use super::*;

    fn line(content: RoomMessageEventContent) -> (LatestKind, String, Option<String>) {
        let latest = text(content);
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
    fn an_emote_is_told_from_a_text() {
        let (kind, body, _) = line(RoomMessageEventContent::emote_plain("waves"));
        assert_eq!((kind, body.as_str()), (LatestKind::Emote, "waves"));
        let (kind, ..) = line(RoomMessageEventContent::notice_plain("done"));
        assert_eq!(kind, LatestKind::Text);
    }

    /// D452, B393: an invitation is its sender's event, and the line is not
    /// "Hana joined"; whoever joins or knocks is the sender.
    #[test]
    fn a_member_event_is_told_of_whom_it_is_about() {
        let me = user_id!("@alice:example.org");
        let hana = user_id!("@hana:example.org");
        for (sender, about, membership, by, kind) in [
            (hana, me, "invite", None, LatestKind::Invitation),
            (me, me, "join", Some(me), LatestKind::Joined),
            (hana, hana, "knock", Some(hana), LatestKind::Knock),
        ] {
            let event = Raw::new(&json!({
                "type": "m.room.member",
                "event_id": "$one",
                "origin_server_ts": 1,
                "sender": sender,
                "state_key": about,
                "content": { "membership": membership },
            }))
            .expect("the event serializes")
            .cast_unchecked();
            let latest = LatestEventValue::Remote(TimelineEvent::from_plaintext(event));
            let (found, said) = said(latest, me).expect("the event has a line");
            assert_eq!((found.as_deref(), said.kind), (by, kind), "{membership}");
        }
    }

    #[test]
    fn neither_text_nor_name_is_in_the_debug_output() {
        let latest = Latest {
            kind: LatestKind::Text,
            by: Some(Person::new(
                &Keys::default(),
                user_id!("@hana:example.org"),
                Some("Hana".to_owned()),
                None,
            )),
            names: LatestNames::Before,
            body: "a secret".to_owned(),
            html: None,
        };
        let shown = format!("{latest:?}").to_lowercase();
        assert!(
            !shown.contains("secret") && !shown.contains("hana"),
            "{shown}"
        );
    }
}
