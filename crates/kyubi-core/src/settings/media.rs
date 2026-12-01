// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The homeserver media constraint: how the two settings stored in
//! `m.media_preview_config` resolve, and what they allow of
//! `privacy.media.autoload`
//! ([configuration.md](../../../../docs/configuration.md), the section on
//! that event; SR-19).
//!
//! `kyubi-matrix` reads the room and the global event, each under its stable
//! and its unstable type, and passes a property's raw text from each of the
//! four, `None` where the event or the property is absent.
use super::layer::JoinRule;
#[cfg(verus_only)]
use super::layer::is_public;
use super::seqs::str_eq;
use vstd::prelude::*;

verus! {

/// SR-19. The value a property resolves from: the room event's, else the
/// global event's, with the stable event type read before the unstable one
/// at each level.
pub open spec fn first_present(
    room_stable: Option<Seq<char>>,
    room_unstable: Option<Seq<char>>,
    global_stable: Option<Seq<char>>,
    global_unstable: Option<Seq<char>>,
) -> Option<Seq<char>> {
    if room_stable is Some {
        room_stable
    } else if room_unstable is Some {
        room_unstable
    } else if global_stable is Some {
        global_stable
    } else {
        global_unstable
    }
}

/// SR-19. A `media_previews` value: `on` when no event sets it, and `off`
/// for any text that is not `on` or `private`.
pub open spec fn read_previews(raw: Option<Seq<char>>) -> MediaPreviews {
    match raw {
        None => MediaPreviews::On,
        Some(text) => if text == "on"@ {
            MediaPreviews::On
        } else if text == "private"@ {
            MediaPreviews::Private
        } else {
            MediaPreviews::Off
        },
    }
}

/// SR-19. An `invite_avatars` value: `on` when no event sets it, and `off`
/// for any text that is not `on`.
pub open spec fn read_avatars(raw: Option<Seq<char>>) -> InviteAvatars {
    match raw {
        None => InviteAvatars::On,
        Some(text) => if text == "on"@ {
            InviteAvatars::On
        } else {
            InviteAvatars::Off
        },
    }
}

/// The model of raw text that may be absent.
pub open spec fn opt_text(raw: Option<&str>) -> Option<Seq<char>> {
    match raw {
        Some(text) => Some(text@),
        None => None,
    }
}

/// The place of an autoload value in its safety order, `never` safest.
pub open spec fn autoload_rank(value: Autoload) -> int {
    match value {
        Autoload::Never => 0,
        Autoload::Joined => 1,
        Autoload::All => 2,
    }
}

/// SR-19. The autoload value kyubi uses: the meet of the locally resolved
/// `privacy.media.autoload` and the homeserver constraint. `off` gives
/// `never`; `private` gives `never` unless the room is private by the
/// join-rule test of `[public]` (SR-18); `on` imposes nothing.
pub open spec fn spec_effective_autoload(
    local: Autoload,
    constraint: MediaPreviews,
    join_rule: JoinRule,
) -> Autoload {
    match constraint {
        MediaPreviews::Off => Autoload::Never,
        MediaPreviews::Private => if is_public(join_rule) {
            Autoload::Never
        } else {
            local
        },
        MediaPreviews::On => local,
    }
}

/// The resolved `privacy.media.homeserver_previews`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MediaPreviews {
    /// No media preview.
    Off,
    /// Previews only in private rooms.
    Private,
    /// Previews everywhere.
    On,
}

/// The resolved `privacy.media.homeserver_invite_avatars`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum InviteAvatars {
    /// No avatar loads for an invite.
    Off,
    /// Avatars load for invites.
    On,
}

/// A value of `privacy.media.autoload`, from the safest on.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Autoload {
    /// Never load media by itself.
    Never,
    /// Load media in joined rooms.
    Joined,
    /// Load media everywhere.
    All,
}

