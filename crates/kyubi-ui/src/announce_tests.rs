// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of `kyubi_core::announce` (component 34 of verification.md, AN-1
//! to AN-8), kept in the shell that will consume it because the verified
//! core holds no tests
//! ([verification.md, Property tests in the shell](../../../docs/verification.md#property-tests-in-the-shell)).
//! Random runs of steps, on a clock that never goes back, against a model
//! written here: what waits is a list of senders for one room. Tested
//! here, verified in `kyubi-core`.

use kyubi_core::announce::{
    Announcement, Announcer, Focus, Heard, POLITE_GAP_MS, Politeness, politeness,
};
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
