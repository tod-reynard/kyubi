// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Background tasks: how far one is, what the user may do to it, when its next
//! request may begin, what of it is left when it ended or was cut off, and
//! which tasks the view lists, in which order and for how long (D680 to D682).
//!
//! Component 138 of [verification.md](../../../docs/verification.md),
//! properties BT-1 to BT-15. A task is a [`Work`]: one step for each person,
//! room or setting, and what the user wants of it. The shell
//!
//! - makes one with [`Work::begin`], tells it of each step with
//!   [`Work::hear`], and asks [`gate`] just before each request whether it may
//!   begin;
//! - offers what [`Work::offers`] says, and hands a press to [`Work::hold`],
//!   [`Work::go_on`] or [`Work::end`];
//! - calls [`Work::cut`] when the worker is gone, and [`Work::cut_off`] for
//!   what it kept of a task over a restart;
//! - keeps an [`Entry`] for each task, and asks [`on_list`], [`order`],
//!   [`summary`], [`outlived`] and [`turns_in`] what the view shows, and
//!   [`spoken`] whether a screen reader is told.
//!
//! A step is its place in the task. Whom or what it is about stays in the
//! shell, and nothing here names it.
use vstd::prelude::*;

verus! {

/// BT-1. Whether a step may go from one state to another.
pub closed spec fn spec_may_move(from: Item, to: Item) -> bool {
    match from {
        Item::Waiting => !(to is Waiting),
        Item::Out => !(to is Out),
        _ => false,
    }
}

/// BT-2. Whether a step goes on: it has not begun, or its request is on its
/// way.
pub closed spec fn spec_goes_on(item: Item) -> bool {
    !spec_ended(item)
}

/// BT-1 and BT-2. Whether what became of a step is known for good.
pub closed spec fn spec_ended(item: Item) -> bool {
    match item {
        Item::Waiting | Item::Out => false,
        Item::Done | Item::Refused | Item::Failed | Item::Unclear | Item::NotSent => true,
    }
}

/// BT-6. How many of the first `n` steps are in a state.
pub closed spec fn spec_count(items: Seq<Item>, item: Item, n: int) -> nat
    decreases n,
{
    if n <= 0 || n > items.len() {
        0
    } else {
        spec_count(items, item, n - 1) + if items[n - 1] == item {
            1nat
        } else {
            0nat
        }
    }
}

/// BT-6. How many steps are in a state.
pub open spec fn spec_all_of(items: Seq<Item>, item: Item) -> nat {
    spec_count(items, item, items.len() as int)
}

/// BT-2. Whether a task is over: no step goes on.
pub closed spec fn spec_over(work: WorkModel) -> bool {
    forall|i: int| 0 <= i < work.items.len() ==> spec_ended(#[trigger] work.items[i])
}

/// BT-2. How a task ended.
pub closed spec fn spec_how_over(work: WorkModel) -> Over {
    if work.cut {
        Over::Cut
    } else if spec_all_of(work.items, Item::Done) == work.items.len() {
        Over::Done
    } else if work.wish is End && spec_all_of(work.items, Item::NotSent) > 0 {
        Over::Stopped
    } else {
        Over::Missed
    }
}

/// BT-2. How a task stands.
pub closed spec fn spec_phase(work: WorkModel) -> Phase {
    if spec_over(work) {
        Phase::Over(spec_how_over(work))
    } else {
        match work.wish {
            Wish::Go => Phase::Running,
            Wish::Hold => if spec_all_of(work.items, Item::Out) > 0 {
                Phase::Holding
            } else {
                Phase::Held
            },
            Wish::End => Phase::Ending,
        }
    }
}

/// BT-7. The places among the first `n` steps that were not done and may be
/// asked about again, rising.
pub closed spec fn spec_left_first(items: Seq<Item>, n: int) -> Seq<usize>
    decreases n,
{
    if n <= 0 || n > items.len() {
        Seq::empty()
    } else {
        let before = spec_left_first(items, n - 1);
        match items[n - 1] {
            Item::Failed | Item::Unclear | Item::NotSent => before.push((n - 1) as usize),
            _ => before,
        }
    }
}

/// BT-7. What "Go on" and "Try again" ask about: nothing while the task goes
/// on.
pub closed spec fn spec_left(work: WorkModel) -> Seq<usize> {
    if spec_over(work) {
        spec_left_first(work.items, work.items.len() as int)
    } else {
        Seq::empty()
    }
}

/// BT-3. What a task offers, by its phase.
pub closed spec fn spec_offers(work: WorkModel) -> Offers {
    let phase = spec_phase(work);
    Offers {
        hold: phase is Running && work.can.hold && spec_all_of(work.items, Item::Waiting) > 0,
        go_on: phase is Holding || phase is Held,
        end: (phase is Running || phase is Holding || phase is Held) && work.can.end,
        again: phase is Over && spec_left(work).len() > 0,
    }
}

/// BT-5. What a cut makes of a step.
pub closed spec fn spec_item_cut(item: Item) -> Item {
    match item {
        Item::Waiting => Item::NotSent,
        Item::Out => Item::Unclear,
        _ => item,
    }
}

/// BT-5. What a cut makes of the steps.
pub closed spec fn spec_items_cut(items: Seq<Item>) -> Seq<Item> {
    Seq::new(items.len(), |i: int| spec_item_cut(items[i]))
}

/// BT-1. A task as it begins.
pub closed spec fn spec_begun(items: nat, can: Can) -> WorkModel {
    WorkModel { items: Seq::new(items, |i: int| Item::Waiting), can, wish: Wish::Go, cut: false }
}

/// BT-5. A task that is read back after a restart: it counts as cut off when a
/// step was not finished then, or had not been when the task was cut before.
pub closed spec fn spec_read_back(items: Seq<Item>, can: Can) -> WorkModel {
    WorkModel {
        items: spec_items_cut(items),
        can,
        wish: Wish::Go,
        cut: exists|i: int|
            0 <= i < items.len() && {
                ||| spec_goes_on(#[trigger] items[i])
                ||| items[i] is Unclear
                ||| items[i] is NotSent
            },
    }
}

/// BT-1, BT-4 and BT-5. A task after one of the five things that happen to it.
/// What is not legal, or not offered, changes nothing.
pub closed spec fn spec_after(work: WorkModel, act: Act) -> WorkModel {
    match act {
        Act::Hear(at, item) => if 0 <= at < work.items.len() && spec_may_move(
            work.items[at],
            item,
        ) {
            WorkModel { items: work.items.update(at, item), ..work }
        } else {
            work
        },
        Act::Hold => if spec_offers(work).hold {
            WorkModel { wish: Wish::Hold, ..work }
        } else {
            work
        },
        Act::GoOn => if spec_offers(work).go_on {
            WorkModel { wish: Wish::Go, ..work }
        } else {
            work
        },
        Act::End => if spec_offers(work).end {
            WorkModel { wish: Wish::End, ..work }
        } else {
            work
        },
        Act::Cut => if spec_over(work) {
            work
        } else {
            WorkModel { items: spec_items_cut(work.items), cut: true, ..work }
        },
    }
}

/// BT-3 to BT-5. What holds of a task whatever happened to it: it is held or
/// ended only where that was offered, and one that was cut off is over and
/// left something unfinished.
pub closed spec fn spec_holds(work: WorkModel) -> bool {
    &&& work.wish is Hold ==> work.can.hold
    &&& work.wish is End ==> work.can.end
    &&& work.cut ==> spec_over(work) && exists|i: int|
        0 <= i < work.items.len() && (#[trigger] work.items[i] is Unclear
            || work.items[i] is NotSent)
}

/// BT-8. Whether the next request may begin.
pub closed spec fn spec_gate(wish: Wish, now_ms: u64, until_ms: Option<u64>) -> Gate {
    if wish is End {
        Gate::End
    } else if wish is Hold {
        Gate::Hold
    } else if until_ms is Some && until_ms->0 > now_ms {
        Gate::Wait((until_ms->0 - now_ms) as u64)
    } else {
        Gate::Go
    }
}

/// BT-9. When a quiet task comes on the list, if it goes on until then.
pub closed spec fn spec_comes(entry: Entry) -> int {
    entry.began_ms + SLOW_MS
}

/// BT-9. Whether a task is on the list at a time.
pub closed spec fn spec_on_list(entry: Entry, at_ms: int) -> bool {
    ||| !entry.quiet
    ||| match entry.over_ms {
        None => spec_comes(entry) <= at_ms,
        Some(over_ms) => spec_comes(entry) <= over_ms && at_ms < spec_comes(entry) + LINGER_MS,
    }
}

/// BT-10. Whether the entry at place `a` stands before the one at place `b`.
pub closed spec fn spec_before(entries: Seq<Entry>, a: int, b: int) -> bool {
    match (entries[a].over_ms, entries[b].over_ms) {
        (None, None) => entries[a].began_ms < entries[b].began_ms || (entries[a].began_ms
            == entries[b].began_ms && a < b),
        (None, Some(_)) => true,
        (Some(_), None) => false,
        (Some(one), Some(other)) => one > other || (one == other && a < b),
    }
}

/// BT-10. Whether `order` holds the places of the entries on the list, in the
/// list's order.
pub closed spec fn spec_ordered(entries: Seq<Entry>, now_ms: int, order: Seq<usize>) -> bool {
    &&& forall|at: usize| #[trigger]
        order.contains(at) <==> at < entries.len() && spec_on_list(entries[at as int], now_ms)
    &&& forall|p: int, q: int|
        #![trigger order[p], order[q]]
        0 <= p < q < order.len() ==> spec_before(entries, order[p] as int, order[q] as int)
}

/// BT-11. Whether, `after_ms` from now, some entry is on the list that is not
/// now, or the other way round. A time that a clock of 64 bits does not reach
/// never comes.
pub closed spec fn spec_turned(entries: Seq<Entry>, now_ms: u64, after_ms: u64) -> bool {
    &&& now_ms + after_ms <= u64::MAX
    &&& exists|i: int|
        0 <= i < entries.len() && spec_on_list(#[trigger] entries[i], now_ms + after_ms)
            != spec_on_list(entries[i], now_ms as int)
}

/// BT-12. Whether an entry is of an ended task that is listed at once.
pub closed spec fn spec_stays(entry: Entry) -> bool {
    !entry.quiet && entry.over_ms is Some
}

/// BT-12. How many of the first `n` entries are of ended tasks that are listed
/// at once and stand before the one at place `at`.
pub closed spec fn spec_ahead(entries: Seq<Entry>, at: int, n: int) -> nat
    decreases n,
{
    if n <= 0 || n > entries.len() {
        0
    } else {
        spec_ahead(entries, at, n - 1) + if spec_stays(entries[n - 1]) && spec_before(
            entries,
            n - 1,
            at,
        ) {
            1nat
        } else {
            0nat
        }
    }
}

/// BT-12. Whether the entry at a place is forgotten.
pub closed spec fn spec_outlived(entries: Seq<Entry>, at: int, now_ms: int) -> bool {
    if spec_stays(entries[at]) {
        spec_ahead(entries, at, entries.len() as int) >= KEPT
    } else {
        entries[at].over_ms is Some && !spec_on_list(entries[at], now_ms)
    }
}

/// BT-13. Whether an entry counts as going on: it is on the list and not over.
pub closed spec fn spec_active(entry: Entry, now_ms: int) -> bool {
    entry.over_ms is None && spec_on_list(entry, now_ms)
}

/// BT-13. Whether an entry ended with a part not done and was not looked at
/// yet.
pub closed spec fn spec_unseen(entry: Entry) -> bool {
    spec_stays(entry) && entry.missed && !entry.seen
}

/// BT-13. How many of the first `n` entries go on, and how many ended with a
/// part not done that was not looked at yet.
pub closed spec fn spec_summed(entries: Seq<Entry>, now_ms: int, n: int) -> (nat, nat)
    decreases n,
{
    if n <= 0 || n > entries.len() {
        (0, 0)
    } else {
        let (active, missed) = spec_summed(entries, now_ms, n - 1);
        let entry = entries[n - 1];
        (
            if spec_active(entry, now_ms) {
                active + 1
            } else {
                active
            },
            if spec_unseen(entry) {
                missed + 1
            } else {
                missed
            },
        )
    }
}

/// BT-14. Whether a screen reader is told of a change of a task's phase.
pub closed spec fn spec_spoken(quiet: bool, listed: bool, before: Phase, after: Phase) -> bool {
    match (before, after) {
        (Phase::Over(_), _) => false,
        (_, Phase::Over(Over::Done)) => !quiet,
        (_, Phase::Over(_)) => !quiet || listed,
        _ => false,
    }
}

/// How one step of a task stands: a person in a room, a room, or a setting.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Item {
    /// Not begun, or put off by the server's rate limit: nothing of it is on
    /// its way.
    Waiting,
    /// Its request is on its way.
    Out,
    /// Done.
    Done,
    /// The rules said no. Nothing was sent, and asking again is pointless.
    Refused,
    /// Not done. It can be tried again.
    Failed,
    /// It may be done or not: no answer came that says which.
    Unclear,
    /// Never begun, since the task was cancelled or cut off before.
    NotSent,
}

/// What the user wants of a task.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Wish {
    /// That it goes on.
    Go,
    /// That it pauses.
    Hold,
    /// That it is cancelled.
    End,
}

/// What a kind of task can do at all.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Can {
    /// It can pause between two steps.
    pub hold: bool,
    /// It can be cancelled.
    pub end: bool,
}

/// How a task ended.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Over {
    /// Every step was done.
    Done,
    /// Some step was not done, or is not known to be.
    Missed,
    /// The user cancelled it, and some step was never begun for that.
    Stopped,
    /// Its worker went away before it was finished.
    Cut,
}

