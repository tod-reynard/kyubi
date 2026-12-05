// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Which rows of a batch of timeline changes the announcer hears as new
//! messages.
//!
//! Component 34 of [verification.md](../../../../docs/verification.md),
//! property AN-9. The shell gives the kinds of a batch's diffs, each row
//! the batch carries with the place of its diff, and how many rows it held
//! of the room's timeline before the batch. [`new_messages`] answers the
//! rows to step the announcer with (D15): messages someone else sent, added
//! at the end of a timeline that was loaded, by a batch that does not
//! replace the list. History, which a first load, a back-pagination and a
//! refill bring, is never among them.
use crate::timeline::{DiffKind, refills_first_screen};
use vstd::prelude::*;

verus! {

/// AN-9. Whether the shell held the room's timeline before the batch: it
/// held at least one row of it. A timeline it does not hold, or holds
/// empty, is still loading its history.
pub closed spec fn spec_loaded(held: Option<usize>) -> bool {
    held matches Some(rows) && rows > 0
}

/// AN-9. Whether a batch replaces the list: it holds a clear or a reset
/// (EF-10), after which what it adds is history.
pub closed spec fn spec_replaced(batch: Seq<DiffKind>) -> bool {
    exists|i: int| 0 <= i < batch.len() && ((#[trigger] batch[i]) is Clear || batch[i] is Reset)
}

/// AN-9. Whether a diff adds its rows at the end of the list.
pub closed spec fn spec_adds_at_end(kind: DiffKind) -> bool {
    kind is PushBack || kind is Append
}

/// AN-9. Whether a row is a message someone else sent, as the server gave
/// it.
pub closed spec fn spec_others_message(row: CarriedRow) -> bool {
    row.shows is Message && !row.own && row.origin is Remote && row.sender is Some
}

/// AN-9. Whether a row a batch carries is heard as a new message.
pub closed spec fn spec_new_message(
    held: Option<usize>,
    batch: Seq<DiffKind>,
    row: CarriedRow,
) -> bool {
    spec_loaded(held) && !spec_replaced(batch) && row.diff < batch.len() && spec_adds_at_end(
        batch[row.diff as int],
    ) && spec_others_message(row)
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

/// One row a batch of timeline changes carries.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct CarriedRow {
    /// The place, in the batch, of the diff that carries the row.
    pub diff: usize,
    /// What the row shows.
    pub shows: RowShows,
    /// Whether the account's own user sent it.
    pub own: bool,
    /// Where the row comes from.
    pub origin: RowOrigin,
    /// The sender, as an interned key, where the row has one.
    pub sender: Option<u64>,
}

/// Whether a diff adds its rows at the end of the list (AN-9).
fn adds_at_end(kind: DiffKind) -> (r: bool)
    ensures
        r == spec_adds_at_end(kind),
{
    matches!(kind, DiffKind::PushBack | DiffKind::Append)
}

/// Whether a row is a message someone else sent (AN-9).
fn others_message(row: CarriedRow) -> (r: bool)
    ensures
        r == spec_others_message(row),
{
    matches!(row.shows, RowShows::Message) && !row.own && matches!(row.origin, RowOrigin::Remote)
        && row.sender.is_some()
}

/// Decides which rows of a batch of changes to a room's timeline the
/// announcer hears as new messages. `held` is the number of rows the shell
/// held of that timeline before the batch, or `None` when it held no such
/// timeline; `batch` holds the kinds of the batch's diffs in order; `rows`
/// holds each row the batch carries. The answer holds the places in `rows`
/// of the rows heard, in order.
///
/// AN-9: history is never announced. A row is heard exactly when the
/// timeline was loaded (the shell held a row of it), the batch holds no
/// clear and no reset, the row's diff is a push at the back or an append,
/// and the row is a message of another user that the server gave. So
/// nothing is heard of a first load, of a refill, or of a row added at the
/// front or in the middle. The function has no precondition and never
/// panics.
pub fn new_messages(held: Option<usize>, batch: &[DiffKind], rows: &[CarriedRow]) -> (heard: Vec<
    usize,
>)
    ensures
        forall|i: usize|
            #![trigger heard@.contains(i)]
            heard@.contains(i) <==> i < rows@.len() && spec_new_message(
                held,
                batch@,
                rows@[i as int],
            ),
        forall|a: int, b: int|
            0 <= a < b < heard@.len() ==> #[trigger] heard@[a] < #[trigger] heard@[b],
        // AN-9. History is never announced.
        held is None || held == Some(0usize) ==> heard@.len() == 0,
        (exists|i: int|
            0 <= i < batch@.len() && ((#[trigger] batch@[i]) is Clear || batch@[i] is Reset))
            ==> heard@.len() == 0,
        forall|a: int|
            0 <= a < heard@.len() ==> {
                let row = rows@[(#[trigger] heard@[a]) as int];
                &&& row.diff < batch@.len()
                &&& (batch@[row.diff as int] is PushBack || batch@[row.diff as int] is Append)
                &&& row.shows is Message
                &&& !row.own
                &&& row.origin is Remote
                &&& row.sender is Some
            },
{
    let mut heard: Vec<usize> = Vec::new();
    let loaded = match held {
        Some(count) => count > 0,
        None => false,
    };
    if !loaded || refills_first_screen(batch) {
        assert forall|i: usize| #![trigger heard@.contains(i)] heard@.contains(i) implies false by {
            let a = choose|a: int| 0 <= a < heard@.len() && heard@[a] == i;
        }
        return heard;
    }
    let mut at: usize = 0;
    while at < rows.len()
        invariant
            at <= rows@.len(),
            spec_loaded(held),
            !spec_replaced(batch@),
            forall|a: int|
                0 <= a < heard@.len() ==> (#[trigger] heard@[a]) < at && spec_new_message(
                    held,
                    batch@,
                    rows@[heard@[a] as int],
                ),
            forall|x: int|
                0 <= x < at && spec_new_message(held, batch@, #[trigger] rows@[x])
                    ==> heard@.contains(x as usize),
            forall|a: int, b: int|
                0 <= a < b < heard@.len() ==> #[trigger] heard@[a] < #[trigger] heard@[b],
        decreases rows@.len() - at,
    {
        let row = rows[at];
        if row.diff < batch.len() && adds_at_end(batch[row.diff]) && others_message(row) {
            proof {
                assert forall|x: int|
                    0 <= x < at && spec_new_message(
                        held,
                        batch@,
                        #[trigger] rows@[x],
                    ) implies heard@.push(at).contains(x as usize) by {
                    let a = choose|a: int| 0 <= a < heard@.len() && heard@[a] == x as usize;
                    assert(heard@.push(at)[a] == x as usize);
                }
                assert(heard@.push(at)[heard@.len() as int] == at);
            }
            heard.push(at);
        }
        at += 1;
    }
    heard
}

/// AN-9. History is never announced: nothing is heard of a timeline the
/// shell did not hold or held empty, nor of a batch that holds a clear or a
/// reset; a row a diff adds anywhere but at the end is not heard; and of
/// the rows added at the end only a message of another user that the
/// server gave is.
pub proof fn lemma_an9_history_is_never_announced(
    held: Option<usize>,
    batch: Seq<DiffKind>,
    row: CarriedRow,
    i: int,
)
    ensures
        held is None || held == Some(0usize) ==> !spec_new_message(held, batch, row),
        0 <= i < batch.len() && (batch[i] is Clear || batch[i] is Reset) ==> !spec_new_message(
            held,
            batch,
            row,
        ),
        spec_new_message(held, batch, row) ==> row.diff < batch.len() && (
        batch[row.diff as int] is PushBack || batch[row.diff as int] is Append),
        spec_new_message(held, batch, row) ==> row.shows is Message && !row.own
            && row.origin is Remote && row.sender is Some,
        forall|kind: DiffKind| #[trigger]
            spec_adds_at_end(kind) <==> kind is PushBack || kind is Append,
{
}

} // verus!
