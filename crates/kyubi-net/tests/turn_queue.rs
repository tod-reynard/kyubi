// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The independent test (D77) of `kyubi_core::timing::TurnQueue`, kept here
//! because the verified core holds no tests
//! ([verification.md, Property tests in the shell](../../../docs/verification.md#property-tests-in-the-shell)).
//! It was written by neither Verus role and without reading the
//! specification: its rules come from D332 and D11 in architecture.md, from
//! accounts-and-crypto.md's "Timing linkage", from B55 in bug-ledger.md and
//! from the queue's interface.
//!
//! The queue remembers one turn and one send for each account. The reference
//! here keeps every turn ever given and every send ever made, and the two
//! must answer alike. The rules D332 promises are then stated a second time
//! over the same runs without the reference, and by hand with numbers. Last,
//! a shell in small loads page after page through the queue.

use kyubi_core::key_pool::AcctId;
use kyubi_core::timing::{Draw, GapBounds, TurnQueue, delay_in};

/// A small generator of pseudo-random numbers, so the cases are the same on
/// every run.
struct Numbers(u64);

impl Numbers {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        self.0 ^ (self.0 >> 29)
    }

    fn below(&mut self, bound: u64) -> u64 {
        self.next() % bound
    }

    fn one_in(&mut self, bound: u64) -> bool {
        self.below(bound) == 0
    }

    fn index(&mut self, len: usize) -> usize {
        let len = u64::try_from(len).expect("a small number");
        usize::try_from(self.below(len)).expect("a small number")
    }

    fn seed(&mut self) -> u64 {
        if self.one_in(4) {
            self.below(3)
        } else {
            self.next()
        }
    }
}

/// The accounts of the runs: some differ in one half of their number alone.
fn account(index: usize) -> AcctId {
    let index = u128::try_from(index).expect("a small number");
    AcctId::new(if index.is_multiple_of(2) {
        (index << 100) | 6
    } else {
        index
    })
}

const ALL_BOUNDS: [GapBounds; 11] = [
    GapBounds { min: 0, max: 0 },
    GapBounds { min: 0, max: 3 },
    GapBounds { min: 1, max: 1 },
    GapBounds { min: 2, max: 9 },
    GapBounds { min: 7, max: 7 },
    GapBounds { min: 9, max: 3 },
    GapBounds { min: 5, max: 0 },
    GapBounds { min: 40, max: 50 },
    GapBounds {
        min: 1000,
        max: 5000,
    },
    GapBounds {
        min: 0,
        max: u32::MAX,
    },
    GapBounds {
        min: u32::MAX,
        max: u32::MAX,
    },
];

/// The least gap: one unit at least.
fn least(bounds: GapBounds) -> u32 {
    bounds.min.max(1)
}

/// The greatest gap: the least one when the bounds are reversed.
fn greatest(bounds: GapBounds) -> u32 {
    bounds.max.max(least(bounds))
}

/// Whether `later` keeps the least gap after `earlier`, or stands at the end
/// of the clock, where the gaps no longer hold.
fn keeps_the_gap(bounds: GapBounds, earlier: u64, later: u64) -> bool {
    later == u64::MAX || u128::from(later) >= u128::from(earlier) + u128::from(least(bounds))
}

/// What one call did, in times of the clock rather than waits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum What {
    /// `ask` gave this turn.
    Asked { seed: u64, turn: u64 },
    /// `due` let the request go.
    Through,
    /// `due` named this later time.
    Refused { until: u64 },
    /// `sent` noted a request without a turn.
    Pressed,
}

#[derive(Clone, Copy, Debug)]
struct Seen {
    /// The time the queue was given.
    now: u64,
    /// The latest time it was ever given, this one included.
    clock: u64,
    account: usize,
    what: What,
}

impl Seen {
    fn is_send(&self) -> bool {
        matches!(self.what, What::Through | What::Pressed)
    }
}

