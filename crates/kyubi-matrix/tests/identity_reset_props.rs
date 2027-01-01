// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The second check of `kyubi_core::identity_reset` and its submodule
//! `own_keys` (component 106 of verification.md, IR-1 to IR-11 and IR-13 to
//! IR-26; [D77](../../../docs/architecture.md#decision-records)), kept in the
//! shell that calls it because the verified core holds no tests.
//!
//! Written by neither Verus role, from
//! [D390, D393 and D396](../../../docs/architecture.md#decision-records) and
//! [accounts-and-crypto.md](../../../docs/accounts-and-crypto.md#resetting-the-identity),
//! without reading the module's source or its specification. A reset is
//! compared twice: each stage and input with the design's table, and every
//! run, of any length, with a history that knows nothing of stages. The
//! requests for the own keys are compared with a history of their own in the
//! same way, and once more on a clock, where the log of a random run is
//! judged after it. Where the design leaves an answer open the test takes
//! each that it allows, and says so there.
//!
//! Left out, since it needs the account's actor or a homeserver: that the
//! actor makes the calls it is told to make, rests its sync, reads the store
//! and drops a request; that a device heals once its server is back; and the
//! device that is added between two answers (B457). Tested here, verified in
//! `kyubi-core`.

use std::iter::successors;

use kyubi_core::identity_reset::{
    ActRefusal, AskEnd, AuthStage, Authentication, Cause, CheckAnswer, CheckEnd, FIRST_WAIT_MS,
    Given, MOST_ASKS, Outcome, OwnDevice, OwnKeys, OwnKeysAction, OwnKeysFacts, OwnKeysInput,
    OwnKeysWork, Recovery, RecoveryAct, ResetAction, ResetInput, ResetStep, SECOND_WAIT_MS,
    SaferWays, ServerAnswer, Stage, StepAnswer, StoreReads, StoredKey, UserMove, Why, ask_answer,
    authentication, check_answer, is_running, may_act, own_keys_step, safer_ways, shows_reset,
    step, takes,
};
use proptest::collection::vec;
use proptest::prelude::*;
use proptest::sample::select;

// Every value of the module's types. Each list is a chain through a `match`
// with no wildcard, so that a new variant stops the build.

fn chain<T: Copy>(first: T, next: fn(T) -> Option<T>) -> Vec<T> {
    successors(Some(first), |value| next(*value)).collect()
}

fn reset_steps() -> Vec<ResetStep> {
    chain(ResetStep::Sign, |step| match step {
        ResetStep::Sign => Some(ResetStep::DeleteBackup),
        ResetStep::DeleteBackup => Some(ResetStep::SetUpRecovery),
        ResetStep::SetUpRecovery => None,
    })
}

fn stages() -> Vec<Stage> {
    chain(Stage::Idle, |stage| match stage {
        Stage::Idle => Some(Stage::Asking { cancelled: false }),
        Stage::Asking { cancelled: false } => Some(Stage::Asking { cancelled: true }),
        Stage::Asking { cancelled: true } => Some(Stage::Password),
        Stage::Password => Some(Stage::Approval),
        Stage::Approval => Some(Stage::CheckingPassword { cancelled: false }),
        Stage::CheckingPassword { cancelled: false } => {
            Some(Stage::CheckingPassword { cancelled: true })
        }
        Stage::CheckingPassword { cancelled: true } => {
            Some(Stage::CheckingApproval { cancelled: false })
        }
        Stage::CheckingApproval { cancelled: false } => {
            Some(Stage::CheckingApproval { cancelled: true })
        }
        Stage::CheckingApproval { cancelled: true } => Some(Stage::Signing),
        Stage::Signing => Some(Stage::DeletingBackup),
        Stage::DeletingBackup => Some(Stage::SettingUpRecovery),
        Stage::SettingUpRecovery => Some(Stage::Stopped {
            at: ResetStep::Sign,
        }),
        Stage::Stopped {
            at: ResetStep::Sign,
        } => Some(Stage::Stopped {
            at: ResetStep::DeleteBackup,
        }),
        Stage::Stopped {
            at: ResetStep::DeleteBackup,
        } => Some(Stage::Stopped {
            at: ResetStep::SetUpRecovery,
        }),
        Stage::Stopped {
            at: ResetStep::SetUpRecovery,
        } => None,
    })
}

fn server_answers() -> Vec<ServerAnswer> {
    chain(ServerAnswer::Taken, |answer| match answer {
        ServerAnswer::Taken => Some(ServerAnswer::WantsPassword),
        ServerAnswer::WantsPassword => Some(ServerAnswer::WantsApproval),
        ServerAnswer::WantsApproval => Some(ServerAnswer::WantsOther),
        ServerAnswer::WantsOther => Some(ServerAnswer::Failed),
        ServerAnswer::Failed => None,
    })
}

fn check_answers() -> Vec<CheckAnswer> {
    chain(CheckAnswer::Taken, |answer| match answer {
        CheckAnswer::Taken => Some(CheckAnswer::WrongPassword),
        CheckAnswer::WrongPassword => Some(CheckAnswer::NotApproved),
        CheckAnswer::NotApproved => Some(CheckAnswer::Stopped),
        CheckAnswer::Stopped => Some(CheckAnswer::Failed),
        CheckAnswer::Failed => None,
    })
}

fn step_answers() -> Vec<StepAnswer> {
    chain(StepAnswer::Done, |answer| match answer {
        StepAnswer::Done => Some(StepAnswer::Failed),
        StepAnswer::Failed => Some(StepAnswer::BackupInTheWay),
        StepAnswer::BackupInTheWay => None,
    })
}

/// Every input of a reset, with everything it can carry.
fn reset_inputs() -> Vec<ResetInput> {
    let kinds = chain(
        ResetInput::Confirm {
            verifying: false,
            recovering: false,
        },
        |input| match input {
            ResetInput::Confirm { .. } => Some(ResetInput::Asked(ServerAnswer::Taken)),
            ResetInput::Asked(_) => Some(ResetInput::PasswordGiven),
            ResetInput::PasswordGiven => Some(ResetInput::Approved),
            ResetInput::Approved => Some(ResetInput::Checked(CheckAnswer::Taken)),
            ResetInput::Checked(_) => Some(ResetInput::Cancel),
            ResetInput::Cancel => Some(ResetInput::StepDone {
                step: ResetStep::Sign,
                answer: StepAnswer::Done,
            }),
            ResetInput::StepDone { .. } => Some(ResetInput::Retry),
            ResetInput::Retry => None,
        },
    );
    kinds
        .into_iter()
        .flat_map(|kind| match kind {
            ResetInput::Confirm { .. } => both()
                .into_iter()
                .flat_map(|verifying| {
                    both().map(|recovering| ResetInput::Confirm {
                        verifying,
                        recovering,
                    })
                })
                .collect(),
            ResetInput::Asked(_) => server_answers()
                .into_iter()
                .map(ResetInput::Asked)
                .collect(),
            ResetInput::Checked(_) => check_answers()
                .into_iter()
                .map(ResetInput::Checked)
                .collect(),
            ResetInput::StepDone { .. } => reset_steps()
                .into_iter()
                .flat_map(|step| {
                    step_answers()
                        .into_iter()
                        .map(move |answer| ResetInput::StepDone { step, answer })
                })
                .collect(),
            ResetInput::PasswordGiven
            | ResetInput::Approved
            | ResetInput::Cancel
            | ResetInput::Retry => vec![kind],
        })
        .collect()
}

