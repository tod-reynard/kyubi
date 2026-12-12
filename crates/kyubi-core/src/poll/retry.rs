// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! When the account's actor asks `/relations` again for a poll whose
//! back-fill failed, and how often.
//!
//! Properties PL-20 to PL-28 of component 26 of
//! [verification.md](../../../../docs/verification.md). A vote is refused
//! for a poll whose back-fill failed (PL-18), so without a retry the poll
//! takes no vote until its room's polls are dropped and kept again. The
//! actor keeps one [`BackfillWatch`] a poll and steps it (D18):
//!
//! - [`BackfillWatch::begun`] when it starts the poll's first back-fill;
//! - [`BackfillWatch::ended`] when a back-fill it started ends, with the
//!   number that back-fill was started under and a seed it draws then. The
//!   answer may be a wait: the actor arms one timer for it;
//! - [`BackfillWatch::due`] when that timer fires, with the failure the
//!   wait named;
//! - [`BackfillWatch::voted`] when the user toggles an answer of the poll.
//!
//! It steps the watch at no other time: not when sync resumes, and not on a
//! frame. A step that answers `true` asks for one back-fill, which the actor
//! starts under [`BackfillWatch::run`]'s number. So a back-fill is asked for
//! again only by a wait the core gave, at most [`BACKFILL_RETRIES`] times,
//! or by a vote of the user's.
//!
//! Superseded in part on 2026-12-12 (D80, PL-26 to PL-28): the watch is
//! also stepped when the account's sync comes back after it was offline.
//! The steps above are as they were. The actor adds two:
//!
//! - [`BackfillWatch::returned`] once for each poll it keeps a watch of,
//!   each time [`sync_returned`] answers `true` for a change of the
//!   account's sync state, with a seed it draws then. The answer may be a
//!   wait: the actor arms one timer for it;
//! - [`BackfillWatch::back_due`] when that timer fires, with the number
//!   the wait named and the account's sync state at that moment.
//!
//! So a back-fill is asked for again by a wait a failure gave, at most
//! [`BACKFILL_RETRIES`] times; by a wait a return of sync gave, at most
//! once a return; or by a vote of the user's.
use super::Backfill;
use crate::gate::SyncPhase;
use crate::timing::delay_in;
#[cfg(verus_only)]
use crate::timing::spec_delay_in;
use vstd::prelude::*;

