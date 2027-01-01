// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The account's sync service, started and stopped so that a stop is not
//! lost.
//!
//! matrix-sdk-ui 0.20.1 loses a stop that comes before a sync loop has first
//! run. `SyncService::start` spawns a supervisor task, which spawns the room
//! list's and the encryption's sync loops and then reads the stop; each loop
//! subscribes to its sliding sync's stop channel only when it is first
//! polled (`RoomListService::sync`, `EncryptionSyncService::sync`). A stop
//! sent between the two finds no receiver, and `SyncService::stop` waits for
//! a loop that never ends. Seen 2026-12-12 as a hung test (an actor stopped
//! on its first, empty room list), under load on Linux and Windows, and
//! 2026-12-22 in the encryption's loop, stopped 4 ms after a start (B335).

use std::ops::Deref;
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::Duration;

use futures_util::StreamExt as _;
use matrix_sdk::ruma::api::client::sync::sync_events::msc4186::request::{E2EE, RoomSubscription};
use matrix_sdk::ruma::{RoomId, UInt};
use matrix_sdk::{Client, SlidingSync};
use matrix_sdk_ui::sync_service::{State, SyncService};
use tokio::sync::watch;
use tokio::time::Instant;

use super::super::arrivals::Starts;
use super::super::message_index::Asks;
use crate::fault::{self, Fault};
use crate::log_events;

/// How long after a start [`AccountSync::stop`] waits before it stops the
/// service: far longer than its loops, which are spawned at the start, take
/// to be polled once. Nothing public says that the encryption's loop runs.
const LOOPS_RUN: Duration = Duration::from_millis(500);

/// How long [`AccountSync::stop`] waits before it asks the room list's sync
/// loop to stop again.
const STOP_AGAIN: Duration = Duration::from_millis(100);

/// The connection name of [`AccountSync::send_replies`]' requests: the one
/// matrix-sdk's guide gives a sliding sync, so that the name says nothing
/// of kyubi (D23). It differs from [`READ_CONNECTION`], since a server drops
/// what it knows of a connection when a request without a position names it.
const REPLIES_CONNECTION: &str = "main-sync";

/// The connection name of [`AccountSync::read_again`]'s requests: the one of
/// matrix-sdk-ui's notification client, which reads a room's last events in
/// the same way.
const READ_CONNECTION: &str = "notifications";

/// How long a short sync waits for its answer. The server is asked not to
/// wait itself.
const SHORT_ANSWER: Duration = Duration::from_secs(30);

/// How long a short sync may take in all: longer than its request, so that
/// one without an answer ends by itself.
const SHORT_SYNC: Duration = Duration::from_secs(35);

/// The account's `SyncService` and when it was last started.
pub(in crate::account) struct AccountSync {
    service: SyncService,
    started: Mutex<Option<Instant>>,
    /// Counts the starts, for the times messages come in (D709).
    starts: Starts,
    /// Whether the service is meant to run: false from the moment a stop
    /// begins, which ends [`Self::send_replies`].
    runs: watch::Sender<bool>,
    /// The sync [`Self::send_replies`] asks with, made for the first of
    /// them, and held while a short sync runs, one at a time.
    replies: tokio::sync::Mutex<Option<SlidingSync>>,
    /// Told of each room [`Self::read_again`] reads, for the message index's
    /// record of what is missing; none without an index.
    asks: OnceLock<Asks>,
}

impl AccountSync {
    pub(super) fn new(service: SyncService) -> Self {
        Self {
            service,
            started: Mutex::new(None),
            starts: Starts::default(),
            runs: watch::Sender::new(false),
            replies: tokio::sync::Mutex::new(None),
            asks: OnceLock::new(),
        }
    }

    /// Has `asks` told of each room that is read beside the room list's
    /// syncs. Before the first start.
    pub(super) fn tell(&self, asks: Asks) {
        let _told_once = self.asks.set(asks);
    }

    /// Starts the service; one that runs goes on as it is.
    pub(super) async fn start(&self) {
        self.starts.add();
        self.service.start().await;
        *self.started.lock().unwrap_or_else(PoisonError::into_inner) = Some(Instant::now());
        self.runs.send_replace(true);
    }

    /// What counts the starts of the service.
    pub(super) fn starts(&self) -> Starts {
        self.starts.clone()
    }

    /// Whether the service has ended or failed since it last started, or was
    /// never started.
    pub(super) fn is_down(&self) -> bool {
        !matches!(self.service.state().get(), State::Running)
    }

    /// Sends the encryption requests the SDK holds back, such as the replies
    /// of a verification in a room; nothing while the service is stopped.
    ///
    /// matrix-sdk 0.20.1 makes those replies while the room list's sync
    /// handles the other side's message, and sends them only around a
    /// request of a sliding sync with the encryption extension
    /// (`SlidingSync::send_sync_request`): the encryption's, which is mostly
    /// in a long poll of 30 seconds then (B450). The sending is not public,
    /// so this makes one such request of its own, which the server is asked
    /// to answer at once. It takes no to-device messages, which only the
    /// encryption's sync may ([`EncryptionSyncService::new`]). If it fails,
    /// the encryption's sync sends the replies with its next request.
    ///
    /// All of them are one connection, kept as long as the client: the SDK
    /// asks for the devices of every user it tracks again before a request
    /// without a position, which the first one is (B452).
    ///
    /// [`EncryptionSyncService::new`]:
    ///     matrix_sdk_ui::encryption_sync_service::EncryptionSyncService::new
    pub(in crate::account) async fn send_replies(&self, client: &Client) {
        let mut replies = self.replies.lock().await;
        let sent = self.unless_stopped(async {
            if replies.is_none() {
                *replies = short_sync(client, REPLIES_CONNECTION, true).await;
            }
            let Some(sync) = replies.as_ref() else {
                return Err(Fault::plain("sync_not_built"));
            };
            // The first try fails if the server has forgotten the
            // connection; the SDK then begins it anew.
            if asked(sync).await.is_ok() {
                return Ok(());
            }
            asked(sync).await
        });
        if let Some(Err(fault)) = sent.await {
            let Fault { why, status, code } = fault;
            tracing::warn!(name: log_events::ACCOUNT_REPLIES_LATE, why, status, code);
        }
    }

