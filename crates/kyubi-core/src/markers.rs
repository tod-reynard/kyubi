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

} // verus!