verus! {

/// PL-21. How many times a failed back-fill is asked for again by itself.
pub const BACKFILL_RETRIES: u32 = 5;

/// PL-21. The least wait before the first retry, in seconds.
pub const BACKFILL_FIRST_WAIT_SECS: u32 = 30;

/// PL-21. The least wait before the retry that follows a poll's failure
/// number `failures`, in seconds: 30 after the first, and twice the one
/// before after each further one, so 30, 60, 120, 240 and 480.
pub closed spec fn spec_backfill_base(failures: int) -> int {
    if failures <= 1 {
        30
    } else if failures == 2 {
        60
    } else if failures == 3 {
        120
    } else if failures == 4 {
        240
    } else {
        480
    }
}

/// PL-20. What the end of a back-fill leaves. An end is taken only while a
/// back-fill is running and only under that back-fill's number: any other
/// changes nothing. A back-fill that brought every page completes the poll.
/// One that did not leaves it failed, and counts as one more failure until
/// the count is one past [`BACKFILL_RETRIES`].
pub closed spec fn spec_backfill_ended(watch: BackfillModel, run: nat, ok: bool) -> BackfillModel {
    if !(watch.standing is Loading) || run != watch.run {
        watch
    } else if ok {
        BackfillModel { standing: Backfill::Complete, ..watch }
    } else {
        BackfillModel {
            standing: Backfill::Failed,
            failures: if watch.failures <= BACKFILL_RETRIES {
                watch.failures + 1
            } else {
                watch.failures
            },
            ..watch
        }
    }
}

/// PL-21. The wait the end of a back-fill gives: one exactly when the end
/// is taken as a failure and the failures so far, this one included, are
/// at most [`BACKFILL_RETRIES`]. Its length is `delay_in` (TM-9) of the
/// seed between the failure's least wait and twice that.
pub closed spec fn spec_backfill_wait(
    watch: BackfillModel,
    run: nat,
    ok: bool,
    seed: u64,
) -> Option<RetryWait> {
    let after = spec_backfill_ended(watch, run, ok);
    if watch.standing is Loading && run == watch.run && !ok && after.failures <= BACKFILL_RETRIES {
        Some(
            RetryWait {
                secs: spec_delay_in(
                    seed,
                    spec_backfill_base(after.failures as int) as u32,
                    (2 * spec_backfill_base(after.failures as int)) as u32,
                ),
                failure: after.failures as u32,
            },
        )
    } else {
        None
    }
}

/// PL-22. Whether a wait that is over asks for a back-fill: the poll's
/// back-fill stands failed, at the very failure the wait was given for, and
/// that failure is one a retry follows.
pub closed spec fn spec_backfill_due(watch: BackfillModel, failure: nat) -> bool {
    watch.standing is Failed && watch.failures == failure && watch.failures <= BACKFILL_RETRIES
        && watch.run < u64::MAX
}

/// PL-23. Whether a vote asks for a back-fill: the poll's back-fill stands
/// failed.
pub closed spec fn spec_backfill_voted(watch: BackfillModel) -> bool {
    watch.standing is Failed && watch.run < u64::MAX
}

/// PL-20. What asking for a back-fill leaves: one is running, under the
/// next number.
pub closed spec fn spec_backfill_asked(watch: BackfillModel) -> BackfillModel {
    BackfillModel { standing: Backfill::Loading, run: watch.run + 1, ..watch }
}

/// PL-24. What one step leaves of a watch.
pub closed spec fn spec_backfill_after(
    watch: BackfillModel,
    event: BackfillEvent,
) -> BackfillModel {
    match event {
        BackfillEvent::Ended { run, ok } => spec_backfill_ended(watch, run, ok),
        BackfillEvent::Due { failure } => if spec_backfill_due(watch, failure) {
            spec_backfill_asked(watch)
        } else {
            watch
        },
        BackfillEvent::Voted => if spec_backfill_voted(watch) {
            spec_backfill_asked(watch)
        } else {
            watch
        },
    }
}

/// PL-24. The watch after the first `upto` steps of a run that began with
/// the poll's first back-fill.
pub closed spec fn spec_backfill_run(events: Seq<BackfillEvent>, upto: int) -> BackfillModel
    decreases upto,
{
    if upto <= 0 || upto > events.len() {
        BackfillModel { standing: Backfill::Loading, failures: 0, run: 0 }
    } else {
        spec_backfill_after(spec_backfill_run(events, upto - 1), events[upto - 1])
    }
}

/// PL-24. How many back-fills the first `upto` steps of a run asked for by
/// themselves: the waits that were over and asked.
pub closed spec fn spec_backfill_retried(events: Seq<BackfillEvent>, upto: int) -> nat
    decreases upto,
{
    if upto <= 0 || upto > events.len() {
        0
    } else {
        spec_backfill_retried(events, upto - 1) + if events[upto - 1] matches BackfillEvent::Due {
            failure,
        } && spec_backfill_due(spec_backfill_run(events, upto - 1), failure) {
            1nat
        } else {
            0nat
        }
    }
}

/// PL-26. Whether a change of an account's sync state, from `last` to
/// `now`, is sync coming back after it was offline.
pub closed spec fn spec_sync_returned(last: SyncPhase, now: SyncPhase) -> bool {
    now is Syncing && last is Offline
}

/// PL-26. The wait a return of sync gives a poll: one exactly when the poll
/// is not complete. Its length is `delay_in` (TM-9) of the seed between
/// none and [`BACKFILL_FIRST_WAIT_SECS`], and it names the number of the
/// back-fill asked for last.
pub closed spec fn spec_backfill_returned(watch: BackfillModel, seed: u64) -> Option<ReturnWait> {
    if watch.standing is Complete {
        None
    } else {
        Some(
            ReturnWait {
                secs: spec_delay_in(seed, 0, BACKFILL_FIRST_WAIT_SECS),
                run: watch.run as u64,
            },
        )
    }
}

/// PL-27. Whether a return's wait that is over asks for a back-fill: the
/// poll's back-fill stands failed, no back-fill was asked for since the
/// wait was given, and the account's sync is running.
pub closed spec fn spec_backfill_back(watch: BackfillModel, run: nat, now: SyncPhase) -> bool {
    watch.standing is Failed && watch.run == run && now is Syncing && watch.run < u64::MAX
}

/// PL-28. What one step leaves of a watch, a return's wait being one more
/// kind of step.
pub closed spec fn spec_backfill_stepped(
    watch: BackfillModel,
    step: BackfillStep,
) -> BackfillModel {
    match step {
        BackfillStep::Earlier(event) => spec_backfill_after(watch, event),
        BackfillStep::Back { run, now } => if spec_backfill_back(watch, run, now) {
            spec_backfill_asked(watch)
        } else {
            watch
        },
    }
}

/// PL-28. The watch after the first `upto` steps of a run that began with
/// the poll's first back-fill.
pub closed spec fn spec_backfill_walk(steps: Seq<BackfillStep>, upto: int) -> BackfillModel
    decreases upto,
{
    if upto <= 0 || upto > steps.len() {
        BackfillModel { standing: Backfill::Loading, failures: 0, run: 0 }
    } else {
        spec_backfill_stepped(spec_backfill_walk(steps, upto - 1), steps[upto - 1])
    }
}

/// PL-28. Whether step number `at` of a run is a failure's wait that was
/// over and asked.
pub closed spec fn spec_backfill_step_retried(steps: Seq<BackfillStep>, at: int) -> bool {
    0 <= at < steps.len() && (steps[at] matches BackfillStep::Earlier(
        BackfillEvent::Due { failure },
    ) && spec_backfill_due(spec_backfill_walk(steps, at), failure))
}

/// PL-28. Whether step number `at` of a run is a return's wait that was
/// over and asked.
pub closed spec fn spec_backfill_step_came_back(steps: Seq<BackfillStep>, at: int) -> bool {
    0 <= at < steps.len() && (steps[at] matches BackfillStep::Back { run, now }
        && spec_backfill_back(spec_backfill_walk(steps, at), run, now))
}

/// PL-28. How many back-fills the first `upto` steps of a run asked for
/// because a failure's wait was over.
pub closed spec fn spec_backfill_walk_retried(steps: Seq<BackfillStep>, upto: int) -> nat
    decreases upto,
{
    if upto <= 0 || upto > steps.len() {
        0
    } else {
        spec_backfill_walk_retried(steps, upto - 1) + if spec_backfill_step_retried(
            steps,
            upto - 1,
        ) {
            1nat
        } else {
            0nat
        }
    }
}

/// What a [`BackfillWatch`] notes, as the specification reads it.
pub ghost struct BackfillModel {
    /// Where the poll's back-fill stands.
    pub standing: Backfill,
    /// How many of the poll's back-fills failed, counted up to one past
    /// [`BACKFILL_RETRIES`].
    pub failures: nat,
    /// The number of the back-fill asked for last, from 0 for the first.
    pub run: nat,
}

/// One step of a watch, for the lemmas over runs of steps.
pub ghost enum BackfillEvent {
    /// A back-fill ended.
    Ended {
        /// The number it was started under.
        run: nat,
        /// Whether it brought every page.
        ok: bool,
    },
    /// A wait is over.
    Due {
        /// The failure the wait was given for.
        failure: nat,
    },
    /// The user toggled an answer of the poll.
    Voted,
}

/// One step of a watch since 2026-12-12 (PL-28), for the lemmas over runs
/// of steps.
pub ghost enum BackfillStep {
    /// A step PL-20 to PL-24 have: an end, a failure's wait, or a vote.
    Earlier(BackfillEvent),
    /// A return's wait is over.
    Back {
        /// The number the wait named.
        run: nat,
        /// The account's sync state when the wait is over.
        now: SyncPhase,
    },
}

/// A wait before a back-fill is asked for again because the account's sync
/// came back (PL-26).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ReturnWait {
    /// How long to wait, in seconds.
    pub secs: u32,
    /// The number of the back-fill asked for last when the wait was given:
    /// the actor hands it back to [`BackfillWatch::back_due`] when the wait
    /// is over.
    pub run: u64,
}

