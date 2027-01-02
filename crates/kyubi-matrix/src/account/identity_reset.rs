// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Resetting an account's cross-signing identity
//! ([accounts-and-crypto.md, Resetting the identity](../../../docs/accounts-and-crypto.md#resetting-the-identity),
//! D390).
//!
//! `kyubi_core::identity_reset` decides every move of a reset: it takes
//! the stage and what just happened, and answers with the one call to make
//! next. This module makes that call in a task of its own, so the actor
//! goes on answering while the server is asked, and hands back how it
//! ended as an `Answer`. One request is out at a time, and each is
//! answered exactly once, also when it could not be sent (IR-8).
//!
//! matrix-sdk's `Recovery::reset_identity()` is not called. Up to 0.20 it
//! deleted the key backup before the server had taken the new keys; 0.21
//! deletes it after, as Kyubi does. But it makes all its calls in one go,
//! where here the core decides each (IR-4), a run can be stopped while the
//! server waits for the user, and a step that failed can be tried again.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use kyubi_core::identity_reset::{
    self as reset, ActRefusal, AskEnd, Authentication, CheckAnswer, CheckEnd, Given, ResetAction,
    ResetInput, ResetStep, ServerAnswer, Stage, StepAnswer, StoreReads, StoredKey, Why, ask_answer,
    authentication, check_answer,
};
use matrix_sdk::encryption::identities::Device;
use matrix_sdk::encryption::{
    CrossSigningResetAuthType, CrossSigningResetHandle, recovery::RecoveryError,
};
use matrix_sdk::ruma::api::client::uiaa::{AuthData, MatrixUserIdentifier, UserIdentifier};
use matrix_sdk::{Client, Error};
use secrecy::{ExposeSecret as _, SecretString};
use tokio::sync::mpsc;

use super::actor::sync::AccountSync;
use super::crypto::{self, CryptoError, Incoming, RecoveryKey, RecoveryStatus, Settled};
use crate::fault;
use crate::log_events;

pub use kyubi_core::identity_reset::{
    Cause, Outcome, Recovery, RecoveryAct, SaferWays, Stage as ResetStage, UserMove, is_running,
    may_act, safer_ways, shows_reset, takes,
};

/// What the user does in a reset, as [`super::actor::Command::ResetIdentity`]
/// carries it. A move the stage does not wait for is answered with
/// [`CryptoError::NotAllowed`] and sends nothing.
#[derive(Debug)]
pub enum ResetMove {
    /// The user read what a reset costs and wants it.
    Confirm,
    /// The account's password, which the server asked for.
    Password(SecretString),
    /// The user says they approved the reset on the server's page.
    Approved,
    /// End the reset, if the server has not taken the new keys yet.
    Cancel,
    /// Try the step that failed again.
    Retry,
}

impl ResetMove {
    /// The password the user typed, kept as a secret from here on.
    #[must_use]
    pub fn password(text: String) -> Self {
        Self::Password(SecretString::from(text))
    }

    /// The move as the core names it.
    const fn kind(&self) -> UserMove {
        match self {
            Self::Confirm => UserMove::Confirm,
            Self::Password(_) => UserMove::Password,
            Self::Approved => UserMove::Approved,
            Self::Cancel => UserMove::Cancel,
            Self::Retry => UserMove::Retry,
        }
    }

    /// The password this move carries, if it is one, for a stand-in of the
    /// actor to compare.
    #[must_use]
    pub fn password_text(&self) -> Option<&str> {
        match self {
            Self::Password(text) => Some(text.expose_secret()),
            Self::Confirm | Self::Approved | Self::Cancel | Self::Retry => None,
        }
    }
}

/// What a reset has to say beside its stage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Said {
    /// The server did not take the password.
    WrongPassword,
    /// The approval did not come within the time the SDK waits for it.
    NotApproved,
    /// The reset ended.
    Ended(Outcome),
}

