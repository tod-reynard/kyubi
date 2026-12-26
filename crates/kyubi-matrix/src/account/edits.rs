// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Editing and deleting messages
//! ([D250](../../../../docs/architecture.md#decision-records)).
//!
//! What may be edited and deleted is the core's
//! (`kyubi_core::message_edit`, ME-1 and ME-8), asked here with the
//! timeline's own item and the room's power levels as they are when the
//! command arrives, whatever the UI showed. An edit replaces the whole
//! message, so it is made to keep what the user did not touch: an emote
//! stays one, a file keeps its file, and those its text did not show stay
//! mentioned (D410). Both take the
//! send-as check's permit by value (SA-7).

use kyubi_core::message_edit::{Deletion, MessageKind, Standing, deletion, may_edit};
use matrix_sdk::Room;
use matrix_sdk::event_handler::EventHandlerDropGuard;
use matrix_sdk::room::edit::EditedContent;
use matrix_sdk::ruma::events::room::message::{
    EmoteMessageEventContent, FormattedBody, MessageType, RoomMessageEventContentWithoutRelation,
};
use matrix_sdk::ruma::events::room::power_levels::SyncRoomPowerLevelsEvent;
use matrix_sdk_ui::timeline::{
    EventSendState, EventTimelineItem, MsgLikeKind, Timeline, TimelineEventItemId,
    TimelineItemContent,
};
use tokio::sync::{mpsc, oneshot};

use super::actor::{AccountEvent, SendError};
use super::held::drop_edits;
use super::long_messages::{self, TooLarge};
use super::mentions::{self, DraftText, SentAs};
use super::rows::{RoomKey, RowKey, SendFailure};
use super::send_as::{Message, SendAs, Target, content};
use super::threads::ThreadKey;
use crate::markdown::Outgoing;

/// What of a message an edit replaces.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Replaces {
    /// Nothing: no message, or one of a kind that is not edited, such as a
    /// notice, a poll or a sticker.
    #[default]
    Nothing,
    /// A text message's text.
    Text,
    /// An emote's text.
    Emote,
    /// The caption of a file, an image, a sound or a video.
    Caption {
        /// Whether it has one. Without one the message's `body` is the
        /// file's name.
        given: bool,
    },
}

impl Replaces {
    /// What an edit of `event` replaces.
    pub(crate) fn of(event: &EventTimelineItem) -> Self {
        let Some(message) = event.content().as_message() else {
            return Self::Nothing;
        };
        let caption = |caption: Option<&str>| Self::Caption {
            given: caption.is_some(),
        };
        match message.msgtype() {
            MessageType::Text(_) => Self::Text,
            MessageType::Emote(_) => Self::Emote,
            MessageType::Audio(content) => caption(content.caption()),
            MessageType::File(content) => caption(content.caption()),
            MessageType::Image(content) => caption(content.caption()),
            MessageType::Video(content) => caption(content.caption()),
            _ => Self::Nothing,
        }
    }

    /// The core's form of it.
    #[must_use]
    pub fn kind(self) -> MessageKind {
        match self {
            Self::Nothing => MessageKind::Other,
            Self::Text => MessageKind::Text,
            Self::Emote => MessageKind::Emote,
            Self::Caption { .. } => MessageKind::Media,
        }
    }

    /// The message that takes the place of one of this kind.
    fn content(self, message: Message) -> Option<EditedContent> {
        let Outgoing { body, html } = message.text;
        let mentions = Some(message.mentions);
        match self {
            Self::Nothing => None,
            Self::Text => {
                let mut message = content(Outgoing { body, html }, SentAs::Text);
                message.mentions = mentions;
                Some(EditedContent::RoomMessage(message))
            }
            Self::Emote => {
                let emote = match html {
                    Some(html) => EmoteMessageEventContent::html(body, html),
                    None => EmoteMessageEventContent::plain(body),
                };
                let mut message =
                    RoomMessageEventContentWithoutRelation::new(MessageType::Emote(emote));
                message.mentions = mentions;
                Some(EditedContent::RoomMessage(message))
            }
            // An empty caption is none.
            Self::Caption { .. } => Some(EditedContent::MediaCaption {
                formatted_caption: html.map(FormattedBody::html),
                caption: (!body.trim().is_empty()).then_some(body),
                mentions,
            }),
        }
    }
}

/// What the account may redact in a room, by its power levels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RedactRights {
    /// Its own messages.
    pub own: bool,
    /// Other people's.
    pub others: bool,
}

