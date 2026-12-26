// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Sending an answer to a message that its room's timeline has not loaded:
//! the one that a stored draft answers
//! ([D692](../../../../../docs/architecture.md#decision-records)).

use kyubi_core::key_pool::ConfirmRead;
use kyubi_core::replied::{DraftStep, draft_step};
use matrix_sdk::room::reply::{EnforceThread, Reply};
use matrix_sdk::ruma::OwnedEventId;
use matrix_sdk::ruma::events::AnyMessageLikeEventContent;
use matrix_sdk::ruma::events::room::message::{
    AddMentions, Relation, RoomMessageEventContent, RoomMessageEventContentWithoutRelation,
};
use matrix_sdk::ruma::events::sticker::StickerEventContentWithoutRelation;

use super::{
    Actor, Command, LookupFor, RowAction, SendAs, SendError, StickerSend, Target, sent_logged,
};
use crate::account::attachments::FileRelation;
use crate::account::quotes::Answered;
use crate::account::rows::{RoomKey, RowKey};

impl Actor {
    /// Whether `command` answers, in the room's main timeline, a message
    /// that the replied-to messages hold.
    pub(super) fn answers_held(&self, command: &Command) -> bool {
        let answered = match command {
            Command::SendReply { room, row, .. } => Some((*room, *row)),
            Command::SendSticker(send) if send.thread.is_none() => {
                send.answers.map(|row| (send.room, row))
            }
            Command::SendAttachment {
                room,
                thread: None,
                answers,
                ..
            } => answers.map(|row| (*room, row)),
            _ => None,
        };
        let quotes = self.keys.quotes();
        answered.is_some_and(|(room, row)| quotes.answered(&self.keys, room, row).is_some())
    }

    /// Carries out a command for which [`Self::answers_held`] holds.
    pub(super) async fn send_held(&mut self, command: Command) {
        let _busy = self.busy.raise();
        let (to, row, action, confirmed, done) = match command {
            Command::SendReply {
                send_as,
                room,
                row,
                target,
                body,
                confirmed,
                done,
            } => {
                let to = (send_as, room, target);
                (to, row, RowAction::Reply(body), confirmed, done)
            }
            Command::SendSticker(StickerSend {
                send_as,
                room,
                target,
                answers: Some(row),
                image,
                confirmed,
                done,
                ..
            }) => {
                let sticker = Box::new(image.as_sticker());
                let to = (send_as, room, target);
                (to, row, RowAction::Sticker(sticker), confirmed, done)
            }
            Command::SendAttachment {
                send_as,
                room,
                target,
                answers: Some(row),
                send,
                confirmed,
                done,
                ..
            } => {
                let to = (send_as, room, target);
                (to, row, RowAction::File(send), confirmed, done)
            }
            // `answers_held` holds for no other.
            _ => return,
        };
        let result = self.answer_quote(to, row, action, confirmed).await;
        let _answered = done.send(sent_logged(result));
    }

    /// Checks and sends an answer to the message `row` stands for, one that
    /// the replied-to messages hold, as `check_and_act` does to one of the
    /// timeline: the question of whose keys decrypted it comes first, the
    /// send-as check after it, and then the question again, since the
    /// message may have been deleted or become pooled in between. The answer
    /// is made from what is held of the message, so nothing is asked of the
    /// homeserver.
    async fn answer_quote(
        &mut self,
        (send_as, room, relation): (SendAs, RoomKey, Target),
        row: RowKey,
        action: RowAction,
        confirmed: bool,
    ) -> Result<(), SendError> {
        self.may_answer(room, row, confirmed)?;
        let permit = self
            .send_checks
            .check(
                &self.client,
                &self.keys,
                send_as,
                room,
                LookupFor::Room,
                Some(relation),
            )
            .await?;
        let room = self.permitted_room(&permit)?;
        let open = self.timelines.get(&room).ok_or(SendError::NotOpen)?;
        let quote = self.may_answer(room, row, confirmed)?;
        let own = self.client.user_id();
        let content: AnyMessageLikeEventContent = match action {
            RowAction::Reply(body) => {
                let message = self.outgoing(room, LookupFor::Room, &body).await?;
                let reply = quote.reply(own, message, AddMentions::Yes);
                reply.ok_or(SendError::NoSuchRow)?.into()
            }
            RowAction::Sticker(mut sticker) => {
                let empty = RoomMessageEventContentWithoutRelation::text_plain("");
                // A sticker has no field that could name whom it mentions.
                let reply = quote.reply(own, empty, AddMentions::No);
                sticker.relates_to = sticker_relation(reply.ok_or(SendError::NoSuchRow)?);
                (*sticker).into()
            }
            RowAction::File(send) => {
                let empty = RoomMessageEventContentWithoutRelation::text_plain("");
                let reply = quote.reply(own, empty, AddMentions::Yes);
                let answer = reply.as_ref().and_then(FileRelation::of);
                let answer = answer.ok_or(SendError::NoSuchRow)?;
                return Box::pin(self.send_attachment(permit, Some(answer), &send)).await;
            }
            // Nobody reacts to a message of a draft's reply line.
            RowAction::React(_) => return Err(SendError::NoSuchRow),
        };
        // Boxed, as is the caller's future of this: together they are too
        // deep for the compiler to lay out.
        let sent = Box::pin(open.timeline.send(content)).await;
        sent.map(|_handle| ())
            .map_err(|e| SendError::Queue(Box::new(e)))
    }

    /// The held message `row` stands for, if an answer to it may go out as
    /// it stands now: the core's `draft_step` (RP-11).
    fn may_answer(
        &self,
        room: RoomKey,
        row: RowKey,
        confirmed: bool,
    ) -> Result<Answered, SendError> {
        let held = self.keys.quotes().answered(&self.keys, room, row);
        let quote = held.ok_or(SendError::NoSuchRow)?;
        // No reply reads `key_pool.confirm` (KS-41).
        match draft_step(quote.shown, ConfirmRead::Unresolved, confirmed) {
            DraftStep::Send => Ok(quote),
            DraftStep::AskFirst => Err(SendError::NeedsConfirmation),
            DraftStep::Wait | DraftStep::Refuse => Err(SendError::NoSuchRow),
        }
    }
}

/// The answer to `event` as the SDK gives a text one: in the thread `event`
/// is in, if any, and with a mention of who sent it.
pub(super) const fn answer_to(event_id: OwnedEventId) -> Reply {
    Reply {
        event_id,
        enforce_thread: EnforceThread::MaybeThreaded,
        add_mentions: AddMentions::Yes,
    }
}

/// The relation of a sticker that answers what `message` answers: the one a
/// text has, a thread's where the event is in one.
pub(super) fn sticker_relation(
    message: RoomMessageEventContent,
) -> Option<Relation<StickerEventContentWithoutRelation>> {
    match message.relates_to {
        Some(Relation::Reply(reply)) => Some(Relation::Reply(reply)),
        Some(Relation::Thread(thread)) => Some(Relation::Thread(thread)),
        _ => None,
    }
}
