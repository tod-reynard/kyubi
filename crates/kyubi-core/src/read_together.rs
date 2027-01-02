// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! How far one account counts as read because another account of the profile
//! read the same room (verification.md, component 119, RR-17 to RR-20;
//! [D1249](../../../docs/architecture.md#decision-records)).
//!
//! Two accounts in one room need not hold the same events: one joined later,
//! or ignores somebody. Their orders can differ too, and a time is what its
//! sender says. So the account that is to catch up goes through its own events
//! after what it has read, in its own order, and stops before the first message
//! that the other has not read.
//!
//! - [`caught_up`]: how many of them count as read.
use vstd::prelude::*;

verus! {

/// An event that an account holds after what it has read, in its own order.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct After {
    /// Whether the other account holds it too and has read it.
    pub read: bool,
    /// Whether it counts as unread in this account, so that the user would
    /// miss it.
    pub counts: bool,
}

/// RR-17. Whether the account may count the first `n` events as read: the other
/// one has read each of them that counts, and the last of them.
pub open spec fn spec_may(events: Seq<After>, n: int) -> bool {
    &&& 0 <= n <= events.len()
    &&& forall|i: int| 0 <= i < n && (#[trigger] events[i]).counts ==> events[i].read
    &&& n > 0 ==> events[n - 1].read
}

/// Decides how many of the events after what an account has read count as read
/// in it, since another account of the profile read the room or the thread: the
/// first so many, and the last of them is the one it has read up to then.
///
/// - RR-17: no event counts as read that would be missed and that the other
///   account has not read; and the last is one that it has.
/// - RR-18: as many as RR-17 allows. 0 says that nothing changes, so what the
///   account has read never goes back.
///
/// The function has no precondition and never panics.
pub fn caught_up(events: &[After]) -> (n: usize)
    ensures
        spec_may(events@, n as int),
        forall|more: int| spec_may(events@, more) ==> more <= n,
        // RR-18, in literal terms: what the other read in full is read in full.
        (forall|i: int| 0 <= i < events@.len() ==> (#[trigger] events@[i]).read) ==> n
            == events@.len(),
        events@.len() > 0 && events@[0].counts && !events@[0].read ==> n == 0,
{
    let mut n: usize = 0;
    let mut at: usize = 0;
    while at < events.len()
        invariant
            n <= at <= events@.len(),
            spec_may(events@, n as int),
            forall|i: int| 0 <= i < at && (#[trigger] events@[i]).counts ==> events@[i].read,
            forall|i: int| n <= i < at ==> !(#[trigger] events@[i]).read,
        decreases events@.len() - at,
    {
        let event = events[at];
        if event.counts && !event.read {
            assert forall|more: int| spec_may(events@, more) implies more <= n by {
                if more > at {
                    assert(events@[at as int].counts);
                } else if more > n {
                    assert(events@[more - 1].read);
                }
            }
            return n;
        }
        at += 1;
        if event.read {
            n = at;
        }
    }
    assert forall|more: int| spec_may(events@, more) implies more <= n by {
        if more > n {
            assert(events@[more - 1].read);
        }
    }
    proof {
        if forall|i: int| 0 <= i < events@.len() ==> (#[trigger] events@[i]).read {
            assert(spec_may(events@, events@.len() as int));
        }
    }
    n
}

/// What the profile does in its other accounts once one of them read a message:
/// `notifications.messages.read_together`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Together {
    /// Nothing.
    Off,
    /// It counts as read there, on this computer.
    Local,
    /// Their homeservers are told too, by a receipt that other people in the
    /// room don't see.
    Private,
}

/// What another account does then.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Follows {
    /// Whether it counts the messages as read.
    pub counts: bool,
    /// Whether it sends a private receipt, after a delay.
    pub tells: bool,
}

/// Decides what another account does once one account read something.
/// `marked_unread` is whether the user marked the room as unread in it by hand.
/// `sends` is whether its own `privacy.activity.read_receipts` sends any receipt in the
/// room, which the read-only gate can refuse too.
///
/// - RR-19: nothing at `off`, and nothing where the user marked the room as
///   unread; else it counts the messages as read.
/// - RR-20: a receipt leaves only at `private`, and never for an account that
///   sends none by itself.
pub fn follows(together: Together, marked_unread: bool, sends: bool) -> (then: Follows)
    ensures
        then.counts <==> !(together is Off) && !marked_unread,
        then.tells <==> together is Private && !marked_unread && sends,
        then.tells ==> then.counts,
{
    Follows {
        counts: !matches!(together, Together::Off) && !marked_unread,
        tells: matches!(together, Together::Private) && !marked_unread && sends,
    }
}

/// RR-17 and RR-18 in values. The other account read a message and the next, and
/// not the third: two are read. One that the other never got, of somebody it
/// ignores, stops it where it counts, and not where it doesn't.
pub proof fn lemma_in_values()
    ensures
        ({
            let read = After { read: true, counts: true };
            let unread = After { read: false, counts: true };
            let notice = After { read: false, counts: false };
            &&& spec_may(seq![read, read, unread], 2) && !spec_may(seq![read, read, unread], 3)
            &&& spec_may(seq![read, unread, read], 1) && !spec_may(seq![read, unread, read], 3)
            &&& spec_may(seq![read, notice, read], 3) && !spec_may(seq![read, notice], 2)
        }),
{
    let read = After { read: true, counts: true };
    let unread = After { read: false, counts: true };
    let notice = After { read: false, counts: false };
    assert(seq![read, read, unread][2] == unread);
    assert(seq![read, unread, read][1] == unread);
    assert(seq![read, notice][1] == notice);
}

} // verus!
