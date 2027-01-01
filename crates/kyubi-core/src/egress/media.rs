// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Previews and media: whether kyubi asks its homeserver for a URL preview,
//! and whether one media item loads without a click.
//!
//! Component 13 of [verification.md](../../../../docs/verification.md),
//! "Previews and media", properties EG-23, EG-24, EG-27 and EG-30. The requests go
//! to the account's own homeserver over the account's route (egress inventory rows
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
//! (SR-19), and the account's membership of the item's room. An item that
//! another server than the account's own hosts also waits for a click unless
//! `privacy.media.autoload_other_servers` was read as on (EG-27), and
//! [`own_media_server`] says whose server an item's is.
//!
//! [`link_looked_up`] says whether the homeserver is asked for the message
//! or the picture that a link names, for the link's tooltip (EG-30, D713).
use crate::notify::{Read, RoomEncryption, counts_as_encrypted};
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

/// EG-27. Whether a media item's server is the account's own: the server
/// name of the item's `mxc://` URI is the server name of the account's user
/// ID, byte for byte, and is not empty.
pub closed spec fn spec_own_media_server(item_server: Seq<u8>, account_server: Seq<u8>) -> bool {
    item_server.len() > 0 && item_server == account_server
}

/// EG-27. Whether an item is held back because another server hosts it: its
/// server is not the account's own, and
/// `privacy.media.autoload_other_servers` was not read as on. A read that
/// failed and one that had nothing to read hold the item back as the
/// setting's `false` does.
pub closed spec fn spec_other_server_held(item: MediaItem) -> bool {
    !item.own_server && item.other_servers != Read::Value(true)
}