impl RedactRights {
    /// The rights in `room` now; none when its power levels cannot be read.
    pub async fn read(room: &Room) -> Self {
        let Ok(levels) = room.power_levels().await else {
            return Self::default();
        };
        let user = room.own_user_id();
        Self {
            own: levels.user_can_redact_own_event(user),
            others: levels.user_can_redact_event_of_other(user),
        }
    }
}

/// Says what the account may redact in a room whose timeline is open: when
/// it opens, and when the room's power levels changed it.
pub(crate) struct RightsWatch {
    sdk_room: Room,
    room: RoomKey,
    events: mpsc::UnboundedSender<AccountEvent>,
    /// What was said last.
    said: Option<RedactRights>,
    changes: mpsc::UnboundedReceiver<()>,
    /// Takes the event handler away with the watch.
    _handler: EventHandlerDropGuard,
}

impl RightsWatch {
    pub(crate) fn new(
        sdk_room: Room,
        room: RoomKey,
        events: mpsc::UnboundedSender<AccountEvent>,
    ) -> Self {
        let (levels, changes) = mpsc::unbounded_channel();
        let handler = sdk_room.add_event_handler(move |_: SyncRoomPowerLevelsEvent| {
            let levels = levels.clone();
            async move {
                let _gone = levels.send(());
            }
        });
        let guard = sdk_room.client().event_handler_drop_guard(handler);
        Self {
            sdk_room,
            room,
            events,
            said: None,
            changes,
            _handler: guard,
        }
    }

    /// Reads the rights and says them, where they are not what was said
    /// last. False once nobody listens.
    pub(crate) async fn say(&mut self) -> bool {
        let rights = RedactRights::read(&self.sdk_room).await;
        if self.said == Some(rights) {
            return true;
        }
        self.said = Some(rights);
        let room = self.room;
        self.events
            .send(AccountEvent::RedactRights { room, rights })
            .is_ok()
    }

    /// Waits until the room's power levels change.
    pub(crate) async fn changed(&mut self) {
        if self.changes.recv().await.is_none() {
            // The handler lives as long as the watch, so this is not reached.
            std::future::pending::<()>().await;
        }
    }
}

/// Which message, by the open timeline that shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    /// The room.
    pub room: RoomKey,
    /// The thread, for a row of a thread's timeline.
    pub thread: Option<ThreadKey>,
    /// The row.
    pub row: RowKey,
}

/// What becomes of the message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    /// It is replaced by this text, or its caption is.
    Edit {
        /// The text, as the composer has it, and whom it mentions.
        text: DraftText,
        /// Whether the room's composer read Markdown when the edit began,
        /// which the text was written for: read the other way it would show
        /// the marks, and what they hide.
        markdown: bool,
    },
    /// It is redacted, or dropped from the send queue where the homeserver
    /// does not have it.
    Delete {
        /// Whether the user confirmed acting on a row that another
        /// account's key decrypted (KS-24).
        confirmed: bool,
        /// Whether the question said that the message has not been sent
        /// yet: such an answer takes back, and never redacts.
        unsent: bool,
        /// Why, for the room to read: a redaction's reason is never
        /// encrypted.
        reason: Option<String>,
    },
    /// What holds back the room's sends (`super::held`) is sent again. It
    /// may be of a message no timeline shows, so the row is not read.
    SendAgain {
        /// [`Held::id`](super::held::Held::id), as the user was shown it.
        held: u64,
    },
    /// What holds back the room's sends is dropped. The row is not read.
    GiveUp {
        /// As for [`Self::SendAgain`].
        held: u64,
    },
}

/// A command that edits or deletes a message.
#[derive(Debug)]
pub struct ChangeMessage {
    /// The panel's account, and the user's confirmation.
    pub send_as: SendAs,
    /// The context of the panel that shows the message.
    pub target: Target,
    /// Which message.
    pub place: Place,
    /// What becomes of it.
    pub change: Change,
    /// Answered when queued.
    pub done: oneshot::Sender<Result<(), SendError>>,
}

/// Where a message stands with the homeserver.
pub(crate) fn standing(event: &EventTimelineItem) -> Standing {
    match event.send_state() {
        None | Some(EventSendState::Sent { .. }) => Standing::Held,
        Some(EventSendState::NotSentYet { .. }) => Standing::Sending,
        Some(EventSendState::SendingFailed { .. }) => Standing::Failed,
    }
}

/// What the account did to a message that the homeserver has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Done {
    /// It edited the message.
    Edited,
    /// It deleted the message.
    Deleted,
}

