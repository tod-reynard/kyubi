// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The quick reactions (D515, D516): which are offered for a message, which one
//! a key sends, how the account's most used ones are counted and where they are
//! not, and the moves in a menu that has a row of them above its entries.
//!
//! Component 165 of [verification.md](../../../docs/verification.md),
//! properties QR-1 to QR-10. The shell gives each meaning of a reaction key a
//! number of its own, so no text comes in here.
use vstd::prelude::*;

use crate::completion::GridStep;

verus! {

/// How many entries of the user's list count.
pub const LISTED: usize = 8;

/// How many of the most used reactions are offered at the very most.
pub const MOST_USED: usize = 6;

/// How many reactions have their count kept.
pub const KEPT: usize = 64;

/// The count that halves all counts once a reaction reaches it.
pub const AGES_AT: u32 = 64;

/// One reaction and how often the account sent it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Use {
    /// The shell's number for what the reaction means.
    pub key: u64,
    /// How often it was sent, halved whenever the counts age.
    pub count: u32,
}

/// One quick reaction to offer.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Offered {
    /// The shell's number for what the reaction means.
    pub key: u64,
    /// Its place in the user's list, from 1, or `None` for a most used one.
    pub nth: Option<usize>,
}

/// The selected entry of a menu that has a row of quick reactions above its
/// entries.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MenuPlace {
    /// A cell of the row, from 0.
    Quick(usize),
    /// An entry, from 0.
    Entry(usize),
}

/// What becomes of the account's counts where a reaction is sent, or where the
/// setting is looked at (D516).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Counting {
    /// What is sent is counted, and what is stored stays.
    Count,
    /// What is sent is not counted, and what is stored stays.
    Skip,
    /// What is sent is not counted, and what is stored is deleted.
    Forget,
}

/// The part of the user's list that counts: its first [`LISTED`] entries.
pub open spec fn spec_counting(list: Seq<Option<u64>>) -> Seq<Option<u64>> {
    if list.len() > LISTED {
        list.take(LISTED as int)
    } else {
        list
    }
}

/// QR-1. What the entries of `part` offer, by a walk over them: one that
/// cannot be had, or that stands earlier already, is passed over.
pub closed spec fn spec_from_list(part: Seq<Option<u64>>) -> Seq<Offered>
    decreases part.len(),
{
    if part.len() == 0 {
        Seq::empty()
    } else {
        let before = spec_from_list(part.drop_last());
        if part.last() is Some && !part.drop_last().contains(part.last()) {
            before.push(Offered { key: part.last()->0, nth: Some(part.len() as usize) })
        } else {
            before
        }
    }
}

/// QR-2. The first `room` of `used` that `part` does not hold, each once, by a
/// walk over `used`.
pub closed spec fn spec_from_used(part: Seq<Option<u64>>, used: Seq<u64>, room: int) -> Seq<Offered>
    decreases used.len(),
{
    if used.len() == 0 {
        Seq::empty()
    } else {
        let before = spec_from_used(part, used.drop_last(), room);
        let one = Offered { key: used.last(), nth: None };
        if before.len() < room && !part.contains(Some(used.last())) && !before.contains(one) {
            before.push(one)
        } else {
            before
        }
    }
}

/// How many of the most used are offered where the setting is `most`.
pub open spec fn spec_room(most: usize) -> int {
    if most > MOST_USED {
        MOST_USED as int
    } else {
        most as int
    }
}

/// QR-1 to QR-3. What is offered, by the walks: the list's, behind them the
/// most used, and only then without the hidden ones.
pub closed spec fn spec_offered(
    list: Seq<Option<u64>>,
    used: Seq<u64>,
    most: usize,
    hidden: Seq<u64>,
) -> Seq<Offered> {
    let part = spec_counting(list);
    let all = spec_from_list(part) + spec_from_used(part, used, spec_room(most));
    all.filter(|one: Offered| !hidden.contains(one.key))
}

/// Whether `key` stands at the place `i` of the part of the list that counts.
pub open spec fn spec_stands_at(list: Seq<Option<u64>>, key: u64, i: int) -> bool {
    0 <= i < list.len() && i < LISTED && list[i] == Some(key)
}

