// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of `kyubi_core::announce` (component 34 of verification.md, AN-1
//! to AN-9), kept in the shell that will consume it because the verified
//! core holds no tests
//! ([verification.md, Property tests in the shell](../../../docs/verification.md#property-tests-in-the-shell)).
//! Random runs of steps, on a clock that never goes back, against a model
//! written here: what waits is a list of senders for one room. AN-9 (which
//! rows of a batch are new messages, restated 2026-12-19) is tested by
//! example from the design and against a model that applies the batch
//! with eyeball-im itself. Tested here, verified in `kyubi-core`.

use std::collections::HashSet;

use eyeball_im::{Vector, VectorDiff};
use kyubi_core::announce::{
    Announcement, Announcer, CarriedRow, Focus, Heard, HeldRow, KeyMove, POLITE_GAP_MS, Politeness,
    RowDivider, RowOrigin, RowShows, new_messages, politeness,
};
use kyubi_core::timeline_list::ListDiff;
use proptest::prelude::*;

use crate::accounts::list_diff;

/// One step of a run: how much later it is, where the focus is, and what
/// happened.
#[derive(Clone, Debug)]
struct Asked {
    later_ms: u64,
    focus: Option<Focus>,
    event: Option<Heard>,
}

fn focus() -> impl Strategy<Value = Option<Focus>> {
    prop_oneof![
        1 => Just(None),
        6 => (1_u64..=2, prop::option::weighted(0.9, 1_u64..=2))
            .prop_map(|(account, room)| Some(Focus { account, room })),
    ]
}

fn event() -> impl Strategy<Value = Option<Heard>> {
    prop_oneof![
        2 => Just(None),
        6 => (1_u64..=2, 1_u64..=2, 1_u64..=3).prop_map(|(account, room, sender)| {
            Some(Heard::Message { account, room, sender })
        }),
        1 => (1_u64..=2).prop_map(|account| Some(Heard::SendFailed { account })),
        1 => (1_u64..=2).prop_map(|account| Some(Heard::TorLost { account })),
        1 => (1_u64..=2, 1_u64..=2).prop_map(|(account, room)| {
            Some(Heard::Typing { account, room })
        }),
    ]
}

fn run() -> impl Strategy<Value = Vec<Asked>> {
    prop::collection::vec(
        (0_u64..=1500, focus(), event()).prop_map(|(later_ms, focus, event)| Asked {
            later_ms,
            focus,
            event,
        }),
        0..=40,
    )
}

/// The model: the senders of the messages that wait, for one room.
#[derive(Default)]
struct Model {
    last_polite_ms: Option<u64>,
    waiting: Option<((u64, u64), Vec<u64>)>,
}

impl Model {
    /// What a step says, by the design's three rules.
    fn step(&mut self, asked: &Asked, now_ms: u64) -> Option<Announcement> {
        let shown = asked
            .focus
            .and_then(|panel| panel.room.map(|room| (panel.account, room)));
        // A message for the focused room waits with the others of it.
        if let Some(Heard::Message {
            account,
            room,
            sender,
        }) = asked.event
            && shown == Some((account, room))
        {
            match &mut self.waiting {
                Some((place, senders)) if *place == (account, room) => senders.push(sender),
                _ => self.waiting = Some(((account, room), vec![sender])),
            }
        }
        // What waited for another room is dropped.
        if self
            .waiting
            .as_ref()
            .is_some_and(|(place, _)| Some(*place) != shown)
        {
            self.waiting = None;
        }
        let own = |account: u64| asked.focus.is_some_and(|panel| panel.account == account);
        match asked.event {
            Some(Heard::SendFailed { account }) if own(account) => {
                return Some(Announcement::SendFailed);
            }
            Some(Heard::TorLost { account }) if own(account) => {
                return Some(Announcement::TorLost);
            }
            _ => {}
        }
        let due = self
            .last_polite_ms
            .is_none_or(|last| now_ms - last >= POLITE_GAP_MS);
        if !due {
            return None;
        }
        let (_, senders) = self.waiting.take()?;
        self.last_polite_ms = Some(now_ms);
        let first = senders.first().copied();
        Some(Announcement::Messages {
            count: u64::try_from(senders.len()).unwrap_or(u64::MAX),
            sender: first.filter(|first| senders.iter().all(|s| s == first)),
        })
    }
}

