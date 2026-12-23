// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! One message of a broadcast in its room's send queue: whether the queue
//! takes it, what ends the wait for it, and what a failed one comes to
//! (D231).
//!
//! Component 91 of [verification.md](../../../docs/verification.md), "A
//! broadcast's message in the send queue", properties BQ-1 to BQ-8. What is
//! sent where, and in which order, is [`crate::broadcast`]'s; when an
//! account's queues are switched on again after an outage is
//! [`crate::send_queue`]'s.
//!
//! matrix-sdk 0.20.1 keeps a message whose send failed in the room's queue
//! and sends it when the queue next runs. A message reported as failed while
//! it is still there may bring the room the message twice, once the user
//! sends it again. So the shell asks:
//!
//! - [`admit`] before it queues the message;
//! - [`hear`] for each report of the queue, for the end of the time the
//!   message has, when the queue can no longer be heard, and when the account
//!   is told to stop; and [`look`] after reports were missed, with what the
//!   queue holds. Each answers a [`Step`];
//! - [`Unsent::settle`] for a step [`Step::TakeOut`], once it has tried to
//!   take the message out of the queue.
//!
//! No step says that the message failed, and an [`Unsent`] does not say why
//! it was made: only [`Unsent::settle`] gives [`End::Failed`], and it takes
//! the queue's answer to taking the message out. A caller that must report an
//! [`End`] therefore cannot leave that step out.
use vstd::prelude::*;

verus! {

/// BQ-1, BQ-3. Whether some message of a queue failed for good.
pub open spec fn spec_some_failed(waiting: Seq<Waiting>) -> bool {
    exists|i: int| 0 <= i < waiting.len() && (#[trigger] waiting[i]).failed
}

/// BQ-3. Whether a queue holds the message asked about.
pub open spec fn spec_holds_own(waiting: Seq<Waiting>) -> bool {
    exists|i: int| 0 <= i < waiting.len() && (#[trigger] waiting[i]).own
}

/// BQ-3. Whether a queue holds the message asked about, and it failed for
/// good.
pub open spec fn spec_own_failed(waiting: Seq<Waiting>) -> bool {
    exists|i: int| 0 <= i < waiting.len() && (#[trigger] waiting[i]).own && waiting[i].failed
}

/// BQ-1. Whether a queue takes a message.
pub closed spec fn spec_admit(waiting: Seq<Waiting>, enabled: bool, again: bool) -> Admission {
    if spec_some_failed(waiting) {
        Admission::Refused(Refusal::HeldUp)
    } else if enabled {
        Admission::Take
    } else if again {
        Admission::StartAndTake
    } else {
        Admission::Refused(Refusal::Stopped)
    }
}

/// BQ-2, BQ-4. What the shell does after something was heard.
pub closed spec fn spec_hear(heard: Heard) -> Step {
    match heard {
        Heard::Sent { own: true } => Step::Ended(End::Sent),
        Heard::Cancelled { own: true } => Step::Ended(End::Cancelled),
        Heard::Failed { own: true, enabled } => Step::TakeOut(
            Unsent { why: Failure::NotSent, stopped: !enabled },
        ),
        Heard::Failed { own: false, .. } => Step::TakeOut(
            Unsent { why: Failure::HeldUp, stopped: false },
        ),
        Heard::Lost => Step::TakeOut(Unsent { why: Failure::Lost, stopped: false }),
        Heard::Elapsed => Step::TakeOut(Unsent { why: Failure::NoAnswer, stopped: false }),
        Heard::Stopping => Step::Ended(End::StillQueued),
        Heard::Sent { own: false } | Heard::Cancelled { own: false } | Heard::Other => Step::Wait,
    }
}

/// BQ-3, BQ-4. What the shell does after it looked at the queue.
pub closed spec fn spec_look(waiting: Seq<Waiting>, enabled: bool, pending: bool) -> Step {
    if pending {
        Step::Wait
    } else if !spec_holds_own(waiting) {
        Step::Ended(End::Sent)
    } else if spec_own_failed(waiting) {
        Step::TakeOut(Unsent { why: Failure::NotSent, stopped: false })
    } else if spec_some_failed(waiting) {
        Step::TakeOut(Unsent { why: Failure::HeldUp, stopped: false })
    } else if enabled {
        Step::Wait
    } else {
        Step::TakeOut(Unsent { why: Failure::Stopped, stopped: false })
    }
}

/// BQ-4. The end of an unsent message, from the queue's answer to taking it
/// out.
pub closed spec fn spec_comes_to(unsent: Unsent, taken: Taken) -> End {
    match taken {
        Taken::Out => End::Failed(Removed { why: unsent.why }),
        Taken::Gone => End::Sent,
        Taken::Refused => End::StillQueued,
    }
}

/// BQ-4, BQ-5. What an unsent message comes to, where `running` is whether its
/// account goes on.
pub closed spec fn spec_settle(unsent: Unsent, taken: Taken, running: bool) -> Settled {
    Settled {
        end: spec_comes_to(unsent, taken),
        restart: running && taken is Out && unsent.stopped,
    }
}

/// Whether a step has the message taken out of the queue for this reason.
pub open spec fn spec_takes_out(step: Step, why: Failure) -> bool {
    step matches Step::TakeOut(unsent) && unsent.spec_why() == why
}

/// A message in a room's queue: matrix-sdk 0.20.1's `LocalEcho`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Waiting {
    /// Whether it is the message asked about, by its transaction ID.
    pub own: bool,
    /// Whether it failed for good, its `send_error`; never for a reaction,
    /// which has none.
    pub failed: bool,
}

/// Why a room's queue does not take a message.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// It holds a message that failed for good, and sends nothing behind it.
    HeldUp,
    /// It is stopped, and the user has not asked for this send again.
    Stopped,
}

/// Whether a room's queue takes a message.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Admission {
    /// It does.
    Take,
    /// It does, once it has been started.
    StartAndTake,
    /// It does not: nothing is queued.
    Refused(Refusal),
}

/// What the wait for a message's outcome met: a report of the room's queue
/// (matrix-sdk 0.20.1's `RoomSendQueueUpdate`), or the end of the wait.
/// `own` is whether the report's transaction ID is the message's.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Heard {
    /// `SentEvent`: the homeserver has a message.
    Sent {
        /// Whether it is this one.
        own: bool,
    },
    /// `CancelledLocalEvent`: a message was taken out of the queue.
    Cancelled {
        /// Whether it is this one.
        own: bool,
    },
    /// `SendError`: a message failed, and is still in the queue.
    Failed {
        /// Whether it is this one.
        own: bool,
        /// Whether the room's queue runs, read when the report was heard and
        /// before anything is taken out.
        enabled: bool,
    },
    /// Every other report: `NewLocalEvent`, `ReplacedLocalEvent`,
    /// `RetryEvent` and `MediaUpload`.
    Other,
    /// The queue gives no more reports, or could not be read after reports
    /// were missed.
    Lost,
    /// The time the message has to arrive is over.
    Elapsed,
    /// The message's account has been told to stop. It is asked before the
    /// account's queues are switched off, and before any report still held.
    Stopping,
}

