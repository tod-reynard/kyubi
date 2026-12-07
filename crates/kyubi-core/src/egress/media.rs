// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Previews and media: whether kyubi asks its homeserver for a URL preview,
//! and whether one media item loads without a click.
//!
//! Component 13 of [verification.md](../../../../docs/verification.md),
//! "Previews and media", properties EG-23 and EG-24. Both requests go to the
//! account's own homeserver over the account's route (egress inventory rows
//! 3 and 4), so [`super::route`] allows them; what is decided here is
//! whether they are made at all
//! ([privacy-and-security.md](../../../../docs/privacy-and-security.md#matrix-leak-controls)).
//!
//! [`preview_requested`] says whether a URL preview is asked of the
//! homeserver: only where `privacy.url_previews.server` was read as on, and
//! never in a room that is encrypted or whose encryption is not known.
//!
//! [`media_loads`] says whether one media item or avatar is fetched. A click
//! always loads it. Without one it follows `privacy.media.autoload` as it was
//! read, met with what the homeserver's `m.media_preview_config` allows
//! (SR-19), and the account's membership of the item's room.
use crate::notify::{Read, RoomEncryption};
use crate::room_list::Membership;
#[cfg(verus_only)]
use crate::settings::spec_effective_autoload;
use crate::settings::{Autoload, InviteAvatars, JoinRule, MediaPreviews, effective_autoload};
use vstd::prelude::*;

verus! {

/// EG-23. Whether a URL preview is asked of the homeserver: the setting was
/// read as on, and the room is known not to be encrypted.
pub closed spec fn spec_preview_requested(setting: Read<bool>, encryption: RoomEncryption) -> bool {
    setting == Read::Value(true) && encryption is NotEncrypted
}

/// EG-24. The value of `privacy.media.autoload` a read gave: the value when
/// the read succeeded, and `never` when it failed or there was nothing to
/// read.
pub closed spec fn spec_autoload_as_read(autoload: Read<Autoload>) -> Autoload {
    match autoload {
        Read::Value(value) => value,
        Read::Failed | Read::Absent => Autoload::Never,
    }
}

/// EG-24. The autoload value in force for an item: the value as it was read,
/// met with the homeserver's constraint for the room (SR-19).
pub closed spec fn spec_autoload_in_force(item: MediaItem) -> Autoload {
    spec_effective_autoload(spec_autoload_as_read(item.autoload), item.previews, item.join_rule)
}

/// EG-24. Whether an item is an avatar shown for an invite that the
/// homeserver's setting for invite avatars keeps from loading.
pub closed spec fn spec_invite_avatar_held(item: MediaItem) -> bool {
    item.kind is Avatar && item.membership == Some(Membership::Invited)
        && item.invite_avatars is Off
}

/// EG-24. Whether an item loads without a click: never under `never`; under
/// `joined` only in a room the account has joined; under `all` everywhere,
/// but for an invite's avatar that the homeserver's setting holds back.
pub closed spec fn spec_autoloads(item: MediaItem) -> bool {
    match spec_autoload_in_force(item) {
        Autoload::Never => false,
        Autoload::Joined => item.membership == Some(Membership::Joined),
        Autoload::All => !spec_invite_avatar_held(item),
    }
}

/// EG-24. Whether an item loads: the user clicked it, or it loads without a
/// click.
pub closed spec fn spec_media_loads(item: MediaItem) -> bool {
    item.clicked || spec_autoloads(item)
}

/// What kind of thing a media item is.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MediaKind {
    /// Media of a message: an image, a video, a file's thumbnail, a
    /// sticker, the image of a bundled preview.
    Media,
    /// The avatar of a user or of a room.
    Avatar,
}

/// One media item kyubi could fetch, with what decides whether it does.
pub struct MediaItem {
    /// What reading `privacy.media.autoload` gave for the item's room.
    pub autoload: Read<Autoload>,
    /// The resolved `privacy.media.homeserver_previews` for the room
    /// (SR-19).
    pub previews: MediaPreviews,
    /// The resolved `privacy.media.homeserver_invite_avatars` (SR-19).
    pub invite_avatars: InviteAvatars,
    /// The join rule of the item's room, which the homeserver's `private`
    /// constraint reads; `Other` for an unknown rule and for an item of no
    /// room.
    pub join_rule: JoinRule,
    /// The account's membership of the item's room, as the client holds it;
    /// `None` for a room the account has no membership of, such as an entry
    /// of the room directory or a room preview, and for an item of no room.
    pub membership: Option<Membership>,
    /// Whether the item is media or an avatar.
    pub kind: MediaKind,
    /// Whether the user asked for this item: a click on it, or the action
    /// that loads it.
    pub clicked: bool,
}

/// Decides whether a URL preview is asked of the account's homeserver
/// (`/_matrix/client/v1/media/preview_url`). `setting` is what reading
/// `privacy.url_previews.server` gave for the room, and `encryption` what the
/// client knows of the room's encryption.
///
/// EG-23: the answer is yes exactly when the setting was read as on and the
/// room is known not to be encrypted. So no preview is requested in an
/// encrypted room whatever the setting says, none in a room whose encryption
/// is not known yet, and none while the setting is off or could not be read.
/// EG-10: the function has no precondition and never panics.
pub fn preview_requested(setting: &Read<bool>, encryption: RoomEncryption) -> (requested: bool)
    ensures
        requested == spec_preview_requested(*setting, encryption),
        requested <==> *setting == Read::Value(true) && encryption is NotEncrypted,
        encryption is Encrypted || encryption is Unknown ==> !requested,
{
    let on = match setting {
        Read::Value(value) => *value,
        Read::Failed | Read::Absent => false,
    };
    on && matches!(encryption, RoomEncryption::NotEncrypted)
}

