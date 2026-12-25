// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Deleting a profile: whether a deletion begins, which steps it takes and
//! in which order, and when the profile's settings may go (D244).
//!
//! Properties PF-19 to PF-22 of component 92 of
//! [verification.md](../../../../docs/verification.md).
//!
//! The shell holds one [`Deletions`] for the process. It asks
//! [`Deletions::begin`] when the user chose "Delete profile", with what is to
//! become of each account of the profile, carries out the step of the
//! [`DeletionTicket`] it is given and no other, and hands the ticket back to
//! [`Deletions::done`] with how the step ended. The answer is the next
//! ticket, or the end of the run. An account is named by its place in the
//! list given to `begin`.
use super::{Profiles, Table};
#[cfg(verus_only)]
use super::{spec_move, spec_phase};
use crate::layout::ProfileRef;
use vstd::prelude::*;

verus! {

/// PF-19. How many accounts of a list have no fate yet.
pub closed spec fn spec_unsettled(accounts: Seq<LeavingAccount>) -> nat
    decreases accounts.len(),
{
    if accounts.len() == 0 {
        0
    } else {
        spec_unsettled(accounts.drop_last()) + (if accounts.last().fate is Unchosen {
            1nat
        } else {
            0
        })
    }
}

/// PF-19. Why a deletion does not begin, the first reason that holds; none
/// when it begins.
pub closed spec fn spec_deletion_refusal(
    running: Option<DeletionRun>,
    t: Table,
    profile: ProfileRef,
    facts: DeletionFacts,
    accounts: Seq<LeavingAccount>,
) -> Option<DeletionRefusal> {
    if running is Some {
        Some(DeletionRefusal::Busy)
    } else if facts.is_default {
        Some(DeletionRefusal::IsDefault)
    } else if facts.extended {
        Some(DeletionRefusal::Extended)
    } else if spec_phase(t, profile) is Stopping {
        Some(DeletionRefusal::Stopping)
    } else if spec_unsettled(accounts) > 0 {
        Some(DeletionRefusal::Unsettled { left: spec_unsettled(accounts) as usize })
    } else if !(spec_phase(t, profile) is Active) && exists|i: int|
        0 <= i < accounts.len() && (#[trigger] accounts[i]).fate is Remove {
        Some(DeletionRefusal::NotConnected)
    } else if exists|i: int|
        0 <= i < accounts.len() && (#[trigger] accounts[i]).fate == AccountFate::Move(profile) {
        Some(DeletionRefusal::MoveToItself)
    } else if exists|i: int|
        0 <= i < accounts.len() && ((#[trigger] accounts[i]).fate matches AccountFate::Move(to)
            && spec_phase(t, to) is Stopping) {
        Some(DeletionRefusal::MoveToStopping)
    } else if !facts.key_loss_confirmed && exists|i: int|
        0 <= i < accounts.len() && (#[trigger] accounts[i]).fate is Remove
            && accounts[i].keys_at_stake {
        Some(DeletionRefusal::KeyLossUnconfirmed)
    } else {
        None
    }
}

/// PF-20. The removals of a deletion, in the order of the accounts. Each
/// carries whether the user confirmed the loss of that account's keys: a
/// deletion begins with keys at stake only once the user did (PF-19).
pub closed spec fn spec_removals(accounts: Seq<LeavingAccount>) -> Seq<DeletionStep>
    decreases accounts.len(),
{
    if accounts.len() == 0 {
        Seq::empty()
    } else {
        let before = spec_removals(accounts.drop_last());
        if accounts.last().fate is Remove {
            before.push(
                DeletionStep::Remove {
                    account: (accounts.len() - 1) as usize,
                    key_loss_confirmed: accounts.last().keys_at_stake,
                },
            )
        } else {
            before
        }
    }
}

/// PF-20. The steps of a deletion, in order: the removals; the profile is
/// disconnected; the accounts that move, if any does; and what is left of
/// the profile is erased.
pub closed spec fn spec_deletion_plan(accounts: Seq<LeavingAccount>) -> Seq<DeletionStep> {
    let moves = if exists|i: int| 0 <= i < accounts.len() && (#[trigger] accounts[i]).fate is Move {
        seq![DeletionStep::MoveAll]
    } else {
        Seq::empty()
    };
    spec_removals(accounts) + seq![DeletionStep::Disconnect] + moves + seq![DeletionStep::Erase]
}

/// PF-20 to PF-22. What the report that `step` ended for `profile` does to
/// the run. A report for another profile, or for another step than the run's
/// current one, is not this run's and changes nothing. A step that failed
/// ends the run, and so does the last. Any other moves the run on by one,
/// except that the erase is not reached while the registry still names an
/// account of the profile: that ends the run too.
pub closed spec fn spec_deletion_done(
    running: Option<DeletionRun>,
    profile: ProfileRef,
    step: DeletionStep,
    end: StepEnd,
) -> DeletionAnswer {
    match running {
        None => DeletionAnswer::NotRunning,
        Some(run) => if run.profile != profile || run.at >= run.plan.len()
            || run.plan[run.at as int] != step {
            DeletionAnswer::NotRunning
        } else {
            match end {
                StepEnd::Failed => DeletionAnswer::Failed(step),
                StepEnd::Done { left } => if run.at + 1 == run.plan.len() {
                    DeletionAnswer::Finished
                } else if run.plan[run.at as int + 1] is Erase && left != 0 {
                    DeletionAnswer::AccountsLeft
                } else {
                    DeletionAnswer::Next(DeletionRun { at: run.at + 1, ..run })
                },
            }
        },
    }
}

/// The run after a report, as [`spec_deletion_done`] answers it.
pub open spec fn spec_after_answer(running: Option<DeletionRun>, answer: DeletionAnswer) -> Option<
    DeletionRun,
> {
    match answer {
        DeletionAnswer::Next(run) => Some(run),
        DeletionAnswer::Finished | DeletionAnswer::Failed(_) | DeletionAnswer::AccountsLeft => None,
        DeletionAnswer::NotRunning => running,
    }
}

/// What can happen to the process's one [`Deletions`]: a call of
/// [`Deletions::begin`] or of [`Deletions::done`], with its arguments.
pub ghost enum DeletionEvent {
    /// The user asks for a deletion.
    Begin {
        /// The table of profiles.
        table: Table,
        /// The profile.
        profile: ProfileRef,
        /// What the shell read and the user confirmed.
        facts: DeletionFacts,
        /// The profile's accounts, each with its fate.
        accounts: Seq<LeavingAccount>,
    },
    /// The shell hands a ticket back.
    Done {
        /// The ticket's profile.
        profile: ProfileRef,
        /// The ticket's step.
        step: DeletionStep,
        /// How the step ended.
        end: StepEnd,
    },
}

/// The run after an event, as the contracts of [`Deletions::begin`] and
/// [`Deletions::done`] have it.
pub closed spec fn spec_after_deletion_event(
    running: Option<DeletionRun>,
    event: DeletionEvent,
) -> Option<DeletionRun> {
    match event {
        DeletionEvent::Begin { table, profile, facts, accounts } => if spec_deletion_refusal(
            running,
            table,
            profile,
            facts,
            accounts,
        ) is None {
            Some(DeletionRun { profile, plan: spec_deletion_plan(accounts), at: 0 })
        } else {
            running
        },
        DeletionEvent::Done { profile, step, end } => spec_after_answer(
            running,
            spec_deletion_done(running, profile, step, end),
        ),
    }
}

/// The ticket an event hands out, if any: the profile and the step the shell
/// may then carry out.
pub closed spec fn spec_handed(running: Option<DeletionRun>, event: DeletionEvent) -> Option<
    (ProfileRef, DeletionStep),
> {
    match event {
        DeletionEvent::Begin { table, profile, facts, accounts } => if spec_deletion_refusal(
            running,
            table,
            profile,
            facts,
            accounts,
        ) is None {
            Some((profile, spec_deletion_plan(accounts)[0]))
        } else {
            None
        },
        DeletionEvent::Done { profile, step, end } => match spec_deletion_done(
            running,
            profile,
            step,
            end,
        ) {
            DeletionAnswer::Next(run) => Some((run.profile, run.plan[run.at as int])),
            _ => None,
        },
    }
}

/// The run after these events, from the start of the process.
pub closed spec fn spec_run_after(events: Seq<DeletionEvent>) -> Option<DeletionRun>
    decreases events.len(),
{
    if events.len() == 0 {
        None
    } else {
        spec_after_deletion_event(spec_run_after(events.drop_last()), events.last())
    }
}

/// The ticket the event at place `at` hands out, if any.
pub closed spec fn spec_handed_at(events: Seq<DeletionEvent>, at: int) -> Option<
    (ProfileRef, DeletionStep),
> {
    spec_handed(spec_run_after(events.take(at)), events[at])
}

/// Whether, after the event at place `from` and up to the one at place `to`,
/// that one with it, it was reported that `step` was done for `profile`, and
/// the report was the run's own: a further step was handed out for it.
pub open spec fn spec_reported_done(
    events: Seq<DeletionEvent>,
    from: int,
    to: int,
    profile: ProfileRef,
    step: DeletionStep,
) -> bool {
    exists|j: int|
        from < j <= to && #[trigger] spec_handed_at(events, j) is Some && (
        events[j] matches DeletionEvent::Done { profile: p, step: s, end } && p == profile && s
            == step && end is Done)
}

/// Whether the event at place `begun` begins the deletion of `profile` with
/// these accounts, and that run is still under way after every event from
/// there up to the one at place `to`, that one with it.
pub open spec fn spec_one_deletion(
    events: Seq<DeletionEvent>,
    begun: int,
    to: int,
    profile: ProfileRef,
    accounts: Seq<LeavingAccount>,
) -> bool {
    &&& 0 <= begun <= to < events.len()
    &&& spec_handed_at(events, begun) is Some
    &&& events[begun] matches DeletionEvent::Begin { profile: p, accounts: a, .. } && p == profile
        && a == accounts
    &&& forall|i: int| begun < i <= to + 1 ==> spec_run_after(#[trigger] events.take(i)) is Some
}

/// Whether `step` stands at `place` in the plan of the deletion of `profile`
/// that the event at place `begun` began and that is under way at `at`, and
/// every step before it in that plan was reported done in between.
pub open spec fn spec_step_due(
    events: Seq<DeletionEvent>,
    begun: int,
    at: int,
    profile: ProfileRef,
    accounts: Seq<LeavingAccount>,
    step: DeletionStep,
    place: int,
) -> bool {
    &&& spec_one_deletion(events, begun, at, profile, accounts)
    &&& 0 <= place < spec_deletion_plan(accounts).len()
    &&& spec_deletion_plan(accounts)[place] == step
    &&& forall|j: int|
        0 <= j < place ==> spec_reported_done(
            events,
            begun,
            at,
            profile,
            #[trigger] spec_deletion_plan(accounts)[j],
        )
}

/// What the user chose for one account of a profile that is to be deleted.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum AccountFate {
    /// Nothing yet.
    Unchosen,
    /// It moves to this profile (D242).
    Move(ProfileRef),
    /// It is signed out and removed from this computer.
    Remove,
}

/// One account of a profile that is to be deleted.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct LeavingAccount {
    /// What the user chose for it.
    pub fate: AccountFate,
    /// Whether signing it out would lose its encryption keys, as ST-16 has
    /// it: true also where that could not be checked. It says nothing of an
    /// account that moves.
    pub keys_at_stake: bool,
}

/// What else decides whether a profile may be deleted.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct DeletionFacts {
    /// Whether it is the profile `default`.
    pub is_default: bool,
    /// Whether another profile's `extends` names it. True also where the
    /// settings of another profile could not be read.
    pub extended: bool,
    /// Whether the user was told which accounts lose their keys and chose to
    /// go on.
    pub key_loss_confirmed: bool,
}

