// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Which requests change a room's addresses (D1265).
//!
//! Component 210 of [verification.md](../../../docs/verification.md),
//! properties AD-1 to AD-11. A room's addresses are in two places that have to
//! agree: the directory of the account's homeserver, and the room's event
//! `m.room.canonical_alias`. The shell says what each of them holds now and
//! what the user wants of the addresses they changed, asks [`step`], and does
//! what it says in this order: make the new ones, write the event, free the old
//! ones. Asked again after any part of that, [`step`] says what is left.
use vstd::prelude::*;

verus! {

/// What the user wants of one address.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stands {
    /// The room's main address, of which there is one at most.
    Main,
    /// Listed in the room's event among the others.
    Listed,
    /// In no list. On the account's homeserver it still leads to the room.
    Unlisted,
    /// In no list, and it leads nowhere where the account can see to that.
    Gone,
}

/// What one place says of an address that the room has now. An address can
/// have several entries, one for each place it was found in: what any of them
/// says of it holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Held {
    /// The address, by the shell's number for it.
    pub address: u64,
    /// The directory of the account's homeserver leads it to this room.
    pub here: bool,
    /// The room's event names it as the main one (`alias`). If several are said
    /// to be, the first is.
    pub main: bool,
    /// The room's event names it among the others (`alt_aliases`). Their order
    /// is that of the entries.
    pub listed: bool,
}

/// What the user wants of an address that they changed. What they say last of
/// an address counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wanted {
    /// The address, by the same number as in [`Held`].
    pub address: u64,
    /// It is an address of the account's homeserver.
    pub own: bool,
    /// What it is to be.
    pub stands: Stands,
}

/// What the room's event is to say.
#[derive(Debug, PartialEq, Eq)]
pub struct Event {
    /// `alias`.
    pub main: Option<u64>,
    /// `alt_aliases`.
    pub others: Vec<u64>,
}

/// What is to be done, in this order.
#[derive(Debug, PartialEq, Eq)]
pub struct Plan {
    /// The addresses to enter into the homeserver's directory.
    pub create: Vec<u64>,
    /// What to write into the room's event; `None` where it stays as it is.
    pub event: Option<Event>,
    /// The addresses to take out of the homeserver's directory.
    pub free: Vec<u64>,
}

/// What comes next.
#[derive(Debug, PartialEq, Eq)]
pub enum Step {
    /// Nothing yet: the user has to agree that these addresses are freed.
    Ask(Vec<u64>),
    /// This.
    Do(Plan),
}

/// [`Event`] in the specification.
pub ghost struct Shown {
    /// [`Event::main`].
    pub main: Option<u64>,
    /// [`Event::others`].
    pub others: Seq<u64>,
}

/// [`Plan`] in the specification.
pub ghost struct Planned {
    /// [`Plan::create`].
    pub create: Seq<u64>,
    /// [`Plan::event`].
    pub event: Option<Shown>,
    /// [`Plan::free`].
    pub free: Seq<u64>,
}

impl View for Event {
    type V = Shown;

    open spec fn view(&self) -> Shown {
        Shown { main: self.main, others: self.others@ }
    }
}

impl View for Plan {
    type V = Planned;

    open spec fn view(&self) -> Planned {
        Planned {
            create: self.create@,
            event: match self.event {
                Some(event) => Some(event@),
                None => None,
            },
            free: self.free@,
        }
    }
}

/// What a list of addresses is with one more, which it has once.
pub open spec fn spec_add(list: Seq<u64>, address: u64) -> Seq<u64> {
    if list.contains(address) {
        list
    } else {
        list.push(address)
    }
}

