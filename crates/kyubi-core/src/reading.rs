// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Reading a room (D520, D521): where a timeline opens, under which line, and
//! what the buttons over its messages show and do.
//!
//! Component 119 of [verification.md](../../../docs/verification.md),
//! properties RR-1 to RR-13. A panel's rows stand in the order of its list,
//! oldest first, and are named by interned keys, never by an event ID; the
//! event a receipt stands on is an interned number too.
//!
//! - [`entry`] says whether a panel that comes before the reader opens, and
//!   whether its view goes to the first new row then, or whether it only
//!   reads the receipt again.
//! - [`Reading`] holds what one panel's reader has seen since the room
//!   opened: the account's receipt, the search for its row, the line "New
//!   messages", the mentions and the newest new row that were on screen, and
//!   the places jumps were made from.
//! - [`Reading::opened`], [`Reading::look`] and [`Reading::read_again`] take
//!   up the receipt and answer what the panel does next ([`Next`]): go to the
//!   first new row, ask for a page of older ones, wait, or nothing. The
//!   reader ends a search by acting ([`Reading::acted`]).
//! - The panel tells it what was drawn and where the reader went, and asks it
//!   what the buttons show ([`Reading::buttons`]), where they lead, and
//!   whether it may count as showing its newest message
//!   ([`Reading::shows_newest`]).
//!
//! No function has a precondition, and none panics where rows, keys and
//! screen are out of step: a key that no row has and a place past the end are
//! answered as the contracts say. Of rows with one key the first is meant.
use crate::key_pool::RowKind;
#[cfg(verus_only)]
use crate::key_pool::spec_selectable;
use crate::timeline_list::{PageOutcome, Screen};
use vstd::prelude::*;

