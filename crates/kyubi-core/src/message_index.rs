// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The index of an account's messages: what it holds of each event, which
//! edits may change a message, and when a room has to be read again (D890).
//!
//! Component 157 of [verification.md](../../../docs/verification.md),
//! properties MI-1 to MI-8.
//!
//! The shell hears of every event that matrix-sdk's event cache writes, in
//! whatever order they come: a message, the same message decrypted later, or
//! what is left of it once it was deleted. [`event_step`] says what the index
//! holds of the event then, and the answer does not depend on the order, so
//! the shell may read a room's stored events while new ones arrive, and read
//! them twice.
//!
//! The index is written after the event cache, so a process that ends between
//! the two leaves the index behind. Each write is therefore announced first:
//! [`write_begins`] counts it, and the room stays marked on disk while
//! [`room_marked`] says so, until [`writes_applied`] has counted it off.
//! [`reads_again`] says at the next start which rooms are read again.
use vstd::prelude::*;

verus! {

/// MI-1. How much is known of an event: nothing, that it is there and cannot
/// be read, what it says, or that it was deleted. More is never followed by
/// less.
pub closed spec fn spec_rank(held: Held) -> int {
    match held {
        Held::Nothing => 0,
        Held::Unreadable => 1,
        Held::Read => 2,
        Held::Gone => 3,
    }
}

/// MI-1. What one sight of an event alone tells of it.
pub closed spec fn spec_told(seen: Seen) -> Held {
    match seen {
        Seen::Unreadable => Held::Unreadable,
        Seen::Read => Held::Read,
        Seen::Gone => Held::Gone,
    }
}

/// MI-1. What is held of an event after one more sight of it.
pub closed spec fn spec_after(held: Held, seen: Seen) -> Held {
    if spec_rank(spec_told(seen)) > spec_rank(held) {
        spec_told(seen)
    } else {
        held
    }
}

/// MI-2. What is held of an event after all these sights of it, in this
/// order.
pub closed spec fn spec_after_all(sights: Seq<Seen>) -> Held
    decreases sights.len(),
{
    if sights.len() == 0 {
        Held::Nothing
    } else {
        spec_after(spec_after_all(sights.drop_last()), sights.last())
    }
}

/// MI-3. Whether an edit may change a message: one person sent both, both are
/// of one kind, the edit's new content can be read, and the edit is encrypted
/// if the message is.
pub closed spec fn spec_may_change(message: Sent, edit: Sent, readable: bool) -> bool {
    &&& message.sender == edit.sender
    &&& message.kind == edit.kind
    &&& readable
    &&& message.encrypted ==> edit.encrypted
}

/// MI-4. The writes of a room that are out after one step.
pub closed spec fn spec_out(out: u64, step: Step) -> u64 {
    match step {
        Step::Begins => if out == u64::MAX {
            out
        } else {
            (out + 1) as u64
        },
        Step::Applied(count) => if out == u64::MAX {
            out
        } else if count >= out {
            0
        } else {
            (out - count) as u64
        },
    }
}

/// MI-5. What the counting makes of a room's steps, from none out.
pub closed spec fn spec_out_after(steps: Seq<Step>) -> u64
    decreases steps.len(),
{
    if steps.len() == 0 {
        0
    } else {
        spec_out(spec_out_after(steps.drop_last()), steps.last())
    }
}

/// MI-5. How many writes of a room began and are not applied, without a
/// limit to the count.
pub open spec fn spec_unapplied(steps: Seq<Step>) -> int
    decreases steps.len(),
{
    if steps.len() == 0 {
        0
    } else {
        spec_unapplied(steps.drop_last()) + match steps.last() {
            Step::Begins => 1int,
            Step::Applied(count) => -count,
        }
    }
}

/// MI-5. Whether steps can have happened: no write is applied that did not
/// begin before.
pub open spec fn spec_possible(steps: Seq<Step>) -> bool {
    forall|n: int| 0 <= n <= steps.len() ==> #[trigger] spec_unapplied(steps.subrange(0, n)) >= 0
}

/// What the index holds of an event.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Held {
    /// Nothing: it was never seen.
    Nothing,
    /// That it is there, encrypted, and that the account has no key for it.
    Unreadable,
    /// What it says.
    Read,
    /// That it was deleted, and nothing of what it said.
    Gone,
}

