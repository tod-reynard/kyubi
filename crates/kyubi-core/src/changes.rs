// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Changes of the room in a timeline (D1030, D1031, D1033): which look a change
//! has, and a deleted message, how neighbours fold into one line, what that line says, and what differs
//! between a change and what was before it.
//!
//! Component 177 of [verification.md](../../../docs/verification.md),
//! properties RC-1 to RC-15.
//!
//! - [`look`] says how a change is drawn, from what the two settings hold for
//!   the room and for the account.
//! - [`deleted_look`] says how a deleted message is drawn, from who wrote it
//!   and who deleted it.
//! - [`places`] says of each row of a list what it draws once the runs of
//!   collapsed changes are folded or opened, [`toggled`] which runs are open
//!   after a press on one, and [`change_kind`] what a change is to the
//!   selection and to the reader.
//! - [`told`] says who did what in a run, for its one line.
//! - [`difference`] lists the values that differ between two contents.
//!
//! The shell gives every row, person, deed, path and value a number of its
//! own, so no identifier and no content comes in here. No function has a
//! precondition, and none panics.
use crate::key_pool::RowKind;
#[cfg(verus_only)]
use crate::key_pool::spec_selectable;
use vstd::prelude::*;

verus! {

/// How a change of the room is drawn (`timeline.event_visibility`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Look {
    /// `shown`: a line of its own.
    Shown,
    /// `collapsed`: a line that folds together with its neighbours.
    Collapsed,
    /// `hidden`: no line.
    Hidden,
}

/// What reading the two settings gave at one scope: the room's resolved
/// values, or the account's.
#[derive(Clone, Copy, PartialEq, Eq)]
#[expect(clippy::option_option, reason = "the map unread, and the map without an entry")]
pub struct LookRead {
    /// `timeline.show_membership_events`; `None` where nothing was read.
    pub membership: Option<bool>,
    /// `timeline.event_visibility`: `None` where the map was not read,
    /// `Some(None)` where it was and has no entry for the change's event type,
    /// and else that entry.
    pub look: Option<Option<Look>>,
}

/// Which deleted messages leave a line (`timeline.deleted_messages`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DeletedShown {
    /// `all`: every one.
    All,
    /// `own`: the user's own that somebody else deleted.
    Own,
    /// `none`: none.
    Nothing,
}

/// Who deleted a message, as far as the homeserver says it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DeletedBy {
    /// Whoever wrote it.
    Author,
    /// Somebody else.
    Other,
    /// The homeserver's copy of the event names nobody.
    Unsaid,
    /// The homeserver's copy is not there yet.
    Awaited,
    /// Nobody yet: the account's own deletion of it failed.
    Refused,
}

/// A deleted message, as far as its look depends on it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Deletion {
    /// Whether the account whose timeline it is wrote the message.
    pub own: bool,
    /// Who deleted it.
    pub by: DeletedBy,
    /// Whether the message began a thread whose line stands under it wherever
    /// it is drawn.
    pub thread: bool,
}

/// What stands at a place of a timeline's list.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Stands {
    /// Nothing is drawn there.
    Nothing,
    /// A change of the room, with its look.
    Change(Look),
    /// Anything else that is drawn: a message, a day divider, the start of the
    /// room, a module's row.
    Drawn,
}

/// One row of a timeline's list, as far as folding reads it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct RunRow {
    /// The row's stable key in its timeline, an interned integer.
    pub key: u64,
    /// What stands there.
    pub stands: Stands,
}

/// What a row draws once runs are folded. A run is the collapsed changes with
/// nothing drawn between them.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// Nothing: nothing stands there, or a hidden change.
    Absent,
    /// Itself: anything drawn that does not fold, a shown change, and a
    /// collapsed one that is alone in its run.
    Apart,
    /// The first change of a closed run of two or more: it draws the run's one
    /// line.
    Closed {
        /// The place of the run's last change.
        last: usize,
        /// How many changes the run has.
        changes: usize,
    },
    /// Any later change of a closed run: it is not drawn.
    Within {
        /// The place of the run's first change, which draws the run's line.
        head: usize,
    },
    /// The first change of an open run: it draws the run's line and its own
    /// below it.
    Opened {
        /// The place of the run's last change.
        last: usize,
        /// How many changes the run has.
        changes: usize,
    },
    /// Any later change of an open run: it draws its own line.
    Below {
        /// The place of the run's first change, which draws the run's line.
        head: usize,
    },
}

/// A run once it was opened or closed.
pub struct Toggled {
    /// The keys that hold runs open from now on.
    pub open: Vec<u64>,
    /// The key of the run's first change, where the selection goes when the
    /// run closes.
    pub head: u64,
    /// Whether the run is open now.
    pub opened: bool,
}

/// What one change of a run did, and who it is told of.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Deed {
    /// The shell's number for what was done: joined, left, and so on. Equal
    /// numbers are told together.
    pub deed: u64,
    /// The shell's number for the person it is told of, or `None` where the
    /// shell knows none.
    pub who: Option<u64>,
}

/// One part of a run's line: a deed and who did it.
pub struct Told {
    /// The deed's number.
    pub deed: u64,
    /// The persons named, each once.
    pub named: Vec<u64>,
    /// How many further persons did it; never one.
    pub others: usize,
    /// How many changes of the run did it, whoever they are of.
    pub times: usize,
}

/// One value of a content that was laid out flat.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Leaf {
    /// The shell's number for where it stands. Equal numbers are one place.
    pub path: u64,
    /// Whether it is an entry of the list at the path, whose place in the
    /// list does not count.
    pub item: bool,
    /// The shell's number for the value. Equal numbers are equal values.
    pub value: u64,
}

/// One line of a difference, by places in the two contents: with both the
/// value changed, with `after` alone it was added, and with `before` alone it
/// was taken away.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Differs {
    /// The place of the old value in the content before.
    pub before: Option<usize>,
    /// The place of the new value in the content after.
    pub after: Option<usize>,
}

/// A [`Toggled`] in a specification.
#[verifier::ext_equal]
pub ghost struct ToggledModel {
    /// The keys that hold runs open.
    pub open: Seq<u64>,
    /// The key of the run's first change.
    pub head: u64,
    /// Whether the run is open now.
    pub opened: bool,
}

/// A [`Told`] in a specification.
#[verifier::ext_equal]
pub ghost struct ToldModel {
    /// The deed.
    pub deed: u64,
    /// The persons named.
    pub named: Seq<u64>,
    /// How many further persons did it.
    pub others: nat,
    /// How many changes did it.
    pub times: nat,
}

impl View for Toggled {
    type V = ToggledModel;

    open spec fn view(&self) -> ToggledModel {
        ToggledModel { open: self.open@, head: self.head, opened: self.opened }
    }
}

impl View for Told {
    type V = ToldModel;

    open spec fn view(&self) -> ToldModel {
        ToldModel {
            deed: self.deed,
            named: self.named@,
            others: self.others as nat,
            times: self.times as nat,
        }
    }
}