/// Whether `p` stands in `used` before `q` ever does.
pub open spec fn spec_used_before(used: Seq<u64>, p: u64, q: u64) -> bool {
    exists|x: int|
        0 <= x < used.len() && #[trigger] used[x] == p && forall|y: int|
            0 <= y < used.len() && #[trigger] used[y] == q ==> x < y
}

/// QR-2. Whether the most used ones of `all` fill the `room` there is, and each
/// was used more than `key`.
pub open spec fn spec_is_full(all: Seq<Offered>, used: Seq<u64>, room: int, key: u64) -> bool {
    &&& 0 <= room <= all.len()
    &&& forall|a: int|
        all.len() - room <= a < all.len() ==> (#[trigger] all[a]).nth is None && spec_used_before(
            used,
            all[a].key,
            key,
        )
}

/// QR-1 and QR-2, in the terms of the list and of `used`: `all` is what is
/// offered while nothing is hidden.
pub open spec fn spec_chosen(
    list: Seq<Option<u64>>,
    used: Seq<u64>,
    most: usize,
    all: Seq<Offered>,
) -> bool {
    // Nothing is offered twice.
    &&& forall|a: int, b: int|
        #![trigger all[a], all[b]]
        0 <= a < b < all.len() ==> all[a].key
            != all[b].key
    // QR-1: one with a place stands there in the list.
    &&& forall|a: int|
        0 <= a < all.len() ==> ((#[trigger] all[a]).nth matches Some(n) ==> spec_stands_at(
            list,
            all[a].key,
            n - 1,
        ))
        // QR-1: whatever stands in the list is offered, under its first place.
    &&& forall|key: u64, i: int| #[trigger]
        spec_stands_at(list, key, i) ==> exists|a: int|
            0 <= a < all.len() && (#[trigger] all[a]).key == key && (all[a].nth matches Some(n) && n
                - 1
                <= i)
            // QR-1: by those places, and the most used behind them.
    &&& forall|a: int, b: int|
        #![trigger all[a], all[b]]
        0 <= a < b < all.len() ==> match (all[a].nth, all[b].nth) {
            (Some(m), Some(n)) => m < n,
            (Some(_), None) => true,
            (None, Some(_)) => false,
            (None, None) => spec_used_before(used, all[a].key, all[b].key),
        }
        // QR-2: one without a place is among the most used and not in the list,
        // and there are no more than the setting says, nor more than MOST_USED.
    &&& forall|a: int|
        0 <= a < all.len() && (#[trigger] all[a]).nth is None ==> used.contains(all[a].key)
            && forall|i: int| !#[trigger] spec_stands_at(list, all[a].key, i)
    &&& forall|a: int, b: int|
        #![trigger all[a], all[b]]
        0 <= a <= b < all.len() && all[a].nth is None ==> b - a < most && b - a
            < MOST_USED
        // QR-2: whichever is left out had no room behind more used ones.
    &&& forall|x: int|
        0 <= x < used.len() && (forall|i: int| !#[trigger] spec_stands_at(list, used[x], i)) ==> (
        exists|a: int| 0 <= a < all.len() && (#[trigger] all[a]).key == used[x]) || spec_is_full(
            all,
            used,
            spec_room(most),
            #[trigger] used[x],
        )
}

/// QR-3, in the terms of what was chosen: `r` is `all` without those in
/// `hidden`, and otherwise as it was.
pub open spec fn spec_left(all: Seq<Offered>, hidden: Seq<u64>, r: Seq<Offered>) -> bool {
    &&& forall|one: Offered| #[trigger]
        r.contains(one) <==> all.contains(one) && !hidden.contains(one.key)
    &&& forall|a: int, b: int|
        #![trigger r[a], r[b]]
        0 <= a < b < r.len() ==> exists|x: int, y: int|
            #![trigger all[x], all[y]]
            0 <= x < y < all.len() && all[x] == r[a] && all[y] == r[b]
}

/// QR-4. What the `nth` quick reaction sends.
pub open spec fn spec_listed(list: Seq<Option<u64>>, nth: usize) -> Option<u64> {
    if 1 <= nth <= LISTED && nth <= list.len() {
        list[nth - 1]
    } else {
        None
    }
}

/// QR-5. Whether counts are as [`counted`] keeps them: few enough, each
/// reaction once, each count in its bounds, and none higher than the one before
/// it.
pub open spec fn spec_well_kept(uses: Seq<Use>) -> bool {
    &&& uses.len() <= KEPT
    &&& forall|i: int| 0 <= i < uses.len() ==> 1 <= (#[trigger] uses[i]).count < AGES_AT
    &&& forall|i: int, j: int|
        #![trigger uses[i], uses[j]]
        0 <= i < j < uses.len() ==> uses[i].key != uses[j].key && uses[i].count >= uses[j].count
}

/// How often `key` was sent, by a walk: 0 where it is not in `uses`.
pub closed spec fn spec_count_of(uses: Seq<Use>, key: u64) -> int
    decreases uses.len(),
{
    if uses.len() == 0 {
        0
    } else if uses.last().key == key {
        uses.last().count as int
    } else {
        spec_count_of(uses.drop_last(), key)
    }
}

/// QR-6. `rest` with `one` before all that were sent as often or less, by a
/// walk from the end.
pub closed spec fn spec_put(rest: Seq<Use>, one: Use) -> Seq<Use>
    decreases rest.len(),
{
    if rest.len() == 0 || rest.last().count > one.count {
        rest.push(one)
    } else {
        spec_put(rest.drop_last(), one).push(rest.last())
    }
}

/// QR-7. `uses` with every count halved, rounded up.
pub closed spec fn spec_halved(uses: Seq<Use>) -> Seq<Use> {
    Seq::new(uses.len(), |i: int| Use { key: uses[i].key, count: ((uses[i].count + 1) / 2) as u32 })
}

/// QR-6 and QR-7. The counts after `key` was sent once more, by the walks.
pub closed spec fn spec_counted(uses: Seq<Use>, key: u64) -> Seq<Use> {
    if !spec_well_kept(uses) {
        seq![Use { key, count: 1 }]
    } else {
        let others = uses.filter(|one: Use| one.key != key);
        let rest = if others.len() >= KEPT {
            others.drop_last()
        } else {
            others
        };
        let count = (spec_count_of(uses, key) + 1) as u32;
        let all = spec_put(rest, Use { key, count });
        if count >= AGES_AT {
            spec_halved(all)
        } else {
            all
        }
    }
}

/// Whether `key` stands anywhere in `uses`.
pub open spec fn spec_is_counted(uses: Seq<Use>, key: u64) -> bool {
    exists|i: int| 0 <= i < uses.len() && (#[trigger] uses[i]).key == key
}

/// QR-6, in the terms of the counts: whether `n` is one more than `key` was
/// sent before.
pub open spec fn spec_is_next(uses: Seq<Use>, key: u64, n: int) -> bool {
    if spec_is_counted(uses, key) {
        exists|i: int|
            0 <= i < uses.len() && (#[trigger] uses[i]).key == key && uses[i].count + 1 == n
    } else {
        n == 1
    }
}

/// QR-7, in the terms of the counts: what a count of `was` is once a reaction
/// was sent for the `n`th time.
pub open spec fn spec_is_aged(n: int, was: int, now: int) -> bool {
    if n < AGES_AT {
        now == was
    } else {
        now + now == was || now + now == was + 1
    }
}

/// QR-6 and QR-7, in the terms of the counts: `r` is `uses` with `key` sent for
/// the `n`th time, where `key` stands at `p`.
pub open spec fn spec_counts(uses: Seq<Use>, key: u64, n: int, r: Seq<Use>, p: int) -> bool {
    // QR-6: the reaction that was sent.
    &&& 0 <= p < r.len()
    &&& r[p].key == key
    &&& spec_is_aged(
        n,
        n,
        r[p].count as int,
    )
    // QR-7: every other one stays, but for the last of a full list where the
    // reaction is new.
    &&& forall|i: int|
        0 <= i < uses.len() && (#[trigger] uses[i]).key != key ==> (spec_is_counted(r, uses[i].key)
            <==> i + 1 < KEPT || spec_is_counted(
            uses,
            key,
        ))
        // QR-6: each stands behind the reaction that was sent exactly if it was
        // sent as often or less, and has its count.
    &&& forall|a: int|
        0 <= a < r.len() && a != p ==> exists|i: int|
            0 <= i < uses.len() && (#[trigger] uses[i]).key == (#[trigger] r[a]).key
                && spec_is_aged(n, uses[i].count as int, r[a].count as int) && (a > p
                <==> uses[i].count
                <= n)
            // QR-6: the others stay in their order.
    &&& forall|a: int, b: int|
        #![trigger r[a], r[b]]
        0 <= a < b < r.len() && a != p && b != p ==> exists|i: int, j: int|
            #![trigger uses[i], uses[j]]
            0 <= i < j < uses.len() && uses[i].key == r[a].key && uses[j].key == r[b].key
}

/// QR-8. Whether the menu has the place `at`.
pub open spec fn spec_in_menu(at: MenuPlace, quick: usize, entries: usize) -> bool {
    match at {
        MenuPlace::Quick(q) => q < quick,
        MenuPlace::Entry(e) => e < entries,
    }
}

/// QR-8. Where the menu begins: its first entry, or without any the first
/// quick reaction.
pub open spec fn spec_menu_start(quick: usize, entries: usize) -> MenuPlace {
    if entries == 0 && quick > 0 {
        MenuPlace::Quick(0)
    } else {
        MenuPlace::Entry(0)
    }
}

/// QR-8. The place a step leads to.
pub open spec fn spec_menu_step(
    at: MenuPlace,
    step: GridStep,
    quick: usize,
    entries: usize,
) -> MenuPlace {
    if !spec_in_menu(at, quick, entries) {
        spec_menu_start(quick, entries)
    } else {
        match at {
            MenuPlace::Quick(q) => match step {
                GridStep::Left => if q > 0 {
                    MenuPlace::Quick((q - 1) as usize)
                } else {
                    at
                },
                GridStep::Right => if q + 1 < quick {
                    MenuPlace::Quick((q + 1) as usize)
                } else {
                    at
                },
                GridStep::Up => if entries > 0 {
                    MenuPlace::Entry((entries - 1) as usize)
                } else {
                    MenuPlace::Quick(0)
                },
                GridStep::Down => spec_menu_start(quick, entries),
            },
            MenuPlace::Entry(e) => match step {
                GridStep::Left | GridStep::Right => at,
                GridStep::Up => if e > 0 {
                    MenuPlace::Entry((e - 1) as usize)
                } else if quick > 0 {
                    MenuPlace::Quick(0)
                } else {
                    MenuPlace::Entry((entries - 1) as usize)
                },
                GridStep::Down => if e + 1 < entries {
                    MenuPlace::Entry((e + 1) as usize)
                } else {
                    MenuPlace::Entry(0)
                },
            },
        }
    }
}

/// QR-10. What becomes of the counts, where the setting is `account` for the
/// account as a whole and `room` for the room.
pub open spec fn spec_counts_become(account: usize, room: usize) -> Counting {
    if account == 0 {
        Counting::Forget
    } else if room == 0 {
        Counting::Skip
    } else {
        Counting::Count
    }
}

/// Decides which quick reactions are offered for a message (D515). `list` is
/// the user's, in order, `None` for an entry that is no emoji or not to be had
/// in the room. `used` are the reactions to be had in the room among the
/// account's most used, the most used first, and `most` is the setting for
/// them. `hidden` are those not to be offered because the message has them.
///
/// - QR-1: first the list's, by their places, each once.
/// - QR-2: behind them the most used that are not in the list.
/// - QR-3: a hidden one is left out and brings no other in.
/// - QR-9: the function has no precondition and never panics.
pub fn offered(list: &[Option<u64>], used: &[u64], most: usize, hidden: &[u64]) -> (r: Vec<Offered>)
    ensures
        r@ == spec_offered(list@, used@, most, hidden@),
        exists|all: Seq<Offered>| #[trigger]
            spec_chosen(list@, used@, most, all) && spec_left(all, hidden@, r@),
{
    // A stub until the verus-prover writes the body: nothing is offered.
    let _ = list;
    let _ = used;
    let _ = most;
    let _ = hidden;
    Vec::new()
}

/// What the `nth` quick reaction of the user's list, from 1, sends (D515).
///
/// - QR-4: the entry at that place, or `None` where there is no such place, for
///   one past [`LISTED`], and for an entry that cannot be had.
/// - QR-9: the function has no precondition and never panics.
pub fn listed(list: &[Option<u64>], nth: usize) -> (r: Option<u64>)
    ensures
        r == spec_listed(list@, nth),
        forall|key: u64| r == Some(key) <==> #[trigger] spec_stands_at(list@, key, nth - 1),
{
    // A stub until the verus-prover writes the body: nothing is sent.
    let _ = list;
    let _ = nth;
    None
}

/// Whether stored counts are as [`counted`] keeps them (D516). Where they are
/// not, the shell starts afresh.
///
/// - QR-5: at most [`KEPT`], each reaction once, each count from 1 to below
///   [`AGES_AT`], and no count higher than the one before it.
/// - QR-9: the function has no precondition and never panics.
pub fn well_kept(uses: &[Use]) -> (r: bool)
    ensures
        r == spec_well_kept(uses@),
{
    // A stub until the verus-prover writes the body: nothing is well kept.
    let _ = uses;
    false
}

/// The counts after the account sent `key` once more (D516), the most used
/// first and of equals the one used last.
///
/// - QR-6: its count is one more, and it stands before every other one with
///   that count or a lower one; the others keep their order and counts.
/// - QR-7: of more than [`KEPT`] the last other one goes, and a count that
///   reaches [`AGES_AT`] halves all, rounded up.
/// - QR-5: the result is always well kept. Counts that are not count as none.
/// - QR-9: the function has no precondition, never panics and never overflows.
pub fn counted(uses: &[Use], key: u64) -> (r: Vec<Use>)
    ensures
        r@ == spec_counted(uses@, key),
        spec_well_kept(r@),
        !spec_well_kept(uses@) ==> r@ =~= seq![Use { key, count: 1 }],
        spec_well_kept(uses@) ==> exists|n: int, p: int|
            spec_is_next(uses@, key, n) && #[trigger] spec_counts(uses@, key, n, r@, p),
{
    // A stub until the verus-prover writes the body: nothing is counted.
    let _ = uses;
    let _ = key;
    Vec::new()
}

/// What becomes of the account's counts when a reaction is sent, or when the
/// setting is looked at (D516). `account` is `timeline.most_used_reactions` for
/// the account as a whole and `room` the same for the room the reaction is sent
/// in; where no room is in question both are the account's.
///
/// - QR-10: at 0 for the account they are deleted and nothing is counted,
///   whatever the room says; at 0 for the room alone what is sent there is not
///   counted and the others stay; otherwise it is counted.
/// - QR-9: the function has no precondition and never panics.
pub fn counting(account: usize, room: usize) -> (r: Counting)
    ensures
        r == spec_counts_become(account, room),
        // QR-10, each answer exactly where it is due.
        r is Forget <==> account == 0,
        r is Skip <==> account > 0 && room == 0,
        r is Count <==> account > 0 && room > 0,
{
    // A stub until the verus-prover writes the body: nothing is counted.
    let _ = account;
    let _ = room;
    Counting::Skip
}

/// Where a menu with a row of `quick` quick reactions above its `entries`
/// entries opens (D515).
///
/// - QR-8: on its first entry, so that `enter` never sends a reaction nobody
///   pointed at, and without any entry on the first quick reaction.
/// - QR-9: the function has no precondition and never panics.
pub fn menu_start(quick: usize, entries: usize) -> (r: MenuPlace)
    ensures
        r == spec_menu_start(quick, entries),
        // QR-8. No reaction is selected where there is an entry.
        entries > 0 ==> r == MenuPlace::Entry(0),
        entries == 0 && quick > 0 ==> r == MenuPlace::Quick(0),
        entries == 0 && quick == 0 ==> r == MenuPlace::Entry(0),
        // QR-8. A menu that has a place never opens outside it.
        quick > 0 || entries > 0 ==> spec_in_menu(r, quick, entries),
{
    // A stub until the verus-prover writes the body: always the first entry.
    let _ = quick;
    let _ = entries;
    MenuPlace::Entry(0)
}

/// The place a step leads to in a menu with a row of `quick` quick reactions
/// above its `entries` entries (D515).
///
/// - QR-8: left and right move within the row and stay at its ends, and change
///   nothing on an entry. Down goes round the entries and never into the row.
///   Up from the first entry leads into the row. From a place that is not in
///   the menu, any step leads to its start.
/// - QR-9: the function has no precondition, never panics and never overflows.
pub fn menu_step(at: MenuPlace, step: GridStep, quick: usize, entries: usize) -> (r: MenuPlace)
    ensures
        r == spec_menu_step(at, step, quick, entries),
        // QR-8. A menu that has a place never answers one outside it.
        quick > 0 || entries > 0 ==> spec_in_menu(r, quick, entries),
        // QR-8. Holding Down never selects a reaction.
        step is Down && entries > 0 ==> r is Entry,
        // QR-8. Only Up from the first entry leads from the entries into the
        // row, and to its first cell.
        at is Entry && spec_in_menu(at, quick, entries) ==> (r is Quick <==> step is Up && at
            == MenuPlace::Entry(0) && quick > 0),
        at is Entry && r is Quick ==> r == MenuPlace::Quick(0),
        // QR-8. Left and right never leave the row, nor an entry.
        (step is Left || step is Right) && spec_in_menu(at, quick, entries) ==> (r is Quick
            <==> at is Quick) && (at is Entry ==> r == at),
        // QR-8. From outside, to the first entry, or the first quick one.
        !spec_in_menu(at, quick, entries) && entries > 0 ==> r == MenuPlace::Entry(0),
        !spec_in_menu(at, quick, entries) && entries == 0 ==> r == if quick > 0 {
            MenuPlace::Quick(0)
        } else {
            MenuPlace::Entry(0)
        },
{
    // A stub until the verus-prover writes the body: no step moves.
    let _ = step;
    let _ = quick;
    let _ = entries;
    at
}

/// QR-1 and QR-2, by example. An entry that cannot be had keeps its place, one
/// that stands earlier is not shown again, and the most used pass over what is
/// in the list and over a repeat. Never more than six of them are offered, and
/// the ninth entry of a list does not count, so its reaction can be one.
pub proof fn lemma_qr1_and_qr2_by_example()
    ensures
        spec_offered(
            seq![Some(1u64), None, Some(2), Some(1)],
            seq![3u64, 2, 3, 4, 5],
            2,
            Seq::empty(),
        ) =~= seq![
            Offered { key: 1, nth: Some(1) },
            Offered { key: 2, nth: Some(3) },
            Offered { key: 3, nth: None },
            Offered { key: 4, nth: None },
        ],
        spec_offered(Seq::empty(), seq![1u64, 2, 3, 4, 5, 6, 7], 9, Seq::empty()) =~= Seq::new(
            6,
            |a: int| Offered { key: (a + 1) as u64, nth: None },
        ),
        spec_offered(Seq::empty(), seq![1u64, 2], 0, Seq::empty()).len() == 0,
        spec_offered(Seq::new(9, |i: int| Some((i + 1) as u64)), seq![8u64, 9], 3, Seq::empty())
            =~= Seq::new(
            8,
            |a: int| Offered { key: (a + 1) as u64, nth: Some((a + 1) as usize) },
        ).push(Offered { key: 9, nth: None }),
{
}

/// QR-3, by example: with one of the list or one of the most used hidden, the
/// others stay, and none comes in for it.
pub proof fn lemma_qr3_by_example()
    ensures
        spec_offered(seq![Some(1u64), Some(2)], seq![3u64, 4, 5], 2, seq![3u64]) =~= seq![
            Offered { key: 1, nth: Some(1) },
            Offered { key: 2, nth: Some(2) },
            Offered { key: 4, nth: None },
        ],
        spec_offered(seq![Some(1u64), Some(2)], seq![1u64, 4, 5], 1, seq![1u64]) =~= seq![
            Offered { key: 2, nth: Some(2) },
            Offered { key: 4, nth: None },
        ],
{
}

/// QR-3. Hiding brings nothing in: whatever is offered while some are hidden
/// is offered while none are, and only the hidden ones are missing.
pub proof fn lemma_qr3_hiding_brings_nothing_in(
    list: Seq<Option<u64>>,
    used: Seq<u64>,
    most: usize,
    hidden: Seq<u64>,
    one: Offered,
)
    ensures
        spec_offered(list, used, most, hidden).contains(one) <==> spec_offered(
            list,
            used,
            most,
            Seq::empty(),
        ).contains(one) && !hidden.contains(one.key),
{
}

/// QR-4. The keys and the buttons agree: what is offered with a place is what
/// the key of that place sends.
pub proof fn lemma_qr4_keys_send_what_is_offered(
    list: Seq<Option<u64>>,
    used: Seq<u64>,
    most: usize,
    hidden: Seq<u64>,
    a: int,
)
    requires
        0 <= a < spec_offered(list, used, most, hidden).len(),
    ensures
        ({
            let one = spec_offered(list, used, most, hidden)[a];
            one.nth matches Some(n) ==> spec_listed(list, n) == Some(one.key)
        }),
{
}

/// QR-4, by example: places are counted from 1 and as the user wrote them, an
/// entry that repeats another one still has its key, and the ninth has none.
pub proof fn lemma_qr4_by_example()
    ensures
        ({
            let list = seq![Some(1u64), None, Some(2), Some(1)];
            &&& spec_listed(list, 0) == None::<u64>
            &&& spec_listed(list, 1) == Some(1u64)
            &&& spec_listed(list, 2) == None::<u64>
            &&& spec_listed(list, 3) == Some(2u64)
            &&& spec_listed(list, 4) == Some(1u64)
            &&& spec_listed(list, 5) == None::<u64>
        }),
        ({
            let list = Seq::new(9, |i: int| Some((i + 1) as u64));
            spec_listed(list, 8) == Some(8u64) && spec_listed(list, 9) == None::<u64>
        }),
{
}

/// QR-5, by example, at its bounds.
pub proof fn lemma_qr5_by_example()
    ensures
        spec_well_kept(Seq::empty()),
        spec_well_kept(seq![Use { key: 5, count: 63 }, Use { key: 2, count: 1 }]),
        spec_well_kept(seq![Use { key: 5, count: 7 }, Use { key: 2, count: 7 }]),
        !spec_well_kept(seq![Use { key: 5, count: 64 }]),
        !spec_well_kept(seq![Use { key: 5, count: 0 }]),
        !spec_well_kept(seq![Use { key: 5, count: 1 }, Use { key: 2, count: 2 }]),
        !spec_well_kept(
            seq![Use { key: 5, count: 3 }, Use { key: 2, count: 2 }, Use { key: 5, count: 1 }],
        ),
        spec_well_kept(Seq::new(64, |i: int| Use { key: i as u64, count: 1 })),
        !spec_well_kept(Seq::new(65, |i: int| Use { key: i as u64, count: 1 })),
{
}

/// QR-6, by example: the reaction sent last goes before its equals and not
/// before one sent more often, and a new one stands before those sent once.
pub proof fn lemma_qr6_by_example()
    ensures
        ({
            let uses = seq![
                Use { key: 1, count: 4 },
                Use { key: 2, count: 3 },
                Use { key: 3, count: 2 },
                Use { key: 4, count: 1 },
            ];
            &&& spec_counted(uses, 3) =~= seq![
                Use { key: 1, count: 4 },
                Use { key: 3, count: 3 },
                Use { key: 2, count: 3 },
                Use { key: 4, count: 1 },
            ]
            &&& spec_counted(uses, 5) =~= seq![
                Use { key: 1, count: 4 },
                Use { key: 2, count: 3 },
                Use { key: 3, count: 2 },
                Use { key: 5, count: 1 },
                Use { key: 4, count: 1 },
            ]
        }),
        spec_counted(Seq::empty(), 5) =~= seq![Use { key: 5, count: 1 }],
{
}

/// QR-7, by example: the 64th time halves all counts, an odd one rounded up,
/// and the 63rd does not; and of 64 reactions sent twice the last gives way to
/// a new one, which stands behind all others, while one of them pushes nothing
/// out.
pub proof fn lemma_qr7_by_example()
    ensures
        spec_counted(
            seq![
                Use { key: 1, count: 63 },
                Use { key: 2, count: 63 },
                Use { key: 3, count: 2 },
                Use { key: 4, count: 1 },
            ],
            2,
        ) =~= seq![
            Use { key: 2, count: 32 },
            Use { key: 1, count: 32 },
            Use { key: 3, count: 1 },
            Use { key: 4, count: 1 },
        ],
        spec_counted(seq![Use { key: 1, count: 62 }, Use { key: 2, count: 1 }], 1) =~= seq![
            Use { key: 1, count: 63 },
            Use { key: 2, count: 1 },
        ],
        ({
            let full = Seq::new(64, |i: int| Use { key: i as u64, count: 2 });
            &&& spec_counted(full, 100) =~= full.take(63).push(Use { key: 100, count: 1 })
            &&& spec_counted(full, 63) =~= seq![Use { key: 63, count: 3 }] + full.take(63)
        }),
{
}

/// QR-8, by example: a menu of four quick reactions and three entries, one
/// without quick reactions and one of quick reactions alone.
pub proof fn lemma_qr8_by_example()
    ensures
        ({
            let go = |at: MenuPlace, step: GridStep| spec_menu_step(at, step, 4, 3);
            &&& go(MenuPlace::Entry(0), GridStep::Up) == MenuPlace::Quick(0)
            &&& go(MenuPlace::Entry(2), GridStep::Up) == MenuPlace::Entry(1)
            &&& go(MenuPlace::Entry(0), GridStep::Down) == MenuPlace::Entry(1)
            &&& go(MenuPlace::Entry(2), GridStep::Down) == MenuPlace::Entry(0)
            &&& go(MenuPlace::Entry(1), GridStep::Right) == MenuPlace::Entry(1)
            &&& go(MenuPlace::Quick(0), GridStep::Right) == MenuPlace::Quick(1)
            &&& go(MenuPlace::Quick(3), GridStep::Right) == MenuPlace::Quick(3)
            &&& go(MenuPlace::Quick(3), GridStep::Left) == MenuPlace::Quick(2)
            &&& go(MenuPlace::Quick(0), GridStep::Left) == MenuPlace::Quick(0)
            &&& go(MenuPlace::Quick(2), GridStep::Down) == MenuPlace::Entry(0)
            &&& go(MenuPlace::Quick(2), GridStep::Up) == MenuPlace::Entry(2)
            &&& go(MenuPlace::Quick(4), GridStep::Right) == MenuPlace::Entry(0)
            &&& go(MenuPlace::Entry(3), GridStep::Up) == MenuPlace::Entry(0)
        }),
        spec_menu_step(MenuPlace::Entry(0), GridStep::Up, 0, 3) == MenuPlace::Entry(2),
        spec_menu_step(MenuPlace::Quick(2), GridStep::Down, 4, 0) == MenuPlace::Quick(0),
        spec_menu_step(MenuPlace::Quick(2), GridStep::Up, 4, 0) == MenuPlace::Quick(0),
        spec_menu_step(MenuPlace::Quick(2), GridStep::Left, 4, 0) == MenuPlace::Quick(1),
{
}

/// QR-10, by example: a room with a value of its own counts nothing where the
/// account's is 0, a room at 0 costs the account no count, and where the
/// account's value stands for both the counts are kept or go.
pub proof fn lemma_qr10_by_example()
    ensures
        spec_counts_become(0, 3) == Counting::Forget,
        spec_counts_become(3, 0) == Counting::Skip,
        spec_counts_become(3, 1) == Counting::Count,
        spec_counts_become(1, 9) == Counting::Count,
        spec_counts_become(0, 0) == Counting::Forget,
        spec_counts_become(3, 3) == Counting::Count,
{
}

} // verus!