/// The first of the four raw values that is present.
fn pick_present<'a>(
    room_stable: Option<&'a str>,
    room_unstable: Option<&'a str>,
    global_stable: Option<&'a str>,
    global_unstable: Option<&'a str>,
) -> (raw: Option<&'a str>)
    ensures
        opt_text(raw) == first_present(
            opt_text(room_stable),
            opt_text(room_unstable),
            opt_text(global_stable),
            opt_text(global_unstable),
        ),
{
    if room_stable.is_some() {
        room_stable
    } else if room_unstable.is_some() {
        room_unstable
    } else if global_stable.is_some() {
        global_stable
    } else {
        global_unstable
    }
}

/// SR-19. Resolves `privacy.media.homeserver_previews` from the raw
/// `media_previews` values of the four events: the room event's value, else
/// the global event's, else `on`; the stable event type before the unstable
/// one; an unrecognised value read as `off`.
pub fn homeserver_previews(
    room_stable: Option<&str>,
    room_unstable: Option<&str>,
    global_stable: Option<&str>,
    global_unstable: Option<&str>,
) -> (previews: MediaPreviews)
    ensures
        previews == read_previews(
            first_present(
                opt_text(room_stable),
                opt_text(room_unstable),
                opt_text(global_stable),
                opt_text(global_unstable),
            ),
        ),
{
    match pick_present(room_stable, room_unstable, global_stable, global_unstable) {
        None => MediaPreviews::On,
        Some(text) => if str_eq(text, "on") {
            MediaPreviews::On
        } else if str_eq(text, "private") {
            MediaPreviews::Private
        } else {
            MediaPreviews::Off
        },
    }
}

/// SR-19. Resolves `privacy.media.homeserver_invite_avatars` from the raw
/// `invite_avatars` values of the four events, by the same rule: the room
/// event's value, else the global event's, else `on`, and an unrecognised
/// value read as `off`.
pub fn homeserver_invite_avatars(
    room_stable: Option<&str>,
    room_unstable: Option<&str>,
    global_stable: Option<&str>,
    global_unstable: Option<&str>,
) -> (avatars: InviteAvatars)
    ensures
        avatars == read_avatars(
            first_present(
                opt_text(room_stable),
                opt_text(room_unstable),
                opt_text(global_stable),
                opt_text(global_unstable),
            ),
        ),
{
    match pick_present(room_stable, room_unstable, global_stable, global_unstable) {
        None => InviteAvatars::On,
        Some(text) => if str_eq(text, "on") {
            InviteAvatars::On
        } else {
            InviteAvatars::Off
        },
    }
}

/// SR-19. The autoload value kyubi uses for a room: the locally resolved
/// value met with the homeserver constraint. It is never less safe than the
/// local value, and never more than the constraint allows.
pub fn effective_autoload(local: Autoload, constraint: MediaPreviews, join_rule: JoinRule) -> (used:
    Autoload)
    ensures
        used == spec_effective_autoload(local, constraint, join_rule),
        autoload_rank(used) <= autoload_rank(local),
        constraint is Off ==> used is Never,
        constraint is Private && is_public(join_rule) ==> used is Never,
{
    let private_room =
        matches!(
        join_rule,
        JoinRule::Invite | JoinRule::Knock | JoinRule::Restricted | JoinRule::KnockRestricted
    );
    match constraint {
        MediaPreviews::Off => Autoload::Never,
        MediaPreviews::Private => if private_room {
            local
        } else {
            Autoload::Never
        },
        MediaPreviews::On => local,
    }
}

/// SR-19. Each property resolves to the room event's value, else the global
/// event's, else `on`: a room value overrides the global one in either
/// direction, and the stable event type is read before the unstable one.
pub proof fn lemma_sr19_room_then_global_then_on(
    room_stable: Option<Seq<char>>,
    room_unstable: Option<Seq<char>>,
    global_stable: Option<Seq<char>>,
    global_unstable: Option<Seq<char>>,
)
    ensures
        ({
            let raw = first_present(room_stable, room_unstable, global_stable, global_unstable);
            &&& room_stable is Some ==> raw == room_stable
            &&& room_stable is None && room_unstable is Some ==> raw == room_unstable
            &&& room_stable is None && room_unstable is None && global_stable is Some ==> raw
                == global_stable
            &&& room_stable is None && room_unstable is None && global_stable is None ==> raw
                == global_unstable
            &&& raw is None ==> read_previews(raw) is On && read_avatars(raw) is On
        }),
{
}

/// SR-19. An unrecognised value is read as `off`: only `on` reads as `on`,
/// and only `private` as `private`.
pub proof fn lemma_sr19_unrecognised_values_are_off(text: Seq<char>)
    ensures
        read_previews(Some(text)) is On <==> text == "on"@,
        read_previews(Some(text)) is Private <==> text == "private"@,
        text != "on"@ && text != "private"@ ==> read_previews(Some(text)) is Off,
        read_avatars(Some(text)) is On <==> text == "on"@,
        text != "on"@ ==> read_avatars(Some(text)) is Off,
{
    assert("on"@ != "private"@);
}

/// SR-19. The autoload value kyubi uses is the meet of the local value and
/// the constraint: `off` gives `never`; `private` gives `never` unless the
/// room is private by the join-rule test; `on` imposes nothing; and the
/// value used is never less safe than the local one.
pub proof fn lemma_sr19_autoload_is_met_with_the_constraint(
    local: Autoload,
    constraint: MediaPreviews,
    join_rule: JoinRule,
)
    ensures
        ({
            let used = spec_effective_autoload(local, constraint, join_rule);
            let private_room = join_rule is Invite || join_rule is Knock || join_rule is Restricted
                || join_rule is KnockRestricted;
            &&& constraint is Off ==> used is Never
            &&& constraint is Private && !private_room ==> used is Never
            &&& constraint is Private && private_room ==> used == local
            &&& constraint is On ==> used == local
            &&& autoload_rank(used) <= autoload_rank(local)
        }),
{
}

} // verus!
