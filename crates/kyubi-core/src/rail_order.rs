// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The rails as the user arranges them (D940, D941): which spaces have a tab
//! on the space rail and in which order, which orders a move changes, what is
//! kept of them here and what may be sent to the homeserver, and the order of
//! the accounts on their rail.
//!
//! Component 162 of [verification.md](../../../docs/verification.md),
//! properties RA-1 to RA-14.
//!
//! - [`rail`] and [`outside`]: the space rail, and the spaces that the Rooms
//!   tab lists;
//! - [`effective_order`]: the order a space has;
//! - [`drop_to`] and [`step_to`]: the place an item goes to, by a drop or by
//!   a key;
//! - [`arrange`]: a move on the space rail, with what is kept and what is
//!   sent, by [`ShareOrderPermit`];
//! - [`drops_kept`]: what an answer of the homeserver changes;
//! - [`arrange_accounts`]: a move on the account rail.
//!
//! Spaces and accounts are the shell's own numbers, never IDs. A *place* is
//! an index into a rail as it is shown, from 0.
mod listing;
mod moving;
mod orders;
mod writing;

use crate::settings::bytes_eq;
use vstd::prelude::*;

verus! {

/// What the user chose for one space (D940).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SpaceTab {
    /// Nothing: a top-level space has a tab, a subspace has none.
    Automatic,
    /// A tab, for a subspace too: it is pinned.
    Shown,
    /// No tab: a top-level space is listed among the rooms.
    Hidden,
}

/// One space the account has joined.
#[derive(Clone, PartialEq, Eq)]
pub struct RailSpace {
    /// The shell's number for the space.
    pub space: u64,
    /// Whether no joined space holds it.
    pub top_level: bool,
    /// What the user chose for it.
    pub choice: SpaceTab,
    /// Its order, by [`effective_order`]. An invalid one counts as none.
    pub order: Option<Vec<u8>>,
}

/// One space the account has joined, with all that is known of its order.
#[derive(Clone, PartialEq, Eq)]
pub struct ArrangedSpace {
    /// The shell's number for the space.
    pub space: u64,
    /// Whether no joined space holds it.
    pub top_level: bool,
    /// What the user chose for it.
    pub choice: SpaceTab,
    /// The order kept here.
    pub kept: Option<Vec<u8>>,
    /// The order in the account data on the homeserver.
    pub shared: Option<Vec<u8>>,
    /// The last order that was sent, or waits to be sent, and has no answer
    /// yet.
    pub sent: Option<Vec<u8>>,
}

/// What becomes of the order kept here for one space.
#[derive(Clone, PartialEq, Eq)]
pub enum KeptOrder {
    /// It stays as it is, kept or not.
    Unchanged,
    /// This order is kept, in the place of an earlier one.
    Keep(Vec<u8>),
    /// None is kept any more: the homeserver has the same.
    Drop,
}

/// What is written of one space's order after a move.
pub struct OrderWrite {
    /// What is kept here. The shell writes it before it sends anything.
    pub kept: KeptOrder,
    /// The permission to send the space's order, where it is to be sent.
    pub share: Option<ShareOrderPermit>,
}

/// A [`RailSpace`] in a specification.
pub ghost struct RailSpaceModel {
    /// The space.
    pub space: u64,
    /// Whether it is a top-level space.
    pub top_level: bool,
    /// The user's choice.
    pub choice: SpaceTab,
    /// Its order as given, valid or not.
    pub order: Option<Seq<u8>>,
}

/// An [`ArrangedSpace`] in a specification.
pub ghost struct ArrangedModel {
    /// The space.
    pub space: u64,
    /// Whether it is a top-level space.
    pub top_level: bool,
    /// The user's choice.
    pub choice: SpaceTab,
    /// The order kept here.
    pub kept: Option<Seq<u8>>,
    /// The order on the homeserver.
    pub shared: Option<Seq<u8>>,
    /// The order without an answer yet.
    pub sent: Option<Seq<u8>>,
}

/// A [`KeptOrder`] in a specification.
pub ghost enum KeptModel {
    /// It stays.
    Unchanged,
    /// This one is kept.
    Keep(Seq<u8>),
    /// None is kept.
    Drop,
}

/// What a [`ShareOrderPermit`] permits.
pub ghost struct ShareModel {
    /// The space whose order is sent.
    pub space: u64,
    /// The order.
    pub order: Seq<u8>,
}

/// What a [`ShareOrderPermit`] was issued under.
pub ghost struct ShareIssue {
    /// The space before the move.
    pub one: ArrangedModel,
    /// The order it has after the move.
    pub order: Option<Seq<u8>>,
    /// Whether `navigator.share_space_order` was on.
    pub sharing: bool,
}

/// The permission to write one space's order into the account data on the
/// homeserver, once. Its fields are private and it cannot be copied: the only
/// way to one is [`arrange`], and the call that sends takes it by value
/// (RA-12).
pub struct ShareOrderPermit {
    /// The space whose order is sent.
    space: u64,
    /// The order.
    order: Vec<u8>,
    /// The facts the permit was issued under. It is ghost state, erased from
    /// the built code; the underscore tells rustc the field is unread there
    /// on purpose.
    _issued: Ghost<ShareIssue>,
}

impl View for RailSpace {
    type V = RailSpaceModel;

    open spec fn view(&self) -> RailSpaceModel {
        RailSpaceModel {
            space: self.space,
            top_level: self.top_level,
            choice: self.choice,
            order: spec_bytes(self.order),
        }
    }
}

impl View for ArrangedSpace {
    type V = ArrangedModel;

    open spec fn view(&self) -> ArrangedModel {
        ArrangedModel {
            space: self.space,
            top_level: self.top_level,
            choice: self.choice,
            kept: spec_bytes(self.kept),
            shared: spec_bytes(self.shared),
            sent: spec_bytes(self.sent),
        }
    }
}

impl View for KeptOrder {
    type V = KeptModel;

    open spec fn view(&self) -> KeptModel {
        match self {
            KeptOrder::Unchanged => KeptModel::Unchanged,
            KeptOrder::Keep(order) => KeptModel::Keep(order@),
            KeptOrder::Drop => KeptModel::Drop,
        }
    }
}

impl View for ShareOrderPermit {
    type V = ShareModel;

    closed spec fn view(&self) -> ShareModel {
        ShareModel { space: self.space, order: self.order@ }
    }
}

impl ShareOrderPermit {
    /// The facts this permit was issued under.
    pub closed spec fn issued_under(self) -> ShareIssue {
        self._issued@
    }

    /// RA-12. The facts the permit was issued under allow this order of this
    /// space to be sent.
    #[verifier::type_invariant]
    spec fn issued_to_share(self) -> bool {
        spec_may_share(self._issued@, self@)
    }

    /// The space whose order is sent. The call that takes the permit writes
    /// into this space's account data and no other.
    ///
    /// RA-12: the permit satisfies its invariant.
    pub fn space(&self) -> (space: u64)
        ensures
            space == self@.space,
            spec_may_share(self.issued_under(), self@),
    {
        proof {
            use_type_invariant(self);
        }
        self.space
    }

    /// The order that is sent, as it is written: 1 to 50 characters of
    /// printable ASCII (RA-4).
    pub fn order(&self) -> (order: &[u8])
        ensures
            order@ == self@.order,
            spec_writable(order@),
    {
        proof {
            use_type_invariant(self);
        }
        self.order.as_slice()
    }
}

// Orders: bytes, and which count.
/// The bytes of an order the shell holds.
pub open spec fn spec_bytes(order: Option<Vec<u8>>) -> Option<Seq<u8>> {
    match order {
        Some(bytes) => Some(bytes@),
        None => None,
    }
}

/// The bytes of an order the shell lends.
pub open spec fn spec_given(order: Option<&[u8]>) -> Option<Seq<u8>> {
    match order {
        Some(bytes) => Some(bytes@),
        None => None,
    }
}

/// RA-4. Whether an order that is read counts: at most 50 characters, each
/// from U+0020 to U+007E, as Matrix has it for `m.space.child`. The empty one
/// counts, and is the first of all.
pub open spec fn spec_readable(order: Seq<u8>) -> bool {
    order.len() <= 50 && forall|i: int| 0 <= i < order.len() ==> 0x20 <= #[trigger] order[i] <= 0x7E
}

/// RA-4. Whether Kyubi writes such an order: one that counts and is not
/// empty.
pub open spec fn spec_writable(order: Seq<u8>) -> bool {
    order.len() >= 1 && spec_readable(order)
}

/// RA-4. An order that is read, and none for an invalid one.
pub closed spec fn spec_read(order: Option<Seq<u8>>) -> Option<Seq<u8>> {
    match order {
        Some(bytes) => if spec_readable(bytes) {
            Some(bytes)
        } else {
            None
        },
        None => None,
    }
}

/// RA-4. An order that is kept here, and none for one that
/// Kyubi does not write.
pub closed spec fn spec_own(order: Option<Seq<u8>>) -> Option<Seq<u8>> {
    match order {
        Some(bytes) => if spec_writable(bytes) {
            Some(bytes)
        } else {
            None
        },
        None => None,
    }
}

/// RA-4. The order a space has: the one kept here, else the shared one.
pub closed spec fn spec_effective(kept: Option<Seq<u8>>, shared: Option<Seq<u8>>) -> Option<
    Seq<u8>,
> {
    if spec_own(kept) is Some {
        spec_own(kept)
    } else {
        spec_read(shared)
    }
}

/// RA-2. Whether `a` sorts before `b`, byte by byte from the front.
pub closed spec fn spec_less(a: Seq<u8>, b: Seq<u8>) -> bool
    decreases a.len(),
{
    if b.len() == 0 {
        false
    } else if a.len() == 0 {
        true
    } else {
        a[0] < b[0] || (a[0] == b[0] && spec_less(a.drop_first(), b.drop_first()))
    }
}

/// RA-2, in the terms of the bytes: `a` and `b` agree on their first `k`
/// bytes, and there `a` ends before `b` does or has the smaller byte.
pub open spec fn spec_parts_at(a: Seq<u8>, b: Seq<u8>, k: int) -> bool {
    &&& 0 <= k <= a.len()
    &&& k < b.len()
    &&& forall|i: int| 0 <= i < k ==> #[trigger] a[i] == b[i]
    &&& k < a.len() ==> a[k] < b[k]
}

/// RA-2, in the terms of the bytes: `a` sorts before `b`.
pub open spec fn spec_sorts_before(a: Seq<u8>, b: Seq<u8>) -> bool {
    exists|k: int| #[trigger] spec_parts_at(a, b, k)
}

