// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The identity reset: which call an account makes next, from the user's
//! confirmation to the new recovery key, and which safer ways the dialog
//! names first; what counts as the server having taken the new keys; what
//! else may touch the account's recovery meanwhile; and when the reset's
//! button is shown (D390). Beside it, in the submodule `own_keys`, when an
//! account asks the server for the keys of its own user: after each return of
//! its connection, and again while its own device reads as unverified (D393,
//! D396, IR-20 to IR-26, [`own_keys_step`]).
//!
//! Component 106 of [verification.md](../../../docs/verification.md),
//! properties IR-1 to IR-19. A reset gives the account a new cross-signing
//! identity, a new key backup and a new recovery key. The old backup is
//! deleted only once the server took the new keys, so every reset that ends
//! before that has changed nothing.
//!
//! The account actor in `kyubi-matrix` keeps one [`Stage`], which starts
//! [`Stage::Idle`]. It turns each of the user's commands and each answer
//! into a [`ResetInput`], calls [`step`], keeps the stage it gets back and
//! carries out the [`ResetAction`], if there is one. It decides nothing
//! itself (D15, D18). It feeds exactly one answer for each request it was
//! told to make, also when the request could not be sent. No answer carries
//! a number of its reset: a reset neither ends nor makes another request
//! while one is out (IR-8), so there is no answer of an older one.
//!
//! The answers to the requests before the keys are taken are the core's too:
//! the actor gives [`ask_answer`] and [`check_answer`] how the call ended and
//! what it read in the crypto store, and [`authentication`] what the server
//! wants, and feeds what they return.
//!
//! What each stage waits for, and what that gets:
//!
//! | Stage | Input | Next stage, action |
//! |---|---|---|
//! | `Idle` | `Confirm` | `Asking`, `Ask`; or refused: `Verifying`, `Recovering` |
//! | `Asking` | `Asked`: taken | `Signing`, `Sign` |
//! | | wants a password, or an approval | `Password`, or `Approval` |
//! | | wants something else, or failed | the end, as that |
//! | `Password` | `PasswordGiven` | `CheckingPassword`, `SendPassword` |
//! | `Approval` | `Approved` | `CheckingApproval`, `AwaitApproval` |
//! | `CheckingPassword` | `Checked`: taken | `Signing`, `Sign` |
//! | | the wrong password | `Password` |
//! | | stopped | the end, as cancelled |
//! | | anything else | the end, as failed |
//! | `CheckingApproval` | `Checked`: taken | `Signing`, `Sign` |
//! | | not approved in time | `Approval` |
//! | | stopped | the end, as cancelled |
//! | | anything else | the end, as failed |
//! | `Signing`, `DeletingBackup`, `SettingUpRecovery` | its own `StepDone`, done | the next step's stage and action; after the last, the end, finished |
//! | | its own `StepDone`, failed | `Stopped` at that step |
//! | `SettingUpRecovery` | its own `StepDone`, a backup in the way | `Stopped` at the deletion |
//! | `Stopped` | `Retry` | the stage and the action of the step it stopped at |
//!
//! `Cancel` ends `Password` and `Approval` at once, unchanged. `Asking` and
//! the two `Checking` stages remember the first one, and end at the answer,
//! as cancelled, unless that is that the server took the keys, or that the
//! request failed, which ends the reset as failed. The two `Checking` stages
//! tell the actor to stop waiting as well. After the keys are taken nothing
//! can be cancelled. A `Confirm` outside `Idle` is refused as `Busy`. Every
//! other input changes nothing and gets no action.
use crate::registry::same_text;
use vstd::prelude::*;

mod own_keys;

pub use own_keys::{
    FIRST_WAIT_MS, MOST_ASKS, OwnDevice, OwnKeys, OwnKeysAction, OwnKeysFacts, OwnKeysInput,
    OwnKeysWork, SECOND_WAIT_MS, own_keys_step,
};