proptest! {
    #[test]
    fn a_run_says_what_the_model_says(steps in run()) {
        let mut announcer = Announcer::start();
        let mut model = Model::default();
        let mut now_ms = 0_u64;
        let mut last_polite: Option<u64> = None;
        for asked in &steps {
            now_ms += asked.later_ms;
            let stepped = announcer.step(asked.focus, asked.event, now_ms);
            announcer = stepped.announcer;
            let expected = model.step(asked, now_ms);
            prop_assert_eq!(stepped.say, expected);
            // AN-6: a wake time exactly while messages wait.
            prop_assert_eq!(stepped.wake_in_ms.is_some(), model.waiting.is_some());
            match stepped.say {
                Some(said @ Announcement::Messages { .. }) => {
                    // AN-1, AN-2, AN-4.
                    prop_assert!(asked.focus.is_some_and(|panel| panel.room.is_some()));
                    prop_assert!(last_polite.is_none_or(|last| now_ms - last >= POLITE_GAP_MS));
                    prop_assert_eq!(politeness(said), Politeness::Polite);
                    last_polite = Some(now_ms);
                }
                Some(said) => {
                    prop_assert_eq!(politeness(said), Politeness::Assertive);
                    prop_assert!(asked.focus.is_some());
                }
                None => {}
            }
        }
    }

    #[test]
    fn typing_changes_nothing(steps in run()) {
        // AN-5: a run with its typing notices taken out says the same.
        let mut with = Announcer::start();
        let mut without = Announcer::start();
        let mut now_ms = 0_u64;
        for asked in &steps {
            now_ms += asked.later_ms;
            let quiet = match asked.event {
                Some(Heard::Typing { .. }) => None,
                other => other,
            };
            let a = with.step(asked.focus, asked.event, now_ms);
            let b = without.step(asked.focus, quiet, now_ms);
            prop_assert_eq!(a.say, b.say);
            prop_assert_eq!(a.wake_in_ms, b.wake_in_ms);
            with = a.announcer;
            without = b.announcer;
        }
    }

    #[test]
    fn what_waits_is_said_at_the_wake_time(steps in run(), late in 0_u64..=500) {
        // AN-6: stepping with no event at the time a step named, or later,
        // with the focus where it was, announces what waits.
        let mut announcer = Announcer::start();
        let mut now_ms = 0_u64;
        let mut last = None;
        for asked in &steps {
            now_ms += asked.later_ms;
            let stepped = announcer.step(asked.focus, asked.event, now_ms);
            announcer = stepped.announcer;
            last = Some((asked.focus, stepped.wake_in_ms));
        }
        if let Some((focus, Some(wake))) = last {
            let said = announcer.step(focus, None, now_ms + wake + late).say;
            prop_assert!(matches!(said, Some(Announcement::Messages { .. })), "{said:?}");
        }
    }
}

/// A held row of the server's that stands for an event: an anchor in the
/// design's words, an event the view shows.
fn remote(key: u64) -> HeldRow {
    HeldRow {
        key,
        origin: RowOrigin::Remote,
        divider: None,
    }
}

/// A held local echo of the account's own message whose send failed.
fn echo(key: u64) -> HeldRow {
    HeldRow {
        key,
        origin: RowOrigin::Failed,
        divider: None,
    }
}

/// A held virtual row: it carries the server's send state.
fn virtual_row(key: u64, divider: RowDivider) -> HeldRow {
    HeldRow {
        key,
        origin: RowOrigin::Remote,
        divider: Some(divider),
    }
}

/// A message from another user, as the server gave it, carried by the
/// diff at place `diff` of the batch.
fn message(diff: usize, key: u64) -> CarriedRow {
    CarriedRow {
        diff,
        key,
        shows: RowShows::Message,
        own: false,
        origin: RowOrigin::Remote,
        sender: Some(7),
    }
}

const NONE: [usize; 0] = [];

