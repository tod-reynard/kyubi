// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Removing an account: which steps a removal takes, in which order, and
//! that one removal runs at a time, for one account.
//!
//! Properties ST-13 to ST-17 of component 20 of
//! [verification.md](../../../../docs/verification.md). The rule is
//! accounts-and-crypto.md's, under *Removing an account*: "Remove account"
//! signs the device out and deletes everything kyubi holds for the account,
//! and "Forget locally" does the same without the sign-out. One action
//! removes one account and is never fanned out (D11).
//!
//! The shell holds one [`Removals`] for the process. It asks
//! [`Removals::begin`] when the user confirmed the dialog, carries out the
//! step of the [`RemovalTicket`] it is given, for the ticket's account and
//! no other, and hands the ticket back to [`Removals::done`] with whether
//! the step succeeded. The answer is the next ticket, or the end of the
//! run. A step that failed ends the run: every step is one the shell can
//! carry out again, so the user runs the removal again, or forgets the
//! account locally when it was the sign-out that failed.
use crate::key_pool::AcctId;
use vstd::prelude::*;

verus! {

/// ST-14. The steps of a removal, in order: the sign-out for "Remove
/// account" alone; then the account's panels, its actor, its secrets, its
/// data and its cache; its settings unless the user keeps them; and the
/// registry entry last.
pub open spec fn spec_plan(kind: RemovalKind, keep_settings: bool) -> Seq<RemovalStep> {
    let head = if kind is Remove {
        seq![RemovalStep::SignOut]
    } else {
        Seq::<RemovalStep>::empty()
    };
    let tail = if keep_settings {
        seq![RemovalStep::DeleteEntry]
    } else {
        seq![RemovalStep::DeleteSettings, RemovalStep::DeleteEntry]
    };
    head + seq![
        RemovalStep::ClosePanels,
        RemovalStep::StopActor,
        RemovalStep::DeleteSecrets,
        RemovalStep::DeleteData,
        RemovalStep::DeleteCache,
    ] + tail
}

/// ST-16. Whether a removal with these facts waits for the user's word on
/// the loss of keys: "Remove account", where this device may hold keys that
/// the backup lacks (D1421), and also unless it was read that
/// this is not the account's last device or that recovery is set up.
pub closed spec fn spec_key_loss_at_stake(facts: RemovalFacts) -> bool {
    facts.kind is Remove && (facts.only_here || facts.last_device != Some(false)
        && facts.recovery_set_up != Some(true))
}

/// ST-13, ST-16. Why a removal does not begin: another one runs, or the
/// keys are at stake and the user has not confirmed.
pub closed spec fn spec_begin_refusal(running: Option<RunModel>, facts: RemovalFacts) -> Option<
    RemovalRefusal,
> {
    if running is Some {
        Some(RemovalRefusal::Busy)
    } else if spec_key_loss_at_stake(facts) && !facts.key_loss_confirmed {
        Some(RemovalRefusal::KeyLossUnconfirmed)
    } else {
        None
    }
}

/// ST-13 to ST-15. What a report that `step` was carried out for `acct`
/// does to the run. A report for another account, or for another step than
/// the run's current one, is not this run's and changes nothing. A step
/// that failed ends the run. The last step ends it. Any other step moves
/// the run on by one.
pub closed spec fn spec_done(
    running: Option<RunModel>,
    acct: AcctId,
    step: RemovalStep,
    ok: bool,
) -> DoneModel {
    match running {
        None => DoneModel::NotRunning,
        Some(run) => {
            let plan = spec_plan(run.kind, run.keep_settings);
            if run.acct != acct || run.at >= plan.len() || plan[run.at as int] != step {
                DoneModel::NotRunning
            } else if !ok {
                DoneModel::Failed(step)
            } else if run.at + 1 == plan.len() {
                DoneModel::Finished
            } else {
                DoneModel::Next(RunModel { at: run.at + 1, ..run })
            }
        },
    }
}

/// The run after a report, as [`spec_done`] answers it.
pub open spec fn spec_after_done(running: Option<RunModel>, done: DoneModel) -> Option<RunModel> {
    match done {
        DoneModel::Next(run) => Some(run),
        DoneModel::Finished | DoneModel::Failed(_) => None,
        DoneModel::NotRunning => running,
    }
}

/// What can happen to the process's one [`Removals`]: a call of
/// [`Removals::begin`] or of [`Removals::done`], with its arguments.
pub ghost enum RemovalEvent {
    /// The user asks for a removal.
    Begin {
        /// The account.
        acct: AcctId,
        /// What the dialog and the client gave.
        facts: RemovalFacts,
    },
    /// The shell hands a ticket back.
    Done {
        /// The ticket's account.
        acct: AcctId,
        /// The ticket's step.
        step: RemovalStep,
        /// Whether the step succeeded.
        ok: bool,
    },
}

/// ST-13 to ST-15. The run after an event, as the contracts of
/// [`Removals::begin`] and [`Removals::done`] have it.
pub closed spec fn spec_after_event(running: Option<RunModel>, event: RemovalEvent) -> Option<
    RunModel,
> {
    match event {
        RemovalEvent::Begin { acct, facts } => if spec_begin_refusal(running, facts) is None {
            Some(RunModel { acct, kind: facts.kind, keep_settings: facts.keep_settings, at: 0 })
        } else {
            running
        },
        RemovalEvent::Done { acct, step, ok } => spec_after_done(
            running,
            spec_done(running, acct, step, ok),
        ),
    }
}

/// ST-13 to ST-15. The ticket an event hands out, if any: the account and
/// the step the shell may then carry out.
pub closed spec fn spec_handed(running: Option<RunModel>, event: RemovalEvent) -> Option<
    (AcctId, RemovalStep),
> {
    match event {
        RemovalEvent::Begin { acct, facts } => if spec_begin_refusal(running, facts) is None {
            Some((acct, spec_plan(facts.kind, facts.keep_settings)[0]))
        } else {
            None
        },
        RemovalEvent::Done { acct, step, ok } => match spec_done(running, acct, step, ok) {
            DoneModel::Next(run) => Some(
                (run.acct, spec_plan(run.kind, run.keep_settings)[run.at as int]),
            ),
            _ => None,
        },
    }
}

/// The run after these events, from the start of the process.
pub closed spec fn spec_run_after(events: Seq<RemovalEvent>) -> Option<RunModel>
    decreases events.len(),
{
    if events.len() == 0 {
        None
    } else {
        spec_after_event(spec_run_after(events.drop_last()), events.last())
    }
}

/// The ticket the event at place `at` hands out, if any.
pub closed spec fn spec_handed_at(events: Seq<RemovalEvent>, at: int) -> Option<
    (AcctId, RemovalStep),
> {
    spec_handed(spec_run_after(events.take(at)), events[at])
}

/// The steps the events from place `from` up to `to` hand out, in order,
/// whoever they are for.
pub closed spec fn spec_steps_handed(events: Seq<RemovalEvent>, from: int, to: int) -> Seq<
    RemovalStep,
>
    decreases to - from,
{
    if to <= from {
        Seq::empty()
    } else {
        let before = spec_steps_handed(events, from, to - 1);
        match spec_handed_at(events, to - 1) {
            Some((_, step)) => before.push(step),
            None => before,
        }
    }
}

/// Whether the event at place `begun` begins a removal, and that removal is
/// still under way after every event from there up to place `to`, that one
/// left out.
pub closed spec fn spec_one_run(events: Seq<RemovalEvent>, begun: int, to: int) -> bool {
    &&& 0 <= begun < to <= events.len()
    &&& events[begun] is Begin
    &&& spec_run_after(events.take(begun)) is None
    &&& forall|i: int| begun < i <= to ==> spec_run_after(#[trigger] events.take(i)) is Some
}

/// Which removal the user asked for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RemovalKind {
    /// "Remove account": sign this device out, then delete everything
    /// kyubi holds for the account.
    Remove,
    /// "Forget locally": delete everything kyubi holds for the account and
    /// leave the device on the server, for a homeserver that is gone or
    /// unreachable.
    ForgetLocally,
}

/// One step of a removal. Each acts on the one account of its ticket.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RemovalStep {
    /// Sign the device out (`Client::logout`).
    SignOut,
    /// Close the account's panels in every window (`close_account`,
    /// LT-32).
    ClosePanels,
    /// Stop the account's actor and close its client. The key pool is told,
    /// so the rows the account decrypted for others revert.
    StopActor,
    /// Delete the account's store key and session from the secret store.
    DeleteSecrets,
    /// Delete `<data>/accounts/<acct-id>/`: the stores, kyubi's own caches
    /// and `session.enc`.
    DeleteData,
    /// Delete `<cache>/accounts/<acct-id>/`.
    DeleteCache,
    /// Delete `<config>/accounts/<acct-id>/`, the account's settings.
    DeleteSettings,
    /// Delete the account's entry from the registry.
    DeleteEntry,
}