verus! {

/// IR-1. The user's confirmation: it starts a reset when none is running, no
/// verification between the account's own devices is going and recovery is
/// not being set up or used, and is refused with the first of these reasons
/// that holds otherwise.
pub closed spec fn spec_confirm(stage: Stage, verifying: bool, recovering: bool) -> (
    Stage,
    Option<ResetAction>,
) {
    if spec_running(stage) {
        (stage, Some(ResetAction::Refuse(Why::Busy)))
    } else if verifying {
        (stage, Some(ResetAction::Refuse(Why::Verifying)))
    } else if recovering {
        (stage, Some(ResetAction::Refuse(Why::Recovering)))
    } else {
        (Stage::Asking { cancelled: false }, Some(ResetAction::Ask))
    }
}

/// IR-6. One of the three steps after the server took the keys, begun or
/// tried again: the stage that waits for it and the request it is.
pub closed spec fn spec_start(step: ResetStep) -> (Stage, Option<ResetAction>) {
    match step {
        ResetStep::Sign => (Stage::Signing, Some(ResetAction::Sign)),
        ResetStep::DeleteBackup => (Stage::DeletingBackup, Some(ResetAction::DeleteBackup)),
        ResetStep::SetUpRecovery => (Stage::SettingUpRecovery, Some(ResetAction::SetUpRecovery)),
    }
}

/// IR-5. The end of a reset that changed nothing, and what ended it.
pub closed spec fn spec_unchanged(cause: Cause) -> (Stage, Option<ResetAction>) {
    (Stage::Idle, Some(ResetAction::End(Outcome::Unchanged(cause))))
}

/// IR-2, IR-3. The server's answer to the first request. Taken keys are
/// signed with, and a request that failed ends the reset as failed, cancelled
/// or not; every other answer ends a cancelled reset as cancelled.
pub closed spec fn spec_asked(cancelled: bool, answer: ServerAnswer) -> (
    Stage,
    Option<ResetAction>,
) {
    if answer is Taken {
        spec_start(ResetStep::Sign)
    } else if answer is Failed {
        spec_unchanged(Cause::Failed)
    } else if cancelled {
        spec_unchanged(Cause::Cancelled)
    } else {
        match answer {
            ServerAnswer::WantsPassword => (Stage::Password, None),
            ServerAnswer::WantsApproval => (Stage::Approval, None),
            _ => spec_unchanged(Cause::WantsOther),
        }
    }
}

/// IR-2, IR-3. The answer to a password or to a wait for the approval, where
/// `again` is the one answer that leads back to the user, at `back`. A
/// request that failed ends the reset as failed, cancelled or not, and a wait
/// that was stopped ends it as cancelled.
pub closed spec fn spec_checked(
    cancelled: bool,
    answer: CheckAnswer,
    again: CheckAnswer,
    back: Stage,
) -> (Stage, Option<ResetAction>) {
    if answer is Taken {
        spec_start(ResetStep::Sign)
    } else if answer is Failed {
        spec_unchanged(Cause::Failed)
    } else if answer is Stopped || cancelled {
        spec_unchanged(Cause::Cancelled)
    } else if answer == again {
        (back, None)
    } else {
        spec_unchanged(Cause::Failed)
    }
}

/// IR-3. The user's cancel. A stage that waits for the user ends at once; one
/// with a request out remembers it, and the answer to a password or to the
/// wait for the approval is waited for no longer, which is said once; no
/// other stage takes it.
pub closed spec fn spec_cancel(stage: Stage) -> (Stage, Option<ResetAction>) {
    match stage {
        Stage::Password => spec_unchanged(Cause::Cancelled),
        Stage::Approval => spec_unchanged(Cause::Cancelled),
        Stage::Asking { .. } => (Stage::Asking { cancelled: true }, None),
        Stage::CheckingPassword { cancelled } => (
            Stage::CheckingPassword { cancelled: true },
            if cancelled {
                None
            } else {
                Some(ResetAction::StopWaiting)
            },
        ),
        Stage::CheckingApproval { cancelled } => (
            Stage::CheckingApproval { cancelled: true },
            if cancelled {
                None
            } else {
                Some(ResetAction::StopWaiting)
            },
        ),
        _ => (stage, None),
    }
}

/// IR-6, IR-16. The end of the step the stage waits for: the next step, the
/// end of the reset after the last one, or a stop. It stops at the step that
/// failed, but at the deletion when a backup was in the way of the new one.
pub closed spec fn spec_step_done(step: ResetStep, answer: StepAnswer) -> (
    Stage,
    Option<ResetAction>,
) {
    if answer is Done {
        match step {
            ResetStep::Sign => spec_start(ResetStep::DeleteBackup),
            ResetStep::DeleteBackup => spec_start(ResetStep::SetUpRecovery),
            ResetStep::SetUpRecovery => (Stage::Idle, Some(ResetAction::End(Outcome::Finished))),
        }
    } else if answer is BackupInTheWay && step is SetUpRecovery {
        (Stage::Stopped { at: ResetStep::DeleteBackup }, None)
    } else {
        (Stage::Stopped { at: step }, None)
    }
}

/// IR-1 to IR-7, IR-16. The whole rule: the next stage and the action, if any, of
/// one input. An input the stage does not wait for leaves it as it is and
/// gets no action, except a `Confirm`, which is refused.
pub closed spec fn spec_step(stage: Stage, input: ResetInput) -> (Stage, Option<ResetAction>) {
    match input {
        ResetInput::Confirm { verifying, recovering } => spec_confirm(stage, verifying, recovering),
        ResetInput::Asked(answer) => match stage {
            Stage::Asking { cancelled } => spec_asked(cancelled, answer),
            _ => (stage, None),
        },
        ResetInput::PasswordGiven => match stage {
            Stage::Password => (
                Stage::CheckingPassword { cancelled: false },
                Some(ResetAction::SendPassword),
            ),
            _ => (stage, None),
        },
        ResetInput::Approved => match stage {
            Stage::Approval => (
                Stage::CheckingApproval { cancelled: false },
                Some(ResetAction::AwaitApproval),
            ),
            _ => (stage, None),
        },
        ResetInput::Checked(answer) => match stage {
            Stage::CheckingPassword { cancelled } => spec_checked(
                cancelled,
                answer,
                CheckAnswer::WrongPassword,
                Stage::Password,
            ),
            Stage::CheckingApproval { cancelled } => spec_checked(
                cancelled,
                answer,
                CheckAnswer::NotApproved,
                Stage::Approval,
            ),
            _ => (stage, None),
        },
        ResetInput::Cancel => spec_cancel(stage),
        ResetInput::StepDone { step, answer } => if stage == spec_start(step).0 {
            spec_step_done(step, answer)
        } else {
            (stage, None)
        },
        ResetInput::Retry => match stage {
            Stage::Stopped { at } => spec_start(at),
            _ => (stage, None),
        },
    }
}

/// IR-10. Whether a reset is running: at every stage but `Idle`, a stopped
/// one included.
pub closed spec fn spec_running(stage: Stage) -> bool {
    match stage {
        Stage::Idle => false,
        _ => true,
    }
}

/// IR-11. Which ways that lose nothing the dialog names: each one that is not
/// known not to exist.
pub closed spec fn spec_safer_ways(
    last_device: Option<bool>,
    recovery_off: Option<bool>,
) -> SaferWays {
    SaferWays { device: last_device != Some(true), key: recovery_off != Some(true) }
}

/// IR-7. The design's table, by stage: whether a stage waits for an input.
/// `Cancel` counts where the design lets the user cancel, and has not been
/// remembered yet.
pub closed spec fn spec_waits_for(stage: Stage, input: ResetInput) -> bool {
    match stage {
        Stage::Idle => input is Confirm,
        Stage::Asking { cancelled } => input is Asked || input is Cancel && !cancelled,
        Stage::Password => input is PasswordGiven || input is Cancel,
        Stage::Approval => input is Approved || input is Cancel,
        Stage::CheckingPassword { cancelled } => input is Checked || input is Cancel && !cancelled,
        Stage::CheckingApproval { cancelled } => input is Checked || input is Cancel && !cancelled,
        Stage::Signing => input matches ResetInput::StepDone { step, .. } && step is Sign,
        Stage::DeletingBackup => input matches ResetInput::StepDone { step, .. }
            && step is DeleteBackup,
        Stage::SettingUpRecovery => input matches ResetInput::StepDone { step, .. }
            && step is SetUpRecovery,
        Stage::Stopped { .. } => input is Retry,
    }
}

/// IR-18. The input that one of the user's moves is, of a confirmation that
/// nothing speaks against.
pub closed spec fn spec_moved(by_user: UserMove) -> ResetInput {
    match by_user {
        UserMove::Confirm => ResetInput::Confirm { verifying: false, recovering: false },
        UserMove::Password => ResetInput::PasswordGiven,
        UserMove::Approved => ResetInput::Approved,
        UserMove::Cancel => ResetInput::Cancel,
        UserMove::Retry => ResetInput::Retry,
    }
}

/// IR-13. Whether the server took the new keys, from the crypto store alone:
/// both reads of the account's own master key succeeded, the later one found
/// a key and not the one from before the request, and this device holds the
/// private keys of the identity in the store.
pub closed spec fn spec_keys_taken(keys: StoreReads) -> bool {
    keys.private == Some(true) && match keys.now {
        StoredKey::Key(now) => match keys.before {
            StoredKey::Unread => false,
            StoredKey::Missing => true,
            StoredKey::Key(before) => before@ != now@,
        },
        _ => false,
    }
}

/// IR-14. Whether the account's password alone completes a flow: one of its
/// stages wants the password and is not completed, and every other one is
/// completed.
pub closed spec fn spec_password_completes(flow: Seq<AuthStage>) -> bool {
    exists|i: int|
        {
            &&& 0 <= i < flow.len()
            &&& #[trigger] flow[i] == (AuthStage { password: true, completed: false })
            &&& forall|j: int| 0 <= j < flow.len() && j != i ==> (#[trigger] flow[j]).completed
        }
}

/// The flows an exec function was given, as sequences.
pub closed spec fn spec_flows(flows: Seq<Vec<AuthStage>>) -> Seq<Seq<AuthStage>> {
    flows.map_values(|flow: Vec<AuthStage>| flow@)
}

/// IR-14. How the user can authenticate: on the server's own page where the
/// server offers that, else by a password where one flow needs nothing more.
pub closed spec fn spec_authentication(
    approval: bool,
    flows: Seq<Seq<AuthStage>>,
) -> Authentication {
    if approval {
        Authentication::Approval
    } else if exists|i: int| 0 <= i < flows.len() && spec_password_completes(#[trigger] flows[i]) {
        Authentication::Password
    } else {
        Authentication::Other
    }
}

/// IR-15. The answer to the first request, from how its call ended and what
/// the store says.
pub closed spec fn spec_ask_answer(end: AskEnd, taken: bool) -> ServerAnswer {
    if taken {
        ServerAnswer::Taken
    } else {
        match end {
            AskEnd::Wants(Authentication::Password) => ServerAnswer::WantsPassword,
            AskEnd::Wants(Authentication::Approval) => ServerAnswer::WantsApproval,
            AskEnd::Wants(Authentication::Other) => ServerAnswer::WantsOther,
            AskEnd::Done => ServerAnswer::Failed,
            AskEnd::Failed => ServerAnswer::Failed,
        }
    }
}

/// IR-15. The answer to a password or to the wait for an approval, from how
/// the call ended, whether the actor stopped it, and what the store says.
pub closed spec fn spec_check_answer(
    given: Given,
    end: CheckEnd,
    stopped: bool,
    taken: bool,
) -> CheckAnswer {
    if taken {
        CheckAnswer::Taken
    } else {
        match (end, given) {
            (CheckEnd::Done, _) => if stopped {
                CheckAnswer::Stopped
            } else {
                CheckAnswer::Failed
            },
            (CheckEnd::Refused, Given::Password) => CheckAnswer::WrongPassword,
            (CheckEnd::TimedOut, Given::Approval) => CheckAnswer::NotApproved,
            _ => CheckAnswer::Failed,
        }
    }
}

/// IR-17. Whether one of the four acts on the account's recovery or on this
/// device's trust may begin: none while a reset runs, and a new recovery key
/// only while recovery is enabled.
pub closed spec fn spec_may_act(stage: Stage, recovery: Recovery, act: RecoveryAct) -> Result<
    (),
    ActRefusal,
> {
    if spec_running(stage) {
        Err(ActRefusal::Resetting)
    } else if act is NewKey && !(recovery is Enabled) {
        Err(ActRefusal::NoRecovery)
    } else {
        Ok(())
    }
}

/// IR-19. Whether the reset's button is shown: no reset runs, and this device
/// is known not to be verified or recovery is incomplete.
pub closed spec fn spec_shows_reset(
    stage: Stage,
    verified: Option<bool>,
    recovery: Recovery,
) -> bool {
    !spec_running(stage) && (verified == Some(false) || recovery is Incomplete)
}

/// The stage after a run of inputs from `start`, each answered by
/// [`spec_step`].
pub closed spec fn spec_run(start: Stage, inputs: Seq<ResetInput>) -> Stage
    decreases inputs.len(),
{
    if inputs.len() == 0 {
        start
    } else {
        spec_step(spec_run(start, inputs.drop_last()), inputs.last()).0
    }
}

/// The action the `i`-th input of a run gets, the run starting where every
/// account starts, with no reset running.
pub closed spec fn spec_action_at(inputs: Seq<ResetInput>, i: int) -> Option<ResetAction> {
    spec_step(spec_run(Stage::Idle, inputs.take(i)), inputs[i]).1
}

/// Whether an action ends a reset or begins one.
pub closed spec fn spec_ends_or_begins(action: Option<ResetAction>) -> bool {
    match action {
        Some(ResetAction::End(_)) => true,
        Some(ResetAction::Ask) => true,
        _ => false,
    }
}

/// Whether the reset that input `k` began is still the one going when input
/// `j` comes: `k` got `Ask`, and no reset ended or began between the two.
pub closed spec fn spec_same_reset(inputs: Seq<ResetInput>, k: int, j: int) -> bool {
    &&& 0 <= k < j <= inputs.len()
    &&& spec_action_at(inputs, k) == Some(ResetAction::Ask)
    &&& forall|m: int| k < m < j ==> !spec_ends_or_begins(#[trigger] spec_action_at(inputs, m))
}

/// IR-4. Whether, when input `j` comes, the server took the new keys at input
/// `t` in the reset that input `k` began and that is still going: `t` is the
/// server's answer that it took them, and it was the answer the reset waited
/// for, since it got `Sign`.
pub closed spec fn spec_taken_since(inputs: Seq<ResetInput>, k: int, t: int, j: int) -> bool {
    &&& spec_same_reset(inputs, k, j)
    &&& k < t < j
    &&& inputs[t] == ResetInput::Asked(ServerAnswer::Taken) || inputs[t] == ResetInput::Checked(
        CheckAnswer::Taken,
    )
    &&& spec_action_at(inputs, t) == Some(ResetAction::Sign)
}

/// IR-6. As [`spec_taken_since`], and the device was signed at input `s`, `j`
/// itself or one before it, which got the deletion.
pub closed spec fn spec_signed_since(
    inputs: Seq<ResetInput>,
    k: int,
    t: int,
    s: int,
    j: int,
) -> bool {
    &&& spec_taken_since(inputs, k, t, j)
    &&& t < s <= j
    &&& s < inputs.len()
    &&& inputs[s] == (ResetInput::StepDone { step: ResetStep::Sign, answer: StepAnswer::Done })
    &&& spec_action_at(inputs, s) == Some(ResetAction::DeleteBackup)
}

/// IR-6. As [`spec_signed_since`], and the old backup was deleted at input
/// `d`, `j` itself or one before it, which got the new recovery.
pub closed spec fn spec_deleted_since(
    inputs: Seq<ResetInput>,
    k: int,
    t: int,
    s: int,
    d: int,
    j: int,
) -> bool {
    &&& spec_signed_since(inputs, k, t, s, j)
    &&& s < d <= j
    &&& d < inputs.len()
    &&& inputs[d] == (ResetInput::StepDone {
        step: ResetStep::DeleteBackup,
        answer: StepAnswer::Done,
    })
    &&& spec_action_at(inputs, d) == Some(ResetAction::SetUpRecovery)
}

/// IR-8. Whether an action is a request that the actor feeds an answer for.
/// `StopWaiting` is none: the wait it cuts short answers.
pub closed spec fn spec_is_request(action: Option<ResetAction>) -> bool {
    match action {
        Some(ResetAction::Ask) => true,
        Some(ResetAction::SendPassword) => true,
        Some(ResetAction::AwaitApproval) => true,
        Some(ResetAction::Sign) => true,
        Some(ResetAction::DeleteBackup) => true,
        Some(ResetAction::SetUpRecovery) => true,
        _ => false,
    }
}

/// IR-8. Whether an input is an answer to a request.
pub closed spec fn spec_answers(input: ResetInput, action: Option<ResetAction>) -> bool {
    match action {
        Some(ResetAction::Ask) => input is Asked,
        Some(ResetAction::SendPassword) => input is Checked,
        Some(ResetAction::AwaitApproval) => input is Checked,
        Some(ResetAction::Sign) => input matches ResetInput::StepDone { step, .. } && step is Sign,
        Some(ResetAction::DeleteBackup) => input matches ResetInput::StepDone { step, .. }
            && step is DeleteBackup,
        Some(ResetAction::SetUpRecovery) => input matches ResetInput::StepDone { step, .. }
            && step is SetUpRecovery,
        _ => false,
    }
}

/// IR-8. Whether input `m` answers the request that input `i` got.
pub closed spec fn spec_answered_at(inputs: Seq<ResetInput>, i: int, m: int) -> bool {
    &&& i < m < inputs.len()
    &&& spec_answers(inputs[m], spec_action_at(inputs, i))
}

/// One of the three steps after the server took the new keys, in their order.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ResetStep {
    /// Sign this device with the new keys.
    Sign,
    /// Delete the old key backup on the server.
    DeleteBackup,
    /// Make a new key backup, new secret storage and the new recovery key.
    SetUpRecovery,
}

/// Where an account's identity reset stands. An account starts at `Idle`, and
/// the actor keeps no stage but the one [`step`] gave it last.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    /// No reset is running.
    Idle,
    /// The new keys were offered to the server, which has not answered.
    Asking {
        /// Whether the user asked to cancel since.
        cancelled: bool,
    },
    /// The server wants the account's password: the user gives it or cancels.
    Password,
    /// The server wants an approval on its own page: the user says that they
    /// approved the reset, or cancels.
    Approval,
    /// The password was sent, and the server has not answered.
    CheckingPassword {
        /// Whether the user asked to cancel since.
        cancelled: bool,
    },
    /// The server is being asked until it sees the approval, for two minutes.
    CheckingApproval {
        /// Whether the user asked to cancel since.
        cancelled: bool,
    },
    /// The server took the new keys, and this device is being signed.
    Signing,
    /// The old backup is being deleted.
    DeletingBackup,
    /// The new backup, secret storage and recovery key are being made.
    SettingUpRecovery,
    /// The server took the new keys and a step after that failed: the user
    /// tries that step again.
    Stopped {
        /// The step that failed.
        at: ResetStep,
    },
}

/// The server's answer to the new keys offered without authentication.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ServerAnswer {
    /// It holds the new keys: the account's own master key in the store is
    /// not the one from before the request, whatever the call returned.
    Taken,
    /// It wants the account's password.
    WantsPassword,
    /// It wants an approval on its own page (`m.oauth`).
    WantsApproval,
    /// It wants an authentication kyubi does not offer.
    WantsOther,
    /// The request failed, was lost or could not be sent, or the call says it
    /// succeeded and the store does not: the keys were not taken as far as
    /// the store knows.
    Failed,
}

/// How one of the three steps ended.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum StepAnswer {
    /// It succeeded.
    Done,
    /// It failed, or could not be begun.
    Failed,
    /// The server has a key backup that this device does not use, so no new
    /// one can be made: [`ResetStep::SetUpRecovery`] alone ends so.
    BackupInTheWay,
}

/// The server's answer to a password, or to the wait for an approval.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CheckAnswer {
    /// It holds the new keys, as for [`ServerAnswer::Taken`].
    Taken,
    /// It refused the password.
    WrongPassword,
    /// It saw no approval within the two minutes.
    NotApproved,
    /// The wait was stopped, as [`ResetAction::StopWaiting`] asked, before
    /// the server took the keys.
    Stopped,
    /// Anything else: the request failed, was lost or could not be sent.
    Failed,
}

/// What happened: a command of the user's, or an answer to a request.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ResetInput {
    /// The user confirmed the reset in the dialog that says what it costs.
    Confirm {
        /// Whether a verification between the account's own devices is going.
        verifying: bool,
        /// Whether recovery is being set up or used.
        recovering: bool,
    },
    /// The answer to [`ResetAction::Ask`].
    Asked(ServerAnswer),
    /// The user gave a password. The actor holds it; the core never sees it.
    PasswordGiven,
    /// The user says that they approved the reset on the server's page.
    Approved,
    /// The answer to [`ResetAction::SendPassword`] or
    /// [`ResetAction::AwaitApproval`].
    Checked(CheckAnswer),
    /// The user cancels.
    Cancel,
    /// The answer to [`ResetAction::Sign`], [`ResetAction::DeleteBackup`] or
    /// [`ResetAction::SetUpRecovery`].
    StepDone {
        /// The step that ended.
        step: ResetStep,
        /// How it ended.
        answer: StepAnswer,
    },
    /// The user tries the step again that failed.
    Retry,
}

/// Why a confirmation was refused.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// A reset is running already, or stopped at a step to try again.
    Busy,
    /// A verification between the account's own devices is going.
    Verifying,
    /// Recovery is being set up or used.
    Recovering,
}