/// Whether the homeserver's directory leads an address to the room now.
pub open spec fn spec_here(held: Seq<Held>, address: u64) -> bool {
    exists|k: int| 0 <= k < held.len() && (#[trigger] held[k]).address == address && held[k].here
}

/// The main address in the room's event now: the first that is said to be it.
pub open spec fn spec_main_now(held: Seq<Held>) -> Option<u64>
    decreases held.len(),
{
    if held.len() == 0 {
        None
    } else if spec_main_now(held.drop_last()) is Some {
        spec_main_now(held.drop_last())
    } else if held.last().main {
        Some(held.last().address)
    } else {
        None
    }
}

/// The other addresses in the room's event now, each once.
pub open spec fn spec_listed_now(held: Seq<Held>) -> Seq<u64>
    decreases held.len(),
{
    if held.len() == 0 {
        Seq::empty()
    } else if held.last().listed {
        spec_add(spec_listed_now(held.drop_last()), held.last().address)
    } else {
        spec_listed_now(held.drop_last())
    }
}

/// What the room's event says now.
pub open spec fn spec_now(held: Seq<Held>) -> Shown {
    Shown { main: spec_main_now(held), others: spec_listed_now(held) }
}

/// What the user said last of an address; `None` where they did not touch it.
pub open spec fn spec_word(wanted: Seq<Wanted>, address: u64) -> Option<Wanted>
    decreases wanted.len(),
{
    if wanted.len() == 0 {
        None
    } else if wanted.last().address == address {
        Some(wanted.last())
    } else {
        spec_word(wanted.drop_last(), address)
    }
}

/// AD-2. The main address that the user wants, of the first `n` entries: the
/// last one that is still to be it by the last word on it.
pub open spec fn spec_new_main(wanted: Seq<Wanted>, n: nat) -> Option<u64>
    decreases n,
{
    if n == 0 {
        None
    } else {
        let address = wanted[n - 1].address;
        if spec_word(wanted, address) matches Some(word) && word.stands is Main {
            Some(address)
        } else {
            spec_new_main(wanted, (n - 1) as nat)
        }
    }
}

/// AD-2. What an address is to be by all that the user wants: one that was to
/// be the main one, and then another was, is listed.
pub open spec fn spec_stands(wanted: Seq<Wanted>, address: u64) -> Option<Stands> {
    match spec_word(wanted, address) {
        Some(word) => if word.stands is Main && spec_new_main(wanted, wanted.len()) != Some(
            address,
        ) {
            Some(Stands::Listed)
        } else {
            Some(word.stands)
        },
        None => None,
    }
}

/// AD-3. Whether an address is to be in no list.
pub open spec fn spec_leaves(wanted: Seq<Wanted>, address: u64) -> bool {
    spec_stands(wanted, address) matches Some(stands) && (stands is Unlisted || stands is Gone)
}

/// AD-2. The main address afterwards.
pub open spec fn spec_main_then(main: Option<u64>, wanted: Seq<Wanted>) -> Option<u64> {
    match (spec_new_main(wanted, wanted.len()), main) {
        (Some(new), _) => Some(new),
        (None, Some(old)) => if spec_word(wanted, old) is None {
            Some(old)
        } else {
            None
        },
        (None, None) => None,
    }
}

/// What an entry of the user's can lead to.
pub ghost enum Part {
    /// The address is entered into the directory (AD-1).
    Create,
    /// The address is in the event's list (AD-3).
    List,
    /// The address is taken out of the directory (AD-5).
    Free,
}

/// AD-1, AD-3 and AD-5. Whether an address is one of a part's.
pub open spec fn spec_goes(held: Seq<Held>, wanted: Seq<Wanted>, part: Part, address: u64) -> bool {
    spec_word(wanted, address) matches Some(word) && match part {
        Part::Create => word.own && !(word.stands is Gone) && !spec_here(held, address),
        Part::List => spec_stands(wanted, address) == Some(Stands::Listed),
        Part::Free => word.own && word.stands is Gone && spec_here(held, address),
    }
}

/// The addresses of a part in the order in which the user first named them,
/// each once, after those that are in the list already. Of the first `n`
/// entries.
pub open spec fn spec_gather(
    held: Seq<Held>,
    wanted: Seq<Wanted>,
    part: Part,
    start: Seq<u64>,
    n: nat,
) -> Seq<u64>
    decreases n,
{
    if n == 0 {
        start
    } else {
        let before = spec_gather(held, wanted, part, start, (n - 1) as nat);
        if spec_goes(held, wanted, part, wanted[n - 1].address) {
            spec_add(before, wanted[n - 1].address)
        } else {
            before
        }
    }
}

/// AD-3. What stays of the list, in its order.
pub open spec fn spec_stay(listed: Seq<u64>, wanted: Seq<Wanted>) -> Seq<u64>
    decreases listed.len(),
{
    if listed.len() == 0 {
        Seq::empty()
    } else if spec_leaves(wanted, listed.last()) {
        spec_stay(listed.drop_last(), wanted)
    } else {
        spec_stay(listed.drop_last(), wanted).push(listed.last())
    }
}

/// AD-3. What stays of the list, and after it the main address that is it no
/// longer, unless it leaves too.
pub open spec fn spec_stay_with_main(now: Shown, wanted: Seq<Wanted>) -> Seq<u64> {
    let stay = spec_stay(now.others, wanted);
    match now.main {
        Some(old) => if spec_main_then(now.main, wanted) != Some(old) && !spec_leaves(wanted, old) {
            spec_add(stay, old)
        } else {
            stay
        },
        None => stay,
    }
}

/// AD-2 and AD-3. What the room's event says afterwards.
pub open spec fn spec_then(held: Seq<Held>, wanted: Seq<Wanted>) -> Shown {
    let now = spec_now(held);
    Shown {
        main: spec_main_then(now.main, wanted),
        others: spec_gather(
            held,
            wanted,
            Part::List,
            spec_stay_with_main(now, wanted),
            wanted.len(),
        ),
    }
}

/// AD-1 to AD-5. What is to be done.
pub open spec fn spec_plan(held: Seq<Held>, wanted: Seq<Wanted>) -> Planned {
    Planned {
        create: spec_gather(held, wanted, Part::Create, Seq::empty(), wanted.len()),
        event: if spec_then(held, wanted) == spec_now(held) {
            None
        } else {
            Some(spec_then(held, wanted))
        },
        free: spec_gather(held, wanted, Part::Free, Seq::empty(), wanted.len()),
    }
}

/// AD-6. Whether the user agreed to all that would be freed.
pub open spec fn spec_agreed(free: Seq<u64>, agreed: Seq<u64>) -> bool {
    forall|i: int| 0 <= i < free.len() ==> agreed.contains(#[trigger] free[i])
}

/// Whether entry `i` is the user's last word on its address.
pub open spec fn spec_last_word(wanted: Seq<Wanted>, i: int) -> bool {
    &&& 0 <= i < wanted.len()
    &&& forall|j: int| i < j < wanted.len() ==> (#[trigger] wanted[j]).address != wanted[i].address
}

/// Whether the user did not touch an address.
pub open spec fn spec_untouched(wanted: Seq<Wanted>, address: u64) -> bool {
    forall|i: int| 0 <= i < wanted.len() ==> (#[trigger] wanted[i]).address != address
}

/// Says what comes next on the way from what the room has, `held`, to what the
/// user wants of some addresses, `wanted`. `agreed` are the addresses that the
/// user agreed to free.
///
/// - AD-1: made are exactly the addresses of the account's homeserver that are
///   to be anything but gone and don't lead to the room yet.
/// - AD-2: the main address is the last one that is to be it, or else the one
///   there is, unless the user wants something else of that.
/// - AD-3: the list stays in its order, without what is to be in no list; after
///   it come the old main address, if another took over or it is only to be
///   listed, and what is newly listed.
/// - AD-4: the event is written exactly where it would say something else.
/// - AD-5: freed are exactly the addresses of the account's homeserver that are
///   to be gone and lead to the room.
/// - AD-6: the user is asked exactly where one would be freed that they did not
///   agree to, and is told all of them. Nothing else is done then.
/// - AD-11: the function has no precondition and never panics.
///
/// AD-7 to AD-9 are lemmas on the same plan.
pub fn step(held: &[Held], wanted: &[Wanted], agreed: &[u64]) -> (step: Step)
    ensures
        match step {
            Step::Ask(free) => {
                &&& free@ == spec_plan(held@, wanted@).free
                &&& !spec_agreed(free@, agreed@)
            },
            Step::Do(plan) => {
                &&& plan@ == spec_plan(held@, wanted@)
                &&& spec_agreed(plan.free@, agreed@)
            },
        },
        // AD-6 in literal terms.
        step is Ask <==> exists|i: int, k: int|
            {
                &&& #[trigger] spec_last_word(wanted@, i)
                &&& wanted@[i].stands is Gone
                &&& wanted@[i].own
                &&& 0 <= k < held@.len()
                &&& (#[trigger] held@[k]).here
                &&& held@[k].address == wanted@[i].address
                &&& !agreed@.contains(wanted@[i].address)
            },
{
    proof {
        lemma_ad6_when_the_user_is_asked(held@, wanted@, agreed@);
    }
    let new_main = new_main(wanted);
    let free = gather(held, wanted, new_main, Goes::Free, Vec::new());
    if !all_agreed(free.as_slice(), agreed) {
        return Step::Ask(free);
    }
    let create = gather(held, wanted, new_main, Goes::Create, Vec::new());
    let main_now = main_now(held);
    let listed_now = listed_now(held);
    let main = main_then(main_now, wanted, new_main);
    let stay = stay_with_main(main_now, listed_now.as_slice(), wanted, new_main, main);
    let others = gather(held, wanted, new_main, Goes::List, stay);
    let event = if main == main_now && same(others.as_slice(), listed_now.as_slice()) {
        None
    } else {
        Some(Event { main, others })
    };
    Step::Do(Plan { create, event, free })
}

/// Says what an address is to be that the user adds, beside what they want of
/// others.
///
/// - AD-10: the main one exactly where the room would have none, and listed
///   otherwise.
/// - AD-11: the function has no precondition and never panics.
pub fn stands_when_added(held: &[Held], wanted: &[Wanted]) -> (stands: Stands)
    ensures
        stands == if spec_main_then(spec_main_now(held@), wanted@) is None {
            Stands::Main
        } else {
            Stands::Listed
        },
        // AD-10 in literal terms.
        stands is Main || stands is Listed,
        (exists|i: int| #[trigger] spec_last_word(wanted@, i) && wanted@[i].stands is Main)
            ==> stands is Listed,
        wanted@.len() == 0 ==> (stands is Listed <==> exists|k: int|
            0 <= k < held@.len() && (#[trigger] held@[k]).main),
{
    proof {
        lemma_ad10_without_a_main_one(held@, wanted@);
    }
    if main_then(main_now(held), wanted, new_main(wanted)).is_none() {
        Stands::Main
    } else {
        Stands::Listed
    }
}

/// [`Part`] outside the specification.
#[derive(Clone, Copy)]
enum Goes {
    /// [`Part::Create`].
    Create,
    /// [`Part::List`].
    List,
    /// [`Part::Free`].
    Free,
}

/// The part that is meant.
spec fn spec_part(goes: Goes) -> Part {
    match goes {
        Goes::Create => Part::Create,
        Goes::List => Part::List,
        Goes::Free => Part::Free,
    }
}

/// Whether a list has an address.
fn holds(list: &[u64], address: u64) -> (holds: bool)
    ensures
        holds == list@.contains(address),
{
    let mut next: usize = 0;
    while next < list.len()
        invariant
            next <= list@.len(),
            forall|k: int| 0 <= k < next ==> (#[trigger] list@[k]) != address,
        decreases list@.len() - next,
    {
        if list[next] == address {
            return true;
        }
        next += 1;
    }
    false
}

/// Whether two lists are the same, place by place.
fn same(one: &[u64], other: &[u64]) -> (same: bool)
    ensures
        same == (one@ == other@),
{
    if one.len() != other.len() {
        return false;
    }
    let mut next: usize = 0;
    while next < one.len()
        invariant
            next <= one@.len() == other@.len(),
            forall|k: int| 0 <= k < next ==> (#[trigger] one@[k]) == other@[k],
        decreases one@.len() - next,
    {
        if one[next] != other[next] {
            return false;
        }
        next += 1;
    }
    assert(one@ =~= other@);
    true
}

/// AD-6. Whether the user agreed to all that would be freed.
fn all_agreed(free: &[u64], agreed: &[u64]) -> (all: bool)
    ensures
        all == spec_agreed(free@, agreed@),
{
    let mut next: usize = 0;
    while next < free.len()
        invariant
            next <= free@.len(),
            forall|k: int| 0 <= k < next ==> agreed@.contains(#[trigger] free@[k]),
        decreases free@.len() - next,
    {
        if !holds(agreed, free[next]) {
            return false;
        }
        next += 1;
    }
    true
}

/// One more address in a list, which has it once.
fn add(list: Vec<u64>, address: u64) -> (more: Vec<u64>)
    ensures
        more@ == spec_add(list@, address),
{
    let mut more = list;
    if !holds(more.as_slice(), address) {
        more.push(address);
    }
    more
}

/// Whether the homeserver's directory leads an address to the room now.
fn is_here(held: &[Held], address: u64) -> (here: bool)
    ensures
        here == spec_here(held@, address),
{
    let mut next: usize = 0;
    while next < held.len()
        invariant
            next <= held@.len(),
            forall|k: int|
                0 <= k < next ==> !((#[trigger] held@[k]).address == address && held@[k].here),
        decreases held@.len() - next,
    {
        if held[next].address == address && held[next].here {
            return true;
        }
        next += 1;
    }
    false
}

/// The main address in the room's event now.
fn main_now(held: &[Held]) -> (main: Option<u64>)
    ensures
        main == spec_main_now(held@),
{
    let mut main: Option<u64> = None;
    let mut next: usize = 0;
    while next < held.len()
        invariant
            next <= held@.len(),
            main == spec_main_now(held@.take(next as int)),
        decreases held@.len() - next,
    {
        proof {
            assert(held@.take(next + 1).drop_last() =~= held@.take(next as int));
        }
        if main.is_none() && held[next].main {
            main = Some(held[next].address);
        }
        next += 1;
    }
    assert(held@.take(next as int) =~= held@);
    main
}

/// The other addresses in the room's event now.
fn listed_now(held: &[Held]) -> (listed: Vec<u64>)
    ensures
        listed@ == spec_listed_now(held@),
{
    let mut listed: Vec<u64> = Vec::new();
    let mut next: usize = 0;
    while next < held.len()
        invariant
            next <= held@.len(),
            listed@ == spec_listed_now(held@.take(next as int)),
        decreases held@.len() - next,
    {
        proof {
            assert(held@.take(next + 1).drop_last() =~= held@.take(next as int));
        }
        if held[next].listed {
            listed = add(listed, held[next].address);
        }
        next += 1;
    }
    assert(held@.take(next as int) =~= held@);
    listed
}

/// What the user said last of an address.
fn word(wanted: &[Wanted], address: u64) -> (word: Option<Wanted>)
    ensures
        word == spec_word(wanted@, address),
{
    let mut word: Option<Wanted> = None;
    let mut next: usize = 0;
    while next < wanted.len()
        invariant
            next <= wanted@.len(),
            word == spec_word(wanted@.take(next as int), address),
        decreases wanted@.len() - next,
    {
        proof {
            assert(wanted@.take(next + 1).drop_last() =~= wanted@.take(next as int));
        }
        if wanted[next].address == address {
            word = Some(wanted[next]);
        }
        next += 1;
    }
    assert(wanted@.take(next as int) =~= wanted@);
    word
}

/// AD-2. The main address that the user wants.
fn new_main(wanted: &[Wanted]) -> (main: Option<u64>)
    ensures
        main == spec_new_main(wanted@, wanted@.len()),
{
    let mut main: Option<u64> = None;
    let mut next: usize = 0;
    while next < wanted.len()
        invariant
            next <= wanted@.len(),
            main == spec_new_main(wanted@, next as nat),
        decreases wanted@.len() - next,
    {
        let address = wanted[next].address;
        if matches!(word(wanted, address), Some(Wanted { stands: Stands::Main, .. })) {
            main = Some(address);
        }
        next += 1;
    }
    main
}

/// AD-2. What an address is to be, with `new_main` at hand.
fn stands(wanted: &[Wanted], new_main: Option<u64>, address: u64) -> (stands: Option<Stands>)
    requires
        new_main == spec_new_main(wanted@, wanted@.len()),
    ensures
        stands == spec_stands(wanted@, address),
{
    match word(wanted, address) {
        Some(last) => if matches!(last.stands, Stands::Main) && new_main != Some(address) {
            Some(Stands::Listed)
        } else {
            Some(last.stands)
        },
        None => None,
    }
}

/// AD-3. Whether an address is to be in no list.
fn leaves(wanted: &[Wanted], new_main: Option<u64>, address: u64) -> (leaves: bool)
    requires
        new_main == spec_new_main(wanted@, wanted@.len()),
    ensures
        leaves == spec_leaves(wanted@, address),
{
    matches!(stands(wanted, new_main, address), Some(Stands::Unlisted | Stands::Gone))
}

/// AD-2. The main address afterwards.
fn main_then(main: Option<u64>, wanted: &[Wanted], new_main: Option<u64>) -> (then: Option<u64>)
    requires
        new_main == spec_new_main(wanted@, wanted@.len()),
    ensures
        then == spec_main_then(main, wanted@),
{
    match (new_main, main) {
        (Some(new), _) => Some(new),
        (None, Some(old)) => if word(wanted, old).is_none() {
            Some(old)
        } else {
            None
        },
        (None, None) => None,
    }
}

/// AD-1, AD-3 and AD-5. Whether an address is one of a part's.
fn goes_there(
    held: &[Held],
    wanted: &[Wanted],
    new_main: Option<u64>,
    goes: Goes,
    address: u64,
) -> (there: bool)
    requires
        new_main == spec_new_main(wanted@, wanted@.len()),
    ensures
        there == spec_goes(held@, wanted@, spec_part(goes), address),
{
    match word(wanted, address) {
        Some(last) => match goes {
            Goes::Create => last.own && !matches!(last.stands, Stands::Gone) && !is_here(
                held,
                address,
            ),
            Goes::List => matches!(stands(wanted, new_main, address), Some(Stands::Listed)),
            Goes::Free => last.own && matches!(last.stands, Stands::Gone) && is_here(held, address),
        },
        None => false,
    }
}

/// The addresses of a part, after those that are in the list already.
fn gather(
    held: &[Held],
    wanted: &[Wanted],
    new_main: Option<u64>,
    goes: Goes,
    start: Vec<u64>,
) -> (list: Vec<u64>)
    requires
        new_main == spec_new_main(wanted@, wanted@.len()),
    ensures
        list@ == spec_gather(held@, wanted@, spec_part(goes), start@, wanted@.len()),
{
    let ghost first = start@;
    let mut list = start;
    let mut next: usize = 0;
    while next < wanted.len()
        invariant
            next <= wanted@.len(),
            new_main == spec_new_main(wanted@, wanted@.len()),
            list@ == spec_gather(held@, wanted@, spec_part(goes), first, next as nat),
        decreases wanted@.len() - next,
    {
        let address = wanted[next].address;
        if goes_there(held, wanted, new_main, goes, address) {
            list = add(list, address);
        }
        next += 1;
    }
    list
}

/// AD-3. What stays of the list, and after it the main address that is it no
/// longer, unless it leaves too. `main` is the main address afterwards.
fn stay_with_main(
    main_now: Option<u64>,
    listed: &[u64],
    wanted: &[Wanted],
    new_main: Option<u64>,
    main: Option<u64>,
) -> (stay: Vec<u64>)
    requires
        new_main == spec_new_main(wanted@, wanted@.len()),
        main == spec_main_then(main_now, wanted@),
    ensures
        stay@ == spec_stay_with_main(Shown { main: main_now, others: listed@ }, wanted@),
{
    let mut stay: Vec<u64> = Vec::new();
    let mut next: usize = 0;
    while next < listed.len()
        invariant
            next <= listed@.len(),
            new_main == spec_new_main(wanted@, wanted@.len()),
            stay@ == spec_stay(listed@.take(next as int), wanted@),
        decreases listed@.len() - next,
    {
        proof {
            assert(listed@.take(next + 1).drop_last() =~= listed@.take(next as int));
        }
        if !leaves(wanted, new_main, listed[next]) {
            stay.push(listed[next]);
        }
        next += 1;
    }
    assert(listed@.take(next as int) =~= listed@);
    match main_now {
        Some(old) if main != Some(old) && !leaves(wanted, new_main, old) => add(stay, old),
        _ => stay,
    }
}

// What the recursive functions come to, place by place. For the proofs below
// and for those of the bodies.
/// The user's last word on an address is the entry after which none is on it.
pub proof fn lemma_word(wanted: Seq<Wanted>, address: u64)
    ensures
        match spec_word(wanted, address) {
            Some(word) => word.address == address && exists|i: int| #[trigger]
                spec_last_word(wanted, i) && wanted[i] == word,
            None => spec_untouched(wanted, address),
        },
        forall|i: int| #[trigger]
            spec_last_word(wanted, i) && wanted[i].address == address ==> spec_word(wanted, address)
                == Some(wanted[i]),
    decreases wanted.len(),
{
    if wanted.len() > 0 {
        let n = wanted.len() - 1;
        let before = wanted.drop_last();
        lemma_word(before, address);
        if wanted.last().address == address {
            assert(spec_last_word(wanted, n));
        } else {
            assert forall|i: int| #[trigger]
                spec_last_word(wanted, i) && wanted[i].address == address implies spec_last_word(
                before,
                i,
            ) by {
                assert(i != n);
                assert forall|j: int| i < j < before.len() implies (#[trigger] before[j]).address
                    != before[i].address by {
                    assert(wanted[j].address != wanted[i].address);
                }
            }
            if let Some(word) = spec_word(before, address) {
                let i = choose|i: int| #[trigger] spec_last_word(before, i) && before[i] == word;
                assert forall|j: int| i < j < wanted.len() implies (#[trigger] wanted[j]).address
                    != wanted[i].address by {
                    if j < n {
                        assert(before[j].address != before[i].address);
                    }
                }
                assert(spec_last_word(wanted, i) && wanted[i] == word);
            } else {
                assert forall|i: int| 0 <= i < wanted.len() implies (#[trigger] wanted[i]).address
                    != address by {
                    if i < n {
                        assert(before[i].address != address);
                    }
                }
            }
        }
    }
}

/// The main address the user wants is the last of the entries whose address is
/// to be it.
pub proof fn lemma_new_main(wanted: Seq<Wanted>, n: nat)
    requires
        n <= wanted.len(),
    ensures
        match spec_new_main(wanted, n) {
            Some(new) => {
                &&& spec_word(wanted, new) matches Some(word) && word.stands is Main
                &&& exists|i: int|
                    0 <= i < n && (#[trigger] wanted[i]).address == new && forall|j: int|
                        i < j < n ==> !(spec_word(
                            wanted,
                            (#[trigger] wanted[j]).address,
                        ) matches Some(word) && word.stands is Main)
            },
            None => forall|j: int|
                0 <= j < n ==> !(spec_word(wanted, (#[trigger] wanted[j]).address) matches Some(
                    word,
                ) && word.stands is Main),
        },
    decreases n,
{
    if n > 0 {
        lemma_new_main(wanted, (n - 1) as nat);
    }
}

/// What a part's list holds, that it holds it once, and that what it began with
/// stands first.
pub proof fn lemma_gather(held: Seq<Held>, wanted: Seq<Wanted>, part: Part, start: Seq<u64>, n: nat)
    requires
        n <= wanted.len(),
        start.no_duplicates(),
    ensures
        ({
            let list = spec_gather(held, wanted, part, start, n);
            &&& list.no_duplicates()
            &&& start.len() <= list.len()
            &&& list.subrange(0, start.len() as int) == start
            &&& forall|a: u64| #[trigger]
                list.contains(a) <==> start.contains(a) || (spec_goes(held, wanted, part, a)
                    && exists|i: int| 0 <= i < n && (#[trigger] wanted[i]).address == a)
        }),
    decreases n,
{
    let list = spec_gather(held, wanted, part, start, n);
    if n == 0 {
        assert(list.subrange(0, start.len() as int) =~= start);
    } else {
        lemma_gather(held, wanted, part, start, (n - 1) as nat);
        let before = spec_gather(held, wanted, part, start, (n - 1) as nat);
        let new = wanted[n - 1].address;
        if spec_goes(held, wanted, part, new) {
            lemma_add(before, new);
            assert(list.subrange(0, start.len() as int) =~= before.subrange(0, start.len() as int));
        }
        assert forall|a: u64| #[trigger]
            list.contains(a) <==> start.contains(a) || (spec_goes(held, wanted, part, a) && exists|
                i: int,
            |
                0 <= i < n && (#[trigger] wanted[i]).address == a) by {
            assert(before.contains(a) || !before.contains(a));
            if spec_goes(held, wanted, part, a) && exists|i: int|
                0 <= i < n && (#[trigger] wanted[i]).address == a {
                let i = choose|i: int| 0 <= i < n && (#[trigger] wanted[i]).address == a;
                if i == n - 1 {
                    assert(a == new);
                }
            }
        }
    }
}

/// The same of a whole list of the user's: a part holds exactly what goes there.
pub proof fn lemma_gather_all(held: Seq<Held>, wanted: Seq<Wanted>, part: Part, start: Seq<u64>)
    requires
        start.no_duplicates(),
    ensures
        ({
            let list = spec_gather(held, wanted, part, start, wanted.len());
            &&& list.no_duplicates()
            &&& start.len() <= list.len()
            &&& list.subrange(0, start.len() as int) == start
            &&& forall|a: u64| #[trigger]
                list.contains(a) <==> start.contains(a) || spec_goes(held, wanted, part, a)
        }),
{
    lemma_gather(held, wanted, part, start, wanted.len());
    let list = spec_gather(held, wanted, part, start, wanted.len());
    assert forall|a: u64| #[trigger]
        list.contains(a) <==> start.contains(a) || spec_goes(held, wanted, part, a) by {
        if spec_goes(held, wanted, part, a) {
            lemma_word(wanted, a);
            let i = choose|i: int| #[trigger]
                spec_last_word(wanted, i) && Some(wanted[i]) == spec_word(wanted, a);
            assert(0 <= i < wanted.len() && wanted[i].address == a);
        }
    }
}

/// One more address in a list.
pub proof fn lemma_add(list: Seq<u64>, address: u64)
    ensures
        list.no_duplicates() ==> spec_add(list, address).no_duplicates(),
        list.len() <= spec_add(list, address).len(),
        forall|i: int| 0 <= i < list.len() ==> #[trigger] spec_add(list, address)[i] == list[i],
        forall|a: u64| #[trigger]
            spec_add(list, address).contains(a) <==> list.contains(a) || a == address,
{
    let more = list.push(address);
    assert(more[list.len() as int] == address);
    assert forall|a: u64| #[trigger] more.contains(a) <==> list.contains(a) || a == address by {
        if list.contains(a) {
            assert(more[list.index_of(a)] == a);
        }
    }
}

/// The list in the event now.
pub proof fn lemma_listed_now(held: Seq<Held>)
    ensures
        spec_listed_now(held).no_duplicates(),
        forall|a: u64| #[trigger]
            spec_listed_now(held).contains(a) <==> exists|k: int|
                0 <= k < held.len() && (#[trigger] held[k]).address == a && held[k].listed,
    decreases held.len(),
{
    if held.len() > 0 {
        let n = held.len() - 1;
        let before = held.drop_last();
        lemma_listed_now(before);
        lemma_add(spec_listed_now(before), held.last().address);
        assert forall|a: u64| #[trigger]
            spec_listed_now(held).contains(a) <==> exists|k: int|
                0 <= k < held.len() && (#[trigger] held[k]).address == a && held[k].listed by {
            if spec_listed_now(before).contains(a) {
                let k = choose|k: int|
                    0 <= k < before.len() && (#[trigger] before[k]).address == a
                        && before[k].listed;
                assert(held[k].address == a && held[k].listed);
            }
            if exists|k: int|
                0 <= k < held.len() && (#[trigger] held[k]).address == a && held[k].listed {
                let k = choose|k: int|
                    0 <= k < held.len() && (#[trigger] held[k]).address == a && held[k].listed;
                if k < n {
                    assert(before[k].address == a && before[k].listed);
                }
            }
        }
    }
}

/// The main address in the event now.
pub proof fn lemma_main_now(held: Seq<Held>)
    ensures
        match spec_main_now(held) {
            Some(main) => exists|k: int|
                0 <= k < held.len() && (#[trigger] held[k]).main && held[k].address == main
                    && forall|j: int| 0 <= j < k ==> !(#[trigger] held[j]).main,
            None => forall|k: int| 0 <= k < held.len() ==> !(#[trigger] held[k]).main,
        },
    decreases held.len(),
{
    if held.len() > 0 {
        let n = held.len() - 1;
        let before = held.drop_last();
        lemma_main_now(before);
        if let Some(main) = spec_main_now(before) {
            let k = choose|k: int|
                0 <= k < before.len() && (#[trigger] before[k]).main && before[k].address == main
                    && forall|j: int| 0 <= j < k ==> !(#[trigger] before[j]).main;
            assert(held[k].main && held[k].address == main);
            assert forall|j: int| 0 <= j < k implies !(#[trigger] held[j]).main by {
                assert(!before[j].main);
            }
        } else {
            assert forall|j: int| 0 <= j < n implies !(#[trigger] held[j]).main by {
                assert(!before[j].main);
            }
            assert(held[n] == held.last());
        }
    }
}

/// What stays of a list.
pub proof fn lemma_stay(listed: Seq<u64>, wanted: Seq<Wanted>)
    requires
        listed.no_duplicates(),
    ensures
        spec_stay(listed, wanted).no_duplicates(),
        forall|a: u64| #[trigger]
            spec_stay(listed, wanted).contains(a) <==> listed.contains(a) && !spec_leaves(
                wanted,
                a,
            ),
        (forall|a: u64| #[trigger] listed.contains(a) ==> !spec_leaves(wanted, a)) ==> spec_stay(
            listed,
            wanted,
        ) == listed,
    decreases listed.len(),
{
    if listed.len() > 0 {
        let n = listed.len() - 1;
        let before = listed.drop_last();
        assert(before.no_duplicates());
        lemma_stay(before, wanted);
        assert(listed =~= before.push(listed.last()));
        lemma_contains_last(before, listed.last());
        lemma_contains_last(spec_stay(before, wanted), listed.last());
        assert(!before.contains(listed.last())) by {
            if before.contains(listed.last()) {
                let i = before.index_of(listed.last());
                assert(listed[i] == listed[n]);
            }
        }
        assert forall|a: u64| #[trigger]
            spec_stay(listed, wanted).contains(a) <==> listed.contains(a) && !spec_leaves(
                wanted,
                a,
            ) by {
            assert(spec_stay(before, wanted).contains(a) <==> before.contains(a) && !spec_leaves(
                wanted,
                a,
            ));
        }
        if forall|a: u64| #[trigger] listed.contains(a) ==> !spec_leaves(wanted, a) {
            assert forall|a: u64| #[trigger] before.contains(a) implies !spec_leaves(wanted, a) by {
                assert(listed.contains(a));
            }
            assert(listed.contains(listed.last()));
        }
    }
}

/// What a list holds that grew by one.
proof fn lemma_contains_last(list: Seq<u64>, last: u64)
    ensures
        forall|a: u64| #[trigger] list.push(last).contains(a) <==> list.contains(a) || a == last,
        list.no_duplicates() && !list.contains(last) ==> list.push(last).no_duplicates(),
{
    let more = list.push(last);
    assert(more[list.len() as int] == last);
    assert forall|a: u64| #[trigger] more.contains(a) <==> list.contains(a) || a == last by {
        if list.contains(a) {
            assert(more[list.index_of(a)] == a);
        }
    }
}

/// What stays of the event's list, with the old main address.
pub proof fn lemma_stay_with_main(held: Seq<Held>, wanted: Seq<Wanted>)
    ensures
        ({
            let now = spec_now(held);
            let stay = spec_stay_with_main(now, wanted);
            &&& stay.no_duplicates()
            &&& forall|a: u64| #[trigger]
                stay.contains(a) <==> !spec_leaves(wanted, a) && (now.others.contains(a) || (
                now.main == Some(a) && spec_main_then(now.main, wanted) != Some(a)))
        }),
{
    let now = spec_now(held);
    lemma_listed_now(held);
    lemma_stay(now.others, wanted);
    if let Some(old) = now.main {
        lemma_add(spec_stay(now.others, wanted), old);
    }
}

/// What the event's list holds afterwards.
pub proof fn lemma_others(held: Seq<Held>, wanted: Seq<Wanted>)
    ensures
        ({
            let now = spec_now(held);
            let then = spec_then(held, wanted);
            &&& then.others.no_duplicates()
            &&& forall|a: u64| #[trigger]
                then.others.contains(a) <==> !spec_leaves(wanted, a) && (now.others.contains(a) || (
                now.main == Some(a) && then.main != Some(a)) || spec_stands(wanted, a) == Some(
                    Stands::Listed,
                ))
        }),
{
    let now = spec_now(held);
    let start = spec_stay_with_main(now, wanted);
    lemma_stay_with_main(held, wanted);
    lemma_gather_all(held, wanted, Part::List, start);
    let then = spec_then(held, wanted);
    assert forall|a: u64| #[trigger]
        then.others.contains(a) <==> !spec_leaves(wanted, a) && (now.others.contains(a) || (now.main
            == Some(a) && then.main != Some(a)) || spec_stands(wanted, a) == Some(
            Stands::Listed,
        )) by {
        assert(start.contains(a) || !start.contains(a));
    }
}

// The properties a second time, in the words of D1265.
/// AD-1. What is made, without the functions above: an address of the account's
/// homeserver about which the user's last word is anything but that it be gone,
/// and which nothing says leads to the room. Each once.
pub proof fn lemma_ad1_what_is_made(held: Seq<Held>, wanted: Seq<Wanted>)
    ensures
        spec_plan(held, wanted).create.no_duplicates(),
        forall|a: u64| #[trigger]
            spec_plan(held, wanted).create.contains(a) <==> {
                &&& exists|i: int| #[trigger]
                    spec_last_word(wanted, i) && wanted[i].address == a && wanted[i].own && (
                    wanted[i].stands is Main || wanted[i].stands is Listed
                        || wanted[i].stands is Unlisted)
                &&& forall|k: int|
                    0 <= k < held.len() && (#[trigger] held[k]).address == a ==> !held[k].here
            },
{
    lemma_gather_all(held, wanted, Part::Create, Seq::empty());
    assert forall|a: u64| #[trigger]
        spec_plan(held, wanted).create.contains(a) <==> {
            &&& exists|i: int| #[trigger]
                spec_last_word(wanted, i) && wanted[i].address == a && wanted[i].own && (
                wanted[i].stands is Main || wanted[i].stands is Listed
                    || wanted[i].stands is Unlisted)
            &&& forall|k: int|
                0 <= k < held.len() && (#[trigger] held[k]).address == a ==> !held[k].here
        } by {
        lemma_word(wanted, a);
        assert(!Seq::<u64>::empty().contains(a));
    }
}

/// AD-2. The main address, without the functions above. The last entry that
/// wants an address to be it, and is the last word on that address, has its
/// way. Without one, the room keeps the one it has, if the user did not touch
/// it, and has none otherwise.
pub proof fn lemma_ad2_the_main_one(held: Seq<Held>, wanted: Seq<Wanted>)
    ensures
        forall|i: int| #[trigger]
            spec_last_word(wanted, i) && wanted[i].stands is Main && (forall|j: int|
                i < j < wanted.len() && #[trigger] spec_last_word(wanted, j) ==> !(
                wanted[j].stands is Main)) ==> spec_then(held, wanted).main == Some(
                wanted[i].address,
            ),
        (forall|i: int| #[trigger] spec_last_word(wanted, i) ==> !(wanted[i].stands is Main)) ==> {
            &&& forall|k: int|
                0 <= k < held.len() && (#[trigger] held[k]).main && (forall|j: int|
                    0 <= j < k ==> !(#[trigger] held[j]).main) ==> spec_then(held, wanted).main == (
                if spec_untouched(wanted, held[k].address) {
                    Some(held[k].address)
                } else {
                    None
                })
            &&& (forall|k: int| 0 <= k < held.len() ==> !(#[trigger] held[k]).main) ==> spec_then(
                held,
                wanted,
            ).main is None
        },
{
    let n = wanted.len();
    lemma_new_main(wanted, n);
    lemma_main_now(held);
    assert forall|i: int| #[trigger]
        spec_last_word(wanted, i) && wanted[i].stands is Main && (forall|j: int|
            i < j < wanted.len() && #[trigger] spec_last_word(wanted, j) ==> !(
            wanted[j].stands is Main)) implies spec_then(held, wanted).main == Some(
        wanted[i].address,
    ) by {
        lemma_word(wanted, wanted[i].address);
        assert(spec_word(wanted, wanted[i].address) == Some(wanted[i]));
        let new = spec_new_main(wanted, n).unwrap();
        let p = choose|p: int|
            0 <= p < n && (#[trigger] wanted[p]).address == new && forall|j: int|
                p < j < n ==> !(spec_word(wanted, (#[trigger] wanted[j]).address) matches Some(word)
                    && word.stands is Main);
        assert(p >= i);
        lemma_word(wanted, new);
        let q = choose|q: int| #[trigger]
            spec_last_word(wanted, q) && Some(wanted[q]) == spec_word(wanted, new);
        assert(q >= p);
        assert(q <= i);
    }
    if forall|i: int| #[trigger] spec_last_word(wanted, i) ==> !(wanted[i].stands is Main) {
        if let Some(new) = spec_new_main(wanted, n) {
            lemma_word(wanted, new);
        }
        if let Some(main) = spec_main_now(held) {
            lemma_word(wanted, main);
            let m = choose|k: int|
                0 <= k < held.len() && (#[trigger] held[k]).main && held[k].address == main
                    && forall|j: int| 0 <= j < k ==> !(#[trigger] held[j]).main;
            assert forall|k: int|
                0 <= k < held.len() && (#[trigger] held[k]).main && (forall|j: int|
                    0 <= j < k ==> !(#[trigger] held[j]).main) implies k == m by {
                assert(!(k < m) && !(m < k));
            }
            if !spec_untouched(wanted, main) {
                assert(spec_word(wanted, main) is Some);
            }
        }
    }
}

/// AD-3. What the list holds, without the functions above: what was in it, the
/// old main address if it isn't that any more, and what the user wants listed
/// or wanted as the main one before another; but nothing that they want to be
/// in no list. Nothing twice.
pub proof fn lemma_ad3_who_is_listed(held: Seq<Held>, wanted: Seq<Wanted>)
    ensures
        spec_then(held, wanted).others.no_duplicates(),
        // What the user did not touch.
        forall|a: u64|
            spec_untouched(wanted, a) ==> (#[trigger] spec_then(held, wanted).others.contains(a)
                <==> {
                ||| exists|k: int|
                    0 <= k < held.len() && (#[trigger] held[k]).address == a && held[k].listed
                ||| spec_main_now(held) == Some(a) && spec_then(held, wanted).main != Some(a)
            }),
        // What they did.
        forall|i: int| #[trigger]
            spec_last_word(wanted, i) ==> (spec_then(held, wanted).others.contains(
                wanted[i].address,
            ) <==> match wanted[i].stands {
                Stands::Main => {
                    ||| spec_then(held, wanted).main != Some(wanted[i].address)
                    ||| exists|k: int|
                        0 <= k < held.len() && (#[trigger] held[k]).address == wanted[i].address
                            && held[k].listed
                },
                Stands::Listed => true,
                Stands::Unlisted | Stands::Gone => false,
            }),
{
    lemma_others(held, wanted);
    lemma_listed_now(held);
    lemma_new_main(wanted, wanted.len());
    let then = spec_then(held, wanted);
    assert forall|a: u64| spec_untouched(wanted, a) implies (#[trigger] then.others.contains(a)
        <==> {
        ||| exists|k: int|
            0 <= k < held.len() && (#[trigger] held[k]).address == a && held[k].listed
        ||| spec_main_now(held) == Some(a) && then.main != Some(a)
    }) by {
        lemma_word(wanted, a);
        assert(spec_word(wanted, a) is None);
        assert(spec_now(held).others.contains(a) <==> spec_listed_now(held).contains(a));
    }
    assert forall|i: int| #[trigger] spec_last_word(wanted, i) implies (then.others.contains(
        wanted[i].address,
    ) <==> match wanted[i].stands {
        Stands::Main => {
            ||| then.main != Some(wanted[i].address)
            ||| exists|k: int|
                0 <= k < held.len() && (#[trigger] held[k]).address == wanted[i].address
                    && held[k].listed
        },
        Stands::Listed => true,
        Stands::Unlisted | Stands::Gone => false,
    }) by {
        let a = wanted[i].address;
        lemma_word(wanted, a);
        assert(spec_word(wanted, a) == Some(wanted[i]));
        assert(spec_now(held).others.contains(a) <==> spec_listed_now(held).contains(a));
        if wanted[i].stands is Main {
            assert(spec_new_main(wanted, wanted.len()) is Some);
        }
    }
}

/// AD-3. The list's order: what stays keeps its order, and whatever is new
/// comes after it.
pub proof fn lemma_ad3_the_order_stays(held: Seq<Held>, wanted: Seq<Wanted>)
    ensures
        ({
            let was = spec_now(held).others;
            let is = spec_then(held, wanted).others;
            &&& forall|p: int, q: int|
                0 <= p < q < was.len() && is.contains(#[trigger] was[p]) && is.contains(
                    #[trigger] was[q],
                ) ==> is.index_of(was[p]) < is.index_of(was[q])
            &&& forall|i: int, j: int|
                0 <= i < j < is.len() && was.contains(#[trigger] is[j]) ==> was.contains(
                    #[trigger] is[i],
                )
        }),
{
    let now = spec_now(held);
    let was = now.others;
    let is = spec_then(held, wanted).others;
    let stay = spec_stay(was, wanted);
    let start = spec_stay_with_main(now, wanted);
    lemma_listed_now(held);
    lemma_stay(was, wanted);
    lemma_stay_with_main(held, wanted);
    lemma_gather_all(held, wanted, Part::List, start);
    lemma_others(held, wanted);
    if let Some(old) = now.main {
        lemma_add(stay, old);
    }
    assert(stay.len() <= start.len() <= is.len());
    assert forall|i: int| 0 <= i < stay.len() implies is[i] == stay[i] by {
        assert(is.subrange(0, start.len() as int)[i] == start[i]);
    }
    assert forall|i: int| 0 <= i < is.len() && was.contains(#[trigger] is[i]) implies i
        < stay.len() by {
        assert(is.contains(is[i]));
        assert(stay.contains(is[i]));
        let k = stay.index_of(is[i]);
        assert(is[k] == is[i]);
    }
    assert forall|i: int, j: int|
        0 <= i < j < is.len() && was.contains(#[trigger] is[j]) implies was.contains(
        #[trigger] is[i],
    ) by {
        assert(stay.contains(stay[i]));
    }
    lemma_stay_order(was, wanted);
    assert forall|p: int, q: int|
        0 <= p < q < was.len() && is.contains(#[trigger] was[p]) && is.contains(
            #[trigger] was[q],
        ) implies is.index_of(was[p]) < is.index_of(was[q]) by {
        assert(was.contains(was[p]) && was.contains(was[q]));
        assert(stay.contains(was[p]) && stay.contains(was[q]));
        assert(is[stay.index_of(was[p])] == was[p]);
        assert(is[stay.index_of(was[q])] == was[q]);
    }
}

/// What stays of a list keeps its order.
proof fn lemma_stay_order(listed: Seq<u64>, wanted: Seq<Wanted>)
    requires
        listed.no_duplicates(),
    ensures
        ({
            let stay = spec_stay(listed, wanted);
            forall|p: int, q: int|
                0 <= p < q < listed.len() && stay.contains(#[trigger] listed[p]) && stay.contains(
                    #[trigger] listed[q],
                ) ==> stay.index_of(listed[p]) < stay.index_of(listed[q])
        }),
    decreases listed.len(),
{
    if listed.len() > 0 {
        let n = listed.len() - 1;
        let before = listed.drop_last();
        assert(before.no_duplicates());
        lemma_stay_order(before, wanted);
        lemma_stay(before, wanted);
        lemma_stay(listed, wanted);
        let less = spec_stay(before, wanted);
        let stay = spec_stay(listed, wanted);
        assert forall|p: int, q: int|
            0 <= p < q < listed.len() && stay.contains(#[trigger] listed[p]) && stay.contains(
                #[trigger] listed[q],
            ) implies stay.index_of(listed[p]) < stay.index_of(listed[q]) by {
            assert(before[p] == listed[p]);
            assert(before.contains(before[p]));
            assert(listed.contains(listed[p]));
            assert(less.contains(listed[p]));
            let i = less.index_of(listed[p]);
            assert(stay[i] == listed[p]);
            if q < n {
                assert(before[q] == listed[q]);
                assert(before.contains(before[q]));
                assert(listed.contains(listed[q]));
                assert(less.contains(listed[q]));
                let j = less.index_of(listed[q]);
                assert(stay[j] == listed[q]);
                assert(less.index_of(before[p]) < less.index_of(before[q]));
            } else {
                assert(listed.contains(listed[q]));
                assert(!spec_leaves(wanted, listed[q]));
                assert(stay[less.len() as int] == listed[q]);
            }
        }
    }
}

/// AD-4. The event is written exactly where its main address or its list would
/// change, and then says what it is to be. An event that names an address twice
/// is not written for that alone.
pub proof fn lemma_ad4_when_the_event_is_written(held: Seq<Held>, wanted: Seq<Wanted>)
    ensures
        ({
            let plan = spec_plan(held, wanted);
            let then = spec_then(held, wanted);
            &&& plan.event is None <==> then.main == spec_main_now(held) && then.others
                == spec_listed_now(held)
            &&& plan.event matches Some(event) ==> event == then
        }),
        // An address that comes, goes or takes over is a change.
        forall|i: int| #[trigger]
            spec_last_word(wanted, i) && wanted[i].stands is Listed && !spec_listed_now(
                held,
            ).contains(wanted[i].address) ==> spec_plan(held, wanted).event is Some,
        forall|i: int| #[trigger]
            spec_last_word(wanted, i) && (wanted[i].stands is Unlisted || wanted[i].stands is Gone)
                && (spec_listed_now(held).contains(wanted[i].address) || spec_main_now(held)
                == Some(wanted[i].address)) ==> spec_plan(held, wanted).event is Some,
{
    lemma_ad3_who_is_listed(held, wanted);
    lemma_new_main(wanted, wanted.len());
    let now = spec_now(held);
    let then = spec_then(held, wanted);
    assert(then == now <==> then.main == now.main && then.others == now.others);
    assert forall|i: int| #[trigger]
        spec_last_word(wanted, i) && (wanted[i].stands is Unlisted || wanted[i].stands is Gone) && (
        now.others.contains(wanted[i].address) || now.main == Some(wanted[i].address)) implies then
        != now by {
        lemma_word(wanted, wanted[i].address);
        assert(spec_word(wanted, wanted[i].address) == Some(wanted[i]));
        assert(!then.others.contains(wanted[i].address));
    }
}

/// AD-5. What is freed, without the functions above: an address of the account's
/// homeserver that leads to the room, and about which the user's last word is
/// that it be gone. Each once; none that the event names afterwards, and none
/// that is made.
pub proof fn lemma_ad5_what_is_freed(held: Seq<Held>, wanted: Seq<Wanted>)
    ensures
        spec_plan(held, wanted).free.no_duplicates(),
        forall|a: u64| #[trigger]
            spec_plan(held, wanted).free.contains(a) <==> {
                &&& exists|i: int| #[trigger]
                    spec_last_word(wanted, i) && wanted[i].address == a && wanted[i].own
                        && wanted[i].stands is Gone
                &&& exists|k: int|
                    0 <= k < held.len() && (#[trigger] held[k]).address == a && held[k].here
            },
        forall|a: u64| #[trigger]
            spec_plan(held, wanted).free.contains(a) ==> {
                &&& spec_then(held, wanted).main != Some(a)
                &&& !spec_then(held, wanted).others.contains(a)
                &&& !spec_plan(held, wanted).create.contains(a)
            },
{
    lemma_gather_all(held, wanted, Part::Free, Seq::empty());
    lemma_gather_all(held, wanted, Part::Create, Seq::empty());
    lemma_others(held, wanted);
    lemma_new_main(wanted, wanted.len());
    assert forall|a: u64| #[trigger]
        spec_plan(held, wanted).free.contains(a) <==> {
            &&& exists|i: int| #[trigger]
                spec_last_word(wanted, i) && wanted[i].address == a && wanted[i].own
                    && wanted[i].stands is Gone
            &&& exists|k: int|
                0 <= k < held.len() && (#[trigger] held[k]).address == a && held[k].here
        } by {
        lemma_word(wanted, a);
        assert(!Seq::<u64>::empty().contains(a));
    }
    assert forall|a: u64| #[trigger] spec_plan(held, wanted).free.contains(a) implies {
        &&& spec_then(held, wanted).main != Some(a)
        &&& !spec_then(held, wanted).others.contains(a)
        &&& !spec_plan(held, wanted).create.contains(a)
    } by {
        assert(!Seq::<u64>::empty().contains(a));
        assert(spec_goes(held, wanted, Part::Free, a));
        assert(spec_leaves(wanted, a));
    }
}

/// AD-7. What the user did not touch stays: it is not made and not freed, it is
/// listed afterwards exactly if it was, and it is the main address afterwards
/// only if it was; but the old main address is listed where another took over.
/// And without any wish there is nothing to do.
pub proof fn lemma_ad7_what_nobody_touched(held: Seq<Held>, wanted: Seq<Wanted>, a: u64)
    requires
        spec_untouched(wanted, a),
    ensures
        ({
            let plan = spec_plan(held, wanted);
            let now = spec_now(held);
            let then = spec_then(held, wanted);
            &&& !plan.create.contains(a)
            &&& !plan.free.contains(a)
            &&& now.main != Some(a) ==> then.main != Some(a)
            &&& now.main != Some(a) ==> (then.others.contains(a) <==> now.others.contains(a))
            &&& now.main == Some(a) ==> then.main == Some(a) || (then.others.contains(a) && exists|
                i: int,
            | #[trigger]
                spec_last_word(wanted, i) && wanted[i].stands is Main)
            &&& now.others.contains(a) ==> then.others.contains(a)
        }),
        wanted.len() == 0 ==> spec_plan(held, wanted) == (Planned {
            create: Seq::empty(),
            event: None,
            free: Seq::empty(),
        }),
{
    lemma_word(wanted, a);
    assert(spec_word(wanted, a) is None);
    lemma_gather_all(held, wanted, Part::Create, Seq::empty());
    lemma_gather_all(held, wanted, Part::Free, Seq::empty());
    assert(!Seq::<u64>::empty().contains(a));
    lemma_others(held, wanted);
    lemma_new_main(wanted, wanted.len());
    if let Some(new) = spec_new_main(wanted, wanted.len()) {
        lemma_word(wanted, new);
    }
    if wanted.len() == 0 {
        let now = spec_now(held);
        lemma_listed_now(held);
        lemma_stay(now.others, wanted);
        assert(spec_then(held, wanted).others =~= now.others);
    }
}

/// AD-8. Whether `after` is what the room has once some of a plan was done:
/// any of what was to be made or freed, and the event, or not.
pub open spec fn spec_partly_done(
    held: Seq<Held>,
    wanted: Seq<Wanted>,
    after: Seq<Held>,
    written: bool,
) -> bool {
    let plan = spec_plan(held, wanted);
    &&& forall|a: u64|
        #![trigger spec_here(after, a)]
        spec_here(after, a) != spec_here(held, a) ==> plan.create.contains(a) || plan.free.contains(
            a,
        )
    &&& spec_now(after) == match plan.event {
        Some(event) if written => event,
        _ => spec_now(held),
    }
}

/// AD-8. A change that stopped anywhere goes on where it stopped. What was
/// made is not made again, what was freed is not freed again, an event that was
/// written is not written again, and everything else is still to be done just as
/// before.
pub proof fn lemma_ad8_goes_on_where_it_stopped(
    held: Seq<Held>,
    wanted: Seq<Wanted>,
    after: Seq<Held>,
    written: bool,
)
    requires
        spec_partly_done(held, wanted, after, written),
    ensures
        ({
            let plan = spec_plan(held, wanted);
            let left = spec_plan(after, wanted);
            &&& forall|a: u64| #[trigger]
                left.create.contains(a) <==> plan.create.contains(a) && !spec_here(after, a)
            &&& forall|a: u64| #[trigger]
                left.free.contains(a) <==> plan.free.contains(a) && spec_here(after, a)
            &&& left.event == if written {
                None
            } else {
                plan.event
            }
        }),
{
    let plan = spec_plan(held, wanted);
    let left = spec_plan(after, wanted);
    lemma_gather_all(held, wanted, Part::Create, Seq::empty());
    lemma_gather_all(held, wanted, Part::Free, Seq::empty());
    lemma_gather_all(after, wanted, Part::Create, Seq::empty());
    lemma_gather_all(after, wanted, Part::Free, Seq::empty());
    assert forall|a: u64| #[trigger]
        left.create.contains(a) <==> plan.create.contains(a) && !spec_here(after, a) by {
        assert(!Seq::<u64>::empty().contains(a));
        assert(plan.create.contains(a) <==> spec_goes(held, wanted, Part::Create, a));
        assert(plan.free.contains(a) <==> spec_goes(held, wanted, Part::Free, a));
    }
    assert forall|a: u64| #[trigger]
        left.free.contains(a) <==> plan.free.contains(a) && spec_here(after, a) by {
        assert(!Seq::<u64>::empty().contains(a));
        assert(plan.create.contains(a) <==> spec_goes(held, wanted, Part::Create, a));
        assert(plan.free.contains(a) <==> spec_goes(held, wanted, Part::Free, a));
    }
    if written {
        lemma_then_twice(held, wanted, after);
    } else {
        lemma_same_list(
            held,
            after,
            wanted,
            spec_stay_with_main(spec_now(held), wanted),
            wanted.len(),
        );
    }
}

/// AD-8. Done is done: with all of a plan carried out, nothing is left.
pub proof fn lemma_ad8_done_is_done(held: Seq<Held>, wanted: Seq<Wanted>, after: Seq<Held>)
    requires
        spec_partly_done(held, wanted, after, true),
        forall|a: u64| #[trigger]
            spec_plan(held, wanted).create.contains(a) ==> spec_here(after, a),
        forall|a: u64| #[trigger] spec_plan(held, wanted).free.contains(a) ==> !spec_here(after, a),
    ensures
        spec_plan(after, wanted) == (Planned {
            create: Seq::empty(),
            event: None,
            free: Seq::empty(),
        }),
{
    lemma_ad8_goes_on_where_it_stopped(held, wanted, after, true);
    let left = spec_plan(after, wanted);
    if left.create.len() > 0 {
        assert(left.create.contains(left.create[0]));
    }
    if left.free.len() > 0 {
        assert(left.free.contains(left.free[0]));
    }
    assert(left.create =~= Seq::empty());
    assert(left.free =~= Seq::empty());
}

/// AD-8. With only the new addresses made, the event and what is freed are left,
/// the same as before and in the same order.
pub proof fn lemma_ad8_only_made(held: Seq<Held>, wanted: Seq<Wanted>, after: Seq<Held>)
    requires
        spec_now(after) == spec_now(held),
        forall|a: u64| #[trigger]
            spec_here(after, a) <==> spec_here(held, a) || spec_plan(held, wanted).create.contains(
                a,
            ),
    ensures
        spec_plan(after, wanted) == (Planned {
            create: Seq::empty(),
            event: spec_plan(held, wanted).event,
            free: spec_plan(held, wanted).free,
        }),
{
    lemma_ad8_goes_on_where_it_stopped(held, wanted, after, false);
    let left = spec_plan(after, wanted);
    lemma_gather_all(held, wanted, Part::Create, Seq::empty());
    if left.create.len() > 0 {
        assert(left.create.contains(left.create[0]));
    }
    assert(left.create =~= Seq::empty());
    assert forall|a: u64| #[trigger]
        spec_goes(held, wanted, Part::Free, a) == spec_goes(after, wanted, Part::Free, a) by {
        assert(!Seq::<u64>::empty().contains(a));
        assert(spec_plan(held, wanted).create.contains(a) <==> spec_goes(
            held,
            wanted,
            Part::Create,
            a,
        ));
    }
    lemma_same_gather(held, after, wanted, Part::Free, Seq::empty(), wanted.len());
}

/// A part's list follows from who goes there.
proof fn lemma_same_gather(
    held: Seq<Held>,
    after: Seq<Held>,
    wanted: Seq<Wanted>,
    part: Part,
    start: Seq<u64>,
    n: nat,
)
    requires
        forall|a: u64| #[trigger]
            spec_goes(held, wanted, part, a) == spec_goes(after, wanted, part, a),
    ensures
        spec_gather(held, wanted, part, start, n) == spec_gather(after, wanted, part, start, n),
    decreases n,
{
    if n > 0 {
        lemma_same_gather(held, after, wanted, part, start, (n - 1) as nat);
    }
}

/// Who is listed anew does not depend on the directory.
proof fn lemma_same_list(
    held: Seq<Held>,
    after: Seq<Held>,
    wanted: Seq<Wanted>,
    start: Seq<u64>,
    n: nat,
)
    ensures
        spec_gather(held, wanted, Part::List, start, n) == spec_gather(
            after,
            wanted,
            Part::List,
            start,
            n,
        ),
{
    lemma_same_gather(held, after, wanted, Part::List, start, n);
}

/// A list in which everybody is who goes there stays as it is.
proof fn lemma_gather_nothing(
    held: Seq<Held>,
    wanted: Seq<Wanted>,
    part: Part,
    start: Seq<u64>,
    n: nat,
)
    requires
        forall|a: u64| #[trigger] spec_goes(held, wanted, part, a) ==> start.contains(a),
    ensures
        spec_gather(held, wanted, part, start, n) == start,
    decreases n,
{
    if n > 0 {
        lemma_gather_nothing(held, wanted, part, start, (n - 1) as nat);
    }
}

/// An event that says what it is to say stays so.
proof fn lemma_then_twice(held: Seq<Held>, wanted: Seq<Wanted>, after: Seq<Held>)
    requires
        spec_now(after) == spec_then(held, wanted),
    ensures
        spec_then(after, wanted) == spec_now(after),
{
    let now = spec_now(after);
    lemma_others(held, wanted);
    lemma_stay(now.others, wanted);
    assert(spec_stay(now.others, wanted) == now.others);
    assert(spec_main_then(now.main, wanted) == now.main);
    assert(spec_stay_with_main(now, wanted) == now.others);
    assert forall|a: u64| #[trigger]
        spec_goes(after, wanted, Part::List, a) implies now.others.contains(a) by {
        assert(spec_stands(wanted, a) == Some(Stands::Listed));
    }
    lemma_gather_nothing(after, wanted, Part::List, now.others, wanted.len());
}

/// AD-9. Of an address of another homeserver, *not listed* and *gone* are the
/// same wish: whichever the user chose, the same is done, and nothing with any
/// directory.
pub proof fn lemma_ad9_another_server(held: Seq<Held>, wanted: Seq<Wanted>, i: int)
    requires
        0 <= i < wanted.len(),
        !wanted[i].own,
        wanted[i].stands is Unlisted,
    ensures
        spec_plan(held, wanted) == spec_plan(
            held,
            wanted.update(i, Wanted { stands: Stands::Gone, ..wanted[i] }),
        ),
        spec_last_word(wanted, i) ==> !spec_plan(held, wanted).create.contains(wanted[i].address)
            && !spec_plan(held, wanted).free.contains(wanted[i].address),
{
    let other = wanted.update(i, Wanted { stands: Stands::Gone, ..wanted[i] });
    let n = wanted.len();
    assert forall|a: u64| #[trigger]
        spec_word(wanted, a) == spec_word(other, a) || (!spec_word(wanted, a).unwrap().own
            && spec_word(wanted, a) is Some && spec_word(other, a) is Some && !spec_word(
            other,
            a,
        ).unwrap().own && spec_word(wanted, a).unwrap().stands is Unlisted && spec_word(
            other,
            a,
        ).unwrap().stands is Gone) by {
        lemma_word_updated(wanted, i, a);
    }
    lemma_same_new_main(wanted, other, n);
    assert forall|a: u64| #[trigger] spec_leaves(wanted, a) == spec_leaves(other, a) by {
        assert(spec_word(wanted, a) == spec_word(wanted, a));
    }
    let now = spec_now(held);
    lemma_same_stay(now.others, wanted, other);
    if let Some(old) = now.main {
        assert(spec_word(wanted, old) == spec_word(wanted, old));
        assert(spec_leaves(wanted, old) == spec_leaves(other, old));
    }
    assert(spec_stay_with_main(now, wanted) == spec_stay_with_main(now, other));
    assert forall|part: Part, a: u64| #[trigger]
        spec_goes(held, wanted, part, a) == spec_goes(held, other, part, a) by {
        assert(spec_word(wanted, a) == spec_word(wanted, a));
    }
    lemma_same_gather_wanted(held, wanted, other, Part::Create, Seq::empty(), n);
    lemma_same_gather_wanted(held, wanted, other, Part::Free, Seq::empty(), n);
    lemma_same_gather_wanted(held, wanted, other, Part::List, spec_stay_with_main(now, wanted), n);
    if spec_last_word(wanted, i) {
        let a = wanted[i].address;
        lemma_word(wanted, a);
        lemma_gather_all(held, wanted, Part::Create, Seq::empty());
        lemma_gather_all(held, wanted, Part::Free, Seq::empty());
        assert(!Seq::<u64>::empty().contains(a));
    }
}

/// The last words after one entry for another homeserver says *gone*.
proof fn lemma_word_updated(wanted: Seq<Wanted>, i: int, a: u64)
    requires
        0 <= i < wanted.len(),
        !wanted[i].own,
        wanted[i].stands is Unlisted,
    ensures
        ({
            let gone = Wanted { stands: Stands::Gone, ..wanted[i] };
            let other = wanted.update(i, gone);
            spec_word(wanted, a) == spec_word(other, a) || (spec_word(wanted, a) == Some(wanted[i])
                && spec_word(other, a) == Some(gone))
        }),
    decreases wanted.len(),
{
    let gone = Wanted { stands: Stands::Gone, ..wanted[i] };
    let other = wanted.update(i, gone);
    if i < wanted.len() - 1 {
        assert(other.drop_last() =~= wanted.drop_last().update(i, gone));
        lemma_word_updated(wanted.drop_last(), i, a);
    } else {
        assert(other.drop_last() =~= wanted.drop_last());
    }
}

/// The same main address is wanted where the same words want it.
proof fn lemma_same_new_main(wanted: Seq<Wanted>, other: Seq<Wanted>, n: nat)
    requires
        n <= wanted.len() == other.len(),
        forall|j: int| 0 <= j < n ==> (#[trigger] wanted[j]).address == other[j].address,
        forall|a: u64|
            (#[trigger] spec_word(wanted, a) matches Some(word) && word.stands is Main) <==> (
            spec_word(other, a) matches Some(word) && word.stands is Main),
    ensures
        spec_new_main(wanted, n) == spec_new_main(other, n),
    decreases n,
{
    if n > 0 {
        assert(wanted[n - 1].address == other[n - 1].address);
        let _ = spec_word(wanted, wanted[n - 1].address);
        lemma_same_new_main(wanted, other, (n - 1) as nat);
    }
}

/// The same stays where the same leaves.
proof fn lemma_same_stay(listed: Seq<u64>, wanted: Seq<Wanted>, other: Seq<Wanted>)
    requires
        forall|a: u64| #[trigger] spec_leaves(wanted, a) == spec_leaves(other, a),
    ensures
        spec_stay(listed, wanted) == spec_stay(listed, other),
    decreases listed.len(),
{
    if listed.len() > 0 {
        lemma_same_stay(listed.drop_last(), wanted, other);
    }
}

/// A part's list is the same where the same go there.
proof fn lemma_same_gather_wanted(
    held: Seq<Held>,
    wanted: Seq<Wanted>,
    other: Seq<Wanted>,
    part: Part,
    start: Seq<u64>,
    n: nat,
)
    requires
        n <= wanted.len() == other.len(),
        forall|j: int| 0 <= j < n ==> (#[trigger] wanted[j]).address == other[j].address,
        forall|a: u64| #[trigger]
            spec_goes(held, wanted, part, a) == spec_goes(held, other, part, a),
    ensures
        spec_gather(held, wanted, part, start, n) == spec_gather(held, other, part, start, n),
    decreases n,
{
    if n > 0 {
        assert(wanted[n - 1].address == other[n - 1].address);
        lemma_same_gather_wanted(held, wanted, other, part, start, (n - 1) as nat);
    }
}

/// AD-6. Where the contract of [`step`] in the functions above holds, the one in
/// literal terms does: the user is asked exactly where their last word on an
/// address of the account's homeserver is that it be gone, it leads to the
/// room, and they did not agree to free it.
pub proof fn lemma_ad6_when_the_user_is_asked(
    held: Seq<Held>,
    wanted: Seq<Wanted>,
    agreed: Seq<u64>,
)
    ensures
        !spec_agreed(spec_plan(held, wanted).free, agreed) <==> exists|i: int, k: int|
            {
                &&& #[trigger] spec_last_word(wanted, i)
                &&& wanted[i].stands is Gone
                &&& wanted[i].own
                &&& 0 <= k < held.len()
                &&& (#[trigger] held[k]).here
                &&& held[k].address == wanted[i].address
                &&& !agreed.contains(wanted[i].address)
            },
{
    lemma_ad5_what_is_freed(held, wanted);
    let free = spec_plan(held, wanted).free;
    if !spec_agreed(free, agreed) {
        let n = choose|n: int| 0 <= n < free.len() && !agreed.contains(#[trigger] free[n]);
        assert(free.contains(free[n]));
        let i = choose|i: int| #[trigger]
            spec_last_word(wanted, i) && wanted[i].address == free[n] && wanted[i].own
                && wanted[i].stands is Gone;
        let k = choose|k: int|
            0 <= k < held.len() && (#[trigger] held[k]).address == free[n] && held[k].here;
        assert(spec_last_word(wanted, i) && held[k].here);
    }
    if exists|i: int, k: int|
        {
            &&& #[trigger] spec_last_word(wanted, i)
            &&& wanted[i].stands is Gone
            &&& wanted[i].own
            &&& 0 <= k < held.len()
            &&& (#[trigger] held[k]).here
            &&& held[k].address == wanted[i].address
            &&& !agreed.contains(wanted[i].address)
        } {
        let (i, k) = choose|i: int, k: int|
            {
                &&& #[trigger] spec_last_word(wanted, i)
                &&& wanted[i].stands is Gone
                &&& wanted[i].own
                &&& 0 <= k < held.len()
                &&& (#[trigger] held[k]).here
                &&& held[k].address == wanted[i].address
                &&& !agreed.contains(wanted[i].address)
            };
        assert(held[k].address == wanted[i].address);
        assert(free.contains(wanted[i].address));
        assert(free[free.index_of(wanted[i].address)] == wanted[i].address);
    }
}

/// AD-10. Where the room would have no main address, in literal terms.
pub proof fn lemma_ad10_without_a_main_one(held: Seq<Held>, wanted: Seq<Wanted>)
    ensures
        (exists|i: int| #[trigger] spec_last_word(wanted, i) && wanted[i].stands is Main)
            ==> spec_main_then(spec_main_now(held), wanted) is Some,
        wanted.len() == 0 ==> (spec_main_then(spec_main_now(held), wanted) is Some <==> exists|
            k: int,
        |
            0 <= k < held.len() && (#[trigger] held[k]).main),
{
    lemma_new_main(wanted, wanted.len());
    lemma_main_now(held);
    if exists|i: int| #[trigger] spec_last_word(wanted, i) && wanted[i].stands is Main {
        let i = choose|i: int| #[trigger] spec_last_word(wanted, i) && wanted[i].stands is Main;
        lemma_word(wanted, wanted[i].address);
        assert(spec_word(wanted, wanted[i].address) == Some(wanted[i]));
    }
}

/// An address in each of the three places, as the shell finds them: 1 is the
/// main one, 2 and 3 are listed, and the homeserver's directory knows 1, 2 and
/// 4, which is in no list.
pub open spec fn spec_a_room() -> Seq<Held> {
    seq![
        Held { address: 1, here: false, main: true, listed: false },
        Held { address: 2, here: false, main: false, listed: true },
        Held { address: 3, here: false, main: false, listed: true },
        Held { address: 1, here: true, main: false, listed: false },
        Held { address: 2, here: true, main: false, listed: false },
        Held { address: 4, here: true, main: false, listed: false },
    ]
}

/// A wish for an address of the account's homeserver.
pub open spec fn spec_wish(address: u64, stands: Stands) -> Wanted {
    Wanted { address, own: true, stands }
}

/// AD-1 to AD-5 in values: what D1265 says of a room.
pub proof fn lemma_one_wish_in_values()
    ensures
        spec_now(spec_a_room()) == (Shown { main: Some(1), others: seq![2, 3] }),
        // A new main address is made, and leaves the old one listed.
        spec_plan(spec_a_room(), seq![spec_wish(5, Stands::Main)]) == (Planned {
            create: seq![5],
            event: Some(Shown { main: Some(5), others: seq![2, 3, 1] }),
            free: Seq::empty(),
        }),
        // One that is listed and takes over stays where it is in the list.
        spec_plan(spec_a_room(), seq![spec_wish(2, Stands::Main)]) == (Planned {
            create: Seq::empty(),
            event: Some(Shown { main: Some(2), others: seq![2, 3, 1] }),
            free: Seq::empty(),
        }),
        // One that only the directory knows is listed, behind the others.
        spec_plan(spec_a_room(), seq![spec_wish(4, Stands::Listed)]) == (Planned {
            create: Seq::empty(),
            event: Some(Shown { main: Some(1), others: seq![2, 3, 4] }),
            free: Seq::empty(),
        }),
        // Not listed any more, it still leads to the room.
        spec_plan(spec_a_room(), seq![spec_wish(2, Stands::Unlisted)]) == (Planned {
            create: Seq::empty(),
            event: Some(Shown { main: Some(1), others: seq![3] }),
            free: Seq::empty(),
        }),
        // Gone, the main one leaves none behind.
        spec_plan(spec_a_room(), seq![spec_wish(1, Stands::Gone)]) == (Planned {
            create: Seq::empty(),
            event: Some(Shown { main: None, others: seq![2, 3] }),
            free: seq![1],
        }),
        // Gone, one on no list leaves the event as it is.
        spec_plan(spec_a_room(), seq![spec_wish(4, Stands::Gone)]) == (Planned {
            create: Seq::empty(),
            event: None,
            free: seq![4],
        }),
{
    let room = spec_a_room();
    lemma_a_room();
    assert forall|a: u64, stands: Stands| true implies {
        let wanted = seq![#[trigger] spec_wish(a, stands)];
        &&& wanted.drop_last() == Seq::<Wanted>::empty()
        &&& wanted.last() == spec_wish(a, stands)
    } by {
        assert(seq![spec_wish(a, stands)].drop_last() =~= Seq::empty());
    }
    reveal_with_fuel(spec_word, 3);
    reveal_with_fuel(spec_new_main, 3);
    reveal_with_fuel(spec_gather, 3);
    reveal_with_fuel(spec_stay, 4);
    lemma_two_listed();
    assert(spec_plan(room, seq![spec_wish(5, Stands::Main)]).create =~= seq![5]);
    assert(spec_then(room, seq![spec_wish(5, Stands::Main)]).others =~= seq![2, 3, 1]);
    assert(spec_then(room, seq![spec_wish(2, Stands::Main)]).others =~= seq![2, 3, 1]);
    assert(spec_then(room, seq![spec_wish(4, Stands::Listed)]).others =~= seq![2, 3, 4]);
    assert(spec_then(room, seq![spec_wish(2, Stands::Unlisted)]).others =~= seq![3]);
    assert(spec_then(room, seq![spec_wish(1, Stands::Gone)]).others =~= seq![2, 3]);
    assert(spec_plan(room, seq![spec_wish(1, Stands::Gone)]).free =~= seq![1]);
    assert(spec_then(room, seq![spec_wish(4, Stands::Gone)]).others =~= seq![2, 3]);
    assert(spec_plan(room, seq![spec_wish(4, Stands::Gone)]).free =~= seq![4]);
    assert(spec_now(room).others.len() == 2);
}

/// AD-2, AD-3 and AD-5 in values: several wishes at once. 5 is to be the main
/// address and then 6 is, 7 is to be listed, 2 is to be gone, and 3, which is
/// another homeserver's, is to be gone too.
pub proof fn lemma_several_wishes_in_values()
    ensures
        spec_plan(
            spec_a_room(),
            seq![
                spec_wish(5, Stands::Main),
                spec_wish(7, Stands::Listed),
                spec_wish(6, Stands::Main),
                spec_wish(2, Stands::Gone),
                Wanted { address: 3, own: false, stands: Stands::Gone },
            ],
        ) == (Planned {
            create: seq![5, 7, 6],
            event: Some(Shown { main: Some(6), others: seq![1, 5, 7] }),
            free: seq![2],
        }),
{
    let room = spec_a_room();
    lemma_a_room();
    lemma_two_listed();
    let w5 = seq![
        spec_wish(5, Stands::Main),
        spec_wish(7, Stands::Listed),
        spec_wish(6, Stands::Main),
        spec_wish(2, Stands::Gone),
        Wanted { address: 3, own: false, stands: Stands::Gone },
    ];
    let w4 = w5.drop_last();
    let w3 = w4.drop_last();
    let w2 = w3.drop_last();
    let w1 = w2.drop_last();
    assert(w1.drop_last() =~= Seq::empty());
    reveal_with_fuel(spec_word, 7);
    reveal_with_fuel(spec_new_main, 7);
    reveal_with_fuel(spec_stay, 4);
    assert(spec_word(w5, 5) == Some(w5[0]));
    assert(spec_word(w5, 7) == Some(w5[1]));
    assert(spec_word(w5, 6) == Some(w5[2]));
    assert(spec_word(w5, 2) == Some(w5[3]));
    assert(spec_word(w5, 3) == Some(w5[4]));
    assert(spec_word(w5, 1) is None);
    assert(spec_new_main(w5, 5) == Some(6u64));
    assert(spec_stay(seq![2, 3], w5) =~= Seq::empty());
    let start = spec_stay_with_main(spec_now(room), w5);
    assert(start =~= seq![1]);
    reveal_with_fuel(spec_gather, 7);
    lemma_holds_one(seq![1], 1);
    lemma_holds_one(seq![5], 5);
    lemma_holds_two(seq![1, 5], 1, 5);
    lemma_holds_two(seq![5, 7], 5, 7);
    assert(spec_gather(room, w5, Part::List, start, 1) =~= seq![1, 5]);
    assert(spec_gather(room, w5, Part::List, start, 2) =~= seq![1, 5, 7]);
    assert(spec_gather(room, w5, Part::List, start, 5) =~= seq![1, 5, 7]);
    assert(spec_gather(room, w5, Part::Create, Seq::empty(), 1) =~= seq![5]);
    assert(spec_gather(room, w5, Part::Create, Seq::empty(), 2) =~= seq![5, 7]);
    assert(spec_gather(room, w5, Part::Create, Seq::empty(), 5) =~= seq![5, 7, 6]);
    assert(spec_gather(room, w5, Part::Free, Seq::empty(), 5) =~= seq![2]);
}

/// What the room of the examples has.
proof fn lemma_a_room()
    ensures
        spec_now(spec_a_room()) == (Shown { main: Some(1), others: seq![2, 3] }),
        forall|a: u64| #[trigger] spec_here(spec_a_room(), a) <==> a == 1 || a == 2 || a == 4,
{
    let r6 = spec_a_room();
    let r5 = r6.drop_last();
    let r4 = r5.drop_last();
    let r3 = r4.drop_last();
    let r2 = r3.drop_last();
    let r1 = r2.drop_last();
    assert(r1.drop_last() =~= Seq::empty());
    reveal_with_fuel(spec_main_now, 8);
    reveal_with_fuel(spec_listed_now, 8);
    assert(spec_listed_now(r2) =~= seq![2]);
    assert(spec_listed_now(r3) =~= seq![2, 3]);
    assert(r6[3].here && r6[4].here && r6[5].here);
}

/// The lists of the examples, cut short.
proof fn lemma_two_listed()
    ensures
        seq![2u64, 3].drop_last() == seq![2u64],
        seq![2u64].drop_last() == Seq::<u64>::empty(),
{
    lemma_holds_two(seq![2, 3], 2, 3);
    assert(seq![2u64, 3].drop_last() =~= seq![2u64]);
    assert(seq![2u64].drop_last() =~= Seq::<u64>::empty());
}

/// Who is in a list of one.
proof fn lemma_holds_one(list: Seq<u64>, one: u64)
    requires
        list == seq![one],
    ensures
        forall|a: u64| #[trigger] list.contains(a) <==> a == one,
{
    assert(list[0] == one);
}

/// Who is in a list of two.
proof fn lemma_holds_two(list: Seq<u64>, one: u64, two: u64)
    requires
        list == seq![one, two],
    ensures
        forall|a: u64| #[trigger] list.contains(a) <==> a == one || a == two,
{
    assert(list[0] == one && list[1] == two);
}

} // verus!