fn recoveries() -> Vec<Recovery> {
    chain(Recovery::Unknown, |recovery| match recovery {
        Recovery::Unknown => Some(Recovery::Disabled),
        Recovery::Disabled => Some(Recovery::Enabled),
        Recovery::Enabled => Some(Recovery::Incomplete),
        Recovery::Incomplete => None,
    })
}

fn recovery_acts() -> Vec<RecoveryAct> {
    chain(RecoveryAct::SetUp, |act| match act {
        RecoveryAct::SetUp => Some(RecoveryAct::UseKey),
        RecoveryAct::UseKey => Some(RecoveryAct::NewKey),
        RecoveryAct::NewKey => Some(RecoveryAct::VerifyDevice),
        RecoveryAct::VerifyDevice => None,
    })
}

fn user_moves() -> Vec<UserMove> {
    chain(UserMove::Confirm, |by_user| match by_user {
        UserMove::Confirm => Some(UserMove::Password),
        UserMove::Password => Some(UserMove::Approved),
        UserMove::Approved => Some(UserMove::Cancel),
        UserMove::Cancel => Some(UserMove::Retry),
        UserMove::Retry => None,
    })
}

fn check_ends() -> Vec<CheckEnd> {
    chain(CheckEnd::Done, |end| match end {
        CheckEnd::Done => Some(CheckEnd::Refused),
        CheckEnd::Refused => Some(CheckEnd::TimedOut),
        CheckEnd::TimedOut => Some(CheckEnd::Failed),
        CheckEnd::Failed => None,
    })
}

fn givens() -> Vec<Given> {
    chain(Given::Password, |given| match given {
        Given::Password => Some(Given::Approval),
        Given::Approval => None,
    })
}

fn ask_ends() -> Vec<AskEnd> {
    chain(AskEnd::Done, |end| match end {
        AskEnd::Done => Some(AskEnd::Wants(Authentication::Password)),
        AskEnd::Wants(Authentication::Password) => Some(AskEnd::Wants(Authentication::Approval)),
        AskEnd::Wants(Authentication::Approval) => Some(AskEnd::Wants(Authentication::Other)),
        AskEnd::Wants(Authentication::Other) => Some(AskEnd::Failed),
        AskEnd::Failed => None,
    })
}

fn both() -> [bool; 2] {
    [false, true]
}

/// Yes, no, and what could not be read.
fn readings() -> [Option<bool>; 3] {
    [None, Some(false), Some(true)]
}

// The table of accounts-and-crypto.md, "The run".

type Next = (Stage, Option<ResetAction>);

fn ends(outcome: Outcome) -> Next {
    (Stage::Idle, Some(ResetAction::End(outcome)))
}

fn unchanged(cause: Cause) -> Next {
    ends(Outcome::Unchanged(cause))
}

fn begins(step: ResetStep) -> Next {
    match step {
        ResetStep::Sign => (Stage::Signing, Some(ResetAction::Sign)),
        ResetStep::DeleteBackup => (Stage::DeletingBackup, Some(ResetAction::DeleteBackup)),
        ResetStep::SetUpRecovery => (Stage::SettingUpRecovery, Some(ResetAction::SetUpRecovery)),
    }
}

/// The row "asking". A cancel the run remembers ends it at any answer but
/// that the keys were taken, and a request that failed is not called
/// cancelled.
fn after_asking(answer: ServerAnswer, cancelled: bool) -> Next {
    match (answer, cancelled) {
        (ServerAnswer::Taken, _) => begins(ResetStep::Sign),
        (ServerAnswer::Failed, _) => unchanged(Cause::Failed),
        (
            ServerAnswer::WantsPassword | ServerAnswer::WantsApproval | ServerAnswer::WantsOther,
            true,
        ) => unchanged(Cause::Cancelled),
        (ServerAnswer::WantsPassword, false) => (Stage::Password, None),
        (ServerAnswer::WantsApproval, false) => (Stage::Approval, None),
        (ServerAnswer::WantsOther, false) => unchanged(Cause::WantsOther),
    }
}

/// The row "checking". "Anything else" is a failure, and so is the answer to
/// the other question: a wrong password to an approval, or an approval that
/// did not come to a password. After a cancel the design does not say what
/// such an answer, which nobody gives, is called.
fn after_checking(given: Given, answer: CheckAnswer, cancelled: bool) -> Vec<Next> {
    let again = match given {
        Given::Password => (Stage::Password, None),
        Given::Approval => (Stage::Approval, None),
    };
    match (answer, given) {
        (CheckAnswer::Taken, _) => vec![begins(ResetStep::Sign)],
        (CheckAnswer::Failed, _) => vec![unchanged(Cause::Failed)],
        (CheckAnswer::Stopped, _) => vec![unchanged(Cause::Cancelled)],
        (CheckAnswer::WrongPassword, Given::Password)
        | (CheckAnswer::NotApproved, Given::Approval) => {
            if cancelled {
                vec![unchanged(Cause::Cancelled)]
            } else {
                vec![again]
            }
        }
        (CheckAnswer::WrongPassword, Given::Approval)
        | (CheckAnswer::NotApproved, Given::Password) => {
            if cancelled {
                vec![unchanged(Cause::Cancelled), unchanged(Cause::Failed)]
            } else {
                vec![unchanged(Cause::Failed)]
            }
        }
    }
}

/// The row of the three steps. Only setting up recovery meets a backup in
/// its way, so the design does not say what that answer does to the other
/// two: they may stop there or go on waiting, and nothing else.
fn after_step(stage: Stage, at: ResetStep, answer: StepAnswer) -> Vec<Next> {
    let stops = |at| (Stage::Stopped { at }, None);
    match (answer, at) {
        (StepAnswer::Done, ResetStep::Sign) => vec![begins(ResetStep::DeleteBackup)],
        (StepAnswer::Done, ResetStep::DeleteBackup) => vec![begins(ResetStep::SetUpRecovery)],
        (StepAnswer::Done, ResetStep::SetUpRecovery) => vec![ends(Outcome::Finished)],
        (StepAnswer::Failed, _) => vec![stops(at)],
        (StepAnswer::BackupInTheWay, ResetStep::SetUpRecovery) => {
            vec![stops(ResetStep::DeleteBackup)]
        }
        (StepAnswer::BackupInTheWay, ResetStep::Sign | ResetStep::DeleteBackup) => {
            vec![stops(at), (stage, None)]
        }
    }
}

