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
    AddMentions, Relation, ReplyWithinThread, RoomMessageEventContent,
    RoomMessageEventContentWithoutRelation,
};
use matrix_sdk::ruma::events::sticker::{StickerEventContent, StickerEventContentWithoutRelation};
use matrix_sdk_ui::Timeline;

use super::{
    Actor, Command, Confirmed, LookupFor, RowAction, SendAs, SendError, StickerSend, Target,
    ToThread, answering, sent_logged,
};
use crate::account::attachments::FileRelation;
use crate::account::edits::Place;
use crate::account::quotes::Answered;

impl Actor {
    /// Whether `command` answers a message that the replied-to messages hold,
    /// and no row of a timeline.
    pub(super) fn answers_held(&self, command: &Command) -> bool {
        let answered = match command {
            Command::SendReply { room, row, .. } => Some((*room, *row)),
            Command::SendSticker(send) => send.answers.map(|row| (send.room, row)),
            Command::SendAttachment { room, answers, .. } => answers.map(|row| (*room, row)),
            _ => None,
        };
        let quotes = self.keys.quotes();
        answered.is_some_and(|(room, row)| quotes.answered(&self.keys, room, row).is_some())
    }

    /// Carries out a command for which [`Self::answers_held`] holds.
    pub(super) async fn send_held(&mut self, command: Command) {
        let _busy = self.busy.raise();
        let (to, row, action, confirmed, done): ((_, (_, Option<ToThread>), _), _, _, _, _) =
            match command {
                Command::SendReply {
                    send_as,
                    room,
                    thread,
                    row,
                    target,
                    body,
                    notify,
                    confirmed,
                    done,
                } => {
                    let to = (send_as, (room, thread), target);
                    let action = RowAction::Reply { body, notify };
                    (to, row, action, confirmed, done)
                }
                Command::SendSticker(StickerSend {
                    send_as,
                    room,
                    target,
                    thread,
                    answers: Some(row),
                    image,
                    notify,
                    confirmed,
                    done,
                    ..
                }) => {
                    let sticker = Box::new(image.as_sticker());
                    let to = (send_as, (room, thread), target);
                    let action = RowAction::Sticker { sticker, notify };
                    (to, row, action, confirmed, done)
                }
                Command::SendAttachment {
                    send_as,
                    room,
                    target,
                    thread,
                    answers: Some(row),
                    send,
                    notify,
                    confirmed,
                    done,
                    ..
                } => {
                    let to = (send_as, (room, thread), target);
                    let action = RowAction::File { send, notify };
                    (to, row, action, confirmed, done)
                }
                // `answers_held` holds for no other.
                _ => return,
            };
        let (send_as, (room, thread), target) = to;
        let (place, confirmed) = answering(room, thread, row, confirmed);
        let result = self
            .answer_quote((send_as, place, target), action, confirmed)
            .await;
        if result.is_ok()
            && let Some(thread) = place.thread
        {
            self.threads.took_part(thread).await;
        }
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
        (send_as, place, relation): (SendAs, Place, Target),
        action: RowAction,
        confirmed: Confirmed,
    ) -> Result<(), SendError> {
        self.may_answer(place, confirmed).await?;
        let target = LookupFor::of(place.thread.as_ref());
        let permit = self
            .send_checks
            .check(
                &self.client,
                &self.keys,
                send_as,
                place.room,
                target,
                Some(relation),
            )
            .await?;
        let room = self.permitted_room(&permit)?;
        let (timeline, root) = match place.thread {
            None => (self.live_timeline(room), None),
            Some(thread) => {
                let root = self.threads.root_of(thread).ok_or(SendError::NotOpen)?;
                (self.threads.open_timeline(room, thread), Some(root.1))
            }
        };
        let (timeline, _) = timeline.ok_or(SendError::NotOpen)?;
        let root = root.as_deref();
        let quote = self.may_answer(place, confirmed).await?;
        let own = self.client.user_id();
        let content: AnyMessageLikeEventContent = match action {
            RowAction::Reply { body, notify } => {
                let message = self.outgoing(room, target, &body).await?;
                let reply = quote.reply(own, message, notify, root);
                reply.ok_or(SendError::NoSuchRow)?.into()
            }
            RowAction::Sticker { sticker, notify } => {
                let empty = RoomMessageEventContentWithoutRelation::text_plain("");
                let reply = quote.reply(own, empty, notify, root);
                let reply = reply.ok_or(SendError::NoSuchRow)?;
                return Box::pin(send_sticker(&timeline, *sticker, reply)).await;
            }
            RowAction::File { send, notify } => {
                let empty = RoomMessageEventContentWithoutRelation::text_plain("");
                let reply = quote.reply(own, empty, notify, root);
                let answer = reply.as_ref().and_then(FileRelation::of);
                let answer = answer.ok_or(SendError::NoSuchRow)?;
                let to = (timeline.room(), target);
                return Box::pin(self.send_attachment(permit, to, Some(answer), &send)).await;
            }
            // Nobody reacts to a message of a draft's reply line.
            RowAction::React(_) => return Err(SendError::NoSuchRow),
        };
        // Boxed, as is the caller's future of this: together they are too
        // deep for the compiler to lay out.
        let sent = Box::pin(timeline.send(content)).await;
        sent.map(|_handle| ())
            .map_err(|e| SendError::Queue(Box::new(e)))
    }

