// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A module's wire vocabulary: every event type it reads or writes, with
//! all its names
//! ([features-and-mscs.md, Event types](../../../docs/features-and-mscs.md#event-types)).
//! The timeline filter, the renderer lookup, the sender and the tests all
//! read this table, so a new unstable prefix is one edit.

/// What kind of event a type is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EventKind {
    /// A message-like room event.
    MessageLike,
    /// A state event.
    State,
    /// Room account data.
    RoomAccountData,
    /// Global account data.
    GlobalAccountData,
    /// A to-device event.
    ToDevice,
    /// An ephemeral room event.
    Ephemeral,
}

/// What a module does with a type.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EventRole {
    /// It becomes its own timeline item and needs a renderer.
    Item,
    /// It relates to another event and is never admitted as an item.
    Aggregation,
    /// The module reads it (state, account data) and does not render it.
    Hidden,
}

/// One event type, under its stable name and every unstable one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EventTypeSpec {
    /// Its kind.
    pub kind: EventKind,
    /// The stable name, such as `m.poll.start`.
    pub stable: &'static str,
    /// The unstable names, such as `org.matrix.msc3381.poll.start`.
    pub unstable: &'static [&'static str],
    /// What the module does with it.
    pub role: EventRole,
}

impl EventTypeSpec {
    /// Every name of the type: the stable one first, then the unstable
    /// ones in their order.
    pub fn names(&self) -> impl Iterator<Item = &'static str> {
        std::iter::once(self.stable).chain(self.unstable.iter().copied())
    }
}
