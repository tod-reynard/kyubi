// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Work on a whole profile: a rename, a deletion, or the move of one account
//! to another profile. Whether it begins, which steps it takes and in which
//! order, and how it ended (D242, D243, D244).
//!
//! Properties PF-18 to PF-24 of component 92 of
//! [verification.md](../../../../docs/verification.md).
//!
//! The shell holds one [`Work`] for the process. It asks one of the three
//! `begin` functions, carries out the step of the [`WorkTicket`] it is given
//! and no other, and hands the ticket back to [`Work::done`] with how the
//! step ended. The answer is the next ticket or the end of the run. While a
//! run is under way nothing else begins, and [`Work::may_start_or_stop`]
//! tells the shell that the user may start or stop no profile.
use super::{Phase, Profiles, Table};
#[cfg(verus_only)]
use super::{spec_move, spec_phase, spec_shown};
use crate::layout::ProfileRef;
use vstd::prelude::*;

verus! {

/// PF-18, PF-21. Whether a step writes or erases something of the whole
/// profile, so that nothing of the profile may run meanwhile, or connects it
/// again. The move of one account is not one: that account alone has to have
/// ended, which is part of the step.
pub open spec fn spec_needs_rest(step: WorkStep) -> bool {
    match step {
        WorkStep::Remove { .. } | WorkStep::Disconnect | WorkStep::MoveAccount => false,
        _ => true,
    }
}

/// PF-18. Why a rename does not begin, the first reason that holds; none when
/// it begins, or when only the label is written.
pub closed spec fn spec_rename_refusal(
    running: bool,
    t: Table,
    profile: ProfileRef,
    facts: RenameFacts,
) -> Option<WorkRefusal> {
    if running {
        Some(WorkRefusal::Busy)
    } else if !facts.name_changes {
        None
    } else if spec_phase(t, profile) is Stopping {
        Some(WorkRefusal::Stopping)
    } else if facts.accounts_busy {
        Some(WorkRefusal::AccountsBusy)
    } else {
        None
    }
}

/// PF-18. A rename that begins: an active profile is disconnected first, and
/// an inactive one is copied at once.
pub closed spec fn spec_rename_begun(t: Table, profile: ProfileRef) -> RenameRun {
    let active = spec_phase(t, profile) is Active;
    RenameRun {
        was: if active {
            Some(spec_shown(t) == Some(profile))
        } else {
            None
        },
        step: if active {
            WorkStep::Disconnect
        } else {
            WorkStep::Copy
        },
        so_far: WorkEnd::NotRenamed {
            why: WorkHalt::NotInactive,
            copy_left: false,
            not_reconnected: false,
        },
    }
}

/// PF-18. The last step of a rename: to connect the profile again, if it was
/// connected.
pub closed spec fn spec_reconnect(was: Option<bool>, renamed: bool) -> Option<WorkStep> {
    match was {
        Some(shown) => Some(WorkStep::Reconnect { shown, renamed }),
        None => None,
    }
}

/// PF-18. The step of a rename after `step`, which was done or failed; none
/// when the rename is over.
pub closed spec fn spec_rename_next(was: Option<bool>, step: WorkStep, ok: bool) -> Option<
    WorkStep,
> {
    match step {
        WorkStep::Disconnect => if ok {
            Some(WorkStep::Copy)
        } else {
            None
        },
        WorkStep::Copy => if ok {
            Some(WorkStep::WriteRegistry)
        } else {
            Some(WorkStep::TakeCopyAway)
        },
        WorkStep::WriteRegistry => if ok {
            Some(WorkStep::References)
        } else {
            Some(WorkStep::TakeCopyAway)
        },
        WorkStep::References => Some(WorkStep::DropOld),
        WorkStep::DropOld => spec_reconnect(was, true),
        WorkStep::TakeCopyAway => spec_reconnect(was, false),
        _ => None,
    }
}

/// PF-23. How a rename ends if it ends now that `step` was done or failed,
/// given how it would have ended before. What was begun and not reported done
/// counts as left behind.
pub closed spec fn spec_rename_so_far(before: WorkEnd, step: WorkStep, ok: bool) -> WorkEnd {
    match before {
        WorkEnd::NotRenamed { why, copy_left, not_reconnected } => {
            let because = if ok {
                why
            } else {
                WorkHalt::Failed(step)
            };
            match step {
                WorkStep::Disconnect => WorkEnd::NotRenamed {
                    why: because,
                    copy_left,
                    not_reconnected: ok,
                },
                WorkStep::Copy => WorkEnd::NotRenamed {
                    why: because,
                    copy_left: true,
                    not_reconnected,
                },
                WorkStep::WriteRegistry => if ok {
                    WorkEnd::Renamed { references_left: true, old_left: true, not_reconnected }
                } else {
                    WorkEnd::NotRenamed { why: because, copy_left, not_reconnected }
                },
                WorkStep::TakeCopyAway => WorkEnd::NotRenamed {
                    why,
                    copy_left: !ok,
                    not_reconnected,
                },
                WorkStep::Reconnect { .. } => WorkEnd::NotRenamed {
                    why,
                    copy_left,
                    not_reconnected: !ok,
                },
                _ => before,
            }
        },
        WorkEnd::Renamed { references_left, old_left, not_reconnected } => match step {
            WorkStep::References => WorkEnd::Renamed {
                references_left: !ok,
                old_left,
                not_reconnected,
            },
            WorkStep::DropOld => WorkEnd::Renamed {
                references_left,
                old_left: !ok,
                not_reconnected,
            },
            WorkStep::Reconnect { .. } => WorkEnd::Renamed {
                references_left,
                old_left,
                not_reconnected: !ok,
            },
            _ => before,
        },
        _ => before,
    }
}

/// PF-18, PF-23. What a report does to a rename: the run with its next step,
/// or how it ended. It ends when no step is left, and when the next one would
/// find the profile not at rest (`rests` false).
pub closed spec fn spec_rename_done(rests: bool, run: RenameRun, ok: bool) -> Result<
    RenameRun,
    WorkEnd,
> {
    let so_far = spec_rename_so_far(run.so_far, run.step, ok);
    match spec_rename_next(run.was, run.step, ok) {
        Some(step) => if rests {
            Ok(RenameRun { was: run.was, step, so_far })
        } else {
            Err(so_far)
        },
        None => Err(so_far),
    }
}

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

/// PF-19. Whether an account of the list moves to a profile that is still
/// being disconnected.
pub closed spec fn spec_moves_to_stopping(t: Table, accounts: Seq<LeavingAccount>) -> bool {
    exists|i: int|
        0 <= i < accounts.len() && ((#[trigger] accounts[i]).fate matches AccountFate::Move(to)
            && spec_phase(t, to) is Stopping)
}

/// PF-19. Why a deletion does not begin, the first reason that holds; none
/// when it begins.
pub closed spec fn spec_deletion_refusal(
    running: bool,
    t: Table,
    profile: ProfileRef,
    facts: DeletionFacts,
    accounts: Seq<LeavingAccount>,
) -> Option<WorkRefusal> {
    if running {
        Some(WorkRefusal::Busy)
    } else if facts.is_default {
        Some(WorkRefusal::IsDefault)
    } else if facts.extended {
        Some(WorkRefusal::Extended)
    } else if spec_phase(t, profile) is Stopping {
        Some(WorkRefusal::Stopping)
    } else if facts.accounts_busy {
        Some(WorkRefusal::AccountsBusy)
    } else if spec_unsettled(accounts) > 0 {
        Some(WorkRefusal::Unsettled { left: spec_unsettled(accounts) as usize })
    } else if !(spec_phase(t, profile) is Active) && exists|i: int|
        0 <= i < accounts.len() && (#[trigger] accounts[i]).fate is Remove {
        Some(WorkRefusal::NotConnected)
    } else if exists|i: int|
        0 <= i < accounts.len() && (#[trigger] accounts[i]).fate == AccountFate::Move(profile) {
        Some(WorkRefusal::MoveToItself)
    } else if spec_moves_to_stopping(t, accounts) {
        Some(WorkRefusal::MoveToStopping)
    } else if exists|i: int|
        0 <= i < accounts.len() && (#[trigger] accounts[i]).fate is Remove
            && accounts[i].keys_at_stake && !accounts[i].loss_confirmed {
        Some(WorkRefusal::KeyLossUnconfirmed)
    } else {
        None
    }
}

/// PF-20. The removals of a deletion, in the order of the accounts, each with
/// the user's word on that account.
pub closed spec fn spec_removals(accounts: Seq<LeavingAccount>) -> Seq<WorkStep>
    decreases accounts.len(),
{
    if accounts.len() == 0 {
        Seq::empty()
    } else {
        let before = spec_removals(accounts.drop_last());
        if accounts.last().fate is Remove {
            before.push(
                WorkStep::Remove {
                    account: (accounts.len() - 1) as usize,
                    loss_confirmed: accounts.last().loss_confirmed,
                },
            )
        } else {
            before
        }
    }
}

/// PF-20. The steps of a deletion, in order: the removals; the profile is
/// disconnected; the accounts that move, if any does; and what is left of the
/// profile is erased, its settings last.
pub closed spec fn spec_deletion_plan(accounts: Seq<LeavingAccount>) -> Seq<WorkStep> {
    let moves = if exists|i: int| 0 <= i < accounts.len() && (#[trigger] accounts[i]).fate is Move {
        seq![WorkStep::MoveAll]
    } else {
        Seq::empty()
    };
    spec_removals(accounts) + seq![WorkStep::Disconnect] + moves + seq![
        WorkStep::EraseLayout,
        WorkStep::ClearStart,
        WorkStep::EraseSettings,
    ]
}

/// PF-21. Why the step `next` of a deletion may not be taken now, if it may
/// not: the profile is not at rest; a profile that accounts are to move to is
/// still being disconnected; or something is to be erased and the registry,
/// as last reported, still names accounts of the profile.
pub closed spec fn spec_deletion_halt(
    t: Table,
    profile: ProfileRef,
    accounts: Seq<LeavingAccount>,
    next: WorkStep,
    left: usize,
) -> Option<WorkHalt> {
    if !spec_needs_rest(next) {
        None
    } else if !(spec_phase(t, profile) is Inactive) {
        Some(WorkHalt::NotInactive)
    } else if next is MoveAll {
        if spec_moves_to_stopping(t, accounts) {
            Some(WorkHalt::TargetStopping)
        } else {
            None
        }
    } else if left != 0 {
        Some(WorkHalt::AccountsLeft { left })
    } else {
        None
    }
}

/// PF-20, PF-21. What a report does to a deletion: the run with its next
/// step, or how it ended.
pub closed spec fn spec_deletion_done(
    t: Table,
    profile: ProfileRef,
    run: DeletionRun,
    end: StepEnd,
) -> Result<DeletionRun, WorkEnd> {
    let plan = spec_deletion_plan(run.accounts);
    let step = plan[run.at as int];
    match end {
        StepEnd::Failed => Err(
            WorkEnd::NotDeleted { why: WorkHalt::Failed(step), moved: run.moved },
        ),
        StepEnd::Done { left } => {
            let moved = run.moved || step is MoveAll;
            if run.at + 1 >= plan.len() {
                if left == 0 {
                    Err(WorkEnd::Deleted { moved })
                } else {
                    Err(WorkEnd::DeletedWithAccountsLeft { left, moved })
                }
            } else {
                match spec_deletion_halt(t, profile, run.accounts, plan[run.at as int + 1], left) {
                    Some(why) => Err(WorkEnd::NotDeleted { why, moved }),
                    None => Ok(DeletionRun { accounts: run.accounts, at: run.at + 1, moved }),
                }
            }
        },
    }
}

/// PF-22. Why the move of one account does not begin, the first reason that
/// holds; none when it begins.
pub closed spec fn spec_move_refusal(
    running: bool,
    t: Table,
    from: ProfileRef,
    to: ProfileRef,
    accounts_busy: bool,
) -> Option<WorkRefusal> {
    if running {
        Some(WorkRefusal::Busy)
    } else if spec_phase(t, from) is Stopping {
        Some(WorkRefusal::Stopping)
    } else if accounts_busy {
        Some(WorkRefusal::AccountsBusy)
    } else if from == to {
        Some(WorkRefusal::MoveToItself)
    } else if spec_phase(t, to) is Stopping {
        Some(WorkRefusal::MoveToStopping)
    } else {
        None
    }
}

/// The step a run is at.
pub closed spec fn spec_current(run: WorkRun) -> WorkStep {
    match run.job {
        Job::Rename(rename) => rename.step,
        Job::Deletion(deletion) => spec_deletion_plan(deletion.accounts)[deletion.at as int],
        Job::Move => WorkStep::MoveAccount,
    }
}

/// PF-22. The one ticket that counts for a run.
pub closed spec fn spec_ticket(given_up: nat, run: WorkRun) -> Ticket {
    Ticket { given_up, profile: run.profile, step: spec_current(run) }
}

/// Everything that can happen to the process's one [`Work`]: what it is
/// afterwards, and what is answered. The contracts of [`Work`]'s functions
/// are this function, so that the lemmas on whole runs are about them.
pub closed spec fn spec_work(state: WorkState, event: WorkEvent) -> (WorkState, WorkAnswer) {
    let WorkState { run, given_up } = state;
    let refused = |why: WorkRefusal| (state, WorkAnswer::Refused(why));
    let goes_on = |run: WorkRun|
        (WorkState { run: Some(run), given_up }, WorkAnswer::Do(spec_ticket(given_up, run)));
    let ended = |end: WorkEnd| (WorkState { run: None, given_up }, WorkAnswer::Ended(end));
    match event {
        WorkEvent::BeginRename { table, profile, facts } => match spec_rename_refusal(
            run is Some,
            table,
            profile,
            facts,
        ) {
            Some(why) => refused(why),
            None => if facts.name_changes {
                goes_on(WorkRun { profile, job: Job::Rename(spec_rename_begun(table, profile)) })
            } else {
                (state, WorkAnswer::LabelOnly)
            },
        },
        WorkEvent::BeginDeletion { table, profile, facts, accounts } => match spec_deletion_refusal(
            run is Some,
            table,
            profile,
            facts,
            accounts,
        ) {
            Some(why) => refused(why),
            None => goes_on(
                WorkRun {
                    profile,
                    job: Job::Deletion(DeletionRun { accounts, at: 0, moved: false }),
                },
            ),
        },
        WorkEvent::BeginMove { table, from, to, accounts_busy } => match spec_move_refusal(
            run is Some,
            table,
            from,
            to,
            accounts_busy,
        ) {
            Some(why) => refused(why),
            None => goes_on(WorkRun { profile: from, job: Job::Move }),
        },
        WorkEvent::Done { table, ticket, end } => match run {
            None => (state, WorkAnswer::NotRunning),
            Some(run) => if ticket != spec_ticket(given_up, run) {
                (state, WorkAnswer::NotRunning)
            } else {
                match run.job {
                    Job::Rename(rename) => match spec_rename_done(
                        spec_phase(table, run.profile) is Inactive,
                        rename,
                        end is Done,
                    ) {
                        Ok(rename) => goes_on(
                            WorkRun { profile: run.profile, job: Job::Rename(rename) },
                        ),
                        Err(end) => ended(end),
                    },
                    Job::Deletion(deletion) => match spec_deletion_done(
                        table,
                        run.profile,
                        deletion,
                        end,
                    ) {
                        Ok(deletion) => goes_on(
                            WorkRun { profile: run.profile, job: Job::Deletion(deletion) },
                        ),
                        Err(end) => ended(end),
                    },
                    Job::Move => ended(
                        if end is Done {
                            WorkEnd::Moved
                        } else {
                            WorkEnd::NotMoved
                        },
                    ),
                }
            },
        },
        WorkEvent::GiveUp => match run {
            Some(run) if given_up < u64::MAX => (
                WorkState { run: None, given_up: given_up + 1 },
                WorkAnswer::Ended(
                    WorkEnd::GivenUp {
                        step: spec_current(run),
                        moved: run.job matches Job::Deletion(deletion) && deletion.moved,
                    },
                ),
            ),
            _ => (state, WorkAnswer::NotRunning),
        },
    }
}

/// The state after these events, from the start of the process.
pub closed spec fn spec_state_after(events: Seq<WorkEvent>) -> WorkState
    decreases events.len(),
{
    if events.len() == 0 {
        WorkState { run: None, given_up: 0 }
    } else {
        spec_work(spec_state_after(events.drop_last()), events.last()).0
    }
}

/// What the event at place `at` was answered.
pub closed spec fn spec_answer_at(events: Seq<WorkEvent>, at: int) -> WorkAnswer {
    spec_work(spec_state_after(events.take(at)), events[at]).1
}

/// Whether the event at place `at` handed out the step `step` for `profile`.
pub open spec fn spec_handed(
    events: Seq<WorkEvent>,
    at: int,
    profile: ProfileRef,
    step: WorkStep,
) -> bool {
    &&& 0 <= at < events.len()
    &&& spec_answer_at(events, at) matches WorkAnswer::Do(ticket) && ticket.profile == profile
        && ticket.step == step
}

/// The table an event was asked with.
pub open spec fn spec_table_at(events: Seq<WorkEvent>, at: int) -> Table {
    match events[at] {
        WorkEvent::BeginRename { table, .. } => table,
        WorkEvent::BeginDeletion { table, .. } => table,
        WorkEvent::BeginMove { table, .. } => table,
        WorkEvent::Done { table, .. } => table,
        WorkEvent::GiveUp => arbitrary(),
    }
}

/// Whether, after the event at place `from` and up to the one at place `to`,
/// that one with it, it was reported that `step` was done for `profile`, and
/// the report counted.
pub open spec fn spec_reported_done(
    events: Seq<WorkEvent>,
    from: int,
    to: int,
    profile: ProfileRef,
    step: WorkStep,
) -> bool {
    exists|j: int|
        from < j <= to && !(#[trigger] spec_answer_at(events, j) is NotRunning) && (
        events[j] matches WorkEvent::Done { ticket, end, .. } && ticket.profile == profile
            && ticket.step == step && end is Done)
}

/// Whether the event at place `begun` began a run that is still the one under
/// way after every event from there up to the one at place `to`, that one
/// with it.
pub open spec fn spec_one_run(events: Seq<WorkEvent>, begun: int, to: int) -> bool {
    &&& 0 <= begun <= to < events.len()
    &&& !(events[begun] is Done)
    &&& spec_answer_at(events, begun) is Do
    &&& forall|i: int|
        begun < i <= to + 1 ==> (#[trigger] spec_state_after(events.take(i))).run is Some
}

/// Whether that run is a rename of `profile`.
pub open spec fn spec_one_rename(
    events: Seq<WorkEvent>,
    begun: int,
    to: int,
    profile: ProfileRef,
) -> bool {
    &&& spec_one_run(events, begun, to)
    &&& events[begun] matches WorkEvent::BeginRename { profile: p, .. } && p == profile
}

/// Whether that run is a deletion of `profile` with these accounts.
pub open spec fn spec_one_deletion(
    events: Seq<WorkEvent>,
    begun: int,
    to: int,
    profile: ProfileRef,
    accounts: Seq<LeavingAccount>,
) -> bool {
    &&& spec_one_run(events, begun, to)
    &&& events[begun] matches WorkEvent::BeginDeletion { profile: p, accounts: a, .. } && p
        == profile && a == accounts
}

/// Whether `step` stands at `place` in the plan of the deletion of `profile`
/// that the event at place `begun` began and that is under way at `at`, and
/// every step before it in that plan was reported done in between.
pub open spec fn spec_step_due(
    events: Seq<WorkEvent>,
    begun: int,
    at: int,
    profile: ProfileRef,
    accounts: Seq<LeavingAccount>,
    step: WorkStep,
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

/// PF-23. The steps of a rename of a profile that stays at rest, for the
/// reports `oks` in turn, each whether its step was done, and how it ended if
/// it did.
pub closed spec fn spec_rename_story(run: RenameRun, oks: Seq<bool>) -> (
    Seq<WorkStep>,
    Option<WorkEnd>,
)
    decreases oks.len(),
{
    if oks.len() == 0 {
        (seq![run.step], None)
    } else {
        match spec_rename_done(true, run, oks[0]) {
            Err(end) => (seq![run.step], Some(end)),
            Ok(next) => {
                let (steps, end) = spec_rename_story(next, oks.drop_first());
                (seq![run.step] + steps, end)
            },
        }
    }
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
    /// Whether the user was told that this account loses its keys and chose
    /// to go on. It counts for this account alone.
    pub loss_confirmed: bool,
}

/// What else decides whether a profile may be renamed.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct RenameFacts {
    /// Whether the profile's name changes, and not its label alone
    /// ([`renamed_name`](super::renamed_name)).
    pub name_changes: bool,
    /// Whether an account of the profile, or one on its way to it, is being
    /// added, read, removed or moved.
    pub accounts_busy: bool,
}

/// What else decides whether a profile may be deleted.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct DeletionFacts {
    /// Whether it is the profile `default`.
    pub is_default: bool,
    /// Whether another profile's `extends` names it. True also where the
    /// settings of another profile could not be read.
    pub extended: bool,
    /// Whether an account of the profile, or one on its way to it, is being
    /// added, read, removed or moved.
    pub accounts_busy: bool,
}

/// Why a rename, a deletion or a move did not begin. Nothing changed. Where
/// several reasons hold, the answer is the first of them in this order.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum WorkRefusal {
    /// A rename, a deletion or the move of an account is under way.
    Busy,
    /// It is the profile `default`, which is not deleted.
    IsDefault,
    /// Another profile's settings extend the one to be deleted.
    Extended,
    /// The profile is still being disconnected.
    Stopping,
    /// An account is being added, read, removed or moved.
    AccountsBusy,
    /// Accounts of the profile to be deleted are left without a fate.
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
    /// has not confirmed it for that account.
    KeyLossUnconfirmed,
}

/// One step of the work on a profile.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum WorkStep {
    /// A rename or a deletion: disconnect the profile and wait until it has
    /// stopped. Done at once when it is inactive.
    Disconnect,
    /// A rename: make a whole copy of the settings folder and of the layout's
    /// entry under the new name, with the new label.
    Copy,
    /// A rename: write the new name for every account of the profile, in one
    /// write of the registry that is made whole or not at all.
    WriteRegistry,
    /// A rename: change what else refers to the old name, which is the record
    /// of the profile shown last, `application.start_profile` and the
    /// `extends` of other profiles, and take it out of
    /// `privacy.timing.apart`, where the copy put the new name beside it.
    References,
    /// A rename: delete the old settings folder and the old entry of the
    /// layout.
    DropOld,
    /// A rename that failed: delete what there is of the copy under the new
    /// name.
    TakeCopyAway,
    /// A rename, the last step: connect the profile again.
    Reconnect {
        /// Whether it was the one shown, and is to be shown again. One in the
        /// background goes back there.
        shown: bool,
        /// Whether it is connected under its new name, or, the rename having
        /// failed, under its old one.
        renamed: bool,
    },
    /// A deletion: remove one account, by a removal of its own
    /// ([`Removals`](crate::storage::Removals), "Remove account").
    Remove {
        /// The account's place in the list given to
        /// [`Work::begin_deletion`].
        account: usize,
        /// Whether the user confirmed the loss of this account's keys: what
        /// its removal is to be told (ST-16).
        loss_confirmed: bool,
    },
    /// A deletion: write every account that moves to its new profile, in one
    /// write of the registry.
    MoveAll,
    /// A deletion: delete the profile's saved layout.
    EraseLayout,
    /// A deletion: reset `application.start_profile` where it names the
    /// profile.
    ClearStart,
    /// A deletion, the last step: delete the profile's settings folder.
    EraseSettings,
    /// The move of one account, whole: it ends in its old profile, and the
    /// registry is written.
    MoveAccount,
}

/// How a step ended.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum StepEnd {
    /// It failed.
    Failed,
    /// It succeeded.
    Done {
        /// In a deletion, how many accounts the registry names for the
        /// profile, read after the step. A rename and a move do not read it.
        left: usize,
    },
}

