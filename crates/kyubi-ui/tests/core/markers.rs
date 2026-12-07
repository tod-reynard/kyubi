// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of the marker position among the registry's orders (component 22
//! of verification.md, MK-2 and MK-3), from the shell that draws the
//! markers. The expected positions are a rank in a sorted copy of the
//! orders, written apart from the specification. `kyubi-ui` still passes an
//! account's `order` to `marker_colour` (MK-1): no account can be removed
//! yet, so no registry has a gap.
//!
//! The reading these tests pin, that the colour follows the position and
//! `order` is not renumbered, waits on the owner
//! ([Q191](../../../../docs/open-questions.md#for-the-user)).

use kyubi_core::markers::{auto_marker_colour, marker_colour, marker_position};

/// The orders of a registry: the numbers below 12 that `bits` selects,
/// arranged from the greatest to the least so that the list is not sorted.
fn orders(bits: u32) -> Vec<u32> {
    (0..12_u32).rev().filter(|n| bits & (1 << n) != 0).collect()
}

/// The place of `order` in the sorted orders.
fn rank(orders: &[u32], order: u32) -> usize {
    let mut sorted = orders.to_vec();
    sorted.sort_unstable();
    sorted
        .iter()
        .position(|other| *other == order)
        .unwrap_or(sorted.len())
}

/// The TODO item's case: with accounts removed between them, the orders 0
/// and 8 are neighbours. By the order alone both would be blue; by the
/// position they differ.
#[test]
fn mk3_neighbours_across_a_gap_differ() {
    assert_eq!(marker_colour(0), marker_colour(8));
    let left = [0, 8];
    assert_eq!(marker_position(&left, 0), 0);
    assert_eq!(marker_position(&left, 8), 1);
    assert_ne!(auto_marker_colour(&left, 0), auto_marker_colour(&left, 8));
}

/// MK-2: for every registry of accounts with orders below 12, each
/// account's position is its rank among the orders, whatever the
/// arrangement of the list, and below the number of accounts.
#[test]
fn mk2_the_position_is_the_rank_among_the_orders() {
    for bits in 0..(1_u32 << 12) {
        let listed = orders(bits);
        let mut reversed = listed.clone();
        reversed.reverse();
        for order in &listed {
            let position = marker_position(&listed, *order);
            assert_eq!(position, rank(&listed, *order), "{listed:?} at {order}");
            assert_eq!(position, marker_position(&reversed, *order));
            assert!(position < listed.len());
        }
    }
}

/// MK-2, MK-3: in a registry no account was removed from, the position is
/// the order and the colour is the one MK-1 gives, so nothing changes
/// until a removal.
#[test]
fn mk2_without_a_gap_nothing_changes() {
    for count in 0..=40_u32 {
        let listed: Vec<u32> = (0..count).rev().collect();
        for order in 0..count {
            assert_eq!(
                marker_position(&listed, order),
                usize::try_from(order).expect("an order below 40")
            );
            assert_eq!(auto_marker_colour(&listed, order), marker_colour(order));
        }
    }
}

/// MK-3: for every registry of accounts with orders below 12, two accounts
/// whose positions are fewer than eight apart get different colours, and
/// every colour is one of the palette's eight.
#[test]
fn mk3_accounts_fewer_than_eight_apart_differ() {
    for bits in 0..(1_u32 << 12) {
        let listed = orders(bits);
        for a in &listed {
            assert!(auto_marker_colour(&listed, *a) < 8);
            for b in &listed {
                let apart = rank(&listed, *a).abs_diff(rank(&listed, *b));
                if apart != 0 && apart < 8 {
                    assert_ne!(
                        auto_marker_colour(&listed, *a),
                        auto_marker_colour(&listed, *b),
                        "{listed:?}: {a} and {b}"
                    );
                }
            }
        }
    }
}

/// MK-2: a removal moves the accounts after the removed one up by one, as
/// accounts-and-crypto.md says of an `auto` colour, and leaves the
/// accounts before it where they were. No `order` is renumbered: the
/// orders that stay are the same numbers.
#[test]
fn mk2_a_removal_moves_the_later_accounts_up() {
    for bits in 1..(1_u32 << 10) {
        let listed = orders(bits);
        for removed in &listed {
            let left: Vec<u32> = listed
                .iter()
                .copied()
                .filter(|order| order != removed)
                .collect();
            for order in &left {
                let before = marker_position(&listed, *order);
                let after = marker_position(&left, *order);
                if order > removed {
                    assert_eq!(after + 1, before, "{listed:?} without {removed}: {order}");
                } else {
                    assert_eq!(after, before, "{listed:?} without {removed}: {order}");
                }
            }
        }
    }
}