/// What ended a reset that changed nothing.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Cause {
    /// The user cancelled, and no request failed after that.
    Cancelled,
    /// The server wants an authentication kyubi does not offer.
    WantsOther,
    /// The request failed or its answer was lost, whether the user had
    /// cancelled or not: the server may have taken the keys all the same.
    Failed,
}

/// How a reset ended.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// The account has its new identity, backup and recovery key, which is
    /// shown once.
    Finished,
    /// The server did not say it took the new keys, and nothing was deleted:
    /// the account has its old key backup and secret storage.
    Unchanged(Cause),
}

/// What the actor must do.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ResetAction {
    /// Make new keys and offer them to the server. Feed
    /// [`ResetInput::Asked`].
    Ask,
    /// Offer them again with the password the user gave. Feed
    /// [`ResetInput::Checked`].
    SendPassword,
    /// Offer them again until the server sees the approval, for two minutes.
    /// Feed [`ResetInput::Checked`].
    AwaitApproval,
    /// Stop the wait that [`ResetAction::SendPassword`] or
    /// [`ResetAction::AwaitApproval`] began. It gets no answer of its own: the
    /// wait's answer still comes, and decides.
    StopWaiting,
    /// Sign this device with the new keys, if that is not done yet. Feed
    /// [`ResetInput::StepDone`].
    Sign,
    /// Delete the key backup on the server: the old one, or one that was in
    /// the way of the new one. Feed [`ResetInput::StepDone`].
    DeleteBackup,
    /// Make a new key backup, new secret storage and the new recovery key.
    /// Feed [`ResetInput::StepDone`].
    SetUpRecovery,
    /// Answer the user's confirmation with an error: no reset was started.
    Refuse(Why),
    /// Tell the user how the reset ended. No reset is running any more.
    End(Outcome),
}

/// The ways out that lose nothing, which the dialog names before the user
/// confirms.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct SaferWays {
    /// Verify this device from another one.
    pub device: bool,
    /// Give the recovery key.
    pub key: bool,
}

/// One of the user's moves in a reset, as a button or a command names it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum UserMove {
    /// Confirm the reset.
    Confirm,
    /// Give the password.
    Password,
    /// Say that the reset was approved on the server's page.
    Approved,
    /// Cancel.
    Cancel,
    /// Try the step again that failed.
    Retry,
}

/// One read of the account's own public master key in the crypto store.
pub enum StoredKey {
    /// It could not be read.
    Unread,
    /// The store has no identity of the account.
    Missing,
    /// The key, as unpadded base64.
    Key(String),
}

/// What the crypto store said around one request.
pub struct StoreReads {
    /// The account's own master key, read before the request.
    pub before: StoredKey,
    /// The same, read after the request's call ended.
    pub now: StoredKey,
    /// Whether this device holds all private keys of the identity in the
    /// store, read after the call ended; `None` when that could not be read.
    pub private: Option<bool>,
}

/// One stage of a way to authenticate that the server offers.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct AuthStage {
    /// Whether it is the account's password (`m.login.password`).
    pub password: bool,
    /// Whether the server says that it was completed.
    pub completed: bool,
}

/// How the user can authenticate the new keys.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Authentication {
    /// With the account's password alone.
    Password,
    /// By an approval on the server's own page.
    Approval,
    /// In no way kyubi offers.
    Other,
}

/// How the call for [`ResetAction::Ask`] ended.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum AskEnd {
    /// It says that it is done, with no authentication wanted.
    Done,
    /// The server wants the user to authenticate.
    Wants(Authentication),
    /// It failed, or could not be made.
    Failed,
}

/// What the user gave to authenticate: which request a check answers.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Given {
    /// A password: [`ResetAction::SendPassword`].
    Password,
    /// An approval: [`ResetAction::AwaitApproval`].
    Approval,
}

/// How the call for [`ResetAction::SendPassword`] or
/// [`ResetAction::AwaitApproval`] ended.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CheckEnd {
    /// It says that it is done, which it also says when it was stopped.
    Done,
    /// The server refused the authentication and said why.
    Refused,
    /// The two minutes were over.
    TimedOut,
    /// It failed in another way, or could not be made.
    Failed,
}

/// The account's recovery, one to one from the SDK's `RecoveryState`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Recovery {
    /// Not known yet.
    Unknown,
    /// No secret storage is set up.
    Disabled,
    /// Secret storage is set up, and this device holds every secret.
    Enabled,
    /// Secret storage is set up, and this device misses a secret.
    Incomplete,
}

/// What else touches the account's recovery, or this device's trust.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RecoveryAct {
    /// Set up recovery.
    SetUp,
    /// Give the recovery key.
    UseKey,
    /// Make a new recovery key, after which the old one is of no use.
    NewKey,
    /// Verify this device with another one.
    VerifyDevice,
}

/// Why one of the four was refused.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ActRefusal {
    /// A reset is running, or stopped at a step to try again.
    Resetting,
    /// Recovery is not known to be enabled, so there is no key to replace.
    NoRecovery,
}

/// Decides what an account's identity reset does about one input: the stage
/// to keep and the action to carry out, if there is one.
///
/// - IR-1: `Ask` answers only a `Confirm` at `Idle` with no verification
///   between the account's own devices going and recovery not being set up or
///   used. Any other `Confirm` gets `Refuse` with its reason and changes
///   nothing: `Busy` before `Verifying` before `Recovering`.
/// - IR-2: the server's answer that it took the keys gets `Sign`. That it
///   wants a password or an approval leads to the user, as do a wrong
///   password and an approval that did not come in time. Any other answer
///   ends the reset, unchanged.
/// - IR-3: `Cancel` ends the reset at `Password` and `Approval`. While a
///   request before the keys are taken is out it is remembered, and that
///   request's answer ends the reset, unless the keys were taken: as failed
///   when the request failed, else as cancelled. `StopWaiting` answers the
///   first `Cancel` at `CheckingPassword` and `CheckingApproval` alone. Every
///   other stage ignores a `Cancel`.
/// - IR-4: `DeleteBackup` answers only a signing that succeeded, or a `Retry`
///   of a reset that stopped at the deletion. Over a run, the server took the keys before
///   it in the same reset.
/// - IR-5: a reset ends unchanged only before the server took the keys.
/// - IR-6: after that the three steps follow one another. A step that failed
///   stops the reset there, `Retry` takes up the same step, and the reset ends
///   only as finished, when the last step succeeded.
/// - IR-16: a backup in the way of the new one stops the reset at the
///   deletion instead, so that the `Retry` deletes it first.
/// - IR-7: any other input changes nothing and gets no action.
/// - IR-12: the function has no precondition and never panics, and its answer
///   depends only on its arguments.
pub fn step(stage: Stage, input: ResetInput) -> (r: (Stage, Option<ResetAction>))
    ensures
        r == spec_step(stage, input),
        // IR-1. A reset starts exactly with a confirmation nothing speaks
        // against.
        r.1 == Some(ResetAction::Ask) <==> stage is Idle && input == (ResetInput::Confirm {
            verifying: false,
            recovering: false,
        }),
        r.1 == Some(ResetAction::Refuse(Why::Busy)) <==> !(stage is Idle) && input is Confirm,
        r.1 == Some(ResetAction::Refuse(Why::Verifying)) <==> stage is Idle && (input == (
        ResetInput::Confirm { verifying: true, recovering: false }) || input == (
        ResetInput::Confirm { verifying: true, recovering: true })),
        r.1 == Some(ResetAction::Refuse(Why::Recovering)) <==> stage is Idle && input == (
        ResetInput::Confirm { verifying: false, recovering: true }),
        // IR-2. What the user gives is sent, exactly where it is waited for.
        r.1 == Some(ResetAction::SendPassword) <==> stage is Password && input is PasswordGiven,
        r.1 == Some(ResetAction::AwaitApproval) <==> stage is Approval && input is Approved,
        // IR-2. The user is asked for a password exactly when the server
        // wants one or refused the last, and to approve exactly when it wants
        // that or saw no approval in time, unless they cancelled.
        r.0 is Password && !(stage is Password) <==> {
            ||| stage == (Stage::Asking { cancelled: false }) && input == ResetInput::Asked(
                ServerAnswer::WantsPassword,
            )
            ||| stage == (Stage::CheckingPassword { cancelled: false }) && input
                == ResetInput::Checked(CheckAnswer::WrongPassword)
        },
        r.0 is Approval && !(stage is Approval) <==> {
            ||| stage == (Stage::Asking { cancelled: false }) && input == ResetInput::Asked(
                ServerAnswer::WantsApproval,
            )
            ||| stage == (Stage::CheckingApproval { cancelled: false }) && input
                == ResetInput::Checked(CheckAnswer::NotApproved)
        },
        // IR-3. A cancel is remembered exactly while a request is out, and
        // until its answer.
        r.0 == (Stage::Asking { cancelled: true }) <==> {
            ||| stage is Asking && input is Cancel
            ||| stage == (Stage::Asking { cancelled: true }) && !(input is Asked)
        },
        r.0 == (Stage::CheckingPassword { cancelled: true }) <==> {
            ||| stage is CheckingPassword && input is Cancel
            ||| stage == (Stage::CheckingPassword { cancelled: true }) && !(input is Checked)
        },
        r.0 == (Stage::CheckingApproval { cancelled: true }) <==> {
            ||| stage is CheckingApproval && input is Cancel
            ||| stage == (Stage::CheckingApproval { cancelled: true }) && !(input is Checked)
        },
        r.1 == Some(ResetAction::StopWaiting) <==> (stage == (Stage::CheckingPassword {
            cancelled: false,
        }) || stage == (Stage::CheckingApproval { cancelled: false })) && input is Cancel,
        // IR-2, IR-3, IR-6. The device is signed exactly when the server took
        // the keys, cancelled or not, and when a signing is tried again.
        r.1 == Some(ResetAction::Sign) <==> {
            ||| stage is Asking && input == ResetInput::Asked(ServerAnswer::Taken)
            ||| stage is CheckingPassword && input == ResetInput::Checked(CheckAnswer::Taken)
            ||| stage is CheckingApproval && input == ResetInput::Checked(CheckAnswer::Taken)
            ||| stage == (Stage::Stopped { at: ResetStep::Sign }) && input is Retry
        },
        // IR-4. The backup is deleted exactly after the signing, and when the
        // deletion is tried again.
        r.1 == Some(ResetAction::DeleteBackup) <==> {
            ||| stage is Signing && input == (ResetInput::StepDone {
                step: ResetStep::Sign,
                answer: StepAnswer::Done,
            })
            ||| stage == (Stage::Stopped { at: ResetStep::DeleteBackup }) && input is Retry
        },
        // IR-6. Recovery is set up exactly after the deletion, and when that
        // is tried again.
        r.1 == Some(ResetAction::SetUpRecovery) <==> {
            ||| stage is DeletingBackup && input == (ResetInput::StepDone {
                step: ResetStep::DeleteBackup,
                answer: StepAnswer::Done,
            })
            ||| stage == (Stage::Stopped { at: ResetStep::SetUpRecovery }) && input is Retry
        },
        // IR-6, IR-16. A reset stops exactly at the step that failed, and at
        // the deletion when a backup was in the way of the new one.
        r.0 == (Stage::Stopped { at: ResetStep::Sign }) && r.0 != stage <==> stage is Signing && (
        input == (ResetInput::StepDone { step: ResetStep::Sign, answer: StepAnswer::Failed })
            || input == (ResetInput::StepDone {
            step: ResetStep::Sign,
            answer: StepAnswer::BackupInTheWay,
        })),
        r.0 == (Stage::Stopped { at: ResetStep::DeleteBackup }) && r.0 != stage <==> {
            ||| stage is DeletingBackup && input == (ResetInput::StepDone {
                step: ResetStep::DeleteBackup,
                answer: StepAnswer::Failed,
            })
            ||| stage is DeletingBackup && input == (ResetInput::StepDone {
                step: ResetStep::DeleteBackup,
                answer: StepAnswer::BackupInTheWay,
            })
            ||| stage is SettingUpRecovery && input == (ResetInput::StepDone {
                step: ResetStep::SetUpRecovery,
                answer: StepAnswer::BackupInTheWay,
            })
        },
        r.0 == (Stage::Stopped { at: ResetStep::SetUpRecovery }) && r.0 != stage
            <==> stage is SettingUpRecovery && input == (ResetInput::StepDone {
            step: ResetStep::SetUpRecovery,
            answer: StepAnswer::Failed,
        }),
        // IR-6. It is finished exactly when the last step succeeded.
        r.1 == Some(ResetAction::End(Outcome::Finished)) <==> stage is SettingUpRecovery && input
            == (ResetInput::StepDone { step: ResetStep::SetUpRecovery, answer: StepAnswer::Done }),
        // IR-3, IR-5. It ends as cancelled exactly at the user's cancel where
        // the user is waited for, at the answer that a wait was stopped, and
        // at the answer to a cancelled request that says neither that the
        // keys were taken nor that the request failed.
        r.1 == Some(ResetAction::End(Outcome::Unchanged(Cause::Cancelled))) <==> {
            ||| (stage is Password || stage is Approval) && input is Cancel
            ||| stage == (Stage::Asking { cancelled: true }) && (input == ResetInput::Asked(
                ServerAnswer::WantsPassword,
            ) || input == ResetInput::Asked(ServerAnswer::WantsApproval) || input
                == ResetInput::Asked(ServerAnswer::WantsOther))
            ||| (stage is CheckingPassword || stage is CheckingApproval) && input
                == ResetInput::Checked(CheckAnswer::Stopped)
            ||| (stage == (Stage::CheckingPassword { cancelled: true }) || stage == (
            Stage::CheckingApproval { cancelled: true })) && (input == ResetInput::Checked(
                CheckAnswer::WrongPassword,
            ) || input == ResetInput::Checked(CheckAnswer::NotApproved))
        },
        // IR-2, IR-5. It ends because the server wants something else exactly
        // when it says so and the user did not cancel.
        r.1 == Some(ResetAction::End(Outcome::Unchanged(Cause::WantsOther))) <==> stage == (
        Stage::Asking { cancelled: false }) && input == ResetInput::Asked(ServerAnswer::WantsOther),
        // IR-2, IR-3, IR-5. It ends as failed exactly when a request failed,
        // cancelled or not, and at the other check's answer.
        r.1 == Some(ResetAction::End(Outcome::Unchanged(Cause::Failed))) <==> {
            ||| stage is Asking && input == ResetInput::Asked(ServerAnswer::Failed)
            ||| (stage is CheckingPassword || stage is CheckingApproval) && input
                == ResetInput::Checked(CheckAnswer::Failed)
            ||| stage == (Stage::CheckingPassword { cancelled: false }) && input
                == ResetInput::Checked(CheckAnswer::NotApproved)
            ||| stage == (Stage::CheckingApproval { cancelled: false }) && input
                == ResetInput::Checked(CheckAnswer::WrongPassword)
        },
        // IR-1 to IR-6. The stage each action leaves: the one that waits for
        // the request's answer, with no cancel yet; `Idle` after an end.
        r.1 == Some(ResetAction::Ask) ==> r.0 == (Stage::Asking { cancelled: false }),
        r.1 == Some(ResetAction::SendPassword) ==> r.0 == (Stage::CheckingPassword {
            cancelled: false,
        }),
        r.1 == Some(ResetAction::AwaitApproval) ==> r.0 == (Stage::CheckingApproval {
            cancelled: false,
        }),
        r.1 == Some(ResetAction::Sign) ==> r.0 is Signing,
        r.1 == Some(ResetAction::DeleteBackup) ==> r.0 is DeletingBackup,
        r.1 == Some(ResetAction::SetUpRecovery) ==> r.0 is SettingUpRecovery,
        r.0 is Idle <==> {
            ||| stage is Idle && r.1 != Some(ResetAction::Ask)
            ||| r.1 is Some && r.1->0 is End
        },
        // IR-7. An input the stage does not wait for changes nothing, and
        // gets no action unless it is a confirmation.
        !spec_waits_for(stage, input) ==> r.0 == stage,
        !spec_waits_for(stage, input) && !(input is Confirm) ==> r.1 is None,
{
    match input {
        ResetInput::Confirm { verifying, recovering } => confirm(stage, verifying, recovering),
        ResetInput::Asked(answer) => match stage {
            Stage::Asking { cancelled } => asked(cancelled, answer),
            _ => (stage, None),
        },
        ResetInput::PasswordGiven => match stage {
            Stage::Password => (
                Stage::CheckingPassword { cancelled: false },
                Some(ResetAction::SendPassword),
            ),
            _ => (stage, None),
        },
        ResetInput::Approved => match stage {
            Stage::Approval => (
                Stage::CheckingApproval { cancelled: false },
                Some(ResetAction::AwaitApproval),
            ),
            _ => (stage, None),
        },
        ResetInput::Checked(answer) => match stage {
            Stage::CheckingPassword { cancelled } => checked_password(cancelled, answer),
            Stage::CheckingApproval { cancelled } => checked_approval(cancelled, answer),
            _ => (stage, None),
        },
        ResetInput::Cancel => cancel(stage),
        ResetInput::StepDone { step, answer } => match (step, stage) {
            (ResetStep::Sign, Stage::Signing)
            | (ResetStep::DeleteBackup, Stage::DeletingBackup)
            | (ResetStep::SetUpRecovery, Stage::SettingUpRecovery) => step_done(step, answer),
            _ => (stage, None),
        },
        ResetInput::Retry => match stage {
            Stage::Stopped { at } => start(at),
            _ => (stage, None),
        },
    }
}

