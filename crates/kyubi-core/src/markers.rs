// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The `auto` account marker colour: which of the palette's eight colours an
//! account's marker gets while `accounts.marker_color` is `auto`.
//!
//! Property MK-1, *Account markers and selection moves*, of
//! [verification.md](../../../docs/verification.md). The rule is
//! accounts-and-crypto.md's, under *Account markers*. The shell passes the
//! account's position in the registry order, counting from 0, calls
//! [`marker_colour`] and draws the theme's accent token at the palette position
//! it answers. A palette name the user set pins the colour and never reaches
//! this function.
//!
//! Once an account can be removed, the registry's orders have gaps, and an
//! `order` is no longer a position. [`marker_position`] counts the orders
//! below an account's own, and [`auto_marker_colour`] takes the colour from
//! that position (MK-2, MK-3, specified 2026-12-07). No `order` is
//! renumbered. That reading waits on the owner's answer
//! ([Q191](../../../docs/open-questions.md#for-the-user)); `kyubi-ui` calls
//! [`auto_marker_colour`] with the registry's orders since 2026-12-07.
use vstd::prelude::*;

verus! {

/// MK-1. The palette position of an `auto` marker colour: the account's
/// position in the registry order, modulo the palette's eight colours.
pub closed spec fn spec_marker_colour(order: u32) -> u8 {
    (order % 8) as u8
}

/// Decides the palette position of an `auto` account marker colour from the
/// account's position in the registry order, counting from 0.
///
/// MK-1: the answer is `order % 8`, and so is below 8, a position of the
/// eight-colour palette. The function has no precondition and never panics.
pub fn marker_colour(order: u32) -> (r: u8)
    ensures
        r == spec_marker_colour(order),
        // MK-1. The position in the order, modulo the palette's size.
        r as int == order as int % 8,
        r < 8,
{
    (order % 8) as u8
}

/// MK-1. An `auto` colour is the account's position in the order modulo 8, and
/// so one of the palette's eight positions.
pub proof fn lemma_mk1_auto_colour_is_order_mod_eight(order: u32)
    ensures
        spec_marker_colour(order) as int == order as int % 8,
        spec_marker_colour(order) < 8,
{
}

/// MK-1. Two different positions fewer than eight apart get different colours.
/// So the first eight accounts of the order get eight different colours, and
/// accounts next to each other in the order always differ.
pub proof fn lemma_mk1_positions_fewer_than_eight_apart_differ(a: u32, b: u32)
    requires
        a < b,
        b - a < 8,
    ensures
        spec_marker_colour(a) != spec_marker_colour(b),
{
}

/// MK-2. The position of an account among the registry's orders: how many
/// of them are smaller than the account's own `order`.
pub open spec fn spec_position(orders: Seq<u32>, order: u32) -> nat
    decreases orders.len(),
{
    if orders.len() == 0 {
        0
    } else {
        spec_position(orders.drop_last(), order) + if orders.last() < order {
            1nat
        } else {
            0nat
        }
    }
}

/// MK-3. The palette position of an `auto` marker colour for an account of
/// a registry whose orders may have gaps: the account's position among
/// the orders, modulo the palette's eight colours.
pub closed spec fn spec_auto_colour(orders: Seq<u32>, order: u32) -> u8 {
    (spec_position(orders, order) % 8) as u8
}

/// MK-2. Whether the orders are those of a registry no account was removed
/// from: each of the numbers from 0 up to their count, once.
pub open spec fn spec_without_gap(orders: Seq<u32>) -> bool {
    &&& orders.no_duplicates()
    &&& forall|i: int| 0 <= i < orders.len() ==> (#[trigger] orders[i]) < orders.len()
}

/// Decides the position of an account among the registry's orders,
/// counting from 0: the number of `orders` that are smaller than the
/// account's own `order`. `orders` are the `order` fields of the accounts
/// that are shown together; whether the account's own is among them
/// changes nothing.
///
/// MK-2: the answer counts the smaller orders and nothing else, so it does
/// not depend on how the list is arranged, and it is at most the list's
/// length. While no account was removed, an account's position is its
/// `order`. The function has no precondition and never panics.
pub fn marker_position(orders: &[u32], order: u32) -> (r: usize)
    ensures
        r as nat == spec_position(orders@, order),
        r <= orders@.len(),
{
    let mut count: usize = 0;
    let mut at: usize = 0;
    while at < orders.len()
        invariant
            at <= orders.len(),
            count <= at,
            count as nat == spec_position(orders@.subrange(0, at as int), order),
        decreases orders.len() - at,
    {
        proof {
            let next = orders@.subrange(0, at as int + 1);
            assert(next.drop_last() =~= orders@.subrange(0, at as int));
        }
        if orders[at] < order {
            count += 1;
        }
        at += 1;
    }
    proof {
        assert(orders@.subrange(0, at as int) =~= orders@);
    }
    count
}

/// Decides the palette position of an `auto` account marker colour from
/// the registry's orders and the account's own, also after a removal has
/// left a gap in the orders.
///
/// MK-3: the answer is the account's position among the orders
/// ([`marker_position`]) modulo 8, and so is below 8. Where the orders
/// have no gap it is `marker_colour(order)`, so nothing changes until an
/// account is removed. The function has no precondition and never panics.
#[expect(
    clippy::cast_possible_truncation,
    reason = "a remainder of a division by 8 fits a byte"
)]
pub fn auto_marker_colour(orders: &[u32], order: u32) -> (r: u8)
    ensures
        r == spec_auto_colour(orders@, order),
        r as nat == spec_position(orders@, order) % 8,
        r < 8,
{
    (marker_position(orders, order) % 8) as u8
}