/// What the design's table allows for one input. Whatever a stage does not
/// wait for changes nothing, but a confirmation is always answered.
fn table(stage: Stage, input: ResetInput) -> Vec<Next> {
    if let ResetInput::Confirm {
        verifying,
        recovering,
    } = input
    {
        let refused = |why| (stage, Some(ResetAction::Refuse(why)));
        return match (stage == Stage::Idle, verifying, recovering) {
            (false, _, _) => vec![refused(Why::Busy)],
            (true, false, false) => {
                vec![(Stage::Asking { cancelled: false }, Some(ResetAction::Ask))]
            }
            (true, true, false) => vec![refused(Why::Verifying)],
            (true, false, true) => vec![refused(Why::Recovering)],
            // The design does not say which of the two reasons is named.
            (true, true, true) => vec![refused(Why::Verifying), refused(Why::Recovering)],
        };
    }
    let ignored = vec![(stage, None)];
    match (stage, input) {
        (Stage::Asking { cancelled }, ResetInput::Asked(answer)) => {
            vec![after_asking(answer, cancelled)]
        }
        (Stage::Asking { cancelled: false }, ResetInput::Cancel) => {
            vec![(Stage::Asking { cancelled: true }, None)]
        }
        (Stage::Password, ResetInput::PasswordGiven) => vec![(
            Stage::CheckingPassword { cancelled: false },
            Some(ResetAction::SendPassword),
        )],
        (Stage::Approval, ResetInput::Approved) => vec![(
            Stage::CheckingApproval { cancelled: false },
            Some(ResetAction::AwaitApproval),
        )],
        (Stage::Password | Stage::Approval, ResetInput::Cancel) => {
            vec![unchanged(Cause::Cancelled)]
        }
        (Stage::CheckingPassword { cancelled }, ResetInput::Checked(answer)) => {
            after_checking(Given::Password, answer, cancelled)
        }
        (Stage::CheckingApproval { cancelled }, ResetInput::Checked(answer)) => {
            after_checking(Given::Approval, answer, cancelled)
        }
        (Stage::CheckingPassword { cancelled: false }, ResetInput::Cancel) => vec![(
            Stage::CheckingPassword { cancelled: true },
            Some(ResetAction::StopWaiting),
        )],
        (Stage::CheckingApproval { cancelled: false }, ResetInput::Cancel) => vec![(
            Stage::CheckingApproval { cancelled: true },
            Some(ResetAction::StopWaiting),
        )],
        (Stage::Signing, ResetInput::StepDone { step, answer }) if step == ResetStep::Sign => {
            after_step(stage, step, answer)
        }
        (Stage::DeletingBackup, ResetInput::StepDone { step, answer })
            if step == ResetStep::DeleteBackup =>
        {
            after_step(stage, step, answer)
        }
        (Stage::SettingUpRecovery, ResetInput::StepDone { step, answer })
            if step == ResetStep::SetUpRecovery =>
        {
            after_step(stage, step, answer)
        }
        (Stage::Stopped { at }, ResetInput::Retry) => vec![begins(at)],
        (
            Stage::Idle
            | Stage::Asking { .. }
            | Stage::Password
            | Stage::Approval
            | Stage::CheckingPassword { .. }
            | Stage::CheckingApproval { .. }
            | Stage::Signing
            | Stage::DeletingBackup
            | Stage::SettingUpRecovery
            | Stage::Stopped { .. },
            ResetInput::Confirm { .. }
            | ResetInput::Asked(_)
            | ResetInput::PasswordGiven
            | ResetInput::Approved
            | ResetInput::Checked(_)
            | ResetInput::Cancel
            | ResetInput::StepDone { .. }
            | ResetInput::Retry,
        ) => ignored,
    }
}

/// Every stage under every input does what the design's table says.
#[test]
fn each_stage_answers_each_input_as_the_table_says() {
    for stage in stages() {
        for input in reset_inputs() {
            let allowed = table(stage, input);
            let next = step(stage, input);
            assert!(
                allowed.contains(&next),
                "{stage:?} under {input:?} gives {next:?}, not one of {allowed:?}"
            );
        }
    }
}

// Every run, judged by what was asked for and answered.

/// A request the actor was told to make, and has not had answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Request {
    Keys,
    Check(Given),
    Step(ResetStep),
}

/// What only the user can do next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Turn {
    Give(Given),
    TryAgain,
}

/// What happened in one account, as somebody would note it who sees the
/// inputs and the actions and has never heard of a stage.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct History {
    running: bool,
    out: Option<Request>,
    turn: Option<Turn>,
    /// The user cancelled while that was still possible.
    cancelled: bool,
    /// What the last answer before the keys were taken makes of the run.
    cause: Option<Cause>,
    taken: bool,
    signed: bool,
    /// No backup is in the way: the last deletion succeeded, and no new
    /// backup has met another one since.
    deleted: bool,
    set_up: bool,
    /// A deletion was asked for in this reset, whether it succeeded or not.
    deletion_asked: bool,
}

impl History {
    /// Notes an input. An answer counts only for the request that is out.
    fn hears(&mut self, input: ResetInput) {
        match input {
            ResetInput::Asked(answer) => {
                if self.out == Some(Request::Keys) {
                    self.out = None;
                    match answer {
                        ServerAnswer::Taken => self.taken = true,
                        ServerAnswer::WantsPassword => {
                            self.turn = Some(Turn::Give(Given::Password));
                        }
                        ServerAnswer::WantsApproval => {
                            self.turn = Some(Turn::Give(Given::Approval));
                        }
                        ServerAnswer::WantsOther => self.cause = Some(Cause::WantsOther),
                        ServerAnswer::Failed => self.cause = Some(Cause::Failed),
                    }
                }
            }
            ResetInput::Checked(answer) => {
                if let Some(Request::Check(given)) = self.out {
                    self.out = None;
                    match (answer, given) {
                        (CheckAnswer::Taken, _) => self.taken = true,
                        (CheckAnswer::WrongPassword, Given::Password)
                        | (CheckAnswer::NotApproved, Given::Approval) => {
                            self.turn = Some(Turn::Give(given));
                        }
                        (CheckAnswer::Stopped, _) => self.cause = Some(Cause::Cancelled),
                        (CheckAnswer::Failed, _)
                        | (CheckAnswer::WrongPassword, Given::Approval)
                        | (CheckAnswer::NotApproved, Given::Password) => {
                            self.cause = Some(Cause::Failed);
                        }
                    }
                }
            }
            ResetInput::StepDone { step, answer } => {
                if self.out == Some(Request::Step(step)) {
                    self.out = None;
                    match answer {
                        StepAnswer::Done => match step {
                            ResetStep::Sign => self.signed = true,
                            ResetStep::DeleteBackup => self.deleted = true,
                            ResetStep::SetUpRecovery => self.set_up = true,
                        },
                        StepAnswer::Failed => self.turn = Some(Turn::TryAgain),
                        StepAnswer::BackupInTheWay => {
                            self.deleted = false;
                            self.turn = Some(Turn::TryAgain);
                        }
                    }
                }
            }
            ResetInput::Cancel => {
                if self.running && !self.taken {
                    self.cancelled = true;
                }
            }
            ResetInput::Confirm { .. }
            | ResetInput::PasswordGiven
            | ResetInput::Approved
            | ResetInput::Retry => {}
        }
    }

