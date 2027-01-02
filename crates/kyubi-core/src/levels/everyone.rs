// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! What a message that addresses everyone in its room counts as (D506): as a
//! mention, or as an ordinary message that the room's level decides about
//! like any other.
//!
//! Component 117 of [verification.md](../../../../docs/verification.md),
//! properties NL-10 and NL-11; the levels themselves are [`super`].
//!
//! - [`weigh`]: which answer of the push rules counts for a message, and
//!   whether it reaches the user as one of everyone alone;
//! - [`counted_for_everyone`] and [`own_mentions`]: how many of a room's mentions count as such.
use super::Matched;
#[cfg(verus_only)]
use super::{Level, spec_lets_through};
use vstd::prelude::*;

verus! {

/// What a message to everyone in a room (`@room`) counts as:
/// `notifications.messages.room_mentions`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RoomMentions {
    /// A mention, as the push rules have it.
    Mention,
    /// An ordinary message.
    Ordinary,
}

/// What the account's push rules make of a message.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Verdict {
    /// What it is by the rule that matches it ([`super::matched`]).
    pub matched: Matched,
    /// Whether that rule highlights it, which is what matrix-sdk counts as a
    /// mention.
    pub highlight: bool,
}

/// Which answer of the push rules counts for a message.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Weight {
    /// The answer that counts.
    pub verdict: Verdict,
    /// Whether it is the one given without the rules for `@room`.
    pub without: bool,
    /// Whether the message is to everyone in the room, and nothing else in
    /// it is a mention of the user or a keyword.
    pub everyone: bool,
}

/// NL-10. Whether an answer makes a message more than an ordinary one.
pub closed spec fn spec_stands_out(v: Verdict) -> bool {
    v.matched is Loud || v.highlight
}

/// NL-10. Which answer counts: the one of all rules, unless a rule for `@room`
/// gave it and `@room` is an ordinary message.
pub closed spec fn spec_weigh(
    setting: RoomMentions,
    to_everyone: bool,
    all: Verdict,
    without: Verdict,
) -> Weight {
    let other = to_everyone && setting is Ordinary;
    Weight {
        verdict: if other {
            without
        } else {
            all
        },
        without: other,
        everyone: to_everyone && !spec_stands_out(without),
    }
}

/// NL-11. Whether a message is in matrix-sdk's count for `@room` alone.
pub closed spec fn spec_counted_for_everyone(
    counted: bool,
    to_everyone: bool,
    without: Verdict,
) -> bool {
    counted && to_everyone && !without.highlight
}

/// NL-11. How many of a room's mentions count as such.
pub closed spec fn spec_own_mentions(setting: RoomMentions, mentions: u64, everyone: u64) -> u64 {
    match setting {
        RoomMentions::Mention => mentions,
        RoomMentions::Ordinary => if mentions >= everyone {
            (mentions - everyone) as u64
        } else {
            0
        },
    }
}

/// Decides which answer of the push rules counts for a message. `all` is what
/// they make of it, `to_everyone` whether the rule that matched is one for
/// `@room`, and `without` what they make of it when asked without those
/// rules; where `to_everyone` is `false`, `without` is not looked at.
///
/// NL-10: a message that no rule for `@room` matched is as the rules say, and
/// so is every message while `@room` counts as a mention. Where it counts as
/// an ordinary message, a message to everyone is exactly what it would be
/// without `@room`; so one that holds a keyword as well still stands out. The
/// function has no precondition and never panics.
pub fn weigh(setting: RoomMentions, to_everyone: bool, all: Verdict, without: Verdict) -> (w:
    Weight)
    ensures
        w == spec_weigh(setting, to_everyone, all, without),
        // NL-10. Nothing changes for any other message, nor while `@room` is a
        // mention.
        !to_everyone || setting is Mention ==> w.verdict == all,
        // NL-10. Else the rules for `@room` have no say.
        to_everyone && setting is Ordinary ==> w.verdict == without,
        w.without <==> to_everyone && setting is Ordinary,
        // NL-10. To everyone alone: the rules without `@room` make no more of
        // it than of an ordinary message.
        w.everyone <==> to_everyone && !(without.matched is Loud) && !without.highlight,
{
    let other = to_everyone && matches!(setting, RoomMentions::Ordinary);
    let stands_out = matches!(without.matched, Matched::Loud) || without.highlight;
    Weight {
        verdict: if other {
            without
        } else {
            all
        },
        without: other,
        everyone: to_everyone && !stands_out,
    }
}