/// A wait before a failed back-fill is asked for again (PL-21).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct RetryWait {
    /// How long to wait, in seconds.
    pub secs: u32,
    /// The failure the wait is given for: the actor hands it back to
    /// [`BackfillWatch::due`] when the wait is over.
    pub failure: u32,
}

/// What the account's actor remembers of one poll's back-fill (PL-20 to
/// PL-25). Its fields are private: a watch starts from
/// [`BackfillWatch::begun`] and changes only by its own steps.
pub struct BackfillWatch {
    /// Where the back-fill stands.
    standing: Backfill,
    /// How many back-fills failed, up to one past the retries.
    failures: u32,
    /// The number of the back-fill asked for last.
    run: u64,
}

impl View for BackfillWatch {
    type V = BackfillModel;

    closed spec fn view(&self) -> BackfillModel {
        BackfillModel {
            standing: self.standing,
            failures: self.failures as nat,
            run: self.run as nat,
        }
    }
}

/// The least wait before the retry that follows failure number `failures`.
fn backfill_base(failures: u32) -> (secs: u32)
    ensures
        secs == spec_backfill_base(failures as int),
        BACKFILL_FIRST_WAIT_SECS <= secs <= 480,
{
    if failures <= 1 {
        30
    } else if failures == 2 {
        60
    } else if failures == 3 {
        120
    } else if failures == 4 {
        240
    } else {
        480
    }
}

impl BackfillWatch {
    /// The watch of a poll whose first back-fill has just been started,
    /// under the number 0.
    pub fn begun() -> (watch: BackfillWatch)
        ensures
            watch@ == (BackfillModel { standing: Backfill::Loading, failures: 0, run: 0 }),
    {
        BackfillWatch { standing: Backfill::Loading, failures: 0, run: 0 }
    }

