// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Locking kyubi, and moving its keys behind a passphrase or back
//! ([D634, D636](../../docs/architecture.md#decision-records);
//! [ui-and-keyboard.md](../../docs/ui-and-keyboard.md#locking)).
//!
//! Each of them ends the process and starts another, which asks for the
//! passphrase before any account runs (`crate::unlock`). The stage closes
//! itself as at any quit; the binary starts the other process, which waits
//! until this one is gone. Whether kyubi locks, and how long nobody has to
//! touch it, is the core's answer (`kyubi_core::lock`, LK), and so is whether
//! the keys may move (`key_move_admitted`, ST-29).

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant, SystemTime};

use gpui::{App, Context, Global, Task, Window};
use kyubi_core::lock::{LockAnswer, LockCause, LockSettings, idle_wait_ms, lock_answer};
use kyubi_core::settings::DEFAULT_PROFILE;
use kyubi_core::storage::{Held, KeyMove, KeyMoveRefusal, SecretStore, key_move_admitted};

use crate::settings::SettingsGlobal;
use crate::stage::Stage;

/// The actions that move the keys. `app::Lock` is with the application's.
pub mod actions {
    gpui::actions!(
        passphrase,
        [
            /// Put the keys behind a passphrase, which Kyubi asks for at each
            /// start. Starts Kyubi again.
            Set,
            /// Change the passphrase. Starts Kyubi again.
            Change,
            /// Keep the keys in the system's keyring, without a passphrase.
            /// Starts Kyubi again.
            UseKeyring,
        ]
    );
}

/// What kyubi starts again for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Again {
    /// The keys go behind a passphrase.
    Set,
    /// The passphrase changes.
    Change,
    /// The keys go to the system's keyring.
    UseKeyring,
    /// The user locked it.
    Locked,
    /// It locked itself, and its new window does not take the focus.
    LockedItself,
    /// The locked accounts were put aside.
    StartedOver,
}

/// Starts another kyubi that waits for the end of this one. The second input
/// says that it begins at the list of profiles, as this one was asked to,
/// because nobody has chosen one since (D1340).
type Restart = dyn Fn(Again, bool) -> std::io::Result<()>;

/// Where this run's keys are, and how kyubi starts again. The binary sets it
/// once the accounts are open; without it nothing locks or moves, as in tests
/// and automation sessions.
#[derive(Clone)]
pub struct KeysGlobal {
    /// The store in use.
    pub store: SecretStore,
    /// How another kyubi is started.
    pub restart: Rc<Restart>,
}

impl std::fmt::Debug for KeysGlobal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("KeysGlobal(..)")
    }
}

impl Global for KeysGlobal {}

/// The store in use; none where nothing locks or moves.
fn store(cx: &App) -> Option<SecretStore> {
    cx.try_global::<KeysGlobal>().map(|keys| keys.store)
}

/// Whether there is a passphrase, `None` where there can be none.
pub(crate) fn has_passphrase(cx: &App) -> Option<bool> {
    match store(cx)? {
        SecretStore::Passphrase => Some(true),
        SecretStore::OsKeyring => Some(false),
        SecretStore::FixtureFile => None,
    }
}

/// `privacy.at_rest`, as the core reads it. Settings that do not resolve lock
/// nothing by themselves; the action still does.
fn settings(cx: &App) -> LockSettings {
    let read = cx.try_global::<SettingsGlobal>().and_then(|settings| {
        settings
            .0
            .stack(&kyubi_settings::store::Context::Window {
                profile: DEFAULT_PROFILE,
            })
            .and_then(|stack| stack.group::<kyubi_settings::groups::AtRest>())
            .ok()
    });
    LockSettings {
        idle_minutes: read.as_ref().map_or(0, |read| read.auto_lock_minutes),
        on_screen_lock: read.as_ref().is_some_and(|read| read.lock_on_screen_lock),
        on_sleep: read.is_some_and(|read| read.lock_on_sleep),
    }
}

/// When a window of kyubi's was last touched, on two clocks: one stands still
/// while the machine sleeps, the other can be set.
#[derive(Clone, Copy, Debug)]
struct Touched {
    at: Instant,
    clock: SystemTime,
}

impl Touched {
    fn now() -> Self {
        Self {
            at: Instant::now(),
            clock: SystemTime::now(),
        }
    }

    /// The milliseconds since, by the clock that says more.
    fn ago(self) -> u64 {
        let clock = self.clock.elapsed().unwrap_or_default();
        u64::try_from(self.at.elapsed().max(clock).as_millis()).unwrap_or(u64::MAX)
    }
}

/// When the window was last touched, for all who ask: the stage, which hears
/// of it, and the workspaces it holds.
#[derive(Clone, Default)]
pub(crate) struct LastTouch(Rc<Cell<Option<Touched>>>);

impl LastTouch {
    /// The milliseconds since; none where nothing touched it yet.
    pub(crate) fn ago_ms(&self) -> Option<u64> {
        self.0.get().map(Touched::ago)
    }

