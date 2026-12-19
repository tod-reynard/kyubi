// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Telling every running account that the machine resumed or its network
//! changed ([D107](../../../../docs/architecture.md#decision-records);
//! [verification.md §45](../../../../docs/verification.md#45-sync-restarts),
//! step 6).
//!
//! `kyubi-platform` reports a [`WakeCause`]; the app passes each report to
//! [`wake_all`] with the handles of the accounts it runs, and each actor
//! gets [`Command::Wake`]. That is the whole conversion: every cause is the
//! same command, every account gets it, and nothing here decides.
//!
//! The commands go out together, but no account touches the network then
//! (D11). Each actor asks the core's `after_wake` with a seed it draws
//! from the operating system for that one delay, and starts its sync again
//! only when that delay, anywhere from none to five seconds, has passed
//! (SY-4, SY-8), and only if its state then says a restart is due (SY-5):
//! never for a signed-out, paused or stopped account, nor for a Tor
//! account waiting for its bridge. The restart starts the account's own
//! `SyncService` on its own client, so no route changes (D6).

pub use kyubi_platform::WakeCause;

use super::actor::{AccountHandle, Command};
use crate::log_events;

/// The command a report becomes: [`Command::Wake`], for a resume and for
/// a network change alike.
#[must_use]
pub fn command(cause: WakeCause) -> Command {
    match cause {
        WakeCause::Resumed | WakeCause::NetworkChanged => Command::Wake,
    }
}

/// Sends every account in `handles` the command `cause` becomes, and
/// returns how many actors took it (an actor that has stopped does not).
pub fn wake_all<'a>(
    handles: impl IntoIterator<Item = &'a dyn AccountHandle>,
    cause: WakeCause,
) -> usize {
    let mut woken = 0usize;
    for handle in handles {
        if handle.command(command(cause)).is_ok() {
            woken += 1;
        }
    }
    tracing::info!(name: log_events::ACCOUNTS_WOKEN, cause = cause.name(), accounts = woken);
    woken
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::{WakeCause, command, wake_all};
    use crate::account::actor::{AccountHandle, ActorGone, Command};
    use crate::storage::AcctId;

    /// A handle that records the commands it gets, or refuses them as a
    /// stopped actor does.
    struct Recording {
        acct: AcctId,
        running: bool,
        got: Mutex<Vec<Command>>,
    }

    impl Recording {
        fn new(running: bool) -> Arc<Self> {
            Arc::new(Self {
                acct: AcctId::new_random(),
                running,
                got: Mutex::new(Vec::new()),
            })
        }

        fn wakes(&self) -> usize {
            self.got
                .lock()
                .expect("the record is not poisoned")
                .iter()
                .filter(|c| matches!(c, Command::Wake))
                .count()
        }
    }

    impl AccountHandle for Recording {
        fn acct(&self) -> AcctId {
            self.acct
        }

        fn command(&self, command: Command) -> Result<(), ActorGone> {
            if !self.running {
                return Err(ActorGone);
            }
            self.got
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .push(command);
            Ok(())
        }

        fn busy(&self) -> usize {
            0
        }
    }

    #[test]
    fn a_resume_and_a_network_change_are_both_a_wake() {
        assert!(matches!(command(WakeCause::Resumed), Command::Wake));
        assert!(matches!(command(WakeCause::NetworkChanged), Command::Wake));
    }

    /// Every running account gets one wake per report; a stopped one is not
    /// counted.
    #[test]
    fn every_running_account_is_woken_once_per_report() {
        let first = Recording::new(true);
        let second = Recording::new(true);
        let stopped = Recording::new(false);
        let handles: Vec<&dyn AccountHandle> =
            vec![first.as_ref(), second.as_ref(), stopped.as_ref()];

        assert_eq!(wake_all(handles.iter().copied(), WakeCause::Resumed), 2);
        assert_eq!(
            wake_all(handles.iter().copied(), WakeCause::NetworkChanged),
            2
        );

        assert_eq!(first.wakes(), 2);
        assert_eq!(second.wakes(), 2);
        assert_eq!(stopped.wakes(), 0);
    }

    #[test]
    fn no_accounts_wakes_none() {
        assert_eq!(wake_all(std::iter::empty(), WakeCause::Resumed), 0);
    }
}
