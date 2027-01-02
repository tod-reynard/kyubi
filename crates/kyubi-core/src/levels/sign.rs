// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Which icon the room list shows for how much a room notifies (D507).
//!
//! Component 117 of [verification.md](../../../../docs/verification.md),
//! property NL-12; the levels themselves are [`super`].
use super::{Level, LevelFrom, RoomLevel};
#[cfg(verus_only)]
use super::{LevelFacts, spec_room_level};
#[cfg(verus_only)]
use crate::quiet::RoomMode;
use vstd::prelude::*;

verus! {

/// What a room's icon in the room list says.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Sign {
    /// Every message notifies, by the room's own level.
    All,
    /// Mentions and keywords notify, by the room's own level.
    Mentions,
    /// As [`Sign::Mentions`], and other messages leave no mark.
    Quiet,
    /// Nothing notifies, whatever says so.
    Silent,
}

/// NL-12. The icon that stands for a level.
pub closed spec fn spec_sign_of(level: Level) -> Sign {
    match level {
        Level::All => Sign::All,
        Level::Mentions => Sign::Mentions,
        Level::Quiet => Sign::Quiet,
        Level::Mute => Sign::Silent,
    }
}

/// NL-12. The icon of a room: that of silence wherever nothing notifies, else
/// that of the level which is set for the room alone, and none where the room
/// follows what is set outside it.
pub closed spec fn spec_room_sign(known: Option<RoomLevel>, muted: bool) -> Option<Sign> {
    if muted {
        Some(Sign::Silent)
    } else {
        match known {
            None => None,
            Some(room) => if room.level is Mute || room.from is Room || room.from is Homeserver {
                Some(spec_sign_of(room.level))
            } else {
                None
            },
        }
    }
}

/// Decides which icon the room list shows for how much a room notifies.
/// `known` is the room's level ([`super::room_level`]), `None` while it is not
/// known yet, and `muted` whether a timed mute of the room
/// itself holds (D340): one of the whole account shows on the account.
///
/// NL-12: a silent room has the icon of silence, whether a timed mute, its
/// own level or one from outside silences it. Any other room has an icon only
/// where a level is set for it alone, by the user in kyubi or in another
/// client, and then that of the level, also where the level is the one it
/// would have without. The function has no precondition and never panics.
pub fn room_sign(known: Option<RoomLevel>, muted: bool) -> (sign: Option<Sign>)
    ensures
        sign == spec_room_sign(known, muted),
        // NL-12. Silence shows, whatever it comes from.
        sign == Some(Sign::Silent) <==> muted || (known is Some && known->0.level is Mute),
        // NL-12. Any other level shows where it is set for the room alone.
        sign == Some(Sign::All) <==> !muted && known is Some && known->0.level is All && (
        known->0.from is Room || known->0.from is Homeserver),
        sign == Some(Sign::Mentions) <==> !muted && known is Some && known->0.level is Mentions && (
        known->0.from is Room || known->0.from is Homeserver),
        sign == Some(Sign::Quiet) <==> !muted && known is Some && known->0.level is Quiet && (
        known->0.from is Room || known->0.from is Homeserver),
{
    if muted {
        return Some(Sign::Silent);
    }
    let room = known?;
    let own = matches!(room.from, LevelFrom::Room | LevelFrom::Homeserver);
    match room.level {
        Level::Mute => Some(Sign::Silent),
        _ if !own => None,
        Level::All => Some(Sign::All),
        Level::Mentions => Some(Sign::Mentions),
        Level::Quiet => Some(Sign::Quiet),
    }
}

/// NL-12 from the settings to the icon, with a timed mute of the room
/// (`muted`) or without. A level set for the room shows as itself, by the user
/// in kyubi and by another client alike; a room for which nothing is set shows
/// none, also a direct room, whose default is another than that of rooms; and
/// silence shows whatever it comes from.
pub proof fn lemma_nl12_what_is_set_for_the_room_shows(facts: LevelFacts, muted: bool)
    ensures
        ({
            let sign = spec_room_sign(Some(spec_room_level(facts)), muted);
            let own = !facts.pinned && facts.own is Some;
            let other = !facts.pinned && facts.own is None && !facts.account_muted
                && facts.rule is Some && facts.follows;
            // The room is muted for a while.
            &&& muted ==> sign == Some(
                Sign::Silent,
            )
            // The user set a level for it in kyubi.
            &&& !muted && own && facts.own == Some(Level::All) ==> sign == Some(Sign::All)
            &&& !muted && own && facts.own == Some(Level::Mentions) ==> sign == Some(Sign::Mentions)
            &&& !muted && own && facts.own == Some(Level::Quiet) ==> sign == Some(Sign::Quiet)
            &&& !muted && own && facts.own == Some(Level::Mute) ==> sign == Some(
                Sign::Silent,
            )
            // Another client did.
            &&& !muted && other && facts.rule == Some(RoomMode::Every) ==> sign == Some(Sign::All)
            &&& !muted && other && facts.rule == Some(RoomMode::Mentions) ==> sign == Some(
                Sign::Mentions,
            )
            &&& !muted && other && facts.rule == Some(RoomMode::Nothing) ==> sign == Some(
                Sign::Silent,
            )
            // Nobody did, or a policy says it for every room.
            &&& !muted && (facts.pinned || (facts.own is None && (facts.rule is None
                || !facts.follows))) ==> (sign is None <==> !(spec_room_level(facts).level is Mute))
            &&& !muted && spec_room_level(facts).level is Mute ==> sign == Some(Sign::Silent)
        }),
{
}

} // verus!