    /// Where the poll's back-fill stands, as `vote_ballot` takes it
    /// (PL-18): loading while one is running, complete once one brought
    /// every page, and failed otherwise.
    pub fn standing(&self) -> (standing: Backfill)
        ensures
            standing == self@.standing,
    {
        self.standing
    }

    /// The number of the back-fill asked for last: the actor starts a
    /// back-fill under it and hands it back to [`BackfillWatch::ended`].
    pub fn run(&self) -> (run: u64)
        ensures
            run == self@.run,
    {
        self.run
    }

    /// Notes that a back-fill ended. `run` is the number it was started
    /// under, `ok` whether it brought every page, and `seed` a number the
    /// actor draws from the operating system for this call alone (D11).
    ///
    /// - PL-20: an end is taken only while a back-fill is running, and
    ///   only under that back-fill's number; any other changes nothing and
    ///   gives no wait. A back-fill that brought every page completes the
    ///   poll, and one that did not leaves it failed.
    /// - PL-21: a failure gives a wait exactly while the poll's failures,
    ///   this one included, are at most [`BACKFILL_RETRIES`]. The wait is
    ///   at least 30 seconds after the first failure and twice the one
    ///   before after each further one, and at most twice its least; the
    ///   seed picks the second within that (TM-9).
    /// - PL-12: the function has no precondition and never panics.
    pub fn ended(&mut self, run: u64, ok: bool, seed: u64) -> (wait: Option<RetryWait>)
        ensures
            final(self)@ == spec_backfill_ended(old(self)@, run as nat, ok),
            wait == spec_backfill_wait(old(self)@, run as nat, ok, seed),
            // PL-20. Only the end of the back-fill that is running counts.
            !(old(self)@.standing is Loading) || run != old(self)@.run ==> final(self)@ == old(
                self,
            )@ && wait is None,
            old(self)@.standing is Loading && run == old(self)@.run ==> (
            final(self)@.standing is Complete <==> ok) && (final(self)@.standing is Failed
                <==> !ok),
            final(self)@.run == old(self)@.run,
            // PL-21. A wait only after a failure, and within its bounds.
            wait is Some ==> final(self)@.standing is Failed && !ok,
            wait matches Some(w) ==> w.failure == final(self)@.failures && 1 <= w.failure
                <= BACKFILL_RETRIES && spec_backfill_base(w.failure as int) <= w.secs <= 2
                * spec_backfill_base(w.failure as int) && BACKFILL_FIRST_WAIT_SECS <= w.secs,
            final(self)@.standing is Failed && final(self)@.failures <= BACKFILL_RETRIES && !(
            final(self)@ == old(self)@) ==> wait is Some,
    {
        if !matches!(self.standing, Backfill::Loading) || run != self.run {
            return None;
        }
        if ok {
            self.standing = Backfill::Complete;
            return None;
        }
        self.standing = Backfill::Failed;
        if self.failures <= BACKFILL_RETRIES {
            self.failures += 1;
        }
        if self.failures <= BACKFILL_RETRIES {
            let base = backfill_base(self.failures);
            Some(RetryWait { secs: delay_in(seed, base, 2 * base), failure: self.failures })
        } else {
            None
        }
    }

    /// Decides whether a wait that is over asks for a back-fill. `failure`
    /// is the failure the wait was given for, as [`RetryWait`] carried it.
    ///
    /// - PL-22: a back-fill is asked for exactly when the poll's back-fill
    ///   stands failed at that very failure. A wait that a later failure,
    ///   a running back-fill or a complete poll has overtaken asks for
    ///   nothing, and so does the same wait a second time.
    /// - PL-20: once one is asked for, a back-fill is running under the
    ///   next number. A step that asks for nothing leaves the watch as it
    ///   was.
    /// - PL-12: the function has no precondition and never panics.
    pub fn due(&mut self, failure: u32) -> (ask: bool)
        ensures
            ask == spec_backfill_due(old(self)@, failure as nat),
            final(self)@ == if ask {
                spec_backfill_asked(old(self)@)
            } else {
                old(self)@
            },
            // PL-22. Only at the failure the wait was given for.
            ask ==> old(self)@.standing is Failed && old(self)@.failures == failure && failure
                <= BACKFILL_RETRIES,
            // PL-20. One back-fill at a time, under the next number.
            ask ==> final(self)@.standing is Loading && final(self)@.run == old(self)@.run + 1
                && final(self)@.failures == old(self)@.failures,
    {
        let ask = matches!(self.standing, Backfill::Failed) && self.failures == failure
            && self.failures <= BACKFILL_RETRIES && self.run < u64::MAX;
        if ask {
            self.standing = Backfill::Loading;
            self.run += 1;
        }
        ask
    }

