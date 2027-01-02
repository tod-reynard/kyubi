// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The send-as check in the account actor
//! ([accounts-and-crypto.md, Never sending from the wrong account](../../../docs/accounts-and-crypto.md#never-sending-from-the-wrong-account);
//! [verification.md §9](../../../docs/verification.md#9-sending-account-checks),
//! SA-4 to SA-8).
//!
//! Every send command carries the `acct-id` of the composer it came from,
//! and a reply or reaction the (`acct-id`, room) of the panel its target row
//! was selected in. The actor converts those, its own `acct-id`, whether
//! its account has joined the room, and what reading `writing.composer.confirm_send`
//! gave into the core's plain facts and asks the core's `SendSession`
//! (`kyubi_core::send`), which asks `send_check` and keeps whether the
//! session has confirmed a send (SA-12). The `SendPermit` it answers with
//! is the only way to the actor's send functions, which take it by value.
//! This file decides nothing: it converts, asks and carries out the answer
//! (D15, D18).
//!
//! `writing.composer.confirm_send` is read through the room-scope lookups of D54,
//! and the outcome goes to the core as it is (SA-11): the value read, a
//! read that failed, or no settings at all for an actor started without a
//! lookup route. The core takes the setting's registered default, `never`,
//! for an actor without settings, and refuses the send when the read
//! failed ([`SendError::SettingUnread`]), so nothing is sent.

use kyubi_core::send::{
    ConfirmRead, ConfirmSend, Refusal, SendAnswer, SendContext, SendFacts, SendPermit, SendSession,
};
use matrix_sdk::ruma::events::Mentions;
use matrix_sdk::ruma::events::room::message::RoomMessageEventContentWithoutRelation;
use matrix_sdk::{Client, RoomState};

use super::actor::SendError;
use super::mentions::{self, DraftText, ReadAs, SentAs};
use super::room_settings::{self, LookupFor, RoomSettingsLookups};
use super::rows::{Keys, RoomKey};
use crate::markdown::{self, Named, Outgoing, SpoilerTooLong};
use crate::storage::AcctId;

/// The setting that asks for a confirmation before a send.
pub const CONFIRM_SEND: &str = "writing.composer.confirm_send";

/// The setting that has a room's messages read as Markdown (D180).
pub const MARKDOWN: &str = "writing.composer.markdown";

/// The event content of `text`, sent as `kind`.
pub(super) fn content(text: Outgoing, kind: SentAs) -> RoomMessageEventContentWithoutRelation {
    type Content = RoomMessageEventContentWithoutRelation;
    let Outgoing { body, html } = text;
    match (kind, html) {
        (SentAs::Text, Some(html)) => Content::text_html(body, html),
        (SentAs::Text, None) => Content::text_plain(body),
        (SentAs::Emote, Some(html)) => Content::emote_html(body, html),
        (SentAs::Emote, None) => Content::emote_plain(body),
        (SentAs::Notice, Some(html)) => Content::notice_html(body, html),
        (SentAs::Notice, None) => Content::notice_plain(body),
    }
}

/// Who a send command is sent as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SendAs {
    /// The `acct-id` of the composer, or of the panel the action ran in.
    pub acct: AcctId,
    /// The account the user's confirmation named, when the command carries
    /// one (`writing.composer.confirm_send`).
    pub confirmed_for: Option<AcctId>,
}

impl SendAs {
    /// A send as `acct`, without a confirmation.
    #[must_use]
    pub fn new(acct: AcctId) -> Self {
        Self {
            acct,
            confirmed_for: None,
        }
    }
}

/// The context of a reply's or reaction's target row: the (`acct-id`, room)
/// of the panel the row was selected in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Target {
    /// The panel's account.
    pub acct: AcctId,
    /// The panel's room, in that account's interner.
    pub room: RoomKey,
}

/// Why the send-as check refused a command.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum SendRefusal {
    /// The command names another account than the actor's own.
    #[error("the command names another account")]
    NotOwnAccount,
    /// The account has not joined the room.
    #[error("the account has not joined the room")]
    NotJoined,
    /// The relation's target row is of another context.
    #[error("the target row belongs to another context")]
    CrossContext,
}

/// The core's number for an `acct-id`, as the key pool converts it.
fn core_acct(acct: AcctId) -> kyubi_core::key_pool::AcctId {
    kyubi_core::key_pool::AcctId::new(acct.as_u128())
}

/// What the user's confirmation of a command confirms.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Confirms {
    /// The session's sends, where `writing.composer.confirm_send` asks once.
    Session,
    /// The command alone: the question before a deletion does not ask
    /// whether to send as the account (D250).
    Itself,
}

/// How a send is asked about: what the user's confirmation counts for, and
/// whether the room's settings or a thread's say if one is needed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Asked {
    /// What a confirmation counts for.
    pub scope: Confirms,
    /// Whose settings are read.
    pub target: LookupFor,
}

