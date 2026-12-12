// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of `kyubi_core::egress::preview_requested` and `media_loads`
//! (component 13 of verification.md, EG-23 and EG-24), kept here because the
//! verified core holds no tests
//! ([verification.md, Property tests in the shell](../../../docs/verification.md#property-tests-in-the-shell)).
//! The account's actor is what asks the homeserver for a preview and fetches
//! media, so this crate is their caller. Each rule the answers are compared
//! with is written apart from the core's, from the sentences of
//! privacy-and-security.md (Matrix leak controls) and configuration.md
//! (`m.media_preview_config`).

use kyubi_core::egress::{MediaItem, MediaKind, media_loads, preview_requested};
use kyubi_core::notify::{Read, RoomEncryption};
use kyubi_core::room_list::Membership;
use kyubi_core::settings::{Autoload, InviteAvatars, JoinRule, MediaPreviews};

/// EG-23: a preview is requested exactly in a room known not to be
/// encrypted, under a setting read as on.
#[test]
fn eg23_a_preview_is_requested_only_in_a_room_known_to_be_unencrypted() {
    // What reading the setting gave, by a number: on, off, a failed read,
    // nothing to read.
    let setting = |read: u8| -> Read<bool> {
        match read {
            0 => Read::Value(true),
            1 => Read::Value(false),
            2 => Read::Failed,
            _ => Read::Absent,
        }
    };
    for read in 0..4_u8 {
        for encryption in [
            RoomEncryption::Encrypted,
            RoomEncryption::NotEncrypted,
            RoomEncryption::Unknown,
        ] {
            let on = read == 0;
            let clear = encryption == RoomEncryption::NotEncrypted;
            assert_eq!(preview_requested(&setting(read), encryption), on && clear);
        }
    }
    // "In encrypted rooms they are never requested, whatever the setting
    // says."
    assert!(!preview_requested(
        &Read::Value(true),
        RoomEncryption::Encrypted
    ));
    assert!(preview_requested(
        &Read::Value(true),
        RoomEncryption::NotEncrypted
    ));
}

/// Where a value stands in the safety order of `privacy.media.autoload`.
fn rank(value: Autoload) -> u8 {
    match value {
        Autoload::Never => 0,
        Autoload::Joined => 1,
        Autoload::All => 2,
    }
}

/// EG-24, the rule written apart: what loads without a click.
fn loads_by_itself(
    local: Option<Autoload>,
    previews: MediaPreviews,
    invite_avatars: InviteAvatars,
    join_rule: JoinRule,
    membership: Option<Membership>,
    kind: MediaKind,
) -> bool {
    // A setting that could not be read loads nothing.
    let Some(local) = local else {
        return false;
    };
    // configuration.md: `off` means `never`; `private` means `never` unless
    // the room is private by the join-rule test; `on` imposes nothing.
    let private_room = matches!(
        join_rule,
        JoinRule::Invite | JoinRule::Knock | JoinRule::Restricted | JoinRule::KnockRestricted
    );
    let allowed = match previews {
        MediaPreviews::Off => false,
        MediaPreviews::Private => private_room,
        MediaPreviews::On => true,
    };
    if !allowed {
        return false;
    }
    let joined = membership == Some(Membership::Joined);
    match rank(local) {
        0 => false,
        // "With `joined`, media and avatars in invites, room previews and
        // the room directory wait until the user joins or clicks."
        1 => joined,
        // "`invite_avatars = off` means no avatar loads for an invite."
        _ => {
            !(kind == MediaKind::Avatar
                && membership == Some(Membership::Invited)
                && invite_avatars == InviteAvatars::Off)
        }
    }
}