    /// Decides whether a vote of the user's on the poll asks for a
    /// back-fill. The actor steps this for every toggle of an answer of
    /// the poll, after it read [`BackfillWatch::standing`] for the vote
    /// itself.
    ///
    /// - PL-23: a back-fill is asked for exactly when the poll's back-fill
    ///   stands failed, however many failures there were. A vote on a poll
    ///   that is loading or complete asks for nothing.
    /// - PL-20: once one is asked for, a back-fill is running under the
    ///   next number. A step that asks for nothing leaves the watch as it
    ///   was.
    /// - PL-12: the function has no precondition and never panics.
    pub fn voted(&mut self) -> (ask: bool)
        ensures
            ask == spec_backfill_voted(old(self)@),
            final(self)@ == if ask {
                spec_backfill_asked(old(self)@)
            } else {
                old(self)@
            },
            // PL-23. Only for a failed back-fill.
            ask ==> old(self)@.standing is Failed,
            old(self)@.standing is Failed && old(self)@.run < u64::MAX ==> ask,
            // PL-20. One back-fill at a time, under the next number.
            ask ==> final(self)@.standing is Loading && final(self)@.run == old(self)@.run + 1
                && final(self)@.failures == old(self)@.failures,
    {
        let ask = matches!(self.standing, Backfill::Failed) && self.run < u64::MAX;
        if ask {
            self.standing = Backfill::Loading;
            self.run += 1;
        }
        ask
    }
}

/// Decides whether a change of an account's sync state, from `last` to
/// `now`, is sync coming back after it was offline: the change at which the
/// actor steps [`BackfillWatch::returned`] for each poll it keeps a watch
/// of. `last` and `now` are the states the actor reported before and after
/// the change, as `refresh_due` takes them (GT-13).
///
/// PL-26: exactly when sync runs now and had stopped on a network error. A
/// first start, sync running again after another error, a rejected token
/// and a shutdown are not a return. PL-12: the function has no
/// precondition and never panics.
pub fn sync_returned(last: SyncPhase, now: SyncPhase) -> (returned: bool)
    ensures
        returned == spec_sync_returned(last, now),
        returned <==> now is Syncing && last is Offline,
{
    matches!(now, SyncPhase::Syncing) && matches!(last, SyncPhase::Offline)
}

impl BackfillWatch {
    /// Notes that the account's sync came back after it was offline
    /// ([`sync_returned`]). `seed` is a number the actor draws from the
    /// operating system for this call alone (D11). The actor steps this
    /// once a return for each poll it keeps a watch of.
    ///
    /// - PL-26: a wait is given exactly when the poll is not complete. It
    ///   is at most [`BACKFILL_FIRST_WAIT_SECS`] seconds, the seed picks
    ///   the second within that (TM-9), and it names the number of the
    ///   back-fill asked for last. The watch itself does not change: no
    ///   back-fill is asked for until the wait is over, and no count is
    ///   reset.
    /// - PL-12: the function has no precondition and never panics.
    pub fn returned(&self, seed: u64) -> (wait: Option<ReturnWait>)
        ensures
            wait == spec_backfill_returned(self@, seed),
            // PL-26. A wait exactly for a poll that is not complete.
            wait is Some <==> !(self@.standing is Complete),
            // PL-26. Its length and the number it names.
            wait matches Some(w) ==> w.run == self@.run && w.secs <= BACKFILL_FIRST_WAIT_SECS
                && w.secs == seed as int % (BACKFILL_FIRST_WAIT_SECS + 1),
    {
        if matches!(self.standing, Backfill::Complete) {
            return None;
        }
        proof {
            crate::timing::lemma_tm9_delay_is_the_seed_modulo_the_span(
                seed,
                0,
                BACKFILL_FIRST_WAIT_SECS,
            );
        }
        Some(ReturnWait { secs: delay_in(seed, 0, BACKFILL_FIRST_WAIT_SECS), run: self.run })
    }

    /// Decides whether a return's wait that is over asks for a back-fill.
    /// `run` is the number the wait named, as [`ReturnWait`] carried it,
    /// and `now` the account's sync state when the wait is over.
    ///
    /// - PL-27: a back-fill is asked for exactly when the poll's back-fill
    ///   stands failed, no back-fill was asked for since the wait was
    ///   given, and sync is running. A wait that a retry or a vote has
    ///   overtaken, one that finds a running back-fill or a complete poll,
    ///   and one that is over while sync is not running ask for nothing,
    ///   and so does the same wait a second time.
    /// - PL-20: once one is asked for, a back-fill is running under the
    ///   next number, and the count of failures is as it was. A step that
    ///   asks for nothing leaves the watch as it was.
    /// - PL-12: the function has no precondition and never panics.
    pub fn back_due(&mut self, run: u64, now: SyncPhase) -> (ask: bool)
        ensures
            ask == spec_backfill_back(old(self)@, run as nat, now),
            final(self)@ == if ask {
                spec_backfill_asked(old(self)@)
            } else {
                old(self)@
            },
            // PL-27. Exactly for a failed back-fill that nothing has asked
            // for since the wait was given, while sync runs.
            ask <==> old(self)@.standing is Failed && old(self)@.run == run && now is Syncing && run
                < u64::MAX,
            // PL-20. One back-fill at a time, under the next number.
            ask ==> final(self)@.standing is Loading && final(self)@.run == old(self)@.run + 1
                && final(self)@.failures == old(self)@.failures,
    {
        let syncing = matches!(now, SyncPhase::Syncing);
        let ask = matches!(self.standing, Backfill::Failed) && self.run == run && syncing
            && self.run < u64::MAX;
        if ask {
            self.standing = Backfill::Loading;
            self.run += 1;
        }
        ask
    }
}

