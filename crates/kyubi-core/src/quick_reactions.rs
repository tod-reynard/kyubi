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

/// Whether `entry` stands among the first `until` entries of `list`.
fn stands_before(list: &[Option<u64>], until: usize, key: u64) -> (r: bool)
    requires
        until <= list@.len(),
    ensures
        r == list@.take(until as int).contains(Some(key)),
{
    let mut i: usize = 0;
    while i < until
        invariant
            i <= until <= list@.len(),
            forall|j: int| 0 <= j < i ==> list@[j] != Some(key),
        decreases until - i,
    {
        if list[i] == Some(key) {
            assert(list@.take(until as int)[i as int] == Some(key));
            return true;
        }
        i += 1;
    }
    false
}

/// QR-1. What the entry at `at` offers, unless an earlier one stands for the
/// same.
fn offered_at(list: &[Option<u64>], at: usize) -> (r: Option<Offered>)
    requires
        at < list@.len(),
    ensures
        r == if list@[at as int] is Some && !list@.take(at as int).contains(list@[at as int]) {
            Some(Offered { key: list@[at as int]->0, nth: Some((at + 1) as usize) })
        } else {
            None
        },
{
    let key = list[at]?;
    if stands_before(list, at, key) {
        None
    } else {
        Some(Offered { key, nth: Some(at + 1) })
    }
}

/// Whether `key` is offered in `all`.
fn is_offered(all: &[Offered], key: u64) -> (r: bool)
    ensures
        r == exists|a: int| 0 <= a < all@.len() && (#[trigger] all@[a]).key == key,
{
    let mut i: usize = 0;
    while i < all.len()
        invariant
            i <= all@.len(),
            forall|a: int| 0 <= a < i ==> (#[trigger] all@[a]).key != key,
        decreases all@.len() - i,
    {
        if all[i].key == key {
            return true;
        }
        i += 1;
    }
    false
}

/// Whether `keys` holds `key`.
fn holds(keys: &[u64], key: u64) -> (r: bool)
    ensures
        r == keys@.contains(key),
{
    let mut i: usize = 0;
    while i < keys.len()
        invariant
            i <= keys@.len(),
            forall|j: int| 0 <= j < i ==> keys@[j] != key,
        decreases keys@.len() - i,
    {
        if keys[i] == key {
            return true;
        }
        i += 1;
    }
    false
}

/// QR-1. What the user's list offers.
fn from_list(list: &[Option<u64>]) -> (all: Vec<Offered>)
    ensures
        all@ == spec_from_list(spec_counting(list@)),
{
    let count = if list.len() > LISTED {
        LISTED
    } else {
        list.len()
    };
    let ghost part = spec_counting(list@);
    let mut all: Vec<Offered> = Vec::new();
    let mut i: usize = 0;
    while i < count
        invariant
            i <= count == part.len() <= list@.len(),
            part == spec_counting(list@),
            all@ == spec_from_list(part.take(i as int)),
        decreases count - i,
    {
        proof {
            assert(part.take(i + 1).drop_last() =~= part.take(i as int));
            assert(list@.take(i as int) =~= part.take(i as int));
        }
        if let Some(one) = offered_at(list, i) {
            all.push(one);
        }
        i += 1;
    }
    assert(part.take(i as int) =~= part);
    all
}

/// QR-3. `all` without the hidden ones.
fn without_hidden(all: &[Offered], hidden: &[u64]) -> (left: Vec<Offered>)
    ensures
        left@ == all@.filter(|one: Offered| !hidden@.contains(one.key)),
{
    let mut left: Vec<Offered> = Vec::new();
    let mut i: usize = 0;
    while i < all.len()
        invariant
            i <= all@.len(),
            left@ == all@.take(i as int).filter(|one: Offered| !hidden@.contains(one.key)),
        decreases all@.len() - i,
    {
        proof {
            reveal(Seq::filter);
            assert(all@.take(i + 1).drop_last() =~= all@.take(i as int));
        }
        if !holds(hidden, all[i].key) {
            left.push(all[i]);
        }
        i += 1;
    }
    assert(all@.take(i as int) =~= all@);
    left
}

/// QR-1. What the walk over the list gives stands at its place.
proof fn lemma_from_list_places(part: Seq<Option<u64>>)
    requires
        part.len() <= LISTED,
    ensures
        spec_from_list(part).len() <= part.len(),
        forall|a: int|
            0 <= a < spec_from_list(part).len() ==> ((#[trigger] spec_from_list(
                part,
            )[a]).nth matches Some(n) && 1 <= n <= part.len() && part[n - 1] == Some(
                spec_from_list(part)[a].key,
            )),
    decreases part.len(),
{
    if part.len() > 0 {
        lemma_from_list_places(part.drop_last());
    }
}

/// QR-1. The walk over the list gives by place, and nothing twice.
proof fn lemma_from_list_in_order(part: Seq<Option<u64>>, a: int, b: int)
    requires
        part.len() <= LISTED,
        0 <= a < b < spec_from_list(part).len(),
    ensures
        spec_from_list(part)[a].key != spec_from_list(part)[b].key,
        spec_from_list(part)[a].nth->0 < spec_from_list(part)[b].nth->0,
    decreases part.len(),
{
    let rest = part.drop_last();
    let before = spec_from_list(rest);
    lemma_from_list_places(rest);
    if b < before.len() {
        lemma_from_list_in_order(rest, a, b);
    } else {
        assert(rest[before[a].nth->0 - 1] == Some(before[a].key));
    }
}

/// QR-1. Whatever stands in the list at `i` is given, under its first place,
/// which is the answer's.
proof fn lemma_from_list_has(part: Seq<Option<u64>>, i: int) -> (a: int)
    requires
        part.len() <= LISTED,
        0 <= i < part.len(),
        part[i] is Some,
    ensures
        0 <= a < spec_from_list(part).len(),
        spec_from_list(part)[a].key == part[i]->0,
        spec_from_list(part)[a].nth->0 - 1 <= i,
    decreases part.len(),
{
    let rest = part.drop_last();
    if i < rest.len() {
        lemma_from_list_has(rest, i)
    } else if rest.contains(part[i]) {
        let j = choose|j: int| 0 <= j < rest.len() && rest[j] == part[i];
        lemma_from_list_places(rest);
        lemma_from_list_has(rest, j)
    } else {
        spec_from_list(rest).len() as int
    }
}

/// QR-2. What stood before in the first of `used` still does with one more
/// behind them.
proof fn lemma_used_before_grows(used: Seq<u64>, p: u64, q: u64)
    requires
        used.len() > 0,
        spec_used_before(used.drop_last(), p, q),
    ensures
        spec_used_before(used, p, q),
{
    let rest = used.drop_last();
    let x = choose|x: int|
        0 <= x < rest.len() && #[trigger] rest[x] == p && forall|y: int|
            0 <= y < rest.len() && #[trigger] rest[y] == q ==> x < y;
    assert(used[x] == p);
    assert forall|y: int| 0 <= y < used.len() && #[trigger] used[y] == q implies x < y by {
        if y < rest.len() {
            assert(rest[y] == q);
        }
    }
}