    /// Notes a request, which must be the only one and the user's turn over.
    fn requests(&mut self, request: Request) -> Result<(), &'static str> {
        if !self.running {
            return Err("a request with no reset running");
        }
        if self.out.is_some() {
            return Err("two requests at a time");
        }
        self.out = Some(request);
        self.turn = None;
        Ok(())
    }

    /// Notes what the actor is told to do about `input`, or says which rule
    /// of the design that breaks.
    fn sees(&mut self, input: ResetInput, action: Option<ResetAction>) -> Result<(), &'static str> {
        let turn = self.turn;
        match action {
            None => {}
            Some(ResetAction::Ask) => {
                if self.running {
                    return Err("a reset began while one was running");
                }
                if input
                    != (ResetInput::Confirm {
                        verifying: false,
                        recovering: false,
                    })
                {
                    return Err("a reset began without a free confirmation");
                }
                *self = Self {
                    running: true,
                    ..Self::default()
                };
                self.requests(Request::Keys)?;
            }
            Some(action @ (ResetAction::SendPassword | ResetAction::AwaitApproval)) => {
                let (given, by) = if action == ResetAction::SendPassword {
                    (Given::Password, ResetInput::PasswordGiven)
                } else {
                    (Given::Approval, ResetInput::Approved)
                };
                if input != by || turn != Some(Turn::Give(given)) {
                    return Err("the server was asked again without what it wants");
                }
                if self.cancelled || self.taken {
                    return Err("keys were offered after a cancel, or twice");
                }
                self.requests(Request::Check(given))?;
            }
            Some(ResetAction::StopWaiting) => {
                if input != ResetInput::Cancel || !matches!(self.out, Some(Request::Check(_))) {
                    return Err("a wait was stopped that nobody cancelled, or that is none");
                }
            }
            Some(ResetAction::Sign) => {
                if !self.taken || self.signed {
                    return Err("signed before the server took the keys, or twice");
                }
                self.requests(Request::Step(ResetStep::Sign))?;
            }
            Some(ResetAction::DeleteBackup) => {
                if !self.taken {
                    return Err("a backup deleted before the server took the keys");
                }
                if !self.signed || self.deleted {
                    return Err("a backup deleted out of its order");
                }
                self.deletion_asked = true;
                self.requests(Request::Step(ResetStep::DeleteBackup))?;
            }
            Some(ResetAction::SetUpRecovery) => {
                if !(self.taken && self.signed && self.deleted) || self.set_up {
                    return Err("recovery set up out of its order");
                }
                self.requests(Request::Step(ResetStep::SetUpRecovery))?;
            }
            Some(ResetAction::Refuse(why)) => {
                let ResetInput::Confirm {
                    verifying,
                    recovering,
                } = input
                else {
                    return Err("something else than a confirmation was refused");
                };
                let so = match why {
                    Why::Busy => self.running,
                    Why::Verifying => verifying,
                    Why::Recovering => recovering,
                };
                if !so {
                    return Err("refused for a reason that is not so");
                }
            }
            Some(ResetAction::End(outcome)) => {
                if !self.running || self.out.is_some() {
                    return Err("the end of no reset, or beside a request");
                }
                match outcome {
                    Outcome::Finished => {
                        if !(self.taken && self.signed && self.deleted && self.set_up) {
                            return Err("finished before all of it was done");
                        }
                    }
                    Outcome::Unchanged(cause) => {
                        if self.taken || self.deletion_asked {
                            return Err("called unchanged, and it is not");
                        }
                        let true_cause = match self.cause {
                            Some(Cause::Failed) => cause == Cause::Failed,
                            Some(Cause::WantsOther) if !self.cancelled => {
                                cause == Cause::WantsOther
                            }
                            Some(Cause::Cancelled | Cause::WantsOther) => cause == Cause::Cancelled,
                            None => self.cancelled && cause == Cause::Cancelled,
                        };
                        if !true_cause {
                            return Err("ended for a reason that is not so");
                        }
                    }
                }
                *self = Self::default();
            }
        }
        self.goes_on()
    }

    /// A reset that runs waits for an answer or for the user, and one the
    /// user cancelled waits for nothing more from them.
    fn goes_on(&self) -> Result<(), &'static str> {
        if self.running && self.out.is_none() && self.turn.is_none() {
            return Err("the reset waits for nothing");
        }
        if self.cancelled && !self.taken && self.out.is_none() {
            return Err("a cancelled reset did not end");
        }
        Ok(())
    }
}

/// An answer that no request gets, of which the design says nothing certain
/// ([`table`] has what it allows): a backup in the way of signing or of a
/// deletion, a wrong password for an approval, and an approval that did not
/// come for a password.
fn never_happens(input: ResetInput, out: Option<Request>) -> bool {
    matches!(
        (input, out),
        (
            ResetInput::StepDone {
                step: ResetStep::Sign | ResetStep::DeleteBackup,
                answer: StepAnswer::BackupInTheWay,
            },
            _
        ) | (
            ResetInput::Checked(CheckAnswer::WrongPassword),
            Some(Request::Check(Given::Approval))
        ) | (
            ResetInput::Checked(CheckAnswer::NotApproved),
            Some(Request::Check(Given::Password))
        )
    )
}

/// Every run from an idle account, of any length: from each pair of a stage
/// and a history that some run reaches, every input is tried, until no new
/// pair comes. Nothing is deleted before the server took the keys in the
/// same reset, or in one that ended unchanged; the three steps come in
/// order before the finished end; a backup in the way is deleted before
/// another try; one request is out at a time; and no reset hangs.
#[test]
fn every_run_keeps_the_order_of_the_calls() {
    let inputs = reset_inputs();
    let mut seen = vec![(Stage::Idle, History::default())];
    let mut runs: Vec<Vec<ResetInput>> = vec![Vec::new()];
    let mut finished = 0;
    let mut at = 0;
    while let Some(&(stage, history)) = seen.get(at) {
        for input in inputs.iter().copied() {
            if never_happens(input, history.out) {
                continue;
            }
            let (next, action) = step(stage, input);
            let mut after = history;
            after.hears(input);
            let judged = after.sees(input, action);
            let mut run = runs[at].clone();
            run.push(input);
            assert_eq!(judged, Ok(()), "{action:?} at the end of {run:?}");
            assert_eq!(
                is_running(next),
                after.running,
                "{next:?} at the end of {run:?}"
            );
            if action == Some(ResetAction::End(Outcome::Finished)) {
                finished += 1;
            }
            if !seen.contains(&(next, after)) {
                seen.push((next, after));
                runs.push(run);
            }
        }
        at += 1;
    }
    assert!(finished > 0, "no run finishes");
    for stage in stages() {
        assert!(
            seen.iter().any(|(reached, _)| *reached == stage),
            "no run reaches {stage:?}"
        );
    }
}

