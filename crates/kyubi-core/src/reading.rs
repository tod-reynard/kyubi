// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Reading a room (D520, D521): where a timeline opens, under which line, and
//! what the buttons over its messages show and do.
//!
//! Component 119 of [verification.md](../../../docs/verification.md),
//! properties RR-1 to RR-11. A panel's rows stand in the order of its list,
//! oldest first, and are named by interned keys, never by an event ID.
//!
//! - [`opening_step`] says what a room that opens does next: land on its
//!   first new row, ask for a page of older ones, or stay at the newest.
//! - [`Reading`] holds what one panel's reader has seen since the room
//!   opened: the place of the account's own receipt, the line "New messages",
//!   the mentions and the newest new row that were on screen, and the places
//!   jumps were made from. The panel tells it what was drawn and where the
//!   reader went, and asks it what the buttons show ([`Reading::buttons`])
//!   and where they lead.
//!
//! No function has a precondition, and none panics where rows, keys and
//! screen are out of step: a key that no row has and a place past the end are
//! answered as the contracts say. Of rows with one key the first is meant.
use crate::key_pool::RowKind;
#[cfg(verus_only)]
use crate::key_pool::spec_selectable;
use crate::timeline_list::Screen;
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

/// RR-1. Whether the row at a place is new to a reader whose receipt stands
/// at `receipt`: it stands after it, is not the account's own, and is one the
/// selection may rest on (KS-35).
pub closed spec fn spec_new(rows: Seq<ReadRow>, receipt: ReadUpTo, i: int) -> bool {
    &&& 0 <= i < rows.len()
    &&& !rows[i].own && spec_selectable(rows[i].kind)
    &&& match receipt {
        ReadUpTo::Row(key) => spec_place(rows, key) matches Some(at) && at < i,
        ReadUpTo::Earlier => true,
        ReadUpTo::Never => false,
    }
}

/// RR-1. The first new row, by its place.
pub closed spec fn spec_first_new(rows: Seq<ReadRow>, receipt: ReadUpTo) -> Option<int> {
    spec_first(|i: int| spec_new(rows, receipt, i), 0, rows.len() as int)
}

/// RR-2. What a room that opens does next.
pub closed spec fn spec_opening(
    rows: Seq<ReadRow>,
    read: ReadUpTo,
    pages: u32,
    ended: bool,
) -> OpenStep {
    match read {
        ReadUpTo::Row(_) => match spec_first_new(rows, read) {
            Some(i) => OpenStep::Land(i as usize),
            None => OpenStep::Newest,
        },
        ReadUpTo::Earlier => if ended || pages >= OPENING_PAGES {
            OpenStep::Newest
        } else {
            OpenStep::Older
        },
        ReadUpTo::Never => OpenStep::Newest,
    }
}

/// RR-3. The key of the row the line stands over, for a receipt at `receipt`:
/// the first new row's, and none while the receipt's own row is not loaded.
pub closed spec fn spec_line(rows: Seq<ReadRow>, receipt: ReadUpTo) -> Option<u64> {
    match (receipt, spec_first_new(rows, receipt)) {
        (ReadUpTo::Row(_), Some(i)) => Some(rows[i].key),
        _ => None,
    }
}

/// RR-3. A reader who has seen nothing yet, with these places to go back to.
/// Where the account has no receipt, the newest row stands for it.
pub closed spec fn spec_start(rows: Seq<ReadRow>, read: ReadUpTo, jumps: Seq<u64>) -> ReadingModel {
    ReadingModel {
        receipt: if read is Never && rows.len() > 0 {
            ReadUpTo::Row(rows.last().key)
        } else {
            read
        },
        line: spec_line(rows, read),
        reached: false,
        seen: None,
        mentions: ISet::empty(),
        jumps,
    }
}

