// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Room operations the SDK has no call for
//! ([matrix-sdk.md](../../docs/implementation/matrix-sdk.md#crates-and-names)).

use matrix_sdk::config::RequestConfig;
use matrix_sdk::ruma::UserId;
use matrix_sdk::ruma::api::client::membership::invite_user::v3::{
    InvitationRecipient, InviteUserId, Request,
};
use matrix_sdk::{Client, Room};

use crate::reason::Reason;

/// Invites `user` without the MSC4268 history share: the `/invite` request
/// that `Room::invite_user_by_id` sends once its share returns, and the
/// members reload it does after it (matrix-sdk 0.20.0, `room/mod.rs`
/// L2139-2156). The share-on-invite switch is fixed when the client is
/// built, so this is the only way to skip it. It is called for the user's
/// choice after a failed share
/// ([accounts-and-crypto.md](../../docs/accounts-and-crypto.md#when-the-history-share-fails-q70)),
/// and by `account::moderation` where there is no history to share. `config`
/// replaces the client's own retries and timeout. With `reason` everyone in
/// the room can read why, and so can the person invited.
///
/// # Errors
///
/// When the request fails.
pub async fn invite_without_history(
    client: &Client,
    room: &Room,
    user: &UserId,
    reason: Option<&Reason>,
    config: Option<RequestConfig>,
) -> Result<(), matrix_sdk::HttpError> {
    let mut whom = InviteUserId::new(user.to_owned());
    whom.reason = Reason::field(reason);
    let recipient = InvitationRecipient::UserId(whom);
    client
        .send(Request::new(room.room_id().to_owned(), recipient))
        .with_request_config(config)
        .await?;
    room.mark_members_missing();
    Ok(())
}