// ---------------------------------------------------------------------------
// RC-1, RC-2: the look of a change
// ---------------------------------------------------------------------------
/// RC-1. A setting's value: what was read for the room, else what was read for
/// the account, else the default.
pub closed spec fn spec_in_force<T>(room: Option<T>, account: Option<T>, default: T) -> T {
    if room is Some {
        room->0
    } else if account is Some {
        account->0
    } else {
        default
    }
}

/// RC-2. The look of a change: none for a member event while the settings hide
/// those, else the entry of its type, else `collapsed`.
pub closed spec fn spec_look(member: bool, room: LookRead, account: LookRead) -> Look {
    if member && !spec_in_force(room.membership, account.membership, true) {
        Look::Hidden
    } else {
        match spec_in_force(room.look, account.look, None) {
            Some(entry) => entry,
            None => Look::Collapsed,
        }
    }
}

// ---------------------------------------------------------------------------
// RC-15: the look of a deleted message
// ---------------------------------------------------------------------------
/// RC-15. Whether a deletion is one that the user is told of by itself: of
/// their own message, by somebody else or by nobody knows whom.
pub closed spec fn spec_moderated(deletion: Deletion) -> bool {
    deletion.own && (deletion.by is Other || deletion.by is Unsaid)
}

/// RC-15. The look of a deleted message: a line of its own where it carries a
/// thread's line, where it is not deleted after all, and for one of the user's
/// own that somebody else deleted unless none is to be shown; of the others,
/// all fold or none is there.
pub closed spec fn spec_deleted_look(
    room: Option<DeletedShown>,
    account: Option<DeletedShown>,
    deletion: Deletion,
) -> Look {
    let shown = spec_in_force(room, account, DeletedShown::Own);
    if deletion.thread || deletion.by is Refused || (spec_moderated(deletion) && !(
    shown is Nothing)) {
        Look::Shown
    } else if shown is All {
        Look::Collapsed
    } else {
        Look::Hidden
    }
}

// ---------------------------------------------------------------------------
// RC-3 to RC-5: places
// ---------------------------------------------------------------------------
/// RC-3. Whether nothing is drawn for a row.
pub closed spec fn spec_absent(row: RunRow) -> bool {
    match row.stands {
        Stands::Nothing => true,
        Stands::Change(look) => look is Hidden,
        Stands::Drawn => false,
    }
}

/// RC-4. Whether a row is a change that folds.
pub closed spec fn spec_folds(row: RunRow) -> bool {
    match row.stands {
        Stands::Change(look) => look is Collapsed,
        _ => false,
    }
}

/// RC-4. The first change of the run that `found` is in, by a walk back from
/// `at`: rows that nothing draws are passed over, and any other row that does
/// not fold ends it.
pub closed spec fn spec_head(rows: Seq<RunRow>, at: int, found: int) -> int
    decreases at,
{
    if at <= 0 || at > rows.len() {
        found
    } else if spec_folds(rows[at - 1]) {
        spec_head(rows, at - 1, at - 1)
    } else if spec_absent(rows[at - 1]) {
        spec_head(rows, at - 1, found)
    } else {
        found
    }
}

/// RC-4. The last change of the run that `found` is in, by a walk on from
/// `at`.
pub closed spec fn spec_last(rows: Seq<RunRow>, at: int, found: int) -> int
    decreases rows.len() - at,
{
    if at < 0 || at >= rows.len() {
        found
    } else if spec_folds(rows[at]) {
        spec_last(rows, at + 1, at)
    } else if spec_absent(rows[at]) {
        spec_last(rows, at + 1, found)
    } else {
        found
    }
}

/// RC-4. How many rows from `from` up to `to`, without it, fold.
pub closed spec fn spec_changes(rows: Seq<RunRow>, from: int, to: int) -> nat
    decreases to - from,
{
    if to <= from {
        0
    } else {
        spec_changes(rows, from, to - 1) + if spec_folds(rows[to - 1]) {
            1nat
        } else {
            0nat
        }
    }
}

