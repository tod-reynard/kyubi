// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Which rows of a timeline are drawn without a head: without their sender's
//! avatar, name and user ID, because they go on where the same person's
//! message above them stopped.
//!
//! Component 94 of [verification.md](../../../docs/verification.md),
//! properties MH-1 to MH-6 (D264;
//! [ui-and-keyboard.md](../../../docs/ui-and-keyboard.md#successive-messages-of-one-person)).
//! The shell gives [`row_heads`] a record of every row of a panel's list, in
//! order, and draws each row by the answer. A row whose answer changed has
//! another height, so the shell compares the answer with the one before it
//! and has those rows measured again.
//!
//! What must never happen is that a message reads as somebody else's. So a
//! message without a head always stands under a head that names its own
//! sender as they are drawn there (MH-3), and what is not known of a row gives
//! it a head. The one exception is a message that could not be decrypted: what
//! it answers is not known, and it counts as answering nothing (D264).
//!
//! A sender is the shell's interned key of a user ID, never the ID.
use vstd::prelude::*;

verus! {

/// MH-2. The longest time between a message and the one above it that it
/// continues: five minutes, in milliseconds.
pub const GAP_MS: u64 = 300_000;

/// MH-2. The nearest drawn row above row `at`, if there is one.
pub closed spec fn spec_drawn_above(rows: Seq<Row>, at: int) -> Option<int>
    decreases at,
{
    if at <= 0 || at > rows.len() {
        None
    } else if rows[at - 1].drawn {
        Some(at - 1)
    } else {
        spec_drawn_above(rows, at - 1)
    }
}

/// MH-2. Whether two messages were sent at most [`GAP_MS`] apart, whichever
/// is the earlier. A time that is not known is near no other.
pub closed spec fn spec_near(one: Option<u64>, other: Option<u64>) -> bool {
    match (one, other) {
        (Some(one), Some(other)) => {
            let apart = one - other;
            -(GAP_MS as int) <= apart <= GAP_MS
        },
        _ => false,
    }
}

/// MH-2. Whether row `at` continues the row above it, and so has no head: it
/// is a drawn message that does not open, the nearest drawn row above it is a
/// message that does not close, and the two have one sender, drawn alike, and
/// are near in time.
pub closed spec fn spec_continues(rows: Seq<Row>, at: int) -> bool {
    if 0 <= at < rows.len() && rows[at].drawn {
        match (rows[at].message, spec_drawn_above(rows, at)) {
            (Some(message), Some(above)) => match rows[above].message {
                Some(before) => {
                    &&& !message.opens
                    &&& !before.closes
                    &&& before.sender == message.sender
                    &&& before.look == message.look
                    &&& spec_near(before.sent_at, message.sent_at)
                },
                None => false,
            },
            _ => false,
        }
    } else {
        false
    }
}

/// MH-3. Whether two rows are drawn messages of one sender, drawn alike.
pub closed spec fn spec_one_person(one: Row, other: Row) -> bool {
    &&& one.drawn
    &&& other.drawn
    &&& one.message is Some
    &&& other.message is Some
    &&& one.message->0.sender == other.message->0.sender
    &&& one.message->0.look == other.message->0.look
}

/// MH-3. Whether, in the answer `heads`, the head of row `head` stands over
/// row `at` and names its sender: row `head` is above and has a head, it is a
/// message of the same sender drawn alike, and every drawn row between the
/// two is a message of that sender, drawn alike and without a head.
///
/// It reads the answer itself and nothing of the rule that gave it.
pub closed spec fn spec_named_by(rows: Seq<Row>, heads: Seq<bool>, head: int, at: int) -> bool {
    &&& 0 <= head < at < rows.len()
    &&& heads[head]
    &&& spec_one_person(rows[head], rows[at])
    &&& forall|k: int|
        head < k < at && (#[trigger] rows[k]).drawn ==> !heads[k] && spec_one_person(
            rows[k],
            rows[at],
        )
}

/// A message, as far as its head is concerned.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Message {
    /// The sender: the shell's interned key of their user ID.
    pub sender: u64,
    /// How the head draws the sender: the shell's key of the name, the user
    /// ID and the avatar together. Two messages have the same key only where
    /// all three are the same.
    pub look: u64,
    /// When it was sent, in milliseconds since the epoch, if that is known.
    /// The sender's server says so.
    pub sent_at: Option<u64>,
    /// Whether it has a head whatever stands above it: the row shows a quote
    /// of another message, or is a thread's reply shown among the room's
    /// messages.
    pub opens: bool,
    /// Whether nothing continues it: the row is a thread's reply shown among
    /// the room's messages, or a thread's root with its line about the thread.
    pub closes: bool,
}

