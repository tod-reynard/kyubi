// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The one place that sends the state of a room
//! ([D1092](../../../../docs/architecture.md#decision-records);
//! [verification.md §185](../../../../docs/verification.md#185-encrypted-room-state)).
//!
//! In a room whose state is encrypted nothing leaves in the clear but what a
//! homeserver acts on or knows anyway. Which form an event leaves in is the
//! core's (`sending`, ES-5). [`send_state`] asks it, and `clippy.toml` keeps
//! the SDK's own ways to send state out of everything else.
//!
//! The SDK encrypts by its own knowledge of the room and its own list of
//! types, and sends in the clear what these leave out. So it is asked only
//! where both agree with the core, and what the core has leave in the clear
//! goes past it.

use kyubi_core::encrypted_state::{Sending, sending};
use matrix_sdk::config::RequestConfig;
use matrix_sdk::ruma::api::client::state::send_state_event;
use matrix_sdk::ruma::events::{AnyStateEventContent, StateEventType};
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::{Error, Room};

use super::encrypted_state::says_so;
use super::moderation::{Failure, Stop, state};
use super::rows::Keys;

/// Whether `room` encrypts its state: for good where the account has seen
/// that it does (ES-3), and else by what the homeserver holds now, since a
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
/// is: `on`, of [`encrypts_state`]. Without it only what leaves in the clear
/// in every room is sent.
///
/// Dropping this ends it, so nothing leaves once the user was told that it
/// failed. The keys for the members that were not sent by then go with the
/// next event: the SDK keeps them.
///
/// # Errors
///
/// [`not_sent`] tells the errors that say that nothing was sent, because it
/// would have to be encrypted and can't be.
#[expect(
    clippy::disallowed_methods,
    reason = "the one place that sends state (D1092)"
)]
pub(super) async fn send_state(
    room: &Room,
    (kind, key): (&StateEventType, &str),
    content: Raw<AnyStateEventContent>,
    on: Option<bool>,
    config: Option<RequestConfig>,
) -> matrix_sdk::Result<()> {
    let name = kind.to_string();
    // The SDK looks at the same as soon as it is first polled, below: nothing
    // is waited for in between.
    let can_seal = room.encryption_state().is_state_encrypted();
    match sending(&name, on, can_seal) {
        Sending::Plain => {
            let id = room.room_id().to_owned();
            let request =
                send_state_event::v3::Request::new_raw(id, kind.clone(), key.to_owned(), content);
            let client = room.client();
            client.send(request).with_request_config(config).await?;
        }
        Sending::Sealed => {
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