/// Why a message was not sent.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    /// The homeserver did not take it, or could not be reached.
    NotSent,
    /// Another message failed and holds up the queue.
    HeldUp,
    /// The queue is stopped.
    Stopped,
    /// The queue could no longer be heard or read.
    Lost,
    /// Nothing was heard of it in time.
    NoAnswer,
}

/// What the shell does next with a message in the queue. It is neither `Copy`
/// nor `Clone`, since it may carry an [`Unsent`].
pub enum Step {
    /// Wait for the next report.
    Wait,
    /// Report this end: [`End::Sent`], [`End::Cancelled`] or, of an account
    /// that stops, [`End::StillQueued`]. Nothing is taken out, and no queue is
    /// started.
    Ended(End),
    /// Take the message out of the queue, then ask [`Unsent::settle`].
    TakeOut(Unsent),
}

/// A message that was not sent and may still be in the queue. Its fields are
/// private and it cannot be copied. It does not say why it was not sent: what
/// the user is told comes from [`Unsent::settle`] (BQ-4).
pub struct Unsent {
    /// Why it was not sent.
    why: Failure,
    /// Whether its own failure stopped the queue.
    stopped: bool,
}

/// What became of taking a message out of the queue: the answer of
/// matrix-sdk 0.20.1's `SendHandle::abort`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Taken {
    /// `Ok(true)`: it was there, and is out. If its request was on its way,
    /// the room may still get the message, and matrix-sdk then redacts it.
    Out,
    /// `Ok(false)`: it was no longer there.
    Gone,
    /// An error: the store refused, and it may still be there.
    Refused,
}