/// How a task stands.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// It goes on.
    Running,
    /// It pauses once the answer to the request on its way is in.
    Holding,
    /// It is paused, and nothing of it is on its way.
    Held,
    /// It was cancelled, and its worker has not said yet what became of every
    /// step.
    Ending,
    /// It is over.
    Over(Over),
}

/// What a task offers the user now.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Offers {
    /// To pause it.
    pub hold: bool,
    /// To go on after a pause.
    pub go_on: bool,
    /// To cancel it.
    pub end: bool,
    /// To ask again about what is left ([`Work::left`]).
    pub again: bool,
}

/// How many steps of a task are in each state.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Tally {
    /// Not begun, or put off.
    pub waiting: usize,
    /// On their way.
    pub out: usize,
    /// Done.
    pub done: usize,
    /// Refused by the rules.
    pub refused: usize,
    /// Not done.
    pub failed: usize,
    /// Not known.
    pub unclear: usize,
    /// Never begun.
    pub not_sent: usize,
}

/// What happens to a task, as the specification names it.
pub ghost enum Act {
    /// The worker says how the step at a place stands ([`Work::hear`]).
    Hear(int, Item),
    /// The user pauses it ([`Work::hold`]).
    Hold,
    /// The user goes on with it ([`Work::go_on`]).
    GoOn,
    /// The user cancels it ([`Work::end`]).
    End,
    /// Its worker is gone ([`Work::cut`]).
    Cut,
}

/// A task, as the specification reads it.
pub ghost struct WorkModel {
    /// Its steps.
    pub items: Seq<Item>,
    /// What its kind can do.
    pub can: Can,
    /// What the user wants of it.
    pub wish: Wish,
    /// Whether it was cut off.
    pub cut: bool,
}

/// A task: its steps, and what the user wants of it. Its fields are private, so
/// a step moves only as BT-1 allows, and the wish only where [`Work::offers`]
/// says so.
pub struct Work {
    /// Its steps.
    items: Vec<Item>,
    /// What its kind can do.
    can: Can,
    /// What the user wants of it.
    wish: Wish,
    /// Whether it was cut off.
    cut: bool,
}

impl View for Work {
    type V = WorkModel;

    closed spec fn view(&self) -> WorkModel {
        WorkModel { items: self.items@, can: self.can, wish: self.wish, cut: self.cut }
    }
}

/// [`gate`]'s answer.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Gate {
    /// The next request may begin now.
    Go,
    /// Not before the user goes on.
    Hold,
    /// Not before this many milliseconds have passed: the homeserver asked for
    /// a pause. The gate is asked again then.
    Wait(u64),
    /// None may begin any more. What waits was never sent
    /// ([`Item::NotSent`]).
    End,
}

/// How long a quiet task goes on before it is listed, in milliseconds (D680).
pub const SLOW_MS: u64 = 5_000;

/// How long a quiet task that came on the list stays there at least, in
/// milliseconds (D680).
pub const LINGER_MS: u64 = 2_000;

/// How many ended tasks that are listed at once are kept (D680).
pub const KEPT: usize = 50;

/// What the list knows of a task. The times are of one clock that does not go
/// back, in milliseconds.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Entry {
    /// Whether it is listed only once it is slow. Any other is loud: listed at
    /// once, and until it is cleared.
    pub quiet: bool,
    /// When it began.
    pub began_ms: u64,
    /// When it was over, or none while it goes on.
    pub over_ms: Option<u64>,
    /// Whether it ended with a part not done that the user has to hear of: as
    /// [`Over::Missed`] or [`Over::Cut`].
    pub missed: bool,
    /// Whether the view was on screen since it ended.
    pub seen: bool,
}

/// What the button in the status bar says.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Summary {
    /// How many listed tasks go on.
    pub active: usize,
    /// How many ended with a part not done since the view was last on screen.
    pub missed: usize,
}

impl Work {
    /// BT-3 to BT-5. What holds of a task whatever happened to it.
    #[verifier::type_invariant]
    spec fn holds(self) -> bool {
        spec_holds(self@)
    }