/// RA-2. Whether a space with the order `p`, given at `i`, comes before one
/// with the order `q`, given at `j`: by their orders, one with an order before
/// one without, and else as they are given.
pub closed spec fn spec_comes_first(
    p: Option<Seq<u8>>,
    i: int,
    q: Option<Seq<u8>>,
    j: int,
) -> bool {
    match (spec_read(p), spec_read(q)) {
        (Some(a), Some(b)) => spec_less(a, b) || (a == b && i < j),
        (Some(_), None) => true,
        (None, Some(_)) => false,
        (None, None) => i < j,
    }
}

// The rail and the Rooms tab.
/// The spaces given, in a specification.
pub open spec fn spec_spaces(spaces: Seq<RailSpace>) -> Seq<RailSpaceModel> {
    Seq::new(spaces.len(), |i: int| spaces[i]@)
}

/// Whether the entry `i` is the first that names its space. A later one
/// counts for nothing.
pub open spec fn spec_is_first(spaces: Seq<RailSpaceModel>, i: int) -> bool {
    forall|j: int| 0 <= j < i ==> (#[trigger] spaces[j]).space != spaces[i].space
}

/// RA-1. Whether a space has a tab on the rail.
pub closed spec fn spec_has_tab(one: RailSpaceModel) -> bool {
    match one.choice {
        SpaceTab::Shown => true,
        SpaceTab::Automatic => one.top_level,
        SpaceTab::Hidden => false,
    }
}

/// RA-2. `places` with the entry `i` behind the last that comes before it.
pub closed spec fn spec_put_in(spaces: Seq<RailSpaceModel>, places: Seq<int>, i: int) -> Seq<int>
    decreases places.len(),
{
    if places.len() == 0 {
        seq![i]
    } else if spec_comes_first(spaces[places.last()].order, places.last(), spaces[i].order, i) {
        places.push(i)
    } else {
        spec_put_in(spaces, places.drop_last(), i).push(places.last())
    }
}

/// RA-1 and RA-2. The entries that have a tab, in the rail's order, by a walk
/// over all entries that puts each where it belongs among those before it.
pub closed spec fn spec_rail_entries(spaces: Seq<RailSpaceModel>) -> Seq<int>
    decreases spaces.len(),
{
    if spaces.len() == 0 {
        Seq::empty()
    } else {
        let before = spec_rail_entries(spaces.drop_last());
        let i = spaces.len() - 1;
        if spec_is_first(spaces, i) && spec_has_tab(spaces[i]) {
            spec_put_in(spaces, before, i)
        } else {
            before
        }
    }
}

/// RA-1 and RA-2. The spaces with a tab, in the rail's order.
pub closed spec fn spec_rail(spaces: Seq<RailSpaceModel>) -> Seq<u64> {
    spec_rail_entries(spaces).map_values(|i: int| spaces[i].space)
}

/// The orders of the spaces at these places of the list given.
pub open spec fn spec_orders_at(spaces: Seq<RailSpaceModel>, places: Seq<int>) -> Seq<
    Option<Seq<u8>>,
> {
    places.map_values(|i: int| spaces[i].order)
}

/// RA-3. The spaces the Rooms tab lists, by a walk over all entries.
pub closed spec fn spec_outside(spaces: Seq<RailSpaceModel>) -> Seq<u64>
    decreases spaces.len(),
{
    if spaces.len() == 0 {
        Seq::empty()
    } else {
        let before = spec_outside(spaces.drop_last());
        let i = spaces.len() - 1;
        if spec_is_first(spaces, i) && spaces[i].top_level && spaces[i].choice is Hidden {
            before.push(spaces[i].space)
        } else {
            before
        }
    }
}

/// Whether `i` is the first entry that names `space`.
pub open spec fn spec_named_at(spaces: Seq<RailSpace>, i: int, space: u64) -> bool {
    &&& 0 <= i < spaces.len()
    &&& spaces[i].space == space
    &&& forall|j: int| 0 <= j < i ==> (#[trigger] spaces[j]).space != space
}

/// RA-4, written out: whether the space has an order that counts.
pub open spec fn spec_has_order(one: RailSpace) -> bool {
    &&& one.order is Some
    &&& one.order->0@.len() <= 50
    &&& forall|x: int| 0 <= x < one.order->0@.len() ==> 32 <= #[trigger] one.order->0@[x] <= 126
}

/// RA-2, written out: the entry `i` stands before the entry `j`.
pub open spec fn spec_stands_before(spaces: Seq<RailSpace>, i: int, j: int) -> bool {
    let (p, q) = (spaces[i], spaces[j]);
    &&& spec_has_order(q) ==> spec_has_order(p)
    &&& spec_has_order(p) && spec_has_order(q) ==> spec_sorts_before(p.order->0@, q.order->0@) || (
    p.order->0@ == q.order->0@ && i < j)
    &&& !spec_has_order(p) && !spec_has_order(q) ==> i < j
}

// A move on the space rail.
/// The places after the move, by those before it: the one at `from` taken out
/// and put in at `to`.
pub open spec fn spec_after(len: nat, from: int, to: int) -> Seq<int> {
    Seq::new(len, |p: int| p).remove(from).insert(to, from)
}

/// RA-5. Whether the place `p` stands before the place `q` once the spaces
/// have the orders `new`, whatever order they are given in: by those orders;
/// or because neither got a new one, their orders are equal or both none, and
/// `p` stood before `q`.
pub open spec fn spec_settled(
    old: Seq<Option<Seq<u8>>>,
    new: Seq<Option<Seq<u8>>>,
    p: int,
    q: int,
) -> bool {
    match (spec_read(new[p]), spec_read(new[q])) {
        (Some(a), Some(b)) => spec_less(a, b) || (a == b && new[p] == old[p] && new[q] == old[q]
            && p < q),
        (Some(_), None) => true,
        (None, Some(_)) => false,
        (None, None) => p < q,
    }
}

/// RA-5. The new orders move the item at `from` to `to` and nothing else: any
/// two places stand after them as `spec_after` has them.
pub open spec fn spec_lands(
    old: Seq<Option<Seq<u8>>>,
    new: Seq<Option<Seq<u8>>>,
    from: int,
    to: int,
) -> bool {
    let after = spec_after(old.len(), from, to);
    forall|a: int, b: int|
        #![trigger after[a], after[b]]
        0 <= a < b < after.len() ==> spec_settled(old, new, after[a], after[b])
}

/// Whether the place `p`, not the moved one, stands before the moved one
/// after the move.
pub open spec fn spec_ahead(from: int, to: int, p: int) -> bool {
    p != from && if from < to {
        p <= to
    } else {
        p < to
    }
}

/// RA-7. The places that need a new order, where there is room: the moved
/// one, and each that comes to stand before it and has none.
pub open spec fn spec_needs(orders: Seq<Option<Seq<u8>>>, from: int, to: int, p: int) -> bool {
    p == from || (spec_ahead(from, to, p) && spec_read(orders[p]) is None)
}

/// Whether every place that comes to stand before the moved one has an order.
pub open spec fn spec_all_ordered(orders: Seq<Option<Seq<u8>>>, from: int, to: int) -> bool {
    forall|p: int|
        0 <= p < orders.len() && spec_ahead(from, to, p) ==> spec_read(#[trigger] orders[p]) is Some
}

/// The order right before the moved one after the move, if there is one.
pub open spec fn spec_lower(orders: Seq<Option<Seq<u8>>>, from: int, to: int) -> Option<Seq<u8>> {
    if to > 0 {
        spec_read(orders[spec_after(orders.len(), from, to)[to - 1]])
    } else {
        None
    }
}

/// The order right behind the moved one after the move, if there is one.
pub open spec fn spec_upper(orders: Seq<Option<Seq<u8>>>, from: int, to: int) -> Option<Seq<u8>> {
    if to + 1 < orders.len() {
        spec_read(orders[spec_after(orders.len(), from, to)[to + 1]])
    } else {
        None
    }
}

/// Whether `order` sorts between the two, where they are there.
pub open spec fn spec_between(
    lower: Option<Seq<u8>>,
    order: Seq<u8>,
    upper: Option<Seq<u8>>,
) -> bool {
    &&& lower matches Some(l) ==> spec_less(l, order)
    &&& upper matches Some(u) ==> spec_less(order, u)
}

/// Whether `q` is the last place but the moved one that has an order.
pub open spec fn spec_is_last_ordered(orders: Seq<Option<Seq<u8>>>, from: int, q: int) -> bool {
    &&& 0 <= q < orders.len()
    &&& q != from
    &&& spec_read(orders[q]) is Some
    &&& forall|p: int| q < p < orders.len() && p != from ==> spec_read(#[trigger] orders[p]) is None
}

/// The length of the last order on the rail but the moved one's, and 0
/// without one.
pub open spec fn spec_last_len(orders: Seq<Option<Seq<u8>>>, from: int) -> nat {
    if exists|q: int| spec_is_last_ordered(orders, from, q) {
        spec_read(orders[choose|q: int| spec_is_last_ordered(orders, from, q)])->0.len()
    } else {
        0
    }
}

/// RA-7. Whether there is room for the places that need an order.
///
/// Where only the moved one does: some order that Kyubi writes sorts between
/// its two neighbours. Where others without an order come to stand before it,
/// they all go behind the last space that has one: that one's order has at
/// most 40 characters, which leaves ten for telling them apart.
pub open spec fn spec_has_room(orders: Seq<Option<Seq<u8>>>, from: int, to: int) -> bool {
    if spec_all_ordered(orders, from, to) {
        exists|order: Seq<u8>| #[trigger]
            spec_writable(order) && spec_between(
                spec_lower(orders, from, to),
                order,
                spec_upper(orders, from, to),
            )
    } else {
        spec_last_len(orders, from) <= 40
    }
}

/// RA-7. The places that get a new order.
pub open spec fn spec_gets(orders: Seq<Option<Seq<u8>>>, from: int, to: int, p: int) -> bool {
    !spec_has_room(orders, from, to) || spec_needs(orders, from, to, p)
}

/// RA-8. Whether the moved one goes alone between neighbours that leave no
/// good place: one has 50 characters, or the upper one ends in a space.
pub open spec fn spec_is_cramped(orders: Seq<Option<Seq<u8>>>, from: int, to: int) -> bool {
    &&& spec_has_room(orders, from, to)
    &&& spec_all_ordered(orders, from, to)
    &&& {
        ||| spec_lower(orders, from, to) matches Some(l) && l.len() == 50
        ||| spec_upper(orders, from, to) matches Some(u) && (u.len() == 50 || u.last() == 0x20)
    }
}

/// `order` with its last character one up or one down.
pub open spec fn spec_nudged(order: Seq<u8>, by: int) -> Seq<u8> {
    order.update(order.len() - 1, (order.last() + by) as u8)
}

/// RA-8. The most characters of an order between the two: as many as the
/// lower one, where that one with its last character one up fits; else as
/// many as the upper one, where that one with its last character one down
/// fits and does not end in a space; else one more than the longer of them.
pub open spec fn spec_longest_between(lower: Option<Seq<u8>>, upper: Option<Seq<u8>>) -> nat {
    let l = lower.unwrap_or(Seq::empty());
    let u = upper.unwrap_or(Seq::empty());
    if l.len() > 0 && l.last() < 0x7E && spec_between(lower, spec_nudged(l, 1), upper) {
        l.len()
    } else if u.len() > 0 && u.last() > 0x21 && spec_between(lower, spec_nudged(u, -1), upper) {
        u.len()
    } else if l.len() > u.len() {
        l.len() + 1
    } else {
        u.len() + 1
    }
}

/// RA-8. The characters that tell the places of a rail apart: one for up to
/// 94, since there are 94 characters from U+0021 to U+007E.
pub open spec fn spec_digits(len: nat) -> nat {
    if len <= 94 {
        1
    } else if len <= 94 * 94 {
        2
    } else {
        10
    }
}

/// RA-8. The most characters of an order that this move writes.
pub open spec fn spec_longest(orders: Seq<Option<Seq<u8>>>, from: int, to: int) -> nat {
    if !spec_has_room(orders, from, to) {
        spec_digits(orders.len())
    } else if spec_all_ordered(orders, from, to) {
        spec_longest_between(spec_lower(orders, from, to), spec_upper(orders, from, to))
    } else {
        spec_last_len(orders, from) + spec_digits(orders.len())
    }
}

/// RA-6 to RA-8. Whether exactly the places that get a new order have one that
/// Kyubi writes and that is no longer than it must be, and every other place
/// has the order it had.
pub open spec fn spec_given_out(
    old: Seq<Option<Seq<u8>>>,
    new: Seq<Option<Seq<u8>>>,
    from: int,
    to: int,
) -> bool {
    forall|p: int|
        #![trigger new[p]]
        0 <= p < old.len() ==> if spec_gets(old, from, to, p) {
            new[p] matches Some(order) && {
                &&& spec_writable(order)
                &&& order.len() <= spec_longest(old, from, to)
                &&& !spec_is_cramped(old, from, to) ==> order.last() != 0x20
            }
        } else {
            new[p] == old[p]
        }
}

/// RA-9. The place an item dragged from `from` has after a drop into the gap
/// `gap`.
pub closed spec fn spec_drop_to(from: int, gap: int, len: int) -> Option<int> {
    if !(0 <= from < len) || !(0 <= gap <= len) {
        None
    } else {
        let to = if gap > from {
            gap - 1
        } else {
            gap
        };
        if to == from {
            None
        } else {
            Some(to)
        }
    }
}

/// RA-9. One place on or back.
pub closed spec fn spec_step_to(from: int, len: int, forward: bool) -> Option<int> {
    let to = if forward {
        from + 1
    } else {
        from - 1
    };
    if 0 <= from < len && 0 <= to < len {
        Some(to)
    } else {
        None
    }
}

// The accounts.
/// RA-10. The number that the place `p` of the account rail has after a move:
/// the one it had, or one more than the place before it, where that is
/// greater.
pub closed spec fn spec_number_at(accounts: Seq<(u64, u32)>, p: int) -> int
    decreases p,
{
    if p <= 0 {
        accounts[0].1 as int
    } else if accounts[p].1 > spec_number_at(accounts, p - 1) {
        accounts[p].1 as int
    } else {
        spec_number_at(accounts, p - 1) + 1
    }
}

/// Whether the accounts have different numbers and stand by them.
pub open spec fn spec_all_rising(accounts: Seq<(u64, u32)>) -> bool {
    forall|p: int, q: int|
        #![trigger accounts[p], accounts[q]]
        0 <= p < q < accounts.len() ==> accounts[p].1 < accounts[q].1
}

// What is kept and what is sent.
/// A space as [`rail`] is given it.
pub open spec fn spec_tab(one: ArrangedModel) -> RailSpaceModel {
    RailSpaceModel {
        space: one.space,
        top_level: one.top_level,
        choice: one.choice,
        order: spec_effective(one.kept, one.shared),
    }
}

/// The spaces as [`rail`] is given them.
pub open spec fn spec_tabs(spaces: Seq<ArrangedModel>) -> Seq<RailSpaceModel> {
    spaces.map_values(|one: ArrangedModel| spec_tab(one))
}

/// RA-11. The order of the space that is Kyubi's own after a move that gave it
/// `order`: that one where it is new, else the one kept here.
pub closed spec fn spec_own_after(one: ArrangedModel, order: Option<Seq<u8>>) -> Option<Seq<u8>> {
    if order != spec_effective(one.kept, one.shared) {
        order
    } else {
        spec_own(one.kept)
    }
}

/// RA-12. The order the homeserver has once all that is on its way is there.
pub closed spec fn spec_on_the_way(one: ArrangedModel) -> Option<Seq<u8>> {
    if one.sent is Some {
        one.sent
    } else {
        one.shared
    }
}

/// RA-12. Whether the order of the space is sent.
pub closed spec fn spec_shares(one: ArrangedModel, order: Option<Seq<u8>>, sharing: bool) -> bool {
    &&& sharing
    &&& one.top_level
    &&& spec_has_tab(spec_tab(one))
    &&& spec_own_after(one, order) is Some
    &&& spec_own_after(one, order) != spec_on_the_way(one)
}

/// RA-12. Whether the facts allow what a permit permits.
pub closed spec fn spec_may_share(issued: ShareIssue, permitted: ShareModel) -> bool {
    &&& spec_shares(issued.one, issued.order, issued.sharing)
    &&& permitted.space == issued.one.space
    &&& spec_own_after(issued.one, issued.order) == Some(permitted.order)
    &&& spec_writable(permitted.order)
}

/// RA-11. What becomes of the order kept here.
pub closed spec fn spec_kept_after(
    one: ArrangedModel,
    order: Option<Seq<u8>>,
    sharing: bool,
) -> KeptModel {
    let own = spec_own_after(one, order);
    if sharing && one.top_level && own is Some && one.sent is None && own == one.shared {
        // The homeserver has it, and nothing else is on its way there.
        KeptModel::Drop
    } else if own is Some && own != spec_own(one.kept) {
        KeptModel::Keep(own->0)
    } else {
        KeptModel::Unchanged
    }
}

/// The order kept here once `change` is made to `kept`.
pub open spec fn spec_held(kept: Option<Seq<u8>>, change: KeptModel) -> Option<Seq<u8>> {
    match change {
        KeptModel::Unchanged => kept,
        KeptModel::Keep(order) => Some(order),
        KeptModel::Drop => None,
    }
}

/// What the writes say of the order kept for `space`.
pub open spec fn spec_change(writes: Seq<(u64, OrderWrite)>, space: u64) -> KeptModel {
    if exists|w: int| 0 <= w < writes.len() && (#[trigger] writes[w]).0 == space {
        writes[choose|w: int| 0 <= w < writes.len() && (#[trigger] writes[w]).0 == space].1.kept@
    } else {
        KeptModel::Unchanged
    }
}

/// The spaces given, in a specification.
pub open spec fn spec_arranged(spaces: Seq<ArrangedSpace>) -> Seq<ArrangedModel> {
    Seq::new(spaces.len(), |i: int| spaces[i]@)
}

/// The spaces once what the writes keep is noted.
pub open spec fn spec_noted(spaces: Seq<ArrangedModel>, writes: Seq<(u64, OrderWrite)>) -> Seq<
    ArrangedModel,
> {
    spaces.map_values(
        |one: ArrangedModel|
            ArrangedModel { kept: spec_held(one.kept, spec_change(writes, one.space)), ..one },
    )
}

/// The rail that these spaces give.
pub open spec fn spec_shown(spaces: Seq<ArrangedModel>) -> Seq<u64> {
    spec_rail(spec_tabs(spaces))
}

/// RA-5 to RA-8, over the orders of the spaces on the rail before and after
/// what the writes keep is noted, by the places they had.
pub open spec fn spec_moves_well(
    spaces: Seq<ArrangedModel>,
    writes: Seq<(u64, OrderWrite)>,
    space: u64,
    to: int,
) -> bool {
    let places = spec_rail_entries(spec_tabs(spaces));
    let old = spec_orders_at(spec_tabs(spaces), places);
    let new = spec_orders_at(spec_tabs(spec_noted(spaces, writes)), places);
    let from = spec_shown(spaces).index_of(space);
    spec_lands(old, new, from, to) && spec_given_out(old, new, from, to)
}

/// RA-11 and RA-12. Whether the writes say of this space of the rail what they
/// must, and name it exactly where there is something to say.
pub open spec fn spec_written(
    one: ArrangedModel,
    writes: Seq<(u64, OrderWrite)>,
    sharing: bool,
) -> bool {
    let order = spec_effective(spec_held(one.kept, spec_change(writes, one.space)), one.shared);
    let named = exists|w: int| 0 <= w < writes.len() && (#[trigger] writes[w]).0 == one.space;
    &&& named <==> !(spec_kept_after(one, order, sharing) is Unchanged) || spec_shares(
        one,
        order,
        sharing,
    )
    &&& forall|w: int|
        0 <= w < writes.len() && (#[trigger] writes[w]).0 == one.space ==> {
            &&& writes[w].1.kept@ == spec_kept_after(one, order, sharing)
            &&& writes[w].1.share is Some <==> spec_shares(one, order, sharing)
            &&& writes[w].1.share matches Some(permit) ==> permit@.space == one.space && Some(
                permit@.order,
            ) == spec_own_after(one, order) && permit.issued_under() == (ShareIssue {
                one,
                order,
                sharing,
            })
        }
}

/// Whether `i` is the first entry that names `space`.
pub open spec fn spec_arranged_at(spaces: Seq<ArrangedSpace>, i: int, space: u64) -> bool {
    &&& 0 <= i < spaces.len()
    &&& spaces[i].space == space
    &&& forall|j: int| 0 <= j < i ==> (#[trigger] spaces[j]).space != space
}

/// RA-13. Whether an answer of the homeserver takes the kept order away.
pub closed spec fn spec_drops_kept(
    kept: Option<Seq<u8>>,
    answered: Seq<u8>,
    accepted: bool,
    more: bool,
) -> bool {
    accepted && !more && kept == Some(answered)
}

/// Lists the spaces that have a tab on the space rail, in its order. `spaces`
/// is every space the account has joined: the top-level ones first, in the
/// SDK's order, then the subspaces.
///
/// - RA-1: a space is on the rail exactly when the user chose `Shown`, or
///   chose nothing and it is a top-level space; each space once, by the first
///   entry that names it.
/// - RA-2: spaces with an order that counts (RA-4) come first, by it, byte by
///   byte, a shorter one before a longer one that begins with it. Of two with
///   the same, and among those without, the one given first comes first.
///
/// RA-14: the function has no precondition and never panics.
pub fn rail(spaces: &[RailSpace]) -> (tabs: Vec<u64>)
    ensures
        tabs@ == spec_rail(spec_spaces(spaces@)),
        // RA-1. Each once, and exactly those that have a tab.
        tabs@.no_duplicates(),
        forall|space: u64| #[trigger]
            tabs@.contains(space) <==> exists|i: int| #[trigger]
                spec_named_at(spaces@, i, space) && (spaces@[i].choice is Shown || (
                spaces@[i].choice is Automatic && spaces@[i].top_level)),
        // RA-2. Any two stand by their orders, or as they are given.
        forall|a: int, b: int, i: int, j: int|
            #![trigger spec_named_at(spaces@, i, tabs@[a]), spec_named_at(spaces@, j, tabs@[b])]
            0 <= a < b < tabs@.len() && spec_named_at(spaces@, i, tabs@[a]) && spec_named_at(
                spaces@,
                j,
                tabs@[b],
            ) ==> spec_stands_before(spaces@, i, j),
{
    let places = listing::entries(spaces);
    let ghost all = spec_spaces(spaces@);
    let ghost entries = spec_rail_entries(all);
    let mut tabs: Vec<u64> = Vec::new();
    let mut p: usize = 0;
    proof {
        listing::lemma_rail_once(all);
        listing::lemma_rail_written_out(spaces@);
    }
    while p < places.len()
        invariant
            all == spec_spaces(spaces@),
            entries == listing::spec_places(places@),
            forall|a: int|
                0 <= a < entries.len() ==> listing::spec_on_rail(all, #[trigger] entries[a]),
            p <= places@.len(),
            tabs@ == entries.take(p as int).map_values(|i: int| all[i].space),
        decreases places@.len() - p,
    {
        assert(entries[p as int] == places@[p as int]);
        assert(listing::spec_on_rail(all, entries[p as int]));
        tabs.push(spaces[places[p]].space);
        assert(tabs@ =~= entries.take(p + 1).map_values(|i: int| all[i].space));
        p += 1;
    }
    assert(entries.take(p as int) =~= entries);
    tabs
}

/// Lists the spaces that the Rooms tab shows as rows, with their rooms under
/// them. `spaces` is the argument of [`rail`].
///
/// RA-3: exactly the top-level spaces that the user took off the rail, each
/// once, in the order given. A subspace is never one of them, whatever was
/// chosen for it. RA-14: the function has no precondition and never panics.
pub fn outside(spaces: &[RailSpace]) -> (rows: Vec<u64>)
    ensures
        rows@ == spec_outside(spec_spaces(spaces@)),
        // RA-3. Each once, and exactly the top-level ones taken off.
        rows@.no_duplicates(),
        forall|space: u64| #[trigger]
            rows@.contains(space) <==> exists|i: int| #[trigger]
                spec_named_at(spaces@, i, space) && spaces@[i].choice is Hidden
                    && spaces@[i].top_level,
        // RA-3. As they are given, whatever their orders.
        forall|a: int, b: int, i: int, j: int|
            #![trigger spec_named_at(spaces@, i, rows@[a]), spec_named_at(spaces@, j, rows@[b])]
            0 <= a < b < rows@.len() && spec_named_at(spaces@, i, rows@[a]) && spec_named_at(
                spaces@,
                j,
                rows@[b],
            ) ==> i < j,
{
    listing::listed(spaces)
}

/// The order a space has, from the one kept here and the one in the account
/// data on the homeserver.
///
/// RA-4: the kept one, else the shared one. An order counts when it has at
/// most 50 characters, each from U+0020 to U+007E; one that does not counts as
/// none. A kept one that is empty counts as none as well, since Kyubi writes
/// none such. RA-14: the function has no precondition and never panics.
pub fn effective_order(kept: Option<&[u8]>, shared: Option<&[u8]>) -> (order: Option<Vec<u8>>)
    ensures
        spec_bytes(order) == spec_effective(spec_given(kept), spec_given(shared)),
        // RA-4. The kept one goes before the shared one.
        kept matches Some(own) ==> (1 <= own@.len() <= 50 && (forall|x: int|
            0 <= x < own@.len() ==> 32 <= #[trigger] own@[x] <= 126) ==> spec_bytes(order) == Some(
            own@,
        )),
        // RA-4. Without one, the shared one, the empty one included.
        kept is None ==> (shared matches Some(theirs) ==> (theirs@.len() <= 50 && (forall|x: int|
            0 <= x < theirs@.len() ==> 32 <= #[trigger] theirs@[x] <= 126) ==> spec_bytes(order)
            == Some(theirs@))),
        // RA-4. Nothing else is ever given.
        order matches Some(it) ==> it@.len() <= 50 && (forall|x: int|
            0 <= x < it@.len() ==> 32 <= #[trigger] it@[x] <= 126) && (spec_given(kept) == Some(it@)
            || spec_given(shared) == Some(it@)),
{
    orders::held(orders::effective(kept, shared))
}

/// Decides a move on the space rail: `space` goes to the place `to`, which it
/// has afterwards. The answer is what is written for it, space by space: what
/// is kept here, and which orders are sent to the homeserver. `spaces` is
/// every space the account has joined, in the order [`rail`] is given them,
/// and `sharing` is `navigator.share_space_order`. The shell notes what is
/// kept before it sends anything, and then asks [`rail`] again.
///
/// - RA-6: `None` exactly when the space is not on the rail or `to` is no
///   place of it. No write where the space stands there already. Every order
///   written has 1 to 50 characters from U+0020 to U+007E.
/// - RA-5: with what is kept noted, [`rail`] shows the same spaces with that
///   one moved, and nothing else.
/// - RA-7: where there is room, only the moved space gets a new order, and
///   those without one that come to stand before it. Else every space of the
///   rail does.
/// - RA-8: an order between two others is as long as one of them or one
///   character longer than both, and the new orders of a whole rail have one
///   character up to 94 spaces. None ends in a space, where the neighbours
///   allow it, so that there is room beside it for the next move.
/// - RA-11: a new order is kept here in the place of an earlier one, and else
///   what is kept stays. None is kept any more only where the homeserver has
///   the same and nothing is on its way there.
/// - RA-12: a permit exactly for a top-level space on the rail, with sharing
///   on, whose order kept here is not the one on its way to the homeserver,
///   or, where none is, the one that is there. The order is kept here as well.
///
/// Only spaces on the rail are written, each once, and only where there is
/// something to write. RA-14: the function has no precondition and never
/// panics.
pub fn arrange(spaces: &[ArrangedSpace], space: u64, to: usize, sharing: bool) -> (writes: Option<
    Vec<(u64, OrderWrite)>,
>)
    ensures
// RA-6. Refused exactly outside the rail.

        writes is None <==> !spec_shown(spec_arranged(spaces@)).contains(space) || to >= spec_shown(
            spec_arranged(spaces@),
        ).len(),
        // RA-6. Where it stands there already, nothing is written.
        writes matches Some(all) ==> (spec_shown(spec_arranged(spaces@))[to as int] == space
            ==> all@.len() == 0),
        // RA-5. The rail with that one space moved.
        writes matches Some(all) ==> spec_shown(spec_noted(spec_arranged(spaces@), all@))
            == spec_shown(spec_arranged(spaces@)).remove(
            spec_shown(spec_arranged(spaces@)).index_of(space),
        ).insert(to as int, space),
        // RA-5 to RA-8. By orders that hold however the spaces are given, only
        // where they are needed, and short.
        writes matches Some(all) ==> (spec_shown(spec_arranged(spaces@))[to as int] != space
            ==> spec_moves_well(spec_arranged(spaces@), all@, space, to as int)),
        // RA-11 and RA-12. For every space of the rail, what must be written.
        writes matches Some(all) ==> (spec_shown(spec_arranged(spaces@))[to as int] != space
            ==> forall|p: int|
            0 <= p < spec_rail_entries(spec_tabs(spec_arranged(spaces@))).len() ==> spec_written(
                spec_arranged(spaces@)[#[trigger] spec_rail_entries(
                    spec_tabs(spec_arranged(spaces@)),
                )[p]],
                all@,
                sharing,
            )),
        // RA-12. Each space once, and none that is not on the rail.
        writes matches Some(all) ==> forall|c: int, d: int|
            #![trigger all@[c], all@[d]]
            0 <= c < d < all@.len() ==> all@[c].0 != all@[d].0,
        writes matches Some(all) ==> forall|c: int|
            0 <= c < all@.len() ==> spec_shown(spec_arranged(spaces@)).contains(
                (#[trigger] all@[c]).0,
            ),
        // RA-12. What is sent, written out: a top-level space's that is not
        // taken off, with sharing on, once it is kept here, and neither what
        // is on its way nor, where nothing is, what is there.
        writes matches Some(all) ==> forall|c: int, i: int|
            #![trigger all@[c], spec_arranged_at(spaces@, i, all@[c].0)]
            0 <= c < all@.len() && spec_arranged_at(spaces@, i, all@[c].0) ==> (
            all@[c].1.share matches Some(permit) ==> {
                &&& sharing
                &&& spaces@[i].top_level
                &&& !(spaces@[i].choice is Hidden)
                &&& permit@.space == spaces@[i].space
                &&& 1 <= permit@.order.len() <= 50
                &&& spec_held(spaces@[i]@.kept, all@[c].1.kept@) == Some(permit@.order)
                &&& spaces@[i]@.sent != Some(permit@.order)
                &&& spaces@[i]@.sent is None ==> spaces@[i]@.shared != Some(permit@.order)
            }),
{
    let ghost model = spec_arranged(spaces@);
    let ghost all = spec_tabs(model);
    let ghost rail = spec_rail_entries(all);
    let tabs = writing::tabs(spaces);
    let places = listing::entries(&tabs);
    proof {
        listing::lemma_rail_once(all);
        assert(spec_shown(model) == spec_rail(all));
        assert forall|p: int| 0 <= p < rail.len() implies (#[trigger] rail[p]) == places@[p]
            && listing::spec_on_rail(all, rail[p]) && spec_shown(model)[p]
            == spaces@[rail[p]].space by {
            assert(listing::spec_on_rail(all, rail[p]));
        }
    }
    let mut from: usize = 0;
    while from < places.len() && spaces[places[from]].space != space
        invariant
            model == spec_arranged(spaces@),
            all == spec_tabs(model),
            rail == spec_rail_entries(all),
            rail.len() == places@.len(),
            spec_shown(model).len() == rail.len(),
            forall|p: int|
                0 <= p < rail.len() ==> (#[trigger] rail[p]) == places@[p] && listing::spec_on_rail(
                    all,
                    rail[p],
                ) && spec_shown(model)[p] == spaces@[rail[p]].space,
            from <= places@.len(),
            forall|p: int| 0 <= p < from ==> #[trigger] spec_shown(model)[p] != space,
        ensures
            from < places@.len() ==> spec_shown(model)[from as int] == space,
        decreases places@.len() - from,
    {
        assert(spec_shown(model)[from as int] == spaces@[rail[from as int]].space);
        from += 1;
    }
    if from >= places.len() || to >= places.len() {
        assert(from < places@.len() ==> spec_shown(model).contains(space));
        return None;
    }
    assert(spec_shown(model).index_of(space) == from);
    if from == to {
        let writes: Vec<(u64, OrderWrite)> = Vec::new();
        proof {
            assert(spec_noted(model, writes@) =~= model);
            let shown = spec_shown(model);
            assert(shown.remove(from as int).insert(to as int, space) =~= shown);
        }
        return Some(writes);
    }
    let before = writing::orders_at(&tabs, &places);
    let ghost old = spec_orders_at(all, rail);
    proof {
        writing::lemma_in_line(model);
        assert(moving::spec_lent(before@) == old);
        assert(old.len() == rail.len() && before@.len() == old.len());
    }
    let fresh = moving::deal(&before, from, to);
    proof {
        let new = moving::spec_dealt(old, fresh@);
        assert forall|p: int| 0 <= p < places@.len() implies #[trigger] places@[p]
            < spaces@.len() by {
            assert(listing::spec_on_rail(all, rail[p]));
        }
        assert forall|p: int| 0 <= p < places@.len() implies writing::spec_may_have(
            model[#[trigger] rail[p]],
            new[p],
        ) by {
            writing::lemma_may_have(model, new, from as int, to as int, p);
        }
    }
    let (writes, Ghost(at)) = writing::writes(spaces, &places, &before, &fresh, sharing);
    proof {
        let new = moving::spec_dealt(old, fresh@);
        writing::lemma_noted(model, writes@, at, new, from as int, to as int, sharing);
        writing::lemma_sent_written_out(spaces@, writes@, sharing);
    }
    Some(writes)
}

/// Decides the place an item dragged from `from` has after it is dropped into
/// the gap `gap` of a rail of `len` items. Gap 0 is before the first item, gap
/// `len` behind the last, and any other before the item at `gap`.
///
/// RA-9: `None` exactly when `from` or `gap` is not on the rail, or the gap is
/// one of the two beside the item, where nothing would move. Otherwise the
/// item stands afterwards right before the one that was at `gap`, or last.
/// RA-14: the function has no precondition and never panics.
pub fn drop_to(from: usize, gap: usize, len: usize) -> (to: Option<usize>)
    ensures
        to matches Some(place) ==> spec_drop_to(from as int, gap as int, len as int) == Some(
            place as int,
        ),
        // RA-9. Where nothing would move, or there is no such place.
        to is None <==> from >= len || gap > len || gap == from || gap == from + 1,
        to matches Some(place) ==> place < len && place != from,
        // RA-9. Before the item that was at the gap, or last.
        to matches Some(place) ==> (gap < len ==> place + 1 < len && spec_after(
            len as nat,
            from as int,
            place as int,
        )[place + 1] == gap),
        to matches Some(place) ==> (gap == len ==> place + 1 == len),
{
    if from >= len || gap > len || gap == from || gap == from + 1 {
        None
    } else if gap > from {
        Some(gap - 1)
    } else {
        Some(gap)
    }
}

/// Decides the place an item at `from` has after one step, on or back, on a
/// rail of `len` items.
///
/// RA-9: `None` exactly at the end it would leave by, and for a `from` that is
/// not on the rail. A step never goes round. RA-14: the function has no
/// precondition and never panics.
pub fn step_to(from: usize, len: usize, forward: bool) -> (to: Option<usize>)
    ensures
        to matches Some(place) ==> spec_step_to(from as int, len as int, forward) == Some(
            place as int,
        ),
        forward ==> (to is None <==> from + 1 >= len),
        !forward ==> (to is None <==> from == 0 || from >= len),
        to matches Some(place) ==> (forward ==> place == from + 1),
        to matches Some(place) ==> (!forward ==> place + 1 == from),
{
    if from >= len {
        None
    } else if forward {
        if from + 1 < len {
            Some(from + 1)
        } else {
            None
        }
    } else if from > 0 {
        Some(from - 1)
    } else {
        None
    }
}

/// Moves the account at `from` to `to` on the account rail, and gives the
/// accounts their numbers in the registry. `accounts` are those of one profile
/// as they stand on the rail, by rising number, each with its number. The
/// answer is the rail afterwards, each account with its new number.
///
/// RA-10: the account stands at `to`, and the others stand as they did among
/// themselves. A place keeps its number, so the same numbers are dealt out
/// again. Where two places had the same one, as in an old file, the later gets
/// one more than the place before it, and so on as far as that takes; the
/// numbers always rise from place to place. `None` exactly when `from` or
/// `to` is no place of the rail, or the numbers would pass `u32::MAX`, which
/// takes two that are the same. RA-14: the function has no precondition and
/// never panics.
pub fn arrange_accounts(accounts: &[(u64, u32)], from: usize, to: usize) -> (rail: Option<
    Vec<(u64, u32)>,
>)
    ensures
        rail is None <==> from >= accounts@.len() || to >= accounts@.len() || spec_number_at(
            accounts@,
            accounts@.len() - 1,
        ) > u32::MAX,
        rail is None && from < accounts@.len() && to < accounts@.len() ==> !spec_all_rising(
            accounts@,
        ),
        // RA-10. The accounts, place by place.
        rail matches Some(new) ==> new@.len() == accounts@.len(),
        rail matches Some(new) ==> forall|p: int|
            0 <= p < accounts@.len() ==> (#[trigger] new@[p]).0 == accounts@[if p == to {
                from as int
            } else if from <= p < to {
                p + 1
            } else if to < p <= from {
                p - 1
            } else {
                p
            }].0,
        // RA-10. Their numbers.
        rail matches Some(new) ==> forall|p: int|
            0 <= p < accounts@.len() ==> (#[trigger] new@[p]).1 == spec_number_at(accounts@, p),
        rail matches Some(new) ==> spec_all_rising(new@),
        // RA-10. The same ones dealt out again, where they were different.
        rail matches Some(new) ==> (spec_all_rising(accounts@) ==> forall|p: int|
            0 <= p < accounts@.len() ==> (#[trigger] new@[p]).1 == accounts@[p].1),
{
    if from >= accounts.len() || to >= accounts.len() {
        return None;
    }
    let mut rail: Vec<(u64, u32)> = Vec::new();
    let mut p: usize = 0;
    while p < accounts.len()
        invariant
            from < accounts@.len(),
            to < accounts@.len(),
            p <= accounts@.len(),
            rail@.len() == p,
            forall|q: int|
                0 <= q < p ==> (#[trigger] rail@[q]).0 == accounts@[if q == to {
                    from as int
                } else if from <= q < to {
                    q + 1
                } else if to < q <= from {
                    q - 1
                } else {
                    q
                }].0,
            forall|q: int| 0 <= q < p ==> (#[trigger] rail@[q]).1 == spec_number_at(accounts@, q),
        decreases accounts@.len() - p,
    {
        let was = if p == to {
            from
        } else if from <= p && p < to {
            p + 1
        } else if to < p && p <= from {
            p - 1
        } else {
            p
        };
        let number = if p == 0 || accounts[p].1 > rail[p - 1].1 {
            accounts[p].1
        } else if rail[p - 1].1 < u32::MAX {
            rail[p - 1].1 + 1
        } else {
            proof {
                lemma_numbers_grow(accounts@, p as int, accounts@.len() - 1);
                if spec_all_rising(accounts@) {
                    lemma_numbers_stay(accounts@, p as int);
                }
            }
            return None;
        };
        rail.push((accounts[was].0, number));
        p += 1;
    }
    proof {
        assert(rail@[p - 1].1 == spec_number_at(accounts@, p - 1));
        assert(spec_all_rising(rail@)) by {
            assert forall|a: int, b: int|
                #![trigger rail@[a], rail@[b]]
                0 <= a < b < rail@.len() implies rail@[a].1 < rail@[b].1 by {
                lemma_numbers_grow(accounts@, a, b);
            }
        }
        if spec_all_rising(accounts@) {
            assert forall|p: int| 0 <= p < accounts@.len() implies (#[trigger] rail@[p]).1
                == accounts@[p].1 by {
                lemma_numbers_stay(accounts@, p);
            }
        }
    }
    Some(rail)
}

/// A later place has a greater number.
proof fn lemma_numbers_grow(accounts: Seq<(u64, u32)>, p: int, q: int)
    requires
        0 <= p <= q,
    ensures
        spec_number_at(accounts, q) >= spec_number_at(accounts, p) + (q - p),
    decreases q - p,
{
    if p < q {
        lemma_numbers_grow(accounts, p, q - 1);
    }
}

/// Where the numbers rise by themselves, each place keeps its own.
proof fn lemma_numbers_stay(accounts: Seq<(u64, u32)>, p: int)
    requires
        spec_all_rising(accounts),
        0 <= p < accounts.len(),
    ensures
        spec_number_at(accounts, p) == accounts[p].1,
    decreases p,
{
    if p > 0 {
        lemma_numbers_stay(accounts, p - 1);
        assert(accounts[p - 1].1 < accounts[p].1);
    }
}

/// Decides whether the homeserver's answer to an order that was sent takes
/// away the one kept here. `kept` is what is kept now, `answered` the order
/// that the answer is to, and `more` whether another order of the space was
/// sent, or waits to be sent, and has no answer yet. An order the homeserver
/// accepted is the shared one from then on, and the shell notes it as such in
/// the same step.
///
/// RA-13: exactly when it was accepted, nothing more is on its way, and what
/// is kept is still that order. So a refused one stays, and so does one that a
/// later move has put in its place. Taking it away changes nothing on screen.
/// RA-14: the function has no precondition and never panics.
pub fn drops_kept(kept: Option<&[u8]>, answered: &[u8], accepted: bool, more: bool) -> (drops: bool)
    ensures
        drops == spec_drops_kept(spec_given(kept), answered@, accepted, more),
        !accepted || more || kept is None ==> !drops,
        accepted && !more ==> (kept matches Some(now) ==> (drops <==> now@.len() == answered@.len()
            && forall|x: int| 0 <= x < now@.len() ==> #[trigger] now@[x] == answered@[x])),
        // RA-13. With the accepted one as the shared one, the space has the
        // order it had.
        drops && spec_writable(answered@) ==> forall|before: Option<Seq<u8>>| #[trigger]
            spec_effective(spec_given(kept), before) == spec_effective(None, Some(answered@)),
{
    proof {
        if let Some(now) = kept {
            if now@.len() == answered@.len() && forall|x: int|
                0 <= x < now@.len() ==> #[trigger] now@[x] == answered@[x] {
                assert(now@ =~= answered@);
            }
        }
    }
    match kept {
        Some(now) => accepted && !more && bytes_eq(now, answered),
        None => false,
    }
}

/// RA-2. The order byte by byte from the front is the one by the first
/// difference.
pub proof fn lemma_ra2_by_the_first_difference(a: Seq<u8>, b: Seq<u8>)
    ensures
        spec_less(a, b) <==> spec_sorts_before(a, b),
        !(spec_less(a, b) && spec_less(b, a)),
        !spec_less(a, b) && !spec_less(b, a) <==> a == b,
{
    orders::lemma_less_total(a, b);
    if spec_less(a, b) {
        let k = orders::lemma_less_parts(a, b);
    }
    if spec_sorts_before(a, b) {
        orders::lemma_less_at(a, b, choose|k: int| spec_parts_at(a, b, k));
    }
}

/// RA-2 and RA-4, in values: a space sorts before a letter, a capital before a
/// small one, `10` before `9`, a beginning before what goes on from it, and the
/// empty order before all. An order with a character outside the range or with
/// 51 characters is none, one with 50 is one.
pub proof fn lemma_ra4_orders_in_values()
    ensures
        spec_less(seq![0x20u8], seq![0x61u8]),
        spec_less(seq![0x42u8], seq![0x61u8]),
        spec_less(seq![0x31u8, 0x30u8], seq![0x39u8]),
        spec_less(seq![0x61u8], seq![0x61u8, 0x20u8]),
        spec_less(Seq::<u8>::empty(), seq![0x20u8]),
        !spec_less(seq![0x61u8], seq![0x61u8]),
        spec_read(Some(Seq::empty())) == Some(Seq::<u8>::empty()),
        spec_read(Some(seq![0x20u8, 0x7Eu8])) == Some(seq![0x20u8, 0x7Eu8]),
        spec_read(Some(seq![0x61u8, 0x1Fu8])) is None,
        spec_read(Some(seq![0x7Fu8])) is None,
        spec_read(Some(Seq::new(50, |i: int| 0x61u8))) is Some,
        spec_read(Some(Seq::new(51, |i: int| 0x61u8))) is None,
        // The kept one goes before the shared one, and an invalid or empty
        // kept one does not.
        spec_effective(Some(seq![0x62u8]), Some(seq![0x61u8])) == Some(seq![0x62u8]),
        spec_effective(Some(seq![0x7Fu8]), Some(seq![0x61u8])) == Some(seq![0x61u8]),
        spec_effective(Some(Seq::empty()), Some(seq![0x61u8])) == Some(seq![0x61u8]),
        spec_effective(None, Some(Seq::empty())) == Some(Seq::<u8>::empty()),
        spec_effective(None, Some(seq![0x7Fu8])) is None,
{
    reveal_with_fuel(spec_less, 3);
    assert(!spec_readable(seq![0x7Fu8])) by {
        assert(seq![0x7Fu8][0] == 0x7F);
    }
    assert(!spec_readable(seq![0x61u8, 0x1Fu8])) by {
        assert(seq![0x61u8, 0x1Fu8][1] == 0x1F);
    }
}

/// An entry for the example.
spec fn spec_example_space(
    space: u64,
    top_level: bool,
    choice: SpaceTab,
    order: Option<Seq<u8>>,
) -> RailSpaceModel {
    RailSpaceModel { space, top_level, choice, order }
}

/// The spaces of the example of RA-1 to RA-3. Of the top-level ones, 1 has no
/// order, 2 the order `b`, 3 the order `a` and is taken off, 4 the order `a`,
/// and 5 one that does not count. Of the subspaces, 6 is pinned with the order
/// `b`, 7 is not pinned, 8 is pinned without an order, and 9 was taken off
/// while it was a top-level space. The last entry names 4 again.
pub closed spec fn spec_example_spaces() -> Seq<RailSpaceModel> {
    let (a, b) = (Some(seq![0x61u8]), Some(seq![0x62u8]));
    seq![
        spec_example_space(1, true, SpaceTab::Automatic, None),
        spec_example_space(2, true, SpaceTab::Automatic, b),
        spec_example_space(3, true, SpaceTab::Hidden, a),
        spec_example_space(4, true, SpaceTab::Automatic, a),
        spec_example_space(5, true, SpaceTab::Shown, Some(seq![0x7Fu8])),
        spec_example_space(6, false, SpaceTab::Shown, b),
        spec_example_space(7, false, SpaceTab::Automatic, a),
        spec_example_space(8, false, SpaceTab::Shown, None),
        spec_example_space(9, false, SpaceTab::Hidden, a),
        spec_example_space(4, true, SpaceTab::Hidden, None),
    ]
}

/// RA-1 to RA-3, in values.
pub proof fn lemma_ra1_to_ra3_by_example()
    ensures
        spec_rail(spec_example_spaces()) == seq![4u64, 2, 6, 1, 5, 8],
        spec_outside(spec_example_spaces()) == seq![3u64],
{
    let spaces = spec_example_spaces();
    let (a, b) = (seq![0x61u8], seq![0x62u8]);
    assert(a[0] == 0x61 && b[0] == 0x62);
    assert(!spec_readable(seq![0x7Fu8])) by {
        assert(seq![0x7Fu8][0] == 0x7F);
    }
    // The entries that name their space first and have a tab.
    assert(spaces[3].space == 4 && spaces[9].space == 4);
    let places = seq![3int, 1, 5, 0, 4, 7];
    listing::lemma_rail_entries(spaces);
    listing::lemma_rail_once(spaces);
    let entries = spec_rail_entries(spaces);
    assert forall|i: int|
        #![trigger places.contains(i)]
        #![trigger entries.contains(i)]
        places.contains(i) <==> entries.contains(i) by {
        assert(entries.contains(i) <==> listing::spec_on_rail(spaces, i));
        assert(places[0] == 3 && places[1] == 1 && places[2] == 5 && places[3] == 0 && places[4]
            == 4 && places[5] == 7);
    }
    listing::lemma_one_sequence(spaces, places, entries);
    assert(spec_rail(spaces) =~= seq![4u64, 2, 6, 1, 5, 8]);
    // The one that is listed among the rooms.
    assert(spaces.take(10) =~= spaces);
    let rows = listing::lemma_outside_entries(spaces, 10);
    assert forall|i: int| #[trigger] listing::spec_listed(spaces, i) <==> i == 2 by {}
    assert(listing::spec_listed(spaces, 2));
    assert(rows.contains(2));
    assert(rows.len() == 1) by {
        if rows.len() > 1 {
            assert(rows[0] < rows[1]);
        }
    }
    assert(rows =~= seq![2int]);
    assert(spec_outside(spaces) =~= seq![3u64]);
}

/// RA-3. Every top-level space is in one of the two lists and not in both,
/// and a subspace is never among the rooms.
pub proof fn lemma_ra3_on_the_rail_or_among_the_rooms(spaces: Seq<RailSpaceModel>, i: int)
    requires
        0 <= i < spaces.len(),
        spec_is_first(spaces, i),
    ensures
        spaces[i].top_level ==> (spec_outside(spaces).contains(spaces[i].space) <==> !spec_rail(
            spaces,
        ).contains(spaces[i].space)),
        !spaces[i].top_level ==> !spec_outside(spaces).contains(spaces[i].space),
{
    let entries = spec_rail_entries(spaces);
    let space = spaces[i].space;
    listing::lemma_outside_names(spaces, i);
    listing::lemma_rail_entries(spaces);
    listing::lemma_rail_once(spaces);
    if spec_rail(spaces).contains(space) {
        let j = entries[spec_rail(spaces).index_of(space)];
        assert(listing::spec_on_rail(spaces, j));
        assert(i == j);
    }
    if listing::spec_on_rail(spaces, i) {
        assert(entries.contains(i));
        let a = entries.index_of(i);
        assert(spec_rail(spaces)[a] == space);
    }
}

/// RA-5, over the rail itself: the spaces later have other orders, which land
/// the move on those of the rail, and every order that is not the old one is
/// one that counts. Then the rail is the one shown before with the item at
/// `from` taken out and put in at `to`.
pub proof fn lemma_ra5_the_rail_after_a_move(
    spaces: Seq<RailSpaceModel>,
    later: Seq<RailSpaceModel>,
    from: int,
    to: int,
)
    requires
        later.len() == spaces.len(),
        forall|i: int|
            0 <= i < spaces.len() ==> (#[trigger] later[i]) == (RailSpaceModel {
                order: later[i].order,
                ..spaces[i]
            }),
        0 <= from < spec_rail_entries(spaces).len(),
        0 <= to < spec_rail_entries(spaces).len(),
        spec_lands(
            spec_orders_at(spaces, spec_rail_entries(spaces)),
            spec_orders_at(later, spec_rail_entries(spaces)),
            from,
            to,
        ),
        forall|i: int|
            0 <= i < spaces.len() && #[trigger] spec_rail_entries(spaces).contains(i)
                && later[i].order != spaces[i].order ==> spec_read(later[i].order) is Some,
    ensures
        spec_rail(later) == spec_rail(spaces).remove(from).insert(to, spec_rail(spaces)[from]),
{
    let places = spec_rail_entries(spaces);
    let (old, new) = (spec_orders_at(spaces, places), spec_orders_at(later, places));
    assert(old.len() == places.len());
    let after = spec_after(old.len(), from, to);
    let moved = after.map_values(|p: int| places[p]);
    listing::lemma_rail_entries(spaces);
    listing::lemma_rail_once(spaces);
    listing::lemma_rail_entries(later);
    listing::lemma_rail_once(later);
    moving::lemma_after(places.len(), from, to);
    // Each place of the rail keeps its space, and its order or another.
    assert forall|p: int| 0 <= p < places.len() implies {
        &&& listing::spec_on_rail(spaces, #[trigger] places[p])
        &&& later[places[p]].order != spaces[places[p]].order ==> spec_read(new[p]) is Some
    } by {
        assert(places.contains(places[p]));
    }
    assert(listing::spec_ranked(later, moved)) by {
        assert forall|a: int, b: int|
            #![trigger moved[a], moved[b]]
            0 <= a < b < moved.len() implies listing::spec_before(later, moved[a], moved[b]) by {
            let (p, q) = (after[a], after[b]);
            assert(spec_settled(old, new, p, q));
            assert(listing::spec_on_rail(spaces, places[p]));
            assert(listing::spec_on_rail(spaces, places[q]));
            if p < q {
                assert(listing::spec_before(spaces, places[p], places[q]));
                if let Some(it) = spec_read(new[p]) {
                    orders::lemma_less_total(it, it);
                }
            }
        }
    }
    let entries = spec_rail_entries(later);
    assert forall|i: int|
        #![trigger moved.contains(i)]
        #![trigger entries.contains(i)]
        moved.contains(i) <==> entries.contains(i) by {
        assert(entries.contains(i) <==> listing::spec_on_rail(later, i));
        if 0 <= i < spaces.len() {
            assert(later[i].space == spaces[i].space);
            assert(spec_has_tab(later[i]) == spec_has_tab(spaces[i]));
            assert forall|j: int| 0 <= j < i implies (#[trigger] later[j]).space
                == spaces[j].space by {}
            assert(spec_is_first(later, i) <==> spec_is_first(spaces, i)) by {
                if spec_is_first(later, i) {
                    assert forall|j: int| 0 <= j < i implies (#[trigger] spaces[j]).space
                        != spaces[i].space by {
                        assert(later[j].space != later[i].space);
                    }
                }
            }
        }
        if moved.contains(i) {
            let a = moved.index_of(i);
            assert(places[after[a]] == i);
            assert(places.contains(i));
        }
        if places.contains(i) {
            let a = moving::spec_now(from, to, places.index_of(i));
            assert(moved[a] == i);
        }
    }
    assert(moved.no_duplicates()) by {
        assert forall|a: int, b: int| 0 <= a < b < moved.len() implies moved[a] != moved[b] by {
            assert(moving::spec_now(from, to, after[a]) != moving::spec_now(from, to, after[b]));
        }
    }
    listing::lemma_one_sequence(later, moved, entries);
    let rail = spec_rail(spaces);
    let then = spec_rail(later);
    assert forall|a: int| 0 <= a < then.len() implies #[trigger] then[a] == rail.remove(
        from,
    ).insert(to, rail[from])[a] by {
        assert(listing::spec_on_rail(spaces, places[after[a]]));
        assert(then[a] == later[moved[a]].space);
        assert(rail[after[a]] == then[a]);
    }
    assert(then =~= rail.remove(from).insert(to, rail[from]));
}

/// The orders of the example of RA-5 and RA-7: `a`, `c`, `c` and two spaces
/// without one.
pub closed spec fn spec_example_orders() -> Seq<Option<Seq<u8>>> {
    seq![Some(seq![0x61u8]), Some(seq![0x63u8]), Some(seq![0x63u8]), None, None]
}

/// RA-5, in values, on the rail `a`, `c`, `c`, none, none.
///
/// - The last one goes to place 1: `b` lands it; `a` or `c`, which a neighbour
///   has, does not, and neither does `d`, or nothing.
/// - The first one goes to place 3: it needs an order behind the space without
///   one before it, which needs one too. An order for the moved one alone
///   does not land it.
/// - The two with the same order change places: only a new order can say so.
pub proof fn lemma_ra5_landing_in_values()
    ensures
        ({
            let old = spec_example_orders();
            let (a, b, c, d, e) = (
                Some(seq![0x61u8]),
                Some(seq![0x62u8]),
                Some(seq![0x63u8]),
                Some(seq![0x64u8]),
                Some(seq![0x65u8]),
            );
            &&& spec_lands(old, seq![a, c, c, None, b], 4, 1)
            &&& !spec_lands(old, seq![a, c, c, None, a], 4, 1)
            &&& !spec_lands(old, seq![a, c, c, None, c], 4, 1)
            &&& !spec_lands(old, seq![a, c, c, None, d], 4, 1)
            &&& !spec_lands(old, old, 4, 1)
            &&& spec_lands(old, seq![e, c, c, d, None], 0, 3)
            &&& !spec_lands(old, seq![d, c, c, e, None], 0, 3)
            &&& !spec_lands(old, seq![e, c, c, None, None], 0, 3)
            &&& spec_lands(old, seq![a, c, b, None, None], 2, 1)
            &&& spec_lands(old, seq![a, d, c, None, None], 1, 2)
            &&& !spec_lands(old, old, 1, 2)
        }),
{
    reveal_with_fuel(spec_less, 3);
    let old = spec_example_orders();
    let none = None::<Seq<u8>>;
    let (a, b, c, d, e) = (
        Some(seq![0x61u8]),
        Some(seq![0x62u8]),
        Some(seq![0x63u8]),
        Some(seq![0x64u8]),
        Some(seq![0x65u8]),
    );
    assert(a->0[0] == 0x61 && b->0[0] == 0x62 && c->0[0] == 0x63 && d->0[0] == 0x64 && e->0[0]
        == 0x65);
    // The places, as they stand after each move.
    let (one, two, three) = (
        seq![0int, 4, 1, 2, 3],
        seq![1int, 2, 3, 0, 4],
        seq![0int, 2, 1, 3, 4],
    );
    assert(spec_after(5, 4, 1) =~= one);
    assert(spec_after(5, 0, 3) =~= two);
    assert(spec_after(5, 2, 1) =~= three);
    assert(spec_after(5, 1, 2) =~= three);
    // For each that does not land, two places that stand wrong.
    assert(!spec_settled(old, seq![a, c, c, none, a], one[0], one[1]));
    assert(!spec_settled(old, seq![a, c, c, none, c], one[1], one[2]));
    assert(!spec_settled(old, seq![a, c, c, none, d], one[1], one[2]));
    assert(!spec_settled(old, old, one[1], one[2]));
    assert(!spec_settled(old, seq![d, c, c, e, none], two[2], two[3]));
    assert(!spec_settled(old, seq![e, c, c, none, none], two[2], two[3]));
    assert(!spec_settled(old, old, three[1], three[2]));
}

/// In the example, the first one behind a space without an order.
proof fn lemma_example_behind()
    ensures
        spec_after(5, 0, 3) == seq![1int, 2, 3, 0, 4],
        !spec_all_ordered(spec_example_orders(), 0, 3),
        spec_last_len(spec_example_orders(), 0) == 1,
{
    let orders = spec_example_orders();
    assert(seq![0x63u8][0] == 0x63);
    assert(spec_after(5, 0, 3) =~= seq![1int, 2, 3, 0, 4]);
    assert(spec_ahead(0, 3, 3) && spec_read(orders[3]) is None);
    assert(spec_is_last_ordered(orders, 0, 2));
    assert forall|q: int| spec_is_last_ordered(orders, 0, q) implies q == 2 by {
        if q < 2 {
            assert(spec_read(orders[2]) is Some);
        }
    }
}

/// In the example, nothing goes between the two with the same order.
proof fn lemma_example_no_room()
    ensures
        !spec_has_room(spec_example_orders(), 0, 1),
{
    let orders = spec_example_orders();
    let c = seq![0x63u8];
    assert(c[0] == 0x63);
    assert(spec_after(5, 0, 1) =~= seq![1int, 0, 2, 3, 4]);
    assert(spec_all_ordered(orders, 0, 1));
    assert(spec_lower(orders, 0, 1) == Some(c) && spec_upper(orders, 0, 1) == Some(c));
    assert forall|order: Seq<u8>| #[trigger] spec_writable(order) implies !spec_between(
        Some(c),
        order,
        Some(c),
    ) by {
        orders::lemma_less_total(c, order);
    }
}

/// RA-7, in values, on the rail `a`, `c`, `c`, none, none.
///
/// - The last one goes to place 1 or to the front: it alone gets an order.
/// - The first one goes to place 3: it gets one, and so does the space without
///   an order that it comes to stand behind. The two with `c` do not, and
///   neither does the last.
/// - The first one goes between the two with `c`: there is no room, and every
///   space gets one.
/// - On a rail `a`, `a` and a space: none goes between `a` and `a` with a
///   space behind it, since nothing sorts between them.
pub proof fn lemma_ra7_who_changes_in_values()
    ensures
        ({
            let orders = spec_example_orders();
            let tight = seq![Some(seq![0x61u8]), Some(seq![0x61u8, 0x20u8]), None];
            &&& forall|p: int| 0 <= p < 5 ==> (#[trigger] spec_gets(orders, 4, 1, p) <==> p == 4)
            &&& forall|p: int| 0 <= p < 5 ==> (#[trigger] spec_gets(orders, 4, 0, p) <==> p == 4)
            &&& forall|p: int|
                0 <= p < 5 ==> (#[trigger] spec_gets(orders, 0, 3, p) <==> p == 0 || p == 3)
            &&& forall|p: int| 0 <= p < 5 ==> #[trigger] spec_gets(orders, 0, 1, p)
            &&& !spec_has_room(tight, 2, 1)
            &&& spec_has_room(tight, 2, 0)
        }),
{
    reveal_with_fuel(spec_less, 3);
    let orders = spec_example_orders();
    let tight = seq![Some(seq![0x61u8]), Some(seq![0x61u8, 0x20u8]), None];
    let (front, a, b, c) = (seq![0x41u8], seq![0x61u8], seq![0x62u8], seq![0x63u8]);
    assert(front[0] == 0x41 && a[0] == 0x61 && b[0] == 0x62 && c[0] == 0x63);
    // To place 1, and to the front.
    assert(spec_after(5, 4, 1) =~= seq![0int, 4, 1, 2, 3]);
    assert(spec_after(5, 4, 0) =~= seq![4int, 0, 1, 2, 3]);
    assert(spec_writable(b) && spec_between(spec_lower(orders, 4, 1), b, spec_upper(orders, 4, 1)));
    assert(spec_writable(front) && spec_between(
        spec_lower(orders, 4, 0),
        front,
        spec_upper(orders, 4, 0),
    ));
    // Behind a space without an order.
    lemma_example_behind();
    lemma_example_no_room();
    // Before and behind an `a`.
    assert(spec_after(3, 2, 1) =~= seq![0int, 2, 1]);
    assert(spec_after(3, 2, 0) =~= seq![2int, 0, 1]);
    assert(spec_writable(front) && spec_between(
        spec_lower(tight, 2, 0),
        front,
        spec_upper(tight, 2, 0),
    ));
    assert(!spec_has_room(tight, 2, 1)) by {
        let (l, u) = (a, seq![0x61u8, 0x20u8]);
        assert(u[0] == 0x61 && u[1] == 0x20);
        assert(spec_readable(u));
        assert(spec_lower(tight, 2, 1) == Some(l) && spec_upper(tight, 2, 1) == Some(u));
        assert(spec_all_ordered(tight, 2, 1));
        assert forall|order: Seq<u8>| #[trigger] spec_writable(order) implies !spec_between(
            Some(l),
            order,
            Some(u),
        ) by {
            if spec_less(l, order) && spec_less(order, u) {
                let j = orders::lemma_less_parts(l, order);
                let k = orders::lemma_less_parts(order, u);
                assert(order[j] >= 0x20);
            }
        }
    }
}

/// RA-8, in values: the most characters of a new order. Between `a` and `c`,
/// behind `O` and before `O`, one; between `a` and `b`, behind `~` and before
/// `!`, two. On the rail `a`, `c`, `c`, none, none: two for the first one to go
/// behind a space without an order, and one for each where all get one.
pub proof fn lemma_ra8_lengths_in_values()
    ensures
        spec_longest_between(Some(seq![0x61u8]), Some(seq![0x63u8])) == 1,
        spec_longest_between(Some(seq![0x4Fu8]), None) == 1,
        spec_longest_between(None, Some(seq![0x4Fu8])) == 1,
        spec_longest_between(None, None) == 1,
        spec_longest_between(Some(seq![0x61u8]), Some(seq![0x62u8])) == 2,
        spec_longest_between(Some(seq![0x7Eu8]), None) == 2,
        spec_longest_between(None, Some(seq![0x21u8])) == 2,
        spec_longest(spec_example_orders(), 0, 3) == 2,
        spec_longest(spec_example_orders(), 0, 1) == 1,
{
    reveal_with_fuel(spec_less, 3);
    let (a, b, c, o, tilde, bang) = (
        seq![0x61u8],
        seq![0x62u8],
        seq![0x63u8],
        seq![0x4Fu8],
        seq![0x7Eu8],
        seq![0x21u8],
    );
    assert(spec_nudged(a, 1) =~= b);
    assert(spec_nudged(b, -1) =~= a);
    assert(spec_less(a, b) && spec_less(b, c) && !spec_less(b, b) && !spec_less(a, a));
    assert(spec_less(o, spec_nudged(o, 1)));
    assert(spec_less(spec_nudged(o, -1), o));
    lemma_example_behind();
    lemma_example_no_room();
}

/// RA-8. Between two different orders there is room, where the lower one has
/// fewer than 50 characters and the upper one does not end in a space: which
/// is what an order that Kyubi writes leaves for the next move.
pub proof fn lemma_ra8_room_beside_an_order(lower: Seq<u8>, upper: Seq<u8>)
    requires
        spec_readable(lower),
        spec_writable(upper),
        spec_less(lower, upper),
        lower.len() < 50,
        upper.last() != 0x20,
    ensures
        exists|order: Seq<u8>| #[trigger]
            spec_writable(order) && spec_less(lower, order) && spec_less(order, upper),
{
    let order = lower.push(0x20);
    let k = orders::lemma_less_parts(lower, upper);
    orders::lemma_less_at(lower, order, lower.len() as int);
    assert(upper[k] >= 0x20);
    if k < lower.len() || upper[k] > 0x20 {
        orders::lemma_less_at(order, upper, k);
    } else {
        orders::lemma_less_at(order, upper, k + 1);
    }
    assert(spec_writable(order));
}

/// RA-9. A step is the drop into the gap behind the next item, or before the
/// one before; a step on and a step back undo each other.
pub proof fn lemma_ra9_a_step_is_a_drop(from: int, len: int)
    requires
        0 <= from < len,
    ensures
        spec_step_to(from, len, true) == spec_drop_to(from, from + 2, len),
        spec_step_to(from, len, false) == spec_drop_to(from, from - 1, len),
        spec_step_to(from, len, true) matches Some(to) ==> spec_step_to(to, len, false) == Some(
            from,
        ),
        spec_step_to(from, len, false) matches Some(to) ==> spec_step_to(to, len, true) == Some(
            from,
        ),
{
}

/// RA-10, in values: the numbers of four places. Different ones stay as they
/// are, two that are the same are told apart, which may move the next, and
/// `u32::MAX` twice is too much.
pub proof fn lemma_ra10_numbers_in_values()
    ensures
        ({
            let old = seq![(9u64, 2u32), (8, 5), (7, 6), (6, 9)];
            let same = seq![(9u64, 3u32), (8, 3), (7, 4), (6, 9)];
            let last = seq![(9u64, u32::MAX), (8, u32::MAX)];
            &&& spec_number_at(old, 0) == 2 && spec_number_at(old, 1) == 5
            &&& spec_number_at(old, 2) == 6 && spec_number_at(old, 3) == 9
            &&& spec_number_at(same, 0) == 3 && spec_number_at(same, 1) == 4
            &&& spec_number_at(same, 2) == 5 && spec_number_at(same, 3) == 9
            &&& spec_number_at(last, 1) > u32::MAX
        }),
{
    reveal_with_fuel(spec_number_at, 5);
}

/// RA-11 and RA-12. No move is lost: the space has the order the move gave
/// it, or else the one it had; and with sharing on, a top-level space of the
/// rail that has an order of its own has the one that is sent now, or that is
/// on its way, or, where neither is, that the homeserver has. An order kept
/// here is let go only while nothing is on its way.
pub proof fn lemma_ra12_no_move_is_lost(one: ArrangedModel, order: Option<Seq<u8>>, sharing: bool)
    requires
        order == spec_effective(one.kept, one.shared) || (order matches Some(new) && spec_writable(
            new,
        )),
    ensures
        ({
            let held = spec_held(one.kept, spec_kept_after(one, order, sharing));
            &&& spec_effective(held, one.shared) == order
            &&& spec_kept_after(one, order, sharing) is Drop ==> sharing && one.top_level
                && one.sent is None && one.shared == order
            &&& sharing && one.top_level && spec_has_tab(spec_tab(one)) && spec_own(held) is Some
                ==> spec_shares(one, order, sharing) || (if one.sent is Some {
                one.sent
            } else {
                one.shared
            }) == order
        }),
{
}

/// RA-11 to RA-13, in values: a top-level space whose shared order is `a` is
/// given `b`. In turn:
///
/// - with sharing off, `b` is kept and nothing is sent, then or at the next
///   move, and no answer is awaited;
/// - with sharing on, `b` is kept and sent;
/// - a pinned subspace keeps `b` and sends nothing, sharing on or not;
/// - accepted, `b` is no longer kept;
/// - refused, it stays, and the next move sends it although it does not move
///   this space;
/// - a space that only has its shared order sends nothing, and neither does
///   one without an order;
/// - once the homeserver has `b`, a kept `b` goes, but only with sharing on.
pub proof fn lemma_ra12_one_move_in_values(space: u64)
    ensures
        ({
            let (a, b) = (Some(seq![0x61u8]), Some(seq![0x62u8]));
            let first = ArrangedModel {
                space,
                top_level: true,
                choice: SpaceTab::Automatic,
                kept: None,
                shared: a,
                sent: None,
            };
            let later = ArrangedModel { kept: b, ..first };
            let bare = ArrangedModel { shared: None, ..first };
            let there = ArrangedModel { shared: b, ..later };
            let pinned = ArrangedModel { top_level: false, choice: SpaceTab::Shown, ..first };
            &&& spec_kept_after(first, b, false) == KeptModel::Keep(b->0)
            &&& !spec_shares(first, b, false)
            &&& !spec_shares(later, b, false)
            &&& spec_kept_after(first, b, true) == KeptModel::Keep(b->0)
            &&& spec_shares(first, b, true)
            &&& spec_own_after(first, b) == b
            &&& spec_kept_after(pinned, b, true) == KeptModel::Keep(b->0)
            &&& !spec_shares(pinned, b, true)
            &&& spec_drops_kept(b, b->0, true, false)
            &&& !spec_drops_kept(b, b->0, false, false)
            &&& spec_shares(later, b, true)
            &&& spec_own_after(later, b) == b
            &&& spec_kept_after(later, b, true) is Unchanged
            &&& !spec_shares(first, a, true)
            &&& !spec_shares(bare, None, true)
            &&& spec_kept_after(there, b, true) is Drop
            &&& !spec_shares(there, b, true)
            &&& spec_kept_after(there, b, false) is Unchanged
        }),
{
    let (a, b) = (seq![0x61u8], seq![0x62u8]);
    assert(a[0] == 0x61 && b[0] == 0x62);
    assert(spec_writable(a) && spec_writable(b));
}

/// RA-11 to RA-13, in values, two moves before an answer: a top-level space
/// whose shared order is `b` is given `d` and then `b` again, with sharing on.
///
/// - `d` is kept and sent. While it is on its way, a move of another space
///   sends nothing of this one, and keeps `d` even where the account data
///   shows it already.
/// - The second move keeps `b` and sends it, although `b` is what the
///   homeserver had.
/// - The answer to `d` changes nothing here, accepted, refused or come twice:
///   the space has `b`.
/// - The answer to `b` then takes the kept order away, if it was accepted. If
///   not, `b` stays, and the next move sends it.
/// - Given `d` once more while `b` waits, `d` is sent again, and the answer to
///   the first `d` does not take the kept one away.
pub proof fn lemma_ra13_two_moves_in_values(space: u64)
    ensures
        ({
            let (b, d) = (Some(seq![0x62u8]), Some(seq![0x64u8]));
            let first = ArrangedModel {
                space,
                top_level: true,
                choice: SpaceTab::Automatic,
                kept: None,
                shared: b,
                sent: None,
            };
            let second = ArrangedModel { kept: d, sent: d, ..first };
            let seen = ArrangedModel { shared: d, ..second };
            let third = ArrangedModel { kept: b, sent: b, ..first };
            let refused = ArrangedModel { kept: b, shared: d, ..first };
            &&& spec_kept_after(first, d, true) == KeptModel::Keep(d->0)
            &&& spec_shares(first, d, true) && spec_own_after(first, d) == d
            &&& spec_kept_after(second, d, true) is Unchanged && !spec_shares(second, d, true)
            &&& spec_kept_after(seen, d, true) is Unchanged && !spec_shares(seen, d, true)
            &&& spec_kept_after(second, b, true) == KeptModel::Keep(b->0)
            &&& spec_shares(second, b, true) && spec_own_after(second, b) == b
            &&& !spec_drops_kept(b, d->0, true, true) && !spec_drops_kept(b, d->0, false, true)
            &&& !spec_drops_kept(b, d->0, true, false)
            &&& spec_effective(b, d) == b
            &&& spec_drops_kept(b, b->0, true, false) && spec_effective(None, b) == b
            &&& !spec_drops_kept(b, b->0, false, false)
            &&& spec_shares(refused, b, true) && spec_own_after(refused, b) == b
            &&& spec_kept_after(third, d, true) == KeptModel::Keep(d->0)
            &&& spec_shares(third, d, true) && spec_own_after(third, d) == d
            &&& !spec_drops_kept(d, d->0, true, true)
        }),
{
    let (b, d) = (seq![0x62u8], seq![0x64u8]);
    assert(b[0] == 0x62 && d[0] == 0x64);
    assert(spec_writable(b) && spec_writable(d));
}

} // verus!
