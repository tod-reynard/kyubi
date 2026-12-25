// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The lock: whether kyubi locks itself, for each thing that can lock it, and
//! how long the shell waits before it asks again about a time without input
//! (D636).
//!
//! Component 136 of [verification.md](../../../docs/verification.md), "The
//! lock", properties LK-1 to LK-6. The shell asks [`lock_answer`] when the user
//! asks for the lock, when the system says that it locked its own screen or is
//! about to sleep, and when the time of [`idle_wait_ms`] is over; it asks
//! [`idle_wait_ms`] at a start, whenever a setting changed, and whenever that
//! time is over and nothing locked. Time comes as a number of milliseconds: the
//! core reads no clock.
use crate::storage::SecretStore;
use vstd::prelude::*;

verus! {

/// LK-3. The milliseconds without input after which kyubi locks; 0 where it
/// never does.
pub closed spec fn spec_idle_limit_ms(settings: LockSettings) -> int {
    settings.idle_minutes * 60_000
}

/// LK-1 to LK-4. What a cause leads to: nothing locks without a passphrase, and
/// only the user who asked is told so; with one, the user's asking always
/// locks, and everything else by its own setting.
pub closed spec fn spec_lock_answer(
    store: SecretStore,
    settings: LockSettings,
    cause: LockCause,
) -> LockAnswer {
    let locks = match cause {
        LockCause::Asked => true,
        LockCause::Idle { for_ms } => settings.idle_minutes != 0 && for_ms >= spec_idle_limit_ms(
            settings,
        ),
        LockCause::ScreenLocked => settings.on_screen_lock,
        LockCause::Sleeping => settings.on_sleep,
    };
    if store is Passphrase {
        if locks {
            LockAnswer::Lock
        } else {
            LockAnswer::Stay
        }
    } else if cause is Asked {
        LockAnswer::NoPassphrase
    } else {
        LockAnswer::Stay
    }
}

/// LK-5. How many milliseconds are left until a time without input locks, where
/// it has lasted `for_ms` already; `None` where it never does.
pub closed spec fn spec_idle_wait_ms(
    store: SecretStore,
    settings: LockSettings,
    for_ms: u64,
) -> Option<u64> {
    if !(store is Passphrase) || settings.idle_minutes == 0 {
        None
    } else if for_ms >= spec_idle_limit_ms(settings) {
        Some(0)
    } else {
        Some((spec_idle_limit_ms(settings) - for_ms) as u64)
    }
}

/// The resolved settings of the lock.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct LockSettings {
    /// `privacy.at_rest.auto_lock_minutes`: the minutes without a key, click or
    /// pointer movement in a window of kyubi's; 0 for never.
    pub idle_minutes: u32,
    /// `privacy.at_rest.lock_on_screen_lock`.
    pub on_screen_lock: bool,
    /// `privacy.at_rest.lock_on_sleep`.
    pub on_sleep: bool,
}

/// What may lock kyubi.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LockCause {
    /// The user asked for it (`app::Lock`).
    Asked,
    /// Nobody touched a window of kyubi's.
    Idle {
        /// For how many milliseconds.
        for_ms: u64,
    },
    /// The system locked its screen.
    ScreenLocked,
    /// The machine is about to sleep.
    Sleeping,
}

/// What the shell does about it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LockAnswer {
    /// Close the windows, end the accounts and start again at the passphrase
    /// window.
    Lock,
    /// Lock nothing; say that a lock needs a passphrase, and offer to set one.
    NoPassphrase,
    /// Do and say nothing.
    Stay,
}

/// The milliseconds without input after which kyubi locks. The greatest number
/// of minutes there is gives fewer than 2^48.
fn idle_limit_ms(settings: LockSettings) -> (r: u64)
    ensures
        r == spec_idle_limit_ms(settings),
{
    u64::from(settings.idle_minutes) * 60_000
}

