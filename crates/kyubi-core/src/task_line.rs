// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! An account's line: which of an account's requests may begin now, which has
//! to wait and for how long, and which stands behind another (D1361).
//!
//! Component 229 of [verification.md](../../../docs/verification.md),
//! properties TQ-1 to TQ-10. The shell keeps one [`Line`] for each account and
//! each lane, one for requests and one for files, and shares none between two
//! accounts. It
//!
//! - takes a place with [`Line::stand`] for each request, or for the requests of
//!   one step of a command that belong together, by its [`Rank`];
//! - asks [`Line::may_begin`] until the answer is [`May::Go`], again after the
//!   time that [`May::Wait`] names and whenever the line changed, and begins
//!   only what [`Line::begin`] took;
//! - gives the place back with [`Line::leave`], whether the request ended or
//!   never began: a paused or cancelled job does not stand in the line;
//! - tells [`Line::put_off`] when the homeserver asked for a pause, and hands
//!   [`Line::until_ms`] to [`gate`](crate::tasks::gate) before each request of a
//!   step that keeps its place for several.
//!
//! A place is a number. Whom or what a request is about stays in the shell.
use vstd::prelude::*;

use crate::tasks::put_off;
#[cfg(verus_only)]
use crate::tasks::{PutOff, spec_put_off};