/// Why a deletion did not begin. Nothing changed. Where several reasons
/// hold, the answer is the first of them in this order.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DeletionRefusal {
    /// A deletion is running.
    Busy,
    /// It is the profile `default`.
    IsDefault,
    /// Another profile's settings extend it.
    Extended,
    /// It is still being disconnected.
    Stopping,
    /// Accounts are left without a fate.
    Unsettled {
        /// How many.
        left: usize,
    },
    /// An account is to be signed out, and the profile is not connected.
    NotConnected,
    /// An account is to move to the profile it is in.
    MoveToItself,
    /// An account is to move to a profile that is still being disconnected.
    MoveToStopping,
    /// The keys of an account to be signed out are at stake, and the user
    /// has not confirmed.
    KeyLossUnconfirmed,
}

/// One step of a deletion.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DeletionStep {
    /// Remove one account, by a removal of its own
    /// ([`Removals`](crate::storage::Removals), "Remove account").
    Remove {
        /// The account's place in the list given to [`Deletions::begin`].
        account: usize,
        /// Whether the user confirmed the loss of this account's keys: what
        /// its removal is to be told (ST-16). False for an account that was
        /// not marked, whose removal then fails if its keys are at stake by
        /// now.
        key_loss_confirmed: bool,
    },
    /// Disconnect the profile and wait until it has stopped. Done at once
    /// when it is inactive.
    Disconnect,
    /// Write every account that moves to its new profile, in one write of
    /// the registry.
    MoveAll,
    /// Delete the profile's saved layout and its settings.
    Erase,
}

