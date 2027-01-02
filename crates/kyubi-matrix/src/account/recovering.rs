// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Setting up recovery, a new recovery key and the use of one, beside the
//! account's other commands
//! ([D1368](../../../../docs/architecture.md#decision-records)).
//!
//! The first saves every room key and the last fetches the whole key backup,
//! which takes minutes for an account with many. One of them goes on at a
//! time, and what must not cross it waits until it is over ([`Work::holds`]):
//! the start of a verification with one of the account's own devices, a
//! sign-out and the question what a removal would lose. A reset of the
//! account's identity is refused meanwhile (IR-1).

use futures_util::StreamExt as _;
use matrix_sdk::Client;
use matrix_sdk::encryption::recovery::EnableProgress;
use secrecy::{ExposeSecret as _, SecretString};
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;

use super::actor::{AccountEvent, BusyGuard, Command, logged};
use super::crypto::{self, CryptoError, CryptoOutcome, Incoming, RecoveryOutcome};
use super::trust::TrustStore;
use crate::log_events;

/// What is asked of the account's recovery.
pub(super) enum Ask {
    /// Set it up ([`Command::EnableRecovery`]).
    SetUp(oneshot::Sender<RecoveryOutcome>),
    /// Make a new key ([`Command::RenewRecoveryKey`]).
    NewKey(oneshot::Sender<RecoveryOutcome>),
    /// Use the key ([`Command::Recover`]).
    UseKey(SecretString, oneshot::Sender<CryptoOutcome>),
}

impl Ask {
    /// Whether it makes a recovery key that the user has not seen before it
    /// is over.
    const fn makes_key(&self) -> bool {
        matches!(self, Self::SetUp(_) | Self::NewKey(_))
    }
}

/// How what was asked ended, and who waits for the answer.
pub(super) enum Ended {
    SetUp(RecoveryOutcome, oneshot::Sender<RecoveryOutcome>),
    NewKey(RecoveryOutcome, oneshot::Sender<RecoveryOutcome>),
    UseKey(CryptoOutcome, oneshot::Sender<CryptoOutcome>),
}

struct Going {
    makes_key: bool,
    task: JoinHandle<()>,
}

/// The work on the account's recovery, of which one goes on at a time.
#[derive(Default)]
pub(super) struct Work {
    going: Option<Going>,
    /// The commands that wait for its end, in their order.
    waiting: Vec<Command>,
}

impl Work {
    /// Begins `ask`, which `task` carries out.
    pub(super) fn begin(&mut self, ask: Ask, task: impl FnOnce(Ask) -> JoinHandle<()>) {
        let makes_key = ask.makes_key();
        let task = task(ask);
        self.going = Some(Going { makes_key, task });
    }

    /// Whether it goes on.
    pub(super) const fn goes_on(&self) -> bool {
        self.going.is_some()
    }

    /// Whether a recovery key is being made that the user has not seen. The
    /// SDK says that recovery is set up before every key is saved and the
    /// recovery key is given out.
    pub(super) fn makes_key(&self) -> bool {
        self.going.as_ref().is_some_and(|going| going.makes_key)
    }

    /// Ends it where it stands, and waits for that: no request of it goes
    /// out afterwards, and how it ended, if it did, is with the actor.
    pub(super) async fn stop(&mut self) {
        if let Some(going) = self.going.take() {
            going.task.abort();
            let _ended = going.task.await;
        }
    }

    /// Keeps `command` where it must not cross work that goes on, and else
    /// gives it back. `of_own_device` says whether a flow is with one of the
    /// account's own devices.
    pub(super) fn holds(
        &mut self,
        command: Command,
        of_own_device: impl FnOnce(crypto::FlowKey) -> bool,
    ) -> Option<Command> {
        let waits = self.goes_on()
            && match &command {
                Command::EnableRecovery { .. }
                | Command::RenewRecoveryKey { .. }
                | Command::Recover { .. }
                | Command::RequestOwnVerification { .. }
                | Command::ReadKeyLoss { .. }
                | Command::SignOut { .. } => true,
                Command::AcceptVerification { flow, .. } => of_own_device(*flow),
                _ => false,
            };
        if waits {
            self.waiting.push(command);
            return None;
        }
        Some(command)
    }

    /// Notes that it is over, and gives what waited for that.
    pub(super) fn over(&mut self) -> Vec<Command> {
        self.going = None;
        std::mem::take(&mut self.waiting)
    }
}

/// Tells the actor that the work is over, also where it panicked: what waits
/// would wait for ever otherwise.
pub(super) struct Over {
    pub(super) incoming: mpsc::UnboundedSender<Incoming>,
    pub(super) ended: Option<Ended>,
    /// The account is busy until the actor has taken the end.
    pub(super) busy: Option<BusyGuard>,
}

impl Drop for Over {
    fn drop(&mut self) {
        let over = Incoming::RecoveryOver(self.ended.take().map(Box::new), self.busy.take());
        let _gone = self.incoming.send(over);
    }
}

impl Ended {
    /// Gives the answer to whoever waits for it.
    pub(super) fn answer(self) {
        match self {
            Self::SetUp(result, done) => {
                log_events::ended!(
                    result.is_ok(), info | warn,
                    name: log_events::ACCOUNT_RECOVERY_ENABLED,
                    ok = result.is_ok()
                );
                let _answered = done.send(result);
            }
            Self::NewKey(result, done) => {
                let _answered = done.send(logged("renew_recovery_key", result));
            }
            Self::UseKey(result, done) => {
                let _answered = done.send(logged("recover", result));
            }
        }
    }
}