/// An edit or a deletion of a message that is still in the send queue, and
/// where it stands there. The row already shows what it does, so without
/// this a failure would not be seen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unsent {
    /// What the account did.
    pub done: Done,
    /// Why it failed; `None` while it waits.
    pub failed: Option<SendFailure>,
}

impl Unsent {
    /// What of `event` the homeserver does not have yet. A deletion counts
    /// before an edit, which it makes pointless.
    pub(crate) fn of(event: &EventTimelineItem) -> Option<Self> {
        let of = |done, state: Option<&EventSendState>| match state {
            None | Some(EventSendState::Sent { .. }) => None,
            Some(EventSendState::NotSentYet { .. }) => Some(Self { done, failed: None }),
            Some(EventSendState::SendingFailed { error, .. }) => Some(Self {
                done,
                failed: Some(SendFailure::of(error)),
            }),
        };
        of(Done::Deleted, event.redaction_send_state())
            .or_else(|| of(Done::Edited, event.edit_send_state()))
    }
}

/// Whether an event is a message that is not deleted yet.
fn deletable(event: &EventTimelineItem) -> bool {
    match event.content() {
        TimelineItemContent::MsgLike(message) => !matches!(message.kind, MsgLikeKind::Redacted),
        _ => false,
    }
}

/// The HTML of a message's text or caption.
fn formatted(message: &MessageType) -> Option<&str> {
    let formatted = match message {
        MessageType::Text(content) => content.formatted.as_ref(),
        MessageType::Emote(content) => content.formatted.as_ref(),
        MessageType::Audio(content) => content.formatted_caption(),
        MessageType::File(content) => content.formatted_caption(),
        MessageType::Image(content) => content.formatted_caption(),
        MessageType::Video(content) => content.formatted_caption(),
        _ => None,
    };
    formatted.map(|formatted| formatted.body.as_str())
}

/// Replaces `event` of `timeline` by `message`.
///
/// # Errors
///
/// [`SendError::NotEditable`] when the core does not let it be edited (ME-1),
/// and [`SendError::Queue`] when the SDK does not take the edit.
pub(crate) async fn edit(
    timeline: &Timeline,
    event: &EventTimelineItem,
    mut message: Message,
) -> Result<(), SendError> {
    let replaces = Replaces::of(event);
    let readable = !event.content().is_unable_to_decrypt();
    if let Some(before) = event.content().as_message() {
        message.mentions = mentions::of_edit(
            message.mentions,
            before.mentions(),
            formatted(before.msgtype()),
            &message.text.body,
        );
    }
    // The server refuses an event past Matrix's limit (D670).
    if !long_messages::edit_fits(timeline.room(), &message) {
        return Err(SendError::TooLarge(TooLarge::Edit));
    }
    let content = replaces
        .content(message)
        .filter(|_| may_edit(event.is_own(), readable, replaces.kind(), standing(event)))
        .ok_or(SendError::NotEditable)?;
    timeline
        .edit(&event.identifier(), content)
        .await
        .map_err(|e| SendError::Queue(Box::new(e)))
}

/// Deletes `event` of `timeline`; with `unsent`, only where the homeserver
/// does not have it. `reason` goes with a redaction as it is, for the room
/// and its servers to read.
///
/// # Errors
///
/// [`SendError::NotDeletable`] when the core does not let it be deleted
/// (ME-8), [`SendError::SentMeanwhile`] when an `unsent` one has reached the
/// homeserver, and [`SendError::Queue`] when the SDK does not take the
/// redaction.
pub(crate) async fn delete(
    timeline: &Timeline,
    event: &EventTimelineItem,
    unsent: bool,
    reason: Option<&str>,
) -> Result<(), SendError> {
    let rights = RedactRights::read(timeline.room()).await;
    let answer = deletion(
        event.is_own(),
        deletable(event),
        standing(event),
        rights.own,
        rights.others,
    );
    match answer {
        Deletion::No => Err(SendError::NotDeletable),
        Deletion::Redact if unsent => Err(SendError::SentMeanwhile),
        // The SDK redacts an event the homeserver has, and takes back one
        // that still waits in the send queue.
        Deletion::Discard | Deletion::Redact => {
            let id = event.identifier();
            if let TimelineEventItemId::EventId(id) = &id {
                drop_edits(timeline.room(), id).await?;
            }
            timeline
                .redact(&id, reason)
                .await
                .map_err(|e| SendError::Queue(Box::new(e)))
        }
    }
}