/// MK-2. Without a gap the position is the order: in a registry no account
/// was removed from, whatever the arrangement of the list, every account's
/// position is its `order`.
pub proof fn lemma_mk2_without_a_gap_the_position_is_the_order(orders: Seq<u32>, order: u32)
    requires
        spec_without_gap(orders),
        order < orders.len(),
    ensures
        spec_position(orders, order) == order,
{
    let n = orders.len();
    let all = orders.to_set();
    let below = all.filter(|x: u32| x < order);
    let above = all.filter(|x: u32| x >= order);
    orders.unique_seq_to_set();
    lemma_position_counts_the_smaller(orders, order);
    // The orders below the account's are some of 0 to `order`, and the
    // others some of `order` to `n`, so neither part holds more.
    vstd::set_lib::lemma_len_subset(below, Set::<u32>::range(0, order));
    if n <= u32::MAX as nat {
        let top = n as u32;
        vstd::set_lib::lemma_len_subset(above, Set::<u32>::range(order, top));
    } else {
        let wide = Set::<u32>::range(order, u32::MAX).insert(u32::MAX);
        vstd::set_lib::lemma_len_subset(above, wide);
    }
    // Together the two parts are all the orders, and they share none.
    assert(below + above =~= all);
    vstd::set_lib::lemma_set_disjoint_lens(below, above);
}

/// For orders without duplicates, the position counts the set of orders
/// below the account's.
proof fn lemma_position_counts_the_smaller(orders: Seq<u32>, order: u32)
    requires
        orders.no_duplicates(),
    ensures
        spec_position(orders, order) == orders.to_set().filter(|x: u32| x < order).len(),
    decreases orders.len(),
{
    if orders.len() == 0 {
        assert(orders.to_set().filter(|x: u32| x < order) =~= Set::<u32>::empty());
    } else {
        let rest = orders.drop_last();
        let last = orders.last();
        lemma_position_counts_the_smaller(rest, order);
        assert(orders.to_set() =~= rest.to_set().insert(last)) by {
            assert forall|x: u32| orders.contains(x) <==> rest.contains(x) || x == last by {
                if orders.contains(x) && x != last {
                    let k = choose|k: int| 0 <= k < orders.len() && orders[k] == x;
                    assert(rest[k] == x);
                }
            }
        }
        let before = rest.to_set().filter(|x: u32| x < order);
        if last < order {
            assert(orders.to_set().filter(|x: u32| x < order) =~= before.insert(last));
        } else {
            assert(orders.to_set().filter(|x: u32| x < order) =~= before);
        }
    }
}

/// An order a list holds that is not its last is in the list without its
/// last order.
proof fn lemma_contains_in_rest(orders: Seq<u32>, a: u32)
    requires
        orders.len() > 0,
        orders.contains(a),
        orders.last() != a,
    ensures
        orders.drop_last().contains(a),
{
    let k = choose|k: int| 0 <= k < orders.len() && orders[k] == a;
    assert(orders.drop_last()[k] == a);
}

/// MK-2. Positions follow the orders: the position is at most the number
/// of orders; an account with a smaller order than another's, and listed,
/// has a smaller position; and the position of a listed account is below
/// the list's length.
pub proof fn lemma_mk2_positions_follow_the_orders(orders: Seq<u32>, a: u32, b: u32)
    ensures
        spec_position(orders, a) <= orders.len(),
        a <= b ==> spec_position(orders, a) <= spec_position(orders, b),
        a < b && orders.contains(a) ==> spec_position(orders, a) < spec_position(orders, b),
        orders.contains(a) ==> spec_position(orders, a) < orders.len(),
    decreases orders.len(),
{
    if orders.len() > 0 {
        let rest = orders.drop_last();
        lemma_mk2_positions_follow_the_orders(rest, a, b);
        if orders.contains(a) && orders.last() != a {
            lemma_contains_in_rest(orders, a);
        }
    }
}

/// MK-2. A removal moves the later accounts up: when the entry at `at` is
/// taken out of the orders, an account with a greater order than the
/// removed one has a position one lower, and every other account keeps
/// its position.
pub proof fn lemma_mk2_a_removal_moves_the_later_accounts_up(orders: Seq<u32>, at: int, order: u32)
    requires
        0 <= at < orders.len(),
    ensures
        spec_position(orders.remove(at), order) + (if orders[at] < order {
            1nat
        } else {
            0nat
        }) == spec_position(orders, order),
    decreases orders.len(),
{
    if at == orders.len() - 1 {
        assert(orders.remove(at) =~= orders.drop_last());
    } else {
        let rest = orders.drop_last();
        lemma_mk2_a_removal_moves_the_later_accounts_up(rest, at, order);
        assert(orders.remove(at).drop_last() =~= rest.remove(at));
    }
}

/// MK-3. Neighbours differ across a gap: two accounts whose positions are
/// fewer than eight apart get different colours, whatever numbers the
/// removal of other accounts left between their orders; an `auto` colour
/// is a position of the palette; and where the orders have no gap it is
/// the colour of MK-1.
pub proof fn lemma_mk3_neighbours_differ_across_a_gap(orders: Seq<u32>, a: u32, b: u32)
    ensures
        spec_auto_colour(orders, a) < 8,
        spec_auto_colour(orders, a) as nat == spec_position(orders, a) % 8,
        spec_position(orders, a) < spec_position(orders, b) && spec_position(orders, b)
            - spec_position(orders, a) < 8 ==> spec_auto_colour(orders, a) != spec_auto_colour(
            orders,
            b,
        ),
        spec_without_gap(orders) && a < orders.len() ==> spec_auto_colour(orders, a)
            == spec_marker_colour(a),
{
    if spec_without_gap(orders) && a < orders.len() {
        lemma_mk2_without_a_gap_the_position_is_the_order(orders, a);
    }
}

} // verus!
