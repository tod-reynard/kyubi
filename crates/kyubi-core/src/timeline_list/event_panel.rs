// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The event panel: when it asks for newer rows, and what opening an event
//! does when a panel may show it already.
//!
//! Properties TL-20 to TL-25 of component 36 of
//! [verification.md](../../../../docs/verification.md). An event panel
//! shows an event the room's timeline had not loaded, with the rows around
//! it ([D68](../../../../docs/architecture.md#decision-records)). Its rows
//! end where the context the homeserver gave ends, so it pages both ways:
//! older rows by the timeline's own [`super::PageWatch`], newer rows by a
//! [`NewerWatch`]. The shell converts and carries out; what it does is
//! decided here (D15):
//!
//! - [`NewerWatch`] says when the panel asks its account's actor for newer
//!   rows: while fewer than [`super::PAGE_THRESHOLD`] rows the selection may
//!   rest on stand after the last row on screen or the selected row, one
//!   request at a time, and never once the end of the timeline is reached
//!   (TL-20 to TL-22). It is the older rows' rule read from the end of the
//!   list (TL-11 to TL-13).
//! - [`open_event`] says what opening an event does: an event a panel
//!   holds already is shown there, under that panel's number, and asked
//!   for again only when its timeline failed; any other event gets a new
//!   panel under a number no panel holds (TL-23, TL-24).
//!
//! Nothing here holds a Matrix identifier: accounts, rooms and events are
//! the shell's numbers.
use super::{ListRow, PAGE_THRESHOLD};
use vstd::prelude::*;