/// The calls in the order the design lists them, with a password mistyped
/// once, a new backup that fails, and one whose answer is lost on the way
/// back, so that the next try finds a backup in its way.
#[test]
fn a_reset_makes_its_calls_in_the_designs_order() {
    let done = |step| ResetInput::StepDone {
        step,
        answer: StepAnswer::Done,
    };
    let run = [
        (
            ResetInput::Confirm {
                verifying: false,
                recovering: false,
            },
            Some(ResetAction::Ask),
        ),
        (ResetInput::Asked(ServerAnswer::WantsPassword), None),
        (ResetInput::PasswordGiven, Some(ResetAction::SendPassword)),
        (ResetInput::Checked(CheckAnswer::WrongPassword), None),
        (ResetInput::PasswordGiven, Some(ResetAction::SendPassword)),
        (
            ResetInput::Checked(CheckAnswer::Taken),
            Some(ResetAction::Sign),
        ),
        (done(ResetStep::Sign), Some(ResetAction::DeleteBackup)),
        (
            done(ResetStep::DeleteBackup),
            Some(ResetAction::SetUpRecovery),
        ),
        (
            ResetInput::StepDone {
                step: ResetStep::SetUpRecovery,
                answer: StepAnswer::Failed,
            },
            None,
        ),
        (ResetInput::Retry, Some(ResetAction::SetUpRecovery)),
        (
            ResetInput::StepDone {
                step: ResetStep::SetUpRecovery,
                answer: StepAnswer::BackupInTheWay,
            },
            None,
        ),
        (ResetInput::Cancel, None),
        (ResetInput::Retry, Some(ResetAction::DeleteBackup)),
        (
            done(ResetStep::DeleteBackup),
            Some(ResetAction::SetUpRecovery),
        ),
        (
            done(ResetStep::SetUpRecovery),
            Some(ResetAction::End(Outcome::Finished)),
        ),
    ];
    let mut stage = Stage::Idle;
    for (input, expected) in run {
        let (next, action) = step(stage, input);
        assert_eq!(action, expected, "{input:?} at {stage:?}");
        stage = next;
    }
    assert_eq!(stage, Stage::Idle);
}

// What the answers are read from.

/// Three public keys that differ in one letter or in its case alone.
const KEYS: [&str; 3] = [
    "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
    "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAE",
    "aAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
];

/// Every read of a master key: none, no identity, and each of [`KEYS`].
fn stored_keys() -> Vec<StoredKey> {
    successors(Some(StoredKey::Unread), |read| match read {
        StoredKey::Unread => Some(StoredKey::Missing),
        StoredKey::Missing => Some(StoredKey::Key(KEYS[0].to_owned())),
        StoredKey::Key(key) => KEYS
            .iter()
            .skip_while(|known| *known != key)
            .nth(1)
            .map(|next| StoredKey::Key((*next).to_owned())),
    })
    .collect()
}

/// Every pair of reads around a request, with every read of the private
/// keys, and whether the server took the keys: the store has a master key
/// that it did not have before, and this device holds its private keys. A
/// read that failed shows nothing. An account that had no identity before
/// has a new one like any other.
fn store_reads() -> Vec<(StoreReads, bool)> {
    let mut all = Vec::new();
    for private in readings() {
        for before in stored_keys() {
            for now in stored_keys() {
                let another = match (&before, &now) {
                    (StoredKey::Unread, _) | (_, StoredKey::Unread | StoredKey::Missing) => false,
                    (StoredKey::Missing, StoredKey::Key(_)) => true,
                    (StoredKey::Key(before), StoredKey::Key(now)) => before != now,
                };
                let taken = another && private == Some(true);
                let before = match &before {
                    StoredKey::Unread => StoredKey::Unread,
                    StoredKey::Missing => StoredKey::Missing,
                    StoredKey::Key(key) => StoredKey::Key(key.clone()),
                };
                all.push((
                    StoreReads {
                        before,
                        now,
                        private,
                    },
                    taken,
                ));
            }
        }
    }
    all
}

/// Whether the server took the keys offered first is read from the store
/// alone. Where it did not, the server wants what it says, and a call that
/// says it succeeded did not.
#[test]
fn the_first_answer_is_read_from_the_store() {
    for (keys, taken) in store_reads() {
        for end in ask_ends() {
            let expected = if taken {
                ServerAnswer::Taken
            } else {
                match end {
                    AskEnd::Wants(Authentication::Password) => ServerAnswer::WantsPassword,
                    AskEnd::Wants(Authentication::Approval) => ServerAnswer::WantsApproval,
                    AskEnd::Wants(Authentication::Other) => ServerAnswer::WantsOther,
                    AskEnd::Done | AskEnd::Failed => ServerAnswer::Failed,
                }
            };
            assert_eq!(ask_answer(end, &keys), expected, "{end:?}, {keys:?}");
        }
    }
}

/// The same for a password and an approval. `auth` answers that it is done
/// also when it was stopped, so without new keys that is a cancel if the
/// actor stopped it and a failure if not. A password can be refused and an
/// approval can be late; the other way round it is "anything else". A call
/// that failed is never called stopped.
#[test]
fn a_checks_answer_is_read_from_the_store() {
    for (keys, taken) in store_reads() {
        for given in givens() {
            for end in check_ends() {
                for stopped in both() {
                    let expected = if taken {
                        CheckAnswer::Taken
                    } else {
                        match (end, given, stopped) {
                            (CheckEnd::Done, _, true) => CheckAnswer::Stopped,
                            (CheckEnd::Refused, Given::Password, _) => CheckAnswer::WrongPassword,
                            (CheckEnd::TimedOut, Given::Approval, _) => CheckAnswer::NotApproved,
                            (CheckEnd::Done, _, false)
                            | (CheckEnd::Refused, Given::Approval, _)
                            | (CheckEnd::TimedOut, Given::Password, _)
                            | (CheckEnd::Failed, _, _) => CheckAnswer::Failed,
                        }
                    };
                    assert_eq!(
                        check_answer(given, end, stopped, &keys),
                        expected,
                        "{given:?}, {end:?}, stopped {stopped}, {keys:?}"
                    );
                }
            }
        }
    }
}

/// From the store to the run: this device is signed with the new keys, which
/// is what leads to the deletion, exactly when the store shows them, however
/// the call ended and whether or not the user had cancelled.
#[test]
fn only_new_keys_in_the_store_lead_on() {
    for (keys, taken) in store_reads() {
        for cancelled in both() {
            let asked = ask_ends().into_iter().map(|end| {
                step(
                    Stage::Asking { cancelled },
                    ResetInput::Asked(ask_answer(end, &keys)),
                )
            });
            let checked = givens().into_iter().flat_map(|given| {
                let stage = match given {
                    Given::Password => Stage::CheckingPassword { cancelled },
                    Given::Approval => Stage::CheckingApproval { cancelled },
                };
                let keys = &keys;
                check_ends().into_iter().map(move |end| {
                    let answer = check_answer(given, end, cancelled, keys);
                    step(stage, ResetInput::Checked(answer))
                })
            });
            for (next, action) in asked.chain(checked) {
                assert_eq!(action == Some(ResetAction::Sign), taken, "{keys:?}");
                assert_eq!(next == Stage::Signing, taken, "{keys:?}");
                assert!(
                    taken || !cancelled || next == Stage::Idle,
                    "a cancelled reset goes on at {next:?}, {keys:?}"
                );
            }
        }
    }
}