/// Where an account's reset stands, for the UI.
#[derive(Clone, PartialEq, Eq)]
pub struct ResetReport {
    /// The core's stage.
    pub stage: Stage,
    /// The server's approval page, while the user is to approve there.
    /// Only ever shown and opened as any other link is.
    pub approval: Option<String>,
    /// What the last answer said, if the stage does not say it.
    pub said: Option<Said>,
}

impl std::fmt::Debug for ResetReport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ResetReport")
            .field("stage", &self.stage)
            .field("approval", &self.approval.is_some())
            .field("said", &self.said)
            .finish()
    }
}

/// What the server's first answer left to go on from.
pub(super) struct Asked {
    handle: CrossSigningResetHandle,
    /// Whether [`Call::Stop`] ended the wait: the SDK's `auth` then ends
    /// `Ok`, as it does when the keys were taken.
    stopped: AtomicBool,
}

/// How a call the core asked for ended.
pub(super) enum Answer {
    /// The first request, with the handle that goes on from it when the
    /// server wants the user to authenticate.
    Asked(ServerAnswer, Option<Arc<Asked>>),
    /// The request with the user's password or approval.
    Checked(CheckAnswer),
    /// One of the steps after the server took the keys.
    Step(ResetStep, StepAnswer),
    /// Recovery is set up: the last step, with the new key.
    Recovered(RecoveryKey),
}

/// The account's reset: the core's stage, and what goes on from it.
pub(super) struct Reset {
    stage: Stage,
    handle: Option<Arc<Asked>>,
}

/// What the actor does after a move or an answer.
#[derive(Default)]
pub(super) struct Turn {
    /// What the UI is told.
    pub(super) report: Option<ResetReport>,
    /// The call to make next.
    pub(super) call: Option<Call>,
    /// The new recovery key, once.
    pub(super) key: Option<RecoveryKey>,
}

/// A call the core asked for, with what it needs.
pub(super) enum Call {
    /// Offer new keys to the server.
    Ask,
    /// Offer them again with the user's password.
    Password(Arc<Asked>, SecretString),
    /// Offer them again until the user's approval counts.
    Approval(Arc<Asked>),
    /// Stop offering them; the request that is out answers.
    Stop(Arc<Asked>),
    /// Sign this device with the new keys.
    Sign,
    /// Delete the old key backup.
    DeleteBackup,
    /// Make a new backup, secret storage and recovery key.
    SetUpRecovery,
}

impl Reset {
    pub(super) const fn new() -> Self {
        Self {
            stage: Stage::Idle,
            handle: None,
        }
    }

    /// Where the reset stands.
    pub(super) const fn stage(&self) -> Stage {
        self.stage
    }

    /// Whether a reset is under way, so the account's new recovery key has
    /// not been given out yet, whatever the SDK says of recovery.
    pub(super) fn under_way(&self) -> bool {
        is_running(self.stage)
    }

    /// Whether one of the acts that a reset must not cross may begin
    /// (IR-17). `recovery` is the state the SDK gives now.
    pub(super) fn permits(
        &self,
        recovery: RecoveryStatus,
        act: RecoveryAct,
    ) -> Result<(), CryptoError> {
        may_act(self.stage, core_recovery(recovery), act).map_err(|why| match why {
            ActRefusal::Resetting => CryptoError::Resetting,
            ActRefusal::NoRecovery => CryptoError::NoRecovery,
        })
    }

    /// [`Self::permits`], to be asked later, for work during which the reset
    /// stays where it is.
    pub(super) fn permits_later(
        &self,
    ) -> impl FnOnce(RecoveryStatus, RecoveryAct) -> Result<(), CryptoError> + Send + use<> {
        let stays = Self {
            stage: self.stage,
            handle: None,
        };
        move |recovery, act| stays.permits(recovery, act)
    }