/// IR-1. The user's confirmation, or the first reason against it.
fn confirm(stage: Stage, verifying: bool, recovering: bool) -> (r: (Stage, Option<ResetAction>))
    ensures
        r == spec_confirm(stage, verifying, recovering),
{
    if is_running(stage) {
        (stage, Some(ResetAction::Refuse(Why::Busy)))
    } else if verifying {
        (stage, Some(ResetAction::Refuse(Why::Verifying)))
    } else if recovering {
        (stage, Some(ResetAction::Refuse(Why::Recovering)))
    } else {
        (Stage::Asking { cancelled: false }, Some(ResetAction::Ask))
    }
}

/// IR-6. One of the three steps, begun or tried again.
fn start(step: ResetStep) -> (r: (Stage, Option<ResetAction>))
    ensures
        r == spec_start(step),
{
    match step {
        ResetStep::Sign => (Stage::Signing, Some(ResetAction::Sign)),
        ResetStep::DeleteBackup => (Stage::DeletingBackup, Some(ResetAction::DeleteBackup)),
        ResetStep::SetUpRecovery => (Stage::SettingUpRecovery, Some(ResetAction::SetUpRecovery)),
    }
}

/// IR-5. The end of a reset that changed nothing.
fn unchanged(cause: Cause) -> (r: (Stage, Option<ResetAction>))
    ensures
        r == spec_unchanged(cause),
{
    (Stage::Idle, Some(ResetAction::End(Outcome::Unchanged(cause))))
}

/// IR-2, IR-3. The server's answer to the first request.
fn asked(cancelled: bool, answer: ServerAnswer) -> (r: (Stage, Option<ResetAction>))
    ensures
        r == spec_asked(cancelled, answer),
{
    match (answer, cancelled) {
        (ServerAnswer::Taken, _) => start(ResetStep::Sign),
        (ServerAnswer::Failed, _) => unchanged(Cause::Failed),
        (_, true) => unchanged(Cause::Cancelled),
        (ServerAnswer::WantsPassword, false) => (Stage::Password, None),
        (ServerAnswer::WantsApproval, false) => (Stage::Approval, None),
        (ServerAnswer::WantsOther, false) => unchanged(Cause::WantsOther),
    }
}

/// IR-2, IR-3. The answer to a password.
fn checked_password(cancelled: bool, answer: CheckAnswer) -> (r: (Stage, Option<ResetAction>))
    ensures
        r == spec_checked(cancelled, answer, CheckAnswer::WrongPassword, Stage::Password),
{
    match (answer, cancelled) {
        (CheckAnswer::Taken, _) => start(ResetStep::Sign),
        (CheckAnswer::Failed, _) | (CheckAnswer::NotApproved, false) => unchanged(Cause::Failed),
        (CheckAnswer::Stopped, _) | (_, true) => unchanged(Cause::Cancelled),
        (CheckAnswer::WrongPassword, false) => (Stage::Password, None),
    }
}

/// IR-2, IR-3. The answer to the wait for an approval.
fn checked_approval(cancelled: bool, answer: CheckAnswer) -> (r: (Stage, Option<ResetAction>))
    ensures
        r == spec_checked(cancelled, answer, CheckAnswer::NotApproved, Stage::Approval),
{
    match (answer, cancelled) {
        (CheckAnswer::Taken, _) => start(ResetStep::Sign),
        (CheckAnswer::Failed, _) | (CheckAnswer::WrongPassword, false) => unchanged(Cause::Failed),
        (CheckAnswer::Stopped, _) | (_, true) => unchanged(Cause::Cancelled),
        (CheckAnswer::NotApproved, false) => (Stage::Approval, None),
    }
}

/// IR-3. The user's cancel. It is remembered while a request is out, and the
/// first one at a check stops the wait.
fn cancel(stage: Stage) -> (r: (Stage, Option<ResetAction>))
    ensures
        r == spec_cancel(stage),
{
    match stage {
        Stage::Password | Stage::Approval => unchanged(Cause::Cancelled),
        Stage::Asking { .. } => (Stage::Asking { cancelled: true }, None),
        Stage::CheckingPassword { cancelled: false } => (
            Stage::CheckingPassword { cancelled: true },
            Some(ResetAction::StopWaiting),
        ),
        Stage::CheckingApproval { cancelled: false } => (
            Stage::CheckingApproval { cancelled: true },
            Some(ResetAction::StopWaiting),
        ),
        _ => (stage, None),
    }
}

/// IR-6, IR-16. The end of the step under way.
fn step_done(step: ResetStep, answer: StepAnswer) -> (r: (Stage, Option<ResetAction>))
    ensures
        r == spec_step_done(step, answer),
{
    match (answer, step) {
        (StepAnswer::Done, ResetStep::Sign) => start(ResetStep::DeleteBackup),
        (StepAnswer::Done, ResetStep::DeleteBackup) => start(ResetStep::SetUpRecovery),
        (StepAnswer::Done, ResetStep::SetUpRecovery) => (
            Stage::Idle,
            Some(ResetAction::End(Outcome::Finished)),
        ),
        (StepAnswer::BackupInTheWay, ResetStep::SetUpRecovery) => (
            Stage::Stopped { at: ResetStep::DeleteBackup },
            None,
        ),
        _ => (Stage::Stopped { at: step }, None),
    }
}

/// Whether a reset is running. What is refused while it is, [`may_act`] says.
///
/// IR-10: it is at every stage but `Idle`, at one that stopped too.
pub fn is_running(stage: Stage) -> (running: bool)
    ensures
        running == spec_running(stage),
        stage is Idle ==> !running,
        stage is Asking || stage is Password || stage is Approval ==> running,
        stage is CheckingPassword || stage is CheckingApproval ==> running,
        stage is Signing || stage is DeletingBackup || stage is SettingUpRecovery ==> running,
        stage is Stopped ==> running,
{
    !matches!(stage, Stage::Idle)
}

/// Says which ways that lose nothing the dialog names before the user
/// confirms a reset. `last_device` is whether this is the account's last
/// device, `recovery_off` whether recovery is off, each `None` when the read
/// failed or its answer is not known.
///
/// IR-11: a way is left out only when it is known not to exist, and neither
/// read says anything about the other way.
pub fn safer_ways(last_device: Option<bool>, recovery_off: Option<bool>) -> (ways: SaferWays)
    ensures
        ways == spec_safer_ways(last_device, recovery_off),
        last_device == Some(true) ==> !ways.device,
        last_device == Some(false) ==> ways.device,
        last_device is None ==> ways.device,
        recovery_off == Some(true) ==> !ways.key,
        recovery_off == Some(false) ==> ways.key,
        recovery_off is None ==> ways.key,
{
    SaferWays {
        device: !matches!(last_device, Some(true)),
        key: !matches!(recovery_off, Some(true)),
    }
}

