// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The one place that sends the state of a room
//! ([D1092](../../../../docs/architecture.md#decision-records);
//! [verification.md §185](../../../../docs/verification.md#185-encrypted-room-state)).
//!
//! In a room whose state is encrypted nothing leaves in the clear but what a
//! homeserver acts on or knows anyway. Which form an event leaves in is the
//! core's (`sending`, ST-5). [`send_state`] asks it, and `clippy.toml` keeps
//! the SDK's own ways to send state out of everything else.
//!
//! The SDK encrypts by its own knowledge of the room and its own list of
//! types, and sends in the clear what these leave out. So it is asked only
//! where both agree with the core, and what the core has leave in the clear
//! goes past it.
//!
//! A state that leaves encrypted is held back as a message is while a member's
//! verified identity has changed (D1097). That is asked here too, so that no
//! way to change a room can forget it.

use kyubi_core::encrypted_state::{Sending, sending};
use matrix_sdk::config::RequestConfig;
use matrix_sdk::ruma::api::client::state::send_state_event;
use matrix_sdk::ruma::events::{AnyStateEventContent, StateEventType};
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::{Error, Room};

use super::encrypted_state::says_so;
use super::moderation::{Failure, Stop, state};
use super::read_only::{HeldBack, ReadOnly};
use super::rows::Keys;

/// By what a state may leave encrypted.
#[derive(Clone, Copy)]
pub(super) struct Seals<'a> {
    /// Whether the room's state is encrypted, of [`encrypts_state`].
    pub(super) on: bool,
    /// Who says whether a member's changed identity holds it back.
    pub(super) gate: &'a ReadOnly,
}

/// Why a state was not sent, or is not known to be.
#[derive(Debug, thiserror::Error)]
pub(super) enum StateError {
    /// A member's changed identity holds it back; nothing was sent.
    #[error(transparent)]
    HeldBack(#[from] HeldBack),
    /// The SDK's reason.
    #[error(transparent)]
    Sdk(#[from] Error),
}

/// Whether `room` encrypts its state: for good where the account has seen
/// that it does (ST-3), and else by what the homeserver holds now, since a
/// sync may not have brought it yet.
///
/// # Errors
///
/// The homeserver didn't say, or the user stopped.
pub(super) async fn encrypts_state(
    keys: &Keys,
    room: &Room,
    stop: &mut Stop,
) -> Result<bool, Failure> {
    if keys.sealed_state().once_on(room.room_id()) || room.encryption_state().is_state_encrypted() {
        return Ok(true);
    }
    let kind = StateEventType::RoomEncryption;
    let held = state(&room.client(), room, kind, "", stop).await?;
    Ok(held.is_some_and(|content| says_so(&content)))
}

/// Sends the state `(kind, key)` of `room`, encrypted where the room's state
/// is, as `seals` says.
///
/// Dropping this ends it, so nothing leaves once the user was told that it
/// failed. The keys for the members that were not sent by then go with the
/// next event: the SDK keeps them.
///
/// # Errors
///
/// Why it was held back, or the SDK's error, of which [`not_sent`] tells
/// those that say that nothing was sent, because it would have to be encrypted
/// and can't be.
pub(super) async fn send_state(
    room: &Room,
    at: (&StateEventType, &str),
    content: Raw<AnyStateEventContent>,
    seals: Seals<'_>,
    config: Option<RequestConfig>,
) -> Result<(), StateError> {
    let now = || form(room, at.0, Some(seals.on));
    let mut leaves = now();
    if leaves == Sending::Sealed {
        seals.gate.check_sealed_state(room).await?;
        // The check may have waited. The answer can only be that it can't be
        // encrypted any more: what was not asked about never leaves so.
        leaves = now();
    }
    Ok(send(room, at, content, leaves, config).await?)
}

/// Whether a state of type `kind` would leave `room` now, as [`send_state`]
/// has it, without sending one: for what has to go out before it and can't be
/// taken back.
///
/// # Errors
///
/// As those of [`send_state`].
pub(super) async fn would_leave(
    room: &Room,
    kind: &StateEventType,
    seals: Seals<'_>,
) -> Result<(), StateError> {
    match form(room, kind, Some(seals.on)) {
        Sending::Plain => Ok(()),
        Sending::Sealed => Ok(seals.gate.check_sealed_state(room).await?),
        Sending::Refused => Err(Error::InsufficientData.into()),
    }
}

/// Sends the state `(kind, key)` of `room` where it is one that leaves in the
/// clear in every room, and else nothing.
///
/// # Errors
///
/// As those of the SDK's in [`send_state`].
pub(super) async fn send_plain_state(
    room: &Room,
    at: (&StateEventType, &str),
    content: Raw<AnyStateEventContent>,
    config: Option<RequestConfig>,
) -> matrix_sdk::Result<()> {
    send(room, at, content, form(room, at.0, None), config).await
}

/// In which form a state of `room` leaves now, where `on` says whether the
/// room's state is encrypted, if that is known.
fn form(room: &Room, kind: &StateEventType, on: Option<bool>) -> Sending {
    let can_seal = room.encryption_state().is_state_encrypted();
    sending(&kind.to_string(), on, can_seal)
}

#[expect(
    clippy::disallowed_methods,
    reason = "the one place that sends state (D1092)"
)]
async fn send(
    room: &Room,
    (kind, key): (&StateEventType, &str),
    content: Raw<AnyStateEventContent>,
    leaves: Sending,
    config: Option<RequestConfig>,
) -> matrix_sdk::Result<()> {
    // The SDK looks whether the room's state is encrypted as soon as it is
    // first polled, below: since `form` said so nothing was waited for.
    match leaves {
        Sending::Plain => {
            let id = room.room_id().to_owned();
            let request =
                send_state_event::v3::Request::new_raw(id, kind.clone(), key.to_owned(), content);
            let client = room.client();
            client.send(request).with_request_config(config).await?;
        }
        Sending::Sealed => {
            let name = kind.to_string();
            let event = room.send_state_event_raw(&name, key, content);
            match config {
                Some(config) => event.with_request_config(config).await?,
                None => event.await?,
            };
        }
        Sending::Refused => return Err(Error::InsufficientData),
    }
    Ok(())
}

/// Whether an error of [`send_state`] says that the event couldn't be
/// encrypted, so that nothing was sent.
pub(super) fn not_sent(error: &Error) -> bool {
    matches!(
        error,
        Error::InsufficientData
            | Error::NoOlmMachine
            | Error::BadCryptoStoreState
            | Error::CryptoStoreError(_)
            | Error::OlmError(_)
            | Error::MegolmError(_)
            | Error::SerdeJson(_)
    )
}
