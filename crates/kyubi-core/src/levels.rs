// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! How much a room notifies (D500 to D502): which level applies in a room,
//! which messages it lets through, and which marks the room and the space it
//! is in show under it.
//!
//! Component 117 of [verification.md](../../../docs/verification.md),
//! properties NL-1 to NL-14. A mute that ends by itself is no level: it is
//! [`crate::quiet`]'s.
//!
//! - [`room_level`]: the level that applies, and where it comes from;
//! - [`matched`] and [`lets_through`]: whether a message may notify;
//! - [`why_rule`] and [`room_push`]: what "Does this notify?" says of a
//!   message and of a room;
//! - [`level_marks`] and [`total_marks`]: a room's dot and number, and a
//!   space's;
//! - [`space_row`]: what a space's own row says of the messages in it;
//! - [`notifying`]: how many of a room's unread messages notify;
//! - [`everyone`]: what a message to everyone in the room counts as;
//! - [`quoted`]: what of a reply the push rules are asked about;
//! - [`sign`]: which icon the room list shows for a room's level.
#[cfg(verus_only)]
use crate::quiet::{KnownRule, spec_classify_rule};
use crate::quiet::{PushRule, RoomMode, RoomPush, RuleFacts, RuleKind, classify_rule};
use crate::thread_rules::RoomBadge;
use vstd::prelude::*;

pub mod everyone;
pub mod quoted;
pub mod sign;

verus! {

/// How much a room notifies.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Level {
    /// Every message.
    All,
    /// Mentions and keywords; any other message leaves the unread dot.
    Mentions,
    /// Mentions and keywords; any other message leaves no mark.
    Quiet,
    /// Nothing, and nothing leaves a mark.
    Mute,
}

/// What the level of a room is decided from.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct LevelFacts {
    /// `notifications.messages.level` as it applies in a room that sets it itself;
    /// `None` where the room does not.
    pub own: Option<Level>,
    /// What the room's own push rule on the homeserver lets through, which
    /// another client set; `None` where it has none.
    pub rule: Option<RoomMode>,
    /// `notifications.messages.follow_other_apps`: whether that rule counts.
    pub follows: bool,
    /// Whether it is a direct room.
    pub direct: bool,
    /// `notifications.messages.direct_level`; `None` for "as other rooms".
    pub direct_level: Option<Level>,
    /// `notifications.messages.level` as it applies in the room without a value of
    /// the room's own: that of the space, the account, the profile or all
    /// profiles, or the default.
    pub outer: Level,
    /// Whether the account is muted: `notifications.messages.level` is `mute` in the
    /// account as a whole, by the account's own value or one outside it.
    pub account_muted: bool,
    /// Whether a policy sets `notifications.messages.level`, so that `outer` is what
    /// it says.
    pub pinned: bool,
}

/// Where the level of a room comes from.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LevelFrom {
    /// The room sets it itself.
    Room,
    /// The room's own push rule on the homeserver.
    Homeserver,
    /// `notifications.messages.direct_level`.
    Direct,
    /// `notifications.messages.level` outside the room.
    Outer,
}

/// The level that applies in a room, and where it comes from.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct RoomLevel {
    /// The level.
    pub level: Level,
    /// Where it comes from.
    pub from: LevelFrom,
}

/// What can be chosen for a room without giving it a level, and what each
/// choice brings (D1444).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Unset {
    /// The default: what applies once nothing is set for the room here and
    /// what another client set is left behind.
    pub default: RoomLevel,
    /// What another client set, where following it would apply; `None` where
    /// it set nothing, or where a policy or the account's mute decides.
    pub other: Option<Level>,
    /// Whether choosing the default has to be kept as such, since another
    /// client set something that would count else.
    pub leaves: bool,
}

/// What the account's push rules make of a message, asked without the rules
/// that are for its room alone and with the default rules for ordinary
/// messages turned on.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Matched {
    /// They leave it out: a notice, an edit, a muted sender.
    Nothing,
    /// It is an ordinary message.
    Ordinary,
    /// It is a mention, holds a keyword, or a rule of the user's own names
    /// it.
    Loud,
}

/// NL-1. The level a mode of the homeserver's rules stands for.
pub closed spec fn spec_mode_level(mode: RoomMode) -> Level {
    match mode {
        RoomMode::Every => Level::All,
        RoomMode::Mentions => Level::Mentions,
        RoomMode::Nothing => Level::Mute,
    }
}

/// NL-1. The level that applies in a room: what a policy says, where one
/// does; else the first there is of the room's own, that of its push rule on
/// the homeserver while such rules are followed, that of direct rooms where it is one, and the one from
/// outside the room. In a muted account a direct room that would take the
/// level of direct ones is mute, and so is any room for which the scopes
/// outside it say no louder level of their own.
pub closed spec fn spec_room_level(f: LevelFacts) -> RoomLevel {
    if f.pinned {
        RoomLevel { level: f.outer, from: LevelFrom::Outer }
    } else if f.own is Some {
        RoomLevel { level: f.own->0, from: LevelFrom::Room }
    } else if f.account_muted && (f.outer is Mute || (f.direct && f.direct_level is Some)) {
        RoomLevel { level: Level::Mute, from: LevelFrom::Outer }
    } else if f.rule is Some && f.follows {
        RoomLevel { level: spec_mode_level(f.rule->0), from: LevelFrom::Homeserver }
    } else if f.direct && f.direct_level is Some {
        RoomLevel { level: f.direct_level->0, from: LevelFrom::Direct }
    } else {
        RoomLevel { level: f.outer, from: LevelFrom::Outer }
    }
}

/// NL-16. What a room has with nothing set for it here, while it follows what
/// another client set, or not.
pub closed spec fn spec_without_own(f: LevelFacts, follows: bool) -> RoomLevel {
    spec_room_level(LevelFacts { own: None, follows, ..f })
}

/// NL-16. The choices of a room that give it no level.
pub closed spec fn spec_unset(f: LevelFacts) -> Unset {
    Unset {
        default: spec_without_own(f, false),
        other: if spec_without_own(f, true).from is Homeserver {
            Some(spec_without_own(f, true).level)
        } else {
            None
        },
        leaves: f.rule is Some,
    }
}

