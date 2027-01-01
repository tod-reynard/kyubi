// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Bans from rooms the account was never in (component 110 of
//! [verification.md](../../../../docs/verification.md), IB-30 and IB-31; D439).
//!
//! A bot may ban a user from hundreds of rooms that they never heard of. Such a
//! ban asks for nothing: it stands in a list of its own, under one folded line
//! at the end of the Notifications tab. The shell keeps two lists an account,
//! that of [`removal`](super::removal), whose entries count as mentions, and
//! that of the quiet bans. The core decides:
//!
//! - which of the two a change of the account's own membership goes to, what
//!   both hold after it, and whether a desktop notification goes with it
//!   ([`hear`]);
//! - which of the quiet bans the folded line covers, in which order
//!   ([`bans_listed`]).
//!
//! Every change goes through [`hear`], which asks
//! [`step`]; that the user has seen an entry of either
//! list is [`seen`](super::removal::seen)'s to say.
#![expect(
    clippy::semicolon_if_nothing_returned,
    reason = "a `proof` block that ends a unit function or branch is an expression to clippy, and verusfmt puts the semicolon clippy asks for on a line of its own"
)]
use super::removal::{Hand, Heard, Removal, has, others, put_out, step};
#[cfg(verus_only)]
use super::removal::{
    How, lemma_ib27_a_change_is_told_once, lemma_told_in_full, spec_cut, spec_entry, spec_has,
    spec_lifted, spec_lifts, spec_one_a_room, spec_put_out, spec_rejoins, spec_seen, spec_stepped,
    spec_told, spec_voids, spec_without,
};
use super::sorting::{Key, sorted};
#[cfg(verus_only)]
use super::sorting::{spec_as_given, spec_ascending, spec_key_before};
use super::{Filter, Tab, View};
use crate::room_list::Membership;
use vstd::prelude::*;
// The inbox's own `View` hides the trait's name, by which `@` is read.
#[cfg(verus_only)]
use vstd::view::View as _;