/// Decides whether kyubi locks. `store` is the store
/// [`crate::storage::choose_secret_store`] chose for this run, `settings` the
/// settings in force and `cause` what happened.
///
/// LK-1: only an installation whose keys a passphrase opens ever locks. LK-2:
/// the user's asking always locks it, and is answered `NoPassphrase` in any
/// other; nothing else ever is. LK-3: a time without input locks exactly when
/// the setting is not 0 and that many minutes are over. LK-4: the system's own
/// lock and its sleep each lock exactly by their own setting. LK-6: no
/// precondition, never panics.
pub fn lock_answer(store: SecretStore, settings: LockSettings, cause: LockCause) -> (r: LockAnswer)
    ensures
        r == spec_lock_answer(store, settings, cause),
        // LK-1. Without a passphrase nothing locks.
        store == SecretStore::OsKeyring || store == SecretStore::FixtureFile ==> r
            != LockAnswer::Lock,
        // LK-2. The user asked.
        r == LockAnswer::NoPassphrase <==> store != SecretStore::Passphrase && cause
            == LockCause::Asked,
        store == SecretStore::Passphrase && cause == LockCause::Asked ==> r == LockAnswer::Lock,
        // LK-3, LK-4. Everything else, with a passphrase.
        store == SecretStore::Passphrase ==> match cause {
            LockCause::Asked => true,
            LockCause::Idle { for_ms } => r == LockAnswer::Lock <==> settings.idle_minutes > 0
                && for_ms >= settings.idle_minutes * 60 * 1000,
            LockCause::ScreenLocked => r == LockAnswer::Lock <==> settings.on_screen_lock,
            LockCause::Sleeping => r == LockAnswer::Lock <==> settings.on_sleep,
        },
{
    let asked = matches!(cause, LockCause::Asked);
    if !matches!(store, SecretStore::Passphrase) {
        return if asked {
            LockAnswer::NoPassphrase
        } else {
            LockAnswer::Stay
        };
    }
    let locks = match cause {
        LockCause::Asked => true,
        LockCause::Idle { for_ms } => settings.idle_minutes != 0 && for_ms >= idle_limit_ms(
            settings,
        ),
        LockCause::ScreenLocked => settings.on_screen_lock,
        LockCause::Sleeping => settings.on_sleep,
    };
    if locks {
        LockAnswer::Lock
    } else {
        LockAnswer::Stay
    }
}

/// How many milliseconds the shell waits before it asks [`lock_answer`] about a
/// time without input that has lasted `for_ms` already. If somebody touches a
/// window meanwhile, the shell asks this again when the wait is over, with the
/// time since then.
///
/// LK-5: `None` exactly where such a time never locks; else the time that is
/// left, so that the lock comes at the end of the wait and not before, and 0
/// exactly when [`lock_answer`] locks now. LK-6: no precondition, never panics.
pub fn idle_wait_ms(store: SecretStore, settings: LockSettings, for_ms: u64) -> (r: Option<u64>)
    ensures
        r == spec_idle_wait_ms(store, settings, for_ms),
        // LK-5. Over the arguments.
        r is None <==> store != SecretStore::Passphrase || settings.idle_minutes == 0,
        r is Some && r->0 > 0 ==> for_ms + r->0 == settings.idle_minutes * 60 * 1000,
        r == Some(0u64) <==> spec_lock_answer(store, settings, LockCause::Idle { for_ms })
            == LockAnswer::Lock,
{
    if !matches!(store, SecretStore::Passphrase) || settings.idle_minutes == 0 {
        None
    } else {
        Some(idle_limit_ms(settings).saturating_sub(for_ms))
    }
}

