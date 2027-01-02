// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! An invitation that came to the account, for its desktop notification
//! ([D1248](../../../../docs/architecture.md#decision-records);
//! [verification.md §206](../../../../docs/verification.md#206-notifications-of-invitations)).
//!
//! `super::put_out` follows the account's own membership in every room, and
//! hands each room that it is newly invited to on to here. This reads what the
//! client has of the invitation and asks the homeserver nothing. Whether the
//! user is told, and whether by name, is `kyubi_core::invite_notice`'s. The
//! inbox lists every invitation by the room list, whatever comes of this.

use kyubi_core::notify::NotifySettings;
use kyubi_core::quiet::QuietHours;
use matrix_sdk::ruma::UserId;
use matrix_sdk::{Client, Room};

use super::encrypted_state::set_name;
use super::membership::shown_name;
use super::notify::settings_of;
use super::own_users::ProfileUsers;
use super::room_settings::RoomSettingsLookups;
use super::rows::{Keys, RoomKey};
use crate::log_events;
use crate::storage::AcctId;

/// An invitation that came.
#[derive(Clone, PartialEq, Eq)]
pub struct Invitation {
    /// The room, as the account's key.
    pub room: RoomKey,
    /// The name of who invites, or else their user ID.
    pub sender_name: String,
    /// Whether that is a name, which a snapshot may hold (D25).
    pub sender_named: bool,
    /// The room's name; empty where the invitation has none.
    pub room_name: String,
    /// Whether the account is in a direct chat with them.
    pub known: bool,
    /// Whether they are another account of the profile.
    pub own: bool,
    /// The settings that notifications of the room are decided with.
    pub settings: NotifySettings,
    /// The quiet hours.
    pub hours: QuietHours,
}

impl std::fmt::Debug for Invitation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Invitation")
            .field("room", &self.room)
            .field("known", &self.known)
            .finish_non_exhaustive()
    }
}

/// Whether the account is joined to a direct chat with `user`.
fn known(client: &Client, user: &UserId) -> bool {
    client.joined_rooms().iter().any(|room| {
        let with = room.direct_targets();
        with.iter().any(|target| target.as_str() == user.as_str())
    })
}

/// What the client has of the invitation to `room`; `None` where a setting
/// could not be read, so that nobody is told against the user's will, where the
/// client has no invitation, and where the user ignores who sent it: that their
/// homeserver holds it back is not relied on.
pub(super) async fn read(
    client: &Client,
    acct: AcctId,
    lookups: Option<&RoomSettingsLookups>,
    (keys, own_users): (&Keys, Option<&ProfileUsers>),
    room: &Room,
) -> Option<Invitation> {
    let Ok(read) = settings_of(client, acct, lookups, room).await else {
        tracing::warn!(
            name: log_events::ACCOUNT_NOTIFICATION_SKIPPED,
            reason = "setting_unread",
        );
        return None;
    };
    let invite = room.invite_details().await.ok()?;
    let by = invite.inviter_id;
    if client.is_user_ignored(&by).await {
        return None;
    }
    let name = invite.inviter.as_ref().and_then(|by| by.display_name());
    let name = name.and_then(shown_name);
    let own = own_users.is_some_and(|own| own.read().contains(&by));
    Some(Invitation {
        room: keys.room(room.room_id()),
        sender_named: name.is_some(),
        sender_name: name.unwrap_or_else(|| by.to_string()),
        room_name: set_name(keys, room).unwrap_or_default(),
        known: known(client, &by),
        own,
        settings: read.as_read.settings,
        hours: read.hours,
    })
}
