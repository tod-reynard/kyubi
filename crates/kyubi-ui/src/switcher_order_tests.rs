// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The second check of `kyubi_core::switcher` (component 104 of
//! verification.md, QS-1 to QS-8; D77), kept in the shell that calls it
//! because the verified core holds no tests
//! ([verification.md, Property tests in the shell](../../../docs/verification.md#property-tests-in-the-shell)).
//!
//! Written by the switcher's implementer, by neither Verus role, from D370
//! and the prose of QS-1 to QS-8. A table worked out by hand, then random
//! places against an order written with the standard library's stable sort.
//! How well a text matches is component 15's: the model asks
//! `kyubi_core::keys::rank`, handing it the places in the order that breaks
//! ties. `Layout::visited` (LT-58) is tested on a workspace, in
//! `workspace/view_tests/switcher.rs`. Tested here, verified in
//! `kyubi-core`.

use kyubi_core::keys::rank;
use kyubi_core::switcher::{FRONT, Place, PlaceKind, switcher_order};
use proptest::prelude::*;

use crate::palette::fold;

/// Whether every character of `query` is in `text`, in that order.
fn within(query: &[u32], text: &[u32]) -> bool {
    let mut rest = text.iter();
    query.iter().all(|c| rest.any(|t| t == c))
}

/// The indices of `among` whose text matches `query`, the best match first
/// and equals as they stand in `among`.
fn ranked(query: &[u32], among: &[usize], text: impl Fn(usize) -> Vec<u32>) -> Vec<usize> {
    let texts: Vec<Vec<u32>> = among.iter().map(|i| text(*i)).collect();
    let best = rank(query, &texts);
    best.into_iter().map(|at| among[at]).collect()
}

/// The order as D370 has it.
fn model(query: &str, places: &[Place], been: &[usize], here: Option<usize>) -> Vec<usize> {
    let (only, typed) = if let Some(typed) = query.strip_prefix('#') {
        (Some(PlaceKind::Room), typed)
    } else if let Some(typed) = query.strip_prefix('@') {
        (Some(PlaceKind::Direct), typed)
    } else {
        (None, query)
    };
    let mut listed: Vec<usize> = (0..places.len())
        .filter(|i| only.is_none_or(|kind| places[*i].kind == kind))
        .collect();
    let mut front: Vec<usize> = Vec::new();
    for place in been.iter().rev() {
        if listed.contains(place) && !front.contains(place) && here != Some(*place) {
            front.push(*place);
        }
    }
    front.truncate(FRONT);
    listed.sort_by_key(|i| {
        let waiting = match (places[*i].mentions, places[*i].unread) {
            (true, _) => 0,
            (false, true) => 1,
            (false, false) => 2,
        };
        match front.iter().position(|f| f == i) {
            _ if here == Some(*i) => (2, 0),
            Some(at) => (0, at),
            None => (1, waiting),
        }
    });
    if typed.is_empty() {
        return listed;
    }
    let typed = fold(typed);
    let (by_name, others): (Vec<usize>, Vec<usize>) = listed
        .into_iter()
        .partition(|i| within(&typed, &places[*i].name));
    let mut order = ranked(&typed, &by_name, |i| places[i].name.clone());
    order.extend(ranked(&typed, &others, |i| places[i].words.clone()));
    order
}

fn place(kind: PlaceKind, name: &str, more: &str, mentions: bool, unread: bool) -> Place {
    Place {
        kind,
        name: fold(name),
        words: fold(&format!("{name} {more}")),
        mentions,
        unread,
    }
}

/// Eight places whose order is read off D370.
#[test]
fn a_table_by_hand() {
    use PlaceKind::{Direct, Panel, Room, Space, View};
    let places = [
        place(Room, "general", "general:example.org Home", false, false),
        place(Direct, "bob", "Home", false, true),
        place(Room, "garden", "plants:example.org Home", true, true),
        place(Space, "work", "Home", false, false),
        place(Room, "general", "general:example.org Office", false, false),
        place(Room, "ship", "Office", false, true),
        place(Panel, "Members", "", false, false),
        place(View, "Settings", "", false, false),
    ];
    let order =
        |query: &str, been: &[usize], here| switcher_order(&fold(query), &places, been, here);
    // The mention, the unread ones, the rest.
    assert_eq!(order("", &[], None), [2, 1, 5, 0, 3, 4, 6, 7]);
    // Where the focus is comes last, what it left just before comes first.
    assert_eq!(order("", &[3, 5, 0, 4], Some(4)), [0, 5, 3, 2, 1, 6, 7, 4]);
    assert_eq!(order("#", &[3, 5, 0, 4], Some(4)), [0, 5, 2, 4]);
    assert_eq!(order("@", &[], None), [1]);
    // By name first, then by the account's label or the alias.
    assert_eq!(order("general", &[], None), [0, 4]);
    assert_eq!(order("general", &[0, 4], Some(0)), [4, 0]);
    assert_eq!(order("office", &[], None), [5, 4]);
    assert_eq!(order("#plants", &[], None), [2]);
    assert_eq!(order("zzz", &[], None), Vec::<usize>::new());
}

/// Short texts of few letters, so that matches and ties are common.
fn text() -> impl Strategy<Value = String> {
    "[ab #@]{0,5}"
}

fn places() -> impl Strategy<Value = Vec<Place>> {
    let kind = prop_oneof![
        Just(PlaceKind::Room),
        Just(PlaceKind::Direct),
        Just(PlaceKind::Space),
        Just(PlaceKind::Panel),
        Just(PlaceKind::View),
    ];
    let one = (kind, text(), text(), any::<bool>(), any::<bool>()).prop_map(
        |(kind, name, more, mentions, unread)| place(kind, &name, &more, mentions, unread),
    );
    prop::collection::vec(one, 0..9)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2_000))]

    /// The core and the model agree, for any query, with places visited
    /// more than once, visited where the focus is, and gone since.
    #[test]
    fn the_core_orders_as_the_model(
        query in prop_oneof![Just(String::new()), "[#@]?[ab]{0,3}", text()],
        places in places(),
        been in prop::collection::vec(0_usize..11, 0..12),
        here in prop::option::of(0_usize..11),
    ) {
        let core = switcher_order(&fold(&query), &places, &been, here);
        prop_assert_eq!(core, model(&query, &places, &been, here));
    }

    /// `enter` with nothing typed, twice, comes back.
    #[test]
    fn enter_twice_comes_back(mut places in places(), a in 0_usize..8, b in 1_usize..8) {
        while places.len() < 8 {
            places.push(place(PlaceKind::Room, "a", "", false, false));
        }
        let b = (a + b) % 8;
        let first = |been: &[usize], here| {
            switcher_order(&[], &places, been, Some(here)).first().copied()
        };
        let there = first(&[a, b], b);
        prop_assert_eq!(there, Some(a));
        prop_assert_eq!(first(&[a, b, a], a), Some(b));
    }
}
