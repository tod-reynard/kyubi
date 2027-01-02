// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Which room keys go to the key backup (D1421).
//!
//! Component 251 of [verification.md](../../../docs/verification.md),
//! properties BK-1 to BK-10.
//!
//! The account's store hands the SDK the room keys to upload, a batch at a
//! time. [`batch`] picks them out of what was read, by what the settings say of
//! each key's room, or has the store read more. [`Quiet`] says when a look can
//! be saved. [`told`] is what room info says of a room's keys, and
//! [`brings_back`] whether the recovery key brings the messages back, and
//! [`stays_here`] whether a key may be missing from the backup.
#![expect(
    clippy::semicolon_if_nothing_returned,
    clippy::new_without_default,
    reason = "a `proof` block that ends a unit block is an expression to clippy, and a look starts with an explicit, specified constructor"
)]
use vstd::prelude::*;

verus! {

/// What the settings say of the keys of one room, asked for this batch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    /// They go to the backup.
    Goes,
    /// They stay on this device.
    Stays,
    /// The settings could not be read, or nobody was there to read them.
    Unread,
}

/// What the store does next.
#[derive(Debug, PartialEq, Eq)]
pub enum Batch {
    /// It hands out these of the keys it read, by their places: at least one.
    Take(Vec<usize>),
    /// It reads again from the beginning, this many keys.
    More(usize),
    /// It hands out none.
    Nothing {
        /// A key may go although nothing changes: the settings of some key's
        /// room could not be read, or not every key was. If not, every key
        /// stays.
        again: bool,
    },
}

/// How many keys of `answers` go to the backup.
pub open spec fn spec_going(answers: Seq<Answer>) -> nat
    decreases answers.len(),
{
    if answers.len() == 0 {
        0
    } else {
        spec_going(answers.drop_last()) + if answers.last() is Goes {
            1nat
        } else {
            0
        }
    }
}

/// The places of the keys that go to the backup, in order.
pub open spec fn spec_places(answers: Seq<Answer>) -> Seq<int>
    decreases answers.len(),
{
    if answers.len() == 0 {
        Seq::empty()
    } else {
        let before = spec_places(answers.drop_last());
        if answers.last() is Goes {
            before.push(answers.len() - 1)
        } else {
            before
        }
    }
}

/// The smaller of two numbers.
pub open spec fn spec_least(a: int, b: int) -> int {
    if a <= b {
        a
    } else {
        b
    }
}

/// How many keys to read for a batch of `limit`, where the last look passed
/// over `kept` keys that stay.
///
/// - BK-5: it is never fewer than `limit`. `kept` is a guess, for the case that
///   the same keys stay: a wrong one costs another read and nothing else.
pub fn first_ask(limit: usize, kept: usize) -> (asks: usize)
    ensures
        asks == spec_least(limit + kept, usize::MAX as int),
        asks >= limit,
{
    limit.saturating_add(kept)
}

/// Picks the keys to hand out from the `answers` for the keys that the store
/// read, in its order, after it was asked for `asked` of them. `limit` is the
/// most that may be handed out.
///
/// - BK-1: a key is handed out only where the settings were read for it and
///   say that it goes.
/// - BK-2: those handed out are the first that go, in order, each once, and at
///   most `limit`. None that goes is passed over for a later one.
/// - BK-3: none is handed out only where none was wanted, or none of those read
///   goes and the store has no more. Where it may have more, it reads more than
///   before. And it says whether that settles it: only where every key was read
///   and every answer is that it stays.
/// - BK-9: the function has no precondition and never panics.
pub fn batch(answers: &[Answer], asked: usize, limit: usize) -> (next: Batch)
    ensures