/// What stopped a rename before the registry was written, or a deletion.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum WorkHalt {
    /// This step failed.
    Failed(WorkStep),
    /// The next step needs the profile at rest, and it was not inactive.
    NotInactive,
    /// Accounts were to move to a profile that was still being disconnected.
    TargetStopping,
    /// Something was to be erased, and the registry still named accounts of
    /// the profile.
    AccountsLeft {
        /// How many.
        left: usize,
    },
}

/// How the work on a profile ended.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum WorkEnd {
    /// The profile has its new name.
    Renamed {
        /// Whether something may still refer to the old name.
        references_left: bool,
        /// Whether something of the old folder or layout entry may be left.
        old_left: bool,
        /// Whether the rename disconnected the profile and did not connect it
        /// again.
        not_reconnected: bool,
    },
    /// The profile has its old name, its settings and all its accounts.
    NotRenamed {
        /// Why.
        why: WorkHalt,
        /// Whether something of the copy under the new name may be left.
        copy_left: bool,
        /// Whether the rename disconnected the profile and did not connect it
        /// again.
        not_reconnected: bool,
    },
    /// The profile is deleted.
    Deleted {
        /// Whether the accounts that were to move were moved: they start
        /// where their new profile is active. False when none was to.
        moved: bool,
    },
    /// The profile is deleted, and the registry names accounts for it all the
    /// same: they came in while the last steps ran, and have no settings of
    /// a profile any more.
    DeletedWithAccountsLeft {
        /// How many.
        left: usize,
        /// As for `Deleted`.
        moved: bool,
    },
    /// The deletion stopped. What was removed, moved or erased stays so, and
    /// the profile keeps its settings folder unless its deletion is what
    /// failed.
    NotDeleted {
        /// Why.
        why: WorkHalt,
        /// As for `Deleted`: moved accounts start although the deletion
        /// stopped.
        moved: bool,
    },
    /// The account belongs to its new profile.
    Moved,
    /// The account belongs to its old profile.
    NotMoved,
    /// The run was given up ([`Work::give_up`]), and nobody knows how its
    /// last step ended.
    GivenUp {
        /// The step whose ticket was lost.
        step: WorkStep,
        /// As for `Deleted`, of the steps that were reported.
        moved: bool,
    },
}

/// A rename that is under way.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct RenameRun {
    /// Whether the profile was the one shown when the rename began; none when
    /// it was not active.
    pub was: Option<bool>,
    /// The current step.
    pub step: WorkStep,
    /// How the rename ends if it ends before the current step is reported.
    pub so_far: WorkEnd,
}

/// A deletion that is under way, as the specification reads it.
#[verifier::ext_equal]
pub ghost struct DeletionRun {
    /// The accounts the profile had when it began, each with its fate.
    pub accounts: Seq<LeavingAccount>,
    /// The place of the current step in the plan.
    pub at: nat,
    /// Whether the moves were reported done.
    pub moved: bool,
}

/// What kind of work runs, as the specification reads it.
pub ghost enum Job {
    /// A rename.
    Rename(RenameRun),
    /// A deletion.
    Deletion(DeletionRun),
    /// The move of one account.
    Move,
}

/// Work that is under way, as the specification reads it.
pub ghost struct WorkRun {
    /// The profile that is renamed or deleted, or that the account leaves.
    pub profile: ProfileRef,
    /// The work.
    pub job: Job,
}

/// The process's one [`Work`], as the specification reads it.
pub ghost struct WorkState {
    /// The run under way, if one is.
    pub run: Option<WorkRun>,
    /// How many runs were given up so far.
    pub given_up: nat,
}

/// A [`WorkTicket`], as the specification reads it.
pub ghost struct Ticket {
    /// How many runs had been given up when it was made.
    pub given_up: nat,
    /// The profile.
    pub profile: ProfileRef,
    /// The step.
    pub step: WorkStep,
}

/// What can happen to the process's one [`Work`]: a call of one of its
/// functions, with its arguments.
pub ghost enum WorkEvent {
    /// [`Work::begin_rename`].
    BeginRename {
        /// The table of profiles.
        table: Table,
        /// The profile.
        profile: ProfileRef,
        /// What the shell read.
        facts: RenameFacts,
    },
    /// [`Work::begin_deletion`].
    BeginDeletion {
        /// The table of profiles.
        table: Table,
        /// The profile.
        profile: ProfileRef,
        /// What the shell read.
        facts: DeletionFacts,
        /// The profile's accounts, each with its fate.
        accounts: Seq<LeavingAccount>,
    },
    /// [`Work::begin_move`].
    BeginMove {
        /// The table of profiles.
        table: Table,
        /// The profile the account is in.
        from: ProfileRef,
        /// The profile it is to go to.
        to: ProfileRef,
        /// Whether an account is being added, read, removed or moved.
        accounts_busy: bool,
    },
    /// [`Work::done`].
    Done {
        /// The table of profiles.
        table: Table,
        /// The ticket.
        ticket: Ticket,
        /// How its step ended.
        end: StepEnd,
    },
    /// [`Work::give_up`].
    GiveUp,
}

/// What a call is answered, as the specification reads it.
pub ghost enum WorkAnswer {
    /// Carry out the step of this ticket.
    Do(Ticket),
    /// Write the label; there is nothing else to do.
    LabelOnly,
    /// It did not begin.
    Refused(WorkRefusal),
    /// The run is over.
    Ended(WorkEnd),
    /// The ticket does not count, or no run is there to be given up.
    NotRunning,
}

/// The permission to carry out one step of the work on one profile. Only
/// [`Work`] makes one, it cannot be copied, and [`Work::done`] takes it back.
pub struct WorkTicket {
    given_up: u64,
    profile: ProfileRef,
    step: WorkStep,
}

impl View for WorkTicket {
    type V = Ticket;

    closed spec fn view(&self) -> Ticket {
        Ticket { given_up: self.given_up as nat, profile: self.profile, step: self.step }
    }
}

impl WorkTicket {
    /// The profile being renamed or deleted, or that the account leaves.
    pub fn profile(&self) -> (r: ProfileRef)
        ensures
            r == self@.profile,
    {
        self.profile
    }

    /// The step to carry out.
    pub fn step(&self) -> (r: WorkStep)
        ensures
            r == self@.step,
    {
        self.step
    }
}

/// What a rename takes that may begin.
pub enum RenameStart {
    /// Write the label now. The name stays, so nothing moves and nothing
    /// disconnects, and no run began.
    LabelOnly,
    /// The first step of the run.
    Do(WorkTicket),
}

/// What follows a report.
pub enum WorkNext {
    /// The next step of the run.
    Do(WorkTicket),
    /// The run is over.
    Ended(WorkEnd),
    /// The ticket was not for the current step of a run. Nothing changed.
    NotRunning,
}

/// What a run does.
enum Task {
    Rename(RenameRun),
    Deletion { accounts: Vec<LeavingAccount>, plan: Vec<WorkStep>, at: usize, moved: bool },
    Move,
}

/// The run a [`Work`] holds.
struct Run {
    profile: ProfileRef,
    task: Task,
}

impl Run {
    /// The run as the specification reads it.
    spec fn read(self) -> WorkRun {
        WorkRun {
            profile: self.profile,
            job: match self.task {
                Task::Rename(run) => Job::Rename(run),
                Task::Deletion { accounts, at, moved, .. } => Job::Deletion(
                    DeletionRun { accounts: accounts@, at: at as nat, moved },
                ),
                Task::Move => Job::Move,
            },
        }
    }

    /// Whether the parts of the run fit each other, as [`Work`]'s invariant
    /// has it.
    spec fn fits(self) -> bool {
        match self.task {
            Task::Rename(rename) => spec_rename_wf(rename),
            Task::Deletion { accounts, plan, at, moved } => {
                &&& plan@ == spec_deletion_plan(accounts@)
                &&& at < plan@.len()
                &&& moved <==> exists|k: int| 0 <= k < at && #[trigger] plan@[k] is MoveAll
            },
            Task::Move => true,
        }
    }

    /// The step the run is at.
    fn current(&self) -> (r: WorkStep)
        requires
            self.fits(),
        ensures
            r == spec_current(self.read()),
    {
        match &self.task {
            Task::Rename(rename) => rename.step,
            Task::Deletion { plan, at, .. } => plan[*at],
            Task::Move => WorkStep::MoveAccount,
        }
    }
}

/// Whether the parts of a rename under way fit each other: what it can still
/// end with is of the name its step works for, and says what its steps have
/// left so far; a profile is connected again only if it was connected; and
/// only steps of a rename occur.
spec fn spec_rename_wf(run: RenameRun) -> bool {
    match run.step {
        WorkStep::Disconnect => run.so_far == (WorkEnd::NotRenamed {
            why: WorkHalt::NotInactive,
            copy_left: false,
            not_reconnected: false,
        }),
        WorkStep::Copy => run.so_far matches WorkEnd::NotRenamed { why, copy_left, .. }
            && why is NotInactive && !copy_left,
        WorkStep::WriteRegistry => run.so_far matches WorkEnd::NotRenamed { why, copy_left, .. }
            && why is NotInactive && copy_left,
        WorkStep::TakeCopyAway => run.so_far matches WorkEnd::NotRenamed { why, copy_left, .. }
            && why is Failed && copy_left,
        WorkStep::References => run.so_far matches WorkEnd::Renamed { old_left, .. } && old_left,
        WorkStep::DropOld => run.so_far is Renamed,
        WorkStep::Reconnect { shown, renamed } => run.was == Some(shown) && (if renamed {
            run.so_far is Renamed
        } else {
            run.so_far is NotRenamed
        }),
        _ => false,
    }
}