    /// Takes a move of the user's. `verifying` is whether a verification
    /// between the account's own devices is going.
    pub(super) fn take(
        &mut self,
        by_user: ResetMove,
        verifying: bool,
    ) -> Result<Turn, CryptoError> {
        // A confirmation goes to the core all the same, which says why a
        // reset cannot begin.
        let asked = by_user.kind();
        if asked != UserMove::Confirm && !takes(self.stage, asked) {
            return Err(CryptoError::NotAllowed);
        }
        let (input, password) = match by_user {
            // A move waits while recovery is set up or used
            // (`super::recovering`), so none is going while it is handled.
            ResetMove::Confirm => (
                ResetInput::Confirm {
                    verifying,
                    recovering: false,
                },
                None,
            ),
            ResetMove::Password(password) => (ResetInput::PasswordGiven, Some(password)),
            ResetMove::Approved => (ResetInput::Approved, None),
            ResetMove::Cancel => (ResetInput::Cancel, None),
            ResetMove::Retry => (ResetInput::Retry, None),
        };
        let (turn, refused) = self.step(input, password, None);
        match refused {
            Some(Why::Verifying) => Err(CryptoError::AlreadyVerifying),
            Some(Why::Busy | Why::Recovering) => Err(CryptoError::Resetting),
            None => Ok(turn),
        }
    }

    /// Takes how a call ended.
    pub(super) fn answer(&mut self, answer: Answer) -> Turn {
        let (input, said, key) = match answer {
            Answer::Asked(answer, handle) => {
                self.handle = handle;
                (ResetInput::Asked(answer), None, None)
            }
            Answer::Checked(answer) => {
                let said = match answer {
                    CheckAnswer::WrongPassword => Some(Said::WrongPassword),
                    CheckAnswer::NotApproved => Some(Said::NotApproved),
                    CheckAnswer::Taken | CheckAnswer::Stopped | CheckAnswer::Failed => None,
                };
                (ResetInput::Checked(answer), said, None)
            }
            Answer::Step(step, answer) => (ResetInput::StepDone { step, answer }, None, None),
            Answer::Recovered(key) => (
                ResetInput::StepDone {
                    step: ResetStep::SetUpRecovery,
                    answer: StepAnswer::Done,
                },
                None,
                Some(key),
            ),
        };
        let (mut turn, _refused) = self.step(input, None, said);
        turn.key = key;
        turn
    }

    /// One step of the core's, and what its action needs.
    fn step(
        &mut self,
        input: ResetInput,
        password: Option<SecretString>,
        said: Option<Said>,
    ) -> (Turn, Option<Why>) {
        let (stage, action) = reset::step(self.stage, input);
        self.stage = stage;
        let mut turn = Turn::default();
        let mut said = said;
        match action {
            None => {}
            Some(ResetAction::Refuse(why)) => return (turn, Some(why)),
            Some(ResetAction::End(outcome)) => said = Some(Said::Ended(outcome)),
            Some(ResetAction::Ask) => turn.call = Some(Call::Ask),
            Some(ResetAction::SendPassword) => {
                turn.call = self
                    .handle
                    .clone()
                    .zip(password)
                    .map(|(handle, password)| Call::Password(handle, password));
            }
            Some(ResetAction::AwaitApproval) => {
                turn.call = self.handle.clone().map(Call::Approval);
            }
            Some(ResetAction::StopWaiting) => turn.call = self.handle.clone().map(Call::Stop),
            Some(ResetAction::Sign) => turn.call = Some(Call::Sign),
            Some(ResetAction::DeleteBackup) => turn.call = Some(Call::DeleteBackup),
            Some(ResetAction::SetUpRecovery) => turn.call = Some(Call::SetUpRecovery),
        }
        // Never so: the core asks for these two only after a server that
        // wanted the user to authenticate, whose handle is held. A request
        // the core waits for is answered all the same (IR-8).
        if turn.call.is_none()
            && matches!(
                action,
                Some(ResetAction::SendPassword | ResetAction::AwaitApproval)
            )
        {
            return self.step(ResetInput::Checked(CheckAnswer::Failed), None, None);
        }
        let approval = match (
            stage,
            self.handle.as_deref().map(|asked| asked.handle.auth_type()),
        ) {
            (
                Stage::Approval | Stage::CheckingApproval { .. },
                Some(CrossSigningResetAuthType::OAuth(info)),
            ) => Some(info.approval_url.to_string()),
            _ => None,
        };
        if stage == Stage::Idle {
            self.handle = None;
        }
        tracing::info!(name: log_events::ACCOUNT_IDENTITY_RESET, stage = stage_name(stage));
        turn.report = Some(ResetReport {
            stage,
            approval,
            said,
        });
        (turn, None)
    }
}

