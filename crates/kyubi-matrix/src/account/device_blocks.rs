// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Blocking one device of a person, in the account actor
//! ([D444](../../../../docs/architecture.md#decision-records);
//! [verification.md §111](../../../../docs/verification.md#111-person-panel),
//! PV-34 to PV-38).
//!
//! `PersonCommand::Block` starts an act for this account alone, and the core
//! says each step of it (`kyubi_core::person::block_step`): the block is the
//! device's local trust in the account's own crypto store, which kyubi's copy
//! of matrix-sdk-crypto keeps to wherever a key could go out. The act ends
//! with one [`BlockSaid`]. Where the store does not have the device, it says
//! that it needs a turn first (D332), and `PersonCommand::BlockTurn` lets it
//! ask the homeserver for the person's devices, once.
//!
//! A later act for the same device, or `PersonCommand::EndBlock`, ends an
//! earlier one: each step looks for that, reads the store and writes to it
//! while no other act of the account does.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use kyubi_core::person::{
    BlockAct, BlockFailure, BlockStep, DevicesAsked, Held, Trust, block_step,
};
use matrix_sdk::Client;
use matrix_sdk::encryption::LocalTrust;
use matrix_sdk::encryption::identities::Device;
use matrix_sdk::ruma::{OwnedDeviceId, OwnedUserId};
use tokio::sync::mpsc;
use tokio::task::JoinSet;
use tracing::Instrument as _;

use super::actor::{AccountEvent, Busy, BusyGuard};
use super::person::{PersonEvent, PersonRef, request_devices};
use crate::log_events;

/// A device of a person, as the UI may name it to another account of the
/// profile: an opaque handle with equality. The device ID in it is private,
/// and its `Debug` prints none.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct DeviceRef(OwnedDeviceId);

impl std::fmt::Debug for DeviceRef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("DeviceRef(..)")
    }
}

impl DeviceRef {
    /// The handle of the device ID `id`.
    #[must_use]
    pub fn of(id: &str) -> Self {
        Self(id.into())
    }
}

/// How an account's act on a device ended, or what it waits for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BlockSaid {
    /// The device is as the user wants it.
    Done,
    /// The account does not know the device, and needs a turn to ask its
    /// homeserver for it.
    NeedsTurn,
    /// The block could not be set.
    Failed(BlockFailure),
}

impl BlockSaid {
    /// The written-out name, for the log.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Done => "done",
            Self::NeedsTurn => "needs_turn",
            Self::Failed(failure) => failure_name(failure),
        }
    }
}

impl std::fmt::Debug for BlockSaid {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

/// The written-out name of a reason, for snapshots and the log.
#[must_use]
pub const fn failure_name(failure: BlockFailure) -> &'static str {
    match failure {
        BlockFailure::Offline => "offline",
        BlockFailure::RequestFailed => "request_failed",
        BlockFailure::NotListed => "not_listed",
        BlockFailure::Store => "store",
    }
}

/// The written-out name of an act, for snapshots and the log.
#[must_use]
pub const fn act_name(act: BlockAct) -> &'static str {
    match act {
        BlockAct::Set => "block",
        BlockAct::Lift => "unblock",
    }
}

/// The device an act is on.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct BlockOf {
    /// Whose it is.
    pub who: PersonRef,
    /// Which one.
    pub device: DeviceRef,
}

/// The account's latest act on each device it still works on: the number the
/// UI gave it, and which way it goes.
type Latest = Arc<Mutex<HashMap<BlockOf, (u64, BlockAct)>>>;

/// The acts of an account.
pub(super) struct Blocks {
    client: Client,
    events: mpsc::UnboundedSender<AccountEvent>,
    busy: Busy,
    latest: Latest,
    /// Held over each step's look at `latest` and the store, and its change
    /// of the store. Never over a request.
    stepping: Arc<tokio::sync::Mutex<()>>,
}

impl Blocks {
    pub(super) fn new(
        client: Client,
        events: mpsc::UnboundedSender<AccountEvent>,
        busy: Busy,
    ) -> Self {
        Self {
            client,
            events,
            busy,
            latest: Latest::default(),
            stepping: Arc::default(),
        }
    }

    /// Starts act number `id`, which ends any other on the same device. It
    /// asks the homeserver nothing.
    pub(super) fn start(
        &self,
        of: BlockOf,
        act: BlockAct,
        id: u64,
        online: bool,
        tasks: &mut JoinSet<()>,
    ) {
        self.locked().insert(of.clone(), (id, act));
        self.run(of, act, id, (online, false), tasks);
    }

    /// The turn that act number `id` waited for has come. An act that ended
    /// since does nothing.
    pub(super) fn turn(&self, of: BlockOf, id: u64, online: bool, tasks: &mut JoinSet<()>) {
        let act = self.locked().get(&of).copied();
        if let Some((latest, act)) = act
            && latest == id
        {
            self.run(of, act, id, (online, true), tasks);
        }
    }