/// Says how the user can authenticate the new keys. `approval` is whether the
/// server offers an approval on its own page (`m.oauth`), `flows` the ways it
/// offers otherwise, each with its stages.
///
/// IR-14: an approval where the server offers one; else the password, exactly
/// when some flow has one stage left and that is the password; else nothing
/// that kyubi offers.
pub fn authentication(approval: bool, flows: &[Vec<AuthStage>]) -> (r: Authentication)
    ensures
        r == spec_authentication(approval, spec_flows(flows@)),
        r is Approval <==> approval,
        r is Password <==> !approval && exists|i: int|
            0 <= i < flows@.len() && spec_password_completes(#[trigger] flows@[i]@),
        !approval && flows@.len() == 0 ==> r is Other,
{
    if approval {
        return Authentication::Approval;
    }
    let mut at: usize = 0;
    while at < flows.len()
        invariant
            !approval,
            at <= flows@.len(),
            forall|i: int| 0 <= i < at ==> !spec_password_completes(#[trigger] flows@[i]@),
        decreases flows@.len() - at,
    {
        if password_completes(flows[at].as_slice()) {
            proof {
                assert(spec_flows(flows@)[at as int] == flows@[at as int]@);
            }
            return Authentication::Password;
        }
        at += 1;
    }
    Authentication::Other
}

/// IR-14. Whether the account's password alone completes a flow: the one stage
/// that is not completed is the password.
fn password_completes(flow: &[AuthStage]) -> (r: bool)
    ensures
        r == spec_password_completes(flow@),
{
    // Whether a stage before `at` is open; it is the password then.
    let mut open = false;
    let ghost mut place: int = 0;
    let mut at: usize = 0;
    while at < flow.len()
        invariant
            at <= flow@.len(),
            open ==> 0 <= place < at && flow@[place] == (AuthStage {
                password: true,
                completed: false,
            }),
            forall|j: int| 0 <= j < at && !(open && j == place) ==> (#[trigger] flow@[j]).completed,
        decreases flow@.len() - at,
    {
        let stage = flow[at];
        if !stage.completed {
            if open || !stage.password {
                return false;
            }
            proof {
                place = at as int;
            }
            open = true;
        }
        at += 1;
    }
    open
}

/// Reads the answer to [`ResetAction::Ask`] from how its call ended and what
/// the crypto store said before and after it.
///
/// - IR-13: the keys were taken exactly when the store holds another master
///   key than before, with its private keys. How the call ended says nothing
///   about it.
/// - IR-15: when they were not, the server wants what it says; a call that
///   failed, or that says it is done, has failed.
pub fn ask_answer(end: AskEnd, keys: &StoreReads) -> (r: ServerAnswer)
    ensures
        r == spec_ask_answer(end, spec_keys_taken(*keys)),
        r is Taken <==> {
            &&& keys.private == Some(true)
            &&& keys.now is Key
            &&& keys.before is Missing || keys.before is Key && keys.before->Key_0@
                != keys.now->Key_0@
        },
        !(r is Taken) ==> {
            &&& r is WantsPassword <==> end == AskEnd::Wants(Authentication::Password)
            &&& r is WantsApproval <==> end == AskEnd::Wants(Authentication::Approval)
            &&& r is WantsOther <==> end == AskEnd::Wants(Authentication::Other)
            &&& r is Failed <==> end is Done || end is Failed
        },
{
    if keys_taken(keys) {
        ServerAnswer::Taken
    } else {
        match end {
            AskEnd::Wants(Authentication::Password) => ServerAnswer::WantsPassword,
            AskEnd::Wants(Authentication::Approval) => ServerAnswer::WantsApproval,
            AskEnd::Wants(Authentication::Other) => ServerAnswer::WantsOther,
            AskEnd::Done | AskEnd::Failed => ServerAnswer::Failed,
        }
    }
}

/// IR-13. Whether the server took the new keys, from the crypto store alone.
fn keys_taken(keys: &StoreReads) -> (taken: bool)
    ensures
        taken == spec_keys_taken(*keys),
{
    if !matches!(keys.private, Some(true)) {
        return false;
    }
    match (&keys.before, &keys.now) {
        (StoredKey::Missing, StoredKey::Key(_)) => true,
        (StoredKey::Key(before), StoredKey::Key(now)) => !same_text(before.as_str(), now.as_str()),
        _ => false,
    }
}

/// Reads the answer to a password or to the wait for an approval from how the
/// call ended, whether the actor stopped it ([`ResetAction::StopWaiting`]),
/// and what the crypto store said before and after it. `stopped` is read when
/// the call has ended.
///
/// - IR-13: as for [`ask_answer`].
/// - IR-15: when the keys were not taken, a call that says it is done was
///   stopped, if the actor stopped it, and has failed otherwise. A refusal is
///   a wrong password, the end of the two minutes an approval that did not
///   come, and everything else a failure.
pub fn check_answer(given: Given, end: CheckEnd, stopped: bool, keys: &StoreReads) -> (r:
    CheckAnswer)
    ensures
        r == spec_check_answer(given, end, stopped, spec_keys_taken(*keys)),
        r is Taken <==> {
            &&& keys.private == Some(true)
            &&& keys.now is Key
            &&& keys.before is Missing || keys.before is Key && keys.before->Key_0@
                != keys.now->Key_0@
        },
        !(r is Taken) ==> {
            &&& r is Stopped <==> stopped && end is Done
            &&& r is WrongPassword <==> given is Password && end is Refused
            &&& r is NotApproved <==> given is Approval && end is TimedOut
            &&& r is Failed <==> {
                ||| end is Failed
                ||| end is Done && !stopped
                ||| end is Refused && given is Approval
                ||| end is TimedOut && given is Password
            }
        },
{
    if keys_taken(keys) {
        CheckAnswer::Taken
    } else {
        match (end, given) {
            (CheckEnd::Done, _) if stopped => CheckAnswer::Stopped,
            (CheckEnd::Refused, Given::Password) => CheckAnswer::WrongPassword,
            (CheckEnd::TimedOut, Given::Approval) => CheckAnswer::NotApproved,
            _ => CheckAnswer::Failed,
        }
    }
}

/// Whether one of the acts that touch the account's recovery or this device's
/// trust may begin, and if not, why.
///
/// IR-17: none of the four while a reset runs, a stopped one included; and a
/// new recovery key only while recovery is enabled. Nothing else is asked of
/// the other three here.
///
/// # Errors
///
/// [`ActRefusal::Resetting`] while a reset runs, whatever the recovery state;
/// else [`ActRefusal::NoRecovery`] for a new recovery key where recovery is
/// not known to be enabled.
pub fn may_act(stage: Stage, recovery: Recovery, act: RecoveryAct) -> (r: Result<(), ActRefusal>)
    ensures
        r == spec_may_act(stage, recovery, act),
        r == Err::<(), ActRefusal>(ActRefusal::Resetting) <==> !(stage is Idle),
        r == Err::<(), ActRefusal>(ActRefusal::NoRecovery) <==> stage is Idle && act is NewKey && (
        recovery is Unknown || recovery is Disabled || recovery is Incomplete),
        r is Ok <==> stage is Idle && (act is SetUp || act is UseKey || act is VerifyDevice
            || recovery is Enabled),
{
    if is_running(stage) {
        return Err(ActRefusal::Resetting);
    }
    match (act, recovery) {
        (RecoveryAct::NewKey, Recovery::Enabled) => Ok(()),
        (RecoveryAct::NewKey, _) => Err(ActRefusal::NoRecovery),
        _ => Ok(()),
    }
}

/// Whether a reset at `stage` takes one of the user's moves: which buttons a
/// panel shows, and which command the actor refuses.
///
/// IR-18: exactly where the stage waits for the move. A cancel that is
/// remembered already is not taken again. A confirmation that is taken may
/// still be refused by [`step`], for a verification or a recovery going on.
pub fn takes(stage: Stage, by_user: UserMove) -> (r: bool)
    ensures
        r == spec_waits_for(stage, spec_moved(by_user)),
        by_user is Confirm ==> (r <==> stage is Idle),
        by_user is Password ==> (r <==> stage is Password),
        by_user is Approved ==> (r <==> stage is Approval),
        by_user is Cancel ==> (r <==> {
            ||| stage is Password
            ||| stage is Approval
            ||| stage == (Stage::Asking { cancelled: false })
            ||| stage == (Stage::CheckingPassword { cancelled: false })
            ||| stage == (Stage::CheckingApproval { cancelled: false })
        }),
        by_user is Retry ==> (r <==> stage is Stopped),
{
    match by_user {
        UserMove::Confirm => matches!(stage, Stage::Idle),
        UserMove::Password => matches!(stage, Stage::Password),
        UserMove::Approved => matches!(stage, Stage::Approval),
        UserMove::Retry => matches!(stage, Stage::Stopped { .. }),
        UserMove::Cancel => match stage {
            Stage::Password | Stage::Approval => true,
            Stage::Asking { cancelled }
            | Stage::CheckingPassword { cancelled }
            | Stage::CheckingApproval { cancelled } => !cancelled,
            _ => false,
        },
    }
}

/// Whether the reset's button is shown. `verified` is whether the account's
/// own identity signed this device, `None` while that is not known. The
/// palette offers the action without asking this.
///
/// IR-19: exactly while no reset runs and this device is known not to be
/// verified, or recovery is incomplete.
pub fn shows_reset(stage: Stage, verified: Option<bool>, recovery: Recovery) -> (r: bool)
    ensures
        r == spec_shows_reset(stage, verified, recovery),
        !(stage is Idle) ==> !r,
        stage is Idle && verified == Some(false) ==> r,
        stage is Idle && recovery is Incomplete ==> r,
        verified is None && !(recovery is Incomplete) ==> !r,
        verified == Some(true) && !(recovery is Incomplete) ==> !r,
{
    if is_running(stage) {
        return false;
    }
    matches!(verified, Some(false)) || matches!(recovery, Recovery::Incomplete)
}

/// IR-1, IR-2. The design's table before the server took the keys, in values:
/// the confirmation and its refusals, the server's answers, and what the user
/// gives.
pub proof fn lemma_ir2_before_the_keys_are_taken_in_values()
    ensures
        spec_step(Stage::Idle, ResetInput::Confirm { verifying: false, recovering: false }) == (
            Stage::Asking { cancelled: false },
            Some(ResetAction::Ask),
        ),
        spec_step(Stage::Idle, ResetInput::Confirm { verifying: true, recovering: false }) == (
            Stage::Idle,
            Some(ResetAction::Refuse(Why::Verifying)),
        ),
        spec_step(Stage::Idle, ResetInput::Confirm { verifying: true, recovering: true }) == (
            Stage::Idle,
            Some(ResetAction::Refuse(Why::Verifying)),
        ),
        spec_step(Stage::Idle, ResetInput::Confirm { verifying: false, recovering: true }) == (
            Stage::Idle,
            Some(ResetAction::Refuse(Why::Recovering)),
        ),
        spec_step(
            Stage::Stopped { at: ResetStep::Sign },
            ResetInput::Confirm { verifying: false, recovering: true },
        ) == (Stage::Stopped { at: ResetStep::Sign }, Some(ResetAction::Refuse(Why::Busy))),
        spec_step(
            Stage::Asking { cancelled: false },
            ResetInput::Asked(ServerAnswer::WantsPassword),
        ) == (Stage::Password, None::<ResetAction>),
        spec_step(
            Stage::Asking { cancelled: false },
            ResetInput::Asked(ServerAnswer::WantsApproval),
        ) == (Stage::Approval, None::<ResetAction>),
        spec_step(Stage::Asking { cancelled: false }, ResetInput::Asked(ServerAnswer::WantsOther))
            == (Stage::Idle, Some(ResetAction::End(Outcome::Unchanged(Cause::WantsOther)))),
        spec_step(Stage::Asking { cancelled: false }, ResetInput::Asked(ServerAnswer::Failed)) == (
            Stage::Idle,
            Some(ResetAction::End(Outcome::Unchanged(Cause::Failed))),
        ),
        spec_step(Stage::Password, ResetInput::PasswordGiven) == (
            Stage::CheckingPassword { cancelled: false },
            Some(ResetAction::SendPassword),
        ),
        spec_step(Stage::Approval, ResetInput::Approved) == (
            Stage::CheckingApproval { cancelled: false },
            Some(ResetAction::AwaitApproval),
        ),
        spec_step(
            Stage::CheckingPassword { cancelled: false },
            ResetInput::Checked(CheckAnswer::WrongPassword),
        ) == (Stage::Password, None::<ResetAction>),
        spec_step(
            Stage::CheckingApproval { cancelled: false },
            ResetInput::Checked(CheckAnswer::NotApproved),
        ) == (Stage::Approval, None::<ResetAction>),
        spec_step(
            Stage::CheckingPassword { cancelled: false },
            ResetInput::Checked(CheckAnswer::Failed),
        ) == (Stage::Idle, Some(ResetAction::End(Outcome::Unchanged(Cause::Failed)))),
        spec_step(
            Stage::CheckingApproval { cancelled: false },
            ResetInput::Checked(CheckAnswer::Failed),
        ) == (Stage::Idle, Some(ResetAction::End(Outcome::Unchanged(Cause::Failed)))),
{
}

/// IR-3. What a cancel changes, as a relation. While a request before the
/// keys are taken is out, the stage it leaves answers the server's "taken" and
/// a request that failed as if the user had not cancelled, ends the reset as
/// cancelled on every other answer, and is left by nothing else. Where the user is waited for, a cancel
/// ends the reset at once.
pub proof fn lemma_ir3_a_cancel_ends_all_but_a_reset_that_was_taken(
    answer: ServerAnswer,
    check: CheckAnswer,
    other: ResetInput,
)
    ensures
        ({
            let ended = (Stage::Idle, Some(ResetAction::End(Outcome::Unchanged(Cause::Cancelled))));
            let asking = Stage::Asking { cancelled: false };
            let password = Stage::CheckingPassword { cancelled: false };
            let approval = Stage::CheckingApproval { cancelled: false };
            let no_asking = spec_step(asking, ResetInput::Cancel).0;
            let no_password = spec_step(password, ResetInput::Cancel).0;
            let no_approval = spec_step(approval, ResetInput::Cancel).0;
            &&& spec_step(no_asking, ResetInput::Asked(answer)) == if answer is Taken
                || answer is Failed {
                spec_step(asking, ResetInput::Asked(answer))
            } else {
                ended
            }
            &&& spec_step(no_password, ResetInput::Checked(check)) == if check is Taken
                || check is Failed {
                spec_step(password, ResetInput::Checked(check))
            } else {
                ended
            }
            &&& spec_step(no_approval, ResetInput::Checked(check)) == if check is Taken
                || check is Failed {
                spec_step(approval, ResetInput::Checked(check))
            } else {
                ended
            }
            &&& !(other is Asked) ==> spec_step(no_asking, other).0 == no_asking
            &&& !(other is Checked) ==> spec_step(no_password, other).0 == no_password
            &&& !(other is Checked) ==> spec_step(no_approval, other).0 == no_approval
            &&& spec_step(Stage::Password, ResetInput::Cancel) == ended
            &&& spec_step(Stage::Approval, ResetInput::Cancel) == ended
        }),
{
}

/// The stage that meets input `j` of a run from `Idle`.
spec fn spec_stage_at(inputs: Seq<ResetInput>, j: int) -> Stage {
    spec_run(Stage::Idle, inputs.take(j))
}

/// The stages after the server took the new keys.
spec fn spec_is_taken(stage: Stage) -> bool {
    stage is Signing || stage is DeletingBackup || stage is SettingUpRecovery || stage is Stopped
}

/// The stages after the device was signed.
spec fn spec_is_signed(stage: Stage) -> bool {
    spec_is_taken(stage) && !(stage is Signing) && stage != (Stage::Stopped { at: ResetStep::Sign })
}

/// The stages after the old backup was deleted, with none in the way since.
spec fn spec_is_deleted(stage: Stage) -> bool {
    stage is SettingUpRecovery || stage == (Stage::Stopped { at: ResetStep::SetUpRecovery })
}

/// What the stage at input `j` says of the inputs before it, which `at` names:
/// the one that began the reset, the one that took the keys, the signing and
/// the deletion.
spec fn spec_history(inputs: Seq<ResetInput>, j: int, at: (int, int, int, int)) -> bool {
    let stage = spec_stage_at(inputs, j);
    &&& !(stage is Idle) ==> spec_same_reset(inputs, at.0, j)
    &&& spec_is_taken(stage) ==> spec_taken_since(inputs, at.0, at.1, j)
    &&& spec_is_signed(stage) ==> at.2 < j && spec_signed_since(inputs, at.0, at.1, at.2, j)
    &&& spec_is_deleted(stage) ==> at.3 < j && spec_deleted_since(inputs, at.0, at.1, at.2, at.3, j)
}

/// One input of a run is one [`spec_step`].
proof fn lemma_one_input(inputs: Seq<ResetInput>, j: int)
    requires
        0 <= j < inputs.len(),
    ensures
        spec_step(spec_stage_at(inputs, j), inputs[j]) == (
            spec_stage_at(inputs, j + 1),
            spec_action_at(inputs, j),
        ),
{
    assert(inputs.take(j + 1).drop_last() =~= inputs.take(j));
}

/// Every stage a run reaches has the history that [`spec_history`] asks of it.
proof fn lemma_history(inputs: Seq<ResetInput>, j: int) -> (at: (int, int, int, int))
    requires
        0 <= j <= inputs.len(),
    ensures
        spec_history(inputs, j, at),
    decreases j,
{
    if j == 0 {
        (0, 0, 0, 0)
    } else {
        let i = j - 1;
        let was = lemma_history(inputs, i);
        lemma_one_input(inputs, i);
        let action = spec_action_at(inputs, i);
        let done = inputs[i] is StepDone;
        let begun = if action == Some(ResetAction::Ask) {
            i
        } else {
            was.0
        };
        let taken = if action == Some(ResetAction::Sign) && !(inputs[i] is Retry) {
            i
        } else {
            was.1
        };
        let signed = if action == Some(ResetAction::DeleteBackup) && done {
            i
        } else {
            was.2
        };
        let deleted = if action == Some(ResetAction::SetUpRecovery) && done {
            i
        } else {
            was.3
        };
        if !(spec_stage_at(inputs, j) is Idle) {
            assert(spec_same_reset(inputs, begun, j));
        }
        (begun, taken, signed, deleted)
    }
}

/// A reset whose keys were taken stays so until it ends.
proof fn lemma_stays_taken(inputs: Seq<ResetInput>, m: int, j: int)
    requires
        0 <= m <= j <= inputs.len(),
        spec_is_taken(spec_stage_at(inputs, m)),
        forall|n: int| m <= n < j ==> !spec_ends_or_begins(#[trigger] spec_action_at(inputs, n)),
    ensures
        spec_is_taken(spec_stage_at(inputs, j)),
    decreases j,
{
    if m < j {
        lemma_stays_taken(inputs, m, j - 1);
        lemma_one_input(inputs, j - 1);
    }
}

/// IR-4. Nothing is deleted before the server took the new keys, over any run
/// of inputs: when input `j` gets `DeleteBackup`, an earlier input of the same
/// reset is the server's answer that it took them. The same holds of the new
/// recovery, which replaces secret storage; and a signing is ordered by that
/// answer itself or after it.
pub proof fn lemma_ir4_nothing_is_deleted_before_the_keys_are_taken(inputs: Seq<ResetInput>, j: int)
    requires
        0 <= j < inputs.len(),
    ensures
        spec_action_at(inputs, j) == Some(ResetAction::DeleteBackup) ==> exists|k: int, t: int|
         #[trigger]
            spec_taken_since(inputs, k, t, j),
        spec_action_at(inputs, j) == Some(ResetAction::SetUpRecovery) ==> exists|k: int, t: int|
         #[trigger]
            spec_taken_since(inputs, k, t, j),
        spec_action_at(inputs, j) == Some(ResetAction::Sign) ==> exists|k: int, t: int| #[trigger]
            spec_taken_since(inputs, k, t, j + 1),
{
    lemma_one_input(inputs, j);
    // Two witnesses: the history up to input `j`, and the one with it.
    let _ = lemma_history(inputs, j);
    let _ = lemma_history(inputs, j + 1);
}

/// IR-1. Nothing is done before a confirmation that was not refused, over any
/// run of inputs: whatever input `j` gets, `Ask` and a refusal aside, an
/// earlier input got `Ask`, and the reset it began is the one still going.
pub proof fn lemma_ir1_nothing_is_done_before_a_confirmation(inputs: Seq<ResetInput>, j: int)
    requires
        0 <= j < inputs.len(),
        spec_action_at(inputs, j) is Some,
        !(spec_action_at(inputs, j)->0 is Ask),
        !(spec_action_at(inputs, j)->0 is Refuse),
    ensures
        exists|k: int| #[trigger] spec_same_reset(inputs, k, j),
{
    let _ = lemma_history(inputs, j);
}

/// IR-5. A reset that ended unchanged deleted nothing, over any run of
/// inputs: between the confirmation that began it, input `k`, and its end,
/// input `j`, no input got `Sign`, `DeleteBackup` or `SetUpRecovery`.
pub proof fn lemma_ir5_unchanged_means_nothing_was_deleted(
    inputs: Seq<ResetInput>,
    k: int,
    j: int,
    m: int,
)
    requires
        spec_same_reset(inputs, k, j),
        j < inputs.len(),
        spec_action_at(inputs, j) is Some,
        spec_action_at(inputs, j)->0 is End,
        spec_action_at(inputs, j) != Some(ResetAction::End(Outcome::Finished)),
        k < m < j,
    ensures
        spec_action_at(inputs, m) != Some(ResetAction::Sign),
        spec_action_at(inputs, m) != Some(ResetAction::DeleteBackup),
        spec_action_at(inputs, m) != Some(ResetAction::SetUpRecovery),
{
    let action = spec_action_at(inputs, m);
    if action == Some(ResetAction::Sign) || action == Some(ResetAction::DeleteBackup) || action
        == Some(ResetAction::SetUpRecovery) {
        // The keys were taken, and such a reset ends only as finished.
        lemma_one_input(inputs, m);
        lemma_stays_taken(inputs, m + 1, j);
    }
}

/// IR-5. An end is not followed by a deletion of the reset that ended: when
/// input `i` ended a reset and a later input `j` gets `DeleteBackup`, the user
/// confirmed another after `i`, and the server took that one's keys.
pub proof fn lemma_ir5_a_later_deletion_is_another_resets(inputs: Seq<ResetInput>, i: int, j: int)
    requires
        0 <= i < j < inputs.len(),
        spec_action_at(inputs, i) is Some,
        spec_action_at(inputs, i)->0 is End,
        spec_action_at(inputs, j) == Some(ResetAction::DeleteBackup),
    ensures
        exists|k: int, t: int| i < k && #[trigger] spec_taken_since(inputs, k, t, j),
{
    // The reset of input `j` neither began at the end `i` nor went on over it.
    let _ = lemma_history(inputs, j);
}

/// IR-6. The three steps after the server took the keys, in values: one after
/// the other, a stop at the one that failed, the same step again on a retry,
/// and no cancel at any of them.
pub proof fn lemma_ir6_after_the_keys_are_taken_in_values()
    ensures
        spec_step(Stage::Asking { cancelled: false }, ResetInput::Asked(ServerAnswer::Taken)) == (
            Stage::Signing,
            Some(ResetAction::Sign),
        ),
        spec_step(
            Stage::CheckingPassword { cancelled: false },
            ResetInput::Checked(CheckAnswer::Taken),
        ) == (Stage::Signing, Some(ResetAction::Sign)),
        spec_step(
            Stage::CheckingApproval { cancelled: false },
            ResetInput::Checked(CheckAnswer::Taken),
        ) == (Stage::Signing, Some(ResetAction::Sign)),
        spec_step(
            Stage::Signing,
            ResetInput::StepDone { step: ResetStep::Sign, answer: StepAnswer::Done },
        ) == (Stage::DeletingBackup, Some(ResetAction::DeleteBackup)),
        spec_step(
            Stage::DeletingBackup,
            ResetInput::StepDone { step: ResetStep::DeleteBackup, answer: StepAnswer::Done },
        ) == (Stage::SettingUpRecovery, Some(ResetAction::SetUpRecovery)),
        spec_step(
            Stage::SettingUpRecovery,
            ResetInput::StepDone { step: ResetStep::SetUpRecovery, answer: StepAnswer::Done },
        ) == (Stage::Idle, Some(ResetAction::End(Outcome::Finished))),
        spec_step(
            Stage::Signing,
            ResetInput::StepDone { step: ResetStep::Sign, answer: StepAnswer::Failed },
        ) == (Stage::Stopped { at: ResetStep::Sign }, None::<ResetAction>),
        spec_step(
            Stage::DeletingBackup,
            ResetInput::StepDone { step: ResetStep::DeleteBackup, answer: StepAnswer::Failed },
        ) == (Stage::Stopped { at: ResetStep::DeleteBackup }, None::<ResetAction>),
        spec_step(
            Stage::SettingUpRecovery,
            ResetInput::StepDone { step: ResetStep::SetUpRecovery, answer: StepAnswer::Failed },
        ) == (Stage::Stopped { at: ResetStep::SetUpRecovery }, None::<ResetAction>),
        spec_step(
            Stage::SettingUpRecovery,
            ResetInput::StepDone {
                step: ResetStep::SetUpRecovery,
                answer: StepAnswer::BackupInTheWay,
            },
        ) == (Stage::Stopped { at: ResetStep::DeleteBackup }, None::<ResetAction>),
        spec_step(Stage::Stopped { at: ResetStep::Sign }, ResetInput::Retry) == (
            Stage::Signing,
            Some(ResetAction::Sign),
        ),
        spec_step(Stage::Stopped { at: ResetStep::DeleteBackup }, ResetInput::Retry) == (
            Stage::DeletingBackup,
            Some(ResetAction::DeleteBackup),
        ),
        spec_step(Stage::Stopped { at: ResetStep::SetUpRecovery }, ResetInput::Retry) == (
            Stage::SettingUpRecovery,
            Some(ResetAction::SetUpRecovery),
        ),
        spec_step(Stage::Signing, ResetInput::Cancel) == (Stage::Signing, None::<ResetAction>),
        spec_step(Stage::DeletingBackup, ResetInput::Cancel) == (
            Stage::DeletingBackup,
            None::<ResetAction>,
        ),
        spec_step(Stage::SettingUpRecovery, ResetInput::Cancel) == (
            Stage::SettingUpRecovery,
            None::<ResetAction>,
        ),
        forall|at: ResetStep| #[trigger]
            spec_step(Stage::Stopped { at }, ResetInput::Cancel) == (
                Stage::Stopped { at },
                None::<ResetAction>,
            ),
{
}

/// IR-6. Once the server took the keys, a reset goes on to its end, over any
/// run of inputs: whatever input `j` gets after that in the same reset is a
/// refusal, one of the three steps, or the end as finished.
pub proof fn lemma_ir6_a_reset_that_was_taken_is_finished(
    inputs: Seq<ResetInput>,
    k: int,
    t: int,
    j: int,
)
    requires
        spec_taken_since(inputs, k, t, j),
        j < inputs.len(),
        spec_action_at(inputs, j) is Some,
    ensures
        ({
            ||| spec_action_at(inputs, j) == Some(ResetAction::Refuse(Why::Busy))
            ||| spec_action_at(inputs, j) == Some(ResetAction::Sign)
            ||| spec_action_at(inputs, j) == Some(ResetAction::DeleteBackup)
            ||| spec_action_at(inputs, j) == Some(ResetAction::SetUpRecovery)
            ||| spec_action_at(inputs, j) == Some(ResetAction::End(Outcome::Finished))
        }),
{
    lemma_one_input(inputs, t);
    lemma_stays_taken(inputs, t + 1, j);
}

/// IR-6. The steps succeed in order, over any run of inputs. When input `j`
/// gets `DeleteBackup`, the signing had succeeded in the same reset, after the
/// server took the keys. When it gets `SetUpRecovery`, so had the deletion,
/// after the signing. And when it gets the end as finished, it is the success
/// of the last step, and the other two came before it in that order.
pub proof fn lemma_ir6_the_steps_succeed_in_order(inputs: Seq<ResetInput>, j: int)
    requires
        0 <= j < inputs.len(),
    ensures
        spec_action_at(inputs, j) == Some(ResetAction::DeleteBackup) ==> exists|
            k: int,
            t: int,
            s: int,
        | #[trigger]
            spec_signed_since(inputs, k, t, s, j),
        spec_action_at(inputs, j) == Some(ResetAction::SetUpRecovery) ==> exists|
            k: int,
            t: int,
            s: int,
            d: int,
        | #[trigger]
            spec_deleted_since(inputs, k, t, s, d, j),
        spec_action_at(inputs, j) == Some(ResetAction::End(Outcome::Finished)) ==> {
            &&& inputs[j] == (ResetInput::StepDone {
                step: ResetStep::SetUpRecovery,
                answer: StepAnswer::Done,
            })
            &&& exists|k: int, t: int, s: int, d: int| #[trigger]
                spec_deleted_since(inputs, k, t, s, d, j)
        },
{
    lemma_one_input(inputs, j);
    let _ = lemma_history(inputs, j);
    // With input `j`, which is the signing or the deletion itself, or a retry.
    let next = lemma_history(inputs, j + 1);
    if spec_action_at(inputs, j) == Some(ResetAction::DeleteBackup) {
        assert(spec_signed_since(inputs, next.0, next.1, next.2, j));
    }
    if spec_action_at(inputs, j) == Some(ResetAction::SetUpRecovery) {
        assert(spec_deleted_since(inputs, next.0, next.1, next.2, next.3, j));
    }
}

/// IR-7. Only what a stage waits for counts: any other input leaves the stage
/// and gets no action, but for a refused confirmation; and everything a stage
/// waits for moves it or gets an action.
pub proof fn lemma_ir7_only_what_is_waited_for_counts(stage: Stage, input: ResetInput)
    ensures
        !spec_waits_for(stage, input) && !(input is Confirm) ==> spec_step(stage, input) == (
            stage,
            None::<ResetAction>,
        ),
        !spec_waits_for(stage, input) && input is Confirm ==> spec_step(stage, input) == (
            stage,
            Some(ResetAction::Refuse(Why::Busy)),
        ),
        spec_waits_for(stage, input) ==> spec_step(stage, input) != (stage, None::<ResetAction>),
{
}

/// The stage that waits for the answer to a request.
spec fn spec_is_out(stage: Stage, request: Option<ResetAction>) -> bool {
    match request {
        Some(ResetAction::Ask) => stage is Asking,
        Some(ResetAction::SendPassword) => stage is CheckingPassword,
        Some(ResetAction::AwaitApproval) => stage is CheckingApproval,
        Some(ResetAction::Sign) => stage is Signing,
        Some(ResetAction::DeleteBackup) => stage is DeletingBackup,
        Some(ResetAction::SetUpRecovery) => stage is SettingUpRecovery,
        _ => false,
    }
}

/// A request is out until an input answers it.
proof fn lemma_still_out(inputs: Seq<ResetInput>, i: int, j: int)
    requires
        0 <= i < j <= inputs.len(),
        spec_is_request(spec_action_at(inputs, i)),
        forall|m: int| i < m < j ==> !#[trigger] spec_answered_at(inputs, i, m),
    ensures
        spec_is_out(spec_stage_at(inputs, j), spec_action_at(inputs, i)),
    decreases j,
{
    lemma_one_input(inputs, j - 1);
    if i < j - 1 {
        lemma_still_out(inputs, i, j - 1);
        assert(!spec_answered_at(inputs, i, j - 1));
    }
}

/// IR-8. One request at a time, over any run of inputs: between an input `i`
/// that got a request and a later one, `j`, that gets another request or ends
/// the reset, there is an input that answers the first, `j` itself or one
/// before it. So when every request is answered exactly once, each answer is
/// to the request that is out, and none comes from an older reset.
pub proof fn lemma_ir8_one_request_at_a_time(inputs: Seq<ResetInput>, i: int, j: int)
    requires
        0 <= i < j < inputs.len(),
        spec_is_request(spec_action_at(inputs, i)),
        spec_is_request(spec_action_at(inputs, j)) || spec_ends_or_begins(
            spec_action_at(inputs, j),
        ),
    ensures
        exists|m: int| m <= j && #[trigger] spec_answered_at(inputs, i, m),
{
    if forall|m: int| i < m <= j ==> !#[trigger] spec_answered_at(inputs, i, m) {
        // The request is out still, and no input but its answer gets another
        // or an end there.
        lemma_still_out(inputs, i, j);
        assert(!spec_answered_at(inputs, i, j));
    }
}

/// IR-8. No answer is lost, over any run of inputs: the first input after a
/// request that answers it finds the stage that waits for it, whatever came in
/// between.
pub proof fn lemma_ir8_the_first_answer_is_waited_for(inputs: Seq<ResetInput>, i: int, j: int)
    requires
        0 <= i < j < inputs.len(),
        spec_is_request(spec_action_at(inputs, i)),
        spec_answered_at(inputs, i, j),
        forall|m: int| i < m < j ==> !#[trigger] spec_answered_at(inputs, i, m),
    ensures
        spec_waits_for(spec_run(Stage::Idle, inputs.take(j)), inputs[j]),
{
    lemma_still_out(inputs, i, j);
}

/// IR-9. No stage is a dead end. Every answer to the request a stage has out
/// moves it on, whatever it says; where the user is waited for, what they
/// give moves it, and so does the retry of a stopped reset.
pub proof fn lemma_ir9_every_answer_moves_on(
    answer: ServerAnswer,
    check: CheckAnswer,
    done: StepAnswer,
    cancelled: bool,
    at: ResetStep,
)
    ensures
        !(spec_step(Stage::Asking { cancelled }, ResetInput::Asked(answer)).0 is Asking),
        !(spec_step(
            Stage::CheckingPassword { cancelled },
            ResetInput::Checked(check),
        ).0 is CheckingPassword),
        !(spec_step(
            Stage::CheckingApproval { cancelled },
            ResetInput::Checked(check),
        ).0 is CheckingApproval),
        !(spec_step(
            Stage::Signing,
            ResetInput::StepDone { step: ResetStep::Sign, answer: done },
        ).0 is Signing),
        !(spec_step(
            Stage::DeletingBackup,
            ResetInput::StepDone { step: ResetStep::DeleteBackup, answer: done },
        ).0 is DeletingBackup),
        !(spec_step(
            Stage::SettingUpRecovery,
            ResetInput::StepDone { step: ResetStep::SetUpRecovery, answer: done },
        ).0 is SettingUpRecovery),
        !(spec_step(Stage::Password, ResetInput::PasswordGiven).0 is Password),
        !(spec_step(Stage::Approval, ResetInput::Approved).0 is Approval),
        !(spec_step(Stage::Stopped { at }, ResetInput::Retry).0 is Stopped),
{
}

/// An input that leads from a stage towards the end.
spec fn spec_way_on(stage: Stage) -> ResetInput {
    match stage {
        Stage::Asking { .. } => ResetInput::Asked(ServerAnswer::Failed),
        Stage::CheckingPassword { .. } => ResetInput::Checked(CheckAnswer::Failed),
        Stage::CheckingApproval { .. } => ResetInput::Checked(CheckAnswer::Failed),
        Stage::Signing => ResetInput::StepDone { step: ResetStep::Sign, answer: StepAnswer::Done },
        Stage::DeletingBackup => ResetInput::StepDone {
            step: ResetStep::DeleteBackup,
            answer: StepAnswer::Done,
        },
        Stage::SettingUpRecovery => ResetInput::StepDone {
            step: ResetStep::SetUpRecovery,
            answer: StepAnswer::Done,
        },
        Stage::Stopped { .. } => ResetInput::Retry,
        _ => ResetInput::Cancel,
    }
}

/// How many such inputs lead from a stage to `Idle`.
spec fn spec_left(stage: Stage) -> nat {
    match stage {
        Stage::Idle => 0,
        Stage::Signing => 3,
        Stage::DeletingBackup => 2,
        Stage::Stopped { at: ResetStep::Sign } => 4,
        Stage::Stopped { at: ResetStep::DeleteBackup } => 3,
        Stage::Stopped { at: ResetStep::SetUpRecovery } => 2,
        _ => 1,
    }
}

/// Whether each input of a run is one the stage it meets waits for.
spec fn spec_all_waited_for(start: Stage, inputs: Seq<ResetInput>) -> bool {
    forall|i: int|
        0 <= i < inputs.len() ==> spec_waits_for(
            spec_run(start, inputs.take(i)),
            #[trigger] inputs[i],
        )
}

/// The way on is waited for, and leaves one input less.
proof fn lemma_way_on(stage: Stage)
    requires
        !(stage is Idle),
    ensures
        spec_waits_for(stage, spec_way_on(stage)),
        spec_left(spec_step(stage, spec_way_on(stage)).0) + 1 == spec_left(stage),
{
}

/// A run of no input stays where it starts.
proof fn lemma_no_input(start: Stage)
    ensures
        spec_run(start, Seq::empty()) == start,
        spec_all_waited_for(start, Seq::empty()),
{
}

/// The stage after one more input.
proof fn lemma_run_one_more(start: Stage, inputs: Seq<ResetInput>, input: ResetInput)
    ensures
        spec_run(start, inputs.push(input)) == spec_step(spec_run(start, inputs), input).0,
{
    assert(inputs.push(input).drop_last() =~= inputs);
}

/// One more input that is waited for, after inputs that all were. The runs
/// stay folded: unfolded, each names the input before it, and with that the
/// run before it.
proof fn lemma_waited_one_more(start: Stage, inputs: Seq<ResetInput>, input: ResetInput)
    requires
        spec_all_waited_for(start, inputs),
        spec_waits_for(spec_run(start, inputs), input),
    ensures
        spec_all_waited_for(start, inputs.push(input)),
{
    hide(spec_run);
    hide(spec_waits_for);
    let more = inputs.push(input);
    assert forall|i: int| 0 <= i < more.len() implies spec_waits_for(
        spec_run(start, more.take(i)),
        #[trigger] more[i],
    ) by {
        assert(more.take(i) =~= inputs.take(i));
        if i == inputs.len() {
            assert(inputs.take(i) =~= inputs);
        }
    }
}

/// A run goes on to `Idle` by [`spec_way_on`], in [`spec_left`] inputs.
proof fn lemma_goes_on_to_the_end(start: Stage, inputs: Seq<ResetInput>) -> (all: Seq<ResetInput>)
    requires
        spec_all_waited_for(start, inputs),
    ensures
        spec_all_waited_for(start, all),
        spec_run(start, all) is Idle,
        all.len() == inputs.len() + spec_left(spec_run(start, inputs)),
    decreases spec_left(spec_run(start, inputs)),
{
    hide(spec_run);
    hide(spec_step);
    hide(spec_waits_for);
    hide(spec_all_waited_for);
    let stage = spec_run(start, inputs);
    if stage is Idle {
        inputs
    } else {
        let input = spec_way_on(stage);
        lemma_way_on(stage);
        lemma_run_one_more(start, inputs, input);
        lemma_waited_one_more(start, inputs, input);
        lemma_goes_on_to_the_end(start, inputs.push(input))
    }
}

/// IR-9. Every reset can end: from any stage, at most four inputs lead to
/// `Idle`, each of them one the stage it meets waits for.
pub proof fn lemma_ir9_every_reset_can_end(stage: Stage)
    ensures
        exists|inputs: Seq<ResetInput>|
            {
                &&& inputs.len() <= 4
                &&& (#[trigger] spec_run(stage, inputs)) is Idle
                &&& forall|i: int|
                    0 <= i < inputs.len() ==> spec_waits_for(
                        spec_run(stage, inputs.take(i)),
                        #[trigger] inputs[i],
                    )
            },
{
    hide(spec_run);
    hide(spec_waits_for);
    lemma_no_input(stage);
    let _ = lemma_goes_on_to_the_end(stage, Seq::empty());
}

/// IR-10. A reset is running exactly where another confirmation, with nothing
/// else in its way, is refused as `Busy`, and where it does not start one.
pub proof fn lemma_ir10_running_is_where_another_is_refused(stage: Stage)
    ensures
        ({
            let confirmed = spec_step(
                stage,
                ResetInput::Confirm { verifying: false, recovering: false },
            ).1;
            &&& spec_running(stage) <==> confirmed == Some(ResetAction::Refuse(Why::Busy))
            &&& !spec_running(stage) <==> confirmed == Some(ResetAction::Ask)
        }),
{
}

/// IR-13. What counts as taken, in values: the account's key before the
/// request, its key after, and whether the device holds the private keys. An
/// account that had no identity and has one now counts, as one does whose key is
/// another now; the same key, a read that failed on either side, a key
/// whose private half another client holds, and no key at all do not count.
pub proof fn lemma_ir13_taken_keys_in_values(old: String, new: String, any: StoredKey)
    requires
        old@ != new@,
    ensures
        ({
            let reads = |before: StoredKey, now: StoredKey, private: Option<bool>|
                spec_keys_taken(StoreReads { before, now, private });
            &&& reads(StoredKey::Key(old), StoredKey::Key(new), Some(true))
            &&& reads(StoredKey::Missing, StoredKey::Key(new), Some(true))
            &&& !reads(StoredKey::Key(old), StoredKey::Key(old), Some(true))
            &&& !reads(StoredKey::Unread, StoredKey::Key(new), Some(true))
            &&& !reads(any, StoredKey::Unread, Some(true))
            &&& !reads(any, StoredKey::Missing, Some(true))
            &&& !reads(any, StoredKey::Key(new), Some(false))
            &&& !reads(any, StoredKey::Key(new), None)
        }),
{
}

/// What is left of a flow without its completed stages: nothing exactly when
/// all are completed, and the password alone exactly when that completes it.
proof fn lemma_what_is_left(flow: Seq<AuthStage>, open: spec_fn(AuthStage) -> bool)
    requires
        forall|stage: AuthStage| #[trigger] open(stage) == !stage.completed,
    ensures
        flow.filter(open).len() == 0 <==> forall|j: int|
            0 <= j < flow.len() ==> (#[trigger] flow[j]).completed,
        spec_password_completes(flow) <==> flow.filter(open).len() == 1 && flow.filter(open)[0] == (
        AuthStage { password: true, completed: false }),
    decreases flow.len(),
{
    reveal(Seq::filter);
    if flow.len() > 0 {
        let first = flow.drop_last();
        lemma_what_is_left(first, open);
        assert(forall|j: int| 0 <= j < first.len() ==> first[j] == #[trigger] flow[j]);
        if flow.last().completed {
            // The same stages are open in both.
            assert(flow.filter(open) == first.filter(open));
        } else {
            assert(flow.filter(open) == first.filter(open).push(flow.last()));
        }
    }
}

/// IR-14. The same rule said as what is left of a flow: once the completed
/// stages are taken out, the password alone.
pub proof fn lemma_ir14_the_password_is_all_that_is_left(flow: Seq<AuthStage>)
    ensures
        spec_password_completes(flow) <==> flow.filter(|stage: AuthStage| !stage.completed)
            =~= seq![AuthStage { password: true, completed: false }],
{
    lemma_what_is_left(flow, |stage: AuthStage| !stage.completed);
}

/// When a flow of one stage is completed by the password.
proof fn lemma_one_stage(stage: AuthStage)
    ensures
        spec_password_completes(seq![stage]) <==> stage.password && !stage.completed,
{
    let flow = seq![stage];
    assert(flow.len() == 1 && flow[0] == stage);
}

/// The answer to one flow.
proof fn lemma_one_flow(flow: Seq<AuthStage>)
    ensures
        spec_authentication(false, seq![flow]) == if spec_password_completes(flow) {
            Authentication::Password
        } else {
            Authentication::Other
        },
{
    let flows = seq![flow];
    assert(flows.len() == 1 && flows[0] == flow);
}

/// IR-14. The flows servers offer, in values: a password; a password after a
/// stage that was completed; a password and an e-mail, which kyubi does not
/// offer unless another flow is the password alone; a password that was
/// completed already; single sign-on; none; and the server's own page, which
/// comes before a password.
pub proof fn lemma_ir14_flows_in_values()
    ensures
        ({
            let password = AuthStage { password: true, completed: false };
            let given = AuthStage { password: true, completed: true };
            let other = AuthStage { password: false, completed: false };
            let done = AuthStage { password: false, completed: true };
            &&& spec_authentication(false, seq![seq![password]]) is Password
            &&& spec_authentication(false, seq![seq![done, password]]) is Password
            &&& spec_authentication(false, seq![seq![other], seq![password]]) is Password
            &&& spec_authentication(false, seq![seq![password, other], seq![password]]) is Password
            &&& spec_authentication(false, seq![seq![password, other]]) is Other
            &&& spec_authentication(false, seq![seq![given, other]]) is Other
            &&& spec_authentication(false, seq![seq![given]]) is Other
            &&& spec_authentication(false, seq![seq![other]]) is Other
            &&& spec_authentication(false, seq![Seq::<AuthStage>::empty()]) is Other
            &&& spec_authentication(false, Seq::<Seq<AuthStage>>::empty()) is Other
            &&& spec_authentication(true, seq![seq![password]]) is Approval
            &&& spec_authentication(true, Seq::<Seq<AuthStage>>::empty()) is Approval
        }),
{
    let password = AuthStage { password: true, completed: false };
    let done = AuthStage { password: false, completed: true };
    lemma_one_stage(password);
    lemma_one_flow(seq![password]);
    lemma_one_flow(seq![done, password]);
}

/// IR-15. What an end of a call leads to, through the reset, with keys that
/// were not taken: a call that says it is done does not get the device signed;
/// a wait that the actor stopped ends as cancelled; and a request that failed
/// after a cancel ends as failed.
pub proof fn lemma_ir15_the_end_of_a_call_in_the_reset(
    given: Given,
    ask: AskEnd,
    end: CheckEnd,
    stopped: bool,
    cancelled: bool,
)
    ensures
        ({
            let ended = |cause: Cause|
                (Stage::Idle, Some(ResetAction::End(Outcome::Unchanged(cause))));
            let checking = match given {
                Given::Password => Stage::CheckingPassword { cancelled },
                Given::Approval => Stage::CheckingApproval { cancelled },
            };
            let asked = spec_step(
                Stage::Asking { cancelled },
                ResetInput::Asked(spec_ask_answer(ask, false)),
            );
            let checked = spec_step(
                checking,
                ResetInput::Checked(spec_check_answer(given, end, stopped, false)),
            );
            &&& asked.1 != Some(ResetAction::Sign)
            &&& checked.1 != Some(ResetAction::Sign)
            &&& ask is Done || ask is Failed ==> asked == ended(Cause::Failed)
            &&& end is Failed ==> checked == ended(Cause::Failed)
            &&& end is Done && !stopped ==> checked == ended(Cause::Failed)
            &&& end is Done && stopped ==> checked == ended(Cause::Cancelled)
            &&& end is Refused && given is Password && !cancelled ==> checked.0 is Password
            &&& end is TimedOut && given is Approval && !cancelled ==> checked.0 is Approval
        }),
{
}

/// Whether input `d` said that a deletion succeeded, and got the new recovery.
spec fn spec_deletion_at(inputs: Seq<ResetInput>, d: int) -> bool {
    &&& inputs[d] == (ResetInput::StepDone {
        step: ResetStep::DeleteBackup,
        answer: StepAnswer::Done,
    })
    &&& spec_action_at(inputs, d) == Some(ResetAction::SetUpRecovery)
}

/// From a stage where a backup is to be deleted yet, a run comes to the new
/// recovery only over a deletion, which this names.
proof fn lemma_a_deletion_between(inputs: Seq<ResetInput>, i: int, j: int) -> (d: int)
    requires
        0 <= i < j <= inputs.len(),
        !spec_is_deleted(spec_stage_at(inputs, i + 1)),
    ensures
        spec_is_deleted(spec_stage_at(inputs, j)) ==> i < d < j && spec_deletion_at(inputs, d),
    decreases j,
{
    if j == i + 1 {
        i
    } else {
        let d = lemma_a_deletion_between(inputs, i, j - 1);
        lemma_one_input(inputs, j - 1);
        if spec_is_deleted(spec_stage_at(inputs, j - 1)) {
            d
        } else {
            j - 1
        }
    }
}

/// IR-16. Over any run of inputs: once input `i` said that a backup was in
/// the way, and the reset waited for that, every later input `j` that gets
/// another try at the new recovery, or the end as finished, comes with or
/// after an input `d` that said the deletion succeeded.
pub proof fn lemma_ir16_a_backup_in_the_way_is_deleted_first(
    inputs: Seq<ResetInput>,
    i: int,
    j: int,
)
    requires
        0 <= i < j < inputs.len(),
        inputs[i] == (ResetInput::StepDone {
            step: ResetStep::SetUpRecovery,
            answer: StepAnswer::BackupInTheWay,
        }),
        spec_waits_for(spec_run(Stage::Idle, inputs.take(i)), inputs[i]),
        spec_action_at(inputs, j) == Some(ResetAction::SetUpRecovery) || spec_action_at(inputs, j)
            == Some(ResetAction::End(Outcome::Finished)),
    ensures
        exists|d: int|
            {
                &&& i < d <= j
                &&& inputs[d] == (ResetInput::StepDone {
                    step: ResetStep::DeleteBackup,
                    answer: StepAnswer::Done,
                })
                &&& #[trigger] spec_action_at(inputs, d) == Some(ResetAction::SetUpRecovery)
            },
{
    lemma_one_input(inputs, i);
    // The deletion before input `j`, or else `j` itself.
    let _ = lemma_a_deletion_between(inputs, i, j);
}

/// IR-17. The gate against the reset itself: whatever the recovery state, an
/// act is refused as resetting exactly where another confirmation is refused
/// as `Busy`; and with no reset running a new recovery key is the one act the
/// recovery state decides.
pub proof fn lemma_ir17_the_gate_is_shut_while_a_reset_runs(
    stage: Stage,
    recovery: Recovery,
    other: Recovery,
    act: RecoveryAct,
)
    ensures
        spec_may_act(stage, recovery, act) == Err::<(), ActRefusal>(ActRefusal::Resetting)
            <==> spec_step(stage, ResetInput::Confirm { verifying: false, recovering: false }).1
            == Some(ResetAction::Refuse(Why::Busy)),
        spec_may_act(stage, recovery, act) != spec_may_act(stage, other, act) ==> act is NewKey,
        spec_may_act(Stage::Idle, Recovery::Enabled, act) is Ok,
        spec_may_act(Stage::Idle, Recovery::Incomplete, RecoveryAct::UseKey) is Ok,
        spec_may_act(Stage::Idle, Recovery::Disabled, RecoveryAct::SetUp) is Ok,
        spec_may_act(Stage::Idle, Recovery::Unknown, RecoveryAct::VerifyDevice) is Ok,
        spec_may_act(Stage::Idle, Recovery::Incomplete, RecoveryAct::NewKey) is Err,
{
}

/// IR-18. A move that is taken does something, and one that is not does
/// nothing: it is taken exactly when [`spec_step`] answers it with another
/// stage or with an action that is no refusal.
pub proof fn lemma_ir18_a_move_is_taken_where_it_counts(stage: Stage, by_user: UserMove)
    ensures
        ({
            let (next, action) = spec_step(stage, spec_moved(by_user));
            spec_waits_for(stage, spec_moved(by_user)) <==> next != stage || action is Some && !(
            action->0 is Refuse)
        }),
{
}

/// IR-19. Where the button is shown, a confirmation that nothing else speaks
/// against starts a reset; and where the user lost nothing, or nothing is
/// known, it is not shown.
pub proof fn lemma_ir19_a_shown_button_starts_a_reset(
    stage: Stage,
    verified: Option<bool>,
    recovery: Recovery,
)
    ensures
        spec_shows_reset(stage, verified, recovery) ==> spec_step(
            stage,
            ResetInput::Confirm { verifying: false, recovering: false },
        ).1 == Some(ResetAction::Ask),
        !spec_shows_reset(stage, Some(true), Recovery::Enabled),
        !spec_shows_reset(stage, None, Recovery::Unknown),
        !spec_shows_reset(stage, None, Recovery::Disabled),
        spec_shows_reset(Stage::Idle, Some(false), Recovery::Enabled),
        spec_shows_reset(Stage::Idle, Some(false), Recovery::Disabled),
        spec_shows_reset(Stage::Idle, Some(true), Recovery::Incomplete),
        spec_shows_reset(Stage::Idle, None, Recovery::Incomplete),
{
}

} // verus!