/// PL-26. When a return of sync gives a wait, and how long. Only sync
/// running again after a network error is a return. A poll that is loading
/// or failed gets a wait, whatever its count of failures, and a complete
/// one gets none. The wait names the number of the back-fill asked for
/// last, is at most [`BACKFILL_FIRST_WAIT_SECS`] seconds, and is the seed's
/// remainder (TM-9), so two seeds fewer than 31 apart give two different
/// waits.
pub proof fn lemma_pl26_a_return_gives_a_wait(watch: BackfillModel, seed: u64)
    requires
        watch.run <= u64::MAX,
    ensures
        spec_sync_returned(SyncPhase::Offline, SyncPhase::Syncing),
        !spec_sync_returned(SyncPhase::Error, SyncPhase::Syncing),
        !spec_sync_returned(SyncPhase::Starting, SyncPhase::Syncing),
        !spec_sync_returned(SyncPhase::Syncing, SyncPhase::Syncing),
        !spec_sync_returned(SyncPhase::TokenRejected, SyncPhase::Syncing),
        !spec_sync_returned(SyncPhase::Stopped, SyncPhase::Syncing),
        !spec_sync_returned(SyncPhase::Offline, SyncPhase::Offline),
        !spec_sync_returned(SyncPhase::Offline, SyncPhase::Error),
        !spec_sync_returned(SyncPhase::Syncing, SyncPhase::Offline),
        spec_backfill_returned(watch, seed) is Some <==> watch.standing is Loading
            || watch.standing is Failed,
        spec_backfill_returned(watch, seed) matches Some(w) ==> w.run == watch.run && w.secs
            == seed as int % 31 && w.secs <= 30,
        BACKFILL_FIRST_WAIT_SECS == 30,
{
    crate::timing::lemma_tm9_delay_is_the_seed_modulo_the_span(seed, 0, BACKFILL_FIRST_WAIT_SECS);
}

/// PL-27. A return's wait asks once, and only for a failed back-fill that
/// nothing has asked for since: a wait asks only under the number it was
/// given under, every ask moves the watch to the next number, and no step
/// brings a number back. So a wait that a retry, a vote or another return's
/// wait has overtaken asks for nothing, and the same wait does not ask
/// twice. A wait that is over while sync is not running asks for nothing.
/// An ask leaves the count of failures as it was.
pub proof fn lemma_pl27_a_return_wait_asks_once(
    watch: BackfillModel,
    step: BackfillStep,
    run: nat,
    now: SyncPhase,
)
    ensures
        spec_backfill_back(watch, run, now) <==> watch.standing is Failed && watch.run == run
            && now is Syncing && run < u64::MAX,
        // No step brings a number back, and the failures never go down.
        spec_backfill_stepped(watch, step).run >= watch.run,
        spec_backfill_stepped(watch, step).failures >= watch.failures,
        // A step that asked overtakes every wait given before it.
        spec_backfill_stepped(watch, step).run != watch.run ==> !spec_backfill_back(
            spec_backfill_stepped(watch, step),
            watch.run,
            now,
        ),
        // The same wait does not ask twice.
        spec_backfill_back(watch, run, now) ==> !spec_backfill_back(
            spec_backfill_asked(watch),
            run,
            now,
        ),
        // An ask starts one back-fill and resets nothing.
        spec_backfill_back(watch, run, now) ==> spec_backfill_stepped(
            watch,
            BackfillStep::Back { run, now },
        ) == spec_backfill_asked(watch) && spec_backfill_asked(watch).failures == watch.failures,
        // The earlier steps are as PL-20 to PL-24 have them.
        step matches BackfillStep::Earlier(event) ==> spec_backfill_stepped(watch, step)
            == spec_backfill_after(watch, event),
{
}