/// What the dialog and the account's client gave for a removal.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct RemovalFacts {
    /// Which removal the user asked for.
    pub kind: RemovalKind,
    /// Whether this is the account's last device, when that was read.
    pub last_device: Option<bool>,
    /// Whether recovery is set up and brings back what is in the key backup,
    /// when that was read.
    pub recovery_set_up: Option<bool>,
    /// Whether this device holds message keys that are missing from the backup
    /// it makes, or that could not be read. Another device may have no way to
    /// get them, so that there is one settles nothing, and neither does
    /// recovery.
    pub only_here: bool,
    /// Whether the user was told that encrypted history becomes unreadable
    /// everywhere and chose to go on.
    pub key_loss_confirmed: bool,
    /// Whether the user chose to keep the account's settings. Deleting
    /// them is the default.
    pub keep_settings: bool,
}

/// Why a removal did not begin. Nothing changed.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RemovalRefusal {
    /// A removal is running. One runs at a time (D11).
    Busy,
    /// The keys are at stake and the user has not confirmed.
    KeyLossUnconfirmed,
}

/// A removal that runs, as the specification reads it.
pub ghost struct RunModel {
    /// The account being removed.
    pub acct: AcctId,
    /// Which removal it is.
    pub kind: RemovalKind,
    /// Whether the account's settings are kept.
    pub keep_settings: bool,
    /// The place of the current step in the plan.
    pub at: nat,
}

/// The answer to a report, as the specification reads it.
pub ghost enum DoneModel {
    /// The run goes on, with this step next.
    Next(RunModel),
    /// The run's last step is done.
    Finished,
    /// The step failed, and the run ended there.
    Failed(RemovalStep),
    /// The report was not for the run's current step.
    NotRunning,
}

/// The permission to carry out one step of a removal, for one account.
/// Only [`Removals::begin`] and [`Removals::done`] make one, it cannot be
/// copied, and [`Removals::done`] takes it back.
pub struct RemovalTicket {
    acct: AcctId,
    step: RemovalStep,
}

impl RemovalTicket {
    /// The account the step is for, as a spec value.
    pub closed spec fn spec_acct(&self) -> AcctId {
        self.acct
    }

    /// The step, as a spec value.
    pub closed spec fn spec_step(&self) -> RemovalStep {
        self.step
    }

    /// The account the step is for.
    pub fn acct(&self) -> (r: AcctId)
        ensures
            r == self.spec_acct(),
    {
        self.acct
    }

    /// The step to carry out.
    pub fn step(&self) -> (r: RemovalStep)
        ensures
            r == self.spec_step(),
    {
        self.step
    }
}

/// What follows a report.
pub enum RemovalNext {
    /// The next step of the run.
    Do(RemovalTicket),
    /// The run is finished: the account is removed.
    Finished,
    /// The step failed. The run ended, and no further step is taken.
    Failed(RemovalStep),
    /// The ticket was not for the current step of a run. Nothing changed.
    NotRunning,
}