/// The ways to authenticate of up to three stages, each stage a password or
/// not, and done or not.
fn flows() -> Vec<Vec<AuthStage>> {
    let mut all: Vec<Vec<AuthStage>> = vec![Vec::new()];
    let mut longest = all.clone();
    for _ in 0..3 {
        longest = longest
            .iter()
            .flat_map(|flow| {
                both().into_iter().flat_map(move |password| {
                    both().map(|completed| {
                        let mut flow = flow.clone();
                        flow.push(AuthStage {
                            password,
                            completed,
                        });
                        flow
                    })
                })
            })
            .collect();
        all.extend(longest.iter().cloned());
    }
    all
}

/// The server's own page first; else the password, where that alone
/// completes one of the ways; else nothing kyubi offers. Every two ways of
/// up to three stages are tried together, and none and one.
///
/// A way that asks for the password twice, both times not done, is left out:
/// the design does not say whether one password completes it.
#[test]
fn the_way_to_authenticate_is_the_page_and_else_the_password_alone() {
    let left = |flow: &[AuthStage]| -> Vec<AuthStage> {
        flow.iter()
            .copied()
            .filter(|stage| !stage.completed)
            .collect()
    };
    let ways: Vec<(Vec<AuthStage>, bool)> = flows()
        .into_iter()
        .filter(|flow| {
            let left = left(flow);
            left.len() < 2 || left.iter().any(|stage| !stage.password)
        })
        .map(|flow| {
            let by_password = left(&flow).iter().map(|stage| stage.password).eq([true]);
            (flow, by_password)
        })
        .collect();
    let check = |offered: &[Vec<AuthStage>], by_password: bool| {
        assert_eq!(
            authentication(true, offered),
            Authentication::Approval,
            "{offered:?}"
        );
        let expected = if by_password {
            Authentication::Password
        } else {
            Authentication::Other
        };
        assert_eq!(authentication(false, offered), expected, "{offered:?}");
    };
    check(&[], false);
    for (first, one) in &ways {
        check(std::slice::from_ref(first), *one);
        for (second, other) in &ways {
            check(&[first.clone(), second.clone()], *one || *other);
        }
    }
}

// The dialog, the gate and the buttons.

/// Another device is named unless the account is known to have none, and the
/// recovery key unless recovery is known to be off, each by its own read.
#[test]
fn a_way_that_loses_nothing_is_left_out_only_when_known_not_to_exist() {
    for last_device in readings() {
        for recovery_off in readings() {
            assert_eq!(
                safer_ways(last_device, recovery_off),
                SaferWays {
                    device: last_device != Some(true),
                    key: recovery_off != Some(true),
                },
                "last device {last_device:?}, recovery off {recovery_off:?}"
            );
        }
    }
}

/// Nothing runs beside a reset, one that stopped at a step included, and a
/// new recovery key is made only where recovery is enabled.
#[test]
fn nothing_touches_recovery_beside_a_reset() {
    for stage in stages() {
        assert_eq!(is_running(stage), stage != Stage::Idle, "{stage:?}");
        for recovery in recoveries() {
            for act in recovery_acts() {
                let expected = if stage == Stage::Idle {
                    match (act, recovery) {
                        (
                            RecoveryAct::NewKey,
                            Recovery::Unknown | Recovery::Disabled | Recovery::Incomplete,
                        ) => Err(ActRefusal::NoRecovery),
                        (RecoveryAct::NewKey, Recovery::Enabled)
                        | (
                            RecoveryAct::SetUp | RecoveryAct::UseKey | RecoveryAct::VerifyDevice,
                            _,
                        ) => Ok(()),
                    }
                } else {
                    Err(ActRefusal::Resetting)
                };
                assert_eq!(
                    may_act(stage, recovery, act),
                    expected,
                    "{act:?} at {stage:?} with {recovery:?}"
                );
            }
        }
    }
}

/// The reset's button shows while the device is known not to be verified or
/// recovery is incomplete, and not while a reset runs.
#[test]
fn the_button_shows_where_a_reset_helps_and_none_runs() {
    for stage in stages() {
        for verified in readings() {
            for recovery in recoveries() {
                let helps = verified == Some(false)
                    || match recovery {
                        Recovery::Incomplete => true,
                        Recovery::Unknown | Recovery::Disabled | Recovery::Enabled => false,
                    };
                assert_eq!(
                    shows_reset(stage, verified, recovery),
                    stage == Stage::Idle && helps,
                    "{stage:?}, verified {verified:?}, {recovery:?}"
                );
            }
        }
    }
}

/// The panel has a button for each move the reset takes where it stands, so
/// a move is taken exactly where the run does something with it, and the
/// table says where that is. A cancel the run remembers already has nothing
/// left to do, so it is not taken again.
#[test]
fn a_move_is_taken_exactly_where_the_run_waits_for_it() {
    for stage in stages() {
        for by_user in user_moves() {
            let (input, waited_for) = match by_user {
                UserMove::Confirm => (
                    ResetInput::Confirm {
                        verifying: false,
                        recovering: false,
                    },
                    stage == Stage::Idle,
                ),
                UserMove::Password => (ResetInput::PasswordGiven, stage == Stage::Password),
                UserMove::Approved => (ResetInput::Approved, stage == Stage::Approval),
                UserMove::Cancel => (
                    ResetInput::Cancel,
                    match stage {
                        Stage::Asking { cancelled }
                        | Stage::CheckingPassword { cancelled }
                        | Stage::CheckingApproval { cancelled } => !cancelled,
                        Stage::Password | Stage::Approval => true,
                        Stage::Idle
                        | Stage::Signing
                        | Stage::DeletingBackup
                        | Stage::SettingUpRecovery
                        | Stage::Stopped { .. } => false,
                    },
                ),
                UserMove::Retry => (ResetInput::Retry, matches!(stage, Stage::Stopped { .. })),
            };
            let taken = takes(stage, by_user);
            assert_eq!(taken, waited_for, "{by_user:?} at {stage:?}");
            assert_eq!(
                taken,
                step(stage, input).0 != stage,
                "{by_user:?} at {stage:?} is offered and does nothing, or the other way round"
            );
        }
    }
}

// Asking for the own keys again.

/// Five seconds before the question after a return and before the first one
/// for an unverified device, as D393 and D396 have it.
const FIRST: u32 = 5_000;
/// Another thirty before the second.
const SECOND: u32 = 30_000;
/// "Two requests for each start, each reading as verified and each return of
/// the connection bound what a truly unsigned device costs."
const MOST: u8 = 2;