verus! {

/// TQ-3. Whether a place counts against the width: its request is under way,
/// and nobody awaits it on screen.
pub closed spec fn spec_counts(place: Place) -> bool {
    place.begun && !(place.rank is Awaited)
}

/// TQ-3. How many of the first `n` places count against the width.
pub closed spec fn spec_counted(places: Seq<Place>, n: int) -> nat
    decreases n,
{
    if n <= 0 || n > places.len() {
        0
    } else {
        spec_counted(places, n - 1) + if spec_counts(places[n - 1]) {
            1nat
        } else {
            0nat
        }
    }
}

/// TQ-3. How many requests that were asked for or go on behind are under way.
pub open spec fn spec_under_way(line: LineModel) -> nat {
    spec_counted(line.places, line.places.len() as int)
}

/// TQ-4. Whether one place goes before another of those that wait.
pub closed spec fn spec_before(one: Place, other: Place) -> bool {
    match (one.rank, other.rank) {
        (Rank::Asked, Rank::Behind) => true,
        (Rank::Behind, Rank::Asked) => false,
        _ => one.ticket < other.ticket,
    }
}

/// TQ-3 to TQ-5. Whether something has to end, to begin or to leave before the
/// request at a place may begin.
pub closed spec fn spec_stands(line: LineModel, me: Place) -> bool {
    ||| spec_under_way(line) >= line.width
    ||| exists|other: Place| #[trigger]
        line.places.contains(other) && !other.begun && spec_before(other, me)
    ||| me.rank is Behind && exists|other: Place| #[trigger]
        line.places.contains(other) && !(other.rank is Behind)
}

/// TQ-5. When the quiet half second ends that began at a time. One past the end
/// of the clock ends there.
pub closed spec fn spec_quiet_end(left_ms: u64) -> int {
    if left_ms + QUIET_MS > u64::MAX {
        u64::MAX as int
    } else {
        left_ms + QUIET_MS
    }
}

/// TQ-5 and TQ-6. The first moment from `now_ms` on in which neither the
/// homeserver's pause nor, for what goes on behind, the quiet half second holds
/// a rank back.
pub closed spec fn spec_opens(line: LineModel, rank: Rank, now_ms: int) -> int {
    let paused = match line.until_ms {
        Some(until_ms) if until_ms > now_ms => until_ms as int,
        _ => now_ms,
    };
    match line.left_ms {
        Some(left_ms) if rank is Behind && left_ms <= paused < spec_quiet_end(
            left_ms,
        ) => spec_quiet_end(left_ms),
        _ => paused,
    }
}

/// TQ-7. What the request at a place that waits is told.
pub closed spec fn spec_answer(line: LineModel, me: Place, now_ms: int) -> May {
    let opens = spec_opens(line, me.rank, now_ms);
    if spec_stands(line, me) {
        May::Stand
    } else if opens > now_ms {
        May::Wait((opens - now_ms) as u64)
    } else {
        May::Go
    }
}

/// TQ-7. What a ticket is told.
pub closed spec fn spec_may_begin(line: LineModel, ticket: u64, now_ms: int) -> May {
    let asked = Place { ticket, rank: Rank::Asked, begun: false };
    let behind = Place { ticket, rank: Rank::Behind, begun: false };
    if line.places.contains(asked) {
        spec_answer(line, asked, now_ms)
    } else if line.places.contains(behind) {
        spec_answer(line, behind, now_ms)
    } else {
        May::Gone
    }
}

/// TQ-7, in other words: what each answer to a ticket says of the places and of
/// the clock. It names none of the functions above but the number of those under
/// way.
pub open spec fn spec_says(line: LineModel, ticket: u64, now_ms: int, may: May) -> bool {
    // Gone: no place with this ticket waits.
    &&& may is Gone <==> forall|i: int|
        0 <= i < line.places.len() && (#[trigger] line.places[i]).ticket == ticket
            ==> line.places[i].begun
    &&& forall|i: int|
        0 <= i < line.places.len() && (#[trigger] line.places[i]).ticket == ticket
            && !line.places[i].begun ==> match line.places[i].rank {
            // Nobody waits for what is awaited.
            Rank::Awaited => false,
            Rank::Asked => {
                // No command that stands longer waits, and there is room.
                &&& !(may is Stand) <==> spec_under_way(line) < line.width && forall|j: int|
                    0 <= j < line.places.len() && (#[trigger] line.places[j]).rank is Asked
                        && !line.places[j].begun ==> ticket
                        <= line.places[j].ticket
                    // The homeserver's pause alone makes it wait.
                &&& may is Go ==> line.until_ms is None || line.until_ms->0 <= now_ms
                &&& may matches May::Wait(ms) ==> ms > 0 && line.until_ms is Some && now_ms + ms
                    == line.until_ms->0
            },
            Rank::Behind => {
                // Nothing awaited and nothing asked for is there at all, waiting
                // or under way, and nothing behind stands longer.
                &&& !(may is Stand) <==> spec_under_way(line) < line.width && forall|j: int|
                    0 <= j < line.places.len() ==> (#[trigger] line.places[j]).rank is Behind && (
                    line.places[j].begun || ticket <= line.places[j].ticket)
                &&& may is Go ==> {
                    &&& line.until_ms is None || line.until_ms->0 <= now_ms
                    &&& line.left_ms is None || now_ms < line.left_ms->0 || now_ms
                        >= line.left_ms->0 + 500 || now_ms >= u64::MAX
                }
                &&& may matches May::Wait(ms) ==> ms > 0 && {
                    ||| line.until_ms is Some && now_ms + ms == line.until_ms->0
                    ||| line.left_ms is Some && now_ms + ms == line.left_ms->0 + 500
                    ||| line.left_ms is Some && now_ms + ms == u64::MAX && line.left_ms->0 + 500
                        > u64::MAX
                }
            },
        }
}

/// TQ-1. Whether a ticket has a place, waiting or under way.
pub closed spec fn spec_is_there(places: Seq<Place>, ticket: u64) -> bool {
    exists|i: int| 0 <= i < places.len() && (#[trigger] places[i]).ticket == ticket
}

/// TQ-1. Which place has a ticket, where one does.
pub closed spec fn spec_at(places: Seq<Place>, ticket: u64) -> int {
    choose|i: int| 0 <= i < places.len() && (#[trigger] places[i]).ticket == ticket
}

/// TQ-6. Until when the line is paused after the homeserver asked for a pause.
pub closed spec fn spec_paused_until(
    now_ms: u64,
    before: Option<u64>,
    asked_ms: Option<u64>,
) -> u64 {
    let asked = match asked_ms {
        None => 5_000int,
        Some(ms) if ms < 100 => 100,
        Some(ms) if ms > 3_600_000 => 3_600_000,
        Some(ms) => ms as int,
    };
    let own = if now_ms + asked > u64::MAX {
        u64::MAX
    } else {
        (now_ms + asked) as u64
    };
    match before {
        Some(until_ms) if until_ms > own => until_ms,
        _ => own,
    }
}

/// What can happen to a line.
pub ghost enum Act {
    /// [`Line::stand`].
    Stand(Rank),
    /// [`Line::begin`], with the ticket and the time.
    Begin(u64, u64),
    /// [`Line::leave`], with the ticket and the time.
    Leave(u64, u64),
    /// [`Line::put_off`], with the time and how long the homeserver asked for.
    PutOff(u64, Option<u64>),
}

/// TQ-1 to TQ-8. How a line is once something happened to it.
pub closed spec fn spec_after(line: LineModel, act: Act) -> LineModel {
    match act {
        Act::Stand(rank) => if line.next_ticket == u64::MAX {
            line
        } else {
            LineModel {
                next_ticket: (line.next_ticket + 1) as u64,
                places: line.places.push(
                    Place { ticket: line.next_ticket, rank, begun: rank is Awaited },
                ),
                ..line
            }
        },
        Act::Begin(ticket, now_ms) => if spec_may_begin(line, ticket, now_ms as int) is Go {
            let at = spec_at(line.places, ticket);
            LineModel {
                places: line.places.update(at, Place { begun: true, ..line.places[at] }),
                ..line
            }
        } else {
            line
        },
        Act::Leave(ticket, now_ms) => if spec_is_there(line.places, ticket) {
            let at = spec_at(line.places, ticket);
            LineModel {
                places: line.places.remove(at),
                left_ms: if line.places[at].rank is Behind {
                    line.left_ms
                } else {
                    Some(now_ms)
                },
                ..line
            }
        } else {
            line
        },
        Act::PutOff(now_ms, asked_ms) => LineModel {
            until_ms: Some(spec_paused_until(now_ms, line.until_ms, asked_ms)),
            ..line
        },
    }
}

/// How a line is once several things happened to it, one after the other.
pub closed spec fn spec_run(line: LineModel, acts: Seq<Act>) -> LineModel
    decreases acts.len(),
{
    if acts.len() == 0 {
        line
    } else {
        spec_after(spec_run(line, acts.drop_last()), acts.last())
    }
}

/// A line in which nobody stands and nothing happened yet.
pub open spec fn spec_new(width: nat) -> LineModel {
    LineModel {
        width: if width == 0 {
            1
        } else {
            width
        },
        next_ticket: 0,
        places: Seq::empty(),
        until_ms: None,
        left_ms: None,
    }
}

/// TQ-1 to TQ-3. What holds of a line whatever happened to it: the places stand
/// by their tickets, no ticket is still to be given, nobody waits for what is
/// awaited, and no more than the width is under way.
pub closed spec fn spec_holds(line: LineModel) -> bool {
    &&& line.width >= 1
    &&& forall|i: int, j: int|
        #![trigger line.places[i], line.places[j]]
        0 <= i < j < line.places.len() ==> line.places[i].ticket < line.places[j].ticket
    &&& forall|i: int|
        0 <= i < line.places.len() ==> (#[trigger] line.places[i]).ticket < line.next_ticket
    &&& forall|i: int|
        0 <= i < line.places.len() && (#[trigger] line.places[i]).rank is Awaited
            ==> line.places[i].begun
    &&& spec_under_way(line) <= line.width
}

/// How long nothing awaited and nothing asked for may have been in the line
/// before something behind begins, in milliseconds (D1361). It keeps a fetch
/// from slipping in between two steps of a command.
pub const QUIET_MS: u64 = 500;

/// For whom a request goes out (D1361).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Rank {
    /// The user waits for it on screen: opening a room, older messages, a
    /// search. It never stands in the line.
    Awaited,
    /// A step of a command on many people, rooms, settings or messages.
    Asked,
    /// What Kyubi does by itself, such as fetching old messages.
    Behind,
}

/// What a ticket is told ([`Line::may_begin`]).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum May {
    /// It may begin now, with [`Line::begin`].
    Go,
    /// Not before this many milliseconds have passed, never 0: the homeserver
    /// asked for a pause, or the quiet half second is not over. If nothing
    /// changes, the answer is [`May::Go`] then.
    Wait(u64),
    /// Not before something in the line ends, begins or leaves.
    Stand,
    /// No such ticket waits: it was never given, has left or is under way.
    Gone,
}

/// A place in the line.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Place {
    /// Its number.
    pub ticket: u64,
    /// For whom its request goes out.
    pub rank: Rank,
    /// Whether the request is under way. If not, it waits.
    pub begun: bool,
}

/// A line, as the specification reads it.
pub ghost struct LineModel {
    /// How many requests that were asked for or go on behind are under way at
    /// most.
    pub width: nat,
    /// The ticket that is given next. `u64::MAX` is never given.
    pub next_ticket: u64,
    /// Who waits and what is under way, in the order in which they stood.
    pub places: Seq<Place>,
    /// Until when the homeserver's pause lasts, if it ever asked for one.
    pub until_ms: Option<u64>,
    /// When something awaited or asked for last left the line, if any did.
    pub left_ms: Option<u64>,
}

/// The line of one account, for its requests or for its files: who waits, what
/// is under way, and until when the homeserver asked for a pause. Its fields are
/// private, so nothing is under way in it that did not wait for its turn, but
/// for what is awaited.
pub struct Line {
    width: usize,
    next_ticket: u64,
    places: Vec<Place>,
    until_ms: Option<u64>,
    left_ms: Option<u64>,
}

impl View for Line {
    type V = LineModel;

    closed spec fn view(&self) -> LineModel {
        LineModel {
            width: self.width as nat,
            next_ticket: self.next_ticket,
            places: self.places@,
            until_ms: self.until_ms,
            left_ms: self.left_ms,
        }
    }
}

impl Line {
    /// TQ-1 to TQ-3. What holds of a line whatever happened to it.
    #[verifier::type_invariant]
    spec fn holds(self) -> bool {
        spec_holds(self@)
    }

    /// A line in which nobody stands, for so many requests at once. A width of 0
    /// is taken for 1.
    ///
    /// - TQ-3: the width is that of all that was asked for and goes on behind,
    ///   together.
    /// - TQ-10: the function has no precondition and never panics.
    pub fn new(width: usize) -> (line: Line)
        ensures
            line@ == spec_new(width as nat),
            width == 0 ==> line@.width == 1,
            width > 0 ==> line@.width == width,
            line@.places.len() == 0,
            line@.until_ms is None,
            line@.left_ms is None,
    {
        let width = if width == 0 {
            1
        } else {
            width
        };
        Line { width, next_ticket: 0, places: Vec::new(), until_ms: None, left_ms: None }
    }

    /// Takes a place at the end of the line, and says its ticket.
    ///
    /// - TQ-1: the ticket is higher than every one given before. There is none
    ///   once 2^64 - 1 were given, and then nothing changes.
    /// - TQ-2: what is awaited is under way at once, whatever else is and
    ///   whatever pause the homeserver asked for. Its ticket is only for
    ///   [`Line::leave`]; without one it goes out all the same.
    /// - TQ-10: the function has no precondition and never panics.
    pub fn stand(&mut self, rank: Rank) -> (ticket: Option<u64>)
        ensures
            final(self)@ == spec_after(old(self)@, Act::Stand(rank)),
            ticket is None <==> old(self)@.next_ticket == u64::MAX,
            ticket is None ==> final(self)@ == old(self)@,
            ticket matches Some(ticket) ==> {
                &&& ticket == old(self)@.next_ticket
                &&& ticket < final(self)@.next_ticket
                &&& forall|i: int|
                    0 <= i < old(self)@.places.len() ==> (#[trigger] old(self)@.places[i]).ticket
                        < ticket
                &&& final(self)@.places == old(self)@.places.push(
                    Place { ticket, rank, begun: rank is Awaited },
                )
            },
            final(self)@.width == old(self)@.width,
            final(self)@.until_ms == old(self)@.until_ms,
            final(self)@.left_ms == old(self)@.left_ms,
    {
        proof {
            use_type_invariant(&*self);
            lemma_what_holds_goes_on(self@, Act::Stand(rank));
        }
        if self.next_ticket == u64::MAX {
            return None;
        }
        let ticket = self.next_ticket;
        let mut places = self.take_places();
        places.push(Place { ticket, rank, begun: matches!(rank, Rank::Awaited) });
        self.next_ticket = ticket + 1;
        self.places = places;
        Some(ticket)
    }

    /// Takes the places out, to change them and put them back: what holds of a
    /// line holds of one without places, too.
    fn take_places(&mut self) -> (places: Vec<Place>)
        ensures
            places@ == old(self)@.places,
            final(self)@ == (LineModel { places: Seq::empty(), ..old(self)@ }),
    {
        proof {
            use_type_invariant(&*self);
        }
        let mut places: Vec<Place> = Vec::new();
        core::mem::swap(&mut places, &mut self.places);
        places
    }

    /// Where the place of a ticket is, if it has one.
    fn find(&self, ticket: u64) -> (at: Option<usize>)
        ensures
            at is Some <==> spec_is_there(self@.places, ticket),
            at matches Some(at) ==> {
                &&& at < self@.places.len()
                &&& self@.places[at as int].ticket == ticket
                &&& spec_at(self@.places, ticket) == at
            },
    {
        let mut at = 0;
        while at < self.places.len()
            invariant
                at <= self@.places.len(),
                forall|i: int| 0 <= i < at ==> (#[trigger] self@.places[i]).ticket != ticket,
            decreases self@.places.len() - at,
        {
            if self.places[at].ticket == ticket {
                proof {
                    use_type_invariant(self);
                }
                return Some(at);
            }
            at += 1;
        }
        None
    }

    /// Whether something has to end, to begin or to leave before the request at
    /// a place may begin.
    fn stands(&self, at: usize) -> (stands: bool)
        requires
            at < self@.places.len(),
        ensures
            stands == spec_stands(self@, self@.places[at as int]),
    {
        let me = self.places[at];
        let mut under_way: usize = 0;
        let mut held_up = false;
        let mut i = 0;
        while i < self.places.len()
            invariant
                i <= self@.places.len(),
                under_way <= i,
                under_way == spec_counted(self@.places, i as int),
                held_up <==> exists|j: int|
                    0 <= j < i && spec_holds_up(#[trigger] self@.places[j], me),
            decreases self@.places.len() - i,
        {
            let other = self.places[i];
            if other.begun && !matches!(other.rank, Rank::Awaited) {
                under_way += 1;
            }
            if holds_up(other, me) {
                held_up = true;
            }
            i += 1;
        }
        proof {
            lemma_held_up_by_a_place(self@, me);
        }
        under_way >= self.width || held_up
    }

    /// The first moment from `now_ms` on in which no time holds a rank back.
    fn opens(&self, rank: Rank, now_ms: u64) -> (opens_ms: u64)
        ensures
            opens_ms == spec_opens(self@, rank, now_ms as int),
    {
        let paused_ms = match self.until_ms {
            Some(until_ms) if until_ms > now_ms => until_ms,
            _ => now_ms,
        };
        match self.left_ms {
            Some(left_ms) if matches!(rank, Rank::Behind) && left_ms <= paused_ms => {
                let quiet_end_ms = left_ms.saturating_add(QUIET_MS);
                if quiet_end_ms > paused_ms {
                    quiet_end_ms
                } else {
                    paused_ms
                }
            },
            _ => paused_ms,
        }
    }

    /// Whether the request of a ticket may begin now, asked again after the time
    /// [`May::Wait`] names and whenever the line changed.
    ///
    /// - TQ-7: [`May::Gone`] where no such ticket waits, [`May::Stand`] where
    ///   something else has to end, begin or leave first, [`May::Wait`] where
    ///   only time has to pass, and else [`May::Go`].
    /// - TQ-3: none goes while as many as the width are under way.
    /// - TQ-4: what was asked for goes before what goes on behind, and of one
    ///   rank the one that stands longest.
    /// - TQ-5: what goes on behind goes only where nothing awaited and nothing
    ///   asked for waits or is under way, nor was within the last half second.
    /// - TQ-6: while the homeserver's pause lasts, none goes.
    /// - TQ-10: the function has no precondition and never panics, whatever the
    ///   ticket and the time.
    pub fn may_begin(&self, ticket: u64, now_ms: u64) -> (may: May)
        ensures
            may == spec_may_begin(self@, ticket, now_ms as int),
            spec_says(self@, ticket, now_ms as int, may),
    {
        proof {
            use_type_invariant(self);
            lemma_tq7_the_answers_in_words(self@, ticket, now_ms);
        }
        match self.find(ticket) {
            None => May::Gone,
            Some(at) => {
                let me = self.places[at];
                if me.begun {
                    May::Gone
                } else if self.stands(at) {
                    May::Stand
                } else {
                    let opens_ms = self.opens(me.rank, now_ms);
                    if opens_ms > now_ms {
                        May::Wait(opens_ms - now_ms)
                    } else {
                        May::Go
                    }
                }
            },
        }
    }

    /// Begins the request of a ticket, and says whether it may. Only then does it
    /// go out.
    ///
    /// - TQ-7: exactly where [`Line::may_begin`] says [`May::Go`]. The ticket
    ///   keeps its place and is under way; nothing else changes. Where it may
    ///   not, nothing changes at all.
    /// - TQ-10: the function has no precondition and never panics, whatever the
    ///   ticket and the time.
    pub fn begin(&mut self, ticket: u64, now_ms: u64) -> (began: bool)
        ensures
            began <==> spec_may_begin(old(self)@, ticket, now_ms as int) is Go,
            final(self)@ == spec_after(old(self)@, Act::Begin(ticket, now_ms)),
            // Each place, by itself.
            final(self)@.places.len() == old(self)@.places.len(),
            forall|i: int|
                0 <= i < old(self)@.places.len() ==> {
                    let was = old(self)@.places[i];
                    let is = #[trigger] final(self)@.places[i];
                    &&& is.ticket == was.ticket
                    &&& is.rank == was.rank
                    &&& is.begun <==> was.begun || (began && was.ticket == ticket)
                },
            !began ==> final(self)@ == old(self)@,
            final(self)@.width == old(self)@.width,
            final(self)@.next_ticket == old(self)@.next_ticket,
            final(self)@.until_ms == old(self)@.until_ms,
            final(self)@.left_ms == old(self)@.left_ms,
    {
        proof {
            use_type_invariant(&*self);
            lemma_what_holds_goes_on(self@, Act::Begin(ticket, now_ms));
        }
        match self.find(ticket) {
            Some(at) if matches!(self.may_begin(ticket, now_ms), May::Go) => {
                let mut places = self.take_places();
                let place = places[at];
                places.set(at, Place { begun: true, ..place });
                self.places = places;
                true
            },
            _ => false,
        }
    }

    /// Gives the place of a ticket back: its request ended, or it never began
    /// because its job was paused, cancelled or cut off.
    ///
    /// - TQ-8: the place is gone, and the others keep their order. A ticket that
    ///   has none changes nothing.
    /// - TQ-5: of what was awaited or asked for the time is noted, whether it was
    ///   under way or waited. Of what goes on behind it is not.
    /// - TQ-10: the function has no precondition and never panics, whatever the
    ///   ticket and the time.
    pub fn leave(&mut self, ticket: u64, now_ms: u64)
        ensures
            final(self)@ == spec_after(old(self)@, Act::Leave(ticket, now_ms)),
            // Who is there then.
            forall|place: Place| #[trigger]
                final(self)@.places.contains(place) <==> old(self)@.places.contains(place)
                    && place.ticket != ticket,
            // What is noted.
            (exists|i: int|
                0 <= i < old(self)@.places.len() && (#[trigger] old(self)@.places[i]).ticket
                    == ticket && (old(self)@.places[i].rank is Awaited || old(
                    self,
                )@.places[i].rank is Asked)) ==> final(self)@.left_ms == Some(now_ms),
            (forall|i: int|
                0 <= i < old(self)@.places.len() && (#[trigger] old(self)@.places[i]).ticket
                    == ticket ==> old(self)@.places[i].rank is Behind) ==> final(self)@.left_ms
                == old(self)@.left_ms,
            final(self)@.width == old(self)@.width,
            final(self)@.next_ticket == old(self)@.next_ticket,
            final(self)@.until_ms == old(self)@.until_ms,
    {
        proof {
            use_type_invariant(&*self);
            lemma_what_holds_goes_on(self@, Act::Leave(ticket, now_ms));
            lemma_tq8_leaving_in_words(self@, ticket, now_ms);
        }
        if let Some(at) = self.find(ticket) {
            let mut places = self.take_places();
            let place = places.remove(at);
            self.places = places;
            if !matches!(place.rank, Rank::Behind) {
                self.left_ms = Some(now_ms);
            }
        }
    }

    /// The homeserver put a request off, and says for how long if it named a
    /// time. Says whether that step is sent again, where it was put off `had`
    /// times before.
    ///
    /// - TQ-6: nothing that was asked for or goes on behind begins until the
    ///   pause is over that [`crate::tasks::put_off`] gives it (BT-18), and never
    ///   sooner than it could before. No place changes: a step that is sent again
    ///   keeps its place or stands anew, as the shell has it.
    /// - TQ-10: the function has no precondition and never panics. A sum past the
    ///   end of the clock is its end.
    pub fn put_off(&mut self, now_ms: u64, asked_ms: Option<u64>, had: u32) -> (again: bool)
        ensures
            final(self)@ == spec_after(old(self)@, Act::PutOff(now_ms, asked_ms)),
            // The pause that every bulk request gets.
            final(self)@.until_ms is Some,
            spec_put_off(now_ms, old(self)@.until_ms, asked_ms, had) == (PutOff {
                until_ms: final(self)@.until_ms->0,
                again,
            }),
            old(self)@.until_ms is Some ==> final(self)@.until_ms->0 >= old(self)@.until_ms->0,
            // Five times, and for an hour at most.
            again <==> had < 5 && (asked_ms is None || asked_ms->0 <= 3_600_000),
            final(self)@.width == old(self)@.width,
            final(self)@.next_ticket == old(self)@.next_ticket,
            final(self)@.places == old(self)@.places,
            final(self)@.left_ms == old(self)@.left_ms,
    {
        proof {
            use_type_invariant(&*self);
        }
        let put = put_off(now_ms, self.until_ms, asked_ms, had);
        self.until_ms = Some(put.until_ms);
        put.again
    }

    /// Until when the homeserver's pause lasts, or none where it never asked for
    /// one: for [`gate`](crate::tasks::gate), and for the view, which counts
    /// down. It may have passed.
    ///
    /// - TQ-6: the time [`Line::put_off`] set last.
    /// - TQ-10: the function has no precondition and never panics.
    pub fn until_ms(&self) -> (until_ms: Option<u64>)
        ensures
            until_ms == self@.until_ms,
    {
        self.until_ms
    }
}

/// TQ-4 and TQ-5. Whether another place is enough to keep one that waits from
/// beginning.
spec fn spec_holds_up(other: Place, me: Place) -> bool {
    ||| !other.begun && spec_before(other, me)
    ||| me.rank is Behind && !(other.rank is Behind)
}

/// Whether another place is enough to keep one that waits from beginning.
fn holds_up(other: Place, me: Place) -> (holds_up: bool)
    ensures
        holds_up == spec_holds_up(other, me),
{
    let before = match (other.rank, me.rank) {
        (Rank::Asked, Rank::Behind) => true,
        (Rank::Behind, Rank::Asked) => false,
        _ => other.ticket < me.ticket,
    };
    let in_front = matches!(me.rank, Rank::Behind) && !matches!(other.rank, Rank::Behind);
    (!other.begun && before) || in_front
}

/// What stands in the way of a place, as one loop over the places finds it.
proof fn lemma_held_up_by_a_place(line: LineModel, me: Place)
    ensures
        spec_stands(line, me) <==> spec_under_way(line) >= line.width || exists|j: int|
            0 <= j < line.places.len() && spec_holds_up(#[trigger] line.places[j], me),
{
    if exists|j: int| 0 <= j < line.places.len() && spec_holds_up(#[trigger] line.places[j], me) {
        let j = choose|j: int|
            0 <= j < line.places.len() && spec_holds_up(#[trigger] line.places[j], me);
        assert(line.places.contains(line.places[j]));
    }
    assert forall|other: Place| #[trigger]
        line.places.contains(other) && spec_holds_up(other, me) implies exists|j: int|
        0 <= j < line.places.len() && spec_holds_up(#[trigger] line.places[j], me) by {
        let j = choose|j: int| 0 <= j < line.places.len() && line.places[j] == other;
        assert(spec_holds_up(line.places[j], me));
    }
}

/// TQ-3. The count after one place more, one place changed, and one place less.
proof fn lemma_counted_same(one: Seq<Place>, other: Seq<Place>, n: int)
    requires
        0 <= n <= one.len(),
        n <= other.len(),
        forall|i: int| 0 <= i < n ==> #[trigger] one[i] == other[i],
    ensures
        spec_counted(one, n) == spec_counted(other, n),
    decreases n,
{
    if n > 0 {
        lemma_counted_same(one, other, n - 1);
        assert(one[n - 1] == other[n - 1]);
    }
}

proof fn lemma_counted_update(places: Seq<Place>, at: int, place: Place, n: int)
    requires
        0 <= at < n <= places.len(),
    ensures
        spec_counted(places.update(at, place), n) + (if spec_counts(places[at]) {
            1int
        } else {
            0
        }) == spec_counted(places, n) + (if spec_counts(place) {
            1int
        } else {
            0
        }),
    decreases n,
{
    if n - 1 == at {
        lemma_counted_same(places, places.update(at, place), n - 1);
    } else {
        lemma_counted_update(places, at, place, n - 1);
    }
}

proof fn lemma_counted_remove(places: Seq<Place>, at: int, n: int)
    requires
        0 <= at < n <= places.len(),
    ensures
        spec_counted(places.remove(at), n - 1) + (if spec_counts(places[at]) {
            1int
        } else {
            0
        }) == spec_counted(places, n),
    decreases n,
{
    if n - 1 == at {
        lemma_counted_same(places, places.remove(at), n - 1);
    } else {
        lemma_counted_remove(places, at, n - 1);
        assert(places.remove(at)[n - 2] == places[n - 1]);
    }
}

/// TQ-3. No list of places that count is longer than the count.
proof fn lemma_counted_all(places: Seq<Place>, at: Seq<int>, n: int)
    requires
        0 <= n <= places.len(),
        forall|p: int, q: int| #![trigger at[p], at[q]] 0 <= p < q < at.len() ==> at[p] < at[q],
        forall|p: int| 0 <= p < at.len() ==> 0 <= #[trigger] at[p] < n,
        forall|p: int| 0 <= p < at.len() ==> spec_counts(places[#[trigger] at[p]]),
    ensures
        at.len() <= spec_counted(places, n),
    decreases n,
{
    if at.len() > 0 {
        let last = at.last();
        assert(0 <= at[at.len() - 1] < n);
        if last == n - 1 {
            let rest = at.drop_last();
            assert forall|p: int| 0 <= p < rest.len() implies 0 <= #[trigger] rest[p] < n - 1 by {
                assert(at[p] < at[at.len() - 1]);
            }
            assert forall|p: int| 0 <= p < rest.len() implies spec_counts(
                places[#[trigger] rest[p]],
            ) by {
                assert(spec_counts(places[at[p]]));
            }
            lemma_counted_all(places, rest, n - 1);
            assert(spec_counts(places[at[at.len() - 1]]));
        } else {
            assert forall|p: int| 0 <= p < at.len() implies 0 <= #[trigger] at[p] < n - 1 by {
                if p < at.len() - 1 {
                    assert(at[p] < at[at.len() - 1]);
                }
            }
            lemma_counted_all(places, at, n - 1);
        }
    }
}

/// TQ-1. A ticket that is there has one place, which [`spec_at`] finds.
pub proof fn lemma_tq1_one_place_for_a_ticket(line: LineModel, i: int)
    requires
        spec_holds(line),
        0 <= i < line.places.len(),
    ensures
        spec_is_there(line.places, line.places[i].ticket),
        spec_at(line.places, line.places[i].ticket) == i,
{
    let ticket = line.places[i].ticket;
    let at = spec_at(line.places, ticket);
    assert(spec_is_there(line.places, ticket));
    assert(0 <= at < line.places.len() && line.places[at].ticket == ticket);
    if at < i {
        assert(line.places[at].ticket < line.places[i].ticket);
    } else if i < at {
        assert(line.places[i].ticket < line.places[at].ticket);
    }
}

/// TQ-7. What a ticket is told, by its place.
proof fn lemma_told_at(line: LineModel, i: int, now_ms: int)
    requires
        spec_holds(line),
        0 <= i < line.places.len(),
    ensures
        spec_may_begin(line, line.places[i].ticket, now_ms) == if line.places[i].begun {
            May::Gone
        } else {
            spec_answer(line, line.places[i], now_ms)
        },
{
    let me = line.places[i];
    let asked = Place { ticket: me.ticket, rank: Rank::Asked, begun: false };
    let behind = Place { ticket: me.ticket, rank: Rank::Behind, begun: false };
    lemma_tq1_one_place_for_a_ticket(line, i);
    if line.places.contains(asked) {
        let j = choose|j: int| 0 <= j < line.places.len() && line.places[j] == asked;
        lemma_tq1_one_place_for_a_ticket(line, j);
        assert(j == i);
    }
    if line.places.contains(behind) {
        let j = choose|j: int| 0 <= j < line.places.len() && line.places[j] == behind;
        lemma_tq1_one_place_for_a_ticket(line, j);
        assert(j == i);
    }
    if !me.begun {
        assert(line.places.contains(me));
        assert(!(me.rank is Awaited));
    }
}

/// TQ-7. Who is told anything but that it is gone waits at a place.
proof fn lemma_who_is_told(line: LineModel, ticket: u64, now_ms: int) -> (i: int)
    requires
        spec_holds(line),
        !(spec_may_begin(line, ticket, now_ms) is Gone),
    ensures
        0 <= i < line.places.len(),
        line.places[i].ticket == ticket,
        !line.places[i].begun,
        !(line.places[i].rank is Awaited),
        spec_may_begin(line, ticket, now_ms) == spec_answer(line, line.places[i], now_ms),
{
    let asked = Place { ticket, rank: Rank::Asked, begun: false };
    let behind = Place { ticket, rank: Rank::Behind, begun: false };
    if line.places.contains(asked) {
        choose|j: int| 0 <= j < line.places.len() && line.places[j] == asked
    } else {
        choose|j: int| 0 <= j < line.places.len() && line.places[j] == behind
    }
}

/// TQ-3 to TQ-5. What stands in the way of a place, place by place.
proof fn lemma_stands_by_places(line: LineModel, i: int)
    requires
        spec_holds(line),
        0 <= i < line.places.len(),
        !line.places[i].begun,
    ensures
        line.places[i].rank is Asked ==> (spec_stands(line, line.places[i]) <==> !(spec_under_way(
            line,
        ) < line.width && forall|j: int|
            0 <= j < line.places.len() && (#[trigger] line.places[j]).rank is Asked
                && !line.places[j].begun ==> line.places[i].ticket <= line.places[j].ticket)),
        line.places[i].rank is Behind ==> (spec_stands(line, line.places[i]) <==> !(spec_under_way(
            line,
        ) < line.width && forall|j: int|
            0 <= j < line.places.len() ==> (#[trigger] line.places[j]).rank is Behind && (
            line.places[j].begun || line.places[i].ticket <= line.places[j].ticket))),
{
    let me = line.places[i];
    assert forall|j: int| 0 <= j < line.places.len() implies line.places.contains(
        #[trigger] line.places[j],
    ) by {}
    if spec_under_way(line) < line.width && !spec_stands(line, me) {
        assert forall|j: int| 0 <= j < line.places.len() && !line.places[j].begun implies !(
        #[trigger] spec_before(line.places[j], me)) by {
            assert(line.places.contains(line.places[j]));
        }
    }
    if spec_stands(line, me) && spec_under_way(line) < line.width {
        if exists|other: Place| #[trigger]
            line.places.contains(other) && !other.begun && spec_before(other, me) {
            let other = choose|other: Place| #[trigger]
                line.places.contains(other) && !other.begun && spec_before(other, me);
            let j = choose|j: int| 0 <= j < line.places.len() && line.places[j] == other;
            assert(line.places[j] == other);
        } else {
            let other = choose|other: Place| #[trigger]
                line.places.contains(other) && !(other.rank is Behind);
            let j = choose|j: int| 0 <= j < line.places.len() && line.places[j] == other;
            assert(line.places[j] == other);
        }
    }
}

/// TQ-3 to TQ-7. What a ticket is told is what the answers say: of the places,
/// and of the clock in numbers.
pub proof fn lemma_tq7_the_answers_in_words(line: LineModel, ticket: u64, now_ms: u64)
    requires
        spec_holds(line),
    ensures
        spec_says(line, ticket, now_ms as int, spec_may_begin(line, ticket, now_ms as int)),
{
    let may = spec_may_begin(line, ticket, now_ms as int);
    assert forall|i: int|
        0 <= i < line.places.len() && (#[trigger] line.places[i]).ticket == ticket
            && !line.places[i].begun implies !(may is Gone) by {
        lemma_told_at(line, i, now_ms as int);
    }
    if !(may is Gone) {
        let i = lemma_who_is_told(line, ticket, now_ms as int);
        assert(line.places[i].ticket == ticket);
        lemma_stands_by_places(line, i);
        assert forall|k: int|
            0 <= k < line.places.len() && (#[trigger] line.places[k]).ticket == ticket implies k
            == i by {
            lemma_tq1_one_place_for_a_ticket(line, k);
            lemma_tq1_one_place_for_a_ticket(line, i);
        }
    }
}

/// TQ-1 to TQ-3. Whatever happens, what holds of a line holds after it.
pub proof fn lemma_what_holds_goes_on(line: LineModel, act: Act)
    requires
        spec_holds(line),
    ensures
        spec_holds(spec_after(line, act)),
        spec_after(line, act).width == line.width,
        spec_after(line, act).next_ticket >= line.next_ticket,
{
    let after = spec_after(line, act);
    let n = line.places.len() as int;
    match act {
        Act::Stand(rank) => {
            if line.next_ticket < u64::MAX {
                lemma_counted_same(line.places, after.places, n);
                assert(after.places[n].rank is Awaited ==> after.places[n].begun);
            }
        },
        Act::Begin(ticket, now_ms) => {
            if spec_may_begin(line, ticket, now_ms as int) is Go {
                let i = lemma_who_is_told(line, ticket, now_ms as int);
                lemma_tq1_one_place_for_a_ticket(line, i);
                lemma_counted_update(line.places, i, Place { begun: true, ..line.places[i] }, n);
            }
        },
        Act::Leave(ticket, now_ms) => {
            if spec_is_there(line.places, ticket) {
                let i = spec_at(line.places, ticket);
                assert(0 <= i < n && line.places[i].ticket == ticket);
                lemma_counted_remove(line.places, i, n);
                assert forall|j: int| 0 <= j < n - 1 implies #[trigger] after.places[j]
                    == line.places[if j < i {
                    j
                } else {
                    j + 1
                }] by {}
            }
        },
        Act::PutOff(now_ms, asked_ms) => {},
    }
}

/// TQ-1 to TQ-3. What holds of a line holds after everything that may happen to
/// it.
pub proof fn lemma_what_holds_always(line: LineModel, acts: Seq<Act>)
    requires
        spec_holds(line),
    ensures
        spec_holds(spec_run(line, acts)),
        spec_run(line, acts).width == line.width,
        spec_run(line, acts).next_ticket >= line.next_ticket,
    decreases acts.len(),
{
    if acts.len() > 0 {
        lemma_what_holds_always(line, acts.drop_last());
        lemma_what_holds_goes_on(spec_run(line, acts.drop_last()), acts.last());
    }
}

/// A new line holds what every line does.
pub proof fn lemma_a_new_line_holds(width: nat)
    ensures
        spec_holds(spec_new(width)),
{
}

/// TQ-1. The ticket of a place that is taken, whatever happened since another
/// was given, is higher than that one; and a ticket that left never comes back.
pub proof fn lemma_tq1_tickets_rise(line: LineModel, one: Rank, acts: Seq<Act>, other: Rank)
    requires
        spec_holds(line),
        line.next_ticket < u64::MAX,
        spec_run(spec_after(line, Act::Stand(one)), acts).next_ticket < u64::MAX,
    ensures
        ({
            let first = spec_after(line, Act::Stand(one));
            let later = spec_run(first, acts);
            let second = spec_after(later, Act::Stand(other));
            first.places.last().ticket < second.places.last().ticket
        }),
{
    let first = spec_after(line, Act::Stand(one));
    lemma_what_holds_goes_on(line, Act::Stand(one));
    lemma_what_holds_always(first, acts);
}

/// TQ-1, in values: a ticket that left stays gone, whatever happens.
pub proof fn lemma_tq1_who_left_stays_away(line: LineModel, ticket: u64, acts: Seq<Act>)
    requires
        spec_holds(line),
        ticket < line.next_ticket,
        !spec_is_there(line.places, ticket),
    ensures
        !spec_is_there(spec_run(line, acts).places, ticket),
        forall|now_ms: int| #[trigger] spec_may_begin(spec_run(line, acts), ticket, now_ms) is Gone,
    decreases acts.len(),
{
    let after = spec_run(line, acts);
    lemma_what_holds_always(line, acts);
    if acts.len() > 0 {
        let before = spec_run(line, acts.drop_last());
        lemma_what_holds_always(line, acts.drop_last());
        lemma_tq1_who_left_stays_away(line, ticket, acts.drop_last());
        if spec_is_there(after.places, ticket) {
            let j = spec_at(after.places, ticket);
            assert(0 <= j < after.places.len() && after.places[j].ticket == ticket);
            let n = before.places.len() as int;
            match acts.last() {
                Act::Stand(_) => {
                    if j < n {
                        assert(before.places[j].ticket == ticket);
                    }
                },
                Act::Begin(other, now_ms) => {
                    if spec_may_begin(before, other, now_ms as int) is Go {
                        let i = lemma_who_is_told(before, other, now_ms as int);
                        lemma_tq1_one_place_for_a_ticket(before, i);
                        assert(before.places[j].ticket == ticket);
                    }
                },
                Act::Leave(other, _) => {
                    if spec_is_there(before.places, other) {
                        let i = spec_at(before.places, other);
                        assert(0 <= i < n && before.places[i].ticket == other);
                        if j < i {
                            assert(before.places[j].ticket == ticket);
                        } else {
                            assert(before.places[j + 1].ticket == ticket);
                        }
                    }
                },
                Act::PutOff(_, _) => {},
            }
            assert(false);
        }
    }
    assert forall|now_ms: int| #[trigger] spec_may_begin(after, ticket, now_ms) is Gone by {
        if !(spec_may_begin(after, ticket, now_ms) is Gone) {
            let i = lemma_who_is_told(after, ticket, now_ms);
            assert(after.places[i].ticket == ticket);
        }
    }
}

/// TQ-2. What is awaited is under way at once in every line, full or paused, and
/// neither its coming nor its going changes what a command is told.
pub proof fn lemma_tq2_awaited_goes_at_once_and_holds_up_no_command(
    line: LineModel,
    i: int,
    gone_ms: u64,
    now_ms: u64,
)
    requires
        spec_holds(line),
        line.next_ticket < u64::MAX,
        0 <= i < line.places.len(),
        line.places[i].rank is Asked,
    ensures
        ({
            let ticket = line.places[i].ticket;
            let came = spec_after(line, Act::Stand(Rank::Awaited));
            let went = spec_after(came, Act::Leave(line.next_ticket, gone_ms));
            &&& came.places.last() == (Place {
                ticket: line.next_ticket,
                rank: Rank::Awaited,
                begun: true,
            })
            &&& spec_under_way(came) == spec_under_way(line)
            &&& spec_may_begin(came, ticket, now_ms as int) == spec_may_begin(
                line,
                ticket,
                now_ms as int,
            )
            &&& went.places == line.places
            &&& spec_may_begin(went, ticket, now_ms as int) == spec_may_begin(
                line,
                ticket,
                now_ms as int,
            )
        }),
{
    let me = line.places[i];
    let came = spec_after(line, Act::Stand(Rank::Awaited));
    let went = spec_after(came, Act::Leave(line.next_ticket, gone_ms));
    let n = line.places.len() as int;
    lemma_what_holds_goes_on(line, Act::Stand(Rank::Awaited));
    lemma_what_holds_goes_on(came, Act::Leave(line.next_ticket, gone_ms));
    lemma_counted_same(line.places, came.places, n);
    assert(came.places[n].ticket == line.next_ticket);
    lemma_tq1_one_place_for_a_ticket(came, n);
    assert(went.places =~= line.places);
    assert(came.places[i] == me);
    lemma_told_at(line, i, now_ms as int);
    lemma_told_at(came, i, now_ms as int);
    lemma_told_at(went, i, now_ms as int);
    if !me.begun {
        lemma_stands_by_places(line, i);
        lemma_stands_by_places(came, i);
        lemma_stands_by_places(went, i);
        assert forall|j: int| 0 <= j < n implies #[trigger] came.places[j] == line.places[j] by {}
        assert forall|j: int| 0 <= j < n implies #[trigger] line.places[j] == came.places[j] by {}
        assert(spec_stands(line, me) == spec_stands(came, me));
    }
}

/// TQ-3. Whatever happened to a line since it was made: of all that is under way
/// in it and not awaited, no list is longer than the width, or than one where
/// the width was none.
pub proof fn lemma_tq3_never_more_than_the_width(width: nat, acts: Seq<Act>, at: Seq<int>)
    requires
        ({
            let places = spec_run(spec_new(width), acts).places;
            &&& forall|p: int, q: int|
                #![trigger at[p], at[q]]
                0 <= p < q < at.len() ==> at[p] < at[q]
            &&& forall|p: int|
                0 <= p < at.len() ==> {
                    &&& 0 <= #[trigger] at[p] < places.len()
                    &&& places[at[p]].begun
                    &&& places[at[p]].rank is Asked || places[at[p]].rank is Behind
                }
        }),
    ensures
        at.len() <= width || at.len() <= 1,
{
    let line = spec_run(spec_new(width), acts);
    lemma_a_new_line_holds(width);
    lemma_what_holds_always(spec_new(width), acts);
    lemma_counted_all(line.places, at, line.places.len() as int);
}

/// TQ-4. While a command waits, no other that stood later begins, and nothing
/// behind does, whenever that one stood; while something behind waits, nothing
/// behind that stood later begins.
pub proof fn lemma_tq4_nobody_goes_past(line: LineModel, i: int, j: int, now_ms: u64)
    requires
        spec_holds(line),
        0 <= i < line.places.len(),
        0 <= j < line.places.len(),
        !line.places[i].begun,
    ensures
        line.places[i].rank is Asked && line.places[j].rank is Asked && i < j ==> !(spec_may_begin(
            line,
            line.places[j].ticket,
            now_ms as int,
        ) is Go),
        line.places[i].rank is Asked && line.places[j].rank is Behind ==> !(spec_may_begin(
            line,
            line.places[j].ticket,
            now_ms as int,
        ) is Go),
        line.places[i].rank is Behind && line.places[j].rank is Behind && i < j ==> !(
        spec_may_begin(line, line.places[j].ticket, now_ms as int) is Go),
{
    lemma_told_at(line, j, now_ms as int);
    if !line.places[j].begun {
        lemma_stands_by_places(line, j);
    }
    if i < j {
        assert(line.places[i].ticket < line.places[j].ticket);
    }
}

/// A place, written short for the lemmas in values.
pub open spec fn spec_place(ticket: u64, rank: Rank, begun: bool) -> Place {
    Place { ticket, rank, begun }
}

/// What a place is told, for the lemmas in values: from a line whose places are
/// written out.
proof fn lemma_value(line: LineModel, i: int)
    requires
        0 <= i < line.places.len(),
        forall|k: int, l: int|
            #![trigger line.places[k], line.places[l]]
            0 <= k < l < line.places.len() ==> line.places[k].ticket < line.places[l].ticket,
        forall|k: int|
            0 <= k < line.places.len() && (#[trigger] line.places[k]).rank is Awaited
                ==> line.places[k].begun,
    ensures
        spec_at(line.places, line.places[i].ticket) == i,
        spec_is_there(line.places, line.places[i].ticket),
        forall|now_ms: int| #[trigger]
            spec_may_begin(line, line.places[i].ticket, now_ms) == if line.places[i].begun {
                May::Gone
            } else {
                spec_answer(line, line.places[i], now_ms)
            },
{
    let me = line.places[i];
    let ticket = me.ticket;
    assert(line.places[i].ticket == ticket);
    let at = spec_at(line.places, ticket);
    assert(0 <= at < line.places.len() && line.places[at].ticket == ticket);
    if at < i {
        assert(line.places[at].ticket < line.places[i].ticket);
    } else if i < at {
        assert(line.places[i].ticket < line.places[at].ticket);
    }
    assert forall|place: Place| #[trigger]
        line.places.contains(place) && place.ticket == ticket implies place == me by {
        let j = choose|j: int| 0 <= j < line.places.len() && line.places[j] == place;
        if j < i {
            assert(line.places[j].ticket < line.places[i].ticket);
        } else if i < j {
            assert(line.places[i].ticket < line.places[j].ticket);
        }
    }
    assert(line.places.contains(me));
}

/// What a line is once somebody stood, for the lemmas in values.
proof fn lemma_stood(line: LineModel, rank: Rank)
    requires
        line.next_ticket < u64::MAX,
    ensures
        spec_after(line, Act::Stand(rank)) == (LineModel {
            next_ticket: (line.next_ticket + 1) as u64,
            places: line.places.push(spec_place(line.next_ticket, rank, rank is Awaited)),
            ..line
        }),
{
}

/// What a line is once the request at a place began.
proof fn lemma_began(line: LineModel, i: int, now_ms: u64)
    requires
        0 <= i < line.places.len(),
        spec_at(line.places, line.places[i].ticket) == i,
        spec_may_begin(line, line.places[i].ticket, now_ms as int) is Go,
    ensures
        spec_after(line, Act::Begin(line.places[i].ticket, now_ms)) == (LineModel {
            places: line.places.update(
                i,
                spec_place(line.places[i].ticket, line.places[i].rank, true),
            ),
            ..line
        }),
{
}

/// What a line is once what was asked for at a place has left.
proof fn lemma_left(line: LineModel, i: int, now_ms: u64)
    requires
        0 <= i < line.places.len(),
        line.places[i].rank is Asked,
        spec_at(line.places, line.places[i].ticket) == i,
    ensures
        spec_after(line, Act::Leave(line.places[i].ticket, now_ms)) == (LineModel {
            places: line.places.remove(i),
            left_ms: Some(now_ms),
            ..line
        }),
{
    assert(line.places[i].ticket == line.places[i].ticket);
    assert(spec_is_there(line.places, line.places[i].ticket));
}

/// TQ-4, in values: what is told in a line of one in which a fetch waits and two
/// commands stand behind it, of which the first may have begun.
proof fn lemma_two_commands_told(line: LineModel, one: u64, other: u64, begun: bool, now_ms: int)
    requires
        0 < one < other,
        line.width == 1,
        line.until_ms is None,
        line.places == seq![
            spec_place(0, Rank::Behind, false),
            spec_place(one, Rank::Asked, begun),
            spec_place(other, Rank::Asked, false),
        ],
    ensures
        spec_may_begin(line, 0, now_ms) == May::Stand,
        spec_may_begin(line, one, now_ms) == if begun {
            May::Gone
        } else {
            May::Go
        },
        spec_may_begin(line, other, now_ms) == May::Stand,
        spec_at(line.places, one) == 1,
        spec_is_there(line.places, one),
{
    reveal_with_fuel(spec_counted, 4);
    lemma_value(line, 0);
    lemma_value(line, 1);
    lemma_value(line, 2);
    assert(line.places.contains(line.places[1]));
}

/// The same where one command stands behind the fetch.
proof fn lemma_one_command_told(line: LineModel, one: u64, begun: bool, now_ms: int)
    requires
        0 < one,
        line.width == 1,
        line.until_ms is None,
        line.places == seq![
            spec_place(0, Rank::Behind, false),
            spec_place(one, Rank::Asked, begun),
        ],
    ensures
        spec_may_begin(line, 0, now_ms) == May::Stand,
        spec_may_begin(line, one, now_ms) == if begun {
            May::Gone
        } else {
            May::Go
        },
        spec_at(line.places, one) == 1,
        spec_is_there(line.places, one),
{
    reveal_with_fuel(spec_counted, 3);
    lemma_value(line, 0);
    lemma_value(line, 1);
    assert(line.places.contains(line.places[1]));
}

/// The same where only the fetch is left.
proof fn lemma_a_fetch_told(line: LineModel, left_ms: u64, now_ms: int)
    requires
        line.width == 1,
        line.until_ms is None,
        line.left_ms == Some(left_ms),
        left_ms <= now_ms <= 1_000_000,
        line.places == seq![spec_place(0, Rank::Behind, false)],
    ensures
        spec_may_begin(line, 0, now_ms) == if now_ms < left_ms + 500 {
            May::Wait((left_ms + 500 - now_ms) as u64)
        } else {
            May::Go
        },
{
    reveal_with_fuel(spec_counted, 2);
    lemma_value(line, 0);
}

/// TQ-4, in values: two commands in a line of one. The first begins. The second
/// stands until the first's step has ended; the first stands anew for its next
/// step and is behind the second then. So they take turns. A fetch that stood
/// before either gets its turn only once both are gone for half a second.
pub proof fn lemma_tq4_two_commands_take_turns_in_values()
    ensures
        ({
            let fetch = spec_after(spec_new(1), Act::Stand(Rank::Behind));
            let one = spec_after(fetch, Act::Stand(Rank::Asked));
            let both = spec_after(one, Act::Stand(Rank::Asked));
            let first = spec_after(both, Act::Begin(1, 1_000));
            let ended = spec_after(first, Act::Leave(1, 1_200));
            let again = spec_after(ended, Act::Stand(Rank::Asked));
            let second = spec_after(again, Act::Begin(2, 1_200));
            let third = spec_after(spec_after(second, Act::Leave(2, 1_400)), Act::Begin(3, 1_400));
            let gone = spec_after(third, Act::Leave(3, 1_600));
            &&& spec_may_begin(both, 0, 1_000) == May::Stand
            &&& spec_may_begin(both, 1, 1_000) == May::Go
            &&& spec_may_begin(both, 2, 1_000) == May::Stand
            &&& spec_may_begin(first, 1, 1_000) == May::Gone
            &&& spec_may_begin(first, 2, 1_000) == May::Stand
            &&& again.places == seq![
                spec_place(0, Rank::Behind, false),
                spec_place(2, Rank::Asked, false),
                spec_place(3, Rank::Asked, false),
            ]
            &&& spec_may_begin(again, 0, 1_200) == May::Stand
            &&& spec_may_begin(again, 2, 1_200) == May::Go
            &&& spec_may_begin(again, 3, 1_200) == May::Stand
            &&& spec_may_begin(second, 3, 1_200) == May::Stand
            &&& third.places == seq![
                spec_place(0, Rank::Behind, false),
                spec_place(3, Rank::Asked, true),
            ]
            &&& spec_may_begin(third, 0, 9_000) == May::Stand
            &&& gone.places == seq![spec_place(0, Rank::Behind, false)]
            &&& spec_may_begin(gone, 0, 1_600) == May::Wait(500)
            &&& spec_may_begin(gone, 0, 2_099) == May::Wait(1)
            &&& spec_may_begin(gone, 0, 2_100) == May::Go
        }),
{
    hide(spec_after);
    hide(spec_may_begin);
    let p0 = spec_place(0, Rank::Behind, false);
    lemma_stood(spec_new(1), Rank::Behind);
    let fetch = spec_after(spec_new(1), Act::Stand(Rank::Behind));
    lemma_stood(fetch, Rank::Asked);
    let one = spec_after(fetch, Act::Stand(Rank::Asked));
    lemma_stood(one, Rank::Asked);
    let both = spec_after(one, Act::Stand(Rank::Asked));
    assert(both.places =~= seq![
        p0,
        spec_place(1, Rank::Asked, false),
        spec_place(2, Rank::Asked, false),
    ]);
    lemma_two_commands_told(both, 1, 2, false, 1_000);
    lemma_began(both, 1, 1_000);
    let first = spec_after(both, Act::Begin(1, 1_000));
    assert(first.places =~= seq![
        p0,
        spec_place(1, Rank::Asked, true),
        spec_place(2, Rank::Asked, false),
    ]);
    lemma_two_commands_told(first, 1, 2, true, 1_000);
    lemma_left(first, 1, 1_200);
    let ended = spec_after(first, Act::Leave(1, 1_200));
    assert(ended.places =~= seq![p0, spec_place(2, Rank::Asked, false)]);
    lemma_stood(ended, Rank::Asked);
    let again = spec_after(ended, Act::Stand(Rank::Asked));
    assert(again.places =~= seq![
        p0,
        spec_place(2, Rank::Asked, false),
        spec_place(3, Rank::Asked, false),
    ]);
    lemma_two_commands_told(again, 2, 3, false, 1_200);
    lemma_began(again, 1, 1_200);
    let second = spec_after(again, Act::Begin(2, 1_200));
    assert(second.places =~= seq![
        p0,
        spec_place(2, Rank::Asked, true),
        spec_place(3, Rank::Asked, false),
    ]);
    lemma_two_commands_told(second, 2, 3, true, 1_200);
    lemma_left(second, 1, 1_400);
    let left = spec_after(second, Act::Leave(2, 1_400));
    assert(left.places =~= seq![p0, spec_place(3, Rank::Asked, false)]);
    lemma_one_command_told(left, 3, false, 1_400);
    lemma_began(left, 1, 1_400);
    let third = spec_after(left, Act::Begin(3, 1_400));
    assert(third.places =~= seq![p0, spec_place(3, Rank::Asked, true)]);
    lemma_one_command_told(third, 3, true, 9_000);
    lemma_left(third, 1, 1_600);
    let gone = spec_after(third, Act::Leave(3, 1_600));
    assert(gone.places =~= seq![p0]);
    lemma_a_fetch_told(gone, 1_600, 1_600);
    lemma_a_fetch_told(gone, 1_600, 2_099);
    lemma_a_fetch_told(gone, 1_600, 2_100);
}

/// TQ-3, in values: what the file at a place is told in a line of at most five,
/// all of them asked for or awaited, where the homeserver asked for no pause.
proof fn lemma_files_told(line: LineModel, i: int, now_ms: int)
    requires
        line.places.len() <= 5,
        0 <= i < line.places.len(),
        line.until_ms is None,
        forall|k: int, l: int|
            #![trigger line.places[k], line.places[l]]
            0 <= k < l < line.places.len() ==> line.places[k].ticket < line.places[l].ticket,
        forall|k: int|
            0 <= k < line.places.len() ==> !((#[trigger] line.places[k]).rank is Behind) && (
            line.places[k].rank is Awaited ==> line.places[k].begun),
    ensures
        spec_at(line.places, line.places[i].ticket) == i,
        ({
            let counts = |k: int|
                if k < line.places.len() && line.places[k].begun && line.places[k].rank is Asked {
                    1int
                } else {
                    0
                };
            let first = forall|k: int| 0 <= k < i ==> (#[trigger] line.places[k]).begun;
            spec_may_begin(line, line.places[i].ticket, now_ms) == if line.places[i].begun {
                May::Gone
            } else if first && counts(0) + counts(1) + counts(2) + counts(3) + counts(4)
                < line.width {
                May::Go
            } else {
                May::Stand
            }
        }),
{
    reveal_with_fuel(spec_counted, 6);
    lemma_value(line, i);
    let me = line.places[i];
    if !me.begun {
        if exists|k: int| 0 <= k < i && !(#[trigger] line.places[k]).begun {
            let k = choose|k: int| 0 <= k < i && !(#[trigger] line.places[k]).begun;
            assert(line.places.contains(line.places[k]));
            assert(spec_before(line.places[k], me));
        } else if exists|other: Place| #[trigger]
            line.places.contains(other) && !other.begun && spec_before(other, me) {
            let other = choose|other: Place| #[trigger]
                line.places.contains(other) && !other.begun && spec_before(other, me);
            let k = choose|k: int| 0 <= k < line.places.len() && line.places[k] == other;
            assert(line.places[k] == other);
            if i < k {
                assert(line.places[i].ticket < line.places[k].ticket);
            }
            assert(false);
        }
    }
}

/// TQ-3, in values: a line for three files. Three begin at once, in the order
/// they stood; the fourth stands until one of them has ended, whichever it is;
/// and a picture that is awaited goes beside the three.
pub proof fn lemma_tq3_three_files_in_values()
    ensures
        ({
            let asked = Act::Stand(Rank::Asked);
            let four = spec_run(spec_new(3), seq![asked, asked, asked, asked]);
            let three = spec_run(
                four,
                seq![Act::Begin(0, 10), Act::Begin(1, 10), Act::Begin(2, 10)],
            );
            let picture = spec_after(three, Act::Stand(Rank::Awaited));
            let ended = spec_after(picture, Act::Leave(1, 20));
            &&& spec_may_begin(four, 0, 10) == May::Go
            &&& spec_may_begin(four, 1, 10) == May::Stand
            &&& spec_may_begin(three, 3, 10) == May::Stand
            &&& picture.places == seq![
                spec_place(0, Rank::Asked, true),
                spec_place(1, Rank::Asked, true),
                spec_place(2, Rank::Asked, true),
                spec_place(3, Rank::Asked, false),
                spec_place(4, Rank::Awaited, true),
            ]
            &&& spec_may_begin(picture, 3, 10) == May::Stand
            &&& spec_may_begin(ended, 3, 20) == May::Go
        }),
{
    hide(spec_after);
    hide(spec_may_begin);
    let asked = Act::Stand(Rank::Asked);
    lemma_stood(spec_new(3), Rank::Asked);
    let s1 = spec_after(spec_new(3), asked);
    lemma_stood(s1, Rank::Asked);
    let s2 = spec_after(s1, asked);
    lemma_stood(s2, Rank::Asked);
    let s3 = spec_after(s2, asked);
    lemma_stood(s3, Rank::Asked);
    let s4 = spec_after(s3, asked);
    lemma_run_of_four(spec_new(3), asked, asked, asked, asked);
    assert(s4.places =~= seq![
        spec_place(0, Rank::Asked, false),
        spec_place(1, Rank::Asked, false),
        spec_place(2, Rank::Asked, false),
        spec_place(3, Rank::Asked, false),
    ]);
    lemma_files_told(s4, 0, 10);
    lemma_files_told(s4, 1, 10);
    lemma_began(s4, 0, 10);
    let b1 = spec_after(s4, Act::Begin(0, 10));
    assert(b1.places =~= seq![
        spec_place(0, Rank::Asked, true),
        spec_place(1, Rank::Asked, false),
        spec_place(2, Rank::Asked, false),
        spec_place(3, Rank::Asked, false),
    ]);
    lemma_files_told(b1, 1, 10);
    lemma_began(b1, 1, 10);
    let b2 = spec_after(b1, Act::Begin(1, 10));
    assert(b2.places =~= seq![
        spec_place(0, Rank::Asked, true),
        spec_place(1, Rank::Asked, true),
        spec_place(2, Rank::Asked, false),
        spec_place(3, Rank::Asked, false),
    ]);
    lemma_files_told(b2, 2, 10);
    lemma_began(b2, 2, 10);
    let b3 = spec_after(b2, Act::Begin(2, 10));
    assert(b3.places =~= seq![
        spec_place(0, Rank::Asked, true),
        spec_place(1, Rank::Asked, true),
        spec_place(2, Rank::Asked, true),
        spec_place(3, Rank::Asked, false),
    ]);
    lemma_run_of_three(s4, Act::Begin(0, 10), Act::Begin(1, 10), Act::Begin(2, 10));
    lemma_files_told(b3, 3, 10);
    lemma_stood(b3, Rank::Awaited);
    let picture = spec_after(b3, Act::Stand(Rank::Awaited));
    assert(picture.places =~= seq![
        spec_place(0, Rank::Asked, true),
        spec_place(1, Rank::Asked, true),
        spec_place(2, Rank::Asked, true),
        spec_place(3, Rank::Asked, false),
        spec_place(4, Rank::Awaited, true),
    ]);
    lemma_files_told(picture, 1, 10);
    lemma_files_told(picture, 3, 10);
    lemma_left(picture, 1, 20);
    let ended = spec_after(picture, Act::Leave(1, 20));
    assert(ended.places =~= seq![
        spec_place(0, Rank::Asked, true),
        spec_place(2, Rank::Asked, true),
        spec_place(3, Rank::Asked, false),
        spec_place(4, Rank::Awaited, true),
    ]);
    lemma_files_told(ended, 2, 20);
}

/// Three things that happen, one after the other.
proof fn lemma_run_of_three(line: LineModel, a: Act, b: Act, c: Act)
    ensures
        spec_run(line, seq![a, b, c]) == spec_after(spec_after(spec_after(line, a), b), c),
{
    reveal_with_fuel(spec_run, 4);
    assert(seq![a, b, c].drop_last() =~= seq![a, b]);
    assert(seq![a, b].drop_last() =~= seq![a]);
    assert(seq![a].drop_last() =~= Seq::<Act>::empty());
}

/// Four things that happen, one after the other.
proof fn lemma_run_of_four(line: LineModel, a: Act, b: Act, c: Act, d: Act)
    ensures
        spec_run(line, seq![a, b, c, d]) == spec_after(
            spec_after(spec_after(spec_after(line, a), b), c),
            d,
        ),
{
    lemma_run_of_three(line, a, b, c);
    reveal_with_fuel(spec_run, 2);
    assert(seq![a, b, c, d].drop_last() =~= seq![a, b, c]);
}

/// TQ-5. Once something awaited or asked for has left, nothing behind begins for
/// half a second, whatever else has left before; after that half second the time
/// it left holds nothing back.
pub proof fn lemma_tq5_no_fetch_between_two_steps(
    line: LineModel,
    i: int,
    left_ms: u64,
    ticket: u64,
    at_ms: u64,
)
    requires
        spec_holds(line),
        0 <= i < line.places.len(),
        line.places[i].rank is Awaited || line.places[i].rank is Asked,
        left_ms <= u64::MAX - 500,
        line.places.contains(Place { ticket, rank: Rank::Behind, begun: false }),
    ensures
        ({
            let gone = spec_after(line, Act::Leave(line.places[i].ticket, left_ms));
            &&& left_ms <= at_ms < left_ms + 500 ==> !(spec_may_begin(
                gone,
                ticket,
                at_ms as int,
            ) is Go)
            &&& at_ms >= left_ms + 500 ==> spec_may_begin(gone, ticket, at_ms as int)
                == spec_may_begin(LineModel { left_ms: None, ..gone }, ticket, at_ms as int)
        }),
{
    let act = Act::Leave(line.places[i].ticket, left_ms);
    let gone = spec_after(line, act);
    let never = LineModel { left_ms: None, ..gone };
    lemma_what_holds_goes_on(line, act);
    lemma_tq1_one_place_for_a_ticket(line, i);
    assert(gone.left_ms == Some(left_ms));
    assert(spec_under_way(never) == spec_under_way(gone));
    assert(spec_holds(never));
    if !(spec_may_begin(gone, ticket, at_ms as int) is Gone) {
        let k = lemma_who_is_told(gone, ticket, at_ms as int);
        assert(gone.places[k].rank is Behind) by {
            let b = choose|b: int|
                0 <= b < line.places.len() && line.places[b] == (Place {
                    ticket,
                    rank: Rank::Behind,
                    begun: false,
                });
            lemma_tq1_one_place_for_a_ticket(line, b);
            let l = if k < i {
                k
            } else {
                k + 1
            };
            assert(gone.places[k] == line.places[l]);
            lemma_tq1_one_place_for_a_ticket(line, l);
        }
        lemma_told_at(never, k, at_ms as int);
        assert(spec_stands(never, never.places[k]) == spec_stands(gone, gone.places[k]));
    }
}

/// TQ-5, in values: a line in which only something behind waits. What was
/// awaited or asked for left at 10,000; at a clock that went back; and at the
/// end of the clock.
pub proof fn lemma_tq5_the_quiet_half_second_in_values()
    ensures
        ({
            let left = |left_ms: Option<u64>, until_ms: Option<u64>|
                LineModel {
                    left_ms,
                    until_ms,
                    ..spec_after(spec_new(1), Act::Stand(Rank::Behind))
                };
            &&& spec_may_begin(left(None, None), 0, 0) == May::Go
            &&& spec_may_begin(left(Some(10_000), None), 0, 10_000) == May::Wait(500)
            &&& spec_may_begin(left(Some(10_000), None), 0, 10_499) == May::Wait(1)
            &&& spec_may_begin(left(Some(10_000), None), 0, 10_500)
                == May::Go
            // The later of the two ends counts, and not their sum.
            &&& spec_may_begin(left(Some(10_000), Some(10_200)), 0, 10_000) == May::Wait(500)
            &&& spec_may_begin(left(Some(10_000), Some(12_000)), 0, 10_000) == May::Wait(
                2_000,
            )
            // A clock that went back: the half second is taken for over.
            &&& spec_may_begin(left(Some(10_000), None), 0, 9_999) == May::Go
            &&& spec_may_begin(left(Some(10_000), Some(10_200)), 0, 9_000) == May::Wait(
                1_500,
            )
            // The end of the clock.
            &&& spec_may_begin(left(Some((u64::MAX - 100) as u64), None), 0, u64::MAX - 100)
                == May::Wait(100)
            &&& spec_may_begin(left(Some(u64::MAX), None), 0, u64::MAX as int) == May::Go
        }),
{
    reveal_with_fuel(spec_counted, 2);
    let line = spec_after(spec_new(1), Act::Stand(Rank::Behind));
    let place = spec_place(0, Rank::Behind, false);
    assert(line.places =~= seq![place]);
    assert forall|left_ms: Option<u64>, until_ms: Option<u64>, now_ms: int| #[trigger]
        spec_may_begin(LineModel { left_ms, until_ms, ..line }, 0, now_ms) == {
            let opens = spec_opens(LineModel { left_ms, until_ms, ..line }, Rank::Behind, now_ms);
            if opens > now_ms {
                May::Wait((opens - now_ms) as u64)
            } else {
                May::Go
            }
        } by {
        let it = LineModel { left_ms, until_ms, ..line };
        lemma_value(it, 0);
        assert(it.places[0] == place);
        assert(!spec_stands(it, place));
    }
}

/// TQ-6. Whatever happens, the homeserver's pause never gets shorter.
pub proof fn lemma_tq6_a_pause_never_gets_shorter(line: LineModel, acts: Seq<Act>)
    requires
        line.until_ms is Some,
    ensures
        spec_run(line, acts).until_ms is Some,
        spec_run(line, acts).until_ms->0 >= line.until_ms->0,
    decreases acts.len(),
{
    if acts.len() > 0 {
        lemma_tq6_a_pause_never_gets_shorter(line, acts.drop_last());
    }
}

/// TQ-6, in values: a command and a fetch wait, and something awaited stands. The
/// homeserver asks for two seconds at 10,000, and then, at 11,000, for a tenth of
/// a second, which changes nothing.
pub proof fn lemma_tq6_a_pause_in_values()
    ensures
        ({
            let command = spec_after(spec_new(1), Act::Stand(Rank::Asked));
            let paused = spec_after(command, Act::PutOff(10_000, Some(2_000)));
            let again = spec_after(paused, Act::PutOff(11_000, Some(0)));
            let awaited = spec_after(again, Act::Stand(Rank::Awaited));
            &&& spec_may_begin(command, 0, 10_000) == May::Go
            &&& paused.until_ms == Some(12_000u64)
            &&& again.until_ms == Some(12_000u64)
            &&& spec_after(command, Act::PutOff(10_000, None)).until_ms == Some(15_000u64)
            &&& spec_after(command, Act::PutOff(10_000, Some(86_400_000))).until_ms == Some(
                3_610_000u64,
            )
            &&& spec_may_begin(paused, 0, 10_000) == May::Wait(2_000)
            &&& spec_may_begin(again, 0, 11_999) == May::Wait(1)
            &&& awaited.places.last() == spec_place(1, Rank::Awaited, true)
            &&& spec_may_begin(awaited, 0, 11_000) == May::Wait(1_000)
            &&& spec_may_begin(awaited, 0, 12_000) == May::Go
        }),
{
    reveal_with_fuel(spec_counted, 3);
    let command = spec_after(spec_new(1), Act::Stand(Rank::Asked));
    let paused = spec_after(command, Act::PutOff(10_000, Some(2_000)));
    let again = spec_after(paused, Act::PutOff(11_000, Some(0)));
    let awaited = spec_after(again, Act::Stand(Rank::Awaited));
    assert(command.places =~= seq![spec_place(0, Rank::Asked, false)]);
    assert(awaited.places =~= seq![
        spec_place(0, Rank::Asked, false),
        spec_place(1, Rank::Awaited, true),
    ]);
    lemma_value(command, 0);
    lemma_value(paused, 0);
    lemma_value(again, 0);
    lemma_value(awaited, 0);
}

/// TQ-8. Who leaves without having begun leaves no trace in the line: the places
/// are as if it had never stood, and a ticket that has no place changes nothing
/// by leaving.
pub proof fn lemma_tq8_who_leaves_holds_up_nobody(line: LineModel, rank: Rank, now_ms: u64)
    requires
        spec_holds(line),
        line.next_ticket < u64::MAX,
    ensures
        ({
            let stood = spec_after(line, Act::Stand(rank));
            let left = spec_after(stood, Act::Leave(line.next_ticket, now_ms));
            &&& left.places == line.places
            &&& left.until_ms == line.until_ms
            &&& rank is Behind ==> left.left_ms == line.left_ms
            &&& spec_after(left, Act::Leave(line.next_ticket, now_ms)) == left
            &&& spec_after(line, Act::Leave(line.next_ticket, now_ms)) == line
        }),
{
    let stood = spec_after(line, Act::Stand(rank));
    let n = line.places.len() as int;
    lemma_what_holds_goes_on(line, Act::Stand(rank));
    assert(stood.places[n].ticket == line.next_ticket);
    lemma_tq1_one_place_for_a_ticket(stood, n);
    assert(stood.places.remove(n) =~= line.places);
}

/// TQ-8. Who is there after a ticket left, and what is noted of it: the clauses
/// of [`Line::leave`], for any line.
pub proof fn lemma_tq8_leaving_in_words(line: LineModel, ticket: u64, now_ms: u64)
    requires
        spec_holds(line),
    ensures
        ({
            let left = spec_after(line, Act::Leave(ticket, now_ms));
            &&& forall|place: Place| #[trigger]
                left.places.contains(place) <==> line.places.contains(place) && place.ticket
                    != ticket
            &&& (exists|i: int|
                0 <= i < line.places.len() && (#[trigger] line.places[i]).ticket == ticket && (
                line.places[i].rank is Awaited || line.places[i].rank is Asked)) ==> left.left_ms
                == Some(now_ms)
            &&& (forall|i: int|
                0 <= i < line.places.len() && (#[trigger] line.places[i]).ticket == ticket
                    ==> line.places[i].rank is Behind) ==> left.left_ms == line.left_ms
        }),
{
    let left = spec_after(line, Act::Leave(ticket, now_ms));
    let n = line.places.len() as int;
    if spec_is_there(line.places, ticket) {
        let at = spec_at(line.places, ticket);
        assert(0 <= at < n && line.places[at].ticket == ticket);
        assert forall|i: int| 0 <= i < n && (#[trigger] line.places[i]).ticket == ticket implies i
            == at by {
            lemma_tq1_one_place_for_a_ticket(line, i);
        }
        assert forall|place: Place| #[trigger]
            left.places.contains(place) <==> line.places.contains(place) && place.ticket
                != ticket by {
            if left.places.contains(place) {
                let j = choose|j: int| 0 <= j < n - 1 && left.places[j] == place;
                let i = if j < at {
                    j
                } else {
                    j + 1
                };
                assert(line.places[i] == place);
            }
            if line.places.contains(place) && place.ticket != ticket {
                let i = choose|i: int| 0 <= i < n && line.places[i] == place;
                let j = if i < at {
                    i
                } else {
                    i - 1
                };
                assert(left.places[j] == place);
            }
        }
    } else {
        assert forall|place: Place| #[trigger] line.places.contains(place) implies place.ticket
            != ticket by {
            let i = choose|i: int| 0 <= i < n && line.places[i] == place;
            assert(line.places[i] == place);
        }
    }
}

/// TQ-9. Of those of a rank that wait among the first `n`, the one that stands
/// longest.
proof fn lemma_the_longest(line: LineModel, rank: Rank, n: int) -> (i: int)
    requires
        0 <= n <= line.places.len(),
        exists|k: int|
            0 <= k < n && !(#[trigger] line.places[k]).begun && line.places[k].rank == rank,
    ensures
        0 <= i < n,
        !line.places[i].begun,
        line.places[i].rank == rank,
        forall|k: int|
            0 <= k < i ==> (#[trigger] line.places[k]).begun || line.places[k].rank != rank,
    decreases n,
{
    if exists|k: int|
        0 <= k < n - 1 && !(#[trigger] line.places[k]).begun && line.places[k].rank == rank {
        lemma_the_longest(line, rank, n - 1)
    } else {
        n - 1
    }
}

/// TQ-9. Where somebody waits and there is room, somebody is next: a command, if
/// one waits, whatever is awaited meanwhile, and else what goes on behind, once
/// nothing awaited and nothing asked for is there. It may begin now, or has to
/// wait for a time after which it may.
pub proof fn lemma_tq9_somebody_is_next(line: LineModel, now_ms: u64) -> (ticket: u64)
    requires
        spec_holds(line),
        spec_under_way(line) < line.width,
        exists|i: int| 0 <= i < line.places.len() && !(#[trigger] line.places[i]).begun,
        (exists|i: int|
            0 <= i < line.places.len() && !(#[trigger] line.places[i]).begun
                && line.places[i].rank is Asked) || (forall|i: int|
            0 <= i < line.places.len() ==> (#[trigger] line.places[i]).rank is Behind),
    ensures
        match spec_may_begin(line, ticket, now_ms as int) {
            May::Go => true,
            May::Wait(ms) => {
                &&& now_ms + ms <= u64::MAX
                &&& spec_may_begin(line, ticket, now_ms + ms) is Go
            },
            May::Stand | May::Gone => false,
        },
{
    let n = line.places.len() as int;
    let some = choose|i: int| 0 <= i < n && !(#[trigger] line.places[i]).begun;
    let i = if exists|i: int|
        0 <= i < n && !(#[trigger] line.places[i]).begun && line.places[i].rank is Asked {
        let asked = choose|i: int|
            0 <= i < n && !(#[trigger] line.places[i]).begun && line.places[i].rank is Asked;
        assert(line.places[asked].rank == Rank::Asked);
        lemma_the_longest(line, Rank::Asked, n)
    } else {
        assert(line.places[some].rank == Rank::Behind);
        lemma_the_longest(line, Rank::Behind, n)
    };
    let ticket = line.places[i].ticket;
    assert forall|k: int|
        0 <= k < n && !(#[trigger] line.places[k]).begun && line.places[k].rank
            == line.places[i].rank implies ticket <= line.places[k].ticket by {
        if i < k {
            assert(line.places[i].ticket < line.places[k].ticket);
        }
    }
    lemma_stands_by_places(line, i);
    lemma_told_at(line, i, now_ms as int);
    if let May::Wait(ms) = spec_may_begin(line, ticket, now_ms as int) {
        lemma_told_at(line, i, now_ms + ms);
    }
    ticket
}

/// TQ-9. The time a ticket is told to wait is exactly what it takes: after any
/// less it is told the rest, and after all of it, if nothing changed, it may
/// begin. Where the clock did not go back behind what left last, it may from then
/// on, and the time is what is left of the homeserver's pause, or half a second
/// at most.
pub proof fn lemma_tq9_a_wait_is_just_long_enough(
    line: LineModel,
    ticket: u64,
    now_ms: u64,
    passed_ms: u64,
)
    requires
        spec_holds(line),
        spec_may_begin(line, ticket, now_ms as int) is Wait,
    ensures
        ({
            let ms = spec_may_begin(line, ticket, now_ms as int)->Wait_0;
            &&& 0 < ms
            &&& now_ms + ms <= u64::MAX
            &&& passed_ms < ms ==> spec_may_begin(line, ticket, now_ms + passed_ms) == May::Wait(
                (ms - passed_ms) as u64,
            )
            &&& passed_ms == ms ==> spec_may_begin(line, ticket, now_ms + passed_ms) is Go
            &&& passed_ms >= ms && (line.left_ms is None || line.left_ms->0 <= now_ms)
                ==> spec_may_begin(line, ticket, now_ms + passed_ms) is Go
            &&& line.left_ms is None || line.left_ms->0 <= now_ms ==> ms <= 500 || (
            line.until_ms is Some && ms == line.until_ms->0 - now_ms)
        }),
{
    let i = lemma_who_is_told(line, ticket, now_ms as int);
    lemma_told_at(line, i, now_ms + passed_ms);
}

} // verus!