/// How a step ended.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum StepEnd {
    /// It failed.
    Failed,
    /// It succeeded.
    Done {
        /// How many accounts the registry names for the profile, read after
        /// the step.
        left: usize,
    },
}

/// A deletion that runs, as the specification reads it.
#[verifier::ext_equal]
pub ghost struct DeletionRun {
    /// The profile being deleted.
    pub profile: ProfileRef,
    /// Its steps, in order.
    pub plan: Seq<DeletionStep>,
    /// The place of the current step in the plan.
    pub at: nat,
}

/// The answer to a report, as the specification reads it.
pub ghost enum DeletionAnswer {
    /// The run goes on, with this step next.
    Next(DeletionRun),
    /// The run's last step is done.
    Finished,
    /// The step failed, and the run ended there.
    Failed(DeletionStep),
    /// Only the erase was left, and the profile still has accounts. The run
    /// ended there.
    AccountsLeft,
    /// The report was not for the run's current step.
    NotRunning,
}

/// The permission to carry out one step of the deletion of one profile. Only
/// [`Deletions::begin`] and [`Deletions::done`] make one, it cannot be
/// copied, and [`Deletions::done`] takes it back.
pub struct DeletionTicket {
    profile: ProfileRef,
    step: DeletionStep,
}

impl DeletionTicket {
    /// The profile being deleted, as a spec value.
    pub closed spec fn spec_profile(&self) -> ProfileRef {
        self.profile
    }

