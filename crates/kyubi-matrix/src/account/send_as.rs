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
//! its account has joined the room, and the resolved `composer.confirm_send`
//! into the core's plain facts and asks `kyubi_core::send::send_check`. The
//! `SendPermit` it answers with is the only way to the actor's send
//! functions, which take it by value. This file decides nothing: it
//! converts, asks and carries out the answer (D15, D18).
//!
//! `composer.confirm_send` is read through the room-scope lookups of D54.
//! An actor started without a lookup route has no settings store at all,
//! so the setting is its registered default, `never`; a route that cannot
//! resolve it refuses the send ([`SendError::SettingUnread`]), and nothing
//! is sent.

use kyubi_core::send::{ConfirmSend, Refusal, SendAnswer, SendContext, SendFacts, SendPermit};
use matrix_sdk::{Client, RoomState};

use super::actor::SendError;
use super::room_settings::{self, RoomSettingsLookups};
use super::rows::{Keys, RoomKey};
use crate::storage::AcctId;

/// The setting that asks for a confirmation before a send.
pub const CONFIRM_SEND: &str = "composer.confirm_send";

/// Who a send command is sent as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SendAs {
    /// The `acct-id` of the composer, or of the panel the action ran in.
    pub acct: AcctId,
    /// The account the user's confirmation named, when the command carries
    /// one (`composer.confirm_send`).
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

/// The actor's side of the send-as check: its own account, its settings
/// route, and whether a send has been confirmed this session. Public so
/// tests can drive it against a mock server without a running actor.
pub struct SendChecks {
    acct: AcctId,
    lookups: Option<RoomSettingsLookups>,
    confirmed: bool,
}

impl SendChecks {
    /// The checks of the actor of `acct`, with its room-scope settings
    /// route.
    #[must_use]
    pub fn new(acct: AcctId, lookups: Option<RoomSettingsLookups>) -> Self {
        Self {
            acct,
            lookups,
            confirmed: false,
        }
    }

    /// Asks the core whether `as_` may send to `room`, with `relation`'s
    /// target context for a reply or reaction, and answers with the
    /// permit.
    ///
    /// # Errors
    ///
    /// [`SendError::Refused`] or [`SendError::ConfirmSend`] as the core
    /// answers, and [`SendError::SettingUnread`] when `composer.confirm_send`
    /// cannot be read for the room.
    pub async fn check(
        &mut self,
        client: &Client,
        keys: &Keys,
        as_: SendAs,
        room: RoomKey,
        relation: Option<Target>,
    ) -> Result<SendPermit, SendError> {
        let sdk_room = keys.room_id(room).and_then(|id| client.get_room(&id));
        let joined = sdk_room
            .as_ref()
            .is_some_and(|r| r.state() == RoomState::Joined);
        let confirm = match &sdk_room {
            Some(sdk_room) => self.confirm_send(client, sdk_room).await?,
            // A room the account does not know is not joined: the check
            // refuses before any confirmation (SA-6).
            None => ConfirmSend::Never,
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
        match kyubi_core::send::send_check(
            facts,
            core_acct(self.acct),
            joined,
            confirm,
            self.confirmed,
        ) {
            SendAnswer::Permit(permit) => {
                // The session has confirmed a send once a confirmed command
                // is let through (`first-in-session`).
                if as_.confirmed_for == Some(as_.acct) {
                    self.confirmed = true;
                }
                Ok(permit)
            }
            SendAnswer::NeedsConfirmation => Err(SendError::ConfirmSend),
            SendAnswer::Refused(refusal) => Err(SendError::Refused(match refusal {
                Refusal::NotOwnAccount => SendRefusal::NotOwnAccount,
                Refusal::NotJoined => SendRefusal::NotJoined,
                Refusal::CrossContext => SendRefusal::CrossContext,
            })),
        }
    }

    /// Whether a permit names this actor's own account. The core's check
    /// binds it (SA-4); the send functions look again before they send.
    pub(crate) fn own(&self, permit: &SendPermit) -> bool {
        permit.account().raw() == core_acct(self.acct).raw()
    }

    /// The resolved `composer.confirm_send` for `room`.
    async fn confirm_send(
        &self,
        client: &Client,
        room: &matrix_sdk::Room,
    ) -> Result<ConfirmSend, SendError> {
        let Some(lookups) = &self.lookups else {
            return Ok(ConfirmSend::Never);
        };
        let inputs = room_settings::read_inputs(client, room).await;
        let value = lookups
            .ask(&self.acct.to_string(), &inputs, &[CONFIRM_SEND.to_owned()])
            .await
            .and_then(|values| values.into_iter().next().flatten());
        match value.as_ref().and_then(serde_json::Value::as_str) {
            Some("never") => Ok(ConfirmSend::Never),
            Some("first-in-session") => Ok(ConfirmSend::FirstInSession),
            Some("always") => Ok(ConfirmSend::Always),
            _ => Err(SendError::SettingUnread),
        }
    }
}