/// NL-2. What a matching rule makes of a message. The default rules asked
/// after the user's own for rooms and senders are for ordinary messages;
/// those the user made, and the default ones asked before, name a message for
/// another reason.
pub closed spec fn spec_matched(rule: Option<RuleFacts>, predefined: bool) -> Matched {
    match rule {
        None => Matched::Nothing,
        Some(rule) => if !rule.notifies {
            Matched::Nothing
        } else if predefined && (rule.kind is Underride || rule.kind is PostContent) {
            Matched::Ordinary
        } else {
            Matched::Loud
        },
    }
}

/// NL-3. Whether a level lets a message through. An ordinary reply in a
/// thread passes under every level but `Mute`, since `messages.threads.notify`
/// decides about it.
pub closed spec fn spec_lets_through(level: Level, matched: Matched, in_thread: bool) -> bool {
    match (level, matched) {
        (Level::Mute, _) | (_, Matched::Nothing) => false,
        (_, Matched::Loud) | (Level::All, Matched::Ordinary) => true,
        (Level::Mentions, Matched::Ordinary) | (Level::Quiet, Matched::Ordinary) => in_thread,
    }
}

/// NL-4. The number of a badge that counts what notifies: its count, and never
/// less than its mentions.
pub closed spec fn spec_number(badge: RoomBadge) -> u64 {
    if badge.count >= badge.mentions {
        badge.count
    } else {
        badge.mentions
    }
}

/// NL-4. The marks a room shows under a level, given its badge.
pub closed spec fn spec_level_marks(level: Level, badge: RoomBadge) -> RoomBadge {
    match level {
        Level::Mute => RoomBadge { unread: false, count: 0, mentions: 0, called: false },
        Level::Quiet => RoomBadge {
            unread: badge.mentions > 0,
            count: badge.mentions,
            mentions: badge.mentions,
            called: badge.mentions > 0,
        },
        Level::Mentions => RoomBadge {
            unread: badge.unread || badge.mentions > 0,
            count: badge.mentions,
            mentions: badge.mentions,
            called: badge.mentions > 0,
        },
        Level::All => RoomBadge {
            unread: badge.unread || spec_number(badge) > 0,
            count: spec_number(badge),
            mentions: badge.mentions,
            called: badge.mentions > 0,
        },
    }
}

/// NL-15. Whether a number has a mention's look.
pub open spec fn spec_called(badge: RoomBadge, direct: bool, wanted: bool) -> bool {
    badge.mentions > 0 || badge.count > 0 && direct && wanted
}