    /// Reads the last `count` events of `room` once more, for a verification
    /// there; whether it did. It does nothing while the service is stopped.
    ///
    /// The other side's message and the key that opens it come on two
    /// connections, the room list's and the encryption's. matrix-sdk 0.20.1
    /// hands a message to its verification only while it handles the sync
    /// response that brings it, so one handled before its key is decrypted
    /// later for the timeline, and the verification never hears of it
    /// (B451). Which events are read again is the core's to say
    /// (`super::super::late`). The SDK takes no step twice for one it has handled.
    ///
    /// The request has no encryption extension, so that it brings the
    /// events without waiting for the SDK's requests.
    pub(in crate::account) async fn read_again(
        &self,
        client: &Client,
        room: &RoomId,
        count: usize,
    ) -> bool {
        let _one = self.replies.lock().await;
        let read = self.unless_stopped(async {
            let Some(sync) = short_sync(client, READ_CONNECTION, false).await else {
                return Err(Fault::plain("sync_not_built"));
            };
            let mut last = RoomSubscription::default();
            last.timeline_limit = UInt::try_from(count).unwrap_or(UInt::MAX);
            sync.add_room_subscriptions(&[room], Some(last), false);
            let beside = self.asks.get().map(|asks| asks.begin(room));
            let read = asked(&sync).await;
            // Dropped before, it ends a while later: matrix-sdk may still
            // handle the answer then.
            if let Some(beside) = beside {
                beside.ended();
            }
            read
        });
        match read.await {
            Some(Ok(())) => true,
            Some(Err(fault)) => {
                fault::failed_with("read_again", fault);
                false
            }
            None => false,
        }
    }

    /// Runs a short sync for at most [`SHORT_SYNC`], and says how it
    /// ended; `None` when the service is stopped or stops meanwhile.
    async fn unless_stopped(
        &self,
        sync: impl Future<Output = Result<(), Fault>>,
    ) -> Option<Result<(), Fault>> {
        let mut runs = self.runs.subscribe();
        tokio::select! {
            biased;
            // The sender lives as long as `self`.
            _ = runs.wait_for(|runs| !runs) => None,
            answered = tokio::time::timeout(SHORT_SYNC, sync) => {
                Some(answered.unwrap_or(Err(Fault::plain("timeout"))))
            }
        }
    }

    /// Stops the service, once its loops have run ([`LOOPS_RUN`]), and asks
    /// the room list's loop to stop again every [`STOP_AGAIN`] until the
    /// service has stopped.
    ///
    /// The room list's loop is the one the supervisor stops first, and the
    /// only one whose stop is public (`RoomListService::stop_sync`); asked
    /// again, it ends once it runs. The encryption's loop is asked once,
    /// after it, which is what the wait is for.
    ///
    /// A short sync that runs ends first, and none starts: a rest from sync
    /// is one from those too (B333). Only what the SDK does with an answer
    /// it already has goes on, as it does for the service's own syncs.
    pub(in crate::account) async fn stop(&self) {
        self.runs.send_replace(false);
        drop(self.replies.lock().await);
        let started = *self.started.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(started) = started {
            tokio::time::sleep_until(started + LOOPS_RUN).await;
        }
        let room_list = self.service.room_list_service();
        let mut stopping = std::pin::pin!(self.service.stop());
        loop {
            tokio::select! {
                () = &mut stopping => return,
                () = tokio::time::sleep(STOP_AGAIN) => {
                    // An error says no loop is running to hear it.
                    let _asked = room_list.stop_sync();
                }
            }
        }
    }
}

/// A sync whose requests the server answers at once, with the encryption
/// extension if it is to send the SDK's requests.
async fn short_sync(client: &Client, connection: &str, sends: bool) -> Option<SlidingSync> {
    let mut builder = client
        .sliding_sync(connection)
        .ok()?
        .poll_timeout(Duration::ZERO)
        .network_timeout(SHORT_ANSWER);
    if sends {
        let mut e2ee = E2EE::default();
        e2ee.enabled = true;
        builder = builder.with_e2ee_extension(e2ee);
    }
    builder.build().await.ok()
}

/// Makes one request of `sync`.
///
/// # Errors
///
/// Why no answer came, or why it was not handled.
async fn asked(sync: &SlidingSync) -> Result<(), Fault> {
    let mut answers = std::pin::pin!(sync.sync());
    match answers.next().await {
        Some(Ok(_)) => Ok(()),
        Some(Err(error)) => Err(Fault::of(&error)),
        None => Err(Fault::plain("sync_ended")),
    }
}

/// Its state and its room list are the service's own.
impl Deref for AccountSync {
    type Target = SyncService;

    fn deref(&self) -> &SyncService {
        &self.service
    }
}