/// AN-9 by example, the design's cases (ui-and-keyboard.md, Live regions;
/// verification.md §34): a message from someone else that arrives at the
/// end of a timeline whose view shows an event is heard, wherever
/// matrix-sdk-ui puts it there: pushed at the back, appended, or inserted
/// after the remote events and ahead of the account's unsent or failed
/// messages, a date divider or the read marker (P-2).
#[test]
fn an9_a_new_message_at_the_end_is_heard() {
    let one = [message(0, 9)];
    assert_eq!(
        new_messages(&[remote(1)], &[ListDiff::PushBack], &one, &[]),
        [0]
    );
    assert_eq!(
        new_messages(
            &[remote(1)],
            &[ListDiff::Append { count: 2 }],
            &[message(0, 9), message(0, 10)],
            &[]
        ),
        [0, 1]
    );
    let insert = [ListDiff::Insert { index: 1 }];
    // P-2's input: a remote event and a failed echo.
    assert_eq!(new_messages(&[remote(1), echo(2)], &insert, &one, &[]), [0]);
    // The same with a date divider, and with the read marker, after the
    // event.
    for divider in [RowDivider::Day, RowDivider::ReadMarker] {
        assert_eq!(
            new_messages(
                &[remote(1), virtual_row(3, divider), echo(2)],
                &insert,
                &one,
                &[]
            ),
            [0],
            "{divider:?}"
        );
        assert_eq!(
            new_messages(&[remote(1), virtual_row(3, divider)], &insert, &one, &[]),
            [0],
            "{divider:?}"
        );
    }
    // Inserted ahead of the echo, behind the divider.
    assert_eq!(
        new_messages(
            &[remote(1), virtual_row(3, RowDivider::Day), echo(2)],
            &[ListDiff::Insert { index: 2 }],
            &one,
            &[]
        ),
        [0]
    );
    // The timeline's start shown alone: the room's first event is reached.
    assert_eq!(
        new_messages(
            &[virtual_row(4, RowDivider::Start)],
            &[ListDiff::PushBack],
            &one,
            &[]
        ),
        [0]
    );
    assert_eq!(
        new_messages(
            &[virtual_row(4, RowDivider::Start), echo(2)],
            &insert,
            &one,
            &[]
        ),
        [0]
    );
}

/// AN-9: history is never announced. Back-pagination and lazy pagination
/// put older messages ahead of the events shown, a filled gap lands
/// between two of them, and a first load or a refill brings history
/// whole. `an9_a_new_message_at_the_end_is_heard` is its counterpart,
/// which an answer that hears nothing fails.
#[test]
fn an9_history_is_not_heard() {
    let one = [message(0, 9)];
    // Back-pagination: inserted ahead of the event shown.
    assert_eq!(
        new_messages(
            &[remote(1), echo(2)],
            &[ListDiff::Insert { index: 0 }],
            &one,
            &[]
        ),
        NONE
    );
    // A push at the front of an event, never.
    assert_eq!(
        new_messages(&[remote(1)], &[ListDiff::PushFront], &one, &[]),
        NONE
    );
    assert_eq!(
        new_messages(
            &[virtual_row(4, RowDivider::Start), remote(1)],
            &[ListDiff::PushFront],
            &one,
            &[]
        ),
        NONE
    );
    // A gap filled between two events.
    assert_eq!(
        new_messages(
            &[remote(1), remote(5)],
            &[ListDiff::Insert { index: 1 }],
            &one,
            &[]
        ),
        NONE
    );
    // A first load: no row of the timeline held.
    assert_eq!(new_messages(&[], &[ListDiff::PushBack], &one, &[]), NONE);
    assert_eq!(
        new_messages(&[], &[ListDiff::Append { count: 1 }], &one, &[]),
        NONE
    );
    // A refill: a clear or a reset, after which everything is history.
    assert_eq!(
        new_messages(
            &[remote(1)],
            &[ListDiff::Clear, ListDiff::PushBack],
            &[message(1, 9)],
            &[]
        ),
        NONE
    );
    assert_eq!(
        new_messages(
            &[remote(1)],
            &[ListDiff::PushBack, ListDiff::Reset { count: 1 }],
            &[message(0, 9), message(1, 10)],
            &[]
        ),
        NONE
    );
}