/// RR-4. Whether a receipt that was read again starts the reader over. One on
/// a loaded row does where a new row stands after it and the first of them is
/// not the one the line stands over already. One on a row that is not loaded
/// does where a row is new to it, unless the reader's own is as unknown
/// already or still stands on a loaded row: a receipt never goes back.
pub closed spec fn spec_starts_over(
    state: ReadingModel,
    rows: Seq<ReadRow>,
    read: ReadUpTo,
) -> bool {
    match read {
        ReadUpTo::Row(_) => spec_line(rows, read) is Some && spec_line(rows, read) != state.line,
        ReadUpTo::Earlier => spec_first_new(rows, read) is Some && match state.receipt {
            ReadUpTo::Row(key) => spec_place(rows, key) is None,
            ReadUpTo::Earlier => false,
            ReadUpTo::Never => true,
        },
        ReadUpTo::Never => false,
    }
}

/// RR-5. The reader once the receipt's row, which was not loaded, is at `key`.
pub closed spec fn spec_found(state: ReadingModel, rows: Seq<ReadRow>, key: u64) -> ReadingModel {
    if state.receipt is Earlier && spec_place(rows, key) is Some {
        ReadingModel {
            receipt: ReadUpTo::Row(key),
            line: spec_line(rows, ReadUpTo::Row(key)),
            ..state
        }
    } else {
        state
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

/// RR-6. The newest new row that was on screen, once these rows are: the last
/// new one of them, unless the one before is loaded and stands no earlier.
pub closed spec fn spec_seen(state: ReadingModel, rows: Seq<ReadRow>, screen: Screen) -> Option<
    u64,
> {
    let last = spec_last(
        |i: int| spec_on_screen(rows, screen, i) && spec_new(rows, state.receipt, i),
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

/// RR-6. The reader once the rows on screen were shown to them.
pub closed spec fn spec_drawn(
    state: ReadingModel,
    rows: Seq<ReadRow>,
    screen: Screen,
) -> ReadingModel {
    ReadingModel {
        reached: state.reached || (state.line matches Some(key) && spec_shows(rows, screen, key)),
        seen: spec_seen(state, rows, screen),
        mentions: state.mentions.union(
            ISet::new(
                |key: u64|
                    exists|i: int| #[trigger]
                        spec_on_screen(rows, screen, i) && rows[i].mention && rows[i].key == key,
            ),
        ),
        ..state
    }
}

/// RR-7. Whether the way to the first new message is shown.
pub closed spec fn spec_first_shown(
    state: ReadingModel,
    rows: Seq<ReadRow>,
    screen: Screen,
) -> bool {
    !state.reached && match state.line {
        Some(key) => !spec_shows(rows, screen, key),
        None => state.receipt is Earlier,
    }
}

/// RR-7. How many new rows stand below the screen and after the newest new
/// row that was on it.
pub closed spec fn spec_new_below(state: ReadingModel, rows: Seq<ReadRow>, screen: Screen) -> nat {
    spec_count(
        |i: int| spec_new(rows, state.receipt, i) && spec_after(rows, state.seen, i),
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
    &&& spec_new(rows, state.receipt, i)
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

/// RR-9. The places to go back to once a jump was made from `key`: the newest
/// [`JUMPS`] of them, and no key twice in a row.
pub closed spec fn spec_left(jumps: Seq<u64>, key: u64) -> Seq<u64> {
    let all = jumps.push(key);
    if jumps.len() > 0 && jumps.last() == key {
        jumps
    } else if all.len() <= JUMPS {
        all
    } else {
        all.skip(all.len() - JUMPS)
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
        receipt: match state.receipt {
            ReadUpTo::Row(key) => ReadUpTo::Row(spec_moved(moved, key)),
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

/// RR-1, in the terms of the rows themselves: a message, an undecryptable one,
/// or what a module or the fallback draws, of somebody else, after the row the
/// receipt stands on. Every row is after a receipt whose row is not loaded,
/// and none after no receipt, or after a key no row has.
pub open spec fn spec_unread(rows: Seq<ReadRow>, receipt: ReadUpTo, i: int) -> bool {
    &&& 0 <= i < rows.len()
    &&& !rows[i].own
    &&& rows[i].kind is Message || rows[i].kind is Undecryptable || rows[i].kind is Module
        || rows[i].kind is Fallback
    &&& receipt is Earlier || (receipt matches ReadUpTo::Row(key) && exists|at: int|
        at < i && #[trigger] spec_stands(rows, key, at))
}

/// Whether a key stands at a place, in the terms of the rows themselves: the
/// first row that has it is there.
pub open spec fn spec_stands(rows: Seq<ReadRow>, key: u64, at: int) -> bool {
    &&& 0 <= at < rows.len()
    &&& rows[at].key == key
    &&& forall|j: int| 0 <= j < at ==> (#[trigger] rows[j]).key != key
}

/// RR-1. Whether a place is that of the first unread row.
pub open spec fn spec_first_unread(rows: Seq<ReadRow>, receipt: ReadUpTo, i: int) -> bool {
    &&& spec_unread(rows, receipt, i)
    &&& forall|j: int| 0 <= j < i ==> !#[trigger] spec_unread(rows, receipt, j)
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
    &&& spec_unread(rows, state.receipt, i)
    &&& rows[i].mention && !state.mentions.contains(rows[i].key)
    &&& i < screen.first || i >= screen.end
}

/// RR-9. Whether a key's row stands below the screen.
pub open spec fn spec_below(rows: Seq<ReadRow>, screen: Screen, key: u64) -> bool {
    exists|at: int| at >= screen.end && #[trigger] spec_stands(rows, key, at)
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

/// Where the account's own read receipt stands.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ReadUpTo {
    /// On the row with this key.
    Row(u64),
    /// On a row before every loaded one.
    Earlier,
    /// Nowhere: the account has none in the room.
    Never,
}

/// What a room that opens does next.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum OpenStep {
    /// The view goes to the row at this place, the first new one.
    Land(usize),
    /// A page of older rows is asked for.
    Older,
    /// The view stays at, or goes to, the newest row.
    Newest,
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
    /// How many new messages below the view have not been on screen.
    pub new: usize,
}

/// A [`Reading`] as the specification reads it.
#[verifier::ext_equal]
pub ghost struct ReadingModel {
    /// Where the receipt stood when the room opened or started over.
    pub receipt: ReadUpTo,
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
    receipt: ReadUpTo,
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
            receipt: self.receipt,
            line: self.line,
            reached: self.reached,
            seen: self.seen,
            mentions: ISet::new(|key: u64| self.mentions@.contains(key)),
            jumps: self.jumps@,
        }
    }
}

/// Decides what a room does next while it opens. `rows` are the panel's rows,
/// `read` where the account's receipt stands in them, `pages` how many pages
/// of older rows were loaded for it, and `ended` whether the start of the
/// timeline was reached or a page failed.
///
/// - RR-2: with the receipt's row loaded the view goes to the first new row,
///   and to the newest row where none is new. Before that one page after
///   another is asked for, until ten were loaded or `ended`; then, as without
///   a receipt, the view stays at the newest row.
/// - RR-11: the function has no precondition and never panics.
pub fn opening_step(rows: &[ReadRow], read: ReadUpTo, pages: u32, ended: bool) -> (step: OpenStep)
    ensures
        step == spec_opening(rows@, read, pages, ended),
        // RR-2. It lands exactly where the receipt's row is loaded and an
        // unread row stands after it, on the first of these.
        step is Land <==> read is Row && exists|i: int| #[trigger] spec_unread(rows@, read, i),
        step matches OpenStep::Land(i) ==> spec_first_unread(rows@, read, i as int),
        // It asks exactly for a receipt that is not loaded, ten times at most.
        step is Older <==> read is Earlier && !ended && pages < 10,
{
    let _ = (rows, read, pages, ended);
    OpenStep::Newest
}

impl Reading {
    /// A reader before whom the room has just opened. `rows` are the rows at
    /// that moment and `read` where the account's receipt stands in them.
    ///
    /// - RR-3: the receipt's place is kept, and the newest row's where there
    ///   is no receipt, so that what arrives later is new. The line stands
    ///   over the first new row, and there is none where nothing is new or
    ///   the receipt's row is not loaded. Nothing was on screen yet, and
    ///   there is nowhere to go back to.
    /// - RR-11: the function has no precondition and never panics.
    pub fn opened(rows: &[ReadRow], read: ReadUpTo) -> (reading: Reading)
        ensures
            reading@ == spec_start(rows@, read, Seq::empty()),
            // RR-3. The receipt's place.
            read is Never && rows@.len() > 0 ==> reading@.receipt == ReadUpTo::Row(
                rows@[rows@.len() - 1].key,
            ),
            !(read is Never) || rows@.len() == 0 ==> reading@.receipt == read,
            // The line.
            reading@.line is Some <==> read is Row && exists|i: int| #[trigger]
                spec_unread(rows@, read, i),
            forall|i: int| #[trigger]
                spec_first_unread(rows@, read, i) && read is Row ==> reading@.line == Some(
                    rows@[i].key,
                ),
            // Nothing else.
            !reading@.reached && reading@.seen is None && reading@.jumps.len() == 0,
            forall|key: u64| !#[trigger] reading@.mentions.contains(key),
    {
        let _ = rows;
        Reading {
            receipt: read,
            line: None,
            reached: false,
            seen: None,
            mentions: Vec::new(),
            jumps: Vec::new(),
        }
    }

    /// Takes up the account's receipt, read again when the room came back into
    /// focus, and answers whether the reader starts over from it.
    ///
    /// - RR-4: a receipt on a loaded row starts them over where a new row
    ///   stands after it, unless the line stands over the first of these
    ///   already: then it is the same catch-up, and what was seen of it stays
    ///   seen. A receipt whose row is not loaded starts them over where a new
    ///   row is loaded, unless the one held is not loaded either, as it was
    ///   when the room opened, or its row still is loaded. Starting over is
    ///   opening again, and keeps the places to go back to. Otherwise nothing
    ///   changes.
    /// - RR-11: the function has no precondition and never panics.
    pub fn read_again(&mut self, rows: &[ReadRow], read: ReadUpTo) -> (starts: bool)
        ensures
            starts == spec_starts_over(old(self)@, rows@, read),
            starts ==> final(self)@ == spec_start(rows@, read, old(self)@.jumps),
            !starts ==> final(self)@ == old(self)@,
            // RR-4. No receipt starts nothing over.
            read is Never ==> !starts,
            // One on a loaded row does so for a line that is not there yet.
            read is Row ==> (starts <==> exists|i: int| #[trigger]
                spec_first_unread(rows@, read, i) && old(self)@.line != Some(rows@[i].key)),
            // One that is not loaded does so once, and never while the row of
            // the one held is loaded.
            read is Earlier ==> (starts <==> !(old(self)@.receipt is Earlier) && (exists|i: int|
             #[trigger]
                spec_unread(rows@, read, i)) && forall|i: int|
                0 <= i < rows@.len() ==> old(self)@.receipt != ReadUpTo::Row(
                    (#[trigger] rows@[i]).key,
                )),
    {
        let _ = (&*self, rows, read);
        false
    }

    /// Notes that the receipt's row, which was not loaded when the room
    /// opened, is now, with the key `key`.
    ///
    /// - RR-5: the receipt's place and the line are what they would be had the
    ///   room opened with it, and all that was seen, gone to or left stays.
    ///   Nothing changes where the place was known, and where no row has the
    ///   key.
    /// - RR-11: the function has no precondition and never panics.
    pub fn found(&mut self, rows: &[ReadRow], key: u64)
        ensures
            final(self)@ == spec_found(old(self)@, rows@, key),
            // RR-5. When nothing changes.
            !(old(self)@.receipt is Earlier) ==> final(self)@ == old(self)@,
            (forall|i: int| 0 <= i < rows@.len() ==> (#[trigger] rows@[i]).key != key)
                ==> final(self)@ == old(self)@,
            // The place and the line, wherever a row has the key.
            old(self)@.receipt is Earlier && (exists|at: int| #[trigger]
                spec_stands(rows@, key, at)) ==> {
                &&& final(self)@.receipt == ReadUpTo::Row(key)
                &&& final(self)@.line is Some <==> exists|i: int| #[trigger]
                    spec_unread(rows@, ReadUpTo::Row(key), i)
                &&& forall|i: int| #[trigger]
                    spec_first_unread(rows@, ReadUpTo::Row(key), i) ==> final(self)@.line == Some(
                        rows@[i].key,
                    )
            },
            // The rest stays.
            final(self)@.reached == old(self)@.reached,
            final(self)@.seen == old(self)@.seen,
            final(self)@.mentions == old(self)@.mentions,
            final(self)@.jumps == old(self)@.jumps,
    {
        let _ = (&*self, rows, key);
    }

    /// Notes that the rows on screen were shown to the reader, in an active
    /// window.
    ///
    /// - RR-6: the mentions among them count as seen. The newest new row that
    ///   was on screen is the last new one of them, or the one it was where
    ///   that is loaded and stands later, or where none of them is new. The
    ///   first new message is reached once the line's row is among them.
    /// - RR-11: the function has no precondition and never panics.
    pub fn drawn(&mut self, rows: &[ReadRow], screen: Screen)
        ensures
            final(self)@ == spec_drawn(old(self)@, rows@, screen),
            // RR-6. The first new message.
            final(self)@.reached <==> old(self)@.reached || exists|i: int|
                0 <= i < rows@.len() && screen.first <= i < screen.end && old(self)@.line == Some(
                    (#[trigger] rows@[i]).key,
                ),
            // The mentions.
            forall|key: u64| #[trigger]
                final(self)@.mentions.contains(key) <==> old(self)@.mentions.contains(key)
                    || exists|i: int|
                    0 <= i < rows@.len() && screen.first <= i < screen.end && (
                    #[trigger] rows@[i]).mention && rows@[i].key == key,
            // The newest new row: it is what it was or an unread one on
            // screen, none on screen stands after it, and it never goes back.
            final(self)@.seen == old(self)@.seen || exists|i: int| #[trigger]
                spec_unread(rows@, old(self)@.receipt, i) && screen.first <= i < screen.end
                    && final(self)@.seen == Some(rows@[i].key),
            forall|i: int| #[trigger]
                spec_unread(rows@, old(self)@.receipt, i) && screen.first <= i < screen.end
                    ==> exists|at: int|
                    i <= at < rows@.len() && final(self)@.seen == Some((#[trigger] rows@[at]).key),
            forall|key: u64, was: int|
                old(self)@.seen == Some(key) && #[trigger] spec_stands(rows@, key, was) ==> exists|
                    at: int,
                |
                    was <= at < rows@.len() && final(self)@.seen == Some(
                        (#[trigger] rows@[at]).key,
                    ),
            // The rest stays.
            final(self)@.receipt == old(self)@.receipt,
            final(self)@.line == old(self)@.line,
            final(self)@.jumps == old(self)@.jumps,
    {
        let _ = (&*self, rows, screen);
    }

    /// The key of the row over which the line "New messages" stands, if there
    /// is one (RR-3).
    pub fn line(&self) -> (line: Option<u64>)
        ensures
            line == self@.line,
    {
        let _ = (self.receipt, self.line, self.reached, self.seen, &self.mentions, &self.jumps);
        None
    }

    /// Decides what the buttons over the messages show.
    ///
    /// - RR-7: `first` while the first new message was not reached and its row
    ///   is not on screen; also while the receipt's row is not loaded.
    ///   `newest` while a row the selection may rest on stands below the
    ///   screen, and `new` counts the new ones below it that stand after the
    ///   newest that was on screen.
    /// - RR-8: `mentions` counts the new mentions that have not been on screen
    ///   and are not there now.
    /// - RR-9: `back` exactly where [`Reading::back`] leads somewhere.
    /// - RR-11: the function has no precondition and never panics.
    pub fn buttons(&self, rows: &[ReadRow], screen: Screen) -> (shown: Buttons)
        ensures
            shown.first == spec_first_shown(self@, rows@, screen),
            shown.back <==> spec_back(self@.jumps, rows@, screen) is Some,
            shown.mentions == spec_mentions(self@, rows@, screen),
            shown.newest <==> spec_first(
                |i: int| spec_selectable(rows@[i].kind),
                screen.end as int,
                rows@.len() as int,
            ) is Some,
            shown.new == spec_new_below(self@, rows@, screen),
            // RR-7. The first new message.
            shown.first <==> !self@.reached && (self@.line is Some || self@.receipt is Earlier)
                && forall|i: int|
                0 <= i < rows@.len() && screen.first <= i < screen.end ==> self@.line != Some(
                    (#[trigger] rows@[i]).key,
                ),
            // The newest message, whoever sent it.
            shown.newest <==> exists|i: int|
                screen.end <= i < rows@.len() && ((#[trigger] rows@[i]).kind is Message
                    || rows@[i].kind is Undecryptable || rows@[i].kind is Module
                    || rows@[i].kind is Fallback),
            // What is new below, and never more than there are rows.
            shown.new > 0 <==> exists|i: int| #[trigger]
                spec_unread(rows@, self@.receipt, i) && i >= screen.end && !spec_seen_by(
                    rows@,
                    self@.seen,
                    i,
                ),
            shown.new > 0 ==> shown.newest && shown.new <= rows@.len() - screen.end,
            // RR-8. The mentions.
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
    pub fn went_to_first(&mut self)
        ensures
            final(self)@ == (ReadingModel { reached: true, ..old(self)@ }),
    {
        let _ = &*self;
    }

    /// Notes that a jump was made from the row `key`.
    ///
    /// - RR-9: it is the newest place to go back to, behind the others. Where
    ///   it is that already nothing changes, and of more than 32 the oldest
    ///   goes.
    /// - RR-11: the function has no precondition and never panics.
    pub fn left(&mut self, key: u64)
        ensures
            final(self)@ == (ReadingModel {
                jumps: spec_left(old(self)@.jumps, key),
                ..old(self)@
            }),
            // RR-9. The key is the newest now.
            final(self)@.jumps.len() > 0 && final(self)@.jumps[final(self)@.jumps.len() - 1] == key,
            // It is not added twice in a row.
            old(self)@.jumps.len() > 0 && old(self)@.jumps[old(self)@.jumps.len() - 1] == key
                ==> final(self)@ == old(self)@,
            // Otherwise the ones before it are the newest of those there were,
            // at most 32 with it.
            old(self)@.jumps.len() == 0 || old(self)@.jumps[old(self)@.jumps.len() - 1] != key ==> {
                let (was, now) = (old(self)@.jumps, final(self)@.jumps);
                &&& now.len() == if was.len() < 32 {
                    was.len() + 1
                } else {
                    32
                }
                &&& forall|back: int|
                    #![trigger now[now.len() - 1 - back]]
                    1 <= back < now.len() ==> now[now.len() - 1 - back] == was[was.len() - back]
            },
    {
        let _ = (&*self, key);
    }

    /// Goes back to the newest place a jump was made from that stands below
    /// the screen, and answers its place.
    ///
    /// - RR-9: that place and all noted after it are forgotten: those were
    ///   passed over, since their rows are on screen, above it or not loaded.
    ///   Where no place stands below, the answer is none and all are kept.
    /// - RR-11: the function has no precondition and never panics.
    pub fn back(&mut self, rows: &[ReadRow], screen: Screen) -> (to: Option<usize>)
        ensures
            match spec_back(old(self)@.jumps, rows@, screen) {
                Some(j) => {
                    &&& to is Some && spec_place(rows@, old(self)@.jumps[j]) == Some(to->0 as int)
                    &&& final(self)@ == (ReadingModel {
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

    /// Notes that the reader reached the newest message.
    ///
    /// - RR-9: all places to go back to are forgotten, and nothing else.
    pub fn at_newest(&mut self)
        ensures
            final(self)@ == (ReadingModel { jumps: Seq::empty(), ..old(self)@ }),
            final(self)@.jumps.len() == 0,
    {
        let _ = &*self;
    }

    /// Decides whether sending a message leaves the view where it is, rather
    /// than going to the newest one.
    ///
    /// - RR-7: exactly while [`Reading::buttons`] counts something new below.
    /// - RR-11: the function has no precondition and never panics.
    pub fn stays_on_send(&self, rows: &[ReadRow], screen: Screen) -> (stays: bool)
        ensures
            stays <==> spec_new_below(self@, rows@, screen) > 0,
            // RR-7. An unread row below that does not count as seen.
            stays <==> exists|i: int| #[trigger]
                spec_unread(rows@, self@.receipt, i) && i >= screen.end && !spec_seen_by(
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
    /// - RR-10: every key held, the receipt's, the line's, those of what was
    ///   seen and those of the places to go back to, is replaced by the new
    ///   one its first pair names, all at once, and stays where no pair has
    ///   it.
    /// - RR-11: the function has no precondition and never panics.
    pub fn carried(&mut self, moved: &[(u64, u64)])
        ensures
            final(self)@ == spec_carried(old(self)@, moved@),
            // RR-10. The receipt.
            match (old(self)@.receipt, final(self)@.receipt) {
                (ReadUpTo::Row(key), ReadUpTo::Row(new)) => spec_renames(moved@, key, new),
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
            final(self)@.reached == old(self)@.reached,
    {
        let _ = (&*self, moved);
    }
}

/// RR-2, RR-3. A room lands on the row its line stands over, and has a line
/// exactly where it lands, however many pages were loaded.
pub proof fn lemma_rr2_it_lands_at_the_line(
    rows: Seq<ReadRow>,
    read: ReadUpTo,
    pages: u32,
    ended: bool,
    jumps: Seq<u64>,
)
    requires
        rows.len() <= usize::MAX,
    ensures
        match (spec_opening(rows, read, pages, ended), spec_start(rows, read, jumps).line) {
            (OpenStep::Land(i), Some(key)) => i < rows.len() && rows[i as int].key == key,
            (step, line) => !(step is Land) && line is None,
        },
{
}

/// RR-4. A reader who started over from a receipt does not start over from it
/// again, however often the room comes into focus: not after more rows
/// arrived, not after rows were on screen, the first new message was gone to
/// or jumps were made, and so a button that went away does not come back.
pub proof fn lemma_rr4_the_same_receipt_starts_over_once(
    before: ReadingModel,
    after: ReadingModel,
    rows: Seq<ReadRow>,
    more: Seq<ReadRow>,
    read: ReadUpTo,
)
    requires
        spec_starts_over(before, rows, read),
        after.receipt == spec_start(rows, read, before.jumps).receipt,
        after.line == spec_start(rows, read, before.jumps).line,
    ensures
        !spec_starts_over(after, rows + more, read),
{
}

/// RR-5. A room that opened before its receipt's row was loaded, and that
/// found it before anything was on screen, is as if it opened then.
pub proof fn lemma_rr5_found_is_opened(
    early: Seq<ReadRow>,
    rows: Seq<ReadRow>,
    key: u64,
    at: int,
    jumps: Seq<u64>,
)
    requires
        0 <= at < rows.len(),
        rows[at].key == key,
    ensures
        spec_found(spec_start(early, ReadUpTo::Earlier, jumps), rows, key) == spec_start(
            rows,
            ReadUpTo::Row(key),
            jumps,
        ),
{
}

/// RR-7, RR-8. The numbers count: a message that arrives below the view, with
/// a key of its own, adds one to `new` if it is one the selection may rest on,
/// of somebody else, and the receipt's place is known, and then one to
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
        state.receipt != ReadUpTo::Row(row.key),
        state.seen != Some(row.key),
        !state.mentions.contains(row.key),
    ensures
        ({
            let counts = !row.own && (row.kind is Message || row.kind is Undecryptable
                || row.kind is Module || row.kind is Fallback) && (state.receipt is Earlier
                || exists|i: int|
                0 <= i < rows.len() && state.receipt == ReadUpTo::Row((#[trigger] rows[i]).key));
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
pub proof fn lemma_rr9_a_jump_is_gone_back(
    jumps: Seq<u64>,
    rows: Seq<ReadRow>,
    screen: Screen,
    at: int,
)
    requires
        jumps.len() <= 32,
        screen.end <= at,
        spec_stands(rows, rows[at].key, at),
        jumps.len() > 0 ==> jumps.last() != rows[at].key,
    ensures
        ({
            let noted = spec_left(jumps, rows[at].key);
            &&& noted.len() <= 32
            &&& spec_back(noted, rows, screen) == Some(noted.len() - 1)
            &&& noted.drop_last() == if jumps.len() < 32 {
                jumps
            } else {
                jumps.skip(1)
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
            &&& spec_opening(rows, ReadUpTo::Row(1), 0, false) == OpenStep::Land(3)
            &&& spec_opening(rows, ReadUpTo::Row(3), 10, true) == OpenStep::Land(3)
            &&& spec_opening(rows, ReadUpTo::Row(6), 0, false) == OpenStep::Land(6)
            &&& spec_opening(rows, ReadUpTo::Row(7), 0, false) == OpenStep::Land(8)
            &&& spec_opening(rows, ReadUpTo::Row(9), 0, false) == OpenStep::Newest
            &&& spec_opening(rows, ReadUpTo::Row(77), 0, false) == OpenStep::Newest
            &&& spec_opening(rows, ReadUpTo::Never, 0, false) == OpenStep::Newest
            &&& spec_opening(rows, ReadUpTo::Earlier, 0, false) == OpenStep::Older
            &&& spec_opening(rows, ReadUpTo::Earlier, 9, false) == OpenStep::Older
            &&& spec_opening(rows, ReadUpTo::Earlier, 10, false) == OpenStep::Newest
            &&& spec_opening(rows, ReadUpTo::Earlier, 0, true)
                == OpenStep::Newest
            // The line, and what stands for a receipt there is none of.
            &&& spec_start(rows, ReadUpTo::Row(1), none).line == Some(4u64)
            &&& spec_start(rows, ReadUpTo::Earlier, none).line is None
            &&& spec_start(rows, ReadUpTo::Never, none).line is None
            &&& spec_start(rows, ReadUpTo::Never, none).receipt == ReadUpTo::Row(
                9,
            )
            // A reader up to 1 starts over at 7 and not at 3, before which
            // nothing new stands.
            &&& spec_starts_over(spec_start(rows, ReadUpTo::Row(1), none), rows, ReadUpTo::Row(6))
            &&& !spec_starts_over(
                spec_start(rows, ReadUpTo::Row(1), none),
                rows,
                ReadUpTo::Row(3),
            )
            // Everything read, or a receipt that is not loaded while the one
            // held is, starts nothing over.
            &&& !spec_starts_over(spec_start(rows, ReadUpTo::Row(1), none), rows, ReadUpTo::Row(9))
            &&& !spec_starts_over(
                spec_start(rows, ReadUpTo::Row(1), none),
                rows,
                ReadUpTo::Earlier,
            )
            // Rows that no longer hold it do.
            &&& spec_starts_over(
                spec_start(rows, ReadUpTo::Row(1), none),
                rows.skip(3),
                ReadUpTo::Earlier,
            )
        }),
{
}

/// RR-6 to RR-8, in values, over [`spec_example`], for a room that opened with
/// the receipt on the first message: what the buttons show before anything
/// was drawn, with the first two rows on screen; with the first mention on
/// screen; and back up again.
pub proof fn lemma_rr6_in_values()
    ensures
        ({
            let rows = spec_example();
            let opened = spec_start(rows, ReadUpTo::Row(1), Seq::empty());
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
            &&& spec_next_mention(end, rows, past) == Some(3int)
        }),
{
}

/// RR-9 and RR-10, in values, over [`spec_example`]: of the places 8, 4 and
/// 77, with the rows 3 to 5 on screen, the reader goes back to 8 and passes
/// over 4, which is on screen, and 77, which no row has; and two rows that
/// exchange their keys exchange them once.
pub proof fn lemma_rr9_in_values()
    ensures
        ({
            let rows = spec_example();
            let screen = Screen { first: 3, end: 6 };
            &&& spec_back(seq![7u64, 8, 4, 77], rows, screen) == Some(1int)
            &&& spec_back(seq![7u64], rows, screen) == Some(0int)
            &&& spec_back(seq![1u64, 4, 77], rows, screen) is None
            &&& spec_left(seq![7u64], 8) == seq![7u64, 8]
            &&& spec_left(seq![7u64, 8], 8) == seq![7u64, 8]
            &&& spec_left(seq![7u64, 8], 7) == seq![7u64, 8, 7]
            &&& spec_moved(seq![(1u64, 2u64), (2, 1)], 1) == 2
            &&& spec_moved(seq![(1u64, 2u64), (2, 1)], 2) == 1
            &&& spec_moved(seq![(1u64, 2u64), (2, 1)], 3) == 3
        }),
{
}

} // verus!