/// Decides whether one media item or avatar is fetched.
///
/// EG-24: a click always loads the item. Without one the item loads by the
/// autoload value in force, which is `privacy.media.autoload` as it was read
/// (`never` when the read gave no value), met with the homeserver's
/// constraint for the room (SR-19): never under `never`; under `joined` only
/// when the account has joined the item's room, so media and avatars of an
/// invite, of a room preview, of the room directory, of a room the account
/// left or is banned from and of no room wait; and under `all` everywhere,
/// but for the avatar of an invite while the homeserver's setting for invite
/// avatars is off. EG-10: the function has no precondition and never panics.
pub fn media_loads(item: &MediaItem) -> (loads: bool)
    ensures
        loads == spec_media_loads(*item),
        item.clicked ==> loads,
        loads && !item.clicked ==> !(spec_autoload_in_force(*item) is Never),
{
    if item.clicked {
        return true;
    }
    let local = match item.autoload {
        Read::Value(value) => value,
        Read::Failed | Read::Absent => Autoload::Never,
    };
    match effective_autoload(local, item.previews, item.join_rule) {
        Autoload::Never => false,
        Autoload::Joined => matches!(item.membership, Some(Membership::Joined)),
        Autoload::All => !(matches!(item.kind, MediaKind::Avatar)
            && matches!(
            item.membership,
            Some(Membership::Invited)
        )
            && matches!(item.invite_avatars, InviteAvatars::Off)),
    }
}

/// EG-23. A preview is requested only in a room known not to be encrypted
/// and only under a setting that was read as on: an encrypted room, a room
/// whose encryption is not known, a setting that is off and a setting that
/// could not be read each give no request.
pub proof fn lemma_eg23_no_preview_in_an_encrypted_room(
    setting: Read<bool>,
    encryption: RoomEncryption,
)
    ensures
        spec_preview_requested(setting, encryption) <==> setting == Read::Value(true)
            && encryption is NotEncrypted,
        encryption is Encrypted ==> !spec_preview_requested(setting, encryption),
        encryption is Unknown ==> !spec_preview_requested(setting, encryption),
        setting is Failed || setting is Absent || setting == Read::Value(false)
            ==> !spec_preview_requested(setting, encryption),
        spec_preview_requested(Read::Value(true), RoomEncryption::NotEncrypted),
{
}

/// EG-24. What loads without a click, by the value in force: nothing under
/// `never`; under `joined` exactly the items of a room the account has
/// joined; under `all` everything but an invite's avatar that the homeserver
/// holds back. A setting that could not be read is `never`, and a click
/// loads any item.
pub proof fn lemma_eg24_what_loads_without_a_click(item: MediaItem)
    ensures
        item.clicked ==> spec_media_loads(item),
        !item.clicked ==> spec_media_loads(item) == spec_autoloads(item),
        spec_autoload_in_force(item) is Never ==> !spec_autoloads(item),
        spec_autoload_in_force(item) is Joined ==> (spec_autoloads(item) <==> item.membership
            == Some(Membership::Joined)),
        spec_autoload_in_force(item) is All ==> (spec_autoloads(item) <==> !(item.kind is Avatar
            && item.membership == Some(Membership::Invited) && item.invite_avatars is Off)),
        item.autoload is Failed || item.autoload is Absent ==> !spec_autoloads(item),
        spec_autoload_as_read(item.autoload) is Never ==> !spec_autoloads(item),
        // Outside a joined room only `all` loads anything by itself.
        spec_autoloads(item) && item.membership != Some(Membership::Joined)
            ==> spec_autoload_as_read(item.autoload) is All,
{
}

/// EG-24. The homeserver's settings only hold items back. An item that loads
/// without a click also loads when the homeserver's constraint is `on` and
/// its setting for invite avatars is on, everything else being equal; under
/// the constraint `off` nothing loads without a click; and under `private`
/// nothing does in a room that is public by SR-18's test.
pub proof fn lemma_eg24_the_homeserver_only_holds_back(item: MediaItem)
    ensures
        spec_autoloads(item) ==> spec_autoloads(
            MediaItem {
                autoload: item.autoload,
                previews: MediaPreviews::On,
                invite_avatars: InviteAvatars::On,
                join_rule: item.join_rule,
                membership: item.membership,
                kind: item.kind,
                clicked: item.clicked,
            },
        ),
        item.previews is Off ==> !spec_autoloads(item),
        item.previews is Private && !(item.join_rule is Invite || item.join_rule is Knock
            || item.join_rule is Restricted || item.join_rule is KnockRestricted)
            ==> !spec_autoloads(item),
        item.previews is On ==> spec_autoload_in_force(item) == spec_autoload_as_read(
            item.autoload,
        ),
{
}

} // verus!
