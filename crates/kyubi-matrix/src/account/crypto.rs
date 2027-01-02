// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! An account's encryption as its actor carries it out: interactive
//! verification, recovery and key backup, and inviting with MSC4268
//! history sharing
//! ([accounts-and-crypto.md](../../../docs/accounts-and-crypto.md#encryption-per-account)).
//!
//! Every command is one SDK call the user asked for; nothing here advances
//! a verification, retries an invite or downloads keys on its own. Whether
//! a verification flow takes a command at its step, and what an invite
//! command sends, are `kyubi-core`'s decisions (`key_verification`,
//! `invite`); the actor converts the SDK's states for them and carries out
//! the answer. The values the UI sees are kyubi's own: a verification flow
//! and a failed invite are keys ([`FlowKey`], [`InviteKey`]), never a flow
//! ID, a device ID or a user ID, and the SDK's states are converted one to
//! one.

use std::fmt;
use std::sync::Arc;

use futures_util::{FutureExt as _, StreamExt as _, stream};
use kyubi_core::device_trust::{ThisDevice, this_device};
use kyubi_core::identity_reset::OwnDevice;
use kyubi_core::key_verification::{self, FlowStep, RequestPhase, SasPhase};
use kyubi_core::own_master::NamedKey;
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
use tokio::sync::{Notify, mpsc, oneshot, watch};

use super::actor::AccountEvent;
use super::actor::sync::AccountSync;
use super::identities::Identities;
use super::person::{beats, own_identity};
use super::trust::named_keys;
use crate::log_events;

/// The end of the work the SDK does for an account's encryption when its
/// client starts, which every act on the recovery, the backup or the identity
/// waits for. Among that work is making a key backup where the server has
/// none (`auto_enable_backups`), which takes no notice of one being made: it
/// replaced the backup whose key a recovery key had just been given for, and
/// that recovery key then recovered nothing (B334; matrix-sdk 0.20.1,
/// `Recovery::setup`).
#[derive(Clone)]
pub(super) struct Settled(watch::Receiver<()>);

impl Settled {
    /// For `client`, and the task that waits for its work, to be run once.
    pub(super) fn after_start(client: Client) -> (Self, impl Future<Output = ()>) {
        let (ended, settled) = watch::channel(());
        let settling = async move {
            // Dropped at the end, which is what the receivers wait for.
            let _ended = ended;
            client
                .encryption()
                .wait_for_e2ee_initialization_tasks()
                .await;
        };
        (Self(settled), settling)
    }

    /// Waits until that work has ended, however it ended.
    pub(super) async fn wait(&mut self) {
        while self.0.changed().await.is_ok() {}
    }
}

/// A verification flow, as the UI names it: an interned key, never the
/// flow ID, the other device or the other user.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FlowKey(pub u64);

/// An invite, by the key `kyubi_core::invite` gave it when the user asked
/// for it. The UI sees it once the invite failed: it names the failed
/// invite until the user retries it or sends it without history (Q70).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct InviteKey(pub u64);

/// One of the seven emoji of a SAS comparison.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SasEmoji {
    /// Its number in the specification's table, which the user's yes gives
    /// back (KV-26).
    pub number: u8,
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
    /// A key from its text: what a fake actor in a view test answers
    /// `EnableRecovery` with. The actor itself wraps the SDK's key.
    #[must_use]
    pub fn from_text(text: String) -> Self {
        Self(SecretString::from(text))
    }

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