/// Whether a run may go on from the step `step`, which ended so, to `next`:
/// what [`Work::done`] says of which report each step waits for.
spec fn spec_follows(step: WorkStep, end: StepEnd, next: WorkStep) -> bool {
    match next {
        WorkStep::Copy => step is Disconnect && end is Done,
        WorkStep::WriteRegistry => step is Copy && end is Done,
        WorkStep::References => step is WriteRegistry && end is Done,
        WorkStep::DropOld => step is References,
        WorkStep::TakeCopyAway => (step is Copy || step is WriteRegistry) && end is Failed,
        WorkStep::Reconnect { renamed, .. } => if renamed {
            step is DropOld
        } else {
            step is TakeCopyAway
        },
        WorkStep::Remove { account, .. } => end is Done && (step matches WorkStep::Remove {
            account: before,
            ..
        } && before < account),
        WorkStep::Disconnect => step is Remove && end is Done,
        WorkStep::MoveAll => step is Disconnect && end is Done,
        WorkStep::EraseLayout => (step is Disconnect || step is MoveAll) && end == (StepEnd::Done {
            left: 0,
        }),
        WorkStep::ClearStart => step is EraseLayout && end == (StepEnd::Done { left: 0 }),
        WorkStep::EraseSettings => step is ClearStart && end == (StepEnd::Done { left: 0 }),
        WorkStep::MoveAccount => false,
    }
}

/// Whether a run may end so after the step `step`, which ended so: what
/// [`Work::done`] says of which report each end comes from.
spec fn spec_ends(
    t: Table,
    profile: ProfileRef,
    step: WorkStep,
    end: StepEnd,
    how: WorkEnd,
) -> bool {
    match how {
        WorkEnd::Renamed { references_left, old_left, not_reconnected } => {
            ||| step is WriteRegistry && end is Done && references_left && old_left
            ||| step is References && (references_left <==> end is Failed) && old_left
            ||| step is DropOld && (old_left <==> end is Failed)
            ||| step == (WorkStep::Reconnect { shown: true, renamed: true }) && not_reconnected == (
            end is Failed)
            ||| step == (WorkStep::Reconnect { shown: false, renamed: true }) && not_reconnected
                == (end is Failed)
        },
        WorkEnd::NotRenamed { why, copy_left, not_reconnected } => match step {
            WorkStep::Disconnect => !copy_left && (end is Failed <==> why == WorkHalt::Failed(
                WorkStep::Disconnect,
            )) && (end is Done <==> not_reconnected),
            WorkStep::Copy => copy_left && why == (if end is Failed {
                WorkHalt::Failed(WorkStep::Copy)
            } else {
                WorkHalt::NotInactive
            }),
            WorkStep::WriteRegistry => copy_left && end is Failed && why == WorkHalt::Failed(
                WorkStep::WriteRegistry,
            ),
            WorkStep::TakeCopyAway => copy_left <==> end is Failed,
            WorkStep::Reconnect { renamed, .. } => !renamed && (not_reconnected <==> end is Failed),
            _ => false,
        },
        WorkEnd::Deleted { .. } => step is EraseSettings && end == (StepEnd::Done { left: 0 }),
        WorkEnd::DeletedWithAccountsLeft { left, .. } => step is EraseSettings && end == (
        StepEnd::Done { left }) && left > 0,
        WorkEnd::NotDeleted { why, moved } => {
            &&& match why {
                WorkHalt::Failed(failed) => end is Failed && failed == step,
                WorkHalt::NotInactive => end is Done && (t.active.contains(profile)
                    || t.stopping.contains(profile)),
                WorkHalt::TargetStopping => end is Done && step is Disconnect && !moved,
                WorkHalt::AccountsLeft { left } => end == (StepEnd::Done { left }) && left > 0 && !(
                step is Remove),
            }
            &&& step is MoveAll ==> (moved <==> end is Done)
        },
        WorkEnd::Moved => step is MoveAccount && end is Done,
        WorkEnd::NotMoved => step is MoveAccount && end is Failed,
        WorkEnd::GivenUp { .. } => false,
    }
}

/// Whether two steps are the same.
fn same_step(a: WorkStep, b: WorkStep) -> (r: bool)
    ensures
        r == (a == b),
{
    match (a, b) {
        (WorkStep::Disconnect, WorkStep::Disconnect)
        | (WorkStep::Copy, WorkStep::Copy)
        | (WorkStep::WriteRegistry, WorkStep::WriteRegistry)
        | (WorkStep::References, WorkStep::References)
        | (WorkStep::DropOld, WorkStep::DropOld)
        | (WorkStep::TakeCopyAway, WorkStep::TakeCopyAway)
        | (WorkStep::MoveAll, WorkStep::MoveAll)
        | (WorkStep::EraseLayout, WorkStep::EraseLayout)
        | (WorkStep::ClearStart, WorkStep::ClearStart)
        | (WorkStep::EraseSettings, WorkStep::EraseSettings)
        | (WorkStep::MoveAccount, WorkStep::MoveAccount) => true,
        (
            WorkStep::Reconnect { shown: a, renamed: c },
            WorkStep::Reconnect { shown: b, renamed: d },
        ) => a == b && c == d,
        (
            WorkStep::Remove { account: a, loss_confirmed: c },
            WorkStep::Remove { account: b, loss_confirmed: d },
        ) => a == b && c == d,
        _ => false,
    }
}

/// The step of a rename after `step`, if one is left.
fn rename_next(was: Option<bool>, step: WorkStep, ok: bool) -> (r: Option<WorkStep>)
    ensures
        r == spec_rename_next(was, step, ok),
{
    match step {
        WorkStep::Disconnect if ok => Some(WorkStep::Copy),
        WorkStep::Copy if ok => Some(WorkStep::WriteRegistry),
        WorkStep::WriteRegistry if ok => Some(WorkStep::References),
        WorkStep::Copy | WorkStep::WriteRegistry => Some(WorkStep::TakeCopyAway),
        WorkStep::References => Some(WorkStep::DropOld),
        WorkStep::DropOld => Some(WorkStep::Reconnect { shown: was?, renamed: true }),
        WorkStep::TakeCopyAway => Some(WorkStep::Reconnect { shown: was?, renamed: false }),
        _ => None,
    }
}

/// How a rename ends if it ends now that `step` was done or failed.
fn rename_so_far(before: WorkEnd, step: WorkStep, ok: bool) -> (r: WorkEnd)
    ensures
        r == spec_rename_so_far(before, step, ok),
{
    match before {
        WorkEnd::NotRenamed { why, copy_left, not_reconnected } => {
            let because = if ok {
                why
            } else {
                WorkHalt::Failed(step)
            };
            match step {
                WorkStep::Disconnect => WorkEnd::NotRenamed {
                    why: because,
                    copy_left,
                    not_reconnected: ok,
                },
                WorkStep::Copy => WorkEnd::NotRenamed {
                    why: because,
                    copy_left: true,
                    not_reconnected,
                },
                WorkStep::WriteRegistry => if ok {
                    WorkEnd::Renamed { references_left: true, old_left: true, not_reconnected }
                } else {
                    WorkEnd::NotRenamed { why: because, copy_left, not_reconnected }
                },
                WorkStep::TakeCopyAway => WorkEnd::NotRenamed {
                    why,
                    copy_left: !ok,
                    not_reconnected,
                },
                WorkStep::Reconnect { .. } => WorkEnd::NotRenamed {
                    why,
                    copy_left,
                    not_reconnected: !ok,
                },
                _ => before,
            }
        },
        WorkEnd::Renamed { references_left, old_left, not_reconnected } => match step {
            WorkStep::References => WorkEnd::Renamed {
                references_left: !ok,
                old_left,
                not_reconnected,
            },
            WorkStep::DropOld => WorkEnd::Renamed {
                references_left,
                old_left: !ok,
                not_reconnected,
            },
            WorkStep::Reconnect { .. } => WorkEnd::Renamed {
                references_left,
                old_left,
                not_reconnected: !ok,
            },
            _ => before,
        },
        _ => before,
    }
}

/// What a report does to a rename: the run with its next step, or how it
/// ended.
fn rename_done(table: &Profiles, profile: ProfileRef, run: RenameRun, end: StepEnd) -> (r: Result<
    RenameRun,
    WorkEnd,
>)
    requires
        spec_rename_wf(run),
    ensures
        r == spec_rename_done(spec_phase(table@, profile) is Inactive, run, end is Done),
        r matches Ok(next) ==> spec_rename_wf(next) && spec_follows(run.step, end, next.step),
        r matches Err(how) ==> spec_ends(table@, profile, run.step, end, how),
{
    let ok = matches!(end, StepEnd::Done { .. });
    let so_far = rename_so_far(run.so_far, run.step, ok);
    match rename_next(run.was, run.step, ok) {
        Some(step) if matches!(table.phase(profile), Phase::Inactive) => Ok(
            RenameRun { was: run.was, step, so_far },
        ),
        _ => Err(so_far),
    }
}

/// What may be true of an account of a profile that is to be deleted.
#[derive(Clone, Copy)]
enum Mark {
    /// It has no fate yet.
    Unchosen,
    /// It is signed out.
    Removed,
    /// It moves.
    Moved,
    /// It moves to this profile.
    MovedTo(ProfileRef),
    /// It moves to a profile that is still being disconnected.
    MovedToStopping,
    /// Signing it out loses its keys, and the user did not confirm that.
    Unconfirmed,
}

/// Whether this is true of an account.
spec fn spec_marked(t: Table, account: LeavingAccount, mark: Mark) -> bool {
    match mark {
        Mark::Unchosen => account.fate is Unchosen,
        Mark::Removed => account.fate is Remove,
        Mark::Moved => account.fate is Move,
        Mark::MovedTo(to) => account.fate == AccountFate::Move(to),
        Mark::MovedToStopping => account.fate matches AccountFate::Move(to) && spec_phase(
            t,
            to,
        ) is Stopping,
        Mark::Unconfirmed => account.fate is Remove && account.keys_at_stake
            && !account.loss_confirmed,
    }
}

/// Whether this is true of an account.
fn marked(table: &Profiles, account: LeavingAccount, mark: Mark) -> (r: bool)
    ensures
        r == spec_marked(table@, account, mark),
{
    match (mark, account.fate) {
        (Mark::Unchosen, AccountFate::Unchosen)
        | (Mark::Removed, AccountFate::Remove)
        | (Mark::Moved, AccountFate::Move(_)) => true,
        (Mark::MovedTo(profile), AccountFate::Move(to)) => to.same(profile),
        (
            Mark::MovedToStopping,
            AccountFate::Move(to),
        ) => matches!(table.phase(to), Phase::Stopping),
        (Mark::Unconfirmed, AccountFate::Remove) => account.keys_at_stake
            && !account.loss_confirmed,
        _ => false,
    }
}