/// Q376's corner: a view that shows no event, only a date divider and the
/// account's failed message, is still loading, and matrix-sdk-ui puts
/// history and a sync's events in the same places there. A message pushed
/// at the front of it, or inserted or pushed after the echo, is not heard.
#[test]
fn an9_nothing_is_heard_while_no_event_is_shown() {
    let held = [virtual_row(3, RowDivider::Day), echo(2)];
    let one = [message(0, 9)];
    for diff in [
        ListDiff::PushFront,
        ListDiff::PushBack,
        ListDiff::Insert { index: 1 },
        ListDiff::Insert { index: 2 },
    ] {
        assert_eq!(new_messages(&held, &[diff], &one, &[]), NONE, "{diff:?}");
    }
    // Three messages inserted ahead of the echo, each after the one
    // before: none lands after an event shown before the batch.
    assert_eq!(
        new_messages(
            &held,
            &[
                ListDiff::Insert { index: 0 },
                ListDiff::Insert { index: 1 },
                ListDiff::Insert { index: 2 },
            ],
            &[message(0, 9), message(1, 10), message(2, 11)],
            &[]
        ),
        NONE
    );
    // The read marker alone is no event either.
    assert_eq!(
        new_messages(
            &[virtual_row(6, RowDivider::ReadMarker)],
            &[ListDiff::PushBack],
            &one,
            &[]
        ),
        NONE
    );
}

/// The event cache's deduplication removes the held events a sync
/// response repeats and pushes the whole response at the back. A known
/// message moved so is not heard again; a new one after it is. A response
/// that repeats an older event and the one held event announces neither:
/// the older one lands where no event shown stands before it.
#[test]
fn an9_a_repeated_sync_is_not_heard_again() {
    let dedup = [
        ListDiff::Remove { index: 1 },
        ListDiff::PushBack,
        ListDiff::PushBack,
    ];
    assert_eq!(
        new_messages(
            &[remote(1), remote(5)],
            &dedup,
            &[message(1, 5), message(2, 9)],
            &[]
        ),
        [1]
    );
    // An older event (9) and the held one (5) repeated.
    assert_eq!(
        new_messages(
            &[remote(5)],
            &[
                ListDiff::Remove { index: 0 },
                ListDiff::PushBack,
                ListDiff::PushBack,
            ],
            &[message(1, 9), message(2, 5)],
            &[]
        ),
        NONE
    );
    // The same with a date divider shown before 5, where the older event
    // goes to the front.
    assert_eq!(
        new_messages(
            &[virtual_row(3, RowDivider::Day), remote(5)],
            &[
                ListDiff::Remove { index: 1 },
                ListDiff::PushFront,
                ListDiff::Insert { index: 1 },
            ],
            &[message(1, 9), message(2, 5)],
            &[]
        ),
        NONE
    );
    // Both held events removed and added again, then a new one: they are
    // still the events shown, by their keys.
    assert_eq!(
        new_messages(
            &[remote(1), remote(5)],
            &[
                ListDiff::Remove { index: 0 },
                ListDiff::Remove { index: 0 },
                ListDiff::PushBack,
                ListDiff::PushBack,
                ListDiff::PushBack,
            ],
            &[message(2, 1), message(3, 5), message(4, 9)],
            &[]
        ),
        [2]
    );
}

/// A row added, removed and added again in one batch is heard once, and
/// another new row after it is heard too. A row carried again under a key
/// already seen in the batch is not new.
#[test]
fn an9_a_row_is_heard_once() {
    assert_eq!(
        new_messages(
            &[remote(1)],
            &[
                ListDiff::PushBack,
                ListDiff::Remove { index: 1 },
                ListDiff::PushBack,
                ListDiff::PushBack,
            ],
            &[message(0, 9), message(2, 9), message(3, 10)],
            &[]
        ),
        [0, 2]
    );
    // First carried as an undecryptable event, then decrypted in place and
    // carried again: neither is heard as new.
    let undecryptable = CarriedRow {
        shows: RowShows::Undecryptable,
        ..message(0, 9)
    };
    assert_eq!(
        new_messages(
            &[remote(1)],
            &[ListDiff::PushBack, ListDiff::Set { index: 1 }],
            &[undecryptable, message(1, 9)],
            &[]
        ),
        NONE
    );
}