/// The run a [`Removals`] holds.
struct Run {
    acct: AcctId,
    kind: RemovalKind,
    keep_settings: bool,
    at: usize,
}

/// The removals of the process: at most one runs (ST-13). Its fields are
/// private: it starts from [`Removals::idle`] and changes only by
/// [`Removals::begin`] and [`Removals::done`].
pub struct Removals {
    run: Option<Run>,
}

impl View for Removals {
    type V = Option<RunModel>;

    closed spec fn view(&self) -> Option<RunModel> {
        match self.run {
            Some(run) => Some(
                RunModel {
                    acct: run.acct,
                    kind: run.kind,
                    keep_settings: run.keep_settings,
                    at: run.at as nat,
                },
            ),
            None => None,
        }
    }
}

/// Whether two steps are the same.
fn same_step(a: RemovalStep, b: RemovalStep) -> (r: bool)
    ensures
        r == (a == b),
{
    matches!(
        (a, b),
        (RemovalStep::SignOut, RemovalStep::SignOut)
            | (RemovalStep::ClosePanels, RemovalStep::ClosePanels)
            | (RemovalStep::StopActor, RemovalStep::StopActor)
            | (RemovalStep::DeleteSecrets, RemovalStep::DeleteSecrets)
            | (RemovalStep::DeleteData, RemovalStep::DeleteData)
            | (RemovalStep::DeleteCache, RemovalStep::DeleteCache)
            | (RemovalStep::DeleteSettings, RemovalStep::DeleteSettings)
            | (RemovalStep::DeleteEntry, RemovalStep::DeleteEntry)
    )
}

/// The step at place `at` of the plan, if the plan is that long.
fn step_at(kind: RemovalKind, keep_settings: bool, at: usize) -> (r: Option<RemovalStep>)
    ensures
        r == (if at < spec_plan(kind, keep_settings).len() {
            Some(spec_plan(kind, keep_settings)[at as int])
        } else {
            None
        }),
{
    if at >= 8 {
        return None;
    }
    let place = match kind {
        RemovalKind::Remove => at,
        RemovalKind::ForgetLocally => at + 1,
    };
    match place {
        0 => Some(RemovalStep::SignOut),
        1 => Some(RemovalStep::ClosePanels),
        2 => Some(RemovalStep::StopActor),
        3 => Some(RemovalStep::DeleteSecrets),
        4 => Some(RemovalStep::DeleteData),
        5 => Some(RemovalStep::DeleteCache),
        6 => {
            if keep_settings {
                Some(RemovalStep::DeleteEntry)
            } else {
                Some(RemovalStep::DeleteSettings)
            }
        },
        7 => {
            if keep_settings {
                None
            } else {
                Some(RemovalStep::DeleteEntry)
            }
        },
        _ => None,
    }
}

/// Whether the keys are at stake ([`spec_key_loss_at_stake`]).
fn key_loss_at_stake(facts: RemovalFacts) -> (r: bool)
    ensures
        r == spec_key_loss_at_stake(facts),
{
    let last_device_ruled_out = match facts.last_device {
        Some(last) => !last,
        None => false,
    };
    let recovery = facts.recovery_set_up.unwrap_or(false);
    matches!(facts.kind, RemovalKind::Remove) && (facts.only_here || !last_device_ruled_out
        && !recovery)
}

impl Removals {
    /// A run's place is inside its plan.
    #[verifier::type_invariant]
    spec fn inv(self) -> bool {
        self.run matches Some(run) ==> run.at < spec_plan(run.kind, run.keep_settings).len()
    }

    /// No removal runs.
    pub fn idle() -> (r: Removals)
        ensures
            r@ is None,
    {
        Removals { run: None }
    }

    /// The account whose removal runs, if one does.
    pub fn running(&self) -> (r: Option<AcctId>)
        ensures
            r is Some <==> self@ is Some,
            r matches Some(acct) ==> self@ matches Some(run) && run.acct == acct,
    {
        let mut acct = None;
        if let Some(run) = &self.run {
            acct = Some(run.acct);
        }
        acct
    }

    /// Begins the removal of `acct`, and answers the ticket for its first
    /// step.
    ///
    /// - ST-13: one removal runs at a time. While one runs, every other is
    ///   refused, for the same account and for any other, and nothing
    ///   changes.
    /// - ST-16: "Remove account" begins without the user's word on the
    ///   loss of keys only when it was read that this is not the account's
    ///   last device, or that recovery is set up, and it was read
    ///   too that no key is missing from the backup this device makes, or
    ///   that it makes none. What could not be read counts as the worse case. "Forget locally" asks nothing of the
    ///   server and is not held back.
    /// - ST-14: the first step is the sign-out for "Remove account" and the
    ///   closing of the account's panels for "Forget locally".
    ///
    /// # Errors
    ///
    /// `Busy` while a removal runs, and otherwise `KeyLossUnconfirmed` when
    /// the keys are at stake and the user has not confirmed. Nothing
    /// changed.
    pub fn begin(&mut self, acct: AcctId, facts: RemovalFacts) -> (r: Result<
        RemovalTicket,
        RemovalRefusal,
    >)
        ensures
            match r {
                Ok(ticket) => {
                    &&& spec_begin_refusal(old(self)@, facts) is None
                    &&& old(self)@ is None
                    &&& final(self)@ == Some(
                        RunModel {
                            acct,
                            kind: facts.kind,
                            keep_settings: facts.keep_settings,
                            at: 0,
                        },
                    )
                    &&& ticket.spec_acct() == acct
                    &&& ticket.spec_step() == spec_plan(facts.kind, facts.keep_settings)[0]
                },
                Err(e) => spec_begin_refusal(old(self)@, facts) == Some(e) && final(self)@ == old(
                    self,
                )@,
            },
            // What the run lemmas say of a `Begin` is said of this call.
            final(self)@ == spec_after_event(old(self)@, RemovalEvent::Begin { acct, facts }),
            match r {
                Ok(ticket) => spec_handed(old(self)@, RemovalEvent::Begin { acct, facts }) == Some(
                    (ticket.spec_acct(), ticket.spec_step()),
                ),
                Err(_) => spec_handed(old(self)@, RemovalEvent::Begin { acct, facts }) is None,
            },
    {
        if self.run.is_some() {
            return Err(RemovalRefusal::Busy);
        }
        if key_loss_at_stake(facts) && !facts.key_loss_confirmed {
            return Err(RemovalRefusal::KeyLossUnconfirmed);
        }
        let step = match facts.kind {
            RemovalKind::Remove => RemovalStep::SignOut,
            RemovalKind::ForgetLocally => RemovalStep::ClosePanels,
        };
        self.run = Some(Run { acct, kind: facts.kind, keep_settings: facts.keep_settings, at: 0 });
        Ok(RemovalTicket { acct, step })
    }

