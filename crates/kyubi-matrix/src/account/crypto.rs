// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! An account's encryption as its actor carries it out: interactive
//! verification, recovery and key backup, and inviting with MSC4268
//! history sharing
//! ([accounts-and-crypto.md](../../../docs/accounts-and-crypto.md#encryption-per-account)).
//!
//! Every command is one SDK call the user asked for; nothing here advances
//! a verification, retries an invite or downloads keys on its own. The
//! values the UI sees are kyubi's own: a verification flow and a failed
//! invite are interned keys ([`FlowKey`], [`InviteKey`]), never a flow ID,
//! a device ID or a user ID, and the SDK's states are converted one to one.

use std::fmt;

use futures_util::StreamExt as _;
use matrix_sdk::Client;
use matrix_sdk::encryption::VerificationState;
use matrix_sdk::encryption::backups::BackupState;
use matrix_sdk::encryption::identities::UserIdentity;
use matrix_sdk::encryption::recovery::RecoveryState;
use matrix_sdk::encryption::verification::{
    SasState, SasVerification, Verification, VerificationRequest, VerificationRequestState,
};
use matrix_sdk::ruma::OwnedUserId;
use secrecy::{ExposeSecret as _, SecretString};
use tokio::sync::{mpsc, oneshot};

use super::actor::AccountEvent;
use super::rows::RoomKey;
use crate::log_events;

/// A verification flow, as the UI names it: an interned key, never the
/// flow ID, the other device or the other user.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FlowKey(pub u64);

/// An invite whose history share or request failed, kept until the user
/// retries it or sends it without history (Q70).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct InviteKey(pub u64);

/// One of the seven emoji of a SAS comparison.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SasEmoji {
    /// The emoji itself.
    pub symbol: String,
    /// Its English name from the specification's table.
    pub description: String,
}

/// Where a verification flow stands, converted from the SDK's request and
/// SAS states one to one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VerificationStep {
    /// Another device asked to verify; the user may accept or cancel.
    Requested {
        /// Whether the other device is the account's own user's.
        own_user: bool,
    },
    /// Both sides accepted the request; either may start a method.
    Ready,
    /// This side started SAS and waits for the other to accept.
    SasCreated,
    /// The other side started SAS; the user may accept it.
    SasStarted,
    /// SAS was accepted; the keys are being exchanged.
    SasAccepted,
    /// The emoji to compare with the other device's.
    Emoji(Vec<SasEmoji>),
    /// This side confirmed the emoji and waits for the other.
    Confirmed,
    /// SAS finished.
    SasDone {
        /// Whether the account now trusts the other device.
        other_device_verified: bool,
    },
    /// The request finished.
    Done,
    /// The flow was cancelled.
    Cancelled {
        /// Whether this side cancelled it.
        by_us: bool,
    },
}

impl VerificationStep {
    /// The step's name, as logs give it.
    pub fn name(&self) -> &'static str {
        match self {
            Self::Requested { .. } => "requested",
            Self::Ready => "ready",
            Self::SasCreated => "sas_created",
            Self::SasStarted => "sas_started",
            Self::SasAccepted => "sas_accepted",
            Self::Emoji(_) => "emoji",
            Self::Confirmed => "confirmed",
            Self::SasDone { .. } => "sas_done",
            Self::Done => "done",
            Self::Cancelled { .. } => "cancelled",
        }
    }
}

/// The account's recovery state (`recovery().state_stream()`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecoveryStatus {
    /// Not known yet.
    Unknown,
    /// Secret storage holds every secret; the recovery key restores them.
    Enabled,
    /// No recovery is set up.
    Disabled,
    /// Recovery is set up, but some secrets are missing from it.
    Incomplete,
}

/// The account's key-backup state (`backups().state_stream()`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackupStatus {
    /// Not known yet, or no backup.
    Unknown,
    /// A backup is being created.
    Creating,
    /// A backup key just arrived and the backup is being enabled.
    Enabling,
    /// The backup is being resumed from the store.
    Resuming,
    /// Keys are uploaded to the backup.
    Enabled,
    /// Keys are being downloaded from the backup.
    Downloading,
    /// The backup is being disabled.
    Disabling,
}