verus! {

/// TL-20. Whether `place` is a row of a list near its end: the list holds
/// the place, and fewer than [`super::PAGE_THRESHOLD`] rows on which the
/// selection may rest (KS-35) stand after it. Rows the selection may not
/// rest on, those nothing draws among them, are not counted. A place at or
/// past the list's length is no row.
pub closed spec fn spec_among_last(rows: Seq<ListRow>, place: Option<usize>) -> bool {
    place matches Some(at) && at < rows.len() && super::spec_rests_between(
        rows,
        at + 1,
        rows.len() as int,
    ) < PAGE_THRESHOLD
}

/// TL-20. Whether the last row on screen is near the end of a list, where
/// the rows on screen end before the place `visible_end`: fewer than
/// [`super::PAGE_THRESHOLD`] rows on which the selection may rest stand
/// after it. The last row on screen is the row before that place, and the
/// list's last row where the place lies past the list. A screen that ends
/// before the first row shows no row, and neither does the screen of an
/// empty list.
pub closed spec fn spec_screen_at_end(rows: Seq<ListRow>, visible_end: Option<usize>) -> bool {
    visible_end matches Some(end) && 0 < end && 0 < rows.len() && super::spec_rests_between(
        rows,
        end as int,
        rows.len() as int,
    ) < PAGE_THRESHOLD
}

/// TL-20. Whether what a panel shows is near the end of its list: the last
/// row on screen, or the selected row, is near its end.
pub closed spec fn spec_near_end(rows: Seq<ListRow>, seen: NewerSeen) -> bool {
    spec_screen_at_end(rows, seen.visible_end) || spec_among_last(rows, seen.selected)
}

/// TL-20. Whether a page of newer rows is asked for: no request for newer
/// rows is outstanding, the end of the timeline is not reached, and what
/// the panel shows is near the end of its list.
pub closed spec fn spec_newer_due(watch: NewerModel, rows: Seq<ListRow>, seen: NewerSeen) -> bool {
    !watch.outstanding && !watch.end_reached && spec_near_end(rows, seen)
}

/// TL-20, TL-21. A watch after one look at the panel: a request is
/// outstanding once one is asked for, and the watch is otherwise as it was.
pub closed spec fn spec_newer_step(
    watch: NewerModel,
    rows: Seq<ListRow>,
    seen: NewerSeen,
) -> NewerModel {
    if spec_newer_due(watch, rows, seen) {
        NewerModel { outstanding: true, end_reached: false, stale: false }
    } else {
        watch
    }
}

/// TL-21, TL-22. A watch after the actor answered. An answer to an
/// outstanding request ends it, and marks the end reached when the answer
/// says so and the list was not replaced since the request. An answer
/// nobody waits for changes nothing.
pub closed spec fn spec_newer_answered(watch: NewerModel, outcome: NewerOutcome) -> NewerModel {
    if !watch.outstanding {
        watch
    } else {
        NewerModel {
            outstanding: false,
            end_reached: watch.end_reached || (!watch.stale && outcome == NewerOutcome::Loaded {
                reached_end: true,
            }),
            stale: false,
        }
    }
}

/// TL-22. A watch after the list was replaced: the end is not reached any
/// more, and the answer to a request that is outstanding is stale.
pub closed spec fn spec_newer_replaced(watch: NewerModel) -> NewerModel {
    NewerModel { outstanding: watch.outstanding, end_reached: false, stale: watch.outstanding }
}

/// TL-23. Whether an event panel holds a target: it is of the same
/// account, the same room and the same event. A panel of another account
/// does not hold it, whatever its room and event are numbered.
pub closed spec fn spec_holds_target(
    panel: EventPanel,
    account: u64,
    room: u64,
    target: EventTarget,
) -> bool {
    panel.account == account && panel.room == room && panel.target == target
}

/// TL-23, TL-24. Whether `open` is what opening `target` of (`account`,
/// `room`) answers, over the event panels the shell holds and the number
/// it would give a new one. Where a panel holds the target, the first
/// listed that does is shown, under its own number, and its timeline is
/// asked for again exactly when it failed. Where none does, a new panel is
/// opened under the fresh number and its timeline is asked for, unless a
/// panel holds that number already: then nothing is opened.
pub closed spec fn spec_event_open(
    shown: Seq<EventPanel>,
    account: u64,
    room: u64,
    target: EventTarget,
    fresh: u64,
    open: EventOpen,
) -> bool {
    match open {
        EventOpen::Held { number, ask } => exists|at: int|
            {
                &&& 0 <= at < shown.len()
                &&& spec_holds_target(#[trigger] shown[at], account, room, target)
                &&& forall|j: int|
                    0 <= j < at ==> !spec_holds_target(#[trigger] shown[j], account, room, target)
                &&& number == shown[at].number
                &&& ask == (shown[at].load is Failed)
            },
        EventOpen::New { number } => {
            &&& number == fresh
            &&& forall|at: int|
                0 <= at < shown.len() ==> !spec_holds_target(
                    #[trigger] shown[at],
                    account,
                    room,
                    target,
                )
            &&& forall|at: int| 0 <= at < shown.len() ==> (#[trigger] shown[at]).number != fresh
        },
        EventOpen::Refused => {
            &&& forall|at: int|
                0 <= at < shown.len() ==> !spec_holds_target(
                    #[trigger] shown[at],
                    account,
                    room,
                    target,
                )
            &&& exists|at: int| 0 <= at < shown.len() && (#[trigger] shown[at]).number == fresh
        },
    }
}

/// TL-23, TL-24. The event panels the shell holds once it has carried an
/// answer out: a panel that is asked for again counts as asked for, a new
/// panel is held, asked for, under its number, and nothing else changes.
pub closed spec fn spec_after_open(
    shown: Seq<EventPanel>,
    account: u64,
    room: u64,
    target: EventTarget,
    open: EventOpen,
) -> Seq<EventPanel> {
    match open {
        EventOpen::Held { number, ask } => if ask {
            Seq::new(
                shown.len(),
                |i: int|
                    if shown[i].number == number && spec_holds_target(
                        shown[i],
                        account,
                        room,
                        target,
                    ) {
                        EventPanel {
                            account: shown[i].account,
                            room: shown[i].room,
                            target: shown[i].target,
                            number: shown[i].number,
                            load: EventLoad::Asked,
                        }
                    } else {
                        shown[i]
                    },
            )
        } else {
            shown
        },
        EventOpen::New { number } => shown.push(
            EventPanel { account, room, target, number, load: EventLoad::Asked },
        ),
        EventOpen::Refused => shown,
    }
}

/// What an event panel shows, for the trigger of its requests for newer
/// rows. The rows it counts, and so their number, are passed beside it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct NewerSeen {
    /// The place after the last row on screen: one past the bottommost row
    /// the list drew in its view in its latest layout, when that layout
    /// drew the rows passed beside it, as `PageSeen::first_visible` is read
    /// for the older rows (verification.md §36, reading 38). `None` while
    /// the list has not been laid out with those rows. The rule takes any
    /// value, one past the end of the list included. No caller passes it
    /// yet; reading 37 kept the end of the latest scroll event's visible
    /// range, which reading 38 replaced for the older rows.
    pub visible_end: Option<usize>,
    /// The place of the selected row, and of the panel's event until a row
    /// is selected, when the list holds it.
    pub selected: Option<usize>,
}

/// How the actor answered a request for newer rows.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum NewerOutcome {
    /// The request ended without an error.
    Loaded {
        /// Whether it hit the end of the timeline, as matrix-sdk-ui's
        /// `paginate_forwards` reports it.
        reached_end: bool,
    },
    /// The request failed.
    Failed,
}

/// What a [`NewerWatch`] notes, as the specification reads it.
pub ghost struct NewerModel {
    /// Whether a request for newer rows is outstanding.
    pub outstanding: bool,
    /// Whether the end of the timeline is reached.
    pub end_reached: bool,
    /// Whether the list was replaced since the outstanding request was
    /// asked for.
    pub stale: bool,
}

/// What an event panel remembers of its requests for newer rows (TL-20 to
/// TL-22). Its fields are private: a watch starts from
/// [`NewerWatch::idle`] and changes only by its own steps.
pub struct NewerWatch {
    /// Whether a request is outstanding.
    outstanding: bool,
    /// Whether the end of the timeline is reached.
    end_reached: bool,
    /// Whether the list was replaced since the outstanding request.
    stale: bool,
}

impl View for NewerWatch {
    type V = NewerModel;

    closed spec fn view(&self) -> NewerModel {
        NewerModel {
            outstanding: self.outstanding,
            end_reached: self.end_reached,
            stale: self.stale,
        }
    }
}

/// The event an event panel is opened on, as the shell holds it. Two
/// targets are the same event exactly when they are the same variant with
/// the same number.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum EventTarget {
    /// An entry of the room's pinned-events list, by its row key.
    Pinned(u64),
    /// A thread's root, by the thread's key.
    Thread(u64),
    /// The event a Matrix link named, by the number the link's answer
    /// gave.
    Link(u64),
}

/// Where an event panel's timeline stands.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum EventLoad {
    /// Asked for, and neither rows nor a failure back since.
    Asked,
    /// Its rows arrived.
    Shown,
    /// The actor could not open it.
    Failed,
}

/// One event panel the shell holds.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct EventPanel {
    /// The account, as the shell numbers it.
    pub account: u64,
    /// The room, as the shell's interned key.
    pub room: u64,
    /// The event the panel was opened on.
    pub target: EventTarget,
    /// The panel's number: its context's key, under which the account's
    /// actor keeps its timeline.
    pub number: u64,
    /// Where its timeline stands.
    pub load: EventLoad,
}

/// What opening an event does (TL-23, TL-24).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum EventOpen {
    /// A panel holds the event: the layout is asked to show the panel of
    /// this number, and where `ask` is set the account's actor is asked
    /// for its timeline again, under the same number, and the panel counts
    /// as asked for.
    Held {
        /// The number of the panel that holds the event.
        number: u64,
        /// Whether its timeline is asked for again.
        ask: bool,
    },
    /// No panel holds the event: a panel is opened under this number, and
    /// the account's actor is asked for its timeline.
    New {
        /// The new panel's number: the fresh one the shell passed.
        number: u64,
    },
    /// No panel holds the event and the fresh number is one a panel holds:
    /// nothing is opened and nothing is asked for.
    Refused,
}

impl NewerWatch {
    /// A watch with no request outstanding, for a timeline whose end is
    /// not reached.
    pub fn idle() -> (watch: NewerWatch)
        ensures
            watch@ == (NewerModel { outstanding: false, end_reached: false, stale: false }),
    {
        NewerWatch { outstanding: false, end_reached: false, stale: false }
    }