/// Decides whether a message is one of those matrix-sdk counts as a mention
/// for `@room` alone. `counted` says that it is in that count: the push
/// actions the SDK stored with it highlight it. `to_everyone` and `without`
/// are as [`weigh`] takes them.
///
/// NL-11: it is unless it would be in the count without `@room` too. A message
/// the SDK did not count is never one, whatever the rules say of it now. The
/// function has no precondition and never panics.
pub fn counted_for_everyone(counted: bool, to_everyone: bool, without: Verdict) -> (alone: bool)
    ensures
        alone == spec_counted_for_everyone(counted, to_everyone, without),
        alone <==> counted && to_everyone && !without.highlight,
{
    counted && to_everyone && !without.highlight
}

/// Decides how many mentions of a room count as such, for its number, its
/// space's, the inbox and the taskbar. `mentions` is matrix-sdk's count and
/// `everyone` how many of those it counts for `@room` alone
/// ([`counted_for_everyone`]).
///
/// NL-11: all of them while `@room` counts as a mention, and those that are
/// not for `@room` alone where it does not. The two counts are read one after
/// the other, so `everyone` may be the larger for a moment: 0 then. The
/// function has no precondition and never panics.
pub fn own_mentions(setting: RoomMentions, mentions: u64, everyone: u64) -> (own: u64)
    ensures
        own == spec_own_mentions(setting, mentions, everyone),
        setting is Mention ==> own == mentions,
        setting is Ordinary && everyone <= mentions ==> own + everyone == mentions,
        setting is Ordinary && everyone >= mentions ==> own == 0,
{
    match setting {
        RoomMentions::Mention => mentions,
        RoomMentions::Ordinary => mentions.saturating_sub(everyone),
    }
}

/// NL-10 in values: a message with `@room` alone, one with a keyword as well,
/// one from someone the user has a rule for that notifies without a
/// highlight, and an edit with `@room`, as the default rules have them.
pub proof fn lemma_nl10_a_message_to_everyone_in_values()
    ensures
        ({
            let loud = Verdict { matched: Matched::Loud, highlight: true };
            let plain = Verdict { matched: Matched::Loud, highlight: false };
            let ordinary = Verdict { matched: Matched::Ordinary, highlight: false };
            let left_out = Verdict { matched: Matched::Nothing, highlight: false };
            let passes = |setting: RoomMentions, without: Verdict, level: Level|
                spec_lets_through(
                    level,
                    spec_weigh(setting, true, loud, without).verdict.matched,
                    false,
                );
            let marked = |setting: RoomMentions, without: Verdict|
                spec_weigh(setting, true, loud, without).verdict.highlight;
            // As a mention it notifies at every level but a mute.
            &&& passes(RoomMentions::Mention, ordinary, Level::Mentions)
            &&& passes(RoomMentions::Mention, ordinary, Level::Quiet)
            &&& !passes(RoomMentions::Mention, ordinary, Level::Mute)
            &&& marked(
                RoomMentions::Mention,
                ordinary,
            )
            // As an ordinary message it notifies where every one does.
            &&& passes(RoomMentions::Ordinary, ordinary, Level::All)
            &&& !passes(RoomMentions::Ordinary, ordinary, Level::Mentions)
            &&& !passes(RoomMentions::Ordinary, ordinary, Level::Quiet)
            &&& !marked(
                RoomMentions::Ordinary,
                ordinary,
            )
            // With a keyword it stays a mention.
            &&& passes(RoomMentions::Ordinary, loud, Level::Mentions)
            &&& passes(RoomMentions::Ordinary, loud, Level::Quiet)
            &&& marked(
                RoomMentions::Ordinary,
                loud,
            )
            // One whose sender has a rule notifies, and is no mention.
            &&& passes(RoomMentions::Ordinary, plain, Level::Quiet)
            &&& !marked(
                RoomMentions::Ordinary,
                plain,
            )
            // An edit is left out even where every message notifies.
            &&& passes(RoomMentions::Mention, left_out, Level::All)
            &&& !passes(RoomMentions::Ordinary, left_out, Level::All)
        }),
{
}