/// EG-24, EG-27. Whether an item loads without a click: not while another
/// server hosts it and its setting holds it back; otherwise never under
/// `never`; under `joined` only in a room the account has joined; under
/// `all` everywhere, but for an invite's avatar that the homeserver's
/// setting holds back.
pub closed spec fn spec_autoloads(item: MediaItem) -> bool {
    !spec_other_server_held(item) && match spec_autoload_in_force(item) {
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

/// EG-30. Whether the homeserver is asked for what a link names, to say it in
/// the link's tooltip: never for a link in a text that only another account's
/// keys decrypted; under `unencrypted` only where the link stands in a message
/// that came in the clear, in a room known not to be encrypted; under `always`
/// in any other; and not under `never`, nor under a setting that could not be
/// read.
pub closed spec fn spec_link_looked_up(
    setting: Read<LinkLookUp>,
    encryption: RoomEncryption,
    came_encrypted: bool,
    pooled: bool,
) -> bool {
    !pooled && match setting {
        Read::Value(LinkLookUp::Always) => true,
        Read::Value(LinkLookUp::Unencrypted) => !came_encrypted && encryption is NotEncrypted,
        _ => false,
    }
}

/// `privacy.tooltips.look_up` (D713): where the homeserver may be asked for what
/// a link names, without a click.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LinkLookUp {
    /// Nowhere.
    Never,
    /// For a link in a message that is not encrypted, which the homeserver
    /// can read anyway.
    Unencrypted,
    /// For a link in any message.
    Always,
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
    /// EG-27. Whether the item's server is the account's own: what
    /// [`own_media_server`] answered for the server name of the item's
    /// `mxc://` URI and the server name of the account's user ID.
    pub own_server: bool,
    /// EG-27. What reading `privacy.media.autoload_other_servers` gave for
    /// the item's room: whether media that another server hosts loads
    /// without a click.
    pub other_servers: Read<bool>,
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

/// Decides whether the account's homeserver may be asked, without a click, for
/// the message or the picture that a link names. `setting` is what reading
/// `privacy.tooltips.look_up` gave for the room the link stands in, `encryption`
/// what the client knows of that room's encryption, `came_encrypted` whether
/// the message with the link arrived encrypted, and `pooled` whether only
/// another account's keys decrypted it (D46).
///
/// EG-30: a request tells the homeserver that somebody has the link before
/// them. In an encrypted room that is content, so under `unencrypted`, the
/// default, nothing is asked for a link in a room that is encrypted or whose
/// encryption is not known, nor for one in a message that came encrypted
/// whatever the room's state says, as NT-11 has it for a notification. For a link in a pooled text nothing is ever asked,
/// since this account's homeserver would learn what only another account
/// could read. A setting that could not be read is `never`. EG-10: the
/// function has no precondition and never panics.
pub fn link_looked_up(
    setting: &Read<LinkLookUp>,
    encryption: RoomEncryption,
    came_encrypted: bool,
    pooled: bool,
) -> (asks: bool)
    ensures
        asks == spec_link_looked_up(*setting, encryption, came_encrypted, pooled),
        asks ==> !pooled,
        asks && (came_encrypted || !(encryption is NotEncrypted)) ==> *setting == Read::Value(
            LinkLookUp::Always,
        ),
{
    if pooled {
        return false;
    }
    match setting {
        Read::Value(LinkLookUp::Always) => true,
        Read::Value(LinkLookUp::Unencrypted) => !counts_as_encrypted(encryption, came_encrypted),
        Read::Value(LinkLookUp::Never) | Read::Failed | Read::Absent => false,
    }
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
/// avatars is off.
///
/// EG-27: without a click, an item that another server than the account's
/// own hosts loads only where `privacy.media.autoload_other_servers` was read
/// as on, and then as the paragraph above says; where the setting is off,
/// could not be read or was not there, the item waits for its click. An item
/// of the account's own server does not read that setting. EG-10: the
/// function has no precondition and never panics.
pub fn media_loads(item: &MediaItem) -> (loads: bool)
    ensures
        loads == spec_media_loads(*item),
        item.clicked ==> loads,
        loads && !item.clicked ==> !(spec_autoload_in_force(*item) is Never),
        // EG-27. Another server's media waits unless its setting is on.
        loads && !item.clicked ==> item.own_server || item.other_servers == Read::Value(true),
{
    if item.clicked {
        return true;
    }
    // EG-27. Another server's media waits unless its setting was read as on.

    if !item.own_server && !matches!(item.other_servers, Read::Value(true)) {
        return false;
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

/// Says whether a media item's server is the account's own. `item_server` is
/// the server name of the item's `mxc://` URI and `account_server` the
/// server name of the account's user ID, each as its bytes and as it stands:
/// the shell folds nothing and strips nothing.
///
/// EG-27: the answer is yes exactly when the two are the same bytes and are
/// not empty. So an item whose URI names no server is another server's, and
/// so is one whose server name differs from the account's in the case of a
/// letter or in a port. EG-10: the function has no precondition and never
/// panics.
pub fn own_media_server(item_server: &[u8], account_server: &[u8]) -> (own: bool)
    ensures
        own == spec_own_media_server(item_server@, account_server@),
        own <==> item_server@.len() > 0 && item_server@ == account_server@,
{
    if item_server.is_empty() || item_server.len() != account_server.len() {
        return false;
    }
    let mut at: usize = 0;
    while at < item_server.len()
        invariant
            item_server@.len() == account_server@.len(),
            at <= item_server@.len(),
            forall|t: int| 0 <= t < at ==> #[trigger] item_server@[t] == account_server@[t],
        decreases item_server@.len() - at,
    {
        if item_server[at] != account_server[at] {
            return false;
        }
        at += 1;
    }
    proof {
        assert(item_server@ =~= account_server@);
    }
    true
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

/// EG-30. Each value in turn, and that the three are in order: `never` asks
/// nowhere; `unencrypted` exactly where the message came in the clear and a
/// preview could be asked for too (EG-23); `always` for every link whose text this account could read itself.
/// What a stricter value asks, a looser one asks as well. A setting that was
/// not read is as `never`.
pub proof fn lemma_eg30_where_a_link_is_looked_up(
    encryption: RoomEncryption,
    came: bool,
    pooled: bool,
)
    ensures
        !spec_link_looked_up(Read::Value(LinkLookUp::Never), encryption, came, pooled),
        !spec_link_looked_up(Read::Failed, encryption, came, pooled),
        !spec_link_looked_up(Read::Absent, encryption, came, pooled),
        spec_link_looked_up(Read::Value(LinkLookUp::Unencrypted), encryption, came, pooled)
            <==> !pooled && !came && spec_preview_requested(Read::Value(true), encryption),
        spec_link_looked_up(Read::Value(LinkLookUp::Always), encryption, came, pooled) <==> !pooled,
        spec_link_looked_up(Read::Value(LinkLookUp::Unencrypted), encryption, came, pooled)
            ==> spec_link_looked_up(Read::Value(LinkLookUp::Always), encryption, came, pooled),
        !spec_link_looked_up(
            Read::Value(LinkLookUp::Unencrypted),
            RoomEncryption::Encrypted,
            came,
            pooled,
        ),
        !spec_link_looked_up(
            Read::Value(LinkLookUp::Unencrypted),
            RoomEncryption::Unknown,
            came,
            pooled,
        ),
{
}

/// EG-24, EG-27. What loads without a click, by the value in force: nothing
/// under `never`; under `joined` exactly the items of a room the account has
/// joined; under `all` everything but an invite's avatar that the homeserver
/// holds back; and under each of the two nothing that another server hosts
/// while its setting holds it back. A setting that could not be read is
/// `never`, and a click loads any item.
pub proof fn lemma_eg24_what_loads_without_a_click(item: MediaItem)
    ensures
        item.clicked ==> spec_media_loads(item),
        !item.clicked ==> spec_media_loads(item) == spec_autoloads(item),
        spec_autoload_in_force(item) is Never ==> !spec_autoloads(item),
        spec_autoload_in_force(item) is Joined ==> (spec_autoloads(item) <==> item.membership
            == Some(Membership::Joined) && (item.own_server || item.other_servers == Read::Value(
            true,
        ))),
        spec_autoload_in_force(item) is All ==> (spec_autoloads(item) <==> !(item.kind is Avatar
            && item.membership == Some(Membership::Invited) && item.invite_avatars is Off) && (
        item.own_server || item.other_servers == Read::Value(true))),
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
                own_server: item.own_server,
                other_servers: item.other_servers,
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

/// EG-27. Another server's media waits for its setting. An item that another
/// server than the account's own hosts is held back exactly when
/// `privacy.media.autoload_other_servers` was not read as on: off, a read
/// that failed and nothing to read each hold it back, and then only a click
/// loads it. An item of the account's own server does not read the setting,
/// whatever `other` it is given. With the setting on, whose server an item
/// is on plays no part. The setting and the server only hold items back: an
/// item that loads without a click also loads from the account's own server
/// and with the setting on. And where nothing is held back for its server,
/// an item loads as EG-24 said before the server was an input.
pub proof fn lemma_eg27_another_servers_media_waits_for_its_setting(
    item: MediaItem,
    other: Read<bool>,
)
    ensures
        spec_other_server_held(item) <==> !item.own_server && item.other_servers != Read::Value(
            true,
        ),
        !item.own_server && (item.other_servers == Read::Value(false)
            || item.other_servers is Failed || item.other_servers is Absent) ==> !spec_autoloads(
            item,
        ) && (spec_media_loads(item) <==> item.clicked),
        item.own_server ==> spec_media_loads(item) == spec_media_loads(
            MediaItem { other_servers: other, ..item },
        ),
        item.other_servers == Read::Value(true) ==> spec_media_loads(item) == spec_media_loads(
            MediaItem { own_server: !item.own_server, ..item },
        ),
        spec_autoloads(item) ==> spec_autoloads(MediaItem { own_server: true, ..item })
            && spec_autoloads(MediaItem { other_servers: Read::Value(true), ..item }),
        item.own_server || item.other_servers == Read::Value(true) ==> (spec_autoloads(item)
            <==> match spec_autoload_in_force(item) {
            Autoload::Never => false,
            Autoload::Joined => item.membership == Some(Membership::Joined),
            Autoload::All => !(item.kind is Avatar && item.membership == Some(Membership::Invited)
                && item.invite_avatars is Off),
        }),
{
}

/// EG-27 in values, for media in a room the account has joined, under the
/// default `joined` and a homeserver that constrains nothing. Another
/// server's media loads under the setting's default, which is on. With the
/// setting off it waits, and a click loads it. The account's own server's
/// media loads with the setting off. A setting that could not be read, or
/// that was not there, holds another server's media back. And the setting
/// loads nothing that `privacy.media.autoload` holds back.
pub proof fn lemma_eg27_in_values()
    ensures
        ({
            let remote = MediaItem {
                autoload: Read::Value(Autoload::Joined),
                previews: MediaPreviews::On,
                invite_avatars: InviteAvatars::On,
                join_rule: JoinRule::Invite,
                membership: Some(Membership::Joined),
                kind: MediaKind::Media,
                own_server: false,
                other_servers: Read::Value(true),
                clicked: false,
            };
            &&& spec_media_loads(remote)
            &&& !spec_media_loads(MediaItem { other_servers: Read::Value(false), ..remote })
            &&& spec_media_loads(
                MediaItem { other_servers: Read::Value(false), clicked: true, ..remote },
            )
            &&& spec_media_loads(
                MediaItem { own_server: true, other_servers: Read::Value(false), ..remote },
            )
            &&& !spec_media_loads(MediaItem { other_servers: Read::Failed, ..remote })
            &&& !spec_media_loads(MediaItem { other_servers: Read::Absent, ..remote })
            &&& !spec_media_loads(MediaItem { autoload: Read::Value(Autoload::Never), ..remote })
        }),
{
}

/// EG-27. Whose server an item's is. The answer is yes exactly when the two
/// server names are the same bytes and are not empty: a name is its own
/// server's, an empty name is nobody's, names of two lengths are two
/// servers, and so are two names that differ in the case of a letter.
pub proof fn lemma_eg27_own_server_is_the_same_name(item_server: Seq<u8>, account_server: Seq<u8>)
    ensures
        spec_own_media_server(item_server, account_server) <==> item_server.len() > 0 && item_server
            == account_server,
        item_server.len() > 0 ==> spec_own_media_server(item_server, item_server),
        !spec_own_media_server(Seq::empty(), account_server),
        item_server.len() != account_server.len() ==> !spec_own_media_server(
            item_server,
            account_server,
        ),
        !spec_own_media_server(seq![0x41u8], seq![0x61u8]),
{
    assert(seq![0x41u8][0] != seq![0x61u8][0]);
}

} // verus!