/// A message as it is sent: its text, and whom it mentions.
#[derive(Clone, Debug)]
pub struct Message {
    /// Its `body` and its `formatted_body`.
    pub text: Outgoing,
    /// Its `m.mentions`, which every message has (D410).
    pub mentions: Mentions,
    /// Its `msgtype`.
    pub sent_as: SentAs,
}

impl From<Message> for RoomMessageEventContentWithoutRelation {
    fn from(message: Message) -> Self {
        let mut content = content(message.text, message.sent_as);
        content.mentions = Some(message.mentions);
        content
    }
}

/// What `draft` is sent as, read as Markdown or as typed, or hidden where
/// the draft says so ([`ReadAs::Hidden`]).
///
/// # Errors
///
/// [`SendError::SpoilerTooLong`] as [`markdown::render`] says.
pub(crate) async fn read_as(
    markdown: bool,
    client: &Client,
    keys: &Keys,
    draft: &DraftText,
) -> Result<Message, SendError> {
    let resolved = mentions::resolve(client, keys, draft).await;
    Ok(Message {
        text: text_as(markdown, draft, &resolved.named)?,
        mentions: resolved.mentions,
        sent_as: draft.sent_as,
    })
}

/// The text of `draft` as [`read_as`] sends it, with its mentions `named`.
pub(super) fn text_as(
    markdown: bool,
    draft: &DraftText,
    named: &[Named],
) -> Result<Outgoing, SpoilerTooLong> {
    match &draft.read_as {
        ReadAs::Hidden { reason } => markdown::hidden_with(&draft.text, named, reason),
        _ if markdown => markdown::render_with(&draft.text, named),
        _ => Ok(markdown::typed_with(&draft.text, named)),
    }
}

/// The actor's side of the send-as check: its own account, its settings
/// route, and the core's record of whether a send has been confirmed this
/// session. Public so tests can drive it against a mock server without a
/// running actor.
pub struct SendChecks {
    acct: AcctId,
    lookups: Option<RoomSettingsLookups>,
    session: SendSession,
}

impl SendChecks {
    /// The checks of the actor of `acct`, with its room-scope settings
    /// route.
    #[must_use]
    pub fn new(acct: AcctId, lookups: Option<RoomSettingsLookups>) -> Self {
        Self {
            acct,
            lookups,
            session: SendSession::unconfirmed(),
        }
    }

    /// Asks the core whether `as_` may send to `room`, or to a thread of it
    /// when `target` says so, with `relation`'s
    /// target context for a reply or reaction, and answers with the
    /// permit.
    ///
    /// # Errors
    ///
    /// [`SendError::Refused`] or [`SendError::ConfirmSend`] as the core
    /// answers, [`SendError::SettingUnread`] when `writing.composer.confirm_send`
    /// cannot be read for the room, and [`SendError::Busy`] while its send
    /// queue does not answer (D794).
    pub async fn check(
        &mut self,
        client: &Client,
        keys: &Keys,
        as_: SendAs,
        room: RoomKey,
        target: LookupFor,
        relation: Option<Target>,
    ) -> Result<SendPermit, SendError> {
        let asked = Asked {
            scope: Confirms::Session,
            target,
        };
        self.check_for(asked, client, keys, as_, room, relation)
            .await
    }

    /// [`Self::check`], where the user's confirmation counts for the scope
    /// `asked` says.
    ///
    /// # Errors
    ///
    /// As [`Self::check`].
    pub async fn check_for(
        &mut self,
        asked: Asked,
        client: &Client,
        keys: &Keys,
        as_: SendAs,
        room: RoomKey,
        relation: Option<Target>,
    ) -> Result<SendPermit, SendError> {
        let Asked { scope, target } = asked;
        let sdk_room = keys.room_id(room).and_then(|id| client.get_room(&id));
        let joined = sdk_room
            .as_ref()
            .is_some_and(|r| r.state() == RoomState::Joined);
        if let Some(sdk_room) = sdk_room.as_ref().filter(|_| joined) {
            super::held::answers(sdk_room).await?;
        }
        let read = match &sdk_room {
            Some(sdk_room) => self.confirm_send(client, sdk_room, target).await,
            // Nothing is read for a room the account does not know. It is
            // not joined, which the check refuses first (SA-11).
            None => ConfirmRead::Failed,
        };
        let facts = SendFacts {
            account: core_acct(as_.acct),
            room: room.0,
            relation: relation.map(|t| SendContext {
                account: core_acct(t.acct),
                room: t.room.0,
            }),
            confirmed_for: as_.confirmed_for.map(core_acct),
        };
        // The core notes the session's confirmation with the permit it
        // issues for a confirmed command (SA-12).
        let mut itself = SendSession::unconfirmed();
        let session = match scope {
            Confirms::Session => &mut self.session,
            Confirms::Itself => &mut itself,
        };
        match session.check(facts, core_acct(self.acct), joined, read) {
            SendAnswer::Permit(permit) => Ok(permit),
            SendAnswer::NeedsConfirmation => Err(SendError::ConfirmSend),
            SendAnswer::Refused(Refusal::SettingUnread) => Err(SendError::SettingUnread),
            SendAnswer::Refused(Refusal::NotOwnAccount) => {
                Err(SendError::Refused(SendRefusal::NotOwnAccount))
            }
            SendAnswer::Refused(Refusal::NotJoined) => {
                Err(SendError::Refused(SendRefusal::NotJoined))
            }
            SendAnswer::Refused(Refusal::CrossContext) => {
                Err(SendError::Refused(SendRefusal::CrossContext))
            }
        }
    }