/// The one end of a send, which the user is told.
#[derive(PartialEq, Eq)]
pub enum End {
    /// The homeserver has the message.
    Sent,
    /// The message was taken back by somebody else before it was known to be
    /// sent. The room gets it at most to be redacted.
    Cancelled,
    /// The message was not known to be sent, and is out of the queue. The room
    /// gets it at most to be redacted.
    Failed(Removed),
    /// The message may still be in the queue, which may still send it: it could
    /// not be taken out, or its account stops and keeps it for its next start.
    /// Sent again, the room could get it twice.
    StillQueued,
}

/// A failed message that was taken out of the queue. Its field is private:
/// the only way to one is [`Unsent::settle`] with [`Taken::Out`] (BQ-4).
#[derive(PartialEq, Eq)]
pub struct Removed {
    /// Why it was not sent.
    why: Failure,
}

/// What an unsent message comes to.
#[derive(PartialEq, Eq)]
pub struct Settled {
    /// The end to report.
    pub end: End,
    /// Whether the room's queue is started again first.
    pub restart: bool,
}

impl Unsent {
    /// Why the message was not sent.
    pub closed spec fn spec_why(self) -> Failure {
        self.why
    }

    /// Whether the message's own failure stopped the queue.
    pub closed spec fn spec_stopped(self) -> bool {
        self.stopped
    }

    /// BQ-5. Only a message that failed itself has stopped the queue.
    #[verifier::type_invariant]
    spec fn stopped_by_its_own_failure(self) -> bool {
        self.stopped ==> self.why is NotSent
    }

    /// Decides what the message comes to, from what became of taking it out
    /// of the queue, and from whether its account is `running`: it has not been
    /// told to stop, read once the queue has answered.
    ///
    /// - BQ-4: it failed, for the reason it was to be taken out for, exactly
    ///   when it was taken out; it was sent exactly when it was no longer
    ///   there; and it may still go exactly when it could not be taken out.
    /// - BQ-5: the queue is started again exactly when the message was taken
    ///   out, its own failure had stopped the queue, and the account is
    ///   running: never for one that stops.
    /// - BQ-8: the function has no precondition and never panics.
    pub fn settle(self, taken: Taken, running: bool) -> (settled: Settled)
        ensures
            settled == spec_settle(self, taken, running),
            // BQ-4, told by what became of taking it out.
            settled.end is Failed <==> taken is Out,
            settled.end is Sent <==> taken is Gone,
            settled.end is StillQueued <==> taken is Refused,
            settled.end matches End::Failed(removed) ==> removed.spec_why() == self.spec_why(),
            // BQ-5.
            settled.restart <==> taken is Out && self.spec_stopped() && running,
            settled.restart ==> running,
            settled.restart ==> self.spec_why() is NotSent,
    {
        proof {
            use_type_invariant(&self);
        }
        let end = match taken {
            Taken::Out => End::Failed(Removed { why: self.why }),
            Taken::Gone => End::Sent,
            Taken::Refused => End::StillQueued,
        };
        Settled { end, restart: self.stopped && running && matches!(taken, Taken::Out) }
    }
}

impl Removed {
    /// Why the message was not sent.
    pub closed spec fn spec_why(self) -> Failure {
        self.why
    }

    /// Why the message was not sent.
    ///
    /// BQ-4: the reason [`Unsent::settle`] was given it with.
    pub fn why(&self) -> (why: Failure)
        ensures
            why == self.spec_why(),
    {
        self.why
    }
}

/// What a walk over a queue finds.
struct Held {
    /// Whether it holds the message asked about.
    own: bool,
    /// Whether it holds that message, and it failed for good.
    own_failed: bool,
    /// Whether some message failed for good.
    some_failed: bool,
}