    /// Decides whether an event panel asks its account's actor for newer
    /// rows now. `rows` are the panel's rows as they are now, each with its
    /// key and the kind the panel draws it by (KS-35). `seen` is what the
    /// panel shows: the place after the last row on screen, read from the
    /// list's latest layout while the rows are those it drew, and the place
    /// of the selected row as it is now.
    ///
    /// Nothing calls this step yet. Its caller is to step it as the older
    /// rows' watch is stepped (verification.md §36, reading 41): after a
    /// layout that drew other rows on screen, or other rows, than the
    /// previous step saw, and at once after a move of the selection; but
    /// not after an answer (reading 25) and not on a timer. So a request
    /// goes out only on something the user did or on what the panel shows
    /// changing, a failed request is not asked for again by its own
    /// answer, and a place on screen that the rows have since moved away
    /// from asks for nothing.
    ///
    /// - TL-20: a page of newer rows is asked for exactly when no request
    ///   for newer rows is outstanding, the end of the timeline is not
    ///   reached, and fewer than [`super::PAGE_THRESHOLD`] rows on which
    ///   the selection may rest stand after the last row on screen or after
    ///   the selected row. Rows the selection may not rest on are not
    ///   counted, so rows nothing draws after the newest message hold
    ///   nothing back. A screen that shows no row, a selected place that is
    ///   no row of the list and an empty list ask for nothing.
    /// - TL-21: once a page is asked for, a request is outstanding, and
    ///   while one is outstanding none is asked for: one request at a time.
    ///   A step that asks for nothing leaves the watch as it was.
    /// - TL-25: the function has no precondition and never panics.
    pub fn step(&mut self, rows: &[ListRow], seen: NewerSeen) -> (ask: bool)
        ensures
            ask == spec_newer_due(old(self)@, rows@, seen),
            final(self)@ == spec_newer_step(old(self)@, rows@, seen),
            // TL-20 again, over the places. Only for a row of the list, and
            // never past the end.
            ask ==> 0 < rows@.len() && ((seen.visible_end matches Some(end) && 0 < end) || (
            seen.selected matches Some(place) && place < rows@.len())),
            ask ==> !old(self)@.end_reached,
            // TL-20. A row with no row the selection may rest on after it
            // asks: the newest such row, and a screen that ends below it.
            !old(self)@.outstanding && !old(self)@.end_reached && 0 < rows@.len() && (
            seen.selected matches Some(place) && place < rows@.len() && forall|i: int|
                place < i < rows@.len() ==> !super::spec_rests(rows@, i)) ==> ask,
            !old(self)@.outstanding && !old(self)@.end_reached && 0 < rows@.len() && (
            seen.visible_end matches Some(end) && 0 < end && forall|i: int|
                end <= i < rows@.len() ==> !super::spec_rests(rows@, i)) ==> ask,
            // TL-20. Every row among the last ten asks.
            !old(self)@.outstanding && !old(self)@.end_reached && 0 < rows@.len() && ((
            seen.visible_end matches Some(end) && 0 < end && rows@.len() < end + PAGE_THRESHOLD)
                || (seen.selected matches Some(place) && place < rows@.len() && rows@.len() - place
                <= PAGE_THRESHOLD)) ==> ask,
            // TL-20. Where the selection may rest on each of the last ten
            // rows, only a row among them asks.
            ask && PAGE_THRESHOLD <= rows@.len() && (forall|i: int|
                rows@.len() - PAGE_THRESHOLD <= i < rows@.len() ==> super::spec_rests(rows@, i))
                ==> (seen.visible_end matches Some(end) && 0 < end && rows@.len() < end
                + PAGE_THRESHOLD) || (seen.selected matches Some(place) && place < rows@.len()
                && rows@.len() - place <= PAGE_THRESHOLD),
            // TL-21. One request at a time.
            ask ==> !old(self)@.outstanding && final(self)@.outstanding,
            old(self)@.outstanding ==> !ask,
            !ask ==> final(self)@ == old(self)@,
    {
        let len = rows.len();
        // The last row on screen is the one before `end`, or the list's
        // last row where `end` lies past the list; the rows counted are
        // those from `end` on.
        let screen_near = match seen.visible_end {
            Some(end) => 0 < end && 0 < len && super::rests_between(rows, end, len)
                < PAGE_THRESHOLD,
            None => false,
        };
        let selected_near = match seen.selected {
            Some(place) => place < len && super::rests_between(rows, place + 1, len)
                < PAGE_THRESHOLD,
            None => false,
        };
        proof {
            lemma_tl20_newer_rows_are_asked_near_the_end(self@, rows@, seen);
        }
        let ask = !self.outstanding && !self.end_reached && (screen_near || selected_near);
        if ask {
            self.outstanding = true;
            self.stale = false;
        }
        ask
    }

    /// Notes the actor's answer to a request for newer rows.
    ///
    /// - TL-21: the answer ends the outstanding request, whatever it says,
    ///   so a failed request may be asked for again at a later step.
    /// - TL-22: the end of the timeline counts as reached when the answer
    ///   says so and the list was not replaced since the request was asked
    ///   for. An answer nobody waits for changes nothing.
    /// - TL-25: the function has no precondition and never panics.
    ///
    /// It does not say whether the shell steps the watch again: the older
    /// rows' rule for that (TL-19) rests on a reading the owner has not
    /// confirmed, and is not taken over here.
    pub fn answered(&mut self, outcome: NewerOutcome)
        ensures
            final(self)@ == spec_newer_answered(old(self)@, outcome),
            // TL-21. No request is outstanding afterwards, and an answer
            // nobody waits for changes nothing.
            !final(self)@.outstanding,
            !old(self)@.outstanding ==> final(self)@ == old(self)@,
            // TL-22. The end is newly reached only by an answer that says
            // so, to a request made since the list was last replaced.
            final(self)@.end_reached && !old(self)@.end_reached ==> old(self)@.outstanding && !old(
                self,
            )@.stale && outcome == (NewerOutcome::Loaded { reached_end: true }),
            old(self)@.end_reached ==> final(self)@.end_reached,
    {
        if self.outstanding {
            let reached = match outcome {
                NewerOutcome::Loaded { reached_end } => reached_end,
                NewerOutcome::Failed => false,
            };
            if reached && !self.stale {
                self.end_reached = true;
            }
            self.outstanding = false;
            self.stale = false;
        }
    }

