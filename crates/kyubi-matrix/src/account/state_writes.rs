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
use matrix_sdk::{EncryptionState, Error, Room};
use tracing::Instrument as _;

use super::rows::Keys;

/// Whether `room` encrypts its state; `None` while nobody can say. Once it
/// has, it does for good (ES-3), whatever the SDK holds now.
pub(super) async fn encrypts_state(keys: &Keys, room: &Room) -> Option<bool> {
    if keys.sealed_state().marks(room.room_id()).is_some() {
        return Some(true);
    }
    match room.latest_encryption_state().await {
        Ok(EncryptionState::StateEncrypted) => Some(true),
        Ok(EncryptionState::Encrypted | EncryptionState::NotEncrypted) => Some(false),
        Ok(EncryptionState::Unknown) | Err(_) => None,
    }
}

/// Sends the state `(kind, key)` of `room`, encrypted where the room's state
/// is.
///
/// # Errors
///
/// [`not_sent`] tells the errors that say that nothing was sent, because it
/// would have to be encrypted and can't be.
pub(super) async fn send_state(
    keys: &Keys,
    room: &Room,
    (kind, key): (&StateEventType, &str),
    content: Raw<AnyStateEventContent>,
    config: Option<RequestConfig>,
) -> matrix_sdk::Result<()> {
    let name = kind.to_string();
    // What leaves in the clear in every room needs no answer first.
    let on = match sending(&name, None, false) {
        Sending::Plain => Some(false),
        Sending::Sealed | Sending::Refused => encrypts_state(keys, room).await,
    };
    let can_seal = room.encryption_state().is_state_encrypted();
    match sending(&name, on, can_seal) {
        Sending::Plain => {
            let id = room.room_id().to_owned();
            let request =
                send_state_event::v3::Request::new_raw(id, kind.clone(), key.to_owned(), content);
            let client = room.client();
            client.send(request).with_request_config(config).await?;
            Ok(())
        }
        Sending::Sealed => sealed(room, name, key.to_owned(), content, config).await,
        Sending::Refused => Err(Error::InsufficientData),
    }
}

/// Has the SDK encrypt an event and send it. Whoever waits may give up on it,
/// but then it still goes on: the room's key can be on its way to the members.
#[expect(
    clippy::disallowed_methods,
    reason = "the one place that sends state (D1092)"
)]
async fn sealed(
    room: &Room,
    kind: String,
    key: String,
    content: Raw<AnyStateEventContent>,
    config: Option<RequestConfig>,
) -> matrix_sdk::Result<()> {
    let room = room.clone();
    let send = async move {
        let event = room.send_state_event_raw(&kind, &key, content);
        match config {
            Some(config) => event.with_request_config(config).await,
            None => event.await,
        }
    };
    let sent = tokio::spawn(send.in_current_span()).await;
    sent.map_err(|_ended| Error::InsufficientData)??;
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