impl Invitee {
    /// The user a typed user ID names, as an invite dialog takes it: the
    /// core's parser reads it first (`kyubi_core::ids::UserId::parse`), then
    /// ruma's; text either refuses names no one. The text is the user's
    /// and an identifier: nothing here logs it.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        kyubi_core::ids::UserId::parse(text).ok()?;
        ruma::UserId::parse(text).ok().map(Self)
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
    /// The user to invite is another of the user's accounts, or may be, and
    /// the user has not agreed to that. Nothing was sent (D821).
    #[error("this is another account of yours; invite it again to be asked first")]
    AsksOwn(super::reach::OwnAsked),
    /// The other user has no cross-signing identity to verify.
    #[error("the user has no cross-signing identity")]
    NoIdentity,
    /// The account has no other device that could verify this one: none
    /// that its identity has signed, which are the ones the SDK asks.
    #[error("this account has no other verified device to ask; use the recovery key")]
    NoOtherDevice,
    /// A verification with the same user is still going. The SDK would
    /// cancel both at another request; nothing was sent.
    #[error("another verification is still waiting; finish or cancel it first")]
    AlreadyVerifying,
    /// The UI named a user by a key the actor did not make.
    #[error("the user is not known to the account")]
    UnknownUser,
    /// No direct room with the other user exists and none could be made.
    #[error("the direct room for the verification could not be made")]
    DirectRoom,
    /// The account shares no direct room with the other user, by the SDK's
    /// own lookup (`Client::get_dm_room`). Kyubi is to make one and wait
    /// for the other user to join before it asks (D47), which is not built
    /// yet (TODO.md); until then no room is made and no request is sent.
    #[error(
        "no direct chat is shared with that user yet: start one, and ask once they have joined"
    )]
    NoDirectRoom,
    /// No such verification flow.
    #[error("the verification is not known")]
    UnknownFlow,
    /// The verification flow does not take the command at the step it has
    /// reached, or with the user it is with
    /// (`kyubi_core::key_verification::permits_with`); nothing was sent.
    #[error("the verification does not take that action at its step")]
    NotAllowed,
    /// The emoji the user said yes to are not those of the comparison that
    /// would have been confirmed (KV-26); the verification was cancelled.
    #[error("the emoji changed after they were shown, so the verification was cancelled")]
    OtherEmoji,
    /// The other user is another of the profile's accounts, which kyubi
    /// never verifies with interactively, since the direct room would link
    /// the two on both homeservers
    /// (`kyubi_core::key_verification::request_permit`, KV-14); nothing was
    /// asked of the homeserver.
    #[error(
        "the user is another of this profile's accounts, which are not verified with each other"
    )]
    OwnAccount,
    /// The account has no session, so no user of its own to verify as.
    #[error("the account is not logged in")]
    NoSession,
    /// The account's identity is being reset, or a reset that stopped waits
    /// to be finished; nothing was sent.
    #[error("the account's identity is being reset; finish that first")]
    Resetting,
    /// Recovery is being set up or used, or its key is being made; nothing
    /// was sent.
    #[error("recovery is being set up or used; try again once that is done")]
    Recovering,
    /// Recovery is not set up and complete on this device, so there is no
    /// recovery key to replace; nothing was sent.
    #[error("recovery is not set up on this device")]
    NoRecovery,
    /// No such failed invite.
    #[error("the invite is not known")]
    UnknownInvite,
    /// No key is left for a new invite (`kyubi_core::invite`'s
    /// `OutOfKeys`); nothing was sent.
    #[error("no key is left for a new invite")]
    OutOfInviteKeys,
    /// The room is not known to the account.
    #[error("the room is not known to the account")]
    UnknownRoom,
    /// The invite failed; it is kept under this key until the user retries
    /// it or sends it without history (Q70).
    #[error("the invite failed")]
    InviteFailed(InviteKey),
    /// The invite went out, but the request that gives its reason after it
    /// failed (D463).
    #[error("the invite was sent, but without its reason")]
    ReasonNotSent,
    /// The room, or the account, is read-only (D350), or whether it is could
    /// not be read, or a member's identity changed (D871), or changed again
    /// since the user answered about it; nothing was sent.
    #[error(transparent)]
    HeldBack(#[from] super::read_only::HeldBack),
    /// What was said of somebody's identity no longer held when the user had
    /// them blocked for it, so they were not (D1301).
    #[error("nobody was blocked, since what was said of them here has changed meanwhile")]
    NobodyBlocked,
    /// Of several people to block only some are.
    #[error("only some of them are blocked; the profile of each says whether they are")]
    BlockedInPart,
    /// They are blocked, and the change of their identity is not settled.
    #[error(
        "they are blocked, but what is said of their identity here is not settled; see what it says now"
    )]
    BlockedNotSettled,
    /// The actor has stopped.
    #[error("the account is not connected")]
    Gone,
}