    /// The step, as a spec value.
    pub closed spec fn spec_step(&self) -> DeletionStep {
        self.step
    }

    /// The profile being deleted.
    pub fn profile(&self) -> (r: ProfileRef)
        ensures
            r == self.spec_profile(),
    {
        self.profile
    }

    /// The step to carry out.
    pub fn step(&self) -> (r: DeletionStep)
        ensures
            r == self.spec_step(),
    {
        self.step
    }
}

/// What follows a report.
pub enum DeletionNext {
    /// The next step of the run.
    Do(DeletionTicket),
    /// The run is finished: the profile is deleted.
    Finished,
    /// The step failed. The run ended, and no further step is taken: what was
    /// removed or moved stays so, and the profile keeps its settings.
    Failed(DeletionStep),
    /// Every step before the erase is done, and the registry still names an
    /// account of the profile. The run ended, and nothing is erased.
    AccountsLeft,
    /// The ticket was not for the current step of a run. Nothing changed.
    NotRunning,
}

/// The run a [`Deletions`] holds.
struct Run {
    profile: ProfileRef,
    plan: Vec<DeletionStep>,
    at: usize,
}

/// The deletions of the process: at most one runs (PF-22). Its fields are
/// private: it starts from [`Deletions::idle`] and changes only by
/// [`Deletions::begin`] and [`Deletions::done`].
pub struct Deletions {
    run: Option<Run>,
}

impl View for Deletions {
    type V = Option<DeletionRun>;

    closed spec fn view(&self) -> Option<DeletionRun> {
        match self.run {
            Some(run) => Some(
                DeletionRun { profile: run.profile, plan: run.plan@, at: run.at as nat },
            ),
            None => None,
        }
    }
}

impl Deletions {
    /// A run's place is inside its plan.
    #[verifier::type_invariant]
    spec fn inv(self) -> bool {
        self.run matches Some(run) ==> run.at < run.plan@.len()
    }

    /// No deletion runs.
    pub fn idle() -> (r: Deletions)
        ensures
            r@ is None,
    {
        Deletions { run: None }
    }

    /// PF-22. The profile whose deletion runs, if one does. While one does, no
    /// profile is shown for the first time, disconnected or renamed, and no
    /// account is added, removed or moved, but by the run's own steps.
    pub fn running(&self) -> (r: Option<ProfileRef>)
        ensures
            r is Some <==> self@ is Some,
            r matches Some(p) ==> self@ matches Some(run) && run.profile == p,
    {
        if let Some(run) = &self.run {
            let _ = (run.profile, run.plan.len(), run.at);
        }
        None
    }