// BK-1, BK-2.

        next matches Batch::Take(places) ==> {
            &&& places@.len() > 0
            &&& places@.len() == spec_least(spec_going(answers@) as int, limit as int)
            &&& forall|i: int|
                0 <= i < places@.len() ==> #[trigger] places@[i] == spec_places(answers@)[i]
            &&& forall|i: int|
                0 <= i < places@.len() ==> (#[trigger] places@[i]) < answers@.len()
                    && answers@[places@[i] as int] is Goes
            &&& forall|i: int, j: int|
                0 <= i < j < places@.len() ==> #[trigger] places@[i] < #[trigger] places@[j]
            &&& forall|k: int|
                0 <= k < answers@.len() && (#[trigger] answers@[k]) is Goes ==> {
                    ||| places@.contains(k as usize)
                    ||| places@.len() == limit && forall|i: int|
                        0 <= i < places@.len() ==> #[trigger] places@[i] < k
                }
        },
        // BK-3.
        next is Take <==> limit > 0 && exists|k: int|
            0 <= k < answers@.len() && (#[trigger] answers@[k]) is Goes,
        next == (Batch::Nothing { again: false }) <==> {
            &&& limit > 0
            &&& answers@.len() < asked
            &&& forall|k: int| 0 <= k < answers@.len() ==> (#[trigger] answers@[k]) is Stays
        },
        next is More <==> {
            &&& limit > 0
            &&& asked <= answers@.len()
            &&& asked < usize::MAX
            &&& forall|k: int| 0 <= k < answers@.len() ==> !((#[trigger] answers@[k]) is Goes)
        },
        next matches Batch::More(reads) ==> {
            &&& reads == spec_more(asked as int, limit as int)
            &&& reads > asked
            &&& reads == usize::MAX || reads >= 2 * asked
            &&& reads >= limit
        },
{
    let mut places: Vec<usize> = Vec::new();
    let mut unread = false;
    let mut i = 0;
    while i < answers.len() && places.len() < limit
        invariant
            0 <= i <= answers@.len(),
            places@.len() <= limit,
            places@.len() == spec_going(answers@.take(i as int)),
            places@.len() == spec_places(answers@.take(i as int)).len(),
            forall|j: int|
                0 <= j < places@.len() ==> #[trigger] places@[j] == spec_places(
                    answers@.take(i as int),
                )[j],
            forall|j: int|
                0 <= j < places@.len() ==> (#[trigger] places@[j]) < i
                    && answers@[places@[j] as int] is Goes,
            forall|j: int, k: int|
                0 <= j < k < places@.len() ==> #[trigger] places@[j] < #[trigger] places@[k],
            forall|k: int|
                0 <= k < i && (#[trigger] answers@[k]) is Goes ==> places@.contains(k as usize),
            unread <==> exists|k: int| 0 <= k < i && (#[trigger] answers@[k]) is Unread,
        decreases answers@.len() - i,
    {
        proof {
            let now = answers@.take(i + 1);
            assert(now.drop_last() =~= answers@.take(i as int));
            assert(now.last() == answers@[i as int]);
        }
        match answers[i] {
            Answer::Goes => {
                let ghost before = places@;
                places.push(i);
                proof {
                    assert(places@.last() == i);
                    assert forall|k: int|
                        0 <= k < i + 1 && (#[trigger] answers@[k]) is Goes implies places@.contains(
                        k as usize,
                    ) by {
                        if k < i {
                            let at = choose|at: int|
                                0 <= at < before.len() && before[at] == k as usize;
                            assert(places@[at] == k as usize);
                        }
                    }
                }
            },
            Answer::Stays => {},
            Answer::Unread => {
                unread = true;
                assert(answers@[i as int] is Unread);
            },
        }
        i += 1;
    }
    proof {
        lemma_places_of_a_beginning(answers@, i as int);
        assert(i == answers@.len() ==> answers@.take(i as int) =~= answers@);
    }
    if !places.is_empty() {
        assert(answers@[places@[0] as int] is Goes);
        return Batch::Take(places);
    }
    if limit == 0 {
        return Batch::Nothing { again: true };
    }
    if answers.len() < asked {
        proof {
            if !unread {
                assert forall|k: int| 0 <= k < answers@.len() implies (
                #[trigger] answers@[k]) is Stays by {
                    assert(!(answers@[k] is Goes) && !(answers@[k] is Unread));
                }
            }
        }
        return Batch::Nothing { again: unread };
    }
    if asked == usize::MAX {
        return Batch::Nothing { again: true };
    }
    Batch::More(more(asked, limit))
}

/// How many keys are read after `asked` were not enough.
pub open spec fn spec_more(asked: int, limit: int) -> int {
    spec_least(
        if 2 * asked <= limit {
            limit
        } else {
            2 * asked
        },
        usize::MAX as int,
    )
}

fn more(asked: usize, limit: usize) -> (reads: usize)
    ensures
        reads == spec_more(asked as int, limit as int),
{
    let twice = asked.saturating_mul(2);
    if twice <= limit {
        limit
    } else {
        twice
    }
}

/// What is picked from a beginning of the keys is the beginning of what is
/// picked from all of them.
proof fn lemma_places_of_a_beginning(answers: Seq<Answer>, n: int)
    requires
        0 <= n <= answers.len(),
    ensures
        spec_places(answers).len() == spec_going(answers),
        spec_going(answers.take(n)) <= spec_going(answers),
        forall|i: int|
            0 <= i < spec_places(answers.take(n)).len() ==> spec_places(answers)[i]
                == #[trigger] spec_places(answers.take(n))[i],
        spec_places(answers.take(n)).len() == spec_going(answers.take(n)),
        forall|i: int|
            0 <= i < spec_places(answers).len() ==> 0 <= #[trigger] spec_places(answers)[i]
                < answers.len(),
    decreases answers.len(),
{
    if n == answers.len() {
        assert(answers.take(n) =~= answers);
        if answers.len() > 0 {
            lemma_places_of_a_beginning(answers.drop_last(), n - 1);
        }
    } else {
        assert(answers.drop_last().take(n) =~= answers.take(n));
        lemma_places_of_a_beginning(answers.drop_last(), n);
    }
}

/// What is left to read, and one more for the look that finds the end.
pub open spec fn spec_left(all: Seq<Answer>, asked: int) -> nat {
    if 0 <= asked <= all.len() {
        (all.len() - asked + 1) as nat
    } else {
        0
    }
}

/// Everything a store that holds `all` keys for the backup hands out for one
/// batch, when it is first asked for `asked`.
pub open spec fn spec_run(all: Seq<Answer>, asked: int, limit: int) -> Seq<int>
    decreases spec_left(all, asked),
{
    let read = all.take(spec_least(asked, all.len() as int));
    if 0 < limit && 0 <= asked <= all.len() && asked < usize::MAX && spec_going(read) == 0 {
        spec_run(all, spec_more(asked, limit), limit)
    } else {
        spec_places(read).take(spec_least(spec_going(read) as int, limit))
    }
}

/// BK-4. However many keys stay, they never hold up one that goes: a batch is
/// empty only where no key at all goes. And what is handed out is the beginning
/// of what would have been if everything had been read at once.
pub proof fn lemma_bk4_what_stays_holds_nothing_up(all: Seq<Answer>, asked: usize, limit: usize)
    requires
        limit > 0,
        all.len() < usize::MAX,
    ensures
        ({
            let run = spec_run(all, asked as int, limit as int);
            &&& run.len() == 0 <==> forall|k: int|
                0 <= k < all.len() ==> !((#[trigger] all[k]) is Goes)
            &&& run.len() <= spec_places(all).len()
            &&& run == spec_places(all).take(run.len() as int)
            &&& forall|i: int|
                0 <= i < run.len() ==> 0 <= #[trigger] run[i] < all.len() && all[run[i]] is Goes
        }),
    decreases spec_left(all, asked as int),
{
    let n = spec_least(asked as int, all.len() as int);
    let read = all.take(n);
    let run = spec_run(all, asked as int, limit as int);
    lemma_places_of_a_beginning(all, n);
    lemma_going_is_some(all);
    lemma_going_is_some(read);
    if asked <= all.len() && spec_going(read) == 0 {
        let next = spec_more(asked as int, limit as int) as usize;
        assert(asked < next);
        lemma_bk4_what_stays_holds_nothing_up(all, next, limit);
        assert(run == spec_run(all, next as int, limit as int));
    } else {
        if spec_going(read) == 0 {
            assert(read =~= all);
        }
        assert forall|i: int| 0 <= i < run.len() implies #[trigger] run[i] == spec_places(
            all,
        )[i] by {
            assert(run[i] == spec_places(read)[i]);
        }
        assert(run =~= spec_places(all).take(run.len() as int));
        assert forall|i: int| 0 <= i < run.len() implies 0 <= #[trigger] run[i] < all.len()
            && all[run[i]] is Goes by {
            assert(run[i] == spec_places(all)[i]);
        }
    }
}

/// A key goes where the count says that one does, and every place picked is one
/// that goes.
proof fn lemma_going_is_some(answers: Seq<Answer>)
    ensures
        spec_going(answers) == 0 <==> forall|k: int|
            0 <= k < answers.len() ==> !((#[trigger] answers[k]) is Goes),
        spec_places(answers).len() == spec_going(answers),
        forall|i: int|
            0 <= i < spec_places(answers).len() ==> 0 <= #[trigger] spec_places(answers)[i]
                < answers.len() && answers[spec_places(answers)[i]] is Goes,
    decreases answers.len(),
{
    if answers.len() > 0 {
        lemma_going_is_some(answers.drop_last());
        assert(answers.last() == answers[answers.len() - 1]);
        if spec_going(answers.drop_last()) > 0 {
            let k = choose|k: int|
                0 <= k < answers.len() - 1 && (#[trigger] answers.drop_last()[k]) is Goes;
            assert(answers[k] is Goes);
        } else {
            assert forall|k: int| 0 <= k < answers.len() - 1 implies !((
            #[trigger] answers[k]) is Goes) by {
                assert(answers.drop_last()[k] == answers[k]);
            }
        }
    }
}

/// BK-1 to BK-4 in values: with room for two keys, one that stays and one whose
/// settings were not read before three that go; then a store whose first keys
/// all stay.
pub proof fn lemma_bk1_batches_in_values()
    ensures
        ({
            let (go, stay, unread) = (Answer::Goes, Answer::Stays, Answer::Unread);
            &&& spec_run(seq![stay, go, unread, go, go], 5, 2) == seq![1int, 3]
            &&& spec_run(seq![stay, unread, go], 1, 1) == seq![2int]
            &&& spec_run(seq![stay, unread], 1, 1) == Seq::<int>::empty()
        }),
{
    reveal_with_fuel(spec_going, 7);
    reveal_with_fuel(spec_places, 7);
    reveal_with_fuel(spec_run, 4);
    let (go, stay, unread) = (Answer::Goes, Answer::Stays, Answer::Unread);
    let first = seq![stay, go, unread, go, go];
    assert(first.take(5) =~= first);
    assert(first.drop_last() =~= seq![stay, go, unread, go]);
    assert(first.drop_last().drop_last() =~= seq![stay, go, unread]);
    assert(first.drop_last().drop_last().drop_last() =~= seq![stay, go]);
    assert(seq![stay, go].drop_last() =~= seq![stay]);
    assert(seq![stay].drop_last() =~= Seq::<Answer>::empty());
    assert(spec_run(first, 5, 2) =~= seq![1int, 3]);
    let second = seq![stay, unread, go];
    assert(second.take(1) =~= seq![stay]);
    assert(second.take(2) =~= seq![stay, unread]);
    assert(second.take(3) =~= second);
    assert(second.drop_last() =~= seq![stay, unread]);
    assert(seq![stay, unread].drop_last() =~= seq![stay]);
    assert(spec_run(second, 1, 1) =~= seq![2int]);
    let third = seq![stay, unread];
    assert(third.take(1) =~= seq![stay]);
    assert(third.take(2) =~= third);
    assert(spec_run(third, 1, 1) =~= Seq::<int>::empty());
}

/// Whether another look for keys can be saved: the last one found none that
/// goes, and nothing has changed since it began.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Quiet {
    changes: u64,
    found_none: Option<u64>,
}

/// A look for keys that has begun.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Look {
    at: u64,
}

/// What happens to a store, for BK-6.
pub enum Event {
    /// A key was saved, the state of the backup was reset, or what the settings
    /// say may have changed.
    Changed,
    /// A look ended that read everything and found that every key stays. It
    /// began after this many of the events.
    FoundNone(nat),
}

/// How many of the events are changes.
pub open spec fn spec_changes(events: Seq<Event>) -> nat
    decreases events.len(),
{
    if events.len() == 0 {
        0
    } else {
        spec_changes(events.drop_last()) + if events.last() is Changed {
            1nat
        } else {
            0
        }
    }
}

/// BK-6, from the events alone: some look found nothing, and no change came
/// after it began.
pub open spec fn spec_nothing_new(events: Seq<Event>) -> bool {
    exists|k: int| #[trigger] spec_still_holds(events, k)
}

/// What the look that ended as the `k`th event found still holds.
pub open spec fn spec_still_holds(events: Seq<Event>, k: int) -> bool {
    0 <= k < events.len() && (events[k] matches Event::FoundNone(began) && began <= k && forall|
        i: int,
    |
        began <= i < events.len() ==> !((#[trigger] events[i]) is Changed))
}

/// Every look began before it ended.
pub open spec fn spec_in_order(events: Seq<Event>) -> bool {
    forall|k: int|
        0 <= k < events.len() ==> ((#[trigger] events[k]) matches Event::FoundNone(began) ==> began
            <= k)
}

impl Quiet {
    /// How many changes it counted.
    pub closed spec fn spec_changes(self) -> nat {
        self.changes as nat
    }

    /// At which count a look found nothing.
    pub closed spec fn spec_found_none(self) -> Option<nat> {
        match self.found_none {
            Some(at) => Some(at as nat),
            None => None,
        }
    }

    /// Whether a look can be saved.
    pub open spec fn spec_quiet(self) -> bool {
        self.spec_found_none() == Some(self.spec_changes()) && self.spec_changes() < u64::MAX
    }

    /// The state after `events`.
    pub open spec fn spec_follows(self, events: Seq<Event>) -> bool {
        &&& self.spec_changes() == spec_least(spec_changes(events) as int, u64::MAX as int)
        &&& self.spec_changes() < u64::MAX ==> (self.spec_quiet() <==> spec_nothing_new(events))
    }

    /// Nothing was looked at yet.
    pub fn new() -> (new: Self)
        ensures
            !new.spec_quiet(),
            new.spec_found_none() is None,
            new.spec_follows(Seq::empty()),
    {
        Self { changes: 0, found_none: None }
    }

    /// Counts a change. It has to be called after the change is there to be
    /// read.
    pub fn changed(&mut self)
        ensures
            final(self).spec_changes() == spec_least(
                old(self).spec_changes() as int + 1,
                u64::MAX as int,
            ),
            final(self).spec_found_none() == old(self).spec_found_none(),
    {
        self.changes = self.changes.saturating_add(1);
    }

    /// Begins a look, before anything is read.
    pub fn begin(&self) -> (look: Look)
        ensures
            look.spec_at() == self.spec_changes(),
    {
        Look { at: self.changes }
    }

    /// A look ended with `next`. It is remembered only where it settled that
    /// every key stays.
    pub fn ended(&mut self, look: Look, next: &Batch)
        ensures
            final(self).spec_changes() == old(self).spec_changes(),
            final(self).spec_found_none() == if look.spec_at() == old(self).spec_changes() && *next
                == (Batch::Nothing { again: false }) {
                Some(look.spec_at())
            } else {
                old(self).spec_found_none()
            },
    {
        if look.at == self.changes && matches!(next, Batch::Nothing { again: false }) {
            self.found_none = Some(look.at);
        }
    }

    /// Whether a look can be saved.
    ///
    /// - BK-6: only where one found nothing and nothing changed since it began.
    ///   A change during the look counts.
    pub fn quiet(&self) -> (quiet: bool)
        ensures
            quiet == self.spec_quiet(),
    {
        self.changes < u64::MAX && matches!(self.found_none, Some(at) if at == self.changes)
    }
}

impl Look {
    /// The count it began at.
    pub closed spec fn spec_at(self) -> nat {
        self.at as nat
    }
}

/// What room info says of where a room's keys go from this device. `earlier` is
/// that this device knows of keys of the room in the backup. Where it is false,
/// there may be some all the same: from another client, or from before the
/// backup was set up anew.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Told {
    /// The room is not encrypted: there are no keys.
    Unencrypted,
    /// Something could not be read.
    Unknown,
    /// This device uploads no room keys at all.
    NoBackup {
        /// Some are there.
        earlier: bool,
    },
    /// They go to the backup.
    Goes,
    /// They stay on this device.
    Stays {
        /// Some are there.
        earlier: bool,
    },
    /// They stay on this device until the settings can be read.
    Waits {
        /// Some are there.
        earlier: bool,
    },
}

/// What room info says of a room's keys, where `backing_up` is whether this
/// device uploads room keys at all, `answer` what the settings say of the room,
/// and `earlier` whether this device knows of keys of the room in the backup.
///
/// - BK-7: it says that keys stay only where the settings say so and there is a
///   backup to stay out of, and wherever none goes it says too whether some are
///   known to be there.
pub fn told(
    encrypted: Option<bool>,
    backing_up: Option<bool>,
    answer: Answer,
    earlier: bool,
) -> (says: Told)
    ensures
        says is Unencrypted <==> encrypted == Some(false),
        says is Unknown <==> encrypted is None || (encrypted == Some(true) && backing_up is None),
        says is NoBackup <==> encrypted == Some(true) && backing_up == Some(false),
        says is Goes <==> encrypted == Some(true) && backing_up == Some(true) && answer is Goes,
        says is Stays <==> encrypted == Some(true) && backing_up == Some(true) && answer is Stays,
        says is Waits <==> encrypted == Some(true) && backing_up == Some(true) && answer is Unread,
        says matches Told::NoBackup { earlier: known } ==> known == earlier,
        says matches Told::Stays { earlier: known } ==> known == earlier,
        says matches Told::Waits { earlier: known } ==> known == earlier,
{
    match (encrypted, backing_up) {
        (Some(false), _) => Told::Unencrypted,
        (None, _) | (Some(true), None) => Told::Unknown,
        (Some(true), Some(false)) => Told::NoBackup { earlier },
        (Some(true), Some(true)) => match answer {
            Answer::Goes => Told::Goes,
            Answer::Stays => Told::Stays { earlier },
            Answer::Unread => Told::Waits { earlier },
        },
    }
}

/// Whether the recovery key brings back what is in the key backup, once this
/// device is gone: None where that isn't known. `recovery` is whether recovery
/// is set up and `backing_up` whether this device backs its room keys up, each
/// None where it could not be read.
///
/// - BK-8: yes only where both are on, and no as soon as one of them is known to
///   be off, whatever is known of the other.
pub fn brings_back(recovery: Option<bool>, backing_up: Option<bool>) -> (brings: Option<bool>)
    ensures
        brings == Some(true) <==> recovery == Some(true) && backing_up == Some(true),
        brings == Some(false) <==> recovery == Some(false) || backing_up == Some(false),
{
    match (recovery, backing_up) {
        (Some(false), _) | (_, Some(false)) => Some(false),
        (Some(true), Some(true)) => Some(true),
        _ => None,
    }
}

/// Whether this device may hold a room key that is missing from the backup it
/// makes, so that nothing brings it back once the device is gone. `some_here` is
/// whether it holds a key that is not in the backup.
///
/// - BK-10: no only where it was read that every key is in the backup, or that
///   this device makes none. What could not be read counts as yes. A key that
///   stays by the user's wish counts like one that has not gone yet.
pub fn stays_here(backing_up: Option<bool>, some_here: Option<bool>) -> (stays: bool)
    ensures
        !stays <==> backing_up == Some(false) || some_here == Some(false),
        backing_up is None && some_here is None ==> stays,
{
    !matches!((backing_up, some_here), (Some(false), _) | (_, Some(false)))
}

/// BK-6. What [`Quiet`] says after any events is what the events say: a look is
/// saved exactly where one found nothing and no change came after it began.
pub proof fn lemma_bk6_a_change_is_never_missed(
    before: Quiet,
    changed: Quiet,
    found: Quiet,
    look: Look,
    events: Seq<Event>,
    began: nat,
)
    requires
        before.spec_follows(events),
        spec_in_order(events),
        began <= events.len(),
        changed.spec_changes() == spec_least(before.spec_changes() as int + 1, u64::MAX as int),
        changed.spec_found_none() == before.spec_found_none(),
        before.spec_found_none() matches Some(at) ==> at <= before.spec_changes(),
        look.spec_at() == spec_least(
            spec_changes(events.take(began as int)) as int,
            u64::MAX as int,
        ),
        found.spec_changes() == before.spec_changes(),
        found.spec_found_none() == if look.spec_at() == before.spec_changes() {
            Some(look.spec_at())
        } else {
            before.spec_found_none()
        },
    ensures
        changed.spec_follows(events.push(Event::Changed)),
        found.spec_follows(events.push(Event::FoundNone(began))),
        found.spec_found_none() matches Some(at) ==> at <= found.spec_changes(),
        changed.spec_found_none() matches Some(at) ==> at <= changed.spec_changes(),
{
    let after = events.push(Event::Changed);
    assert(after.drop_last() =~= events);
    assert(after.last() is Changed);
    assert(!spec_nothing_new(after)) by {
        if spec_nothing_new(after) {
            let k = choose|k: int| #[trigger] spec_still_holds(after, k);
            assert(after[events.len() as int] is Changed);
        }
    }
    let ended = events.push(Event::FoundNone(began));
    assert(ended.drop_last() =~= events);
    lemma_changes_after(events, began as int);
    let end = events.len() as int;
    if spec_changes(events.take(began as int)) == spec_changes(events) {
        assert forall|i: int| began <= i < ended.len() implies !((
        #[trigger] ended[i]) is Changed) by {
            if i < end {
                assert(ended[i] == events[i]);
            }
        }
        assert(spec_still_holds(ended, end));
    } else {
        assert(!spec_still_holds(ended, end)) by {
            let i = choose|i: int| began <= i < events.len() && (#[trigger] events[i]) is Changed;
            assert(ended[i] is Changed);
        }
    }
    assert forall|k: int| 0 <= k < end implies (#[trigger] spec_still_holds(ended, k)
        <==> spec_still_holds(events, k)) by {
        assert(ended[k] == events[k]);
        if spec_still_holds(events, k) {
            assert forall|i: int| events[k]->FoundNone_0 <= i < ended.len() implies !((
            #[trigger] ended[i]) is Changed) by {
                if i < end {
                    assert(ended[i] == events[i]);
                }
            }
        }
        if spec_still_holds(ended, k) {
            assert forall|i: int| events[k]->FoundNone_0 <= i < events.len() implies !((
            #[trigger] events[i]) is Changed) by {
                assert(ended[i] == events[i]);
            }
        }
    }
    if spec_nothing_new(events) {
        let k = choose|k: int| #[trigger] spec_still_holds(events, k);
        assert(spec_still_holds(ended, k));
    }
    if spec_nothing_new(ended) {
        let k = choose|k: int| #[trigger] spec_still_holds(ended, k);
        if k < end {
            assert(spec_still_holds(events, k));
        }
    }
}

/// There are as many changes in a beginning as in the whole exactly where none
/// comes after it.
proof fn lemma_changes_after(events: Seq<Event>, n: int)
    requires
        0 <= n <= events.len(),
    ensures
        spec_changes(events.take(n)) <= spec_changes(events),
        spec_changes(events.take(n)) == spec_changes(events) <==> forall|i: int|
            n <= i < events.len() ==> !((#[trigger] events[i]) is Changed),
    decreases events.len() - n,
{
    if n < events.len() {
        let next = events.take(n + 1);
        assert(next.drop_last() =~= events.take(n));
        assert(next.last() == events[n]);
        lemma_changes_after(events, n + 1);
    } else {
        assert(events.take(n) =~= events);
    }
}

} // verus!