/// A queue and all that was seen of it.
struct Watched {
    queue: TurnQueue,
    bounds: GapBounds,
    clock: u64,
    seen: Vec<Seen>,
}

impl Watched {
    fn new(bounds: GapBounds) -> Self {
        Self {
            queue: TurnQueue::new(bounds),
            bounds,
            clock: 0,
            seen: Vec::new(),
        }
    }

    fn note(&mut self, now: u64, account: usize, what: What) {
        self.clock = self.clock.max(now);
        self.seen.push(Seen {
            now,
            clock: self.clock,
            account,
            what,
        });
    }

    /// The turn the account is given.
    fn ask(&mut self, now: u64, index: usize, seed: u64) -> u64 {
        let draw = Draw {
            account: account(index),
            seed,
        };
        let turn = now
            .checked_add(self.queue.ask(now, draw))
            .expect("a turn is a time of the clock");
        self.note(now, index, What::Asked { seed, turn });
        turn
    }

    /// The time to wait for, or nothing when the request goes.
    fn due(&mut self, now: u64, index: usize) -> Option<u64> {
        let wait = self.queue.due(now, account(index));
        let (until, past_the_end) = now.overflowing_add(wait);
        assert!(!past_the_end, "a wait ends past the end of the clock");
        if wait == 0 {
            self.note(now, index, What::Through);
            None
        } else {
            self.note(now, index, What::Refused { until });
            Some(until)
        }
    }

    fn press(&mut self, now: u64, index: usize) {
        self.queue.sent(now, account(index));
        self.note(now, index, What::Pressed);
    }
}

/// What may happen in a run.
#[derive(Clone, Copy)]
struct Habits {
    /// Every timer ends on time, and nothing asks `due` without one.
    punctual: bool,
    /// Requests go without a turn.
    presses: bool,
    /// The clock goes back now and then.
    backwards: bool,
}

const ANYTHING: Habits = Habits {
    punctual: false,
    presses: true,
    backwards: true,
};

const ON_TIME: Habits = Habits {
    punctual: true,
    presses: false,
    backwards: false,
};

/// Random calls of a few accounts at close times.
fn random_run(
    numbers: &mut Numbers,
    bounds: GapBounds,
    accounts: usize,
    start: u64,
    habits: Habits,
) -> Watched {
    let mut watched = Watched::new(bounds);
    let width = u64::from(greatest(bounds));
    let mut time = start;
    // The turns waited for.
    let mut timers: Vec<(u64, usize)> = Vec::new();
    for _ in 0..60 {
        let step = match numbers.below(8) {
            0..=3 => 0,
            4 => 1,
            5 | 6 => numbers.below(width + 2),
            _ => numbers.below(3 * width + 2),
        };
        time = time.saturating_add(step);
        if habits.punctual {
            // No timer is passed over.
            if let Some(first) = timers.iter().map(|timer| timer.0).min() {
                time = time.min(first);
            }
            let ended = timers.iter().position(|timer| timer.0 == time);
            match ended {
                Some(ended) if !numbers.one_in(3) => {
                    let (at, index) = timers.swap_remove(ended);
                    watched.due(at, index);
                }
                _ => {
                    let index = numbers.index(accounts);
                    let turn = watched.ask(time, index, numbers.seed());
                    timers.push((turn, index));
                }
            }
            continue;
        }
        if habits.backwards && numbers.one_in(10) {
            time = time.saturating_sub(1 + numbers.below(2 * width));
        }
        let index = numbers.index(accounts);
        match numbers.below(10) {
            0..=3 => {
                let turn = watched.ask(time, index, numbers.seed());
                timers.push((turn, index));
            }
            4..=7 if !timers.is_empty() => {
                let (at, index) = timers.swap_remove(numbers.index(timers.len()));
                let late = if numbers.one_in(2) {
                    0
                } else {
                    numbers.below(2 * width + 1)
                };
                time = time.max(at).saturating_add(late);
                if let Some(until) = watched.due(time, index) {
                    if numbers.one_in(2) {
                        // A unit early, and then at the time named.
                        if until - 1 > time {
                            watched.due(until - 1, index);
                        }
                        time = until;
                        watched.due(time, index);
                    } else {
                        // What the shell does: wait, and ask again.
                        time = until;
                        let turn = watched.ask(time, index, numbers.seed());
                        timers.push((turn, index));
                    }
                }
            }
            8 if habits.presses => watched.press(time, index),
            _ => {
                watched.due(time, index);
            }
        }
    }
    watched
}

