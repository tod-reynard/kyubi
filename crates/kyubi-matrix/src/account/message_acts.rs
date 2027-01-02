// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! One act on several messages of a room: a reaction or a report (D1011;
//! [ui-and-keyboard.md, Selecting several](../../../../docs/ui-and-keyboard.md#selecting-several)).
//!
//! The actor finds the messages and asks the checks of one such act for each
//! ([`Command::Messages`](super::actor::Command::Messages)): the key pool's
//! question (KS-24) and, for a reaction, the send-as check. Then the
//! requests go out one after the other on a task of its own, each in the
//! account's turn (`super::steer`), so that the user can pause and cancel
//! them and the account does its other work meanwhile. Whether a message
//! still wants the reaction is asked right before each request, since the
//! user may have reacted by hand while the others waited.
//!
//! One message is reacted to through the SDK's send queue and its local
//! echo (`Actor::press_reaction`). Several are not: the queue would take
//! them all at once, and nothing could be paused.

use std::sync::Arc;

use kyubi_core::send::SendPermit;
use kyubi_core::ticks::{React, Reactable, react_all};
use kyubi_core::wrong_account;
use matrix_sdk::Client;
use matrix_sdk::Room;
use matrix_sdk::ruma::api::client::redact::redact_event;
use matrix_sdk::ruma::api::client::room::report_content;
use matrix_sdk::ruma::api::error::ErrorKind;
use matrix_sdk::ruma::events::reaction::ReactionEventContent;
use matrix_sdk::ruma::events::relation::{Annotation, RelationType};
use matrix_sdk::ruma::events::{
    AnySyncMessageLikeEvent, AnySyncTimelineEvent, SyncMessageLikeEvent,
};
use matrix_sdk::ruma::{OwnedEventId, TransactionId};
use matrix_sdk_ui::timeline::Timeline;
use tokio::sync::{mpsc, oneshot};

use super::actor::SendError;
use super::moderation::{Failure, Sent, Tries, once, room_of};
use super::reactions::{Reacted, plain};
use super::read_only::ReadOnly;
use super::room_settings::LookupFor;
use super::rows::{Keys, RoomKey, RowKey};
use super::send_as::{SendAs, Target};
use super::steer::Stop;
use crate::log_events;

/// What is done to each message.
#[derive(Clone, PartialEq, Eq)]
pub enum MessagesAct {
    /// React with `key`, or take the account's own reaction back.
    React {
        /// The reaction's key.
        key: String,
        /// Whether it is sent to those that lack it, and not taken back from
        /// those that have it.
        adds: bool,
        /// The account it goes out as.
        send_as: SendAs,
        /// The context of the panel the messages were chosen in.
        target: Target,
    },
    /// Report the message to the account's homeserver.
    Report {
        /// The reason the user typed, the same for each; may be empty.
        reason: String,
    },
}

impl MessagesAct {
    /// The act as a written-out word, for the log outline.
    pub const fn name(&self) -> &'static str {
        match self {
            Self::React { adds: true, .. } => "react",
            Self::React { adds: false, .. } => "take_back",
            Self::Report { .. } => "report",
        }
    }
}

impl std::fmt::Debug for MessagesAct {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

/// The answers, each with its message's place in the command's list.
pub type MessagesAnswers = mpsc::UnboundedReceiver<(usize, Result<(), Failure>)>;

/// An act on several messages of one room.
#[derive(Debug)]
pub struct MessagesCommand {
    /// The room, whose live timeline is open.
    pub room: RoomKey,
    /// The messages, in the order they are acted on.
    pub rows: Vec<RowKey>,
    /// What is done to each.
    pub act: MessagesAct,
    /// Whether the user confirmed acting on messages the key pool decrypted.
    pub confirmed: bool,
    /// What pauses and cancels it.
    pub stop: Stop,
    /// Where each message's answer goes, once the act has begun.
    pub answers: mpsc::UnboundedSender<(usize, Result<(), Failure>)>,
    /// Answered when it begins, or with why nothing is sent at all.
    pub done: oneshot::Sender<Result<(), SendError>>,
}

/// One message to act on.
pub(super) struct Step {
    pub(super) event: OwnedEventId,
    /// The send-as check's permit, for a reaction (SA-7). The request goes
    /// to the room it names.
    pub(super) permit: Option<SendPermit>,
    /// Whether the message stands in the room's timeline or in a thread's,
    /// whose settings may be others.
    pub(super) target: LookupFor,
}

/// An act that has begun.
pub(super) struct Run {
    pub(super) client: Client,
    pub(super) keys: Keys,
    pub(super) read_only: ReadOnly,
    pub(super) timeline: Arc<Timeline>,
    pub(super) room: RoomKey,
    pub(super) act: MessagesAct,
    pub(super) stop: Stop,
}

impl Run {
    /// Acts on each of `steps` and answers it once; `None` for a message
    /// that is not there.
    pub(super) async fn all(
        mut self,
        steps: Vec<Option<Step>>,
        answers: mpsc::UnboundedSender<(usize, Result<(), Failure>)>,
    ) {
        for (at, step) in steps.into_iter().enumerate() {
            let answer = match step {
                _ if self.stop.asked() => Err(Failure::Stopped),
                None => Err(Failure::NoSuchMessage),
                Some(step) => self.one(at, &step).await,
            };
            log_events::ended!(
                matches!(answer, Ok(()) | Err(Failure::Stopped)), info | warn,
                name: log_events::ACCOUNT_MESSAGE_ACTED,
                act = self.act.name(),
                outcome = answer.err().map_or("done", Failure::name)
            );
            let _gone = answers.send((at, answer));
        }
    }