/// A row of a timeline's list, as far as its head is concerned.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Row {
    /// Whether the panel draws anything for the row.
    pub drawn: bool,
    /// The message the row is, and `None` for a row that is no message, such
    /// as a day divider or a change of the room, or whose sender is not known.
    pub message: Option<Message>,
}

/// MH-2. The message of the nearest drawn row above row `at`: `None` where no
/// row above it is drawn, and where that row is no message.
spec fn spec_message_above(rows: Seq<Row>, at: int) -> Option<Message> {
    match spec_drawn_above(rows, at) {
        Some(above) => rows[above].message,
        None => None,
    }
}

/// MH-2. Whether `above` is the nearest drawn row above row `at`, read from
/// the rows: no row between the two is drawn, and for `None` no row above.
spec fn spec_nearest(rows: Seq<Row>, at: int, above: Option<int>) -> bool {
    match above {
        Some(above) => {
            &&& 0 <= above < at
            &&& rows[above].drawn
            &&& forall|k: int| above < k < at ==> !(#[trigger] rows[k]).drawn
        },
        None => forall|k: int| 0 <= k < at ==> !(#[trigger] rows[k]).drawn,
    }
}

/// The search for the nearest drawn row finds it.
proof fn lemma_nearest(rows: Seq<Row>, at: int)
    requires
        0 <= at <= rows.len(),
    ensures
        spec_nearest(rows, at, spec_drawn_above(rows, at)),
    decreases at,
{
    if at > 0 {
        lemma_nearest(rows, at - 1);
    }
}

/// MH-3. A row without a head has the head of its run above it: the drawn row
/// above has it, or is itself without one and has the same head above.
proof fn lemma_named_by(rows: Seq<Row>, heads: Seq<bool>, at: int)
    requires
        heads.len() == rows.len(),
        forall|k: int| 0 <= k < rows.len() ==> (#[trigger] heads[k]) == !spec_continues(rows, k),
        0 <= at < rows.len(),
        !heads[at],
    ensures
        exists|head: int| #[trigger] spec_named_by(rows, heads, head, at),
    decreases at,
{
    lemma_nearest(rows, at);
    let above = spec_drawn_above(rows, at)->0;
    if heads[above] {
        assert(spec_named_by(rows, heads, above, at));
    } else {
        lemma_named_by(rows, heads, above);
        let head = choose|head: int| #[trigger] spec_named_by(rows, heads, head, above);
        assert(spec_named_by(rows, heads, head, at));
    }
}

/// MH-2. Whether two messages were sent at most [`GAP_MS`] apart.
fn is_near(one: Option<u64>, other: Option<u64>) -> (near: bool)
    ensures
        near == spec_near(one, other),
{
    match (one, other) {
        (Some(one), Some(other)) => if one <= other {
            other - one <= GAP_MS
        } else {
            one - other <= GAP_MS
        },
        _ => false,
    }
}

/// MH-2. Whether `message` goes on where `before`, the message of the nearest
/// drawn row above it, stopped.
fn goes_on(before: Message, message: Message) -> (on: bool)
    ensures
        on == {
            &&& !message.opens
            &&& !before.closes
            &&& before.sender == message.sender
            &&& before.look == message.look
            &&& spec_near(before.sent_at, message.sent_at)
        },
{
    !message.opens && !before.closes && before.sender == message.sender && before.look
        == message.look && is_near(before.sent_at, message.sent_at)
}

/// Says which rows of a timeline have a head: `true` for a row that is drawn
/// as it is on its own, and `false` for a message drawn without its sender's
/// avatar, name and user ID, because it continues the drawn row above it.
///
/// - MH-1: the answer has one entry for each row, in the order of the rows.
/// - MH-2: a drawn message has no head exactly when it does not open, the
///   nearest drawn row above it is a message that does not close, with the
///   same sender and the same look, both times are known, and they are at
///   most five minutes apart, in either order. Every other row has one, also
///   a row that is not drawn or is no message.
/// - MH-3: a message without a head stands under a head that names its own
///   sender, with nothing drawn between the two but messages of that sender.
/// - MH-4: the first drawn row has a head.
/// - MH-5: a row that is not drawn changes nothing for the others.
/// - MH-6: the function has no precondition and never panics.
pub fn row_heads(rows: &[Row]) -> (heads: Vec<bool>)
    ensures
        heads@.len() == rows@.len(),
        forall|at: int|
            0 <= at < rows@.len() ==> (#[trigger] heads@[at]) == !spec_continues(rows@, at),
        // MH-2. What a row without a head is, whatever stands above it.
        forall|at: int|
            0 <= at < rows@.len() && !(#[trigger] heads@[at]) ==> {
                &&& rows@[at].drawn
                &&& rows@[at].message is Some
                &&& !rows@[at].message->0.opens
                &&& rows@[at].message->0.sent_at is Some
            },
        // MH-2. Two drawn rows with nothing drawn between them: the lower
        // one has no head exactly when all of this holds.
        forall|above: int, at: int|
            #![trigger rows@[above], heads@[at]]
            0 <= above < at < rows@.len() && rows@[above].drawn && rows@[at].drawn && (forall|
                k: int,
            |
                above < k < at ==> !(#[trigger] rows@[k]).drawn) ==> (!heads@[at] <==> {
                &&& rows@[above].message is Some
                &&& rows@[at].message is Some
                &&& !rows@[at].message->0.opens
                &&& !rows@[above].message->0.closes
                &&& rows@[above].message->0.sender == rows@[at].message->0.sender
                &&& rows@[above].message->0.look == rows@[at].message->0.look
                &&& rows@[above].message->0.sent_at is Some
                &&& rows@[at].message->0.sent_at is Some
                &&& rows@[at].message->0.sent_at->0 <= rows@[above].message->0.sent_at->0 + 300_000
                &&& rows@[above].message->0.sent_at->0 <= rows@[at].message->0.sent_at->0 + 300_000
            }),
        // MH-3. No message under another's name: each row without a head has
        // a head above it that names its sender.
        forall|at: int|
            0 <= at < rows@.len() && !(#[trigger] heads@[at]) ==> exists|head: int| #[trigger]
                spec_named_by(rows@, heads@, head, at),
        // MH-3. The same for a reader who looks up from a row without a head:
        // the first drawn row with a head they meet is a message of its
        // sender, drawn alike.
        forall|head: int, at: int|
            #![trigger heads@[head], heads@[at]]
            0 <= head < at < rows@.len() && !heads@[at] && rows@[head].drawn && heads@[head] && (
            forall|k: int| head < k < at && (#[trigger] rows@[k]).drawn ==> !heads@[k]) ==> {
                &&& rows@[head].message is Some
                &&& rows@[at].message is Some
                &&& rows@[head].message->0.sender == rows@[at].message->0.sender
                &&& rows@[head].message->0.look == rows@[at].message->0.look
            },
        // MH-4. The first drawn row, and every row before it.
        forall|at: int|
            0 <= at < rows@.len() && (forall|k: int| 0 <= k < at ==> !(#[trigger] rows@[k]).drawn)
                ==> #[trigger] heads@[at],
{
    let mut heads: Vec<bool> = Vec::new();
    // The message of the last drawn row so far, if that row is one.
    let mut above: Option<Message> = None;
    while heads.len() < rows.len()
        invariant
            heads@.len() <= rows@.len(),
            above == spec_message_above(rows@, heads@.len() as int),
            forall|at: int|
                0 <= at < heads@.len() ==> (#[trigger] heads@[at]) == !spec_continues(rows@, at),
        decreases rows.len() - heads.len(),
    {
        let row = rows[heads.len()];
        let mut head = true;
        if row.drawn {
            if let (Some(before), Some(message)) = (above, row.message) {
                head = !goes_on(before, message);
            }
            above = row.message;
        }
        heads.push(head);
    }
    proof {
        assert forall|at: int| 0 <= at < rows@.len() implies spec_nearest(
            rows@,
            at,
            #[trigger] spec_drawn_above(rows@, at),
        ) by {
            lemma_nearest(rows@, at);
        }
        assert forall|at: int| 0 <= at < rows@.len() && !(#[trigger] heads@[at]) implies exists|
            head: int,
        | #[trigger]
            spec_named_by(rows@, heads@, head, at) by {
            lemma_named_by(rows@, heads@, at);
        }
    }
    heads
}

/// MH-2, in values: five minutes to the millisecond, forwards and backwards,
/// at both ends of the clock, and a time that is not known on either side.
pub proof fn lemma_mh2_the_gap_in_values()
    ensures
        GAP_MS == 5 * 60 * 1000,
        spec_near(Some(7), Some(7)),
        spec_near(Some(0), Some(300_000)),
        spec_near(Some(300_000), Some(0)),
        !spec_near(Some(0), Some(300_001)),
        !spec_near(Some(300_001), Some(0)),
        spec_near(Some(u64::MAX), Some((u64::MAX - 300_000) as u64)),
        !spec_near(Some((u64::MAX - 300_001) as u64), Some(u64::MAX)),
        !spec_near(Some(0), Some(u64::MAX)),
        !spec_near(Some(u64::MAX), Some(0)),
        !spec_near(None, Some(0)),
        !spec_near(Some(0), None),
        !spec_near(None, None),
{
}

/// A drawn message, for the values below.
pub closed spec fn spec_said(
    sender: u64,
    look: u64,
    sent_at: Option<u64>,
    opens: bool,
    closes: bool,
) -> Row {
    Row { drawn: true, message: Some(Message { sender, look, sent_at, opens, closes }) }
}

/// MH-2, in values: a timeline of two people, 1 and 2, in which person 1
/// changes how they look from 1 to 3.
///
/// - 0: not drawn; 1: the first drawn row, a message of person 1.
/// - 2: they go on. 3: a thread's reply of person 2 that is not drawn. 4:
///   person 1 goes on, exactly five minutes after row 2 and longer than that
///   after the head at row 1.
/// - 5: person 2, even where the shell gave them person 1's look; 6: person 1
///   again.
/// - 7: person 1 with another name or avatar; 8: they go on, by a clock that
///   ran backwards.
/// - 9: a reply with its quote; 10: they go on under it.
/// - 11: a day divider; 12: the same person below it.
/// - 13: a time that is not known; 14: the message below it.
/// - 15: five minutes and a millisecond later; 16: they go on.
/// - 17: they go on with a message that is a thread's root, whose row ends
///   with the line about the thread; 18: their next message, under that line;
///   19: they go on.
/// - 20 and 21: two replies of theirs in a thread, shown among the room's
///   messages; 22: their next message to the room; 23: they go on.
pub proof fn lemma_mh2_a_timeline_in_values()
    ensures
        ({
            let rows = seq![
                Row { drawn: false, message: None },
                spec_said(1, 1, Some(100_000), false, false),
                spec_said(1, 1, Some(300_000), false, false),
                Row { drawn: false, message: spec_said(2, 2, Some(300_001), true, true).message },
                spec_said(1, 1, Some(600_000), false, false),
                spec_said(2, 1, Some(600_000), false, false),
                spec_said(1, 1, Some(600_001), false, false),
                spec_said(1, 3, Some(600_002), false, false),
                spec_said(1, 3, Some(600_000), false, false),
                spec_said(1, 3, Some(600_003), true, false),
                spec_said(1, 3, Some(600_004), false, false),
                Row { drawn: true, message: None },
                spec_said(1, 3, Some(600_005), false, false),
                spec_said(1, 3, None, false, false),
                spec_said(1, 3, Some(600_006), false, false),
                spec_said(1, 3, Some(900_007), false, false),
                spec_said(1, 3, Some(900_008), false, false),
                spec_said(1, 3, Some(900_009), false, true),
                spec_said(1, 3, Some(900_010), false, false),
                spec_said(1, 3, Some(900_011), false, false),
                spec_said(1, 3, Some(900_012), true, true),
                spec_said(1, 3, Some(900_013), true, true),
                spec_said(1, 3, Some(900_014), false, false),
                spec_said(1, 3, Some(900_015), false, false),
            ];
            &&& !spec_continues(rows, 0)
            &&& !spec_continues(rows, 1)
            &&& spec_continues(rows, 2)
            &&& !spec_continues(rows, 3)
            &&& spec_continues(rows, 4)
            &&& !spec_continues(rows, 5)
            &&& !spec_continues(rows, 6)
            &&& !spec_continues(rows, 7)
            &&& spec_continues(rows, 8)
            &&& !spec_continues(rows, 9)
            &&& spec_continues(rows, 10)
            &&& !spec_continues(rows, 11)
            &&& !spec_continues(rows, 12)
            &&& !spec_continues(rows, 13)
            &&& !spec_continues(rows, 14)
            &&& !spec_continues(rows, 15)
            &&& spec_continues(rows, 16)
            &&& spec_continues(rows, 17)
            &&& !spec_continues(rows, 18)
            &&& spec_continues(rows, 19)
            &&& !spec_continues(rows, 20)
            &&& !spec_continues(rows, 21)
            &&& !spec_continues(rows, 22)
            &&& spec_continues(rows, 23)
        }),
{
    reveal_with_fuel(spec_drawn_above, 2);
}

/// MH-5. The nearest drawn row above is the same in two lists that differ only
/// in rows neither draws.
proof fn lemma_same_drawn_above(rows: Seq<Row>, other: Seq<Row>, at: int)
    requires
        rows.len() == other.len(),
        forall|k: int|
            #![trigger rows[k]]
            #![trigger other[k]]
            0 <= k < rows.len() ==> rows[k] == other[k] || (!rows[k].drawn && !other[k].drawn),
        0 <= at <= rows.len(),
    ensures
        spec_drawn_above(rows, at) == spec_drawn_above(other, at),
    decreases at,
{
    if at > 0 {
        lemma_same_drawn_above(rows, other, at - 1);
    }
}

/// MH-5. What a row holds that is not drawn changes nothing: two lists that
/// differ only in rows neither draws have the same heads, at every row.
pub proof fn lemma_mh5_an_undrawn_row_may_hold_anything(rows: Seq<Row>, other: Seq<Row>)
    requires
        rows.len() == other.len(),
        forall|k: int|
            #![trigger rows[k]]
            #![trigger other[k]]
            0 <= k < rows.len() ==> rows[k] == other[k] || (!rows[k].drawn && !other[k].drawn),
    ensures
        forall|at: int|
            #![trigger spec_continues(rows, at)]
            #![trigger spec_continues(other, at)]
            spec_continues(rows, at) == spec_continues(other, at),
{
    assert forall|at: int|
        #![trigger spec_continues(rows, at)]
        #![trigger spec_continues(other, at)]
        spec_continues(rows, at) == spec_continues(other, at) by {
        if 0 <= at < rows.len() {
            lemma_same_drawn_above(rows, other, at);
            lemma_nearest(rows, at);
        }
    }
}

/// MH-5. Without the undrawn row `gone`, the nearest drawn row above is the
/// one it was, at its new place.
proof fn lemma_drawn_above_without(rows: Seq<Row>, gone: int, at: int)
    requires
        0 <= gone < rows.len(),
        !rows[gone].drawn,
        0 <= at < rows.len(),
    ensures
        at <= gone ==> spec_drawn_above(rows.remove(gone), at) == spec_drawn_above(rows, at),
        at >= gone ==> spec_drawn_above(rows.remove(gone), at) == match spec_drawn_above(
            rows,
            at + 1,
        ) {
            Some(above) if above >= gone => Some(above - 1),
            above => above,
        },
    decreases at,
{
    lemma_nearest(rows, at);
    if at > 0 {
        lemma_drawn_above_without(rows, gone, at - 1);
    }
}

/// MH-5. Without a row that is not drawn, every other row has a head exactly
/// when it had one: those above it at their places, those below it one place
/// higher. Read from the shorter list to the longer, it says the same of a
/// row that is put in.
pub proof fn lemma_mh5_an_undrawn_row_may_go(rows: Seq<Row>, gone: int)
    requires
        0 <= gone < rows.len(),
        !rows[gone].drawn,
    ensures
        forall|at: int|
            0 <= at < gone ==> #[trigger] spec_continues(rows.remove(gone), at) == spec_continues(
                rows,
                at,
            ),
        forall|at: int|
            gone <= at < rows.len() - 1 ==> #[trigger] spec_continues(rows.remove(gone), at)
                == spec_continues(rows, at + 1),
{
    let left = rows.remove(gone);
    assert forall|at: int| 0 <= at < gone implies #[trigger] spec_continues(left, at)
        == spec_continues(rows, at) by {
        lemma_drawn_above_without(rows, gone, at);
        lemma_nearest(rows, at);
    }
    assert forall|at: int| gone <= at < rows.len() - 1 implies #[trigger] spec_continues(left, at)
        == spec_continues(rows, at + 1) by {
        lemma_drawn_above_without(rows, gone, at);
        lemma_nearest(rows, at + 1);
    }
}

} // verus!