    /// A task of so many steps, none of which has begun.
    ///
    /// - BT-1: every step waits, and the task goes on. One of no steps is over
    ///   at once, and done.
    /// - BT-15: the function has no precondition and never panics.
    pub fn begin(items: usize, can: Can) -> (work: Work)
        ensures
            work@ == spec_begun(items as nat, can),
            work@.items.len() == items,
            forall|i: int| 0 <= i < items ==> #[trigger] work@.items[i] is Waiting,
            work@.can == can,
            work@.wish is Go,
            !work@.cut,
    {
        // Unproved: the prover writes the body.
        let _unread = items;
        Work { items: Vec::new(), can, wish: Wish::Go, cut: false }
    }

    /// A task that is read back after a restart, from what was kept of its
    /// steps.
    ///
    /// - BT-5: a step that waited was never sent, one on its way is unclear, and
    ///   the others are as they were. The task is over, and cut off exactly
    ///   when some step is not finished: it waited or was on its way, or a cut
    ///   before the restart had left it unclear or not sent.
    /// - BT-15: the function has no precondition and never panics.
    pub fn cut_off(items: &[Item], can: Can) -> (work: Work)
        ensures
            work@ == spec_read_back(items@, can),
            work@.can == can,
            work@.wish is Go,
            // Each step, in words of its own.
            work@.items.len() == items@.len(),
            forall|i: int|
                0 <= i < items@.len() ==> match items@[i] {
                    Item::Waiting => #[trigger] work@.items[i] is NotSent,
                    Item::Out => work@.items[i] is Unclear,
                    kept => work@.items[i] == kept,
                },
            // Nothing of it goes on, whatever was kept.
            forall|i: int|
                0 <= i < items@.len() ==> !(#[trigger] work@.items[i] is Waiting) && !(
                work@.items[i] is Out),
            work@.cut <==> exists|i: int|
                0 <= i < work@.items.len() && (#[trigger] work@.items[i] is Unclear
                    || work@.items[i] is NotSent),
    {
        // Unproved: the prover writes the body.
        let _unread = items;
        Work { items: Vec::new(), can, wish: Wish::Go, cut: false }
    }

    /// Hears from the worker how the step at a place stands now, and says
    /// whether that was taken.
    ///
    /// - BT-1: a step that waits may go anywhere else, and one on its way too,
    ///   which includes to wait again when the server put it off. What became
    ///   of any other is known for good. Nothing else is taken, and what is not
    ///   taken changes nothing.
    /// - BT-15: the function has no precondition and never panics, whatever the
    ///   place.
    pub fn hear(&mut self, at: usize, item: Item) -> (taken: bool)
        ensures
            final(self)@ == spec_after(old(self)@, Act::Hear(at as int, item)),
            // When it is taken, state by state.
            taken <==> at < old(self)@.items.len() && {
                ||| old(self)@.items[at as int] is Waiting && !(item is Waiting)
                ||| old(self)@.items[at as int] is Out && !(item is Out)
            },
            !taken ==> final(self)@ == old(self)@,
            // The one step moves, and nothing else.
            taken ==> final(self)@.items[at as int] == item,
            final(self)@.items.len() == old(self)@.items.len(),
            forall|i: int|
                0 <= i < old(self)@.items.len() && i != at ==> #[trigger] final(self)@.items[i]
                    == old(self)@.items[i],
            final(self)@.wish == old(self)@.wish,
            final(self)@.can == old(self)@.can,
            final(self)@.cut == old(self)@.cut,
    {
        // Unproved: the prover writes the body.
        let _unread = (at, item);
        false
    }

    /// The user pauses the task. Says whether that was offered.
    ///
    /// - BT-4: it was offered when the task can pause, goes on, was neither
    ///   paused nor cancelled, and a step waits. No step changes.
    /// - BT-15: the function has no precondition and never panics.
    pub fn hold(&mut self) -> (taken: bool)
        ensures
            final(self)@ == spec_after(old(self)@, Act::Hold),
            taken <==> old(self)@.can.hold && old(self)@.wish is Go && exists|i: int|
                0 <= i < old(self)@.items.len() && #[trigger] old(self)@.items[i] is Waiting,
            taken ==> final(self)@.wish is Hold,
            !taken ==> final(self)@.wish == old(self)@.wish,
            final(self)@.items == old(self)@.items,
            final(self)@.can == old(self)@.can,
            final(self)@.cut == old(self)@.cut,
    {
        // Unproved: the prover writes the body.
        false
    }

    /// The user goes on with a paused task. Says whether that was offered.
    ///
    /// - BT-4: it was offered when the task was paused and is not over, also
    ///   while the pause waits for an answer. No step changes, and a cancelled
    ///   task does not go on.
    /// - BT-15: the function has no precondition and never panics.
    pub fn go_on(&mut self) -> (taken: bool)
        ensures
            final(self)@ == spec_after(old(self)@, Act::GoOn),
            taken <==> old(self)@.wish is Hold && exists|i: int|
                0 <= i < old(self)@.items.len() && (#[trigger] old(self)@.items[i] is Waiting
                    || old(self)@.items[i] is Out),
            taken ==> final(self)@.wish is Go,
            !taken ==> final(self)@.wish == old(self)@.wish,
            final(self)@.items == old(self)@.items,
            final(self)@.can == old(self)@.can,
            final(self)@.cut == old(self)@.cut,
    {
        // Unproved: the prover writes the body.
        false
    }

    /// The user cancels the task. Says whether that was offered.
    ///
    /// - BT-4: it was offered when the task can be cancelled, is not over and
    ///   was not cancelled yet, paused or not. No step changes: what waits is
    ///   not sent only once the worker says so, which may be beginning one just
    ///   now.
    /// - BT-15: the function has no precondition and never panics.
    pub fn end(&mut self) -> (taken: bool)
        ensures
            final(self)@ == spec_after(old(self)@, Act::End),
            taken <==> old(self)@.can.end && !(old(self)@.wish is End) && exists|i: int|
                0 <= i < old(self)@.items.len() && (#[trigger] old(self)@.items[i] is Waiting
                    || old(self)@.items[i] is Out),
            taken ==> final(self)@.wish is End,
            !taken ==> final(self)@.wish == old(self)@.wish,
            final(self)@.items == old(self)@.items,
            final(self)@.can == old(self)@.can,
            final(self)@.cut == old(self)@.cut,
    {
        // Unproved: the prover writes the body.
        false
    }

    /// The task's worker is gone: its account stopped, or kyubi quits.
    ///
    /// - BT-5: a step that waits was never sent, one on its way is unclear, and
    ///   the others stay as they are; the task is then cut off. A task that was
    ///   over already does not change.
    /// - BT-15: the function has no precondition and never panics.
    pub fn cut(&mut self)
        ensures
            final(self)@ == spec_after(old(self)@, Act::Cut),
            // Each step, in words of its own.
            final(self)@.items.len() == old(self)@.items.len(),
            forall|i: int|
                0 <= i < old(self)@.items.len() ==> match old(self)@.items[i] {
                    Item::Waiting => #[trigger] final(self)@.items[i] is NotSent,
                    Item::Out => final(self)@.items[i] is Unclear,
                    kept => final(self)@.items[i] == kept,
                },
            final(self)@.cut <==> old(self)@.cut || exists|i: int|
                0 <= i < old(self)@.items.len() && (#[trigger] old(self)@.items[i] is Waiting
                    || old(self)@.items[i] is Out),
            final(self)@.wish == old(self)@.wish,
            final(self)@.can == old(self)@.can,
    {
        // Unproved: the prover writes the body.
    }

    /// What the user wants of the task, for [`gate`].
    ///
    /// - BT-8: that nothing more of it begins once it is over, however it ended,
    ///   so a worker that outlives a cut is told to end. Until then, what
    ///   [`Work::hold`], [`Work::go_on`] and [`Work::end`] made of it.
    /// - BT-15: the function has no precondition and never panics.
    pub fn wish(&self) -> (wish: Wish)
        ensures
            wish == if spec_over(self@) {
                Wish::End
            } else {
                self@.wish
            },
            self@.cut ==> wish is End,
            (exists|i: int|
                0 <= i < self@.items.len() && (#[trigger] self@.items[i] is Waiting
                    || self@.items[i] is Out)) ==> wish == self@.wish,
    {
        // Unproved: the prover writes the body.
        self.wish
    }

