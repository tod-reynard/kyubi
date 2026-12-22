// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The homeserver media constraint: how the two settings stored in
//! `m.media_preview_config` resolve, and what they allow of
//! `privacy.media.autoload`
//! ([configuration.md](../../../../docs/configuration.md), the section on
//! that event; SR-19).
//!
//! `kyubi-matrix` reads the room and the global event, each under its stable
//! and its unstable type, and passes what each of the four gave for a
//! property as a [`RawSetting`]: that it is not set, its text, that it is set
//! to something that is not text, or that the event could not be read. What
//! the last two count as is decided here, never in the shell.
use super::layer::JoinRule;
#[cfg(verus_only)]
use super::layer::is_public;
use super::seqs::str_eq;
use vstd::prelude::*;

verus! {

/// SR-19. What a property resolves from: what the room event gave, else what
/// the global event gave, with the stable event type read before the unstable
/// one at each level. Only an event that does not set the property passes on
/// to the next; one that sets it to a value that is no text, and one that
/// could not be read, do not.
pub open spec fn first_present(
    room_stable: RawModel,
    room_unstable: RawModel,
    global_stable: RawModel,
    global_unstable: RawModel,
) -> RawModel {
    if !(room_stable is Unset) {
        room_stable
    } else if !(room_unstable is Unset) {
        room_unstable
    } else if !(global_stable is Unset) {
        global_stable
    } else {
        global_unstable
    }
}

/// SR-19. A `media_previews` value: `on` when no event sets it, and `off`
/// for any value that is not the text `on` or `private`, and where the event
/// that decides could not be read.
pub open spec fn read_previews(raw: RawModel) -> MediaPreviews {
    match raw {
        RawModel::Unset => MediaPreviews::On,
        RawModel::Text(text) => if text == "on"@ {
            MediaPreviews::On
        } else if text == "private"@ {
            MediaPreviews::Private
        } else {
            MediaPreviews::Off
        },
        RawModel::NotText | RawModel::Unread => MediaPreviews::Off,
    }
}

/// SR-19. An `invite_avatars` value: `on` when no event sets it, and `off`
/// for any value that is not the text `on`, and where the event that decides
/// could not be read.
pub open spec fn read_avatars(raw: RawModel) -> InviteAvatars {
    match raw {
        RawModel::Unset => InviteAvatars::On,
        RawModel::Text(text) => if text == "on"@ {
            InviteAvatars::On
        } else {
            InviteAvatars::Off
        },
        RawModel::NotText | RawModel::Unread => InviteAvatars::Off,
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

/// What one of the four events gave for a property (SR-19).
#[derive(Clone, Copy)]
pub enum RawSetting<'a> {
    /// There is no such event, or it does not have the property.
    Unset,
    /// The property is this text.
    Text(&'a str),
    /// The property is there and is not text: `false`, `null`, a number, a
    /// list or an object.
    NotText,
    /// The event could not be read, or its content is no object, so what it
    /// sets is not known.
    Unread,
}

/// What one of the four events gave, as the specification reads it.
pub ghost enum RawModel {
    /// The property is not set.
    Unset,
    /// The property is this text.
    Text(Seq<char>),
    /// The property is set to a value that is not text.
    NotText,
    /// The event could not be read.
    Unread,
}

impl View for RawSetting<'_> {
    type V = RawModel;

    open spec fn view(&self) -> RawModel {
        match self {
            RawSetting::Unset => RawModel::Unset,
            RawSetting::Text(text) => RawModel::Text(text@),
            RawSetting::NotText => RawModel::NotText,
            RawSetting::Unread => RawModel::Unread,
        }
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

/// What the first of the four events that sets the property gave.
fn pick_set<'a>(
    room_stable: RawSetting<'a>,
    room_unstable: RawSetting<'a>,
    global_stable: RawSetting<'a>,
    global_unstable: RawSetting<'a>,
) -> (raw: RawSetting<'a>)
    ensures
        raw@ == first_present(room_stable@, room_unstable@, global_stable@, global_unstable@),
{
    if !matches!(room_stable, RawSetting::Unset) {
        room_stable
    } else if !matches!(room_unstable, RawSetting::Unset) {
        room_unstable
    } else if !matches!(global_stable, RawSetting::Unset) {
        global_stable
    } else {
        global_unstable
    }
}

/// SR-19. Resolves `privacy.media.homeserver_previews` from what the four
/// events gave for `media_previews`: the room event's value, else the global
/// event's, else `on`; the stable event type before the unstable one; and
/// `off` for an unrecognised value, text or not, and for an event that could
/// not be read. The function has no precondition and never panics.
pub fn homeserver_previews(
    room_stable: RawSetting<'_>,
    room_unstable: RawSetting<'_>,
    global_stable: RawSetting<'_>,
    global_unstable: RawSetting<'_>,
) -> (previews: MediaPreviews)
    ensures
        previews == read_previews(
            first_present(room_stable@, room_unstable@, global_stable@, global_unstable@),
        ),
        // A room event that sets the property decides, whatever the global
        // one says; one that could not be read, or sets no text, is `off`.
        room_stable is NotText || room_stable is Unread ==> previews is Off,
        room_stable is Unset && (room_unstable is NotText || room_unstable is Unread)
            ==> previews is Off,
        room_stable is Unset && room_unstable is Unset && (global_stable is NotText
            || global_stable is Unread) ==> previews is Off,
        room_stable is Unset && room_unstable is Unset && global_stable is Unset && (
        global_unstable is NotText || global_unstable is Unread) ==> previews is Off,
        room_stable is Unset && room_unstable is Unset && global_stable is Unset
            && global_unstable is Unset ==> previews is On,
{
    match pick_set(room_stable, room_unstable, global_stable, global_unstable) {
        RawSetting::Unset => MediaPreviews::On,
        RawSetting::Text(text) => if str_eq(text, "on") {
            MediaPreviews::On
        } else if str_eq(text, "private") {
            MediaPreviews::Private
        } else {
            MediaPreviews::Off
        },
        RawSetting::NotText | RawSetting::Unread => MediaPreviews::Off,
    }
}

/// SR-19. Resolves `privacy.media.homeserver_invite_avatars` from what the
/// four events gave for `invite_avatars`, by the same rule. The function has
/// no precondition and never panics.
pub fn homeserver_invite_avatars(
    room_stable: RawSetting<'_>,
    room_unstable: RawSetting<'_>,
    global_stable: RawSetting<'_>,
    global_unstable: RawSetting<'_>,
) -> (avatars: InviteAvatars)
    ensures
        avatars == read_avatars(
            first_present(room_stable@, room_unstable@, global_stable@, global_unstable@),
        ),
        // A room event that sets the property decides, whatever the global
        // one says; one that could not be read, or sets no text, is `off`.
        room_stable is NotText || room_stable is Unread ==> avatars is Off,
        room_stable is Unset && (room_unstable is NotText || room_unstable is Unread)
            ==> avatars is Off,
        room_stable is Unset && room_unstable is Unset && (global_stable is NotText
            || global_stable is Unread) ==> avatars is Off,
        room_stable is Unset && room_unstable is Unset && global_stable is Unset && (
        global_unstable is NotText || global_unstable is Unread) ==> avatars is Off,
        room_stable is Unset && room_unstable is Unset && global_stable is Unset
            && global_unstable is Unset ==> avatars is On,
{
    match pick_set(room_stable, room_unstable, global_stable, global_unstable) {
        RawSetting::Unset => InviteAvatars::On,
        RawSetting::Text(text) => if str_eq(text, "on") {
            InviteAvatars::On
        } else {
            InviteAvatars::Off
        },
        RawSetting::NotText | RawSetting::Unread => InviteAvatars::Off,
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
/// direction, and the stable event type is read before the unstable one. A
/// value passes to the next event only where the one before does not set it.
pub proof fn lemma_sr19_room_then_global_then_on(
    room_stable: RawModel,
    room_unstable: RawModel,
    global_stable: RawModel,
    global_unstable: RawModel,
)
    ensures
        ({
            let raw = first_present(room_stable, room_unstable, global_stable, global_unstable);
            &&& room_stable != RawModel::Unset ==> raw == room_stable
            &&& room_stable == RawModel::Unset && room_unstable != RawModel::Unset ==> raw
                == room_unstable
            &&& room_stable == RawModel::Unset && room_unstable == RawModel::Unset && global_stable
                != RawModel::Unset ==> raw == global_stable
            &&& room_stable == RawModel::Unset && room_unstable == RawModel::Unset && global_stable
                == RawModel::Unset ==> raw == global_unstable
            &&& raw == RawModel::Unset ==> read_previews(raw) is On && read_avatars(raw) is On
        }),
{
}

/// SR-19. An unrecognised value is read as `off`: only the text `on` reads as
/// `on`, and only the text `private` as `private`.
pub proof fn lemma_sr19_unrecognised_values_are_off(text: Seq<char>)
    ensures
        read_previews(RawModel::Text(text)) is On <==> text == "on"@,
        read_previews(RawModel::Text(text)) is Private <==> text == "private"@,
        text != "on"@ && text != "private"@ ==> read_previews(RawModel::Text(text)) is Off,
        read_avatars(RawModel::Text(text)) is On <==> text == "on"@,
        text != "on"@ ==> read_avatars(RawModel::Text(text)) is Off,
        read_previews(RawModel::NotText) is Off,
        read_avatars(RawModel::NotText) is Off,
{
    assert("on"@ != "private"@);
}

/// SR-19 in values. A room that sets `media_previews` to `false`, and a room
/// whose event could not be read, load nothing, though the user's own setting
/// says `on` or sets nothing; a room that sets nothing takes the user's
/// `private`; a room's `on` stands against the user's `false`; and with
/// nothing set anywhere it is `on`. So a value that is no text is a value: it
/// neither counts as unset nor gives way to the next event.
pub proof fn lemma_sr19_values_that_are_no_text()
    ensures
        ({
            let on = RawModel::Text("on"@);
            let private = RawModel::Text("private"@);
            let unset = RawModel::Unset;
            let no_text = RawModel::NotText;
            let unread = RawModel::Unread;
            &&& read_previews(first_present(no_text, unset, on, unset)) is Off
            &&& read_previews(first_present(no_text, on, on, on)) is Off
            &&& read_previews(first_present(unread, unset, unset, unset)) is Off
            &&& read_previews(first_present(unread, on, on, on)) is Off
            &&& read_previews(first_present(unset, unset, private, on)) is Private
            &&& read_previews(first_present(unset, unset, unread, on)) is Off
            &&& read_previews(first_present(on, unset, no_text, unset)) is On
            &&& read_previews(first_present(unset, unset, unset, no_text)) is Off
            &&& read_previews(first_present(unset, unset, unset, unset)) is On
            &&& read_avatars(first_present(no_text, unset, on, unset)) is Off
            &&& read_avatars(first_present(unread, unset, unset, unset)) is Off
            &&& read_avatars(
                first_present(on, unset, no_text, unset),
            ) is On
            // `private` is no value of this property.
            &&& read_avatars(first_present(unset, unset, private, unset)) is Off
            &&& read_avatars(first_present(unset, unset, unset, unset)) is On
        }),
{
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
