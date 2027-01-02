// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Independent property test of `kyubi_core::reruns` (component 211,
//! RU-1 to RU-6; D77, D1274), kept here because the verified core holds
//! no tests.
//!
//! Written from D1274, the prose of section 211 of verification.md and the
//! public signatures and doc comments, by a session that wrote neither the
//! spec nor the proof. Tested here, verified in `kyubi-core`.

use kyubi_core::reruns::{Act, Reruns, Told, step};
use proptest::prelude::*;

/// What a shell keeps besides the state. `clock` counts changes and wishes.
#[derive(Default)]
struct Shell {
    state: Option<Reruns>,
    running: bool,
    timer: bool,
    closed: bool,
    clock: u64,
    /// The clock when the run on its way started.
    started_at: u64,
    /// The clock when the last finished run started.
    finished_read: Option<u64>,
    /// Somebody asked during the run on its way.
    waited: bool,
    /// Something changed during the run on its way.
    changed_in_run: bool,
}

impl Shell {
    /// Whether the shell could tell this now.
    fn can_tell(&self, told: Told) -> bool {
        match told {
            Told::Changed | Told::Closed => !self.closed,
            Told::Ended => self.running,
            // A pause that was given up may still report its end.
            Told::Asked | Told::PauseEnded => true,
        }
    }

    /// Tells one thing, does what is answered and checks the answer.
    fn tell(
        &mut self,
        f: &impl Fn(Reruns, Told) -> (Reruns, Act),
        told: Told,
    ) -> Result<(), String> {
        let (ran, timed) = (self.running, self.timer);
        match told {
            Told::Changed => {
                self.clock += 1;
                self.changed_in_run |= ran;
            }
            Told::Asked => {
                self.clock += 1;
                self.closed = false;
                self.waited |= ran;
            }
            Told::PauseEnded => self.timer = false,
            Told::Ended => {
                self.running = false;
                self.finished_read = Some(self.started_at);
            }
            Told::Closed => {
                self.closed = true;
                self.timer = false;
                self.waited = false;
                self.changed_in_run = false;
            }
        }
        let (state, act) = f(self.state.unwrap_or(Reruns::Idle), told);
        self.state = Some(state);

        let expected = match told {
            // RU-3: never a run; a pause only where nothing runs or waits.
            Told::Changed if !ran && !timed => Act::Pause,
            // RU-4: at once where nothing runs.
            Told::Asked if !ran => Act::Run,
            // RU-2: the owed run. A given up pause starts nothing.
            Told::PauseEnded if timed => Act::Run,
            // RU-4: who waits goes first, without a pause.
            Told::Ended if self.waited => Act::Run,
            // RU-3: a change during the run leads to a pause.
            Told::Ended if self.changed_in_run => Act::Pause,
            _ => Act::Nothing,
        };
        // RU-1: checked apart, for a clear message.
        if act == Act::Run && self.running {
            return Err(format!("two runs at once after {}", name(told)));
        }
        match act {
            Act::Run => {
                self.running = true;
                self.timer = false;
                self.started_at = self.clock;
                self.waited = false;
                self.changed_in_run = false;
            }
            Act::Pause => self.timer = true,
            Act::Nothing => {}
        }
        if told == Told::Ended && act == Act::Pause {
            self.changed_in_run = false;
        }
        if act != expected {
            return Err(format!("wrong answer to {}", name(told)));
        }
        if state.runs() != self.running {
            return Err(format!("runs() is wrong after {}", name(told)));
        }
        Ok(())
    }
}

fn name(told: Told) -> &'static str {
    match told {
        Told::Changed => "changed",
        Told::Asked => "asked",
        Told::PauseEnded => "pause ended",
        Told::Ended => "run ended",
        Told::Closed => "closed",
    }
}

/// Runs a history, lets everything end and checks what is left.
fn check(f: impl Fn(Reruns, Told) -> (Reruns, Act), history: &[Told]) -> Result<(), String> {
    let mut shell = Shell::default();
    let mut last_wanted = None;
    for &told in history {
        if !shell.can_tell(told) {
            continue;
        }
        shell.tell(&f, told)?;
        match told {
            Told::Changed | Told::Asked => last_wanted = Some(shell.clock),
            Told::Closed => last_wanted = None,
            Told::PauseEnded | Told::Ended => {}
        }
    }
    // At most a run, a pause and one more run are left.
    for _ in 0..4 {
        if shell.running {
            shell.tell(&f, Told::Ended)?;
        } else if shell.timer {
            shell.tell(&f, Told::PauseEnded)?;
        }
    }
    if shell.running || shell.timer {
        return Err("it does not come to rest".into());
    }
    // RU-2: a finished run started after the last change or wish.
    if last_wanted.is_some_and(|wanted| shell.finished_read.is_none_or(|read| read < wanted)) {
        return Err("a change or a wish was lost".into());
    }
    // RU-5: ends that come now start nothing.
    for told in [Told::PauseEnded, Told::Ended] {
        let (state, act) = f(shell.state.unwrap_or(Reruns::Idle), told);
        if act != Act::Nothing || state.runs() {
            return Err("something starts by itself".into());
        }
    }
    Ok(())
}

/// The methods, called the way a shell calls them.
fn methods(s: Reruns, told: Told) -> (Reruns, Act) {
    match told {
        Told::Changed => s.changed(),
        Told::Asked => s.asked(),
        Told::PauseEnded => s.pause_ended(),
        Told::Ended => s.ended(),
        Told::Closed => (s.closed(), Act::Nothing),
    }
}

fn told() -> impl Strategy<Value = Told> {
    prop_oneof![
        4 => Just(Told::Changed),
        2 => Just(Told::Asked),
        3 => Just(Told::PauseEnded),
        3 => Just(Told::Ended),
        1 => Just(Told::Closed),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(4096))]

    #[test]
    fn every_history_holds(history in prop::collection::vec(told(), 0..60)) {
        prop_assert_eq!(check(methods, &history), Ok(()));
        prop_assert_eq!(check(step, &history), Ok(()));
    }
}

#[test]
fn a_second_run_is_caught() {
    let wrong = |s: Reruns, told: Told| match told {
        Told::Asked if s.runs() => (s, Act::Run),
        _ => methods(s, told),
    };
    assert_eq!(
        check(wrong, &[Told::Asked, Told::Asked]),
        Err("two runs at once after asked".into())
    );
}

#[test]
fn a_lost_change_is_caught() {
    let wrong = |s: Reruns, told: Told| match told {
        Told::Changed if s.runs() => (s, Act::Nothing),
        _ => methods(s, told),
    };
    assert_eq!(
        check(wrong, &[Told::Asked, Told::Changed]),
        Err("wrong answer to run ended".into())
    );
}