verus! {

/// IB-30. Whether a list has an entry of the room.
pub closed spec fn spec_holds(list: Seq<Removal>, room: u64) -> bool {
    exists|i: int| 0 <= i < list.len() && (#[trigger] list[i]).room == room
}

/// IB-30. Whether a change is a quiet ban: somebody else, or nobody knows who,
/// banned the account, `told` does not have this very ban, and the client did
/// not know the room, or knows it as left and that comes of a quiet ban which
/// was lifted: `quiet` has the room still, or the account was `freed` of a ban
/// and `told` has nothing of the room.
pub closed spec fn spec_is_quiet(
    told: Seq<Removal>,
    quiet: Seq<Removal>,
    heard: Heard,
    freed: bool,
) -> bool {
    &&& heard.now is Banned
    &&& heard.by is Other || heard.by is Unknown
    &&& !spec_has(told, heard.room, heard.event)
    &&& match heard.before {
        None => true,
        Some(Membership::Left) => spec_holds(quiet, heard.room) || freed && !spec_holds(
            told,
            heard.room,
        ),
        _ => false,
    }
}

/// IB-30. A quiet ban as [`step`] is to read it for the quiet list: as one of a
/// room the account had left, and not recent.
pub closed spec fn spec_as_left(heard: Heard) -> Heard {
    Heard { before: Some(Membership::Left), recent: false, ..heard }
}

/// IB-30. Whether a change that is no quiet ban takes the room out of the quiet
/// list: it puts the account out in the way that is told, or the account has to
/// do with the room now.
pub closed spec fn spec_leaves_quiet(heard: Heard) -> bool {
    ||| spec_put_out(heard) is Some
    ||| heard.now is Joined
    ||| heard.now is Invited
    ||| heard.now is Knocked
}

/// IB-30. The list of what is told, after a change.
pub closed spec fn spec_told_then(
    told: Seq<Removal>,
    quiet: Seq<Removal>,
    heard: Heard,
    freed: bool,
) -> Seq<Removal> {
    if spec_is_quiet(told, quiet, heard, freed) {
        spec_without(told, heard.room)
    } else {
        spec_stepped(told, heard)
    }
}

/// IB-30. The list of the quiet bans, after a change.
pub closed spec fn spec_quiet_then(
    told: Seq<Removal>,
    quiet: Seq<Removal>,
    heard: Heard,
    freed: bool,
) -> Seq<Removal> {
    if spec_is_quiet(told, quiet, heard, freed) {
        spec_stepped(quiet, spec_as_left(heard))
    } else if spec_leaves_quiet(heard) {
        spec_without(quiet, heard.room)
    } else {
        spec_stepped(quiet, heard)
    }
}

/// IB-30. Whether a desktop notification is asked for.
pub closed spec fn spec_heard_notifies(
    told: Seq<Removal>,
    quiet: Seq<Removal>,
    heard: Heard,
    freed: bool,
) -> bool {
    !spec_is_quiet(told, quiet, heard, freed) && spec_told(told, heard) && heard.recent
}

/// IB-30, in literal terms, for the clauses of [`hear`]: no room has an entry in
/// both lists.
pub closed spec fn spec_apart(told: Seq<Removal>, quiet: Seq<Removal>) -> bool {
    forall|i: int, j: int|
        0 <= i < told.len() && 0 <= j < quiet.len() ==> (#[trigger] told[i]).room != (
        #[trigger] quiet[j]).room
}

/// IB-30, in literal terms, for the clauses of [`hear`]: every entry is a ban.
pub closed spec fn spec_all_bans(list: Seq<Removal>) -> bool {
    forall|i: int| 0 <= i < list.len() ==> (#[trigger] list[i]).how is Banned
}

/// IB-31. Whether the folded line covers a ban: it stands on the Notifications
/// tab under `All` alone, and leaves out those of a muted account, and those
/// the user has seen unless "Show read" is on.
pub closed spec fn spec_covers(ban: OtherBan, view: View) -> bool {
    &&& view.tab is Notifications
    &&& view.filter is All
    &&& !ban.muted
    &&& ban.seen ==> view.show_read
}

/// IB-31. Whether the ban at place `a` stands before that at place `b`: it is
/// the later one, or of the same time and given first.
pub closed spec fn spec_ban_before(bans: Seq<OtherBan>, a: int, b: int) -> bool {
    ||| bans[a].at > bans[b].at
    ||| bans[a].at == bans[b].at && a < b
}

/// IB-31. Whether `places` are the places of the bans that the line covers, all
/// of them, each once and in order. [`lemma_ib31_one_answer`]: no other list is.
pub closed spec fn spec_bans_listed(bans: Seq<OtherBan>, view: View, places: Seq<usize>) -> bool {
    &&& forall|k: int|
        0 <= k < places.len() ==> (#[trigger] places[k]) < bans.len() && spec_covers(
            bans[places[k] as int],
            view,
        )
    &&& forall|p: int|
        0 <= p < bans.len() && spec_covers(#[trigger] bans[p], view) ==> places.contains(p as usize)
    &&& forall|j: int, k: int|
        0 <= j < k < places.len() ==> spec_ban_before(
            bans,
            #[trigger] places[j] as int,
            #[trigger] places[k] as int,
        )
}

/// What an account's two lists are after a change of its own membership.
#[derive(Clone, PartialEq, Eq)]
pub struct Sorted {
    /// The entries that count as mentions, the one told last first.
    pub told: Vec<Removal>,
    /// The quiet bans, the one heard last first.
    pub quiet: Vec<Removal>,
    /// Whether a desktop notification is asked for. A quiet ban never asks for
    /// one.
    pub notifies: bool,
}

/// A quiet ban, as the inbox's folded line needs it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct OtherBan {
    /// When it was sent, in milliseconds.
    pub at: u64,
    /// Whether the user has seen it.
    pub seen: bool,
    /// Whether its account is muted now, for a while or by its level.
    pub muted: bool,
}

/// Whether a list has an entry of the room.
fn holds(list: &[Removal], room: u64) -> (answer: bool)
    ensures
        answer == spec_holds(list@, room),
{
    let mut at: usize = 0;
    while at < list.len()
        invariant
            at <= list@.len(),
            forall|i: int| 0 <= i < at ==> (#[trigger] list@[i]).room != room,
        decreases list@.len() - at,
    {
        if list[at].room == room {
            return true;
        }
        at += 1;
    }
    false
}

/// The list without the room's entries.
fn without(list: &[Removal], room: u64) -> (rest: Vec<Removal>)
    ensures
        rest@ == spec_without(list@, room),
{
    let mut rest: Vec<Removal> = Vec::new();
    others(list, room, &mut rest);
    rest
}

/// Whether a change is a quiet ban.
fn is_quiet(told: &[Removal], quiet: &[Removal], heard: &Heard, freed: bool) -> (answer: bool)
    ensures
        answer == spec_is_quiet(told@, quiet@, *heard, freed),
{
    if !matches!(heard.now, Membership::Banned) || matches!(heard.by, Hand::Own | Hand::Profile) {
        return false;
    }
    if has(told, heard.room, heard.event) {
        return false;
    }
    match heard.before {
        None => true,
        Some(Membership::Left) => holds(quiet, heard.room) || freed && !holds(told, heard.room),
        _ => false,
    }
}

/// What an account's two lists are once its membership of a room has changed:
/// `told`, whose entries count as mentions, and `quiet`, the bans from rooms it
/// was never in. `freed` says that the account was out of the room, before the
/// change, only since a ban of it was lifted. It has a say only where the client
/// knew the room as left.
///
/// - IB-30: a ban by somebody else, or by nobody knows whom, is quiet where the
///   client did not know the room; and where it knows it as left and `quiet` has
///   it, its ban having been lifted, or the account was `freed` and `told` has
///   nothing of the room, as when a full list lost the quiet entry. It goes
///   first in `quiet`, not seen and not lifted, in place of what that had of the
///   room, and of a full list the entry goes that IB-27 names. `told` loses the
///   room's entry and no other, and nothing notifies. A ban that `told` has
///   already is none, and one that `quiet` has already changes nothing there.
/// - IB-30: every other change does to `told` what [`step`] says, and notifies
///   where that does. It takes the room out of `quiet` where it puts the
///   account out as IB-26 has it, where the account joined, was invited or
///   asked to join, and where IB-27 takes an entry out for the user's own
///   doing. A quiet ban that is lifted is marked so.
/// - IB-13: the function has no precondition and never panics.
pub fn hear(told: Vec<Removal>, quiet: Vec<Removal>, heard: Heard, freed: bool) -> (answer: Sorted)
    ensures
        answer.told@ == spec_told_then(told@, quiet@, heard, freed),
        answer.quiet@ == spec_quiet_then(told@, quiet@, heard, freed),
        answer.notifies == spec_heard_notifies(told@, quiet@, heard, freed),
        // IB-30, which change is a quiet ban, in one sentence.
        spec_is_quiet(told@, quiet@, heard, freed) <==> heard.now is Banned && !(heard.by is Own)
            && !(heard.by is Profile) && (forall|i: int|
            0 <= i < told@.len() && (#[trigger] told@[i]).room == heard.room ==> told@[i].event
                != heard.event) && (heard.before is None || heard.before == Some(Membership::Left)
            && ((exists|i: int| 0 <= i < quiet@.len() && (#[trigger] quiet@[i]).room == heard.room)
            || freed && forall|i: int|
            0 <= i < told@.len() ==> (#[trigger] told@[i]).room != heard.room)),
        // A ban from a room that was left and that neither list has. Where it was
        // left only since a ban was lifted, a full list having lost the quiet
        // entry, nothing changes in `told`, nobody is notified, and the ban
        // stands first in `quiet`. Where it was left otherwise, it is told.
        heard.now is Banned && (heard.by is Other || heard.by is Unknown) && heard.before == Some(
            Membership::Left,
        ) && (forall|i: int| 0 <= i < told@.len() ==> (#[trigger] told@[i]).room != heard.room) && (
        forall|i: int| 0 <= i < quiet@.len() ==> (#[trigger] quiet@[i]).room != heard.room)
            ==> if freed {
            answer.told@ == told@ && !answer.notifies && answer.quiet@.len() >= 1
                && answer.quiet@[0].room == heard.room && answer.quiet@[0].event == heard.event
        } else {
            answer.quiet@ == quiet@ && answer.notifies == heard.recent && answer.told@.len() >= 1
                && answer.told@[0].room == heard.room && answer.told@[0].event == heard.event
        },
        // It takes the room's entry out of `told`, and nothing else.
        spec_is_quiet(told@, quiet@, heard, freed) ==> !answer.notifies && answer.told@
            == told@.filter(|entry: Removal| entry.room != heard.room),
        // Where `quiet` has it, nothing changes there.
        spec_is_quiet(told@, quiet@, heard, freed) && (exists|i: int|
            0 <= i < quiet@.len() && (#[trigger] quiet@[i]).room == heard.room && quiet@[i].event
                == heard.event) ==> answer.quiet@ == quiet@,
        // Else it stands there first and is new, before entries of other rooms
        // that were there, of which none is missing but from a full list: an
        // unseen one only where none that is seen stays.
        spec_is_quiet(told@, quiet@, heard, freed) && (forall|i: int|
            0 <= i < quiet@.len() && (#[trigger] quiet@[i]).room == heard.room ==> quiet@[i].event
                != heard.event) ==> {
            &&& 1 <= answer.quiet@.len() <= 100
            &&& answer.quiet@[0] == Removal {
                room: heard.room,
                event: heard.event,
                at: heard.at,
                how: How::Banned,
                seen: false,
                lifted: false,
            }
            &&& forall|k: int|
                1 <= k < answer.quiet@.len() ==> (#[trigger] answer.quiet@[k]).room != heard.room
                    && quiet@.contains(answer.quiet@[k])
            &&& spec_one_a_room(quiet@) ==> forall|i: int|
                0 <= i < quiet@.len() && (#[trigger] quiet@[i]).room != heard.room
                    && !answer.quiet@.contains(quiet@[i]) ==> answer.quiet@.len() == 100 && (
                quiet@[i].seen || forall|k: int|
                    0 <= k < 100 ==> !(#[trigger] answer.quiet@[k]).seen)
        },
        // A notification is asked for only of a recent change that `told` does
        // not have, by nobody of the profile: a removal from a room the account
        // was in, or a ban from one that it had to do with.
        answer.notifies <==> heard.recent && !(heard.by is Own) && !(heard.by is Profile) && (
        forall|i: int|
            0 <= i < told@.len() && (#[trigger] told@[i]).room == heard.room ==> told@[i].event
                != heard.event) && (heard.now is Left && heard.before == Some(Membership::Joined)
            || heard.now is Banned && (heard.before == Some(Membership::Joined) || heard.before
            == Some(Membership::Invited) || heard.before == Some(Membership::Knocked)
            || heard.before == Some(Membership::Left) && (forall|i: int|
            0 <= i < quiet@.len() ==> (#[trigger] quiet@[i]).room != heard.room) && (!freed
            || exists|i: int| 0 <= i < told@.len() && (#[trigger] told@[i]).room == heard.room))),
        // Such a change stands first in `told`, recent or not.
        !spec_is_quiet(told@, quiet@, heard, freed) && spec_told(told@, heard)
            ==> answer.told@.len() >= 1 && answer.told@[0].room == heard.room
            && answer.told@[0].event == heard.event && answer.told@[0].at == heard.at
            && !answer.told@[0].seen && !answer.told@[0].lifted && (answer.told@[0].how is Banned
            <==> heard.now is Banned),
        // What takes the room out of `quiet`: anybody but the profile who puts
        // the account out of a room that it had to do with; an invitation, a
        // request and the way in; and the user's own doing.
        !spec_is_quiet(told@, quiet@, heard, freed) && (heard.now is Joined || heard.now is Invited
            || heard.now is Knocked || heard.now is Left && heard.before == Some(Membership::Joined)
            || heard.now is Banned && heard.before is Some && heard.before != Some(
            Membership::Banned,
        ) || (heard.by is Own || heard.by is Profile) && (heard.now is Banned || heard.before
            != Some(Membership::Banned))) ==> answer.quiet@ == quiet@.filter(
            |entry: Removal| entry.room != heard.room,
        ),
        // Any other change adds and takes out nothing there: the end of a ban
        // sets `lifted` of the room's entry, and nothing else is set.
        !spec_is_quiet(told@, quiet@, heard, freed) && !(heard.now is Joined || heard.now is Invited
            || heard.now is Knocked || heard.now is Left && heard.before == Some(Membership::Joined)
            || heard.now is Banned && heard.before is Some && heard.before != Some(
            Membership::Banned,
        ) || (heard.by is Own || heard.by is Profile) && (heard.now is Banned || heard.before
            != Some(Membership::Banned))) ==> answer.quiet@.len() == quiet@.len() && forall|i: int|
            0 <= i < quiet@.len() ==> #[trigger] answer.quiet@[i] == (Removal {
                lifted: quiet@[i].lifted || heard.before == Some(Membership::Banned)
                    && heard.now is Left && quiet@[i].room == heard.room && quiet@[i].how is Banned,
                ..quiet@[i]
            }),
        // What holds of two lists that the core made stays so: one entry a room
        // in each, no room in both, at most a hundred, and `quiet` all bans.
        spec_one_a_room(told@) ==> spec_one_a_room(answer.told@),
        spec_one_a_room(quiet@) ==> spec_one_a_room(answer.quiet@),
        spec_apart(told@, quiet@) ==> spec_apart(answer.told@, answer.quiet@),
        told@.len() <= 100 ==> answer.told@.len() <= 100,
        quiet@.len() <= 100 ==> answer.quiet@.len() <= 100,
        spec_all_bans(quiet@) ==> spec_all_bans(answer.quiet@),
{
    let ghost before = (told@, quiet@);
    if is_quiet(&told, &quiet, &heard, freed) {
        let left = Heard { before: Some(Membership::Left), recent: false, ..heard };
        let told = without(&told, heard.room);
        let quiet = step(quiet, left).list;
        proof {
            lemma_without_in_words(before.0, heard.room);
            if !spec_holds(before.0, heard.room) {
                lemma_without_none(before.0, heard.room);
            }
        }
        return Sorted { told, quiet, notifies: false };
    }
    let leaves = put_out(&heard).is_some()
        || matches!(
        heard.now,
        Membership::Joined | Membership::Invited | Membership::Knocked
    );
    let quiet = if leaves {
        without(&quiet, heard.room)
    } else {
        step(quiet, heard).list
    };
    let answer = step(told, heard);
    proof {
        lemma_without_in_words(before.0, heard.room);
        lemma_without_in_words(before.1, heard.room);
        if !spec_holds(before.1, heard.room) {
            lemma_without_none(before.1, heard.room);
        }
    }
    Sorted { told: answer.list, quiet, notifies: answer.notifies }
}

/// Which of the quiet bans the inbox's folded line covers, as places in `bans`,
/// in the order they are listed in when it is open. Where it covers none there
/// is no line.
///
/// - IB-31: none but on the Notifications tab under `All`; there each ban that
///   is not of a muted account and is not seen, or seen, too, with "Show read";
///   the latest first, and of one time in the order given; each once.
/// - IB-13: the function has no precondition and never panics.
pub fn bans_listed(bans: &[OtherBan], view: View) -> (places: Vec<usize>)
    ensures
        spec_bans_listed(bans@, view, places@),
        // IB-31, where there is no line at all.
        !(view.tab is Notifications) || !(view.filter is All) ==> places@.len() == 0,
        // What is listed is to be, and what is to be is listed.
        forall|k: int|
            0 <= k < places@.len() ==> (#[trigger] places@[k]) < bans@.len()
                && !bans@[places@[k] as int].muted && (view.show_read
                || !bans@[places@[k] as int].seen),
        view.tab is Notifications && view.filter is All ==> forall|p: int|
            0 <= p < bans@.len() && !(#[trigger] bans@[p]).muted && (!bans@[p].seen
                || view.show_read) ==> places@.contains(p as usize),
        // Newest first, and none twice.
        forall|j: int, k: int|
            0 <= j < k < places@.len() ==> {
                let one = #[trigger] places@[j] as int;
                let other = #[trigger] places@[k] as int;
                &&& one != other
                &&& bans@[one].at >= bans@[other].at
                &&& bans@[one].at == bans@[other].at ==> one < other
            },
{
    let mut places: Vec<usize> = Vec::new();
    if !matches!(view.tab, Tab::Notifications) || !matches!(view.filter, Filter::All) {
        return places;
    }
    let mut keys: Vec<Key> = Vec::new();
    let mut at: usize = 0;
    while at < bans.len()
        invariant
            at <= bans@.len(),
            view.tab is Notifications,
            view.filter is All,
            spec_as_given(keys@),
            forall|k: int| 0 <= k < keys@.len() ==> spec_is_key(bans@, view, #[trigger] keys@[k]),
            forall|k: int| 0 <= k < keys@.len() ==> (#[trigger] keys@[k]).place < at,
            forall|p: int|
                0 <= p < at && spec_covers(#[trigger] bans@[p], view) ==> keys@.contains(
                    spec_key(bans@, p),
                ),
        decreases bans@.len() - at,
    {
        let ban = bans[at];
        let ghost had = keys@;
        if !ban.muted && (view.show_read || !ban.seen) {
            keys.push(Key { high: u64::MAX - ban.at, low: 0, place: at });
            proof {
                assert(keys@[had.len() as int] == spec_key(bans@, at as int));
                assert forall|key: Key| #[trigger] had.contains(key) implies keys@.contains(
                    key,
                ) by {
                    let k = choose|k: int| 0 <= k < had.len() && had[k] == key;
                    assert(keys@[k] == key);
                }
            }
        }
        at += 1;
    }
    let ghost given = keys@;
    let keys = sorted(&keys);
    let mut at: usize = 0;
    while at < keys.len()
        invariant
            at <= keys@.len(),
            places@.len() == at,
            forall|k: int| 0 <= k < at ==> #[trigger] places@[k] == keys@[k].place,
        decreases keys@.len() - at,
    {
        places.push(keys[at].place);
        at += 1;
    }
    proof {
        assert forall|k: int| 0 <= k < places@.len() implies spec_is_key(
            bans@,
            view,
            #[trigger] keys@[k],
        ) by {}
        assert forall|p: int|
            0 <= p < bans@.len() && spec_covers(#[trigger] bans@[p], view) implies places@.contains(
            p as usize,
        ) by {
            let i = choose|i: int| 0 <= i < given.len() && given[i] == spec_key(bans@, p);
            let k = choose|k: int| 0 <= k < keys@.len() && keys@[k] == given[i];
            assert(places@[k] == p as usize);
        }
        assert forall|j: int, k: int| 0 <= j < k < places@.len() implies spec_ban_before(
            bans@,
            #[trigger] places@[j] as int,
            #[trigger] places@[k] as int,
        ) by {}
    }
    places
}

/// What the ban at a place is sorted by.
closed spec fn spec_key(bans: Seq<OtherBan>, p: int) -> Key {
    Key { high: (u64::MAX - bans[p].at) as u64, low: 0, place: p as usize }
}

/// Whether a key is that of a ban that is covered.
closed spec fn spec_is_key(bans: Seq<OtherBan>, view: View, key: Key) -> bool {
    &&& key.place < bans.len()
    &&& spec_covers(bans[key.place as int], view)
    &&& key == spec_key(bans, key.place as int)
}

/// What a list without a room is, in words.
proof fn lemma_without_in_words(list: Seq<Removal>, room: u64)
    ensures
        spec_without(list, room).len() <= list.len(),
        forall|k: int|
            0 <= k < spec_without(list, room).len() ==> (#[trigger] spec_without(
                list,
                room,
            )[k]).room != room && list.contains(spec_without(list, room)[k]),
        spec_one_a_room(list) ==> spec_one_a_room(spec_without(list, room)),
    decreases list.len(),
{
    reveal(Seq::filter);
    if list.len() > 0 {
        let less = list.drop_last();
        lemma_without_in_words(less, room);
        assert(spec_without(list, room) == if list.last().room != room {
            spec_without(less, room).push(list.last())
        } else {
            spec_without(less, room)
        });
        assert forall|k: int| 0 <= k < spec_without(list, room).len() implies (
        #[trigger] spec_without(list, room)[k]).room != room && list.contains(
            spec_without(list, room)[k],
        ) by {
            if k < spec_without(less, room).len() {
                let entry = spec_without(less, room)[k];
                let i = choose|i: int| 0 <= i < less.len() && less[i] == entry;
            }
        }
        if spec_one_a_room(list) {
            let rest = spec_without(list, room);
            assert forall|i: int, j: int| 0 <= i < j < rest.len() implies (#[trigger] rest[i]).room
                != (#[trigger] rest[j]).room by {
                if j == spec_without(less, room).len() {
                    let entry = spec_without(less, room)[i];
                    let a = choose|a: int| 0 <= a < less.len() && less[a] == entry;
                }
            }
        }
    }
}

/// A list without an entry of the room is the same without the room.
proof fn lemma_without_none(list: Seq<Removal>, room: u64)
    requires
        !spec_holds(list, room),
    ensures
        spec_without(list, room) == list,
    decreases list.len(),
{
    reveal(Seq::filter);
    if list.len() > 0 {
        let less = list.drop_last();
        assert(!spec_holds(less, room)) by {
            if spec_holds(less, room) {
                let i = choose|i: int| 0 <= i < less.len() && (#[trigger] less[i]).room == room;
            }
        }
        lemma_without_none(less, room);
    }
}

/// What a list of one entry holds, for the examples.
proof fn lemma_one_entry(entry: Removal)
    ensures
        forall|room: u64| #[trigger]
            spec_without(seq![entry], room) == if entry.room == room {
                Seq::empty()
            } else {
                seq![entry]
            },
        forall|room: u64| #[trigger] spec_holds(seq![entry], room) <==> entry.room == room,
        forall|room: u64, event: u64| #[trigger]
            spec_has(seq![entry], room, event) <==> entry.room == room && entry.event == event,
{
    let list = seq![entry];
    assert(list[0] == entry);
    assert forall|room: u64| #[trigger]
        spec_without(list, room) == if entry.room == room {
            Seq::empty()
        } else {
            list
        } by {
        reveal_with_fuel(Seq::filter, 2);
        assert(spec_without(list, room) =~= if entry.room == room {
            Seq::empty()
        } else {
            list
        });
    }
}

/// Two answers for one line agree place by place.
proof fn lemma_same_upto(
    bans: Seq<OtherBan>,
    view: View,
    one: Seq<usize>,
    other: Seq<usize>,
    n: nat,
)
    requires
        bans.len() <= usize::MAX,
        spec_bans_listed(bans, view, one),
        spec_bans_listed(bans, view, other),
        n <= one.len() && n <= other.len(),
    ensures
        forall|k: int| 0 <= k < n ==> #[trigger] one[k] == #[trigger] other[k],
    decreases n,
{
    if n > 0 {
        let k = n - 1;
        lemma_same_upto(bans, view, one, other, k as nat);
        if one[k] != other[k] {
            let j = choose|j: int| 0 <= j < other.len() && other[j] == one[k];
            let m = choose|m: int| 0 <= m < one.len() && one[m] == other[k];
            assert(j > k) by {
                if j < k {
                    assert(spec_ban_before(bans, one[j] as int, one[k] as int));
                }
            }
            assert(m > k) by {
                if m < k {
                    assert(spec_ban_before(bans, other[m] as int, other[k] as int));
                }
            }
        }
    }
}

/// IB-30 over time, a room the client never heard of: it is banned from quietly;
/// the end of the ban is marked and offers to join; the next ban is quiet
/// again, new and no longer lifted; and an invitation takes it out. Through all
/// of it nothing notifies, and nothing of the room is told, whatever `freed`
/// says.
pub proof fn lemma_ib30_from_a_ban_to_an_invitation(
    told: Seq<Removal>,
    quiet: Seq<Removal>,
    ban: Heard,
    lift: Heard,
    again: Heard,
    invite: Heard,
    freed: bool,
)
    requires
        !spec_holds(told, ban.room) && !spec_holds(quiet, ban.room),
        ban.now is Banned && ban.before is None && ban.by is Other,
        lift.room == ban.room && lift.before == Some(ban.now) && lift.now is Left,
        again.room == ban.room && again.before == Some(lift.now) && again.now is Banned
            && again.by is Unknown && again.event != ban.event,
        invite.room == ban.room && invite.before == Some(Membership::Left) && invite.now is Invited,
    ensures
        ({
            let (t1, q1) = (
                spec_told_then(told, quiet, ban, freed),
                spec_quiet_then(told, quiet, ban, freed),
            );
            let (t2, q2) = (
                spec_told_then(t1, q1, lift, freed),
                spec_quiet_then(t1, q1, lift, freed),
            );
            let (t3, q3) = (
                spec_told_then(t2, q2, again, freed),
                spec_quiet_then(t2, q2, again, freed),
            );
            let (t4, q4) = (
                spec_told_then(t3, q3, invite, freed),
                spec_quiet_then(t3, q3, invite, freed),
            );
            &&& q1[0].event == ban.event && !q1[0].seen && !spec_rejoins(q1[0])
            &&& q2[0].event == ban.event && !q2[0].seen && spec_rejoins(q2[0])
            &&& q3[0].event == again.event && !q3[0].seen && !spec_rejoins(q3[0])
            &&& !spec_holds(q4, ban.room)
            &&& t1 == told && t2 == told && t3 == told && t4 == told
            &&& !spec_heard_notifies(told, quiet, ban, freed) && !spec_heard_notifies(
                t1,
                q1,
                lift,
                freed,
            )
            &&& !spec_heard_notifies(t2, q2, again, freed) && !spec_heard_notifies(
                t3,
                q3,
                invite,
                freed,
            )
        }),
{
    let (t1, q1) = (
        spec_told_then(told, quiet, ban, freed),
        spec_quiet_then(told, quiet, ban, freed),
    );
    let (t2, q2) = (spec_told_then(t1, q1, lift, freed), spec_quiet_then(t1, q1, lift, freed));
    let (t3, q3) = (spec_told_then(t2, q2, again, freed), spec_quiet_then(t2, q2, again, freed));
    lemma_without_none(told, ban.room);
    lemma_told_in_full(quiet, spec_as_left(ban), How::Banned);
    assert(t2 =~= told);
    lemma_told_in_full(q2, spec_as_left(again), How::Banned);
}

/// IB-30 over time: a quiet ban that was heard changes nothing when it is heard
/// again, and does not notify.
pub proof fn lemma_ib30_a_ban_is_listed_once(
    told: Seq<Removal>,
    quiet: Seq<Removal>,
    heard: Heard,
    freed: bool,
)
    requires
        spec_is_quiet(told, quiet, heard, freed),
    ensures
        ({
            let t = spec_told_then(told, quiet, heard, freed);
            let q = spec_quiet_then(told, quiet, heard, freed);
            &&& spec_has(q, heard.room, heard.event) && !spec_holds(t, heard.room)
            &&& spec_told_then(t, q, heard, freed) == t && spec_quiet_then(t, q, heard, freed) == q
            &&& !spec_heard_notifies(t, q, heard, freed)
        }),
{
    let t = spec_told_then(told, quiet, heard, freed);
    let q = spec_quiet_then(told, quiet, heard, freed);
    lemma_ib27_a_change_is_told_once(quiet, spec_as_left(heard));
    lemma_without_none(t, heard.room);
}

/// IB-30 and IB-27: that the user has seen an entry of one list keeps both as
/// they are to be.
pub proof fn lemma_ib30_seeing_keeps_them_apart(told: Seq<Removal>, quiet: Seq<Removal>, room: u64)
    requires
        spec_apart(told, quiet),
        spec_all_bans(quiet),
    ensures
        spec_apart(spec_seen(told, room), quiet),
        spec_apart(told, spec_seen(quiet, room)),
        spec_all_bans(spec_seen(quiet, room)),
{
}

/// IB-30 in values, as D439 names the cases, over a removal from room 5 that is
/// told and a quiet ban from room 3. Quiet are: a ban from room 7, which the
/// client does not know, whoever is named; one from room 3 again once it was
/// lifted; and one from room 7 where it was left only since a ban was lifted.
/// Told are: a ban from room 7 after the account left it otherwise, from room 5
/// after it left it in any way, and from room 3 where the account was in it
/// since. But for room 7 as left, `freed` changes nothing. The profile's own doing is
/// neither. A ban that is lifted stays; an invitation, a request and the way in
/// take it out. What either list has already changes nothing.
pub proof fn lemma_ib30_in_values()
    ensures
        ({
            let of = |room: u64, event: u64, how: How|
                Removal { room, event, at: 500, how, seen: false, lifted: false };
            let told = seq![of(5, 50, How::Removed)];
            let quiet = seq![of(3, 30, How::Banned)];
            let ban = |room: u64, event: u64, before: Option<Membership>, by: Hand|
                Heard { room, event, at: 500, before, now: Membership::Banned, by, recent: true };
            let where_freed = |
                freed: bool,
                heard: Heard,
                t: Seq<Removal>,
                q: Seq<Removal>,
                notifies: bool,
            |
                {
                    &&& spec_told_then(told, quiet, heard, freed) == t
                    &&& spec_quiet_then(told, quiet, heard, freed) == q
                    &&& spec_heard_notifies(told, quiet, heard, freed) == notifies
                };
            let gives = |heard: Heard, t: Seq<Removal>, q: Seq<Removal>, notifies: bool|
                where_freed(false, heard, t, q, notifies) && where_freed(
                    true,
                    heard,
                    t,
                    q,
                    notifies,
                );
            let left = Some(Membership::Left);
            let banned = Some(Membership::Banned);
            let new = of(7, 70, How::Banned);
            // Quiet.
            &&& gives(ban(7, 70, None, Hand::Other), told, seq![new, quiet[0]], false)
            &&& gives(ban(7, 70, None, Hand::Unknown), told, seq![new, quiet[0]], false)
            &&& gives(ban(3, 31, left, Hand::Other), told, seq![of(3, 31, How::Banned)], false)
            &&& gives(
                ban(5, 51, None, Hand::Other),
                Seq::empty(),
                seq![of(5, 51, How::Banned), quiet[0]],
                false,
            )
            &&& where_freed(
                true,
                ban(7, 70, left, Hand::Other),
                told,
                seq![new, quiet[0]],
                false,
            )
            // Told.
            &&& where_freed(false, ban(7, 70, left, Hand::Other), seq![new, told[0]], quiet, true)
            &&& gives(ban(5, 51, left, Hand::Other), seq![of(5, 51, How::Banned)], quiet, true)
            &&& gives(
                ban(3, 31, Some(Membership::Joined), Hand::Other),
                seq![of(3, 31, How::Banned), told[0]],
                Seq::empty(),
                true,
            )
            // Neither.
            &&& gives(ban(7, 70, None, Hand::Own), told, quiet, false)
            &&& gives(ban(7, 70, None, Hand::Profile), told, quiet, false)
            &&& gives(ban(3, 31, left, Hand::Profile), told, Seq::empty(), false)
            &&& gives(ban(3, 30, None, Hand::Other), told, quiet, false)
            &&& gives(
                ban(5, 50, None, Hand::Other),
                told,
                quiet,
                false,
            )
            // The end of a ban, and what comes after it.
            &&& gives(
                Heard { now: Membership::Left, ..ban(3, 32, banned, Hand::Other) },
                told,
                seq![Removal { lifted: true, ..quiet[0] }],
                false,
            )
            &&& gives(
                Heard { now: Membership::Invited, ..ban(3, 32, banned, Hand::Other) },
                told,
                Seq::empty(),
                false,
            )
            &&& gives(
                Heard { now: Membership::Knocked, ..ban(3, 32, left, Hand::Own) },
                told,
                Seq::empty(),
                false,
            )
            &&& gives(
                Heard { now: Membership::Joined, ..ban(3, 32, left, Hand::Own) },
                told,
                Seq::empty(),
                false,
            )
        }),
{
    let of = |room: u64, event: u64, how: How|
        Removal { room, event, at: 500, how, seen: false, lifted: false };
    let told = seq![of(5, 50, How::Removed)];
    let quiet = seq![of(3, 30, How::Banned)];
    lemma_one_entry(told[0]);
    lemma_one_entry(quiet[0]);
    assert forall|new: Removal, old: Removal| #[trigger]
        (seq![new] + seq![old]) == seq![new, old] by {}
    assert forall|new: Removal| #[trigger] (seq![new] + Seq::<Removal>::empty()) == seq![new] by {}
    let lift = Heard {
        room: 3,
        event: 32,
        at: 500,
        before: Some(Membership::Banned),
        now: Membership::Left,
        by: Hand::Other,
        recent: true,
    };
    assert(spec_stepped(quiet, lift) =~= seq![Removal { lifted: true, ..quiet[0] }]);
    assert(spec_stepped(told, Heard { now: Membership::Invited, ..lift }) =~= told);
    let back = Heard {
        now: Membership::Joined,
        before: Some(Membership::Left),
        by: Hand::Own,
        ..lift
    };
    assert(spec_stepped(told, back) =~= told);
}

/// IB-30 in values, a room whose quiet entry a full list lost: both lists are
/// full and have nothing of room 7, whose ban was lifted, and the account is
/// banned from it again, just now. That is quiet: nothing is told, no told entry
/// goes, nobody is notified, and it stands first among the quiet ones. Had the
/// account left the room in another way, it would be told and notify; and so it
/// is, though `freed`, where a told list `loud` has an earlier entry of the room.
pub proof fn lemma_ib30_a_lost_entry_stays_quiet(
    told: Seq<Removal>,
    quiet: Seq<Removal>,
    loud: Seq<Removal>,
)
    requires
        told.len() == 100 && quiet.len() == 100 && loud.len() == 100,
        forall|i: int| 0 <= i < 100 ==> (#[trigger] told[i]).room != 7,
        forall|i: int| 0 <= i < 100 ==> (#[trigger] quiet[i]).room != 7,
        loud[42].room == 7,
        forall|i: int| 0 <= i < 100 ==> (#[trigger] loud[i]).event != 71,
    ensures
        ({
            let again = |recent: bool|
                Heard {
                    room: 7,
                    event: 71,
                    at: 500,
                    before: Some(Membership::Left),
                    now: Membership::Banned,
                    by: Hand::Other,
                    recent,
                };
            let new = Removal {
                room: 7,
                event: 71,
                at: 500,
                how: How::Banned,
                seen: false,
                lifted: false,
            };
            // Freed of a ban, and nothing of the room is told.
            &&& spec_told_then(told, quiet, again(true), true) == told
            &&& spec_quiet_then(told, quiet, again(true), true)[0] == new
            &&& spec_quiet_then(told, quiet, again(true), true).len() == 100
            &&& !spec_heard_notifies(
                told,
                quiet,
                again(true),
                true,
            )
            // Not freed.
            &&& spec_told_then(told, quiet, again(true), false)[0] == new
            &&& spec_told_then(told, quiet, again(true), false).len() == 100
            &&& spec_quiet_then(told, quiet, again(true), false) == quiet
            &&& spec_heard_notifies(told, quiet, again(true), false)
            &&& !spec_heard_notifies(
                told,
                quiet,
                again(false),
                false,
            )
            // Freed, and the room is told.
            &&& spec_told_then(loud, quiet, again(true), true)[0] == new
            &&& spec_quiet_then(loud, quiet, again(true), true) == quiet
            &&& spec_heard_notifies(loud, quiet, again(true), true)
        }),
{
    let again = Heard {
        room: 7,
        event: 71,
        at: 500,
        before: Some(Membership::Left),
        now: Membership::Banned,
        by: Hand::Other,
        recent: true,
    };
    assert(spec_holds(loud, 7));
    lemma_without_none(told, 7);
    lemma_without_none(quiet, 7);
    lemma_told_in_full(quiet, spec_as_left(again), How::Banned);
    lemma_told_in_full(told, again, How::Banned);
    lemma_told_in_full(loud, again, How::Banned);
    reveal_with_fuel(spec_cut, 2);
}

/// IB-31: no two lists are the places of the bans that the line covers.
pub proof fn lemma_ib31_one_answer(
    bans: Seq<OtherBan>,
    view: View,
    one: Seq<usize>,
    other: Seq<usize>,
)
    requires
        bans.len() <= usize::MAX,
        spec_bans_listed(bans, view, one),
        spec_bans_listed(bans, view, other),
    ensures
        one == other,
{
    let least = if one.len() <= other.len() {
        one.len()
    } else {
        other.len()
    };
    lemma_same_upto(bans, view, one, other, least);
    if one.len() < other.len() {
        let p = other[least as int];
        let i = choose|i: int| 0 <= i < one.len() && one[i] == p;
        assert(spec_ban_before(bans, other[i] as int, other[least as int] as int));
    } else if other.len() < one.len() {
        let p = one[least as int];
        let i = choose|i: int| 0 <= i < other.len() && other[i] == p;
        assert(spec_ban_before(bans, one[i] as int, one[least as int] as int));
    }
}

/// IB-31 in values: six bans of the times 4, 9, 4, 7, 8 and 4, that of 7 seen
/// and that of 8 of a muted account. The line covers the four others, the latest
/// first and those of one time as given; with "Show read" the seen one too; and
/// under another filter or on another tab none.
pub proof fn lemma_ib31_in_values()
    ensures
        ({
            let of = |at: u64, seen: bool, muted: bool| OtherBan { at, seen, muted };
            let bans = seq![
                of(4, false, false),
                of(9, false, false),
                of(4, false, false),
                of(7, true, false),
                of(8, false, true),
                of(4, false, false),
            ];
            let view = |tab: Tab, filter: Filter, show_read: bool| View { tab, filter, show_read };
            let covered = |view: View, places: Seq<usize>| spec_bans_listed(bans, view, places);
            &&& covered(view(Tab::Notifications, Filter::All, false), seq![1usize, 0, 2, 5])
            &&& covered(view(Tab::Notifications, Filter::All, true), seq![1usize, 3, 0, 2, 5])
            &&& covered(view(Tab::Notifications, Filter::Mentions, true), Seq::empty())
            &&& covered(view(Tab::Notifications, Filter::Direct, true), Seq::empty())
            &&& covered(view(Tab::Notifications, Filter::Threads, true), Seq::empty())
            &&& covered(view(Tab::Invites, Filter::All, true), Seq::empty())
            &&& covered(view(Tab::Requests, Filter::All, true), Seq::empty())
        }),
{
}

} // verus!