/// Key moves (`Keys::carry`): a row whose key stands for an event an
/// earlier row stood for is not new; a held event re-added under a new
/// key still counts as shown, so a message after it is heard; a move from
/// a date divider shows no event; and a move is followed one step, so a
/// key moved twice in one batch stands for no event shown.
#[test]
fn an9_key_moves() {
    // A moved key is not new.
    assert_eq!(
        new_messages(
            &[remote(1)],
            &[ListDiff::PushBack],
            &[message(0, 9)],
            &[KeyMove { from: 7, to: 9 }]
        ),
        NONE
    );
    let moved_then_new = [
        ListDiff::Remove { index: 0 },
        ListDiff::PushBack,
        ListDiff::PushBack,
    ];
    let rows = [message(1, 8), message(2, 9)];
    assert_eq!(
        new_messages(
            &[remote(5)],
            &moved_then_new,
            &rows,
            &[KeyMove { from: 5, to: 8 }]
        ),
        [1]
    );
    assert_eq!(
        new_messages(
            &[virtual_row(3, RowDivider::Day)],
            &moved_then_new,
            &rows,
            &[KeyMove { from: 3, to: 8 }]
        ),
        NONE
    );
    // The two-move chain: 5 to 8, then 8 to 10, then a new row after 10.
    assert_eq!(
        new_messages(
            &[remote(5)],
            &[
                ListDiff::Remove { index: 0 },
                ListDiff::PushBack,
                ListDiff::Remove { index: 0 },
                ListDiff::PushBack,
                ListDiff::PushBack,
            ],
            &[message(1, 8), message(3, 10), message(4, 9)],
            &[KeyMove { from: 5, to: 8 }, KeyMove { from: 8, to: 10 }]
        ),
        NONE
    );
}

/// Only another user's message as the server gave it is heard: not the
/// account's own (its remote echo included), a local echo, a row without
/// a sender or a row that is no message. A set changes a row in place and
/// adds none, and a diff the list cannot take stops the batch.
#[test]
fn an9_only_others_messages_are_heard() {
    let own = CarriedRow {
        own: true,
        ..message(0, 10)
    };
    let sending = CarriedRow {
        origin: RowOrigin::Sending,
        ..message(0, 11)
    };
    let anonymous = CarriedRow {
        sender: None,
        ..message(0, 12)
    };
    let state = CarriedRow {
        shows: RowShows::Other,
        ..message(0, 13)
    };
    assert_eq!(
        new_messages(
            &[remote(1)],
            &[ListDiff::Append { count: 5 }],
            &[own, sending, anonymous, state, message(0, 9)],
            &[]
        ),
        [4]
    );
    // The remote echo of the account's own message, ahead of its other
    // unsent one.
    assert_eq!(
        new_messages(
            &[remote(1), echo(2)],
            &[ListDiff::Insert { index: 1 }],
            &[CarriedRow {
                own: true,
                ..message(0, 9)
            }],
            &[]
        ),
        NONE
    );
    assert_eq!(
        new_messages(
            &[remote(1), echo(2)],
            &[ListDiff::Set { index: 1 }],
            &[message(0, 9)],
            &[]
        ),
        NONE
    );
    // An insert past the end, a removal and a set at no row.
    for unfit in [
        ListDiff::Insert { index: 5 },
        ListDiff::Remove { index: 5 },
        ListDiff::Set { index: 5 },
    ] {
        assert_eq!(
            new_messages(
                &[remote(1)],
                &[unfit, ListDiff::PushBack],
                &[message(1, 9)],
                &[]
            ),
            NONE,
            "{unfit:?}"
        );
    }
    // A row whose diff the batch does not hold.
    assert_eq!(
        new_messages(&[remote(1)], &[ListDiff::PushBack], &[message(1, 9)], &[]),
        NONE
    );
}

fn held_rows() -> impl Strategy<Value = Vec<HeldRow>> {
    let origin = prop::sample::select(vec![
        RowOrigin::Remote,
        RowOrigin::Remote,
        RowOrigin::Sending,
        RowOrigin::Sent,
        RowOrigin::Failed,
    ]);
    let divider = prop::option::weighted(
        0.3,
        prop::sample::select(vec![
            RowDivider::Day,
            RowDivider::ReadMarker,
            RowDivider::Start,
        ]),
    );
    // Distinct keys from 1, as the mirror's rows have.
    prop::collection::vec((origin, divider), 0..5).prop_map(|rows| {
        rows.into_iter()
            .zip(1_u64..)
            .map(|((origin, divider), key)| HeldRow {
                key,
                origin,
                divider,
            })
            .collect()
    })
}