/// LK-1 to LK-4. Answers in values: under the settings D636 has kyubi begin
/// with, where only sleep locks; with 15 minutes and the system's lock turned
/// on; at the greatest number of minutes; and in an installation without a
/// passphrase, with everything turned on.
pub proof fn lemma_lk3_answers_in_values()
    ensures
        ({
            let begins = LockSettings { idle_minutes: 0, on_screen_lock: false, on_sleep: true };
            let with = |cause: LockCause| spec_lock_answer(SecretStore::Passphrase, begins, cause);
            &&& with(LockCause::Asked) == LockAnswer::Lock
            &&& with(LockCause::Idle { for_ms: 0 }) == LockAnswer::Stay
            &&& with(LockCause::Idle { for_ms: u64::MAX }) == LockAnswer::Stay
            &&& with(LockCause::ScreenLocked) == LockAnswer::Stay
            &&& with(LockCause::Sleeping) == LockAnswer::Lock
        }),
        ({
            let chosen = LockSettings { idle_minutes: 15, on_screen_lock: true, on_sleep: false };
            let with = |cause: LockCause| spec_lock_answer(SecretStore::Passphrase, chosen, cause);
            &&& with(LockCause::Asked) == LockAnswer::Lock
            &&& with(LockCause::Idle { for_ms: 899_999 }) == LockAnswer::Stay
            &&& with(LockCause::Idle { for_ms: 900_000 }) == LockAnswer::Lock
            &&& with(LockCause::ScreenLocked) == LockAnswer::Lock
            &&& with(LockCause::Sleeping) == LockAnswer::Stay
        }),
        ({
            let long = LockSettings {
                idle_minutes: u32::MAX,
                on_screen_lock: false,
                on_sleep: false,
            };
            let after = |for_ms: u64|
                spec_lock_answer(SecretStore::Passphrase, long, LockCause::Idle { for_ms });
            &&& after(257_698_037_699_999) == LockAnswer::Stay
            &&& after(257_698_037_700_000) == LockAnswer::Lock
        }),
        forall|store: SecretStore, cause: LockCause|
            #![trigger spec_lock_answer(store, LockSettings { idle_minutes: 1, on_screen_lock: true, on_sleep: true }, cause)]
            store != SecretStore::Passphrase ==> spec_lock_answer(
                store,
                LockSettings { idle_minutes: 1, on_screen_lock: true, on_sleep: true },
                cause,
            ) == if cause == LockCause::Asked {
                LockAnswer::NoPassphrase
            } else {
                LockAnswer::Stay
            },
{
}

/// LK-4. Each cause has its own setting: the answer to one does not change with
/// the settings of the others, and the user's asking with none.
pub proof fn lemma_lk4_each_cause_reads_its_own_setting(
    store: SecretStore,
    settings: LockSettings,
    other: LockSettings,
    for_ms: u64,
)
    ensures
        spec_lock_answer(store, settings, LockCause::Asked) == spec_lock_answer(
            store,
            other,
            LockCause::Asked,
        ),
        settings.idle_minutes == other.idle_minutes ==> spec_lock_answer(
            store,
            settings,
            LockCause::Idle { for_ms },
        ) == spec_lock_answer(store, other, LockCause::Idle { for_ms }),
        settings.on_screen_lock == other.on_screen_lock ==> spec_lock_answer(
            store,
            settings,
            LockCause::ScreenLocked,
        ) == spec_lock_answer(store, other, LockCause::ScreenLocked),
        settings.on_sleep == other.on_sleep ==> spec_lock_answer(
            store,
            settings,
            LockCause::Sleeping,
        ) == spec_lock_answer(store, other, LockCause::Sleeping),
{
}

/// LK-5. A timer set for the wait comes at the right time: for every later
/// moment of the same time without input, kyubi locks exactly when the wait is
/// over; and where there is no wait it never does. Below, 15 minutes in values.
pub proof fn lemma_lk5_the_wait_ends_when_it_locks(
    store: SecretStore,
    settings: LockSettings,
    for_ms: u64,
    later: u64,
)
    requires
        for_ms <= later,
    ensures
        ({
            let locks = spec_lock_answer(store, settings, LockCause::Idle { for_ms: later })
                == LockAnswer::Lock;
            match spec_idle_wait_ms(store, settings, for_ms) {
                Some(wait) => locks <==> later >= for_ms + wait,
                None => !locks,
            }
        }),
        ({
            let quarter = LockSettings { idle_minutes: 15, on_screen_lock: false, on_sleep: false };
            let wait = |for_ms: u64| spec_idle_wait_ms(SecretStore::Passphrase, quarter, for_ms);
            &&& wait(0) == Some(900_000u64)
            &&& wait(899_999) == Some(1u64)
            &&& wait(900_000) == Some(0u64)
            &&& wait(u64::MAX) == Some(0u64)
        }),
{
}

} // verus!