    /// The actor's own account.
    pub(crate) const fn acct(&self) -> AcctId {
        self.acct
    }

    /// The room-scope settings route, which the attachment path reads
    /// `privacy.attachments.unstrippable` through.
    pub(crate) const fn lookups(&self) -> Option<&RoomSettingsLookups> {
        self.lookups.as_ref()
    }

    /// Whether a permit names this actor's own account. The core's check
    /// binds it (SA-4); the send functions look again before they send.
    pub(crate) fn own(&self, permit: &SendPermit) -> bool {
        permit.account().raw() == core_acct(self.acct).raw()
    }

    /// What the message `draft` is sent to `room`, or to a thread of it, as,
    /// with its mentions: read as Markdown when
    /// the room's `writing.composer.markdown` is on, and as typed when it is off
    /// (D180), unless the draft itself says how (D461), which reads no
    /// setting.
    ///
    /// # Errors
    ///
    /// [`SendError::MarkdownUnread`] when the setting cannot be read for the
    /// room, so that nothing goes out in a form the user did not choose, and
    /// [`SendError::SpoilerTooLong`] as [`markdown::render`] says.
    pub async fn outgoing(
        &self,
        client: &Client,
        keys: &Keys,
        room: RoomKey,
        target: LookupFor,
        draft: &DraftText,
    ) -> Result<Message, SendError> {
        let markdown = self
            .reads_markdown(client, keys, room, target, draft)
            .await?;
        read_as(markdown, client, keys, draft).await
    }

    /// Whether `draft` is read as Markdown.
    pub(super) async fn reads_markdown(
        &self,
        client: &Client,
        keys: &Keys,
        room: RoomKey,
        target: LookupFor,
        draft: &DraftText,
    ) -> Result<bool, SendError> {
        match &draft.read_as {
            ReadAs::Setting => self.markdown(client, keys, room, target).await,
            ReadAs::Markdown => Ok(true),
            ReadAs::Typed | ReadAs::Hidden { .. } => Ok(false),
        }
    }

    /// The `writing.composer.markdown` of the room, or of a thread of it. An actor started without a settings
    /// route takes the registered default, on.
    ///
    /// # Errors
    ///
    /// [`SendError::MarkdownUnread`] when the setting cannot be read for the
    /// room, so that nothing goes out in a form the user did not choose.
    pub(crate) async fn markdown(
        &self,
        client: &Client,
        keys: &Keys,
        room: RoomKey,
        target: LookupFor,
    ) -> Result<bool, SendError> {
        let Some(lookups) = &self.lookups else {
            return Ok(true);
        };
        let sdk_room = keys
            .room_id(room)
            .and_then(|id| client.get_room(&id))
            .ok_or(SendError::MarkdownUnread)?;
        let inputs = room_settings::read_inputs_for(client, &sdk_room, target).await;
        lookups
            .ask(&self.acct.to_string(), &inputs, &[MARKDOWN.to_owned()])
            .await
            .and_then(|values| values.into_iter().next().flatten())
            .and_then(|value| value.as_bool())
            .ok_or(SendError::MarkdownUnread)
    }

    /// What reading `writing.composer.confirm_send` for `room` gave: its value,
    /// a read that failed, or no settings to read.
    async fn confirm_send(
        &self,
        client: &Client,
        room: &matrix_sdk::Room,
        target: LookupFor,
    ) -> ConfirmRead {
        let Some(lookups) = &self.lookups else {
            return ConfirmRead::Absent;
        };
        let inputs = room_settings::read_inputs_for(client, room, target).await;
        let value = lookups
            .ask(&self.acct.to_string(), &inputs, &[CONFIRM_SEND.to_owned()])
            .await
            .and_then(|values| values.into_iter().next().flatten());
        match value.as_ref().and_then(serde_json::Value::as_str) {
            Some("never") => ConfirmRead::Value(ConfirmSend::Never),
            Some("first-in-session") => ConfirmRead::Value(ConfirmSend::FirstInSession),
            Some("always") => ConfirmRead::Value(ConfirmSend::Always),
            _ => ConfirmRead::Failed,
        }
    }
}