/// An event as the event cache writes it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Seen {
    /// Encrypted, and not decrypted.
    Unreadable,
    /// In clear or decrypted.
    Read,
    /// What is left of it after it was deleted, whether or not that could
    /// ever be read; or the deletion that names it.
    Gone,
}

/// Which kind of message an event is. A message of one is never edited into
/// one of another.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A message of a room: text or a file.
    Message,
    /// A sticker.
    Sticker,
    /// A poll.
    Poll,
}

/// A message or an edit, as far as it matters for whether one changes the
/// other.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Sent {
    /// Who sent it: the shell's number of the user ID.
    pub sender: u64,
    /// Its kind.
    pub kind: Kind,
    /// Whether it was sent encrypted.
    pub encrypted: bool,
}

/// What happens to the writes of a room.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// The event cache is about to write.
    Begins,
    /// The index holds what this many writes brought.
    Applied(u64),
}

/// Decides what the index holds of an event after it was seen once more, or
/// `None` where nothing has to be written.
///
/// - MI-1: a deleted event stays deleted, and a read one is never taken for
///   unreadable. What a sight adds is written, and nothing else is.
/// - MI-2: whatever the order the sights of an event come in, and however
///   often each comes, the index ends up with the same.
/// - MI-8: the function has no precondition and never panics.
pub fn event_step(held: Held, seen: Seen) -> (step: Option<Held>)
    ensures
        step matches Some(next) ==> next == spec_after(held, seen) && next != held,
        step is None ==> spec_after(held, seen) == held,
        // Deleted once is deleted for good, and is always taken in.
        held is Gone ==> step is None,
        seen is Gone && !(held is Gone) ==> step == Some(Held::Gone),
        // What was read is read once.
        held is Read && !(seen is Gone) ==> step is None,
        seen is Read && (held is Nothing || held is Unreadable) ==> step == Some(Held::Read),
        // Unreadable is noted only of an event never seen.
        seen is Unreadable ==> step == if held is Nothing {
            Some(Held::Unreadable)
        } else {
            None::<Held>
        },
{
    match (held, seen) {
        (Held::Gone, _) | (Held::Unreadable, Seen::Unreadable) => None,
        (_, Seen::Gone) => Some(Held::Gone),
        (Held::Read, _) => None,
        (_, Seen::Read) => Some(Held::Read),
        (Held::Nothing, Seen::Unreadable) => Some(Held::Unreadable),
    }
}

/// Decides whether an edit may change a message at all. Of those that may,
/// [`standing_edit`](crate::message_search::standing_edit) says which stands.
///
/// MI-3: only the message's own sender changes it, only into a message of its
/// own kind, and never by an edit in clear where the message was encrypted:
/// a homeserver can forge an event in clear. An edit whose new content cannot
/// be read changes nothing. `edit` must be an edit of `message` by the event
/// it names, and `message` must be no edit itself; the shell keeps the two
/// apart. MI-8: the function has no precondition and never panics.
pub fn edit_may_change(message: Sent, edit: Sent, readable: bool) -> (may: bool)
    ensures
        may == spec_may_change(message, edit, readable),
        message.sender != edit.sender ==> !may,
        message.kind != edit.kind ==> !may,
        !readable ==> !may,
        message.encrypted && !edit.encrypted ==> !may,
        // And nothing else is asked of it.
        readable && edit.sender == message.sender && edit.kind == message.kind && (edit.encrypted
            || !message.encrypted) ==> may,
{
    let same_kind =
        matches!(
        (message.kind, edit.kind),
        (Kind::Message, Kind::Message) | (Kind::Sticker, Kind::Sticker) | (Kind::Poll, Kind::Poll)
    );
    readable && message.sender == edit.sender && same_kind && (edit.encrypted || !message.encrypted)
}