    /// The held message `row` stands for, if an answer to it may go out as
    /// it stands now: the core's `draft_step` (RP-11). In a thread the
    /// answer is one to the thread's root too, as in `check_and_act`.
    async fn may_answer(&self, place: Place, confirmed: Confirmed) -> Result<Answered, SendError> {
        let Place { room, thread, row } = place;
        let held = self.keys.quotes().answered(&self.keys, room, row);
        let quote = held.ok_or(SendError::NoSuchRow)?;
        // No reply reads `key_pool.confirm` (KS-41).
        match draft_step(quote.shown, ConfirmRead::Unresolved, confirmed.row) {
            DraftStep::Send => {}
            DraftStep::AskFirst => return Err(SendError::NeedsConfirmation),
            DraftStep::Wait | DraftStep::Refuse => return Err(SendError::NoSuchRow),
        }
        if let Some(thread) = thread.filter(|_| !confirmed.root) {
            self.root_asked(room, thread).await?;
        }
        Ok(quote)
    }
}

/// The answer to `event` as the SDK gives a text one. In a thread's timeline
/// it stands in the thread and is no fallback for clients without threads
/// (D1437); in the room's it is in the thread `event` is in, if any.
pub(super) const fn answer_to(
    event_id: OwnedEventId,
    target: LookupFor,
    add_mentions: AddMentions,
) -> Reply {
    Reply {
        event_id,
        enforce_thread: match target {
            LookupFor::Thread => EnforceThread::Threaded(ReplyWithinThread::Yes),
            LookupFor::Room => EnforceThread::MaybeThreaded,
        },
        add_mentions,
    }
}

/// The field of an event's content that says whom it mentions.
const MENTIONS: &str = "m.mentions";

/// Queues `sticker` as the answer that `message`, a text, is. Whom that
/// mentions goes beside the sticker's content, which has no field for it in
/// ruma-events 0.36.0; the push rule for a mention asks for it in any event.
pub(super) async fn send_sticker(
    timeline: &Timeline,
    mut sticker: StickerEventContent,
    message: RoomMessageEventContent,
) -> Result<(), SendError> {
    let mentions = serde_json::to_value(message.mentions.clone().unwrap_or_default());
    let mentions =
        mentions.map_err(|e| SendError::Queue(Box::new(matrix_sdk::Error::from(e).into())))?;
    sticker.relates_to = sticker_relation(message);
    let beside = serde_json::Map::from_iter([(MENTIONS.to_owned(), mentions)]);
    timeline
        .send_with_extra_content(sticker.into(), Some(beside))
        .await
        .map(|_handle| ())
        .map_err(|e| SendError::Queue(Box::new(e)))
}

/// The relation of a sticker that answers what `message` answers: the one a
/// text has, a thread's where the event is in one.
fn sticker_relation(
    message: RoomMessageEventContent,
) -> Option<Relation<StickerEventContentWithoutRelation>> {
    match message.relates_to {
        Some(Relation::Reply(reply)) => Some(Relation::Reply(reply)),
        Some(Relation::Thread(thread)) => Some(Relation::Thread(thread)),
        _ => None,
    }
}