    /// Ends the act on a device, if one is left, before its next step.
    pub(super) fn end(&self, of: &BlockOf) {
        self.locked().remove(of);
    }

    fn locked(&self) -> std::sync::MutexGuard<'_, HashMap<BlockOf, (u64, BlockAct)>> {
        // Nothing panics while it holds the lock.
        self.latest.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn run(
        &self,
        of: BlockOf,
        act: BlockAct,
        id: u64,
        (online, turn): (bool, bool),
        tasks: &mut JoinSet<()>,
    ) {
        while tasks.try_join_next().is_some() {}
        let run = Run {
            client: self.client.clone(),
            events: self.events.clone(),
            latest: Arc::clone(&self.latest),
            stepping: Arc::clone(&self.stepping),
            of,
            act,
            id,
            online,
            turn,
            _busy: self.busy.raise(),
        };
        tasks.spawn(run.carry_out().in_current_span());
    }
}

/// An act on its way to its end, or to the turn it needs.
struct Run {
    client: Client,
    events: mpsc::UnboundedSender<AccountEvent>,
    latest: Latest,
    stepping: Arc<tokio::sync::Mutex<()>>,
    of: BlockOf,
    act: BlockAct,
    id: u64,
    /// The account is syncing.
    online: bool,
    /// Its turn to ask the homeserver has come.
    turn: bool,
    _busy: BusyGuard,
}

impl Run {
    async fn carry_out(self) {
        let mut asked = DevicesAsked::Not;
        let said = loop {
            match self.step(asked).await {
                BlockStep::Done => break BlockSaid::Done,
                BlockStep::GiveUp(failure) => break BlockSaid::Failed(failure),
                BlockStep::Dropped => return,
                // Each was written; the next step finds it done.
                BlockStep::SetBlocked | BlockStep::SetUnset => {}
                BlockStep::AskDevices if !self.turn => break BlockSaid::NeedsTurn,
                BlockStep::AskDevices => {
                    asked = if request_devices(&self.client, &self.of.who.0).await {
                        DevicesAsked::Answered
                    } else {
                        DevicesAsked::Failed
                    };
                }
            }
        };
        if said != BlockSaid::NeedsTurn {
            self.forget();
        }
        log_events::ended!(
            !matches!(said, BlockSaid::Failed(_)), info | warn,
            name: log_events::ACCOUNT_PERSON_BLOCKED,
            act = act_name(self.act),
            outcome = said.name()
        );
        // Nobody hears it once the account stops.
        let _gone = self.events.send(AccountEvent::Person(PersonEvent::Block {
            of: self.of,
            id: self.id,
            said,
        }));
    }

    /// Decides the next step, and changes the store where that is the step. A
    /// change that fails is the store's failure.
    async fn step(&self, asked: DevicesAsked) -> BlockStep {
        let _alone = self.stepping.lock().await;
        let encryption = self.client.encryption();
        let found = encryption.get_device(&self.user(), &self.of.device.0).await;
        let (held, device) = match found {
            Err(_) => (Held::Unreadable, None),
            // Without an `OlmMachine` it finds none either.
            Ok(None) if encryption.ed25519_key().await.is_none() => (Held::Unreadable, None),
            Ok(None) => (Held::Missing, None),
            Ok(Some(device)) => (Held::Known(trust(&device)), Some(device)),
        };
        let step = block_step(self.act, held, asked, self.online, self.is_latest());
        let to = match step {
            BlockStep::SetBlocked => LocalTrust::BlackListed,
            BlockStep::SetUnset => LocalTrust::Unset,
            _ => return step,
        };
        match device {
            Some(device) if device.set_local_trust(to).await.is_ok() => step,
            _ => BlockStep::GiveUp(BlockFailure::Store),
        }
    }

    fn user(&self) -> OwnedUserId {
        self.of.who.0.clone()
    }

    fn is_latest(&self) -> bool {
        let latest = self.latest.lock().unwrap_or_else(PoisonError::into_inner);
        latest.get(&self.of).is_some_and(|(id, _)| *id == self.id)
    }

    /// Takes the act out of the latest ones, unless a later one took its
    /// place.
    fn forget(&self) {
        let mut latest = self.latest.lock().unwrap_or_else(PoisonError::into_inner);
        if latest.get(&self.of).is_some_and(|(id, _)| *id == self.id) {
            latest.remove(&self.of);
        }
    }
}

/// The trust set by hand on a device.
pub(super) fn trust(device: &Device) -> Trust {
    match device.local_trust_state() {
        LocalTrust::Unset => Trust::Unset,
        LocalTrust::Verified => Trust::Verified,
        LocalTrust::Ignored => Trust::Ignored,
        LocalTrust::BlackListed => Trust::Blocked,
    }
}