    /// Takes back the ticket of a step with whether the step succeeded,
    /// and answers what follows.
    ///
    /// - ST-14: the steps come in the plan's order, each once, and each
    ///   only after the one before it was reported done: a step that
    ///   succeeded is followed by the next step of the plan, for the same
    ///   account, and the last by `Finished`.
    /// - ST-15: a step that failed ends the run. No further step is
    ///   answered, so a sign-out that failed deletes nothing.
    /// - ST-13: a ticket that is not for the current step of the run, or
    ///   for another account, changes nothing and is answered
    ///   `NotRunning`.
    #[expect(
        clippy::needless_pass_by_value,
        reason = "the ticket is taken back, so that a step is reported once"
    )]
    pub fn done(&mut self, ticket: RemovalTicket, ok: bool) -> (r: RemovalNext)
        ensures
            final(self)@ == spec_after_done(
                old(self)@,
                spec_done(old(self)@, ticket.spec_acct(), ticket.spec_step(), ok),
            ),
            match spec_done(old(self)@, ticket.spec_acct(), ticket.spec_step(), ok) {
                DoneModel::Next(run) => r matches RemovalNext::Do(next) && next.spec_acct()
                    == run.acct && next.spec_step() == spec_plan(
                    run.kind,
                    run.keep_settings,
                )[run.at as int],
                DoneModel::Finished => r is Finished,
                DoneModel::Failed(step) => r matches RemovalNext::Failed(failed) && failed == step,
                DoneModel::NotRunning => r is NotRunning,
            },
            // What the run lemmas say of a `Done` is said of this call.
            ({
                let event = RemovalEvent::Done {
                    acct: ticket.spec_acct(),
                    step: ticket.spec_step(),
                    ok,
                };
                &&& final(self)@ == spec_after_event(old(self)@, event)
                &&& match r {
                    RemovalNext::Do(next) => spec_handed(old(self)@, event) == Some(
                        (next.spec_acct(), next.spec_step()),
                    ),
                    _ => spec_handed(old(self)@, event) is None,
                }
            }),
    {
        let (acct, kind, keep_settings, at) = match &self.run {
            Some(run) => (run.acct, run.kind, run.keep_settings, run.at),
            None => {
                return RemovalNext::NotRunning;
            },
        };
        let Some(current) = step_at(kind, keep_settings, at) else {
            return RemovalNext::NotRunning;
        };
        if !acct.same(ticket.acct) || !same_step(current, ticket.step) {
            return RemovalNext::NotRunning;
        }
        if !ok {
            self.run = None;
            return RemovalNext::Failed(current);
        }
        if at >= 7 {
            self.run = None;
            return RemovalNext::Finished;
        }
        if let Some(next) = step_at(kind, keep_settings, at + 1) {
            self.run = Some(Run { acct, kind, keep_settings, at: at + 1 });
            RemovalNext::Do(RemovalTicket { acct, step: next })
        } else {
            self.run = None;
            RemovalNext::Finished
        }
    }
}

/// ST-13. One removal at a time, for one account: while a run is in
/// progress no other begins, whatever it is for; a report for another
/// account is not the run's; and a run that goes on keeps its account, its
/// kind and the user's choice about the settings.
pub proof fn lemma_st13_one_removal_at_a_time(
    run: RunModel,
    facts: RemovalFacts,
    acct: AcctId,
    step: RemovalStep,
    ok: bool,
)
    ensures
        spec_begin_refusal(Some(run), facts) == Some(RemovalRefusal::Busy),
        acct != run.acct ==> spec_done(Some(run), acct, step, ok) is NotRunning,
        spec_done(Some(run), acct, step, ok) matches DoneModel::Next(next) ==> next.acct == run.acct
            && next.kind == run.kind && next.keep_settings == run.keep_settings && acct == run.acct,
        spec_done(None, acct, step, ok) is NotRunning,
{
}

/// ST-14. The plan: the four lists, written out.
pub proof fn lemma_st14_the_plan()
    ensures
        spec_plan(RemovalKind::Remove, false) == seq![
            RemovalStep::SignOut,
            RemovalStep::ClosePanels,
            RemovalStep::StopActor,
            RemovalStep::DeleteSecrets,
            RemovalStep::DeleteData,
            RemovalStep::DeleteCache,
            RemovalStep::DeleteSettings,
            RemovalStep::DeleteEntry,
        ],
        spec_plan(RemovalKind::Remove, true) == seq![
            RemovalStep::SignOut,
            RemovalStep::ClosePanels,
            RemovalStep::StopActor,
            RemovalStep::DeleteSecrets,
            RemovalStep::DeleteData,
            RemovalStep::DeleteCache,
            RemovalStep::DeleteEntry,
        ],
        spec_plan(RemovalKind::ForgetLocally, false) == seq![
            RemovalStep::ClosePanels,
            RemovalStep::StopActor,
            RemovalStep::DeleteSecrets,
            RemovalStep::DeleteData,
            RemovalStep::DeleteCache,
            RemovalStep::DeleteSettings,
            RemovalStep::DeleteEntry,
        ],
        spec_plan(RemovalKind::ForgetLocally, true) == seq![
            RemovalStep::ClosePanels,
            RemovalStep::StopActor,
            RemovalStep::DeleteSecrets,
            RemovalStep::DeleteData,
            RemovalStep::DeleteCache,
            RemovalStep::DeleteEntry,
        ],
{
}

