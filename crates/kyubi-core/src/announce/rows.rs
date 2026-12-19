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
//! refill and a sync that repeats held events bring, is never among them.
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
/// the events a sync repeats after removing the held ones, or of a known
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
    // A stub (D71): the verus-prover writes the body. It hears nothing,
    // which the contract refuses for any held timeline whose batch pushes a
    // message of another user at its back after an anchor. It reads its
    // arguments so that the build without Verus has none unused.
    let _ = (held, batch, rows, moved);
    Vec::new()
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
        // A new row pushed at the back, and a held event removed and pushed
        // back after it by a later diff of the batch: the row is judged
        // where its own diff left it, after the held event that stays.
        // Heard.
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
}

} // verus!