    /// How the task stands.
    ///
    /// - BT-2: it is over exactly when no step waits or is on its way. Until
    ///   then it runs, pauses, is paused or ends, as the user wants it, and it
    ///   is paused only once nothing is on its way. A task that is over was cut
    ///   off; or is done, when every step is; or was stopped, when the user
    ///   cancelled it and a step was never sent; or has missed something.
    /// - BT-15: the function has no precondition and never panics.
    pub fn phase(&self) -> (phase: Phase)
        ensures
            phase == spec_phase(self@),
            // Each phase, by the steps themselves.
            phase is Over <==> forall|i: int|
                0 <= i < self@.items.len() ==> !(#[trigger] self@.items[i] is Waiting) && !(
                self@.items[i] is Out),
            phase is Running ==> self@.wish is Go,
            phase is Ending ==> self@.wish is End,
            phase is Holding <==> self@.wish is Hold && exists|i: int|
                0 <= i < self@.items.len() && #[trigger] self@.items[i] is Out,
            phase is Held <==> {
                &&& self@.wish is Hold
                &&& forall|i: int|
                    0 <= i < self@.items.len() ==> !(#[trigger] self@.items[i] is Out)
                &&& exists|i: int|
                    0 <= i < self@.items.len() && #[trigger] self@.items[i] is Waiting
            },
            // How it ended.
            phase == Phase::Over(Over::Cut) <==> self@.cut,
            phase == Phase::Over(Over::Done) <==> forall|i: int|
                0 <= i < self@.items.len() ==> #[trigger] self@.items[i] is Done,
            phase == Phase::Over(Over::Stopped) <==> {
                &&& phase is Over
                &&& !self@.cut
                &&& self@.wish is End
                &&& exists|i: int|
                    0 <= i < self@.items.len() && #[trigger] self@.items[i] is NotSent
            },
    {
        // Unproved: the prover writes the body.
        Phase::Running
    }

    /// What the task offers the user now.
    ///
    /// - BT-3: exactly what [`Work::hold`], [`Work::go_on`] and [`Work::end`]
    ///   would take, and to ask again once the task is over and something is
    ///   left.
    /// - BT-15: the function has no precondition and never panics.
    pub fn offers(&self) -> (offers: Offers)
        ensures
            offers == spec_offers(self@),
            // Each offer, by the wish and the steps themselves.
            offers.hold <==> self@.can.hold && self@.wish is Go && exists|i: int|
                0 <= i < self@.items.len() && #[trigger] self@.items[i] is Waiting,
            offers.go_on <==> self@.wish is Hold && exists|i: int|
                0 <= i < self@.items.len() && (#[trigger] self@.items[i] is Waiting
                    || self@.items[i] is Out),
            offers.end <==> self@.can.end && !(self@.wish is End) && exists|i: int|
                0 <= i < self@.items.len() && (#[trigger] self@.items[i] is Waiting
                    || self@.items[i] is Out),
            offers.again <==> {
                &&& forall|i: int|
                    0 <= i < self@.items.len() ==> !(#[trigger] self@.items[i] is Waiting) && !(
                    self@.items[i] is Out)
                &&& exists|i: int|
                    0 <= i < self@.items.len() && (#[trigger] self@.items[i] is Failed
                        || self@.items[i] is Unclear || self@.items[i] is NotSent)
            },
            // Going on is offered only where pausing was.
            offers.go_on ==> self@.can.hold,
    {
        // Unproved: the prover writes the body.
        Offers { hold: false, go_on: false, end: false, again: false }
    }

    /// How many steps are in each state.
    ///
    /// - BT-6: each step is counted once, by its state, so the seven add up to
    ///   the number of steps.
    /// - BT-15: the function has no precondition and never panics.
    pub fn tally(&self) -> (tally: Tally)
        ensures
            tally.waiting as nat == spec_all_of(self@.items, Item::Waiting),
            tally.out as nat == spec_all_of(self@.items, Item::Out),
            tally.done as nat == spec_all_of(self@.items, Item::Done),
            tally.refused as nat == spec_all_of(self@.items, Item::Refused),
            tally.failed as nat == spec_all_of(self@.items, Item::Failed),
            tally.unclear as nat == spec_all_of(self@.items, Item::Unclear),
            tally.not_sent as nat == spec_all_of(self@.items, Item::NotSent),
            tally.waiting + tally.out + tally.done + tally.refused + tally.failed + tally.unclear
                + tally.not_sent == self@.items.len(),
    {
        // Unproved: the prover writes the body.
        Tally { waiting: 0, out: 0, done: 0, refused: 0, failed: 0, unclear: 0, not_sent: 0 }
    }

    /// How the step at a place stands, or none where there is none.
    pub fn item(&self, at: usize) -> (item: Option<Item>)
        ensures
            item == if at < self@.items.len() {
                Some(self@.items[at as int])
            } else {
                None
            },
    {
        // Unproved: the prover writes the body.
        let _unread = at;
        None
    }

    /// The places that "Go on" and "Try again" ask about, rising.
    ///
    /// - BT-7: once the task is over, every step that failed, is unclear or was
    ///   never sent, and no other; none that was refused. While it goes on,
    ///   none.
    /// - BT-15: the function has no precondition and never panics.
    pub fn left(&self) -> (left: Vec<usize>)
        ensures
            left@ == spec_left(self@),
            // The places, by the steps themselves.
            forall|i: int, j: int|
                #![trigger left@[i], left@[j]]
                0 <= i < j < left@.len() ==> left@[i] < left@[j],
            forall|at: usize| #[trigger]
                left@.contains(at) <==> {
                    &&& at < self@.items.len()
                    &&& self@.items[at as int] is Failed || self@.items[at as int] is Unclear
                        || self@.items[at as int] is NotSent
                    &&& forall|i: int|
                        0 <= i < self@.items.len() ==> !(#[trigger] self@.items[i] is Waiting) && !(
                        self@.items[i] is Out)
                },
    {
        // Unproved: the prover writes the body.
        Vec::new()
    }
}

/// Whether the worker may begin the next request, asked just before each.
///
/// - BT-8: none any more once the task was cancelled; none while it is paused;
///   while the pause the homeserver asked for lasts, none for as long as is left
///   of it; else at once. So neither pausing nor going on shortens that pause.
/// - BT-15: the function has no precondition and never panics.
pub fn gate(wish: Wish, now_ms: u64, until_ms: Option<u64>) -> (gate: Gate)
    ensures
        gate == spec_gate(wish, now_ms, until_ms),
        // Each answer, exactly when.
        gate is End <==> wish is End,
        gate is Hold <==> wish is Hold,
        gate is Go <==> wish is Go && match until_ms {
            None => true,
            Some(until) => until <= now_ms,
        },
        gate matches Gate::Wait(ms) ==> ms > 0 && until_ms is Some && now_ms + ms == until_ms->0,
{
    // Unproved: the prover writes the body. Nothing begins meanwhile.
    let _unread = (wish, now_ms, until_ms);
    Gate::Hold
}

/// Whether a task is on the list now.
///
/// - BT-9: a loud one always. A quiet one that goes on, from five seconds after
///   it began. A quiet one that is over, only if it was over five seconds or
///   more after it began, and then until seven seconds after it began: it stays
///   two seconds at least.
/// - BT-15: the function has no precondition and never panics, whatever the
///   times.
pub fn on_list(entry: Entry, now_ms: u64) -> (listed: bool)
    ensures
        listed == spec_on_list(entry, now_ms as int),
        // The three cases, in numbers.
        !entry.quiet ==> listed,
        entry.quiet && entry.over_ms is None ==> (listed <==> now_ms - entry.began_ms >= 5_000),
        entry.quiet && entry.over_ms is Some ==> (listed <==> entry.over_ms->0 - entry.began_ms
            >= 5_000 && now_ms - entry.began_ms < 7_000),
{
    // Unproved: the prover writes the body.
    let _unread = (entry, now_ms);
    false
}

/// The places of the entries on the list, in the order they are drawn.
///
/// - BT-10: those that go on first, the one that began first ahead; then the
///   ended, the one that ended last ahead; of two alike the one with the lower
///   place. Each entry on the list once, and no other.
/// - BT-15: the function has no precondition and never panics.
pub fn order(entries: &[Entry], now_ms: u64) -> (order: Vec<usize>)
    ensures
        spec_ordered(entries@, now_ms as int, order@),
        // The order, by the times themselves.
        forall|p: int, q: int|
            #![trigger order@[p], order@[q]]
            0 <= p < q < order@.len() ==> {
                let one = entries@[order@[p] as int];
                let other = entries@[order@[q] as int];
                &&& one.over_ms is Some ==> other.over_ms is Some && one.over_ms->0
                    >= other.over_ms->0
                &&& one.over_ms is None && other.over_ms is None ==> one.began_ms <= other.began_ms
                &&& one.over_ms == other.over_ms && (one.over_ms is Some || one.began_ms
                    == other.began_ms) ==> order@[p] < order@[q]
            },
{
    // Unproved: the prover writes the body.
    let _unread = (entries, now_ms);
    Vec::new()
}

/// How many milliseconds from now the list changes though nothing is reported,
/// or none if it does not. The shell draws again then.
///
/// - BT-11: the least number of milliseconds, never 0, after which some entry is
///   on the list that is not now, or the other way round. A time that the clock
///   does not reach never comes.
/// - BT-15: the function has no precondition and never panics.
pub fn turns_in(entries: &[Entry], now_ms: u64) -> (turns: Option<u64>)
    ensures
        turns matches Some(after) ==> spec_turned(entries@, now_ms, after) && forall|sooner: u64|
            sooner < after ==> !#[trigger] spec_turned(entries@, now_ms, sooner),
        turns is None ==> forall|after: u64| !#[trigger] spec_turned(entries@, now_ms, after),
        turns != Some(0u64),
        // What turns: a quiet task that goes on comes after five seconds, and
        // one that is over goes after seven.
        turns matches Some(after) ==> exists|i: int|
            0 <= i < entries@.len() && (#[trigger] entries@[i]).quiet && now_ms + after
                == entries@[i].began_ms + if entries@[i].over_ms is None {
                5_000int
            } else {
                7_000int
            },
        // And none that does is waited past.
        forall|i: int|
            0 <= i < entries@.len() && (#[trigger] entries@[i]).quiet && entries@[i].over_ms is None
                && now_ms < entries@[i].began_ms + 5_000 <= u64::MAX ==> turns is Some && now_ms
                + turns->0 <= entries@[i].began_ms + 5_000,
        forall|i: int|
            0 <= i < entries@.len() && (#[trigger] entries@[i]).quiet && entries@[i].over_ms is Some
                && entries@[i].over_ms->0 >= entries@[i].began_ms + 5_000 && now_ms
                < entries@[i].began_ms + 7_000 <= u64::MAX ==> turns is Some && now_ms + turns->0
                <= entries@[i].began_ms + 7_000,
{
    // Unproved: the prover writes the body.
    let _unread = (entries, now_ms);
    None
}

/// The places of the entries the shell forgets, rising.
///
/// - BT-12: of the quiet ones, those that are over and not on the list, which
///   never come back to it. Of the ended loud ones, all but the fifty that
///   ended last, of two alike the one with the higher place first. None that
///   goes on.
/// - BT-15: the function has no precondition and never panics.
pub fn outlived(entries: &[Entry], now_ms: u64) -> (gone: Vec<usize>)
    ensures
        forall|i: int, j: int|
            #![trigger gone@[i], gone@[j]]
            0 <= i < j < gone@.len() ==> gone@[i] < gone@[j],
        forall|at: usize| #[trigger]
            gone@.contains(at) <==> at < entries@.len() && spec_outlived(
                entries@,
                at as int,
                now_ms as int,
            ),
        // None that goes on, whatever the rest says.
        forall|at: usize| #[trigger]
            gone@.contains(at) ==> at < entries@.len() && entries@[at as int].over_ms is Some,
        // A quiet one, in numbers.
        forall|at: usize|
            at < entries@.len() && entries@[at as int].quiet && entries@[at as int].over_ms is Some
                ==> (#[trigger] gone@.contains(at) <==> entries@[at as int].over_ms->0
                - entries@[at as int].began_ms < 5_000 || now_ms - entries@[at as int].began_ms
                >= 7_000),
        // No loud one goes before one that ended sooner.
        forall|a: usize, b: usize|
            #![trigger gone@.contains(a), gone@.contains(b)]
            gone@.contains(a) && b < entries@.len() && !gone@.contains(b)
                && !entries@[a as int].quiet && !entries@[b as int].quiet
                && entries@[b as int].over_ms is Some ==> entries@[a as int].over_ms->0
                <= entries@[b as int].over_ms->0,
{
    // Unproved: the prover writes the body.
    let _unread = (entries, now_ms);
    Vec::new()
}

/// What the button in the status bar counts.
///
/// - BT-13: `active` counts the entries on the list that are not over; `missed`
///   the loud ones that ended with a part not done and that the view has not
///   shown since.
/// - BT-15: the function has no precondition and never panics.
pub fn summary(entries: &[Entry], now_ms: u64) -> (summary: Summary)
    ensures
        summary.active as nat == spec_summed(entries@, now_ms as int, entries@.len() as int).0,
        summary.missed as nat == spec_summed(entries@, now_ms as int, entries@.len() as int).1,
        // When there is something to say, in words of its own.
        summary.active == 0 <==> forall|i: int|
            0 <= i < entries@.len() && (#[trigger] entries@[i]).over_ms is None
                ==> entries@[i].quiet && now_ms - entries@[i].began_ms < 5_000,
        summary.missed == 0 <==> forall|i: int|
            0 <= i < entries@.len() && !(#[trigger] entries@[i]).quiet
                && entries@[i].over_ms is Some && entries@[i].missed ==> entries@[i].seen,
        summary.active + summary.missed <= entries@.len(),
{
    // Unproved: the prover writes the body.
    let _unread = (entries, now_ms);
    Summary { active: 0, missed: 0 }
}

/// Whether a screen reader is told that a task's phase changed.
///
/// - BT-14: exactly when the task is over now and was not before. Of a quiet
///   one only when it was on the list, and not when it is done.
/// - BT-15: the function has no precondition and never panics.
pub fn spoken(quiet: bool, listed: bool, before: Phase, after: Phase) -> (said: bool)
    ensures
        said == spec_spoken(quiet, listed, before, after),
        // Only the end, and only once.
        said ==> after is Over && !(before is Over),
        after is Over && !(before is Over) ==> {
            &&& !quiet ==> said
            &&& quiet ==> (said <==> listed && after != Phase::Over(Over::Done))
        },
{
    // Unproved: the prover writes the body.
    let _unread = (quiet, listed, before, after);
    false
}

/// BT-1, in values: where a step may go from each state.
pub proof fn lemma_bt1_moves_in_values()
    ensures
// One that waits: to its request, to any end at once, never to itself.

        !spec_may_move(Item::Waiting, Item::Waiting),
        spec_may_move(Item::Waiting, Item::Out),
        spec_may_move(Item::Waiting, Item::Done),
        spec_may_move(Item::Waiting, Item::Refused),
        spec_may_move(Item::Waiting, Item::Failed),
        spec_may_move(Item::Waiting, Item::Unclear),
        spec_may_move(Item::Waiting, Item::NotSent),
        // One on its way: back, when the server put it off, or to any end.
        spec_may_move(Item::Out, Item::Waiting),
        !spec_may_move(Item::Out, Item::Out),
        spec_may_move(Item::Out, Item::Done),
        spec_may_move(Item::Out, Item::Refused),
        spec_may_move(Item::Out, Item::Failed),
        spec_may_move(Item::Out, Item::Unclear),
        spec_may_move(Item::Out, Item::NotSent),
        // The others stay.
        forall|to: Item| !spec_may_move(Item::Done, to),
        forall|to: Item| !spec_may_move(Item::Refused, to),
        forall|to: Item| !spec_may_move(Item::Failed, to),
        forall|to: Item| !spec_may_move(Item::Unclear, to),
        forall|to: Item| !spec_may_move(Item::NotSent, to),
{
}

/// BT-1 to BT-7, in values: a command on three people. The first is asked
/// for; the user pauses, and it is paused only when the first answer is in. They
/// go on; the second request is put off by the server, so a pause then holds at
/// once. They cancel; the worker, which had just begun the second, says so, and
/// then that it is done. The third was never sent.
pub proof fn lemma_bt2_a_command_in_values()
    ensures
        ({
            let both = Can { hold: true, end: true };
            let begun = spec_begun(3, both);
            let first = spec_after(begun, Act::Hear(0, Item::Out));
            let pausing = spec_after(first, Act::Hold);
            let paused = spec_after(pausing, Act::Hear(0, Item::Done));
            let going = spec_after(paused, Act::GoOn);
            let second = spec_after(going, Act::Hear(1, Item::Out));
            let put_off = spec_after(second, Act::Hear(1, Item::Waiting));
            let held = spec_after(put_off, Act::Hold);
            let ending = spec_after(held, Act::End);
            let crossed = spec_after(ending, Act::Hear(1, Item::Out));
            let answered = spec_after(crossed, Act::Hear(1, Item::Done));
            let over = spec_after(answered, Act::Hear(2, Item::NotSent));
            &&& spec_phase(begun) == Phase::Running
            &&& spec_phase(first) == Phase::Running
            &&& spec_phase(pausing) == Phase::Holding
            &&& spec_offers(pausing) == (Offers {
                hold: false,
                go_on: true,
                end: true,
                again: false,
            })
            &&& spec_phase(paused) == Phase::Held
            &&& spec_phase(going) == Phase::Running
            &&& spec_phase(put_off) == Phase::Running
            &&& spec_offers(put_off) == (Offers {
                hold: true,
                go_on: false,
                end: true,
                again: false,
            })
            &&& spec_phase(held) == Phase::Held
            &&& spec_phase(ending) == Phase::Ending
            &&& ending.items == seq![Item::Done, Item::Waiting, Item::Waiting]
            &&& spec_offers(ending) == (Offers {
                hold: false,
                go_on: false,
                end: false,
                again: false,
            })
            &&& spec_after(ending, Act::GoOn) == ending
            &&& spec_phase(crossed) == Phase::Ending
            &&& spec_left(answered) == Seq::<usize>::empty()
            &&& spec_phase(over) == Phase::Over(Over::Stopped)
            &&& spec_left(over) == seq![2usize]
            &&& spec_offers(over) == (Offers { hold: false, go_on: false, end: false, again: true })
        }),
{
    let both = Can { hold: true, end: true };
    let begun = spec_begun(3, both);
    let first = spec_after(begun, Act::Hear(0, Item::Out));
    let pausing = spec_after(first, Act::Hold);
    let paused = spec_after(pausing, Act::Hear(0, Item::Done));
    let going = spec_after(paused, Act::GoOn);
    let second = spec_after(going, Act::Hear(1, Item::Out));
    let put_off = spec_after(second, Act::Hear(1, Item::Waiting));
    let held = spec_after(put_off, Act::Hold);
    let ending = spec_after(held, Act::End);
    let crossed = spec_after(ending, Act::Hear(1, Item::Out));
    let answered = spec_after(crossed, Act::Hear(1, Item::Done));
    let over = spec_after(answered, Act::Hear(2, Item::NotSent));
    reveal_with_fuel(spec_count, 4);
    reveal_with_fuel(spec_left_first, 4);
    assert(begun.items[0] is Waiting && begun.items[2] is Waiting);
    assert(first.items[2] is Waiting);
    assert(pausing.items[2] is Waiting);
    assert(paused.items[2] is Waiting);
    assert(going.items[2] is Waiting);
    assert(put_off.items[2] is Waiting);
    assert(held.items[2] is Waiting);
    assert(ending.items =~= seq![Item::Done, Item::Waiting, Item::Waiting]);
    assert(ending.items[2] is Waiting);
    assert(crossed.items[2] is Waiting);
    assert(answered.items[2] is Waiting);
    assert(over.items =~= seq![Item::Done, Item::Done, Item::NotSent]);
    assert(spec_left(over) =~= seq![2usize]);
}

/// BT-2, BT-3 and BT-7, in values: how tasks of two steps end, what is left of
/// them and whether they can be tried again; a task of none; and the last step
/// on its way, which cannot be paused and can be cancelled.
pub proof fn lemma_bt2_ends_in_values()
    ensures
        ({
            let both = Can { hold: true, end: true };
            let ended = |one: Item, other: Item, wish: Wish|
                WorkModel { items: seq![one, other], can: both, wish, cut: false };
            let done = ended(Item::Done, Item::Done, Wish::Go);
            let refused = ended(Item::Done, Item::Refused, Wish::Go);
            let failed = ended(Item::Failed, Item::Refused, Wish::Go);
            let last = ended(Item::Done, Item::Out, Wish::Go);
            &&& spec_phase(done) == Phase::Over(Over::Done)
            &&& !spec_offers(
                done,
            ).again
            // What the rules refused is a part not done, and is not asked again.
            &&& spec_phase(refused) == Phase::Over(Over::Missed)
            &&& spec_left(refused) == Seq::<usize>::empty()
            &&& !spec_offers(refused).again
            &&& spec_phase(failed) == Phase::Over(Over::Missed)
            &&& spec_left(failed) == seq![0usize]
            &&& spec_offers(
                failed,
            ).again
            // Cancelled, and all was done all the same.
            &&& spec_phase(ended(Item::Done, Item::Done, Wish::End)) == Phase::Over(
                Over::Done,
            )
            // Cancelled when nothing waited any more.
            &&& spec_phase(ended(Item::Done, Item::Unclear, Wish::End)) == Phase::Over(
                Over::Missed,
            )
            // Never sent, and not because the user cancelled.
            &&& spec_phase(ended(Item::Done, Item::NotSent, Wish::Go)) == Phase::Over(Over::Missed)
            &&& spec_phase(ended(Item::Failed, Item::NotSent, Wish::End)) == Phase::Over(
                Over::Stopped,
            )
            &&& spec_phase(spec_begun(0, both)) == Phase::Over(Over::Done)
            &&& spec_offers(last) == (Offers { hold: false, go_on: false, end: true, again: false })
        }),
{
    let both = Can { hold: true, end: true };
    let last = WorkModel {
        items: seq![Item::Done, Item::Out],
        can: both,
        wish: Wish::Go,
        cut: false,
    };
    assert(last.items[1] is Out);
    reveal_with_fuel(spec_count, 3);
    reveal_with_fuel(spec_left_first, 3);
    assert(spec_left_first(seq![Item::Failed, Item::Refused], 2) =~= seq![0usize]);
}

/// BT-3 and BT-4. Pausing a task and going on again leaves it as it was, and
/// one that was cancelled stays so whatever happens to it.
pub proof fn lemma_bt4_a_pause_leaves_no_trace(work: WorkModel, act: Act)
    requires
        spec_holds(work),
    ensures
        spec_offers(work).hold ==> spec_after(spec_after(work, Act::Hold), Act::GoOn) == work,
        work.wish is End ==> spec_after(work, act).wish is End,
{
}

/// BT-5. What is kept of a task says the same after a restart whenever it was
/// kept: before its worker was gone, after, or after a restart before that. It
/// is what the task itself says once it is cut.
pub proof fn lemma_bt5_a_restart_is_a_cut(work: WorkModel)
    requires
        spec_holds(work),
        !spec_over(work) || work.cut,
    ensures
        ({
            let cut = spec_after(work, Act::Cut);
            let before = spec_read_back(work.items, work.can);
            let after = spec_read_back(cut.items, work.can);
            &&& spec_phase(cut) == Phase::Over(Over::Cut)
            &&& before.items == cut.items
            &&& after == before
            &&& spec_phase(before) == Phase::Over(Over::Cut)
            &&& spec_left(before) == spec_left(cut)
            &&& spec_offers(before).again
        }),
{
    let cut = spec_after(work, Act::Cut);
    let before = spec_read_back(work.items, work.can);
    let after = spec_read_back(cut.items, work.can);
    assert(before.items =~= cut.items);
    assert(after.items =~= before.items);
    let i = if work.cut {
        choose|i: int|
            0 <= i < work.items.len() && (#[trigger] work.items[i] is Unclear
                || work.items[i] is NotSent)
    } else {
        choose|i: int| 0 <= i < work.items.len() && !spec_ended(#[trigger] work.items[i])
    };
    assert(cut.items[i] is Unclear || cut.items[i] is NotSent);
    lemma_left_some(before.items, i, before.items.len() as int);
}

/// BT-5, in values: a task with one step of each state, cut off.
pub proof fn lemma_bt5_a_cut_in_values(can: Can, wish: Wish)
    ensures
        ({
            let work = WorkModel {
                items: seq![
                    Item::Done,
                    Item::Out,
                    Item::Waiting,
                    Item::Failed,
                    Item::Refused,
                    Item::NotSent,
                    Item::Unclear,
                ],
                can,
                wish,
                cut: false,
            };
            let cut = spec_after(work, Act::Cut);
            &&& cut.items == seq![
                Item::Done,
                Item::Unclear,
                Item::NotSent,
                Item::Failed,
                Item::Refused,
                Item::NotSent,
                Item::Unclear,
            ]
            &&& spec_left(cut) == seq![
                1usize,
                2usize,
                3usize,
                5usize,
                6usize,
            ]
            // What had ended before was not cut off, now or at a restart.
            &&& spec_after(spec_begun(0, can), Act::Cut) == spec_begun(0, can)
            &&& !spec_read_back(seq![Item::Done, Item::Failed, Item::Refused], can).cut
        }),
{
    let items = seq![
        Item::Done,
        Item::Out,
        Item::Waiting,
        Item::Failed,
        Item::Refused,
        Item::NotSent,
        Item::Unclear,
    ];
    let work = WorkModel { items, can, wish, cut: false };
    let cut = spec_after(work, Act::Cut);
    assert(work.items[1] is Out);
    assert(cut.items =~= seq![
        Item::Done,
        Item::Unclear,
        Item::NotSent,
        Item::Failed,
        Item::Refused,
        Item::NotSent,
        Item::Unclear,
    ]);
    reveal_with_fuel(spec_left_first, 8);
    assert(spec_left(cut) =~= seq![1usize, 2usize, 3usize, 5usize, 6usize]);
}

/// BT-6. A step that moves is counted where it goes and no longer where it
/// was, and no other count changes.
pub proof fn lemma_bt6_a_step_moves_from_count_to_count(
    work: WorkModel,
    at: int,
    to: Item,
    item: Item,
)
    requires
        0 <= at < work.items.len(),
        spec_may_move(work.items[at], to),
    ensures
        ({
            let after = spec_after(work, Act::Hear(at, to));
            let before = spec_all_of(work.items, item);
            spec_all_of(after.items, item) == if item == to {
                before + 1int
            } else if item == work.items[at] {
                before - 1
            } else {
                before as int
            }
        }),
{
    lemma_count_moved(work.items, at, to, item, work.items.len() as int);
}

/// BT-2 and BT-14. A task that is over is over for good: nothing that happens
/// to it changes it. So its end is said once.
pub proof fn lemma_bt14_the_end_is_said_once(
    work: WorkModel,
    act: Act,
    then: Act,
    quiet: bool,
    listed: bool,
    later: bool,
)
    requires
        spec_holds(work),
    ensures
        spec_over(work) ==> spec_after(work, act) == work,
        ({
            let after = spec_after(work, act);
            let end = spec_after(after, then);
            spec_spoken(quiet, listed, spec_phase(work), spec_phase(after)) ==> !spec_spoken(
                quiet,
                later,
                spec_phase(after),
                spec_phase(end),
            )
        }),
        spec_holds(spec_after(work, act)),
{
    if act is Cut && !spec_over(work) {
        let i = choose|i: int| 0 <= i < work.items.len() && !spec_ended(#[trigger] work.items[i]);
        let after = spec_after(work, act);
        assert(after.items[i] is Unclear || after.items[i] is NotSent);
    }
}

/// BT-8, in values: the homeserver asks for a pause until 60,000. The worker
/// waits what is left of it; the user pauses and goes on, and what is left then
/// is waited; the request goes at 60,000.
pub proof fn lemma_bt8_a_pause_of_the_servers_in_values()
    ensures
        spec_gate(Wish::Go, 10_000, Some(60_000)) == Gate::Wait(50_000),
        spec_gate(Wish::Hold, 20_000, Some(60_000)) == Gate::Hold,
        spec_gate(Wish::Go, 30_000, Some(60_000)) == Gate::Wait(30_000),
        spec_gate(Wish::Go, 59_999, Some(60_000)) == Gate::Wait(1),
        spec_gate(Wish::Go, 60_000, Some(60_000)) == Gate::Go,
        spec_gate(Wish::Go, 0, None) == Gate::Go,
        spec_gate(Wish::Hold, 70_000, Some(60_000)) == Gate::Hold,
        spec_gate(Wish::End, 10_000, Some(60_000)) == Gate::End,
{
}

/// BT-9, in values: a quiet task that began at 1,000. It comes on the list at
/// 6,000. Over at 5,999 it never does; over at 6,000 or 7,000 it stays until
/// 8,000; over at 9,000 it goes at once. And a loud one, at any time.
pub proof fn lemma_bt9_a_slow_task_in_values()
    ensures
        ({
            let quiet = |over_ms: Option<u64>|
                Entry { quiet: true, began_ms: 1_000, over_ms, missed: false, seen: false };
            let loud = Entry {
                quiet: false,
                began_ms: 1_000,
                over_ms: Some(1_001),
                missed: false,
                seen: true,
            };
            &&& !spec_on_list(quiet(None), 5_999)
            &&& spec_on_list(quiet(None), 6_000)
            &&& spec_on_list(quiet(None), 1_000_000)
            &&& !spec_on_list(quiet(Some(5_999)), 5_999)
            &&& !spec_on_list(quiet(Some(5_999)), 6_500)
            &&& spec_on_list(quiet(Some(6_000)), 6_000)
            &&& spec_on_list(quiet(Some(6_000)), 7_999)
            &&& spec_on_list(quiet(Some(7_000)), 7_999)
            &&& !spec_on_list(quiet(Some(7_000)), 8_000)
            &&& !spec_on_list(quiet(Some(9_000)), 9_000)
            &&& spec_on_list(loud, 0)
            &&& spec_on_list(loud, 1_000_000)
        }),
{
}

/// BT-9. No end of a task brings it on the list, a task that goes on does not
/// leave it, and one that is over does not come back.
pub proof fn lemma_bt9_a_task_comes_once_and_goes_once(
    entry: Entry,
    over_ms: u64,
    now_ms: int,
    later_ms: int,
)
    requires
        now_ms <= later_ms,
    ensures
        entry.over_ms is None && spec_on_list(
            Entry { over_ms: Some(over_ms), ..entry },
            over_ms as int,
        ) ==> spec_on_list(entry, over_ms as int),
        entry.over_ms is None && spec_on_list(entry, now_ms) ==> spec_on_list(entry, later_ms),
        entry.over_ms is Some && !spec_on_list(entry, now_ms) ==> !spec_on_list(entry, later_ms),
{
}

/// BT-10 and BT-13, in values: six entries at 10,000. Places 1 and 4 go on and
/// began at the same time, 5 is a slow image that began before them, 3 one that
/// is not slow yet; 0 and 2 have ended.
pub proof fn lemma_bt10_an_order_in_values()
    ensures
        ({
            let entry = |quiet: bool, began_ms: u64, over_ms: Option<u64>|
                Entry { quiet, began_ms, over_ms, missed: true, seen: false };
            let entries = seq![
                entry(false, 1_000, Some(8_000)),
                entry(false, 4_000, None),
                entry(false, 2_000, Some(9_000)),
                entry(true, 5_001, None),
                entry(false, 4_000, None),
                entry(true, 3_000, None),
            ];
            &&& spec_ordered(entries, 10_000, seq![5usize, 1usize, 4usize, 2usize, 0usize])
            &&& spec_summed(entries, 10_000, 6) == (
                3nat,
                2nat,
            )
            // One millisecond later the other image is slow too.
            &&& spec_turned(entries, 10_000, 1)
            &&& spec_ordered(entries, 10_001, seq![5usize, 1usize, 4usize, 3usize, 2usize, 0usize])
        }),
{
    let entry = |quiet: bool, began_ms: u64, over_ms: Option<u64>|
        Entry { quiet, began_ms, over_ms, missed: true, seen: false };
    let entries = seq![
        entry(false, 1_000, Some(8_000)),
        entry(false, 4_000, None),
        entry(false, 2_000, Some(9_000)),
        entry(true, 5_001, None),
        entry(false, 4_000, None),
        entry(true, 3_000, None),
    ];
    reveal_with_fuel(spec_summed, 7);
    let now = seq![5usize, 1usize, 4usize, 2usize, 0usize];
    assert(now[0] == 5 && now[1] == 1 && now[2] == 4 && now[3] == 2 && now[4] == 0);
    let then = seq![5usize, 1usize, 4usize, 3usize, 2usize, 0usize];
    assert(then[0] == 5 && then[1] == 1 && then[2] == 4 && then[3] == 3 && then[4] == 2 && then[5]
        == 0);
    assert(spec_on_list(entries[3], 10_001) != spec_on_list(entries[3], 10_000));
}

/// BT-10. The entries and the time leave no choice of the order.
pub proof fn lemma_bt10_the_order_is_the_only_one(
    entries: Seq<Entry>,
    now_ms: int,
    one: Seq<usize>,
    other: Seq<usize>,
)
    requires
        spec_ordered(entries, now_ms, one),
        spec_ordered(entries, now_ms, other),
    ensures
        one == other,
{
    lemma_same_prefix(entries, now_ms, one, other, one.len() as int);
    lemma_same_prefix(entries, now_ms, other, one, other.len() as int);
    assert(one =~= other);
}

/// BT-12, in values: loud tasks that ended one after the other, and as many
/// that ended at once. Of fifty none is forgotten; of more, in the first case
/// those that ended first, in the second those behind the first fifty places.
pub proof fn lemma_bt12_fifty_are_kept_in_values(n: nat, at: int, now_ms: int)
    requires
        0 <= at < n <= 1_000,
    ensures
        ({
            let ended = |over_ms: int|
                Entry {
                    quiet: false,
                    began_ms: 0,
                    over_ms: Some(over_ms as u64),
                    missed: false,
                    seen: false,
                };
            let in_turn = Seq::new(n, |i: int| ended(i));
            let at_once = Seq::new(n, |i: int| ended(7));
            &&& spec_outlived(in_turn, at, now_ms) <==> at + 50 < n
            &&& spec_outlived(at_once, at, now_ms) <==> at >= 50
        }),
{
    let ended = |over_ms: int|
        Entry {
            quiet: false,
            began_ms: 0,
            over_ms: Some(over_ms as u64),
            missed: false,
            seen: false,
        };
    let in_turn = Seq::new(n, |i: int| ended(i));
    let at_once = Seq::new(n, |i: int| ended(7));
    lemma_ahead_in_turn(in_turn, at, n as int);
    lemma_ahead_at_once(at_once, at, n as int);
    assert(spec_stays(in_turn[at]) && spec_stays(at_once[at]));
}

/// BT-12, in values: tasks that go on and quiet ones take no place of the
/// fifty. Before one loud task that ended first stand forty-nine that ended
/// later; fifty more go on, or are quiet and over.
pub proof fn lemma_bt12_only_ended_loud_ones_count(quiet: bool, now_ms: int)
    ensures
        ({
            let loud = |over_ms: Option<u64>, quiet: bool|
                Entry { quiet, began_ms: 0, over_ms, missed: false, seen: false };
            let entries = Seq::new(
                100,
                |i: int|
                    if i == 0 {
                        loud(Some(1), false)
                    } else if i < 50 {
                        loud(Some(2), false)
                    } else if quiet {
                        loud(Some(3), true)
                    } else {
                        loud(None, false)
                    },
            );
            !spec_outlived(entries, 0, now_ms)
        }),
{
    let loud = |over_ms: Option<u64>, quiet: bool|
        Entry { quiet, began_ms: 0, over_ms, missed: false, seen: false };
    let entries = Seq::new(
        100,
        |i: int|
            if i == 0 {
                loud(Some(1), false)
            } else if i < 50 {
                loud(Some(2), false)
            } else if quiet {
                loud(Some(3), true)
            } else {
                loud(None, false)
            },
    );
    lemma_ahead_of_few(entries, 0, 50, 100);
}

/// BT-14, in values: each end of a loud task is said, and of a listed quiet
/// one each but that it is done; a pause, a cancel and going on are not said.
pub proof fn lemma_bt14_what_is_said_in_values()
    ensures
        spec_spoken(false, true, Phase::Running, Phase::Over(Over::Done)),
        spec_spoken(false, true, Phase::Ending, Phase::Over(Over::Stopped)),
        spec_spoken(false, true, Phase::Held, Phase::Over(Over::Cut)),
        spec_spoken(false, false, Phase::Running, Phase::Over(Over::Missed)),
        !spec_spoken(true, true, Phase::Running, Phase::Over(Over::Done)),
        spec_spoken(true, true, Phase::Running, Phase::Over(Over::Missed)),
        spec_spoken(true, true, Phase::Ending, Phase::Over(Over::Stopped)),
        !spec_spoken(true, false, Phase::Running, Phase::Over(Over::Missed)),
        !spec_spoken(false, true, Phase::Running, Phase::Holding),
        !spec_spoken(false, true, Phase::Holding, Phase::Held),
        !spec_spoken(false, true, Phase::Held, Phase::Running),
        !spec_spoken(false, true, Phase::Running, Phase::Ending),
        !spec_spoken(false, true, Phase::Over(Over::Missed), Phase::Over(Over::Missed)),
{
}

/// BT-6. A count of none says that no step is in the state, and the count of
/// every step that every one is.
proof fn lemma_count_bounds(items: Seq<Item>, item: Item, n: int)
    requires
        0 <= n <= items.len(),
    ensures
        spec_count(items, item, n) <= n,
        spec_count(items, item, n) == 0 <==> forall|i: int|
            0 <= i < n ==> #[trigger] items[i] != item,
        spec_count(items, item, n) == n <==> forall|i: int|
            0 <= i < n ==> #[trigger] items[i] == item,
    decreases n,
{
    if n > 0 {
        lemma_count_bounds(items, item, n - 1);
    }
}

/// BT-6. The count after one step moved.
proof fn lemma_count_moved(items: Seq<Item>, at: int, to: Item, item: Item, n: int)
    requires
        0 <= at < items.len(),
        0 <= n <= items.len(),
        items[at] != to,
    ensures
        spec_count(items.update(at, to), item, n) == spec_count(items, item, n) + if at >= n {
            0int
        } else if item == to {
            1int
        } else if item == items[at] {
            -1int
        } else {
            0int
        },
    decreases n,
{
    if n > 0 {
        lemma_count_moved(items, at, to, item, n - 1);
    }
}

/// BT-7. What the places among the first steps say of each step, and that they
/// rise.
proof fn lemma_left_first(items: Seq<Item>, n: int)
    requires
        0 <= n <= items.len(),
        items.len() <= usize::MAX,
    ensures
        forall|i: int|
            0 <= i < spec_left_first(items, n).len() ==> #[trigger] spec_left_first(items, n)[i]
                < n,
        forall|i: int, j: int|
            #![trigger spec_left_first(items, n)[i], spec_left_first(items, n)[j]]
            0 <= i < j < spec_left_first(items, n).len() ==> spec_left_first(items, n)[i]
                < spec_left_first(items, n)[j],
        forall|at: usize| #[trigger]
            spec_left_first(items, n).contains(at) <==> at < n && (items[at as int] is Failed
                || items[at as int] is Unclear || items[at as int] is NotSent),
    decreases n,
{
    broadcast use vstd::seq_lib::lemma_seq_contains_after_push;

    if n > 0 {
        lemma_left_first(items, n - 1);
        let before = spec_left_first(items, n - 1);
        let all = spec_left_first(items, n);
        assert(all == before || all == before.push((n - 1) as usize));
        assert forall|i: int| 0 <= i < all.len() implies #[trigger] all[i] < n by {
            if i < before.len() {
                assert(all[i] == before[i]);
            }
        }
        assert forall|i: int, j: int|
            #![trigger all[i], all[j]]
            0 <= i < j < all.len() implies all[i] < all[j] by {
            assert(all[i] == before[i]);
            if j < before.len() {
                assert(all[j] == before[j]);
            }
        }
    }
}

/// BT-7. Something is left where a step was not done and may be asked again.
proof fn lemma_left_some(items: Seq<Item>, i: int, n: int)
    requires
        0 <= i < n <= items.len(),
        items[i] is Failed || items[i] is Unclear || items[i] is NotSent,
    ensures
        spec_left_first(items, n).len() > 0,
    decreases n,
{
    if i < n - 1 {
        lemma_left_some(items, i, n - 1);
    }
}

/// BT-12. How many ended loud entries stand before one, where they ended one
/// after the other.
proof fn lemma_ahead_in_turn(entries: Seq<Entry>, at: int, n: int)
    requires
        0 <= at < entries.len(),
        0 <= n <= entries.len(),
        forall|i: int|
            0 <= i < entries.len() ==> spec_stays(#[trigger] entries[i]) && entries[i].over_ms
                == Some(i as u64),
        entries.len() <= 1_000,
    ensures
        spec_ahead(entries, at, n) == if n > at + 1 {
            n - at - 1
        } else {
            0
        },
    decreases n,
{
    if n > 0 {
        lemma_ahead_in_turn(entries, at, n - 1);
        assert(spec_stays(entries[n - 1]) && spec_stays(entries[at]));
    }
}

/// BT-12. The same, where they ended at once.
proof fn lemma_ahead_at_once(entries: Seq<Entry>, at: int, n: int)
    requires
        0 <= at < entries.len(),
        0 <= n <= entries.len(),
        forall|i: int|
            0 <= i < entries.len() ==> spec_stays(#[trigger] entries[i]) && entries[i].over_ms
                == Some(7u64),
    ensures
        spec_ahead(entries, at, n) == if n > at {
            at
        } else {
            n
        },
    decreases n,
{
    if n > 0 {
        lemma_ahead_at_once(entries, at, n - 1);
        assert(spec_stays(entries[n - 1]) && spec_stays(entries[at]));
    }
}

/// BT-12. No more stand before an entry than are of ended loud tasks.
proof fn lemma_ahead_of_few(entries: Seq<Entry>, at: int, few: int, n: int)
    requires
        0 <= at < few <= entries.len(),
        0 <= n <= entries.len(),
        forall|i: int| few <= i < entries.len() ==> !spec_stays(#[trigger] entries[i]),
    ensures
        spec_ahead(entries, at, n) <= if n > few {
            few
        } else {
            n
        } - if n > at {
            1int
        } else {
            0int
        },
    decreases n,
{
    if n > 0 {
        lemma_ahead_of_few(entries, at, few, n - 1);
    }
}

/// BT-10. Two answers have the same first places, as many as one likes.
proof fn lemma_same_prefix(
    entries: Seq<Entry>,
    now_ms: int,
    one: Seq<usize>,
    other: Seq<usize>,
    n: int,
)
    requires
        spec_ordered(entries, now_ms, one),
        spec_ordered(entries, now_ms, other),
        0 <= n <= one.len(),
    ensures
        n <= other.len(),
        forall|k: int| 0 <= k < n ==> #[trigger] one[k] == other[k],
    decreases n,
{
    if n > 0 {
        lemma_same_prefix(entries, now_ms, one, other, n - 1);
        let own = one[n - 1];
        assert(one.contains(own));
        assert(other.contains(own));
        let q = choose|q: int| 0 <= q < other.len() && other[q] == own;
        if q < n - 1 {
            assert(one[q] == other[q]);
            assert(spec_before(entries, one[q] as int, one[n - 1] as int));
        }
        if q > n - 1 {
            let theirs = other[n - 1];
            assert(other.contains(theirs));
            assert(one.contains(theirs));
            let p = choose|p: int| 0 <= p < one.len() && one[p] == theirs;
            assert(spec_before(entries, other[n - 1] as int, other[q] as int));
            if p < n - 1 {
                assert(one[p] == other[p]);
                assert(spec_before(entries, other[p] as int, other[n - 1] as int));
            } else if p > n - 1 {
                assert(spec_before(entries, one[n - 1] as int, one[p] as int));
            }
        }
    }
}

} // verus!