/// ST-13 for a whole run: "from a removal's beginning to its end no step is
/// handed out for any other account". Whatever is asked and reported while
/// it runs, for any account, every ticket is for the account it began for.
pub proof fn lemma_st13_a_whole_run_is_for_one_account(
    events: Seq<RemovalEvent>,
    begun: int,
    to: int,
)
    requires
        spec_one_run(events, begun, to),
    ensures
        events[begun] matches RemovalEvent::Begin { acct, .. } && forall|i: int|
            begun <= i < to ==> (#[trigger] spec_handed_at(events, i) matches Some((other, _))
                ==> other == acct),
{
    lemma_st14_the_plan();
    let (acct, facts) = match events[begun] {
        RemovalEvent::Begin { acct, facts } => (acct, facts),
        _ => arbitrary(),
    };
    assert forall|i: int| begun <= i < to implies (#[trigger] spec_handed_at(
        events,
        i,
    ) matches Some((other, _)) ==> other == acct) by {
        if i == begun {
            lemma_run_after_one_more(events, begun);
        } else {
            assert(spec_one_run(events, begun, i)) by {
                assert forall|k: int| begun < k <= i implies spec_run_after(
                    #[trigger] events.take(k),
                ) is Some by {}
            }
            lemma_where_a_run_stands(events, begun, i);
        }
    }
}