verus! {

/// The first place from `from` up to `end` that `picks` takes.
pub closed spec fn spec_first(picks: spec_fn(int) -> bool, from: int, end: int) -> Option<int>
    decreases end - from,
{
    if from >= end {
        None
    } else if picks(from) {
        Some(from)
    } else {
        spec_first(picks, from + 1, end)
    }
}

/// The last place from `from` up to `end` that `picks` takes.
pub closed spec fn spec_last(picks: spec_fn(int) -> bool, from: int, end: int) -> Option<int>
    decreases end - from,
{
    if from >= end {
        None
    } else if picks(end - 1) {
        Some(end - 1)
    } else {
        spec_last(picks, from, end - 1)
    }
}

/// How many places from `from` up to `end` `picks` takes.
pub closed spec fn spec_count(picks: spec_fn(int) -> bool, from: int, end: int) -> nat
    decreases end - from,
{
    if from >= end {
        0
    } else {
        spec_count(picks, from, end - 1) + if picks(end - 1) {
            1nat
        } else {
            0nat
        }
    }
}

/// The place of a key: that of the first row that has it.
pub closed spec fn spec_place(rows: Seq<ReadRow>, key: u64) -> Option<int> {
    spec_first(|i: int| rows[i].key == key, 0, rows.len() as int)
}

/// RR-1. Whether the row a mark stands on is not among the rows.
pub closed spec fn spec_unplaced(rows: Seq<ReadRow>, mark: Mark) -> bool {
    match mark {
        Mark::Row(key) => spec_place(rows, key) is None,
        Mark::Before => true,
        Mark::Nowhere => false,
    }
}

/// RR-1. Whether the row at a place is new to a reader with this mark: it
/// stands after the mark's row, or anywhere where that is not loaded, is not
/// the account's own, and is one the selection may rest on (KS-35).
pub closed spec fn spec_new(rows: Seq<ReadRow>, mark: Mark, i: int) -> bool {
    &&& 0 <= i < rows.len()
    &&& !rows[i].own && spec_selectable(rows[i].kind)
    &&& match mark {
        Mark::Row(key) => match spec_place(rows, key) {
            Some(at) => at < i,
            None => true,
        },
        Mark::Before => true,
        Mark::Nowhere => false,
    }
}

/// RR-1. The first new row, by its place.
pub closed spec fn spec_first_new(rows: Seq<ReadRow>, mark: Mark) -> Option<int> {
    spec_first(|i: int| spec_new(rows, mark, i), 0, rows.len() as int)
}

/// The number of the event a receipt stands on.
pub closed spec fn spec_event(read: ReadUpTo) -> Option<u64> {
    match read {
        ReadUpTo::Row { event, .. } | ReadUpTo::Earlier { event } => Some(event),
        ReadUpTo::Never => None,
    }
}

/// RR-3. The mark a receipt sets. Where the account has none, the newest row
/// stands for it.
pub closed spec fn spec_mark(rows: Seq<ReadRow>, read: ReadUpTo) -> Mark {
    match read {
        ReadUpTo::Row { key, .. } => Mark::Row(key),
        ReadUpTo::Earlier { .. } => Mark::Before,
        ReadUpTo::Never => if rows.len() > 0 {
            Mark::Row(rows.last().key)
        } else {
            Mark::Nowhere
        },
    }
}

/// RR-3. The key of the row the line stands over, for this mark: the first
/// new row's, and none while the mark's own row is not loaded.
pub closed spec fn spec_line(rows: Seq<ReadRow>, mark: Mark) -> Option<u64> {
    match spec_first_new(rows, mark) {
        Some(i) if !spec_unplaced(rows, mark) => Some(rows[i].key),
        _ => None,
    }
}

/// RR-3. A reader who has seen nothing yet, with these places to go back to.
/// Without a receipt there is no line.
pub closed spec fn spec_start(
    rows: Seq<ReadRow>,
    read: ReadUpTo,
    opening: Opening,
    jumps: Seq<u64>,
) -> ReadingModel {
    ReadingModel {
        opening,
        event: spec_event(read),
        mark: spec_mark(rows, read),
        line: if read is Never {
            None
        } else {
            spec_line(rows, spec_mark(rows, read))
        },
        reached: false,
        seen: None,
        mentions: ISet::empty(),
        jumps,
    }
}

/// RR-2. One step of the search for the receipt's row, by a reader who has
/// seen nothing yet: who they are then, and what the panel does next. `pages`
/// were asked for so far, `out` says that one is not answered yet, and
/// `ended` that none is to be asked for any more.
pub closed spec fn spec_sought(
    rows: Seq<ReadRow>,
    read: ReadUpTo,
    jumps: Seq<u64>,
    pages: u32,
    out: bool,
    ended: bool,
    lands: bool,
) -> (ReadingModel, Next) {
    let settled = spec_start(rows, read, Opening::Settled, jumps);
    let here = match read {
        ReadUpTo::Row { key, .. } => spec_place(rows, key) is Some,
        ReadUpTo::Earlier { .. } => false,
        ReadUpTo::Never => rows.len() > 0,
    };
    if here {
        match spec_first_new(rows, spec_mark(rows, read)) {
            Some(i) if lands && read is Row => (settled, Next::Land(i as usize)),
            _ => (settled, Next::Nothing),
        }
    } else if !(read is Earlier) || out {
        (spec_start(rows, read, Opening::Looking { pages, out, lands }, jumps), Next::Wait)
    } else if ended || pages >= OPENING_PAGES {
        (settled, Next::Nothing)
    } else {
        let asked = Opening::Looking { pages: (pages + 1) as u32, out: true, lands };
        (spec_start(rows, read, asked, jumps), Next::Older)
    }
}

/// RR-3. A room that opens.
pub closed spec fn spec_opened(rows: Seq<ReadRow>, read: ReadUpTo, lands: bool) -> (
    ReadingModel,
    Next,
) {
    if lands {
        spec_sought(rows, read, Seq::empty(), 0, false, false, true)
    } else {
        (spec_start(rows, read, Opening::Settled, Seq::empty()), Next::Nothing)
    }
}

/// RR-5. The reader once the receipt they hold is named at a loaded row: the
/// mark stands there, and the line where it would had the room opened now if
/// the mark was not loaded before. Nothing that was seen is taken back.
pub closed spec fn spec_placed(
    state: ReadingModel,
    rows: Seq<ReadRow>,
    read: ReadUpTo,
) -> ReadingModel {
    match read {
        ReadUpTo::Row { key, event } if state.event == Some(event) && spec_place(
            rows,
            key,
        ) is Some => ReadingModel {
            mark: Mark::Row(key),
            line: if spec_unplaced(rows, state.mark) {
                spec_line(rows, Mark::Row(key))
            } else {
                state.line
            },
            ..state
        },
        _ => state,
    }
}

/// RR-2, RR-5. The reader once rows came or a page was answered: while the
/// room looks for its mark one step of the search, and later the mark's row
/// if it is loaded by now.
pub closed spec fn spec_look(
    state: ReadingModel,
    rows: Seq<ReadRow>,
    read: ReadUpTo,
    page: Option<PageOutcome>,
) -> (ReadingModel, Next) {
    match state.opening {
        Opening::Looking { pages, out, lands } => spec_sought(
            rows,
            read,
            state.jumps,
            pages,
            out && page is None,
            match page {
                Some(PageOutcome::Loaded { reached_start }) => reached_start,
                Some(PageOutcome::Failed) => true,
                None => false,
            },
            lands,
        ),
        Opening::Settled => (spec_placed(state, rows, read), Next::Nothing),
    }
}

/// RR-4. Whether the row of the receipt held is among the rows. The row that
/// stands for a missing receipt is none.
pub closed spec fn spec_holds(state: ReadingModel, rows: Seq<ReadRow>) -> bool {
    state.event is Some && state.mark is Row && !spec_unplaced(rows, state.mark)
}

/// RR-4. Whether a receipt that was read again starts the reader over: a row
/// is new to it, and either it stands on another event than the one held, or
/// it draws a line for a reader who holds none. One on another event that is
/// not loaded does not while the row of the one held is: it is ahead of the
/// rows. One on the same event does only where its row and the mark's are
/// loaded: a mark that is found is [`spec_placed`]'s, and one that is not
/// loaded was looked for.
pub closed spec fn spec_starts_over(
    state: ReadingModel,
    rows: Seq<ReadRow>,
    read: ReadUpTo,
) -> bool {
    &&& state.opening is Settled
    &&& !(read is Never)
    &&& spec_first_new(rows, spec_mark(rows, read)) is Some
    &&& if spec_event(read) != state.event {
        !(read is Earlier && spec_holds(state, rows))
    } else {
        state.line is None && spec_holds(state, rows) && !spec_unplaced(rows, spec_mark(rows, read))
    }
}

/// RR-4. The reader once their receipt was read again.
pub closed spec fn spec_again(state: ReadingModel, rows: Seq<ReadRow>, read: ReadUpTo) -> (
    ReadingModel,
    Next,
) {
    if spec_starts_over(state, rows, read) {
        spec_sought(rows, read, state.jumps, 0, false, false, false)
    } else {
        spec_look(state, rows, read, None)
    }
}

/// Whether a place is that of a row on screen.
pub open spec fn spec_on_screen(rows: Seq<ReadRow>, screen: Screen, i: int) -> bool {
    0 <= i < rows.len() && screen.first <= i < screen.end
}

/// Whether a row on screen has a key.
pub open spec fn spec_shows(rows: Seq<ReadRow>, screen: Screen, key: u64) -> bool {
    exists|i: int| #[trigger] spec_on_screen(rows, screen, i) && rows[i].key == key
}

/// RR-7. Whether the newest message is below the view: a row the selection
/// may rest on stands there, whoever sent it.
pub closed spec fn spec_newest_below(rows: Seq<ReadRow>, screen: Screen) -> bool {
    spec_first(|i: int| spec_selectable(rows[i].kind), screen.end as int, rows.len() as int) is Some
}

/// RR-6. The newest new row that was on screen, once these rows are: the last
/// new one of them, unless the one before is loaded and stands no earlier.
pub closed spec fn spec_seen(state: ReadingModel, rows: Seq<ReadRow>, screen: Screen) -> Option<
    u64,
> {
    let last = spec_last(
        |i: int| spec_on_screen(rows, screen, i) && spec_new(rows, state.mark, i),
        0,
        rows.len() as int,
    );
    match last {
        None => state.seen,
        Some(i) => if spec_after(rows, state.seen, i) {
            Some(rows[i].key)
        } else {
            state.seen
        },
    }
}

/// RR-6. Whether a place is after the row `seen` names: also where none is
/// named and where no row has the key.
pub closed spec fn spec_after(rows: Seq<ReadRow>, seen: Option<u64>, i: int) -> bool {
    match seen {
        Some(key) => match spec_place(rows, key) {
            Some(at) => at < i,
            None => true,
        },
        None => true,
    }
}

/// RR-6, RR-9. The reader once the rows on screen were shown to them: as they
/// were while the room looks for its mark.
pub closed spec fn spec_drawn(
    state: ReadingModel,
    rows: Seq<ReadRow>,
    screen: Screen,
) -> ReadingModel {
    if state.opening is Looking {
        state
    } else {
        ReadingModel {
            reached: state.reached || (state.line matches Some(key) && spec_shows(
                rows,
                screen,
                key,
            )),
            seen: spec_seen(state, rows, screen),
            mentions: state.mentions.union(
                ISet::new(
                    |key: u64|
                        exists|i: int| #[trigger]
                            spec_on_screen(rows, screen, i) && rows[i].mention && rows[i].key
                                == key,
                ),
            ),
            jumps: if spec_newest_below(rows, screen) {
                state.jumps
            } else {
                Seq::empty()
            },
            ..state
        }
    }
}

/// RR-7. Whether the way to the first new message is shown.
pub closed spec fn spec_first_shown(
    state: ReadingModel,
    rows: Seq<ReadRow>,
    screen: Screen,
) -> bool {
    state.opening is Settled && !state.reached && match state.line {
        Some(key) => !spec_shows(rows, screen, key),
        None => spec_unplaced(rows, state.mark),
    }
}

/// RR-7. How many new rows stand below the screen and after the newest new
/// row that was on it.
pub closed spec fn spec_new_below(state: ReadingModel, rows: Seq<ReadRow>, screen: Screen) -> nat {
    spec_count(
        |i: int| spec_new(rows, state.mark, i) && spec_after(rows, state.seen, i),
        screen.end as int,
        rows.len() as int,
    )
}

/// RR-8. Whether the row at a place is a new mention that has not been on
/// screen and is not there now.
pub closed spec fn spec_waiting(
    state: ReadingModel,
    rows: Seq<ReadRow>,
    screen: Screen,
    i: int,
) -> bool {
    &&& spec_new(rows, state.mark, i)
    &&& rows[i].mention && !state.mentions.contains(rows[i].key)
    &&& !spec_on_screen(rows, screen, i)
}

/// RR-8. How many mentions wait.
pub closed spec fn spec_mentions(state: ReadingModel, rows: Seq<ReadRow>, screen: Screen) -> nat {
    spec_count(|i: int| spec_waiting(state, rows, screen, i), 0, rows.len() as int)
}

/// RR-8. The next mention: the first that waits below the screen, or else the
/// first of all that wait.
pub closed spec fn spec_next_mention(
    state: ReadingModel,
    rows: Seq<ReadRow>,
    screen: Screen,
) -> Option<int> {
    let waits = |i: int| spec_waiting(state, rows, screen, i);
    match spec_first(waits, screen.end as int, rows.len() as int) {
        Some(i) => Some(i),
        None => spec_first(waits, 0, rows.len() as int),
    }
}

/// RR-9. The place a jump is made from: that of the row it was made from
/// where that is loaded, or else of the lowest one on screen that the
/// selection may rest on.
pub closed spec fn spec_origin(rows: Seq<ReadRow>, screen: Screen, from: Option<u64>) -> Option<
    int,
> {
    let row = match from {
        Some(key) => spec_place(rows, key),
        None => None,
    };
    match row {
        Some(i) => Some(i),
        None => spec_last(
            |i: int| spec_on_screen(rows, screen, i) && spec_selectable(rows[i].kind),
            0,
            rows.len() as int,
        ),
    }
}

/// RR-9. The places to go back to once `key` was noted: the newest [`JUMPS`]
/// of them, and no key twice in a row.
pub closed spec fn spec_noted(jumps: Seq<u64>, key: u64) -> Seq<u64> {
    let all = jumps.push(key);
    if jumps.len() > 0 && jumps.last() == key {
        jumps
    } else if all.len() <= JUMPS {
        all
    } else {
        all.skip(all.len() - JUMPS)
    }
}

/// RR-9. The reader once they jumped to the row `to`: a jump up is noted, and
/// any ends the search for the mark.
pub closed spec fn spec_jumped(
    state: ReadingModel,
    rows: Seq<ReadRow>,
    screen: Screen,
    from: Option<u64>,
    to: u64,
) -> ReadingModel {
    ReadingModel {
        opening: Opening::Settled,
        jumps: match (spec_origin(rows, screen, from), spec_place(rows, to)) {
            (Some(o), Some(t)) if t < o => spec_noted(state.jumps, rows[o].key),
            _ => state.jumps,
        },
        ..state
    }
}

/// RR-9. The newest of the places to go back to whose row stands below the
/// screen, by its index.
pub closed spec fn spec_back(jumps: Seq<u64>, rows: Seq<ReadRow>, screen: Screen) -> Option<int> {
    spec_last(
        |j: int| spec_place(rows, jumps[j]) matches Some(i) && i >= screen.end,
        0,
        jumps.len() as int,
    )
}

/// RR-10. The new key of a row: what the first pair with the old one names,
/// or the old one where there is none.
pub closed spec fn spec_moved(moved: Seq<(u64, u64)>, key: u64) -> u64 {
    match spec_first(|i: int| moved[i].0 == key, 0, moved.len() as int) {
        Some(i) => moved[i].1,
        None => key,
    }
}

/// RR-10. The reader with the rows' new keys in place of the old.
pub closed spec fn spec_carried(state: ReadingModel, moved: Seq<(u64, u64)>) -> ReadingModel {
    ReadingModel {
        opening: state.opening,
        event: state.event,
        mark: match state.mark {
            Mark::Row(key) => Mark::Row(spec_moved(moved, key)),
            other => other,
        },
        line: match state.line {
            Some(key) => Some(spec_moved(moved, key)),
            None => None,
        },
        reached: state.reached,
        seen: match state.seen {
            Some(key) => Some(spec_moved(moved, key)),
            None => None,
        },
        mentions: ISet::new(
            |new: u64|
                exists|key: u64| #[trigger]
                    state.mentions.contains(key) && spec_moved(moved, key) == new,
        ),
        jumps: Seq::new(state.jumps.len(), |j: int| spec_moved(moved, state.jumps[j])),
    }
}

/// RR-12. How a panel that comes before the reader is taken up.
pub closed spec fn spec_entry(arrival: Arrival) -> Entry {
    if arrival.new || (arrival.from_behind && arrival.at_newest) {
        Entry::Opens { lands: !arrival.placed }
    } else {
        Entry::ReadsAgain
    }
}

/// Whether a row shows a message, whoever sent it, in literal terms: a
/// message, an undecryptable one, or what a module or the fallback draws.
pub open spec fn spec_message(row: ReadRow) -> bool {
    row.kind is Message || row.kind is Undecryptable || row.kind is Module || row.kind is Fallback
}

/// Whether a key stands at a place, in the terms of the rows themselves: the
/// first row that has it is there.
pub open spec fn spec_stands(rows: Seq<ReadRow>, key: u64, at: int) -> bool {
    &&& 0 <= at < rows.len()
    &&& rows[at].key == key
    &&& forall|j: int| 0 <= j < at ==> (#[trigger] rows[j]).key != key
}

/// RR-1, in the terms of the rows themselves: whether the mark stands before
/// every loaded row, or on a row whose key none of them has.
pub open spec fn spec_not_loaded(rows: Seq<ReadRow>, mark: Mark) -> bool {
    mark is Before || (mark matches Mark::Row(key) && forall|j: int|
        0 <= j < rows.len() ==> (#[trigger] rows[j]).key != key)
}

/// RR-4, in the terms of the rows themselves: whether there is a receipt held
/// and one of the rows is its mark's.
pub open spec fn spec_held_there(rows: Seq<ReadRow>, state: ReadingModel) -> bool {
    &&& state.event is Some
    &&& state.mark matches Mark::Row(key) && exists|j: int|
        0 <= j < rows.len() && (#[trigger] rows[j]).key == key
}

/// RR-1, in the terms of the rows themselves: a message of somebody else
/// after the row the mark stands on. Every one is after a mark that is not
/// loaded, and none where there is no mark.
pub open spec fn spec_unread(rows: Seq<ReadRow>, mark: Mark, i: int) -> bool {
    &&& 0 <= i < rows.len()
    &&& !rows[i].own && spec_message(rows[i])
    &&& spec_not_loaded(rows, mark) || (mark matches Mark::Row(key) && exists|at: int|
        at < i && #[trigger] spec_stands(rows, key, at))
}

/// RR-1. Whether a place is that of the first unread row.
pub open spec fn spec_first_unread(rows: Seq<ReadRow>, mark: Mark, i: int) -> bool {
    &&& spec_unread(rows, mark, i)
    &&& forall|j: int| 0 <= j < i ==> !#[trigger] spec_unread(rows, mark, j)
}

/// RR-3, in literal terms: `line` stands over the first unread row where the
/// mark's own row is loaded, and is none where it is not or nothing is unread.
pub open spec fn spec_line_over(rows: Seq<ReadRow>, mark: Mark, line: Option<u64>) -> bool {
    &&& line is Some <==> !spec_not_loaded(rows, mark) && exists|i: int| #[trigger]
        spec_unread(rows, mark, i)
    &&& forall|i: int| #[trigger]
        spec_first_unread(rows, mark, i) && line is Some ==> line == Some(rows[i].key)
}

/// RR-3, in literal terms: a reader who has taken up `read` and has seen
/// nothing yet.
pub open spec fn spec_fresh(rows: Seq<ReadRow>, read: ReadUpTo, now: ReadingModel) -> bool {
    &&& match read {
        ReadUpTo::Row { key, event } => now.event == Some(event) && now.mark == Mark::Row(key),
        ReadUpTo::Earlier { event } => now.event == Some(event) && now.mark is Before,
        ReadUpTo::Never => now.event is None && if rows.len() == 0 {
            now.mark is Nowhere
        } else {
            now.mark == Mark::Row(rows[rows.len() - 1].key)
        },
    }
    &&& if read is Never {
        now.line is None
    } else {
        spec_line_over(rows, now.mark, now.line)
    }
    &&& !now.reached && now.seen is None
    &&& forall|key: u64| !#[trigger] now.mentions.contains(key)
}

/// RR-2, in literal terms: what the panel does next in one step of the
/// search, and how the search stands after it, for a reader who has just
/// taken up `read` (`now`).
pub open spec fn spec_searched(
    rows: Seq<ReadRow>,
    read: ReadUpTo,
    now: ReadingModel,
    next: Next,
    pages: u32,
    out: bool,
    ended: bool,
    lands: bool,
) -> bool {
    // It lands exactly where it is to land, the receipt is on a loaded row
    // and an unread row stands after that, on the first of these.
    &&& next is Land <==> lands && read is Row && !spec_not_loaded(rows, now.mark) && exists|i: int|
     #[trigger]
        spec_unread(rows, now.mark, i)
    &&& next matches Next::Land(i) ==> spec_first_unread(
        rows,
        now.mark,
        i as int,
    )
    // It asks exactly for a receipt that is not loaded, one page at a time
    // and ten at most.
    &&& next is Older <==> read is Earlier && !out && !ended && pages < 10
    &&& next is Older ==> now.opening == (Opening::Looking {
        pages: (pages + 1) as u32,
        out: true,
        lands,
    })
    // It waits exactly for a page, for the row the receipt was named at, or
    // for any row where there is no receipt.
    &&& next is Wait <==> (read is Earlier && out) || (read is Row && spec_not_loaded(
        rows,
        now.mark,
    )) || (read is Never && rows.len() == 0)
    &&& next is Wait ==> now.opening == Opening::Looking {
        pages,
        out,
        lands,
    }
    // Otherwise the search is over.
    &&& next is Land || next is Nothing ==> now.opening is Settled
}

/// RR-7, in the terms of the rows themselves: a message stands below the
/// screen.
pub open spec fn spec_message_below(rows: Seq<ReadRow>, screen: Screen) -> bool {
    exists|i: int| screen.end <= i < rows.len() && spec_message(#[trigger] rows[i])
}

/// RR-6. Whether a new row counts as seen: the newest one that was on screen
/// is loaded and stands there or later.
pub open spec fn spec_seen_by(rows: Seq<ReadRow>, seen: Option<u64>, i: int) -> bool {
    seen matches Some(key) && exists|at: int| i <= at && #[trigger] spec_stands(rows, key, at)
}

/// RR-8, in the terms of the rows themselves: an unread mention whose key is
/// none of those seen and that stands above the screen or below it.
pub open spec fn spec_waits(
    state: ReadingModel,
    rows: Seq<ReadRow>,
    screen: Screen,
    i: int,
) -> bool {
    &&& spec_unread(rows, state.mark, i)
    &&& rows[i].mention && !state.mentions.contains(rows[i].key)
    &&& i < screen.first || i >= screen.end
}

/// RR-9. Whether a key's row stands below the screen.
pub open spec fn spec_below(rows: Seq<ReadRow>, screen: Screen, key: u64) -> bool {
    exists|at: int| at >= screen.end && #[trigger] spec_stands(rows, key, at)
}

/// RR-9, in the terms of the rows themselves: whether a jump is made from the
/// row at `o`. That is the row `from`; or where none is named or loaded, a
/// message on screen with none below it there.
pub open spec fn spec_made_from(
    rows: Seq<ReadRow>,
    screen: Screen,
    from: Option<u64>,
    o: int,
) -> bool {
    ||| from matches Some(key) && spec_stands(rows, key, o)
    ||| {
        &&& from matches Some(key) ==> forall|j: int|
            0 <= j < rows.len() ==> (#[trigger] rows[j]).key != key
        &&& 0 <= o < rows.len() && screen.first <= o < screen.end && spec_message(rows[o])
        &&& forall|j: int|
            o < j < rows.len() && j < screen.end ==> !spec_message(#[trigger] rows[j])
    }
}

/// RR-9, in literal terms: `now` are the places `was` with `key` as the
/// newest, which is not added twice in a row, and at most 32 of them.
pub open spec fn spec_added(was: Seq<u64>, now: Seq<u64>, key: u64) -> bool {
    &&& now.len() > 0 && now[now.len() - 1] == key
    &&& if was.len() > 0 && was[was.len() - 1] == key {
        now == was
    } else {
        &&& now.len() == if was.len() < 32 {
            was.len() + 1
        } else {
            32
        }
        &&& forall|back: int|
            #![trigger now[now.len() - 1 - back]]
            1 <= back < now.len() ==> now[now.len() - 1 - back] == was[was.len() - back]
    }
}

/// RR-10, in the terms of the list itself: `new` is what the first pair with
/// `key` names, or `key` where no pair has it.
pub open spec fn spec_renames(moved: Seq<(u64, u64)>, key: u64, new: u64) -> bool {
    ||| new == key && forall|i: int| 0 <= i < moved.len() ==> (#[trigger] moved[i]).0 != key
    ||| exists|i: int|
        0 <= i < moved.len() && #[trigger] moved[i] == (key, new) && forall|j: int|
            0 <= j < i ==> (#[trigger] moved[j]).0 != key
}

/// How many pages a room loads while it looks for the row its account's
/// receipt stands on (D520).
pub const OPENING_PAGES: u32 = 10;

/// How many jumps can be gone back (D521).
pub const JUMPS: usize = 32;

/// A row of a timeline's mirror, as far as reading takes it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ReadRow {
    /// The row's stable key in its timeline, an interned integer.
    pub key: u64,
    /// What the row shows (KS-35).
    pub kind: RowKind,
    /// Whether the account sent it, from any device.
    pub own: bool,
    /// Whether it mentions the user: the account's push rules highlight it.
    pub mention: bool,
}

/// Where the account's own read receipt stands. `event` is the number of the
/// receipt's own event, the same for as long as the receipt stands there,
/// also where the row is that of another event.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ReadUpTo {
    /// On a row the timeline has loaded.
    Row {
        /// The key of the row.
        key: u64,
        /// The number of the receipt's event.
        event: u64,
    },
    /// On an event the timeline has not loaded.
    Earlier {
        /// The number of the receipt's event.
        event: u64,
    },
    /// Nowhere: the account has none in the room.
    Never,
}

/// After what a row is new.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    /// After the row with this key; anywhere where no row has it.
    Row(u64),
    /// Anywhere: the receipt's row is not loaded.
    Before,
    /// Nothing is: there was neither a receipt nor a row.
    Nowhere,
}

/// Whether a room still looks for the row its account's receipt stands on.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Opening {
    /// It does.
    Looking {
        /// How many pages of older rows were asked for.
        pages: u32,
        /// Whether the last of them is not answered yet.
        out: bool,
        /// Whether the view goes to the first new row once it is found.
        lands: bool,
    },
    /// It does not: the row was found, given up or not looked for.
    Settled,
}

/// What a panel does next, once it handed on its receipt.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Next {
    /// The view goes to the row at this place, the first new one.
    Land(usize),
    /// A page of older rows is asked for.
    Older,
    /// Rows or the answer to a page are waited for.
    Wait,
    /// Nothing: the view stays where it is.
    Nothing,
}

/// How a timeline panel comes before the reader.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Arrival {
    /// Whether the panel has no [`Reading`] yet.
    pub new: bool,
    /// Whether its tab was behind another until now.
    pub from_behind: bool,
    /// What [`Reading::shows_newest`] said when it was last in front.
    pub at_newest: bool,
    /// Whether its view has its place already: it was opened for a message,
    /// or its reader has scrolled, selected, sent or gone to a message since.
    pub placed: bool,
}

/// How a panel that comes before the reader is taken up.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Entry {
    /// It opens ([`Reading::opened`]).
    Opens {
        /// Whether its view goes to the first new row.
        lands: bool,
    },
    /// It reads its receipt again ([`Reading::read_again`]), and its view
    /// stays.
    ReadsAgain,
}

/// What the buttons over a timeline's messages show.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Buttons {
    /// Whether the way to the first new message is shown.
    pub first: bool,
    /// Whether [`Reading::back`] leads somewhere.
    pub back: bool,
    /// How many new mentions have not been on screen; no button at 0.
    pub mentions: usize,
    /// Whether the way to the newest message is shown.
    pub newest: bool,
    /// How many new messages below the view are newer than every new one that
    /// has been on screen.
    pub new: usize,
}

/// A [`Reading`] as the specification reads it.
#[verifier::ext_equal]
pub ghost struct ReadingModel {
    /// Whether the room still looks for the row of the receipt.
    pub opening: Opening,
    /// The number of the event the receipt stood on when the room opened or
    /// started over; none where there was no receipt.
    pub event: Option<u64>,
    /// After what a row is new.
    pub mark: Mark,
    /// The key of the row the line stands over.
    pub line: Option<u64>,
    /// Whether the first new message was on screen or gone to.
    pub reached: bool,
    /// The key of the newest new row that was on screen.
    pub seen: Option<u64>,
    /// The keys of the mentions that were on screen.
    pub mentions: ISet<u64>,
    /// The keys jumps were made from, the newest last.
    pub jumps: Seq<u64>,
}

/// What the reader of one timeline panel has seen since the room opened, in
/// memory only.
pub struct Reading {
    opening: Opening,
    event: Option<u64>,
    mark: Mark,
    line: Option<u64>,
    reached: bool,
    seen: Option<u64>,
    mentions: Vec<u64>,
    jumps: Vec<u64>,
}

impl View for Reading {
    type V = ReadingModel;

    closed spec fn view(&self) -> ReadingModel {
        ReadingModel {
            opening: self.opening,
            event: self.event,
            mark: self.mark,
            line: self.line,
            reached: self.reached,
            seen: self.seen,
            mentions: ISet::new(|key: u64| self.mentions@.contains(key)),
            jumps: self.jumps@,
        }
    }
}

/// Decides how a timeline panel that comes before the reader is taken up.
///
/// - RR-12: a panel that was not there before opens, and so does a tab that
///   comes to the front and stood at its newest message when it was left. Its
///   view goes to the first new row unless it has its place already. Any
///   other panel reads its receipt again, and its view stays.
/// - RR-11: the function has no precondition and never panics.
pub fn entry(arrival: Arrival) -> (entry: Entry)
    ensures
        entry == spec_entry(arrival),
        // RR-12. The cases: a room opened, for itself and for a message; a
        // tab that comes back from its newest message and from elsewhere; and
        // a panel that was on screen all along.
        arrival.new && !arrival.placed ==> entry == (Entry::Opens { lands: true }),
        arrival.new && arrival.placed ==> entry == (Entry::Opens { lands: false }),
        !arrival.new && arrival.from_behind && arrival.at_newest ==> entry == (Entry::Opens {
            lands: !arrival.placed,
        }),
        !arrival.new && arrival.from_behind && !arrival.at_newest ==> entry is ReadsAgain,
        !arrival.new && !arrival.from_behind ==> entry is ReadsAgain,
{
    let _ = arrival;
    Entry::ReadsAgain
}

impl Reading {
    /// A reader before whom the room has just opened, and what the panel does
    /// next. `rows` are the rows at that moment, `read` is where the account's
    /// receipt stands, and `lands` whether the view goes to the first new row
    /// ([`entry`]).
    ///
    /// - RR-3: the receipt is held as it is, and the newest row stands for a
    ///   missing one, so that what arrives later is new. The line stands over
    ///   the first new row, and there is none where nothing is new or the
    ///   receipt's row is not loaded. Nothing was on screen yet, and there is
    ///   nowhere to go back to.
    /// - RR-2: where the view is to land, the search for the receipt's row
    ///   begins, with no page asked for yet. Where it is not, there is no
    ///   search, and nothing to do next.
    /// - RR-11: the function has no precondition and never panics.
    pub fn opened(rows: &[ReadRow], read: ReadUpTo, lands: bool) -> (opened: (Reading, Next))
        ensures
            (opened.0@, opened.1) == spec_opened(rows@, read, lands),
            // RR-3. The receipt, the line, and nothing else.
            spec_fresh(rows@, read, opened.0@),
            opened.0@.jumps.len() == 0,
            // RR-2. The search.
            lands ==> spec_searched(rows@, read, opened.0@, opened.1, 0, false, false, true),
            !lands ==> opened.0@.opening is Settled && opened.1 is Nothing,
    {
        let _ = (rows, lands);
        let mark = match read {
            ReadUpTo::Row { key, .. } => Mark::Row(key),
            ReadUpTo::Earlier { .. } => Mark::Before,
            ReadUpTo::Never => Mark::Nowhere,
        };
        let reading = Reading {
            opening: Opening::Settled,
            event: None,
            mark,
            line: None,
            reached: false,
            seen: None,
            mentions: Vec::new(),
            jumps: Vec::new(),
        };
        (reading, Next::Nothing)
    }

    /// Takes up the rows as they are now, with the account's receipt read
    /// again for them, after rows came (`page` is none) or a page of older
    /// rows was answered, and answers what the panel does next.
    ///
    /// - RR-2: while the room looks for its mark, the receipt is taken up as
    ///   at opening. With its row loaded the search is over, and the view goes
    ///   to the first new row if it is to land and there is one. With a row
    ///   named that the rows do not have yet, they are waited for. With none
    ///   loaded one page after another is asked for, until ten were or the
    ///   last one failed or reached the start; then the search is over, and
    ///   the view stays.
    /// - RR-5: when it does not look, or not any more, there is nothing to do
    ///   next. Where the receipt held is named at a loaded row, the mark
    ///   stands there, and the line where it would had the room opened now if
    ///   the mark was not loaded before. All that was seen, gone to or left
    ///   stays, and a receipt on another event is left to
    ///   [`Reading::read_again`].
    /// - RR-11: the function has no precondition and never panics.
    pub fn look(&mut self, rows: &[ReadRow], read: ReadUpTo, page: Option<PageOutcome>) -> (next:
        Next)
        ensures
            (final(self)@, next) == spec_look(old(self)@, rows@, read, page),
            // RR-2. The search.
            old(self)@.opening matches Opening::Looking { pages, out, lands } ==> {
                &&& spec_fresh(rows@, read, final(self)@)
                &&& spec_searched(
                    rows@,
                    read,
                    final(self)@,
                    next,
                    pages,
                    out && page is None,
                    page == Some(PageOutcome::Failed) || page == Some(
                        PageOutcome::Loaded { reached_start: true },
                    ),
                    lands,
                )
            },
            // RR-5. After it nothing lands and nothing is asked for.
            old(self)@.opening is Settled ==> next is Nothing && final(self)@.opening is Settled,
            // The mark moves exactly to a loaded row of the same receipt.
            old(self)@.opening is Settled ==> match read {
                ReadUpTo::Row { key, event } if old(self)@.event == Some(event) && !spec_not_loaded(
                    rows@,
                    Mark::Row(key),
                ) => {
                    &&& final(self)@.mark == Mark::Row(key)
                    &&& if spec_not_loaded(rows@, old(self)@.mark) {
                        spec_line_over(rows@, Mark::Row(key), final(self)@.line)
                    } else {
                        final(self)@.line == old(self)@.line
                    }
                },
                _ => final(self)@ == old(self)@,
            },
            old(self)@.opening is Settled ==> {
                &&& final(self)@.event == old(self)@.event
                &&& final(self)@.reached == old(self)@.reached
                &&& final(self)@.seen == old(self)@.seen
                &&& final(self)@.mentions == old(self)@.mentions
            },
            final(self)@.jumps == old(self)@.jumps,
    {
        let _ = (&*self, rows, read, page);
        Next::Nothing
    }

    /// Takes up the account's receipt, read again when the panel came into
    /// focus and does not open ([`entry`]), and answers what the panel does
    /// next. It never lands: the view stays.
    ///
    /// - RR-4: a receipt with a new row after it starts the reader over where
    ///   it stands on another event than the one held, or where no line is
    ///   held. Starting over is opening again, but that the places to go back
    ///   to are kept: a receipt whose row is not loaded is looked for.
    ///   - One on another event that is not loaded changes nothing while the
    ///     row of the one held is: receipts only move forward, so its event
    ///     has not arrived yet, or no row draws it.
    ///   - One on the same event starts over only where its row and the mark's
    ///     are loaded, so that there is a line then. A line held keeps it from
    ///     that, also where the line's row has gone, and a search that was
    ///     given up or ended is not begun again for the same receipt.
    ///   - One with nothing new after it, and none at all, change nothing, and
    ///     the receipt held stays the one it was, so that what comes later
    ///     still starts the reader over.
    ///   - Any other on the same event, and any while the room looks for its
    ///     mark, are taken up as [`Reading::look`] does.
    /// - RR-11: the function has no precondition and never panics.
    pub fn read_again(&mut self, rows: &[ReadRow], read: ReadUpTo) -> (next: Next)
        ensures
            (final(self)@, next) == spec_again(old(self)@, rows@, read),
            // RR-4. Something new after it, and another event, or no line and
            // both rows loaded.
            old(self)@.opening is Settled ==> match read {
                ReadUpTo::Row { key, event } => if (exists|i: int| #[trigger]
                    spec_unread(rows@, Mark::Row(key), i)) && (old(self)@.event != Some(event) || (
                old(self)@.line is None && spec_held_there(rows@, old(self)@) && !spec_not_loaded(
                    rows@,
                    Mark::Row(key),
                ))) {
                    spec_fresh(rows@, read, final(self)@) && spec_searched(
                        rows@,
                        read,
                        final(self)@,
                        next,
                        0,
                        false,
                        false,
                        false,
                    )
                } else if old(self)@.event == Some(event) {
                    (final(self)@, next) == spec_look(old(self)@, rows@, read, None)
                } else {
                    next is Nothing && final(self)@ == old(self)@
                },
                ReadUpTo::Earlier { event } => if old(self)@.event != Some(event)
                    && !spec_held_there(rows@, old(self)@) && exists|i: int| #[trigger]
                    spec_unread(rows@, Mark::Before, i) {
                    // One that is not loaded is looked for, but not while the
                    // row of the one held is there.
                    next is Older && spec_fresh(rows@, read, final(self)@) && final(self)@.opening
                        == (Opening::Looking { pages: 1, out: true, lands: false })
                } else {
                    next is Nothing && final(self)@ == old(self)@
                },
                ReadUpTo::Never => next is Nothing && final(self)@ == old(self)@,
            },
            // The same receipt takes a line from nobody, and what was seen
            // only from one who had none.
            old(self)@.opening is Settled && old(self)@.line is Some && spec_held_there(
                rows@,
                old(self)@,
            ) && (match read {
                ReadUpTo::Row { event, .. } | ReadUpTo::Earlier { event } => old(self)@.event
                    == Some(event),
                ReadUpTo::Never => false,
            }) ==> final(self)@ == (ReadingModel { mark: final(self)@.mark, ..old(self)@ }),
            // A search goes on, with the pages it has asked for.
            old(self)@.opening is Looking ==> (final(self)@, next) == spec_look(
                old(self)@,
                rows@,
                read,
                None,
            ),
            // The view stays, unless the room opened and still looks.
            next is Land ==> old(self)@.opening is Looking,
            final(self)@.jumps == old(self)@.jumps,
    {
        let _ = (&*self, rows, read);
        Next::Nothing
    }

    /// Notes that the reader has scrolled, selected or sent something, or has
    /// gone to a message.
    ///
    /// - RR-2: the search for the mark is over, and nothing else changes.
    pub fn acted(&mut self)
        ensures
            final(self)@ == (ReadingModel { opening: Opening::Settled, ..old(self)@ }),
            final(self)@.opening is Settled,
    {
        let _ = &*self;
    }

    /// Whether the room looks for its mark: the panel says "Looking for where
    /// you stopped reading" (RR-2).
    pub fn searching(&self) -> (searching: bool)
        ensures
            searching <==> self@.opening is Looking,
            searching <==> self@.opening != Opening::Settled,
    {
        let _ = (self.opening, self.event, self.mark, self.line, self.reached, self.seen);
        let _ = (&self.mentions, &self.jumps);
        true
    }

    /// Whether rows that come are to be handed to [`Reading::look`], since the
    /// row of the receipt may be among them.
    ///
    /// - RR-5: exactly while the room looks for its mark, and later while no
    ///   row has the mark's key.
    /// - RR-11: the function has no precondition and never panics.
    pub fn awaits_mark(&self, rows: &[ReadRow]) -> (awaits: bool)
        ensures
            awaits == (self@.opening is Looking || spec_unplaced(rows@, self@.mark)),
            awaits <==> self@.opening is Looking || spec_not_loaded(rows@, self@.mark),
    {
        let _ = (self, rows);
        false
    }

    /// Decides whether the panel counts as showing its newest message, for
    /// the receipt that may go out (SA-2) and for [`Arrival::at_newest`].
    /// `at_end` is whether its list is at its end.
    ///
    /// - RR-13: exactly where the list is, and never while the room looks for
    ///   its mark.
    pub fn shows_newest(&self, at_end: bool) -> (shows: bool)
        ensures
            shows == (at_end && self@.opening is Settled),
            self@.opening is Looking ==> !shows,
            self@.opening is Settled ==> shows == at_end,
    {
        let _ = (self, at_end);
        false
    }

    /// Notes that the rows on screen were shown to the reader, in an active
    /// window.
    ///
    /// - RR-6: while the room looks for its mark nothing changes. Otherwise
    ///   the mentions among them count as seen. The newest new row that was on
    ///   screen is the last new one of them, or the one it was where that is
    ///   loaded and stands later, or where none of them is new. The first new
    ///   message is reached once the line's row is among them.
    /// - RR-9: all places to go back to are forgotten once the newest message
    ///   is not below the view, as [`Buttons::newest`] says.
    /// - RR-11: the function has no precondition and never panics.
    pub fn drawn(&mut self, rows: &[ReadRow], screen: Screen)
        ensures
            final(self)@ == spec_drawn(old(self)@, rows@, screen),
            old(self)@.opening is Looking ==> final(self)@ == old(self)@,
            // RR-6. The first new message.
            old(self)@.opening is Settled ==> (final(self)@.reached <==> old(self)@.reached
                || exists|i: int|
                0 <= i < rows@.len() && screen.first <= i < screen.end && old(self)@.line == Some(
                    (#[trigger] rows@[i]).key,
                )),
            // The mentions.
            old(self)@.opening is Settled ==> forall|key: u64| #[trigger]
                final(self)@.mentions.contains(key) <==> old(self)@.mentions.contains(key)
                    || exists|i: int|
                    0 <= i < rows@.len() && screen.first <= i < screen.end && (
                    #[trigger] rows@[i]).mention && rows@[i].key == key,
            // The newest new row: it is what it was or an unread one on
            // screen, none on screen stands after it, and it never goes back.
            final(self)@.seen == old(self)@.seen || exists|i: int| #[trigger]
                spec_unread(rows@, old(self)@.mark, i) && screen.first <= i < screen.end
                    && final(self)@.seen == Some(rows@[i].key),
            old(self)@.opening is Settled ==> forall|i: int| #[trigger]
                spec_unread(rows@, old(self)@.mark, i) && screen.first <= i < screen.end ==> exists|
                    at: int,
                |
                    i <= at < rows@.len() && final(self)@.seen == Some((#[trigger] rows@[at]).key),
            forall|key: u64, was: int|
                old(self)@.seen == Some(key) && #[trigger] spec_stands(rows@, key, was) ==> exists|
                    at: int,
                |
                    was <= at < rows@.len() && final(self)@.seen == Some(
                        (#[trigger] rows@[at]).key,
                    ),
            // RR-9. The places to go back to.
            old(self)@.opening is Settled ==> if spec_message_below(rows@, screen) {
                final(self)@.jumps == old(self)@.jumps
            } else {
                final(self)@.jumps.len() == 0
            },
            // The rest stays.
            final(self)@.opening == old(self)@.opening,
            final(self)@.event == old(self)@.event,
            final(self)@.mark == old(self)@.mark,
            final(self)@.line == old(self)@.line,
    {
        let _ = (&*self, rows, screen);
    }

    /// The key of the row over which the line "New messages" stands, if there
    /// is one (RR-3).
    pub fn line(&self) -> (line: Option<u64>)
        ensures
            line == self@.line,
    {
        let _ = self;
        None
    }

    /// The number of the event the receipt held stands on: where the way to
    /// the first new message leads while there is no line (RR-3).
    ///
    /// It is none where the account had no receipt.
    pub fn held(&self) -> (event: Option<u64>)
        ensures
            event == self@.event,
    {
        let _ = self;
        None
    }

    /// Decides what the buttons over the messages show.
    ///
    /// - RR-7: `first` while the room does not look for its mark, the first
    ///   new message was not reached and its row is not on screen; also while
    ///   there is no line since the mark's row is not loaded. `newest` while a
    ///   row the selection may rest on stands below the screen, and `new`
    ///   counts the new ones below it that stand after the newest that was on
    ///   screen.
    /// - RR-8: `mentions` counts the new mentions that have not been on screen
    ///   and are not there now.
    /// - RR-9: `back` exactly where [`Reading::back`] leads somewhere.
    /// - RR-11: the function has no precondition and never panics.
    pub fn buttons(&self, rows: &[ReadRow], screen: Screen) -> (shown: Buttons)
        ensures
            shown.first == spec_first_shown(self@, rows@, screen),
            shown.back <==> spec_back(self@.jumps, rows@, screen) is Some,
            shown.mentions == spec_mentions(self@, rows@, screen),
            shown.newest <==> spec_newest_below(rows@, screen),
            shown.new == spec_new_below(self@, rows@, screen),
            // RR-7. The first new message.
            shown.first <==> self@.opening is Settled && !self@.reached && (self@.line is Some
                || spec_not_loaded(rows@, self@.mark)) && forall|i: int|
                0 <= i < rows@.len() && screen.first <= i < screen.end ==> self@.line != Some(
                    (#[trigger] rows@[i]).key,
                ),
            // The newest message, whoever sent it.
            shown.newest <==> spec_message_below(rows@, screen),
            // What is new below, and not seen yet.
            shown.new > 0 <==> exists|i: int| #[trigger]
                spec_unread(rows@, self@.mark, i) && i >= screen.end && !spec_seen_by(
                    rows@,
                    self@.seen,
                    i,
                ),
            shown.new > 0 ==> shown.newest,
            shown.new <= rows@.len(),
            // RR-8. The mentions that wait.
            shown.mentions > 0 <==> exists|i: int| #[trigger] spec_waits(self@, rows@, screen, i),
            shown.mentions <= rows@.len(),
            // RR-9. A place to go back to stands below the screen.
            shown.back <==> exists|j: int|
                0 <= j < self@.jumps.len() && spec_below(rows@, screen, #[trigger] self@.jumps[j]),
    {
        let _ = (self, rows, screen);
        Buttons { first: false, back: false, mentions: 0, newest: false, new: 0 }
    }

    /// Decides which row the button for the next mention leads to, by its
    /// place.
    ///
    /// - RR-8: of the mentions [`Reading::buttons`] counts, the first below
    ///   the screen, or else the first of all; none exactly where it counts
    ///   none.
    /// - RR-11: the function has no precondition and never panics.
    pub fn next_mention(&self, rows: &[ReadRow], screen: Screen) -> (to: Option<usize>)
        ensures
            to matches Some(i) ==> spec_next_mention(self@, rows@, screen) == Some(i as int),
            to is None ==> spec_next_mention(self@, rows@, screen) is None,
            // RR-8. It waits; below the screen nothing before it does, and
            // above it only where nothing below does.
            to is None <==> forall|i: int| !#[trigger] spec_waits(self@, rows@, screen, i),
            to matches Some(i) ==> spec_waits(self@, rows@, screen, i as int) && forall|j: int|
             #[trigger]
                spec_waits(self@, rows@, screen, j) && j != i ==> if i >= screen.end {
                    j < screen.end || j > i
                } else {
                    i < j < screen.end
                },
    {
        let _ = (self, rows, screen);
        None
    }

    /// Notes that the reader went to the first new message, in the timeline or
    /// in a panel of its own.
    ///
    /// - RR-7: `first` is not shown any more, until the reader starts over.
    /// - RR-2: the search for the mark is over.
    pub fn went_to_first(&mut self)
        ensures
            final(self)@ == (ReadingModel {
                opening: Opening::Settled,
                reached: true,
                ..old(self)@
            }),
    {
        let _ = &*self;
    }

    /// Notes that the reader jumped to the row `to`. `from` is the row the
    /// jump was made from if it was made from one, such as the reply whose
    /// quote was clicked or the selected row, and `screen` what was on screen
    /// before it.
    ///
    /// - RR-9: a jump up is noted: the row it was made from becomes the newest
    ///   place to go back to, behind the others. Where it is that already
    ///   nothing changes, and of more than 32 the oldest goes. A jump made
    ///   from no row, or from one that is not loaded, was made from the lowest
    ///   one on screen that the selection may rest on. A jump down, one to a
    ///   row that is not loaded and one made from nowhere are not noted.
    /// - RR-2: the search for the mark is over.
    /// - RR-11: the function has no precondition and never panics.
    pub fn jumped(&mut self, rows: &[ReadRow], screen: Screen, from: Option<u64>, to: u64)
        ensures
            final(self)@ == spec_jumped(old(self)@, rows@, screen, from, to),
            // RR-9. A jump up is noted.
            forall|o: int, t: int| #[trigger]
                spec_made_from(rows@, screen, from, o) && #[trigger] spec_stands(rows@, to, t) && t
                    < o ==> spec_added(old(self)@.jumps, final(self)@.jumps, rows@[o].key),
            // No other is.
            (forall|o: int, t: int| #[trigger]
                spec_made_from(rows@, screen, from, o) && #[trigger] spec_stands(rows@, to, t) ==> t
                    >= o) ==> final(self)@.jumps == old(self)@.jumps,
            // The rest stays, but for the search.
            final(self)@ == (ReadingModel {
                opening: Opening::Settled,
                jumps: final(self)@.jumps,
                ..old(self)@
            }),
    {
        let _ = (&*self, rows, screen, from, to);
    }

    /// Goes back to the newest place a jump was made from that stands below
    /// the screen, and answers its place.
    ///
    /// - RR-9: that place and all noted after it are forgotten: those were
    ///   passed over, since their rows are on screen, above it or not loaded.
    ///   Where no place stands below, the answer is none and nothing changes.
    /// - RR-2: with an answer the search for the mark is over.
    /// - RR-11: the function has no precondition and never panics.
    pub fn back(&mut self, rows: &[ReadRow], screen: Screen) -> (to: Option<usize>)
        ensures
            match spec_back(old(self)@.jumps, rows@, screen) {
                Some(j) => {
                    &&& to is Some && spec_place(rows@, old(self)@.jumps[j]) == Some(to->0 as int)
                    &&& final(self)@ == (ReadingModel {
                        opening: Opening::Settled,
                        jumps: old(self)@.jumps.take(j),
                        ..old(self)@
                    })
                },
                None => to is None && final(self)@ == old(self)@,
            },
            // RR-9. None exactly where no place stands below, and then all of
            // them are kept.
            to is None <==> forall|j: int|
                0 <= j < old(self)@.jumps.len() ==> !spec_below(
                    rows@,
                    screen,
                    #[trigger] old(self)@.jumps[j],
                ),
            to is None ==> final(self)@.jumps == old(self)@.jumps,
            // Otherwise it is the first after those that are kept, and none
            // after it stands below.
            to matches Some(i) ==> {
                let (was, now) = (old(self)@.jumps, final(self)@.jumps);
                &&& now.len() < was.len()
                &&& forall|j: int| 0 <= j < now.len() ==> #[trigger] now[j] == was[j]
                &&& i >= screen.end && spec_stands(rows@, was[now.len() as int], i as int)
                &&& forall|j: int|
                    now.len() < j < was.len() ==> !spec_below(rows@, screen, #[trigger] was[j])
            },
    {
        let _ = (&*self, rows, screen);
        None
    }

    /// Decides whether sending a message leaves the view where it is, rather
    /// than going to the newest one.
    ///
    /// - RR-7: exactly while [`Reading::buttons`] counts something new below,
    ///   and so never where the newest message is not below the view.
    /// - RR-11: the function has no precondition and never panics.
    pub fn stays_on_send(&self, rows: &[ReadRow], screen: Screen) -> (stays: bool)
        ensures
            stays <==> spec_newest_below(rows@, screen) && spec_new_below(self@, rows@, screen) > 0,
            // RR-7. An unread row below that does not count as seen.
            stays <==> exists|i: int| #[trigger]
                spec_unread(rows@, self@.mark, i) && i >= screen.end && !spec_seen_by(
                    rows@,
                    self@.seen,
                    i,
                ),
    {
        let _ = (self, rows, screen);
        false
    }

    /// Takes the new keys of rows, after the timeline was built again: each
    /// pair holds an old key and the new one.
    ///
    /// - RR-10: every key held, the mark's, the line's, those of what was seen
    ///   and those of the places to go back to, is replaced by the new one its
    ///   first pair names, all at once, and stays where no pair has it.
    ///   Nothing else changes.
    /// - RR-11: the function has no precondition and never panics.
    pub fn carried(&mut self, moved: &[(u64, u64)])
        ensures
            final(self)@ == spec_carried(old(self)@, moved@),
            // RR-10. The mark.
            match (old(self)@.mark, final(self)@.mark) {
                (Mark::Row(key), Mark::Row(new)) => spec_renames(moved@, key, new),
                (was, now) => was == now,
            },
            // The line and the newest new row that was on screen.
            match (old(self)@.line, final(self)@.line) {
                (Some(key), Some(new)) => spec_renames(moved@, key, new),
                (was, now) => was == now,
            },
            match (old(self)@.seen, final(self)@.seen) {
                (Some(key), Some(new)) => spec_renames(moved@, key, new),
                (was, now) => was == now,
            },
            // The mentions.
            forall|new: u64| #[trigger]
                final(self)@.mentions.contains(new) <==> exists|key: u64| #[trigger]
                    old(self)@.mentions.contains(key) && spec_renames(moved@, key, new),
            // The places to go back to, in their order.
            final(self)@.jumps.len() == old(self)@.jumps.len(),
            forall|j: int|
                0 <= j < old(self)@.jumps.len() ==> spec_renames(
                    moved@,
                    old(self)@.jumps[j],
                    #[trigger] final(self)@.jumps[j],
                ),
            // The rest stays.
            final(self)@.opening == old(self)@.opening,
            final(self)@.event == old(self)@.event,
            final(self)@.reached == old(self)@.reached,
    {
        let _ = (&*self, moved);
    }
}

/// RR-2, RR-3. A room that is to land goes to the row its line stands over,
/// and has a line exactly where it lands, however long it looked.
pub proof fn lemma_rr2_it_lands_at_the_line(
    rows: Seq<ReadRow>,
    read: ReadUpTo,
    jumps: Seq<u64>,
    pages: u32,
    out: bool,
    ended: bool,
)
    requires
        rows.len() <= usize::MAX,
    ensures
        ({
            let (now, next) = spec_sought(rows, read, jumps, pages, out, ended, true);
            match (next, now.line) {
                (Next::Land(i), Some(key)) => i < rows.len() && rows[i as int].key == key,
                (step, line) => !(step is Land) && line is None,
            }
        }),
{
}

/// What a room that looks for its mark is told in one call of
/// [`Reading::look`].
pub ghost struct Told {
    /// The rows.
    pub rows: Seq<ReadRow>,
    /// Where the receipt stands.
    pub read: ReadUpTo,
    /// The page that was answered.
    pub page: Option<PageOutcome>,
}

/// RR-2. How many pages the panel is told to ask for while it hands on
/// `told`, one after another.
pub open spec fn spec_asks(state: ReadingModel, told: Seq<Told>) -> nat
    decreases told.len(),
{
    if told.len() == 0 {
        0
    } else {
        let (now, next) = spec_look(state, told[0].rows, told[0].read, told[0].page);
        spec_asks(now, told.skip(1)) + if next is Older {
            1nat
        } else {
            0nat
        }
    }
}

/// RR-2. A search asks for ten pages at most, whatever rows come, pages fail
/// or receipts move meanwhile, and none is asked for once it is over.
pub proof fn lemma_rr2_ten_pages_at_most(state: ReadingModel, told: Seq<Told>)
    ensures
        spec_asks(state, told) <= match state.opening {
            Opening::Looking { pages, .. } => if pages < 10 {
                10 - pages
            } else {
                0
            },
            Opening::Settled => 0,
        },
    decreases told.len(),
{
}

/// RR-2, RR-4. Once the reader has ended the search, nothing brings the view
/// to the mark: not rows, a page or the receipt read again; and a search that
/// a receipt read again begins does not land either.
pub proof fn lemma_rr2_no_landing_after_the_reader_acted(
    state: ReadingModel,
    rows: Seq<ReadRow>,
    read: ReadUpTo,
    page: Option<PageOutcome>,
)
    ensures
        ({
            let ended = ReadingModel { opening: Opening::Settled, ..state };
            let (looked, next) = spec_look(ended, rows, read, page);
            let (again, then) = spec_again(ended, rows, read);
            &&& looked.opening is Settled && next is Nothing
            &&& !(then is Land)
            &&& again.opening matches Opening::Looking { lands, .. } ==> !lands
        }),
        (state.opening matches Opening::Looking { lands, .. } ==> !lands) ==> {
            let (now, next) = spec_look(state, rows, read, page);
            &&& !(next is Land)
            &&& now.opening matches Opening::Looking { lands, .. } ==> !lands
        },
{
}

/// RR-4. A reader who started over from a receipt does not start over from it
/// again, whatever row it is named at by then, and whatever rows came or went
/// meanwhile, the line's own too: so a button that went away does not come
/// back. Nor do they once they ended the search for one that is not loaded, or
/// it was given up: so each focus does not ask for ten pages more.
pub proof fn lemma_rr4_the_same_receipt_starts_over_once(
    before: ReadingModel,
    rows: Seq<ReadRow>,
    read: ReadUpTo,
    later: Seq<ReadRow>,
    same: ReadUpTo,
)
    requires
        spec_starts_over(before, rows, read),
        spec_event(same) == spec_event(read),
    ensures
        ({
            let after = spec_again(before, rows, read).0;
            let ended = ReadingModel { opening: Opening::Settled, ..after };
            &&& !spec_starts_over(after, later, same)
            &&& read is Earlier || !spec_not_loaded(rows, after.mark) ==> !spec_starts_over(
                ended,
                later,
                same,
            )
        }),
{
}

/// RR-4. A receipt that moved with nothing new after it changes nothing, and
/// so the first message that comes after it starts the reader over, although
/// the receipt has not moved since. One that is not loaded does so where the
/// row of the one held is not loaded either.
pub proof fn lemma_rr4_what_comes_after_a_moved_receipt(
    state: ReadingModel,
    rows: Seq<ReadRow>,
    read: ReadUpTo,
    row: ReadRow,
)
    requires
        state.opening is Settled,
        !(read is Never),
        spec_event(read) != state.event,
        forall|i: int| !#[trigger] spec_unread(rows, spec_mark(rows, read), i),
        !row.own && spec_message(row),
        read matches ReadUpTo::Row { key, .. } ==> key != row.key,
        read is Earlier ==> !spec_held_there(rows.push(row), state),
    ensures
        spec_again(state, rows, read) == (state, Next::Nothing),
        spec_starts_over(state, rows.push(row), read),
{
}

/// RR-4. A room that opened with nothing new gets its line at the next focus
/// over the first message that came meanwhile, with the same receipt, and is
/// then as if it opened at that focus.
pub proof fn lemma_rr4_a_room_without_a_line_gets_one(
    rows: Seq<ReadRow>,
    key: u64,
    event: u64,
    lands: bool,
    row: ReadRow,
    at: int,
)
    requires
        spec_stands(rows, key, at),
        forall|i: int| !#[trigger] spec_unread(rows, Mark::Row(key), i),
        !row.own && spec_message(row),
    ensures
        ({
            let read = ReadUpTo::Row { key, event };
            let (opened, _) = spec_opened(rows, read, lands);
            let (again, next) = spec_again(opened, rows.push(row), read);
            &&& opened.line is None
            &&& again == spec_opened(rows.push(row), read, false).0
            &&& again.line == Some(row.key)
            &&& next is Nothing
        }),
{
}

/// RR-4. A receipt that ran ahead of the rows changes nothing while the row of
/// the one held is loaded, and still starts the reader over once its own row
/// came, exactly where somebody else's message stands after that.
pub proof fn lemma_rr4_a_receipt_ahead_is_taken_up_when_it_arrives(
    state: ReadingModel,
    rows: Seq<ReadRow>,
    key: u64,
    event: u64,
    later: Seq<ReadRow>,
)
    requires
        state.opening is Settled,
        state.event != Some(event),
        spec_held_there(rows, state),
    ensures
        ({
            let (now, next) = spec_again(state, rows, ReadUpTo::Earlier { event });
            &&& next is Nothing && now == state
            &&& spec_starts_over(now, later, ReadUpTo::Row { key, event }) <==> exists|i: int|
             #[trigger]
                spec_unread(later, Mark::Row(key), i)
        }),
{
}

/// RR-5. A room that opened before its receipt's row was loaded, and whose
/// reader ended the search before anything was on screen, is as if it opened
/// when the row came.
pub proof fn lemma_rr5_found_is_opened(
    early: Seq<ReadRow>,
    rows: Seq<ReadRow>,
    key: u64,
    event: u64,
    at: int,
    jumps: Seq<u64>,
)
    requires
        0 <= at < rows.len(),
        rows[at].key == key,
    ensures
        ({
            let read = ReadUpTo::Row { key, event };
            let was = spec_start(early, ReadUpTo::Earlier { event }, Opening::Settled, jumps);
            spec_look(was, rows, read, None) == (
                spec_start(rows, read, Opening::Settled, jumps),
                Next::Nothing,
            )
        }),
{
}

/// RR-7, RR-8. The numbers count: a message that arrives below the view, with
/// a key of its own, adds one to `new` if it is one the selection may rest on,
/// of somebody else, and there is a mark, loaded or not, and then one to
/// `mentions` if it mentions the user; and otherwise to neither.
pub proof fn lemma_rr7_an_arrival_counts_once(
    state: ReadingModel,
    rows: Seq<ReadRow>,
    screen: Screen,
    row: ReadRow,
)
    requires
        screen.end <= rows.len(),
        forall|i: int| 0 <= i < rows.len() ==> (#[trigger] rows[i]).key != row.key,
        state.mark != Mark::Row(row.key),
        state.seen != Some(row.key),
        !state.mentions.contains(row.key),
    ensures
        ({
            let counts = !row.own && spec_message(row) && !(state.mark is Nowhere);
            &&& spec_new_below(state, rows.push(row), screen) == spec_new_below(state, rows, screen)
                + if counts {
                1nat
            } else {
                0nat
            }
            &&& spec_mentions(state, rows.push(row), screen) == spec_mentions(state, rows, screen)
                + if counts && row.mention {
                1nat
            } else {
                0nat
            }
        }),
{
}

/// RR-8. The next mention is none exactly where the button counts none.
pub proof fn lemma_rr8_it_leads_somewhere_while_it_counts(
    state: ReadingModel,
    rows: Seq<ReadRow>,
    screen: Screen,
)
    ensures
        spec_mentions(state, rows, screen) == 0 <==> spec_next_mention(state, rows, screen) is None,
{
}

/// RR-9. A jump up from a loaded row is gone back to that row, and the places
/// noted before it are the ones that are left, but for the oldest of 32.
/// `before` was on screen when it was made and `screen` is when it is gone
/// back.
pub proof fn lemma_rr9_a_jump_is_gone_back(
    state: ReadingModel,
    rows: Seq<ReadRow>,
    before: Screen,
    screen: Screen,
    at: int,
    to: int,
)
    requires
        state.jumps.len() <= 32,
        0 <= to < at,
        spec_stands(rows, rows[at].key, at),
        spec_stands(rows, rows[to].key, to),
        screen.end <= at,
        state.jumps.len() > 0 ==> state.jumps.last() != rows[at].key,
    ensures
        ({
            let noted = spec_jumped(state, rows, before, Some(rows[at].key), rows[to].key).jumps;
            &&& noted.len() <= 32
            &&& spec_back(noted, rows, screen) == Some(noted.len() - 1)
            &&& noted.drop_last() == if state.jumps.len() < 32 {
                state.jumps
            } else {
                state.jumps.skip(1)
            }
        }),
{
}

/// An example of nine rows, by the keys 1 to 9: a message, a day divider, one
/// of the account's own, a mention, a change of topic, an undecryptable
/// event, a mention, one of the account's own, and a poll.
pub open spec fn spec_example() -> Seq<ReadRow> {
    seq![
        ReadRow { key: 1, kind: RowKind::Message, own: false, mention: false },
        ReadRow { key: 2, kind: RowKind::Virtual, own: false, mention: false },
        ReadRow { key: 3, kind: RowKind::Message, own: true, mention: false },
        ReadRow { key: 4, kind: RowKind::Message, own: false, mention: true },
        ReadRow { key: 5, kind: RowKind::Other, own: false, mention: false },
        ReadRow { key: 6, kind: RowKind::Undecryptable, own: false, mention: false },
        ReadRow { key: 7, kind: RowKind::Message, own: false, mention: true },
        ReadRow { key: 8, kind: RowKind::Message, own: true, mention: false },
        ReadRow { key: 9, kind: RowKind::Module, own: false, mention: false },
    ]
}

/// RR-1 to RR-5, in values, over [`spec_example`]: with the receipt on the
/// first message the room lands at the first mention, not at the divider or
/// the account's own; with it on the undecryptable event at the second; and
/// with it on the last row nowhere.
pub proof fn lemma_rr2_in_values()
    ensures
        ({
            let rows = spec_example();
            let none = Seq::<u64>::empty();
            let on = |key: u64| ReadUpTo::Row { key, event: 50 };
            let moved = |key: u64| ReadUpTo::Row { key, event: 51 };
            let away = ReadUpTo::Earlier { event: 50 };
            let far = ReadUpTo::Earlier { event: 51 };
            let next = |read: ReadUpTo| spec_opened(rows, read, true).1;
            let reader = spec_opened(rows, on(1), true).0;
            let idle = spec_opened(rows.take(8), on(7), true).0;
            let lost = spec_opened(rows, away, false).0;
            let new = spec_opened(rows, ReadUpTo::Never, true).0;
            &&& next(on(1)) == Next::Land(3)
            &&& next(on(3)) == Next::Land(3)
            &&& next(on(6)) == Next::Land(6)
            &&& next(on(7)) == Next::Land(8)
            &&& next(on(9)) == Next::Nothing
            &&& next(on(77)) == Next::Wait
            &&& next(away) == Next::Older
            &&& next(ReadUpTo::Never) == Next::Nothing
            &&& spec_opened(Seq::empty(), ReadUpTo::Never, true).1
                == Next::Wait
            // For a message it does not land, and has its line all the same.
            &&& spec_opened(rows, on(1), false).1 == Next::Nothing
            &&& spec_opened(rows, on(1), false).0
                == reader
            // The tenth page is asked for and no eleventh; none after one
            // that failed or reached the start, and none while one is out.
            &&& spec_sought(rows, away, none, 9, false, false, true).1 == Next::Older
            &&& spec_sought(rows, away, none, 10, false, false, true).1 == Next::Nothing
            &&& spec_sought(rows, away, none, 0, false, true, true).1 == Next::Nothing
            &&& spec_sought(rows, away, none, 1, true, false, true).1 == Next::Wait
            &&& spec_sought(rows, on(6), none, 1, true, false, true).1 == Next::Land(
                6,
            )
            // The line, and what stands for a receipt there is none of.
            &&& reader.line == Some(4u64)
            &&& spec_opened(rows, on(3), true).0.line == Some(4u64)
            &&& spec_opened(rows, on(77), true).0.line is None
            &&& spec_opened(rows, away, true).0.line is None
            &&& spec_opened(rows, ReadUpTo::Never, true).0.line is None
            &&& spec_opened(rows, ReadUpTo::Never, true).0.mark == Mark::Row(
                9,
            )
            // A reader with a line starts over from a receipt on another event
            // with something new after it, and from no other.
            &&& spec_starts_over(reader, rows, moved(6))
            &&& spec_starts_over(reader, rows, moved(3))
            &&& !spec_starts_over(reader, rows, moved(9))
            &&& !spec_starts_over(reader, rows, on(6))
            &&& !spec_starts_over(reader, rows, ReadUpTo::Never)
            &&& !spec_starts_over(reader, rows, away)
            &&& spec_again(reader, rows, moved(6)).0.line == Some(7u64)
            &&& spec_again(reader, rows, moved(6)).1
                == Next::Nothing
            // Not from one that is not loaded, while the row of the one held
            // is; but where that has gone or never was, or where there was no
            // receipt.
            &&& spec_again(reader, rows, far) == (reader, Next::Nothing)
            &&& spec_again(reader, rows.skip(3), far).1 == Next::Older
            &&& spec_again(lost, rows, far).1 == Next::Older
            &&& spec_again(new, rows, far).1
                == Next::Older
            // From the same receipt where there is no line: once something
            // new came after it, and once.
            &&& idle.line is None && !spec_starts_over(idle, rows.take(8), on(7))
            &&& spec_starts_over(idle, rows, on(7))
            &&& spec_again(idle, rows, on(7)).0.line == Some(9u64)
            &&& spec_again(idle, rows, on(7)).1 == Next::Nothing
            &&& !spec_starts_over(
                spec_again(idle, rows, on(7)).0,
                rows,
                on(7),
            )
            // Not where the row under the line has gone, nor for a receipt
            // that is not loaded; one that is found has its line all the same.
            &&& !spec_starts_over(reader, rows.remove(3), on(1))
            &&& !spec_starts_over(idle, rows, away)
            &&& !spec_starts_over(lost, rows, away)
            &&& !spec_starts_over(lost, rows, on(1))
            &&& spec_again(lost, rows, on(1)).0.line == Some(
                4u64,
            )
            // A mark that left the loaded rows makes all of them new.
            &&& spec_new_below(reader, rows.skip(3), Screen { first: 0, end: 0 }) == 4
            &&& !spec_starts_over(reader, rows.skip(3), away)
        }),
{
}

/// RR-6 to RR-9, in values, over [`spec_example`], for a room that opened with
/// the receipt on the first message: what the buttons show before anything
/// was drawn, with the first two rows on screen; with the first mention on
/// screen; and back up again.
pub proof fn lemma_rr6_in_values()
    ensures
        ({
            let rows = spec_example();
            let read = ReadUpTo::Row { key: 1, event: 50 };
            let opened = spec_start(rows, read, Opening::Settled, seq![8u64]);
            let looks = Opening::Looking { pages: 1, out: true, lands: true };
            let looking = spec_start(rows, ReadUpTo::Earlier { event: 50 }, looks, seq![8u64]);
            let ended = ReadingModel { opening: Opening::Settled, ..looking };
            let top = Screen { first: 0, end: 2 };
            let at = Screen { first: 3, end: 5 };
            let past = Screen { first: 7, end: 20 };
            let seen = spec_drawn(opened, rows, at);
            let end = spec_drawn(opened, rows, past);
            &&& spec_first_shown(opened, rows, top)
            &&& spec_new_below(opened, rows, top) == 4
            &&& spec_mentions(opened, rows, top) == 2
            &&& spec_next_mention(opened, rows, top) == Some(
                3int,
            )
            // The first mention is on screen, and nothing was noted yet.
            &&& !spec_first_shown(opened, rows, at)
            &&& spec_new_below(opened, rows, at) == 3
            &&& spec_mentions(opened, rows, at) == 1
            &&& spec_next_mention(opened, rows, at) == Some(
                6int,
            )
            // It was, and the reader is up again.
            &&& seen.reached && seen.seen == Some(4u64)
            &&& !spec_first_shown(seen, rows, top)
            &&& spec_new_below(seen, rows, top) == 3
            &&& spec_mentions(seen, rows, top) == 1
            &&& spec_next_mention(seen, rows, top) == Some(
                6int,
            )
            // Going up does not take back what was seen.
            &&& spec_drawn(seen, rows, top).seen == Some(
                4u64,
            )
            // At the end nothing is new below, and both mentions wait above.
            &&& end.seen == Some(9u64) && !end.reached
            &&& spec_new_below(end, rows, top) == 0
            &&& spec_mentions(end, rows, past) == 2
            &&& spec_next_mention(end, rows, past) == Some(
                3int,
            )
            // The newest message is below the view, or on screen, which
            // forgets the jumps; a change of topic after it does not count.
            &&& spec_newest_below(rows, at) && seen.jumps == seq![8u64]
            &&& !spec_newest_below(rows, past) && end.jumps.len() == 0
            &&& !spec_newest_below(
                rows.take(5),
                Screen { first: 2, end: 4 },
            )
            // While the room looks for its mark nothing counts as seen, and
            // the way to the first new message shows once the search ended.
            &&& spec_drawn(looking, rows, past) == looking
            &&& !spec_first_shown(looking, rows, past)
            &&& spec_first_shown(ended, rows, past)
        }),
{
}

/// RR-9 and RR-10, in values, over [`spec_example`]: of the places 8, 4 and
/// 77, with the rows 3 to 5 on screen, the reader goes back to 8 and passes
/// over 4, which is on screen, and 77, which no row has; which jumps are
/// noted, and from where; and two rows that exchange their keys exchange them
/// once.
pub proof fn lemma_rr9_in_values()
    ensures
        ({
            let rows = spec_example();
            let screen = Screen { first: 3, end: 6 };
            let state = spec_start(rows, ReadUpTo::Never, Opening::Settled, seq![7u64]);
            let noted = |screen: Screen, from: Option<u64>, to: u64|
                spec_jumped(state, rows, screen, from, to).jumps;
            &&& spec_back(seq![7u64, 8, 4, 77], rows, screen) == Some(1int)
            &&& spec_back(seq![7u64], rows, screen) == Some(0int)
            &&& spec_back(seq![1u64, 4, 77], rows, screen) is None
            &&& spec_noted(seq![7u64], 8) == seq![7u64, 8]
            &&& spec_noted(seq![7u64, 8], 8) == seq![7u64, 8]
            &&& spec_noted(seq![7u64, 8], 7) == seq![
                7u64,
                8,
                7,
            ]
            // Up from a reply; down; and to a row that is not loaded.
            &&& noted(screen, Some(8), 4) == seq![7u64, 8]
            &&& noted(screen, Some(4), 8) == seq![7u64]
            &&& noted(screen, Some(8), 77) == seq![
                7u64,
            ]
            // From no row, or one that is not loaded: the lowest on screen,
            // where there is one the selection may rest on.
            &&& noted(screen, None, 1) == seq![7u64, 6]
            &&& noted(screen, Some(77), 1) == seq![7u64, 6]
            &&& noted(Screen { first: 3, end: 5 }, None, 1) == seq![7u64, 4]
            &&& noted(Screen { first: 4, end: 5 }, None, 1) == seq![7u64]
            &&& spec_moved(seq![(1u64, 2u64), (2, 1)], 1) == 2
            &&& spec_moved(seq![(1u64, 2u64), (2, 1)], 2) == 1
            &&& spec_moved(seq![(1u64, 2u64), (2, 1)], 3) == 3
        }),
{
}

} // verus!