/// The same runs at every start: all bounds, few accounts and now and then
/// many, from the start of the clock, its middle and close to its end.
fn runs(first: u64, habits: Habits) -> impl Iterator<Item = Watched> {
    let mut numbers = Numbers(first);
    (0..2200).map(move |round: usize| {
        let bounds = ALL_BOUNDS[round % ALL_BOUNDS.len()];
        let accounts = if numbers.one_in(8) {
            12
        } else {
            2 + numbers.index(4)
        };
        let width = u64::from(greatest(bounds));
        let start = match numbers.below(4) {
            0 => 0,
            1 => u64::MAX - numbers.below(12 * width + 1),
            _ => numbers.next() >> 1,
        };
        random_run(&mut numbers, bounds, accounts, start, habits)
    })
}

/// The queue as D332 words it, with nothing forgotten.
struct EveryTurnAndSend {
    bounds: GapBounds,
    clock: u64,
    turns: Vec<(usize, u64)>,
    sends: Vec<(usize, u64)>,
}

impl EveryTurnAndSend {
    fn latest_of_others(times: &[(usize, u64)], index: usize) -> Option<u64> {
        times
            .iter()
            .filter(|(other, _)| *other != index)
            .map(|(_, time)| *time)
            .max()
    }

    fn ask(&mut self, now: u64, index: usize, seed: u64) -> u64 {
        self.clock = self.clock.max(now);
        let to_come = self
            .turns
            .iter()
            .find(|(of, turn)| *of == index && *turn >= self.clock);
        if let Some((_, turn)) = to_come {
            return *turn;
        }
        let others = Self::latest_of_others(&self.turns, index)
            .max(Self::latest_of_others(&self.sends, index));
        let gap = delay_in(seed, least(self.bounds), self.bounds.max);
        let turn = others.map_or(self.clock, |latest| {
            latest.saturating_add(u64::from(gap)).max(self.clock)
        });
        self.turns.push((index, turn));
        turn
    }

    fn due(&mut self, now: u64, index: usize) -> What {
        self.clock = self.clock.max(now);
        let until = Self::latest_of_others(&self.sends, index).map_or(0, |latest| {
            latest.saturating_add(u64::from(least(self.bounds)))
        });
        if until > self.clock {
            What::Refused { until }
        } else {
            self.sends.push((index, self.clock));
            What::Through
        }
    }

    fn sent(&mut self, now: u64, index: usize) {
        self.clock = self.clock.max(now);
        self.sends.push((index, self.clock));
    }
}

/// D332, the rule and the end of the wait: what the queue remembers for each
/// account answers as every turn and every send there ever was.
#[test]
fn the_queue_answers_as_if_it_forgot_nothing() {
    for habits in [ANYTHING, ON_TIME] {
        for run in runs(0x2545_f491_4f6c_dd1d, habits) {
            let mut reference = EveryTurnAndSend {
                bounds: run.bounds,
                clock: 0,
                turns: Vec::new(),
                sends: Vec::new(),
            };
            for (at, seen) in run.seen.iter().enumerate() {
                let expected = match seen.what {
                    What::Asked { seed, .. } => What::Asked {
                        seed,
                        turn: reference.ask(seen.now, seen.account, seed),
                    },
                    What::Through | What::Refused { .. } => reference.due(seen.now, seen.account),
                    What::Pressed => {
                        reference.sent(seen.now, seen.account);
                        What::Pressed
                    }
                };
                assert_eq!(
                    seen.what,
                    expected,
                    "call {at} with the gaps {} to {}: {:?}",
                    run.bounds.min,
                    run.bounds.max,
                    &run.seen[..=at]
                );
            }
        }
    }
}

