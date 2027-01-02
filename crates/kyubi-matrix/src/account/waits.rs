// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the user waits for on screen, told once it turns out to be slow
//! ([D1367](../../../../docs/architecture.md#decision-records)).
//!
//! A page of older messages, a search further back and a join go out at once
//! and take no turn (D1361). Most are over before anybody would look for
//! them in Tasks. One that isn't after [`TOLD_AFTER`] is told as
//! [`AccountEvent::Waits`], and once more as it ends, so that Tasks can list
//! it. Whether it went well is the answer's to say, where it was asked for.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use tokio::sync::{mpsc, oneshot};

use super::actor::AccountEvent;
use super::rows::RoomKey;

/// How long something goes on before it is told. What is listed at once, or
/// later, is Tasks' to decide.
const TOLD_AFTER: Duration = Duration::from_secs(1);

/// What is waited for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WaitsFor {
    /// Messages of a room or one of its threads, as it opens or further back.
    Messages,
    /// Messages further back in a room, to be searched.
    Search,
    /// The account joins a room.
    Join,
}

/// Something that is waited for, and whether it is over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WaitNow {
    /// Its number, among all of this account since it connected.
    pub id: u64,
    /// What it is.
    pub what: WaitsFor,
    /// Its room, where the account has a key for it.
    pub room: Option<RoomKey>,
    /// Whether it is over.
    pub over: bool,
}

/// What an account's user waits for. By default nobody is told.
#[derive(Clone, Debug, Default)]
pub(super) struct Waits {
    events: Option<mpsc::UnboundedSender<AccountEvent>>,
    last: Arc<AtomicU64>,
}

/// Something that is waited for; dropping it says that it is over.
#[derive(Debug)]
pub(super) struct Wait(#[expect(dead_code, reason = "held for its drop")] oneshot::Sender<()>);

impl Waits {
    /// Those that `events` are told of.
    pub(super) fn told(events: mpsc::UnboundedSender<AccountEvent>) -> Self {
        Self {
            events: Some(events),
            last: Arc::default(),
        }
    }

    /// The user waits for `what` of `room` from now on, until what this
    /// returns is dropped.
    pub(super) fn begin(&self, what: WaitsFor, room: Option<RoomKey>) -> Wait {
        let (ends, mut ended) = oneshot::channel();
        if let Some(events) = self.events.clone() {
            let id = self.last.fetch_add(1, Ordering::Relaxed);
            let now = move |over| {
                AccountEvent::Waits(WaitNow {
                    id,
                    what,
                    room,
                    over,
                })
            };
            tokio::spawn(async move {
                if tokio::time::timeout(TOLD_AFTER, &mut ended).await.is_ok()
                    || events.send(now(false)).is_err()
                {
                    return;
                }
                let _dropped = ended.await;
                let _gone = events.send(now(true));
            });
        }
        Wait(ends)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What is over soon is never told of, and what goes on is told of twice.
    #[tokio::test(start_paused = true)]
    async fn only_what_is_slow_is_told() {
        let (events, mut told) = mpsc::unbounded_channel();
        let waits = Waits::told(events);
        let quick = waits.begin(WaitsFor::Messages, Some(RoomKey(1)));
        let slow = waits.begin(WaitsFor::Join, None);
        tokio::time::sleep(TOLD_AFTER / 2).await;
        drop(quick);
        tokio::time::sleep(TOLD_AFTER).await;
        let heard = |told: &mut mpsc::UnboundedReceiver<AccountEvent>| match told.try_recv() {
            Ok(AccountEvent::Waits(now)) => Some((now.what, now.room, now.over)),
            _ => None,
        };
        assert_eq!(heard(&mut told), Some((WaitsFor::Join, None, false)));
        assert_eq!(heard(&mut told), None);
        drop(slow);
        tokio::time::sleep(TOLD_AFTER).await;
        assert_eq!(heard(&mut told), Some((WaitsFor::Join, None, true)));
        assert_eq!(heard(&mut told), None);
    }
}