/// NL-11 in values. Two messages name the user, and three with `@room` came
/// while another client had its rule silent, so that matrix-sdk counted none
/// of them: the number stays 2. Had it counted them, 5 would become 2.
pub proof fn lemma_nl11_only_what_was_counted_is_taken_off()
    ensures
        ({
            let ordinary = Verdict { matched: Matched::Ordinary, highlight: false };
            let three = |counted: bool|
                if spec_counted_for_everyone(counted, true, ordinary) {
                    3u64
                } else {
                    0u64
                };
            &&& spec_own_mentions(RoomMentions::Ordinary, 2, three(false)) == 2
            &&& spec_own_mentions(RoomMentions::Ordinary, 5, three(true)) == 2
            &&& spec_own_mentions(RoomMentions::Mention, 5, three(true)) == 5
        }),
{
}

/// A message as it is counted: whether a rule for `@room` matched, the
/// answer of all rules, and the one without those.
pub type Asked = (bool, Verdict, Verdict);

/// NL-11. How many of the messages highlight, by the answer of all rules.
pub open spec fn spec_highlights(asked: Seq<Asked>) -> nat {
    asked.filter(|a: Asked| a.1.highlight).len()
}

/// NL-11. How many of those are counted for `@room` alone.
pub open spec fn spec_to_everyone(asked: Seq<Asked>) -> nat {
    asked.filter(|a: Asked| spec_counted_for_everyone(a.1.highlight, a.0, a.2)).len()
}

/// NL-11. How many messages highlight by the answer that counts.
pub open spec fn spec_standing(setting: RoomMentions, asked: Seq<Asked>) -> nat {
    asked.filter(|a: Asked| spec_weigh(setting, a.0, a.1, a.2).verdict.highlight).len()
}

/// NL-11. The number is that of the messages which [`weigh`] says highlight,
/// under either setting, where matrix-sdk counted by the same rules and those
/// for `@room` hide no other highlight: one that would highlight without
/// them does so with them.
pub proof fn lemma_nl11_the_number_is_of_the_messages(setting: RoomMentions, asked: Seq<Asked>)
    requires
        asked.len() <= u64::MAX,
        forall|i: int|
            0 <= i < asked.len() && (#[trigger] asked[i]).0 && asked[i].2.highlight
                ==> asked[i].1.highlight,
    ensures
        spec_to_everyone(asked) <= spec_highlights(asked) <= u64::MAX,
        spec_own_mentions(setting, spec_highlights(asked) as u64, spec_to_everyone(asked) as u64)
            == spec_standing(setting, asked),
    decreases asked.len(),
{
    reveal(Seq::filter);
    if asked.len() > 0 {
        let before = asked.drop_last();
        assert forall|i: int|
            0 <= i < before.len() && (#[trigger] before[i]).0
                && before[i].2.highlight implies before[i].1.highlight by {
            assert(before[i] == asked[i]);
        }
        assert(asked.last() == asked[asked.len() - 1]);
        lemma_nl11_the_number_is_of_the_messages(setting, before);
        lemma_nl11_within(before);
    }
    lemma_nl11_within(asked);
}

/// The messages that highlight are no more than there are.
proof fn lemma_nl11_within(asked: Seq<Asked>)
    ensures
        spec_highlights(asked) <= asked.len(),
    decreases asked.len(),
{
    reveal(Seq::filter);
    if asked.len() > 0 {
        lemma_nl11_within(asked.drop_last());
    }
}

} // verus!