/// Whether this is true of an account of the list.
fn any_marked(table: &Profiles, accounts: &[LeavingAccount], mark: Mark) -> (r: bool)
    ensures
        r <==> exists|i: int|
            0 <= i < accounts@.len() && spec_marked(table@, #[trigger] accounts@[i], mark),
{
    let mut i = 0;
    while i < accounts.len()
        invariant
            i <= accounts@.len(),
            forall|k: int| 0 <= k < i ==> !spec_marked(table@, #[trigger] accounts@[k], mark),
        decreases accounts@.len() - i,
    {
        if marked(table, accounts[i], mark) {
            return true;
        }
        i += 1;
    }
    false
}

/// How many accounts of a list have no fate yet.
fn unsettled(table: &Profiles, accounts: &[LeavingAccount]) -> (left: usize)
    ensures
        left == spec_unsettled(accounts@),
{
    let mut left = 0;
    let mut i = 0;
    while i < accounts.len()
        invariant
            left <= i <= accounts@.len(),
            left == spec_unsettled(accounts@.take(i as int)),
        decreases accounts@.len() - i,
    {
        assert(accounts@.take(i + 1).drop_last() =~= accounts@.take(i as int));
        if marked(table, accounts[i], Mark::Unchosen) {
            left += 1;
        }
        i += 1;
    }
    assert(accounts@.take(i as int) =~= accounts@);
    left
}

/// Why a deletion does not begin while no other work runs.
fn deletion_refusal(
    table: &Profiles,
    profile: ProfileRef,
    facts: DeletionFacts,
    accounts: &[LeavingAccount],
) -> (r: Option<WorkRefusal>)
    ensures
        r == spec_deletion_refusal(false, table@, profile, facts, accounts@),
        r matches Some(WorkRefusal::Unsettled { left }) ==> 0 < left <= accounts@.len(),
        r is None <==> {
            &&& !facts.is_default
            &&& !facts.extended
            &&& !facts.accounts_busy
            &&& !table@.stopping.contains(profile)
            &&& forall|i: int|
                0 <= i < accounts@.len() ==> match (#[trigger] accounts@[i]).fate {
                    AccountFate::Unchosen => false,
                    AccountFate::Move(to) => to != profile && !table@.stopping.contains(to),
                    AccountFate::Remove => table@.active.contains(profile) && (
                    accounts@[i].keys_at_stake ==> accounts@[i].loss_confirmed),
                }
        },
{
    proof {
        use_type_invariant(table);
        lemma_unsettled(accounts@);
    }
    let phase = table.phase(profile);
    let left = unsettled(table, accounts);
    if facts.is_default {
        Some(WorkRefusal::IsDefault)
    } else if facts.extended {
        Some(WorkRefusal::Extended)
    } else if matches!(phase, Phase::Stopping) {
        Some(WorkRefusal::Stopping)
    } else if facts.accounts_busy {
        Some(WorkRefusal::AccountsBusy)
    } else if left > 0 {
        Some(WorkRefusal::Unsettled { left })
    } else if !matches!(phase, Phase::Active) && any_marked(table, accounts, Mark::Removed) {
        Some(WorkRefusal::NotConnected)
    } else if any_marked(table, accounts, Mark::MovedTo(profile)) {
        Some(WorkRefusal::MoveToItself)
    } else if any_marked(table, accounts, Mark::MovedToStopping) {
        Some(WorkRefusal::MoveToStopping)
    } else if any_marked(table, accounts, Mark::Unconfirmed) {
        Some(WorkRefusal::KeyLossUnconfirmed)
    } else {
        None
    }
}

/// The steps of a deletion, in order.
fn deletion_plan(table: &Profiles, accounts: &[LeavingAccount]) -> (plan: Vec<WorkStep>)
    ensures
        plan@ == spec_deletion_plan(accounts@),
{
    let mut plan: Vec<WorkStep> = Vec::new();
    let mut i = 0;
    while i < accounts.len()
        invariant
            i <= accounts@.len(),
            plan@ == spec_removals(accounts@.take(i as int)),
        decreases accounts@.len() - i,
    {
        assert(accounts@.take(i + 1).drop_last() =~= accounts@.take(i as int));
        if marked(table, accounts[i], Mark::Removed) {
            plan.push(WorkStep::Remove { account: i, loss_confirmed: accounts[i].loss_confirmed });
        }
        i += 1;
    }
    assert(accounts@.take(i as int) =~= accounts@);
    plan.push(WorkStep::Disconnect);
    if any_marked(table, accounts, Mark::Moved) {
        plan.push(WorkStep::MoveAll);
    }
    plan.push(WorkStep::EraseLayout);
    plan.push(WorkStep::ClearStart);
    plan.push(WorkStep::EraseSettings);
    plan
}

/// Why the step `next` of a deletion may not be taken now, if it may not.
fn deletion_halt(
    table: &Profiles,
    profile: ProfileRef,
    accounts: &[LeavingAccount],
    next: WorkStep,
    left: usize,
) -> (r: Option<WorkHalt>)
    ensures
        r == spec_deletion_halt(table@, profile, accounts@, next, left),
{
    if matches!(next, WorkStep::Remove { .. } | WorkStep::Disconnect | WorkStep::MoveAccount) {
        None
    } else if !matches!(table.phase(profile), Phase::Inactive) {
        Some(WorkHalt::NotInactive)
    } else if matches!(next, WorkStep::MoveAll) {
        if any_marked(table, accounts, Mark::MovedToStopping) {
            Some(WorkHalt::TargetStopping)
        } else {
            None
        }
    } else if left != 0 {
        Some(WorkHalt::AccountsLeft { left })
    } else {
        None
    }
}

/// What a report does to a deletion at the place `at` of its plan: whether
/// the moves were reported done, with which it goes on to the next place, or
/// how it ended.
fn deletion_done(
    table: &Profiles,
    profile: ProfileRef,
    accounts: &[LeavingAccount],
    plan: &[WorkStep],
    at: usize,
    moved: bool,
    end: StepEnd,
) -> (r: Result<bool, WorkEnd>)
    requires
        plan@ == spec_deletion_plan(accounts@),
        at < plan@.len(),
        moved <==> exists|k: int| 0 <= k < at && #[trigger] plan@[k] is MoveAll,
    ensures
        spec_deletion_done(
            table@,
            profile,
            DeletionRun { accounts: accounts@, at: at as nat, moved },
            end,
        ) == match r {
            Ok(moved) => Ok(DeletionRun { accounts: accounts@, at: (at + 1) as nat, moved }),
            Err(how) => Err::<DeletionRun, WorkEnd>(how),
        },
        r is Ok ==> at + 1 < plan@.len() <= usize::MAX,
        r matches Ok(after) ==> after == (moved || plan@[at as int] is MoveAll) && spec_follows(
            plan@[at as int],
            end,
            plan@[at + 1],
        ),
        r matches Err(how) ==> spec_ends(table@, profile, plan@[at as int], end, how),
{
    proof {
        assert(accounts.len() == accounts@.len());
        lemma_removals(accounts@);
    }
    let step = plan[at];
    let left = match end {
        StepEnd::Failed => return Err(WorkEnd::NotDeleted { why: WorkHalt::Failed(step), moved }),
        StepEnd::Done { left } => left,
    };
    let moved = moved || matches!(step, WorkStep::MoveAll);
    if at + 1 < plan.len() {
        match deletion_halt(table, profile, accounts, plan[at + 1], left) {
            Some(why) => Err(WorkEnd::NotDeleted { why, moved }),
            None => Ok(moved),
        }
    } else if left == 0 {
        Err(WorkEnd::Deleted { moved })
    } else {
        Err(WorkEnd::DeletedWithAccountsLeft { left, moved })
    }
}

/// The work on whole profiles in this process: a rename, a deletion or the
/// move of one account, at most one at a time (PF-22). Its fields are
/// private: it starts from [`Work::idle`] and changes only by its functions.
pub struct Work {
    run: Option<Run>,
    given_up: u64,
}

impl View for Work {
    type V = WorkState;

    closed spec fn view(&self) -> WorkState {
        WorkState {
            run: match self.run {
                Some(run) => Some(run.read()),
                None => None,
            },
            given_up: self.given_up as nat,
        }
    }
}

impl Work {
    /// Holds the run, and gives the ticket for its current step.
    fn go_on(&mut self, run: Run) -> (r: WorkTicket)
        requires
            run.fits(),
        ensures
            final(self)@.run == Some(run.read()),
            final(self)@.given_up == old(self)@.given_up,
            r@ == spec_ticket(old(self)@.given_up, run.read()),
    {
        let ticket = WorkTicket {
            given_up: self.given_up,
            profile: run.profile,
            step: run.current(),
        };
        *self = Work { run: Some(run), given_up: self.given_up };
        ticket
    }

    /// A deletion's plan is its accounts', its place is inside it, and it
    /// knows whether the moves stand before that place; and a rename's parts
    /// fit each other.
    #[verifier::type_invariant]
    spec fn inv(self) -> bool {
        self.run matches Some(run) ==> match run.task {
            Task::Rename(rename) => spec_rename_wf(rename),
            Task::Deletion { accounts, plan, at, moved } => {
                &&& plan@ == spec_deletion_plan(accounts@)
                &&& at < plan@.len()
                &&& moved <==> exists|k: int| 0 <= k < at && #[trigger] plan@[k] is MoveAll
            },
            Task::Move => true,
        }
    }

    /// No work runs.
    pub fn idle() -> (r: Work)
        ensures
            r@ == spec_state_after(Seq::empty()),
            r@.run is None,
            r@.given_up == 0,
    {
        Work { run: None, given_up: 0 }
    }

    /// PF-22. The profile being worked on and the step its work is at, if any
    /// work runs.
    pub fn running(&self) -> (r: Option<(ProfileRef, WorkStep)>)
        ensures
            r is Some <==> self@.run is Some,
            r matches Some((profile, step)) ==> self@.run matches Some(run) && run.profile
                == profile && spec_current(run) == step,
    {
        proof {
            use_type_invariant(self);
        }
        let run = self.run.as_ref()?;
        Some((run.profile, run.current()))
    }

    /// PF-22. Whether the user may start or stop a profile now: not while any
    /// work runs, whichever profile it is on. The shell asks this before
    /// [`Profiles::show`] for a profile that is not active and before
    /// [`Profiles::unload`], unless a step of the work calls for them. To
    /// show another profile that is active starts none.
    pub fn may_start_or_stop(&self) -> (r: bool)
        ensures
            r <==> self@.run is None,
    {
        self.run.is_none()
    }

    /// Begins the rename of `profile`.
    ///
    /// - PF-18: a new label alone is written at once, whatever the profile is
    ///   doing. A new name begins a run, unless the profile is still being
    ///   disconnected or one of its accounts is being added, read, removed or
    ///   moved. The first step is to disconnect an active profile, and to
    ///   copy an inactive one.
    /// - PF-22: neither while other work runs.
    ///
    /// # Errors
    ///
    /// The first reason that holds, in the order of [`WorkRefusal`]. Nothing
    /// changed.
    pub fn begin_rename(&mut self, table: &Profiles, profile: ProfileRef, facts: RenameFacts) -> (r:
        Result<RenameStart, WorkRefusal>)
        ensures
            ({
                let (after, answer) = spec_work(
                    old(self)@,
                    WorkEvent::BeginRename { table: table@, profile, facts },
                );
                &&& final(self)@ == after
                &&& answer == match r {
                    Ok(RenameStart::LabelOnly) => WorkAnswer::LabelOnly,
                    Ok(RenameStart::Do(ticket)) => WorkAnswer::Do(ticket@),
                    Err(why) => WorkAnswer::Refused(why),
                }
            }),
            // Each answer, exactly.
            r == Err::<RenameStart, WorkRefusal>(WorkRefusal::Busy) <==> old(self)@.run is Some,
            r == Ok::<RenameStart, WorkRefusal>(RenameStart::LabelOnly) <==> old(self)@.run is None
                && !facts.name_changes,
            r == Err::<RenameStart, WorkRefusal>(WorkRefusal::Stopping) <==> old(self)@.run is None
                && facts.name_changes && table@.stopping.contains(profile),
            r == Err::<RenameStart, WorkRefusal>(WorkRefusal::AccountsBusy) <==> old(
                self,
            )@.run is None && facts.name_changes && !table@.stopping.contains(profile)
                && facts.accounts_busy,
            r matches Err(why) ==> why is Busy || why is Stopping || why is AccountsBusy,
            // The first step.
            r matches Ok(RenameStart::Do(ticket)) ==> {
                &&& ticket@.profile == profile
                &&& ticket@.step is Disconnect <==> table@.active.contains(profile)
                &&& ticket@.step is Copy <==> !table@.active.contains(profile)
                &&& final(self)@.run is Some
            },
            !(r matches Ok(RenameStart::Do(_))) ==> final(self)@ == old(self)@,
    {
        if self.run.is_some() {
            return Err(WorkRefusal::Busy);
        }
        if !facts.name_changes {
            return Ok(RenameStart::LabelOnly);
        }
        let (was, step) = match table.phase(profile) {
            Phase::Stopping => return Err(WorkRefusal::Stopping),
            Phase::Active => {
                let shown = match table.shown() {
                    Some(shown) => shown.same(profile),
                    None => false,
                };
                (Some(shown), WorkStep::Disconnect)
            },
            Phase::Inactive => (None, WorkStep::Copy),
        };
        if facts.accounts_busy {
            return Err(WorkRefusal::AccountsBusy);
        }
        let so_far = WorkEnd::NotRenamed {
            why: WorkHalt::NotInactive,
            copy_left: false,
            not_reconnected: false,
        };
        let task = Task::Rename(RenameRun { was, step, so_far });
        Ok(RenameStart::Do(self.go_on(Run { profile, task })))
    }

    /// Begins the deletion of `profile`, and answers the ticket for its first
    /// step. `accounts` are all the accounts the registry names for the
    /// profile, each with its fate.
    ///
    /// - PF-19: it begins only when nothing can still refuse it: it is not
    ///   `default`, no other profile extends it, neither it nor a profile
    ///   an account moves to is still being disconnected, no account is being
    ///   added, read, removed or moved, every account has a fate, no account
    ///   moves to where it is, an account is signed out only while the
    ///   profile is connected, and only with the user's word on that account
    ///   where it loses its keys.
    /// - PF-20: the first step is the removal of the first account to be
    ///   removed, and with none to disconnect the profile.
    /// - PF-22: not while other work runs.
    ///
    /// # Errors
    ///
    /// The first reason that holds, in the order of [`WorkRefusal`]. Nothing
    /// changed.
    pub fn begin_deletion(
        &mut self,
        table: &Profiles,
        profile: ProfileRef,
        facts: DeletionFacts,
        accounts: &[LeavingAccount],
    ) -> (r: Result<WorkTicket, WorkRefusal>)
        ensures
            ({
                let (after, answer) = spec_work(
                    old(self)@,
                    WorkEvent::BeginDeletion { table: table@, profile, facts, accounts: accounts@ },
                );
                &&& final(self)@ == after
                &&& answer == match r {
                    Ok(ticket) => WorkAnswer::Do(ticket@),
                    Err(why) => WorkAnswer::Refused(why),
                }
            }),
            // It begins exactly when all of this holds.
            r is Ok <==> {
                &&& old(self)@.run is None
                &&& !facts.is_default
                &&& !facts.extended
                &&& !facts.accounts_busy
                &&& !table@.stopping.contains(profile)
                &&& forall|i: int|
                    0 <= i < accounts@.len() ==> match (#[trigger] accounts@[i]).fate {
                        AccountFate::Unchosen => false,
                        AccountFate::Move(to) => to != profile && !table@.stopping.contains(to),
                        AccountFate::Remove => table@.active.contains(profile) && (
                        accounts@[i].keys_at_stake ==> accounts@[i].loss_confirmed),
                    }
            },
            // Each refusal's own reason holds.
            r matches Err(why) ==> match why {
                WorkRefusal::Busy => old(self)@.run is Some,
                WorkRefusal::IsDefault => facts.is_default,
                WorkRefusal::Extended => facts.extended,
                WorkRefusal::Stopping => table@.stopping.contains(profile),
                WorkRefusal::AccountsBusy => facts.accounts_busy,
                WorkRefusal::Unsettled { left } => 0 < left <= accounts@.len(),
                WorkRefusal::NotConnected => !table@.active.contains(profile),
                WorkRefusal::MoveToItself => exists|i: int|
                    0 <= i < accounts@.len() && (#[trigger] accounts@[i]).fate == AccountFate::Move(
                        profile,
                    ),
                WorkRefusal::MoveToStopping => exists|i: int|
                    0 <= i < accounts@.len() && ((
                    #[trigger] accounts@[i]).fate matches AccountFate::Move(to)
                        && table@.stopping.contains(to)),
                WorkRefusal::KeyLossUnconfirmed => exists|i: int|
                    0 <= i < accounts@.len() && (#[trigger] accounts@[i]).fate is Remove
                        && accounts@[i].keys_at_stake && !accounts@[i].loss_confirmed,
            },
            // The first step is the first removal, else the disconnect.
            r matches Ok(ticket) ==> ticket@.profile == profile && match ticket@.step {
                WorkStep::Remove { account, loss_confirmed } => {
                    &&& account < accounts@.len()
                    &&& accounts@[account as int].fate is Remove
                    &&& loss_confirmed == accounts@[account as int].loss_confirmed
                    &&& forall|i: int|
                        0 <= i < account ==> !((#[trigger] accounts@[i]).fate is Remove)
                },
                WorkStep::Disconnect => forall|i: int|
                    0 <= i < accounts@.len() ==> !((#[trigger] accounts@[i]).fate is Remove),
                _ => false,
            },
            r is Ok ==> final(self)@.run is Some,
            r is Err ==> final(self)@ == old(self)@,
    {
        if self.run.is_some() {
            return Err(WorkRefusal::Busy);
        }
        if let Some(why) = deletion_refusal(table, profile, facts, accounts) {
            return Err(why);
        }
        let plan = deletion_plan(table, accounts);
        let mut kept: Vec<LeavingAccount> = Vec::new();
        let mut i = 0;
        while i < accounts.len()
            invariant
                i <= accounts@.len(),
                kept@ =~= accounts@.take(i as int),
            decreases accounts@.len() - i,
        {
            kept.push(accounts[i]);
            i += 1;
        }
        proof {
            assert(kept@ =~= accounts@);
            lemma_removals(accounts@);
        }
        let task = Task::Deletion { accounts: kept, plan, at: 0, moved: false };
        Ok(self.go_on(Run { profile, task }))
    }

    /// Begins the move of one account from one profile to another, whose only
    /// step is [`WorkStep::MoveAccount`].
    ///
    /// PF-22: it begins exactly when no work runs, no account is being added,
    /// read, removed or moved, and [`Profiles::move_account`] allows it
    /// (PF-12).
    ///
    /// # Errors
    ///
    /// The first reason that holds, in the order of [`WorkRefusal`]. Nothing
    /// changed.
    pub fn begin_move(
        &mut self,
        table: &Profiles,
        from: ProfileRef,
        to: ProfileRef,
        accounts_busy: bool,
    ) -> (r: Result<WorkTicket, WorkRefusal>)
        ensures
            ({
                let (after, answer) = spec_work(
                    old(self)@,
                    WorkEvent::BeginMove { table: table@, from, to, accounts_busy },
                );
                &&& final(self)@ == after
                &&& answer == match r {
                    Ok(ticket) => WorkAnswer::Do(ticket@),
                    Err(why) => WorkAnswer::Refused(why),
                }
            }),
            r is Ok <==> old(self)@.run is None && !accounts_busy && from != to
                && !table@.stopping.contains(from) && !table@.stopping.contains(to),
            r matches Ok(ticket) ==> ticket@.profile == from && ticket@.step is MoveAccount
                && final(self)@.run is Some,
            r matches Err(why) ==> match why {
                WorkRefusal::Busy => old(self)@.run is Some,
                WorkRefusal::Stopping => table@.stopping.contains(from),
                WorkRefusal::AccountsBusy => accounts_busy,
                WorkRefusal::MoveToItself => from == to,
                WorkRefusal::MoveToStopping => table@.stopping.contains(to),
                _ => false,
            },
            r is Err ==> final(self)@ == old(self)@,
    {
        if self.run.is_some() {
            return Err(WorkRefusal::Busy);
        }
        if matches!(table.phase(from), Phase::Stopping) {
            return Err(WorkRefusal::Stopping);
        }
        if accounts_busy {
            return Err(WorkRefusal::AccountsBusy);
        }
        if from.same(to) {
            return Err(WorkRefusal::MoveToItself);
        }
        if matches!(table.phase(to), Phase::Stopping) {
            return Err(WorkRefusal::MoveToStopping);
        }
        Ok(self.go_on(Run { profile: from, task: Task::Move }))
    }

    /// Takes back the ticket of a step with how the step ended, and answers
    /// what follows. `table` is the table of profiles as it is now.
    ///
    /// - PF-18, PF-20: each step only after the report it waits for, once.
    /// - PF-18, PF-21: a step that writes or erases, or that connects the
    ///   profile again, only while the profile is inactive in `table`; the
    ///   moves of a deletion only while no profile they go to is stopping;
    ///   and what a deletion erases only on a report that the registry names
    ///   no account of the profile. Otherwise the run ends there.
    /// - PF-21, PF-23: the end says what was done and what was left.
    /// - PF-22: a ticket that is not for the current step of the run changes
    ///   nothing.
    #[expect(
        clippy::needless_pass_by_value,
        reason = "the ticket is taken back, so that a step is reported once"
    )]
    pub fn done(&mut self, table: &Profiles, ticket: WorkTicket, end: StepEnd) -> (r: WorkNext)
        ensures
            ({
                let (after, answer) = spec_work(
                    old(self)@,
                    WorkEvent::Done { table: table@, ticket: ticket@, end },
                );
                &&& final(self)@ == after
                &&& answer == match r {
                    WorkNext::Do(next) => WorkAnswer::Do(next@),
                    WorkNext::Ended(end) => WorkAnswer::Ended(end),
                    WorkNext::NotRunning => WorkAnswer::NotRunning,
                }
            }),
            // Whether something runs afterwards.
            r is Do ==> final(self)@.run is Some,
            r is Ended ==> final(self)@.run is None,
            r is NotRunning ==> final(self)@ == old(self)@,
            // Which report each step waits for.
            r matches WorkNext::Do(next) ==> next@.profile == ticket@.profile && match next@.step {
                WorkStep::Copy => ticket@.step is Disconnect && end is Done,
                WorkStep::WriteRegistry => ticket@.step is Copy && end is Done,
                WorkStep::References => ticket@.step is WriteRegistry && end is Done,
                WorkStep::DropOld => ticket@.step is References,
                WorkStep::TakeCopyAway => (ticket@.step is Copy || ticket@.step is WriteRegistry)
                    && end is Failed,
                WorkStep::Reconnect { renamed, .. } => if renamed {
                    ticket@.step is DropOld
                } else {
                    ticket@.step is TakeCopyAway
                },
                WorkStep::Remove { account, .. } => end is Done && (
                ticket@.step matches WorkStep::Remove { account: before, .. } && before < account),
                WorkStep::Disconnect => ticket@.step is Remove && end is Done,
                WorkStep::MoveAll => ticket@.step is Disconnect && end is Done,
                WorkStep::EraseLayout => (ticket@.step is Disconnect || ticket@.step is MoveAll)
                    && end == (StepEnd::Done { left: 0 }),
                WorkStep::ClearStart => ticket@.step is EraseLayout && end == (StepEnd::Done {
                    left: 0,
                }),
                WorkStep::EraseSettings => ticket@.step is ClearStart && end == (StepEnd::Done {
                    left: 0,
                }),
                WorkStep::MoveAccount => false,
            },
            // The profile rests whenever something of it is touched.
            r matches WorkNext::Do(next) ==> next@.step is Remove || next@.step is Disconnect || (
            !table@.active.contains(next@.profile) && !table@.stopping.contains(next@.profile)),
            // Which report each end comes from.
            r matches WorkNext::Ended(how) ==> match how {
                WorkEnd::Renamed { references_left, old_left, not_reconnected } => {
                    ||| ticket@.step is WriteRegistry && end is Done && references_left && old_left
                    ||| ticket@.step is References && (references_left <==> end is Failed)
                        && old_left
                    ||| ticket@.step is DropOld && (old_left <==> end is Failed)
                    ||| ticket@.step == (WorkStep::Reconnect { shown: true, renamed: true })
                        && not_reconnected == (end is Failed)
                    ||| ticket@.step == (WorkStep::Reconnect { shown: false, renamed: true })
                        && not_reconnected == (end is Failed)
                },
                WorkEnd::NotRenamed { why, copy_left, not_reconnected } => match ticket@.step {
                    WorkStep::Disconnect => !copy_left && (end is Failed <==> why
                        == WorkHalt::Failed(WorkStep::Disconnect)) && (end is Done
                        <==> not_reconnected),
                    WorkStep::Copy => copy_left && why == (if end is Failed {
                        WorkHalt::Failed(WorkStep::Copy)
                    } else {
                        WorkHalt::NotInactive
                    }),
                    WorkStep::WriteRegistry => copy_left && end is Failed && why
                        == WorkHalt::Failed(WorkStep::WriteRegistry),
                    WorkStep::TakeCopyAway => copy_left <==> end is Failed,
                    WorkStep::Reconnect { renamed, .. } => !renamed && (not_reconnected
                        <==> end is Failed),
                    _ => false,
                },
                WorkEnd::Deleted { .. } => ticket@.step is EraseSettings && end == (StepEnd::Done {
                    left: 0,
                }),
                WorkEnd::DeletedWithAccountsLeft { left, .. } => ticket@.step is EraseSettings
                    && end == (StepEnd::Done { left }) && left > 0,
                WorkEnd::NotDeleted { why, moved } => {
                    &&& match why {
                        WorkHalt::Failed(step) => end is Failed && step == ticket@.step,
                        WorkHalt::NotInactive => end is Done && (table@.active.contains(
                            ticket@.profile,
                        ) || table@.stopping.contains(ticket@.profile)),
                        WorkHalt::TargetStopping => end is Done && ticket@.step is Disconnect
                            && !moved,
                        WorkHalt::AccountsLeft { left } => end == (StepEnd::Done { left }) && left
                            > 0 && !(ticket@.step is Remove),
                    }
                    &&& ticket@.step is MoveAll ==> (moved <==> end is Done)
                },
                WorkEnd::Moved => ticket@.step is MoveAccount && end is Done,
                WorkEnd::NotMoved => ticket@.step is MoveAccount && end is Failed,
                WorkEnd::GivenUp { .. } => false,
            },
    {
        proof {
            use_type_invariant(&*self);
        }
        let given_up = self.given_up;
        let counts = match &self.run {
            Some(run) => ticket.given_up == given_up && ticket.profile.same(run.profile)
                && same_step(ticket.step, run.current()),
            None => false,
        };
        if !counts {
            return WorkNext::NotRunning;
        }
        let mut held = Work { run: None, given_up };
        core::mem::swap(self, &mut held);
        proof {
            use_type_invariant(&held);
        }
        let Some(run) = held.run else {
            return WorkNext::NotRunning;
        };
        let profile = run.profile;
        let task = match run.task {
            Task::Rename(rename) => match rename_done(table, profile, rename, end) {
                Ok(next) => Task::Rename(next),
                Err(how) => return WorkNext::Ended(how),
            },
            Task::Deletion { accounts, plan, at, moved } => {
                match deletion_done(table, profile, &accounts, &plan, at, moved, end) {
                    Ok(moved) => Task::Deletion { accounts, plan, at: at + 1, moved },
                    Err(how) => return WorkNext::Ended(how),
                }
            },
            Task::Move => return WorkNext::Ended(
                if matches!(end, StepEnd::Done { .. }) {
                    WorkEnd::Moved
                } else {
                    WorkEnd::NotMoved
                },
            ),
        };
        WorkNext::Do(self.go_on(Run { profile, task }))
    }

    /// PF-24. Ends the run whose ticket was lost, and answers the step nobody
    /// reported, as [`WorkEnd::GivenUp`]. The lost ticket counts for nothing
    /// from then on: handed in late it is answered
    /// [`WorkNext::NotRunning`], also when another run has begun.
    ///
    /// None when no work runs. None too, and nothing changes, once as many
    /// runs were given up as a `u64` counts, since the lost ticket could
    /// then not be told from a later one.
    pub fn give_up(&mut self) -> (r: Option<WorkEnd>)
        ensures
            ({
                let (after, answer) = spec_work(old(self)@, WorkEvent::GiveUp);
                &&& final(self)@ == after
                &&& answer == match r {
                    Some(end) => WorkAnswer::Ended(end),
                    None => WorkAnswer::NotRunning,
                }
            }),
            r is Some <==> old(self)@.run is Some && old(self)@.given_up < u64::MAX,
            r matches Some(end) ==> {
                &&& end matches WorkEnd::GivenUp { step, .. } && old(self)@.run matches Some(run)
                    && step == spec_current(run)
                &&& final(self)@.run is None
                &&& final(self)@.given_up > old(self)@.given_up
            },
            r is None ==> final(self)@ == old(self)@,
    {
        proof {
            use_type_invariant(&*self);
        }
        let given_up = self.given_up;
        let end = match &self.run {
            Some(run) if given_up < u64::MAX => WorkEnd::GivenUp {
                step: run.current(),
                moved: matches!(run.task, Task::Deletion { moved: true, .. }),
            },
            _ => return None,
        };
        *self = Work { run: None, given_up: given_up + 1 };
        Some(end)
    }
}

/// How many accounts have no fate, against what the list holds.
proof fn lemma_unsettled(accounts: Seq<LeavingAccount>)
    ensures
        spec_unsettled(accounts) <= accounts.len(),
        spec_unsettled(accounts) == 0 <==> forall|i: int|
            0 <= i < accounts.len() ==> !((#[trigger] accounts[i]).fate is Unchosen),
    decreases accounts.len(),
{
    if accounts.len() > 0 {
        let before = accounts.drop_last();
        lemma_unsettled(before);
        assert(forall|i: int| 0 <= i < before.len() ==> #[trigger] accounts[i] == before[i]);
    }
}

/// Where the steps of a deletion stand in its plan.
proof fn lemma_plan(accounts: Seq<LeavingAccount>)
    ensures
        ({
            let removals = spec_removals(accounts);
            let plan = spec_deletion_plan(accounts);
            let k = removals.len() as int;
            let moves = exists|i: int|
                0 <= i < accounts.len() && (#[trigger] accounts[i]).fate is Move;
            let erase = if moves {
                k + 2
            } else {
                k + 1
            };
            &&& plan.len() == erase + 3
            &&& forall|j: int| 0 <= j < k ==> #[trigger] plan[j] == removals[j] && plan[j] is Remove
            &&& plan[k] is Disconnect
            &&& moves ==> plan[k + 1] is MoveAll
            &&& plan[erase] is EraseLayout
            &&& plan[erase + 1] is ClearStart
            &&& plan[erase + 2] is EraseSettings
        }),
{
    lemma_only_removals(accounts);
}

/// The removals of a deletion are nothing but removals.
proof fn lemma_only_removals(accounts: Seq<LeavingAccount>)
    ensures
        forall|j: int|
            0 <= j < spec_removals(accounts).len() ==> #[trigger] spec_removals(
                accounts,
            )[j] is Remove,
    decreases accounts.len(),
{
    if accounts.len() > 0 {
        lemma_only_removals(accounts.drop_last());
    }
}

/// Whether `removals` are the removals of these accounts: each of an account
/// to be removed, with the user's word on it, in the accounts' order, and
/// none missing.
spec fn spec_removals_of(accounts: Seq<LeavingAccount>, removals: Seq<WorkStep>) -> bool {
    &&& forall|j: int|
        0 <= j < removals.len() ==> (#[trigger] removals[j] matches WorkStep::Remove {
            account,
            loss_confirmed,
        } && account < accounts.len() && accounts[account as int].fate is Remove && loss_confirmed
            == accounts[account as int].loss_confirmed)
    &&& forall|i: int, j: int|
        0 <= i < j < removals.len() ==> (#[trigger] removals[i])->account < (
        #[trigger] removals[j])->account
    &&& forall|i: int|
        0 <= i < accounts.len() && (#[trigger] accounts[i]).fate is Remove ==> exists|j: int|
            0 <= j < removals.len() && (#[trigger] removals[j])->account == i
}

/// The removals of a deletion, against what the list holds.
proof fn lemma_removals(accounts: Seq<LeavingAccount>)
    requires
        accounts.len() <= usize::MAX,
    ensures
        spec_removals_of(accounts, spec_removals(accounts)),
    decreases accounts.len(),
{
    if accounts.len() > 0 {
        let before = accounts.drop_last();
        let removals = spec_removals(accounts);
        let earlier = spec_removals(before);
        lemma_removals(before);
        assert forall|i: int|
            0 <= i < accounts.len() && (#[trigger] accounts[i]).fate is Remove implies exists|
            j: int,
        |
            0 <= j < removals.len() && (#[trigger] removals[j])->account == i by {
            if i < before.len() {
                assert(before[i] == accounts[i]);
                let j = choose|j: int|
                    0 <= j < earlier.len() && (#[trigger] earlier[j])->account == i;
                assert(removals[j] == earlier[j]);
            } else {
                assert(removals[removals.len() - 1]->account == i);
            }
        }
    }
}

/// What one more event does: the state before it, the event, the state after
/// it and the answer are one step of [`spec_work`].
proof fn lemma_event(events: Seq<WorkEvent>, n: int)
    requires
        0 <= n < events.len(),
    ensures
        spec_work(spec_state_after(events.take(n)), events[n]) == (
            spec_state_after(events.take(n + 1)),
            spec_answer_at(events, n),
        ),
{
    assert(events.take(n + 1).drop_last() =~= events.take(n));
}

/// What every step of [`spec_work`] keeps, whatever the event.
proof fn lemma_work(state: WorkState, event: WorkEvent)
    ensures
        ({
            let (after, answer) = spec_work(state, event);
            &&& after.given_up >= state.given_up
            &&& answer matches WorkAnswer::Do(ticket) ==> (after.run matches Some(run) && ticket
                == spec_ticket(after.given_up, run) && (state.run is Some <==> event is Done))
            &&& answer is Ended ==> after.run is None && state.run is Some
            &&& !(answer is Do) && !(answer is Ended) ==> after == state
        }),
{
}

/// What a step that is handed out says of the run after it.
proof fn lemma_handed(events: Seq<WorkEvent>, at: int, profile: ProfileRef, step: WorkStep)
    requires
        spec_handed(events, at, profile, step),
    ensures
        spec_state_after(events.take(at + 1)).run matches Some(run) && run.profile == profile
            && spec_current(run) == step,
{
    lemma_event(events, at);
}

/// Whether the event at place `j` reported `step` done for `profile`, and
/// counted.
spec fn spec_report_at(
    events: Seq<WorkEvent>,
    j: int,
    profile: ProfileRef,
    step: WorkStep,
) -> bool {
    !(spec_answer_at(events, j) is NotRunning) && (events[j] matches WorkEvent::Done {
        ticket,
        end,
        ..
    } && ticket.profile == profile && ticket.step == step && end is Done)
}

/// What one more event adds to the steps reported done.
proof fn lemma_reported(events: Seq<WorkEvent>, from: int, to: int)
    requires
        from < to,
    ensures
        forall|profile: ProfileRef, step: WorkStep| #[trigger]
            spec_reported_done(events, from, to, profile, step) <==> spec_reported_done(
                events,
                from,
                to - 1,
                profile,
                step,
            ) || spec_report_at(events, to, profile, step),
{
    assert forall|profile: ProfileRef, step: WorkStep| #[trigger]
        spec_reported_done(events, from, to, profile, step) <==> spec_reported_done(
            events,
            from,
            to - 1,
            profile,
            step,
        ) || spec_report_at(events, to, profile, step) by {
        if spec_report_at(events, to, profile, step) {
            assert(!(spec_answer_at(events, to) is NotRunning));
        }
    }
}

/// What is known of a deletion that is under way after the first `n` events
/// and that the event at place `begun` began: every step before its current
/// one was reported done since, and it knows whether the moves were.
spec fn spec_deletion_so_far(events: Seq<WorkEvent>, begun: int, n: int, run: WorkRun) -> bool {
    &&& run.job matches Job::Deletion(deletion) && {
        let plan = spec_deletion_plan(deletion.accounts);
        &&& spec_one_deletion(events, begun, n - 1, run.profile, deletion.accounts)
        &&& events[begun] matches WorkEvent::BeginDeletion { table, facts, .. }
            && spec_deletion_refusal(false, table, run.profile, facts, deletion.accounts) is None
        &&& deletion.at < plan.len()
        &&& deletion.moved <==> spec_reported_done(
            events,
            begun,
            n - 1,
            run.profile,
            WorkStep::MoveAll,
        )
        &&& forall|j: int|
            0 <= j < deletion.at ==> spec_reported_done(
                events,
                begun,
                n - 1,
                run.profile,
                #[trigger] plan[j],
            )
    }
}

/// Where a deletion that is under way began, and what was reported since.
proof fn lemma_deletion_so_far(events: Seq<WorkEvent>, n: int) -> (begun: int)
    requires
        0 <= n <= events.len(),
        spec_state_after(events.take(n)).run matches Some(run) && run.job is Deletion,
    ensures
        spec_deletion_so_far(events, begun, n, spec_state_after(events.take(n)).run->0),
    decreases n,
{
    hide(spec_deletion_refusal);
    hide(spec_deletion_plan);
    if n == 0 {
        return 0;
    }
    let before = spec_state_after(events.take(n - 1));
    let run = spec_state_after(events.take(n)).run->0;
    lemma_event(events, n - 1);
    lemma_work(before, events[n - 1]);
    if before.run is None {
        if let Job::Deletion(deletion) = run.job {
            lemma_plan(deletion.accounts);
        }
        return n - 1;
    }
    let begun = lemma_deletion_so_far(events, n - 1);
    lemma_reported(events, begun, n - 1);
    begun
}

/// What is known of a rename that is under way after the first `n` events
/// and that the event at place `begun` began: which steps were reported done
/// since, by the step it is at.
spec fn spec_rename_steps(events: Seq<WorkEvent>, begun: int, n: int, run: WorkRun) -> bool {
    &&& run.job matches Job::Rename(rename) && {
        let done = |step: WorkStep| spec_reported_done(events, begun, n - 1, run.profile, step);
        &&& spec_one_rename(events, begun, n - 1, run.profile)
        &&& rename.so_far is Renamed || rename.so_far is NotRenamed
        &&& rename.was is Some <==> spec_table_at(events, begun).active.contains(run.profile)
        &&& rename.was is Some ==> rename.step is Disconnect || done(WorkStep::Disconnect)
        &&& match rename.step {
            WorkStep::Disconnect | WorkStep::Copy | WorkStep::TakeCopyAway => !done(
                WorkStep::WriteRegistry,
            ),
            WorkStep::WriteRegistry => done(WorkStep::Copy) && !done(WorkStep::WriteRegistry),
            WorkStep::References | WorkStep::DropOld => done(WorkStep::Copy) && done(
                WorkStep::WriteRegistry,
            ),
            WorkStep::Reconnect { .. } => true,
            _ => false,
        }
    }
}

/// Where a rename that is under way began, and what was reported since.
proof fn lemma_rename_steps(events: Seq<WorkEvent>, n: int) -> (begun: int)
    requires
        0 <= n <= events.len(),
        spec_state_after(events.take(n)).run matches Some(run) && run.job is Rename,
    ensures
        spec_rename_steps(events, begun, n, spec_state_after(events.take(n)).run->0),
    decreases n,
{
    if n == 0 {
        return 0;
    }
    let before = spec_state_after(events.take(n - 1));
    lemma_event(events, n - 1);
    if before.run is None {
        return n - 1;
    }
    let begun = lemma_rename_steps(events, n - 1);
    lemma_reported(events, begun, n - 1);
    begun
}

/// A run at a step that only a rename has is a rename.
proof fn lemma_a_rename_step_is_a_renames(run: WorkRun, events: Seq<WorkEvent>, n: int)
    requires
        0 <= n <= events.len(),
        spec_state_after(events.take(n)).run == Some(run),
        spec_current(run) is WriteRegistry || spec_current(run) is DropOld || spec_current(
            run,
        ) is TakeCopyAway,
    ensures
        run.job is Rename,
{
    hide(spec_state_after);
    hide(spec_deletion_refusal);
    hide(spec_deletion_plan);

    if let Job::Deletion(deletion) = run.job {
        let _ = lemma_deletion_so_far(events, n);
        lemma_plan(deletion.accounts);
    }
}

/// A run at a step that only a deletion has is a deletion.
proof fn lemma_a_deletion_step_is_a_deletions(run: WorkRun, events: Seq<WorkEvent>, n: int)
    requires
        0 <= n <= events.len(),
        spec_state_after(events.take(n)).run == Some(run),
        spec_current(run) is Remove || spec_current(run) is MoveAll || spec_current(
            run,
        ) is EraseLayout || spec_current(run) is ClearStart || spec_current(run) is EraseSettings,
    ensures
        run.job is Deletion,
{
    if run.job is Rename {
        let _ = lemma_rename_steps(events, n);
    }
}

/// The table and the report a step that erases is handed out on.
proof fn lemma_erased_on_a_report(state: WorkState, event: WorkEvent)
    ensures
        spec_work(state, event).1 matches WorkAnswer::Do(ticket) ==> (ticket.step is EraseLayout
            || ticket.step is ClearStart || ticket.step is EraseSettings) ==> (
        event matches WorkEvent::Done { table, end, .. } && end == (StepEnd::Done { left: 0 })
            && !table.active.contains(ticket.profile) && !table.stopping.contains(ticket.profile)),
{
    if let WorkEvent::BeginDeletion { accounts, .. } = event {
        lemma_plan(accounts);
    }
}

/// What was reported when every step before one that erases was, account by
/// account.
proof fn lemma_reported_before_erasing(
    events: Seq<WorkEvent>,
    begun: int,
    at: int,
    profile: ProfileRef,
    accounts: Seq<LeavingAccount>,
    place: int,
)
    requires
        accounts.len() <= usize::MAX,
        spec_unsettled(accounts) == 0,
        0 <= place < spec_deletion_plan(accounts).len(),
        spec_deletion_plan(accounts)[place] is EraseLayout || spec_deletion_plan(
            accounts,
        )[place] is ClearStart || spec_deletion_plan(accounts)[place] is EraseSettings,
        forall|j: int|
            0 <= j < place ==> spec_reported_done(
                events,
                begun,
                at,
                profile,
                #[trigger] spec_deletion_plan(accounts)[j],
            ),
    ensures
        spec_reported_done(events, begun, at, profile, WorkStep::Disconnect),
        spec_deletion_plan(accounts)[place] is EraseSettings ==> spec_reported_done(
            events,
            begun,
            at,
            profile,
            WorkStep::EraseLayout,
        ) && spec_reported_done(events, begun, at, profile, WorkStep::ClearStart),
        forall|i: int|
            0 <= i < accounts.len() ==> match (#[trigger] accounts[i]).fate {
                AccountFate::Unchosen => false,
                AccountFate::Move(_) => spec_reported_done(
                    events,
                    begun,
                    at,
                    profile,
                    WorkStep::MoveAll,
                ),
                AccountFate::Remove => spec_reported_done(
                    events,
                    begun,
                    at,
                    profile,
                    WorkStep::Remove {
                        account: i as usize,
                        loss_confirmed: accounts[i].loss_confirmed,
                    },
                ),
            },
{
    hide(spec_reported_done);
    let plan = spec_deletion_plan(accounts);
    let removals = spec_removals(accounts);
    let k = removals.len() as int;
    lemma_plan(accounts);
    lemma_removals(accounts);
    lemma_unsettled(accounts);
    assert forall|i: int| 0 <= i < accounts.len() implies match (#[trigger] accounts[i]).fate {
        AccountFate::Unchosen => false,
        AccountFate::Move(_) => spec_reported_done(events, begun, at, profile, WorkStep::MoveAll),
        AccountFate::Remove => spec_reported_done(
            events,
            begun,
            at,
            profile,
            WorkStep::Remove { account: i as usize, loss_confirmed: accounts[i].loss_confirmed },
        ),
    } by {
        if accounts[i].fate is Remove {
            let j = choose|j: int|
                0 <= j < removals.len() && (#[trigger] removals[j])->account == i;
            assert(plan[j] == removals[j]);
        } else if accounts[i].fate is Move {
            assert(plan[k + 1] is MoveAll);
        }
    }
}

/// How many runs were given up only grows.
proof fn lemma_given_up_grows(events: Seq<WorkEvent>, from: int, to: int)
    requires
        0 <= from <= to <= events.len(),
    ensures
        spec_state_after(events.take(from)).given_up <= spec_state_after(events.take(to)).given_up,
    decreases to,
{
    if from < to {
        lemma_given_up_grows(events, from, to - 1);
        lemma_event(events, to - 1);
    }
}

/// How many reports a rename at this step takes at most until it ends.
spec fn spec_reports_left(step: WorkStep) -> nat {
    match step {
        WorkStep::Disconnect => 6,
        WorkStep::Copy => 5,
        WorkStep::WriteRegistry => 4,
        WorkStep::References => 3,
        WorkStep::DropOld | WorkStep::TakeCopyAway => 2,
        _ => 1,
    }
}

/// A rename that is under way ends within the reports it has left.
proof fn lemma_the_story_ends(run: RenameRun, oks: Seq<bool>)
    requires
        run.so_far is Renamed || run.so_far is NotRenamed,
        oks.len() >= spec_reports_left(run.step),
    ensures
        spec_rename_story(run, oks).1 matches Some(end) && (end is Renamed || end is NotRenamed),
    decreases oks.len(),
{
    if let Ok(next) = spec_rename_done(true, run, oks[0]) {
        lemma_the_story_ends(next, oks.drop_first());
    }
}

/// Whether a rename under way at the report `i` of `oks` takes the steps from
/// the `i`th of `steps` on and ends so.
spec fn spec_tells(
    run: RenameRun,
    oks: Seq<bool>,
    steps: Seq<WorkStep>,
    end: WorkEnd,
    i: int,
) -> bool
    decreases oks.len() - i,
{
    &&& 0 <= i < oks.len()
    &&& i < steps.len()
    &&& steps[i] == run.step
    &&& match spec_rename_done(true, run, oks[i]) {
        Ok(next) => spec_tells(next, oks, steps, end, i + 1),
        Err(how) => how == end && i + 1 == steps.len(),
    }
}

/// A whole rename, read off its steps one at a time.
proof fn lemma_told(run: RenameRun, oks: Seq<bool>, steps: Seq<WorkStep>, end: WorkEnd, i: int)
    requires
        spec_tells(run, oks, steps, end, i),
    ensures
        spec_rename_story(run, oks.skip(i)) == (steps.skip(i), Some(end)),
    decreases oks.len() - i,
{
    if let Ok(next) = spec_rename_done(true, run, oks[i]) {
        lemma_told(next, oks, steps, end, i + 1);
        assert(oks.skip(i).drop_first() =~= oks.skip(i + 1));
    }
}

/// A whole rename from its beginning.
proof fn lemma_whole_rename(run: RenameRun, oks: Seq<bool>, steps: Seq<WorkStep>, end: WorkEnd)
    requires
        spec_tells(run, oks, steps, end, 0),
    ensures
        spec_rename_story(run, oks) == (steps, Some(end)),
{
    lemma_told(run, oks, steps, end, 0);
    assert(oks.skip(0) =~= oks);
}

/// PF-18. Whether and how a rename begins, in every phase: `a` is active in
/// the background, `b` is shown, `c` is not active, and `d` is still being
/// disconnected.
pub proof fn lemma_pf18_beginnings_in_values(
    a: ProfileRef,
    b: ProfileRef,
    c: ProfileRef,
    d: ProfileRef,
)
    requires
        seq![a, b, c, d].no_duplicates(),
    ensures
        ({
            let table = Table { active: seq![a, b], stopping: Set::empty().insert(d) };
            let idle = WorkState { run: None, given_up: 7 };
            let asked = |profile: ProfileRef, name_changes: bool, accounts_busy: bool|
                spec_work(
                    idle,
                    WorkEvent::BeginRename {
                        table,
                        profile,
                        facts: RenameFacts { name_changes, accounts_busy },
                    },
                );
            let first = |profile: ProfileRef, step: WorkStep|
                WorkAnswer::Do(Ticket { given_up: 7, profile, step });
            &&& asked(a, true, false).1 == first(a, WorkStep::Disconnect)
            &&& asked(b, true, false).1 == first(b, WorkStep::Disconnect)
            &&& asked(c, true, false).1 == first(c, WorkStep::Copy)
            &&& asked(d, true, false).1 == WorkAnswer::Refused(
                WorkRefusal::Stopping,
            )
            // What is told first, and an account that is being added.
            &&& asked(d, true, true).1 == WorkAnswer::Refused(WorkRefusal::Stopping)
            &&& asked(b, true, true).1 == WorkAnswer::Refused(WorkRefusal::AccountsBusy)
            &&& asked(c, true, true).1 == WorkAnswer::Refused(
                WorkRefusal::AccountsBusy,
            )
            // A label alone.
            &&& asked(a, false, false).1 is LabelOnly
            &&& asked(b, false, true).1 is LabelOnly
            &&& asked(c, false, true).1 is LabelOnly
            &&& asked(d, false, true).1 is LabelOnly
        }),
{
}

/// PF-18 for a whole run. The registry is written only after the copy of the
/// profile was reported done in the same rename, and a profile that was
/// active then was reported disconnected.
pub proof fn lemma_pf18_the_registry_is_written_after_the_copy(
    events: Seq<WorkEvent>,
    at: int,
    profile: ProfileRef,
)
    requires
        spec_handed(events, at, profile, WorkStep::WriteRegistry),
    ensures
        exists|begun: int|
            {
                &&& #[trigger] spec_one_rename(events, begun, at, profile)
                &&& spec_reported_done(events, begun, at, profile, WorkStep::Copy)
                &&& spec_table_at(events, begun).active.contains(profile) ==> spec_reported_done(
                    events,
                    begun,
                    at,
                    profile,
                    WorkStep::Disconnect,
                )
            },
{
    lemma_handed(events, at, profile, WorkStep::WriteRegistry);
    let run = spec_state_after(events.take(at + 1)).run->0;
    lemma_a_rename_step_is_a_renames(run, events, at + 1);
    let _ = lemma_rename_steps(events, at + 1);
}

/// PF-18 for a whole run. The old folder and layout entry are deleted only
/// after the write of the registry was reported done in the same rename, and
/// before it the copy.
pub proof fn lemma_pf18_the_old_goes_after_the_registry_is_written(
    events: Seq<WorkEvent>,
    at: int,
    profile: ProfileRef,
)
    requires
        spec_handed(events, at, profile, WorkStep::DropOld),
    ensures
        exists|begun: int|
            {
                &&& #[trigger] spec_one_rename(events, begun, at, profile)
                &&& spec_reported_done(events, begun, at, profile, WorkStep::Copy)
                &&& spec_reported_done(events, begun, at, profile, WorkStep::WriteRegistry)
            },
{
    lemma_handed(events, at, profile, WorkStep::DropOld);
    let run = spec_state_after(events.take(at + 1)).run->0;
    lemma_a_rename_step_is_a_renames(run, events, at + 1);
    let _ = lemma_rename_steps(events, at + 1);
}

/// PF-18 for a whole run. The copy is taken away only where the registry was
/// not written: in no rename in which its write was reported done.
pub proof fn lemma_pf18_the_copy_goes_only_while_the_registry_names_the_old(
    events: Seq<WorkEvent>,
    at: int,
    profile: ProfileRef,
)
    requires
        spec_handed(events, at, profile, WorkStep::TakeCopyAway),
    ensures
        exists|begun: int|
            {
                &&& #[trigger] spec_one_rename(events, begun, at, profile)
                &&& !spec_reported_done(events, begun, at, profile, WorkStep::WriteRegistry)
            },
{
    lemma_handed(events, at, profile, WorkStep::TakeCopyAway);
    let run = spec_state_after(events.take(at + 1)).run->0;
    lemma_a_rename_step_is_a_renames(run, events, at + 1);
    let _ = lemma_rename_steps(events, at + 1);
}

/// PF-18, PF-21. Whatever was asked before: every step that writes or erases
/// something of the profile, and the one that connects it again, is handed
/// out only while the profile is inactive in the table the shell gave.
pub proof fn lemma_pf18_nothing_is_written_while_the_profile_runs(
    events: Seq<WorkEvent>,
    at: int,
    profile: ProfileRef,
    step: WorkStep,
)
    requires
        spec_handed(events, at, profile, step),
        !(step is Remove),
        !(step is Disconnect),
        !(step is MoveAccount),
    ensures
        spec_phase(spec_table_at(events, at), profile) is Inactive,
{
    if let WorkEvent::BeginDeletion { accounts, .. } = events[at] {
        lemma_plan(accounts);
    }
}

/// How many accounts have no fate, with one account more.
broadcast proof fn lemma_unsettled_push(accounts: Seq<LeavingAccount>, one: LeavingAccount)
    ensures
        #[trigger] spec_unsettled(accounts.push(one)) == spec_unsettled(accounts) + (
        if one.fate is Unchosen {
            1nat
        } else {
            0
        }),
{
    assert(accounts.push(one).drop_last() =~= accounts);
}

/// The removals of a deletion, with one account more.
broadcast proof fn lemma_removals_push(accounts: Seq<LeavingAccount>, one: LeavingAccount)
    ensures
        #[trigger] spec_removals(accounts.push(one)) == (if one.fate is Remove {
            spec_removals(accounts).push(
                WorkStep::Remove {
                    account: accounts.len() as usize,
                    loss_confirmed: one.loss_confirmed,
                },
            )
        } else {
            spec_removals(accounts)
        }),
{
    assert(accounts.push(one).drop_last() =~= accounts);
}

/// PF-19. Which reason is told, where several hold: the profile `p` is still
/// being disconnected in the first table, active in the second and inactive
/// in the third, `a` is another active profile and `s` one that is still
/// being disconnected. Each case mends what the one before was refused for.
pub proof fn lemma_pf19_refusals_in_values(p: ProfileRef, a: ProfileRef, s: ProfileRef)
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
            let facts = |is_default: bool, extended: bool, accounts_busy: bool|
                DeletionFacts { is_default, extended, accounts_busy };
            let with = |fate: AccountFate, keys_at_stake: bool, loss_confirmed: bool|
                LeavingAccount { fate, keys_at_stake, loss_confirmed };
            let open = with(AccountFate::Unchosen, true, false);
            let gone = with(AccountFate::Remove, false, false);
            let lost = with(AccountFate::Remove, true, false);
            let told = with(AccountFate::Remove, true, true);
            let here = with(AccountFate::Move(p), true, false);
            let late = with(AccountFate::Move(s), true, false);
            let away = with(AccountFate::Move(a), true, false);
            let all = seq![open, lost, here, late, open];
            let fine = facts(false, false, false);
            // Everything is wrong at once.
            &&& spec_deletion_refusal(true, stops, p, facts(true, true, true), all) == Some(
                WorkRefusal::Busy,
            )
            &&& spec_deletion_refusal(false, stops, p, facts(true, true, true), all) == Some(
                WorkRefusal::IsDefault,
            )
            &&& spec_deletion_refusal(false, stops, p, facts(false, true, true), all) == Some(
                WorkRefusal::Extended,
            )
            &&& spec_deletion_refusal(false, stops, p, facts(false, false, true), all) == Some(
                WorkRefusal::Stopping,
            )
            &&& spec_deletion_refusal(false, rests, p, facts(false, false, true), all) == Some(
                WorkRefusal::AccountsBusy,
            )
            &&& spec_deletion_refusal(false, rests, p, fine, all) == Some(
                WorkRefusal::Unsettled { left: 2 },
            )
            &&& spec_deletion_refusal(false, rests, p, fine, seq![here, late, lost]) == Some(
                WorkRefusal::NotConnected,
            )
            &&& spec_deletion_refusal(false, runs, p, fine, seq![lost, late, here]) == Some(
                WorkRefusal::MoveToItself,
            )
            &&& spec_deletion_refusal(false, runs, p, fine, seq![lost, late, away]) == Some(
                WorkRefusal::MoveToStopping,
            )
            &&& spec_deletion_refusal(false, runs, p, fine, seq![away, lost]) == Some(
                WorkRefusal::KeyLossUnconfirmed,
            )
            // The word on one account is not the word on the other.
            &&& spec_deletion_refusal(false, runs, p, fine, seq![told, lost]) == Some(
                WorkRefusal::KeyLossUnconfirmed,
            )
            // And nothing is wrong any more.
            &&& spec_deletion_refusal(false, runs, p, fine, seq![away, told, told]) is None
            &&& spec_deletion_refusal(
                false,
                runs,
                p,
                fine,
                seq![away, gone],
            ) is None
            // A profile that is not connected: with moves alone, though the
            // keys of what moves are marked, and without accounts.
            &&& spec_deletion_refusal(false, rests, p, fine, seq![away, away]) is None
            &&& spec_deletion_refusal(
                false,
                rests,
                p,
                fine,
                seq![],
            ) is None
            // No account that is to be signed out can be when the profile is
            // not connected, whatever was confirmed.
            &&& spec_deletion_refusal(false, rests, p, fine, seq![told]) == Some(
                WorkRefusal::NotConnected,
            )
        }),
{
    broadcast use lemma_unsettled_push;

    let with = |fate: AccountFate, keys_at_stake: bool, loss_confirmed: bool|
        LeavingAccount { fate, keys_at_stake, loss_confirmed };
    let open = with(AccountFate::Unchosen, true, false);
    let gone = with(AccountFate::Remove, false, false);
    let lost = with(AccountFate::Remove, true, false);
    let told = with(AccountFate::Remove, true, true);
    let here = with(AccountFate::Move(p), true, false);
    let late = with(AccountFate::Move(s), true, false);
    let away = with(AccountFate::Move(a), true, false);
    let none = Seq::<LeavingAccount>::empty();
    assert(seq![open, lost, here, late, open] =~= none.push(open).push(lost).push(here).push(
        late,
    ).push(open));
    assert(seq![here, late, lost] =~= none.push(here).push(late).push(lost));
    assert(seq![lost, late, here] =~= none.push(lost).push(late).push(here));
    assert(seq![lost, late, away] =~= none.push(lost).push(late).push(away));
    assert(seq![away, lost] =~= none.push(away).push(lost));
    assert(seq![told, lost] =~= none.push(told).push(lost));
    assert(seq![away, told, told] =~= none.push(away).push(told).push(told));
    assert(seq![away, gone] =~= none.push(away).push(gone));
    assert(seq![away, away] =~= none.push(away).push(away));
}

/// PF-19. Every move of a deletion that begins is one that
/// [`Profiles::move_account`] allows then (PF-12).
pub proof fn lemma_pf19_a_deletion_only_makes_moves_that_are_allowed(
    t: Table,
    p: ProfileRef,
    facts: DeletionFacts,
    accounts: Seq<LeavingAccount>,
    i: int,
    to: ProfileRef,
)
    requires
        spec_deletion_refusal(false, t, p, facts, accounts) is None,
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
            let with = |fate: AccountFate, keys_at_stake: bool, loss_confirmed: bool|
                LeavingAccount { fate, keys_at_stake, loss_confirmed };
            let to_a = with(AccountFate::Move(a), true, false);
            let to_b = with(AccountFate::Move(b), false, false);
            let told = with(AccountFate::Remove, true, true);
            let gone = with(AccountFate::Remove, false, false);
            // Two removals between two moves.
            &&& spec_deletion_plan(seq![to_a, told, to_b, gone]) == seq![
                WorkStep::Remove { account: 1, loss_confirmed: true },
                WorkStep::Remove { account: 3, loss_confirmed: false },
                WorkStep::Disconnect,
                WorkStep::MoveAll,
                WorkStep::EraseLayout,
                WorkStep::ClearStart,
                WorkStep::EraseSettings,
            ]
            // Removals alone, moves alone, and no account.
            &&& spec_deletion_plan(seq![gone, told]) == seq![
                WorkStep::Remove { account: 0, loss_confirmed: false },
                WorkStep::Remove { account: 1, loss_confirmed: true },
                WorkStep::Disconnect,
                WorkStep::EraseLayout,
                WorkStep::ClearStart,
                WorkStep::EraseSettings,
            ]
            &&& spec_deletion_plan(seq![to_b, to_a]) == seq![
                WorkStep::Disconnect,
                WorkStep::MoveAll,
                WorkStep::EraseLayout,
                WorkStep::ClearStart,
                WorkStep::EraseSettings,
            ]
            &&& spec_deletion_plan(seq![]) == seq![
                WorkStep::Disconnect,
                WorkStep::EraseLayout,
                WorkStep::ClearStart,
                WorkStep::EraseSettings,
            ]
        }),
{
    broadcast use lemma_removals_push;

    let with = |fate: AccountFate, keys_at_stake: bool, loss_confirmed: bool|
        LeavingAccount { fate, keys_at_stake, loss_confirmed };
    let to_a = with(AccountFate::Move(a), true, false);
    let to_b = with(AccountFate::Move(b), false, false);
    let told = with(AccountFate::Remove, true, true);
    let gone = with(AccountFate::Remove, false, false);
    let none = Seq::<LeavingAccount>::empty();
    let mixed = seq![to_a, told, to_b, gone];
    assert(mixed =~= none.push(to_a).push(told).push(to_b).push(gone));
    assert(spec_deletion_plan(mixed) =~= seq![
        WorkStep::Remove { account: 1, loss_confirmed: true },
        WorkStep::Remove { account: 3, loss_confirmed: false },
        WorkStep::Disconnect,
        WorkStep::MoveAll,
        WorkStep::EraseLayout,
        WorkStep::ClearStart,
        WorkStep::EraseSettings,
    ]);
    let removed = seq![gone, told];
    assert(removed =~= none.push(gone).push(told));
    assert(spec_deletion_plan(removed) =~= seq![
        WorkStep::Remove { account: 0, loss_confirmed: false },
        WorkStep::Remove { account: 1, loss_confirmed: true },
        WorkStep::Disconnect,
        WorkStep::EraseLayout,
        WorkStep::ClearStart,
        WorkStep::EraseSettings,
    ]);
    let moved = seq![to_b, to_a];
    assert(moved =~= none.push(to_b).push(to_a));
    assert(spec_deletion_plan(moved) =~= seq![
        WorkStep::Disconnect,
        WorkStep::MoveAll,
        WorkStep::EraseLayout,
        WorkStep::ClearStart,
        WorkStep::EraseSettings,
    ]);
    assert(spec_deletion_plan(seq![]) =~= seq![
        WorkStep::Disconnect,
        WorkStep::EraseLayout,
        WorkStep::ClearStart,
        WorkStep::EraseSettings,
    ]);
}

/// PF-20 for a whole run: whatever is asked and reported meanwhile, a step of
/// a deletion is handed out only by the run of its own profile, and only
/// after every step that stands before it in the plan of that run was
/// reported done.
pub proof fn lemma_pf20_a_step_comes_after_those_before_it(
    events: Seq<WorkEvent>,
    at: int,
    profile: ProfileRef,
    step: WorkStep,
)
    requires
        spec_handed(events, at, profile, step),
        step is Remove || step is MoveAll || step is EraseLayout || step is ClearStart
            || step is EraseSettings,
    ensures
        exists|begun: int, accounts: Seq<LeavingAccount>, place: int| #[trigger]
            spec_step_due(events, begun, at, profile, accounts, step, place),
{
    lemma_handed(events, at, profile, step);
    let run = spec_state_after(events.take(at + 1)).run->0;
    lemma_a_deletion_step_is_a_deletions(run, events, at + 1);
    let begun = lemma_deletion_so_far(events, at + 1);
    let deletion = run.job->Deletion_0;
    let accounts = deletion.accounts;
    assert(spec_step_due(events, begun, at, profile, accounts, step, deletion.at as int));
}

/// PF-21 for a whole run, without the plan: when anything of a profile is to
/// be erased, there was one run for it, begun with a fate for every account;
/// each account to be removed was reported removed in that run, those that
/// move were reported moved if there is one, the profile was reported
/// disconnected and is inactive, and the report the step answers says that
/// the registry names no account of the profile. The settings go only after
/// the layout and the start profile.
pub proof fn lemma_pf21_nothing_is_erased_before_every_account_has_left(
    events: Seq<WorkEvent>,
    at: int,
    profile: ProfileRef,
    step: WorkStep,
)
    requires
        spec_handed(events, at, profile, step),
        step is EraseLayout || step is ClearStart || step is EraseSettings,
        forall|i: int|
            0 <= i < events.len() ==> (#[trigger] events[i] matches WorkEvent::BeginDeletion {
                accounts,
                ..
            } ==> accounts.len() <= usize::MAX),
    ensures
        events[at] matches WorkEvent::Done { table, end, .. } && end == (StepEnd::Done { left: 0 })
            && !table.active.contains(profile) && !table.stopping.contains(profile),
        exists|begun: int, accounts: Seq<LeavingAccount>|
            {
                &&& #[trigger] spec_one_deletion(events, begun, at, profile, accounts)
                &&& spec_reported_done(events, begun, at, profile, WorkStep::Disconnect)
                &&& step is EraseSettings ==> spec_reported_done(
                    events,
                    begun,
                    at,
                    profile,
                    WorkStep::EraseLayout,
                ) && spec_reported_done(events, begun, at, profile, WorkStep::ClearStart)
                &&& forall|i: int|
                    0 <= i < accounts.len() ==> match (#[trigger] accounts[i]).fate {
                        AccountFate::Unchosen => false,
                        AccountFate::Move(_) => spec_reported_done(
                            events,
                            begun,
                            at,
                            profile,
                            WorkStep::MoveAll,
                        ),
                        AccountFate::Remove => spec_reported_done(
                            events,
                            begun,
                            at,
                            profile,
                            WorkStep::Remove {
                                account: i as usize,
                                loss_confirmed: accounts[i].loss_confirmed,
                            },
                        ),
                    }
            },
{
    hide(spec_work);
    hide(spec_state_after);
    hide(spec_answer_at);
    lemma_handed(events, at, profile, step);
    let run = spec_state_after(events.take(at + 1)).run->0;
    lemma_a_deletion_step_is_a_deletions(run, events, at + 1);
    lemma_erased_on_a_report(spec_state_after(events.take(at)), events[at]);
    lemma_event(events, at);
    let begun = lemma_deletion_so_far(events, at + 1);
    let deletion = run.job->Deletion_0;
    lemma_reported_before_erasing(
        events,
        begun,
        at,
        profile,
        deletion.accounts,
        deletion.at as int,
    );
}

/// PF-21 for a whole run: when the accounts of a deletion are to be moved,
/// PF-12 allows each of those moves at that moment, and without stopping the
/// account first.
pub proof fn lemma_pf21_the_moves_are_allowed_when_they_are_made(
    events: Seq<WorkEvent>,
    at: int,
    profile: ProfileRef,
)
    requires
        spec_handed(events, at, profile, WorkStep::MoveAll),
    ensures
        exists|begun: int, accounts: Seq<LeavingAccount>|
            {
                &&& #[trigger] spec_one_deletion(events, begun, at, profile, accounts)
                &&& forall|i: int, to: ProfileRef|
                    0 <= i < accounts.len() && #[trigger] accounts[i].fate == AccountFate::Move(to)
                        ==> #[trigger] spec_move(spec_table_at(events, at), profile, to) == (
                    super::MoveStep::Go {
                        stop: false,
                        start: spec_table_at(events, at).active.contains(to),
                    })
            },
{
    lemma_handed(events, at, profile, WorkStep::MoveAll);
    let run = spec_state_after(events.take(at + 1)).run->0;
    lemma_a_deletion_step_is_a_deletions(run, events, at + 1);
    let begun = lemma_deletion_so_far(events, at + 1);
    let deletion = run.job->Deletion_0;
    let accounts = deletion.accounts;
    lemma_event(events, at);
    lemma_plan(accounts);
    assert(spec_one_deletion(events, begun, at, profile, accounts));
}

/// PF-21 for a whole run: the end of a deletion says that accounts were moved
/// exactly when their move was reported done in that run, however it ended.
pub proof fn lemma_pf21_the_end_says_whether_accounts_were_moved(
    events: Seq<WorkEvent>,
    at: int,
    said: bool,
)
    requires
        0 <= at < events.len(),
        spec_answer_at(events, at) matches WorkAnswer::Ended(end) && match end {
            WorkEnd::Deleted { moved } => said == moved,
            WorkEnd::DeletedWithAccountsLeft { moved, .. } => said == moved,
            WorkEnd::NotDeleted { moved, .. } => said == moved,
            _ => false,
        },
    ensures
        exists|begun: int, profile: ProfileRef, accounts: Seq<LeavingAccount>|
            {
                &&& #[trigger] spec_one_deletion(events, begun, at - 1, profile, accounts)
                &&& said <==> spec_reported_done(events, begun, at, profile, WorkStep::MoveAll)
            },
{
    let run = spec_state_after(events.take(at)).run->0;
    if run.job is Rename {
        let _ = lemma_rename_steps(events, at);
    }
    let _ = lemma_deletion_so_far(events, at);
}

/// PF-21. A deletion in values: one account is removed and one moved, step by
/// step, with what each report answers. `rests` has the profile `p` inactive,
/// `runs` active, and `late` the target `a` still being disconnected.
pub proof fn lemma_pf21_a_run_in_values(p: ProfileRef, a: ProfileRef)
    requires
        p != a,
    ensures
        ({
            let accounts = seq![
                LeavingAccount {
                    fate: AccountFate::Remove,
                    keys_at_stake: true,
                    loss_confirmed: true,
                },
                LeavingAccount {
                    fate: AccountFate::Move(a),
                    keys_at_stake: false,
                    loss_confirmed: false,
                },
            ];
            let none = Set::<ProfileRef>::empty();
            let rests = Table { active: seq![a], stopping: none };
            let runs = Table { active: seq![p, a], stopping: none };
            let late = Table { active: seq![], stopping: none.insert(a) };
            let run = |at: nat, moved: bool| DeletionRun { accounts, at, moved };
            let after = |t: Table, at: nat, moved: bool, end: StepEnd|
                spec_deletion_done(t, p, run(at, moved), end);
            let left = |left: usize| StepEnd::Done { left };
            let stopped = |why: WorkHalt, moved: bool|
                Err::<DeletionRun, WorkEnd>(WorkEnd::NotDeleted { why, moved });
            // The whole run. An account that is left ends nothing before
            // something is to be erased.
            &&& after(runs, 0, false, left(1)) == Ok::<DeletionRun, WorkEnd>(run(1, false))
            &&& after(rests, 1, false, left(1)) == Ok::<DeletionRun, WorkEnd>(run(2, false))
            &&& after(rests, 2, false, left(0)) == Ok::<DeletionRun, WorkEnd>(run(3, true))
            &&& after(rests, 3, true, left(0)) == Ok::<DeletionRun, WorkEnd>(run(4, true))
            &&& after(rests, 4, true, left(0)) == Ok::<DeletionRun, WorkEnd>(run(5, true))
            &&& after(rests, 5, true, left(0)) == Err::<DeletionRun, WorkEnd>(
                WorkEnd::Deleted { moved: true },
            )
            // An account that came in meanwhile keeps what is not erased yet,
            // and is told of when nothing is left to keep.
            &&& after(rests, 2, false, left(1)) == stopped(WorkHalt::AccountsLeft { left: 1 }, true)
            &&& after(rests, 3, true, left(1)) == stopped(WorkHalt::AccountsLeft { left: 1 }, true)
            &&& after(rests, 4, true, left(2)) == stopped(WorkHalt::AccountsLeft { left: 2 }, true)
            &&& after(rests, 5, true, left(2)) == Err::<DeletionRun, WorkEnd>(
                WorkEnd::DeletedWithAccountsLeft { left: 2, moved: true },
            )
            // A profile that runs, or a target that stops.
            &&& after(runs, 1, false, left(1)) == stopped(WorkHalt::NotInactive, false)
            &&& after(runs, 2, false, left(0)) == stopped(WorkHalt::NotInactive, true)
            &&& after(late, 1, false, left(1)) == stopped(WorkHalt::TargetStopping, false)
            &&& after(late, 2, false, left(0)) == Ok::<DeletionRun, WorkEnd>(
                run(3, true),
            )
            // Each step's failure, and whether the account was moved.
            &&& after(runs, 0, false, StepEnd::Failed) == stopped(
                WorkHalt::Failed(WorkStep::Remove { account: 0, loss_confirmed: true }),
                false,
            )
            &&& after(runs, 1, false, StepEnd::Failed) == stopped(
                WorkHalt::Failed(WorkStep::Disconnect),
                false,
            )
            &&& after(rests, 2, false, StepEnd::Failed) == stopped(
                WorkHalt::Failed(WorkStep::MoveAll),
                false,
            )
            &&& after(rests, 3, true, StepEnd::Failed) == stopped(
                WorkHalt::Failed(WorkStep::EraseLayout),
                true,
            )
            &&& after(rests, 4, true, StepEnd::Failed) == stopped(
                WorkHalt::Failed(WorkStep::ClearStart),
                true,
            )
            &&& after(rests, 5, true, StepEnd::Failed) == stopped(
                WorkHalt::Failed(WorkStep::EraseSettings),
                true,
            )
        }),
{
    broadcast use lemma_removals_push;

    let accounts = seq![
        LeavingAccount { fate: AccountFate::Remove, keys_at_stake: true, loss_confirmed: true },
        LeavingAccount { fate: AccountFate::Move(a), keys_at_stake: false, loss_confirmed: false },
    ];
    assert(accounts =~= Seq::empty().push(accounts[0]).push(accounts[1]));
    assert(spec_deletion_plan(accounts) =~= seq![
        WorkStep::Remove { account: 0, loss_confirmed: true },
        WorkStep::Disconnect,
        WorkStep::MoveAll,
        WorkStep::EraseLayout,
        WorkStep::ClearStart,
        WorkStep::EraseSettings,
    ]);
}

/// PF-22. One piece of work at a time: while one runs nothing begins, for its
/// own profile or for another, not even a new label, and nothing changes; a
/// ticket counts exactly when it is the run's own; a run that goes on is on
/// the same profile and of the same kind; and where none runs no ticket
/// counts.
pub proof fn lemma_pf22_one_piece_of_work_at_a_time(
    run: WorkRun,
    given_up: nat,
    t: Table,
    p: ProfileRef,
    q: ProfileRef,
    names: RenameFacts,
    facts: DeletionFacts,
    accounts: Seq<LeavingAccount>,
    busy: bool,
    ticket: Ticket,
    end: StepEnd,
)
    ensures
        ({
            let state = WorkState { run: Some(run), given_up };
            let idle = WorkState { run: None, given_up };
            let refused = (state, WorkAnswer::Refused(WorkRefusal::Busy));
            let done = WorkEvent::Done { table: t, ticket, end };
            &&& spec_work(state, WorkEvent::BeginRename { table: t, profile: p, facts: names })
                == refused
            &&& spec_work(state, WorkEvent::BeginDeletion { table: t, profile: p, facts, accounts })
                == refused
            &&& spec_work(
                state,
                WorkEvent::BeginMove { table: t, from: p, to: q, accounts_busy: busy },
            ) == refused
            &&& spec_work(state, done).1 is NotRunning <==> !(ticket.given_up == given_up
                && ticket.profile == run.profile && ticket.step == spec_current(run))
            &&& spec_work(state, done).1 is NotRunning ==> spec_work(state, done).0 == state
            &&& spec_work(state, done).0.run matches Some(next) ==> next.profile == run.profile
                && match (run.job, next.job) {
                (Job::Rename(old), Job::Rename(new)) => new.was == old.was,
                (Job::Deletion(old), Job::Deletion(new)) => new.accounts == old.accounts,
                (Job::Move, Job::Move) => true,
                _ => false,
            }
            &&& spec_work(idle, done) == (idle, WorkAnswer::NotRunning)
        }),
{
}

/// PF-22. The move of an account begins exactly when PF-12 allows it, no work
/// runs and no account is busy; it is one step, and its end is the move's.
pub proof fn lemma_pf22_a_move_in_values(t: Table, from: ProfileRef, to: ProfileRef, left: usize)
    ensures
        ({
            let idle = WorkState { run: None, given_up: 3 };
            let ask = |accounts_busy: bool|
                spec_work(idle, WorkEvent::BeginMove { table: t, from, to, accounts_busy });
            let ticket = Ticket { given_up: 3, profile: from, step: WorkStep::MoveAccount };
            let told = |end: StepEnd|
                spec_work(ask(false).0, WorkEvent::Done { table: t, ticket, end });
            &&& ask(true).1 is Refused
            &&& spec_move(t, from, to) is Refused ==> ask(false).1 is Refused
            &&& spec_move(t, from, to) is Go ==> {
                &&& ask(false).1 == WorkAnswer::Do(ticket)
                &&& told(StepEnd::Done { left }) == (idle, WorkAnswer::Ended(WorkEnd::Moved))
                &&& told(StepEnd::Failed) == (idle, WorkAnswer::Ended(WorkEnd::NotMoved))
            }
        }),
{
}

/// PF-23. Whole renames in values: the steps handed out and the end, by what
/// was reported of each step in turn. The profile was the one shown, was in
/// the background, or was not connected.
pub proof fn lemma_pf23_renames_in_values(p: ProfileRef, a: ProfileRef)
    requires
        p != a,
    ensures
        ({
            let shown = spec_rename_begun(Table { active: seq![a, p], stopping: Set::empty() }, p);
            let behind = spec_rename_begun(Table { active: seq![p, a], stopping: Set::empty() }, p);
            let rests = spec_rename_begun(Table { active: seq![a], stopping: Set::empty() }, p);
            let renamed = |references_left: bool, old_left: bool, not_reconnected: bool|
                Some(WorkEnd::Renamed { references_left, old_left, not_reconnected });
            let kept = |step: WorkStep, copy_left: bool, not_reconnected: bool|
                Some(
                    WorkEnd::NotRenamed { why: WorkHalt::Failed(step), copy_left, not_reconnected },
                );
            let stop = WorkStep::Disconnect;
            let copy = WorkStep::Copy;
            let write = WorkStep::WriteRegistry;
            let refer = WorkStep::References;
            let drop = WorkStep::DropOld;
            let undo = WorkStep::TakeCopyAway;
            let new = WorkStep::Reconnect { shown: true, renamed: true };
            let old = WorkStep::Reconnect { shown: true, renamed: false };
            let whole = seq![stop, copy, write, refer, drop, new];
            // All goes well.
            &&& spec_rename_story(shown, seq![true, true, true, true, true, true]) == (
                whole,
                renamed(false, false, false),
            )
            &&& spec_rename_story(behind, seq![true, true, true, true, true, true]) == (
                seq![
                    stop,
                    copy,
                    write,
                    refer,
                    drop,
                    WorkStep::Reconnect { shown: false, renamed: true },
                ],
                renamed(false, false, false),
            )
            &&& spec_rename_story(rests, seq![true, true, true, true]) == (
                seq![copy, write, refer, drop],
                renamed(false, false, false),
            )
            // Something is left behind, and the rename goes on.
            &&& spec_rename_story(shown, seq![true, true, true, false, true, true]) == (
                whole,
                renamed(true, false, false),
            )
            &&& spec_rename_story(shown, seq![true, true, true, true, false, true]) == (
                whole,
                renamed(false, true, false),
            )
            &&& spec_rename_story(shown, seq![true, true, true, false, false, false]) == (
                whole,
                renamed(true, true, true),
            )
            &&& spec_rename_story(rests, seq![true, true, false, false]) == (
                seq![copy, write, refer, drop],
                renamed(true, true, false),
            )
            // It fails before anything changed.
            &&& spec_rename_story(shown, seq![false]) == (
                seq![stop],
                kept(stop, false, false),
            )
            // It fails before the registry is written.
            &&& spec_rename_story(shown, seq![true, false, true, true]) == (
                seq![stop, copy, undo, old],
                kept(copy, false, false),
            )
            &&& spec_rename_story(shown, seq![true, true, false, true, true]) == (
                seq![stop, copy, write, undo, old],
                kept(write, false, false),
            )
            &&& spec_rename_story(behind, seq![true, false, false, true]) == (
                seq![stop, copy, undo, WorkStep::Reconnect { shown: false, renamed: false }],
                kept(copy, true, false),
            )
            &&& spec_rename_story(shown, seq![true, true, false, true, false]) == (
                seq![stop, copy, write, undo, old],
                kept(write, false, true),
            )
            &&& spec_rename_story(rests, seq![false, true]) == (
                seq![copy, undo],
                kept(copy, false, false),
            )
            &&& spec_rename_story(rests, seq![true, false, false]) == (
                seq![copy, write, undo],
                kept(write, true, false),
            )
        }),
{
    reveal_with_fuel(spec_tells, 7);
    let shown = spec_rename_begun(Table { active: seq![a, p], stopping: Set::empty() }, p);
    let behind = spec_rename_begun(Table { active: seq![p, a], stopping: Set::empty() }, p);
    let rests = spec_rename_begun(Table { active: seq![a], stopping: Set::empty() }, p);
    let renamed = |references_left: bool, old_left: bool, not_reconnected: bool|
        WorkEnd::Renamed { references_left, old_left, not_reconnected };
    let kept = |step: WorkStep, copy_left: bool, not_reconnected: bool|
        WorkEnd::NotRenamed { why: WorkHalt::Failed(step), copy_left, not_reconnected };
    let stop = WorkStep::Disconnect;
    let copy = WorkStep::Copy;
    let write = WorkStep::WriteRegistry;
    let refer = WorkStep::References;
    let drop = WorkStep::DropOld;
    let undo = WorkStep::TakeCopyAway;
    let new = WorkStep::Reconnect { shown: true, renamed: true };
    let old = WorkStep::Reconnect { shown: true, renamed: false };
    let whole = seq![stop, copy, write, refer, drop, new];
    let quiet = seq![
        stop,
        copy,
        write,
        refer,
        drop,
        WorkStep::Reconnect { shown: false, renamed: true },
    ];
    lemma_whole_rename(
        shown,
        seq![true, true, true, true, true, true],
        whole,
        renamed(false, false, false),
    );
    lemma_whole_rename(
        behind,
        seq![true, true, true, true, true, true],
        quiet,
        renamed(false, false, false),
    );
    lemma_whole_rename(
        rests,
        seq![true, true, true, true],
        seq![copy, write, refer, drop],
        renamed(false, false, false),
    );
    lemma_whole_rename(
        shown,
        seq![true, true, true, false, true, true],
        whole,
        renamed(true, false, false),
    );
    lemma_whole_rename(
        shown,
        seq![true, true, true, true, false, true],
        whole,
        renamed(false, true, false),
    );
    lemma_whole_rename(
        shown,
        seq![true, true, true, false, false, false],
        whole,
        renamed(true, true, true),
    );
    lemma_whole_rename(
        rests,
        seq![true, true, false, false],
        seq![copy, write, refer, drop],
        renamed(true, true, false),
    );
    lemma_whole_rename(
        shown,
        seq![true, false, true, true],
        seq![stop, copy, undo, old],
        kept(copy, false, false),
    );
    lemma_whole_rename(
        shown,
        seq![true, true, false, true, true],
        seq![stop, copy, write, undo, old],
        kept(write, false, false),
    );
    lemma_whole_rename(
        behind,
        seq![true, false, false, true],
        seq![stop, copy, undo, WorkStep::Reconnect { shown: false, renamed: false }],
        kept(copy, true, false),
    );
    lemma_whole_rename(
        shown,
        seq![true, true, false, true, false],
        seq![stop, copy, write, undo, old],
        kept(write, false, true),
    );
    lemma_whole_rename(rests, seq![false, true], seq![copy, undo], kept(copy, false, false));
    lemma_whole_rename(
        rests,
        seq![true, false, false],
        seq![copy, write, undo],
        kept(write, true, false),
    );
}

/// PF-23. Where a rename ends when the profile is not at rest before a step,
/// every step but the last reported done: nothing further is touched, and
/// what was begun counts as left behind.
pub proof fn lemma_pf23_a_profile_that_runs_ends_the_rename(t: Table, p: ProfileRef)
    requires
        t.wf(),
        t.active.contains(p),
    ensures
        ({
            let first = spec_rename_begun(t, p);
            let second = spec_rename_done(true, first, true)->Ok_0;
            let third = spec_rename_done(true, second, true)->Ok_0;
            let fourth = spec_rename_done(true, third, true)->Ok_0;
            let fifth = spec_rename_done(true, fourth, true)->Ok_0;
            let why = WorkHalt::NotInactive;
            let ends = |run: RenameRun, ok: bool, end: WorkEnd|
                spec_rename_done(false, run, ok) == Err::<RenameRun, WorkEnd>(end);
            // Before the copy, the registry, the references, the old folder,
            // and the reconnect.
            &&& ends(
                first,
                true,
                WorkEnd::NotRenamed { why, copy_left: false, not_reconnected: true },
            )
            &&& ends(
                second,
                true,
                WorkEnd::NotRenamed { why, copy_left: true, not_reconnected: true },
            )
            &&& ends(
                third,
                true,
                WorkEnd::Renamed { references_left: true, old_left: true, not_reconnected: true },
            )
            &&& ends(
                fourth,
                true,
                WorkEnd::Renamed { references_left: false, old_left: true, not_reconnected: true },
            )
            &&& ends(
                fifth,
                true,
                WorkEnd::Renamed { references_left: false, old_left: false, not_reconnected: true },
            )
            // Before a copy that failed is taken away.
            &&& ends(
                second,
                false,
                WorkEnd::NotRenamed {
                    why: WorkHalt::Failed(WorkStep::Copy),
                    copy_left: true,
                    not_reconnected: true,
                },
            )
        }),
{
}

/// PF-23. Every rename ends: after six reports at the latest there is an end,
/// whatever they were, and it says whether the profile is renamed.
pub proof fn lemma_pf23_every_rename_ends(t: Table, p: ProfileRef, oks: Seq<bool>)
    requires
        oks.len() >= 6,
    ensures
        spec_rename_story(spec_rename_begun(t, p), oks).1 matches Some(end) && (end is Renamed
            || end is NotRenamed),
{
    lemma_the_story_ends(spec_rename_begun(t, p), oks);
}

/// PF-24. A ticket that was out when its run was given up counts for nothing
/// ever after, whatever has begun since: the report is answered
/// `NotRunning`, and nothing changes.
pub proof fn lemma_pf24_a_lost_ticket_counts_for_nothing(
    events: Seq<WorkEvent>,
    out: int,
    given_up: int,
    late: int,
    ticket: Ticket,
)
    requires
        0 <= out < given_up < late < events.len(),
        spec_answer_at(events, out) == WorkAnswer::Do(ticket),
        events[given_up] is GiveUp,
        spec_answer_at(events, given_up) is Ended,
        events[late] matches WorkEvent::Done { ticket: t, .. } && t == ticket,
    ensures
        spec_answer_at(events, late) is NotRunning,
        spec_state_after(events.take(late + 1)) == spec_state_after(events.take(late)),
{
    lemma_event(events, out);
    lemma_given_up_grows(events, out + 1, given_up);
    lemma_event(events, given_up);
    lemma_given_up_grows(events, given_up + 1, late);
    lemma_event(events, late);
}

} // verus!
