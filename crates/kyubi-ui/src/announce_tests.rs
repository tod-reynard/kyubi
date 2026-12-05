// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of `kyubi_core::announce` (component 34 of verification.md, AN-1
//! to AN-9), kept in the shell that will consume it because the verified
//! core holds no tests
//! ([verification.md, Property tests in the shell](../../../docs/verification.md#property-tests-in-the-shell)).
//! Random runs of steps, on a clock that never goes back, against a model
//! written here: what waits is a list of senders for one room. Tested
//! here, verified in `kyubi-core`.

use kyubi_core::announce::{
    Announcement, Announcer, CarriedRow, Focus, Heard, POLITE_GAP_MS, Politeness, RowOrigin,
    RowShows, new_messages, politeness,
};
use kyubi_core::timeline::DiffKind;
use proptest::prelude::*;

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

fn diff_kinds() -> impl Strategy<Value = DiffKind> {
    prop::sample::select(vec![
        DiffKind::Append,
        DiffKind::Clear,
        DiffKind::PushFront,
        DiffKind::PushBack,
        DiffKind::PopFront,
        DiffKind::PopBack,
        DiffKind::Insert,
        DiffKind::Set,
        DiffKind::Remove,
        DiffKind::Truncate,
        DiffKind::Reset,
    ])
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
        0_usize..5,
        shows,
        prop::bool::weighted(0.2),
        origin,
        prop::option::weighted(0.9, 1_u64..4),
    )
        .prop_map(|(diff, shows, own, origin, sender)| CarriedRow {
            diff,
            shows,
            own,
            origin,
            sender,
        })
}

proptest! {
    /// AN-9: the rows heard are exactly the messages of other users, as
    /// the server gave them, that a push at the back or an append adds to
    /// a timeline of which a row was held, in a batch without a clear or
    /// a reset; each once, in order. The rule is written here apart from
    /// the specification.
    #[test]
    fn an9_history_is_never_announced(
        held in prop::option::weighted(0.8, 0_usize..3),
        batch in prop::collection::vec(diff_kinds(), 0..4),
        rows in prop::collection::vec(carried_rows(), 0..8),
    ) {
        let loaded = held.is_some_and(|rows| rows > 0);
        let replaced = batch
            .iter()
            .any(|kind| matches!(kind, DiffKind::Clear | DiffKind::Reset));
        let expected: Vec<usize> = rows
            .iter()
            .enumerate()
            .filter(|(_, row)| {
                let at_end = batch
                    .get(row.diff)
                    .is_some_and(|kind| matches!(kind, DiffKind::PushBack | DiffKind::Append));
                loaded
                    && !replaced
                    && at_end
                    && row.shows == RowShows::Message
                    && !row.own
                    && row.origin == RowOrigin::Remote
                    && row.sender.is_some()
            })
            .map(|(at, _)| at)
            .collect();
        prop_assert_eq!(new_messages(held, &batch, &rows), expected);
    }
}

/// AN-9 by example: a first load, a refill, back-pagination, the account's
/// own message and a local echo are not heard; a message someone else sent
/// that arrives at the end of a loaded timeline is.
#[test]
fn an9_a_new_message_is_heard_and_history_is_not() {
    let message = |diff| CarriedRow {
        diff,
        shows: RowShows::Message,
        own: false,
        origin: RowOrigin::Remote,
        sender: Some(7),
    };
    let two = [message(0), message(0)];
    // A first load: the shell held no row of the timeline.
    let none: [usize; 0] = [];
    assert_eq!(new_messages(None, &[DiffKind::Append], &two), none);
    assert_eq!(new_messages(Some(0), &[DiffKind::Append], &two), none);
    // New messages at the end of a loaded timeline.
    assert_eq!(new_messages(Some(3), &[DiffKind::Append], &two), [0, 1]);
    assert_eq!(
        new_messages(Some(3), &[DiffKind::PushBack], &[message(0)]),
        [0]
    );
    // A refill: the list is cleared or reset, and what follows is history.
    assert_eq!(
        new_messages(Some(3), &[DiffKind::Clear, DiffKind::Append], &[message(1)]),
        none
    );
    assert_eq!(new_messages(Some(3), &[DiffKind::Reset], &two), none);
    // Back-pagination and edits in place.
    for kind in [DiffKind::PushFront, DiffKind::Insert, DiffKind::Set] {
        assert_eq!(
            new_messages(Some(3), &[kind], &[message(0)]),
            none,
            "{kind:?}"
        );
    }
    // The account's own message, a local echo, a row without a sender,
    // and a row that is no message.
    let own = CarriedRow {
        own: true,
        ..message(0)
    };
    let echo = CarriedRow {
        origin: RowOrigin::Sending,
        ..message(0)
    };
    let anonymous = CarriedRow {
        sender: None,
        ..message(0)
    };
    let state = CarriedRow {
        shows: RowShows::Other,
        ..message(0)
    };
    assert_eq!(
        new_messages(
            Some(3),
            &[DiffKind::Append],
            &[own, echo, anonymous, state, message(0)]
        ),
        [4]
    );
    // A row whose diff the batch does not hold.
    assert_eq!(
        new_messages(Some(3), &[DiffKind::Append], &[message(1)]),
        none
    );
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