/// NL-5. Whether the room at place `i` stands nowhere before it.
pub closed spec fn spec_first(rooms: Seq<(u64, RoomBadge)>, i: int) -> bool {
    forall|j: int| 0 <= j < i ==> (#[trigger] rooms[j]).0 != rooms[i].0
}

/// NL-5. The mentions of the rooms at the first `n` places together, each room
/// counted where it stands first.
pub closed spec fn spec_mentions(rooms: Seq<(u64, RoomBadge)>, n: nat) -> nat
    decreases n,
{
    if n == 0 || n > rooms.len() {
        0
    } else {
        spec_mentions(rooms, (n - 1) as nat) + if spec_first(rooms, n - 1) {
            rooms[n - 1].1.mentions as nat
        } else {
            0
        }
    }
}

/// NL-5. The numbers of the rooms at the first `n` places together, each room
/// counted where it stands first.
pub closed spec fn spec_numbers(rooms: Seq<(u64, RoomBadge)>, n: nat) -> nat
    decreases n,
{
    if n == 0 || n > rooms.len() {
        0
    } else {
        spec_numbers(rooms, (n - 1) as nat) + if spec_first(rooms, n - 1) {
            spec_number(rooms[n - 1].1) as nat
        } else {
            0
        }
    }
}

/// NL-5. A sum as a `u64` holds it.
pub closed spec fn spec_held(sum: nat) -> u64 {
    if sum > u64::MAX {
        u64::MAX
    } else {
        sum as u64
    }
}

/// NL-5. The marks of a list of rooms together.
pub closed spec fn spec_total_marks(rooms: Seq<(u64, RoomBadge)>) -> RoomBadge {
    RoomBadge {
        unread: exists|i: int| 0 <= i < rooms.len() && (#[trigger] rooms[i]).1.unread,
        count: spec_held(spec_numbers(rooms, rooms.len())),
        mentions: spec_held(spec_mentions(rooms, rooms.len())),
        called: exists|i: int| 0 <= i < rooms.len() && (#[trigger] rooms[i]).1.called,
    }
}

/// NL-6. How many of a room's unread messages notify at its level, thread
/// replies left out: at `all` each but the `silent` ones, which the push rules
/// leave out at every level.
pub closed spec fn spec_notifying(level: Level, messages: u64, silent: u64, mentions: u64) -> u64 {
    match level {
        Level::All => if messages - silent >= mentions {
            (messages - silent) as u64
        } else {
            mentions
        },
        Level::Mentions | Level::Quiet => mentions,
        Level::Mute => 0,
    }
}

/// NL-7. What "Does this notify?" says of a message whose room has a level:
/// the rule that turns everything off, then the mute, then the level where it
/// leaves an ordinary message out, and else what the message's own rule says.
pub closed spec fn spec_why_rule(
    level: Level,
    rule: Option<RuleFacts>,
    predefined: bool,
    in_thread: bool,
) -> PushRule {
    let own = spec_classify_rule(rule);
    let matched = spec_matched(rule, predefined);
    if own is AllOff {
        own
    } else if level is Mute {
        PushRule::RoomMuted
    } else if matched is Ordinary && !spec_lets_through(level, matched, in_thread) {
        PushRule::RoomMentionsOnly
    } else {
        own
    }
}

/// NL-7. What a level lets through of a room's ordinary messages, as "Does
/// this notify?" takes it for a room.
pub closed spec fn spec_room_push(level: Level, all_off: Option<bool>) -> RoomPush {
    match all_off {
        None => RoomPush::Unknown,
        Some(true) => RoomPush::AllOff,
        Some(false) => match level {
            Level::All => RoomPush::Every,
            Level::Mentions | Level::Quiet => RoomPush::Mentions,
            Level::Mute => RoomPush::Nothing,
        },
    }
}

/// Decides which level applies in a room.
///
/// NL-1: a policy decides for every room. Without one the room's own comes
/// first, then what another client set for the room on the homeserver, where
/// the room follows that (D1444), then
/// `notifications.messages.direct_level` in a direct room, and then what the scopes
/// outside the room give. Muting an account silences its direct rooms and
/// those another client set, and leaves alone only a room with a level of its
/// own in kyubi and the rooms of a space with a louder one, which are as they
/// were (D504). A direct room takes a space's level only where direct rooms
/// have no level of their own. The function has no precondition and never
/// panics.
pub fn room_level(facts: LevelFacts) -> (r: RoomLevel)
    ensures
        r == spec_room_level(facts),
        // NL-1. A policy pins the level in every room.
        facts.pinned ==> r.level == facts.outer && r.from is Outer,
        // NL-1. What the user set for the room is what applies, whatever
        // the rest says.
        !facts.pinned ==> (facts.own matches Some(own) ==> r.level == own),
        r.from is Room <==> !facts.pinned && facts.own is Some,
        // NL-1. Else what another client set for it.
        r.from is Homeserver && facts.rule == Some(RoomMode::Every) ==> r.level is All,
        r.from is Homeserver && facts.rule == Some(RoomMode::Mentions) ==> r.level is Mentions,
        r.from is Homeserver && facts.rule == Some(RoomMode::Nothing) ==> r.level is Mute,
        r.from is Homeserver <==> !facts.pinned && facts.own is None && facts.rule is Some
            && facts.follows && !(facts.account_muted && (facts.outer is Mute || (facts.direct
            && facts.direct_level is Some))),
        // NL-1. Else a direct room has the default of direct ones.
        r.from is Direct <==> !facts.pinned && facts.own is None && !facts.account_muted && (
        facts.rule is None || !facts.follows) && facts.direct && facts.direct_level is Some,
        r.from is Direct ==> facts.direct_level == Some(r.level),
        // NL-1. Else, unset, the room defers outward.
        r.from is Outer ==> r.level == facts.outer || (facts.account_muted && facts.direct
            && r.level is Mute),
        facts.own is None && (facts.rule is None || !facts.follows) && (!facts.direct
            || facts.direct_level is None) ==> r.from is Outer,
        // NL-1. A muted account is silent, but for a room or a space that
        // sets a level itself, and a space's is not for direct rooms where
        // those have one.
        facts.account_muted && facts.outer is Mute && facts.own is None ==> r.level is Mute,
        facts.account_muted && facts.direct && facts.direct_level is Some && facts.own is None
            && !facts.pinned ==> r.level is Mute && r.from is Outer,
{
    if facts.pinned {
        return RoomLevel { level: facts.outer, from: LevelFrom::Outer };
    }
    if let Some(level) = facts.own {
        return RoomLevel { level, from: LevelFrom::Room };
    }
    if facts.account_muted && (matches!(facts.outer, Level::Mute) || (facts.direct
        && facts.direct_level.is_some())) {
        return RoomLevel { level: Level::Mute, from: LevelFrom::Outer };
    }
    match facts.rule {
        Some(mode) if facts.follows => {
            let level = match mode {
                RoomMode::Every => Level::All,
                RoomMode::Mentions => Level::Mentions,
                RoomMode::Nothing => Level::Mute,
            };
            return RoomLevel { level, from: LevelFrom::Homeserver };
        },
        _ => {},
    }
    match facts.direct_level {
        Some(level) if facts.direct => RoomLevel { level, from: LevelFrom::Direct },
        _ => RoomLevel { level: facts.outer, from: LevelFrom::Outer },
    }
}

/// Decides what a room's menu says of the two choices that give it no level of
/// its own, whatever is set for it now.
///
/// NL-16: the default is the level that applies with nothing set here and the
/// other client's level left behind, so it never names that one; and the other
/// client's is named exactly where following it would make it apply. The
/// function has no precondition and never panics.
pub fn unset(facts: LevelFacts) -> (r: Unset)
    ensures
        r == spec_unset(facts),
        // NL-16. The default never comes from the room or the other client.
        r.default.from is Direct || r.default.from is Outer,
        // NL-16. With neither a policy nor a muted account it is the level of
        // direct rooms in one, and else what is set outside the room.
        facts.pinned ==> r.default.level == facts.outer && r.other is None,
        !facts.pinned && !facts.account_muted && !facts.direct ==> r.default.level == facts.outer,
        !facts.account_muted && facts.direct && facts.direct_level is None ==> r.default.level
            == facts.outer,
        !facts.pinned && !facts.account_muted && facts.direct ==> (facts.direct_level matches Some(
            level,
        ) ==> r.default.level == level),
        // NL-16. The other client's level is offered where it set one.
        facts.rule is None ==> r.other is None,
        !facts.pinned && !facts.account_muted ==> {
            &&& facts.rule == Some(RoomMode::Every) ==> r.other == Some(Level::All)
            &&& facts.rule == Some(RoomMode::Mentions) ==> r.other == Some(Level::Mentions)
            &&& facts.rule == Some(RoomMode::Nothing) ==> r.other == Some(Level::Mute)
        },
        // NL-16. What applies now by the other client's choice is offered.
        facts.own is None && facts.follows && spec_room_level(facts).from is Homeserver ==> r.other
            == Some(spec_room_level(facts).level),
        // NL-16. Whatever another client set is left behind for good, also
        // where a mute of the account hides it now.
        r.leaves <==> facts.rule is Some,
        // NL-16. Where nothing is left behind, nothing needs to be kept for
        // the default to apply.
        !r.leaves ==> spec_room_level(LevelFacts { own: None, ..facts }) == r.default,
{
    let default = room_level(LevelFacts { own: None, follows: false, ..facts });
    let there = room_level(LevelFacts { own: None, follows: true, ..facts });
    let other = match there.from {
        LevelFrom::Homeserver => Some(there.level),
        _ => None,
    };
    Unset { default, other, leaves: facts.rule.is_some() }
}

/// NL-16 from the choice to what comes of it. Once the default was chosen, the
/// room has the level that the menu named, whatever was set for it before; the
/// menu names the same default before and after; and another client that
/// changes its mind afterwards changes nothing here.
pub proof fn lemma_nl16_a_choice_brings_what_it_says(
    before: LevelFacts,
    after: LevelFacts,
    rule: Option<RoomMode>,
)
    requires
        after == (LevelFacts { own: None, follows: false, rule, ..before }),
    ensures
        spec_room_level(after) == spec_unset(before).default,
        spec_unset(after).default == spec_unset(before).default,
{
}

/// Decides what a message is by the push rule that matches it, `None` for
/// none. `predefined` says whether that is one of the specification's default
/// rules rather than one the user made.
///
/// NL-2: left out where the rule says nothing or none matches; ordinary where
/// it is a default rule asked last (underride), or one about following a
/// thread (`PostContent`); and loud otherwise. The function has no
/// precondition and never panics.
pub fn matched(rule: Option<RuleFacts>, predefined: bool) -> (m: Matched)
    ensures
        m == spec_matched(rule, predefined),
        m is Nothing <==> (rule is None || !rule->0.notifies),
        // NL-2. A rule the user made is never for an ordinary message.
        !predefined && rule is Some && rule->0.notifies ==> m is Loud,
        // NL-2. Of the default ones, those for mentions are asked first.
        m is Ordinary <==> (rule matches Some(rule) && rule.notifies && predefined && (
        rule.kind is Underride || rule.kind is PostContent)),
{
    match rule {
        Some(rule) if rule.notifies => match rule.kind {
            RuleKind::Underride | RuleKind::PostContent => if predefined {
                Matched::Ordinary
            } else {
                Matched::Loud
            },
            _ => Matched::Loud,
        },
        _ => Matched::Nothing,
    }
}

/// Decides whether a level lets a message through to the decision about its
/// notification ([`crate::notify::decide_notification`], as `push_notify`).
/// `in_thread` says that the message is a reply the thread rules decide about
/// (NT-13).
///
/// NL-3: `All` lets every message through the rules do not leave out,
/// `Mentions` and `Quiet` mentions and keywords, and `Mute` nothing. The
/// function has no precondition and never panics.
pub fn lets_through(level: Level, matched: Matched, in_thread: bool) -> (passes: bool)
    ensures
        passes == spec_lets_through(level, matched, in_thread),
        // NL-3. Level by level.
        level is All ==> (passes <==> !(matched is Nothing)),
        level is Mentions && !in_thread ==> (passes <==> matched is Loud),
        level is Quiet && !in_thread ==> (passes <==> matched is Loud),
        level is Mute ==> !passes,
        // NL-3. A thread's replies are left to the thread rules.
        in_thread && !(level is Mute) ==> (passes <==> !(matched is Nothing)),
{
    match (level, matched) {
        (Level::Mute, _) | (_, Matched::Nothing) => false,
        (_, Matched::Loud) | (Level::All, Matched::Ordinary) => true,
        (Level::Mentions | Level::Quiet, Matched::Ordinary) => in_thread,
    }
}

/// Decides what "Does this notify?" names as the rule for a message. `rule`
/// is the rule that matches it and `predefined` whether it is a default one, as
/// [`matched`] takes them.
///
/// NL-7: a rule that turns every notification off is named first; in a muted
/// room the mute is the answer; an ordinary message the level leaves out is
/// left out because only mentions notify there; and any other is as its own
/// rule says. The function has no precondition and never panics.
pub fn why_rule(level: Level, rule: Option<RuleFacts>, predefined: bool, in_thread: bool) -> (why:
    PushRule)
    ensures
        why == spec_why_rule(level, rule, predefined, in_thread),
        !(why is Unknown),
        why is AllOff <==> spec_classify_rule(rule) is AllOff,
        level is Mute && !(why is AllOff) ==> why is RoomMuted,
        // NL-7. It says that a message notifies exactly where the level lets
        // it through.
        why is Notifies <==> spec_lets_through(level, spec_matched(rule, predefined), in_thread),
        // NL-7. What the level leaves out though its rule notifies.
        !(level is Mute) && rule is Some && rule->0.notifies && !(why is Notifies)
            ==> why is RoomMentionsOnly,
        // NL-7. What its rule leaves out keeps that rule's own reason.
        !(level is Mute) && (rule is None || !rule->0.notifies) ==> why == spec_classify_rule(rule),
{
    let passes = lets_through(level, matched(rule, predefined), in_thread);
    let left_out = matches!(matched(rule, predefined), Matched::Ordinary) && !passes;
    match (classify_rule(rule), level) {
        (PushRule::AllOff, _) => PushRule::AllOff,
        (_, Level::Mute) => PushRule::RoomMuted,
        _ if left_out => PushRule::RoomMentionsOnly,
        (own, _) => own,
    }
}

/// Decides what a level lets through of a room's ordinary messages, for the
/// room's own "Does this notify?" ([`crate::quiet::room_outlook`]). `all_off`
/// says whether the master rule turns every notification off, `None` where the
/// push rules could not be read.
///
/// NL-7: the master rule first, then the level. The function has no
/// precondition and never panics.
pub fn room_push(level: Level, all_off: Option<bool>) -> (push: RoomPush)
    ensures
        push == spec_room_push(level, all_off),
        push is Unknown <==> all_off is None,
        push is AllOff <==> all_off == Some(true),
        // NL-7. As the level decides about a message.
        push is Every ==> spec_lets_through(level, Matched::Ordinary, false),
        push is Mentions ==> spec_lets_through(level, Matched::Loud, false) && !spec_lets_through(
            level,
            Matched::Ordinary,
            false,
        ),
        push is Nothing ==> forall|m: Matched, t: bool| !#[trigger] spec_lets_through(level, m, t),
{
    match (all_off, level) {
        (None, _) => RoomPush::Unknown,
        (Some(true), _) => RoomPush::AllOff,
        (Some(false), Level::All) => RoomPush::Every,
        (Some(false), Level::Mentions | Level::Quiet) => RoomPush::Mentions,
        (Some(false), Level::Mute) => RoomPush::Nothing,
    }
}

/// Decides the marks a room shows under a level. `badge` is what its unread
/// messages alone give it ([`crate::thread_rules::room_badge`]), with
/// [`notifying`]'s number as what notifies.
///
/// NL-4: the number counts what notifies: every message under `All`, and
/// mentions and keywords alone under `Mentions` and `Quiet`. A room without a
/// number shows the dot while anything is unread, but not under `Quiet`; and a
/// muted room shows nothing. The function has no precondition and never
/// panics.
pub fn level_marks(level: Level, badge: RoomBadge) -> (shown: RoomBadge)
    ensures
        shown == spec_level_marks(level, badge),
        // NL-4. The number under `All` is that of everything that notifies,
        // and under the others that of the mentions, and nothing else.
        level is All && badge.count >= badge.mentions ==> shown.count == badge.count,
        level is All && badge.count < badge.mentions ==> shown.count == badge.mentions,
        !(level is All) ==> shown.count == shown.mentions,
        !(level is Mute) ==> shown.mentions == badge.mentions,
        shown.called <==> shown.mentions > 0,
        shown.count >= shown.mentions,
        // NL-4. No number without its dot, and the dot where nothing notifies.
        shown.count > 0 ==> shown.unread,
        badge.mentions == 0 && level is Mentions ==> shown.unread == badge.unread,
        badge.mentions == 0 && badge.count == 0 && level is All ==> shown.unread == badge.unread,
        badge.mentions == 0 && level is Quiet ==> !shown.unread,
        // NL-4. A mention shows under every level but a mute.
        badge.mentions > 0 && !(level is Mute) ==> shown.unread,
        // NL-4. Muted: nothing at all.
        level is Mute ==> !shown.unread && shown.count == 0,
{
    let mentions = badge.mentions;
    match level {
        Level::Mute => RoomBadge { unread: false, count: 0, mentions: 0, called: false },
        Level::Quiet => RoomBadge {
            unread: mentions > 0,
            count: mentions,
            mentions,
            called: mentions > 0,
        },
        Level::Mentions => RoomBadge {
            unread: badge.unread || mentions > 0,
            count: mentions,
            mentions,
            called: mentions > 0,
        },
        Level::All => {
            let count = number(badge);
            RoomBadge { unread: badge.unread || count > 0, count, mentions, called: mentions > 0 }
        },
    }
}

/// The number of a badge that counts what notifies (NL-4).
fn number(badge: RoomBadge) -> (n: u64)
    ensures
        n == spec_number(badge),
{
    if badge.count >= badge.mentions {
        badge.count
    } else {
        badge.mentions
    }
}

/// Decides whether a room's number has a mention's look, over the marks that it
/// shows. `direct` is whether it is a direct chat, and `wanted` whether the
/// user wants these to look so (`appearance.colours.direct_counts`).
///
/// NL-15: where a mention is among the number, and in a direct chat with any
/// number while that is wanted; so never without a number, and nowhere in a
/// muted room. Nothing else about the marks changes. The function has no
/// precondition and never panics.
pub fn direct_marks(badge: RoomBadge, direct: bool, wanted: bool) -> (shown: RoomBadge)
    ensures
        shown == (RoomBadge { called: spec_called(badge, direct, wanted), ..badge }),
        badge.mentions > 0 ==> shown.called,
        badge.mentions == 0 && !(direct && wanted) ==> !shown.called,
        badge.mentions == 0 && badge.count == 0 ==> !shown.called,
        direct && wanted && badge.count > 0 ==> shown.called,
{
    RoomBadge { called: badge.mentions > 0 || direct && wanted && badge.count > 0, ..badge }
}

/// Decides the marks of several rooms together, for the space or the tab that
/// lists them. `rooms` has each row's room, as an interned key, and the marks
/// that room shows; a room may stand in several rows, with the same marks in
/// each.
///
/// NL-5: the number is the sum of theirs, and so are the mentions among it,
/// each room counted once, held at the largest a `u64` has; and the dot is there while one of them shows anything.
/// The function has no precondition and never panics.
pub fn total_marks(rooms: &[(u64, RoomBadge)]) -> (shown: RoomBadge)
    ensures
        shown == spec_total_marks(rooms@),
        shown.count >= shown.mentions,
        shown.unread <==> exists|i: int| 0 <= i < rooms@.len() && (#[trigger] rooms@[i]).1.unread,
        // NL-15. Its number is a mention's look where one of theirs is.
        shown.called <==> exists|i: int| 0 <= i < rooms@.len() && (#[trigger] rooms@[i]).1.called,
        // NL-5. No room's number and no room's mentions are lost.
        forall|i: int|
            0 <= i < rooms@.len() && spec_first(rooms@, i) ==> shown.count >= (
            #[trigger] rooms@[i]).1.count && shown.mentions >= rooms@[i].1.mentions,
        rooms@.len() == 0 ==> !shown.unread && shown.count == 0,
{
    let mut unread = false;
    let mut called = false;
    let mut count: u64 = 0;
    let mut mentions: u64 = 0;
    let mut i: usize = 0;
    while i < rooms.len()
        invariant
            i <= rooms@.len(),
            unread <==> exists|k: int| 0 <= k < i && (#[trigger] rooms@[k]).1.unread,
            called <==> exists|k: int| 0 <= k < i && (#[trigger] rooms@[k]).1.called,
            count == spec_held(spec_numbers(rooms@, i as nat)),
            mentions == spec_held(spec_mentions(rooms@, i as nat)),
            count >= mentions,
            forall|k: int|
                0 <= k < i && spec_first(rooms@, k) ==> count >= (#[trigger] rooms@[k]).1.count
                    && mentions >= rooms@[k].1.mentions,
        decreases rooms@.len() - i,
    {
        let (key, badge) = rooms[i];
        if badge.unread {
            unread = true;
        }
        if badge.called {
            called = true;
        }
        // Only a room with a number is looked for among the rows before it.

        let own = number(badge);
        if own > 0 && stands_first(rooms, i, key) {
            count = count.saturating_add(own);
            mentions = mentions.saturating_add(badge.mentions);
        }
        i += 1;
    }
    RoomBadge { unread, count, mentions, called }
}

/// Whether the room `key`, at place `at`, stands nowhere before it.
fn stands_first(rooms: &[(u64, RoomBadge)], at: usize, key: u64) -> (first: bool)
    requires
        at < rooms@.len(),
        key == rooms@[at as int].0,
    ensures
        first == spec_first(rooms@, at as int),
{
    let mut j: usize = 0;
    while j < at
        invariant
            j <= at < rooms@.len(),
            key == rooms@[at as int].0,
            forall|k: int| 0 <= k < j ==> (#[trigger] rooms@[k]).0 != key,
        decreases at - j,
    {
        if rooms[j].0 == key {
            return false;
        }
        j += 1;
    }
    true
}

/// What the navigator knows of a space itself, for its row (D454).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct SpaceItself {
    /// The space, as an interned key from the table the rooms' keys are from.
    pub space: u64,
    /// The marks of the messages in the space itself, as a room has them
    /// ([`crate::inbox::number::room_number`]).
    pub badge: RoomBadge,
    /// Whether its latest message, as far as Kyubi can read it, is one that
    /// somebody wrote: not a join, an invitation or a request to join.
    pub written: bool,
}

/// What a space's row in the navigator shows (D454).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct SpaceRow {
    /// Its dot and number.
    pub badge: RoomBadge,
    /// Whether the row shows the space's latest message after its name.
    pub says: bool,
}

/// Decides what the row of a space shows, or its tab, which is as a folded
/// row. `rooms` are the marks of the rooms and subspaces under the space,
/// through all its subspaces, as [`total_marks`] takes them. `previews` is
/// whether the rows show messages.
///
/// NL-8: folded, the row shows the marks of the space itself
/// and of what is under it together, as [`total_marks`] counts them;
/// unfolded, its own alone, since what is under it has rows of its own. NL-9:
/// the row shows the space's message exactly while the rows are previews, the
/// space itself shows as unread and the message is one somebody wrote; so
/// never without a mark. The function has no precondition and never panics.
pub fn space_row(
    itself: SpaceItself,
    rooms: &[(u64, RoomBadge)],
    open: bool,
    previews: bool,
) -> (row: SpaceRow)
    ensures
        open ==> row.badge == itself.badge,
        !open ==> row.badge == spec_total_marks(seq![(itself.space, itself.badge)] + rooms@),
        itself.badge.count >= itself.badge.mentions ==> row.badge.count >= row.badge.mentions,
        // NL-8. Folded, nothing under it is lost.
        !open ==> forall|i: int|
            0 <= i < rooms@.len() && (#[trigger] rooms@[i]).1.unread ==> row.badge.unread,
        // NL-8. What the space itself shows is never lost.
        row.badge.mentions >= itself.badge.mentions,
        row.badge.count >= itself.badge.count,
        itself.badge.unread ==> row.badge.unread,
        // NL-9.
        row.says == (previews && itself.written && itself.badge.unread),
        row.says ==> row.badge.unread,
{
    let own = itself.badge;
    let says = previews && itself.written && own.unread;
    if open {
        return SpaceRow { badge: own, says };
    }
    let mut all: Vec<(u64, RoomBadge)> = Vec::new();
    all.push((itself.space, own));
    let mut i: usize = 0;
    while i < rooms.len()
        invariant
            i <= rooms@.len(),
            all@ == seq![(itself.space, own)] + rooms@.subrange(0, i as int),
        decreases rooms@.len() - i,
    {
        all.push(rooms[i]);
        i += 1;
        assert(all@ =~= seq![(itself.space, own)] + rooms@.subrange(0, i as int));
    }
    assert(all@ =~= seq![(itself.space, own)] + rooms@);
    let badge = total_marks(all.as_slice());
    proof {
        assert(all@[0] == (itself.space, own));
        assert(spec_first(all@, 0));
        assert forall|k: int|
            0 <= k < rooms@.len() && (#[trigger] rooms@[k]).1.unread implies badge.unread by {
            assert(all@[k + 1] == rooms@[k]);
        }
    }
    SpaceRow { badge, says }
}

/// Decides how many of a room's unread messages notify at its level, for the
/// inbox. `messages` and `mentions` are the room's unread messages and
/// mentions, as matrix-sdk counts them without its threads, and `silent` how
/// many of the messages are known to notify at no level ([`lets_through`]):
/// a notice, or one of a sender whom a push rule mutes.
///
/// NL-6: under `All` every one but those, under `Mentions` and `Quiet` the
/// mentions, and under `Mute` none; so 0 says that nothing there notifies. The
/// function has no precondition and never panics.
pub fn notifying(level: Level, messages: u64, silent: u64, mentions: u64) -> (count: u64)
    ensures
        count == spec_notifying(level, messages, silent, mentions),
        level is All && silent == 0 && messages >= mentions ==> count == messages,
        level is All && messages >= mentions + silent ==> count + silent == messages,
        level is All ==> count <= messages || count == mentions,
        level is Mentions || level is Quiet ==> count == mentions,
        level is Mute ==> count == 0,
        // NL-6. Nothing that notifies is left out.
        count == 0 <==> level is Mute || (mentions == 0 && (messages <= silent || !(level is All))),
{
    match level {
        Level::All => {
            let count = messages.saturating_sub(silent);
            if count >= mentions {
                count
            } else {
                mentions
            }
        },
        Level::Mentions | Level::Quiet => mentions,
        Level::Mute => 0,
    }
}

/// NL-1 in values. Unset everywhere but outermost, every room that is not
/// direct has the outermost level; a space's level reaches its rooms; and one
/// room's own level changes that room alone.
pub proof fn lemma_nl1_a_room_defers_outward(direct_level: Option<Level>)
    ensures
        ({
            let room = |own: Option<Level>, outer: Level|
                spec_room_level(
                    LevelFacts {
                        own,
                        rule: None,
                        follows: true,
                        direct: false,
                        direct_level,
                        outer,
                        account_muted: false,
                        pinned: false,
                    },
                ).level;
            &&& room(None, Level::Mentions) is Mentions
            &&& room(None, Level::Mute) is Mute
            &&& room(Some(Level::All), Level::Mute) is All
            &&& room(Some(Level::Mute), Level::All) is Mute
        }),
        // A room muted with another client stays muted until kyubi sets it.
        ({
            let there = LevelFacts {
                own: None,
                rule: Some(RoomMode::Nothing),
                follows: true,
                direct: true,
                direct_level,
                outer: Level::All,
                account_muted: false,
                pinned: false,
            };
            &&& spec_room_level(there).level is Mute
            &&& spec_room_level(LevelFacts { own: Some(Level::Quiet), ..there }).level is Quiet
        }),
{
}

/// NL-1 in values, for a muted account. A direct room is silent though
/// direct rooms are at `all`, and so is a room that another client set to
/// notify of everything. A room's own level still wins. A space's louder
/// level reaches its rooms, but not a direct one, and not one that another
/// client muted. A space at `mute` mutes no direct room of an account that is
/// not muted.
pub proof fn lemma_nl1_a_muted_account_is_silent(direct: bool, rule: Option<RoomMode>)
    ensures
        ({
            let muted = LevelFacts {
                own: None,
                rule,
                follows: true,
                direct,
                direct_level: Some(Level::All),
                outer: Level::Mute,
                account_muted: true,
                pinned: false,
            };
            let in_space = LevelFacts { outer: Level::Mentions, rule: None, ..muted };
            let hushed = LevelFacts { rule: Some(RoomMode::Nothing), ..in_space };
            &&& spec_room_level(muted) == RoomLevel { level: Level::Mute, from: LevelFrom::Outer }
            &&& spec_room_level(LevelFacts { own: Some(Level::All), ..muted }).level is All
            &&& spec_room_level(LevelFacts { direct: false, ..in_space }).level is Mentions
            &&& spec_room_level(LevelFacts { direct: true, ..in_space }).level is Mute
            &&& spec_room_level(hushed).level is Mute
            &&& spec_room_level(
                LevelFacts { account_muted: false, direct: true, rule: None, ..muted },
            ).level is All
        }),
{
}

/// How loud a level is.
pub open spec fn spec_loudness(level: Level) -> int {
    match level {
        Level::Mute => 0,
        Level::Quiet => 1,
        Level::Mentions => 2,
        Level::All => 3,
    }
}

/// NL-1. Muting an account makes no room louder: with the same facts else,
/// a room of a muted account is at the level it would have, or lower.
pub proof fn lemma_nl1_muting_makes_nothing_louder(f: LevelFacts)
    ensures
        spec_loudness(spec_room_level(LevelFacts { account_muted: true, ..f }).level)
            <= spec_loudness(spec_room_level(LevelFacts { account_muted: false, ..f }).level),
{
}

/// NL-3. A lower level lets through no more than a higher one.
pub proof fn lemma_nl3_lower_levels_let_less_through(m: Matched, in_thread: bool)
    ensures
        spec_lets_through(Level::Mute, m, in_thread) ==> spec_lets_through(
            Level::Quiet,
            m,
            in_thread,
        ),
        spec_lets_through(Level::Quiet, m, in_thread) == spec_lets_through(
            Level::Mentions,
            m,
            in_thread,
        ),
        spec_lets_through(Level::Mentions, m, in_thread) ==> spec_lets_through(
            Level::All,
            m,
            in_thread,
        ),
{
}

/// NL-4 in values. A room with five unread messages of which one mentions the
/// user, and one with five that mention nobody: 5 in both under `All`, where
/// each of them notifies.
pub proof fn lemma_nl4_the_marks_in_values()
    ensures
        ({
            let one = RoomBadge { unread: true, count: 5, mentions: 1, called: true };
            let none = RoomBadge { unread: true, count: 5, mentions: 0, called: false };
            let number = RoomBadge { unread: true, count: 1, mentions: 1, called: true };
            let counted = RoomBadge { unread: false, count: 5, mentions: 0, called: false };
            let dot = RoomBadge { unread: true, count: 0, mentions: 0, called: false };
            let nothing = RoomBadge { unread: false, count: 0, mentions: 0, called: false };
            &&& spec_level_marks(Level::All, one) == one
            &&& spec_level_marks(Level::All, none) == none
            &&& spec_level_marks(Level::All, counted) == none
            &&& spec_level_marks(Level::All, dot) == dot
            &&& spec_level_marks(Level::Mentions, one) == number
            &&& spec_level_marks(Level::Mentions, none) == dot
            &&& spec_level_marks(Level::Quiet, one) == number
            &&& spec_level_marks(Level::Quiet, none) == nothing
            &&& spec_level_marks(Level::Mute, one) == nothing
            &&& spec_level_marks(Level::All, nothing) == nothing
            &&& spec_level_marks(Level::Mentions, nothing) == nothing
        }),
{
}

/// NL-2, NL-3 in values. A mention, a keyword and a rule of the user's own
/// pass at `mentions`; an ordinary message does not.
pub proof fn lemma_nl3_what_mentions_lets_through(named: bool)
    ensures
        ({
            let by = |kind: RuleKind, predefined: bool|
                spec_lets_through(
                    Level::Mentions,
                    spec_matched(
                        Some(
                            RuleFacts {
                                kind,
                                known: KnownRule::Other,
                                names_the_room: named,
                                notifies: true,
                            },
                        ),
                        predefined,
                    ),
                    false,
                );
            &&& by(RuleKind::Override, true)
            &&& by(RuleKind::Content, false)
            &&& by(RuleKind::Sender, false)
            &&& by(RuleKind::Underride, false)
            &&& !by(RuleKind::Underride, true)
            &&& !by(RuleKind::PostContent, true)
        }),
{
}

/// NL-5 in values. Three rooms, one with four messages of which two are
/// mentions, one with a dot and one with a mention: the space shows 5, of which
/// 3 are mentions, also where the first stands under two of its subspaces;
/// two of which one has a dot alone show a dot; and the order of two rooms
/// does not matter.
pub proof fn lemma_nl5_a_space_in_values(a: RoomBadge, b: RoomBadge)
    ensures
        ({
            let marks = |count: u64, mentions: u64, unread: bool|
                RoomBadge { unread, count, mentions, called: mentions > 0 };
            let two = (1u64, marks(4, 2, true));
            let dot = (2u64, marks(0, 0, true));
            let one = (3u64, marks(1, 1, true));
            let none = (4u64, marks(0, 0, false));
            &&& spec_total_marks(seq![two, dot, one]) == marks(5, 3, true)
            &&& spec_total_marks(seq![two, one, two]) == marks(5, 3, true)
            &&& spec_total_marks(seq![dot, none]) == marks(0, 0, true)
            &&& spec_total_marks(seq![none]) == marks(0, 0, false)
        }),
        spec_total_marks(seq![(1u64, a), (2u64, b)]) == spec_total_marks(
            seq![(2u64, b), (1u64, a)],
        ),
{
    reveal_with_fuel(spec_mentions, 4);
    reveal_with_fuel(spec_numbers, 4);
    let two = (1u64, RoomBadge { unread: true, count: 4, mentions: 2, called: true });
    let dot = (2u64, RoomBadge { unread: true, count: 0, mentions: 0, called: false });
    let one = (3u64, RoomBadge { unread: true, count: 1, mentions: 1, called: true });
    let none = (4u64, RoomBadge { unread: false, count: 0, mentions: 0, called: false });
    assert(seq![two, dot, one][0].1.unread);
    let again = seq![two, one, two];
    assert(again[0].1.unread);
    assert(again[0].0 == again[2].0);
    assert(seq![dot, none][0].1.unread);
    let ab = seq![(1u64, a), (2u64, b)];
    let ba = seq![(2u64, b), (1u64, a)];
    assert(ab[0] == ba[1] && ab[1] == ba[0]);
}

/// NL-15 in values. Two messages in a direct chat and five of which none is a
/// mention in another room: the first number has a mention's look, the second
/// has not, and that of both together has.
pub proof fn lemma_nl15_a_direct_chat_in_values()
    ensures
        ({
            let marks = |count: u64, called: bool|
                RoomBadge { unread: true, count, mentions: 0, called };
            let (two, five) = (marks(2, true), marks(5, false));
            &&& spec_called(marks(2, false), true, true)
            &&& !spec_called(marks(2, false), true, false)
            &&& !spec_called(five, false, true)
            &&& spec_total_marks(seq![(1u64, two), (2u64, five)]) == marks(7, true)
            &&& spec_total_marks(seq![(2u64, five)]) == five
        }),
{
    reveal_with_fuel(spec_mentions, 3);
    reveal_with_fuel(spec_numbers, 3);
    let two = (1u64, RoomBadge { unread: true, count: 2, mentions: 0, called: true });
    let five = (2u64, RoomBadge { unread: true, count: 5, mentions: 0, called: false });
    let both = seq![two, five];
    assert(both[0].1.unread && both[0].1.called);
    assert(seq![five][0].1.unread);
}

/// NL-8 in values, for a folded space. Something unread of its own and two
/// rooms under it, one with a dot and one with two mentions, show a dot and 2.
/// The mentions of a space that stands under itself are counted once, by its
/// own marks. With nothing of its own it shows what is under it, and with
/// nothing there either, nothing.
pub proof fn lemma_nl8_a_folded_space_in_values()
    ensures
        ({
            let marks = |mentions: u64, unread: bool|
                RoomBadge { unread, count: mentions, mentions, called: mentions > 0 };
            let own = marks(0, true);
            let named = marks(1, true);
            let dot = (2u64, marks(0, true));
            let two = (3u64, marks(2, true));
            let itself = (1u64, marks(1, true));
            let quiet = marks(0, false);
            &&& spec_total_marks(seq![(1u64, own)] + seq![dot, two]) == marks(2, true)
            &&& spec_total_marks(seq![(1u64, named)] + seq![itself, two]) == marks(3, true)
            &&& spec_total_marks(seq![(1u64, quiet)] + seq![dot]) == marks(0, true)
            &&& spec_total_marks(seq![(1u64, quiet)] + Seq::<(u64, RoomBadge)>::empty()) == quiet
        }),
{
    reveal_with_fuel(spec_mentions, 4);
    reveal_with_fuel(spec_numbers, 4);
    let own = (1u64, RoomBadge { unread: true, count: 0, mentions: 0, called: false });
    let named = (1u64, RoomBadge { unread: true, count: 1, mentions: 1, called: true });
    let quiet = (1u64, RoomBadge { unread: false, count: 0, mentions: 0, called: false });
    let dot = (2u64, RoomBadge { unread: true, count: 0, mentions: 0, called: false });
    let two = (3u64, RoomBadge { unread: true, count: 2, mentions: 2, called: true });
    let a = seq![own] + seq![dot, two];
    assert(a =~= seq![own, dot, two]);
    assert(a[0].1.unread);
    let b = seq![named] + seq![named, two];
    assert(b =~= seq![named, named, two]);
    assert(b[0].1.unread && b[0].0 == b[1].0);
    let c = seq![quiet] + seq![dot];
    assert(c =~= seq![quiet, dot]);
    assert(c[1].1.unread);
    let d = seq![quiet] + Seq::<(u64, RoomBadge)>::empty();
    assert(d =~= seq![quiet]);
}

/// NL-6 in values. Of seven unread messages of which one mentions the user,
/// seven notify at `all`, and five where two are notices; one does at `mentions`
/// and `quiet`, and none at `mute`. Where all of them are notices none does.
pub proof fn lemma_nl6_what_notifies()
    ensures
        spec_notifying(Level::All, 7, 0, 1) == 7,
        spec_notifying(Level::All, 7, 2, 1) == 5,
        spec_notifying(Level::All, 7, 7, 0) == 0,
        spec_notifying(Level::All, 7, 9, 1) == 1,
        spec_notifying(Level::Mentions, 7, 0, 1) == 1,
        spec_notifying(Level::Quiet, 7, 2, 1) == 1,
        spec_notifying(Level::Mute, 7, 0, 1) == 0,
{
}

} // verus!