impl CryptoError {
    /// The error in a written-out word for the log; `None` for a failed
    /// call, whose cause says why.
    pub(crate) const fn reason(&self) -> Option<&'static str> {
        Some(match self {
            Self::Failed { .. } => return None,
            Self::AsksOwn(_) => "asks_own_account",
            Self::NoIdentity => "no_identity",
            Self::NoOtherDevice => "no_other_device",
            Self::AlreadyVerifying => "already_verifying",
            Self::UnknownUser => "unknown_user",
            Self::DirectRoom => "direct_room",
            Self::NoDirectRoom => "no_direct_room",
            Self::UnknownFlow => "unknown_flow",
            Self::NotAllowed => "not_allowed",
            Self::OtherEmoji => "other_emoji",
            Self::OwnAccount => "own_account",
            Self::NoSession => "no_session",
            Self::Resetting => "resetting",
            Self::Recovering => "recovering",
            Self::NoRecovery => "no_recovery",
            Self::UnknownInvite => "unknown_invite",
            Self::OutOfInviteKeys => "out_of_invite_keys",
            Self::UnknownRoom => "unknown_room",
            Self::InviteFailed(_) => "invite_failed",
            Self::ReasonNotSent => "reason_not_sent",
            Self::HeldBack(why) => why.name(),
            Self::NobodyBlocked => "nobody_blocked",
            Self::BlockedInPart => "blocked_in_part",
            Self::BlockedNotSettled => "blocked_not_settled",
            Self::Gone => "gone",
        })
    }

    pub(crate) fn at<E>(step: &'static str) -> impl FnOnce(E) -> Self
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

/// A recovery key the user gave, as [`super::actor::Command::Recover`]
/// takes it: kept as a secret from here on, so a caller needs no `secrecy`
/// of its own.
pub fn secret_key(key: String) -> SecretString {
    SecretString::from(key)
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
    /// A flow's comparison ended well; with the master keys it covered of the
    /// account's own identity.
    Compared(FlowKey, Vec<NamedKey>),
    /// A flow's watcher stopped: the flow finished or was cancelled.
    Ended(FlowKey),
    /// A call of the account's identity reset ended.
    Reset(super::identity_reset::Answer),
    /// Work on the account's recovery is over, and how it ended unless it
    /// broke off.
    RecoveryOver(
        Option<Box<super::recovering::Ended>>,
        Option<super::actor::BusyGuard>,
    ),
    /// Something changed that says whether the account asks for its own keys
    /// again (D393).
    OwnKeysMoved,
    /// The request for the account's own keys with this number ended.
    OwnKeysAnswered(u64),
    /// The reading of the server facts with this number ended.
    ServerFacts(u64, super::facts::ServerFactsData),
}

/// One flow the actor holds.
pub(super) struct Flow {
    pub(super) request: VerificationRequest,
    pub(super) sas: Option<SasVerification>,
    /// What the user said yes to.
    pub(super) agreed: Option<Agreed>,
}

/// The emoji of a comparison the user said yes to, by their numbers.
pub(super) struct Agreed {
    /// Those they saw.
    pub(super) shown: Vec<u8>,
    /// Those of the comparison that was confirmed.
    pub(super) confirmed: Vec<u8>,
}

/// Where a flow stands, as `kyubi_core::key_verification::flow_step` reads
/// its request's state and, once it has one, its SAS's state (KV-7), and
/// the SAS. The request's state is read once; a request that has moved to
/// SAS gives its SAS even before the flow's watcher has handed it over.
pub(super) fn flow_step(flow: &Flow) -> (FlowStep, Option<SasVerification>) {
    let state = flow.request.state();
    let sas = flow.sas.clone().or_else(|| match &state {
        VerificationRequestState::Transitioned {
            verification: Verification::SasV1(sas),
        } => Some(sas.clone()),
        _ => None,
    });
    let step = key_verification::flow_step(
        request_phase(&state),
        sas.as_ref().map(|sas| sas_phase(&sas.state())),
    );
    (step, sas)
}

/// The core's name for a request state, one to one.
fn request_phase(state: &VerificationRequestState) -> RequestPhase {
    match state {
        VerificationRequestState::Created { .. } => RequestPhase::Created,
        VerificationRequestState::Requested { .. } => RequestPhase::Requested,
        VerificationRequestState::Ready { .. } => RequestPhase::Ready,
        VerificationRequestState::Transitioned { .. } => RequestPhase::Transitioned,
        VerificationRequestState::Done => RequestPhase::Done,
        VerificationRequestState::Cancelled(_) => RequestPhase::Cancelled,
    }
}

/// The core's name for a SAS state, one to one. `emoji` is whether the
/// state carries the emoji, which [`sas_step`] shows.
fn sas_phase(state: &SasState) -> SasPhase {
    match state {
        SasState::Created { .. } => SasPhase::Created,
        SasState::Started { .. } => SasPhase::Started,
        SasState::Accepted { .. } => SasPhase::Accepted,
        SasState::KeysExchanged { emojis, .. } => SasPhase::KeysExchanged {
            emoji: emojis.is_some(),
        },
        SasState::Confirmed => SasPhase::Confirmed,
        SasState::Done { .. } => SasPhase::Done,
        SasState::Cancelled(_) => SasPhase::Cancelled,
    }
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

/// Converts a SAS state. The emoji are the ones the state carries, as
/// [`sas_phase`] reads them. `Done` reports whether the other device is
/// among the devices the SDK says this SAS verified.
fn sas_step(sas: &SasVerification, state: &SasState) -> VerificationStep {
    match state {
        SasState::Created { .. } => VerificationStep::SasCreated,
        SasState::Started { .. } => VerificationStep::SasStarted,
        SasState::Accepted { .. } => VerificationStep::SasAccepted,
        SasState::KeysExchanged { emojis, .. } => {
            VerificationStep::Emoji(emojis.as_ref().map_or_else(Vec::new, |emoji| {
                emoji
                    .emojis
                    .iter()
                    .zip(emoji.indices)
                    .map(|(e, number)| SasEmoji {
                        number,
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
///
/// Each step the other side brings a flow in a room to can leave a reply in
/// the SDK, which `sync` sends then (B450). A flow between own devices needs
/// none of it: the encryption's sync brings its messages, and sends the
/// replies after them.
pub(super) async fn watch_flow(
    flow: FlowKey,
    request: VerificationRequest,
    events: mpsc::UnboundedSender<AccountEvent>,
    incoming: mpsc::UnboundedSender<Incoming>,
    (client, sync): (Client, Arc<AccountSync>),
) {
    let moved = Notify::new();
    if request.room_id().is_none() {
        watch_request(flow, &request, &events, &incoming, &moved).await;
        let _sent = incoming.send(Incoming::Ended(flow));
        return;
    }
    let replies = async {
        loop {
            moved.notified().await;
            sync.send_replies(&client).await;
        }
    };
    tokio::select! {
        biased;
        () = watch_request(flow, &request, &events, &incoming, &moved) => {}
        () = replies => {}
    }
    let _sent = incoming.send(Incoming::Ended(flow));
    // The last step can leave one too: the signature of the other user's
    // identity.
    sync.send_replies(&client).await;
}

/// Forwards the states of `request`, then of its SAS, until the flow ends,
/// and tells `moved` of each that follows the first.
async fn watch_request(
    flow: FlowKey,
    request: &VerificationRequest,
    events: &mpsc::UnboundedSender<AccountEvent>,
    incoming: &mpsc::UnboundedSender<Incoming>,
    moved: &Notify,
) {
    let own_user = request.is_self_verification();
    let mut changes = std::pin::pin!(request.changes());
    let mut state = request.state();
    loop {
        if let VerificationRequestState::Transitioned { verification } = &state {
            if let Verification::SasV1(sas) = verification {
                let _sent = incoming.send(Incoming::Sas(flow, sas.clone()));
                watch_sas(flow, sas, events, incoming, moved).await;
            }
            break;
        }
        let ended = matches!(
            state,
            VerificationRequestState::Done | VerificationRequestState::Cancelled(_)
        );
        if let Some(step) = request_step(&state, own_user) {
            send_step(events, flow, step);
        }
        if ended {
            break;
        }
        match changes.next().await {
            Some(next) => state = next,
            None => break,
        }
        moved.notify_one();
    }
}

async fn watch_sas(
    flow: FlowKey,
    sas: &SasVerification,
    events: &mpsc::UnboundedSender<AccountEvent>,
    incoming: &mpsc::UnboundedSender<Incoming>,
    moved: &Notify,
) {
    let mut changes = std::pin::pin!(sas.changes());
    let mut state = sas.state();
    loop {
        let ended = matches!(state, SasState::Done { .. } | SasState::Cancelled(_));
        if let SasState::Done {
            verified_identities,
            ..
        } = &state
        {
            let covered = verified_identities
                .iter()
                .filter(|identity| identity.user_id() == sas.own_user_id())
                .flat_map(named_keys)
                .collect();
            let _sent = incoming.send(Incoming::Compared(flow, covered));
        }
        send_step(events, flow, sas_step(sas, &state));
        if ended {
            break;
        }
        match changes.next().await {
            Some(next) => state = next,
            None => break,
        }
        moved.notify_one();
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
    // The account's identity can be verified, or replaced, without the SDK's
    // state of the device moving (D1300).
    let identities = encryption.user_identities_stream().await.ok();
    let mut identities = std::pin::pin!(identities.map_or_else(
        || stream::pending().left_stream(),
        stream::StreamExt::right_stream
    ));
    let mut device = device_status(&client, device_states.get()).await;
    let mut sent = send_recovery(&events, recovery.state())
        && send_backup(&events, backups.state())
        && send_device(&events, device);
    while sent {
        let was = device;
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
                Some(state) => {
                    device = device_status(&client, state).await;
                    was == device || send_device(&events, device)
                }
                None => false,
            },
            Some(_changed) = identities.next() => {
                device = device_status(&client, device_states.get()).await;
                was == device || send_device(&events, device)
            }
        };
    }
}

/// Tells the UI each time somebody's cross-signing identity, or what the
/// account's store says of its verification, changed, until the UI stops
/// listening, and each time it changed whose verification is owed by
/// `identities`. Many at once are told once.
pub fn watch_identities(
    client: Client,
    identities: Option<&Identities>,
    events: mpsc::UnboundedSender<AccountEvent>,
) -> impl Future<Output = ()> + Send + 'static {
    let owed = identities.map(Identities::owed_changes);
    tell_identities(client, owed, events)
}

async fn tell_identities(
    client: Client,
    owed: Option<watch::Receiver<()>>,
    events: mpsc::UnboundedSender<AccountEvent>,
) {
    let Ok(changes) = client.encryption().user_identities_stream().await else {
        return;
    };
    let owed = owed.map_or_else(|| stream::empty().boxed(), beats);
    let mut changes = std::pin::pin!(stream::select(changes.map(|_update| ()), owed));
    while changes.next().await.is_some() {
        while changes.next().now_or_never().flatten().is_some() {}
        if events.send(AccountEvent::Identities).is_err() {
            return;
        }
    }
}

/// The SDK's recovery state as the panel's.
pub(super) const fn recovery_status(state: RecoveryState) -> RecoveryStatus {
    match state {
        RecoveryState::Unknown => RecoveryStatus::Unknown,
        RecoveryState::Enabled => RecoveryStatus::Enabled,
        RecoveryState::Disabled => RecoveryStatus::Disabled,
        RecoveryState::Incomplete => RecoveryStatus::Incomplete,
    }
}

fn send_recovery(events: &mpsc::UnboundedSender<AccountEvent>, state: RecoveryState) -> bool {
    let status = recovery_status(state);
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

/// Whether this device is verified, from the SDK's word of its signature and
/// what the store has of the account's identity.
async fn device_status(client: &Client, signed: VerificationState) -> DeviceStatus {
    let identity = match client.user_id() {
        Some(user) => {
            let read = client.encryption().get_user_identity(user).await;
            read.ok().flatten()
        }
        None => None,
    };
    match this_device(signed_state(signed), own_identity(identity.as_ref())) {
        ThisDevice::Unknown => DeviceStatus::Unknown,
        ThisDevice::Verified => DeviceStatus::Verified,
        ThisDevice::NotVerified => DeviceStatus::Unverified,
    }
}

/// The SDK's word of this device. Its `Verified` says that the account's
/// identity signed the device, and no more.
pub(super) const fn signed_state(state: VerificationState) -> OwnDevice {
    match state {
        VerificationState::Unknown => OwnDevice::Unknown,
        VerificationState::Unverified => OwnDevice::Unverified,
        VerificationState::Verified => OwnDevice::Verified,
    }
}

fn send_device(events: &mpsc::UnboundedSender<AccountEvent>, status: DeviceStatus) -> bool {
    tracing::info!(name: log_events::ACCOUNT_DEVICE_CHANGED, state = ?status);
    events.send(AccountEvent::Device(status)).is_ok()
}

#[cfg(test)]
#[path = "device_trust_tests.rs"]
mod device_trust_tests;
