// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Which rows of a batch of timeline changes the announcer hears as new
//! messages.
//!
//! Component 34 of [verification.md](../../../../docs/verification.md),
//! property AN-9. The shell gives the rows it held of the room's timeline
//! before a batch, each as its key, its send state and the divider it is
//! when it is a virtual row; the batch's diffs with their places and
//! counts; each row the batch carries, with the place of its diff and its
//! key; and the batch's key moves. [`new_messages`] decides which held rows
//! are anchors (a remote event, or the timeline's start), applies the diffs
//! in turn to the keys held and answers the rows to step the announcer with
//! (D15): messages someone else sent, of a key not seen before, that land
//! after an anchor the shell held and before none (at the list's end, or
//! ahead of local echoes and virtual rows alone), by a batch that does not
//! replace the list. History, which a first load, a back-pagination, a
//! refill and a sync that repeats held events bring, is never among them,
//! while the view's events have no hole (verification.md §34, Not proved).
use crate::timeline_list::ListDiff;
#[cfg(verus_only)]
use crate::timeline_list::{spec_applied, spec_carried, spec_fits};
use vstd::prelude::*;

verus! {

/// AN-9. Whether a batch replaces the list: it holds a clear or a reset
/// (EF-10), after which what it adds is history.
pub closed spec fn spec_replaced(batch: Seq<ListDiff>) -> bool {
    exists|i: int| 0 <= i < batch.len() && ((#[trigger] batch[i]) is Clear || batch[i] is Reset)
}

/// AN-9. Whether the shell held a row of key `key` before the batch.
pub closed spec fn spec_held(held: Seq<HeldRow>, key: u64) -> bool {
    exists|h: int| 0 <= h < held.len() && (#[trigger] held[h]).key == key
}

/// AN-9. Whether a row the shell held is an anchor, a row after which a new
/// event arrives: a remote event (an event row received from the server:
/// `SendState::Remote` and no virtual row, since a virtual row carries
/// `SendState::Remote` too), or the timeline's start
/// (`RowContent::Virtual(Divider::Start)`), which matrix-sdk-ui inserts
/// only once back-pagination has reached the room's first event. A local
/// echo, a date divider and the read marker are none.
pub closed spec fn spec_is_anchor(row: HeldRow) -> bool {
    ||| row.divider == Some(RowDivider::Start)
    ||| (row.origin is Remote && row.divider is None)
}

/// AN-9. Whether the shell held an anchor of key `key` before the batch.
pub closed spec fn spec_held_anchor(held: Seq<HeldRow>, key: u64) -> bool {
    exists|h: int| 0 <= h < held.len() && (#[trigger] held[h]).key == key && spec_is_anchor(held[h])
}

/// AN-9. Whether `key` stands for an anchor the shell held before the
/// batch. Read by key, so a held anchor that the batch removes and adds
/// again, or sets anew under its key, is still one; so is the row of a key
/// that one of the batch's key moves carries from the key of a held anchor,
/// which stands for the same event under a new key. A row the batch brings
/// under any other key never is.
pub closed spec fn spec_anchor(held: Seq<HeldRow>, moved: Seq<KeyMove>, key: u64) -> bool {
    ||| spec_held_anchor(held, key)
    ||| exists|m: int|
        0 <= m < moved.len() && (#[trigger] moved[m]).to == key && spec_held_anchor(
            held,
            moved[m].from,
        )
}

/// AN-9. Whether the row at `i` of the rows a batch carries was seen
/// before it: the shell held a row of its key; or one of the batch's key
/// moves says its key now stands for an event an earlier row stood for; or
/// a row before it in the batch has its key. A message seen before is not
/// new, wherever it lands: the event cache's deduplication removes a known
/// event and adds it again, and a batch may add a row, remove it and add it
/// again.
pub closed spec fn spec_known(
    held: Seq<HeldRow>,
    moved: Seq<KeyMove>,
    rows: Seq<CarriedRow>,
    i: int,
) -> bool {
    ||| spec_held(held, rows[i].key)
    ||| (exists|m: int| 0 <= m < moved.len() && (#[trigger] moved[m]).to == rows[i].key)
    ||| (exists|j: int| 0 <= j < i && (#[trigger] rows[j]).key == rows[i].key)
}

/// AN-9. The keys of the rows that the diff at place `d` carries among the
/// first `n` rows the batch carries, in their order.
pub closed spec fn spec_carried_keys(rows: Seq<CarriedRow>, d: int, n: int) -> Seq<u64>
    decreases n,
{
    if n <= 0 || n > rows.len() {
        Seq::empty()
    } else if rows[n - 1].diff == d {
        spec_carried_keys(rows, d, n - 1).push(rows[n - 1].key)
    } else {
        spec_carried_keys(rows, d, n - 1)
    }
}

/// AN-9. A list of keys after a diff that carries the rows of keys
/// `carried`, as eyeball-im 0.9.1's `VectorDiff::apply` leaves it; `None`
/// when the diff names a place the list does not hold (an insert past its
/// end, a set or a removal at no row), which cannot be applied.
pub closed spec fn spec_apply(list: Seq<u64>, diff: ListDiff, carried: Seq<u64>) -> Option<
    Seq<u64>,
> {
    match diff {
        ListDiff::Append { .. } | ListDiff::PushBack => Some(list + carried),
        ListDiff::PushFront => Some(carried + list),
        ListDiff::Insert { index } => if index <= list.len() {
            Some(
                list.subrange(0, index as int) + carried + list.subrange(
                    index as int,
                    list.len() as int,
                ),
            )
        } else {
            None
        },
        ListDiff::Set { index } => if index < list.len() {
            Some(
                list.subrange(0, index as int) + carried + list.subrange(
                    index + 1,
                    list.len() as int,
                ),
            )
        } else {
            None
        },
        ListDiff::Remove { index } => if index < list.len() {
            Some(list.subrange(0, index as int) + list.subrange(index + 1, list.len() as int))
        } else {
            None
        },
        ListDiff::PopFront => if list.len() == 0 {
            Some(list)
        } else {
            Some(list.subrange(1, list.len() as int))
        },
        ListDiff::PopBack => if list.len() == 0 {
            Some(list)
        } else {
            Some(list.subrange(0, list.len() - 1))
        },
        ListDiff::Truncate { length } => if length >= list.len() {
            Some(list)
        } else {
            Some(list.subrange(0, length as int))
        },
        ListDiff::Clear => Some(Seq::empty()),
        ListDiff::Reset { .. } => Some(carried),
    }
}

/// AN-9. The list of keys once the batch's first `n` diffs are applied in
/// turn to the keys held, each with the rows it carries; `None` once one of
/// them cannot be applied, after which nothing of the batch is applied.
pub closed spec fn spec_list_after(
    held: Seq<HeldRow>,
    batch: Seq<ListDiff>,
    rows: Seq<CarriedRow>,
    n: int,
) -> Option<Seq<u64>>
    decreases n,
{
    if n <= 0 {
        Some(held.map_values(|row: HeldRow| row.key))
    } else if n > batch.len() {
        None
    } else {
        match spec_list_after(held, batch, rows, n - 1) {
            Some(list) => spec_apply(
                list,
                batch[n - 1],
                spec_carried_keys(rows, n - 1, rows.len() as int),
            ),
            None => None,
        }
    }
}

/// AN-9. Whether a diff adds rows: a push at the back or the front, an
/// append, an insert.
pub closed spec fn spec_adds(diff: ListDiff) -> bool {
    diff is PushBack || diff is PushFront || diff is Append || diff is Insert
}

/// AN-9. The place of the row at `i` in the list once its diff, which adds
/// rows to the list `before`, is applied: where the diff puts its first row
/// (the end of `before` for a push at the back and an append, 0 for a push
/// at the front, its index for an insert), after the rows the diff carries
/// before it.
pub closed spec fn spec_place(
    before: Seq<u64>,
    diff: ListDiff,
    rows: Seq<CarriedRow>,
    i: int,
) -> int {
    let k = spec_carried_keys(rows, rows[i].diff as int, i).len() as int;
    match diff {
        ListDiff::PushFront => k,
        ListDiff::Insert { index } => index + k,
        _ => before.len() + k,
    }
}

/// AN-9. Whether the row at `i` lands after an anchor the shell held and
/// before none: once its diff is applied, after the batch's earlier diffs,
/// an anchor held before the batch stands before it and none after it, so
/// that only local echoes, virtual rows other than the start and rows the
/// batch brings follow. That is where matrix-sdk-ui 0.20.0 puts an event
/// that arrives at the timeline's end (`TimelineItemPosition::End` in
/// `timeline/event_handler.rs`: after the latest remote event, by a push at
/// the back at the list's end and by an insert ahead of local echoes). A
/// row with a held anchor after it is history: back-pagination, a gap
/// filled, or older rows that lazy pagination reveals at the front. A row
/// with no held anchor before it is not taken as new, whatever it came
/// from: a list that held no remote event and not the timeline's start may
/// still be loading, history lands there too, and a sync brings history
/// there as well (the event cache's deduplication removes the held events
/// a sync response repeats and pushes the whole response at the back, and
/// a room subscription's first response repeats the room's recent events).
/// The readings of verification.md §34.
pub closed spec fn spec_lands_last(
    held: Seq<HeldRow>,
    batch: Seq<ListDiff>,
    rows: Seq<CarriedRow>,
    moved: Seq<KeyMove>,
    i: int,
) -> bool {
    let d = rows[i].diff as int;
    match (spec_list_after(held, batch, rows, d), spec_list_after(held, batch, rows, d + 1)) {
        (Some(before), Some(after)) => {
            let p = spec_place(before, batch[d], rows, i);
            &&& (exists|q: int|
                0 <= q < p && q < after.len() && spec_anchor(held, moved, #[trigger] after[q]))
            &&& !(exists|q: int|
                p < q < after.len() && spec_anchor(held, moved, #[trigger] after[q]))
        },
        _ => false,
    }
}

/// AN-9. Whether a row is a message someone else sent, as the server gave
/// it.
pub closed spec fn spec_others_message(row: CarriedRow) -> bool {
    row.shows is Message && !row.own && row.origin is Remote && row.sender is Some
}

/// AN-9. Whether the row at `i` of the rows a batch carries is heard as a
/// new message: the shell held the timeline, the batch does not replace
/// the list, the row's diff adds rows, the row was not seen before, it
/// lands after an anchor held and before none, and it is a message of
/// another user that the server gave.
pub closed spec fn spec_new_message(
    held: Seq<HeldRow>,
    batch: Seq<ListDiff>,
    rows: Seq<CarriedRow>,
    moved: Seq<KeyMove>,
    i: int,
) -> bool {
    &&& 0 <= i < rows.len()
    &&& held.len() > 0
    &&& !spec_replaced(batch)
    &&& rows[i].diff < batch.len()
    &&& spec_adds(batch[rows[i].diff as int])
    &&& !spec_known(held, moved, rows, i)
    &&& spec_lands_last(held, batch, rows, moved, i)
    &&& spec_others_message(rows[i])
}

/// What a timeline row shows, by the names of the variants of
/// `kyubi_matrix::account::rows::RowContent`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RowShows {
    /// `RowContent::Message`.
    Message,
    /// `RowContent::Undecryptable`.
    Undecryptable,
    /// `RowContent::Other`.
    Other,
    /// `RowContent::Virtual`.
    Virtual,
    /// `RowContent::Typed`.
    Typed,
    /// `RowContent::OtherMessageLike`.
    OtherMessageLike,
    /// `RowContent::OtherState`.
    OtherState,
    /// `RowContent::UnknownMsgType`.
    UnknownMsgType,
}

/// Where a timeline row comes from, by the names of the variants of
/// `kyubi_matrix::account::rows::SendState`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RowOrigin {
    /// `SendState::Remote`: received from the server.
    Remote,
    /// `SendState::Sending`: a local echo in the send queue.
    Sending,
    /// `SendState::Sent`: a local echo the server acknowledged.
    Sent,
    /// `SendState::Failed`: a local echo whose send failed.
    Failed,
}

/// What a virtual row is, by the names of the variants of
/// `kyubi_matrix::account::rows::Divider`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RowDivider {
    /// `Divider::Day`: the start of a day.
    Day,
    /// `Divider::ReadMarker`: where the account's own read marker stands.
    ReadMarker,
    /// `Divider::Start`: the start of the room.
    Start,
}

/// One row the shell held of a room's timeline before a batch, in the
/// list's order: what the row is, from which the core decides whether it
/// is an anchor (`spec_is_anchor`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct HeldRow {
    /// The row's key (`kyubi_matrix::account::rows::RowKey`).
    pub key: u64,
    /// The row's send state (`TimelineRow::send_state`). A virtual row
    /// carries `SendState::Remote`.
    pub origin: RowOrigin,
    /// The divider the row is, for a virtual row
    /// (`RowContent::Virtual(divider)`); `None` for every other row.
    pub divider: Option<RowDivider>,
}

/// One of a batch's key moves: the row of key `to` stands for an event that
/// the row of key `from` stood for before (`Keys::carry`, the `carried`
/// pairs of `AccountEvent::Timeline`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct KeyMove {
    /// The key of the earlier row.
    pub from: u64,
    /// The key of the row that stands for the event now.
    pub to: u64,
}

/// One row a batch of timeline changes carries.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct CarriedRow {
    /// The place, in the batch, of the diff that carries the row.
    pub diff: usize,
    /// The row's key.
    pub key: u64,
    /// What the row shows.
    pub shows: RowShows,
    /// Whether the account's own user sent it.
    pub own: bool,
    /// Where the row comes from.
    pub origin: RowOrigin,
    /// The sender, as an interned key, where the row has one.
    pub sender: Option<u64>,
}

/// Decides which rows of a batch of changes to a room's timeline the
/// announcer hears as new messages. `held` holds the rows the shell held of
/// that timeline before the batch, in order (none when it held no such
/// timeline); `batch` holds the batch's diffs in order; `rows` holds each
/// row the batch carries, in the batch's order (an append's in the list's
/// order); `moved` holds the batch's key moves. The answer holds the places
/// in `rows` of the rows heard, in order.
///
/// AN-9: history is never announced. The function applies the diffs in
/// turn to the keys held, stopping at a diff that cannot be applied. An
/// anchor is a held row that is a remote event (`SendState::Remote` and no
/// virtual row) or the timeline's start, read by key, and the row of a key
/// that a key move carries from a held anchor's. A row is heard exactly
/// when the shell held a row of the timeline, the batch holds no clear and
/// no reset, the row's diff adds rows (a push at the back or the front, an
/// append, an insert) and was applied, its key was not seen before (held,
/// named by a key move, or carried earlier in the batch), once its diff is
/// applied an anchor stands before it and none after it (only local
/// echoes, virtual rows and rows the batch brings follow, which is where
/// matrix-sdk-ui puts a new event, at the end or ahead of the account's
/// unsent or failed messages), and the row is a message of another user
/// that the server gave. So nothing is heard of a first load, of a refill,
/// of a row added before an anchor, which is where back-pagination and
/// lazy pagination put older messages, of a list that held no anchor, of
/// the events a sync repeats after removing the held ones (while the view's
/// events have no hole, verification.md §34, Not proved), or of a known
/// event moved to the end; and no key is heard twice. The function has no
/// precondition and never panics.
pub fn new_messages(
    held: &[HeldRow],
    batch: &[ListDiff],
    rows: &[CarriedRow],
    moved: &[KeyMove],
) -> (heard: Vec<usize>)
    ensures
        forall|i: usize|
            #![trigger heard@.contains(i)]
            heard@.contains(i) <==> spec_new_message(held@, batch@, rows@, moved@, i as int),
        forall|a: int, b: int|
            0 <= a < b < heard@.len() ==> #[trigger] heard@[a] < #[trigger] heard@[b],
        // AN-9 again, in literal terms. History is never announced: nothing
        // of a timeline not held, nor of a batch that replaces the list.
        held@.len() == 0 ==> heard@.len() == 0,
        (exists|i: int|
            0 <= i < batch@.len() && ((#[trigger] batch@[i]) is Clear || batch@[i] is Reset))
            ==> heard@.len() == 0,
        // Nothing of a timeline whose held rows hold no anchor, a remote
        // event or the timeline's start: one that shows only local echoes
        // and virtual rows is still loading, and history lands there too.
        (forall|h: int|
            0 <= h < held@.len() ==> !((#[trigger] held@[h]).divider == Some(RowDivider::Start) || (
            held@[h].origin is Remote && held@[h].divider is None))) ==> heard@.len() == 0,
        // Each row heard is a message of another user that the server gave,
        // carried by a diff that adds rows, of a key not seen before.
        forall|a: int|
            0 <= a < heard@.len() ==> {
                let at = #[trigger] heard@[a];
                let row = rows@[at as int];
                &&& at < rows@.len()
                &&& row.diff < batch@.len()
                &&& (batch@[row.diff as int] is PushBack || batch@[row.diff as int] is PushFront
                    || batch@[row.diff as int] is Append || batch@[row.diff as int] is Insert)
                &&& row.shows is Message
                &&& !row.own
                &&& row.origin is Remote
                &&& row.sender is Some
                &&& forall|h: int| 0 <= h < held@.len() ==> (#[trigger] held@[h]).key != row.key
                &&& forall|m: int| 0 <= m < moved@.len() ==> (#[trigger] moved@[m]).to != row.key
                &&& forall|j: int| 0 <= j < at ==> (#[trigger] rows@[j]).key != row.key
            },
        // No key is heard twice.
        forall|a: int, b: int|
            0 <= a < b < heard@.len() ==> rows@[(#[trigger] heard@[a]) as int].key != rows@[(
            #[trigger] heard@[b]) as int].key,
        // One message of another user that the server gave, of a key not
        // held, carried by a batch of one diff with no key moves over held
        // rows of distinct keys. A held row is an anchor when it is the
        // timeline's start, or a row of the server's that is no virtual row.
        // Pushed at the back, the message is heard exactly when an anchor
        // was held; inserted at a place the list holds, exactly when an
        // anchor stands before that place and none from it on (P-2: ahead
        // of the account's unsent or failed messages, a new message is
        // heard; before a held remote event, back-pagination is not);
        // pushed at the front, never.
        ({
            &&& batch@.len() == 1
            &&& rows@.len() == 1
            &&& rows@[0].diff == 0
            &&& rows@[0].shows is Message
            &&& !rows@[0].own
            &&& rows@[0].origin is Remote
            &&& rows@[0].sender is Some
            &&& moved@.len() == 0
            &&& forall|h: int| 0 <= h < held@.len() ==> (#[trigger] held@[h]).key != rows@[0].key
            &&& forall|a: int, b: int|
                0 <= a < b < held@.len() ==> (#[trigger] held@[a]).key != (#[trigger] held@[b]).key
        }) ==> {
            &&& batch@[0] is PushBack ==> (heard@.len() == 1 <==> exists|h: int|
                0 <= h < held@.len() && ((#[trigger] held@[h]).divider == Some(RowDivider::Start)
                    || (held@[h].origin is Remote && held@[h].divider is None)))
            &&& batch@[0] matches ListDiff::Insert { index } ==> (index <= held@.len() ==> (
            heard@.len() == 1 <==> (exists|h: int|
                0 <= h < index && ((#[trigger] held@[h]).divider == Some(RowDivider::Start) || (
                held@[h].origin is Remote && held@[h].divider is None))) && (forall|h: int|
                index <= h < held@.len() ==> !((#[trigger] held@[h]).divider == Some(
                    RowDivider::Start,
                ) || (held@[h].origin is Remote && held@[h].divider is None)))))
            &&& batch@[0] is PushFront ==> heard@.len() == 0
        },
{
    let heard = decide(held, batch, rows, moved);
    proof {
        assert forall|a: int| 0 <= a < heard@.len() implies spec_new_message(
            held@,
            batch@,
            rows@,
            moved@,
            (#[trigger] heard@[a]) as int,
        ) by {
            assert(heard@.contains(heard@[a]));
        }
        if heard@.len() > 0 {
            lemma_heard_has_anchor(held@, batch@, rows@, moved@, heard@[0] as int);
        }
        if batch@.len() == 1 && rows@.len() == 1 && rows@[0].diff == 0 && spec_others_message(
            rows@[0],
        ) && moved@.len() == 0 && (forall|h: int|
            0 <= h < held@.len() ==> (#[trigger] held@[h]).key != rows@[0].key) && (forall|
            a: int,
            b: int,
        |
            0 <= a < b < held@.len() ==> (#[trigger] held@[a]).key != (#[trigger] held@[b]).key) {
            lemma_an9_single(held@, batch@, rows@, moved@);
            if heard@.len() > 1 {
                assert(heard@[0] < heard@[1]);
            }
            if spec_new_message(held@, batch@, rows@, moved@, 0) {
                assert(heard@.contains(0usize));
            }
        }
    }
    heard
}

/// The place where a diff that adds rows puts the first of them in the list
/// `before`: its end for a push at the back and an append, 0 for a push at
/// the front, its index for an insert.
spec fn spec_start(before: Seq<u64>, diff: ListDiff) -> int {
    match diff {
        ListDiff::PushFront => 0,
        ListDiff::Insert { index } => index as int,
        _ => before.len() as int,
    }
}

/// Whether `first` is the place of the first anchor in `after`, or `None`
/// where `after` holds none.
spec fn spec_first(
    held: Seq<HeldRow>,
    moved: Seq<KeyMove>,
    after: Seq<u64>,
    first: Option<usize>,
) -> bool {
    match first {
        Some(f) => f < after.len() && spec_anchor(held, moved, after[f as int]) && forall|q: int|
            0 <= q < f ==> !spec_anchor(held, moved, #[trigger] after[q]),
        None => forall|q: int|
            0 <= q < after.len() ==> !spec_anchor(held, moved, #[trigger] after[q]),
    }
}

/// Whether `last` is the place of the last anchor in `after`, or `None`
/// where `after` holds none.
spec fn spec_last(
    held: Seq<HeldRow>,
    moved: Seq<KeyMove>,
    after: Seq<u64>,
    last: Option<usize>,
) -> bool {
    match last {
        Some(l) => l < after.len() && spec_anchor(held, moved, after[l as int]) && forall|q: int|
            l < q < after.len() ==> !spec_anchor(held, moved, #[trigger] after[q]),
        None => forall|q: int|
            0 <= q < after.len() ==> !spec_anchor(held, moved, #[trigger] after[q]),
    }
}

/// AN-9 by its spec function: the places of the rows heard, in order. It
/// replays the batch diff by diff over the keys held, judging the rows of
/// each diff that adds rows once it is applied, and stops at a diff that
/// cannot be applied.
fn decide(held: &[HeldRow], batch: &[ListDiff], rows: &[CarriedRow], moved: &[KeyMove]) -> (heard:
    Vec<usize>)
    ensures
        forall|i: usize|
            #![trigger heard@.contains(i)]
            heard@.contains(i) <==> spec_new_message(held@, batch@, rows@, moved@, i as int),
        forall|a: int, b: int|
            0 <= a < b < heard@.len() ==> #[trigger] heard@[a] < #[trigger] heard@[b],
{
    if held.is_empty() || replaces(batch) {
        return Vec::new();
    }
    let mut flags: Vec<bool> = Vec::new();
    while flags.len() < rows.len()
        invariant
            flags@.len() <= rows@.len(),
            forall|y: int| 0 <= y < flags@.len() ==> !flags@[y],
        decreases rows@.len() - flags@.len(),
    {
        flags.push(false);
    }
    let mut list = held_keys(held);
    for d in it: 0..batch.len()
        invariant
            held@.len() > 0,
            !spec_replaced(batch@),
            spec_list_after(held@, batch@, rows@, it.index() as int) == Some(list@),
            flags@.len() == rows@.len(),
            forall|x: int|
                0 <= x < rows@.len() ==> #[trigger] flags@[x] == (rows@[x].diff < it.index()
                    && spec_new_message(held@, batch@, rows@, moved@, x)),
    {
        let ghost was = flags@;
        match step(held, batch, rows, moved, d, list.as_slice(), &mut flags) {
            None => {
                proof {
                    assert forall|x: int| 0 <= x < rows@.len() implies #[trigger] flags@[x]
                        == spec_new_message(held@, batch@, rows@, moved@, x) by {
                        if rows@[x].diff >= d && rows@[x].diff < batch@.len() {
                            lemma_list_after_none(held@, batch@, rows@, d + 1, rows@[x].diff + 1);
                        }
                    }
                }
                let heard = collect(flags.as_slice());
                proof {
                    lemma_collected(held@, batch@, rows@, moved@, flags@, heard@);
                }
                return heard;
            },
            Some(after) => {
                proof {
                    assert forall|x: int| 0 <= x < rows@.len() implies #[trigger] flags@[x] == (
                    rows@[x].diff < d + 1 && spec_new_message(
                        held@,
                        batch@,
                        rows@,
                        moved@,
                        x,
                    )) by {}
                }
                list = after;
            },
        }
    }
    let heard = collect(flags.as_slice());
    proof {
        lemma_collected(held@, batch@, rows@, moved@, flags@, heard@);
    }
    heard
}

/// Applies the diff at `d` to `list`, the keys after the batch's earlier
/// diffs, and judges each row it carries when it adds rows. `None` when the
/// diff cannot be applied.
fn step(
    held: &[HeldRow],
    batch: &[ListDiff],
    rows: &[CarriedRow],
    moved: &[KeyMove],
    d: usize,
    list: &[u64],
    flags: &mut Vec<bool>,
) -> (next: Option<Vec<u64>>)
    requires
        held@.len() > 0,
        !spec_replaced(batch@),
        d < batch@.len(),
        spec_list_after(held@, batch@, rows@, d as int) == Some(list@),
        old(flags)@.len() == rows@.len(),
    ensures
        final(flags)@.len() == rows@.len(),
        match next {
            Some(after) => spec_list_after(held@, batch@, rows@, d + 1) == Some(after@),
            None => spec_list_after(held@, batch@, rows@, d + 1) is None,
        },
        forall|x: int|
            0 <= x < rows@.len() ==> #[trigger] final(flags)@[x] == if next is Some && rows@[x].diff
                == d && spec_adds(batch@[d as int]) {
                spec_new_message(held@, batch@, rows@, moved@, x)
            } else {
                old(flags)@[x]
            },
{
    let carried = carried_keys(rows, d);
    let after = apply(list, batch[d], carried.as_slice())?;
    if !adds(batch[d]) {
        return Some(after);
    }
    let ghost base = flags@;
    // Read for its bound: a place before it fits a `usize`.
    let _len = after.len();
    let start: usize = match batch[d] {
        ListDiff::PushFront => 0,
        ListDiff::Insert { index } => index,
        _ => list.len(),
    };
    let first = first_anchor(held, moved, after.as_slice());
    let last = last_anchor(held, moved, after.as_slice());
    let mut seen: usize = 0;
    for at in it: 0..rows.len()
        invariant
            held@.len() > 0,
            !spec_replaced(batch@),
            d < batch@.len(),
            spec_adds(batch@[d as int]),
            spec_list_after(held@, batch@, rows@, d as int) == Some(list@),
            spec_list_after(held@, batch@, rows@, d + 1) == Some(after@),
            carried@ == spec_carried_keys(rows@, d as int, rows@.len() as int),
            spec_apply(list@, batch@[d as int], carried@) == Some(after@),
            _len == after@.len(),
            start as int == spec_start(list@, batch@[d as int]),
            spec_first(held@, moved@, after@, first),
            spec_last(held@, moved@, after@, last),
            flags@.len() == rows@.len(),
            seen == spec_carried_keys(rows@, d as int, it.index() as int).len(),
            forall|x: int|
                0 <= x < rows@.len() ==> #[trigger] flags@[x] == if rows@[x].diff == d && x
                    < it.index() {
                    spec_new_message(held@, batch@, rows@, moved@, x)
                } else {
                    base[x]
                },
    {
        if rows[at].diff == d {
            proof {
                lemma_carried_prefix(rows@, d as int, at + 1, rows@.len() as int);
            }
            let place = start + seen;
            let before_p = matches!(first, Some(first_at) if first_at < place);
            let after_p = !matches!(last, Some(last_at) if last_at > place);
            let heard = before_p && after_p && others_message(rows[at]) && !known(
                held,
                moved,
                rows,
                at,
            );
            proof {
                lemma_lands(
                    held@,
                    batch@,
                    rows@,
                    moved@,
                    at as int,
                    list@,
                    after@,
                    first,
                    last,
                    place as int,
                );
                assert(heard == spec_new_message(held@, batch@, rows@, moved@, at as int));
            }
            flags.set(at, heard);
            seen += 1;
        }
    }
    Some(after)
}

/// The places of the flags set, in order.
fn collect(flags: &[bool]) -> (heard: Vec<usize>)
    ensures
        forall|i: usize|
            #![trigger heard@.contains(i)]
            heard@.contains(i) <==> (i < flags@.len() && flags@[i as int]),
        forall|a: int, b: int|
            0 <= a < b < heard@.len() ==> #[trigger] heard@[a] < #[trigger] heard@[b],
{
    let mut heard: Vec<usize> = Vec::new();
    let mut at: usize = 0;
    while at < flags.len()
        invariant
            at <= flags@.len(),
            forall|a: int|
                0 <= a < heard@.len() ==> (#[trigger] heard@[a]) < at && flags@[heard@[a] as int],
            forall|x: int| 0 <= x < at && #[trigger] flags@[x] ==> heard@.contains(x as usize),
            forall|a: int, b: int|
                0 <= a < b < heard@.len() ==> #[trigger] heard@[a] < #[trigger] heard@[b],
        decreases flags@.len() - at,
    {
        if flags[at] {
            proof {
                let next = heard@.push(at);
                assert(next[heard@.len() as int] == at);
                assert forall|x: int| 0 <= x < at + 1 && #[trigger] flags@[x] implies next.contains(
                    x as usize,
                ) by {
                    if x < at {
                        let a = choose|a: int| 0 <= a < heard@.len() && heard@[a] == x as usize;
                        assert(next[a] == x as usize);
                    }
                }
            }
            heard.push(at);
        }
        at += 1;
    }
    proof {
        assert forall|i: usize|
            #![trigger heard@.contains(i)]
            heard@.contains(i) <==> (i < flags@.len() && flags@[i as int]) by {
            if heard@.contains(i) {
                let a = choose|a: int| 0 <= a < heard@.len() && heard@[a] == i;
            }
        }
    }
    heard
}

/// The keys of the rows held, in order.
fn held_keys(held: &[HeldRow]) -> (keys: Vec<u64>)
    ensures
        keys@.len() == held@.len(),
        forall|j: int| 0 <= j < held@.len() ==> keys@[j] == (#[trigger] held@[j]).key,
{
    // `while` loops here and below: clippy's `needless_range_loop` refuses
    // a `for` over a range that only indexes one slice.
    let mut keys: Vec<u64> = Vec::new();
    let mut at: usize = 0;
    while at < held.len()
        invariant
            at <= held@.len(),
            keys@.len() == at,
            forall|j: int| 0 <= j < at ==> keys@[j] == (#[trigger] held@[j]).key,
        decreases held@.len() - at,
    {
        keys.push(held[at].key);
        at += 1;
    }
    keys
}

/// The keys of the rows the diff at `d` carries, in their order.
fn carried_keys(rows: &[CarriedRow], d: usize) -> (keys: Vec<u64>)
    ensures
        keys@ == spec_carried_keys(rows@, d as int, rows@.len() as int),
{
    let mut keys: Vec<u64> = Vec::new();
    let mut at: usize = 0;
    while at < rows.len()
        invariant
            at <= rows@.len(),
            keys@ == spec_carried_keys(rows@, d as int, at as int),
        decreases rows@.len() - at,
    {
        if rows[at].diff == d {
            keys.push(rows[at].key);
        }
        at += 1;
    }
    keys
}

/// Appends `src[from..to]` to `out`.
fn extend(out: &mut Vec<u64>, src: &[u64], from: usize, to: usize)
    requires
        from <= to <= src@.len(),
    ensures
        final(out)@ == old(out)@ + src@.subrange(from as int, to as int),
{
    let ghost base = out@;
    let mut at = from;
    while at < to
        invariant
            from <= at <= to,
            to <= src@.len(),
            out@ == base + src@.subrange(from as int, at as int),
        decreases to - at,
    {
        out.push(src[at]);
        at += 1;
    }
}

/// A list of keys after a diff that carries the rows of keys `carried`, as
/// `spec_apply` gives it; `None` when the diff names a place the list does
/// not hold.
fn apply(list: &[u64], diff: ListDiff, carried: &[u64]) -> (out: Option<Vec<u64>>)
    ensures
        match out {
            Some(v) => spec_apply(list@, diff, carried@) == Some(v@),
            None => spec_apply(list@, diff, carried@) is None,
        },
{
    let n = list.len();
    let c = carried.len();
    let mut v: Vec<u64> = Vec::new();
    match diff {
        ListDiff::Append { .. } | ListDiff::PushBack => {
            extend(&mut v, list, 0, n);
            extend(&mut v, carried, 0, c);
            proof {
                assert(v@ =~= list@ + carried@);
            }
            Some(v)
        },
        ListDiff::PushFront => {
            extend(&mut v, carried, 0, c);
            extend(&mut v, list, 0, n);
            proof {
                assert(v@ =~= carried@ + list@);
            }
            Some(v)
        },
        ListDiff::Insert { index } => {
            if index > n {
                return None;
            }
            extend(&mut v, list, 0, index);
            extend(&mut v, carried, 0, c);
            extend(&mut v, list, index, n);
            proof {
                assert(v@ =~= list@.subrange(0, index as int) + carried@ + list@.subrange(
                    index as int,
                    n as int,
                ));
            }
            Some(v)
        },
        ListDiff::Set { index } => {
            if index >= n {
                return None;
            }
            extend(&mut v, list, 0, index);
            extend(&mut v, carried, 0, c);
            extend(&mut v, list, index + 1, n);
            proof {
                assert(v@ =~= list@.subrange(0, index as int) + carried@ + list@.subrange(
                    index + 1,
                    n as int,
                ));
            }
            Some(v)
        },
        ListDiff::Remove { index } => {
            if index >= n {
                return None;
            }
            extend(&mut v, list, 0, index);
            extend(&mut v, list, index + 1, n);
            proof {
                assert(v@ =~= list@.subrange(0, index as int) + list@.subrange(
                    index + 1,
                    n as int,
                ));
            }
            Some(v)
        },
        ListDiff::PopFront => {
            if n > 0 {
                extend(&mut v, list, 1, n);
                proof {
                    assert(v@ =~= list@.subrange(1, n as int));
                }
                Some(v)
            } else {
                proof {
                    assert(v@ =~= list@);
                }
                Some(v)
            }
        },
        ListDiff::PopBack => {
            if n > 0 {
                extend(&mut v, list, 0, n - 1);
                proof {
                    assert(v@ =~= list@.subrange(0, n - 1));
                }
                Some(v)
            } else {
                proof {
                    assert(v@ =~= list@);
                }
                Some(v)
            }
        },
        ListDiff::Truncate { length } => {
            if length >= n {
                extend(&mut v, list, 0, n);
                proof {
                    assert(v@ =~= list@);
                }
                Some(v)
            } else {
                extend(&mut v, list, 0, length);
                proof {
                    assert(v@ =~= list@.subrange(0, length as int));
                }
                Some(v)
            }
        },
        ListDiff::Clear => {
            proof {
                assert(v@ =~= Seq::<u64>::empty());
            }
            Some(v)
        },
        ListDiff::Reset { .. } => {
            extend(&mut v, carried, 0, c);
            proof {
                assert(v@ =~= carried@);
            }
            Some(v)
        },
    }
}

/// Whether the batch holds a clear or a reset.
fn replaces(batch: &[ListDiff]) -> (r: bool)
    ensures
        r == spec_replaced(batch@),
{
    let mut at: usize = 0;
    while at < batch.len()
        invariant
            at <= batch@.len(),
            forall|j: int| 0 <= j < at ==> !((#[trigger] batch@[j]) is Clear || batch@[j] is Reset),
        decreases batch@.len() - at,
    {
        if matches!(batch[at], ListDiff::Clear | ListDiff::Reset { .. }) {
            return true;
        }
        at += 1;
    }
    false
}

/// Whether a diff adds rows.
fn adds(diff: ListDiff) -> (r: bool)
    ensures
        r == spec_adds(diff),
{
    matches!(
        diff,
        ListDiff::PushBack | ListDiff::PushFront | ListDiff::Append { .. } | ListDiff::Insert { .. }
    )
}

/// Whether a row is a message of another user that the server gave.
fn others_message(row: CarriedRow) -> (r: bool)
    ensures
        r == spec_others_message(row),
{
    matches!(row.shows, RowShows::Message) && !row.own && matches!(row.origin, RowOrigin::Remote)
        && row.sender.is_some()
}

/// Whether a row held is an anchor.
fn is_anchor(row: HeldRow) -> (r: bool)
    ensures
        r == spec_is_anchor(row),
{
    matches!(row.divider, Some(RowDivider::Start)) || (matches!(row.origin, RowOrigin::Remote)
        && row.divider.is_none())
}

/// Whether the shell held a row of key `key`.
fn held_key(held: &[HeldRow], key: u64) -> (r: bool)
    ensures
        r == spec_held(held@, key),
{
    let mut at: usize = 0;
    while at < held.len()
        invariant
            at <= held@.len(),
            forall|j: int| 0 <= j < at ==> (#[trigger] held@[j]).key != key,
        decreases held@.len() - at,
    {
        if held[at].key == key {
            return true;
        }
        at += 1;
    }
    false
}

/// Whether one of the key moves names `key` as its new key.
fn moved_to(moved: &[KeyMove], key: u64) -> (r: bool)
    ensures
        r == exists|m: int| 0 <= m < moved@.len() && (#[trigger] moved@[m]).to == key,
{
    let mut at: usize = 0;
    while at < moved.len()
        invariant
            at <= moved@.len(),
            forall|j: int| 0 <= j < at ==> (#[trigger] moved@[j]).to != key,
        decreases moved@.len() - at,
    {
        if moved[at].to == key {
            return true;
        }
        at += 1;
    }
    false
}

/// Whether a row before the place `i` in the batch has the key `key`.
fn carried_before(rows: &[CarriedRow], i: usize, key: u64) -> (r: bool)
    requires
        i <= rows@.len(),
    ensures
        r == exists|j: int| 0 <= j < i && (#[trigger] rows@[j]).key == key,
{
    let mut at: usize = 0;
    while at < i
        invariant
            at <= i <= rows@.len(),
            forall|j: int| 0 <= j < at ==> (#[trigger] rows@[j]).key != key,
        decreases i - at,
    {
        if rows[at].key == key {
            return true;
        }
        at += 1;
    }
    false
}

/// Whether the row at `i` of the batch was seen before it (`spec_known`).
fn known(held: &[HeldRow], moved: &[KeyMove], rows: &[CarriedRow], i: usize) -> (r: bool)
    requires
        i < rows@.len(),
    ensures
        r == spec_known(held@, moved@, rows@, i as int),
{
    let key = rows[i].key;
    held_key(held, key) || moved_to(moved, key) || carried_before(rows, i, key)
}

/// Whether the shell held an anchor of key `key`.
fn held_anchor(held: &[HeldRow], key: u64) -> (r: bool)
    ensures
        r == spec_held_anchor(held@, key),
{
    let mut at: usize = 0;
    while at < held.len()
        invariant
            at <= held@.len(),
            forall|j: int|
                0 <= j < at ==> !((#[trigger] held@[j]).key == key && spec_is_anchor(held@[j])),
        decreases held@.len() - at,
    {
        if held[at].key == key && is_anchor(held[at]) {
            return true;
        }
        at += 1;
    }
    false
}

/// Whether `key` stands for an anchor the shell held (`spec_anchor`).
fn anchor(held: &[HeldRow], moved: &[KeyMove], key: u64) -> (r: bool)
    ensures
        r == spec_anchor(held@, moved@, key),
{
    if held_anchor(held, key) {
        return true;
    }
    let mut at: usize = 0;
    while at < moved.len()
        invariant
            at <= moved@.len(),
            !spec_held_anchor(held@, key),
            forall|j: int|
                0 <= j < at ==> !((#[trigger] moved@[j]).to == key && spec_held_anchor(
                    held@,
                    moved@[j].from,
                )),
        decreases moved@.len() - at,
    {
        if moved[at].to == key && held_anchor(held, moved[at].from) {
            return true;
        }
        at += 1;
    }
    false
}

/// The place of the first anchor in `after`.
fn first_anchor(held: &[HeldRow], moved: &[KeyMove], after: &[u64]) -> (first: Option<usize>)
    ensures
        spec_first(held@, moved@, after@, first),
{
    let mut at: usize = 0;
    while at < after.len()
        invariant
            at <= after@.len(),
            forall|x: int| 0 <= x < at ==> !spec_anchor(held@, moved@, #[trigger] after@[x]),
        decreases after@.len() - at,
    {
        if anchor(held, moved, after[at]) {
            return Some(at);
        }
        at += 1;
    }
    None
}

/// The place of the last anchor in `after`.
fn last_anchor(held: &[HeldRow], moved: &[KeyMove], after: &[u64]) -> (last: Option<usize>)
    ensures
        spec_last(held@, moved@, after@, last),
{
    let mut left: usize = after.len();
    while left > 0
        invariant
            left <= after@.len(),
            forall|x: int|
                left <= x < after@.len() ==> !spec_anchor(held@, moved@, #[trigger] after@[x]),
        decreases left,
    {
        left -= 1;
        if anchor(held, moved, after[left]) {
            return Some(left);
        }
    }
    None
}

/// AN-9's replay again, against component 36 (TL-2 and TL-3): over a list
/// and rows that a diff can carry (TL-2's `spec_carried`), with room below
/// `usize::MAX`, `spec_apply` applies a diff exactly when TL-3's
/// `spec_fits` takes it, and then leaves the list TL-2's `spec_applied`
/// describes, which TL-2 proves is the list the shell's call for the diff
/// leaves. The shell's mirror (`accounts::apply_timeline`) applies a batch
/// diff by diff while `list_call` says each fits, so the replay stops where
/// the mirror stops and holds what it holds.
pub proof fn lemma_an9_the_replay_applies_as_the_list_does(
    list: Seq<u64>,
    diff: ListDiff,
    carried: Seq<u64>,
)
    requires
        list.len() + carried.len() < usize::MAX,
        spec_carried(diff, carried),
    ensures
        spec_apply(list, diff, carried) == (if spec_fits(list.len() as usize, diff) {
            Some(spec_applied(list, diff, carried))
        } else {
            None
        }),
{
    crate::timeline_list::lemma_tl2_tl3_bodies(list.len() as usize, list, diff, carried);
}

/// A held remote event of key `key`, for `lemma_an9_cases_in_values`: an
/// event row the server gave.
pub open spec fn an9_event(key: u64) -> HeldRow {
    HeldRow { key, origin: RowOrigin::Remote, divider: None }
}

/// A held local echo of key `key` whose send failed.
pub open spec fn an9_echo(key: u64) -> HeldRow {
    HeldRow { key, origin: RowOrigin::Failed, divider: None }
}

/// A held virtual row of key `key`, the divider `divider`, with the send
/// state a virtual row carries.
pub open spec fn an9_virtual(key: u64, divider: RowDivider) -> HeldRow {
    HeldRow { key, origin: RowOrigin::Remote, divider: Some(divider) }
}

/// A message of user 5 that the server gave, for
/// `lemma_an9_cases_in_values`: carried by the diff at `diff`, of key `key`.
pub open spec fn an9_message(diff: usize, key: u64) -> CarriedRow {
    CarriedRow {
        diff,
        key,
        shows: RowShows::Message,
        own: false,
        origin: RowOrigin::Remote,
        sender: Some(5u64),
    }
}

/// A row as `an9_message`'s, but sent by the account itself or not and
/// from `origin`.
pub open spec fn an9_row(diff: usize, key: u64, own: bool, origin: RowOrigin) -> CarriedRow {
    CarriedRow { diff, key, shows: RowShows::Message, own, origin, sender: Some(5u64) }
}

/// AN-9 in values (P-2 of the 2026-12-16 audit and the verus-auditor's
/// findings of 2026-12-19; verification.md §34). Keys 1 and 5 are held
/// remote events, 2 a held failed echo, 3 a held date divider, 4 the held
/// timeline start, 6 the held read marker; 7 to 11 are rows the batch
/// brings. matrix-sdk-ui 0.20.0 puts an event that arrives at the
/// timeline's end after the latest remote event: by a push at the back at
/// the list's end, and by an insert ahead of local echoes otherwise;
/// back-pagination inserts older events ahead of the remote events held;
/// and the event cache's deduplication removes the held events a sync
/// response repeats and pushes the whole response at the back, a known
/// event under its old unique ID.
pub proof fn lemma_an9_cases_in_values()
    ensures
// A message pushed at the back of a list that holds a remote
// event. Heard.

        spec_new_message(
            seq![an9_event(1)],
            seq![ListDiff::PushBack],
            seq![an9_message(0, 9)],
            seq![],
            0,
        ),
        // Two messages appended there. Both heard.
        spec_new_message(
            seq![an9_event(1)],
            seq![ListDiff::Append { count: 2 }],
            seq![an9_message(0, 9), an9_message(0, 10)],
            seq![],
            0,
        ),
        spec_new_message(
            seq![an9_event(1)],
            seq![ListDiff::Append { count: 2 }],
            seq![an9_message(0, 9), an9_message(0, 10)],
            seq![],
            1,
        ),
        // P-2's input: a remote event and a failed local echo held, and
        // Alice's message inserted ahead of the echo. Heard.
        spec_new_message(
            seq![an9_event(1), an9_echo(2)],
            seq![ListDiff::Insert { index: 1 }],
            seq![an9_message(0, 9)],
            seq![],
            0,
        ),
        // The same with a date divider between the remote event and the
        // echo. Heard.
        spec_new_message(
            seq![an9_event(1), an9_virtual(3, RowDivider::Day), an9_echo(2)],
            seq![ListDiff::Insert { index: 1 }],
            seq![an9_message(0, 9)],
            seq![],
            0,
        ),
        // The third audit's first finding: a remote event and the read
        // marker held, and a message inserted ahead of the marker. The read
        // marker is a virtual row, which carries the server's send state
        // and is no anchor. Heard.
        spec_new_message(
            seq![an9_event(1), an9_virtual(6, RowDivider::ReadMarker)],
            seq![ListDiff::Insert { index: 1 }],
            seq![an9_message(0, 9)],
            seq![],
            0,
        ),
        // Back-pagination: an older message inserted ahead of the remote
        // event held. Not heard.
        !spec_new_message(
            seq![an9_event(1), an9_echo(2)],
            seq![ListDiff::Insert { index: 0 }],
            seq![an9_message(0, 9)],
            seq![],
            0,
        ),
        // A row pushed at the front of a held remote event. Not heard.
        !spec_new_message(
            seq![an9_event(1)],
            seq![ListDiff::PushFront],
            seq![an9_message(0, 9)],
            seq![],
            0,
        ),
        // A gap filled between two held remote events. Not heard.
        !spec_new_message(
            seq![an9_event(1), an9_event(5)],
            seq![ListDiff::Insert { index: 1 }],
            seq![an9_message(0, 9)],
            seq![],
            0,
        ),
        // The auditor's first finding of 2026-12-19: a date divider and a
        // failed echo held, and three messages inserted ahead of the echo,
        // each after the one before. No held anchor stands before any.
        // None heard.
        !spec_new_message(
            seq![an9_virtual(3, RowDivider::Day), an9_echo(2)],
            seq![
                ListDiff::Insert { index: 0 },
                ListDiff::Insert { index: 1 },
                ListDiff::Insert { index: 2 },
            ],
            seq![an9_message(0, 9), an9_message(1, 10), an9_message(2, 11)],
            seq![],
            1,
        ),
        !spec_new_message(
            seq![an9_virtual(3, RowDivider::Day), an9_echo(2)],
            seq![
                ListDiff::Insert { index: 0 },
                ListDiff::Insert { index: 1 },
                ListDiff::Insert { index: 2 },
            ],
            seq![an9_message(0, 9), an9_message(1, 10), an9_message(2, 11)],
            seq![],
            2,
        ),
        // A message pushed at the front of a date divider and a failed
        // echo, where matrix-sdk-ui puts a sync's event when the list holds
        // no remote event. The list held no anchor, and a sync brings
        // history there too. Not heard (Q376).
        !spec_new_message(
            seq![an9_virtual(3, RowDivider::Day), an9_echo(2)],
            seq![ListDiff::PushFront],
            seq![an9_message(0, 9)],
            seq![],
            0,
        ),
        // The timeline's start held alone, and a message pushed at the
        // back; and the start and a failed echo, and a message inserted
        // ahead of the echo. The start is an anchor; both heard (F5 of the
        // re-audit).
        spec_new_message(
            seq![an9_virtual(4, RowDivider::Start)],
            seq![ListDiff::PushBack],
            seq![an9_message(0, 9)],
            seq![],
            0,
        ),
        spec_new_message(
            seq![an9_virtual(4, RowDivider::Start), an9_echo(2)],
            seq![ListDiff::Insert { index: 1 }],
            seq![an9_message(0, 9)],
            seq![],
            0,
        ),
        // The auditor's second finding: two remote events held, and a sync
        // that brings the second again (5) and a new one, which the event
        // cache gives as 5 removed, then 5 and the new one pushed at the
        // back. The known row is not heard; the new one is.
        !spec_new_message(
            seq![an9_event(1), an9_event(5)],
            seq![ListDiff::Remove { index: 1 }, ListDiff::PushBack, ListDiff::PushBack],
            seq![an9_message(1, 5), an9_message(2, 9)],
            seq![],
            0,
        ),
        spec_new_message(
            seq![an9_event(1), an9_event(5)],
            seq![ListDiff::Remove { index: 1 }, ListDiff::PushBack, ListDiff::PushBack],
            seq![an9_message(1, 5), an9_message(2, 9)],
            seq![],
            1,
        ),
        // The fourth audit's first finding: the one held event (5), and a
        // sync that repeats an older event (9) and 5, which the event cache
        // gives as 5 removed, then 9 and 5 pushed at the back. 9 is history
        // and lands with no anchor before it. Not heard. The same with a
        // date divider held before 5, where 9 goes to the front.
        !spec_new_message(
            seq![an9_event(5)],
            seq![ListDiff::Remove { index: 0 }, ListDiff::PushBack, ListDiff::PushBack],
            seq![an9_message(1, 9), an9_message(2, 5)],
            seq![],
            0,
        ),
        !spec_new_message(
            seq![an9_virtual(3, RowDivider::Day), an9_event(5)],
            seq![ListDiff::Remove { index: 1 }, ListDiff::PushFront, ListDiff::Insert { index: 1 }],
            seq![an9_message(1, 9), an9_message(2, 5)],
            seq![],
            0,
        ),
        // F1 of the re-audit: both held events removed and added again
        // under their keys, then a new one. Read by key, they are still
        // anchors. Heard.
        spec_new_message(
            seq![an9_event(1), an9_event(5)],
            seq![
                ListDiff::Remove { index: 0 },
                ListDiff::Remove { index: 0 },
                ListDiff::PushBack,
                ListDiff::PushBack,
                ListDiff::PushBack,
            ],
            seq![an9_message(2, 1), an9_message(3, 5), an9_message(4, 9)],
            seq![],
            2,
        ),
        // F1: a held event set anew under its key, then a new one. Heard.
        spec_new_message(
            seq![an9_event(1), an9_event(5)],
            seq![ListDiff::Set { index: 1 }, ListDiff::PushBack],
            seq![an9_message(0, 5), an9_message(1, 9)],
            seq![],
            1,
        ),
        // A held event removed and appended again with a new one behind it,
        // in one append: the new row stands after its diff's first row, so
        // the held event is before it and none after. Heard.
        spec_new_message(
            seq![an9_event(1)],
            seq![ListDiff::Remove { index: 0 }, ListDiff::Append { count: 2 }],
            seq![an9_message(1, 1), an9_message(1, 9)],
            seq![],
            1,
        ),
        // A row pushed at the back, and a held event removed and pushed back
        // after it by a later diff of the batch. Heard by the rule, which
        // reads the row's place once its own diff is applied (reading 3),
        // after the held event that stays; with no hole in the view this
        // input does not arise.
        spec_new_message(
            seq![an9_event(1), an9_event(5)],
            seq![ListDiff::Remove { index: 1 }, ListDiff::PushBack, ListDiff::PushBack],
            seq![an9_message(1, 9), an9_message(2, 5)],
            seq![],
            0,
        ),
        // F3 of the re-audit: a new row pushed, removed and pushed again in
        // one batch, then another new row. The first is heard, its return
        // is not, and the other is.
        spec_new_message(
            seq![an9_event(1)],
            seq![
                ListDiff::PushBack,
                ListDiff::Remove { index: 1 },
                ListDiff::PushBack,
                ListDiff::PushBack,
            ],
            seq![an9_message(0, 9), an9_message(2, 9), an9_message(3, 10)],
            seq![],
            0,
        ),
        !spec_new_message(
            seq![an9_event(1)],
            seq![
                ListDiff::PushBack,
                ListDiff::Remove { index: 1 },
                ListDiff::PushBack,
                ListDiff::PushBack,
            ],
            seq![an9_message(0, 9), an9_message(2, 9), an9_message(3, 10)],
            seq![],
            1,
        ),
        spec_new_message(
            seq![an9_event(1)],
            seq![
                ListDiff::PushBack,
                ListDiff::Remove { index: 1 },
                ListDiff::PushBack,
                ListDiff::PushBack,
            ],
            seq![an9_message(0, 9), an9_message(2, 9), an9_message(3, 10)],
            seq![],
            2,
        ),
        // F6: a row whose key a key move names as standing for an event an
        // earlier row stood for. Not heard.
        !spec_new_message(
            seq![an9_event(1)],
            seq![ListDiff::PushBack],
            seq![an9_message(0, 9)],
            seq![KeyMove { from: 7, to: 9 }],
            0,
        ),
        // The third audit's third finding: the held remote event removed
        // and added again under a new key, which a key move carries from its
        // old one, then a new row pushed after it. The new key stands for
        // the held anchor, so the row is heard. A move from a held date
        // divider makes no anchor: not heard.
        spec_new_message(
            seq![an9_event(5)],
            seq![ListDiff::Remove { index: 0 }, ListDiff::PushBack, ListDiff::PushBack],
            seq![an9_message(1, 8), an9_message(2, 9)],
            seq![KeyMove { from: 5, to: 8 }],
            1,
        ),
        !spec_new_message(
            seq![an9_virtual(3, RowDivider::Day)],
            seq![ListDiff::Remove { index: 0 }, ListDiff::PushBack, ListDiff::PushBack],
            seq![an9_message(1, 8), an9_message(2, 9)],
            seq![KeyMove { from: 3, to: 8 }],
            1,
        ),
        // A move is followed one step: the held event moved to key 8, and 8
        // moved on to 10 in the same batch. 8 is not a held anchor's key, so
        // 10 is no anchor, and a new row pushed after 10 is not heard.
        !spec_new_message(
            seq![an9_event(5)],
            seq![
                ListDiff::Remove { index: 0 },
                ListDiff::PushBack,
                ListDiff::Remove { index: 0 },
                ListDiff::PushBack,
                ListDiff::PushBack,
            ],
            seq![an9_message(1, 8), an9_message(3, 10), an9_message(4, 9)],
            seq![KeyMove { from: 5, to: 8 }, KeyMove { from: 8, to: 10 }],
            2,
        ),
        // The remote echo of the account's own message, inserted ahead of
        // its other unsent message; and a failed local echo. Not heard.
        !spec_new_message(
            seq![an9_event(1), an9_echo(2)],
            seq![ListDiff::Insert { index: 1 }],
            seq![an9_row(0, 9, true, RowOrigin::Remote)],
            seq![],
            0,
        ),
        !spec_new_message(
            seq![an9_event(1)],
            seq![ListDiff::PushBack],
            seq![an9_row(0, 9, false, RowOrigin::Failed)],
            seq![],
            0,
        ),
        // A set changes a row in place and adds none. Not heard.
        !spec_new_message(
            seq![an9_event(1), an9_echo(2)],
            seq![ListDiff::Set { index: 1 }],
            seq![an9_message(0, 9)],
            seq![],
            0,
        ),
        // A diff that names a place the list does not hold stops the batch:
        // neither its row nor a later one is heard.
        !spec_new_message(
            seq![an9_event(1)],
            seq![ListDiff::Insert { index: 5 }],
            seq![an9_message(0, 9)],
            seq![],
            0,
        ),
        !spec_new_message(
            seq![an9_event(1)],
            seq![ListDiff::Remove { index: 5 }, ListDiff::PushBack],
            seq![an9_message(1, 9)],
            seq![],
            0,
        ),
        !spec_new_message(
            seq![an9_event(1)],
            seq![ListDiff::Set { index: 5 }, ListDiff::PushBack],
            seq![an9_message(1, 9)],
            seq![],
            0,
        ),
        // The replay, diff by diff (the third audit's second finding). A
        // removal takes its row out: the only held event removed, a row
        // pushed after is not heard; the second of two held events removed,
        // a row inserted where it stood is heard.
        !spec_new_message(
            seq![an9_event(1)],
            seq![ListDiff::Remove { index: 0 }, ListDiff::PushBack],
            seq![an9_message(1, 9)],
            seq![],
            0,
        ),
        spec_new_message(
            seq![an9_event(1), an9_event(5)],
            seq![ListDiff::Remove { index: 1 }, ListDiff::Insert { index: 1 }],
            seq![an9_message(1, 9)],
            seq![],
            0,
        ),
        // A pop at the front takes the first row out, a pop at the back the
        // last, a truncation the rows from its length on, and one at or past
        // the length none. A row pushed after: not heard where the held event
        // went, heard where it stays.
        !spec_new_message(
            seq![an9_event(1), an9_virtual(3, RowDivider::Day)],
            seq![ListDiff::PopFront, ListDiff::PushBack],
            seq![an9_message(1, 9)],
            seq![],
            0,
        ),
        spec_new_message(
            seq![an9_virtual(3, RowDivider::Day), an9_event(1)],
            seq![ListDiff::PopFront, ListDiff::PushBack],
            seq![an9_message(1, 9)],
            seq![],
            0,
        ),
        !spec_new_message(
            seq![an9_virtual(3, RowDivider::Day), an9_event(1)],
            seq![ListDiff::PopBack, ListDiff::PushBack],
            seq![an9_message(1, 9)],
            seq![],
            0,
        ),
        !spec_new_message(
            seq![an9_virtual(3, RowDivider::Day), an9_event(1)],
            seq![ListDiff::Truncate { length: 1 }, ListDiff::PushBack],
            seq![an9_message(1, 9)],
            seq![],
            0,
        ),
        spec_new_message(
            seq![an9_virtual(3, RowDivider::Day), an9_event(1)],
            seq![ListDiff::Truncate { length: 5 }, ListDiff::PushBack],
            seq![an9_message(1, 9)],
            seq![],
            0,
        ),
        // A push at the back goes to the end of the list the earlier diffs
        // left, not of the list held: two rows pushed, the held event
        // removed and pushed back, then a new one. The new one stands after
        // the held event and is heard.
        spec_new_message(
            seq![an9_event(1)],
            seq![
                ListDiff::PushBack,
                ListDiff::PushBack,
                ListDiff::Remove { index: 0 },
                ListDiff::PushBack,
                ListDiff::PushBack,
            ],
            seq![an9_message(0, 7), an9_message(1, 8), an9_message(3, 1), an9_message(4, 9)],
            seq![],
            3,
        ),
        // Nothing of a first load or a refill.
        !spec_new_message(seq![], seq![ListDiff::PushBack], seq![an9_message(0, 9)], seq![], 0),
        !spec_new_message(
            seq![an9_event(1)],
            seq![ListDiff::Clear, ListDiff::PushBack],
            seq![an9_message(1, 9)],
            seq![],
            0,
        ),
{
    lemma_an9_v01();
    lemma_an9_v02();
    lemma_an9_v04();
    lemma_an9_v05();
    lemma_an9_v06();
    lemma_an9_v07();
    lemma_an9_v08();
    lemma_an9_v09();
    lemma_an9_v10();
    lemma_an9_v12();
    lemma_an9_v13();
    lemma_an9_v14();
    lemma_an9_v15();
    lemma_an9_v17();
    lemma_an9_v18();
    lemma_an9_v19();
    lemma_an9_v20();
    lemma_an9_v21();
    lemma_an9_v22();
    lemma_an9_v23();
    lemma_an9_v26();
    lemma_an9_v27();
    lemma_an9_v28();
    lemma_an9_v29();
    lemma_an9_v33();
    lemma_an9_v34();
    lemma_an9_v35();
    lemma_an9_v36();
    lemma_an9_v37();
    lemma_an9_v38();
    lemma_an9_v39();
    lemma_an9_v40();
    lemma_an9_v41();
    lemma_an9_v42();
    lemma_an9_v43();
}

// The proofs of AN-9's statements, and the value cases one input at a
// time.
/// The rows of a diff before place `i` are among its rows before place `n`.
proof fn lemma_carried_prefix(rows: Seq<CarriedRow>, d: int, i: int, n: int)
    requires
        0 <= i <= n <= rows.len(),
    ensures
        spec_carried_keys(rows, d, i).len() <= spec_carried_keys(rows, d, n).len(),
    decreases n - i,
{
    if i < n {
        lemma_carried_prefix(rows, d, i, n - 1);
    }
}

/// Once the replay stops, it stays stopped.
proof fn lemma_list_after_none(
    held: Seq<HeldRow>,
    batch: Seq<ListDiff>,
    rows: Seq<CarriedRow>,
    n: int,
    m: int,
)
    requires
        0 <= n <= m,
        spec_list_after(held, batch, rows, n) is None,
    ensures
        spec_list_after(held, batch, rows, m) is None,
    decreases m - n,
{
    if n < m {
        lemma_list_after_none(held, batch, rows, n, m - 1);
    }
}

/// An anchor stands for a held row that is one.
proof fn lemma_anchor_held(held: Seq<HeldRow>, moved: Seq<KeyMove>, key: u64)
    requires
        spec_anchor(held, moved, key),
    ensures
        exists|h: int| 0 <= h < held.len() && spec_is_anchor(#[trigger] held[h]),
{
    if !spec_held_anchor(held, key) {
        let m = choose|m: int|
            0 <= m < moved.len() && (#[trigger] moved[m]).to == key && spec_held_anchor(
                held,
                moved[m].from,
            );
        let h = choose|h: int|
            0 <= h < held.len() && (#[trigger] held[h]).key == moved[m].from && spec_is_anchor(
                held[h],
            );
    }
}

/// A row heard lands after an anchor, so the shell held one.
proof fn lemma_heard_has_anchor(
    held: Seq<HeldRow>,
    batch: Seq<ListDiff>,
    rows: Seq<CarriedRow>,
    moved: Seq<KeyMove>,
    i: int,
)
    requires
        spec_new_message(held, batch, rows, moved, i),
    ensures
        exists|h: int| 0 <= h < held.len() && spec_is_anchor(#[trigger] held[h]),
{
    let d = rows[i].diff as int;
    let before = spec_list_after(held, batch, rows, d)->0;
    let after = spec_list_after(held, batch, rows, d + 1)->0;
    let p = spec_place(before, batch[d], rows, i);
    let q = choose|q: int|
        0 <= q < p && q < after.len() && spec_anchor(held, moved, #[trigger] after[q]);
    lemma_anchor_held(held, moved, after[q]);
}

/// Where a row lands, read from the first and the last anchor of the list
/// its diff leaves.
proof fn lemma_lands(
    held: Seq<HeldRow>,
    batch: Seq<ListDiff>,
    rows: Seq<CarriedRow>,
    moved: Seq<KeyMove>,
    i: int,
    before: Seq<u64>,
    after: Seq<u64>,
    first: Option<usize>,
    last: Option<usize>,
    p: int,
)
    requires
        0 <= i < rows.len(),
        spec_list_after(held, batch, rows, rows[i].diff as int) == Some(before),
        spec_list_after(held, batch, rows, rows[i].diff + 1) == Some(after),
        p == spec_place(before, batch[rows[i].diff as int], rows, i),
        0 <= p < after.len(),
        spec_first(held, moved, after, first),
        spec_last(held, moved, after, last),
    ensures
        spec_lands_last(held, batch, rows, moved, i) == ((first is Some && first->0 < p) && !(
        last is Some && last->0 > p)),
{
    if exists|q: int|
        0 <= q < p && q < after.len() && spec_anchor(held, moved, #[trigger] after[q]) {
        let q = choose|q: int|
            0 <= q < p && q < after.len() && spec_anchor(held, moved, #[trigger] after[q]);
    }
    if exists|q: int| p < q < after.len() && spec_anchor(held, moved, #[trigger] after[q]) {
        let q = choose|q: int| p < q < after.len() && spec_anchor(held, moved, #[trigger] after[q]);
    }
}

/// The places collected are the rows heard.
proof fn lemma_collected(
    held: Seq<HeldRow>,
    batch: Seq<ListDiff>,
    rows: Seq<CarriedRow>,
    moved: Seq<KeyMove>,
    flags: Seq<bool>,
    heard: Seq<usize>,
)
    requires
        flags.len() == rows.len(),
        forall|x: int|
            0 <= x < rows.len() ==> #[trigger] flags[x] == spec_new_message(
                held,
                batch,
                rows,
                moved,
                x,
            ),
        forall|i: usize|
            #![trigger heard.contains(i)]
            heard.contains(i) <==> (i < flags.len() && flags[i as int]),
    ensures
        forall|i: usize|
            #![trigger heard.contains(i)]
            heard.contains(i) <==> spec_new_message(held, batch, rows, moved, i as int),
{
    assert forall|i: usize|
        #![trigger heard.contains(i)]
        heard.contains(i) <==> spec_new_message(held, batch, rows, moved, i as int) by {}
}

/// AN-9 for a batch of one message of another user, of a key not held,
/// over held rows of distinct keys and no key moves: the literal clause of
/// `new_messages`.
proof fn lemma_an9_single(
    held: Seq<HeldRow>,
    batch: Seq<ListDiff>,
    rows: Seq<CarriedRow>,
    moved: Seq<KeyMove>,
)
    requires
        batch.len() == 1,
        rows.len() == 1,
        rows[0].diff == 0,
        spec_others_message(rows[0]),
        moved.len() == 0,
        forall|h: int| 0 <= h < held.len() ==> (#[trigger] held[h]).key != rows[0].key,
        forall|a: int, b: int|
            0 <= a < b < held.len() ==> (#[trigger] held[a]).key != (#[trigger] held[b]).key,
    ensures
        batch[0] is PushBack ==> (spec_new_message(held, batch, rows, moved, 0) <==> exists|h: int|
            0 <= h < held.len() && spec_is_anchor(#[trigger] held[h])),
        batch[0] matches ListDiff::Insert { index } ==> (index <= held.len() ==> (spec_new_message(
            held,
            batch,
            rows,
            moved,
            0,
        ) <==> (exists|h: int| 0 <= h < index && spec_is_anchor(#[trigger] held[h])) && (forall|
            h: int,
        |
            index <= h < held.len() ==> !spec_is_anchor(#[trigger] held[h])))),
        batch[0] is PushFront ==> !spec_new_message(held, batch, rows, moved, 0),
{
    let key = rows[0].key;
    let keys = spec_list_after(held, batch, rows, 0)->0;
    assert(spec_carried_keys(rows, 0, 0) =~= Seq::<u64>::empty());
    assert(spec_carried_keys(rows, 0, 1) =~= seq![key]);
    assert forall|j: int| 0 <= j < held.len() implies spec_anchor(held, moved, #[trigger] keys[j])
        == spec_is_anchor(held[j]) by {
        assert(keys[j] == held[j].key);
        if spec_anchor(held, moved, keys[j]) {
            let h = choose|h: int|
                0 <= h < held.len() && (#[trigger] held[h]).key == keys[j] && spec_is_anchor(
                    held[h],
                );
            if h < j {
                assert(held[h].key != held[j].key);
            }
            if h > j {
                assert(held[j].key != held[h].key);
            }
        }
        if spec_is_anchor(held[j]) {
            assert(spec_held_anchor(held, keys[j]));
        }
    }
    match batch[0] {
        ListDiff::PushBack => {
            let after = spec_list_after(held, batch, rows, 1)->0;
            assert(after =~= keys + seq![key]);
            let p = held.len() as int;
            if exists|h: int| 0 <= h < held.len() && spec_is_anchor(#[trigger] held[h]) {
                let h = choose|h: int| 0 <= h < held.len() && spec_is_anchor(#[trigger] held[h]);
                assert(after[h] == keys[h]);
                assert(spec_anchor(held, moved, after[h]));
                assert(spec_lands_last(held, batch, rows, moved, 0));
            }
            if spec_new_message(held, batch, rows, moved, 0) {
                let q = choose|q: int|
                    0 <= q < p && q < after.len() && spec_anchor(held, moved, #[trigger] after[q]);
                assert(after[q] == keys[q]);
                assert(spec_is_anchor(held[q]));
            }
        },
        ListDiff::Insert { index } => {
            if index <= held.len() {
                let after = spec_list_after(held, batch, rows, 1)->0;
                let p = index as int;
                assert(after =~= keys.subrange(0, p) + seq![key] + keys.subrange(
                    p,
                    keys.len() as int,
                ));
                let some_before = exists|h: int| 0 <= h < p && spec_is_anchor(#[trigger] held[h]);
                let none_from = forall|h: int|
                    p <= h < held.len() ==> !spec_is_anchor(#[trigger] held[h]);
                let anchor_before = exists|q: int|
                    0 <= q < p && q < after.len() && spec_anchor(held, moved, #[trigger] after[q]);
                let anchor_after = exists|q: int|
                    p < q < after.len() && spec_anchor(held, moved, #[trigger] after[q]);
                if some_before {
                    let h = choose|h: int| 0 <= h < p && spec_is_anchor(#[trigger] held[h]);
                    assert(after[h] == keys[h]);
                    assert(spec_anchor(held, moved, after[h]));
                }
                if anchor_before {
                    let q = choose|q: int|
                        0 <= q < p && q < after.len() && spec_anchor(
                            held,
                            moved,
                            #[trigger] after[q],
                        );
                    assert(after[q] == keys[q]);
                    assert(spec_is_anchor(held[q]));
                }
                if !none_from {
                    let h = choose|h: int|
                        p <= h < held.len() && spec_is_anchor(#[trigger] held[h]);
                    assert(after[h + 1] == keys[h]);
                    assert(spec_anchor(held, moved, after[h + 1]));
                }
                if anchor_after {
                    let q = choose|q: int|
                        p < q < after.len() && spec_anchor(held, moved, #[trigger] after[q]);
                    assert(after[q] == keys[q - 1]);
                    assert(spec_is_anchor(held[q - 1]));
                }
                assert(spec_lands_last(held, batch, rows, moved, 0) == (anchor_before
                    && !anchor_after));
            }
        },
        ListDiff::PushFront => {
            assert(spec_place(keys, batch[0], rows, 0) == 0);
        },
        _ => {},
    }
}

/// A held anchor's key stands for an anchor.
proof fn lemma_anchor_at(held: Seq<HeldRow>, moved: Seq<KeyMove>, j: int)
    requires
        0 <= j < held.len(),
        spec_is_anchor(held[j]),
    ensures
        spec_anchor(held, moved, held[j].key),
{
}

/// The new key of a key move from a held anchor's key stands for an anchor.
proof fn lemma_anchor_moved(held: Seq<HeldRow>, moved: Seq<KeyMove>, j: int, m: int)
    requires
        0 <= j < held.len(),
        0 <= m < moved.len(),
        spec_is_anchor(held[j]),
        held[j].key == moved[m].from,
    ensures
        spec_anchor(held, moved, moved[m].to),
{
}

/// The replay starts from the keys held.
proof fn lemma_start(
    held: Seq<HeldRow>,
    batch: Seq<ListDiff>,
    rows: Seq<CarriedRow>,
    keys: Seq<u64>,
)
    requires
        keys.len() == held.len(),
        forall|j: int| 0 <= j < held.len() ==> keys[j] == (#[trigger] held[j]).key,
    ensures
        spec_list_after(held, batch, rows, 0) == Some(keys),
{
}

/// One step of the replay.
proof fn lemma_step(
    held: Seq<HeldRow>,
    batch: Seq<ListDiff>,
    rows: Seq<CarriedRow>,
    n: int,
    list: Seq<u64>,
    carried: Seq<u64>,
    next: Seq<u64>,
)
    requires
        0 <= n < batch.len(),
        spec_list_after(held, batch, rows, n) == Some(list),
        spec_carried_keys(rows, n, rows.len() as int) =~= carried,
        spec_apply(list, batch[n], carried) is Some,
        spec_apply(list, batch[n], carried)->0 =~= next,
    ensures
        spec_list_after(held, batch, rows, n + 1) == Some(next),
{
}

/// A row heard, from the facts that make it so.
proof fn lemma_heard_by(
    held: Seq<HeldRow>,
    batch: Seq<ListDiff>,
    rows: Seq<CarriedRow>,
    moved: Seq<KeyMove>,
    i: int,
    before: Seq<u64>,
    after: Seq<u64>,
    w: int,
)
    requires
        0 <= i < rows.len(),
        held.len() > 0,
        !spec_replaced(batch),
        rows[i].diff < batch.len(),
        spec_adds(batch[rows[i].diff as int]),
        !spec_known(held, moved, rows, i),
        spec_others_message(rows[i]),
        spec_list_after(held, batch, rows, rows[i].diff as int) == Some(before),
        spec_list_after(held, batch, rows, rows[i].diff + 1) == Some(after),
        0 <= w < spec_place(before, batch[rows[i].diff as int], rows, i),
        w < after.len(),
        spec_anchor(held, moved, after[w]),
        forall|q: int|
            spec_place(before, batch[rows[i].diff as int], rows, i) < q < after.len()
                ==> !spec_anchor(held, moved, #[trigger] after[q]),
    ensures
        spec_new_message(held, batch, rows, moved, i),
{
}

/// A row with no anchor before its place is not heard.
proof fn lemma_not_heard_before(
    held: Seq<HeldRow>,
    batch: Seq<ListDiff>,
    rows: Seq<CarriedRow>,
    moved: Seq<KeyMove>,
    i: int,
    before: Seq<u64>,
    after: Seq<u64>,
)
    requires
        0 <= i < rows.len(),
        spec_list_after(held, batch, rows, rows[i].diff as int) == Some(before),
        spec_list_after(held, batch, rows, rows[i].diff + 1) == Some(after),
        forall|q: int|
            0 <= q < spec_place(before, batch[rows[i].diff as int], rows, i) && q < after.len()
                ==> !spec_anchor(held, moved, #[trigger] after[q]),
    ensures
        !spec_new_message(held, batch, rows, moved, i),
{
}

/// A row with an anchor after its place is not heard.
proof fn lemma_not_heard_after(
    held: Seq<HeldRow>,
    batch: Seq<ListDiff>,
    rows: Seq<CarriedRow>,
    moved: Seq<KeyMove>,
    i: int,
    before: Seq<u64>,
    after: Seq<u64>,
    w: int,
)
    requires
        0 <= i < rows.len(),
        spec_list_after(held, batch, rows, rows[i].diff as int) == Some(before),
        spec_list_after(held, batch, rows, rows[i].diff + 1) == Some(after),
        spec_place(before, batch[rows[i].diff as int], rows, i) < w < after.len(),
        spec_anchor(held, moved, after[w]),
    ensures
        !spec_new_message(held, batch, rows, moved, i),
{
}

proof fn lemma_an9_v01()
    ensures
        spec_new_message(
            seq![an9_event(1)],
            seq![ListDiff::PushBack],
            seq![an9_message(0, 9)],
            seq![],
            0,
        ),
{
    let h = seq![an9_event(1)];
    let b = seq![ListDiff::PushBack];
    let r = seq![an9_message(0, 9)];
    let m: Seq<KeyMove> = seq![];
    reveal_with_fuel(spec_carried_keys, 5);
    lemma_start(h, b, r, seq![1u64]);
    lemma_step(h, b, r, 0, seq![1u64], seq![9u64], seq![1u64, 9]);
    lemma_anchor_at(h, m, 0);
    lemma_heard_by(h, b, r, m, 0, seq![1u64], seq![1u64, 9], 0);
}

proof fn lemma_an9_v02()
    ensures
        spec_new_message(
            seq![an9_event(1)],
            seq![ListDiff::Append { count: 2 }],
            seq![an9_message(0, 9), an9_message(0, 10)],
            seq![],
            0,
        ),
        spec_new_message(
            seq![an9_event(1)],
            seq![ListDiff::Append { count: 2 }],
            seq![an9_message(0, 9), an9_message(0, 10)],
            seq![],
            1,
        ),
{
    let h = seq![an9_event(1)];
    let b = seq![ListDiff::Append { count: 2 }];
    let r = seq![an9_message(0, 9), an9_message(0, 10)];
    let m: Seq<KeyMove> = seq![];
    reveal_with_fuel(spec_carried_keys, 5);
    lemma_start(h, b, r, seq![1u64]);
    lemma_step(h, b, r, 0, seq![1u64], seq![9u64, 10], seq![1u64, 9, 10]);
    lemma_anchor_at(h, m, 0);
    lemma_heard_by(h, b, r, m, 0, seq![1u64], seq![1u64, 9, 10], 0);
    lemma_heard_by(h, b, r, m, 1, seq![1u64], seq![1u64, 9, 10], 0);
}

proof fn lemma_an9_v04()
    ensures
        spec_new_message(
            seq![an9_event(1), an9_echo(2)],
            seq![ListDiff::Insert { index: 1 }],
            seq![an9_message(0, 9)],
            seq![],
            0,
        ),
{
    let h = seq![an9_event(1), an9_echo(2)];
    let b = seq![ListDiff::Insert { index: 1 }];
    let r = seq![an9_message(0, 9)];
    let m: Seq<KeyMove> = seq![];
    reveal_with_fuel(spec_carried_keys, 5);
    lemma_start(h, b, r, seq![1u64, 2]);
    lemma_step(h, b, r, 0, seq![1u64, 2], seq![9u64], seq![1u64, 9, 2]);
    lemma_anchor_at(h, m, 0);
    lemma_heard_by(h, b, r, m, 0, seq![1u64, 2], seq![1u64, 9, 2], 0);
}

proof fn lemma_an9_v05()
    ensures
        spec_new_message(
            seq![an9_event(1), an9_virtual(3, RowDivider::Day), an9_echo(2)],
            seq![ListDiff::Insert { index: 1 }],
            seq![an9_message(0, 9)],
            seq![],
            0,
        ),
{
    let h = seq![an9_event(1), an9_virtual(3, RowDivider::Day), an9_echo(2)];
    let b = seq![ListDiff::Insert { index: 1 }];
    let r = seq![an9_message(0, 9)];
    let m: Seq<KeyMove> = seq![];
    reveal_with_fuel(spec_carried_keys, 5);
    lemma_start(h, b, r, seq![1u64, 3, 2]);
    lemma_step(h, b, r, 0, seq![1u64, 3, 2], seq![9u64], seq![1u64, 9, 3, 2]);
    lemma_anchor_at(h, m, 0);
    lemma_heard_by(h, b, r, m, 0, seq![1u64, 3, 2], seq![1u64, 9, 3, 2], 0);
}

proof fn lemma_an9_v06()
    ensures
        spec_new_message(
            seq![an9_event(1), an9_virtual(6, RowDivider::ReadMarker)],
            seq![ListDiff::Insert { index: 1 }],
            seq![an9_message(0, 9)],
            seq![],
            0,
        ),
{
    let h = seq![an9_event(1), an9_virtual(6, RowDivider::ReadMarker)];
    let b = seq![ListDiff::Insert { index: 1 }];
    let r = seq![an9_message(0, 9)];
    let m: Seq<KeyMove> = seq![];
    reveal_with_fuel(spec_carried_keys, 5);
    lemma_start(h, b, r, seq![1u64, 6]);
    lemma_step(h, b, r, 0, seq![1u64, 6], seq![9u64], seq![1u64, 9, 6]);
    lemma_anchor_at(h, m, 0);
    lemma_heard_by(h, b, r, m, 0, seq![1u64, 6], seq![1u64, 9, 6], 0);
}

proof fn lemma_an9_v07()
    ensures
        !spec_new_message(
            seq![an9_event(1), an9_echo(2)],
            seq![ListDiff::Insert { index: 0 }],
            seq![an9_message(0, 9)],
            seq![],
            0,
        ),
{
    let h = seq![an9_event(1), an9_echo(2)];
    let b = seq![ListDiff::Insert { index: 0 }];
    let r = seq![an9_message(0, 9)];
    let m: Seq<KeyMove> = seq![];
    reveal_with_fuel(spec_carried_keys, 5);
    lemma_start(h, b, r, seq![1u64, 2]);
    lemma_step(h, b, r, 0, seq![1u64, 2], seq![9u64], seq![9u64, 1, 2]);
    lemma_not_heard_before(h, b, r, m, 0, seq![1u64, 2], seq![9u64, 1, 2]);
}

proof fn lemma_an9_v08()
    ensures
        !spec_new_message(
            seq![an9_event(1)],
            seq![ListDiff::PushFront],
            seq![an9_message(0, 9)],
            seq![],
            0,
        ),
{
    let h = seq![an9_event(1)];
    let b = seq![ListDiff::PushFront];
    let r = seq![an9_message(0, 9)];
    let m: Seq<KeyMove> = seq![];
    reveal_with_fuel(spec_carried_keys, 5);
    lemma_start(h, b, r, seq![1u64]);
    lemma_step(h, b, r, 0, seq![1u64], seq![9u64], seq![9u64, 1]);
    lemma_not_heard_before(h, b, r, m, 0, seq![1u64], seq![9u64, 1]);
}

proof fn lemma_an9_v09()
    ensures
        !spec_new_message(
            seq![an9_event(1), an9_event(5)],
            seq![ListDiff::Insert { index: 1 }],
            seq![an9_message(0, 9)],
            seq![],
            0,
        ),
{
    let h = seq![an9_event(1), an9_event(5)];
    let b = seq![ListDiff::Insert { index: 1 }];
    let r = seq![an9_message(0, 9)];
    let m: Seq<KeyMove> = seq![];
    reveal_with_fuel(spec_carried_keys, 5);
    lemma_start(h, b, r, seq![1u64, 5]);
    lemma_step(h, b, r, 0, seq![1u64, 5], seq![9u64], seq![1u64, 9, 5]);
    lemma_anchor_at(h, m, 1);
    lemma_not_heard_after(h, b, r, m, 0, seq![1u64, 5], seq![1u64, 9, 5], 2);
}

proof fn lemma_an9_v10()
    ensures
        !spec_new_message(
            seq![an9_virtual(3, RowDivider::Day), an9_echo(2)],
            seq![
                ListDiff::Insert { index: 0 },
                ListDiff::Insert { index: 1 },
                ListDiff::Insert { index: 2 },
            ],
            seq![an9_message(0, 9), an9_message(1, 10), an9_message(2, 11)],
            seq![],
            1,
        ),
        !spec_new_message(
            seq![an9_virtual(3, RowDivider::Day), an9_echo(2)],
            seq![
                ListDiff::Insert { index: 0 },
                ListDiff::Insert { index: 1 },
                ListDiff::Insert { index: 2 },
            ],
            seq![an9_message(0, 9), an9_message(1, 10), an9_message(2, 11)],
            seq![],
            2,
        ),
{
    let h = seq![an9_virtual(3, RowDivider::Day), an9_echo(2)];
    let b = seq![
        ListDiff::Insert { index: 0 },
        ListDiff::Insert { index: 1 },
        ListDiff::Insert { index: 2 },
    ];
    let r = seq![an9_message(0, 9), an9_message(1, 10), an9_message(2, 11)];
    let m: Seq<KeyMove> = seq![];
    if spec_new_message(h, b, r, m, 1) {
        lemma_heard_has_anchor(h, b, r, m, 1);
    }
    if spec_new_message(h, b, r, m, 2) {
        lemma_heard_has_anchor(h, b, r, m, 2);
    }
}

proof fn lemma_an9_v12()
    ensures
        !spec_new_message(
            seq![an9_virtual(3, RowDivider::Day), an9_echo(2)],
            seq![ListDiff::PushFront],
            seq![an9_message(0, 9)],
            seq![],
            0,
        ),
{
    let h = seq![an9_virtual(3, RowDivider::Day), an9_echo(2)];
    let b = seq![ListDiff::PushFront];
    let r = seq![an9_message(0, 9)];
    let m: Seq<KeyMove> = seq![];
    if spec_new_message(h, b, r, m, 0) {
        lemma_heard_has_anchor(h, b, r, m, 0);
    }
}

proof fn lemma_an9_v13()
    ensures
        spec_new_message(
            seq![an9_virtual(4, RowDivider::Start)],
            seq![ListDiff::PushBack],
            seq![an9_message(0, 9)],
            seq![],
            0,
        ),
{
    let h = seq![an9_virtual(4, RowDivider::Start)];
    let b = seq![ListDiff::PushBack];
    let r = seq![an9_message(0, 9)];
    let m: Seq<KeyMove> = seq![];
    reveal_with_fuel(spec_carried_keys, 5);
    lemma_start(h, b, r, seq![4u64]);
    lemma_step(h, b, r, 0, seq![4u64], seq![9u64], seq![4u64, 9]);
    lemma_anchor_at(h, m, 0);
    lemma_heard_by(h, b, r, m, 0, seq![4u64], seq![4u64, 9], 0);
}

proof fn lemma_an9_v14()
    ensures
        spec_new_message(
            seq![an9_virtual(4, RowDivider::Start), an9_echo(2)],
            seq![ListDiff::Insert { index: 1 }],
            seq![an9_message(0, 9)],
            seq![],
            0,
        ),
{
    let h = seq![an9_virtual(4, RowDivider::Start), an9_echo(2)];
    let b = seq![ListDiff::Insert { index: 1 }];
    let r = seq![an9_message(0, 9)];
    let m: Seq<KeyMove> = seq![];
    reveal_with_fuel(spec_carried_keys, 5);
    lemma_start(h, b, r, seq![4u64, 2]);
    lemma_step(h, b, r, 0, seq![4u64, 2], seq![9u64], seq![4u64, 9, 2]);
    lemma_anchor_at(h, m, 0);
    lemma_heard_by(h, b, r, m, 0, seq![4u64, 2], seq![4u64, 9, 2], 0);
}

proof fn lemma_an9_v15()
    ensures
        !spec_new_message(
            seq![an9_event(1), an9_event(5)],
            seq![ListDiff::Remove { index: 1 }, ListDiff::PushBack, ListDiff::PushBack],
            seq![an9_message(1, 5), an9_message(2, 9)],
            seq![],
            0,
        ),
        spec_new_message(
            seq![an9_event(1), an9_event(5)],
            seq![ListDiff::Remove { index: 1 }, ListDiff::PushBack, ListDiff::PushBack],
            seq![an9_message(1, 5), an9_message(2, 9)],
            seq![],
            1,
        ),
{
    let h = seq![an9_event(1), an9_event(5)];
    let b = seq![ListDiff::Remove { index: 1 }, ListDiff::PushBack, ListDiff::PushBack];
    let r = seq![an9_message(1, 5), an9_message(2, 9)];
    let m: Seq<KeyMove> = seq![];
    reveal_with_fuel(spec_carried_keys, 5);
    lemma_start(h, b, r, seq![1u64, 5]);
    lemma_step(h, b, r, 0, seq![1u64, 5], seq![], seq![1u64]);
    lemma_step(h, b, r, 1, seq![1u64], seq![5u64], seq![1u64, 5]);
    lemma_step(h, b, r, 2, seq![1u64, 5], seq![9u64], seq![1u64, 5, 9]);
    lemma_anchor_at(h, m, 0);
    lemma_heard_by(h, b, r, m, 1, seq![1u64, 5], seq![1u64, 5, 9], 0);
}

proof fn lemma_an9_v17()
    ensures
        !spec_new_message(
            seq![an9_event(5)],
            seq![ListDiff::Remove { index: 0 }, ListDiff::PushBack, ListDiff::PushBack],
            seq![an9_message(1, 9), an9_message(2, 5)],
            seq![],
            0,
        ),
{
    let h = seq![an9_event(5)];
    let b = seq![ListDiff::Remove { index: 0 }, ListDiff::PushBack, ListDiff::PushBack];
    let r = seq![an9_message(1, 9), an9_message(2, 5)];
    let m: Seq<KeyMove> = seq![];
    reveal_with_fuel(spec_carried_keys, 5);
    lemma_start(h, b, r, seq![5u64]);
    lemma_step(h, b, r, 0, seq![5u64], seq![], seq![]);
    lemma_step(h, b, r, 1, seq![], seq![9u64], seq![9u64]);
    lemma_not_heard_before(h, b, r, m, 0, seq![], seq![9u64]);
}

proof fn lemma_an9_v18()
    ensures
        !spec_new_message(
            seq![an9_virtual(3, RowDivider::Day), an9_event(5)],
            seq![ListDiff::Remove { index: 1 }, ListDiff::PushFront, ListDiff::Insert { index: 1 }],
            seq![an9_message(1, 9), an9_message(2, 5)],
            seq![],
            0,
        ),
{
    let h = seq![an9_virtual(3, RowDivider::Day), an9_event(5)];
    let b = seq![ListDiff::Remove { index: 1 }, ListDiff::PushFront, ListDiff::Insert { index: 1 }];
    let r = seq![an9_message(1, 9), an9_message(2, 5)];
    let m: Seq<KeyMove> = seq![];
    reveal_with_fuel(spec_carried_keys, 5);
    lemma_start(h, b, r, seq![3u64, 5]);
    lemma_step(h, b, r, 0, seq![3u64, 5], seq![], seq![3u64]);
    lemma_step(h, b, r, 1, seq![3u64], seq![9u64], seq![9u64, 3]);
    lemma_not_heard_before(h, b, r, m, 0, seq![3u64], seq![9u64, 3]);
}

proof fn lemma_an9_v19()
    ensures
        spec_new_message(
            seq![an9_event(1), an9_event(5)],
            seq![
                ListDiff::Remove { index: 0 },
                ListDiff::Remove { index: 0 },
                ListDiff::PushBack,
                ListDiff::PushBack,
                ListDiff::PushBack,
            ],
            seq![an9_message(2, 1), an9_message(3, 5), an9_message(4, 9)],
            seq![],
            2,
        ),
{
    let h = seq![an9_event(1), an9_event(5)];
    let b = seq![
        ListDiff::Remove { index: 0 },
        ListDiff::Remove { index: 0 },
        ListDiff::PushBack,
        ListDiff::PushBack,
        ListDiff::PushBack,
    ];
    let r = seq![an9_message(2, 1), an9_message(3, 5), an9_message(4, 9)];
    let m: Seq<KeyMove> = seq![];
    reveal_with_fuel(spec_carried_keys, 5);
    lemma_start(h, b, r, seq![1u64, 5]);
    lemma_step(h, b, r, 0, seq![1u64, 5], seq![], seq![5u64]);
    lemma_step(h, b, r, 1, seq![5u64], seq![], seq![]);
    lemma_step(h, b, r, 2, seq![], seq![1u64], seq![1u64]);
    lemma_step(h, b, r, 3, seq![1u64], seq![5u64], seq![1u64, 5]);
    lemma_step(h, b, r, 4, seq![1u64, 5], seq![9u64], seq![1u64, 5, 9]);
    lemma_anchor_at(h, m, 0);
    lemma_heard_by(h, b, r, m, 2, seq![1u64, 5], seq![1u64, 5, 9], 0);
}

proof fn lemma_an9_v20()
    ensures
        spec_new_message(
            seq![an9_event(1), an9_event(5)],
            seq![ListDiff::Set { index: 1 }, ListDiff::PushBack],
            seq![an9_message(0, 5), an9_message(1, 9)],
            seq![],
            1,
        ),
{
    let h = seq![an9_event(1), an9_event(5)];
    let b = seq![ListDiff::Set { index: 1 }, ListDiff::PushBack];
    let r = seq![an9_message(0, 5), an9_message(1, 9)];
    let m: Seq<KeyMove> = seq![];
    reveal_with_fuel(spec_carried_keys, 5);
    lemma_start(h, b, r, seq![1u64, 5]);
    lemma_step(h, b, r, 0, seq![1u64, 5], seq![5u64], seq![1u64, 5]);
    lemma_step(h, b, r, 1, seq![1u64, 5], seq![9u64], seq![1u64, 5, 9]);
    lemma_anchor_at(h, m, 0);
    lemma_heard_by(h, b, r, m, 1, seq![1u64, 5], seq![1u64, 5, 9], 0);
}

proof fn lemma_an9_v21()
    ensures
        spec_new_message(
            seq![an9_event(1)],
            seq![ListDiff::Remove { index: 0 }, ListDiff::Append { count: 2 }],
            seq![an9_message(1, 1), an9_message(1, 9)],
            seq![],
            1,
        ),
{
    let h = seq![an9_event(1)];
    let b = seq![ListDiff::Remove { index: 0 }, ListDiff::Append { count: 2 }];
    let r = seq![an9_message(1, 1), an9_message(1, 9)];
    let m: Seq<KeyMove> = seq![];
    reveal_with_fuel(spec_carried_keys, 5);
    lemma_start(h, b, r, seq![1u64]);
    lemma_step(h, b, r, 0, seq![1u64], seq![], seq![]);
    lemma_step(h, b, r, 1, seq![], seq![1u64, 9], seq![1u64, 9]);
    lemma_anchor_at(h, m, 0);
    lemma_heard_by(h, b, r, m, 1, seq![], seq![1u64, 9], 0);
}

proof fn lemma_an9_v22()
    ensures
        spec_new_message(
            seq![an9_event(1), an9_event(5)],
            seq![ListDiff::Remove { index: 1 }, ListDiff::PushBack, ListDiff::PushBack],
            seq![an9_message(1, 9), an9_message(2, 5)],
            seq![],
            0,
        ),
{
    let h = seq![an9_event(1), an9_event(5)];
    let b = seq![ListDiff::Remove { index: 1 }, ListDiff::PushBack, ListDiff::PushBack];
    let r = seq![an9_message(1, 9), an9_message(2, 5)];
    let m: Seq<KeyMove> = seq![];
    reveal_with_fuel(spec_carried_keys, 5);
    lemma_start(h, b, r, seq![1u64, 5]);
    lemma_step(h, b, r, 0, seq![1u64, 5], seq![], seq![1u64]);
    lemma_step(h, b, r, 1, seq![1u64], seq![9u64], seq![1u64, 9]);
    lemma_anchor_at(h, m, 0);
    lemma_heard_by(h, b, r, m, 0, seq![1u64], seq![1u64, 9], 0);
}

proof fn lemma_an9_v23()
    ensures
        spec_new_message(
            seq![an9_event(1)],
            seq![
                ListDiff::PushBack,
                ListDiff::Remove { index: 1 },
                ListDiff::PushBack,
                ListDiff::PushBack,
            ],
            seq![an9_message(0, 9), an9_message(2, 9), an9_message(3, 10)],
            seq![],
            0,
        ),
        !spec_new_message(
            seq![an9_event(1)],
            seq![
                ListDiff::PushBack,
                ListDiff::Remove { index: 1 },
                ListDiff::PushBack,
                ListDiff::PushBack,
            ],
            seq![an9_message(0, 9), an9_message(2, 9), an9_message(3, 10)],
            seq![],
            1,
        ),
        spec_new_message(
            seq![an9_event(1)],
            seq![
                ListDiff::PushBack,
                ListDiff::Remove { index: 1 },
                ListDiff::PushBack,
                ListDiff::PushBack,
            ],
            seq![an9_message(0, 9), an9_message(2, 9), an9_message(3, 10)],
            seq![],
            2,
        ),
{
    let h = seq![an9_event(1)];
    let b = seq![
        ListDiff::PushBack,
        ListDiff::Remove { index: 1 },
        ListDiff::PushBack,
        ListDiff::PushBack,
    ];
    let r = seq![an9_message(0, 9), an9_message(2, 9), an9_message(3, 10)];
    let m: Seq<KeyMove> = seq![];
    reveal_with_fuel(spec_carried_keys, 5);
    lemma_start(h, b, r, seq![1u64]);
    lemma_step(h, b, r, 0, seq![1u64], seq![9u64], seq![1u64, 9]);
    lemma_step(h, b, r, 1, seq![1u64, 9], seq![], seq![1u64]);
    lemma_step(h, b, r, 2, seq![1u64], seq![9u64], seq![1u64, 9]);
    lemma_step(h, b, r, 3, seq![1u64, 9], seq![10u64], seq![1u64, 9, 10]);
    lemma_anchor_at(h, m, 0);
    lemma_heard_by(h, b, r, m, 0, seq![1u64], seq![1u64, 9], 0);
    lemma_heard_by(h, b, r, m, 2, seq![1u64, 9], seq![1u64, 9, 10], 0);
}

proof fn lemma_an9_v26()
    ensures
        !spec_new_message(
            seq![an9_event(1)],
            seq![ListDiff::PushBack],
            seq![an9_message(0, 9)],
            seq![KeyMove { from: 7, to: 9 }],
            0,
        ),
{
    let r = seq![an9_message(0, 9)];
    let m = seq![KeyMove { from: 7, to: 9 }];
    assert(m[0].to == r[0].key);
}

proof fn lemma_an9_v27()
    ensures
        spec_new_message(
            seq![an9_event(5)],
            seq![ListDiff::Remove { index: 0 }, ListDiff::PushBack, ListDiff::PushBack],
            seq![an9_message(1, 8), an9_message(2, 9)],
            seq![KeyMove { from: 5, to: 8 }],
            1,
        ),
{
    let h = seq![an9_event(5)];
    let b = seq![ListDiff::Remove { index: 0 }, ListDiff::PushBack, ListDiff::PushBack];
    let r = seq![an9_message(1, 8), an9_message(2, 9)];
    let m = seq![KeyMove { from: 5, to: 8 }];
    reveal_with_fuel(spec_carried_keys, 5);
    lemma_start(h, b, r, seq![5u64]);
    lemma_step(h, b, r, 0, seq![5u64], seq![], seq![]);
    lemma_step(h, b, r, 1, seq![], seq![8u64], seq![8u64]);
    lemma_step(h, b, r, 2, seq![8u64], seq![9u64], seq![8u64, 9]);
    lemma_anchor_moved(h, m, 0, 0);
    lemma_heard_by(h, b, r, m, 1, seq![8u64], seq![8u64, 9], 0);
}

proof fn lemma_an9_v28()
    ensures
        !spec_new_message(
            seq![an9_virtual(3, RowDivider::Day)],
            seq![ListDiff::Remove { index: 0 }, ListDiff::PushBack, ListDiff::PushBack],
            seq![an9_message(1, 8), an9_message(2, 9)],
            seq![KeyMove { from: 3, to: 8 }],
            1,
        ),
{
    let h = seq![an9_virtual(3, RowDivider::Day)];
    let b = seq![ListDiff::Remove { index: 0 }, ListDiff::PushBack, ListDiff::PushBack];
    let r = seq![an9_message(1, 8), an9_message(2, 9)];
    let m = seq![KeyMove { from: 3, to: 8 }];
    if spec_new_message(h, b, r, m, 1) {
        lemma_heard_has_anchor(h, b, r, m, 1);
    }
}

proof fn lemma_an9_v29()
    ensures
        !spec_new_message(
            seq![an9_event(5)],
            seq![
                ListDiff::Remove { index: 0 },
                ListDiff::PushBack,
                ListDiff::Remove { index: 0 },
                ListDiff::PushBack,
                ListDiff::PushBack,
            ],
            seq![an9_message(1, 8), an9_message(3, 10), an9_message(4, 9)],
            seq![KeyMove { from: 5, to: 8 }, KeyMove { from: 8, to: 10 }],
            2,
        ),
{
    let h = seq![an9_event(5)];
    let b = seq![
        ListDiff::Remove { index: 0 },
        ListDiff::PushBack,
        ListDiff::Remove { index: 0 },
        ListDiff::PushBack,
        ListDiff::PushBack,
    ];
    let r = seq![an9_message(1, 8), an9_message(3, 10), an9_message(4, 9)];
    let m = seq![KeyMove { from: 5, to: 8 }, KeyMove { from: 8, to: 10 }];
    reveal_with_fuel(spec_carried_keys, 5);
    lemma_start(h, b, r, seq![5u64]);
    lemma_step(h, b, r, 0, seq![5u64], seq![], seq![]);
    lemma_step(h, b, r, 1, seq![], seq![8u64], seq![8u64]);
    lemma_step(h, b, r, 2, seq![8u64], seq![], seq![]);
    lemma_step(h, b, r, 3, seq![], seq![10u64], seq![10u64]);
    lemma_step(h, b, r, 4, seq![10u64], seq![9u64], seq![10u64, 9]);
    lemma_not_heard_before(h, b, r, m, 2, seq![10u64], seq![10u64, 9]);
}

proof fn lemma_an9_v33()
    ensures
        !spec_new_message(
            seq![an9_event(1)],
            seq![ListDiff::Insert { index: 5 }],
            seq![an9_message(0, 9)],
            seq![],
            0,
        ),
{
    let h = seq![an9_event(1)];
    let b = seq![ListDiff::Insert { index: 5 }];
    let r = seq![an9_message(0, 9)];
    lemma_start(h, b, r, seq![1u64]);
    assert(spec_list_after(h, b, r, 1) is None);
}

proof fn lemma_an9_v34()
    ensures
        !spec_new_message(
            seq![an9_event(1)],
            seq![ListDiff::Remove { index: 5 }, ListDiff::PushBack],
            seq![an9_message(1, 9)],
            seq![],
            0,
        ),
{
    let h = seq![an9_event(1)];
    let b = seq![ListDiff::Remove { index: 5 }, ListDiff::PushBack];
    let r = seq![an9_message(1, 9)];
    lemma_start(h, b, r, seq![1u64]);
    assert(spec_list_after(h, b, r, 1) is None);
    assert(spec_list_after(h, b, r, 2) is None);
}

proof fn lemma_an9_v35()
    ensures
        !spec_new_message(
            seq![an9_event(1)],
            seq![ListDiff::Set { index: 5 }, ListDiff::PushBack],
            seq![an9_message(1, 9)],
            seq![],
            0,
        ),
{
    let h = seq![an9_event(1)];
    let b = seq![ListDiff::Set { index: 5 }, ListDiff::PushBack];
    let r = seq![an9_message(1, 9)];
    lemma_start(h, b, r, seq![1u64]);
    assert(spec_list_after(h, b, r, 1) is None);
    assert(spec_list_after(h, b, r, 2) is None);
}

proof fn lemma_an9_v36()
    ensures
        !spec_new_message(
            seq![an9_event(1)],
            seq![ListDiff::Remove { index: 0 }, ListDiff::PushBack],
            seq![an9_message(1, 9)],
            seq![],
            0,
        ),
{
    let h = seq![an9_event(1)];
    let b = seq![ListDiff::Remove { index: 0 }, ListDiff::PushBack];
    let r = seq![an9_message(1, 9)];
    let m: Seq<KeyMove> = seq![];
    reveal_with_fuel(spec_carried_keys, 5);
    lemma_start(h, b, r, seq![1u64]);
    lemma_step(h, b, r, 0, seq![1u64], seq![], seq![]);
    lemma_step(h, b, r, 1, seq![], seq![9u64], seq![9u64]);
    lemma_not_heard_before(h, b, r, m, 0, seq![], seq![9u64]);
}

proof fn lemma_an9_v37()
    ensures
        spec_new_message(
            seq![an9_event(1), an9_event(5)],
            seq![ListDiff::Remove { index: 1 }, ListDiff::Insert { index: 1 }],
            seq![an9_message(1, 9)],
            seq![],
            0,
        ),
{
    let h = seq![an9_event(1), an9_event(5)];
    let b = seq![ListDiff::Remove { index: 1 }, ListDiff::Insert { index: 1 }];
    let r = seq![an9_message(1, 9)];
    let m: Seq<KeyMove> = seq![];
    reveal_with_fuel(spec_carried_keys, 5);
    lemma_start(h, b, r, seq![1u64, 5]);
    lemma_step(h, b, r, 0, seq![1u64, 5], seq![], seq![1u64]);
    lemma_step(h, b, r, 1, seq![1u64], seq![9u64], seq![1u64, 9]);
    lemma_anchor_at(h, m, 0);
    lemma_heard_by(h, b, r, m, 0, seq![1u64], seq![1u64, 9], 0);
}

proof fn lemma_an9_v38()
    ensures
        !spec_new_message(
            seq![an9_event(1), an9_virtual(3, RowDivider::Day)],
            seq![ListDiff::PopFront, ListDiff::PushBack],
            seq![an9_message(1, 9)],
            seq![],
            0,
        ),
{
    let h = seq![an9_event(1), an9_virtual(3, RowDivider::Day)];
    let b = seq![ListDiff::PopFront, ListDiff::PushBack];
    let r = seq![an9_message(1, 9)];
    let m: Seq<KeyMove> = seq![];
    reveal_with_fuel(spec_carried_keys, 5);
    lemma_start(h, b, r, seq![1u64, 3]);
    lemma_step(h, b, r, 0, seq![1u64, 3], seq![], seq![3u64]);
    lemma_step(h, b, r, 1, seq![3u64], seq![9u64], seq![3u64, 9]);
    lemma_not_heard_before(h, b, r, m, 0, seq![3u64], seq![3u64, 9]);
}

proof fn lemma_an9_v39()
    ensures
        spec_new_message(
            seq![an9_virtual(3, RowDivider::Day), an9_event(1)],
            seq![ListDiff::PopFront, ListDiff::PushBack],
            seq![an9_message(1, 9)],
            seq![],
            0,
        ),
{
    let h = seq![an9_virtual(3, RowDivider::Day), an9_event(1)];
    let b = seq![ListDiff::PopFront, ListDiff::PushBack];
    let r = seq![an9_message(1, 9)];
    let m: Seq<KeyMove> = seq![];
    reveal_with_fuel(spec_carried_keys, 5);
    lemma_start(h, b, r, seq![3u64, 1]);
    lemma_step(h, b, r, 0, seq![3u64, 1], seq![], seq![1u64]);
    lemma_step(h, b, r, 1, seq![1u64], seq![9u64], seq![1u64, 9]);
    lemma_anchor_at(h, m, 1);
    lemma_heard_by(h, b, r, m, 0, seq![1u64], seq![1u64, 9], 0);
}

proof fn lemma_an9_v40()
    ensures
        !spec_new_message(
            seq![an9_virtual(3, RowDivider::Day), an9_event(1)],
            seq![ListDiff::PopBack, ListDiff::PushBack],
            seq![an9_message(1, 9)],
            seq![],
            0,
        ),
{
    let h = seq![an9_virtual(3, RowDivider::Day), an9_event(1)];
    let b = seq![ListDiff::PopBack, ListDiff::PushBack];
    let r = seq![an9_message(1, 9)];
    let m: Seq<KeyMove> = seq![];
    reveal_with_fuel(spec_carried_keys, 5);
    lemma_start(h, b, r, seq![3u64, 1]);
    lemma_step(h, b, r, 0, seq![3u64, 1], seq![], seq![3u64]);
    lemma_step(h, b, r, 1, seq![3u64], seq![9u64], seq![3u64, 9]);
    lemma_not_heard_before(h, b, r, m, 0, seq![3u64], seq![3u64, 9]);
}

proof fn lemma_an9_v41()
    ensures
        !spec_new_message(
            seq![an9_virtual(3, RowDivider::Day), an9_event(1)],
            seq![ListDiff::Truncate { length: 1 }, ListDiff::PushBack],
            seq![an9_message(1, 9)],
            seq![],
            0,
        ),
{
    let h = seq![an9_virtual(3, RowDivider::Day), an9_event(1)];
    let b = seq![ListDiff::Truncate { length: 1 }, ListDiff::PushBack];
    let r = seq![an9_message(1, 9)];
    let m: Seq<KeyMove> = seq![];
    reveal_with_fuel(spec_carried_keys, 5);
    lemma_start(h, b, r, seq![3u64, 1]);
    lemma_step(h, b, r, 0, seq![3u64, 1], seq![], seq![3u64]);
    lemma_step(h, b, r, 1, seq![3u64], seq![9u64], seq![3u64, 9]);
    lemma_not_heard_before(h, b, r, m, 0, seq![3u64], seq![3u64, 9]);
}

proof fn lemma_an9_v42()
    ensures
        spec_new_message(
            seq![an9_virtual(3, RowDivider::Day), an9_event(1)],
            seq![ListDiff::Truncate { length: 5 }, ListDiff::PushBack],
            seq![an9_message(1, 9)],
            seq![],
            0,
        ),
{
    let h = seq![an9_virtual(3, RowDivider::Day), an9_event(1)];
    let b = seq![ListDiff::Truncate { length: 5 }, ListDiff::PushBack];
    let r = seq![an9_message(1, 9)];
    let m: Seq<KeyMove> = seq![];
    reveal_with_fuel(spec_carried_keys, 5);
    lemma_start(h, b, r, seq![3u64, 1]);
    lemma_step(h, b, r, 0, seq![3u64, 1], seq![], seq![3u64, 1]);
    lemma_step(h, b, r, 1, seq![3u64, 1], seq![9u64], seq![3u64, 1, 9]);
    lemma_anchor_at(h, m, 1);
    lemma_heard_by(h, b, r, m, 0, seq![3u64, 1], seq![3u64, 1, 9], 1);
}

proof fn lemma_an9_v43()
    ensures
        spec_new_message(
            seq![an9_event(1)],
            seq![
                ListDiff::PushBack,
                ListDiff::PushBack,
                ListDiff::Remove { index: 0 },
                ListDiff::PushBack,
                ListDiff::PushBack,
            ],
            seq![an9_message(0, 7), an9_message(1, 8), an9_message(3, 1), an9_message(4, 9)],
            seq![],
            3,
        ),
{
    let h = seq![an9_event(1)];
    let b = seq![
        ListDiff::PushBack,
        ListDiff::PushBack,
        ListDiff::Remove { index: 0 },
        ListDiff::PushBack,
        ListDiff::PushBack,
    ];
    let r = seq![an9_message(0, 7), an9_message(1, 8), an9_message(3, 1), an9_message(4, 9)];
    let m: Seq<KeyMove> = seq![];
    reveal_with_fuel(spec_carried_keys, 5);
    lemma_start(h, b, r, seq![1u64]);
    lemma_step(h, b, r, 0, seq![1u64], seq![7u64], seq![1u64, 7]);
    lemma_step(h, b, r, 1, seq![1u64, 7], seq![8u64], seq![1u64, 7, 8]);
    lemma_step(h, b, r, 2, seq![1u64, 7, 8], seq![], seq![7u64, 8]);
    lemma_step(h, b, r, 3, seq![7u64, 8], seq![1u64], seq![7u64, 8, 1]);
    lemma_step(h, b, r, 4, seq![7u64, 8, 1], seq![9u64], seq![7u64, 8, 1, 9]);
    lemma_anchor_at(h, m, 0);
    lemma_heard_by(h, b, r, m, 3, seq![7u64, 8, 1], seq![7u64, 8, 1, 9], 2);
}

} // verus!
