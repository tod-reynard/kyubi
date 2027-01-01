// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Which avatar an account loads next, which wait, and which images a window
//! keeps, so that what is on the screen comes before what was scrolled past,
//! and neither the line nor the images grow without end (D1155).
//!
//! Component 180 of [verification.md](../../../docs/verification.md),
//! properties AV-1 to AV-10. Each account's actor has a [`Queue`]. It is told
//! what the interface draws ([`Queue::ask`]) and answers which loads begin.
//! Each of these looks into the account's own store, waits a random time
//! (D11) and is [`Queue::ready`] to ask the homeserver; [`Queue::next`] says
//! which one does. The window asks [`tell`] what to say of an avatar it draws
//! without an image, and [`lets_go`] which image it drops.
use vstd::prelude::*;

verus! {

/// How many avatars an account fetches at a time.
pub const AT_ONCE: usize = 4;

/// How many may wait for that.
pub const WAITING_MOST: usize = 256;

/// How many images a window keeps.
pub const KEPT_MOST: usize = 1024;

/// An avatar that is wanted. Which one and for which room are numbers the
/// shell gives out. One avatar wanted for two rooms is two wants, since each
/// room has rules of its own.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Want {
    /// Which avatar.
    pub avatar: u64,
    /// The room it is shown for.
    pub room: Option<u64>,
    /// Whether the homeserver may be asked for it.
    pub asks: bool,
}

/// What the interface says of a want.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Ask {
    /// The want.
    pub want: Want,
    /// Whether it is asked for: for the first time, or again since something
    /// changed. Otherwise it was asked for before and is still drawn, or again.
    pub anew: bool,
}

/// One attempt to load a want. A later attempt at the same want has another
/// number while fewer than 2^64 - 1 steps were counted.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Run {
    /// The want.
    pub want: Want,
    /// The attempt.
    pub number: u64,
}

/// A want that waits.
#[derive(Clone, Copy)]
pub struct Waiting {
    /// The attempt that waits.
    pub run: Run,
    /// The last batch that named it: a later one has a greater number.
    pub batch: u64,
    /// When it became ready to ask the homeserver, if it is.
    pub ready: Option<u64>,
    /// Whether it was asked for anew after the attempt began and before it was
    /// ready, when the rules are read again.
    pub again: bool,
}

/// A want that is being fetched.
#[derive(Clone, Copy)]
pub struct Going {
    /// The attempt.
    pub run: Run,
    /// Whether it was asked for anew since.
    pub again: bool,
}

/// What a [`Queue`] holds: what waits, the newest batch first, and what is
/// being fetched. `clock` counts batches and wants that became ready.
pub ghost struct Line {
    /// What waits.
    pub waiting: Seq<Waiting>,
    /// What is being fetched.
    pub going: Seq<Going>,
    /// The steps counted.
    pub clock: u64,
}

