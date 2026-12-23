// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! When a waiting opening of a Tor account's connect gate still opens it
//! (`kyubi_core::network::{schedule_opening, opening_port}`, RS-10 of
//! [verification.md](../../../docs/verification.md#property-tests-in-the-shell)).
//!
//! The reference is a plain list written from RS-10's prose: each opening
//! that waits, emptied whenever the helper is gone or a new one listens
//! ([privacy-and-security.md](../../../docs/privacy-and-security.md), the
//! helper's restart: its exit "closes every Tor account's connect gate at
//! once"), whatever the core says to do then. An opening
//! opens its gate exactly while it is on that list, on the port the helper
//! reported last. The core is never told to forget an opening, so it is the
//! core's answer that is checked, not a list the shell clears.

use kyubi_core::network::{
    Command, GateOpening, HelperEvent, SupervisorState, opening_port, restart_step,
    schedule_opening,
};

/// A small generator of pseudo-random numbers, so the cases are the same on
/// every run.
struct Numbers(u64);

impl Numbers {
    fn below(&mut self, bound: u64) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) % bound
    }
}

/// The supervisor beside the reference.
struct Run {
    state: SupervisorState,
    /// Every opening scheduled and not yet due, with its number.
    waiting: Vec<(u32, GateOpening)>,
    /// The numbers of the openings no close came after.
    good: Vec<u32>,
    /// The port of the last `listening` event.
    port: u16,
    next: u32,
}

impl Run {
    fn new() -> Self {
        Self {
            state: SupervisorState::started(),
            waiting: Vec::new(),
            good: Vec::new(),
            port: 0,
            next: 0,
        }
    }

    /// One helper event, and three gates scheduled for each `OpenGates`.
    fn feed(&mut self, event: HelperEvent) {
        match event {
            HelperEvent::Listening { port } => {
                self.port = port;
                self.good.clear();
            }
            HelperEvent::Exited { .. } | HelperEvent::SpawnFailed { .. } => self.good.clear(),
            HelperEvent::Bootstrap { .. } | HelperEvent::UserRestart => {}
        }
        let (state, commands) = restart_step(&self.state, event);
        self.state = state;
        for command in commands {
            if command == Command::OpenGates {
                for _ in 0..3 {
                    self.schedule();
                }
            }
        }
    }

    fn schedule(&mut self) {
        let opening = schedule_opening(&self.state).expect("the gates are open");
        self.waiting.push((self.next, opening));
        self.good.push(self.next);
        self.next += 1;
    }

    /// The opening at `place` falls due: the port its gate opens on.
    fn due(&mut self, place: usize) -> Option<u16> {
        let (number, opening) = self.waiting.remove(place);
        let want = self.good.contains(&number).then_some(self.port);
        let got = opening_port(&self.state, opening);
        assert_eq!(got, want, "opening {number}");
        got
    }
}

const READY: HelperEvent = HelperEvent::Bootstrap {
    ready: true,
    at_secs: 1,
};

/// An opening due before the close opens its gate; one that waits through a
/// close never does, whether the helper exited with a code or without one,
/// as when it is killed, and comes back on the same port or on another; and the ones scheduled when it comes back do.
#[test]
fn an_opening_that_waits_through_a_close_opens_nothing() {
    let ends = [Some(1), None];
    for (back_on, code) in [9001, 9002].into_iter().flat_map(|p| ends.map(|c| (p, c))) {
        let mut run = Run::new();
        assert!(schedule_opening(&run.state).is_none(), "not before ready");
        run.feed(HelperEvent::Listening { port: 9001 });
        assert!(schedule_opening(&run.state).is_none(), "nor on a port");
        run.feed(READY);
        assert_eq!(run.waiting.len(), 3, "one for each gate");
        assert_eq!(run.due(0), Some(9001), "before the close");
        run.feed(HelperEvent::Exited { code, at_secs: 5 });
        assert_eq!(run.due(0), None, "while they are closed");
        assert!(schedule_opening(&run.state).is_none());
        run.feed(HelperEvent::Listening { port: back_on });
        run.feed(READY);
        assert_eq!(run.waiting.len(), 4, "the last old one and three new");
        assert_eq!(run.due(0), None, "after they opened again");
        assert_eq!(run.due(0), Some(back_on), "its new opening");
    }
}

/// Random runs of helper events, with openings that fall due at any time
/// between them and gates scheduled one at a time, as a new lease's is.
#[test]
fn an_opening_is_good_until_the_next_close() {
    let mut numbers = Numbers(7);
    let (mut opened, mut void) = (0_u32, 0_u32);
    for _ in 0..400 {
        let mut run = Run::new();
        for at in 1..60 {
            let at_secs = at * (1 + numbers.below(200));
            match numbers.below(12) {
                0 => run.feed(HelperEvent::Exited {
                    code: (numbers.below(2) == 0).then_some(1),
                    at_secs,
                }),
                1 => run.feed(HelperEvent::SpawnFailed { at_secs }),
                2 => run.feed(HelperEvent::UserRestart),
                3 | 4 => run.feed(HelperEvent::Listening {
                    port: if numbers.below(2) == 0 { 9001 } else { 9002 },
                }),
                n @ 5..=7 => run.feed(HelperEvent::Bootstrap {
                    ready: n != 5,
                    at_secs,
                }),
                8 if run.state.gates_open() => run.schedule(),
                _ if !run.waiting.is_empty() => {
                    let count = u64::try_from(run.waiting.len()).expect("few");
                    let place = usize::try_from(numbers.below(count)).expect("few");
                    if run.due(place).is_some() {
                        opened += 1;
                    } else {
                        void += 1;
                    }
                }
                _ => {}
            }
        }
    }
    assert!(opened > 500 && void > 500, "{opened} opened, {void} void");
}