fn own_devices() -> Vec<OwnDevice> {
    chain(OwnDevice::Unknown, |device| match device {
        OwnDevice::Unknown => Some(OwnDevice::Unverified),
        OwnDevice::Unverified => Some(OwnDevice::Verified),
        OwnDevice::Verified => None,
    })
}

fn own_inputs() -> Vec<OwnKeysInput> {
    chain(OwnKeysInput::Read, |input| match input {
        OwnKeysInput::Read => Some(OwnKeysInput::Online),
        OwnKeysInput::Online => Some(OwnKeysInput::WaitOver),
        OwnKeysInput::WaitOver => Some(OwnKeysInput::Answered),
        OwnKeysInput::Answered => None,
    })
}

fn own_works() -> Vec<OwnKeysWork> {
    chain(OwnKeysWork::Nothing, |work| match work {
        OwnKeysWork::Nothing => Some(OwnKeysWork::Waiting),
        OwnKeysWork::Waiting => Some(OwnKeysWork::Asking),
        OwnKeysWork::Asking => None,
    })
}

fn own_facts() -> Vec<OwnKeysFacts> {
    let mut all = Vec::new();
    for device in own_devices() {
        for holds_key in readings() {
            for reset in stages() {
                all.push(OwnKeysFacts {
                    device,
                    holds_key,
                    reset,
                });
            }
        }
    }
    all
}

/// Whether the device reads as unverified and could sign itself: the account
/// holds its self-signing key, which a failed read does not say.
fn could_sign(facts: OwnKeysFacts) -> bool {
    facts.device == OwnDevice::Unverified && facts.holds_key == Some(true)
}

/// What happened to the questions of one account.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Asked {
    /// The account came back online and has not asked since.
    owes: bool,
    /// The questions it could sign after, since the device last read as
    /// verified or the account came back online.
    signing: u8,
    /// The wait that the next question follows. It stands only as long as
    /// its reason: "after 5 seconds" counts from when the device last began
    /// to read as one that could sign itself.
    waits: bool,
    /// A question is out.
    out: bool,
}

impl Asked {
    /// What D393 and D396 want done about an input.
    fn wants(&mut self, input: OwnKeysInput, facts: OwnKeysFacts) -> Option<OwnKeysAction> {
        let over = match input {
            OwnKeysInput::Read => false,
            OwnKeysInput::Online => {
                self.owes = true;
                self.signing = 0;
                false
            }
            OwnKeysInput::WaitOver => std::mem::take(&mut self.waits),
            OwnKeysInput::Answered => {
                self.out = false;
                false
            }
        };
        if facts.device == OwnDevice::Verified {
            self.signing = 0;
        }
        // None runs beside a reset.
        if facts.reset != Stage::Idle {
            self.waits = false;
            return std::mem::take(&mut self.out).then_some(OwnKeysAction::DropRequest);
        }
        // No two are out at a time.
        if self.out {
            return None;
        }
        let may_sign = could_sign(facts);
        let wanted = self.owes || (may_sign && self.signing < MOST);
        if !wanted {
            self.waits = false;
            return None;
        }
        if over {
            self.out = true;
            self.owes = false;
            self.signing += u8::from(may_sign);
            return Some(OwnKeysAction::Ask { may_sign });
        }
        // A new return begins the wait anew, and nothing else does.
        if self.waits && input != OwnKeysInput::Online {
            return None;
        }
        self.waits = true;
        let ms = if self.signing == 0 { FIRST } else { SECOND };
        Some(OwnKeysAction::Wait { ms })
    }
}

/// The module's numbers are the ones the decision records name.
#[test]
fn the_waits_and_the_most_requests_are_those_of_the_records() {
    assert_eq!(FIRST_WAIT_MS, FIRST);
    assert_eq!(SECOND_WAIT_MS, SECOND);
    assert_eq!(MOST_ASKS, MOST);
}

/// Every run from an account's start, of any length, asks and waits exactly
/// when the records say. An end of a wait or an answer comes also where none
/// is expected, since a timer may outlive the wait that a reset ended.
#[test]
fn every_run_asks_for_the_own_keys_as_the_records_say() {
    let facts = own_facts();
    let inputs = own_inputs();
    let mut seen = vec![(OwnKeys::start(), Asked::default())];
    let mut runs: Vec<Vec<(OwnKeysInput, OwnKeysFacts)>> = vec![Vec::new()];
    let mut at = 0;
    while let Some(&(state, history)) = seen.get(at) {
        for input in &inputs {
            for facts in &facts {
                let mut after = history;
                let expected = after.wants(*input, *facts);
                let (next, action) = own_keys_step(state, *input, *facts);
                let mut run = runs[at].clone();
                run.push((*input, *facts));
                assert_eq!(action, expected, "at the end of {run:?}");
                if !seen.contains(&(next, after)) {
                    seen.push((next, after));
                    runs.push(run);
                }
            }
        }
        at += 1;
    }
    assert!(at > 8, "only {at} states were reached");
}

/// Also from a state no run reaches: a question follows only the end of a
/// wait with no reset running, says truly whether the account signs after
/// it, and has a reason; and a reset leaves neither a wait nor a question.
#[test]
fn no_state_asks_without_reason_or_beside_a_reset() {
    for asked in 0..=u8::MAX {
        for owed in both() {
            for work in own_works() {
                let state = OwnKeys { asked, owed, work };
                for input in own_inputs() {
                    for facts in own_facts() {
                        let (next, action) = own_keys_step(state, input, facts);
                        let resetting = facts.reset != Stage::Idle;
                        let allowed = match action {
                            None => true,
                            Some(OwnKeysAction::Wait { ms }) => {
                                !resetting && (ms == FIRST || ms == SECOND)
                            }
                            Some(OwnKeysAction::Ask { may_sign }) => {
                                !resetting
                                    && input == OwnKeysInput::WaitOver
                                    && work == OwnKeysWork::Waiting
                                    && may_sign == could_sign(facts)
                                    && (owed || may_sign)
                            }
                            Some(OwnKeysAction::DropRequest) => {
                                resetting && work == OwnKeysWork::Asking
                            }
                        };
                        assert!(allowed, "{action:?} at {state:?}, {input:?}, {facts:?}");
                        assert!(
                            !resetting || next.work == OwnKeysWork::Nothing,
                            "{next:?} beside a reset, from {state:?}, {input:?}, {facts:?}"
                        );
                    }
                }
            }
        }
    }
}

/// What comes from outside in a run on the clock.
#[derive(Clone, Copy, Debug)]
enum Happening {
    Facts(OwnKeysFacts),
    Online,
    Pass(u64),
}

/// A line of a run's log.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Line {
    Read(OwnKeysFacts),
    Online,
    Ask {
        may_sign: bool,
    },
    /// The question ended, answered or given up.
    Ended,
}

/// An account on a clock of the test's own, which does what the core says.
struct World {
    now: u64,
    state: OwnKeys,
    facts: OwnKeysFacts,
    timer: Option<u64>,
    answer: Option<u64>,
    /// How long the server takes for an answer.
    latency: u64,
    log: Vec<(u64, Line)>,
}

