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
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use matrix_sdk_ui::sync_service::SyncService;
use tokio::time::Instant;

/// How long after a start [`AccountSync::stop`] waits before it stops the
/// service: far longer than its loops, which are spawned at the start, take
/// to be polled once. Nothing public says that the encryption's loop runs.
const LOOPS_RUN: Duration = Duration::from_millis(500);

/// How long [`AccountSync::stop`] waits before it asks the room list's sync
/// loop to stop again.
const STOP_AGAIN: Duration = Duration::from_millis(100);

/// The account's `SyncService` and when it was last started.
pub(in crate::account) struct AccountSync {
    service: SyncService,
    started: Mutex<Option<Instant>>,
}

impl AccountSync {
    pub(super) const fn new(service: SyncService) -> Self {
        Self {
            service,
            started: Mutex::new(None),
        }
    }

    /// Starts the service; one that runs goes on as it is.
    pub(super) async fn start(&self) {
        self.service.start().await;
        *self.started.lock().unwrap_or_else(PoisonError::into_inner) = Some(Instant::now());
    }

    /// Stops the service, once its loops have run ([`LOOPS_RUN`]), and asks
    /// the room list's loop to stop again every [`STOP_AGAIN`] until the
    /// service has stopped.
    ///
    /// The room list's loop is the one the supervisor stops first, and the
    /// only one whose stop is public (`RoomListService::stop_sync`); asked
    /// again, it ends once it runs. The encryption's loop is asked once,
    /// after it, which is what the wait is for.
    pub(in crate::account) async fn stop(&self) {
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

/// Its state and its room list are the service's own.
impl Deref for AccountSync {
    type Target = SyncService;

    fn deref(&self) -> &SyncService {
        &self.service
    }
}