/// PL-28. How often, with returns: over any run of steps from a poll's
/// first back-fill, in any order and with any numbers, the back-fills asked
/// for by a failure's wait are still at most [`BACKFILL_RETRIES`], and the
/// count of failures at most one past the retries. Two returns' waits that
/// asked named two different numbers, the later the greater: so of the
/// waits given under one number, which are those of the returns between
/// two asks, at most one asks, and the waits of returns ask at most once a
/// return. A return's wait asks only from a failed back-fill, so never
/// while one is running and never for a complete poll.
pub proof fn lemma_pl28_five_retries_and_one_a_return(
    steps: Seq<BackfillStep>,
    first: int,
    second: int,
)
    ensures
        spec_backfill_walk_retried(steps, steps.len() as int) <= BACKFILL_RETRIES,
        spec_backfill_walk(steps, steps.len() as int).failures <= BACKFILL_RETRIES + 1,
        spec_backfill_walk(steps, 0) == (BackfillModel {
            standing: Backfill::Loading,
            failures: 0,
            run: 0,
        }),
        first < second && spec_backfill_step_came_back(steps, first)
            && spec_backfill_step_came_back(steps, second) ==> spec_backfill_walk(steps, first).run
            < spec_backfill_walk(steps, second).run,
        spec_backfill_step_came_back(steps, first) ==> spec_backfill_walk(
            steps,
            first,
        ).standing is Failed && spec_backfill_walk(steps, first + 1).standing is Loading,
{
    lemma_walk_retries_follow_failures(steps, steps.len() as int);
    if spec_backfill_step_came_back(steps, first) {
        assert(spec_backfill_walk(steps, first + 1) == spec_backfill_stepped(
            spec_backfill_walk(steps, first),
            steps[first],
        ));
        if first < second && spec_backfill_step_came_back(steps, second) {
            lemma_walk_run_grows(steps, first + 1, second);
        }
    }
}

/// Over the first `upto` steps of a run with returns, the back-fills a
/// failure's wait asked for are at most the failures and at most the
/// retries, fewer than the failures while the poll stands failed, and the
/// failures are at most one past the retries: a return's wait asks only
/// from a failed back-fill and leaves the failures as they were.
proof fn lemma_walk_retries_follow_failures(steps: Seq<BackfillStep>, upto: int)
    requires
        0 <= upto <= steps.len(),
    ensures
        ({
            let watch = spec_backfill_walk(steps, upto);
            let retried = spec_backfill_walk_retried(steps, upto);
            &&& retried <= watch.failures
            &&& retried <= BACKFILL_RETRIES
            &&& watch.standing is Failed ==> retried < watch.failures
            &&& watch.failures <= BACKFILL_RETRIES + 1
        }),
    decreases upto,
{
    if upto > 0 {
        lemma_walk_retries_follow_failures(steps, upto - 1);
    }
}

/// Along a run with returns, the number of the back-fill asked for last
/// never goes down: the watch after `from` steps names a number at most
/// that of the watch after `to` steps.
proof fn lemma_walk_run_grows(steps: Seq<BackfillStep>, from: int, to: int)
    requires
        0 <= from <= to <= steps.len(),
    ensures
        spec_backfill_walk(steps, from).run <= spec_backfill_walk(steps, to).run,
    decreases to - from,
{
    if from < to {
        lemma_walk_run_grows(steps, from, to - 1);
        lemma_pl27_a_return_wait_asks_once(
            spec_backfill_walk(steps, to - 1),
            steps[to - 1],
            0,
            SyncPhase::Syncing,
        );
    }
}

/// PL-20. One back-fill at a time, and none for a complete poll: a step
/// asks for a back-fill only from a failed one, so never while one is
/// running and never once the poll is complete; no step leaves a complete
/// poll; and only the end of the running back-fill, under its own number,
/// ends it.
pub proof fn lemma_pl20_one_backfill_at_a_time(watch: BackfillModel, event: BackfillEvent)
    ensures
        ({
            let after = spec_backfill_after(watch, event);
            &&& after.run != watch.run ==> watch.standing is Failed && after.standing is Loading
                && after.run == watch.run + 1
            &&& watch.standing is Complete ==> after == watch
            &&& watch.standing is Loading && !(after.standing is Loading) ==> (
            event matches BackfillEvent::Ended { run, ok } && run == watch.run && (ok
                <==> after.standing is Complete))
            &&& watch.standing is Loading ==> after.run == watch.run
        }),
{
}