/// The stage's name in logs and snapshots.
#[must_use]
pub const fn stage_name(stage: Stage) -> &'static str {
    match stage {
        Stage::Idle => "idle",
        Stage::Asking { .. } => "asking",
        Stage::Password => "password",
        Stage::Approval => "approval",
        Stage::CheckingPassword { .. } => "checking_password",
        Stage::CheckingApproval { .. } => "checking_approval",
        Stage::Signing => "signing",
        Stage::DeletingBackup => "deleting_backup",
        Stage::SettingUpRecovery => "setting_up_recovery",
        Stage::Stopped { .. } => "stopped",
    }
}

impl Call {
    /// Whether the call offers new keys to the server, so the account's sync
    /// rests while it runs ([`carry_out`]).
    pub(super) const fn offers_keys(&self) -> bool {
        match self {
            Self::Ask | Self::Password(..) | Self::Approval(_) => true,
            Self::Stop(_) | Self::Sign | Self::DeleteBackup | Self::SetUpRecovery => false,
        }
    }
}

/// Makes the call and hands the actor how it ended, exactly once;
/// [`Call::Stop`] has no answer of its own.
///
/// Sync rests while a call offers new keys ([`rest`]), and the actor starts
/// it again on the answer (`Actor::resume_sync`), before the reset goes on.
pub(super) async fn carry_out(
    client: Client,
    sync: Arc<AccountSync>,
    mut settled: Settled,
    call: Call,
    back: mpsc::UnboundedSender<Incoming>,
) {
    if call.offers_keys() {
        settled.wait().await;
        rest(&client, &sync).await;
    }
    let answer = match call {
        Call::Ask => ask(&client).await,
        Call::Password(asked, password) => {
            Answer::Checked(give_password(&client, &asked, &password).await)
        }
        Call::Approval(asked) => Answer::Checked(await_approval(&client, &asked).await),
        Call::Stop(asked) => {
            asked.stopped.store(true, Ordering::SeqCst);
            asked.handle.cancel().await;
            return;
        }
        Call::Sign => {
            let done = sign_device(&client).await;
            Answer::Step(ResetStep::Sign, step_answer("sign_device", &done))
        }
        Call::DeleteBackup => {
            let done = delete_backup(&client).await;
            Answer::Step(ResetStep::DeleteBackup, step_answer("delete_backup", &done))
        }
        Call::SetUpRecovery => match set_up_recovery(&client).await {
            Ok(key) => Answer::Recovered(key),
            Err(answer) => Answer::Step(ResetStep::SetUpRecovery, answer),
        },
    };
    let _sent = back.send(Incoming::Reset(answer));
}

/// How long [`rest`] leaves what sync left behind to end, at the least. Four
/// cores with nine clients too many took 0.5 s over one answer (2026-12-22).
const REST_LEAST: Duration = Duration::from_secs(1);

/// How long [`rest`] waits for the answer to its query.
const REST_QUERY: Duration = Duration::from_secs(10);

/// Stops sync, so that an answer to a `/keys/query` from before the server
/// took the new keys is not handled after it.
///
/// matrix-sdk 0.20.1 stores the new identity once the server took it, and
/// takes every answer it handles after that for a newer one: an older answer
/// still holds the old identity, for which the SDK throws the new private
/// keys away (`IdentityManager::check_private_identity`; B333). It is mostly
/// sync that asks about the account's own user, and it stops here.
///
/// Two askers remain, which nothing public can stop or wait for: a task that
/// a sync response leaves behind (`SlidingSync::send_sync_request`) and an
/// encrypted send. The query made here gives them the time of one round
/// trip, and at least [`REST_LEAST`]. A task that asks about many users at
/// once, on servers far away, can take longer. The reset then ends as failed
/// and can begin again, or stops at its next step and can begin again after
/// a restart.
async fn rest(client: &Client, sync: &AccountSync) {
    sync.stop().await;
    if let Some(user) = client.user_id() {
        // Only its time counts, so the offer goes on without an answer.
        let encryption = client.encryption();
        let query = encryption.request_user_identity(user);
        let _both = tokio::join!(
            tokio::time::timeout(REST_QUERY, query),
            tokio::time::sleep(REST_LEAST),
        );
    }
}

