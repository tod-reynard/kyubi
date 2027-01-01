// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What locks kyubi, and when (D636; LK-1 to LK-6): the user's asking always,
//! and by a setting each a time without input, the system's own lock and its
//! sleep; and nothing at all where no passphrase opens the keys.

use kyubi_core::lock::{LockAnswer, LockCause, LockSettings, idle_wait_ms, lock_answer};
use kyubi_core::storage::SecretStore;

use super::{BOTH, Draw, every};

const MINUTE: u64 = 60_000;

fn stores() -> Vec<SecretStore> {
    every(SecretStore::FixtureFile, |store| match store {
        SecretStore::FixtureFile => Some(SecretStore::OsKeyring),
        SecretStore::OsKeyring => Some(SecretStore::Passphrase),
        SecretStore::Passphrase => None,
    })
}

/// Every cause, with each of `times` for the time without input.
fn causes(times: &[u64]) -> Vec<LockCause> {
    let kinds = every(LockCause::Asked, |cause| match cause {
        LockCause::Asked => Some(LockCause::Idle { for_ms: 0 }),
        LockCause::Idle { .. } => Some(LockCause::ScreenLocked),
        LockCause::ScreenLocked => Some(LockCause::Sleeping),
        LockCause::Sleeping => None,
    });
    let mut causes = Vec::new();
    for kind in kinds {
        if matches!(kind, LockCause::Idle { .. }) {
            causes.extend(
                times
                    .iter()
                    .map(|for_ms| LockCause::Idle { for_ms: *for_ms }),
            );
        } else {
            causes.push(kind);
        }
    }
    causes
}

const MINUTES: [u32; 5] = [0, 1, 2, 15, u32::MAX];

/// Times on either side of each number of minutes, and both ends.
fn times() -> Vec<u64> {
    let mut times = vec![0, 1, u64::MAX - 1, u64::MAX];
    for minutes in MINUTES {
        let at = u64::from(minutes) * MINUTE;
        times.extend([at.saturating_sub(1), at, at + 1]);
    }
    times.sort_unstable();
    times.dedup();
    times
}

fn all_settings() -> Vec<LockSettings> {
    let mut all = Vec::new();
    for idle_minutes in MINUTES {
        for on_screen_lock in BOTH {
            for on_sleep in BOTH {
                all.push(LockSettings {
                    idle_minutes,
                    on_screen_lock,
                    on_sleep,
                });
            }
        }
    }
    all
}

/// D636, "What locks", for an installation whose keys a passphrase opens.
fn locks(settings: LockSettings, cause: LockCause) -> bool {
    match cause {
        LockCause::Asked => true,
        LockCause::Idle { for_ms } => {
            settings.idle_minutes > 0
                && u128::from(for_ms) >= u128::from(settings.idle_minutes) * 60_000
        }
        LockCause::ScreenLocked => settings.on_screen_lock,
        LockCause::Sleeping => settings.on_sleep,
    }
}

#[test]
fn lk1_to_lk4_every_cause_under_every_setting() {
    for store in stores() {
        for settings in all_settings() {
            for cause in causes(&times()) {
                let passphrase = store == SecretStore::Passphrase;
                let expected = if passphrase && locks(settings, cause) {
                    LockAnswer::Lock
                } else if !passphrase && matches!(cause, LockCause::Asked) {
                    LockAnswer::NoPassphrase
                } else {
                    LockAnswer::Stay
                };
                assert_eq!(
                    lock_answer(store, settings, cause),
                    expected,
                    "{store:?}, {settings:?}, {cause:?}"
                );
            }
        }
    }
}

#[test]
fn lk5_the_wait_is_what_is_left_of_the_minutes() {
    for store in stores() {
        for settings in all_settings() {
            for for_ms in times() {
                let case = format!("{store:?}, {settings:?}, {for_ms} ms");
                let ever = store == SecretStore::Passphrase && settings.idle_minutes > 0;
                let whole = u64::from(settings.idle_minutes) * MINUTE;
                let expected = ever.then(|| whole.saturating_sub(for_ms));
                let wait = idle_wait_ms(store, settings, for_ms);
                assert_eq!(wait, expected, "{case}");
                let now = lock_answer(store, settings, LockCause::Idle { for_ms });
                assert_eq!(wait == Some(0), now == LockAnswer::Lock, "{case}");
            }
        }
    }
}