    /// The window was last touched `ago`, for a test.
    #[cfg(test)]
    pub(crate) fn was(&self, ago: Duration) {
        let now = Touched::now();
        self.0.set(Some(Touched {
            at: now.at,
            clock: now.clock - ago,
        }));
    }
}

/// The stage's watch over its own windows.
#[derive(Default)]
pub(crate) struct IdleWatch {
    touched: LastTouch,
    waiting: Option<Task<()>>,
}

impl IdleWatch {
    /// What to call when a key, a click or the pointer reaches the window.
    pub(crate) fn touch(&self) -> impl Fn() + 'static {
        let touched = Rc::clone(&self.touched.0);
        move || touched.set(Some(Touched::now()))
    }

    /// The same, for a workspace to read.
    pub(crate) fn last_touch(&self) -> LastTouch {
        self.touched.clone()
    }

    fn for_ms(&self) -> u64 {
        self.touched.ago_ms().unwrap_or(0)
    }
}

impl Stage {
    /// Waits for the moment nobody has touched the window for long enough.
    /// Called again whenever the settings change.
    pub(crate) fn watch_idle(&mut self, window: &Window, cx: &mut Context<'_, Self>) {
        if self.idle.touched.ago_ms().is_none() {
            self.idle.touch()();
        }
        let Some(store) = store(cx) else {
            return;
        };
        let wait = idle_wait_ms(store, settings(cx), self.idle.for_ms());
        self.idle.waiting = wait.map(|ms| {
            // Never longer than a minute: the machine may sleep meanwhile,
            // and a timer may sleep with it.
            let timer = cx
                .background_executor()
                .timer(Duration::from_millis(ms.min(60_000)));
            cx.spawn_in(window, async move |this, cx| {
                timer.await;
                let _gone = this.update_in(cx, |this, window, cx| {
                    let for_ms = this.idle.for_ms();
                    if !this.lock_for(LockCause::Idle { for_ms }, window, cx) {
                        this.watch_idle(window, cx);
                    }
                });
            })
        });
    }

    /// Locks kyubi if `cause` is one to lock for, and answers whether it did.
    /// A lock that cannot start kyubi again still ends it.
    pub fn lock_for(
        &mut self,
        cause: LockCause,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        let Some(store) = store(cx) else {
            if cause == LockCause::Asked {
                self.say(
                    "Refused: this Kyubi keeps test accounts and cannot lock",
                    cx,
                );
            }
            return false;
        };
        match lock_answer(store, settings(cx), cause) {
            LockAnswer::Stay => false,
            LockAnswer::NoPassphrase => {
                self.say(
                    "Refused: only a passphrase can lock Kyubi. Choose “Protect Kyubi with a \
                     passphrase” to set one",
                    cx,
                );
                false
            }
            LockAnswer::Lock => {
                let again = if cause == LockCause::Asked {
                    Again::Locked
                } else {
                    Again::LockedItself
                };
                let _ended_anyway = self.start_again(again, cx);
                self.quit(window, cx);
                true
            }
        }
    }

    /// The `passphrase::` actions.
    pub(crate) fn move_keys(
        &mut self,
        again: Again,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(store) = store(cx) else {
            self.say("Refused: this Kyubi keeps test accounts", cx);
            return;
        };
        let refused = match again {
            // Whether the keyring opens and what it holds is looked at when
            // the keys move.
            Again::UseKeyring => {
                key_move_admitted(store, KeyMove::ToKeyring, true, Held::Absent).err()
            }
            Again::Set => key_move_admitted(store, KeyMove::ToPassphrase, true, Held::Absent).err(),
            _ => None,
        };
        let why = match (refused, again) {
            (Some(KeyMoveRefusal::AlreadyThere), Again::Set) => {
                "Refused: Kyubi has a passphrase already"
            }
            (Some(KeyMoveRefusal::AlreadyThere), _) => {
                "Refused: the keys are in the system's keyring already"
            }
            (Some(_), _) => "Refused: the keys cannot be moved here",
            (None, Again::Change) if store != SecretStore::Passphrase => {
                "Refused: Kyubi has no passphrase to change"
            }
            (None, _) if self.start_again(again, cx) => {
                self.quit(window, cx);
                return;
            }
            (None, _) => {
                self.tell(
                    "Kyubi could not start again, so nothing was changed".into(),
                    true,
                    cx,
                );
                return;
            }
        };
        self.say(why, cx);
    }

    /// Starts the kyubi that follows this one, once.
    fn start_again(&self, again: Again, cx: &App) -> bool {
        if self.is_quitting() {
            return false;
        }
        let restart = cx.try_global::<KeysGlobal>().map(|k| Rc::clone(&k.restart));
        let choose = self.awaits_choice(cx);
        restart.is_some_and(|restart| restart(again, choose).is_ok())
    }
}

#[cfg(test)]
mod tests;