    /// Begins the deletion of `profile`, and answers the ticket for its first
    /// step. `accounts` are all the accounts the registry names for the
    /// profile, each with its fate.
    ///
    /// - PF-19: it begins only when nothing can still refuse it: it is not
    ///   `default`, no other profile extends it, neither it nor a profile
    ///   an account moves to is still being disconnected, every account has
    ///   a fate, no account moves to where it is, an account is signed out
    ///   only while the profile is connected, and only with the user's word
    ///   where that loses its keys.
    /// - PF-20: the first step is the removal of the first account to be
    ///   removed, and with none to disconnect the profile.
    /// - PF-22: one deletion runs at a time.
    ///
    /// # Errors
    ///
    /// The first reason that holds, in the order of [`DeletionRefusal`].
    /// Nothing changed.
    pub fn begin(
        &mut self,
        table: &Profiles,
        profile: ProfileRef,
        facts: DeletionFacts,
        accounts: &[LeavingAccount],
    ) -> (r: Result<DeletionTicket, DeletionRefusal>)
        ensures
            match r {
                Ok(ticket) => {
                    &&& spec_deletion_refusal(old(self)@, table@, profile, facts, accounts@) is None
                    &&& final(self)@ == Some(
                        DeletionRun { profile, plan: spec_deletion_plan(accounts@), at: 0 },
                    )
                    &&& ticket.spec_profile() == profile
                    &&& ticket.spec_step() == spec_deletion_plan(accounts@)[0]
                },
                Err(why) => {
                    &&& spec_deletion_refusal(old(self)@, table@, profile, facts, accounts@)
                        == Some(why)
                    &&& final(self)@ == old(self)@
                },
            },
            // It begins exactly when all of this holds.
            r is Ok <==> {
                &&& old(self)@ is None
                &&& !facts.is_default
                &&& !facts.extended
                &&& !table@.stopping.contains(profile)
                &&& forall|i: int|
                    0 <= i < accounts@.len() ==> match (#[trigger] accounts@[i]).fate {
                        AccountFate::Unchosen => false,
                        AccountFate::Move(to) => to != profile && !table@.stopping.contains(to),
                        AccountFate::Remove => table@.active.contains(profile) && (
                        accounts@[i].keys_at_stake ==> facts.key_loss_confirmed),
                    }
            },
            // Each refusal's own reason holds.
            r matches Err(why) ==> match why {
                DeletionRefusal::Busy => old(self)@ is Some,
                DeletionRefusal::IsDefault => facts.is_default,
                DeletionRefusal::Extended => facts.extended,
                DeletionRefusal::Stopping => table@.stopping.contains(profile),
                DeletionRefusal::Unsettled { left } => 0 < left <= accounts@.len(),
                DeletionRefusal::NotConnected => !table@.active.contains(profile),
                DeletionRefusal::MoveToItself => exists|i: int|
                    0 <= i < accounts@.len() && (#[trigger] accounts@[i]).fate == AccountFate::Move(
                        profile,
                    ),
                DeletionRefusal::MoveToStopping => exists|i: int|
                    0 <= i < accounts@.len() && ((
                    #[trigger] accounts@[i]).fate matches AccountFate::Move(to)
                        && table@.stopping.contains(to)),
                DeletionRefusal::KeyLossUnconfirmed => !facts.key_loss_confirmed,
            },
            // The first step is the first removal, else the disconnect.
            r matches Ok(ticket) ==> match ticket.spec_step() {
                DeletionStep::Remove { account, key_loss_confirmed } => {
                    &&& account < accounts@.len()
                    &&& accounts@[account as int].fate is Remove
                    &&& key_loss_confirmed == accounts@[account as int].keys_at_stake
                    &&& forall|i: int|
                        0 <= i < account ==> !((#[trigger] accounts@[i]).fate is Remove)
                },
                DeletionStep::Disconnect => forall|i: int|
                    0 <= i < accounts@.len() ==> !((#[trigger] accounts@[i]).fate is Remove),
                DeletionStep::MoveAll | DeletionStep::Erase => false,
            },
            // What the run lemmas say of a `Begin` is said of this call.
            ({
                let event = DeletionEvent::Begin {
                    table: table@,
                    profile,
                    facts,
                    accounts: accounts@,
                };
                &&& final(self)@ == spec_after_deletion_event(old(self)@, event)
                &&& match r {
                    Ok(ticket) => spec_handed(old(self)@, event) == Some(
                        (ticket.spec_profile(), ticket.spec_step()),
                    ),
                    Err(_) => spec_handed(old(self)@, event) is None,
                }
            }),
    {
        let _ = &self.run;
        let _ = (table, profile, facts, accounts);
        Err(DeletionRefusal::Busy)
    }

    /// Takes back the ticket of a step with how the step ended, and answers
    /// what follows.
    ///
    /// - PF-20: the steps come in the plan's order, each once, and each only
    ///   after the one before it was reported done.
    /// - PF-21: a step that failed ends the run, and nothing further is
    ///   answered. The erase is answered only to a report that says that the
    ///   registry names no account of the profile any more; with one left the
    ///   run ends instead.
    /// - PF-22: a ticket that is not for the current step of the run changes
    ///   nothing.
    #[expect(
        clippy::needless_pass_by_value,
        reason = "the ticket is taken back, so that a step is reported once"
    )]
    pub fn done(&mut self, ticket: DeletionTicket, end: StepEnd) -> (r: DeletionNext)
        ensures
            final(self)@ == spec_after_answer(
                old(self)@,
                spec_deletion_done(old(self)@, ticket.spec_profile(), ticket.spec_step(), end),
            ),
            match spec_deletion_done(old(self)@, ticket.spec_profile(), ticket.spec_step(), end) {
                DeletionAnswer::Next(run) => r matches DeletionNext::Do(next) && next.spec_profile()
                    == run.profile && next.spec_step() == run.plan[run.at as int],
                DeletionAnswer::Finished => r is Finished,
                DeletionAnswer::Failed(step) => r matches DeletionNext::Failed(failed) && failed
                    == step,
                DeletionAnswer::AccountsLeft => r is AccountsLeft,
                DeletionAnswer::NotRunning => r is NotRunning,
            },
            // The erase only when no account is left, and never after a
            // failure.
            r matches DeletionNext::Do(next) ==> {
                &&& end is Done
                &&& next.spec_profile() == ticket.spec_profile()
                &&& next.spec_step() is Erase ==> end == (StepEnd::Done { left: 0 })
            },
            r is AccountsLeft ==> end is Done && end != (StepEnd::Done { left: 0 }),
            r is Finished ==> end is Done,
            // A failure is told as the step that failed, and ends the run.
            r matches DeletionNext::Failed(step) ==> end is Failed && step == ticket.spec_step(),
            end is Failed ==> r is Failed || r is NotRunning,
            // Something runs afterwards exactly when a step is to be done, or
            // when the ticket was not the run's.
            r is Do ==> final(self)@ is Some,
            r is Finished || r is Failed || r is AccountsLeft ==> final(self)@ is None,
            r is NotRunning ==> final(self)@ == old(self)@,
            // What the run lemmas say of a `Done` is said of this call.
            ({
                let event = DeletionEvent::Done {
                    profile: ticket.spec_profile(),
                    step: ticket.spec_step(),
                    end,
                };
                &&& final(self)@ == spec_after_deletion_event(old(self)@, event)
                &&& match r {
                    DeletionNext::Do(next) => spec_handed(old(self)@, event) == Some(
                        (next.spec_profile(), next.spec_step()),
                    ),
                    _ => spec_handed(old(self)@, event) is None,
                }
            }),
    {
        let _ = &self.run;
        let _ = (ticket.profile, ticket.step, end);
        DeletionNext::NotRunning
    }
}

/// PF-19. Which reason is told, where several hold: the profile `p` is still
/// being disconnected in the first table, active in the second and inactive
/// in the third, `a` is another active profile and `s` one that is still
/// being disconnected. Each case mends what the one before was refused for.
pub proof fn lemma_pf19_refusals_in_values(
    run: DeletionRun,
    p: ProfileRef,
    a: ProfileRef,
    s: ProfileRef,
)
    requires
        p != a,
        p != s,
        a != s,
    ensures
        ({
            let none = Set::<ProfileRef>::empty();
            let stops = Table { active: seq![a], stopping: none.insert(s).insert(p) };
            let runs = Table { active: seq![p, a], stopping: none.insert(s) };
            let rests = Table { active: seq![a], stopping: none.insert(s) };
            let facts = |is_default: bool, extended: bool, key_loss_confirmed: bool|
                DeletionFacts { is_default, extended, key_loss_confirmed };
            let with = |fate: AccountFate, keys_at_stake: bool|
                LeavingAccount { fate, keys_at_stake };
            let open = with(AccountFate::Unchosen, true);
            let gone = with(AccountFate::Remove, false);
            let lost = with(AccountFate::Remove, true);
            let here = with(AccountFate::Move(p), true);
            let late = with(AccountFate::Move(s), true);
            let away = with(AccountFate::Move(a), true);
            let all = seq![open, lost, here, late, open];
            // Everything is wrong at once.
            &&& spec_deletion_refusal(Some(run), stops, p, facts(true, true, false), all) == Some(
                DeletionRefusal::Busy,
            )
            &&& spec_deletion_refusal(None, stops, p, facts(true, true, false), all) == Some(
                DeletionRefusal::IsDefault,
            )
            &&& spec_deletion_refusal(None, stops, p, facts(false, true, false), all) == Some(
                DeletionRefusal::Extended,
            )
            &&& spec_deletion_refusal(None, stops, p, facts(false, false, false), all) == Some(
                DeletionRefusal::Stopping,
            )
            &&& spec_deletion_refusal(None, rests, p, facts(false, false, false), all) == Some(
                DeletionRefusal::Unsettled { left: 2 },
            )
            &&& spec_deletion_refusal(
                None,
                rests,
                p,
                facts(false, false, false),
                seq![here, late, lost],
            ) == Some(DeletionRefusal::NotConnected)
            &&& spec_deletion_refusal(
                None,
                runs,
                p,
                facts(false, false, false),
                seq![lost, late, here],
            ) == Some(DeletionRefusal::MoveToItself)
            &&& spec_deletion_refusal(
                None,
                runs,
                p,
                facts(false, false, false),
                seq![lost, late, away],
            ) == Some(DeletionRefusal::MoveToStopping)
            &&& spec_deletion_refusal(None, runs, p, facts(false, false, false), seq![away, lost])
                == Some(
                DeletionRefusal::KeyLossUnconfirmed,
            )
            // And nothing is wrong any more.
            &&& spec_deletion_refusal(
                None,
                runs,
                p,
                facts(false, false, true),
                seq![away, lost],
            ) is None
            &&& spec_deletion_refusal(
                None,
                runs,
                p,
                facts(false, false, false),
                seq![away, gone],
            ) is None
            // A profile that is not connected: with moves alone, though the
            // keys of what moves are marked, and without accounts.
            &&& spec_deletion_refusal(
                None,
                rests,
                p,
                facts(false, false, false),
                seq![away, away],
            ) is None
            &&& spec_deletion_refusal(
                None,
                rests,
                p,
                facts(false, false, false),
                seq![],
            ) is None
            // No account that is to be signed out can be when the profile is
            // not connected, whatever was confirmed.
            &&& spec_deletion_refusal(None, rests, p, facts(false, false, true), seq![gone])
                == Some(DeletionRefusal::NotConnected)
        }),
{
}

/// PF-19. Every move of a deletion that begins is one that
/// [`Profiles::move_account`] allows (PF-12).
pub proof fn lemma_pf19_a_deletion_only_makes_moves_that_are_allowed(
    t: Table,
    p: ProfileRef,
    facts: DeletionFacts,
    accounts: Seq<LeavingAccount>,
    i: int,
    to: ProfileRef,
)
    requires
        spec_deletion_refusal(None, t, p, facts, accounts) is None,
        0 <= i < accounts.len(),
        accounts[i].fate == AccountFate::Move(to),
    ensures
        spec_move(t, p, to) is Go,
{
}

/// PF-20. The steps for some lists of accounts, written out.
pub proof fn lemma_pf20_plans_in_values(a: ProfileRef, b: ProfileRef)
    ensures
        ({
            let to_a = LeavingAccount { fate: AccountFate::Move(a), keys_at_stake: true };
            let to_b = LeavingAccount { fate: AccountFate::Move(b), keys_at_stake: false };
            let lost = LeavingAccount { fate: AccountFate::Remove, keys_at_stake: true };
            let gone = LeavingAccount { fate: AccountFate::Remove, keys_at_stake: false };
            // Two removals between two moves.
            &&& spec_deletion_plan(seq![to_a, lost, to_b, gone]) == seq![
                DeletionStep::Remove { account: 1, key_loss_confirmed: true },
                DeletionStep::Remove { account: 3, key_loss_confirmed: false },
                DeletionStep::Disconnect,
                DeletionStep::MoveAll,
                DeletionStep::Erase,
            ]
            // Removals alone, moves alone, and no account.
            &&& spec_deletion_plan(seq![gone, lost]) == seq![
                DeletionStep::Remove { account: 0, key_loss_confirmed: false },
                DeletionStep::Remove { account: 1, key_loss_confirmed: true },
                DeletionStep::Disconnect,
                DeletionStep::Erase,
            ]
            &&& spec_deletion_plan(seq![to_b, to_a]) == seq![
                DeletionStep::Disconnect,
                DeletionStep::MoveAll,
                DeletionStep::Erase,
            ]
            &&& spec_deletion_plan(seq![]) == seq![DeletionStep::Disconnect, DeletionStep::Erase]
        }),
{
}

/// PF-20 for a whole run: whatever is asked and reported meanwhile, a step is
/// handed out only by the run of its own profile, and only after every step
/// that stands before it in the plan of that run was reported done.
pub proof fn lemma_pf20_a_step_comes_after_those_before_it(events: Seq<DeletionEvent>, at: int)
    requires
        0 <= at < events.len(),
        spec_handed_at(events, at) is Some,
    ensures
        spec_handed_at(events, at) matches Some((profile, step)) && exists|
            begun: int,
            accounts: Seq<LeavingAccount>,
            place: int,
        | #[trigger]
            spec_step_due(events, begun, at, profile, accounts, step, place),
{
}

/// PF-21 for a whole run, without the plan: when the erase of a profile is
/// handed out, there was one run for it, begun with a fate for every account;
/// each account to be removed was reported removed in that run, those that
/// move were reported moved if there is one, the profile was reported
/// disconnected, and the report the erase answers says that the registry
/// names no account of the profile.
pub proof fn lemma_pf21_nothing_is_erased_before_every_account_has_left(
    events: Seq<DeletionEvent>,
    at: int,
    profile: ProfileRef,
)
    requires
        0 <= at < events.len(),
        spec_handed_at(events, at) == Some((profile, DeletionStep::Erase)),
        forall|i: int|
            0 <= i < events.len() ==> (#[trigger] events[i] matches DeletionEvent::Begin {
                accounts,
                ..
            } ==> accounts.len() <= usize::MAX),
    ensures
        events[at] matches DeletionEvent::Done { profile: p, end, .. } && p == profile && end == (
        StepEnd::Done { left: 0 }),
        exists|begun: int, accounts: Seq<LeavingAccount>|
            {
                &&& #[trigger] spec_one_deletion(events, begun, at, profile, accounts)
                &&& spec_reported_done(events, begun, at, profile, DeletionStep::Disconnect)
                &&& forall|i: int|
                    0 <= i < accounts.len() ==> match (#[trigger] accounts[i]).fate {
                        AccountFate::Unchosen => false,
                        AccountFate::Move(_) => spec_reported_done(
                            events,
                            begun,
                            at,
                            profile,
                            DeletionStep::MoveAll,
                        ),
                        AccountFate::Remove => spec_reported_done(
                            events,
                            begun,
                            at,
                            profile,
                            DeletionStep::Remove {
                                account: i as usize,
                                key_loss_confirmed: accounts[i].keys_at_stake,
                            },
                        ),
                    }
            },
{
}

/// PF-21. The end of a run in values: two accounts that are removed and
/// moved, step by step, with what each report answers.
pub proof fn lemma_pf21_a_run_in_values(p: ProfileRef, a: ProfileRef)
    ensures
        ({
            let plan = spec_deletion_plan(
                seq![
                    LeavingAccount { fate: AccountFate::Remove, keys_at_stake: false },
                    LeavingAccount { fate: AccountFate::Move(a), keys_at_stake: false },
                ],
            );
            let run = |at: nat| DeletionRun { profile: p, plan, at };
            let after = |at: nat, step: DeletionStep, end: StepEnd|
                spec_deletion_done(Some(run(at)), p, step, end);
            let first = DeletionStep::Remove { account: 0, key_loss_confirmed: false };
            let left = |left: usize| StepEnd::Done { left };
            // An account that is left ends nothing before the last step.
            &&& after(0, first, left(1)) == DeletionAnswer::Next(run(1))
            &&& after(1, DeletionStep::Disconnect, left(1)) == DeletionAnswer::Next(run(2))
            &&& after(2, DeletionStep::MoveAll, left(0)) == DeletionAnswer::Next(run(3))
            &&& after(
                3,
                DeletionStep::Erase,
                left(0),
            ) is Finished
            // One that came in meanwhile keeps the profile.
            &&& after(2, DeletionStep::MoveAll, left(1)) is AccountsLeft
            &&& after(0, first, StepEnd::Failed) == DeletionAnswer::Failed(first)
            &&& after(1, DeletionStep::Disconnect, StepEnd::Failed) == DeletionAnswer::Failed(
                DeletionStep::Disconnect,
            )
            &&& after(2, DeletionStep::MoveAll, StepEnd::Failed) == DeletionAnswer::Failed(
                DeletionStep::MoveAll,
            )
            &&& after(3, DeletionStep::Erase, StepEnd::Failed) == DeletionAnswer::Failed(
                DeletionStep::Erase,
            )
        }),
{
}

/// PF-22. One deletion at a time: while one runs no other begins, for its own
/// profile or for another; a report for another profile, or for a step that
/// is not the current one, changes nothing; a run that goes on keeps its
/// profile and its plan; and where none runs no report does anything.
pub proof fn lemma_pf22_one_deletion_at_a_time(
    run: DeletionRun,
    t: Table,
    p: ProfileRef,
    facts: DeletionFacts,
    accounts: Seq<LeavingAccount>,
    step: DeletionStep,
    end: StepEnd,
)
    requires
        run.at < run.plan.len(),
    ensures
        spec_deletion_refusal(Some(run), t, p, facts, accounts) == Some(DeletionRefusal::Busy),
        spec_deletion_done(Some(run), p, step, end) is NotRunning <==> p != run.profile || step
            != run.plan[run.at as int],
        spec_deletion_done(Some(run), p, step, end) matches DeletionAnswer::Next(next)
            ==> next.profile == run.profile && next.plan == run.plan && next.at == run.at + 1,
        spec_deletion_done(None, p, step, end) is NotRunning,
{
}

} // verus!
