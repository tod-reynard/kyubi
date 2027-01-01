// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The second check of `kyubi_core::message_edit::on_its_way` and
//! `still_tried`, which say that a room's first request takes long
//! (component 93 of verification.md, ME-13; D77, D794), kept here because
//! the verified core holds no tests
//! ([verification.md, Property tests in the shell](../../../docs/verification.md#property-tests-in-the-shell)).
//! The account's watch over its send queue (`account/held.rs`) is what asks
//! them.
//!
//! Written by the author of the spec, so it repeats their reading of D794:
//! it finds slips in the statement, not a wrong reading. The expected answer
//! is worked out from the whole history of a queue, which the core never
//! sees. Tested here, verified in `kyubi-core`.

use kyubi_core::message_edit::{Holding, Look, SLOW_SECS, on_its_way, still_tried};
use proptest::prelude::*;

/// What a look finds: the request that is first, if any waits.
#[derive(Clone, Debug)]
struct Found {
    /// Seconds since the look before.
    after: u64,
    first: Option<u8>,
    /// Whether something holds the room back.
    held: bool,
    uploads: bool,
}

/// "After 15 seconds in which the same request was the room's first, nothing
/// failed and no file was being uploaded before it."
fn long(looks: &[(u64, Found)]) -> bool {
    let Some((now, last)) = looks.last() else {
        return false;
    };
    let run = looks
        .iter()
        .rev()
        .take_while(|(_, found)| !found.held && found.first.is_some() && found.first == last.first);
    // The earliest look of the run at which no file could go out before it.
    let since = run.filter(|(_, found)| !found.uploads).map(|(at, _)| *at);
    since.last().is_some_and(|since| now - since >= SLOW_SECS)
}

fn found() -> impl Strategy<Value = Found> {
    (
        0..12_u64,
        prop_oneof![1 => Just(None), 9 => (0..2_u8).prop_map(Some)],
        prop::bool::weighted(0.1),
        prop::bool::weighted(0.3),
    )
        .prop_map(|(after, first, held, uploads)| Found {
            after,
            first,
            held,
            uploads,
        })
}

proptest! {
    /// Over any run of looks, the answer after each is the one the whole
    /// history gives.
    #[test]
    fn a_request_is_said_after_its_own_fifteen_seconds(
        run in prop::collection::vec(found(), 1..12),
    ) {
        let mut now = 0;
        let mut since = None;
        let mut before = None;
        let mut looks = Vec::new();
        for found in run {
            now += found.after;
            since = on_its_way(since, Look {
                now,
                held: if found.held { Holding::Unknown } else { Holding::Nothing },
                waits: found.first.is_some(),
                same: found.first.is_some() && found.first == before,
                uploads: found.uploads,
            });
            before = found.first;
            looks.push((now, found));
            prop_assert_eq!(still_tried(since, now), long(&looks), "{:?}", looks);
        }
    }
}

/// D794 names 15 seconds.
#[test]
fn the_limit_is_fifteen_seconds() {
    assert_eq!(SLOW_SECS, 15);
    assert!(!still_tried(Some(3), 17));
    assert!(still_tried(Some(3), 18));
    // A clock that went back says nothing.
    assert!(!still_tried(Some(3), 0));
    assert!(!still_tried(None, u64::MAX));
}
