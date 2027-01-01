// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The kinds of changes of a room that Kyubi has words for (D1030): for
//! the timeline's lines and for the setting that says how each is shown
//! (D1032).

use crate::workspace::plain_name;

/// A kind of change: its event type, what the settings call it, and what
/// somebody did who made it.
pub(crate) struct ChangeKind {
    /// The event type.
    pub(crate) event_type: &'static str,
    /// What the settings call it.
    pub(crate) title: &'static str,
    /// What somebody did who made it, after their name.
    pub(crate) did: &'static str,
}

const fn kind(event_type: &'static str, title: &'static str, did: &'static str) -> ChangeKind {
    ChangeKind {
        event_type,
        title,
        did,
    }
}

/// Every kind with words of its own, in the order the settings list them.
pub(crate) const CHANGE_KINDS: [ChangeKind; 20] = [
    kind(
        "m.room.member",
        "People joining and leaving, their names and pictures",
        "changed a membership",
    ),
    kind(
        "m.room.power_levels",
        "Roles and permissions",
        "changed roles or permissions",
    ),
    kind("m.room.name", "The name", "changed the name"),
    kind("m.room.topic", "The topic", "changed the topic"),
    kind("m.room.avatar", "The picture", "changed the picture"),
    kind(
        "m.room.canonical_alias",
        "The addresses",
        "changed the addresses",
    ),
    kind(
        "m.room.pinned_events",
        "Pinned messages",
        "changed the pinned messages",
    ),
    kind("m.room.join_rules", "Who can join", "changed who can join"),
    kind(
        "m.room.history_visibility",
        "Who can read earlier messages",
        "changed who can read earlier messages",
    ),
    kind(
        "m.room.guest_access",
        "Whether guests can join",
        "changed whether guests can join",
    ),
    kind(
        "m.room.encryption",
        "Turning on encryption",
        "turned on encryption",
    ),
    kind(
        "m.room.server_acl",
        "Which servers take part",
        "changed which servers take part",
    ),
    kind(
        "m.room.third_party_invite",
        "Invitations by email",
        "changed an invitation by email",
    ),
    kind(
        "m.space.child",
        "Rooms of a space",
        "changed the space's rooms",
    ),
    kind(
        "m.space.parent",
        "Spaces of the room",
        "changed the room's spaces",
    ),
    kind("m.room.create", "Creating the room", "created the room"),
    kind(
        "m.room.tombstone",
        "Upgrading the room",
        "replaced the room with a new one",
    ),
    kind(
        "m.policy.rule.user",
        "Ban lists: people",
        "changed a ban list's people",
    ),
    kind(
        "m.policy.rule.room",
        "Ban lists: rooms",
        "changed a ban list's rooms",
    ),
    kind(
        "m.policy.rule.server",
        "Ban lists: servers",
        "changed a ban list's servers",
    ),
];

/// What somebody did who sent a state event of `event_type`.
pub(crate) fn did(event_type: &str) -> String {
    CHANGE_KINDS
        .iter()
        .find(|kind| kind.event_type == event_type)
        .map_or_else(
            // The type is whatever its sender wrote.
            || format!("changed {}", plain_name(event_type)),
            |kind| kind.did.to_owned(),
        )
}