/// D332: two accounts' turns are never closer than the least gap, whichever
/// was given first.
#[test]
fn turns_of_two_accounts_keep_the_least_gap() {
    let mut pairs = 0_u32;
    for run in runs(0x9e37_79b9_7f4a_7c15, ANYTHING) {
        let turns: Vec<(usize, u64)> = run
            .seen
            .iter()
            .filter_map(|seen| match seen.what {
                What::Asked { turn, .. } => Some((seen.account, turn)),
                _ => None,
            })
            .collect();
        for (at, (one, first)) in turns.iter().enumerate() {
            for (other, second) in &turns[..at] {
                if one != other {
                    pairs += 1;
                    assert!(
                        keeps_the_gap(run.bounds, *first.min(second), *first.max(second)),
                        "turns at {first} and {second}, least gap {}",
                        least(run.bounds)
                    );
                }
            }
        }
    }
    assert!(pairs > 10_000);
}

/// D332: a turn given does not move while it is to come, whatever the seed;
/// a new one is now or later, at least the least gap after every turn and
/// send of the others, and no further than the greatest gap after the latest
/// of them. So an account goes at once when the others have been quiet that
/// long, and waits at most the greatest gap for each account ahead of it and
/// once more.
#[test]
fn a_new_turn_comes_after_the_others_and_then_stands() {
    let (mut stood, mut at_once, mut waited) = (0_u32, 0_u32, 0_u32);
    for run in runs(0x0123_4567_89ab_cdef, ANYTHING) {
        let far = u128::from(greatest(run.bounds));
        for (at, seen) in run.seen.iter().enumerate() {
            let What::Asked { turn, .. } = seen.what else {
                continue;
            };
            let before = &run.seen[..at];
            assert!(turn >= seen.clock);
            let own = before.iter().rev().find_map(|earlier| match earlier.what {
                What::Asked { turn, .. } if earlier.account == seen.account => Some(turn),
                _ => None,
            });
            if let Some(own) = own.filter(|own| *own >= seen.clock) {
                assert_eq!(turn, own, "a turn to come moved");
                stood += 1;
                continue;
            }
            let mut latest = None;
            let mut ahead = Vec::new();
            for earlier in before {
                let time = match earlier.what {
                    What::Asked { turn, .. } => turn,
                    What::Through | What::Pressed => earlier.clock,
                    What::Refused { .. } => continue,
                };
                if earlier.account == seen.account {
                    continue;
                }
                assert!(keeps_the_gap(run.bounds, time, turn));
                latest = latest.max(Some(time));
                if time > seen.clock && !ahead.contains(&earlier.account) {
                    ahead.push(earlier.account);
                }
            }
            if turn == seen.clock {
                at_once += 1;
                continue;
            }
            waited += 1;
            let latest = latest.expect("an account waits for another one");
            assert!(u128::from(turn) <= u128::from(latest) + far);
            let longest = far * (u128::try_from(ahead.len()).expect("a small number") + 1);
            assert!(u128::from(turn - seen.clock) <= longest);
        }
    }
    assert!(stood > 1000 && at_once > 1000 && waited > 1000);
}