/// How a step ended, logged where it failed.
fn step_answer(step: &'static str, done: &Result<(), CryptoError>) -> StepAnswer {
    match done {
        Ok(()) => StepAnswer::Done,
        Err(error) => {
            fault::failed(step, error);
            StepAnswer::Failed
        }
    }
}

/// The account's own identity as its store holds it: the public master key.
async fn master_key(client: &Client) -> StoredKey {
    let Some(user) = client.user_id() else {
        return StoredKey::Unread;
    };
    match client.encryption().get_user_identity(user).await {
        Err(_) => StoredKey::Unread,
        Ok(None) => StoredKey::Missing,
        Ok(Some(identity)) => identity
            .master_key()
            .get_first_key()
            .map_or(StoredKey::Unread, |key| StoredKey::Key(key.to_base64())),
    }
}

/// What the store says after a request that found `before` in it. The SDK
/// writes the new identity, with its private keys, only once the server took
/// it; an identity another client made at the same moment comes without
/// them. The core reads the answer from this (IR-13).
async fn reads(client: &Client, before: StoredKey) -> StoreReads {
    // In this order: the SDK clears private keys that no longer fit before it
    // writes another client's identity, so an identity read here never meets
    // the private keys of the one before it.
    let now = master_key(client).await;
    let private = client.encryption().cross_signing_status().await;
    StoreReads {
        before,
        now,
        private: private.map(|status| status.is_complete()),
    }
}

/// Offers new keys to the server. Nothing is sent when the identity there is
/// could not be read: no later read could then say whether it changed.
async fn ask(client: &Client) -> Answer {
    let before = master_key(client).await;
    if matches!(before, StoredKey::Unread) {
        return Answer::Asked(ServerAnswer::Failed, None);
    }
    let (end, asked) = match client.encryption().reset_cross_signing().await {
        Ok(None) => (AskEnd::Done, None),
        Ok(Some(handle)) => (AskEnd::Wants(wanted(&handle)), Some(handle)),
        Err(_) => (AskEnd::Failed, None),
    };
    let asked = asked.map(|handle| {
        Arc::new(Asked {
            handle,
            stopped: AtomicBool::new(false),
        })
    });
    Answer::Asked(ask_answer(end, &reads(client, before).await), asked)
}

/// How the server wants the user to authenticate the new keys.
fn wanted(handle: &CrossSigningResetHandle) -> Authentication {
    let CrossSigningResetAuthType::Uiaa(info) = handle.auth_type() else {
        return authentication(true, &[]);
    };
    let info = info.auth_info();
    authentication(false, &super::deed::flows(info))
}

/// Offers the keys again with the user's password.
async fn give_password(client: &Client, asked: &Asked, password: &SecretString) -> CheckAnswer {
    let (CrossSigningResetAuthType::Uiaa(info), Some(user)) =
        (asked.handle.auth_type(), client.user_id())
    else {
        return CheckAnswer::Failed;
    };
    let user = UserIdentifier::Matrix(MatrixUserIdentifier::new(user.to_string()));
    let auth = info.as_password_auth_data(user, password.expose_secret().to_owned());
    offer_again(client, asked, Given::Password, auth).await
}

/// Offers the keys again until the user's approval counts, the SDK's two
/// minutes are over, or [`Call::Stop`] ends the wait.
async fn await_approval(client: &Client, asked: &Asked) -> CheckAnswer {
    let CrossSigningResetAuthType::OAuth(info) = asked.handle.auth_type() else {
        return CheckAnswer::Failed;
    };
    offer_again(client, asked, Given::Approval, info.as_auth_data()).await
}