impl World {
    fn new(latency: u64) -> Self {
        Self {
            now: 0,
            state: OwnKeys::start(),
            facts: OwnKeysFacts {
                device: OwnDevice::Unknown,
                holds_key: None,
                reset: Stage::Idle,
            },
            timer: None,
            answer: None,
            latency,
            log: Vec::new(),
        }
    }

    fn feed(&mut self, input: OwnKeysInput) -> Result<(), TestCaseError> {
        let (state, action) = own_keys_step(self.state, input, self.facts);
        self.state = state;
        match action {
            None => {}
            // In place of any other.
            Some(OwnKeysAction::Wait { ms }) => {
                prop_assert!(self.answer.is_none(), "a wait beside a question");
                self.timer = Some(self.now + u64::from(ms));
            }
            Some(OwnKeysAction::Ask { may_sign }) => {
                prop_assert!(self.answer.is_none(), "two questions at a time");
                self.answer = Some(self.now + self.latency);
                self.log.push((self.now, Line::Ask { may_sign }));
            }
            Some(OwnKeysAction::DropRequest) => {
                prop_assert!(self.answer.is_some(), "no question is out to give up");
                self.answer = None;
                self.log.push((self.now, Line::Ended));
            }
        }
        prop_assert!(
            self.facts.reset == Stage::Idle || self.answer.is_none(),
            "a question is out beside a reset"
        );
        Ok(())
    }

    fn happens(&mut self, happening: Happening) -> Result<(), TestCaseError> {
        match happening {
            Happening::Facts(facts) => {
                self.facts = facts;
                self.log.push((self.now, Line::Read(facts)));
                self.feed(OwnKeysInput::Read)
            }
            Happening::Online => {
                self.log.push((self.now, Line::Online));
                self.feed(OwnKeysInput::Online)
            }
            Happening::Pass(ms) => {
                let until = self.now + ms;
                while let Some(due) = self.timer.into_iter().chain(self.answer).min()
                    && due <= until
                {
                    self.now = due;
                    if self.answer == Some(due) {
                        self.answer = None;
                        self.log.push((due, Line::Ended));
                        self.feed(OwnKeysInput::Answered)?;
                    } else {
                        self.timer = None;
                        self.feed(OwnKeysInput::WaitOver)?;
                    }
                }
                self.now = until;
                Ok(())
            }
        }
    }
}

fn happening() -> impl Strategy<Value = Happening> {
    // An unverified device that holds its key and no reset more often than
    // the rest, or few runs would come to a second question.
    let facts = (
        prop_oneof![
            3 => Just(OwnDevice::Unverified),
            1 => select(own_devices()),
        ],
        prop_oneof![3 => Just(Some(true)), 1 => select(readings().to_vec())],
        prop_oneof![4 => Just(Stage::Idle), 1 => select(stages())],
    )
        .prop_map(|(device, holds_key, reset)| {
            Happening::Facts(OwnKeysFacts {
                device,
                holds_key,
                reset,
            })
        });
    prop_oneof![
        3 => facts,
        2 => Just(Happening::Online),
        5 => (0_u64..45_000).prop_map(Happening::Pass),
        2 => select(vec![1_u64, 4_999, 5_000, 29_999, 30_000]).prop_map(Happening::Pass),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(4096))]

    /// The log of a random run, read after it. Each return of the connection
    /// is followed by a question, whatever the device reads as, five seconds
    /// after the last return or later; each question answers a return or is
    /// one the account may sign after, which it then could for five seconds
    /// at least; of the latter there are at most two between
    /// two readings as verified or returns, the second thirty seconds after
    /// the first ended or later; and an account left unverified, with its key
    /// and no reset, has asked both.
    #[test]
    fn the_log_of_a_run_keeps_the_records(
        happenings in vec(happening(), 0..40),
        latency in 0_u64..20_000,
    ) {
        let mut world = World::new(latency);
        for happening in happenings {
            world.happens(happening)?;
        }
        let left = OwnKeysFacts {
            device: OwnDevice::Unverified,
            holds_key: Some(true),
            reset: Stage::Idle,
        };
        world.happens(Happening::Facts(left))?;
        world.happens(Happening::Pass(300_000))?;

        let mut online_at: Option<u64> = None;
        let mut signing = 0;
        let mut ended_at = 0;
        let mut facts: Option<OwnKeysFacts> = None;
        // Since when the device reads as one that could sign itself.
        let mut could_since: Option<u64> = None;
        for (at, line) in &world.log {
            match line {
                Line::Read(now) => {
                    facts = Some(*now);
                    could_since = could_sign(*now).then(|| could_since.unwrap_or(*at));
                    if now.device == OwnDevice::Verified {
                        signing = 0;
                    }
                }
                Line::Online => {
                    online_at = Some(*at);
                    signing = 0;
                }
                Line::Ended => ended_at = *at,
                Line::Ask { may_sign } => {
                    prop_assert_eq!(*may_sign, facts.is_some_and(could_sign), "at {}", at);
                    prop_assert!(online_at.is_some() || *may_sign, "for nothing, at {}", at);
                    if let Some(online_at) = online_at.take() {
                        prop_assert!(at - online_at >= 5_000, "too soon after a return, at {}", at);
                    } else {
                        prop_assert!(
                            could_since.is_some_and(|since| at - since >= 5_000),
                            "too soon after the reading, at {}", at
                        );
                    }
                    if *may_sign {
                        signing += 1;
                        prop_assert!(signing <= 2, "a third question, at {}", at);
                        prop_assert!(
                            signing == 1 || at - ended_at >= 30_000,
                            "the second too soon, at {}", at
                        );
                    }
                }
            }
        }
        prop_assert_eq!(online_at, None, "a return without its question");
        prop_assert_eq!(signing, 2, "an unverified device did not ask twice");
    }

    /// An account that comes online in peace asks after five seconds to the
    /// millisecond, and once: whatever its device reads as and whether or not
    /// it holds the key. Only one that could sign itself asks a second time,
    /// thirty seconds after the answer, and never a third.
    #[test]
    fn a_return_in_peace_asks_on_time(
        device in select(own_devices()),
        holds_key in select(readings().to_vec()),
        before in 0_u64..5_000,
        latency in 0_u64..20_000,
    ) {
        let facts = OwnKeysFacts { device, holds_key, reset: Stage::Idle };
        let mut world = World::new(latency);
        world.happens(Happening::Facts(facts))?;
        world.happens(Happening::Pass(before))?;
        world.happens(Happening::Online)?;
        world.happens(Happening::Pass(300_000))?;
        let asked: Vec<u64> = world
            .log
            .iter()
            .filter(|(_, line)| matches!(line, Line::Ask { .. }))
            .map(|(at, _)| *at)
            .collect();
        let first = before + 5_000;
        let expected = if could_sign(facts) {
            vec![first, first + latency + 30_000]
        } else {
            vec![first]
        };
        prop_assert_eq!(asked, expected);
    }
}