    /// Notes that the list was replaced: the panel's rows arrived whole,
    /// or a batch held a clear or a reset, after which the list holds the
    /// rows around the panel's event again.
    ///
    /// - TL-22: the end of the timeline is not reached any more, and the
    ///   answer to a request that is outstanding will not mark it reached.
    /// - TL-21: an outstanding request stays outstanding.
    /// - TL-25: the function has no precondition and never panics.
    pub fn replaced(&mut self)
        ensures
            final(self)@ == spec_newer_replaced(old(self)@),
            !final(self)@.end_reached,
            final(self)@.outstanding == old(self)@.outstanding,
    {
        self.end_reached = false;
        self.stale = self.outstanding;
    }
}

/// Decides what opening the event `target` of (`account`, `room`) in an
/// event panel does. `shown` holds every event panel the shell holds, each
/// with its account, room, event, number and where its timeline stands;
/// `fresh` is the number the shell would give a new panel, which no
/// context of the workspace holds.
///
/// The shell asks whenever an event is to open in an event panel, and
/// carries the answer out at once: it has the layout show the panel of the
/// answer's number, sends the actor's request where the answer asks for
/// one, counts the panel as asked for from then on, and takes the fresh
/// number as used exactly when the answer is [`EventOpen::New`].
///
/// - TL-23: where a panel holds the event (the same account, room and
///   event) the first listed that does is shown, under its own number, and
///   its timeline is asked for again exactly when it failed: a panel that
///   was asked for and has no answer yet, and one that shows its rows, are
///   not asked for again.
/// - TL-24: where no panel holds the event, a new panel is opened under
///   the fresh number and its timeline is asked for, and no panel shown
///   holds that number. Where one does, nothing is opened.
/// - TL-25: the function has no precondition and never panics.
pub fn open_event(
    shown: &[EventPanel],
    account: u64,
    room: u64,
    target: EventTarget,
    fresh: u64,
) -> (open: EventOpen)
    ensures