/// ST-14 for a whole run: each step is "handed out once, and only after the
/// one before it was reported done". What has been handed out at any point
/// of a run is a beginning of its plan, step for step; a run that finishes
/// has handed out the whole plan; and every ticket after the first is the
/// answer to the report that the step before it in the plan succeeded.
pub proof fn lemma_st14_a_whole_run_hands_out_the_plan(
    events: Seq<RemovalEvent>,
    begun: int,
    to: int,
)
    requires
        spec_one_run(events, begun, to),
    ensures
        events[begun] matches RemovalEvent::Begin { acct, facts } && {
            let plan = spec_plan(facts.kind, facts.keep_settings);
            let handed = spec_steps_handed(events, begun, to);
            &&& 1 <= handed.len() <= plan.len()
            &&& handed == plan.take(handed.len() as int)
            &&& to < events.len() && events[to] is Done && spec_run_after(
                events.take(to + 1),
            ) is None && (events[to] matches RemovalEvent::Done { ok, .. } && ok) ==> handed == plan
            &&& forall|i: int|
                begun < i < to && #[trigger] spec_handed_at(events, i) is Some ==> exists|j: int|
                    0 < j < plan.len() && spec_handed_at(events, i) == Some(
                        (acct, #[trigger] plan[j]),
                    ) && events[i] == (RemovalEvent::Done { acct, step: plan[j - 1], ok: true })
        },
{
    hide(spec_plan);
    hide(spec_run_after);
    hide(spec_handed_at);
    hide(spec_steps_handed);
    lemma_what_is_handed_out_is_a_beginning_of_the_plan(events, begun, to);
    let (acct, facts) = match events[begun] {
        RemovalEvent::Begin { acct, facts } => (acct, facts),
        _ => arbitrary(),
    };
    let plan = spec_plan(facts.kind, facts.keep_settings);
    assert forall|i: int|
        begun < i < to && #[trigger] spec_handed_at(events, i) is Some implies exists|j: int|
        0 < j < plan.len() && spec_handed_at(events, i) == Some((acct, #[trigger] plan[j]))
            && events[i] == (RemovalEvent::Done { acct, step: plan[j - 1], ok: true }) by {
        lemma_a_later_ticket_answers_the_step_before(events, begun, to, i);
    }
}

/// ST-14's clauses about all that a run has handed out: a beginning of its
/// plan, and the whole plan once it has finished.
proof fn lemma_what_is_handed_out_is_a_beginning_of_the_plan(
    events: Seq<RemovalEvent>,
    begun: int,
    to: int,
)
    requires
        spec_one_run(events, begun, to),
    ensures
        events[begun] matches RemovalEvent::Begin { acct, facts } && {
            let plan = spec_plan(facts.kind, facts.keep_settings);
            let handed = spec_steps_handed(events, begun, to);
            &&& 1 <= handed.len() <= plan.len()
            &&& handed == plan.take(handed.len() as int)
            &&& to < events.len() && events[to] is Done && spec_run_after(
                events.take(to + 1),
            ) is None && (events[to] matches RemovalEvent::Done { ok, .. } && ok) ==> handed == plan
        },
{
    lemma_st14_the_plan();
    lemma_where_a_run_stands(events, begun, to);
    let (acct, facts) = match events[begun] {
        RemovalEvent::Begin { acct, facts } => (acct, facts),
        _ => arbitrary(),
    };
    let plan = spec_plan(facts.kind, facts.keep_settings);
    let handed = spec_steps_handed(events, begun, to);
    if to < events.len() && events[to] is Done && spec_run_after(events.take(to + 1)) is None && (
    events[to] matches RemovalEvent::Done { ok, .. } && ok) {
        lemma_run_after_one_more(events, to);
        assert(handed =~= plan);
    }
}

/// ST-14's clause about one ticket after the first: it is for the step after
/// the one just reported done.
proof fn lemma_a_later_ticket_answers_the_step_before(
    events: Seq<RemovalEvent>,
    begun: int,
    to: int,
    i: int,
)
    requires
        spec_one_run(events, begun, to),
        begun < i < to,
        spec_handed_at(events, i) is Some,
    ensures
        events[begun] matches RemovalEvent::Begin { acct, facts } && {
            let plan = spec_plan(facts.kind, facts.keep_settings);
            exists|j: int|
                0 < j < plan.len() && spec_handed_at(events, i) == Some((acct, #[trigger] plan[j]))
                    && events[i] == (RemovalEvent::Done { acct, step: plan[j - 1], ok: true })
        },
{
    lemma_st14_the_plan();
    let (acct, facts) = match events[begun] {
        RemovalEvent::Begin { acct, facts } => (acct, facts),
        _ => arbitrary(),
    };
    let plan = spec_plan(facts.kind, facts.keep_settings);
    assert(spec_one_run(events, begun, i)) by {
        assert forall|k: int| begun < k <= i implies spec_run_after(
            #[trigger] events.take(k),
        ) is Some by {}
    }
    lemma_where_a_run_stands(events, begun, i);
    let before = spec_run_after(events.take(i))->0;
    let j: int = before.at as int + 1;
    assert(events[i] == (RemovalEvent::Done { acct, step: plan[j - 1], ok: true }));
}

/// ST-15 for a whole run: "the registry entry stays whenever an earlier step
/// failed". The ticket to delete the entry is handed out only once every
/// other step of the plan was reported to have succeeded, in this run and
/// for this account. And a run has no failed step behind it: the report of
/// one, for the step the run stood at, ends it, and then nothing is handed
/// out until a removal begins again.
pub proof fn lemma_st15_the_entry_goes_after_every_other_step(
    events: Seq<RemovalEvent>,
    begun: int,
    to: int,
    at: int,
)
    requires
        spec_one_run(events, begun, to),
        begun <= at < to,
    ensures
        events[begun] matches RemovalEvent::Begin { acct, facts } && {
            let plan = spec_plan(facts.kind, facts.keep_settings);
            &&& spec_handed_at(events, at) == Some((acct, RemovalStep::DeleteEntry)) ==> forall|
                j: int,
            |
                0 <= j < plan.len() - 1 ==> exists|i: int|
                    begun < i <= at && #[trigger] events[i] == (RemovalEvent::Done {
                        acct,
                        step: #[trigger] plan[j],
                        ok: true,
                    })
            &&& to < events.len() && events[to] == (RemovalEvent::Done {
                acct,
                step: spec_steps_handed(events, begun, to).last(),
                ok: false,
            }) ==> {
                &&& spec_run_after(events.take(to + 1)) is None
                &&& forall|later: int|
                    to <= later < events.len() && (forall|i: int|
                        to < i <= later ==> !(#[trigger] events[i] is Begin))
                        ==> #[trigger] spec_handed_at(events, later) is None
            }
        },
{
    lemma_the_entry_goes_last(events, begun, to, at);
    lemma_a_failed_step_ends_the_run(events, begun, to);
}

/// ST-15's clause about the registry entry: its ticket comes when every
/// other step was reported done.
proof fn lemma_the_entry_goes_last(events: Seq<RemovalEvent>, begun: int, to: int, at: int)
    requires
        spec_one_run(events, begun, to),
        begun <= at < to,
    ensures
        events[begun] matches RemovalEvent::Begin { acct, facts } && {
            let plan = spec_plan(facts.kind, facts.keep_settings);
            spec_handed_at(events, at) == Some((acct, RemovalStep::DeleteEntry)) ==> forall|j: int|
                0 <= j < plan.len() - 1 ==> spec_reported_done(
                    events,
                    begun,
                    at + 1,
                    acct,
                    #[trigger] plan[j],
                )
        },
{
    hide(spec_plan);
    hide(spec_run_after);
    hide(spec_handed_at);
    let (acct, facts) = match events[begun] {
        RemovalEvent::Begin { acct, facts } => (acct, facts),
        _ => arbitrary(),
    };
    let plan = spec_plan(facts.kind, facts.keep_settings);
    lemma_st14_the_order(facts.kind, facts.keep_settings);
    if spec_handed_at(events, at) == Some((acct, RemovalStep::DeleteEntry)) {
        assert(spec_one_run(events, begun, at + 1)) by {
            assert forall|i: int| begun < i <= at + 1 implies spec_run_after(
                #[trigger] events.take(i),
            ) is Some by {}
        }
        lemma_where_a_run_stands(events, begun, at + 1);
        let run = spec_run_after(events.take(at + 1))->0;
        let handed = spec_steps_handed(events, begun, at + 1);
        assert(handed == spec_steps_handed(events, begun, at).push(RemovalStep::DeleteEntry));
        assert(handed[run.at as int] == plan.take(handed.len() as int)[run.at as int]);
        assert(plan[run.at as int] == RemovalStep::DeleteEntry);
    }
}

/// ST-15's clause about a failure: it ends the run, and nothing is handed
/// out before the next `Begin`.
proof fn lemma_a_failed_step_ends_the_run(events: Seq<RemovalEvent>, begun: int, to: int)
    requires
        spec_one_run(events, begun, to),
    ensures
        events[begun] matches RemovalEvent::Begin { acct, facts } && {
            to < events.len() && events[to] == (RemovalEvent::Done {
                acct,
                step: spec_steps_handed(events, begun, to).last(),
                ok: false,
            }) ==> {
                &&& spec_run_after(events.take(to + 1)) is None
                &&& forall|later: int|
                    to <= later < events.len() && (forall|i: int|
                        to < i <= later ==> !(#[trigger] events[i] is Begin))
                        ==> #[trigger] spec_handed_at(events, later) is None
            }
        },
{
    lemma_st14_the_plan();
    lemma_where_a_run_stands(events, begun, to);
    let (acct, facts) = match events[begun] {
        RemovalEvent::Begin { acct, facts } => (acct, facts),
        _ => arbitrary(),
    };
    let plan = spec_plan(facts.kind, facts.keep_settings);
    if to < events.len() && events[to] == (RemovalEvent::Done {
        acct,
        step: spec_steps_handed(events, begun, to).last(),
        ok: false,
    }) {
        let run = spec_run_after(events.take(to))->0;
        let handed = spec_steps_handed(events, begun, to);
        assert(handed[run.at as int] == plan.take(handed.len() as int)[run.at as int]);
        lemma_run_after_one_more(events, to);
        assert forall|later: int|
            to <= later < events.len() && (forall|i: int|
                to < i <= later ==> !(
                #[trigger] events[i] is Begin)) implies #[trigger] spec_handed_at(
            events,
            later,
        ) is None by {
            if later > to {
                lemma_nothing_is_handed_out_without_a_begin(events, to + 1, later);
            }
        }
    }
}

/// Whether an event after place `begun` and before place `hi` reports that
/// `step` succeeded for `acct`.
spec fn spec_reported_done(
    events: Seq<RemovalEvent>,
    begun: int,
    hi: int,
    acct: AcctId,
    step: RemovalStep,
) -> bool {
    exists|i: int|
        begun < i < hi && #[trigger] events[i] == (RemovalEvent::Done { acct, step, ok: true })
}

/// The run after one event more is that event's effect on the run before.
proof fn lemma_run_after_one_more(events: Seq<RemovalEvent>, i: int)
    requires
        0 <= i < events.len(),
    ensures
        spec_run_after(events.take(i + 1)) == spec_after_event(
            spec_run_after(events.take(i)),
            events[i],
        ),
{
    assert(events.take(i + 1).drop_last() =~= events.take(i));
}

/// Once no removal runs, none runs and nothing is handed out for as long as
/// none begins.
proof fn lemma_nothing_is_handed_out_without_a_begin(
    events: Seq<RemovalEvent>,
    from: int,
    later: int,
)
    requires
        0 <= from <= later < events.len(),
        spec_run_after(events.take(from)) is None,
        forall|i: int| from <= i <= later ==> !(#[trigger] events[i] is Begin),
    ensures
        spec_run_after(events.take(later + 1)) is None,
        spec_handed_at(events, later) is None,
    decreases later - from,
{
    if later > from {
        lemma_nothing_is_handed_out_without_a_begin(events, from, later - 1);
    }
    lemma_run_after_one_more(events, later);
}

/// The invariant of a run, which the lemmas of ST-13 to ST-15 rest on: it is
/// for the account and the facts it began with; what was handed out is the
/// plan up to the step it stands at; and every step before that one was
/// reported done.
proof fn lemma_where_a_run_stands(events: Seq<RemovalEvent>, begun: int, to: int)
    requires
        spec_one_run(events, begun, to),
    ensures
        events[begun] matches RemovalEvent::Begin { acct, facts } && {
            let plan = spec_plan(facts.kind, facts.keep_settings);
            let handed = spec_steps_handed(events, begun, to);
            &&& spec_run_after(events.take(to)) matches Some(run) && {
                &&& run.acct == acct
                &&& run.kind == facts.kind
                &&& run.keep_settings == facts.keep_settings
                &&& run.at + 1 == handed.len()
                &&& run.at < plan.len()
                &&& forall|j: int|
                    0 <= j < run.at ==> spec_reported_done(
                        events,
                        begun,
                        to,
                        acct,
                        #[trigger] plan[j],
                    )
            }
            &&& handed =~= plan.take(handed.len() as int)
        },
    decreases to - begun,
{
    lemma_st14_the_plan();
    let (acct, facts) = match events[begun] {
        RemovalEvent::Begin { acct, facts } => (acct, facts),
        _ => arbitrary(),
    };
    let plan = spec_plan(facts.kind, facts.keep_settings);
    if to == begun + 1 {
        lemma_run_after_one_more(events, begun);
        assert(spec_steps_handed(events, begun, begun) =~= Seq::<RemovalStep>::empty());
        assert(spec_handed_at(events, begun) == Some((acct, plan[0])));
        assert(spec_steps_handed(events, begun, to) =~= seq![plan[0]]);
    } else {
        assert(spec_one_run(events, begun, to - 1)) by {
            assert forall|i: int| begun < i <= to - 1 implies spec_run_after(
                #[trigger] events.take(i),
            ) is Some by {}
        }
        lemma_where_a_run_stands(events, begun, to - 1);
        lemma_run_after_one_more(events, to - 1);
        let before = spec_run_after(events.take(to - 1))->0;
        let after = spec_run_after(events.take(to));
        let prev = spec_steps_handed(events, begun, to - 1);
        match events[to - 1] {
            RemovalEvent::Begin { .. } => {
                assert(after == Some(before));
                assert(spec_handed_at(events, to - 1) is None);
                assert(spec_steps_handed(events, begun, to) == prev);
                assert forall|j: int| 0 <= j < before.at implies spec_reported_done(
                    events,
                    begun,
                    to,
                    acct,
                    #[trigger] plan[j],
                ) by {
                    assert(spec_reported_done(events, begun, to - 1, acct, plan[j]));
                }
            },
            RemovalEvent::Done { acct: a, step, ok } => {
                let done = spec_done(Some(before), a, step, ok);
                match done {
                    DoneModel::Next(run) => {
                        assert(spec_handed_at(events, to - 1) == Some((acct, plan[run.at as int])));
                        assert(spec_steps_handed(events, begun, to) == prev.push(
                            plan[run.at as int],
                        ));
                        assert(events[to - 1] == (RemovalEvent::Done {
                            acct,
                            step: plan[before.at as int],
                            ok: true,
                        }));
                        assert forall|j: int| 0 <= j < run.at implies spec_reported_done(
                            events,
                            begun,
                            to,
                            acct,
                            #[trigger] plan[j],
                        ) by {
                            if j < before.at {
                                assert(spec_reported_done(events, begun, to - 1, acct, plan[j]));
                            } else {
                                assert(j == before.at);
                            }
                        }
                    },
                    DoneModel::NotRunning => {
                        assert(spec_handed_at(events, to - 1) is None);
                        assert(spec_steps_handed(events, begun, to) == prev);
                    },
                    _ => {},
                }
            },
        }
    }
}

/// ST-14, ST-17. What every plan holds: no step twice; the sign-out
/// exactly for "Remove account", and then first; the settings exactly when
/// the user does not keep them; the panels, the actor, the secrets, the
/// data and the cache in that order, all before the registry entry, which
/// is last; and nothing is deleted before the actor stopped.
pub proof fn lemma_st14_the_order(kind: RemovalKind, keep_settings: bool)
    ensures
        ({
            let plan = spec_plan(kind, keep_settings);
            &&& forall|i: int, j: int|
                0 <= i < j < plan.len() ==> #[trigger] plan[i] != #[trigger] plan[j]
            &&& plan.contains(RemovalStep::SignOut) <==> kind is Remove
            &&& kind is Remove ==> plan[0] == RemovalStep::SignOut
            &&& plan.contains(RemovalStep::DeleteSettings) <==> !keep_settings
            &&& plan.last() == RemovalStep::DeleteEntry
            &&& forall|i: int, j: int|
                0 <= i < plan.len() && 0 <= j < plan.len() && spec_rank(#[trigger] plan[i])
                    < spec_rank(#[trigger] plan[j]) ==> i < j
            &&& plan.contains(RemovalStep::ClosePanels) && plan.contains(RemovalStep::StopActor)
                && plan.contains(RemovalStep::DeleteSecrets) && plan.contains(
                RemovalStep::DeleteData,
            ) && plan.contains(RemovalStep::DeleteCache)
        }),
{
    let plan = spec_plan(kind, keep_settings);
    lemma_st14_the_plan();
    assert forall|i: int, j: int|
        0 <= i < plan.len() && 0 <= j < plan.len() && spec_rank(#[trigger] plan[i]) < spec_rank(
            #[trigger] plan[j],
        ) implies i < j by {
        lemma_rank_at(kind, keep_settings, i);
        lemma_rank_at(kind, keep_settings, j);
    }
    assert forall|i: int, j: int| 0 <= i < j < plan.len() implies #[trigger] plan[i]
        != #[trigger] plan[j] by {
        lemma_rank_at(kind, keep_settings, i);
        lemma_rank_at(kind, keep_settings, j);
    }
}

/// The rank of the step at place `i` of a plan: the place, one more for a
/// plan without the sign-out, and the registry entry's rank once the steps
/// before the settings are passed in a plan that keeps them.
spec fn spec_rank_at(kind: RemovalKind, keep_settings: bool, i: int) -> int {
    let shifted = if kind is Remove {
        i
    } else {
        i + 1
    };
    if keep_settings && shifted >= 6 {
        7
    } else {
        shifted
    }
}

/// The rank of each step of a plan is `spec_rank_at` of its place, which
/// grows with the place.
proof fn lemma_rank_at(kind: RemovalKind, keep_settings: bool, i: int)
    requires
        0 <= i < spec_plan(kind, keep_settings).len(),
    ensures
        spec_rank(spec_plan(kind, keep_settings)[i]) == spec_rank_at(kind, keep_settings, i),
{
    lemma_st14_the_plan();
}

/// ST-14. The place of a step in the one order every plan follows.
pub open spec fn spec_rank(step: RemovalStep) -> nat {
    match step {
        RemovalStep::SignOut => 0,
        RemovalStep::ClosePanels => 1,
        RemovalStep::StopActor => 2,
        RemovalStep::DeleteSecrets => 3,
        RemovalStep::DeleteData => 4,
        RemovalStep::DeleteCache => 5,
        RemovalStep::DeleteSettings => 6,
        RemovalStep::DeleteEntry => 7,
    }
}

/// ST-14, ST-15. One step at a time: the one report that moves a run is
/// the report for its own account and its current step. When the step
/// succeeded the run stands at the next step of the plan, or is finished
/// after the last; when it failed the run has ended, whatever the step.
pub proof fn lemma_st14_one_step_at_a_time(run: RunModel, acct: AcctId, step: RemovalStep, ok: bool)
    requires
        run.at < spec_plan(run.kind, run.keep_settings).len(),
    ensures
        ({
            let plan = spec_plan(run.kind, run.keep_settings);
            let done = spec_done(Some(run), acct, step, ok);
            let mine = acct == run.acct && step == plan[run.at as int];
            &&& !mine <==> done is NotRunning
            &&& mine && !ok <==> done is Failed
            &&& mine && ok && run.at + 1 == plan.len() <==> done is Finished
            &&& mine && ok && run.at + 1 < plan.len() <==> done is Next
            &&& done matches DoneModel::Next(next) ==> next.at == run.at + 1 && next.at < plan.len()
            &&& done is Failed ==> spec_after_done(Some(run), done) is None
            &&& done is NotRunning ==> spec_after_done(Some(run), done) == Some(run)
        }),
{
}

/// ST-15. A sign-out that failed deletes nothing: it is the first step of
/// "Remove account", and its failure ends the run before any other step is
/// answered.
pub proof fn lemma_st15_a_failed_sign_out_deletes_nothing(acct: AcctId, keep_settings: bool)
    ensures
        ({
            let run = RunModel { acct, kind: RemovalKind::Remove, keep_settings, at: 0 };
            let done = spec_done(Some(run), acct, RemovalStep::SignOut, false);
            done == DoneModel::Failed(RemovalStep::SignOut) && spec_after_done(
                Some(run),
                done,
            ) is None
        }),
{
}

/// ST-16. When a removal begins: with none running, exactly when it is
/// "Forget locally", or the user confirmed the loss of keys, or no key may
/// be missing from this device's backup and it was read that it is not the last
/// device, or that recovery is set up.
pub proof fn lemma_st16_keys_are_not_lost_unasked(facts: RemovalFacts)
    ensures
        spec_begin_refusal(None, facts) is None <==> facts.kind is ForgetLocally
            || facts.key_loss_confirmed || !facts.only_here && (facts.last_device == Some(false)
            || facts.recovery_set_up == Some(true)),
        spec_begin_refusal(None, facts) is Some ==> spec_begin_refusal(None, facts) == Some(
            RemovalRefusal::KeyLossUnconfirmed,
        ),
{
}

} // verus!