/// What happens in a run, at a time since its start.
#[derive(Clone, Copy, Debug)]
enum Event {
    /// A key, a click or a pointer movement.
    Input,
    /// `privacy.at_rest.auto_lock_minutes` gets another value.
    Minutes(u32),
}

/// The lock's time by the shell's one timer: it asks at the start, when the
/// setting changed and when the timer ends, and never at an input.
fn locked_at_by_the_timer(store: SecretStore, first: u32, events: &[(u64, Event)]) -> Option<u64> {
    let mut settings = LockSettings {
        idle_minutes: first,
        on_screen_lock: false,
        on_sleep: false,
    };
    let mut events = events.iter().peekable();
    let (mut now, mut input) = (0, 0);
    loop {
        // Ask, and set the timer.
        let for_ms = now - input;
        let ends = match idle_wait_ms(store, settings, for_ms) {
            Some(0) => {
                let answer = lock_answer(store, settings, LockCause::Idle { for_ms });
                assert_eq!(answer, LockAnswer::Lock, "a wait that is over locks");
                return Some(now);
            }
            Some(wait) => Some(now + wait),
            None => None,
        };
        // Whatever comes until it ends.
        loop {
            let Some((at, event)) = events.next_if(|(at, _)| ends.is_none_or(|end| *at <= end))
            else {
                // `None` where no timer runs and nothing more happens.
                now = ends?;
                break;
            };
            match event {
                Event::Input => input = *at,
                Event::Minutes(minutes) => {
                    settings.idle_minutes = *minutes;
                    now = *at;
                    break;
                }
            }
        }
    }
}

/// The first moment at which nobody was there for as many minutes as the
/// setting then says. It can come only with a change of the setting or some
/// whole minutes after an input, so those moments are looked at one by one.
fn first_moment_alone(first: u32, events: &[(u64, Event)]) -> Option<u64> {
    let mut inputs = vec![0];
    let mut minutes = vec![(0, first)];
    for (at, event) in events {
        match event {
            Event::Input => inputs.push(*at),
            Event::Minutes(to) => minutes.push((*at, *to)),
        }
    }
    let mut moments: Vec<u64> = minutes.iter().map(|(at, _)| *at).collect();
    for input in &inputs {
        moments.extend(minutes.iter().map(|(_, m)| input + u64::from(*m) * MINUTE));
    }
    moments.sort_unstable();
    moments.into_iter().find(|now| {
        let input = inputs.iter().rfind(|at| *at <= now).expect("the start");
        let (_, setting) = minutes.iter().rfind(|(at, _)| at <= now).expect("one");
        *setting > 0 && now - input >= u64::from(*setting) * MINUTE
    })
}

/// The lock comes at the first moment that nobody was there for long enough,
/// not before and not after, however the inputs fall; and never without a
/// passphrase.
#[test]
fn lk5_the_lock_comes_at_the_first_moment_alone() {
    let mut draw = Draw(136);
    let (mut among, mut after, mut never) = (0, 0, 0);
    for _ in 0..20_000 {
        let first = draw.of(&[0, 1, 1, 2, 5, 15]);
        let mut at = 0;
        let mut events = Vec::new();
        for _ in 0..draw.below(30) {
            // Now and then on the very millisecond of the lock, or beside it.
            // No two events share one.
            at += match draw.below(8) {
                0 => draw.of(&[MINUTE - 1, MINUTE, MINUTE + 1, 2 * MINUTE]),
                1 => 1 + draw.below(3 * MINUTE),
                _ => 1 + draw.below(MINUTE),
            };
            let event = if draw.one_in(10) {
                Event::Minutes(draw.of(&[0, 1, 2, 5, 15]))
            } else {
                Event::Input
            };
            events.push((at, event));
        }
        let expected = first_moment_alone(first, &events);
        for store in stores() {
            assert_eq!(
                locked_at_by_the_timer(store, first, &events),
                expected.filter(|_| store == SecretStore::Passphrase),
                "{store:?}, {first} minutes at first, {events:?}"
            );
        }
        match expected {
            None => never += 1,
            Some(moment) if moment < at => among += 1,
            Some(_) => after += 1,
        }
    }
    assert!(
        among > 1_000 && after > 1_000 && never > 100,
        "{among} among the events, {after} after them, {never} never"
    );
}