/// D332: a request that took a turn keeps the least gap from every other
/// account's before it, however late the timers are, and is told to wait only
/// when another account sent less than the least gap ago.
#[test]
fn sends_that_took_a_turn_keep_the_least_gap() {
    let (mut through, mut refused) = (0_u32, 0_u32);
    for run in runs(0x5851_f42d_4c95_7f2d, ANYTHING) {
        for (at, seen) in run.seen.iter().enumerate() {
            let mut others = run.seen[..at]
                .iter()
                .filter(|earlier| earlier.is_send() && earlier.account != seen.account);
            match seen.what {
                What::Through => {
                    through += 1;
                    assert!(others.all(|earlier| keeps_the_gap(
                        run.bounds,
                        earlier.clock,
                        seen.clock
                    )));
                }
                What::Refused { until } => {
                    refused += 1;
                    assert!(until > seen.clock);
                    assert!(
                        others.any(|earlier| {
                            !keeps_the_gap(run.bounds, earlier.clock, seen.clock)
                                && earlier.clock.saturating_add(u64::from(least(run.bounds)))
                                    == until
                        }),
                        "refused until {until} for no send that asks for it"
                    );
                }
                What::Asked { .. } | What::Pressed => {}
            }
        }
    }
    assert!(through > 1000 && refused > 1000);
}

/// D332: a request told to wait may go at the time named, and no earlier,
/// when no other account sent meanwhile. Being told to wait notes nothing.
#[test]
fn a_refused_request_may_go_at_the_time_named() {
    let (mut early, mut went) = (0_u32, 0_u32);
    for run in runs(0x1405_7b7e_f767_814f, ANYTHING) {
        for (at, seen) in run.seen.iter().enumerate() {
            let What::Refused { until } = seen.what else {
                continue;
            };
            let quiet = run.seen[at + 1..]
                .iter()
                .take_while(|later| !later.is_send() || later.account == seen.account);
            for later in quiet.filter(|later| later.account == seen.account) {
                match later.what {
                    What::Through => {
                        went += 1;
                        assert!(later.clock >= until);
                    }
                    What::Refused { until: again } => {
                        early += 1;
                        assert!(later.clock < until);
                        assert_eq!(again, until);
                    }
                    What::Asked { .. } | What::Pressed => {}
                }
            }
        }
    }
    assert!(early > 100 && went > 1000);
}

/// D332: the queue says to wait on only after a stall or a key press. While
/// every timer ends on time and every request takes a turn, each goes when
/// its turn comes, also when others ask in that instant.
#[test]
fn no_request_is_refused_while_the_timers_are_on_time() {
    let mut through = 0_u32;
    for run in runs(0x6a09_e667_f3bc_c908, ON_TIME) {
        for seen in &run.seen {
            assert!(!matches!(seen.what, What::Refused { .. }), "{seen:?}");
            through += u32::from(seen.what == What::Through);
        }
    }
    assert!(through > 10_000);
}

/// D332: an account alone never waits, whatever it did before. When its clock
/// has gone back, now is the latest time the queue was given.
#[test]
fn an_account_alone_never_waits() {
    let mut numbers = Numbers(0xbb67_ae85_84ca_a73b);
    for round in 0..1100 {
        let bounds = ALL_BOUNDS[round % ALL_BOUNDS.len()];
        let start = match numbers.below(3) {
            0 => 0,
            1 => u64::MAX - numbers.below(100),
            _ => numbers.next() >> 1,
        };
        let habits = Habits {
            backwards: numbers.one_in(2),
            ..ANYTHING
        };
        let run = random_run(&mut numbers, bounds, 1, start, habits);
        for seen in &run.seen {
            match seen.what {
                What::Asked { turn, .. } => assert_eq!(turn, seen.clock),
                What::Refused { .. } => assert_eq!(seen.what, What::Through),
                What::Through | What::Pressed => {}
            }
        }
    }
}

/// Q378's bounds, in milliseconds.
const ONE_TO_FIVE_SECONDS: GapBounds = GapBounds {
    min: 1000,
    max: 5000,
};

/// A draw of the account whose gap is `gap` milliseconds.
fn draw(index: usize, gap: u32) -> Draw {
    let seed = (0..=4000)
        .find(|seed| delay_in(*seed, 1000, 5000) == gap)
        .expect("some seed gives each gap of the bounds");
    Draw {
        account: account(index),
        seed,
    }
}

const A: usize = 0;
const B: usize = 1;
const C: usize = 2;