/// PL-21. When a failed back-fill waits, and how long: the end of a
/// back-fill gives a wait exactly when it is taken as a failure and the
/// failures so far are at most [`BACKFILL_RETRIES`]. The wait names that
/// failure, is at least the failure's least wait and at most twice it, and
/// is `delay_in` of the seed between the two (TM-9), so two seeds fewer
/// apart than the least wait give two different waits. The least waits are
/// 30, 60, 120, 240 and 480 seconds.
pub proof fn lemma_pl21_a_failure_waits_longer_each_time(
    watch: BackfillModel,
    run: nat,
    ok: bool,
    seed: u64,
)
    ensures
        ({
            let after = spec_backfill_ended(watch, run, ok);
            let taken = watch.standing is Loading && run == watch.run;
            &&& spec_backfill_wait(watch, run, ok, seed) is Some <==> taken && !ok && after.failures
                <= BACKFILL_RETRIES
            &&& spec_backfill_wait(watch, run, ok, seed) matches Some(w) ==> {
                let base = spec_backfill_base(w.failure as int);
                &&& w.failure == after.failures
                &&& 1 <= w.failure <= BACKFILL_RETRIES
                &&& base <= w.secs <= 2 * base
                &&& w.secs == spec_delay_in(seed, base as u32, (2 * base) as u32)
                &&& w.secs - base == seed as int % (base + 1)
            }
            &&& taken && !ok && watch.failures <= BACKFILL_RETRIES ==> after.failures
                == watch.failures + 1
        }),
        spec_backfill_base(1) == 30,
        spec_backfill_base(2) == 60,
        spec_backfill_base(3) == 120,
        spec_backfill_base(4) == 240,
        spec_backfill_base(5) == 480,
        BACKFILL_FIRST_WAIT_SECS == 30,
        BACKFILL_RETRIES == 5,
{
    let base = spec_backfill_base(spec_backfill_ended(watch, run, ok).failures as int);
    crate::timing::lemma_tm9_delay_is_the_seed_modulo_the_span(
        seed,
        base as u32,
        (2 * base) as u32,
    );
}

/// PL-22. A wait that was overtaken asks for nothing: a wait asks only at
/// the failure it was given for, the count of failures never goes down, and
/// a failure that is taken while a retry would still follow raises it. So
/// once a later back-fill failed, was asked for or completed the poll, the
/// earlier wait finds another count or another standing.
pub proof fn lemma_pl22_an_overtaken_wait_asks_nothing(
    watch: BackfillModel,
    event: BackfillEvent,
    failure: nat,
)
    ensures
        spec_backfill_after(watch, event).failures >= watch.failures,
        spec_backfill_due(watch, failure) <==> watch.standing is Failed && watch.failures == failure
            && failure <= BACKFILL_RETRIES && watch.run < u64::MAX,
        // The same wait does not ask twice.
        spec_backfill_due(watch, failure) ==> !spec_backfill_due(
            spec_backfill_asked(watch),
            failure,
        ),
        // Past the last retry no wait asks.
        watch.failures > BACKFILL_RETRIES ==> !spec_backfill_due(watch, failure),
{
}

/// PL-23. A vote asks at once, and only for a failed back-fill: whatever
/// the count of failures is, also past the last retry. A vote on a poll
/// that is loading or complete changes nothing.
pub proof fn lemma_pl23_a_vote_asks_for_a_failed_backfill_again(watch: BackfillModel)
    ensures
        spec_backfill_voted(watch) <==> watch.standing is Failed && watch.run < u64::MAX,
        !(watch.standing is Failed) ==> spec_backfill_after(watch, BackfillEvent::Voted) == watch,
        spec_backfill_voted(watch) ==> spec_backfill_after(
            watch,
            BackfillEvent::Voted,
        ).standing is Loading && spec_backfill_after(watch, BackfillEvent::Voted).failures
            == watch.failures,
{
}

/// PL-24. How often: over any run of steps from a poll's first back-fill,
/// in any order and with any numbers, the back-fills asked for by a wait
/// are at most [`BACKFILL_RETRIES`]. Every other back-fill after the first
/// was asked for by a vote. The count of failures is at most one past the
/// retries.
pub proof fn lemma_pl24_at_most_five_retries_by_itself(events: Seq<BackfillEvent>)
    ensures
        spec_backfill_retried(events, events.len() as int) <= BACKFILL_RETRIES,
        spec_backfill_run(events, events.len() as int).failures <= BACKFILL_RETRIES + 1,
        spec_backfill_run(events, 0) == (BackfillModel {
            standing: Backfill::Loading,
            failures: 0,
            run: 0,
        }),
{
    lemma_retries_follow_failures(events, events.len() as int);
}

/// Over the first `upto` steps of a run, the back-fills a wait asked for
/// are at most the failures and at most the retries, fewer than the
/// failures while the poll stands failed, and the failures are at most one
/// past the retries.
proof fn lemma_retries_follow_failures(events: Seq<BackfillEvent>, upto: int)
    requires
        0 <= upto <= events.len(),
    ensures
        ({
            let watch = spec_backfill_run(events, upto);
            let retried = spec_backfill_retried(events, upto);
            &&& retried <= watch.failures
            &&& retried <= BACKFILL_RETRIES
            &&& watch.standing is Failed ==> retried < watch.failures
            &&& watch.failures <= BACKFILL_RETRIES + 1
        }),
    decreases upto,
{
    if upto > 0 {
        lemma_retries_follow_failures(events, upto - 1);
    }
}

} // verus!