/// Whether the account trusts another user's cross-signing identity, as
/// the account's own store holds it (`UserIdentity::is_verified`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IdentityStatus {
    /// The store holds no identity for the user: they have not set up
    /// cross-signing, or the account has not fetched it.
    Unknown,
    /// The account's user-signing key has signed the identity's master key.
    Verified,
    /// It has not.
    Unverified,
}

/// Whether the account's own device is verified by its own identity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceStatus {
    /// Not known yet.
    Unknown,
    /// The identity signed this device.
    Verified,
    /// It did not: verify it with another device or the recovery key.
    Unverified,
}

/// A recovery key, shown to the user once and never stored. Its `Debug`
/// says nothing.
pub struct RecoveryKey(SecretString);

impl RecoveryKey {
    /// The key's text, for the one place that shows it.
    #[must_use]
    pub fn expose(&self) -> &str {
        self.0.expose_secret()
    }
}

impl fmt::Debug for RecoveryKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("RecoveryKey(..)")
    }
}

/// The user an invite is for. Its `Debug` names no one.
#[derive(Clone)]
pub struct Invitee(pub OwnedUserId);

impl fmt::Debug for Invitee {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Invitee(..)")
    }
}

/// Another user, the other side of a verification. Its `Debug` names no
/// one.
#[derive(Clone)]
pub struct OtherUser(pub OwnedUserId);

impl fmt::Debug for OtherUser {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("OtherUser(..)")
    }
}

/// Whether the actor sends an invite with the room's history shared
/// (MSC4268), or the request alone, which only the user's choice after a
/// failed invite reaches (Q70).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum InviteHistory {
    /// The SDK's invite, which shares history first.
    Share,
    /// The invite request alone.
    Skip,
}

/// Why an encryption command failed. Messages name the step, never an
/// identifier.
#[derive(Debug, thiserror::Error)]
pub enum CryptoError {
    /// The SDK call failed.
    #[error("the {step} failed")]
    Failed {
        /// The command's step, a static name.
        step: &'static str,
        /// The SDK's error.
        #[source]
        source: Box<dyn std::error::Error + Send + Sync>,
    },
    /// The other user has no cross-signing identity to verify.
    #[error("the user has no cross-signing identity")]
    NoIdentity,
    /// No direct room with the other user exists and none could be made.
    #[error("the direct room for the verification could not be made")]
    DirectRoom,
    /// No such verification flow, or it has no SAS yet.
    #[error("the verification is not known or not at that step")]
    UnknownFlow,
    /// No such failed invite.
    #[error("the invite is not known")]
    UnknownInvite,
    /// The room is not known to the account.
    #[error("the room is not known to the account")]
    UnknownRoom,
    /// The invite failed; it is kept under this key until the user retries
    /// it or sends it without history (Q70).
    #[error("the invite failed")]
    InviteFailed(InviteKey),
    /// The actor has stopped.
    #[error("the account actor has stopped")]
    Gone,
}

