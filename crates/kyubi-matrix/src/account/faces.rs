// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What stands for a room in a list (D1380): whether it is drawn as the
//! person it is a direct chat with, and which picture it has. The account's
//! store has all that is read here, and the homeserver is asked nothing. The
//! core decides (`kyubi_core::room_list::room_face`, RL-25, RL-26).

use kyubi_core::room_list;
use matrix_sdk::ruma::events::room::member::MembershipState;
use matrix_sdk::ruma::{OwnedMxcUri, OwnedUserId, UserId};
use matrix_sdk::{Room, RoomState};

use super::avatars::{AvatarKey, Face, seed};
use super::encrypted_state::room_avatar;
use super::rows::Keys;

/// The user IDs the account's `m.direct` names `room` for. A third-party
/// identifier (an invited email address) in the account data is no user ID,
/// and is left out.
pub(super) fn direct_users(room: &Room) -> Vec<OwnedUserId> {
    room.direct_targets()
        .iter()
        .filter_map(|target| target.as_user_id())
        .map(ToOwned::to_owned)
        .collect()
}

/// What stands for `room`, as the account has it.
pub(super) async fn room_face(keys: &Keys, room: &Room) -> Face {
    let direct = direct_users(room);
    let company = match &*direct {
        [named] => company(room, named).await,
        // The core draws it as a room, whoever is in it.
        _ => Company::default(),
    };
    let key = |uri: Option<OwnedMxcUri>| keys.picture(uri.as_deref()).map(|key| key.0);
    let drawn = room_list::room_face(
        wide(direct.len()),
        company.others,
        key(room_avatar(keys, room)),
        key(company.picture),
    );
    Face {
        avatar: drawn.picture.map(AvatarKey),
        person: drawn.person,
        seed: seed(room.room_id().as_str()),
    }
}

fn wide(count: usize) -> u64 {
    u64::try_from(count).unwrap_or(u64::MAX)
}

/// Who a room has besides the account and the helpers it declares.
#[derive(Debug, Default)]
struct Company {
    /// How many they are; of those who left, where nobody else is there.
    others: u64,
    /// The picture of the one other, where the account knows it.
    picture: Option<OwnedMxcUri>,
}

/// Who `room` has, where `m.direct` names it for `named` alone.
async fn company(room: &Room, named: &UserId) -> Company {
    let me = room.own_user_id();
    let helpers = room.service_members().unwrap_or_default();
    // matrix-sdk counts the helpers that are there only now and then.
    let mut helping = 0;
    for helper in helpers.iter().filter(|helper| *helper != me) {
        let member = room.get_member_no_sync(helper).await.ok().flatten();
        helping += u64::from(member.is_some_and(|m| is_there(m.membership())));
    }
    let there = match room.state() {
        RoomState::Joined => room.active_members_count().saturating_sub(1 + helping),
        // The counts of a room the account is out of may be from before it
        // left, with or without it.
        _ => 0,
    };
    let info = room.clone_info();
    let mut heroes = info
        .heroes()
        .iter()
        .filter(|hero| hero.user_id != me && !helpers.contains(&hero.user_id));
    let first = heroes.next();
    let heroes = u64::from(first.is_some()) + wide(heroes.count());
    if heroes > 1 {
        return Company {
            others: there.max(heroes),
            picture: None,
        };
    }
    // A homeserver names the members only of a room without a name of its own
    // (MSC4186). In any other `m.direct` has to do, which goes on naming
    // people who left.
    let user = first.map_or(named, |hero| &hero.user_id);
    let member = room.get_member_no_sync(user).await.ok().flatten();
    let gone = member.as_ref().is_some_and(|m| !is_there(m.membership()));
    let replaced = first.is_none() && gone && there > 0;
    Company {
        others: there + u64::from(replaced),
        picture: match member {
            Some(member) => member.avatar_url().map(ToOwned::to_owned),
            None => first.and_then(|hero| hero.avatar_url.clone()),
        },
    }
}

/// Whether a member is in the room, or invited to it.
const fn is_there(membership: &MembershipState) -> bool {
    matches!(membership, MembershipState::Join | MembershipState::Invite)
}
