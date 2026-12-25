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
//! - [`effective_order`] and [`moved`]: the order a space has, and the new
//!   orders after a move;
//! - [`drop_to`] and [`step_to`]: the place an item goes to, by a drop or by
//!   a key;
//! - [`order_write`] and [`drops_kept`]: what is kept and sent after a move,
//!   by [`ShareOrderPermit`], and what an answer changes;
//! - [`account_order`] and [`move_item`]: the account rail.
//!
//! Spaces and accounts are the shell's own numbers, never IDs. A *place* is
//! an index into a rail as it is shown, from 0.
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

/// What the move gave one space of the rail, and what is known of its orders.
#[derive(Clone, Copy)]
pub struct MovedSpace<'a> {
    /// The shell's number for the space.
    pub space: u64,
    /// Whether no joined space holds it.
    pub top_level: bool,
    /// The order the move gives it, where [`moved`] names its place.
    pub new: Option<&'a [u8]>,
    /// The order kept here before the move.
    pub kept: Option<&'a [u8]>,
    /// The order in the account data on the homeserver.
    pub shared: Option<&'a [u8]>,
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

/// A [`MovedSpace`] in a specification.
pub ghost struct MovedModel {
    /// The space.
    pub space: u64,
    /// Whether it is a top-level space.
    pub top_level: bool,
    /// The order the move gives it.
    pub new: Option<Seq<u8>>,
    /// The order kept here.
    pub kept: Option<Seq<u8>>,
    /// The order on the homeserver.
    pub shared: Option<Seq<u8>>,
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
    /// The space after the move.
    pub moved: MovedModel,
    /// Whether `navigator.share_space_order` was on.
    pub sharing: bool,
}

/// The permission to write one space's order into the account data on the
/// homeserver, once. Its fields are private and it cannot be copied: the only
/// way to one is [`order_write`], and the call that sends takes it by value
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