impl CryptoError {
    pub(super) fn at<E>(step: &'static str) -> impl FnOnce(E) -> Self
    where
        E: std::error::Error + Send + Sync + 'static,
    {
        move |e| Self::Failed {
            step,
            source: Box::new(e),
        }
    }
}

/// What an encryption command is answered with.
pub type CryptoOutcome = Result<(), CryptoError>;

/// The channel an encryption command is answered on, so a caller needs no
/// tokio of its own to make one.
pub fn reply() -> (
    oneshot::Sender<CryptoOutcome>,
    oneshot::Receiver<CryptoOutcome>,
) {
    oneshot::channel()
}

/// What [`super::actor::Command::RequestVerification`] is answered with:
/// the new flow.
pub type FlowOutcome = Result<FlowKey, CryptoError>;

/// The channel [`super::actor::Command::RequestVerification`] is answered
/// on.
pub fn flow_reply() -> (oneshot::Sender<FlowOutcome>, oneshot::Receiver<FlowOutcome>) {
    oneshot::channel()
}

/// What [`super::actor::Command::IdentityStatus`] is answered with.
pub type IdentityOutcome = Result<IdentityStatus, CryptoError>;

/// The channel [`super::actor::Command::IdentityStatus`] is answered on.
pub fn identity_reply() -> (
    oneshot::Sender<IdentityOutcome>,
    oneshot::Receiver<IdentityOutcome>,
) {
    oneshot::channel()
}

/// What [`super::actor::Command::EnableRecovery`] is answered with.
pub type RecoveryOutcome = Result<RecoveryKey, CryptoError>;

/// The channel [`super::actor::Command::EnableRecovery`] is answered on.
pub fn recovery_reply() -> (
    oneshot::Sender<RecoveryOutcome>,
    oneshot::Receiver<RecoveryOutcome>,
) {
    oneshot::channel()
}

/// Wraps the SDK's recovery key.
pub(super) fn recovery_key(text: String) -> RecoveryKey {
    RecoveryKey(SecretString::from(text))
}

/// What the SDK's event handlers hand the actor.
pub(super) enum Incoming {
    /// A verification request arrived.
    Request(VerificationRequest),
    /// A flow moved to SAS.
    Sas(FlowKey, SasVerification),
    /// A flow's watcher stopped: the flow finished or was cancelled.
    Ended(FlowKey),
}

/// One flow the actor holds.
pub(super) struct Flow {
    pub(super) request: VerificationRequest,
    pub(super) sas: Option<SasVerification>,
}

/// Converts a request state; `None` where the UI has nothing to show.
fn request_step(state: &VerificationRequestState, own_user: bool) -> Option<VerificationStep> {
    match state {
        // A request this side created, whose flow the UI learns from the
        // command's answer, and the move to SAS, whose own states follow.
        VerificationRequestState::Created { .. }
        | VerificationRequestState::Transitioned { .. } => None,
        VerificationRequestState::Requested { .. } => {
            Some(VerificationStep::Requested { own_user })
        }
        VerificationRequestState::Ready { .. } => Some(VerificationStep::Ready),
        VerificationRequestState::Done => Some(VerificationStep::Done),
        VerificationRequestState::Cancelled(info) => Some(VerificationStep::Cancelled {
            by_us: info.cancelled_by_us(),
        }),
    }
}

/// Converts a SAS state. `Done` reports whether the other device is among
/// the devices the SDK says this SAS verified.
fn sas_step(sas: &SasVerification, state: &SasState) -> VerificationStep {
    match state {
        SasState::Created { .. } => VerificationStep::SasCreated,
        SasState::Started { .. } => VerificationStep::SasStarted,
        SasState::Accepted { .. } => VerificationStep::SasAccepted,
        SasState::KeysExchanged { .. } => {
            VerificationStep::Emoji(sas.emoji().map_or_else(Vec::new, |emoji| {
                emoji
                    .iter()
                    .map(|e| SasEmoji {
                        symbol: e.symbol.to_owned(),
                        description: e.description.to_owned(),
                    })
                    .collect()
            }))
        }
        SasState::Confirmed => VerificationStep::Confirmed,
        SasState::Done {
            verified_devices, ..
        } => VerificationStep::SasDone {
            other_device_verified: verified_devices
                .iter()
                .any(|d| d.device_id() == sas.other_device().device_id()),
        },
        SasState::Cancelled(info) => VerificationStep::Cancelled {
            by_us: info.cancelled_by_us(),
        },
    }
}

fn send_step(events: &mpsc::UnboundedSender<AccountEvent>, flow: FlowKey, step: VerificationStep) {
    tracing::info!(name: log_events::ACCOUNT_VERIFICATION_CHANGED, step = step.name());
    let _sent = events.send(AccountEvent::Verification { flow, step });
}

/// Forwards one flow's states to the UI: the request's, then, once it
/// moves to SAS, the SAS's, handing the SAS to the actor so the user's
/// commands can reach it. Tells the actor when it stops, so an in-room
/// flow's room subscription ends with it.
pub(super) async fn watch_flow(
    flow: FlowKey,
    request: VerificationRequest,
    events: mpsc::UnboundedSender<AccountEvent>,
    incoming: mpsc::UnboundedSender<Incoming>,
) {
    let own_user = request.is_self_verification();
    let mut changes = std::pin::pin!(request.changes());
    let mut state = request.state();
    loop {
        if let VerificationRequestState::Transitioned { verification } = &state {
            if let Verification::SasV1(sas) = verification {
                let _sent = incoming.send(Incoming::Sas(flow, sas.clone()));
                watch_sas(flow, sas, &events).await;
            }
            break;
        }
        let ended = matches!(
            state,
            VerificationRequestState::Done | VerificationRequestState::Cancelled(_)
        );
        if let Some(step) = request_step(&state, own_user) {
            send_step(&events, flow, step);
        }
        if ended {
            break;
        }
        match changes.next().await {
            Some(next) => state = next,
            None => break,
        }
    }
    let _sent = incoming.send(Incoming::Ended(flow));
}

async fn watch_sas(
    flow: FlowKey,
    sas: &SasVerification,
    events: &mpsc::UnboundedSender<AccountEvent>,
) {
    let mut changes = std::pin::pin!(sas.changes());
    let mut state = sas.state();
    loop {
        let ended = matches!(state, SasState::Done { .. } | SasState::Cancelled(_));
        send_step(events, flow, sas_step(sas, &state));
        if ended {
            break;
        }
        match changes.next().await {
            Some(next) => state = next,
            None => break,
        }
    }
}

/// Converts the SDK's view of another user's identity.
pub(super) fn identity_status(identity: Option<&UserIdentity>) -> IdentityStatus {
    match identity {
        None => IdentityStatus::Unknown,
        Some(i) if i.is_verified() => IdentityStatus::Verified,
        Some(_) => IdentityStatus::Unverified,
    }
}

/// Forwards the recovery, backup and own-device states to the UI until the
/// UI stops listening.
pub(super) async fn watch_status(client: Client, events: mpsc::UnboundedSender<AccountEvent>) {
    let encryption = client.encryption();
    let recovery = encryption.recovery();
    let backups = encryption.backups();
    let mut recovery_states = std::pin::pin!(recovery.state_stream());
    let mut backup_states = std::pin::pin!(backups.state_stream());
    let mut device_states = encryption.verification_state();
    let mut sent = send_recovery(&events, recovery.state())
        && send_backup(&events, backups.state())
        && send_device(&events, device_states.get());
    while sent {
        sent = tokio::select! {
            state = recovery_states.next() => match state {
                Some(state) => send_recovery(&events, state),
                None => false,
            },
            state = backup_states.next() => match state {
                Some(Ok(state)) => send_backup(&events, state),
                // A lagging receiver missed states; the next one still comes.
                Some(Err(_lagged)) => true,
                None => false,
            },
            state = device_states.next() => match state {
                Some(state) => send_device(&events, state),
                None => false,
            },
        };
    }
}

fn send_recovery(events: &mpsc::UnboundedSender<AccountEvent>, state: RecoveryState) -> bool {
    let status = match state {
        RecoveryState::Unknown => RecoveryStatus::Unknown,
        RecoveryState::Enabled => RecoveryStatus::Enabled,
        RecoveryState::Disabled => RecoveryStatus::Disabled,
        RecoveryState::Incomplete => RecoveryStatus::Incomplete,
    };
    tracing::info!(name: log_events::ACCOUNT_RECOVERY_CHANGED, state = ?status);
    events.send(AccountEvent::Recovery(status)).is_ok()
}

fn send_backup(events: &mpsc::UnboundedSender<AccountEvent>, state: BackupState) -> bool {
    let status = match state {
        BackupState::Unknown => BackupStatus::Unknown,
        BackupState::Creating => BackupStatus::Creating,
        BackupState::Enabling => BackupStatus::Enabling,
        BackupState::Resuming => BackupStatus::Resuming,
        BackupState::Enabled => BackupStatus::Enabled,
        BackupState::Downloading => BackupStatus::Downloading,
        BackupState::Disabling => BackupStatus::Disabling,
    };
    tracing::info!(name: log_events::ACCOUNT_BACKUP_CHANGED, state = ?status);
    events.send(AccountEvent::Backup(status)).is_ok()
}

fn send_device(events: &mpsc::UnboundedSender<AccountEvent>, state: VerificationState) -> bool {
    let status = match state {
        VerificationState::Unknown => DeviceStatus::Unknown,
        VerificationState::Verified => DeviceStatus::Verified,
        VerificationState::Unverified => DeviceStatus::Unverified,
    };
    tracing::info!(name: log_events::ACCOUNT_DEVICE_CHANGED, state = ?status);
    events.send(AccountEvent::Device(status)).is_ok()
}

/// A failed invite the actor keeps for the user's choice (Q70): its room
/// and whom it was for.
#[derive(Clone)]
pub(super) struct PendingInvite {
    pub(super) room: RoomKey,
    pub(super) user: Invitee,
}