fn carried_rows() -> impl Strategy<Value = CarriedRow> {
    let shows = prop::sample::select(vec![
        RowShows::Message,
        RowShows::Message,
        RowShows::Message,
        RowShows::Undecryptable,
        RowShows::Other,
        RowShows::Virtual,
        RowShows::Typed,
        RowShows::OtherMessageLike,
        RowShows::OtherState,
        RowShows::UnknownMsgType,
    ]);
    let origin = prop::sample::select(vec![
        RowOrigin::Remote,
        RowOrigin::Remote,
        RowOrigin::Remote,
        RowOrigin::Sending,
        RowOrigin::Sent,
        RowOrigin::Failed,
    ]);
    (
        1_u64..10,
        shows,
        prop::bool::weighted(0.2),
        origin,
        prop::option::weighted(0.9, 1_u64..4),
    )
        .prop_map(|(key, shows, own, origin, sender)| CarriedRow {
            // Set when the batch is laid out.
            diff: 0,
            key,
            shows,
            own,
            origin,
            sender,
        })
}

/// One diff of a batch, with the rows it carries: eyeball-im's own type,
/// so that the model below applies it as the library does.
fn diffs() -> impl Strategy<Value = VectorDiff<CarriedRow>> {
    let index = 0_usize..6;
    let values = || {
        prop::collection::vec(carried_rows(), 1..3)
            .prop_map(|rows| rows.into_iter().collect::<Vector<_>>())
    };
    prop_oneof![
        4 => carried_rows().prop_map(|value| VectorDiff::PushBack { value }),
        2 => values().prop_map(|values| VectorDiff::Append { values }),
        2 => carried_rows().prop_map(|value| VectorDiff::PushFront { value }),
        3 => (index.clone(), carried_rows())
            .prop_map(|(index, value)| VectorDiff::Insert { index, value }),
        1 => (index.clone(), carried_rows())
            .prop_map(|(index, value)| VectorDiff::Set { index, value }),
        3 => index.clone().prop_map(|index| VectorDiff::Remove { index }),
        1 => Just(VectorDiff::PopFront),
        1 => Just(VectorDiff::PopBack),
        1 => index.prop_map(|length| VectorDiff::Truncate { length }),
        1 => Just(VectorDiff::Clear),
        1 => values().prop_map(|values| VectorDiff::Reset { values }),
    ]
}

fn key_moves() -> impl Strategy<Value = Vec<KeyMove>> {
    prop::collection::vec(
        (1_u64..10, 1_u64..10).prop_map(|(from, to)| KeyMove { from, to }),
        0..3,
    )
}

/// The rows a diff carries, in order.
fn carried_by(diff: &VectorDiff<CarriedRow>) -> Vec<CarriedRow> {
    match diff {
        VectorDiff::Append { values } | VectorDiff::Reset { values } => {
            values.iter().copied().collect()
        }
        VectorDiff::PushFront { value }
        | VectorDiff::PushBack { value }
        | VectorDiff::Insert { value, .. }
        | VectorDiff::Set { value, .. } => vec![*value],
        VectorDiff::Clear
        | VectorDiff::PopFront
        | VectorDiff::PopBack
        | VectorDiff::Remove { .. }
        | VectorDiff::Truncate { .. } => Vec::new(),
    }
}