/// Counts a write of a room that is about to begin; `out` is how many began
/// and are not applied, and so is the answer.
///
/// MI-4: one more, and at the greatest number no more: from there on the
/// count is lost, and the room stays marked. MI-8: the function has no
/// precondition and never panics.
pub fn write_begins(out: u64) -> (now: u64)
    ensures
        now == spec_out(out, Step::Begins),
        now > 0,
        out < u64::MAX ==> now == out + 1,
        out == u64::MAX ==> now == u64::MAX,
{
    if out == u64::MAX {
        out
    } else {
        out + 1
    }
}

/// Counts off the writes of a room that the index holds now.
///
/// MI-4: so many less, and none where there were not as many. A lost count
/// stays lost. MI-8: the function has no precondition and never panics.
pub fn writes_applied(out: u64, applied: u64) -> (now: u64)
    ensures
        now == spec_out(out, Step::Applied(applied)),
        out < u64::MAX && applied <= out ==> now == out - applied,
        out < u64::MAX && applied > out ==> now == 0,
        out == u64::MAX ==> now == u64::MAX,
{
    if out == u64::MAX {
        out
    } else {
        out.saturating_sub(applied)
    }
}

/// Decides whether a room is marked on disk as one with writes the index may
/// not hold.
///
/// The shell asks at each write, so that a mark that could not be written is
/// tried again.
///
/// MI-5: a room is marked as long as a write of it began that is not applied,
/// whatever happened before, and its mark is taken away once every one is.
/// MI-8: the function has no precondition and never panics.
pub fn room_marked(out: u64) -> (marked: bool)
    ensures
        marked <==> out > 0,
        forall|steps: Seq<Step>|
            spec_possible(steps) && #[trigger] spec_out_after(steps) == out && spec_unapplied(steps)
                > 0 ==> marked,
        forall|steps: Seq<Step>|
            spec_possible(steps) && #[trigger] spec_out_after(steps) == out && spec_unapplied(steps)
                == 0 && steps.len() < u64::MAX ==> !marked,
{
    proof {
        assert forall|steps: Seq<Step>|
            spec_possible(steps) && #[trigger] spec_out_after(steps) == out && spec_unapplied(steps)
                > 0 implies out > 0 by {
            lemma_count(steps);
        }
        assert forall|steps: Seq<Step>|
            spec_possible(steps) && #[trigger] spec_out_after(steps) == out && spec_unapplied(steps)
                == 0 && steps.len() < u64::MAX implies out == 0 by {
            lemma_count(steps);
            lemma_few(steps);
        }
    }
    out > 0
}

/// Decides at a start whether the events a room has stored are read into the
/// index: `whole` says whether they were all read once, `marked` whether the
/// room was still marked when the last run ended.
///
/// MI-6: a room is left alone only when it was read whole and no write of it
/// was out. MI-8: the function has no precondition and never panics.
pub fn reads_again(whole: bool, marked: bool) -> (again: bool)
    ensures
        !again ==> whole && !marked,
        whole && !marked ==> !again,
{
    marked || !whole
}

/// Decides whether an index is thrown away and made anew: `here` is the
/// version this program writes, `kept` the one the index was written with, or
/// `None` where that cannot be read.
///
/// MI-7: exactly when the two are not the same, so a newer program's index is
/// not read either. MI-8: the function has no precondition and never panics.
pub fn starts_over(here: u64, kept: Option<u64>) -> (over: bool)
    ensures
        over <==> kept != Some(here),
        kept is None ==> over,
        kept matches Some(kept) ==> (over <==> kept < here || kept > here),
{
    match kept {
        None => true,
        Some(kept) => kept != here,
    }
}