    /// Acts on one message. After a pause it is judged again.
    async fn one(&mut self, at: usize, step: &Step) -> Result<(), Failure> {
        let room = step
            .permit
            .as_ref()
            .map_or(self.room, |permit| RoomKey(permit.room()));
        let mut tries = Tries::new(&self.stop, vec![at]);
        loop {
            // The turn is kept from what is read to what is then sent.
            let _kept = self.stop.keep().await?;
            let sdk_room = room_of(&self.client, &self.keys, room)?;
            let sent = match &self.act {
                MessagesAct::React { key, adds, .. } => {
                    let act = wrong_account::Act::Reaction;
                    self.read_only.check_in(act, room, step.target).await?;
                    match self.judge(&step.event, key, *adds).await? {
                        React::Leave => return Ok(()),
                        React::Add => react(&sdk_room, &step.event, key, &mut tries).await?,
                        React::TakeBack => {
                            self.take_back(&sdk_room, &step.event, key, &mut tries)
                                .await?
                        }
                    }
                }
                MessagesAct::Report { reason } => {
                    let act = wrong_account::Act::Report;
                    self.read_only.check_account(act).await?;
                    self.report(&sdk_room, &step.event, reason, &mut tries)
                        .await?
                }
            };
            if let Sent::Got(()) = sent {
                return Ok(());
            }
        }
    }

    /// What the reaction `key` does to the message `event` now. One the
    /// timeline holds no longer is as it was when the act was chosen.
    async fn judge(&self, event: &OwnedEventId, key: &str, adds: bool) -> Result<React, Failure> {
        let own = match self.timeline.item_by_event_id(event).await {
            Some(item) if item.content().is_redacted() => return Err(Failure::NoSuchMessage),
            Some(item) => !Reacted::to(&item, self.client.user_id())
                .taken_back(key)
                .is_empty(),
            None => !adds,
        };
        let one = Reactable {
            may_add: adds,
            may_take_back: !adds,
            own,
        };
        Ok(react_all(&[one]).first().copied().unwrap_or(React::Leave))
    }

    /// Takes back each reaction of the account's to `event` that means what
    /// `key` does (D513).
    async fn take_back(
        &self,
        room: &Room,
        event: &OwnedEventId,
        key: &str,
        tries: &mut Tries,
    ) -> Result<Sent<()>, Failure> {
        let own = self.own_reactions(room, event, key).await;
        if own.is_empty() {
            return Err(Failure::NoSuchMessage);
        }
        for reaction in own {
            let request = redact_event::v3::Request::new(
                room.room_id().to_owned(),
                reaction,
                TransactionId::new(),
            );
            let request = self.client.send(request).with_request_config(once());
            let sent = tries
                .act(async move { request.await.map(|_done| ()).map_err(Into::into) })
                .await?;
            if matches!(sent, Sent::Paused) {
                return Ok(sent);
            }
        }
        Ok(Sent::Got(()))
    }

    /// The account's reactions to `event` that mean what `key` does, from
    /// what this computer holds of the room. The timeline's own reactions
    /// come from there too, but do not say which event each is.
    async fn own_reactions(
        &self,
        room: &Room,
        event: &OwnedEventId,
        key: &str,
    ) -> Vec<OwnedEventId> {
        let Some(caches) = self.client.event_cache() else {
            return Vec::new();
        };
        let Ok((cache, _tasks)) = caches.room(room.room_id()).await else {
            return Vec::new();
        };
        let related = cache.find_event_relations(event, Some(vec![RelationType::Annotation]));
        let Ok(related) = related.await else {
            return Vec::new();
        };
        let own = related.iter().filter_map(|reaction| {
            // One that was taken back is redacted there.
            let AnySyncTimelineEvent::MessageLike(AnySyncMessageLikeEvent::Reaction(
                SyncMessageLikeEvent::Original(reaction),
            )) = reaction.raw().deserialize().ok()?
            else {
                return None;
            };
            let means = plain(&reaction.content.relates_to.key) == plain(key);
            let own = Some(&*reaction.sender) == self.client.user_id();
            (means && own).then_some(reaction.event_id)
        });
        own.collect()
    }

    /// Reports `event` to the account's homeserver, as
    /// `super::reporting` does one.
    async fn report(
        &self,
        room: &Room,
        event: &OwnedEventId,
        reason: &str,
        tries: &mut Tries,
    ) -> Result<Sent<()>, Failure> {
        let mut request =
            report_content::v3::Request::new(room.room_id().to_owned(), event.clone());
        // An empty reason is sent as none.
        request.reason = (!reason.is_empty()).then(|| reason.to_owned());
        let request = self.client.send(request).with_request_config(once());
        tries
            .act(async move { request.await.map(|_done| ()).map_err(Into::into) })
            .await
    }
}

/// Sends the reaction `key` to `event`.
async fn react(
    room: &Room,
    event: &OwnedEventId,
    key: &str,
    tries: &mut Tries,
) -> Result<Sent<()>, Failure> {
    let annotation = Annotation::new(event.clone(), plain(key).to_owned());
    let content = ReactionEventContent::from(annotation);
    let request = room.send(content).with_request_config(once());
    tries
        .act(async move {
            match request.await {
                Ok(_sent) => Ok(()),
                // The account has this reaction there already, from another
                // of its devices.
                Err(error)
                    if matches!(
                        error.client_api_error_kind(),
                        Some(ErrorKind::DuplicateAnnotation)
                    ) =>
                {
                    Ok(())
                }
                Err(error) => Err(error),
            }
        })
        .await
}
