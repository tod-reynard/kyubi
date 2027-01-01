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
        Asked { begin: Vec::new(), put_off: Vec::new() }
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
        false
    }

    /// Which load asks the homeserver now, if one may.
    ///
    /// - AV-2: one may while fewer than four are being fetched.
    /// - AV-3: of those that are ready it is one of the newest batch, and of
    ///   that batch the one that became ready first, which a random time decided
    ///   (D11).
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
        None
    }

    /// The load `run` is over; `came` says whether the image did. Says whether
    /// to ask for the want once more: it was asked for anew after this load
    /// read the rules, and did not come (AV-6). One that is no longer there
    /// changes nothing (AV-7).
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
        false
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
    None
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
    Tell::Nothing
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
}

} // verus!