/// Offers the keys with `auth`, and has the core read what came of it.
async fn offer_again(client: &Client, asked: &Asked, given: Given, auth: AuthData) -> CheckAnswer {
    let before = master_key(client).await;
    if matches!(before, StoredKey::Unread) {
        return CheckAnswer::Failed;
    }
    let end = match asked.handle.auth(auth).await {
        // `false` is a wait that was stopped. Neither answer says that the
        // server took the keys: the store does (IR-13).
        Ok(true | false) => CheckEnd::Done,
        Err(Error::Timeout) => CheckEnd::TimedOut,
        Err(e) if e.as_uiaa_response().is_some_and(|i| i.auth_error.is_some()) => CheckEnd::Refused,
        Err(_) => CheckEnd::Failed,
    };
    let stopped = asked.stopped.load(Ordering::SeqCst);
    check_answer(given, end, stopped, &reads(client, before).await)
}

/// Signs this device with the account's identity, unless it is signed.
async fn sign_device(client: &Client) -> Result<(), CryptoError> {
    if own_device(client).await?.is_cross_signed_by_owner() {
        return Ok(());
    }
    // The signature may be on the server and not in the store yet.
    ask_and_sign(client).await
}

/// This device as the store has it.
async fn own_device(client: &Client) -> Result<Device, CryptoError> {
    let device = client.encryption().get_own_device().await;
    device
        .map_err(CryptoError::at("device lookup"))?
        .ok_or(CryptoError::NoSession)
}

/// Asks the homeserver for the account's own user's keys, whatever the store
/// has: the SDK reads anew whether this device is verified after such an
/// answer and at no other time. Then signs the device if the server has it
/// unsigned, and asks once more, since a signature that was uploaded is in
/// neither the store nor that reading.
pub(super) async fn ask_and_sign(client: &Client) -> Result<(), CryptoError> {
    ask_own_user(client).await?;
    let device = own_device(client).await?;
    if device.is_cross_signed_by_owner() {
        return Ok(());
    }
    device
        .verify()
        .await
        .map_err(CryptoError::at("device signature"))?;
    // The device is signed, whether or not this is answered.
    let _seen = ask_own_user(client).await;
    Ok(())
}

/// Asks the homeserver for the account's own user's keys, which has the store
/// hold every device the user has by then, and signs nothing.
pub(super) async fn ask_own_user(client: &Client) -> Result<(), CryptoError> {
    let user = client.user_id().ok_or(CryptoError::NoSession)?;
    let answer = client.encryption().request_user_identity(user).await;
    answer.map_err(CryptoError::at("identity query"))?;
    Ok(())
}

/// Deletes the account's key backup on its server and forgets its key.
async fn delete_backup(client: &Client) -> Result<(), CryptoError> {
    client
        .encryption()
        .backups()
        .disable_and_delete()
        .await
        .map_err(CryptoError::at("backup deletion"))
}

/// Makes a new backup and new secret storage, and gives the recovery key.
/// The SDK refuses beside a backup that this device does not use, which is
/// one an earlier try made and lost the answer to; the core then has it
/// deleted before the next try.
async fn set_up_recovery(client: &Client) -> Result<RecoveryKey, StepAnswer> {
    let recovery = client.encryption().recovery();
    match recovery.enable().wait_for_backups_to_upload().await {
        Ok(key) => Ok(crypto::recovery_key(key)),
        Err(e) => {
            fault::failed("set_up_recovery", &e);
            Err(match e {
                RecoveryError::BackupExistsOnServer => StepAnswer::BackupInTheWay,
                _ => StepAnswer::Failed,
            })
        }
    }
}

/// A recovery state as the core names it.
#[must_use]
pub const fn core_recovery(status: RecoveryStatus) -> Recovery {
    match status {
        RecoveryStatus::Unknown => Recovery::Unknown,
        RecoveryStatus::Disabled => Recovery::Disabled,
        RecoveryStatus::Enabled => Recovery::Enabled,
        RecoveryStatus::Incomplete => Recovery::Incomplete,
    }
}