// The rule, by its specification function.

        spec_event_open(shown@, account, room, target, fresh, open),
        // TL-23 again, in literal terms. A panel is shown again exactly
        // when one holds the event, under the number of a panel that holds
        // it, and asked for again only when that panel failed.
        open is Held <==> exists|at: int|
            0 <= at < shown@.len() && (#[trigger] shown@[at]).account == account && shown@[at].room
                == room && shown@[at].target == target,
        open matches EventOpen::Held { number, ask } ==> exists|at: int|
            0 <= at < shown@.len() && (#[trigger] shown@[at]).account == account && shown@[at].room
                == room && shown@[at].target == target && shown@[at].number == number && (ask
                <==> shown@[at].load is Failed),
        // TL-24 again. A new panel takes the fresh number, which no panel
        // shown holds; and nothing is opened only where one holds it.
        open matches EventOpen::New { number } ==> number == fresh && forall|at: int|
            0 <= at < shown@.len() ==> (#[trigger] shown@[at]).number != number,
        open is Refused ==> exists|at: int|
            0 <= at < shown@.len() && (#[trigger] shown@[at]).number == fresh,
{
    // The first panel that holds the event, if one does.
    let mut i = 0;
    while i < shown.len()
        invariant
            0 <= i <= shown@.len(),
            forall|j: int|
                0 <= j < i ==> !spec_holds_target(#[trigger] shown@[j], account, room, target),
        decreases shown.len() - i,
    {
        let panel = shown[i];
        if panel.account == account && panel.room == room && same_target(panel.target, target) {
            return EventOpen::Held {
                number: panel.number,
                ask: matches!(panel.load, EventLoad::Failed),
            };
        }
        i += 1;
    }
    // No panel holds it: a new one, unless a panel holds the fresh number.
    let mut k = 0;
    while k < shown.len()
        invariant
            0 <= k <= shown@.len(),
            forall|j: int|
                0 <= j < shown@.len() ==> !spec_holds_target(
                    #[trigger] shown@[j],
                    account,
                    room,
                    target,
                ),
            forall|j: int| 0 <= j < k ==> (#[trigger] shown@[j]).number != fresh,
        decreases shown.len() - k,
    {
        if shown[k].number == fresh {
            return EventOpen::Refused;
        }
        k += 1;
    }
    EventOpen::New { number: fresh }
}

/// Whether two targets are the same event: the same variant with the same
/// number.
fn same_target(a: EventTarget, b: EventTarget) -> (same: bool)
    ensures
        same == (a == b),
{
    match (a, b) {
        (EventTarget::Pinned(x), EventTarget::Pinned(y))
        | (EventTarget::Thread(x), EventTarget::Thread(y))
        | (EventTarget::Link(x), EventTarget::Link(y)) => x == y,
        _ => false,
    }
}

/// TL-20, in values. Of thirty messages the last ten are places 20 to 29,
/// so a screen is near the end when it ends before place 21 or later; a
/// screen that ends past the list shows its last row; a selected place past
/// the list is no row; and a list of at most ten messages is near its end
/// at every row. Eighteen messages followed by twelve membership changes,
/// which nothing draws and the selection may not rest on (the case of the
/// audit of 2026-12-16, C-1, read from the end): `shift-g` selects place 17,
/// and a step there asks, as does a screen that ends below it; the screen
/// and the selection ask while fewer than ten messages stand after them.
/// Thirty such rows and nothing else are near the end everywhere.
pub proof fn lemma_tl20_cases()
    ensures
        PAGE_THRESHOLD == 10,
        ({
            let idle = NewerModel { outstanding: false, end_reached: false, stale: false };
            let out = NewerModel { outstanding: true, end_reached: false, stale: false };
            let ended = NewerModel { outstanding: false, end_reached: true, stale: false };
            let at = |end: Option<usize>, selected: Option<usize>|
                NewerSeen { visible_end: end, selected };
            let message = |i: int|
                ListRow { key: i as u64, kind: crate::key_pool::RowKind::Message };
            let rows = Seq::new(30, message);
            let trailing = Seq::new(
                30,
                |i: int|
                    ListRow {
                        key: i as u64,
                        kind: if i < 18 {
                            crate::key_pool::RowKind::Message
                        } else {
                            crate::key_pool::RowKind::Other
                        },
                    },
            );
            let blank = Seq::new(
                30,
                |i: int| ListRow { key: i as u64, kind: crate::key_pool::RowKind::Other },
            );
            // The screen: its last row is the one before the place given.
            &&& spec_newer_due(idle, rows, at(Some(30), None))
            &&& spec_newer_due(idle, rows, at(Some(21), None))
            &&& !spec_newer_due(idle, rows, at(Some(20), None))
            &&& !spec_newer_due(
                idle,
                rows,
                at(Some(1), None),
            )
            // A screen that ends past the list shows the list's last row;
            // one that ends before the first row shows none.
            &&& spec_newer_due(idle, rows, at(Some(31), None))
            &&& spec_newer_due(idle, rows, at(Some(45), None))
            &&& !spec_newer_due(
                idle,
                rows,
                at(Some(0), None),
            )
            // The selected row.
            &&& spec_newer_due(idle, rows, at(None, Some(29)))
            &&& spec_newer_due(idle, rows, at(None, Some(20)))
            &&& !spec_newer_due(idle, rows, at(None, Some(19)))
            &&& !spec_newer_due(idle, rows, at(None, Some(30)))
            &&& !spec_newer_due(
                idle,
                rows,
                at(None, Some(31)),
            )
            // Either is enough, and neither asks for nothing.
            &&& spec_newer_due(idle, rows, at(Some(6), Some(25)))
            &&& spec_newer_due(idle, rows, at(Some(26), Some(5)))
            &&& !spec_newer_due(idle, rows, at(Some(6), Some(5)))
            &&& !spec_newer_due(
                idle,
                rows,
                at(None, None),
            )
            // An empty list asks for nothing, whatever its screen is said
            // to hold.
            &&& !spec_newer_due(idle, rows.take(0), at(Some(1), None))
            &&& !spec_newer_due(idle, rows.take(0), at(Some(0), Some(0)))
            &&& !spec_newer_due(
                idle,
                rows.take(0),
                at(None, None),
            )
            // A short list is near its end everywhere.
            &&& spec_newer_due(idle, rows.take(5), at(Some(1), None))
            &&& spec_newer_due(idle, rows.take(10), at(Some(1), None))
            &&& !spec_newer_due(idle, rows.take(11), at(Some(1), None))
            &&& spec_newer_due(idle, rows.take(10), at(None, Some(0)))
            &&& !spec_newer_due(
                idle,
                rows.take(11),
                at(None, Some(0)),
            )
            // Rows nobody sees after the newest message.
            &&& spec_newer_due(idle, trailing, at(None, Some(17)))
            &&& spec_newer_due(idle, trailing, at(Some(18), None))
            &&& spec_newer_due(idle, trailing, at(Some(30), None))
            &&& spec_newer_due(idle, trailing, at(Some(9), None))
            &&& !spec_newer_due(idle, trailing, at(Some(8), None))
            &&& spec_newer_due(idle, trailing, at(None, Some(8)))
            &&& !spec_newer_due(
                idle,
                trailing,
                at(None, Some(7)),
            )
            // Nothing that can be selected.
            &&& spec_newer_due(idle, blank, at(Some(1), None))
            &&& spec_newer_due(
                idle,
                blank,
                at(None, Some(3)),
            )
            // Not while a request is out, and not past the end.
            &&& !spec_newer_due(out, rows, at(Some(30), Some(29)))
            &&& !spec_newer_due(out, trailing, at(None, Some(17)))
            &&& !spec_newer_due(
                ended,
                rows,
                at(Some(30), Some(29)),
            )
            // The step.
            &&& spec_newer_step(idle, rows, at(Some(30), None)) == out
            &&& spec_newer_step(idle, rows, at(Some(1), None)) == idle
            &&& spec_newer_step(out, rows, at(Some(30), None)) == out
            &&& spec_newer_step(ended, rows, at(Some(30), None)) == ended
        }),
{
    let message = |i: int| ListRow { key: i as u64, kind: crate::key_pool::RowKind::Message };
    let rows = Seq::new(30, message);
    let trailing = Seq::new(
        30,
        |i: int|
            ListRow {
                key: i as u64,
                kind: if i < 18 {
                    crate::key_pool::RowKind::Message
                } else {
                    crate::key_pool::RowKind::Other
                },
            },
    );
    let blank = Seq::new(
        30,
        |i: int| ListRow { key: i as u64, kind: crate::key_pool::RowKind::Other },
    );
    super::lemma_tl11_count_a_run_everywhere(rows, 0, 30);
    super::lemma_tl11_count_a_run_everywhere(rows.take(5), 0, 5);
    super::lemma_tl11_count_a_run_everywhere(rows.take(10), 0, 10);
    super::lemma_tl11_count_a_run_everywhere(rows.take(11), 0, 11);
    super::lemma_tl11_count_a_run_everywhere(trailing, 0, 18);
    super::lemma_tl11_count_a_run_everywhere(blank, 0, 0);
}

/// TL-20. When a page of newer rows is asked for: exactly when no request
/// is outstanding, the end is not reached, and the panel shows something
/// near the end. Stated over the places, apart from the count the
/// specification functions make: a panel that shows neither asks for
/// nothing, and neither does an empty list; a selected row with no row the
/// selection may rest on after it is near the end, and so is a screen that
/// ends with no such row after it; every row among the last ten is near
/// the end; where the selection may rest on each of the last ten rows, only
/// a row among them is; and where it may rest on every row, the rule is the
/// mirror's places, fewer than ten after it.
pub proof fn lemma_tl20_newer_rows_are_asked_near_the_end(
    watch: NewerModel,
    rows: Seq<ListRow>,
    seen: NewerSeen,
)
    ensures
        spec_newer_due(watch, rows, seen) <==> !watch.outstanding && !watch.end_reached
            && spec_near_end(rows, seen),
        !spec_near_end(rows, NewerSeen { visible_end: None, selected: None }),
        rows.len() == 0 ==> !spec_near_end(rows, seen),
        // Rows the selection may not rest on are not counted.
        (seen.selected matches Some(place) && place < rows.len() && forall|i: int|
            place < i < rows.len() ==> !super::spec_rests(rows, i)) ==> spec_near_end(rows, seen),
        0 < rows.len() && (seen.visible_end matches Some(end) && 0 < end && forall|i: int|
            end <= i < rows.len() ==> !super::spec_rests(rows, i)) ==> spec_near_end(rows, seen),
        // Every row among the last ten is near the end.
        0 < rows.len() && ((seen.visible_end matches Some(end) && 0 < end && rows.len() < end + 10)
            || (seen.selected matches Some(place) && place < rows.len() && rows.len() - place
            <= 10)) ==> spec_near_end(rows, seen),
        // Where the selection may rest on each of the last ten rows, only a
        // row among them is.
        10 <= rows.len() && (forall|i: int|
            rows.len() - 10 <= i < rows.len() ==> super::spec_rests(rows, i)) && spec_near_end(
            rows,
            seen,
        ) ==> (seen.visible_end matches Some(end) && 0 < end && rows.len() < end + 10) || (
        seen.selected matches Some(place) && place < rows.len() && rows.len() - place <= 10),
        // Where it may rest on every row: the mirror's places.
        (forall|i: int| 0 <= i < rows.len() ==> super::spec_rests(rows, i)) ==> (spec_near_end(
            rows,
            seen,
        ) <==> (seen.visible_end matches Some(end) && 0 < end && 0 < rows.len() && rows.len() < end
            + 10) || (seen.selected matches Some(place) && place < rows.len() && rows.len() - place
            <= 10)),
{
    let len = rows.len() as int;
    if let Some(end) = seen.visible_end {
        super::lemma_tl15_none(rows, end as int, len);
        if end <= len {
            super::lemma_tl15_all(rows, end as int, len);
            if 10 <= len && end <= len - 10 {
                super::lemma_tl15_split(rows, end as int, len - 10, len);
                super::lemma_tl15_all(rows, len - 10, len);
            }
        }
    }
    if let Some(place) = seen.selected {
        if place < len {
            super::lemma_tl15_none(rows, place + 1, len);
            super::lemma_tl15_all(rows, place + 1, len);
            if place + 1 <= len - 10 {
                super::lemma_tl15_split(rows, place + 1, len - 10, len);
                super::lemma_tl15_all(rows, len - 10, len);
            }
        }
    }
}

/// TL-21. One request for newer rows at a time. A step that asks leaves a
/// request outstanding; while one is outstanding no step asks, whatever the
/// panel shows and whatever rows it holds; a step that does not ask and a
/// replaced list leave an outstanding request outstanding; and only an
/// answer ends it. So of two steps with no answer between them at most one
/// asks. After a failed request a later step may ask again.
pub proof fn lemma_tl21_one_request_at_a_time(
    watch: NewerModel,
    rows: Seq<ListRow>,
    seen: NewerSeen,
    later_rows: Seq<ListRow>,
    later: NewerSeen,
    outcome: NewerOutcome,
)
    ensures
        spec_newer_due(watch, rows, seen) ==> spec_newer_step(watch, rows, seen).outstanding,
        watch.outstanding ==> !spec_newer_due(watch, rows, seen) && spec_newer_step(
            watch,
            rows,
            seen,
        ) == watch,
        watch.outstanding ==> spec_newer_replaced(watch).outstanding,
        !spec_newer_answered(watch, outcome).outstanding,
        !watch.outstanding ==> spec_newer_answered(watch, outcome) == watch,
        !(spec_newer_due(watch, rows, seen) && spec_newer_due(
            spec_newer_step(watch, rows, seen),
            later_rows,
            later,
        )),
        !(spec_newer_due(watch, rows, seen) && spec_newer_due(
            spec_newer_replaced(spec_newer_step(watch, rows, seen)),
            later_rows,
            later,
        )),
        spec_newer_due(watch, rows, seen) ==> spec_newer_due(
            spec_newer_answered(spec_newer_step(watch, rows, seen), NewerOutcome::Failed),
            rows,
            seen,
        ),
{
}

/// TL-22. The end of the timeline. Once it is reached no step asks, until
/// the list is replaced. It is reached only by an answer that says so, to a
/// request that was asked for after the list was last replaced: an answer
/// that says otherwise, a failed request, an answer nobody waits for and an
/// answer to a request the list was replaced under leave it as it was. A
/// replaced list forgets it.
pub proof fn lemma_tl22_nothing_is_asked_past_the_end(
    watch: NewerModel,
    rows: Seq<ListRow>,
    seen: NewerSeen,
    outcome: NewerOutcome,
)
    ensures
        watch.end_reached ==> !spec_newer_due(watch, rows, seen),
        spec_newer_answered(watch, outcome).end_reached <==> watch.end_reached || (watch.outstanding
            && !watch.stale && outcome == (NewerOutcome::Loaded { reached_end: true })),
        !spec_newer_replaced(watch).end_reached,
        spec_newer_due(watch, rows, seen) ==> {
            let asked = spec_newer_step(watch, rows, seen);
            &&& spec_newer_answered(asked, NewerOutcome::Loaded { reached_end: true }).end_reached
            &&& !spec_newer_answered(asked, NewerOutcome::Loaded { reached_end: false }).end_reached
            &&& !spec_newer_answered(asked, NewerOutcome::Failed).end_reached
            &&& !spec_newer_answered(
                spec_newer_replaced(asked),
                NewerOutcome::Loaded { reached_end: true },
            ).end_reached
            &&& spec_newer_due(
                spec_newer_answered(
                    spec_newer_replaced(asked),
                    NewerOutcome::Loaded { reached_end: true },
                ),
                rows,
                seen,
            )
        },
{
}

/// TL-23 and TL-24, in values. Account 1 holds three event panels: number
/// 10 on pinned entry 5 of room 3, shown; number 11 on thread 5 of room 3,
/// failed; and number 12 on pinned entry 5 of room 4, asked for.
pub proof fn lemma_tl23_cases()
    ensures
        ({
            let pinned = EventTarget::Pinned(5);
            let thread = EventTarget::Thread(5);
            let shown = seq![
                EventPanel {
                    account: 1,
                    room: 3,
                    target: pinned,
                    number: 10,
                    load: EventLoad::Shown,
                },
                EventPanel {
                    account: 1,
                    room: 3,
                    target: thread,
                    number: 11,
                    load: EventLoad::Failed,
                },
                EventPanel {
                    account: 1,
                    room: 4,
                    target: pinned,
                    number: 12,
                    load: EventLoad::Asked,
                },
            ];
            // A panel that shows the event is shown again and not asked
            // for.
            &&& spec_event_open(shown, 1, 3, pinned, 20, EventOpen::Held { number: 10, ask: false })
            &&& !spec_event_open(shown, 1, 3, pinned, 20, EventOpen::Held { number: 10, ask: true })
            &&& !spec_event_open(
                shown,
                1,
                3,
                pinned,
                20,
                EventOpen::New { number: 20 },
            )
            // One that was asked for and has no answer yet is not asked
            // for again.
            &&& spec_event_open(
                shown,
                1,
                4,
                pinned,
                20,
                EventOpen::Held { number: 12, ask: false },
            )
            // One that failed is asked for again, under its number.
            &&& spec_event_open(shown, 1, 3, thread, 20, EventOpen::Held { number: 11, ask: true })
            &&& !spec_event_open(
                shown,
                1,
                3,
                thread,
                20,
                EventOpen::Held { number: 11, ask: false },
            )
            &&& !spec_event_open(
                shown,
                1,
                3,
                thread,
                20,
                EventOpen::Held { number: 10, ask: true },
            )
            // The same numbers under another kind of target, in another
            // room or of another account are another event: a new panel,
            // under the fresh number.
            &&& spec_event_open(
                shown,
                1,
                3,
                EventTarget::Link(5),
                20,
                EventOpen::New { number: 20 },
            )
            &&& spec_event_open(shown, 1, 5, pinned, 20, EventOpen::New { number: 20 })
            &&& spec_event_open(shown, 2, 3, pinned, 20, EventOpen::New { number: 20 })
            &&& !spec_event_open(
                shown,
                2,
                3,
                pinned,
                20,
                EventOpen::Held { number: 10, ask: false },
            )
            &&& !spec_event_open(
                shown,
                2,
                3,
                pinned,
                20,
                EventOpen::New { number: 21 },
            )
            // A fresh number a panel holds opens nothing.
            &&& spec_event_open(shown, 2, 3, pinned, 11, EventOpen::Refused)
            &&& !spec_event_open(shown, 2, 3, pinned, 11, EventOpen::New { number: 11 })
            &&& !spec_event_open(
                shown,
                2,
                3,
                pinned,
                20,
                EventOpen::Refused,
            )
            // But an event a panel holds is shown there whatever the
            // fresh number is.
            &&& spec_event_open(
                shown,
                1,
                3,
                pinned,
                11,
                EventOpen::Held { number: 10, ask: false },
            )
            // With no panel held, any event opens a new one.
            &&& spec_event_open(
                Seq::<EventPanel>::empty(),
                1,
                3,
                pinned,
                0,
                EventOpen::New { number: 0 },
            )
        }),
{
}

/// TL-23, in values, for one reading alone: of two panels that hold one
/// event, the first listed is shown (reading 31 of verification.md §36,
/// which Q321 holds). Panel 10, which shows its rows, and panel 11, which
/// failed, both hold pinned entry 5 of room 3 for account 1. Whichever of
/// the two is listed first is the one shown, under its own number and
/// asked for again exactly when it failed, and a panel of another event
/// listed before both changes nothing. This lemma states the reading and
/// nothing else, so an answer to Q321 that changes the reading changes
/// this statement and the one conjunct of `spec_event_open`.
pub proof fn lemma_tl23_of_two_panels_the_first_listed_is_shown()
    ensures
        ({
            let pinned = EventTarget::Pinned(5);
            let showing = EventPanel {
                account: 1,
                room: 3,
                target: pinned,
                number: 10,
                load: EventLoad::Shown,
            };
            let failed = EventPanel {
                account: 1,
                room: 3,
                target: pinned,
                number: 11,
                load: EventLoad::Failed,
            };
            let other = EventPanel {
                account: 1,
                room: 3,
                target: EventTarget::Thread(5),
                number: 12,
                load: EventLoad::Asked,
            };
            // The panel that shows its rows is listed first: it is shown,
            // and nothing is asked for.
            &&& spec_event_open(
                seq![showing, failed],
                1,
                3,
                pinned,
                20,
                EventOpen::Held { number: 10, ask: false },
            )
            &&& !spec_event_open(
                seq![showing, failed],
                1,
                3,
                pinned,
                20,
                EventOpen::Held { number: 11, ask: true },
            )
            &&& !spec_event_open(
                seq![showing, failed],
                1,
                3,
                pinned,
                20,
                EventOpen::Held { number: 10, ask: true },
            )
            // The failed panel is listed first: it is shown, and asked for
            // again.
            &&& spec_event_open(
                seq![failed, showing],
                1,
                3,
                pinned,
                20,
                EventOpen::Held { number: 11, ask: true },
            )
            &&& !spec_event_open(
                seq![failed, showing],
                1,
                3,
                pinned,
                20,
                EventOpen::Held { number: 10, ask: false },
            )
            &&& !spec_event_open(
                seq![failed, showing],
                1,
                3,
                pinned,
                20,
                EventOpen::Held { number: 11, ask: false },
            )
            // A panel of another event listed before both is not the first
            // that holds this one.
            &&& spec_event_open(
                seq![other, failed, showing],
                1,
                3,
                pinned,
                20,
                EventOpen::Held { number: 11, ask: true },
            )
            &&& !spec_event_open(
                seq![other, failed, showing],
                1,
                3,
                pinned,
                20,
                EventOpen::Held { number: 10, ask: false },
            )
            &&& !spec_event_open(
                seq![other, failed, showing],
                1,
                3,
                pinned,
                20,
                EventOpen::Held { number: 12, ask: false },
            )
        }),
{
}

/// TL-23 and TL-24. The rule gives one answer: two answers it allows for
/// the same panels, event and fresh number are the same answer.
pub proof fn lemma_tl23_one_answer(
    shown: Seq<EventPanel>,
    account: u64,
    room: u64,
    target: EventTarget,
    fresh: u64,
    open: EventOpen,
    other: EventOpen,
)
    ensures
        spec_event_open(shown, account, room, target, fresh, open) && spec_event_open(
            shown,
            account,
            room,
            target,
            fresh,
            other,
        ) ==> open == other,
{
}

/// TL-23. An event is asked for once. Once the shell has carried an answer
/// that opened or showed a panel out, opening the same event again,
/// whatever the fresh number then is, shows the same panel, under the same
/// number, and asks for nothing: also right after a failed panel was asked
/// for again, before its timeline answered.
pub proof fn lemma_tl23_a_second_open_asks_nothing(
    shown: Seq<EventPanel>,
    account: u64,
    room: u64,
    target: EventTarget,
    fresh: u64,
    open: EventOpen,
    later_fresh: u64,
    later: EventOpen,
)
    ensures
        spec_event_open(shown, account, room, target, fresh, open) && !(open is Refused)
            && spec_event_open(
            spec_after_open(shown, account, room, target, open),
            account,
            room,
            target,
            later_fresh,
            later,
        ) ==> later == (EventOpen::Held {
            number: match open {
                EventOpen::Held { number, ask } => number,
                EventOpen::New { number } => number,
                EventOpen::Refused => 0,
            },
            ask: false,
        }),
{
    let after = spec_after_open(shown, account, room, target, open);
    if spec_event_open(shown, account, room, target, fresh, open) && !(open is Refused)
        && spec_event_open(after, account, room, target, later_fresh, later) {
        // The number the answer showed or opened, and the place of the
        // first panel that holds the event once the answer is carried out:
        // the first that held it, or the new panel.
        let number = match open {
            EventOpen::Held { number, .. } => number,
            EventOpen::New { number } => number,
            EventOpen::Refused => 0,
        };
        let first: int = match open {
            EventOpen::Held { number, ask } => choose|at: int|
                {
                    &&& 0 <= at < shown.len()
                    &&& spec_holds_target(#[trigger] shown[at], account, room, target)
                    &&& forall|j: int|
                        0 <= j < at ==> !spec_holds_target(
                            #[trigger] shown[j],
                            account,
                            room,
                            target,
                        )
                    &&& number == shown[at].number
                    &&& ask == (shown[at].load is Failed)
                },
            _ => shown.len() as int,
        };
        // Carrying the answer out changes no panel's account, room, event
        // or number.
        assert forall|j: int| 0 <= j < shown.len() implies spec_holds_target(
            #[trigger] after[j],
            account,
            room,
            target,
        ) == spec_holds_target(shown[j], account, room, target) by {}
        assert(0 <= first < after.len());
        assert(spec_holds_target(after[first], account, room, target));
        assert(after[first].number == number);
        assert(!(after[first].load is Failed));
        assert forall|j: int| 0 <= j < first implies !spec_holds_target(
            #[trigger] after[j],
            account,
            room,
            target,
        ) by {}
        // So the later answer finds that panel first.
        match later {
            EventOpen::Held { number: later_number, ask: later_ask } => {
                let at = choose|at: int|
                    {
                        &&& 0 <= at < after.len()
                        &&& spec_holds_target(#[trigger] after[at], account, room, target)
                        &&& forall|j: int|
                            0 <= j < at ==> !spec_holds_target(
                                #[trigger] after[j],
                                account,
                                room,
                                target,
                            )
                        &&& later_number == after[at].number
                        &&& later_ask == (after[at].load is Failed)
                    };
                if at < first {
                    assert(!spec_holds_target(after[at], account, room, target));
                } else if first < at {
                    assert(!spec_holds_target(after[first], account, room, target));
                }
                assert(at == first);
            },
            _ => {
                assert(!spec_holds_target(after[first], account, room, target));
            },
        }
    }
}

/// TL-24. The panels stay apart. Where no two panels the shell holds hold
/// one event, and no two hold one number, the same is so once an answer is
/// carried out; a new panel is one more panel, held under the fresh number
/// for the event asked for; and every other answer leaves the number of
/// panels, and every panel's account, room, event and number, as they
/// were.
pub proof fn lemma_tl24_the_panels_stay_apart(
    shown: Seq<EventPanel>,
    account: u64,
    room: u64,
    target: EventTarget,
    fresh: u64,
    open: EventOpen,
)
    ensures
        spec_event_open(shown, account, room, target, fresh, open) ==> {
            let after = spec_after_open(shown, account, room, target, open);
            &&& (forall|a: int, b: int|
                0 <= a < b < shown.len() ==> (#[trigger] shown[a]).number != (
                #[trigger] shown[b]).number) ==> (forall|a: int, b: int|
                0 <= a < b < after.len() ==> (#[trigger] after[a]).number != (
                #[trigger] after[b]).number)
            &&& (forall|a: int, b: int|
                0 <= a < b < shown.len() ==> !spec_holds_target(
                    #[trigger] shown[a],
                    (#[trigger] shown[b]).account,
                    shown[b].room,
                    shown[b].target,
                )) ==> (forall|a: int, b: int|
                0 <= a < b < after.len() ==> !spec_holds_target(
                    #[trigger] after[a],
                    (#[trigger] after[b]).account,
                    after[b].room,
                    after[b].target,
                ))
            &&& open is New ==> after.len() == shown.len() + 1 && after[shown.len() as int] == (
            EventPanel { account, room, target, number: fresh, load: EventLoad::Asked })
            &&& !(open is New) ==> after.len() == shown.len()
            &&& forall|i: int|
                0 <= i < shown.len() ==> (#[trigger] after[i]).account == shown[i].account
                    && after[i].room == shown[i].room && after[i].target == shown[i].target
                    && after[i].number == shown[i].number
        },
{
}

} // verus!