/// RC-5. Whether one of the changes from `head` to `last` has a key that holds
/// a run open.
pub closed spec fn spec_is_open(rows: Seq<RunRow>, open: Seq<u64>, head: int, last: int) -> bool {
    exists|j: int| head <= j <= last && spec_folds(#[trigger] rows[j]) && open.contains(rows[j].key)
}

/// RC-3 to RC-5. What the row at `i` draws, by the walks.
pub closed spec fn spec_place(rows: Seq<RunRow>, open: Seq<u64>, i: int) -> Place {
    let head = spec_head(rows, i, i);
    let last = spec_last(rows, i + 1, i);
    let changes = spec_changes(rows, head, last + 1);
    if spec_absent(rows[i]) {
        Place::Absent
    } else if !spec_folds(rows[i]) || head == last {
        Place::Apart
    } else if spec_is_open(rows, open, head, last) {
        if i == head {
            Place::Opened { last: last as usize, changes: changes as usize }
        } else {
            Place::Below { head: head as usize }
        }
    } else if i == head {
        Place::Closed { last: last as usize, changes: changes as usize }
    } else {
        Place::Within { head: head as usize }
    }
}

/// RC-3. One answer for each row.
pub closed spec fn spec_places(rows: Seq<RunRow>, open: Seq<u64>) -> Seq<Place> {
    Seq::new(rows.len(), |i: int| spec_place(rows, open, i))
}

/// RC-4, in the terms of the rows: whether the changes at `i` and `j` are of
/// one run. Both are collapsed, and between them stand neither a shown change
/// nor anything else that is drawn. A collapsed change is of one run with
/// itself.
pub open spec fn spec_together(rows: Seq<RunRow>, i: int, j: int) -> bool {
    &&& 0 <= i < rows.len() && rows[i].stands == Stands::Change(Look::Collapsed)
    &&& 0 <= j < rows.len() && rows[j].stands == Stands::Change(Look::Collapsed)
    &&& forall|k: int|
        i < k < j || j < k < i ==> !((#[trigger] rows[k]).stands is Drawn) && rows[k].stands
            != Stands::Change(Look::Shown)
}

/// RC-4, in the terms of the rows: whether a run that begins at `i` ends at
/// `last` and has so many changes. They are the collapsed ones from the one to
/// the other.
pub open spec fn spec_runs_to(rows: Seq<RunRow>, i: int, last: usize, changes: usize) -> bool {
    &&& i < last < rows.len() && spec_together(rows, i, last as int)
    &&& forall|j: int| #[trigger] spec_together(rows, i, j) ==> j <= last
    &&& changes == rows.subrange(i, last + 1).filter(
        |row: RunRow| row.stands == Stands::Change(Look::Collapsed),
    ).len()
}

/// RC-4, in the terms of the rows: whether the run that the change at `i` is in
/// begins at an earlier one, at `head`.
pub open spec fn spec_begins_at(rows: Seq<RunRow>, i: int, head: usize) -> bool {
    &&& head < i && spec_together(rows, i, head as int)
    &&& forall|j: int| #[trigger] spec_together(rows, i, j) ==> head <= j
}

/// RC-5, in the terms of the rows: whether the run that the change at `i` is in
/// is held open by the key of any of its changes.
pub open spec fn spec_held_open(rows: Seq<RunRow>, open: Seq<u64>, i: int) -> bool {
    exists|j: int| #[trigger] spec_together(rows, i, j) && open.contains(rows[j].key)
}

/// RC-3 to RC-5, in the terms of the rows: whether `place` is what the row at
/// `i` draws.
pub open spec fn spec_draws(rows: Seq<RunRow>, open: Seq<u64>, i: int, place: Place) -> bool {
    let earlier = exists|j: int| j < i && #[trigger] spec_together(rows, i, j);
    let later = exists|j: int| i < j && #[trigger] spec_together(rows, i, j);
    &&& place is Absent <==> rows[i].stands is Nothing || rows[i].stands == Stands::Change(
        Look::Hidden,
    )
    &&& place is Apart <==> rows[i].stands is Drawn || rows[i].stands == Stands::Change(Look::Shown)
        || (rows[i].stands == Stands::Change(Look::Collapsed) && !earlier && !later)
    &&& place is Closed <==> later && !earlier && !spec_held_open(rows, open, i)
    &&& place is Within <==> earlier && !spec_held_open(rows, open, i)
    &&& place is Opened <==> later && !earlier && spec_held_open(rows, open, i)
    &&& place is Below <==> earlier && spec_held_open(rows, open, i)
    &&& place matches Place::Closed { last, changes } ==> spec_runs_to(rows, i, last, changes)
    &&& place matches Place::Opened { last, changes } ==> spec_runs_to(rows, i, last, changes)
    &&& place matches Place::Within { head } ==> spec_begins_at(rows, i, head)
    &&& place matches Place::Below { head } ==> spec_begins_at(rows, i, head)
}

// ---------------------------------------------------------------------------
// RC-6, RC-7: opening and closing a run
// ---------------------------------------------------------------------------
/// RC-6. The place of the first row from `at` on that has a key.
pub closed spec fn spec_row_of(rows: Seq<RunRow>, key: u64, at: int) -> Option<int>
    decreases rows.len() - at,
{
    if at < 0 || at >= rows.len() {
        None
    } else if rows[at].key == key {
        Some(at)
    } else {
        spec_row_of(rows, key, at + 1)
    }
}

/// RC-7. Whether `key` is that of one of the changes from `head` to `last`.
pub closed spec fn spec_keeps(rows: Seq<RunRow>, head: int, last: int, key: u64) -> bool {
    exists|j: int| head <= j <= last && spec_folds(#[trigger] rows[j]) && rows[j].key == key
}

/// RC-6, RC-7. The run of the first row with `key` opened or closed, by the
/// walks.
pub closed spec fn spec_toggled(rows: Seq<RunRow>, open: Seq<u64>, key: u64) -> Option<
    ToggledModel,
> {
    match spec_row_of(rows, key, 0) {
        Some(i) => {
            let head = spec_head(rows, i, i);
            let last = spec_last(rows, i + 1, i);
            if !spec_folds(rows[i]) || head == last {
                None
            } else if spec_is_open(rows, open, head, last) {
                Some(
                    ToggledModel {
                        open: open.filter(|held: u64| !spec_keeps(rows, head, last, held)),
                        head: rows[head].key,
                        opened: false,
                    },
                )
            } else {
                Some(ToggledModel { open: open.push(key), head: rows[head].key, opened: true })
            }
        },
        None => None,
    }
}

/// The answer of [`toggled`] in a specification.
pub open spec fn spec_turn(toggled: Option<Toggled>) -> Option<ToggledModel> {
    match toggled {
        Some(toggled) => Some(toggled@),
        None => None,
    }
}

/// RC-6, in the terms of the rows: whether the first row with a key is at `i`.
pub open spec fn spec_is_row_of(rows: Seq<RunRow>, key: u64, i: int) -> bool {
    &&& 0 <= i < rows.len() && rows[i].key == key
    &&& forall|j: int| 0 <= j < i ==> (#[trigger] rows[j]).key != key
}

/// RC-7, in the terms of the rows: whether `key` is that of a change of the run
/// that the change at `i` is in.
pub open spec fn spec_key_of_run(rows: Seq<RunRow>, i: int, key: u64) -> bool {
    exists|j: int| #[trigger] spec_together(rows, i, j) && rows[j].key == key
}

/// RC-6, RC-7, in the terms of the rows: whether `now` is the run that the
/// change at `i` is in once it was turned.
pub open spec fn spec_turns(rows: Seq<RunRow>, open: Seq<u64>, i: int, now: ToggledModel) -> bool {
    // It is open now exactly if it was not.
    &&& now.opened <==> !spec_held_open(
        rows,
        open,
        i,
    )
    // The key of the run's first change.
    &&& exists|h: int| #[trigger]
        spec_together(rows, i, h) && rows[h].key == now.head && forall|j: int| #[trigger]
            spec_together(rows, i, j) ==> h
                <= j
            // Opening keeps every key and adds the one that was pressed; closing takes
            // away the run's keys and no other.
    &&& now.opened ==> now.open == open.push(rows[i].key)
    &&& !now.opened ==> forall|held: u64| #[trigger]
        now.open.contains(held) <==> open.contains(held) && !spec_key_of_run(rows, i, held)
}

/// RC-7. What a row draws once its run was turned: the same as before, but
/// open for closed and closed for open.
pub open spec fn spec_turned(place: Place) -> Place {
    match place {
        Place::Closed { last, changes } => Place::Opened { last, changes },
        Place::Opened { last, changes } => Place::Closed { last, changes },
        Place::Within { head } => Place::Below { head },
        Place::Below { head } => Place::Within { head },
        Place::Absent | Place::Apart => place,
    }
}

// ---------------------------------------------------------------------------
// RC-8: what a change is to the selection and the reader
// ---------------------------------------------------------------------------
/// RC-8. The kind of a change's row: one that nothing draws where the change is
/// absent or folded away.
pub closed spec fn spec_change_kind(place: Place) -> RowKind {
    match place {
        Place::Absent | Place::Within { .. } => RowKind::Undrawn,
        _ => RowKind::Change,
    }
}

// ---------------------------------------------------------------------------
// RC-9, RC-10: what a run's line says
// ---------------------------------------------------------------------------
/// RC-9. The deeds, each once, by a walk: one met before is passed over.
pub closed spec fn spec_deeds(deeds: Seq<Deed>) -> Seq<u64>
    decreases deeds.len(),
{
    if deeds.len() == 0 {
        Seq::empty()
    } else {
        let before = spec_deeds(deeds.drop_last());
        if before.contains(deeds.last().deed) {
            before
        } else {
            before.push(deeds.last().deed)
        }
    }
}

/// RC-10. Who did a deed, each once, by a walk.
pub closed spec fn spec_people(deeds: Seq<Deed>, deed: u64) -> Seq<u64>
    decreases deeds.len(),
{
    if deeds.len() == 0 {
        Seq::empty()
    } else {
        let before = spec_people(deeds.drop_last(), deed);
        match deeds.last().who {
            Some(who) if deeds.last().deed == deed && !before.contains(who) => before.push(who),
            _ => before,
        }
    }
}

/// RC-9. How many changes did a deed, by a walk.
pub closed spec fn spec_times(deeds: Seq<Deed>, deed: u64) -> nat
    decreases deeds.len(),
{
    if deeds.len() == 0 {
        0
    } else {
        spec_times(deeds.drop_last(), deed) + if deeds.last().deed == deed {
            1nat
        } else {
            0nat
        }
    }
}

/// RC-9, RC-10. What is told of one deed: all who did it where they are no more
/// than one over `most`, else the first `most` of them and how many are left.
pub closed spec fn spec_told_of(deeds: Seq<Deed>, most: nat, deed: u64) -> ToldModel {
    let people = spec_people(deeds, deed);
    let named = if people.len() <= most + 1 {
        people
    } else {
        people.take(most as int)
    };
    ToldModel {
        deed,
        named,
        others: (people.len() - named.len()) as nat,
        times: spec_times(deeds, deed),
    }
}

/// RC-9, RC-10. What a run's line says, by the walks.
pub closed spec fn spec_told(deeds: Seq<Deed>, most: nat) -> Seq<ToldModel> {
    let all = spec_deeds(deeds);
    Seq::new(all.len(), |k: int| spec_told_of(deeds, most, all[k]))
}

/// The answer of [`told`] in a specification.
pub open spec fn spec_line(told: Seq<Told>) -> Seq<ToldModel> {
    Seq::new(told.len(), |k: int| told[k]@)
}

/// RC-9, in the terms of the changes: whether some change did `deed` before any
/// did `other`.
pub open spec fn spec_done_before(deeds: Seq<Deed>, deed: u64, other: u64) -> bool {
    exists|i: int|
        0 <= i < deeds.len() && (#[trigger] deeds[i]).deed == deed && forall|j: int|
            0 <= j <= i ==> (#[trigger] deeds[j]).deed != other
}

/// RC-9. Whether a deed is told somewhere in the line.
pub open spec fn spec_is_told(told: Seq<Told>, deed: u64) -> bool {
    exists|k: int| 0 <= k < told.len() && (#[trigger] told[k]).deed == deed
}

/// RC-10, in the terms of the changes: whether the change at `i` is one with
/// which `person` did `deed`.
pub open spec fn spec_did(deeds: Seq<Deed>, deed: u64, person: u64, i: int) -> bool {
    0 <= i < deeds.len() && deeds[i].deed == deed && deeds[i].who == Some(person)
}

/// RC-10. Whether `person` did `deed` at all.
pub open spec fn spec_did_ever(deeds: Seq<Deed>, deed: u64, person: u64) -> bool {
    exists|i: int| #[trigger] spec_did(deeds, deed, person, i)
}

/// RC-10. Whether `p` did `deed` before `q` ever did.
pub open spec fn spec_did_first(deeds: Seq<Deed>, deed: u64, p: u64, q: u64) -> bool {
    exists|i: int| #[trigger]
        spec_did(deeds, deed, p, i) && forall|j: int| #[trigger]
            spec_did(deeds, deed, q, j) ==> i < j
}

/// RC-10, in the terms of the changes: whether `all` are the persons who did
/// `deed`, each once, by the first time each did.
pub open spec fn spec_all_who(deeds: Seq<Deed>, deed: u64, all: Seq<u64>) -> bool {
    &&& all.no_duplicates()
    &&& forall|p: u64|
        #![trigger all.contains(p)]
        #![trigger spec_did_ever(deeds, deed, p)]
        all.contains(p) <==> spec_did_ever(deeds, deed, p)
    &&& forall|a: int, b: int|
        #![trigger all[a], all[b]]
        0 <= a < b < all.len() ==> spec_did_first(deeds, deed, all[a], all[b])
}

/// RC-9, RC-10, in the terms of the changes: whether `one` tells truly of its
/// deed.
pub open spec fn spec_tells(deeds: Seq<Deed>, most: int, one: ToldModel) -> bool {
    &&& one.times > 0 && one.times == deeds.filter(|change: Deed| change.deed == one.deed).len()
    &&& exists|all: Seq<u64>| #[trigger]
        spec_all_who(deeds, one.deed, all) && if one.others == 0 {
            all.len() <= most + 1 && one.named == all
        } else {
            one.others >= 2 && one.named.len() == most && all.len() == most + one.others
                && one.named == all.take(most)
        }
}

// ---------------------------------------------------------------------------
// RC-11 to RC-13: the difference of two contents
// ---------------------------------------------------------------------------
/// RC-11. Whether `a` belongs before `b`: by the path, at one path the single
/// value before the entries of a list, and these by their values.
pub closed spec fn spec_less(a: Leaf, b: Leaf) -> bool {
    if a.path != b.path {
        a.path < b.path
    } else if a.item && b.item {
        a.value < b.value
    } else {
        !a.item && b.item
    }
}

/// RC-11. Whether a content is in order: each leaf belongs before the next, or
/// both are entries of one list with one value.
pub closed spec fn spec_in_order(leaves: Seq<Leaf>) -> bool {
    forall|i: int, j: int|
        #![trigger leaves[i], leaves[j]]
        0 <= i && j == i + 1 && j < leaves.len() ==> spec_less(leaves[i], leaves[j]) || (
        leaves[i].item && leaves[i] == leaves[j])
}

/// RC-12, RC-13. The lines of the difference from the places `i` and `j` on, by
/// a walk over both contents at once.
pub closed spec fn spec_merged(before: Seq<Leaf>, after: Seq<Leaf>, i: int, j: int) -> Seq<Differs>
    decreases before.len() - i + after.len() - j,
{
    if i < 0 || j < 0 || i > before.len() || j > after.len() || (i == before.len() && j
        == after.len()) {
        Seq::empty()
    } else if j == after.len() || (i < before.len() && spec_less(before[i], after[j])) {
        seq![Differs { before: Some(i as usize), after: None }] + spec_merged(
            before,
            after,
            i + 1,
            j,
        )
    } else if i == before.len() || spec_less(after[j], before[i]) {
        seq![Differs { before: None, after: Some(j as usize) }] + spec_merged(
            before,
            after,
            i,
            j + 1,
        )
    } else if before[i].value == after[j].value {
        spec_merged(before, after, i + 1, j + 1)
    } else {
        seq![Differs { before: Some(i as usize), after: Some(j as usize) }] + spec_merged(
            before,
            after,
            i + 1,
            j + 1,
        )
    }
}

/// RC-11 to RC-13. The difference of two contents, by the walk, and none where
/// one of them is not in order.
pub closed spec fn spec_difference(before: Seq<Leaf>, after: Seq<Leaf>) -> Option<Seq<Differs>> {
    if spec_in_order(before) && spec_in_order(after) {
        Some(spec_merged(before, after, 0, 0))
    } else {
        None
    }
}

/// The answer of [`difference`] in a specification.
pub open spec fn spec_lines(lines: Option<Vec<Differs>>) -> Option<Seq<Differs>> {
    match lines {
        Some(lines) => Some(lines@),
        None => None,
    }
}

/// RC-11, case by case: whether `b` may stand anywhere behind `a`. A single
/// value never stands behind another leaf of its path.
pub open spec fn spec_may_follow(a: Leaf, b: Leaf) -> bool {
    &&& a.path <= b.path
    &&& a.path == b.path ==> b.item
    &&& a.path == b.path && a.item ==> a.value <= b.value
}

/// RC-11, over any two leaves and not only neighbours: whether a content is
/// sorted.
pub open spec fn spec_sorted(leaves: Seq<Leaf>) -> bool {
    forall|i: int, j: int|
        #![trigger leaves[i], leaves[j]]
        0 <= i < j < leaves.len() ==> spec_may_follow(leaves[i], leaves[j])
}

/// RC-12. How often a content holds a leaf.
pub open spec fn spec_copies(leaves: Seq<Leaf>, leaf: Leaf) -> nat {
    leaves.filter(|other: Leaf| other == leaf).len()
}

/// RC-12. How many lines take a leaf away.
pub open spec fn spec_taken(before: Seq<Leaf>, lines: Seq<Differs>, leaf: Leaf) -> nat {
    lines.filter(|line: Differs| line.before matches Some(b) && before[b as int] == leaf).len()
}

/// RC-12. How many lines add a leaf.
pub open spec fn spec_added(after: Seq<Leaf>, lines: Seq<Differs>, leaf: Leaf) -> nat {
    lines.filter(|line: Differs| line.after matches Some(a) && after[a as int] == leaf).len()
}

/// RC-12, case by case: whether a line is one that can be shown. It names a
/// place of either content or one of each. With both, two single values of one
/// path differ. With one, no single value of the other content stands at the
/// path of a single one.
pub open spec fn spec_is_line(before: Seq<Leaf>, after: Seq<Leaf>, line: Differs) -> bool {
    &&& line.before is Some || line.after is Some
    &&& line.before matches Some(b) ==> b < before.len()
    &&& line.after matches Some(a) ==> a < after.len()
    &&& line.before matches Some(b) ==> (line.after matches Some(a) ==> {
        &&& before[b as int].path == after[a as int].path
        &&& !before[b as int].item && !after[a as int].item
        &&& before[b as int].value != after[a as int].value
    })
    &&& line.before matches Some(b) ==> line.after is None && !before[b as int].item ==> forall|
        a: int,
    |
        0 <= a < after.len() && (#[trigger] after[a]).path == before[b as int].path
            ==> after[a].item
    &&& line.after matches Some(a) ==> line.before is None && !after[a as int].item ==> forall|
        b: int,
    |
        0 <= b < before.len() && (#[trigger] before[b]).path == after[a as int].path
            ==> before[b].item
}

/// RC-13. The leaf a line stands for in the order of the lines: the new value,
/// or the old one where there is no new.
pub open spec fn spec_leaf_of(before: Seq<Leaf>, after: Seq<Leaf>, line: Differs) -> Leaf {
    match line.after {
        Some(a) => after[a as int],
        None => before[line.before->0 as int],
    }
}

/// RC-13. Whether the line `later` may stand behind the line `line`: its leaf
/// may follow, and in each content its place is a later one.
pub open spec fn spec_line_follows(
    before: Seq<Leaf>,
    after: Seq<Leaf>,
    line: Differs,
    later: Differs,
) -> bool {
    &&& spec_may_follow(spec_leaf_of(before, after, line), spec_leaf_of(before, after, later))
    &&& line.before matches Some(b) ==> (later.before matches Some(c) ==> b < c)
    &&& line.after matches Some(b) ==> (later.after matches Some(c) ==> b < c)
}

/// RC-12, RC-13, in the terms of the contents: whether `lines` lead from
/// `before` to `after`, and say nothing else.
pub open spec fn spec_leads(before: Seq<Leaf>, after: Seq<Leaf>, lines: Seq<Differs>) -> bool {
    &&& forall|k: int|
        0 <= k < lines.len() ==> spec_is_line(
            before,
            after,
            #[trigger] lines[k],
        )
    // What was there, less what is taken away, with what is added, is what is
    // there now, copy by copy.
    &&& forall|leaf: Leaf|
        #![trigger spec_copies(before, leaf)]
        #![trigger spec_copies(after, leaf)]
        #![trigger spec_taken(before, lines, leaf)]
        #![trigger spec_added(after, lines, leaf)]
        spec_copies(before, leaf) + spec_added(after, lines, leaf) == spec_copies(after, leaf)
            + spec_taken(
            before,
            lines,
            leaf,
        )
    // Nothing is taken away and added again.
    &&& forall|leaf: Leaf|
        #![trigger spec_taken(before, lines, leaf)]
        #![trigger spec_added(after, lines, leaf)]
        spec_taken(before, lines, leaf) == 0 || spec_added(after, lines, leaf) == 0
    &&& forall|k: int, l: int|
        #![trigger lines[k], lines[l]]
        0 <= k < l < lines.len() ==> spec_line_follows(before, after, lines[k], lines[l])
}

// ---------------------------------------------------------------------------
// The functions
// ---------------------------------------------------------------------------
/// Decides how a change of the room is drawn (D1030), from whether it is an
/// `m.room.member` event and from what reading the two settings gave for the
/// room and for the account.
///
/// - RC-1: each setting for itself takes the room's read where there is one,
///   the account's otherwise, and else its default: member events are drawn,
///   and the map is empty.
/// - RC-2: a member event is hidden while member events are, whatever the map
///   says. Any other change, and a member event that is drawn, has the look of
///   the map's entry, and `collapsed` without one.
/// - RC-14: the function has no precondition and never panics.
pub fn look(member: bool, room: LookRead, account: LookRead) -> (look: Look)
    ensures
        look == spec_look(member, room, account),
        // RC-1, RC-2. Case by case. Member events switched off, for the room,
        // and for the account where nothing was read for the room.
        member && room.membership == Some(false) ==> look is Hidden,
        member && room.membership is None && account.membership == Some(false) ==> look is Hidden,
        // Any other change, or a member event that is not switched off: the
        // room's map decides if it was read, also without an entry.
        !member || room.membership == Some(true) || (room.membership is None && account.membership
            != Some(false)) ==> {
            &&& room.look matches Some(Some(entry)) ==> look == entry
            &&& room.look == Some(None::<Look>) ==> look is Collapsed
            &&& room.look is None ==> (account.look matches Some(Some(entry)) ==> look == entry)
            &&& room.look is None && (account.look is None || account.look == Some(None::<Look>))
                ==> look is Collapsed
        },
{
    let _ = (member, room, account);
    Look::Hidden
}

/// Decides how a deleted message is drawn (D1033), from what reading
/// `timeline.deleted_messages` gave for the room and for the account.
///
/// - RC-15: the room's read decides where there is one, the account's
///   otherwise, and else `own` holds. A message whose thread's line stands
///   under it, and one whose deletion failed, are always shown. One of the user's own that somebody else
///   deleted, or that nobody says who deleted, is shown by itself unless the
///   setting is `none`. Any other folds together with its neighbours with
///   `all`, and is hidden without.
/// - RC-14: the function has no precondition and never panics.
pub fn deleted_look(
    room: Option<DeletedShown>,
    account: Option<DeletedShown>,
    deletion: Deletion,
) -> (look: Look)
    ensures
        look == spec_deleted_look(room, account, deletion),
        // RC-15. Case by case, over the value in force (RC-1). The way to a
        // thread and a message that is still there are always shown.
        deletion.thread || deletion.by is Refused ==> look is Shown,
        // `none` hides every other.
        spec_in_force(room, account, DeletedShown::Own) is Nothing && !deletion.thread && !(
        deletion.by is Refused) ==> look is Hidden,
        // `all` hides none.
        spec_in_force(room, account, DeletedShown::Own) is All ==> !(look is Hidden),
        // Somebody else, or nobody knows who, deleted the user's own message.
        deletion.own && (deletion.by is Other || deletion.by is Unsaid) && !(spec_in_force(
            room,
            account,
            DeletedShown::Own,
        ) is Nothing) ==> look is Shown,
        // What the user deleted, or may have deleted a moment ago, and what
        // others wrote, is never told by itself, and with `own` not at all.
        !deletion.thread && !(deletion.by is Refused) && (deletion.by is Author
            || deletion.by is Awaited || !deletion.own) ==> !(look is Shown) && (spec_in_force(
            room,
            account,
            DeletedShown::Own,
        ) is Own ==> look is Hidden),
{
    Look::Collapsed
}

/// Decides what each row of a timeline's list draws, once the runs of collapsed
/// changes are folded and those that the user opened are not.
///
/// - RC-3: there is one answer for each row. Nothing is drawn for a row where
///   nothing stands and for a hidden change; anything that is drawn, a shown
///   change, and a collapsed one that is alone, stand apart.
/// - RC-4: a run is all the collapsed changes with nothing drawn between them.
///   In one of two or more the first draws the run's line, and knows the place
///   of the last and how many there are. Every later one knows the place of the
///   first, where a selection goes that stands on a row folded away.
/// - RC-5: a run is open exactly if `open` holds the key of any of its changes.
/// - RC-14: the function has no precondition and never panics.
pub fn places(rows: &[RunRow], open: &[u64]) -> (places: Vec<Place>)
    ensures
        places@ == spec_places(rows@, open@),
        // In the terms of the rows themselves.
        places@.len() == rows@.len(),
        forall|i: int| 0 <= i < rows@.len() ==> spec_draws(rows@, open@, i, #[trigger] places@[i]),
{
    let _ = (rows, open);
    Vec::new()
}

/// Opens or closes the run of changes that the first row with `key` is in.
///
/// - RC-6: there is an answer exactly where that row is a change in a run of
///   two or more. `head` is the key of the run's first change.
/// - RC-7: a closed run opens: `key` is added behind the keys that are open. An
///   open one closes: the keys of all its changes are taken out. No key of
///   another run is touched, and the others keep their order.
/// - RC-14: the function has no precondition and never panics.
pub fn toggled(rows: &[RunRow], open: &[u64], key: u64) -> (toggled: Option<Toggled>)
    ensures
        spec_turn(toggled) == spec_toggled(rows@, open@, key),
        // In the terms of the rows themselves.
        toggled is Some <==> exists|i: int, j: int|
            i != j && #[trigger] spec_is_row_of(rows@, key, i) && #[trigger] spec_together(
                rows@,
                i,
                j,
            ),
        toggled matches Some(now) ==> forall|i: int| #[trigger]
            spec_is_row_of(rows@, key, i) ==> spec_turns(rows@, open@, i, now@),
{
    let _ = (rows, open, key);
    None
}

/// Says what a change of the room is to the timeline's selection and reader,
/// from what [`places`] says of its row. Only for a row where a change stands.
///
/// RC-8: a change that is absent or folded away is a row that nothing draws, and
/// any other is a change, which the selection may rest on (KS-35). So it rests
/// once on a closed run. RC-14: no precondition and no panic.
pub fn change_kind(place: Place) -> (kind: RowKind)
    ensures
        kind == spec_change_kind(place),
        place is Absent || place is Within ==> kind is Undrawn,
        place is Apart || place is Closed || place is Opened || place is Below ==> kind is Change,
        spec_selectable(kind) <==> !(place is Absent) && !(place is Within),
{
    let _ = place;
    RowKind::Undrawn
}

/// Says who did what in a run of changes, for its one line: "Ann, Ben and 3
/// others joined · Cem left" (D1030). `deeds` are the run's changes in their
/// order, and at most `most` persons are named beside "others".
///
/// - RC-9: each deed is told once, in the order in which they were first done,
///   with the number of changes that did it.
/// - RC-10: who did it is counted once, in the order in which each first did.
///   Where they are no more than one over `most`, all are named, since "and 1
///   other" is no shorter than a name. Else the first `most` are, and `others`
///   is the number of the rest. A change without a person counts for `times`
///   alone.
/// - RC-14: the function has no precondition and never panics.
pub fn told(deeds: &[Deed], most: usize) -> (told: Vec<Told>)
    ensures
        spec_line(told@) == spec_told(deeds@, most as nat),
        // In the terms of the changes themselves: every deed is told, each
        // before those that were done later, and truly.
        forall|i: int| 0 <= i < deeds@.len() ==> spec_is_told(told@, (#[trigger] deeds@[i]).deed),
        forall|k: int, l: int|
            #![trigger told@[k], told@[l]]
            0 <= k < l < told@.len() ==> spec_done_before(deeds@, told@[k].deed, told@[l].deed),
        forall|k: int|
            0 <= k < told@.len() ==> spec_tells(deeds@, most as int, (#[trigger] told@[k])@),
{
    let _ = (deeds, most);
    Vec::new()
}

/// Lists what differs between a content and the one before it (D1031), by one
/// walk over both.
///
/// - RC-11: both are to be in order: by path; at one path the single value, of
///   which there is at most one, before the entries of the list; and these by
///   their values, equal ones allowed. There is no answer exactly where one of
///   the two is not.
/// - RC-12: single values of one path are one line if they differ. The entries
///   of a list are compared without their places: of a value that was there
///   `n` times and is there `m` times, the last `m - n` are added or the last
///   `n - m` taken away. What stayed is not listed.
/// - RC-13: the lines stand in the order of the leaves.
/// - RC-14: the function has no precondition and never panics.
pub fn difference(before: &[Leaf], after: &[Leaf]) -> (lines: Option<Vec<Differs>>)
    ensures
        spec_lines(lines) == spec_difference(before@, after@),
        // RC-11, over any two leaves.
        lines is Some <==> spec_sorted(before@) && spec_sorted(after@),
        // RC-12, RC-13, in the terms of the contents themselves.
        lines matches Some(lines) ==> spec_leads(before@, after@, lines@),
{
    let _ = (before, after);
    None
}

// ---------------------------------------------------------------------------
// The rules again, in values and as relations
// ---------------------------------------------------------------------------
/// RC-1, RC-2. In values: the room's word against the account's for each of the
/// two settings, and a room's map without an entry, which the account's does not
/// fill.
proof fn lemma_rc1_rc2_looks_in_values()
    ensures
        ({
            let unread = LookRead { membership: None, look: None };
            let off = LookRead { membership: Some(false), look: None };
            let on = LookRead { membership: Some(true), look: None };
            let shown = LookRead { membership: None, look: Some(Some(Look::Shown)) };
            let hidden = LookRead { membership: None, look: Some(Some(Look::Hidden)) };
            let empty = LookRead { membership: None, look: Some(None) };
            &&& spec_look(true, unread, unread) is Collapsed
            &&& spec_look(false, unread, unread) is Collapsed
            &&& spec_look(true, off, on) is Hidden
            &&& spec_look(true, on, off) is Collapsed
            &&& spec_look(true, unread, off) is Hidden
            &&& spec_look(false, off, off) is Collapsed
            &&& spec_look(false, shown, hidden) is Shown
            &&& spec_look(false, unread, hidden) is Hidden
            &&& spec_look(
                false,
                empty,
                shown,
            ) is Collapsed
            // Each setting for itself: member events off for the account, and
            // the room's map says that they are shown.
            &&& spec_look(true, shown, off) is Hidden
            &&& spec_look(false, shown, off) is Shown
        }),
{
}

/// RC-15. In values: somebody else's deletion of the user's own message, the
/// user's own of it, and one of somebody else's message, with each value of
/// the setting; the room's word against the account's; a deletion that
/// failed; and a thread's root.
proof fn lemma_rc15_deleted_looks_in_values()
    ensures
        ({
            let moderated = Deletion { own: true, by: DeletedBy::Other, thread: false };
            let unsaid = Deletion { own: true, by: DeletedBy::Unsaid, thread: false };
            let awaited = Deletion { own: true, by: DeletedBy::Awaited, thread: false };
            let withdrawn = Deletion { own: true, by: DeletedBy::Author, thread: false };
            let another = Deletion { own: false, by: DeletedBy::Other, thread: false };
            let refused = Deletion { own: true, by: DeletedBy::Refused, thread: false };
            let root = Deletion { own: false, by: DeletedBy::Author, thread: true };
            let all = Some(DeletedShown::All);
            let own = Some(DeletedShown::Own);
            let nothing = Some(DeletedShown::Nothing);
            &&& spec_deleted_look(None, None, moderated) is Shown
            &&& spec_deleted_look(None, None, unsaid) is Shown
            &&& spec_deleted_look(None, None, awaited) is Hidden
            &&& spec_deleted_look(None, None, withdrawn) is Hidden
            &&& spec_deleted_look(None, None, another) is Hidden
            &&& spec_deleted_look(all, None, moderated) is Shown
            &&& spec_deleted_look(all, None, unsaid) is Shown
            &&& spec_deleted_look(own, None, unsaid) is Shown
            &&& spec_deleted_look(all, None, awaited) is Collapsed
            &&& spec_deleted_look(None, all, withdrawn) is Collapsed
            &&& spec_deleted_look(None, all, another) is Collapsed
            &&& spec_deleted_look(own, all, another) is Hidden
            &&& spec_deleted_look(None, own, another) is Hidden
            &&& spec_deleted_look(None, nothing, another) is Hidden
            &&& spec_deleted_look(all, nothing, another) is Collapsed
            &&& spec_deleted_look(nothing, all, moderated) is Hidden
            &&& spec_deleted_look(None, nothing, moderated) is Hidden
            &&& spec_deleted_look(nothing, None, refused) is Shown
            &&& spec_deleted_look(nothing, nothing, root) is Shown
        }),
{
}

/// A row with a key and what stands there, for the examples.
spec fn spec_row(key: u64, stands: Stands) -> RunRow {
    RunRow { key, stands }
}

/// The list of the examples: a message; a run of three collapsed changes with
/// two rows that nothing draws between them; a day divider; a change alone; one
/// that is shown; and a run of two.
spec fn spec_example() -> Seq<RunRow> {
    seq![
        spec_row(1, Stands::Drawn),
        spec_row(2, Stands::Change(Look::Collapsed)),
        spec_row(3, Stands::Nothing),
        spec_row(4, Stands::Change(Look::Hidden)),
        spec_row(5, Stands::Change(Look::Collapsed)),
        spec_row(6, Stands::Change(Look::Collapsed)),
        spec_row(7, Stands::Drawn),
        spec_row(8, Stands::Change(Look::Collapsed)),
        spec_row(9, Stands::Change(Look::Shown)),
        spec_row(10, Stands::Change(Look::Collapsed)),
        spec_row(11, Stands::Change(Look::Collapsed)),
    ]
}

/// RC-3 to RC-5. In values: the example with every run closed, and with the
/// first held open by the key of its last change.
proof fn lemma_rc3_to_rc5_places_in_values()
    ensures
        spec_places(spec_example(), seq![]) == seq![
            Place::Apart,
            Place::Closed { last: 5, changes: 3 },
            Place::Absent,
            Place::Absent,
            Place::Within { head: 1 },
            Place::Within { head: 1 },
            Place::Apart,
            Place::Apart,
            Place::Apart,
            Place::Closed { last: 10, changes: 2 },
            Place::Within { head: 9 },
        ],
        spec_places(spec_example(), seq![99, 6]) == seq![
            Place::Apart,
            Place::Opened { last: 5, changes: 3 },
            Place::Absent,
            Place::Absent,
            Place::Below { head: 1 },
            Place::Below { head: 1 },
            Place::Apart,
            Place::Apart,
            Place::Apart,
            Place::Closed { last: 10, changes: 2 },
            Place::Within { head: 9 },
        ],
{
}

/// RC-6, RC-7. In values, over the same list: opened from its middle, closed
/// from its end while two of its keys are open, and the keys that open nothing:
/// a message's, a hidden change's, that of a change alone, and one that no row
/// has.
proof fn lemma_rc6_rc7_presses_in_values()
    ensures
        ({
            let rows = spec_example();
            &&& spec_toggled(rows, seq![11, 99], 5) == Some(
                ToggledModel { open: seq![11, 99, 5], head: 2, opened: true },
            )
            &&& spec_toggled(rows, seq![11, 6, 99, 2], 6) == Some(
                ToggledModel { open: seq![11, 99], head: 2, opened: false },
            )
            &&& spec_toggled(rows, seq![1, 4, 8], 1) is None
            &&& spec_toggled(rows, seq![1, 4, 8], 4) is None
            &&& spec_toggled(rows, seq![1, 4, 8], 8) is None
            &&& spec_toggled(rows, seq![1, 4, 8], 77) is None
        }),
{
}

/// RC-7. A press turns its own run and no other. Where no two rows have one
/// key, every row of the run draws what it drew with open for closed, and every
/// other row draws the same.
proof fn lemma_rc7_a_press_turns_its_run_alone(rows: Seq<RunRow>, open: Seq<u64>, at: int, i: int)
    requires
        rows.len() <= usize::MAX,
        0 <= at < rows.len(),
        0 <= i < rows.len(),
        forall|a: int, b: int|
            #![trigger rows[a], rows[b]]
            0 <= a < b < rows.len() ==> rows[a].key != rows[b].key,
        spec_toggled(rows, open, rows[at].key) is Some,
    ensures
        ({
            let now = spec_places(rows, spec_toggled(rows, open, rows[at].key)->0.open);
            now[i] == if spec_together(rows, at, i) {
                spec_turned(spec_places(rows, open)[i])
            } else {
                spec_places(rows, open)[i]
            }
        }),
{
}

/// RC-7. A run that is opened and closed again leaves the keys as they were,
/// whatever the rows are.
proof fn lemma_rc7_open_and_close_again(rows: Seq<RunRow>, open: Seq<u64>, key: u64)
    requires
        spec_toggled(rows, open, key) matches Some(now) && now.opened,
    ensures
        ({
            let now = spec_toggled(rows, open, key)->0;
            spec_toggled(rows, now.open, key) == Some(
                ToggledModel { open, head: now.head, opened: false },
            )
        }),
{
}

/// RC-8. In a closed run the selection may rest on the first change alone, and
/// in an open one on each. A row that is folded away names that first change, so
/// a selection that is moved there rests on the run's line.
proof fn lemma_rc8_a_closed_run_is_one_row(rows: Seq<RunRow>, open: Seq<u64>, i: int)
    requires
        rows.len() <= usize::MAX,
        0 <= i < rows.len(),
        rows[i].stands == Stands::Change(Look::Collapsed),
    ensures
        spec_selectable(spec_change_kind(spec_places(rows, open)[i])) <==> spec_held_open(
            rows,
            open,
            i,
        ) || !exists|j: int| j < i && #[trigger] spec_together(rows, i, j),
        spec_places(rows, open)[i] matches Place::Within { head } ==> head < rows.len()
            && spec_places(rows, open)[head as int] is Closed && spec_selectable(
            spec_change_kind(spec_places(rows, open)[head as int]),
        ),
        spec_places(rows, open)[i] matches Place::Below { head } ==> head < rows.len()
            && spec_places(rows, open)[head as int] is Opened,
{
}

/// RC-9, RC-10. In values: the line of D1030; three persons who are all named
/// where two would be; somebody who came, went and came back; and a change of
/// nobody the shell knows.
proof fn lemma_rc9_rc10_lines_in_values()
    ensures
        ({
            let joined = 100u64;
            let left = 200u64;
            let did = |deed: u64, who: u64| Deed { deed, who: Some(who) };
            // "Ann, Ben and 3 others joined · Cem left"
            &&& spec_told(
                seq![
                    did(joined, 1),
                    did(joined, 2),
                    did(left, 3),
                    did(joined, 4),
                    did(joined, 5),
                    did(joined, 6),
                ],
                2,
            ) == seq![
                ToldModel { deed: joined, named: seq![1, 2], others: 3, times: 5 },
                ToldModel { deed: left, named: seq![3], others: 0, times: 1 },
            ]
            &&& spec_told(seq![did(joined, 1), did(joined, 2), did(joined, 3)], 2) == seq![
                ToldModel { deed: joined, named: seq![1, 2, 3], others: 0, times: 3 },
            ]
            &&& spec_told(
                seq![
                    did(joined, 1),
                    did(left, 1),
                    did(joined, 1),
                    Deed { deed: joined, who: None },
                ],
                2,
            ) == seq![
                ToldModel { deed: joined, named: seq![1], others: 0, times: 3 },
                ToldModel { deed: left, named: seq![1], others: 0, times: 1 },
            ]
            &&& spec_told(seq![did(joined, 1), did(joined, 2)], 0) == seq![
                ToldModel { deed: joined, named: seq![], others: 2, times: 2 },
            ]
        }),
{
}

/// A single value at a path, for the examples.
spec fn spec_single(path: u64, value: u64) -> Leaf {
    Leaf { path, item: false, value }
}

/// An entry of the list at a path, for the examples.
spec fn spec_entry(path: u64, value: u64) -> Leaf {
    Leaf { path, item: true, value }
}

/// RC-12, RC-13. In values: a name that changed, an entry added to a list of
/// servers, which is one line and no shifted list (D1031), a value taken away
/// and one added, an entry that was there twice, and a value that became a list.
proof fn lemma_rc12_rc13_a_difference_in_values()
    ensures
        spec_difference(
            seq![
                spec_single(1, 10),
                spec_entry(2, 20),
                spec_entry(2, 22),
                spec_single(3, 30),
                spec_entry(5, 50),
                spec_entry(5, 50),
                spec_single(6, 60),
                spec_single(7, 70),
            ],
            seq![
                spec_single(1, 11),
                spec_entry(2, 20),
                spec_entry(2, 21),
                spec_entry(2, 22),
                spec_single(4, 40),
                spec_entry(5, 50),
                spec_entry(6, 60),
                spec_single(7, 70),
            ],
        ) == Some(
            seq![
                Differs { before: Some(0), after: Some(0) },
                Differs { before: None, after: Some(2) },
                Differs { before: Some(3), after: None },
                Differs { before: None, after: Some(4) },
                Differs { before: Some(5), after: None },
                Differs { before: Some(6), after: None },
                Differs { before: None, after: Some(6) },
            ],
        ),
{
}

/// RC-11. In values: what is no order. Two single values at one path, equal
/// ones too, a single value behind an entry, entries and paths that fall; and
/// equal entries, which are one.
proof fn lemma_rc11_orders_in_values()
    ensures
        ({
            let refused = |leaves: Seq<Leaf>|
                spec_difference(leaves, seq![]) is None && spec_difference(seq![], leaves) is None;
            &&& refused(seq![spec_single(1, 10), spec_single(1, 11)])
            &&& refused(seq![spec_single(1, 10), spec_single(1, 10)])
            &&& refused(seq![spec_entry(1, 10), spec_single(1, 11)])
            &&& refused(seq![spec_entry(1, 11), spec_entry(1, 10)])
            &&& refused(seq![spec_single(2, 10), spec_single(1, 11)])
            &&& spec_difference(
                seq![spec_single(1, 99), spec_entry(1, 10), spec_entry(1, 10), spec_entry(2, 5)],
                seq![],
            ) is Some
        }),
{
}

/// RC-12. There is no line exactly between a content and itself.
proof fn lemma_rc12_nothing_differs_in_equal_contents(before: Seq<Leaf>, after: Seq<Leaf>)
    requires
        spec_sorted(before),
        spec_sorted(after),
    ensures
        spec_difference(before, after) matches Some(lines) && (lines.len() == 0 <==> before
            == after),
{
}

/// RC-12, RC-13. Read the other way round, a difference has the same lines in
/// the same order, with old for new.
proof fn lemma_rc12_the_other_way_round(before: Seq<Leaf>, after: Seq<Leaf>)
    ensures
        match (spec_difference(before, after), spec_difference(after, before)) {
            (Some(lines), Some(back)) => {
                &&& lines.len() == back.len()
                &&& forall|k: int|
                    0 <= k < lines.len() ==> #[trigger] back[k] == (Differs {
                        before: lines[k].after,
                        after: lines[k].before,
                    })
            },
            (None, None) => true,
            _ => false,
        },
{
}

} // verus!