/// B55 with numbers: a drag brings the first rows of three accounts' panels
/// into view in different frames, and the first account wants its next page
/// before the drag ends.
#[test]
fn the_accounts_of_a_drag_over_several_frames_take_turns() {
    let mut queue = TurnQueue::new(ONE_TO_FIVE_SECONDS);
    // The first frame: A alone, at once.
    assert_eq!(queue.ask(100_000, draw(A, 5000)), 0);
    assert_eq!(queue.due(100_000, account(A)), 0);
    // The next frame: B two seconds after A's turn.
    assert_eq!(queue.ask(100_016, draw(B, 2000)), 1984);
    // The one after: C a second and a half after B's turn, at 103.5 s.
    assert_eq!(queue.ask(100_032, draw(C, 1500)), 3468);
    // A's answer is in, and it wants more: after C's turn, at 104.5 s.
    assert_eq!(queue.ask(100_048, draw(A, 1000)), 4452);
    // B's panel asks in every frame: its turn stands, whatever the seed.
    assert_eq!(queue.ask(100_048, draw(B, 5000)), 1952);
    assert_eq!(queue.ask(100_064, draw(B, 1000)), 1936);
    // Every timer ends on time, and every request goes.
    assert_eq!(queue.due(102_000, account(B)), 0);
    assert_eq!(queue.due(103_500, account(C)), 0);
    assert_eq!(queue.due(104_500, account(A)), 0);
    // A second drag, a unit before C's gap of five seconds is over. A comes
    // after C.
    assert_eq!(queue.ask(109_499, draw(C, 5000)), 1);
    assert_eq!(queue.ask(109_500, draw(A, 5000)), 5000);
    // A third, just when B's gap after A's turn is over: at once.
    assert_eq!(queue.ask(119_500, draw(B, 5000)), 0);
}

/// D332: a stall ends three timers together. One request goes; the others
/// wait out the least gap and ask for new turns by the clock as it stands.
#[test]
fn after_a_stall_the_refused_accounts_take_new_turns() {
    let mut queue = TurnQueue::new(ONE_TO_FIVE_SECONDS);
    assert_eq!(queue.ask(0, draw(A, 1000)), 0);
    assert_eq!(queue.due(0, account(A)), 0);
    assert_eq!(queue.ask(0, draw(B, 2000)), 2000);
    assert_eq!(queue.ask(0, draw(C, 1500)), 3500);
    assert_eq!(queue.ask(1, draw(A, 1000)), 4499);
    // The stall ends at 10 s, C's timer first.
    assert_eq!(queue.due(10_000, account(C)), 0);
    assert_eq!(queue.due(10_000, account(B)), 1000);
    assert_eq!(queue.due(10_300, account(A)), 700);
    // Being told to wait noted nothing: B's wait is as long as before.
    assert_eq!(queue.due(10_400, account(B)), 600);
    // At 11 s both ask again. B is 2.5 s after C's send, A after B's turn.
    assert_eq!(queue.ask(11_000, draw(B, 2500)), 1500);
    assert_eq!(queue.ask(11_000, draw(A, 3000)), 4500);
    assert_eq!(queue.due(12_500, account(B)), 0);
    assert_eq!(queue.due(15_500, account(A)), 0);
    // A request let go late counts from when it went, not from its turn.
    assert_eq!(queue.ask(15_500, draw(C, 1000)), 1000);
    assert_eq!(queue.due(18_000, account(C)), 0);
    assert_eq!(queue.ask(18_000, draw(B, 2000)), 2000);
    assert_eq!(queue.due(18_999, account(B)), 1);
    assert_eq!(queue.due(19_000, account(B)), 0);
}