/// The model of AN-9, written from verification.md §34's prose apart from
/// the specification: the batch is applied diff by diff to the held keys
/// with eyeball-im's own `VectorDiff::apply`, stopping before a diff that
/// would panic there (a place the list does not hold). A row is heard
/// when a row of the timeline was held, the batch neither clears nor
/// resets, its diff adds rows, its key is new (not held, not a key move's
/// new key, not carried earlier in the batch), it is another user's
/// message as the server gave it, and, once its diff is applied, an event
/// shown before the batch stands before it and none after it. An event
/// shown is a held remote row that is no virtual row, or the timeline's
/// start, by key, and the new key of a move from one.
fn an9_model(held: &[HeldRow], diffs: &[VectorDiff<CarriedRow>], moved: &[KeyMove]) -> Vec<usize> {
    let shown: HashSet<u64> = held
        .iter()
        .filter(|row| {
            row.divider == Some(RowDivider::Start)
                || (row.origin == RowOrigin::Remote && row.divider.is_none())
        })
        .map(|row| row.key)
        .collect();
    let anchors: HashSet<u64> = shown
        .iter()
        .copied()
        .chain(
            moved
                .iter()
                .filter(|m| shown.contains(&m.from))
                .map(|m| m.to),
        )
        .collect();
    let replaced = diffs
        .iter()
        .any(|diff| matches!(diff, VectorDiff::Clear | VectorDiff::Reset { .. }));
    let mut seen: HashSet<u64> = held
        .iter()
        .map(|row| row.key)
        .chain(moved.iter().map(|m| m.to))
        .collect();
    let mut list: Vector<u64> = held.iter().map(|row| row.key).collect();
    let mut heard = Vec::new();
    let mut at = 0;
    for diff in diffs {
        let fits = match diff {
            VectorDiff::Insert { index, .. } => *index <= list.len(),
            VectorDiff::Set { index, .. } | VectorDiff::Remove { index } => *index < list.len(),
            _ => true,
        };
        if !fits {
            break;
        }
        let first = match diff {
            VectorDiff::PushBack { .. } | VectorDiff::Append { .. } => Some(list.len()),
            VectorDiff::PushFront { .. } => Some(0),
            VectorDiff::Insert { index, .. } => Some(*index),
            _ => None,
        };
        diff.clone().map(|row| row.key).apply(&mut list);
        for (k, row) in carried_by(diff).into_iter().enumerate() {
            let new = seen.insert(row.key);
            let message = row.shows == RowShows::Message
                && !row.own
                && row.origin == RowOrigin::Remote
                && row.sender.is_some();
            if let Some(first) = first
                && new
                && message
                && !held.is_empty()
                && !replaced
            {
                let place = first + k;
                let before = list.iter().take(place).any(|key| anchors.contains(key));
                let after = list.iter().skip(place + 1).any(|key| anchors.contains(key));
                if before && !after {
                    heard.push(at);
                }
            }
            at += 1;
        }
    }
    heard
}

proptest! {
    /// AN-9 over random batches: the core's answer is the model's.
    #[test]
    fn an9_history_is_never_announced(
        held in held_rows(),
        diffs in prop::collection::vec(diffs(), 0..5),
        moved in key_moves(),
    ) {
        let batch: Vec<ListDiff> = diffs.iter().map(list_diff).collect();
        let rows: Vec<CarriedRow> = diffs
            .iter()
            .enumerate()
            .flat_map(|(place, diff)| {
                carried_by(diff)
                    .into_iter()
                    .map(move |row| CarriedRow { diff: place, ..row })
            })
            .collect();
        prop_assert_eq!(
            new_messages(&held, &batch, &rows, &moved),
            an9_model(&held, &diffs, &moved)
        );
    }
}

#[test]
fn three_messages_from_one_sender_are_one_announcement() {
    let panel = Some(Focus {
        account: 1,
        room: Some(5),
    });
    let message = |sender| {
        Some(Heard::Message {
            account: 1,
            room: 5,
            sender,
        })
    };
    // The first is said at once; the next three wait out the two seconds.
    let first = Announcer::start().step(panel, message(9), 1000);
    assert_eq!(
        first.say,
        Some(Announcement::Messages {
            count: 1,
            sender: Some(9)
        })
    );
    let second = first.announcer.step(panel, message(9), 1500);
    assert_eq!((second.say, second.wake_in_ms), (None, Some(1500)));
    let third = second.announcer.step(panel, message(9), 2000);
    let fourth = third.announcer.step(panel, message(9), 2500);
    assert_eq!((fourth.say, fourth.wake_in_ms), (None, Some(500)));
    // A failed send is said at once, and the messages wait on.
    let failed = fourth
        .announcer
        .step(panel, Some(Heard::SendFailed { account: 1 }), 2600);
    assert_eq!(
        (failed.say, failed.wake_in_ms),
        (Some(Announcement::SendFailed), Some(400))
    );
    let woken = failed.announcer.step(panel, None, 3000);
    assert_eq!(
        woken.say,
        Some(Announcement::Messages {
            count: 3,
            sender: Some(9)
        })
    );
    // Two senders: no one is named.
    let a = woken.announcer.step(panel, message(9), 3100);
    let b = a.announcer.step(panel, message(8), 3200);
    let said = b.announcer.step(panel, None, 5000);
    assert_eq!(
        said.say,
        Some(Announcement::Messages {
            count: 2,
            sender: None
        })
    );
}