/// BQ-1, BQ-3. Walks over what a queue holds, once.
fn walk(waiting: &[Waiting]) -> (held: Held)
    ensures
        held.own == spec_holds_own(waiting@),
        held.own_failed == spec_own_failed(waiting@),
        held.some_failed == spec_some_failed(waiting@),
{
    let mut held = Held { own: false, own_failed: false, some_failed: false };
    let mut at: usize = 0;
    while at < waiting.len()
        invariant
            at <= waiting@.len(),
            held.own <==> exists|i: int| 0 <= i < at && (#[trigger] waiting@[i]).own,
            held.own_failed <==> exists|i: int|
                0 <= i < at && (#[trigger] waiting@[i]).own && waiting@[i].failed,
            held.some_failed <==> exists|i: int| 0 <= i < at && (#[trigger] waiting@[i]).failed,
        decreases waiting.len() - at,
    {
        let message = waiting[at];
        held.own = held.own || message.own;
        held.own_failed = held.own_failed || (message.own && message.failed);
        held.some_failed = held.some_failed || message.failed;
        at += 1;
    }
    held
}

/// Decides whether a room's queue takes a message of a broadcast, from what it
/// holds (`waiting`, whose `own` is not read: the message is not there yet),
/// whether it runs, and whether the user asked for this send `again` after it
/// failed.
///
/// - BQ-1: a queue that holds a message that failed for good refuses, whether
///   it runs or not and also when the user asks again. Any other takes the
///   message when it runs. A stopped one is started, and takes it, exactly
///   when the user asks again, and refuses otherwise.
/// - BQ-8: the function has no precondition and never panics.
pub fn admit(waiting: &[Waiting], enabled: bool, again: bool) -> (admission: Admission)
    ensures
        admission == spec_admit(waiting@, enabled, again),
        // BQ-1, each answer exactly when.
        admission == Admission::Refused(Refusal::HeldUp) <==> exists|i: int|
            0 <= i < waiting@.len() && (#[trigger] waiting@[i]).failed,
        admission == Admission::Refused(Refusal::Stopped) <==> !enabled && !again && forall|i: int|
            0 <= i < waiting@.len() ==> !(#[trigger] waiting@[i]).failed,
        admission is StartAndTake <==> !enabled && again && forall|i: int|
            0 <= i < waiting@.len() ==> !(#[trigger] waiting@[i]).failed,
        admission is Take <==> enabled && forall|i: int|
            0 <= i < waiting@.len() ==> !(#[trigger] waiting@[i]).failed,
{
    if walk(waiting).some_failed {
        Admission::Refused(Refusal::HeldUp)
    } else if enabled {
        Admission::Take
    } else if again {
        Admission::StartAndTake
    } else {
        Admission::Refused(Refusal::Stopped)
    }
}

/// Decides what follows from one thing the wait for a message met.
///
/// - BQ-2: the send ended when the message was sent or cancelled. The message
///   is taken out when it failed, when another one failed, when the queue can
///   no longer be heard, and when its time is over. When its account stops,
///   the send ends with the message left in the queue. Of anything else the
///   wait goes on.
/// - BQ-4: no step says that the message failed.
/// - BQ-5: its own failure stopped the queue exactly when the queue was found
///   stopped as the failure was heard.
/// - BQ-8: the function has no precondition and never panics.
pub fn hear(heard: Heard) -> (step: Step)
    ensures
        step == spec_hear(heard),
        // BQ-2, each answer exactly when.
        step == Step::Ended(End::Sent) <==> heard == (Heard::Sent { own: true }),
        step == Step::Ended(End::Cancelled) <==> heard == (Heard::Cancelled { own: true }),
        step == Step::Ended(End::StillQueued) <==> heard is Stopping,
        step is Wait <==> heard == (Heard::Sent { own: false }) || heard == (Heard::Cancelled {
            own: false,
        }) || heard is Other,
        spec_takes_out(step, Failure::NotSent) <==> heard == (Heard::Failed {
            own: true,
            enabled: true,
        }) || heard == (Heard::Failed { own: true, enabled: false }),
        spec_takes_out(step, Failure::HeldUp) <==> heard == (Heard::Failed {
            own: false,
            enabled: true,
        }) || heard == (Heard::Failed { own: false, enabled: false }),
        spec_takes_out(step, Failure::Lost) <==> heard is Lost,
        spec_takes_out(step, Failure::NoAnswer) <==> heard is Elapsed,
        // BQ-4.
        step matches Step::Ended(end) ==> end is Sent || end is Cancelled || end is StillQueued,
        // BQ-5.
        step matches Step::TakeOut(unsent) ==> (unsent.spec_stopped() <==> heard == (Heard::Failed {
            own: true,
            enabled: false,
        })),
{
    match heard {
        Heard::Sent { own: true } => Step::Ended(End::Sent),
        Heard::Cancelled { own: true } => Step::Ended(End::Cancelled),
        Heard::Failed { own: true, enabled } => Step::TakeOut(
            Unsent { why: Failure::NotSent, stopped: !enabled },
        ),
        Heard::Failed { own: false, .. } => Step::TakeOut(
            Unsent { why: Failure::HeldUp, stopped: false },
        ),
        Heard::Lost => Step::TakeOut(Unsent { why: Failure::Lost, stopped: false }),
        Heard::Elapsed => Step::TakeOut(Unsent { why: Failure::NoAnswer, stopped: false }),
        Heard::Stopping => Step::Ended(End::StillQueued),
        Heard::Sent { own: false } | Heard::Cancelled { own: false } | Heard::Other => Step::Wait,
    }
}

/// Decides what follows from what the queue holds, asked after reports were
/// missed. `pending` is whether reports are still waiting to be read, seen
/// after the queue was: they may tell of this message, and are heard first.
///
/// - BQ-3: while reports wait to be read, the wait goes on, whatever the queue
///   holds; the shell asks again once it has read them. With none waiting, a
///   message the queue no longer holds was sent. One it holds is taken out when
///   it failed for good, else when another one did, else when the queue is
///   stopped; otherwise the wait goes on.
/// - BQ-4: no step says that the message failed.
/// - BQ-5: a failure found here did not stop the queue: matrix-sdk 0.20.1
///   notes a failure in the queue exactly when it does not stop the queue for
///   it.
/// - BQ-8: the function has no precondition and never panics.
pub fn look(waiting: &[Waiting], enabled: bool, pending: bool) -> (step: Step)
    ensures
        step == spec_look(waiting@, enabled, pending),
        // BQ-3, each answer exactly when.
        step == Step::Ended(End::Sent) <==> !pending && forall|i: int|
            0 <= i < waiting@.len() ==> !(#[trigger] waiting@[i]).own,
        spec_takes_out(step, Failure::NotSent) <==> !pending && spec_own_failed(waiting@),
        spec_takes_out(step, Failure::HeldUp) <==> !pending && spec_holds_own(waiting@)
            && !spec_own_failed(waiting@) && spec_some_failed(waiting@),
        spec_takes_out(step, Failure::Stopped) <==> !pending && spec_holds_own(waiting@)
            && !spec_some_failed(waiting@) && !enabled,
        step is Wait <==> pending || (spec_holds_own(waiting@) && !spec_some_failed(waiting@)
            && enabled),
        // BQ-4.
        step matches Step::Ended(end) ==> end is Sent,
        // BQ-5.
        step matches Step::TakeOut(unsent) ==> !unsent.spec_stopped(),
{
    if pending {
        return Step::Wait;
    }
    let held = walk(waiting);
    if !held.own {
        Step::Ended(End::Sent)
    } else if held.own_failed {
        Step::TakeOut(Unsent { why: Failure::NotSent, stopped: false })
    } else if held.some_failed {
        Step::TakeOut(Unsent { why: Failure::HeldUp, stopped: false })
    } else if enabled {
        Step::Wait
    } else {
        Step::TakeOut(Unsent { why: Failure::Stopped, stopped: false })
    }
}

/// BQ-6. What a send meets: something heard, or a look at the queue.
pub ghost enum Met {
    /// [`hear`] was asked.
    Heard(Heard),
    /// [`look`] was asked.
    Looked {
        /// What the queue held.
        waiting: Seq<Waiting>,
        /// Whether it ran.
        enabled: bool,
        /// Whether reports were still waiting to be read.
        pending: bool,
    },
}

/// BQ-6. The step after what a send met.
pub open spec fn spec_met(met: Met) -> Step {
    match met {
        Met::Heard(heard) => spec_hear(heard),
        Met::Looked { waiting, enabled, pending } => spec_look(waiting, enabled, pending),
    }
}

/// BQ-6. The end of a send that met these things in turn, where taking the
/// message out has the answer `taken`: the first of them that is not waited
/// after ends it. `None` while none did.
pub open spec fn spec_end(met: Seq<Met>, taken: Taken) -> Option<End>
    decreases met.len(),
{
    if met.len() == 0 {
        None
    } else {
        let before = spec_end(met.drop_last(), taken);
        if before is Some {
            before
        } else {
            match spec_met(met.last()) {
                Step::Wait => None,
                Step::Ended(end) => Some(end),
                Step::TakeOut(unsent) => Some(spec_comes_to(unsent, taken)),
            }
        }
    }
}

/// BQ-5. Whether the queue is started again after what a send met.
pub open spec fn spec_starts_again(met: Met, taken: Taken, running: bool) -> bool {
    spec_met(met) matches Step::TakeOut(unsent) && spec_settle(unsent, taken, running).restart
}

/// BQ-7. Where a message that was queued is.
pub ghost enum Place {
    /// In the queue, which may send it or be sending it.
    Queued,
    /// With the homeserver, and out of the queue: the room has it.
    Sent,
    /// Taken out of the queue while its request was on its way: the room may
    /// get it, and matrix-sdk then redacts it.
    OnItsWay,
    /// In neither: it was taken out before it was sent.
    Dropped,
}

/// BQ-7. Whether what a send met is true of a message at `place`: it was sent
/// or cancelled when a report says so; a queue that is looked at holds it only
/// while it is queued or on its way; and one that does not hold it, with no
/// report left to read, has sent it. The last is an assumption: it fails for a
/// message that somebody else took out while the report of it was missed.
pub open spec fn spec_true_of(met: Met, place: Place) -> bool {
    match met {
        Met::Heard(heard) => {
            &&& heard == (Heard::Sent { own: true }) ==> place is Sent
            &&& heard == (Heard::Cancelled { own: true }) ==> place is Dropped || place is OnItsWay
        },
        Met::Looked { waiting, pending, .. } => {
            &&& spec_holds_own(waiting) ==> place is Queued || place is OnItsWay
            &&& !spec_holds_own(waiting) ==> !(place is Queued)
            &&& !spec_holds_own(waiting) && !pending ==> place is Sent
        },
    }
}

/// BQ-7. Whether a message may have come from `before` to `after` by itself,
/// between what was met and the queue's answer to taking it out: it stayed
/// where it was, or the queue sent it.
pub open spec fn spec_passes(before: Place, after: Place) -> bool {
    after == before || (before is Queued && after is Sent)
}

/// BQ-7. Whether taking a message out may have the answer `taken` and move it
/// from `before` to `after`. matrix-sdk 0.20.1 answers that a message is out
/// also when its request is on its way. That one no longer in the queue was
/// sent is the assumption of [`spec_true_of`].
pub open spec fn spec_moves(before: Place, taken: Taken, after: Place) -> bool {
    match taken {
        Taken::Out => (before is Queued || before is OnItsWay) && (after is Dropped
            || after is OnItsWay),
        Taken::Gone => before is Sent && after is Sent,
        Taken::Refused => after == before,
    }
}

/// The end that a step gives a send that has none yet.
spec fn spec_gives(step: Step, taken: Taken) -> Option<End> {
    match step {
        Step::Wait => None,
        Step::Ended(end) => Some(end),
        Step::TakeOut(unsent) => Some(spec_comes_to(unsent, taken)),
    }
}

/// The end of a send that met one thing.
proof fn lemma_end_of_one(met: Met, taken: Taken)
    ensures
        spec_end(seq![met], taken) == spec_gives(spec_met(met), taken),
{
    reveal_with_fuel(spec_end, 2);
}

/// The end of a send that met two things: the first's, or else the second's.
proof fn lemma_end_of_two(first: Met, second: Met, taken: Taken)
    ensures
        spec_end(seq![first, second], taken) == if spec_gives(spec_met(first), taken) is Some {
            spec_gives(spec_met(first), taken)
        } else {
            spec_gives(spec_met(second), taken)
        },
{
    lemma_end_of_one(first, taken);
    assert(seq![first, second].drop_last() =~= seq![first]);
}

/// BQ-1, in values.
pub proof fn lemma_bq1_admission_in_values()
    ensures
        ({
            let fine = Waiting { own: false, failed: false };
            let failed = Waiting { own: false, failed: true };
            // An empty queue.
            &&& spec_admit(seq![], true, false) == Admission::Take
            &&& spec_admit(seq![], true, true) == Admission::Take
            &&& spec_admit(seq![], false, false) == Admission::Refused(Refusal::Stopped)
            &&& spec_admit(seq![], false, true)
                == Admission::StartAndTake
            // Messages that only wait do not hold it up.
            &&& spec_admit(seq![fine, fine], true, false) == Admission::Take
            &&& spec_admit(seq![fine, fine], false, true)
                == Admission::StartAndTake
            // One that failed does, wherever it stands and whatever is asked.
            &&& spec_admit(seq![failed, fine], true, false) == Admission::Refused(Refusal::HeldUp)
            &&& spec_admit(seq![fine, failed], true, true) == Admission::Refused(Refusal::HeldUp)
            &&& spec_admit(seq![fine, failed], false, false) == Admission::Refused(Refusal::HeldUp)
            &&& spec_admit(seq![failed, fine], false, true) == Admission::Refused(Refusal::HeldUp)
        }),
{
}

/// BQ-3, in values: a look with this message (`own`), a message that waits and
/// one that failed for good.
pub proof fn lemma_bq3_a_look_in_values()
    ensures
        ({
            let own = Waiting { own: true, failed: false };
            let own_failed = Waiting { own: true, failed: true };
            let fine = Waiting { own: false, failed: false };
            let failed = Waiting { own: false, failed: true };
            // It is gone, whatever else the queue holds and whether it runs.
            &&& spec_look(seq![], true, false) == Step::Ended(End::Sent)
            &&& spec_look(seq![], false, false) == Step::Ended(End::Sent)
            &&& spec_look(seq![failed, fine], false, false) == Step::Ended(
                End::Sent,
            )
            // It waits behind another one.
            &&& spec_look(seq![fine, own], true, false) == Step::Wait
            &&& spec_takes_out(
                spec_look(seq![fine, own], false, false),
                Failure::Stopped,
            )
            // Another one failed.
            &&& spec_takes_out(spec_look(seq![failed, own], true, false), Failure::HeldUp)
            &&& spec_takes_out(
                spec_look(seq![own, failed], false, false),
                Failure::HeldUp,
            )
            // Its own failure comes before another's.
            &&& spec_takes_out(spec_look(seq![own_failed], true, false), Failure::NotSent)
            &&& spec_takes_out(
                spec_look(seq![failed, own_failed], false, false),
                Failure::NotSent,
            )
            // Reports that wait to be read come before all of these.
            &&& spec_look(seq![], true, true) == Step::Wait
            &&& spec_look(seq![own], false, true) == Step::Wait
            &&& spec_look(seq![own_failed], true, true) == Step::Wait
            &&& spec_look(seq![failed, own], false, true) == Step::Wait
        }),
{
    let own_failed = Waiting { own: true, failed: true };
    assert(seq![own_failed][0].own);
}

/// BQ-4, BQ-5. The queue is started again exactly after the message's own
/// failure that stopped it, once the message is out, while its account runs:
/// never after another's failure, a look, a lost queue, the end of the time or
/// a stop, and never for an account that stops before the queue has answered.
pub proof fn lemma_bq5_started_again_only_after_its_own_failure(
    met: Met,
    taken: Taken,
    running: bool,
)
    ensures
        spec_starts_again(met, taken, running) <==> met == Met::Heard(
            Heard::Failed { own: true, enabled: false },
        ) && taken is Out && running,
{
}

/// BQ-6. Every send has one end: it has one at the latest when its time is
/// over, the queue is lost or its account stops, whatever it met before, and
/// nothing it meets after its end changes that. A send that has none when its
/// account stops leaves the message in the queue.
pub proof fn lemma_bq6_every_send_has_one_end(met: Seq<Met>, more: Seq<Met>, taken: Taken)
    ensures
        spec_end(met.push(Met::Heard(Heard::Elapsed)), taken) is Some,
        spec_end(met.push(Met::Heard(Heard::Lost)), taken) is Some,
        spec_end(met.push(Met::Heard(Heard::Stopping)), taken) is Some,
        spec_end(met, taken) is None ==> spec_end(met.push(Met::Heard(Heard::Stopping)), taken)
            == Some(End::StillQueued),
        spec_end(met, taken) is Some ==> spec_end(met + more, taken) == spec_end(met, taken),
    decreases more.len(),
{
    assert(met.push(Met::Heard(Heard::Stopping)).drop_last() =~= met);
    if more.len() != 0 {
        lemma_bq6_every_send_has_one_end(met, more.drop_last(), taken);
        assert((met + more).drop_last() =~= met + more.drop_last());
    }
}

/// BQ-6, in values: a message that waits behind another one until it is sent,
/// one whose own failure is heard, one that nothing is heard of, and one whose
/// account stops, before and after its failure is heard.
pub proof fn lemma_bq6_sends_in_values()
    ensures
        ({
            let other_sent = Met::Heard(Heard::Sent { own: false });
            let sent = Met::Heard(Heard::Sent { own: true });
            let failed = Met::Heard(Heard::Failed { own: true, enabled: false });
            let over = Met::Heard(Heard::Elapsed);
            let stopping = Met::Heard(Heard::Stopping);
            &&& spec_end(seq![other_sent], Taken::Out) is None
            &&& spec_end(seq![other_sent, sent], Taken::Out) == Some(End::Sent)
            &&& spec_end(seq![failed], Taken::Out) is Some
            &&& spec_end(seq![failed], Taken::Out)->0 is Failed
            &&& spec_end(seq![failed], Taken::Gone) == Some(End::Sent)
            &&& spec_end(seq![over], Taken::Gone) == Some(End::Sent)
            &&& spec_end(seq![over], Taken::Refused) == Some(End::StillQueued)
            &&& spec_end(seq![other_sent, stopping], Taken::Out) == Some(End::StillQueued)
            &&& spec_end(seq![stopping, failed], Taken::Out) == Some(End::StillQueued)
            &&& spec_end(seq![failed, stopping], Taken::Out) is Some
            &&& spec_end(seq![failed, stopping], Taken::Out)->0 is Failed
        }),
{
    let other_sent = Met::Heard(Heard::Sent { own: false });
    let sent = Met::Heard(Heard::Sent { own: true });
    let failed = Met::Heard(Heard::Failed { own: true, enabled: false });
    let over = Met::Heard(Heard::Elapsed);
    let stopping = Met::Heard(Heard::Stopping);
    lemma_end_of_one(other_sent, Taken::Out);
    lemma_end_of_one(failed, Taken::Out);
    lemma_end_of_one(failed, Taken::Gone);
    lemma_end_of_one(over, Taken::Gone);
    lemma_end_of_one(over, Taken::Refused);
    lemma_end_of_two(other_sent, sent, Taken::Out);
    lemma_end_of_two(other_sent, stopping, Taken::Out);
    lemma_end_of_two(stopping, failed, Taken::Out);
    lemma_end_of_two(failed, stopping, Taken::Out);
}

/// BQ-7. A room keeps a message once: what the user is told of a send is so.
/// The message was at `before` when the send met what ended it, at `now` when
/// the queue answered to taking it out, and at `after` from then on. One said
/// to be sent is with the homeserver. One said to have failed, or to be
/// cancelled, is out of the queue, and in the room at most to be redacted, so
/// another try is the only one that can stay there.
pub proof fn lemma_bq7_what_an_end_says_is_so(
    met: Met,
    taken: Taken,
    before: Place,
    now: Place,
    after: Place,
)
    requires
        spec_true_of(met, before),
        spec_passes(before, now),
        spec_moves(now, taken, after),
    ensures
        spec_end(seq![met], taken) matches Some(end) ==> {
            &&& end is Sent ==> after is Sent
            &&& end is Failed ==> after is Dropped || after is OnItsWay
            &&& end is Cancelled ==> after is Dropped || after is OnItsWay
        },
{
    lemma_end_of_one(met, taken);
}

/// BQ-7, in values: the model holds what the queue does, so that the lemma
/// above is not empty where it matters. A message may be sent after a look
/// that still held it, or after its time was over; and one taken out may be on
/// its way.
pub proof fn lemma_bq7_ways_of_a_message_in_values()
    ensures
        ({
            let own = Waiting { own: true, failed: false };
            let looked = Met::Looked { waiting: seq![own], enabled: false, pending: false };
            let over = Met::Heard(Heard::Elapsed);
            // Sent between what was met and the answer.
            &&& spec_true_of(looked, Place::Queued)
            &&& spec_true_of(over, Place::Queued)
            &&& spec_passes(Place::Queued, Place::Sent)
            &&& spec_moves(Place::Sent, Taken::Gone, Place::Sent)
            &&& spec_end(seq![looked], Taken::Gone) == Some(End::Sent)
            &&& spec_end(seq![over], Taken::Gone) == Some(
                End::Sent,
            )
            // Taken out, while its request was on its way or not.
            &&& spec_moves(Place::Queued, Taken::Out, Place::OnItsWay)
            &&& spec_moves(Place::Queued, Taken::Out, Place::Dropped)
            &&& spec_end(seq![looked], Taken::Out) is Some
            &&& spec_end(
                seq![looked],
                Taken::Out,
            )->0 is Failed
            // Taken back by somebody else, the same.
            &&& spec_true_of(Met::Heard(Heard::Cancelled { own: true }), Place::OnItsWay)
            &&& spec_true_of(
                Met::Heard(Heard::Cancelled { own: true }),
                Place::Dropped,
            )
            // Never both out of the queue and there to stay.
            &&& !spec_moves(Place::Queued, Taken::Out, Place::Sent)
            &&& !spec_moves(Place::Sent, Taken::Out, Place::Sent)
        }),
{
    let own = Waiting { own: true, failed: false };
    let looked = Met::Looked { waiting: seq![own], enabled: false, pending: false };
    let over = Met::Heard(Heard::Elapsed);
    assert(seq![own][0].own);
    lemma_end_of_one(looked, Taken::Gone);
    lemma_end_of_one(looked, Taken::Out);
    lemma_end_of_one(over, Taken::Gone);
}

} // verus!