/// EG-24: every combination of what was read, the homeserver's two
/// settings, the join rule, the membership, the kind of item and the click.
#[test]
fn eg24_an_item_loads_by_the_setting_the_constraint_and_the_membership() {
    let locals = [
        (Some(Autoload::Never), 0),
        (Some(Autoload::Joined), 0),
        (Some(Autoload::All), 0),
        (None, 1),
        (None, 2),
    ];
    let memberships = [
        None,
        Some(Membership::Joined),
        Some(Membership::Left),
        Some(Membership::Invited),
        Some(Membership::Knocked),
        Some(Membership::Banned),
    ];
    let mut cases = 0_u32;
    for (local, unread) in locals {
        for previews in [
            MediaPreviews::Off,
            MediaPreviews::Private,
            MediaPreviews::On,
        ] {
            for invite_avatars in [InviteAvatars::Off, InviteAvatars::On] {
                for join_rule in [
                    JoinRule::Public,
                    JoinRule::Invite,
                    JoinRule::Knock,
                    JoinRule::Restricted,
                    JoinRule::KnockRestricted,
                    JoinRule::Other,
                ] {
                    for membership in memberships {
                        for kind in [MediaKind::Media, MediaKind::Avatar] {
                            for clicked in [false, true] {
                                let autoload = match (local, unread) {
                                    (Some(value), _) => Read::Value(value),
                                    (None, 1) => Read::Failed,
                                    (None, _) => Read::Absent,
                                };
                                let item = MediaItem {
                                    autoload,
                                    previews,
                                    invite_avatars,
                                    join_rule,
                                    membership,
                                    kind,
                                    // The account's own server: EG-24's
                                    // table says nothing of EG-27.
                                    own_server: true,
                                    other_servers: Read::Value(true),
                                    clicked,
                                };
                                let by_itself = loads_by_itself(
                                    local,
                                    previews,
                                    invite_avatars,
                                    join_rule,
                                    membership,
                                    kind,
                                );
                                assert_eq!(media_loads(&item), clicked || by_itself, "{item:?}");
                                cases += 1;
                            }
                        }
                    }
                }
            }
        }
    }
    assert_eq!(cases, 5 * 3 * 2 * 6 * 6 * 2 * 2);
}

/// EG-24: the sentences of the design, one case each.
#[test]
fn eg24_the_designs_cases() {
    let item = |autoload, membership, kind, clicked| MediaItem {
        autoload: Read::Value(autoload),
        previews: MediaPreviews::On,
        invite_avatars: InviteAvatars::On,
        join_rule: JoinRule::Invite,
        membership,
        kind,
        own_server: true,
        other_servers: Read::Value(true),
        clicked,
    };
    let joined = Some(Membership::Joined);
    let invited = Some(Membership::Invited);
    // The default, `joined`: a joined room's media loads; an invite's
    // avatar, a room preview's and the room directory's wait for a click.
    assert!(media_loads(&item(
        Autoload::Joined,
        joined,
        MediaKind::Media,
        false
    )));
    assert!(!media_loads(&item(
        Autoload::Joined,
        invited,
        MediaKind::Avatar,
        false
    )));
    assert!(!media_loads(&item(
        Autoload::Joined,
        None,
        MediaKind::Avatar,
        false
    )));
    assert!(media_loads(&item(
        Autoload::Joined,
        invited,
        MediaKind::Avatar,
        true
    )));
    // `never` loads nothing by itself, and a click still loads.
    assert!(!media_loads(&item(
        Autoload::Never,
        joined,
        MediaKind::Media,
        false
    )));
    assert!(media_loads(&item(
        Autoload::Never,
        joined,
        MediaKind::Media,
        true
    )));
    // `all` loads an invite's avatar, unless the homeserver's setting for
    // invite avatars is off.
    assert!(media_loads(&item(
        Autoload::All,
        invited,
        MediaKind::Avatar,
        false
    )));
    let held = MediaItem {
        invite_avatars: InviteAvatars::Off,
        ..item(Autoload::All, invited, MediaKind::Avatar, false)
    };
    assert!(!media_loads(&held));
    // The homeserver's `off` holds everything back, under `all` too.
    let off = MediaItem {
        previews: MediaPreviews::Off,
        ..item(Autoload::All, joined, MediaKind::Media, false)
    };
    assert!(!media_loads(&off));
}