/// Carries out `ask`, once `may_begin` allows it. `trust` keeps what the
/// user's recovery key opens (D1417).
pub(super) async fn carry_out(
    client: &Client,
    trust: Option<&TrustStore>,
    ask: Ask,
    may_begin: impl Future<Output = Result<(), CryptoError>>,
    events: &mpsc::UnboundedSender<AccountEvent>,
) -> Ended {
    let allowed = may_begin.await;
    match ask {
        Ask::SetUp(done) => {
            let result = match allowed {
                Ok(()) => set_up(client, events).await,
                Err(why) => Err(why),
            };
            Ended::SetUp(result, done)
        }
        Ask::NewKey(done) => {
            let result = match allowed {
                Ok(()) => new_key(client).await,
                Err(why) => Err(why),
            };
            Ended::NewKey(result, done)
        }
        Ask::UseKey(key, done) => {
            let result = match allowed {
                Ok(()) => use_key(client, trust, &key).await,
                Err(why) => Err(why),
            };
            Ended::UseKey(result, done)
        }
    }
}

/// Sets up recovery and saves every room key, telling how many are saved.
async fn set_up(client: &Client, events: &mpsc::UnboundedSender<AccountEvent>) -> RecoveryOutcome {
    let recovery = client.encryption().recovery();
    let enable = recovery.enable().wait_for_backups_to_upload();
    let mut progress = std::pin::pin!(enable.subscribe_to_progress());
    let mut enable = std::pin::pin!(enable.into_future());
    let enabled = loop {
        tokio::select! {
            enabled = &mut enable => break enabled,
            // Of the rest the last one holds the recovery key.
            Some(now) = progress.next() => {
                if let Ok(EnableProgress::BackingUp(counts)) = &now {
                    let (saved, all) = (counts.backed_up, counts.total);
                    let _gone = events.send(AccountEvent::KeysSaved { saved, all });
                }
            }
        }
    };
    enabled
        .map(crypto::recovery_key)
        .map_err(CryptoError::at("recovery setup"))
}

/// Makes a new recovery key where recovery is set up and this device holds
/// every secret, which is what the SDK's `Enabled` says: secret storage is
/// written anew from the device's own secrets, and one that is missing would
/// be lost.
async fn new_key(client: &Client) -> RecoveryOutcome {
    client
        .encryption()
        .recovery()
        .reset_key()
        .await
        .map(crypto::recovery_key)
        .map_err(CryptoError::at("new recovery key"))
}

/// Recovers with the user's key. Under `OneShot` the SDK downloads the whole
/// backup inside this call (`Backups::maybe_enable_backups`).
pub(super) async fn use_key(
    client: &Client,
    trust: Option<&TrustStore>,
    key: &SecretString,
) -> CryptoOutcome {
    let mut opened = false;
    if let Some(trust) = trust {
        opened = trust.opens(client, key.expose_secret()).await;
    }
    let recovered = client
        .encryption()
        .recovery()
        .recover(key.expose_secret())
        .await;
    if let Some(trust) = trust {
        if !opened && recovered.is_ok() {
            trust.opens(client, key.expose_secret()).await;
        }
        trust.recovered().await;
    }
    recovered.map_err(CryptoError::at("recovery"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asks() -> [Command; 6] {
        [
            Command::EnableRecovery {
                done: oneshot::channel().0,
            },
            Command::RenewRecoveryKey {
                done: oneshot::channel().0,
            },
            Command::Recover {
                key: SecretString::from("made up"),
                done: oneshot::channel().0,
            },
            Command::RequestOwnVerification {
                done: oneshot::channel().0,
            },
            Command::ReadKeyLoss {
                done: oneshot::channel().0,
            },
            Command::SignOut {
                done: oneshot::channel().0,
            },
        ]
    }

    fn begin(work: &mut Work) {
        let ask = Ask::SetUp(oneshot::channel().0);
        work.begin(ask, |_ask| tokio::spawn(std::future::pending()));
    }

    /// What must not cross it waits while it goes on, comes back in its
    /// order, and is held by nothing afterwards.
    #[tokio::test]
    async fn what_must_not_cross_it_waits_for_its_end() {
        let mut work = Work::default();
        for ask in asks() {
            assert!(work.holds(ask, |_| true).is_some(), "nothing goes on");
        }
        begin(&mut work);
        for ask in asks() {
            assert!(work.holds(ask, |_| true).is_none(), "it waits");
        }
        let waited = work.over();
        assert_eq!(waited.len(), 6);
        assert!(matches!(waited[0], Command::EnableRecovery { .. }));
        assert!(matches!(waited[5], Command::SignOut { .. }));
        for ask in waited {
            assert!(work.holds(ask, |_| true).is_some(), "it is over");
        }
    }

    /// Everything else goes on beside it, a verification with somebody else
    /// too.
    #[tokio::test]
    async fn the_rest_does_not_wait() {
        let mut work = Work::default();
        begin(&mut work);
        assert!(work.holds(Command::FetchTimelines, |_| true).is_some());
        let accept = || Command::AcceptVerification {
            flow: crypto::FlowKey(1),
            done: oneshot::channel().0,
        };
        assert!(work.holds(accept(), |_| false).is_some());
        assert!(work.holds(accept(), |_| true).is_none());
    }

    /// Work that panicked is over too.
    #[tokio::test]
    async fn a_panic_ends_it() {
        let (incoming, mut heard) = mpsc::unbounded_channel();
        let over = Over {
            incoming,
            ended: None,
            busy: None,
        };
        let ended = tokio::spawn(async move {
            let _over = over;
            std::panic::resume_unwind(Box::new("made up"));
        })
        .await;
        assert!(ended.is_err());
        assert!(matches!(
            heard.recv().await,
            Some(Incoming::RecoveryOver(None, None))
        ));
    }
}
