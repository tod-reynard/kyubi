// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The actor's session task: what it does about the SDK's session changes,
//! and how it ends (accounts-and-crypto.md, Token refresh and server-side
//! sign-out).

use matrix_sdk::SessionChange;
use tokio::sync::broadcast::Receiver;
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;
use tracing::Instrument as _;

/// One thing the session task does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SessionStep {
    /// Write the client's session as it is now.
    Save,
    /// The server rejected the access token.
    Rejected {
        /// Its `soft_logout` flag.
        soft_logout: bool,
    },
}

/// What one read of the SDK's channel asks for; `None` once the client is
/// gone.
///
/// The SDK's channel holds one change (matrix-sdk 0.20.0,
/// `authentication/mod.rs` L125), so a change that arrives before the last
/// one is read replaces it, and the receiver reports that it lagged. What
/// was lost may be a token refresh, and a refresh token that is not written
/// signs the account out at its next start, so a lag saves the session. The
/// change that replaced the lost one is still read after it.
///
/// EX-4 (docs/verification.md): it reads how the channel itself answers.
fn step(read: Result<SessionChange, RecvError>) -> Option<SessionStep> {
    match read {
        Ok(SessionChange::TokensRefreshed) | Err(RecvError::Lagged(_)) => Some(SessionStep::Save),
        Ok(SessionChange::UnknownToken(info)) => Some(SessionStep::Rejected {
            soft_logout: info.soft_logout,
        }),
        Err(RecvError::Closed) => None,
    }
}

/// The running session task.
pub(super) struct SessionTask {
    stop: Option<oneshot::Sender<()>>,
    task: JoinHandle<()>,
}

impl SessionTask {
    /// Follows `changes` in `span`: `save` writes the client's session, and
    /// `rejected` hears of a rejected token with its `soft_logout` flag.
    pub(super) fn spawn<F>(
        changes: Receiver<SessionChange>,
        save: impl Fn() -> F + Send + 'static,
        rejected: impl Fn(bool) + Send + 'static,
        span: tracing::Span,
    ) -> Self
    where
        F: Future<Output = ()> + Send + 'static,
    {
        let (stop, stopping) = oneshot::channel();
        let task = tokio::spawn(follow(changes, stopping, save, rejected).instrument(span));
        Self {
            stop: Some(stop),
            task,
        }
    }

    /// Ends the task, once the write it is in has finished and every change
    /// already sent has been dealt with, and waits for its end.
    ///
    /// The task is asked, not aborted: an abort leaves a write on its
    /// blocking thread running (tokio cannot stop one), and a write that
    /// ends after "Remove account" deleted the account's secrets would put
    /// its session back.
    pub(super) async fn end(&mut self) {
        drop(self.stop.take());
        let _ended = (&mut self.task).await;
    }
}

/// The task: deals with each change in turn until the client is gone or
/// `stopping` ends, which counts only while no change waits.
async fn follow<F: Future<Output = ()>>(
    mut changes: Receiver<SessionChange>,
    mut stopping: oneshot::Receiver<()>,
    save: impl Fn() -> F,
    rejected: impl Fn(bool),
) {
    loop {
        let read = tokio::select! {
            biased;
            read = changes.recv() => read,
            _ = &mut stopping => return,
        };
        match step(read) {
            Some(SessionStep::Save) => save().await,
            Some(SessionStep::Rejected { soft_logout }) => rejected(soft_logout),
            None => return,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use matrix_sdk::SessionChange;
    use matrix_sdk::ruma::api::error::UnknownTokenErrorData;
    use tokio::sync::{Notify, broadcast};

    use super::SessionTask;

    fn rejection() -> SessionChange {
        SessionChange::UnknownToken(UnknownTokenErrorData::new())
    }

    /// The task over a channel as small as the SDK's, with what it did in
    /// order. A save is logged when it begins, and again when it is let
    /// finish by `finish`.
    fn task(
        changes: broadcast::Receiver<SessionChange>,
        finish: &Arc<Notify>,
    ) -> (SessionTask, Arc<Mutex<Vec<&'static str>>>) {
        let log = Arc::new(Mutex::new(Vec::new()));
        let (saves, rejections, finish) = (Arc::clone(&log), Arc::clone(&log), Arc::clone(finish));
        let task = SessionTask::spawn(
            changes,
            move || {
                let (log, finish) = (Arc::clone(&saves), Arc::clone(&finish));
                async move {
                    log.lock().expect("the log").push("save");
                    finish.notified().await;
                    log.lock().expect("the log").push("saved");
                }
            },
            move |_soft| rejections.lock().expect("the log").push("rejected"),
            tracing::Span::none(),
        );
        (task, log)
    }

    /// Two changes sent before the first is read: the lost one saves the
    /// session, the last one is still read, and later changes still arrive.
    #[tokio::test]
    async fn changes_in_quick_succession_lose_neither_a_token_nor_a_rejection() {
        let (sender, changes) = broadcast::channel(1);
        let finish = Arc::new(Notify::new());
        let send = |change| sender.send(change).expect("a receiver");
        send(SessionChange::TokensRefreshed);
        send(rejection());
        let (mut task, log) = task(changes, &finish);
        finish.notify_one();
        while log.lock().expect("the log").len() < 3 {
            tokio::task::yield_now().await;
        }
        send(SessionChange::TokensRefreshed);
        finish.notify_one();
        drop(sender);
        task.end().await;
        assert_eq!(
            *log.lock().expect("the log"),
            ["save", "saved", "rejected", "save", "saved"]
        );
    }

    /// An end asked for during a write waits for it, and a change sent
    /// meanwhile is dealt with first; nothing is written after the end.
    #[tokio::test]
    async fn an_end_waits_for_the_write_and_for_the_change_behind_it() {
        let (sender, changes) = broadcast::channel(1);
        let finish = Arc::new(Notify::new());
        let (mut task, log) = task(changes, &finish);
        sender
            .send(SessionChange::TokensRefreshed)
            .expect("a receiver");
        while log.lock().expect("the log").is_empty() {
            tokio::task::yield_now().await;
        }
        let ending = tokio::spawn(async move { task.end().await });
        sender
            .send(SessionChange::TokensRefreshed)
            .expect("a receiver");
        for _ in 0..50 {
            tokio::task::yield_now().await;
        }
        assert!(!ending.is_finished(), "the first write still runs");
        assert_eq!(*log.lock().expect("the log"), ["save"]);
        finish.notify_one();
        while log.lock().expect("the log").len() < 3 {
            tokio::task::yield_now().await;
        }
        finish.notify_one();
        ending.await.expect("the task ended");
        assert_eq!(
            *log.lock().expect("the log"),
            ["save", "saved", "save", "saved"]
        );
        assert!(
            sender.send(SessionChange::TokensRefreshed).is_err(),
            "nothing listens after the end"
        );
    }
}