/// D332: a request a key press makes goes at once, and the others keep their
/// distance from it, at their turn and in their next asking.
#[test]
fn a_key_press_holds_back_a_waiting_turn() {
    let mut queue = TurnQueue::new(ONE_TO_FIVE_SECONDS);
    assert_eq!(queue.ask(0, draw(A, 1000)), 0);
    assert_eq!(queue.due(0, account(A)), 0);
    assert_eq!(queue.ask(0, draw(B, 3000)), 3000);
    // A key press in A, half a second before B's turn.
    queue.sent(2500, account(A));
    // B's turn stands, but may not go before 3.5 s.
    assert_eq!(queue.ask(2500, draw(B, 5000)), 500);
    assert_eq!(queue.due(3000, account(B)), 500);
    assert_eq!(queue.ask(3500, draw(B, 1200)), 200);
    assert_eq!(queue.due(3700, account(B)), 0);
    // A key press far enough from a turn holds nothing back.
    assert_eq!(queue.ask(3700, draw(A, 4000)), 4000);
    queue.sent(6700, account(B));
    assert_eq!(queue.due(7700, account(A)), 0);
    // An account's own key press moves neither its turn nor the others'.
    assert_eq!(queue.ask(7700, draw(B, 2000)), 2000);
    queue.sent(8000, account(B));
    assert_eq!(queue.ask(8000, draw(B, 5000)), 1700);
    assert_eq!(queue.ask(8000, draw(C, 1000)), 2700);
    assert_eq!(queue.due(9700, account(B)), 0);
    assert_eq!(queue.due(10_700, account(C)), 0);
    // A key press alone keeps the next asking away.
    queue.sent(50_000, account(A));
    assert_eq!(queue.ask(50_000, draw(B, 2000)), 2000);
    // In the instant of its own key press an account has no turn for it.
    queue.sent(90_000, account(A));
    queue.sent(90_000, account(C));
    assert_eq!(queue.ask(90_000, draw(C, 1500)), 1500);
}

/// An earlier `now` counts as the latest one, and the wait is counted from
/// the `now` given.
#[test]
fn a_clock_that_goes_back_brings_no_two_requests_together() {
    let mut queue = TurnQueue::new(ONE_TO_FIVE_SECONDS);
    assert_eq!(queue.ask(10_000, draw(A, 1000)), 0);
    assert_eq!(queue.due(10_000, account(A)), 0);
    // B's turn is at 12 s, eight seconds from the 4 s given.
    assert_eq!(queue.ask(4000, draw(B, 2000)), 8000);
    // A send at 4 s would have been far from A's; it counts as at 10 s.
    assert_eq!(queue.due(4000, account(C)), 7000);
    // A's turn at 10 s is still to come: it is not past at the latest time.
    assert_eq!(queue.ask(9000, draw(A, 5000)), 1000);
    // A key press at 3 s counts as at 10 s.
    queue.sent(3000, account(C));
    assert_eq!(queue.due(10_500, account(B)), 500);
    // Being told to wait moved the latest time, to 10.5 s.
    queue.sent(0, account(A));
    assert_eq!(queue.due(11_000, account(B)), 500);
}

/// A time past the end of the clock is its end, where nothing waits.
#[test]
fn at_the_end_of_the_clock_every_request_goes() {
    let end = u64::MAX;
    let mut queue = TurnQueue::new(ONE_TO_FIVE_SECONDS);
    assert_eq!(queue.ask(end - 500, draw(A, 1000)), 0);
    assert_eq!(queue.due(end - 500, account(A)), 0);
    assert_eq!(queue.ask(end - 500, draw(B, 2000)), 500);
    assert_eq!(queue.ask(end - 400, draw(C, 5000)), 400);
    assert_eq!(queue.due(end - 1, account(B)), 1);
    assert_eq!(queue.due(end, account(B)), 0);
    assert_eq!(queue.due(end, account(C)), 0);
    assert_eq!(queue.ask(end, draw(A, 5000)), 0);
    assert_eq!(queue.due(end, account(A)), 0);
}

/// What a waiting account of the small shell does next.
#[derive(Clone, Copy)]
enum Next {
    Ask,
    Due,
}