impl View for MovedSpace<'_> {
    type V = MovedModel;

    open spec fn view(&self) -> MovedModel {
        MovedModel {
            space: self.space,
            top_level: self.top_level,
            new: spec_given(self.new),
            kept: spec_given(self.kept),
            shared: spec_given(self.shared),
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

/// RA-4. An order that is kept here or given by a move, and none for one that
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

/// The orders of the spaces on the rail, by their places: what [`moved`] is
/// given.
pub open spec fn spec_rail_orders(spaces: Seq<RailSpaceModel>) -> Seq<Option<Seq<u8>>> {
    spec_rail_entries(spaces).map_values(|i: int| spaces[i].order)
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
/// The orders given, in a specification.
pub open spec fn spec_orders(orders: Seq<Option<Vec<u8>>>) -> Seq<Option<Seq<u8>>> {
    Seq::new(orders.len(), |p: int| spec_bytes(orders[p]))
}

/// The changes, in a specification: a place, and its new order.
pub open spec fn spec_changes(changes: Seq<(usize, Vec<u8>)>) -> Seq<(int, Seq<u8>)> {
    Seq::new(changes.len(), |c: int| (changes[c].0 as int, changes[c].1@))
}

/// The places after the move, by those before it: the one at `from` taken out
/// and put in at `to`.
pub open spec fn spec_after(len: nat, from: int, to: int) -> Seq<int> {
    Seq::new(len, |p: int| p).remove(from).insert(to, from)
}

/// Whether a change names the place `p`.
pub open spec fn spec_named(changes: Seq<(int, Seq<u8>)>, p: int) -> bool {
    exists|c: int| 0 <= c < changes.len() && (#[trigger] changes[c]).0 == p
}

/// The orders once the changes are made.
pub closed spec fn spec_applied(orders: Seq<Option<Seq<u8>>>, changes: Seq<(int, Seq<u8>)>) -> Seq<
    Option<Seq<u8>>,
>
    decreases changes.len(),
{
    if changes.len() == 0 {
        orders
    } else {
        let before = spec_applied(orders, changes.drop_last());
        let (p, order) = changes.last();
        if 0 <= p < orders.len() {
            before.update(p, Some(order))
        } else {
            before
        }
    }
}

/// RA-5. Whether the place `p` stands before the place `q` once the changes
/// are made, whatever order the spaces are given in: by their orders; or
/// because neither changed, their orders are equal or both none, and `p` stood
/// before `q`.
pub open spec fn spec_settled(
    orders: Seq<Option<Seq<u8>>>,
    changes: Seq<(int, Seq<u8>)>,
    p: int,
    q: int,
) -> bool {
    let new = spec_applied(orders, changes);
    match (spec_read(new[p]), spec_read(new[q])) {
        (Some(a), Some(b)) => spec_less(a, b) || (a == b && !spec_named(changes, p) && !spec_named(
            changes,
            q,
        ) && p < q),
        (Some(_), None) => true,
        (None, Some(_)) => false,
        (None, None) => p < q,
    }
}

/// RA-5. The changes move the item at `from` to `to` and nothing else: any
/// two places stand after them as `spec_after` has them.
pub open spec fn spec_lands(
    orders: Seq<Option<Seq<u8>>>,
    changes: Seq<(int, Seq<u8>)>,
    from: int,
    to: int,
) -> bool {
    let after = spec_after(orders.len(), from, to);
    forall|a: int, b: int|
        #![trigger after[a], after[b]]
        0 <= a < b < after.len() ==> spec_settled(orders, changes, after[a], after[b])
}

/// Whether the orders are those of a rail as it is shown.
pub open spec fn spec_in_order(orders: Seq<Option<Seq<u8>>>) -> bool {
    forall|p: int, q: int|
        #![trigger orders[p], orders[q]]
        0 <= p < q < orders.len() ==> spec_comes_first(orders[p], p, orders[q], q)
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

/// Whether `order` sorts between the two neighbours of the moved one, where it
/// has them and they have orders.
pub open spec fn spec_between(
    orders: Seq<Option<Seq<u8>>>,
    from: int,
    to: int,
    order: Seq<u8>,
) -> bool {
    let after = spec_after(orders.len(), from, to);
    &&& to > 0 ==> (spec_read(orders[after[to - 1]]) matches Some(lower) ==> spec_less(
        lower,
        order,
    ))
    &&& to + 1 < after.len() ==> (spec_read(orders[after[to + 1]]) matches Some(upper)
        ==> spec_less(order, upper))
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
            spec_writable(order) && spec_between(orders, from, to, order)
    } else {
        forall|q: int| #[trigger]
            spec_is_last_ordered(orders, from, q) ==> spec_read(orders[q])->0.len() <= 40
    }
}

/// Whether `q` is the last place but the moved one that has an order.
pub open spec fn spec_is_last_ordered(orders: Seq<Option<Seq<u8>>>, from: int, q: int) -> bool {
    &&& 0 <= q < orders.len()
    &&& q != from
    &&& spec_read(orders[q]) is Some
    &&& forall|p: int| q < p < orders.len() && p != from ==> spec_read(#[trigger] orders[p]) is None
}

/// RA-7. Whether only the places that need it get a new order.
pub open spec fn spec_only_needed(orders: Seq<Option<Seq<u8>>>, from: int, to: int) -> bool {
    spec_in_order(orders) && spec_has_room(orders, from, to)
}

/// RA-8. Whether the moved one goes alone between neighbours that leave no
/// good place: one has 50 characters, or the upper one ends in a space.
pub open spec fn spec_is_cramped(orders: Seq<Option<Seq<u8>>>, from: int, to: int) -> bool {
    let after = spec_after(orders.len(), from, to);
    &&& spec_only_needed(orders, from, to)
    &&& spec_all_ordered(orders, from, to)
    &&& {
        ||| to > 0 && (spec_read(orders[after[to - 1]]) matches Some(lower) && lower.len() == 50)
        ||| to + 1 < after.len() && (spec_read(orders[after[to + 1]]) matches Some(upper) && (
        upper.len() == 50 || upper.last() == 0x20))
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
/// `list` with those of `more` behind it that `among` has and `list` does not
/// hold yet, each once, by a walk over `more`.
pub closed spec fn spec_joined(list: Seq<u64>, more: Seq<u64>, among: Seq<u64>) -> Seq<u64>
    decreases more.len(),
{
    if more.len() == 0 {
        list
    } else {
        let before = spec_joined(list, more.drop_last(), among);
        if among.contains(more.last()) && !before.contains(more.last()) {
            before.push(more.last())
        } else {
            before
        }
    }
}

/// RA-10. The accounts of the profile in the order of their rail.
pub closed spec fn spec_account_order(saved: Seq<u64>, live: Seq<u64>) -> Seq<u64> {
    spec_joined(spec_joined(Seq::empty(), saved, live), live, live)
}

/// Whether `i` is the first place at which `list` has `item`.
pub open spec fn spec_first_at(list: Seq<u64>, i: int, item: u64) -> bool {
    &&& 0 <= i < list.len()
    &&& list[i] == item
    &&& forall|j: int| 0 <= j < i ==> #[trigger] list[j] != item
}

/// Whether `list` has both, `a` before `b`, each taken at its first place.
pub open spec fn spec_stands_ahead(list: Seq<u64>, a: u64, b: u64) -> bool {
    exists|i: int, j: int| #[trigger]
        spec_first_at(list, i, a) && #[trigger] spec_first_at(list, j, b) && i < j
}

// What is kept and what is sent.
/// RA-11. The order of the space that is Kyubi's own after the move: the new
/// one, else the one kept here.
pub closed spec fn spec_own_after(moved: MovedModel) -> Option<Seq<u8>> {
    if spec_own(moved.new) is Some {
        spec_own(moved.new)
    } else {
        spec_own(moved.kept)
    }
}

/// RA-12. The order the space has after the move.
pub closed spec fn spec_order_after(moved: MovedModel) -> Option<Seq<u8>> {
    spec_effective(spec_own_after(moved), moved.shared)
}

/// RA-12. Whether the order of the space is sent.
pub closed spec fn spec_shares(moved: MovedModel, sharing: bool) -> bool {
    &&& sharing
    &&& moved.top_level
    &&& spec_order_after(moved) is Some
    &&& spec_order_after(moved) != spec_read(moved.shared)
}

/// RA-12. Whether the facts allow what a permit permits.
pub closed spec fn spec_may_share(issued: ShareIssue, permitted: ShareModel) -> bool {
    &&& spec_shares(issued.moved, issued.sharing)
    &&& permitted.space == issued.moved.space
    &&& spec_order_after(issued.moved) == Some(permitted.order)
    &&& spec_writable(permitted.order)
}

/// RA-11. What becomes of the order kept here.
pub closed spec fn spec_kept_after(moved: MovedModel, sharing: bool) -> KeptModel {
    let own = spec_own_after(moved);
    if sharing && moved.top_level && own is Some && own == moved.shared {
        // The homeserver has it already.
        if spec_own(moved.kept) is Some {
            KeptModel::Drop
        } else {
            KeptModel::Unchanged
        }
    } else {
        match spec_own(moved.new) {
            Some(new) => KeptModel::Keep(new),
            None => KeptModel::Unchanged,
        }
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

/// RA-13. Whether an answer of the homeserver takes the kept order away.
pub closed spec fn spec_drops_kept(kept: Option<Seq<u8>>, sent: Seq<u8>, accepted: bool) -> bool {
    accepted && kept == Some(sent)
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
    // Stub of the frozen spec: an empty rail. The prover writes the body.
    let _ = spaces;
    Vec::new()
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
    // Stub of the frozen spec: no row. The prover writes the body.
    let _ = spaces;
    Vec::new()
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
    // Stub of the frozen spec: no order. The prover writes the body.
    let _ = (kept, shared);
    None
}

/// Decides which spaces of the rail get a new order when the one at `from` is
/// moved to `to`, and which. `orders` holds the orders of the spaces on the
/// rail as it is shown, and `to` is the place the space has afterwards. A
/// change is a place in `orders` and its new order; the changes are given by
/// rising place.
///
/// - RA-6: `None` exactly when `from` or `to` is no place of the rail. No
///   change where the two are equal. Every order written has 1 to 50
///   characters from U+0020 to U+007E.
/// - RA-5: with the changes made, [`rail`] shows the same spaces with that one
///   moved, and nothing else.
/// - RA-7: where the rail is in its order and there is room, only the moved
///   space changes, and those without an order that come to stand before it.
///   Everywhere else every space gets a new order.
/// - RA-8: no order written ends in a space, where the neighbours allow it, so
///   that there is room beside it for the next move.
///
/// RA-14: the function has no precondition and never panics.
pub fn moved(orders: &[Option<Vec<u8>>], from: usize, to: usize) -> (changes: Option<
    Vec<(usize, Vec<u8>)>,
>)
    ensures
// RA-6. Refused exactly outside the rail.

        changes is None <==> from >= orders@.len() || to >= orders@.len(),
        // RA-6. Nothing moves, nothing changes.
        changes matches Some(all) ==> (from == to ==> all@.len() == 0),
        // RA-6. Each place at most once, rising, and none beside the rail.
        changes matches Some(all) ==> forall|c: int|
            0 <= c < all@.len() ==> (#[trigger] all@[c]).0 < orders@.len(),
        changes matches Some(all) ==> forall|c: int, d: int|
            #![trigger all@[c], all@[d]]
            0 <= c < d < all@.len() ==> all@[c].0 < all@[d].0,
        // RA-6. Every order written is one to write.
        changes matches Some(all) ==> forall|c: int|
            0 <= c < all@.len() ==> 1 <= (#[trigger] all@[c]).1@.len() <= 50,
        changes matches Some(all) ==> forall|c: int, x: int|
            0 <= c < all@.len() && 0 <= x < all@[c].1@.len() ==> 32 <= #[trigger] all@[c].1@[x]
                <= 126,
        // RA-5. The space is moved, and nothing else.
        changes matches Some(all) ==> (from != to ==> spec_lands(
            spec_orders(orders@),
            spec_changes(all@),
            from as int,
            to as int,
        )),
        // RA-7. With room, only the places that need an order.
        changes matches Some(all) ==> (from != to && spec_only_needed(
            spec_orders(orders@),
            from as int,
            to as int,
        ) ==> forall|p: int|
            #![trigger spec_named(spec_changes(all@), p)]
            0 <= p < orders@.len() ==> (spec_named(spec_changes(all@), p) <==> spec_needs(
                spec_orders(orders@),
                from as int,
                to as int,
                p,
            ))),
        // RA-7. Otherwise every place.
        changes matches Some(all) ==> (from != to && !spec_only_needed(
            spec_orders(orders@),
            from as int,
            to as int,
        ) ==> all@.len() == orders@.len()),
        // RA-8. Room beside every order written.
        changes matches Some(all) ==> (!spec_is_cramped(
            spec_orders(orders@),
            from as int,
            to as int,
        ) ==> forall|c: int| 0 <= c < all@.len() ==> (#[trigger] all@[c]).1@.last() != 0x20),
{
    // Stub of the frozen spec: refuses. The prover writes the body.
    let _ = (orders, from, to);
    None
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
    // Stub of the frozen spec: nowhere. The prover writes the body.
    let _ = (from, gap, len);
    None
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
    // Stub of the frozen spec: nowhere. The prover writes the body.
    let _ = (from, len, forward);
    None
}

/// Moves one item of a list: what the accounts' order becomes when the one at
/// `from` goes to `to`.
///
/// RA-10: `None` exactly when `from` or `to` is no place of the list.
/// Otherwise the item stands at `to`, and the others stand as they did among
/// themselves. RA-14: the function has no precondition and never panics.
pub fn move_item(items: &[u64], from: usize, to: usize) -> (list: Option<Vec<u64>>)
    ensures
        list is None <==> from >= items@.len() || to >= items@.len(),
        list matches Some(new) ==> new@ == items@.remove(from as int).insert(
            to as int,
            items@[from as int],
        ),
        // RA-10. Place by place.
        list matches Some(new) ==> new@.len() == items@.len(),
        list matches Some(new) ==> forall|p: int|
            0 <= p < items@.len() ==> #[trigger] new@[p] == items@[if p == to {
                from as int
            } else if from <= p < to {
                p + 1
            } else if to < p <= from {
                p - 1
            } else {
                p
            }],
{
    // Stub of the frozen spec: refuses. The prover writes the body.
    let _ = (items, from, to);
    None
}

/// Lists the accounts of a profile in the order of the account rail. `saved`
/// is the order as it was saved, and `live` the accounts there are, in the
/// order they were added.
///
/// RA-10: exactly the accounts there are, each once: those the saved order
/// names first, in its order, then the others as given. An account the order
/// names that is no longer there is left out, and of one named twice the first
/// mention counts. RA-14: the function has no precondition and never panics.
pub fn account_order(saved: &[u64], live: &[u64]) -> (order: Vec<u64>)
    ensures
        order@ == spec_account_order(saved@, live@),
        // RA-10. Exactly the accounts there are, each once.
        order@.no_duplicates(),
        forall|account: u64| #[trigger] order@.contains(account) <==> live@.contains(account),
        // RA-10. Before an account that the saved order names stand only those
        // it names earlier.
        forall|a: int, b: int|
            #![trigger order@[a], order@[b]]
            0 <= a < b < order@.len() && saved@.contains(order@[b]) ==> spec_stands_ahead(
                saved@,
                order@[a],
                order@[b],
            ),
        // RA-10. The others stand as given.
        forall|a: int, b: int|
            #![trigger order@[a], order@[b]]
            0 <= a < b < order@.len() && !saved@.contains(order@[a]) ==> spec_stands_ahead(
                live@,
                order@[a],
                order@[b],
            ),
{
    // Stub of the frozen spec: no account. The prover writes the body.
    let _ = (saved, live);
    Vec::new()
}

/// Decides what is written of the order of one space on the rail after a
/// move: what is kept here, and whether the order is sent to the homeserver.
/// `sharing` is `navigator.share_space_order`. The shell asks after a move the
/// user made, once for each space on the rail, and never at another time.
///
/// - RA-11: an order the move gave is kept here in the place of an earlier
///   one, and else what is kept stays. Only where the order is shared and the
///   homeserver has the same already is none kept. The space has the order
///   the move gave it either way.
/// - RA-12: a permit exactly when sharing is on, the space is a top-level one,
///   it has an order after the move, and that is not the one the homeserver
///   has. The permit names this space and this order, and the order is kept
///   here as well.
///
/// RA-14: the function has no precondition and never panics.
pub fn order_write(moved: MovedSpace<'_>, sharing: bool) -> (write: OrderWrite)
    ensures
        write.kept@ == spec_kept_after(moved@, sharing),
        write.share is Some <==> spec_shares(moved@, sharing),
        write.share matches Some(permit) ==> spec_order_after(moved@) == Some(permit@.order)
            && permit.issued_under() == (ShareIssue { moved: moved@, sharing }),
        // RA-12. Never with sharing off, and never for a pinned subspace.
        !sharing || !moved.top_level ==> write.share is None && !(write.kept is Drop),
        // RA-12. The order, written out: the new one, or else the kept one,
        // where the homeserver has another or none.
        write.share matches Some(permit) ==> {
            &&& permit@.space == moved.space
            &&& 1 <= permit@.order.len() <= 50
            &&& moved@.new == Some(permit@.order) || moved@.kept == Some(permit@.order)
            &&& moved@.shared != Some(permit@.order)
        },
        sharing && moved.top_level ==> (moved@.new matches Some(new) ==> (spec_writable(new)
            && moved@.shared != Some(new) ==> (write.share matches Some(permit) && permit@.order
            == new))),
        sharing && moved.top_level && moved@.new is None ==> (moved@.kept matches Some(kept) ==> (
        spec_writable(kept) && moved@.shared != Some(kept) ==> (write.share matches Some(permit)
            && permit@.order == kept))),
        // RA-12. What is sent is kept here first.
        write.share matches Some(permit) ==> spec_held(moved@.kept, write.kept@) == Some(
            permit@.order,
        ),
        // RA-11. Without sharing, the order the move gave is kept, and what
        // was kept is not lost.
        !sharing ==> (moved@.new matches Some(new) ==> (spec_writable(new) ==> write.kept@
            == KeptModel::Keep(new))),
        moved@.new is None ==> !(write.kept is Keep),
        // RA-11. Kept or not, the space has the order it has after the move.
        moved@.new matches Some(new) ==> (spec_writable(new) ==> spec_effective(
            spec_held(moved@.kept, write.kept@),
            moved@.shared,
        ) == Some(new)),
        moved@.new is None ==> spec_effective(spec_held(moved@.kept, write.kept@), moved@.shared)
            == spec_effective(moved@.kept, moved@.shared),
{
    // Stub of the frozen spec: writes nothing. The prover writes the body.
    let _ = (moved, sharing);
    OrderWrite { kept: KeptOrder::Unchanged, share: None }
}

/// Decides whether the homeserver's answer to an order that was sent takes
/// away the one kept here. `kept` is what is kept now, and `sent` the order
/// that was sent. An order the homeserver accepted is the shared one from then
/// on, and the shell notes it as such in the same step.
///
/// RA-13: exactly when it was accepted and what is kept is still that order.
/// So a refused one stays, and so does one that a later move has put in its
/// place. Taking it away changes nothing on screen. RA-14: the function has no
/// precondition and never panics.
pub fn drops_kept(kept: Option<&[u8]>, sent: &[u8], accepted: bool) -> (drops: bool)
    ensures
        drops == spec_drops_kept(spec_given(kept), sent@, accepted),
        !accepted ==> !drops,
        kept is None ==> !drops,
        accepted ==> (kept matches Some(now) ==> (drops <==> now@.len() == sent@.len() && forall|
            x: int,
        |
            0 <= x < now@.len() ==> #[trigger] now@[x] == sent@[x])),
        // RA-13. With the sent one as the shared one, the space has the order
        // it had.
        drops && spec_writable(sent@) ==> forall|before: Option<Seq<u8>>| #[trigger]
            spec_effective(spec_given(kept), before) == spec_effective(None, Some(sent@)),
{
    // Stub of the frozen spec: keeps it. The prover writes the body.
    let _ = (kept, sent, accepted);
    false
}

/// RA-2. The order byte by byte from the front is the one by the first
/// difference.
pub proof fn lemma_ra2_by_the_first_difference(a: Seq<u8>, b: Seq<u8>)
    ensures
        spec_less(a, b) <==> spec_sorts_before(a, b),
        !(spec_less(a, b) && spec_less(b, a)),
        !spec_less(a, b) && !spec_less(b, a) <==> a == b,
{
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
}

/// The spaces once the changes of a move are made to those on the rail.
pub open spec fn spec_with_changes(
    spaces: Seq<RailSpaceModel>,
    changes: Seq<(int, Seq<u8>)>,
) -> Seq<RailSpaceModel> {
    let shown = spec_rail_entries(spaces);
    let new = spec_applied(spec_rail_orders(spaces), changes);
    Seq::new(
        spaces.len(),
        |i: int|
            RailSpaceModel {
                order: if shown.contains(i) {
                    new[shown.index_of(i)]
                } else {
                    spaces[i].order
                },
                ..spaces[i]
            },
    )
}

/// RA-5, over the rail itself: whatever order the spaces are given in, once
/// changes that land the move are made, the rail is the one shown before with
/// the item at `from` taken out and put in at `to`.
pub proof fn lemma_ra5_the_rail_after_a_move(
    spaces: Seq<RailSpaceModel>,
    changes: Seq<(int, Seq<u8>)>,
    from: int,
    to: int,
)
    requires
        0 <= from < spec_rail_entries(spaces).len(),
        0 <= to < spec_rail_entries(spaces).len(),
        spec_lands(spec_rail_orders(spaces), changes, from, to),
    ensures
        spec_rail(spec_with_changes(spaces, changes)) == spec_rail(spaces).remove(from).insert(
            to,
            spec_rail(spaces)[from],
        ),
        spec_outside(spec_with_changes(spaces, changes)) == spec_outside(spaces),
{
}

/// RA-7. The orders of a rail as it is shown are in its order, so a move on it
/// changes more than it needs only where there is no room.
pub proof fn lemma_ra7_a_rail_is_in_order(spaces: Seq<RailSpaceModel>)
    ensures
        spec_in_order(spec_rail_orders(spaces)),
{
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
            let orders = spec_example_orders();
            let (a, b, c, d, e) = (
                seq![0x61u8],
                seq![0x62u8],
                seq![0x63u8],
                seq![0x64u8],
                seq![0x65u8],
            );
            &&& spec_lands(orders, seq![(4int, b)], 4, 1)
            &&& !spec_lands(orders, seq![(4int, a)], 4, 1)
            &&& !spec_lands(orders, seq![(4int, c)], 4, 1)
            &&& !spec_lands(orders, seq![(4int, d)], 4, 1)
            &&& !spec_lands(orders, Seq::empty(), 4, 1)
            &&& spec_lands(orders, seq![(0int, e), (3int, d)], 0, 3)
            &&& !spec_lands(orders, seq![(0int, d), (3int, e)], 0, 3)
            &&& !spec_lands(orders, seq![(0int, e)], 0, 3)
            &&& spec_lands(orders, seq![(2int, b)], 2, 1)
            &&& spec_lands(orders, seq![(1int, d)], 1, 2)
            &&& !spec_lands(orders, Seq::empty(), 1, 2)
        }),
{
}

/// RA-7, in values, on the rail `a`, `c`, `c`, none, none.
///
/// - The last one goes to place 1 or to the front: it alone changes.
/// - The first one goes to place 3: it changes, and the space without an order
///   that it comes to stand behind. The two with `c` do not, and neither does
///   the last.
/// - The first one goes between the two with `c`: there is no room.
/// - On a rail `a`, `a` and a space: none goes between `a` and `a` with a
///   space behind it, since nothing sorts between them.
/// - A rail that is not in its order gets new orders.
pub proof fn lemma_ra7_who_changes_in_values()
    ensures
        ({
            let orders = spec_example_orders();
            let tight = seq![Some(seq![0x61u8]), Some(seq![0x61u8, 0x20u8]), None];
            let swapped = seq![Some(seq![0x63u8]), Some(seq![0x61u8]), None];
            &&& spec_only_needed(orders, 4, 1)
            &&& forall|p: int| 0 <= p < 5 ==> (#[trigger] spec_needs(orders, 4, 1, p) <==> p == 4)
            &&& spec_only_needed(orders, 4, 0)
            &&& forall|p: int| 0 <= p < 5 ==> (#[trigger] spec_needs(orders, 4, 0, p) <==> p == 4)
            &&& spec_only_needed(orders, 0, 3)
            &&& forall|p: int|
                0 <= p < 5 ==> (#[trigger] spec_needs(orders, 0, 3, p) <==> p == 0 || p == 3)
            &&& !spec_only_needed(orders, 0, 1)
            &&& !spec_only_needed(tight, 2, 1)
            &&& spec_only_needed(tight, 2, 0)
            &&& !spec_only_needed(swapped, 2, 1)
        }),
{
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

/// RA-10, in values: the accounts 1, 2, 3 and 4, and a saved order that names
/// 3, one that is gone, 1 and 3 again.
pub proof fn lemma_ra10_accounts_by_example()
    ensures
        spec_account_order(seq![3u64, 9, 1, 3], seq![1u64, 2, 3, 4]) == seq![3u64, 1, 2, 4],
        spec_account_order(Seq::empty(), seq![5u64, 2]) == seq![5u64, 2],
        spec_account_order(seq![2u64, 5], Seq::empty()) == Seq::<u64>::empty(),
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
/// - moved on to `c` before the answer, `c` stays whatever the answer is;
/// - a space that only has its shared order sends nothing, and neither does
///   one without an order;
/// - once the homeserver has `b`, a kept `b` goes, but only with sharing on.
pub proof fn lemma_ra12_one_move_in_values(space: u64)
    ensures
        ({
            let (a, b, c) = (seq![0x61u8], seq![0x62u8], seq![0x63u8]);
            let none = None::<Seq<u8>>;
            let first = MovedModel {
                space,
                top_level: true,
                new: Some(b),
                kept: none,
                shared: Some(a),
            };
            let later = MovedModel { new: none, kept: Some(b), ..first };
            let still = MovedModel { new: none, ..first };
            let bare = MovedModel { shared: none, ..still };
            let there = MovedModel { shared: Some(b), ..later };
            let pinned = MovedModel { top_level: false, ..first };
            &&& spec_kept_after(first, false) == KeptModel::Keep(b)
            &&& !spec_shares(first, false)
            &&& !spec_shares(later, false)
            &&& spec_kept_after(first, true) == KeptModel::Keep(b)
            &&& spec_shares(first, true)
            &&& spec_order_after(first) == Some(b)
            &&& spec_kept_after(pinned, true) == KeptModel::Keep(b)
            &&& !spec_shares(pinned, true)
            &&& spec_drops_kept(Some(b), b, true)
            &&& !spec_drops_kept(Some(b), b, false)
            &&& spec_shares(later, true)
            &&& spec_order_after(later) == Some(b)
            &&& spec_kept_after(later, true) is Unchanged
            &&& !spec_drops_kept(Some(c), b, true)
            &&& !spec_drops_kept(Some(c), b, false)
            &&& !spec_shares(still, true)
            &&& !spec_shares(bare, true)
            &&& spec_kept_after(there, true) is Drop
            &&& !spec_shares(there, true)
            &&& spec_kept_after(there, false) is Unchanged
        }),
{
}

} // verus!