/// QR-2. What the walk over the most used gives, place by place.
proof fn lemma_from_used(part: Seq<Option<u64>>, used: Seq<u64>, room: int)
    requires
        0 <= room,
    ensures
        ({
            let all = spec_from_used(part, used, room);
            &&& all.len() <= room
            &&& forall|a: int|
                0 <= a < all.len() ==> (#[trigger] all[a]).nth is None && used.contains(all[a].key)
                    && !part.contains(Some(all[a].key))
            &&& forall|a: int, b: int|
                #![trigger all[a], all[b]]
                0 <= a < b < all.len() ==> all[a].key != all[b].key && spec_used_before(
                    used,
                    all[a].key,
                    all[b].key,
                )
            &&& forall|x: int|
                0 <= x < used.len() && !part.contains(Some(#[trigger] used[x])) ==> all.contains(
                    Offered { key: used[x], nth: None },
                ) || (all.len() == room && forall|a: int|
                    0 <= a < all.len() ==> spec_used_before(used, (#[trigger] all[a]).key, used[x]))
        }),
    decreases used.len(),
{
    if used.len() > 0 {
        let rest = used.drop_last();
        let last = used.last();
        let one = Offered { key: last, nth: None };
        let before = spec_from_used(part, rest, room);
        let all = spec_from_used(part, used, room);
        lemma_from_used(part, rest, room);
        // Whatever was chosen before stood in `used` before this one, unless
        // this one is chosen too or was passed over for want of room.
        assert forall|a: int|
            0 <= a < before.len() && !part.contains(Some(last)) && !before.contains(
                one,
            ) implies spec_used_before(used, (#[trigger] before[a]).key, last) by {
            if rest.contains(last) {
                let x = choose|x: int| 0 <= x < rest.len() && rest[x] == last;
                assert(!part.contains(Some(rest[x])));
                assert(spec_used_before(rest, before[a].key, last));
                lemma_used_before_grows(used, before[a].key, last);
            } else {
                assert(rest.contains(before[a].key));
                let x = choose|x: int| 0 <= x < rest.len() && rest[x] == before[a].key;
                assert(used[x] == before[a].key);
                assert forall|y: int| 0 <= y < used.len() && #[trigger] used[y] == last implies x
                    < y by {
                    if y < rest.len() {
                        assert(rest[y] == last);
                    }
                }
            }
        }
        assert forall|a: int| 0 <= a < all.len() implies (#[trigger] all[a]).nth is None
            && used.contains(all[a].key) && !part.contains(Some(all[a].key)) by {
            if a < before.len() {
                assert(all[a] == before[a]);
                let x = choose|x: int| 0 <= x < rest.len() && rest[x] == before[a].key;
                assert(used[x] == before[a].key);
            } else {
                assert(used[used.len() - 1] == last);
            }
        }
        assert forall|a: int, b: int|
            #![trigger all[a], all[b]]
            0 <= a < b < all.len() implies all[a].key != all[b].key && spec_used_before(
            used,
            all[a].key,
            all[b].key,
        ) by {
            assert(all[a] == before[a]);
            if b < before.len() {
                assert(all[b] == before[b]);
                lemma_used_before_grows(used, all[a].key, all[b].key);
            } else {
                assert(before[a].nth is None);
            }
        }
        assert forall|x: int|
            0 <= x < used.len() && !part.contains(Some(#[trigger] used[x])) && !all.contains(
                Offered { key: used[x], nth: None },
            ) implies all.len() == room && forall|a: int|
            0 <= a < all.len() ==> spec_used_before(used, (#[trigger] all[a]).key, used[x]) by {
            assert(all.len() == before.len() || all[all.len() - 1] == one);
            assert forall|a: int| 0 <= a < before.len() implies all.contains(
                #[trigger] before[a],
            ) by {
                assert(all[a] == before[a]);
            }
            if x < rest.len() {
                assert(rest[x] == used[x]);
                assert forall|a: int| 0 <= a < all.len() implies spec_used_before(
                    used,
                    (#[trigger] all[a]).key,
                    used[x],
                ) by {
                    assert(all[a] == before[a]);
                    lemma_used_before_grows(used, all[a].key, used[x]);
                }
            }
        }
    }
}

/// What is offered while nothing is hidden, by the walks.
spec fn spec_all(list: Seq<Option<u64>>, used: Seq<u64>, most: usize) -> Seq<Offered> {
    let part = spec_counting(list);
    spec_from_list(part) + spec_from_used(part, used, spec_room(most))
}

/// QR-1 and QR-2. What stands in the part of the list that counts, in the terms
/// of the part.
proof fn lemma_stands_in_part(list: Seq<Option<u64>>, key: u64)
    ensures
        forall|i: int| #[trigger]
            spec_stands_at(list, key, i) <==> 0 <= i < spec_counting(list).len() && spec_counting(
                list,
            )[i] == Some(key),
        spec_counting(list).contains(Some(key)) <==> exists|i: int| #[trigger]
            spec_stands_at(list, key, i),
{
    let part = spec_counting(list);
    if part.contains(Some(key)) {
        let i = choose|i: int| 0 <= i < part.len() && part[i] == Some(key);
        assert(spec_stands_at(list, key, i));
    }
    if exists|i: int| #[trigger] spec_stands_at(list, key, i) {
        let i = choose|i: int| #[trigger] spec_stands_at(list, key, i);
        assert(part[i] == Some(key));
    }
}

/// QR-1 and QR-2. What is offered at the place `a`, seen alone.
proof fn lemma_one_chosen(list: Seq<Option<u64>>, used: Seq<u64>, most: usize, a: int)
    requires
        0 <= a < spec_all(list, used, most).len(),
    ensures
        ({
            let one = spec_all(list, used, most)[a];
            &&& one.nth is Some <==> a < spec_from_list(spec_counting(list)).len()
            &&& one.nth matches Some(n) ==> n >= 1 && spec_stands_at(list, one.key, n - 1)
            &&& one.nth is None ==> used.contains(one.key) && forall|i: int|
                !#[trigger] spec_stands_at(list, one.key, i)
        }),
{
    let part = spec_counting(list);
    let first = spec_from_list(part);
    let second = spec_from_used(part, used, spec_room(most));
    let one = spec_all(list, used, most)[a];
    lemma_from_list_places(part);
    lemma_from_used(part, used, spec_room(most));
    lemma_stands_in_part(list, one.key);
    if a < first.len() {
        assert(one == first[a]);
    } else {
        assert(one == second[a - first.len()]);
    }
}

/// QR-1 and QR-2. What is offered at two places, seen together.
proof fn lemma_two_chosen(list: Seq<Option<u64>>, used: Seq<u64>, most: usize, a: int, b: int)
    requires
        0 <= a < b < spec_all(list, used, most).len(),
    ensures
        ({
            let one = spec_all(list, used, most)[a];
            let other = spec_all(list, used, most)[b];
            &&& one.key != other.key
            &&& match (one.nth, other.nth) {
                (Some(m), Some(n)) => m < n,
                (Some(_), None) => true,
                (None, Some(_)) => false,
                (None, None) => spec_used_before(used, one.key, other.key),
            }
        }),
{
    let part = spec_counting(list);
    let first = spec_from_list(part);
    let second = spec_from_used(part, used, spec_room(most));
    let all = spec_all(list, used, most);
    lemma_from_used(part, used, spec_room(most));
    lemma_one_chosen(list, used, most, a);
    lemma_one_chosen(list, used, most, b);
    if b < first.len() {
        lemma_from_list_places(part);
        lemma_from_list_in_order(part, a, b);
        assert(all[a] == first[a] && all[b] == first[b]);
    } else if a >= first.len() {
        assert(all[a] == second[a - first.len()] && all[b] == second[b - first.len()]);
    }
}

/// QR-1. Whatever stands in the list at `i` is offered under its first place.
proof fn lemma_listed_is_chosen(
    list: Seq<Option<u64>>,
    used: Seq<u64>,
    most: usize,
    key: u64,
    i: int,
)
    requires
        spec_stands_at(list, key, i),
    ensures
        exists|a: int|
            0 <= a < spec_all(list, used, most).len() && (#[trigger] spec_all(
                list,
                used,
                most,
            )[a]).key == key && (spec_all(list, used, most)[a].nth matches Some(n) && n - 1 <= i),
{
    let part = spec_counting(list);
    let first = spec_from_list(part);
    lemma_from_list_places(part);
    let a = lemma_from_list_has(part, i);
    assert(spec_all(list, used, most)[a] == first[a]);
}

/// QR-2. One of the most used that is not in the list is offered, or those
/// used more fill the room.
proof fn lemma_used_is_chosen(list: Seq<Option<u64>>, used: Seq<u64>, most: usize, x: int)
    requires
        0 <= x < used.len(),
        forall|i: int| !#[trigger] spec_stands_at(list, used[x], i),
    ensures
        (exists|a: int|
            0 <= a < spec_all(list, used, most).len() && (#[trigger] spec_all(
                list,
                used,
                most,
            )[a]).key == used[x]) || spec_is_full(
            spec_all(list, used, most),
            used,
            spec_room(most),
            used[x],
        ),
{
    let part = spec_counting(list);
    let first = spec_from_list(part);
    let second = spec_from_used(part, used, spec_room(most));
    let all = spec_all(list, used, most);
    let one = Offered { key: used[x], nth: None };
    lemma_from_used(part, used, spec_room(most));
    lemma_stands_in_part(list, used[x]);
    if second.contains(one) {
        let a = choose|a: int| 0 <= a < second.len() && second[a] == one;
        assert(all[first.len() + a].key == used[x]);
    } else {
        assert forall|a: int| all.len() - spec_room(most) <= a < all.len() implies (
        #[trigger] all[a]).nth is None && spec_used_before(used, all[a].key, used[x]) by {
            assert(all[a] == second[a - first.len()]);
        }
    }
}

/// QR-2. Behind the list's come no more than there is room for.
proof fn lemma_no_more_than_the_room(list: Seq<Option<u64>>, used: Seq<u64>, most: usize)
    ensures
        spec_all(list, used, most).len() <= spec_from_list(spec_counting(list)).len() + spec_room(
            most,
        ),
{
    lemma_from_used(spec_counting(list), used, spec_room(most));
}

/// QR-1 and QR-2. The walks choose as the clauses on the list and on `used`
/// say.
proof fn lemma_all_is_chosen(list: Seq<Option<u64>>, used: Seq<u64>, most: usize)
    ensures
        spec_chosen(list, used, most, spec_all(list, used, most)),
{
    hide(spec_all);
    hide(spec_stands_at);
    hide(spec_used_before);
    hide(spec_is_full);
    let all = spec_all(list, used, most);
    let first = spec_from_list(spec_counting(list));
    lemma_no_more_than_the_room(list, used, most);
    assert forall|a: int| 0 <= a < all.len() implies (#[trigger] all[a]).nth is Some <==> a
        < first.len() by {
        lemma_one_chosen(list, used, most, a);
    }
    assert forall|a: int| 0 <= a < all.len() implies ((#[trigger] all[a]).nth matches Some(n)
        ==> spec_stands_at(list, all[a].key, n - 1)) by {
        lemma_one_chosen(list, used, most, a);
    }
    assert forall|a: int|
        0 <= a < all.len() && (#[trigger] all[a]).nth is None implies used.contains(all[a].key)
        && forall|i: int| !#[trigger] spec_stands_at(list, all[a].key, i) by {
        lemma_one_chosen(list, used, most, a);
    }
    assert forall|a: int, b: int|
        #![trigger all[a], all[b]]
        0 <= a < b < all.len() implies all[a].key != all[b].key && match (all[a].nth, all[b].nth) {
        (Some(m), Some(n)) => m < n,
        (Some(_), None) => true,
        (None, Some(_)) => false,
        (None, None) => spec_used_before(used, all[a].key, all[b].key),
    } by {
        lemma_two_chosen(list, used, most, a, b);
    }
    assert forall|key: u64, i: int| #[trigger] spec_stands_at(list, key, i) implies exists|a: int|
        0 <= a < all.len() && (#[trigger] all[a]).key == key && (all[a].nth matches Some(n) && n - 1
            <= i) by {
        lemma_listed_is_chosen(list, used, most, key, i);
    }
    assert forall|x: int|
        0 <= x < used.len() && (forall|i: int|
            !#[trigger] spec_stands_at(list, used[x], i)) implies (exists|a: int|
        0 <= a < all.len() && (#[trigger] all[a]).key == used[x]) || spec_is_full(
        all,
        used,
        spec_room(most),
        #[trigger] used[x],
    ) by {
        lemma_used_is_chosen(list, used, most, x);
    }
}

/// Where the one at `a` of what a filter leaves stood before it.
spec fn spec_filter_place<T>(all: Seq<T>, stays: spec_fn(T) -> bool, a: int) -> int
    decreases all.len(),
{
    if all.len() == 0 {
        0
    } else if a < all.drop_last().filter(stays).len() {
        spec_filter_place(all.drop_last(), stays, a)
    } else {
        all.len() - 1
    }
}

/// What a filter leaves stood at that place, and the order is the same.
proof fn lemma_filter_place<T>(all: Seq<T>, stays: spec_fn(T) -> bool, a: int)
    requires
        0 <= a < all.filter(stays).len(),
    ensures
        0 <= spec_filter_place(all, stays, a) < all.len(),
        all[spec_filter_place(all, stays, a)] == all.filter(stays)[a],
        stays(all.filter(stays)[a]),
        a > 0 ==> spec_filter_place(all, stays, a - 1) < spec_filter_place(all, stays, a),
    decreases all.len(),
{
    reveal(Seq::filter);
    let front = all.drop_last();
    if a < front.filter(stays).len() {
        lemma_filter_place(front, stays, a);
    } else if a > 0 {
        lemma_filter_place(front, stays, a - 1);
    }
}

/// Of two that a filter leaves, the first stood before the second.
proof fn lemma_filter_order<T>(all: Seq<T>, stays: spec_fn(T) -> bool, a: int, b: int)
    requires
        0 <= a < b < all.filter(stays).len(),
    ensures
        spec_filter_place(all, stays, a) < spec_filter_place(all, stays, b),
    decreases b,
{
    lemma_filter_place(all, stays, b);
    if a < b - 1 {
        lemma_filter_order(all, stays, a, b - 1);
    }
}

/// QR-3. A filter that keeps all but the hidden ones leaves what the clauses
/// on `all` say.
proof fn lemma_filter_is_left(all: Seq<Offered>, hidden: Seq<u64>, stays: spec_fn(Offered) -> bool)
    requires
        forall|one: Offered| #[trigger] stays(one) == !hidden.contains(one.key),
    ensures
        spec_left(all, hidden, all.filter(stays)),
{
    let r = all.filter(stays);
    let place = |a: int| spec_filter_place(all, stays, a);
    assert forall|a: int| 0 <= a < r.len() implies 0 <= #[trigger] place(a) < all.len()
        && all[place(a)] == r[a] && stays(r[a]) by {
        lemma_filter_place(all, stays, a);
    }
    assert forall|a: int| 0 <= a < r.len() implies all[place(a)] == #[trigger] r[a] by {}
    assert forall|a: int, b: int| 0 <= a < b < r.len() implies #[trigger] place(a)
        < #[trigger] place(b) by {
        lemma_filter_order(all, stays, a, b);
    }
    assert forall|one: Offered| #[trigger]
        r.contains(one) <==> all.contains(one) && !hidden.contains(one.key) by {
        if r.contains(one) {
            let a = choose|a: int| 0 <= a < r.len() && r[a] == one;
            assert(all[place(a)] == one);
        }
        if all.contains(one) && stays(one) {
            let x = choose|x: int| 0 <= x < all.len() && all[x] == one;
            all.lemma_filter_contains(stays, x);
        }
    }
    // The clause on the order names two of `r` only behind two of `all`, so the
    // solver needs two of those to begin with: the outermost.
    if r.len() > 1 {
        assert(place(0) < place(r.len() - 1));
        assert(all[place(0)] == r[0]);
        assert(all[place(r.len() - 1)] == r[r.len() - 1]);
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
    let mut all = from_list(list);
    let first = all.len();
    let room = if most > MOST_USED {
        MOST_USED
    } else {
        most
    };
    let ghost part = spec_counting(list@);
    let ghost before = all@;
    proof {
        lemma_from_list_places(part);
        assert forall|a: int| 0 <= a < before.len() implies part.contains(
            Some((#[trigger] before[a]).key),
        ) by {
            assert(part[before[a].nth->0 - 1] == Some(before[a].key));
        }
    }
    let mut i: usize = 0;
    while i < used.len()
        invariant
            i <= used@.len(),
            first == before.len() <= LISTED,
            room == spec_room(most) <= MOST_USED,
            all@ == before + spec_from_used(part, used@.take(i as int), room as int),
            forall|a: int|
                0 <= a < before.len() ==> part.contains(Some((#[trigger] before[a]).key)),
            before == spec_from_list(part),
            part.len() <= LISTED,
        decreases used@.len() - i,
    {
        let key = used[i];
        let ghost taken = spec_from_used(part, used@.take(i as int), room as int);
        proof {
            let one = Offered { key, nth: None };
            assert(used@.take(i + 1).drop_last() =~= used@.take(i as int));
            lemma_from_used(part, used@.take(i as int), room as int);
            if part.contains(Some(key)) {
                let j = choose|j: int| 0 <= j < part.len() && part[j] == Some(key);
                let a = lemma_from_list_has(part, j);
                assert(all@[a].key == key);
            }
            if taken.contains(one) {
                let a = choose|a: int| 0 <= a < taken.len() && taken[a] == one;
                assert(all@[first + a].key == key);
            }
        }
        if all.len() - first < room && !is_offered(&all, key) {
            all.push(Offered { key, nth: None });
        }
        i += 1;
    }
    let left = without_hidden(&all, hidden);
    proof {
        assert(used@.take(i as int) =~= used@);
        lemma_all_is_chosen(list@, used@, most);
        lemma_filter_is_left(all@, hidden@, |one: Offered| !hidden@.contains(one.key));
    }
    left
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
    if nth == 0 || nth > LISTED || nth > list.len() {
        None
    } else {
        list[nth - 1]
    }
}

/// Whether `key` stands among the first `until` of `uses`.
fn counted_before(uses: &[Use], until: usize, key: u64) -> (r: bool)
    requires
        until <= uses@.len(),
    ensures
        r == exists|i: int| 0 <= i < until && (#[trigger] uses@[i]).key == key,
{
    let mut i: usize = 0;
    while i < until
        invariant
            i <= until <= uses@.len(),
            forall|j: int| 0 <= j < i ==> (#[trigger] uses@[j]).key != key,
        decreases until - i,
    {
        if uses[i].key == key {
            return true;
        }
        i += 1;
    }
    false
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
    if uses.len() > KEPT {
        return false;
    }
    let mut i: usize = 0;
    while i < uses.len()
        invariant
            i <= uses@.len() <= KEPT,
            spec_well_kept(uses@.take(i as int)),
        decreases uses@.len() - i,
    {
        let one = uses[i];
        let ghost front = uses@.take(i as int);
        proof {
            assert(forall|j: int| 0 <= j < i ==> front[j] == #[trigger] uses@[j]);
        }
        if one.count < 1 || one.count >= AGES_AT || (i > 0 && uses[i - 1].count < one.count)
            || counted_before(uses, i, one.key) {
            return false;
        }
        proof {
            assert(uses@.take(i + 1) =~= front.push(one));
            assert(i > 0 ==> front[i - 1].count >= one.count);
        }
        i += 1;
    }
    assert(uses@.take(i as int) =~= uses@);
    true
}

/// `uses` without `key`, and how often that was sent.
fn split_off(uses: &[Use], key: u64) -> (r: (Vec<Use>, u32))
    ensures
        r.0@ == uses@.filter(|one: Use| one.key != key),
        r.1 == spec_count_of(uses@, key),
{
    let mut others: Vec<Use> = Vec::new();
    let mut count: u32 = 0;
    let mut i: usize = 0;
    while i < uses.len()
        invariant
            i <= uses@.len(),
            others@ == uses@.take(i as int).filter(|one: Use| one.key != key),
            count == spec_count_of(uses@.take(i as int), key),
        decreases uses@.len() - i,
    {
        proof {
            reveal(Seq::filter);
            assert(uses@.take(i + 1).drop_last() =~= uses@.take(i as int));
        }
        if uses[i].key == key {
            count = uses[i].count;
        } else {
            others.push(uses[i]);
        }
        i += 1;
    }
    assert(uses@.take(i as int) =~= uses@);
    (others, count)
}

/// QR-6. Where one sent `count` times goes in `rest`: before all at the end
/// that were sent as often or less.
fn place_for(rest: &[Use], count: u32) -> (at: usize)
    ensures
        spec_is_place(rest@, count, at as int),
{
    let mut at = rest.len();
    while at > 0 && rest[at - 1].count <= count
        invariant
            at <= rest@.len(),
            forall|a: int| at <= a < rest@.len() ==> (#[trigger] rest@[a]).count <= count,
        decreases at,
    {
        at -= 1;
    }
    at
}

/// QR-7. `uses` with every count halved, rounded up.
fn halved(uses: &[Use]) -> (r: Vec<Use>)
    ensures
        r@ == spec_halved(uses@),
{
    let mut r: Vec<Use> = Vec::new();
    let mut i: usize = 0;
    while i < uses.len()
        invariant
            i <= uses@.len(),
            r@ =~= spec_halved(uses@).take(i as int),
        decreases uses@.len() - i,
    {
        let one = uses[i];
        r.push(Use { key: one.key, count: one.count - one.count / 2 });
        i += 1;
    }
    assert(spec_halved(uses@).take(i as int) =~= spec_halved(uses@));
    r
}

/// QR-6. Whether `at` is behind all of `rest` that were sent more often than
/// `count` and before the others at its end.
spec fn spec_is_place(rest: Seq<Use>, count: u32, at: int) -> bool {
    &&& 0 <= at <= rest.len()
    &&& at > 0 ==> rest[at - 1].count > count
    &&& forall|a: int| at <= a < rest.len() ==> (#[trigger] rest[a]).count <= count
}

/// QR-6. The walk from the end puts the reaction in at that place.
proof fn lemma_put_is_insert(rest: Seq<Use>, one: Use, at: int)
    requires
        spec_is_place(rest, one.count, at),
    ensures
        spec_put(rest, one) == rest.insert(at, one),
    decreases rest.len(),
{
    if at < rest.len() {
        lemma_put_is_insert(rest.drop_last(), one, at);
        assert(rest.drop_last().insert(at, one).push(rest.last()) =~= rest.insert(at, one));
    } else {
        assert(rest.push(one) =~= rest.insert(at, one));
    }
}

/// QR-6. Where `key` is not in `uses`, the others are all of them, and it was
/// never sent.
proof fn lemma_others_of_a_new_one(uses: Seq<Use>, key: u64)
    requires
        !spec_is_counted(uses, key),
    ensures
        uses.filter(|one: Use| one.key != key) == uses,
        spec_count_of(uses, key) == 0,
    decreases uses.len(),
{
    reveal(Seq::filter);
    if uses.len() > 0 {
        let front = uses.drop_last();
        assert(uses[uses.len() - 1].key != key);
        assert forall|i: int| 0 <= i < front.len() implies (#[trigger] front[i]).key != key by {
            assert(uses[i] == front[i]);
        }
        lemma_others_of_a_new_one(front, key);
        assert(front.push(uses.last()) =~= uses);
    }
}

/// QR-6. Where `key` stands at `k` alone, the others are all but that one, and
/// it was sent as often as that says.
proof fn lemma_others_of_a_known_one(uses: Seq<Use>, key: u64, k: int)
    requires
        0 <= k < uses.len(),
        uses[k].key == key,
        forall|i: int| 0 <= i < uses.len() && i != k ==> (#[trigger] uses[i]).key != key,
    ensures
        uses.filter(|one: Use| one.key != key) == uses.remove(k),
        spec_count_of(uses, key) == uses[k].count,
    decreases uses.len(),
{
    reveal(Seq::filter);
    let front = uses.drop_last();
    if k == uses.len() - 1 {
        lemma_others_of_a_new_one(front, key);
        assert(front =~= uses.remove(k));
    } else {
        assert(uses[uses.len() - 1].key != key);
        lemma_others_of_a_known_one(front, key, k);
        assert(front.remove(k).push(uses.last()) =~= uses.remove(k));
    }
}

/// QR-6 and QR-7. The counts after `key` was sent once more, by places: it
/// stood at `k`, or nowhere where `k` is below 0, and goes to `at`.
spec fn spec_counted_at(uses: Seq<Use>, key: u64, k: int, at: int) -> Seq<Use> {
    let count = spec_next(uses, k);
    let all = spec_rest(uses, k).insert(at, Use { key, count });
    if count >= AGES_AT {
        spec_halved(all)
    } else {
        all
    }
}

/// QR-6. The new count of the reaction at `k`, or of a new one.
spec fn spec_next(uses: Seq<Use>, k: int) -> u32 {
    if k < 0 {
        1
    } else {
        (uses[k].count + 1) as u32
    }
}

/// QR-7. All but the reaction at `k`, or for a new one all that stay.
spec fn spec_rest(uses: Seq<Use>, k: int) -> Seq<Use> {
    if k >= 0 {
        uses.remove(k)
    } else if uses.len() >= KEPT {
        uses.drop_last()
    } else {
        uses
    }
}

/// Whether `key` stands at `k` in `uses`, or nowhere and `k` is below 0.
spec fn spec_stood_at(uses: Seq<Use>, key: u64, k: int) -> bool {
    if k < 0 {
        !spec_is_counted(uses, key)
    } else {
        k < uses.len() && uses[k].key == key
    }
}

/// QR-6 and QR-7. The walks, put into places.
proof fn lemma_counted_at(uses: Seq<Use>, key: u64, k: int, at: int)
    requires
        spec_well_kept(uses),
        spec_stood_at(uses, key, k),
        spec_is_place(spec_rest(uses, k), spec_next(uses, k), at),
    ensures
        spec_counted(uses, key) == spec_counted_at(uses, key, k, at),
{
    if k < 0 {
        lemma_others_of_a_new_one(uses, key);
    } else {
        lemma_others_of_a_known_one(uses, key, k);
    }
    lemma_put_is_insert(spec_rest(uses, k), Use { key, count: spec_next(uses, k) }, at);
}

/// Where the reaction at `b` of `spec_rest` stood.
spec fn spec_from(k: int, b: int) -> int {
    if 0 <= k <= b {
        b + 1
    } else {
        b
    }
}

/// Where the reaction at `a` of `spec_counted_at` stood, for any but the one
/// that was sent.
spec fn spec_source(k: int, at: int, a: int) -> int {
    spec_from(
        k,
        if a < at {
            a
        } else {
            a - 1
        },
    )
}

/// QR-6. The result has a place for the reaction that was sent.
proof fn lemma_all_have_a_place(uses: Seq<Use>, key: u64, k: int, at: int)
    requires
        spec_is_place(spec_rest(uses, k), spec_next(uses, k), at),
    ensures
        0 <= at < spec_counted_at(uses, key, k, at).len(),
{
}

/// QR-6. The new count is one more than before.
proof fn lemma_next(uses: Seq<Use>, key: u64, k: int)
    requires
        spec_well_kept(uses),
        spec_stood_at(uses, key, k),
    ensures
        spec_is_next(uses, key, spec_next(uses, k) as int),
{
    if spec_is_counted(uses, key) {
        assert(uses[k].count + 1 == spec_next(uses, k));
    }
}

/// QR-6 and QR-7. What stands at each place after the count, and where it stood.
proof fn lemma_source(uses: Seq<Use>, key: u64, k: int, at: int, a: int)
    requires
        spec_well_kept(uses),
        spec_stood_at(uses, key, k),
        spec_is_place(spec_rest(uses, k), spec_next(uses, k), at),
        0 <= a < spec_counted_at(uses, key, k, at).len(),
    ensures
        ({
            let n = spec_next(uses, k) as int;
            let now = spec_counted_at(uses, key, k, at)[a];
            let i = spec_source(k, at, a);
            if a == at {
                now.key == key && spec_is_aged(n, n, now.count as int)
            } else {
                &&& 0 <= i < uses.len()
                &&& uses[i].key == now.key
                &&& now.key != key
                &&& spec_is_aged(n, uses[i].count as int, now.count as int)
                &&& a > at <==> uses[i].count <= n
            }
        }),
{
    let rest = spec_rest(uses, k);
    if a != at {
        let b = if a < at {
            a
        } else {
            a - 1
        };
        assert(rest[b] == uses[spec_from(k, b)]);
        if a < at {
            assert(rest[at - 1] == uses[spec_from(k, at - 1)]);
            assert(spec_from(k, b) <= spec_from(k, at - 1));
        }
    }
}

/// QR-5. The result is well kept.
proof fn lemma_places_are_well_kept(uses: Seq<Use>, key: u64, k: int, at: int)
    requires
        spec_well_kept(uses),
        spec_stood_at(uses, key, k),
        spec_is_place(spec_rest(uses, k), spec_next(uses, k), at),
    ensures
        spec_well_kept(spec_counted_at(uses, key, k, at)),
{
    let r = spec_counted_at(uses, key, k, at);
    assert forall|a: int| 0 <= a < r.len() implies 1 <= (#[trigger] r[a]).count < AGES_AT by {
        lemma_source(uses, key, k, at, a);
    }
    assert forall|a: int, b: int| #![trigger r[a], r[b]] 0 <= a < b < r.len() implies r[a].key
        != r[b].key && r[a].count >= r[b].count by {
        lemma_source(uses, key, k, at, a);
        lemma_source(uses, key, k, at, b);
        if a != at && b != at {
            assert(uses[spec_source(k, at, a)].count >= uses[spec_source(k, at, b)].count);
        }
    }
}

/// QR-7. Which of the others the result has.
proof fn lemma_places_keep_the_others(uses: Seq<Use>, key: u64, k: int, at: int, i: int)
    requires
        spec_well_kept(uses),
        spec_stood_at(uses, key, k),
        spec_is_place(spec_rest(uses, k), spec_next(uses, k), at),
        0 <= i < uses.len(),
        uses[i].key != key,
    ensures
        spec_is_counted(spec_counted_at(uses, key, k, at), uses[i].key) <==> i + 1 < KEPT
            || spec_is_counted(uses, key),
{
    let rest = spec_rest(uses, k);
    let r = spec_counted_at(uses, key, k, at);
    if k >= 0 || i + 1 < KEPT {
        let b = if 0 <= k < i {
            i - 1
        } else {
            i
        };
        assert(rest[b] == uses[i]);
        let a = if b < at {
            b
        } else {
            b + 1
        };
        assert(r[a].key == uses[i].key);
    } else if spec_is_counted(r, uses[i].key) {
        let a = choose|a: int| 0 <= a < r.len() && (#[trigger] r[a]).key == uses[i].key;
        lemma_source(uses, key, k, at, a);
        assert(uses[spec_source(k, at, a)].key == uses[i].key);
    }
}

/// QR-6 and QR-7. The places meet the clauses on the counts.
proof fn lemma_places_are_counts(uses: Seq<Use>, key: u64, k: int, at: int)
    requires
        spec_well_kept(uses),
        spec_stood_at(uses, key, k),
        spec_is_place(spec_rest(uses, k), spec_next(uses, k), at),
    ensures
        spec_is_next(uses, key, spec_next(uses, k) as int),
        spec_counts(uses, key, spec_next(uses, k) as int, spec_counted_at(uses, key, k, at), at),
{
    hide(spec_well_kept);
    hide(spec_is_place);
    hide(spec_counted_at);
    let n = spec_next(uses, k) as int;
    let r = spec_counted_at(uses, key, k, at);
    lemma_all_have_a_place(uses, key, k, at);
    lemma_next(uses, key, k);
    lemma_source(uses, key, k, at, at);
    assert forall|i: int| 0 <= i < uses.len() && (#[trigger] uses[i]).key != key implies (
    spec_is_counted(r, uses[i].key) <==> i + 1 < KEPT || spec_is_counted(uses, key)) by {
        lemma_places_keep_the_others(uses, key, k, at, i);
    }
    assert forall|a: int| 0 <= a < r.len() && a != at implies exists|i: int|
        0 <= i < uses.len() && (#[trigger] uses[i]).key == (#[trigger] r[a]).key && spec_is_aged(
            n,
            uses[i].count as int,
            r[a].count as int,
        ) && (a > at <==> uses[i].count <= n) by {
        lemma_source(uses, key, k, at, a);
        assert(uses[spec_source(k, at, a)].key == r[a].key);
    }
    assert forall|a: int| 0 <= a < r.len() && a != at implies 0 <= spec_source(k, at, a)
        < uses.len() && uses[spec_source(k, at, a)].key == (#[trigger] r[a]).key by {
        lemma_source(uses, key, k, at, a);
    }
    // The clause on the order names two of `r` only behind two of `uses`, so
    // the solver needs two of those to begin with: the outermost.
    if r.len() > 2 {
        let first: int = if at == 0 {
            1
        } else {
            0
        };
        let last = if at == r.len() - 1 {
            r.len() - 2
        } else {
            r.len() - 1
        };
        assert(uses[spec_source(k, at, first)].key == r[first].key);
        assert(uses[spec_source(k, at, last)].key == r[last].key);
    }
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
    if !well_kept(uses) {
        return vec![Use { key, count: 1 }];
    }
    let ghost k = if spec_is_counted(uses@, key) {
        choose|k: int| 0 <= k < uses@.len() && (#[trigger] uses@[k]).key == key
    } else {
        -1
    };
    proof {
        if k < 0 {
            lemma_others_of_a_new_one(uses@, key);
        } else {
            lemma_others_of_a_known_one(uses@, key, k);
        }
    }
    let (mut all, before) = split_off(uses, key);
    if all.len() >= KEPT {
        all.pop();
    }
    assert(all@ =~= spec_rest(uses@, k));
    let count = before + 1;
    let at = place_for(&all, count);
    proof {
        lemma_counted_at(uses@, key, k, at as int);
        lemma_places_are_well_kept(uses@, key, k, at as int);
        lemma_places_are_counts(uses@, key, k, at as int);
    }
    all.insert(at, Use { key, count });
    if count >= AGES_AT {
        halved(&all)
    } else {
        all
    }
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
    if account == 0 {
        Counting::Forget
    } else if room == 0 {
        Counting::Skip
    } else {
        Counting::Count
    }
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
    if entries == 0 && quick > 0 {
        MenuPlace::Quick(0)
    } else {
        MenuPlace::Entry(0)
    }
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
    match at {
        MenuPlace::Quick(q) if q < quick => match step {
            GridStep::Left => MenuPlace::Quick(
                if q > 0 {
                    q - 1
                } else {
                    q
                },
            ),
            GridStep::Right => MenuPlace::Quick(
                if q < quick - 1 {
                    q + 1
                } else {
                    q
                },
            ),
            GridStep::Up if entries > 0 => MenuPlace::Entry(entries - 1),
            GridStep::Up => MenuPlace::Quick(0),
            GridStep::Down => menu_start(quick, entries),
        },
        MenuPlace::Entry(e) if e < entries => match step {
            GridStep::Left | GridStep::Right => at,
            GridStep::Up if e > 0 => MenuPlace::Entry(e - 1),
            GridStep::Up if quick > 0 => MenuPlace::Quick(0),
            GridStep::Up => MenuPlace::Entry(entries - 1),
            GridStep::Down if e < entries - 1 => MenuPlace::Entry(e + 1),
            GridStep::Down => MenuPlace::Entry(0),
        },
        _ => menu_start(quick, entries),
    }
}

/// QR-1. The walk over the list, one entry further.
proof fn lemma_list_step(part: Seq<Option<u64>>, entry: Option<u64>)
    ensures
        spec_from_list(part.push(entry)) == if entry is Some && !part.contains(entry) {
            spec_from_list(part).push(
                Offered { key: entry->0, nth: Some((part.len() + 1) as usize) },
            )
        } else {
            spec_from_list(part)
        },
{
    assert(part.push(entry).drop_last() =~= part);
}

/// QR-2. The walk over the most used, one further.
proof fn lemma_used_step(part: Seq<Option<u64>>, used: Seq<u64>, room: int, key: u64)
    ensures
        ({
            let before = spec_from_used(part, used, room);
            let one = Offered { key, nth: None };
            spec_from_used(part, used.push(key), room) == if before.len() < room && !part.contains(
                Some(key),
            ) && !before.contains(one) {
                before.push(one)
            } else {
                before
            }
        }),
{
    assert(used.push(key).drop_last() =~= used);
}

/// QR-3. The filter, one further.
proof fn lemma_filter_step<T>(all: Seq<T>, one: T, stays: spec_fn(T) -> bool)
    ensures
        all.push(one).filter(stays) == if stays(one) {
            all.filter(stays).push(one)
        } else {
            all.filter(stays)
        },
{
    reveal(Seq::filter);
    assert(all.push(one).drop_last() =~= all);
}

/// QR-3. With nothing hidden, all are offered.
proof fn lemma_nothing_hidden(list: Seq<Option<u64>>, used: Seq<u64>, most: usize)
    ensures
        spec_offered(list, used, most, Seq::empty()) == spec_all(list, used, most),
{
    lemma_all_stay(
        spec_all(list, used, most),
        |one: Offered| !Seq::<u64>::empty().contains(one.key),
    );
}

/// A filter that every one meets leaves all.
proof fn lemma_all_stay<T>(all: Seq<T>, stays: spec_fn(T) -> bool)
    requires
        forall|a: int| 0 <= a < all.len() ==> stays(#[trigger] all[a]),
    ensures
        all.filter(stays) == all,
    decreases all.len(),
{
    reveal(Seq::filter);
    if all.len() > 0 {
        let front = all.drop_last();
        assert forall|a: int| 0 <= a < front.len() implies stays(#[trigger] front[a]) by {
            assert(front[a] == all[a]);
        }
        lemma_all_stay(front, stays);
        assert(stays(all[all.len() - 1]));
        assert(front.push(all.last()) =~= all);
    }
}

/// QR-1. A list of 1 to `n` offers just those.
proof fn lemma_list_of_new_ones(n: nat)
    requires
        n <= LISTED,
    ensures
        spec_from_list(Seq::new(n, |i: int| Some((i + 1) as u64))) =~= Seq::new(
            n,
            |a: int| Offered { key: (a + 1) as u64, nth: Some((a + 1) as usize) },
        ),
    decreases n,
{
    if n > 0 {
        let front = Seq::new((n - 1) as nat, |i: int| Some((i + 1) as u64));
        lemma_list_of_new_ones((n - 1) as nat);
        lemma_list_step(front, Some(n as u64));
        assert(front.push(Some(n as u64)) =~= Seq::new(n, |i: int| Some((i + 1) as u64)));
    }
}

/// QR-2. Of most used ones that all differ and that the list does not hold,
/// the first are offered.
proof fn lemma_used_of_new_ones(part: Seq<Option<u64>>, used: Seq<u64>, room: int)
    requires
        0 <= room,
        used.no_duplicates(),
        forall|x: int| 0 <= x < used.len() ==> !part.contains(Some(#[trigger] used[x])),
    ensures
        spec_from_used(part, used, room) =~= Seq::new(
            if used.len() < room {
                used.len()
            } else {
                room as nat
            },
            |a: int| Offered { key: used[a], nth: None },
        ),
    decreases used.len(),
{
    if used.len() > 0 {
        let front = used.drop_last();
        assert forall|x: int| 0 <= x < front.len() implies !part.contains(
            Some(#[trigger] front[x]),
        ) by {
            assert(front[x] == used[x]);
        }
        lemma_used_of_new_ones(part, front, room);
        assert(!part.contains(Some(used[used.len() - 1])));
    }
}

/// QR-2, the examples without a list: no more than six, and none where the
/// setting is 0.
proof fn lemma_most_used_alone()
    ensures
        spec_offered(Seq::empty(), seq![1u64, 2, 3, 4, 5, 6, 7], 9, Seq::empty()) =~= Seq::new(
            6,
            |a: int| Offered { key: (a + 1) as u64, nth: None },
        ),
        spec_offered(Seq::empty(), seq![1u64, 2], 0, Seq::empty()).len() == 0,
{
    let seven = seq![1u64, 2, 3, 4, 5, 6, 7];
    lemma_used_of_new_ones(Seq::empty(), seven, 6);
    lemma_nothing_hidden(Seq::empty(), seven, 9);
    lemma_used_of_new_ones(Seq::empty(), seq![1u64, 2], 0);
    lemma_nothing_hidden(Seq::empty(), seq![1u64, 2], 0);
}

/// QR-1 and QR-2, the last example: what stands in the list is passed over, and
/// what stands behind its eighth entry is not.
proof fn lemma_ninth_can_be_used()
    ensures
        spec_offered(Seq::new(9, |i: int| Some((i + 1) as u64)), seq![8u64, 9], 3, Seq::empty())
            =~= Seq::new(
            8,
            |a: int| Offered { key: (a + 1) as u64, nth: Some((a + 1) as usize) },
        ).push(Offered { key: 9, nth: None }),
{
    let nine = Seq::new(9, |i: int| Some((i + 1) as u64));
    let eight = Seq::new(8, |i: int| Some((i + 1) as u64));
    let none = Seq::<u64>::empty();
    assert(spec_counting(nine) =~= eight);
    assert(eight[7] == Some(8u64));
    lemma_list_of_new_ones(8);
    lemma_used_step(eight, none, 3, 8);
    lemma_used_step(eight, none.push(8), 3, 9);
    assert(none.push(8).push(9) =~= seq![8u64, 9]);
    lemma_nothing_hidden(nine, seq![8u64, 9], 3);
}

/// QR-1 and QR-2, the first example.
proof fn lemma_places_and_repeats()
    ensures
        spec_all(seq![Some(1u64), None, Some(2), Some(1)], seq![3u64, 2, 3, 4, 5], 2) =~= seq![
            Offered { key: 1, nth: Some(1) },
            Offered { key: 2, nth: Some(3) },
            Offered { key: 3, nth: None },
            Offered { key: 4, nth: None },
        ],
{
    let l0 = Seq::<Option<u64>>::empty();
    let l1 = l0.push(Some(1u64));
    let l2 = l1.push(None);
    let l3 = l2.push(Some(2u64));
    let l4 = l3.push(Some(1u64));
    lemma_list_step(l0, Some(1u64));
    lemma_list_step(l1, None);
    lemma_list_step(l2, Some(2u64));
    lemma_list_step(l3, Some(1u64));
    assert(l3[0] == Some(1u64));
    assert(l4[2] == Some(2u64));
    let u0 = Seq::<u64>::empty();
    let u1 = u0.push(3u64);
    let u2 = u1.push(2u64);
    let u3 = u2.push(3u64);
    let u4 = u3.push(4u64);
    lemma_used_step(l4, u0, 2, 3);
    lemma_used_step(l4, u1, 2, 2);
    lemma_used_step(l4, u2, 2, 3);
    lemma_used_step(l4, u3, 2, 4);
    lemma_used_step(l4, u4, 2, 5);
    assert(spec_from_used(l4, u1, 2)[0].key == 3);
    assert(l4 =~= seq![Some(1u64), None, Some(2), Some(1)]);
    assert(u4.push(5) =~= seq![3u64, 2, 3, 4, 5]);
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
    lemma_places_and_repeats();
    lemma_nothing_hidden(seq![Some(1u64), None, Some(2), Some(1)], seq![3u64, 2, 3, 4, 5], 2);
    lemma_most_used_alone();
    lemma_ninth_can_be_used();
}

/// QR-3, before anything is hidden: a list of 1 and 2 and the most used.
proof fn lemma_two_and_the_most_used()
    ensures
        spec_all(seq![Some(1u64), Some(2)], seq![3u64, 4, 5], 2) =~= seq![
            Offered { key: 1, nth: Some(1) },
            Offered { key: 2, nth: Some(2) },
            Offered { key: 3, nth: None },
            Offered { key: 4, nth: None },
        ],
        spec_all(seq![Some(1u64), Some(2)], seq![1u64, 4, 5], 1) =~= seq![
            Offered { key: 1, nth: Some(1) },
            Offered { key: 2, nth: Some(2) },
            Offered { key: 4, nth: None },
        ],
{
    let none = Seq::<Option<u64>>::empty();
    let part = none.push(Some(1u64)).push(Some(2u64));
    lemma_list_step(none, Some(1u64));
    lemma_list_step(none.push(Some(1u64)), Some(2u64));
    assert(part =~= seq![Some(1u64), Some(2)]);
    lemma_used_of_new_ones(part, seq![3u64, 4, 5], 2);
    assert(part[0] == Some(1u64));
    let used = Seq::<u64>::empty().push(1).push(4);
    lemma_used_step(part, Seq::empty(), 1, 1);
    lemma_used_step(part, Seq::empty().push(1u64), 1, 4);
    lemma_used_step(part, used, 1, 5);
    assert(used.push(5) =~= seq![1u64, 4, 5]);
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
    lemma_two_and_the_most_used();
    let one = Offered { key: 1, nth: Some(1) };
    let two = Offered { key: 2, nth: Some(2) };
    let three = Offered { key: 3, nth: None };
    let four = Offered { key: 4, nth: None };
    let none = Seq::<Offered>::empty();
    assert(seq![3u64][0] == 3 && seq![1u64][0] == 1);
    let not_three = |one: Offered| !seq![3u64].contains(one.key);
    lemma_filter_step(none, one, not_three);
    lemma_filter_step(none.push(one), two, not_three);
    lemma_filter_step(none.push(one).push(two), three, not_three);
    lemma_filter_step(none.push(one).push(two).push(three), four, not_three);
    assert(none.push(one).push(two).push(three).push(four) =~= seq![one, two, three, four]);
    let not_one = |one: Offered| !seq![1u64].contains(one.key);
    lemma_filter_step(none, one, not_one);
    lemma_filter_step(none.push(one), two, not_one);
    lemma_filter_step(none.push(one).push(two), four, not_one);
    assert(none.push(one).push(two).push(four) =~= seq![one, two, four]);
    reveal(Seq::filter);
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
    let all = spec_all(list, used, most);
    lemma_filter_is_left(all, hidden, |one: Offered| !hidden.contains(one.key));
    lemma_nothing_hidden(list, used, most);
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
    let part = spec_counting(list);
    let all = spec_all(list, used, most);
    lemma_filter_is_left(all, hidden, |one: Offered| !hidden.contains(one.key));
    let one = spec_offered(list, used, most, hidden)[a];
    assert(spec_offered(list, used, most, hidden).contains(one));
    let x = choose|x: int| 0 <= x < all.len() && all[x] == one;
    lemma_from_list_places(part);
    lemma_from_used(part, used, spec_room(most));
    if x < spec_from_list(part).len() {
        assert(all[x] == spec_from_list(part)[x]);
    } else {
        assert(all[x] == spec_from_used(part, used, spec_room(most))[x - spec_from_list(
            part,
        ).len()]);
    }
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
    let high = seq![Use { key: 5, count: 64 }];
    assert(high[0].count == 64);
    let none = seq![Use { key: 5, count: 0 }];
    assert(none[0].count == 0);
    let rising = seq![Use { key: 5, count: 1 }, Use { key: 2, count: 2 }];
    assert(rising[0].count < rising[1].count);
    let twice = seq![Use { key: 5, count: 3 }, Use { key: 2, count: 2 }, Use { key: 5, count: 1 }];
    assert(twice[0].key == twice[2].key);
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
    let uses = seq![
        Use { key: 1, count: 4 },
        Use { key: 2, count: 3 },
        Use { key: 3, count: 2 },
        Use { key: 4, count: 1 },
    ];
    lemma_counted_at(uses, 3, 2, 1);
    lemma_counted_at(uses, 5, -1, 3);
    lemma_counted_at(Seq::empty(), 5, -1, 0);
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
    let uses = seq![
        Use { key: 1, count: 63 },
        Use { key: 2, count: 63 },
        Use { key: 3, count: 2 },
        Use { key: 4, count: 1 },
    ];
    lemma_counted_at(uses, 2, 1, 0);
    lemma_counted_at(seq![Use { key: 1, count: 62 }, Use { key: 2, count: 1 }], 1, 0, 0);
    let full = Seq::new(64, |i: int| Use { key: i as u64, count: 2 });
    lemma_counted_at(full, 100, -1, 63);
    assert(full[63].key == 63);
    lemma_counted_at(full, 63, 63, 0);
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