/// How the small shell's time goes.
#[derive(Clone, Copy)]
struct Weather {
    /// Timers end late, and the shell stalls now and then.
    late: bool,
    /// How many key presses there are.
    presses: u32,
}

/// Accounts that each load `pages` pages the way the shell does: ask, wait,
/// `due`, load, ask for the next; when told to wait, wait and ask again.
/// Returns the pages each account got and what was seen of the queue.
fn load_pages(
    numbers: &mut Numbers,
    bounds: GapBounds,
    accounts: usize,
    pages: u32,
    weather: Weather,
) -> (Vec<u32>, Watched) {
    let mut watched = Watched::new(bounds);
    let width = u64::from(greatest(bounds));
    let mut loaded = vec![0; accounts];
    let mut presses = weather.presses;
    let mut time = 1_000_000;
    // Every account wants its first page within a few units.
    let mut waiting: Vec<(u64, usize, Next)> = (0..accounts)
        .map(|index| (time + numbers.below(4), index, Next::Ask))
        .collect();
    // Enough for every page to be refused many times over.
    for _ in 0..accounts * 2000 {
        // The first timer to end, any one of those that end together.
        let Some(first) = waiting.iter().map(|wait| wait.0.max(time)).min() else {
            break;
        };
        let ended: Vec<usize> = (0..waiting.len())
            .filter(|at| waiting[*at].0 <= first)
            .collect();
        let (_, index, next) = waiting.swap_remove(ended[numbers.index(ended.len())]);
        time = first;
        if weather.late && numbers.one_in(12) {
            time += numbers.below(12 * width);
        }
        let late = if weather.late && numbers.one_in(2) {
            numbers.below(width + 2)
        } else {
            0
        };
        if presses > 0 && numbers.one_in(6) {
            presses -= 1;
            watched.press(time, numbers.index(accounts));
        }
        match next {
            Next::Ask => {
                let turn = watched.ask(time, index, numbers.seed());
                waiting.push((turn + late, index, Next::Due));
            }
            Next::Due => {
                if let Some(until) = watched.due(time, index) {
                    waiting.push((until + late, index, Next::Ask));
                } else {
                    loaded[index] += 1;
                    if loaded[index] < pages {
                        let answered = time + numbers.below(2 * width);
                        waiting.push((answered, index, Next::Ask));
                    }
                }
            }
        }
    }
    (loaded, watched)
}

/// The queue as the shell uses it: every account gets all its pages, with
/// the requests of two accounts apart, on time, late, and beside key presses.
#[test]
fn accounts_that_load_page_after_page_all_get_their_pages() {
    let mut numbers = Numbers(0x3c6e_f372_fe94_f82b);
    let mut refused_when_late = 0_usize;
    for round in 0..330 {
        let bounds = ALL_BOUNDS[round % ALL_BOUNDS.len()];
        let accounts = 1 + numbers.index(5);
        let weather = Weather {
            late: numbers.below(3) > 0,
            presses: if numbers.one_in(2) { 10 } else { 0 },
        };
        let (loaded, watched) = load_pages(&mut numbers, bounds, accounts, 15, weather);
        assert_eq!(loaded, vec![15; accounts]);
        let sends: Vec<&Seen> = watched.seen.iter().filter(|seen| seen.is_send()).collect();
        for (at, seen) in sends.iter().enumerate() {
            if seen.what == What::Through {
                assert!(
                    sends[..at]
                        .iter()
                        .filter(|earlier| earlier.account != seen.account)
                        .all(|earlier| keeps_the_gap(bounds, earlier.clock, seen.clock))
                );
            }
        }
        let refused = watched
            .seen
            .iter()
            .filter(|seen| matches!(seen.what, What::Refused { .. }))
            .count();
        if weather.late {
            refused_when_late += refused;
        } else if weather.presses == 0 {
            assert_eq!(refused, 0);
        }
    }
    assert!(refused_when_late > 100);
}
