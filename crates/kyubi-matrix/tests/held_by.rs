// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The second check of `kyubi_core::message_edit::held_by`, which says what
//! holds a room's sends back (component 93 of verification.md, ME-10; D77),
//! kept here because the verified core holds no tests
//! ([verification.md, Property tests in the shell](../../../docs/verification.md#property-tests-in-the-shell)).
//! The account's watch over its send queue (`account/held.rs`) is what asks
//! it.
//!
//! Written by an agent that wrote neither the spec nor the proof and read
//! neither, from D251 and the prose of section 93, which each test quotes.
//! Tested here, verified in `kyubi-core`.

use kyubi_core::message_edit::{Holding, held_by};

/// What the shell can know of a room's send queue.
struct Queue {
    /// Each request that waits: whether the homeserver refused it for good.
    refused: Vec<bool>,
    /// The place of the request that failed last, if one is known.
    failed: Option<usize>,
    /// Whether the queue is on.
    on: bool,
}

impl Queue {
    fn held_by(&self) -> Holding {
        held_by(&self.refused, self.failed, self.on)
    }

    /// The queue in words, for a failed assertion.
    fn says(&self) -> String {
        let Self {
            refused,
            failed,
            on,
        } = self;
        format!("refused {refused:?}, failed {failed:?}, on {on}")
    }
}

/// Every queue of up to six requests, each refused or not, with no request
/// that failed last, one at each place and one past the end, on and off.
fn queues() -> Vec<Queue> {
    let mut queues = Vec::new();
    for len in 0..=6_usize {
        for bits in 0..1_u32 << len {
            let refused: Vec<bool> = (0..len).map(|at| bits >> at & 1 == 1).collect();
            for failed in std::iter::once(None).chain((0..=len).map(Some)) {
                for on in [false, true] {
                    queues.push(Queue {
                        refused: refused.clone(),
                        failed,
                        on,
                    });
                }
            }
        }
    }
    queues
}

/// "The one refused for good, or, with the queue off, the one that failed
/// last" (D251): "the first request of the list that the homeserver refused
/// for good, whether the queue is on or off. Where none was refused, nothing
/// does, exactly when the queue is on or the list is empty. Else [...] the
/// request that failed last, where its place is known and in the list; and
/// where it is not, the answer is that something does and that it is not
/// known which" (ME-10).
#[test]
fn a_room_is_held_back_by_what_was_refused_or_else_failed_last() {
    for queue in queues() {
        let first_refused = queue.refused.iter().position(|refused| *refused);
        let failed = queue.failed.filter(|at| *at < queue.refused.len());
        let expected = if let Some(first) = first_refused {
            Holding::Request(first)
        } else if queue.on || queue.refused.is_empty() {
            Holding::Nothing
        } else if let Some(last) = failed {
            Holding::Request(last)
        } else {
            Holding::Unknown
        };
        assert!(queue.held_by() == expected, "{}", queue.says());
    }
}

/// "A request that is named is in the list and has failed, and the first of
/// the list is never named for being first" (ME-10): the bar offers to drop
/// it, so naming another one "could drop a message that never failed"
/// (section 93). And with a request named or not, a queue that is off with
/// something in it is never said to be free.
#[test]
fn a_request_that_never_failed_is_not_named() {
    let mut named = 0;
    for queue in queues() {
        match queue.held_by() {
            Holding::Request(at) => {
                let refused = queue.refused.get(at).copied();
                assert!(refused.is_some(), "not in the list: {}", queue.says());
                assert!(
                    refused == Some(true) || queue.failed == Some(at),
                    "never failed: {}",
                    queue.says()
                );
                named += 1;
            }
            Holding::Nothing => {
                assert!(queue.on || queue.refused.is_empty(), "{}", queue.says());
            }
            Holding::Unknown => assert!(!queue.on, "{}", queue.says()),
        }
    }
    assert!(named > 0, "no request was ever named");
}

/// The cases the prose tells, by hand.
#[test]
fn the_cases_the_design_tells() {
    // "The first of the list may be a message that never failed" (D251), as
    // where a file was being uploaded: two requests, the second failed.
    assert_eq!(
        held_by(&[false, false], Some(1), false),
        Holding::Request(1)
    );
    // The same with the failure unheard: "where it is not known, the bar
    // offers to send again and nothing else" (D251).
    assert_eq!(held_by(&[false, false], None, false), Holding::Unknown);
    // "A refused request goes before one that failed on the way, also with
    // the queue off" (section 93, Readings chosen).
    assert_eq!(
        held_by(&[false, false, true], Some(0), false),
        Holding::Request(2)
    );
    // "Of several refused requests, `held_by` answers the first of the list"
    // (the same).
    assert_eq!(
        held_by(&[false, true, true], Some(2), true),
        Holding::Request(1)
    );
    // "With the queue off and nothing in the list nothing is held back yet"
    // (the same).
    assert_eq!(held_by(&[], None, false), Holding::Nothing);
    // A failure that was heard of and is past holds back nothing: the queue
    // is on again.
    assert_eq!(held_by(&[false, false], Some(0), true), Holding::Nothing);
}