/// Whether `want` waits.
pub open spec fn spec_waits(line: Line, want: Want) -> bool {
    exists|i: int| 0 <= i < line.waiting.len() && (#[trigger] line.waiting[i]).run.want == want
}

/// Whether `want` is being fetched.
pub open spec fn spec_goes(line: Line, want: Want) -> bool {
    exists|i: int| 0 <= i < line.going.len() && (#[trigger] line.going[i]).run.want == want
}

/// AV-1. Whether no want is there twice.
pub open spec fn spec_apart(line: Line) -> bool {
    &&& forall|i: int, j: int|
        0 <= i < j < line.waiting.len() ==> (#[trigger] line.waiting[i]).run.want != (
        #[trigger] line.waiting[j]).run.want
    &&& forall|i: int, j: int|
        0 <= i < j < line.going.len() ==> (#[trigger] line.going[i]).run.want != (
        #[trigger] line.going[j]).run.want
    &&& forall|i: int, j: int|
        0 <= i < line.waiting.len() && 0 <= j < line.going.len() ==> (
        #[trigger] line.waiting[i]).run.want != (#[trigger] line.going[j]).run.want
}

/// AV-3. Whether the newest batch stands first, and no number is ahead of the
/// clock.
pub open spec fn spec_in_order(line: Line) -> bool {
    &&& forall|i: int, j: int|
        0 <= i < j < line.waiting.len() ==> (#[trigger] line.waiting[i]).batch >= (
        #[trigger] line.waiting[j]).batch
    &&& forall|i: int|
        0 <= i < line.waiting.len() ==> (#[trigger] line.waiting[i]).batch <= line.clock
            && line.waiting[i].run.number <= line.clock
}

/// AV-1 to AV-3. What is so of every queue.
pub open spec fn spec_holds(line: Line) -> bool {
    &&& spec_apart(line)
    &&& spec_in_order(line)
    &&& line.waiting.len() <= WAITING_MOST
    &&& line.going.len() <= AT_ONCE
}

/// The next step of the clock, which stands still at its greatest number.
pub open spec fn spec_tick(clock: u64) -> u64 {
    if clock == u64::MAX {
        clock
    } else {
        (clock + 1) as u64
    }
}

/// The place where `want` waits. It is asked only where it does.
pub open spec fn spec_place(waiting: Seq<Waiting>, want: Want) -> int {
    choose|i: int| 0 <= i < waiting.len() && (#[trigger] waiting[i]).run.want == want
}

/// AV-3, AV-5, AV-6. The line after one want of the batch `now` was named. One
/// that is being fetched stays where it is. One that waits goes to the front.
/// Any other does too if it is asked for anew, and is left alone if not.
pub open spec fn spec_named(line: Line, ask: Ask, now: u64) -> Line {
    if spec_goes(line, ask.want) {
        Line {
            going: Seq::new(
                line.going.len(),
                |i: int|
                    if line.going[i].run.want == ask.want {
                        Going { again: line.going[i].again || ask.anew, ..line.going[i] }
                    } else {
                        line.going[i]
                    },
            ),
            ..line
        }
    } else if spec_waits(line, ask.want) {
        let at = spec_place(line.waiting, ask.want);
        let was = line.waiting[at];
        // A load that this very batch began is not asked for again by it.
        let again = was.again || (ask.anew && was.ready is None && was.run.number != now);
        Line {
            waiting: seq![Waiting { batch: now, again, ..was }] + line.waiting.remove(at),
            ..line
        }
    } else if ask.anew {
        let run = Run { want: ask.want, number: now };
        Line {
            waiting: seq![Waiting { run, batch: now, ready: None, again: false }] + line.waiting,
            ..line
        }
    } else {
        line
    }
}

/// AV-3. The line after the whole batch, the last of it first, so that its
/// first stands in front.
pub open spec fn spec_batch(line: Line, asks: Seq<Ask>, now: u64) -> Line
    decreases asks.len(),
{
    if asks.len() == 0 {
        line
    } else {
        spec_named(spec_batch(line, asks.drop_first(), now), asks[0], now)
    }
}

/// AV-4. The line cut to those that may wait.
pub open spec fn spec_cut(line: Line) -> Line {
    if line.waiting.len() <= WAITING_MOST {
        line
    } else {
        Line { waiting: line.waiting.take(WAITING_MOST as int), ..line }
    }
}

/// AV-3, AV-4. The line once `asks` were named.
pub open spec fn spec_asked(line: Line, asks: Seq<Ask>) -> Line {
    let now = spec_tick(line.clock);
    spec_cut(spec_batch(Line { clock: now, ..line }, asks, now))
}

/// AV-5. The attempts that begin with the batch `now`, among the first `n` that
/// wait.
pub open spec fn spec_begun(waiting: Seq<Waiting>, now: u64, n: int) -> Seq<Run>
    decreases n,
{
    if n <= 0 {
        seq![]
    } else {
        let before = spec_begun(waiting, now, n - 1);
        if waiting[n - 1].run.number == now {
            before.push(waiting[n - 1].run)
        } else {
            before
        }
    }
}

/// Whether the interface asks for `want` anew.
pub open spec fn spec_anew(asks: Seq<Ask>, want: Want) -> bool {
    exists|i: int| 0 <= i < asks.len() && (#[trigger] asks[i]).want == want && asks[i].anew
}

/// Whether the interface names `want` at all.
pub open spec fn spec_names(asks: Seq<Ask>, want: Want) -> bool {
    exists|i: int| 0 <= i < asks.len() && (#[trigger] asks[i]).want == want
}

/// AV-3. Whether each want that `asks` names stands before each that it does
/// not.
pub open spec fn spec_named_stand_first(line: Line, asks: Seq<Ask>) -> bool {
    forall|i: int, j: int|
        0 <= i < line.waiting.len() && 0 <= j < line.waiting.len() && spec_names(
            asks,
            (#[trigger] line.waiting[i]).run.want,
        ) && !spec_names(asks, (#[trigger] line.waiting[j]).run.want) ==> i < j
}

/// AV-4. Whether nobody was put off while there was room, and what waited or is
/// asked for anew, and is not being fetched, now waits or was put off, one of
/// the two, and nothing else does.
pub open spec fn spec_none_is_lost(
    was: Line,
    asks: Seq<Ask>,
    now: Line,
    put_off: Seq<Want>,
) -> bool {
    &&& put_off.len() > 0 ==> now.waiting.len() == WAITING_MOST
    &&& forall|want: Want|
        #![trigger spec_waits(now, want)]
        #![trigger put_off.contains(want)]
        (spec_waits(was, want) || (spec_anew(asks, want) && !spec_goes(was, want))) <==> (
        spec_waits(now, want) || put_off.contains(want))
    &&& forall|want: Want| put_off.contains(want) ==> !#[trigger] spec_waits(now, want)
    &&& forall|want: Want| #[trigger] spec_goes(now, want) <==> spec_goes(was, want)
}

/// AV-5. Whether exactly the wants that did not wait before have a load of the
/// newest number: one that waited goes on with the load it has.
pub open spec fn spec_new_ones_begin(was: Line, now: Line) -> bool {
    forall|i: int|
        0 <= i < now.waiting.len() ==> ((#[trigger] now.waiting[i]).run.number == now.clock
            <==> !spec_waits(was, now.waiting[i].run.want))
}

/// AV-7. Whether `run` is nowhere in `line`.
pub open spec fn spec_gone(line: Line, run: Run) -> bool {
    &&& forall|i: int| 0 <= i < line.waiting.len() ==> (#[trigger] line.waiting[i]).run != run
    &&& forall|i: int| 0 <= i < line.going.len() ==> (#[trigger] line.going[i]).run != run
}

/// AV-3. Whether what waits at `i` is fetched next: it is ready, no ready one
/// is of a later batch, and of its own batch none became ready before it.
pub open spec fn spec_first(waiting: Seq<Waiting>, i: int) -> bool {
    &&& 0 <= i < waiting.len()
    &&& waiting[i].ready is Some
    &&& forall|j: int|
        0 <= j < waiting.len() && (#[trigger] waiting[j]).ready is Some && j != i ==> {
            ||| waiting[j].batch < waiting[i].batch
            ||| waiting[j].batch == waiting[i].batch && waiting[j].ready->0 > waiting[i].ready->0
            ||| waiting[j].batch == waiting[i].batch && waiting[j].ready->0 == waiting[i].ready->0
                && i < j
        }
}

/// What [`Queue::ask`] answers.
pub struct Asked {
    /// The loads to begin.
    pub begin: Vec<Run>,
    /// The wants that no longer wait, since too many do. The interface may ask
    /// for them again.
    pub put_off: Vec<Want>,
}

/// The avatars an account is to load.
pub struct Queue {
    waiting: Vec<Waiting>,
    going: Vec<Going>,
    clock: u64,
}

impl View for Queue {
    type V = Line;

    closed spec fn view(&self) -> Line {
        Line { waiting: self.waiting@, going: self.going@, clock: self.clock }
    }
}

/// What a window says of an avatar that it draws and has no image of.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tell {
    /// It asks for it.
    Ask,
    /// It says that it draws it still, or again.
    Still,
    /// Nothing: this frame said so already.
    Nothing,
}

impl Default for Queue {
    fn default() -> (queue: Queue)
        ensures
            queue@ == (Line { waiting: seq![], going: seq![], clock: 0 }),
    {
        Queue::new()
    }
}

impl Queue {
    /// AV-1 to AV-3, as an invariant.
    #[verifier::type_invariant]
    spec fn holds(self) -> bool {
        spec_holds(self@)
    }

    /// An empty queue.
    pub fn new() -> (queue: Queue)
        ensures
            queue@ == (Line { waiting: seq![], going: seq![], clock: 0 }),
    {
        let queue = Queue { waiting: Vec::new(), going: Vec::new(), clock: 0 };
        assert(queue@.waiting =~= seq![]);
        assert(queue@.going =~= seq![]);
        queue
    }

    /// The interface drew `asks` in one go: the next batch.
    ///
    /// - AV-1, AV-2: no want is there twice, and no more wait than may.
    /// - AV-3: what it names and waits stands before everything else, in its
    ///   order.
    /// - AV-4: what no longer fits is put off, from the end of the line, and
    ///   named. Nothing else is lost.
    /// - AV-5: a load begins for exactly those that were not there and stay.
    /// - AV-6: one that is there already and asked for anew begins no second
    ///   load. That it was is kept until the load ends.
    pub fn ask(&mut self, asks: &[Ask]) -> (asked: Asked)
        ensures
            final(self)@ == spec_asked(old(self)@, asks@),
            ({
                let was = old(self)@;
                let now = spec_tick(was.clock);
                let all = spec_batch(Line { clock: now, ..was }, asks@, now).waiting;
                let stay = final(self)@.waiting;
                &&& asked.begin@ == spec_begun(stay, now, stay.len() as int)
                &&& asked.put_off@ == Seq::new(
                    (all.len() - stay.len()) as nat,
                    |i: int| all[stay.len() + i].run.want,
                )
            }),
            // AV-1 to AV-3.
            spec_holds(final(self)@),
            // The same, each in words of its own.
            spec_named_stand_first(final(self)@, asks@),
            spec_none_is_lost(old(self)@, asks@, final(self)@, asked.put_off@),
            old(self)@.clock < u64::MAX ==> spec_new_ones_begin(old(self)@, final(self)@),
    {
        proof {
            use_type_invariant(&*self);
        }
        let ghost was = self@;
        let mut queue = Queue { waiting: Vec::new(), going: Vec::new(), clock: 0 };
        core::mem::swap(self, &mut queue);
        let now = tick(queue.clock);
        let mut waiting = queue.waiting;
        let mut going = queue.going;
        let ghost start = Line { clock: now, ..was };
        assert(waiting@ == was.waiting && going@ == was.going);
        let mut left = asks.len();
        assert(asks@.skip(asks@.len() as int) =~= seq![]);
        while left > 0
            invariant
                left <= asks.len(),
                spec_apart(start),
                spec_in_order(start),
                start.clock == now,
                (Line { waiting: waiting@, going: going@, clock: now }) == spec_batch(
                    start,
                    asks@.skip(left as int),
                    now,
                ),
            decreases left,
        {
            left -= 1;
            proof {
                let rest = asks@.skip(left as int);
                assert(rest.drop_first() =~= asks@.skip(left + 1));
                assert(rest[0] == asks@[left as int]);
                lemma_batch(start, asks@.skip(left + 1), now);
            }
            name(&mut waiting, &mut going, asks[left], now);
        }
        assert(asks@.skip(0) =~= asks@);
        let ghost all = waiting@;
        let ghost batch = spec_batch(start, asks@, now);
        proof {
            lemma_batch(start, asks@, now);
        }
        let mut put_off: Vec<Want> = Vec::new();
        let mut at = WAITING_MOST;
        while at < waiting.len()
            invariant
                WAITING_MOST <= at,
                waiting@ == all,
                all.len() > WAITING_MOST ==> at <= all.len(),
                all.len() <= WAITING_MOST ==> put_off@.len() == 0,
                put_off@ == Seq::new(
                    (at - WAITING_MOST) as nat,
                    |i: int| all[WAITING_MOST + i].run.want,
                ),
            decreases waiting.len() - at,
        {
            put_off.push(waiting[at].run.want);
            at += 1;
            assert(put_off@ =~= Seq::new(
                (at - WAITING_MOST) as nat,
                |i: int| all[WAITING_MOST + i].run.want,
            ));
        }
        waiting.truncate(WAITING_MOST);
        assert((Line { waiting: waiting@, going: going@, clock: now }) == spec_cut(batch)) by {
            if all.len() <= WAITING_MOST {
                assert(waiting@ =~= all);
            } else {
                assert(waiting@ =~= all.take(WAITING_MOST as int));
            }
        }
        let mut begin: Vec<Run> = Vec::new();
        let mut i = 0;
        while i < waiting.len()
            invariant
                i <= waiting.len(),
                begin@ == spec_begun(waiting@, now, i as int),
            decreases waiting.len() - i,
        {
            if waiting[i].run.number == now {
                begin.push(waiting[i].run);
            }
            i += 1;
        }
        let ghost cut = Line { waiting: waiting@, going: going@, clock: now };
        assert(put_off@ =~= Seq::new(
            (all.len() - waiting@.len()) as nat,
            |i: int| all[waiting@.len() + i].run.want,
        ));
        proof {
            lemma_cut(was, start, asks@, now, cut, put_off@);
        }
        *self = Queue { waiting, going, clock: now };
        Asked { begin, put_off }
    }

    /// The load `run` found nothing in the account's store and has waited its
    /// time: it may ask the homeserver, by rules that are read anew then. Says
    /// whether it still waits: one that was put off is over, and changes
    /// nothing but the clock (AV-7).
    pub fn ready(&mut self, run: Run) -> (waits: bool)
        ensures
            waits <==> exists|i: int|
                0 <= i < old(self)@.waiting.len() && (#[trigger] old(self)@.waiting[i]).run == run,
            ({
                let was = old(self)@;
                let now = spec_tick(was.clock);
                let is_it = |i: int| was.waiting[i].run == run && was.waiting[i].ready is None;
                &&& final(self)@.going == was.going
                &&& final(self)@.clock == now
                &&& final(self)@.waiting == Seq::new(
                    was.waiting.len(),
                    |i: int|
                        if is_it(i) {
                            Waiting { ready: Some(now), again: false, ..was.waiting[i] }
                        } else {
                            was.waiting[i]
                        },
                )
            }),
    {
        proof {
            use_type_invariant(&*self);
        }
        let ghost was = self@;
        let mut queue = Queue { waiting: Vec::new(), going: Vec::new(), clock: 0 };
        core::mem::swap(self, &mut queue);
        let now = tick(queue.clock);
        let mut waiting = queue.waiting;
        let going = queue.going;
        let found = place(&waiting, run.want);
        let mut waits = false;
        if let Some(at) = found {
            let one = waiting[at];
            if one.run.number == run.number {
                waits = true;
                assert(one.run == run);
                if one.ready.is_none() {
                    waiting.set(at, Waiting { ready: Some(now), again: false, ..one });
                }
            }
        }
        proof {
            let after = Seq::new(
                was.waiting.len(),
                |i: int|
                    if was.waiting[i].run == run && was.waiting[i].ready is None {
                        Waiting { ready: Some(now), again: false, ..was.waiting[i] }
                    } else {
                        was.waiting[i]
                    },
            );
            assert(waiting@ =~= after);
            assert forall|i: int| 0 <= i < waiting@.len() implies (#[trigger] waiting@[i]).run
                == was.waiting[i].run && waiting@[i].batch == was.waiting[i].batch by {}
        }
        *self = Queue { waiting, going, clock: now };
        waits
    }

    /// Which load asks the homeserver now, if one may.
    ///
    /// - AV-2: one may while fewer than four are being fetched.
    /// - AV-3: of those that are ready it is one of the newest batch, and of
    ///   that batch the one that became ready first, which a random time decided
    ///   (D11).
    #[expect(
        clippy::should_implement_trait,
        reason = "it is no iterator: after `None` it may give a load again"
    )]
    pub fn next(&mut self) -> (run: Option<Run>)
        ensures
            ({
                let was = old(self)@;
                let now = final(self)@;
                &&& run is Some <==> was.going.len() < AT_ONCE && exists|i: int|
                    0 <= i < was.waiting.len() && (#[trigger] was.waiting[i]).ready is Some
                &&& run is None ==> now == was
                &&& run matches Some(run) ==> exists|i: int| #[trigger]
                    spec_first(was.waiting, i) && run == was.waiting[i].run && now == (Line {
                        waiting: was.waiting.remove(i),
                        going: was.going.push(Going { run, again: false }),
                        clock: was.clock,
                    })
            }),
    {
        proof {
            use_type_invariant(&*self);
        }
        let ghost was = self@;
        if self.going.len() >= AT_ONCE {
            return None;
        }
        let mut best: Option<usize> = None;
        let mut i = 0;
        while i < self.waiting.len()
            invariant
                i <= self.waiting.len(),
                match best {
                    None => forall|j: int|
                        0 <= j < i ==> (#[trigger] self.waiting@[j]).ready is None,
                    Some(at) => at < i && spec_first(self.waiting@.take(i as int), at as int),
                },
            decreases self.waiting.len() - i,
        {
            let ghost before = self.waiting@.take(i as int);
            let ghost after = self.waiting@.take(i + 1);
            assert(forall|j: int| 0 <= j < i ==> #[trigger] after[j] == before[j]);
            assert(after[i as int] == self.waiting@[i as int]);
            if let Some(since) = self.waiting[i].ready {
                best =
                if let Some(at) = best {
                    let one = self.waiting[at];
                    assert(one == before[at as int]);
                    let first = match one.ready {
                        Some(its) => self.waiting[i].batch < one.batch || (self.waiting[i].batch
                            == one.batch && since >= its),
                        None => false,
                    };
                    if first {
                        assert(spec_first(after, at as int));
                        Some(at)
                    } else {
                        assert(spec_first(after, i as int));
                        Some(i)
                    }
                } else {
                    assert(spec_first(after, i as int));
                    Some(i)
                };
            } else {
                assert(best is Some ==> spec_first(after, best->0 as int));
            }
            i += 1;
        }
        assert(self.waiting@.take(self.waiting@.len() as int) =~= self.waiting@);
        let at = best?;
        assert(spec_first(was.waiting, at as int));
        let mut queue = Queue { waiting: Vec::new(), going: Vec::new(), clock: 0 };
        core::mem::swap(self, &mut queue);
        let clock = queue.clock;
        let mut waiting = queue.waiting;
        let mut going = queue.going;
        let run = waiting.remove(at).run;
        going.push(Going { run, again: false });
        proof {
            lemma_without(was.waiting, at as int);
            let now = Line { waiting: waiting@, going: going@, clock };
            assert(waiting@ == was.waiting.remove(at as int));
            assert(going@ == was.going.push(Going { run, again: false }));
            assert(spec_apart(now));
            assert(spec_in_order(now));
        }
        *self = Queue { waiting, going, clock };
        Some(run)
    }

    /// The load `run` is over; `came` says whether the image did. Says whether
    /// to ask for the want once more: it was asked for anew after this load
    /// read the rules, and did not come (AV-6). One that is no longer there
    /// changes nothing (AV-7).
    #[expect(clippy::collapsible_if, reason = "Verus does not support `if let` chains")]
    pub fn ended(&mut self, run: Run, came: bool) -> (once_more: bool)
        ensures
            ({
                let was = old(self)@;
                let now = final(self)@;
                ||| exists|i: int|
                    0 <= i < was.waiting.len() && (#[trigger] was.waiting[i]).run == run && now == (
                    Line { waiting: was.waiting.remove(i), ..was }) && once_more == (
                    was.waiting[i].again && !came)
                ||| exists|i: int|
                    0 <= i < was.going.len() && (#[trigger] was.going[i]).run == run && now == (
                    Line { going: was.going.remove(i), ..was }) && once_more == (was.going[i].again
                        && !came)
                ||| spec_gone(was, run) && now == was && !once_more
            }),
            // AV-7: afterwards it is nowhere.
            spec_gone(final(self)@, run),
            // AV-6: what came is not loaded once more.
            came ==> !once_more,
    {
        proof {
            use_type_invariant(&*self);
        }
        let ghost was = self@;
        let waits = place(self.waiting.as_slice(), run.want);
        let goes = going_place(self.going.as_slice(), run.want);
        let mut queue = Queue { waiting: Vec::new(), going: Vec::new(), clock: 0 };
        core::mem::swap(self, &mut queue);
        let clock = queue.clock;
        let mut waiting = queue.waiting;
        let mut going = queue.going;
        let mut once_more = false;
        if let Some(at) = waits {
            if waiting[at].run.number == run.number {
                assert(was.waiting[at as int].run == run);
                once_more = waiting[at].again && !came;
                proof {
                    lemma_without(was.waiting, at as int);
                }
                let _over = waiting.remove(at);
                assert(waiting@ == was.waiting.remove(at as int));
            }
        } else if let Some(at) = goes {
            if going[at].run.number == run.number {
                assert(was.going[at as int].run == run);
                once_more = going[at].again && !came;
                let _over = going.remove(at);
                assert(going@ == was.going.remove(at as int));
            }
        }
        *self = Queue { waiting, going, clock };
        once_more
    }
}

fn tick(clock: u64) -> (next: u64)
    ensures
        next == spec_tick(clock),
{
    clock.saturating_add(1)
}

fn is_same(a: Want, b: Want) -> (same: bool)
    ensures
        same == (a == b),
{
    a.avatar == b.avatar && a.asks == b.asks && match (a.room, b.room) {
        (Some(a), Some(b)) => a == b,
        (None, None) => true,
        _ => false,
    }
}

/// The place where `want` waits.
fn place(waiting: &[Waiting], want: Want) -> (at: Option<usize>)
    ensures
        match at {
            Some(at) => at < waiting.len() && waiting@[at as int].run.want == want,
            None => forall|i: int|
                0 <= i < waiting.len() ==> (#[trigger] waiting@[i]).run.want != want,
        },
{
    let mut i = 0;
    while i < waiting.len()
        invariant
            i <= waiting.len(),
            forall|j: int| 0 <= j < i ==> (#[trigger] waiting@[j]).run.want != want,
        decreases waiting.len() - i,
    {
        if is_same(waiting[i].run.want, want) {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// The place where `want` is fetched.
fn going_place(going: &[Going], want: Want) -> (at: Option<usize>)
    ensures
        match at {
            Some(at) => at < going.len() && going@[at as int].run.want == want,
            None => forall|i: int| 0 <= i < going.len() ==> (#[trigger] going@[i]).run.want != want,
        },
{
    let mut i = 0;
    while i < going.len()
        invariant
            i <= going.len(),
            forall|j: int| 0 <= j < i ==> (#[trigger] going@[j]).run.want != want,
        decreases going.len() - i,
    {
        if is_same(going[i].run.want, want) {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// One want of the batch `now` is named.
fn name(waiting: &mut Vec<Waiting>, going: &mut Vec<Going>, ask: Ask, now: u64)
    requires
        spec_apart(Line { waiting: old(waiting)@, going: old(going)@, clock: now }),
    ensures
        (Line { waiting: final(waiting)@, going: final(going)@, clock: now }) == spec_named(
            Line { waiting: old(waiting)@, going: old(going)@, clock: now },
            ask,
            now,
        ),
{
    let ghost was = Line { waiting: waiting@, going: going@, clock: now };
    if let Some(at) = going_place(going.as_slice(), ask.want) {
        assert(spec_goes(was, ask.want)) by {
            assert(was.going[at as int].run.want == ask.want);
        }
        let one = going[at];
        going.set(at, Going { again: one.again || ask.anew, ..one });
        assert(going@ =~= spec_named(was, ask, now).going);
        return;
    }
    assert(!spec_goes(was, ask.want));
    if let Some(at) = place(waiting.as_slice(), ask.want) {
        assert(spec_waits(was, ask.want)) by {
            assert(was.waiting[at as int].run.want == ask.want);
        }
        assert(spec_place(was.waiting, ask.want) == at);
        let one = waiting.remove(at);
        let again = one.again || (ask.anew && one.ready.is_none() && one.run.number != now);
        waiting.insert(0, Waiting { batch: now, again, ..one });
        assert(waiting@ =~= spec_named(was, ask, now).waiting);
        return;
    }
    assert(!spec_waits(was, ask.want));
    if ask.anew {
        let run = Run { want: ask.want, number: now };
        waiting.insert(0, Waiting { run, batch: now, ready: None, again: false });
        assert(waiting@ =~= spec_named(was, ask, now).waiting);
    }
}

/// What is left of the line without the one at `at`, by places.
proof fn lemma_without(waiting: Seq<Waiting>, at: int)
    requires
        0 <= at < waiting.len(),
    ensures
        waiting.remove(at).len() == waiting.len() - 1,
        forall|i: int|
            0 <= i < waiting.len() - 1 ==> #[trigger] waiting.remove(at)[i] == waiting[if i < at {
                i
            } else {
                i + 1
            }],
{
}

/// Whether the line `now` is `was` with the want of `ask` named.
spec fn spec_step(was: Line, ask: Ask, now: Line) -> bool {
    &&& spec_apart(now)
    &&& spec_in_order(now)
    &&& now.clock == was.clock
    &&& now.going.len() == was.going.len()
    &&& forall|w: Want| #[trigger] spec_goes(now, w) <==> spec_goes(was, w)
    &&& forall|w: Want| #[trigger]
        spec_waits(now, w) <==> spec_waits(was, w) || (w == ask.want && ask.anew && !spec_goes(
            was,
            w,
        ))
    &&& forall|i: int|
        0 <= i < now.waiting.len() ==> (#[trigger] now.waiting[i]).run.want == ask.want ==> i
            == 0
        // All others stay in their order, and everything keeps its load.
    &&& forall|i: int|
        0 <= i < now.waiting.len() ==> {
            ||| spec_had(was, #[trigger] now.waiting[i])
            ||| now.waiting[i].run.number == was.clock && !spec_waits(was, now.waiting[i].run.want)
        }
}

/// Whether the load of `one` waited in `line`.
spec fn spec_had(line: Line, one: Waiting) -> bool {
    exists|i: int| 0 <= i < line.waiting.len() && (#[trigger] line.waiting[i]).run == one.run
}

/// The place in `was` of what stands at `i` once the want at `at`, or none if
/// that is negative, went to the front.
spec fn spec_from(at: int, i: int) -> int {
    if at < 0 {
        i - 1
    } else if i - 1 < at {
        i - 1
    } else {
        i
    }
}

/// What a batch names once one more stands before it.
proof fn lemma_names(ask: Ask, asks: Seq<Ask>, want: Want)
    ensures
        spec_names(seq![ask] + asks, want) <==> ask.want == want || spec_names(asks, want),
        spec_anew(seq![ask] + asks, want) <==> (ask.want == want && ask.anew) || spec_anew(
            asks,
            want,
        ),
{
    let more = seq![ask] + asks;
    assert(more[0] == ask);
    assert(forall|i: int| 0 <= i < asks.len() ==> more[i + 1] == #[trigger] asks[i]);
    assert(forall|i: int| 1 <= i < more.len() ==> #[trigger] more[i] == asks[i - 1]);
}

/// Where the want of `ask` waits, or -1 where it does not.
spec fn spec_was_at(was: Line, ask: Ask) -> int {
    if spec_waits(was, ask.want) {
        spec_place(was.waiting, ask.want)
    } else {
        -1
    }
}

/// What goes to the front stands there, and behind it all others in their
/// order.
proof fn lemma_front(was: Line, ask: Ask, now: u64)
    requires
        !spec_goes(was, ask.want),
        spec_waits(was, ask.want) || ask.anew,
        spec_apart(was),
    ensures
        ({
            let at = spec_was_at(was, ask);
            let after = spec_named(was, ask, now);
            &&& after.going == was.going
            &&& after.clock == was.clock
            &&& -1 <= at < was.waiting.len()
            &&& at < 0 <==> !spec_waits(was, ask.want)
            &&& after.waiting.len() == if at < 0 {
                was.waiting.len() + 1
            } else {
                was.waiting.len()
            }
            &&& after.waiting[0].run.want == ask.want
            &&& after.waiting[0].batch == now
            &&& at >= 0 ==> after.waiting[0].run == was.waiting[at].run
            &&& at < 0 ==> after.waiting[0].run.number == now
            &&& forall|i: int|
                1 <= i < after.waiting.len() ==> {
                    &&& 0 <= spec_from(at, i) < was.waiting.len()
                    &&& spec_from(at, i) != at
                    &&& #[trigger] after.waiting[i] == was.waiting[spec_from(at, i)]
                    &&& after.waiting[i].run.want != ask.want
                }
        }),
{
    let at = spec_was_at(was, ask);
    let after = spec_named(was, ask, now);
    if at >= 0 {
        lemma_without(was.waiting, at);
        assert(was.waiting[at].run.want == ask.want);
    }
    assert forall|i: int| 1 <= i < after.waiting.len() implies {
        &&& 0 <= spec_from(at, i) < was.waiting.len()
        &&& spec_from(at, i) != at
        &&& #[trigger] after.waiting[i] == was.waiting[spec_from(at, i)]
        &&& after.waiting[i].run.want != ask.want
    } by {
        let j = spec_from(at, i);
        assert(after.waiting[i] == was.waiting[j]);
        if at < 0 {
            assert(!spec_waits(was, ask.want));
        }
    }
}

/// With one want at the front, none is there twice, and the newest batch
/// stands first.
proof fn lemma_front_in_order(was: Line, ask: Ask, now: u64)
    requires
        !spec_goes(was, ask.want),
        spec_waits(was, ask.want) || ask.anew,
        spec_apart(was),
        spec_in_order(was),
        was.clock == now,
    ensures
        spec_apart(spec_named(was, ask, now)),
        spec_in_order(spec_named(was, ask, now)),
{
    let at = spec_was_at(was, ask);
    let after = spec_named(was, ask, now);
    lemma_front(was, ask, now);
    assert forall|i: int, j: int| 0 <= i < j < after.waiting.len() implies (
    #[trigger] after.waiting[i]).run.want != (#[trigger] after.waiting[j]).run.want by {
        if i > 0 {
            assert(spec_from(at, i) < spec_from(at, j));
        }
    }
    assert forall|i: int, j: int|
        0 <= i < after.waiting.len() && 0 <= j < after.going.len() implies (
    #[trigger] after.waiting[i]).run.want != (#[trigger] after.going[j]).run.want by {
        if i > 0 {
            assert(after.waiting[i] == was.waiting[spec_from(at, i)]);
        } else {
            assert(was.going[j].run.want != ask.want);
        }
    }
    assert forall|i: int, j: int| 0 <= i < j < after.waiting.len() implies (
    #[trigger] after.waiting[i]).batch >= (#[trigger] after.waiting[j]).batch by {
        if i > 0 {
            assert(spec_from(at, i) < spec_from(at, j));
        }
    }
    if at >= 0 {
        assert(was.waiting[at].run.number <= now);
    }
}

/// With one want at the front, what waited waits still, and so does that one.
proof fn lemma_front_waits(was: Line, ask: Ask, now: u64, w: Want)
    requires
        !spec_goes(was, ask.want),
        spec_waits(was, ask.want) || ask.anew,
        spec_apart(was),
    ensures
        spec_waits(spec_named(was, ask, now), w) <==> spec_waits(was, w) || w == ask.want,
{
    let at = spec_was_at(was, ask);
    let after = spec_named(was, ask, now);
    lemma_front(was, ask, now);
    if w == ask.want {
        assert(after.waiting[0].run.want == w);
    } else if spec_waits(was, w) {
        let i = choose|i: int|
            0 <= i < was.waiting.len() && (#[trigger] was.waiting[i]).run.want == w;
        let to = if at < 0 || i < at {
            i + 1
        } else {
            i
        };
        assert(i != at);
        assert(spec_from(at, to) == i);
        assert(after.waiting[to] == was.waiting[i]);
    } else if spec_waits(after, w) {
        let i = choose|i: int|
            0 <= i < after.waiting.len() && (#[trigger] after.waiting[i]).run.want == w;
        assert(after.waiting[i] == was.waiting[spec_from(at, i)]);
    }
}

/// A want that is being fetched, or that is only drawn still and does not wait,
/// moves nothing.
proof fn lemma_left(was: Line, ask: Ask, now: u64)
    requires
        spec_goes(was, ask.want) || !(spec_waits(was, ask.want) || ask.anew),
        spec_apart(was),
    ensures
        ({
            let after = spec_named(was, ask, now);
            &&& after.waiting == was.waiting
            &&& after.clock == was.clock
            &&& after.going.len() == was.going.len()
            &&& forall|i: int|
                0 <= i < was.going.len() ==> (#[trigger] after.going[i]).run == was.going[i].run
            &&& forall|w: Want| #[trigger] spec_goes(after, w) <==> spec_goes(was, w)
            &&& forall|w: Want| #[trigger] spec_waits(after, w) <==> spec_waits(was, w)
            &&& forall|i: int|
                0 <= i < was.waiting.len() ==> (#[trigger] was.waiting[i]).run.want != ask.want
        }),
{
    let after = spec_named(was, ask, now);
    assert forall|w: Want| #[trigger] spec_goes(after, w) <==> spec_goes(was, w) by {
        if spec_goes(was, w) {
            let i = choose|i: int|
                0 <= i < was.going.len() && (#[trigger] was.going[i]).run.want == w;
            assert(after.going[i].run.want == w);
        }
        if spec_goes(after, w) {
            let i = choose|i: int|
                0 <= i < after.going.len() && (#[trigger] after.going[i]).run.want == w;
            assert(was.going[i].run.want == w);
        }
    }
    if spec_goes(was, ask.want) {
        let g = choose|g: int|
            0 <= g < was.going.len() && (#[trigger] was.going[g]).run.want == ask.want;
        assert(forall|i: int|
            0 <= i < was.waiting.len() ==> (#[trigger] was.waiting[i]).run.want
                != was.going[g].run.want);
    } else {
        assert(!spec_waits(was, ask.want));
    }
}

/// One named want is one step.
proof fn lemma_named(was: Line, ask: Ask, now: u64)
    requires
        spec_apart(was),
        spec_in_order(was),
        was.clock == now,
    ensures
        spec_step(was, ask, spec_named(was, ask, now)),
{
    let after = spec_named(was, ask, now);
    if spec_goes(was, ask.want) || !(spec_waits(was, ask.want) || ask.anew) {
        lemma_left(was, ask, now);
        assert forall|i: int| 0 <= i < after.waiting.len() implies spec_had(
            was,
            #[trigger] after.waiting[i],
        ) by {
            assert(was.waiting[i].run == after.waiting[i].run);
        }
    } else {
        let at = spec_was_at(was, ask);
        lemma_front(was, ask, now);
        lemma_front_in_order(was, ask, now);
        assert forall|w: Want| #[trigger]
            spec_waits(after, w) <==> spec_waits(was, w) || (w == ask.want && ask.anew
                && !spec_goes(was, w)) by {
            lemma_front_waits(was, ask, now, w);
        }
        assert forall|i: int| 0 <= i < after.waiting.len() implies {
            ||| spec_had(was, #[trigger] after.waiting[i])
            ||| after.waiting[i].run.number == was.clock && !spec_waits(
                was,
                after.waiting[i].run.want,
            )
        } by {
            if i > 0 {
                assert(was.waiting[spec_from(at, i)].run == after.waiting[i].run);
            } else if at >= 0 {
                assert(was.waiting[at].run == after.waiting[0].run);
            }
        }
    }
}

/// One named want goes before all that the batch does not name.
proof fn lemma_named_stands_first(was: Line, ask: Ask, asks: Seq<Ask>, now: u64)
    requires
        spec_apart(was),
        spec_named_stand_first(was, asks),
    ensures
        spec_named_stand_first(spec_named(was, ask, now), seq![ask] + asks),
{
    let after = spec_named(was, ask, now);
    let more = seq![ask] + asks;
    let left = spec_goes(was, ask.want) || !(spec_waits(was, ask.want) || ask.anew);
    let at = spec_was_at(was, ask);
    if left {
        lemma_left(was, ask, now);
    } else {
        lemma_front(was, ask, now);
    }
    assert forall|i: int, j: int|
        0 <= i < after.waiting.len() && 0 <= j < after.waiting.len() && spec_names(
            more,
            (#[trigger] after.waiting[i]).run.want,
        ) && !spec_names(more, (#[trigger] after.waiting[j]).run.want) implies i < j by {
        lemma_names(ask, asks, after.waiting[i].run.want);
        lemma_names(ask, asks, after.waiting[j].run.want);
        if left {
            assert(was.waiting[i] == after.waiting[i] && was.waiting[j] == after.waiting[j]);
        } else {
            assert(j > 0);
            if i > 0 {
                assert(after.waiting[i] == was.waiting[spec_from(at, i)]);
                assert(after.waiting[j] == was.waiting[spec_from(at, j)]);
                assert(spec_from(at, i) < spec_from(at, j));
            }
        }
    }
}

/// What is so of the line after a batch.
proof fn lemma_batch(line: Line, asks: Seq<Ask>, now: u64)
    requires
        spec_apart(line),
        spec_in_order(line),
        line.clock == now,
    ensures
        ({
            let all = spec_batch(line, asks, now);
            &&& spec_apart(all)
            &&& spec_in_order(all)
            &&& all.clock == now
            &&& all.going.len() == line.going.len()
            &&& forall|w: Want| #[trigger] spec_goes(all, w) <==> spec_goes(line, w)
            &&& forall|w: Want| #[trigger]
                spec_waits(all, w) <==> spec_waits(line, w) || (spec_anew(asks, w) && !spec_goes(
                    line,
                    w,
                ))
            &&& forall|i: int|
                0 <= i < all.waiting.len() ==> {
                    ||| spec_had(line, #[trigger] all.waiting[i])
                    ||| all.waiting[i].run.number == now && !spec_waits(
                        line,
                        all.waiting[i].run.want,
                    )
                }
            &&& spec_named_stand_first(all, asks)
        }),
    decreases asks.len(),
{
    if asks.len() == 0 {
        assert forall|i: int| 0 <= i < line.waiting.len() implies spec_had(
            line,
            #[trigger] line.waiting[i],
        ) by {}
    } else {
        let rest = asks.drop_first();
        let before = spec_batch(line, rest, now);
        let all = spec_batch(line, asks, now);
        lemma_batch(line, rest, now);
        lemma_named(before, asks[0], now);
        lemma_named_stands_first(before, asks[0], rest, now);
        assert(all == spec_named(before, asks[0], now));
        assert(seq![asks[0]] + rest =~= asks);
        assert forall|w: Want| #[trigger]
            spec_waits(all, w) <==> spec_waits(line, w) || (spec_anew(asks, w) && !spec_goes(
                line,
                w,
            )) by {
            lemma_names(asks[0], rest, w);
            assert(spec_goes(before, w) <==> spec_goes(line, w));
            assert(spec_waits(before, w) <==> spec_waits(line, w) || (spec_anew(rest, w)
                && !spec_goes(line, w)));
        }
        assert forall|w: Want| #[trigger] spec_goes(all, w) <==> spec_goes(line, w) by {
            assert(spec_goes(before, w) <==> spec_goes(line, w));
        }
        assert forall|i: int| 0 <= i < all.waiting.len() implies {
            ||| spec_had(line, #[trigger] all.waiting[i])
            ||| all.waiting[i].run.number == now && !spec_waits(line, all.waiting[i].run.want)
        } by {
            let want = all.waiting[i].run.want;
            assert(spec_waits(before, want) <==> spec_waits(line, want) || (spec_anew(rest, want)
                && !spec_goes(line, want)));
            if spec_had(before, all.waiting[i]) {
                let j = choose|j: int|
                    0 <= j < before.waiting.len() && (#[trigger] before.waiting[j]).run
                        == all.waiting[i].run;
                if spec_had(line, before.waiting[j]) {
                    let k = choose|k: int|
                        0 <= k < line.waiting.len() && (#[trigger] line.waiting[k]).run
                            == before.waiting[j].run;
                    assert(line.waiting[k].run == all.waiting[i].run);
                }
            }
        }
    }
}

/// The line cut to what may wait, and what was put off.
proof fn lemma_cut(was: Line, start: Line, asks: Seq<Ask>, now: u64, cut: Line, put_off: Seq<Want>)
    requires
        spec_holds(was),
        now == spec_tick(was.clock),
        start == (Line { clock: now, ..was }),
        cut == spec_cut(spec_batch(start, asks, now)),
        ({
            let all = spec_batch(start, asks, now).waiting;
            put_off == Seq::new(
                (all.len() - cut.waiting.len()) as nat,
                |i: int| all[cut.waiting.len() + i].run.want,
            )
        }),
    ensures
        spec_holds(cut),
        spec_named_stand_first(cut, asks),
        spec_none_is_lost(was, asks, cut, put_off),
        was.clock < u64::MAX ==> spec_new_ones_begin(was, cut),
{
    let batch = spec_batch(start, asks, now);
    let all = batch.waiting;
    let stay = cut.waiting;
    lemma_batch(start, asks, now);
    assert(forall|i: int| 0 <= i < stay.len() ==> #[trigger] stay[i] == all[i]);
    assert(forall|w: Want| #[trigger] spec_waits(start, w) <==> spec_waits(was, w));
    assert(forall|w: Want| #[trigger] spec_goes(start, w) <==> spec_goes(was, w));
    assert(forall|w: Want| #[trigger] spec_goes(cut, w) <==> spec_goes(batch, w));
    assert forall|w: Want|
        spec_waits(batch, w) <==> #[trigger] spec_waits(cut, w) || put_off.contains(w) by {
        if spec_waits(batch, w) {
            let i = choose|i: int| 0 <= i < all.len() && (#[trigger] all[i]).run.want == w;
            if i < stay.len() {
                assert(stay[i].run.want == w);
            } else {
                assert(put_off[i - stay.len()] == w);
            }
        }
        if spec_waits(cut, w) {
            let i = choose|i: int| 0 <= i < stay.len() && (#[trigger] stay[i]).run.want == w;
            assert(all[i].run.want == w);
        }
        if put_off.contains(w) {
            let i = choose|i: int| 0 <= i < put_off.len() && put_off[i] == w;
            assert(all[stay.len() + i].run.want == w);
        }
    }
    assert forall|w: Want| put_off.contains(w) implies !#[trigger] spec_waits(cut, w) by {
        let i = choose|i: int| 0 <= i < put_off.len() && put_off[i] == w;
        assert(all[stay.len() + i].run.want == w);
        if spec_waits(cut, w) {
            let j = choose|j: int| 0 <= j < stay.len() && (#[trigger] stay[j]).run.want == w;
            assert(all[j].run.want == w);
        }
    }
    assert forall|w: Want|
        #![trigger spec_waits(cut, w)]
        #![trigger put_off.contains(w)]
        (spec_waits(was, w) || (spec_anew(asks, w) && !spec_goes(was, w))) <==> (spec_waits(cut, w)
            || put_off.contains(w)) by {
        assert(spec_waits(batch, w) <==> spec_waits(start, w) || (spec_anew(asks, w) && !spec_goes(
            start,
            w,
        )));
        assert(spec_waits(batch, w) <==> spec_waits(cut, w) || put_off.contains(w));
    }
    if was.clock < u64::MAX {
        assert forall|i: int| 0 <= i < stay.len() implies ((#[trigger] stay[i]).run.number
            == cut.clock <==> !spec_waits(was, stay[i].run.want)) by {
            assert(stay[i] == all[i]);
            assert(spec_waits(start, stay[i].run.want) <==> spec_waits(was, stay[i].run.want));
            if spec_had(start, all[i]) {
                let j = choose|j: int|
                    0 <= j < start.waiting.len() && (#[trigger] start.waiting[j]).run == all[i].run;
                assert(was.waiting[j].run == all[i].run);
            }
        }
    }
}

/// Which image a window drops, by the frame that last drew each; `now` is the
/// frame on the screen.
///
/// An image that came for an avatar no frame has drawn with it yet counts as
/// drawn by the frame on the screen.
///
/// - AV-8: one goes exactly when there are more than may be kept and not all
///   are on the screen. It is not on the screen, none was drawn longer ago, and
///   of several it is the first.
pub fn lets_go(drawn: &[u64], now: u64) -> (at: Option<usize>)
    ensures
        at is Some <==> drawn.len() > KEPT_MOST && exists|i: int|
            0 <= i < drawn.len() && #[trigger] drawn@[i] < now,
        at matches Some(at) ==> {
            &&& at < drawn.len()
            &&& drawn@[at as int] < now
            &&& forall|i: int| 0 <= i < drawn.len() ==> drawn@[at as int] <= #[trigger] drawn@[i]
            &&& forall|i: int| 0 <= i < at ==> drawn@[at as int] < #[trigger] drawn@[i]
        },
{
    if drawn.len() <= KEPT_MOST {
        return None;
    }
    let mut at = 0;
    let mut i = 1;
    while i < drawn.len()
        invariant
            at < i <= drawn.len(),
            forall|j: int| 0 <= j < i ==> drawn@[at as int] <= #[trigger] drawn@[j],
            forall|j: int| 0 <= j < at ==> drawn@[at as int] < #[trigger] drawn@[j],
        decreases drawn.len() - i,
    {
        if drawn[i] < drawn[at] {
            at = i;
        }
        i += 1;
    }
    if drawn[at] < now {
        Some(at)
    } else {
        None
    }
}

/// AV-9. What a window says of an avatar that it draws in the frame `now` and
/// has no image of. `last` is the frame that drew it last since it was asked
/// for, `None` if it is not asked for. So every frame names all that it draws
/// and lacks, each once, and the newest batch is what is on the screen.
pub fn tell(last: Option<u64>, now: u64) -> (tell: Tell)
    ensures
        tell == Tell::Ask <==> last is None,
        tell == Tell::Nothing <==> last is Some && last->0 >= now,
        // In values.
        last == Some(now) ==> tell == Tell::Nothing,
        now > 0 && last == Some((now - 1) as u64) ==> tell == Tell::Still,
{
    match last {
        None => Tell::Ask,
        Some(last) if last < now => Tell::Still,
        Some(_) => Tell::Nothing,
    }
}

/// A batch of two, one want after the other.
proof fn lemma_two_named(line: Line, one: Waiting, two: Waiting, last: Ask, first: Ask)
    requires
        line.waiting == seq![one, two],
        line.going.len() == 0,
        one.run.want != two.run.want,
        line.clock == 4,
        one.batch == 2,
        two.batch == 1,
        one.run.number == 2,
        two.run.number == 1,
    ensures
        ({
            let between = spec_named(line, last, 4);
            let after = spec_named(between, first, 4);
            &&& spec_batch(line, seq![first, last], 4) == after
            &&& last.want == one.run.want ==> between.waiting == seq![
                Waiting { batch: 4, again: one.again || (last.anew && one.ready is None), ..one },
                two,
            ]
            &&& last.want == two.run.want ==> between.waiting == seq![
                Waiting { batch: 4, again: two.again || (last.anew && two.ready is None), ..two },
                one,
            ]
            &&& last.want == one.run.want && first.want == two.run.want ==> after.waiting == seq![
                Waiting { batch: 4, again: two.again || (first.anew && two.ready is None), ..two },
                between.waiting[0],
            ]
            &&& last.want == one.run.want && first.want == one.run.want ==> after.waiting == seq![
                Waiting {
                    again: between.waiting[0].again || (first.anew && one.ready is None),
                    ..between.waiting[0]
                },
                two,
            ]
            &&& last.want == two.run.want && first.want != two.run.want && first.want
                != one.run.want && first.anew ==> after.waiting == seq![
                Waiting {
                    run: Run { want: first.want, number: 4 },
                    batch: 4,
                    ready: None,
                    again: false,
                },
                between.waiting[0],
                one,
            ]
            &&& after.going == line.going && after.clock == 4
        }),
{
    let asks = seq![first, last];
    assert(asks.drop_first() =~= seq![last]);
    assert(seq![last].drop_first() =~= seq![]);
    assert(spec_batch(line, seq![], 4) == line);
    assert(spec_batch(line, seq![last], 4) == spec_named(line, last, 4));
    let between = spec_named(line, last, 4);
    let after = spec_named(between, first, 4);
    assert(line.waiting[0] == one && line.waiting[1] == two);
    assert(!spec_goes(line, last.want) && !spec_goes(line, first.want));
    assert(!spec_goes(between, first.want));
    if last.want == one.run.want {
        assert(spec_waits(line, last.want));
        assert(spec_place(line.waiting, last.want) == 0);
        let moved = Waiting {
            batch: 4,
            again: one.again || (last.anew && one.ready is None),
            ..one
        };
        assert(between.waiting =~= seq![moved, two]);
        assert(between.waiting[0] == moved && between.waiting[1] == two);
        if first.want == two.run.want {
            assert(spec_waits(between, first.want));
            assert(spec_place(between.waiting, first.want) == 1);
            assert(after.waiting =~= seq![
                Waiting { batch: 4, again: two.again || (first.anew && two.ready is None), ..two },
                moved,
            ]);
        } else if first.want == one.run.want {
            assert(spec_waits(between, first.want));
            assert(spec_place(between.waiting, first.want) == 0);
            assert(after.waiting =~= seq![
                Waiting { again: moved.again || (first.anew && one.ready is None), ..moved },
                two,
            ]);
        }
    } else if last.want == two.run.want {
        assert(spec_waits(line, last.want));
        assert(spec_place(line.waiting, last.want) == 1);
        let moved = Waiting {
            batch: 4,
            again: two.again || (last.anew && two.ready is None),
            ..two
        };
        assert(between.waiting =~= seq![moved, one]);
        assert(between.waiting[0] == moved && between.waiting[1] == one);
        if first.want != one.run.want && first.want != two.run.want && first.anew {
            assert(!spec_waits(between, first.want));
            assert(after.waiting =~= seq![
                Waiting {
                    run: Run { want: first.want, number: 4 },
                    batch: 4,
                    ready: None,
                    again: false,
                },
                moved,
                one,
            ]);
        }
    }
}

/// AV-3, AV-4, AV-6. A batch in values: two that wait, `a` before `b`. The
/// batch names `b`, which is ready, and the new `c`. Then `c` and `b` stand in
/// front in the order of the batch, and `c` alone is new.
pub proof fn lemma_av3_a_batch_in_values(a: Want, b: Want, c: Want)
    requires
        a != b,
        b != c,
        a != c,
    ensures
        ({
            let one = Waiting {
                run: Run { want: a, number: 2 },
                batch: 2,
                ready: None,
                again: false,
            };
            let two = Waiting {
                run: Run { want: b, number: 1 },
                batch: 1,
                ready: Some(3),
                again: false,
            };
            let new = Waiting {
                run: Run { want: c, number: 4 },
                batch: 4,
                ready: None,
                again: false,
            };
            let line = Line { waiting: seq![one, two], going: seq![], clock: 3 };
            &&& spec_asked(line, seq![Ask { want: c, anew: true }, Ask { want: b, anew: false }])
                == (Line {
                waiting: seq![new, Waiting { batch: 4, ..two }, one],
                going: seq![],
                clock: 4,
            })
            // Asked for anew it also begins no other load, and only one that is
            // not ready is tried once more.
            &&& spec_asked(line, seq![Ask { want: b, anew: true }, Ask { want: a, anew: true }])
                == (Line {
                waiting: seq![
                    Waiting { batch: 4, ..two },
                    Waiting { batch: 4, again: true, ..one },
                ],
                going: seq![],
                clock: 4,
            })
            // And one that is drawn still but no longer waits is left alone.
            &&& spec_asked(line, seq![Ask { want: c, anew: false }]) == (Line {
                clock: 4,
                ..line
            })
            // A batch that names one twice, once anew, asks for it anew.
            &&& spec_asked(line, seq![Ask { want: a, anew: true }, Ask { want: a, anew: false }])
                == (Line {
                waiting: seq![Waiting { batch: 4, again: true, ..one }, two],
                going: seq![],
                clock: 4,
            })
        }),
{
    let one = Waiting { run: Run { want: a, number: 2 }, batch: 2, ready: None, again: false };
    let two = Waiting { run: Run { want: b, number: 1 }, batch: 1, ready: Some(3), again: false };
    let line = Line { waiting: seq![one, two], going: seq![], clock: 3 };
    let start = Line { clock: 4, ..line };
    assert(line.waiting[0] == one && line.waiting[1] == two);
    lemma_two_named(start, one, two, Ask { want: b, anew: false }, Ask { want: c, anew: true });
    lemma_two_named(start, one, two, Ask { want: a, anew: true }, Ask { want: b, anew: true });
    lemma_two_named(start, one, two, Ask { want: a, anew: false }, Ask { want: a, anew: true });
    let new = Waiting { run: Run { want: c, number: 4 }, batch: 4, ready: None, again: false };
    assert(spec_asked(line, seq![Ask { want: c, anew: true }, Ask { want: b, anew: false }]).waiting
        =~= seq![new, Waiting { batch: 4, ..two }, one]);
    assert(spec_asked(line, seq![Ask { want: b, anew: true }, Ask { want: a, anew: true }]).waiting
        =~= seq![Waiting { batch: 4, ..two }, Waiting { batch: 4, again: true, ..one }]);
    assert(spec_asked(line, seq![Ask { want: a, anew: true }, Ask { want: a, anew: false }]).waiting
        =~= seq![Waiting { batch: 4, again: true, ..one }, two]);
    let lone = seq![Ask { want: c, anew: false }];
    assert(lone.drop_first() =~= seq![]);
    assert(spec_batch(start, lone.drop_first(), 4) == start);
    assert(!spec_waits(start, c));
    assert(!spec_goes(start, c));
    assert(spec_batch(start, lone, 4) == start);
}

} // verus!
