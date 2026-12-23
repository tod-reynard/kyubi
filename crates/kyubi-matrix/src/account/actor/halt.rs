// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The signal that ends an account's actor at once.
//!
//! A [`super::Command::Stop`] waits in the command channel behind the
//! command being carried out, which may be a request to a slow server. So
//! the handle that sends one also gives this signal, and the actor drops
//! what it is doing when it hears it. "Require Tor" turned on gives it to
//! every account of a profile that does not use Tor (NP-4), a login still
//! under way included.

use tokio::sync::watch;

/// A signal that can be given once and never taken back.
#[derive(Clone, Debug)]
pub struct Halt(watch::Sender<bool>);

impl Default for Halt {
    fn default() -> Self {
        Self(watch::Sender::new(false))
    }
}

impl Halt {
    /// Gives the signal.
    pub fn give(&self) {
        let _was = self.0.send_replace(true);
    }

    /// Whether it was given.
    #[must_use]
    pub fn given(&self) -> bool {
        *self.0.borrow()
    }

    /// Waits until it is given.
    pub async fn wait(&self) {
        let mut given = self.0.subscribe();
        // The sender lives as long as `self`, so the wait never fails.
        let _given = given.wait_for(|given| *given).await;
    }

    /// `work`'s output, or none when the signal is given first, which drops
    /// `work` where it stands.
    pub async fn unless<F: Future>(&self, work: F) -> Option<F::Output> {
        tokio::select! {
            biased;
            () = self.wait() => None,
            output = work => Some(output),
        }
    }
}

/// What an actor ends for: its own handle's signal, or one it shares with
/// other accounts.
#[derive(Clone, Debug, Default)]
pub struct Halts {
    /// The signal of the account's own handle.
    pub own: Halt,
    /// The one it shares, if it does.
    pub shared: Option<Halt>,
}

impl Halts {
    /// Whether either was given.
    #[must_use]
    pub fn given(&self) -> bool {
        self.own.given() || self.shared.as_ref().is_some_and(Halt::given)
    }

    /// Waits until either is given.
    pub async fn wait(&self) {
        match &self.shared {
            Some(shared) => tokio::select! {
                () = self.own.wait() => {}
                () = shared.wait() => {}
            },
            None => self.own.wait().await,
        }
    }
}