/// MI-2. The order of the sights of an event does not matter, nor how often
/// each comes.
pub proof fn lemma_mi2_any_order(one: Seq<Seen>, other: Seq<Seen>)
    requires
        forall|seen: Seen| #[trigger] one.contains(seen) <==> #[trigger] other.contains(seen),
    ensures
        spec_after_all(one) == spec_after_all(other),
{
    lemma_after_all(one);
    lemma_after_all(other);
}

/// MI-2 in words: deleted if a sight said so; else read if one could; else
/// unreadable if it was seen at all.
pub proof fn lemma_after_all(sights: Seq<Seen>)
    ensures
        spec_after_all(sights) == if sights.contains(Seen::Gone) {
            Held::Gone
        } else if sights.contains(Seen::Read) {
            Held::Read
        } else if sights.contains(Seen::Unreadable) {
            Held::Unreadable
        } else {
            Held::Nothing
        },
    decreases sights.len(),
{
    if sights.len() > 0 {
        let before = sights.drop_last();
        let last = sights.last();
        lemma_after_all(before);
        assert(sights == before.push(last));
        assert forall|seen: Seen| #[trigger]
            sights.contains(seen) <==> before.contains(seen) || seen == last by {
            if before.contains(seen) {
                let k = choose|k: int| 0 <= k < before.len() && before[k] == seen;
                assert(sights[k] == seen);
            }
            if seen == last {
                assert(sights[sights.len() - 1] == seen);
            }
            if sights.contains(seen) && seen != last {
                let k = choose|k: int| 0 <= k < sights.len() && sights[k] == seen;
                assert(before[k] == seen);
            }
        }
    }
}

/// The count is right or lost.
proof fn lemma_count(steps: Seq<Step>)
    requires
        spec_possible(steps),
    ensures
        spec_out_after(steps) == u64::MAX || spec_out_after(steps) == spec_unapplied(steps),
    decreases steps.len(),
{
    if steps.len() > 0 {
        let before = steps.drop_last();
        assert forall|n: int| 0 <= n <= before.len() implies #[trigger] spec_unapplied(
            before.subrange(0, n),
        ) >= 0 by {
            assert(before.subrange(0, n) == steps.subrange(0, n));
        }
        lemma_count(before);
        assert(steps.subrange(0, steps.len() as int) == steps);
        assert(spec_unapplied(steps.subrange(0, steps.len() as int)) >= 0);
    }
}

/// The count of fewer steps than the greatest number is not lost.
proof fn lemma_few(steps: Seq<Step>)
    ensures
        spec_out_after(steps) <= steps.len(),
    decreases steps.len(),
{
    if steps.len() > 0 {
        lemma_few(steps.drop_last());
    }
}

/// MI-1 and MI-2 in sights written out: an event decrypted late, one deleted
/// before it could be read, and one whose message arrives after its deletion.
pub proof fn lemma_mi2_in_values()
    ensures
        spec_after_all(seq![]) == Held::Nothing,
        spec_after_all(seq![Seen::Unreadable]) == Held::Unreadable,
        spec_after_all(seq![Seen::Unreadable, Seen::Read]) == Held::Read,
        spec_after_all(seq![Seen::Read, Seen::Unreadable]) == Held::Read,
        spec_after_all(seq![Seen::Read, Seen::Gone, Seen::Read]) == Held::Gone,
        spec_after_all(seq![Seen::Gone, Seen::Unreadable]) == Held::Gone,
{
    reveal_with_fuel(spec_after_all, 4);
}

/// MI-4 and MI-5 in steps written out.
pub proof fn lemma_mi5_in_values()
    ensures
        spec_out_after(seq![Step::Begins]) == 1,
        spec_out_after(seq![Step::Begins, Step::Applied(1)]) == 0,
        // A second write began while the first was being applied.
        spec_out_after(seq![Step::Begins, Step::Begins, Step::Applied(1)]) == 1,
        spec_out_after(seq![Step::Begins, Step::Begins, Step::Applied(2)]) == 0,
        spec_out_after(seq![Step::Applied(3), Step::Begins]) == 1,
{
    reveal_with_fuel(spec_out_after, 4);
}

} // verus!
